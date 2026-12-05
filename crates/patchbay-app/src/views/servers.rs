use iced::widget::{button, checkbox, column, row, scrollable, text};
use iced::{Element, Length};

use crate::app::App;
use crate::message::Message;

/// Left pane: server list. Click = focus (single-server mode),
/// checkbox = selection for broadcasts (phase 3).
pub fn view(app: &App) -> Element<'_, Message> {
    let all = !app.config.servers.is_empty() && app.selected.len() == app.config.servers.len();
    let mut list = column![
        text("Servers").size(20),
        checkbox(all)
            .label("Select all")
            .on_toggle(Message::SelectAll)
    ]
    .spacing(6);

    if app.config.servers.is_empty() {
        list = list
            .push(text("No servers configured yet – see examples/patchbay.example.toml").size(13));
    }

    for s in &app.config.servers {
        let id = s.id;
        let style = if app.focused == Some(id) {
            button::primary
        } else {
            button::secondary
        };
        let label = column![
            text(&s.name),
            text(format!("{}@{}:{}", s.user, s.host, s.port)).size(12),
        ];
        list = list.push(
            row![
                checkbox(app.selected.contains(&id))
                    .on_toggle(move |on| Message::ServerToggled(id, on)),
                button(label)
                    .style(style)
                    .on_press(Message::ServerFocused(id))
                    .width(Length::Fill),
            ]
            .spacing(6)
            .align_y(iced::Alignment::Center),
        );
    }
    scrollable(list.padding(4))
        .width(Length::FillPortion(2))
        .into()
}
