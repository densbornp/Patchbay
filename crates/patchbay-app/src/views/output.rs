use iced::widget::{column, text};
use iced::{Element, Length};

use crate::app::App;
use crate::message::Message;

/// Right pane: live output, one tab per server of the running job (phase 3).
pub fn view(app: &App) -> Element<'_, Message> {
    let status = app
        .error
        .clone()
        .unwrap_or_else(|| "No command running.".into());
    column![text("Output").size(20), text(status)]
        .width(Length::FillPortion(5))
        .into()
}
