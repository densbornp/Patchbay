use iced::widget::{button, column, scrollable, text};
use iced::{Element, Length};

use crate::app::App;
use crate::message::Message;

/// Middle pane: predefined commands that apply to the focused server.
pub fn view(app: &App) -> Element<'_, Message> {
    let server = app.focused.and_then(|id| app.server(id));
    let target = match server {
        Some(s) => format!("on {}", s.name),
        None => "select a server".into(),
    };
    let mut list = column![text("Commands").size(20), text(target).size(13)].spacing(6);

    let busy = app.is_busy();
    for c in app
        .config
        .commands
        .iter()
        .filter(|c| server.is_none_or(|s| c.applies_to(s)))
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
        list = list.push(
            button(content)
                .on_press_maybe((server.is_some() && !busy).then_some(Message::RunCommand(c.id)))
                .width(Length::Fill),
        );
    }
    scrollable(list.padding(4))
        .width(Length::FillPortion(2))
        .into()
}
