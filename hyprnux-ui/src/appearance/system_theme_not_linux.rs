#![forbid(unsafe_code)]
//! The day/night scheme off Linux: the appearance crate has no system clock to evaluate the schedule
//! against there, so the scheme is the default, dark, and nothing changes it: no timer on a transition, no
//! watch on the files. A subscription says it once and nothing after. The same API as `system_theme.rs`.

use iced::{Subscription, Task};

use super::daynight::ColorScheme;

/// One-shot fetch of the scheme, for seeding state at startup: the default.
pub fn one_shot<Message: Send + 'static>(on_result: fn(ColorScheme) -> Message) -> Task<Message> {
    Task::done(on_result(ColorScheme::default()))
}

/// Says the default scheme once, and nothing after: nothing here wakes on a transition.
pub fn system_color_scheme_subscription() -> Subscription<ColorScheme> {
    Subscription::run(stream)
}

fn stream() -> impl iced::futures::Stream<Item = ColorScheme> {
    iced::stream::channel(
        8,
        |mut output: iced::futures::channel::mpsc::Sender<ColorScheme>| async move {
            use iced::futures::SinkExt;

            if output.send(ColorScheme::default()).await.is_err() {
                return;
            }
            // Park rather than end: an ended subscription would be started again.
            std::future::pending::<()>().await;
        },
    )
}
