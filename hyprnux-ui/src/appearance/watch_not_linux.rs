#![forbid(unsafe_code)]
//! The appearance subscription off Linux: the cascade is read once and never watched (off Linux it holds only the
//! embedded defaults, and nothing is read from the disk). The same API as `watch.rs`.

use super::{cascade, Appearance};

/// Emits the current [`Appearance`] once, and nothing after: no file is watched.
pub fn subscription() -> iced::Subscription<Appearance> {
    iced::Subscription::run(stream)
}

fn stream() -> impl iced::futures::Stream<Item = Appearance> {
    iced::stream::channel(
        8,
        |mut output: iced::futures::channel::mpsc::Sender<Appearance>| async move {
            use iced::futures::SinkExt;

            if output.send(cascade::load()).await.is_err() {
                return;
            }
            // Park rather than end: an ended subscription would be started again.
            std::future::pending::<()>().await;
        },
    )
}
