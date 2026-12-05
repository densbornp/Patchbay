use iced::widget::{button, checkbox, column, row, scrollable, text};
use iced::{Element, Length};

use crate::app::App;
use crate::message::Message;

/// Left pane: server list with checkboxes for multi-select.
pub fn view(app: &App) -> Element<'_, Message> {
    let all = !app.config.servers.is_empty() && app.selected.len() == app.config.servers.len();
    let mut list = column![
        text("Servers").size(20),
        checkbox(all)
            .label("Select all")
            .on_toggle(Message::SelectAll)
    ]
    .spacing(6);

    for s in &app.config.servers {
        let id = s.id;
        list = list.push(
            row![
                checkbox(app.selected.contains(&id))
                    .on_toggle(move |on| Message::ServerToggled(id, on)),
                button(text(format!("{}  ({}@{})", s.name, s.user, s.host)))
                    .on_press(Message::ServerFocused(id))
                    .width(Length::Fill),
            ]
            .spacing(6),
        );
    }
    scrollable(list).width(Length::FillPortion(2)).into()
}
