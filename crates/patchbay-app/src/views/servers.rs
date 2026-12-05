use iced::widget::{button, checkbox, column, row, scrollable, text};
use iced::{Alignment, Element, Length};

use crate::app::App;
use crate::message::Message;

/// Left pane: server list. Click = focus (single-server mode),
/// checkbox / tag = selection for broadcasts.
pub fn view(app: &App) -> Element<'_, Message> {
    let servers = &app.config.servers;
    let all = !servers.is_empty() && app.selected.len() == servers.len();
    let mut list = column![
        row![
            text("Servers").size(20).width(Length::Fill),
            button(text("Import").size(13))
                .style(button::secondary)
                .padding([3, 8])
                .on_press(Message::ImportSshConfig),
            button("+ Add").on_press(Message::EditServer(None)),
        ]
        .spacing(4)
        .align_y(Alignment::Center),
        checkbox(all)
            .label("Select all")
            .on_toggle(Message::SelectAll)
    ]
    .spacing(6);

    let tags = app.tags();
    if !tags.is_empty() {
        let mut chips = row![text("Select:").size(12)]
            .spacing(4)
            .align_y(Alignment::Center);
        for tag in tags {
            let ids = servers.iter().filter(|s| s.tags.iter().any(|t| t == tag));
            let on = ids.clone().all(|s| app.selected.contains(&s.id));
            chips = chips.push(
                button(text(tag).size(12))
                    .style(if on {
                        button::primary
                    } else {
                        button::secondary
                    })
                    .padding([2, 8])
                    .on_press(Message::SelectTag(tag.to_string())),
            );
        }
        list = list.push(chips.wrap());
    }

    if servers.is_empty() {
        list = list.push(text("No servers yet – click \"+ Add\".").size(13));
    }

    for s in servers {
        let id = s.id;
        let style = if app.focused == Some(id) {
            button::primary
        } else {
            button::secondary
        };
        let mut detail = format!("{}@{}:{}", s.user, s.host, s.port);
        if !s.tags.is_empty() {
            detail += &format!("  · {}", s.tags.join(", "));
        }
        let label = column![text(&s.name), text(detail).size(12)];
        list = list.push(
            row![
                checkbox(app.selected.contains(&id))
                    .on_toggle(move |on| Message::ServerToggled(id, on)),
                button(label)
                    .style(style)
                    .on_press(Message::ServerFocused(id))
                    .width(Length::Fill),
                button("✎")
                    .style(button::text)
                    .on_press(Message::EditServer(Some(id))),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
    }
    scrollable(list.padding(4))
        .width(Length::FillPortion(2))
        .into()
}
