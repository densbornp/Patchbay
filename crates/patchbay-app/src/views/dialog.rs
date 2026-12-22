use iced::widget::{
    button, center, checkbox, column, container, mouse_area, opaque, row, scrollable, stack, text,
    text_input,
};
use iced::{Alignment, Element, Font, Length, Theme};
use patchbay_core::SecretKind;

use super::ui::{self, BOLD};
use crate::app::{App, CommandImportRow, Dialog, ImportRow};
use crate::icons::{Icon, tinted};
use crate::message::Message;
use crate::style;

/// Puts `dialog` on top of `base`, dimming the background. Clicking the
/// backdrop does nothing (dialogs close with Cancel / Esc).
pub fn modal<'a>(
    base: impl Into<Element<'a, Message>>,
    dialog: Element<'a, Message>,
) -> Element<'a, Message> {
    let backdrop = center(opaque(dialog)).padding(24).style(style::backdrop);
    stack![base.into(), opaque(mouse_area(backdrop))].into()
}

/// Dialog window: title bar with icon and close button, body, footer.
pub fn frame<'a>(
    i: Icon,
    title: impl text::IntoFragment<'a>,
    body: impl Into<Element<'a, Message>>,
    footer: impl Into<Element<'a, Message>>,
    width: f32,
) -> Element<'a, Message> {
    let head = row![
        container(tinted(i, 16.0, |t: &Theme| t.palette().primary))
            .padding(7)
            .style(|t: &Theme| style::badge(t.palette().primary)(t)),
        text(title).size(17).font(BOLD).width(Length::Fill),
        ui::icon_button(Icon::Close, "Close  (Esc)", Some(Message::CloseDialog)),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    container(
        column![
            head,
            body.into(),
            container(footer.into()).width(Length::Fill),
        ]
        .spacing(18),
    )
    .padding(22)
    .max_width(width)
    .style(style::dialog)
    .into()
}

/// For long dialogs: in a small window the body scrolls, so the buttons stay visible.
/// `view` gets the body's maximum height (see [`scroll_body`]).
pub fn fit_window<'a>(view: impl Fn(f32) -> Element<'a, Message> + 'a) -> Element<'a, Message> {
    /// Title bar, footer, spacing and padding of [`frame`].
    const FRAME: f32 = 160.0;
    iced::widget::responsive(move |size| center(view((size.height - FRAME).max(100.0))).into())
        .into()
}

pub fn scroll_body<'a>(
    body: impl Into<Element<'a, Message>>,
    max_height: f32,
) -> Element<'a, Message> {
    container(ui::vscroll(body)).max_height(max_height).into()
}

fn footer<'a>(items: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    let mut r = row![ui::hspace()].spacing(8).align_y(Alignment::Center);
    for i in items {
        r = r.push(i);
    }
    r.into()
}

fn cancel<'a>(label: &'a str) -> Element<'a, Message> {
    ui::text_button(label, style::secondary, Some(Message::CloseDialog)).into()
}

