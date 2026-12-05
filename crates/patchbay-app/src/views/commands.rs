use iced::widget::{button, column, scrollable, text};
use iced::{Element, Length};

use crate::app::App;
use crate::message::Message;

/// Middle pane: predefined commands applicable to the focused server / selection.
pub fn view(app: &App) -> Element<'_, Message> {
    let target = match app.selected.len() {
        0 => "focused server".to_string(),
        n => format!("{n} selected servers"),
    };
    let mut list = column![text("Commands").size(20), text(format!("Target: {target}"))].spacing(6);
    for c in &app.config.commands {
        list = list.push(
            button(text(&c.name))
                .on_press(Message::RunCommand(c.id))
                .width(Length::Fill),
        );
    }
    scrollable(list).width(Length::FillPortion(2)).into()
}
