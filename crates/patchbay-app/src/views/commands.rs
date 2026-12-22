//! Middle column: the predefined commands as cards.

use iced::widget::{button, column, container, row, text};
use iced::{Alignment, Element, Font, Length, Theme};

use super::ui::{self, BOLD};
use crate::app::App;
use crate::icons::{Icon, tinted};
use crate::message::Message;
use crate::style;
use patchbay_core::config::{CommandTemplate, Server};

pub fn view(app: &App) -> Element<'_, Message> {
    let targets = app.targets();
    let header = row![
        ui::heading("Commands"),
        ui::hspace(),
        ui::icon_button(
            Icon::Import,
            "Import commands from a JSON file",
            Some(Message::ImportCommands)
        ),
        ui::icon_button(
            Icon::Export,
            "Export all commands to a JSON file",
            (!app.config.commands.is_empty()).then_some(Message::ExportCommands)
        ),
        ui::labeled(
            Icon::Plus,
            "New",
            style::secondary,
            Some(Message::EditCommand(None))
        ),
    ]
    .spacing(6)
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
    // Commands limited to tags none of the current servers have are not runnable here,
    // but stay visible (and editable) in their own section below.
    let (usable, other): (Vec<_>, Vec<_>) = app
        .config
        .commands
        .iter()
        .partition(|c| targets.is_empty() || targets.iter().any(|s| c.applies_to(s)));

    let mut list = column![].spacing(10);
    for c in &usable {
        list = list.push(command_card(c, &targets, busy));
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
    } else if usable.is_empty() {
        list = list.push(ui::muted(
            "No command applies to the selected servers. See \"Other commands\" below.",
        ));
    }

    if !other.is_empty() {
        let open = !app.hide_other_commands;
        let toggle = button(
            row![
                tinted(
                    if open {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    },
                    14.0,
                    style::muted
                ),
                ui::section("Other commands"),
                ui::muted(other.len().to_string()).size(12),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding([4, 2])
        .style(style::ghost)
        .on_press(Message::ToggleOtherCommands);
        list = list.push(
            column![
                toggle,
                ui::muted(if targets.len() > 1 {
                    "Limited to tags none of the selected servers have."
                } else {
                    "Limited to tags this server doesn't have."
                })
                .size(12),
            ]
            .spacing(2)
            .padding(iced::Padding::default().top(6)),
        );
        if open {
            for c in &other {
                list = list.push(other_card(c, &app.config.servers));
            }
        }
    }

    container(
        column![
            header,
            target,
            ui::vscroll(list).id("commands").height(Length::Fill)
        ]
        .spacing(14)
        .padding([16, 18]),
    )
    .width(Length::Fixed(style::COMMANDS_WIDTH))
    .height(Length::Fill)
    .into()
}

pub fn preview(script: &str) -> String {
    let first = script.lines().next().unwrap_or_default();
    if first.chars().count() > 42 || script.lines().count() > 1 {
        format!("{}…", first.chars().take(42).collect::<String>())
    } else {
        first.to_string()
    }
}

fn title_row(c: &CommandTemplate) -> Element<'_, Message> {
    row![
        text(&c.name).size(15).font(BOLD).width(Length::Fill),
        ui::icon_button(
            Icon::Edit,
            "Edit command",
            Some(Message::EditCommand(Some(c.id)))
        ),
    ]
    .align_y(Alignment::Center)
    .into()
}

/// A command that can run on (some of) the current targets.
fn command_card<'a>(
    c: &'a CommandTemplate,
    targets: &[&Server],
    busy: bool,
) -> Element<'a, Message> {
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
    if c.wait_for_restart {
        badges = badges.push(ui::badge(Some(Icon::Rerun), "restart", |t: &Theme| {
            t.palette().primary
        }));
    }
    for tag in &c.only_tags {
        badges = badges.push(ui::badge(Some(Icon::Tag), tag.as_str(), style::muted));
    }
    let mut partial = false;
    if targets.len() > 1 {
        let n = targets.iter().filter(|s| c.applies_to(s)).count();
        if n < targets.len() {
            partial = true;
            badges = badges.push(ui::badge(
                None,
                format!("{n} of {}", targets.len()),
                |t: &Theme| t.palette().primary,
            ));
        }
    }

    let mut body = column![title_row(c)].spacing(6);
    if !c.description.is_empty() {
        body = body.push(ui::muted(&c.description).size(13));
    }
    if c.sudo || c.confirm || c.wait_for_restart || !c.only_tags.is_empty() || partial {
        body = body.push(badges.wrap().vertical_spacing(6));
    }
    body = body.push(
        row![
            text(preview(&c.script))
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
    container(body)
        .padding(14)
        .width(Length::Fill)
        .style(style::card)
        .into()
}

/// A command none of the current targets can run: shown dimmed, with the reason.
fn other_card<'a>(c: &'a CommandTemplate, servers: &[Server]) -> Element<'a, Message> {
    let mut tags = row![
        tinted(Icon::Tag, 12.0, style::muted),
        ui::muted("Only for").size(12)
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    for tag in &c.only_tags {
        tags = tags.push(ui::badge(None, tag.as_str(), style::muted));
    }
    let mut body = column![title_row(c), tags.wrap().vertical_spacing(6)].spacing(6);
    let holders = servers.iter().filter(|s| c.applies_to(s)).count();
    let what = if c.only_tags.len() == 1 {
        "this tag"
    } else {
        "one of these tags"
    };
    body = body.push(
        ui::muted(match holders {
            0 => format!("No server has {what} yet. Tag a server to run it there."),
            1 => format!("1 server has {what}: select it to run this command."),
            n => format!("{n} servers have {what}: select them to run this command."),
        })
        .size(12),
    );
    body = body.push(
        text(preview(&c.script))
            .font(Font::MONOSPACE)
            .size(12)
            .style(style::muted_text),
    );
    container(body)
        .padding(14)
        .width(Length::Fill)
        .style(style::card_inactive)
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
