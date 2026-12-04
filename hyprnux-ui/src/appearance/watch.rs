//! Live-reload subscription for the [`Appearance`] cascade.
//!
//! One dedicated OS thread (executor-agnostic: the apps run different iced
//! executors) blocks on a [`TargetsWatch`] over every file
//! [`cascade::load`] reads (`scheme::appearance_inputs`: the cascade tiers
//! and `palette.json`), reloads once per burst of changes and sends the
//! result. There is no timer: the thread sleeps in `poll(2)` until a
//! watched file changes, then waits [`file_watch::COALESCE`] for the burst
//! to end.
//!
//! The watch never creates a folder: `~/.config/hyprnux/` and the state
//! folder may not exist yet, and an app that only reads appearance must not
//! make them. Each file's watch sits on the deepest folder that exists and
//! moves down as the folders appear. Only the files themselves count:
//! `appearance-state.json` next to `palette.json`, an atomic write's
//! temporary file, or reading any file wakes nothing.
//!
//! A tier that is a symlink into another folder (dotfiles) isn't followed:
//! its writes land in the link's target (`cascade::write_json_atomically`
//! writes through the link), outside the watched folder, so they
//! reach a running app only at its next start.

use hyprnux_appearance::file_watch::{self, TargetsWatch};

use super::{cascade, Appearance};

/// Emits a fresh [`Appearance`] immediately (the current merged cascade),
/// then again after every change to one of its files.
///
/// If the watch can't be set up (e.g. the inotify instance limit is
/// exhausted) this degrades to the one initial emission: a consumer keeps
/// its `Appearance`, it simply stops live-reloading.
///
/// Subscribe for the app's whole life, unconditionally. The watch thread
/// owns the inotify instance and only notices a cancelled subscription at
/// the next change of a watched file, when it ends: a subscription toggled
/// on and off would leave one waiting instance behind per toggle (the
/// default limit is 128 per user).
pub fn subscription() -> iced::Subscription<Appearance> {
    iced::Subscription::run(stream)
}

fn stream() -> impl iced::futures::Stream<Item = Appearance> {
    iced::stream::channel(
        8,
        |mut output: iced::futures::channel::mpsc::Sender<Appearance>| async move {
            use iced::futures::SinkExt;

            // Watch first, then read: a change between the two still wakes
            // the watch.
            let inputs = hyprnux_appearance::appearance::scheme::appearance_inputs();
            let watch = TargetsWatch::new(inputs);
            if output.send(cascade::load()).await.is_err() {
                return;
            }
            match watch {
                Ok(watch) => {
                    let sink = output.clone();
                    std::thread::spawn(move || run(watch, cascade::load, sink));
                }
                Err(error) => eprintln!("hyprnux-ui: can't watch the appearance files: {error}"),
            }
            // Park rather than end: an ended subscription would be started
            // again, the same way.
            std::future::pending::<()>().await;
        },
    )
}

/// The watch thread: one `load` per burst of changes, sent until the
/// subscription is gone. The send blocks while the channel is full, so the
/// last reload always arrives.
fn run<T>(
    mut watch: TargetsWatch,
    load: impl Fn() -> T,
    mut sink: iced::futures::channel::mpsc::Sender<T>,
) {
    use iced::futures::SinkExt;
    loop {
        if let Err(error) = watch.wait(file_watch::COALESCE) {
            eprintln!("hyprnux-ui: the appearance watch stopped: {error}");
            return;
        }
        if iced::futures::executor::block_on(sink.send(load())).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyprnux_appearance::testing::{write_atomically, ScratchDir};
    use iced::futures::StreamExt;

    /// End to end on the watch thread: a write reloads once, with what
    /// the file now holds, and the reload's own read doesn't reload again
    /// (no feedback loop). The thread ends once the receiver is gone.
    #[test]
    fn a_write_reloads_once_and_the_reload_wakes_nothing() {
        let scratch = ScratchDir::new("watch-reload");
        let file = scratch.path().join("hyprnux/appearance.json");
        let watch = TargetsWatch::new(vec![file.clone()]).unwrap();
        let (sink, mut reloads) = iced::futures::channel::mpsc::channel(8);
        let read = file.clone();
        let thread = std::thread::spawn(move || {
            run(
                watch,
                move || std::fs::read_to_string(&read).unwrap_or_default(),
                sink,
            )
        });

        // The folder doesn't exist yet: its creation reloads (nothing to
        // read), then the write onto the file does.
        std::fs::create_dir(file.parent().unwrap()).unwrap();
        assert_eq!(
            iced::futures::executor::block_on(reloads.next()),
            Some(String::new())
        );
        write_atomically(&file, "{\"theme\":\"dark\"}");
        assert_eq!(
            iced::futures::executor::block_on(reloads.next()).as_deref(),
            Some("{\"theme\":\"dark\"}")
        );

        // Nothing else is queued: the reload's read woke nothing.
        assert!(reloads.try_next().is_err(), "no reload without a change");
        write_atomically(&file, "{}");
        assert_eq!(
            iced::futures::executor::block_on(reloads.next()).as_deref(),
            Some("{}")
        );

        drop(reloads);
        write_atomically(&file, "{\"theme\":\"light\"}");
        thread.join().unwrap();
    }
}