pub fn view<'a>(app: &'a App, dialog: &'a Dialog) -> Element<'a, Message> {
    match dialog {
        Dialog::Confirm {
            command,
            servers,
            skipped,
            careful,
        } => {
            let cmd = app.command(*command);
            let name = cmd.map_or("?", |c| c.name.as_str());
            let title = match servers.len() {
                1 => format!("Run \"{name}\"?"),
                n => format!("Run \"{name}\" on {n} servers?"),
            };
            let mut body = column![
                container(
                    text(cmd.map_or("", |c| c.script.as_str()))
                        .font(Font::MONOSPACE)
                        .size(13)
                )
                .padding([10, 12])
                .width(Length::Fill)
                .style(style::terminal),
            ]
            .spacing(12);
            let mut chips = row![].spacing(6);
            for &s in servers {
                chips = chips.push(ui::badge(Some(Icon::Server), app.server_name(s), |t: &Theme| {
                    t.palette().primary
                }));
            }
            body = body.push(
                column![
                    ui::section("Targets"),
                    scrollable(chips.wrap().vertical_spacing(6)).height(Length::Shrink)
                ]
                .spacing(8),
            );
            if servers.len() > 1 {
                body = body.push(ui::muted(format!(
                    "Up to {} servers run at the same time.",
                    app.config.settings.max_parallel
                )));
                body = body.push(
                    checkbox(*careful)
                        .label(format!(
                            "Try {} first, and start no more servers once one fails",
                            app.server_name(servers[0])
                        ))
                        .size(15)
                        .text_size(13)
                        .on_toggle(Message::SetCareful),
                );
            }
            // Restarting a jump host cuts the connections of the servers behind it.
            let jump = servers.iter().find(|&&j| {
                servers.iter().filter_map(|&s| app.server(s)).any(|s| {
                    app.config
                        .jump_hosts(s)
                        .is_ok_and(|chain| chain.iter().any(|h| h.id == j))
                })
            });
            if let Some(&jump) = jump.filter(|_| cmd.is_some_and(|c| c.wait_for_restart)) {
                body = body.push(ui::banner(
                    Icon::Alert,
                    format!(
                        "Other selected servers are reached through {}. Better restart it on its own.",
                        app.server_name(jump)
                    ),
                    |t: &Theme| t.palette().warning,
                ));
            }
            if !skipped.is_empty() {
                let names = skipped
                    .iter()
                    .map(|&s| app.server_name(s))
                    .collect::<Vec<_>>()
                    .join(", ");
                body = body.push(ui::banner(
                    Icon::Tag,
                    format!("Skipped, command does not apply: {names}"),
                    |t: &Theme| t.palette().warning,
                ));
            }
            let dangerous = cmd.is_some_and(|c| c.confirm);
            let run = ui::labeled_filled(
                Icon::Play,
                "Run",
                if dangerous { style::danger } else { style::primary },
                Some(Message::ConfirmRun),
            );
            frame(
                if dangerous { Icon::Shield } else { Icon::Play },
                title,
                body,
                footer(vec![cancel("Cancel"), run.into()]),
                560.0,
            )
        }
        Dialog::ConfirmCancel => frame(
            Icon::Stop,
            "Cancel the running command?",
            column![
                text("Running commands get SIGTERM and 5 seconds to stop. Servers that have not started yet are skipped.").size(14),
                ui::banner(
                    Icon::Alert,
                    "Interrupting a package manager mid-upgrade can leave it half-finished (e.g. `dpkg --configure -a` needed afterwards).",
                    |t: &Theme| t.palette().warning,
                ),
            ]
            .spacing(12),
            footer(vec![
                cancel("Keep running"),
                ui::labeled_filled(Icon::Stop, "Cancel command", style::danger, Some(Message::ConfirmCancel)).into(),
            ]),
            520.0,
        ),
        Dialog::HostKey {
            server,
            fingerprint,
            ..
        } => {
            let host = app
                .server(*server)
                .map_or(String::new(), |s| format!("{}:{}", s.host, s.port));
            frame(
                Icon::Shield,
                "Unknown host key",
                column![
                    text(format!(
                        "Patchbay has never connected to {} ({host}) before.",
                        app.server_name(*server)
                    ))
                    .size(14),
                    container(text(fingerprint.as_str()).font(Font::MONOSPACE).size(13))
                        .padding([10, 12])
                        .width(Length::Fill)
                        .style(style::terminal),
                    ui::muted("Compare it with the key on the server before trusting it:\nssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub").size(12),
                ]
                .spacing(12),
                footer(vec![
                    cancel("Cancel"),
                    ui::labeled_filled(Icon::Check, "Trust and connect", style::primary, Some(Message::AcceptHostKey)).into(),
                ]),
                540.0,
            )
        }
        Dialog::Secret {
            server,
            kind,
            input,
            retry,
            remember,
            ..
        } => {
            let what = kind.label();
            let mut body = column![].spacing(12);
            if *retry {
                let hint = match kind {
                    SecretKind::SudoPassword => {
                        "sudo rejected the password (or this user may not use sudo)."
                    }
                    _ => "The server rejected the last one.",
                };
                body = body.push(ui::banner(Icon::Alert, hint, |t: &Theme| t.palette().danger));
            }
            body = body.push(ui::field(
                what,
                text_input(what, input)
                    .secure(true)
                    .padding([8, 10])
                    .style(style::input)
                    .on_input(Message::SecretChanged)
                    .on_submit(Message::SubmitSecret),
            ));
            body = body.push(if app.secrets.keyring_available() {
                Element::from(
                    checkbox(*remember)
                        .label("Remember in the system keyring")
                        .size(15)
                        .text_size(13)
                        .on_toggle(Message::SecretRemember),
                )
            } else {
                ui::muted("No system keyring found: kept in memory until Patchbay is closed.").into()
            });
            frame(
                Icon::Lock,
                format!("{what} for {}", app.server_name(*server)),
                body,
                footer(vec![
                    cancel("Cancel"),
                    ui::labeled_filled(Icon::Check, "Connect", style::primary, Some(Message::SubmitSecret)).into(),
                ]),
                480.0,
            )
        }
        Dialog::History(list) => history(list),
        Dialog::Import(rows) => import(rows),
        Dialog::ImportCommands(rows) => import_commands(rows),
        Dialog::ServerForm(form) => super::forms::server(app, form),
        Dialog::CommandForm(form) => super::forms::command(form),
        Dialog::Settings(form) => super::settings::view(app, form),
        Dialog::Changelog(notes) => super::update::changelog(app, notes),
        Dialog::Update => match app.available.as_deref() {
            Some(a) => super::update::view(app, a),
            None => frame(Icon::Sparkles, "Update", ui::muted("No update found."), cancel("Close"), 420.0),
        },
    }
}

