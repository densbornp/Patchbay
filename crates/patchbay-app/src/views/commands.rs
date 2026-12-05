use iced::widget::{button, column, row, scrollable, text};
use iced::{Alignment, Element, Length};

use crate::app::App;
use crate::message::Message;

/// Middle pane: predefined commands that apply to at least one target server.
pub fn view(app: &App) -> Element<'_, Message> {
    let targets = app.targets();
    let target = match targets.as_slice() {
        [] => "select a server".to_string(),
        [one] => format!("on {}", one.name),
        many => format!("on {} selected servers", many.len()),
    };
    let mut list = column![
        row![
            text("Commands").size(20).width(Length::Fill),
            button("+ Add").on_press(Message::EditCommand(None)),
        ]
        .align_y(Alignment::Center),
        text(target).size(13)
    ]
    .spacing(6);

    let busy = app.is_busy();
    for c in app
        .config
        .commands
        .iter()
        .filter(|c| targets.is_empty() || targets.iter().any(|s| c.applies_to(s)))
    {
        let label = if c.confirm {
            format!("{}  ⚠", c.name)
        } else {
            c.name.clone()
        };
        let mut content = column![text(label)];
        if !c.description.is_empty() {
            content = content.push(text(&c.description).size(12));
        }
        if targets.len() > 1 {
            let n = targets.iter().filter(|s| c.applies_to(s)).count();
            if n < targets.len() {
                content =
                    content.push(text(format!("applies to {n} of {}", targets.len())).size(12));
            }
        }
        list = list.push(
            row![
                button(content)
                    .on_press_maybe(
                        (!targets.is_empty() && !busy).then_some(Message::RunCommand(c.id))
                    )
                    .width(Length::Fill),
                button("✎")
                    .style(button::text)
                    .on_press(Message::EditCommand(Some(c.id))),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
    }
    scrollable(list.padding(4))
        .width(Length::FillPortion(2))
        .into()
}
