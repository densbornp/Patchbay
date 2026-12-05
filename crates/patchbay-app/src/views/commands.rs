//! Middle column: the predefined commands as cards.

use iced::widget::{column, container, row, text};
use iced::{Alignment, Element, Font, Length, Theme};

use super::ui::{self, BOLD};
use crate::app::App;
use crate::icons::{Icon, tinted};
use crate::message::Message;
use crate::style;

pub fn view(app: &App) -> Element<'_, Message> {
    let targets = app.targets();
    let header = row![
        ui::heading("Commands"),
        ui::hspace(),
        ui::labeled(
            Icon::Plus,
            "New",
            style::secondary,
            Some(Message::EditCommand(None))
        ),
    ]
    .align_y(Alignment::Center);

    let target: Element<'_, Message> = match targets.as_slice() {
        [] => ui::banner(
            Icon::Server,
            "Select a server on the left to run commands.",
            style::muted,
        ),
        [one] => target_line(format!("Runs on {}", one.name)),
        many => target_line(format!("Runs on {} selected servers", many.len())),
    };

    let busy = app.is_busy();
    let mut list = column![].spacing(10);
    let commands: Vec<_> = app
        .config
        .commands
        .iter()
        .filter(|c| targets.is_empty() || targets.iter().any(|s| c.applies_to(s)))
        .collect();
    for c in &commands {
        let mut badges = row![].spacing(6);
        if c.sudo {
            badges = badges.push(ui::badge(Some(Icon::Lock), "sudo", |t: &Theme| {
                t.palette().warning
            }));
        }
        if c.confirm {
            badges = badges.push(ui::badge(Some(Icon::Shield), "confirm", |t: &Theme| {
                t.palette().danger
            }));
        }
        for tag in &c.only_tags {
            badges = badges.push(ui::badge(Some(Icon::Tag), tag.as_str(), style::muted));
        }
        if targets.len() > 1 {
            let n = targets.iter().filter(|s| c.applies_to(s)).count();
            if n < targets.len() {
                badges = badges.push(ui::badge(
                    None,
                    format!("{n} of {}", targets.len()),
                    |t: &Theme| t.palette().primary,
                ));
            }
        }

        let preview: String = {
            let first = c.script.lines().next().unwrap_or_default();
            if first.chars().count() > 42 || c.script.lines().count() > 1 {
                format!("{}…", first.chars().take(42).collect::<String>())
            } else {
                first.to_string()
            }
        };

        let mut body = column![
            row![
                text(&c.name).size(15).font(BOLD).width(Length::Fill),
                ui::icon_button(
                    Icon::Edit,
                    "Edit command",
                    Some(Message::EditCommand(Some(c.id)))
                ),
            ]
            .align_y(Alignment::Center),
        ]
        .spacing(6);
        if !c.description.is_empty() {
            body = body.push(ui::muted(&c.description).size(13));
        }
        if c.sudo || c.confirm || !c.only_tags.is_empty() || targets.len() > 1 {
            body = body.push(badges.wrap().vertical_spacing(6));
        }
        body = body.push(
            row![
                text(preview)
                    .font(Font::MONOSPACE)
                    .size(12)
                    .style(style::muted_text)
                    .width(Length::Fill),
                ui::labeled_filled(
                    Icon::Play,
                    "Run",
                    style::primary,
                    (!targets.is_empty() && !busy).then_some(Message::RunCommand(c.id)),
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
        list = list.push(
            container(body)
                .padding(14)
                .width(Length::Fill)
                .style(style::card),
        );
    }
    if app.config.commands.is_empty() {
        list = list.push(
            container(
                column![
                    tinted(Icon::Terminal, 28.0, style::muted),
                    text("No commands yet").size(14).font(BOLD),
                    ui::muted("Create one, e.g. apt-get update && apt-get -y upgrade"),
                ]
                .spacing(8)
                .align_x(Alignment::Center),
            )
            .padding([32, 8])
            .center_x(Length::Fill),
        );
    } else if commands.is_empty() {
        list = list.push(ui::muted(
            "No command applies to the selected servers (tags).",
        ));
    }

    container(
        column![header, target, ui::vscroll(list).height(Length::Fill)]
            .spacing(14)
            .padding([16, 18]),
    )
    .width(Length::Fixed(style::COMMANDS_WIDTH))
    .height(Length::Fill)
    .into()
}

fn target_line<'a>(s: String) -> Element<'a, Message> {
    row![
        tinted(Icon::Server, 14.0, |t: &Theme| t.palette().primary),
        text(s).size(13).style(style::primary_text),
    ]
    .spacing(7)
    .align_y(Alignment::Center)
    .into()
}