fn history(list: &[patchbay_core::history::JobSummary]) -> Element<'_, Message> {
    let mut rows = column![].spacing(4);
    if list.is_empty() {
        rows = rows
            .push(container(ui::muted("No commands have been run yet.").size(13)).padding([24, 0]));
    }
    for job in list {
        let when = job
            .started_at
            .with_timezone(&chrono::Local)
            .format("%a %d %b, %H:%M");
        let ok = job.succeeded == job.servers;
        let result = if ok {
            ui::badge(
                Some(Icon::Check),
                format!("{}/{}", job.succeeded, job.servers),
                |t: &Theme| t.palette().success,
            )
        } else {
            ui::badge(
                Some(Icon::Alert),
                format!("{}/{} ok", job.succeeded, job.servers),
                |t: &Theme| t.palette().danger,
            )
        };
        rows = rows.push(
            button(
                row![
                    ui::status_dot(if ok {
                        |t: &Theme| t.palette().success
                    } else {
                        |t: &Theme| t.palette().danger
                    }),
                    column![
                        text(&job.command_name).size(14).font(BOLD),
                        ui::muted(when.to_string())
                    ]
                    .spacing(1)
                    .width(Length::Fill),
                    result,
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding([8, 10])
            .style(style::list_row(false))
            .width(Length::Fill)
            .on_press(Message::OpenHistory(job.path.clone())),
        );
    }
    frame(
        Icon::History,
        "History",
        column![
            ui::muted("Click a run to show its output."),
            ui::vscroll(rows).height(Length::Fixed(380.0)),
        ]
        .spacing(10),
        footer(vec![cancel("Close")]),
        620.0,
    )
}

fn import(rows: &[ImportRow]) -> Element<'_, Message> {
    let mut list = column![].spacing(2);
    if rows.is_empty() {
        list = list.push(container(ui::muted("No hosts found in ~/.ssh/config.")).padding([24, 0]));
    }
    for (i, r) in rows.iter().enumerate() {
        let h = &r.host;
        let mut detail = h.hostname.clone();
        if let Some(port) = h.port.filter(|p| *p != 22) {
            detail += &format!(":{port}");
        }
        if let Some(user) = &h.user {
            detail = format!("{user}@{detail}");
        }
        let mut info = column![text(&h.alias).size(14).font(BOLD), ui::muted(detail)].spacing(1);
        if let Some(key) = &h.identity_file {
            info = info.push(ui::muted(format!("key {key}")).size(11));
        }
        let mut line = row![].spacing(10).align_y(Alignment::Center);
        let mut check = checkbox(r.selected).size(15);
        if r.blocked.is_none() {
            check = check.on_toggle(move |on| Message::ImportToggle(i, on));
        }
        line = line.push(check).push(info.width(Length::Fill));
        if let Some(why) = &r.blocked {
            line = line.push(ui::badge(None, why.as_str(), |t: &Theme| {
                t.palette().warning
            }));
        }
        list = list.push(container(line).padding([7, 10]));
    }
    let count = rows
        .iter()
        .filter(|r| r.selected && r.blocked.is_none())
        .count();
    frame(
        Icon::Import,
        "Import from ~/.ssh/config",
        column![
            ui::muted("Hosts with IdentityFile use that key, the others the SSH agent. Tags can be added afterwards."),
            ui::vscroll(list).height(Length::Fixed(340.0)),
        ]
        .spacing(10),
        footer(vec![
            cancel("Cancel"),
            ui::labeled_filled(
                Icon::Import,
                format!("Import {count}"),
                style::primary,
                (count > 0).then_some(Message::ImportConfirm),
            )
            .into(),
        ]),
        620.0,
    )
}

fn import_commands(rows: &[CommandImportRow]) -> Element<'_, Message> {
    let importable = rows.iter().filter(|r| r.blocked.is_none()).count();
    let count = rows
        .iter()
        .filter(|r| r.selected && r.blocked.is_none())
        .count();

    let mut list = column![].spacing(2);
    if rows.is_empty() {
        list = list.push(container(ui::muted("The file contains no commands.")).padding([24, 0]));
    }
    for (i, r) in rows.iter().enumerate() {
        let c = &r.command;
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
        let mut info = column![
            row![
                text(&c.name).size(14).font(BOLD),
                badges.wrap().vertical_spacing(4)
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        ]
        .spacing(2);
        if !c.description.is_empty() {
            info = info.push(ui::muted(c.description.as_str()).size(12));
        }
        info = info.push(
            text(super::commands::preview(&c.script))
                .font(Font::MONOSPACE)
                .size(12)
                .style(style::muted_text),
        );
        let mut check = checkbox(r.selected).size(15);
        if r.blocked.is_none() {
            check = check.on_toggle(move |on| Message::CommandImportToggle(i, on));
        }
        let mut line = row![check, info.width(Length::Fill)]
            .spacing(10)
            .align_y(Alignment::Center);
        if let Some(why) = &r.blocked {
            line = line.push(ui::badge(None, why.as_str(), |t: &Theme| {
                t.palette().warning
            }));
        }
        let blocked = r.blocked.is_some();
        list = list.push(container(line).padding([8, 10]).style(move |t: &Theme| {
            if blocked {
                container::Style {
                    text_color: Some(style::muted(t)),
                    ..Default::default()
                }
            } else {
                container::Style::default()
            }
        }));
    }

    let all = importable > 0 && count == importable;
    let mut head = row![].spacing(10).align_y(Alignment::Center);
    if importable > 0 {
        head = head.push(
            checkbox(all)
                .label("Select all")
                .size(15)
                .text_size(13)
                .on_toggle(Message::CommandImportAll),
        );
    }
    head = head.push(ui::hspace()).push(
        ui::muted(match (importable, rows.len()) {
            (0, 0) => String::new(),
            (0, _) => "All of these are already in your commands.".to_string(),
            (n, total) if n == total => format!("{total} commands in the file."),
            (n, total) => format!("{n} of {total} can be imported."),
        })
        .size(12),
    );

    frame(
        Icon::Import,
        "Import commands",
        column![
            head,
            container(ui::vscroll(list).height(Length::Shrink))
                .max_height(380)
                .style(style::card),
        ]
        .spacing(10),
        footer(vec![
            cancel("Cancel"),
            ui::labeled_filled(
                Icon::Import,
                format!("Import {count}"),
                style::primary,
                (count > 0).then_some(Message::CommandImportConfirm),
            )
            .into(),
        ]),
        640.0,
    )
}
