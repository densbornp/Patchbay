use iced::widget::{
    button, center, checkbox, column, container, opaque, row, scrollable, stack, text, text_input,
};
use iced::{Color, Element, Font, Length};
use patchbay_core::SecretKind;

use crate::app::{App, Dialog, ImportRow};
use crate::message::Message;

/// Puts `dialog` on top of `base`, dimming and blocking the background.
pub fn modal<'a>(
    base: impl Into<Element<'a, Message>>,
    dialog: Element<'a, Message>,
) -> Element<'a, Message> {
    let backdrop = center(opaque(dialog)).style(|_| container::Style {
        background: Some(
            Color {
                a: 0.6,
                ..Color::BLACK
            }
            .into(),
        ),
        ..Default::default()
    });
    stack![base.into(), opaque(backdrop)].into()
}

pub fn view<'a>(app: &'a App, dialog: &'a Dialog) -> Element<'a, Message> {
    let cancel = || {
        button("Cancel")
            .style(button::secondary)
            .on_press(Message::CloseDialog)
    };

    let body: Element<'a, Message> = match dialog {
        Dialog::Confirm {
            command,
            servers,
            skipped,
        } => {
            let cmd = app.command(*command);
            let title = match servers.len() {
                1 => format!(
                    "Run \"{}\" on {}?",
                    cmd.map_or("?", |c| c.name.as_str()),
                    app.server_name(servers[0])
                ),
                n => format!(
                    "Run \"{}\" on {n} servers?",
                    cmd.map_or("?", |c| c.name.as_str())
                ),
            };
            let mut col = column![
                text(title).size(20),
                text(cmd.map_or("", |c| c.script.as_str()))
                    .font(Font::MONOSPACE)
                    .size(13),
            ]
            .spacing(12);
            if servers.len() > 1 {
                let names = servers
                    .iter()
                    .map(|&s| format!("• {}", app.server_name(s)))
                    .collect::<Vec<_>>()
                    .join("\n");
                col = col.push(
                    scrollable(text(names))
                        .height(Length::Shrink)
                        .height(Length::Fixed((servers.len() as f32 * 22.0).min(220.0))),
                );
                col = col.push(
                    text(format!(
                        "Runs on up to {} servers at the same time.",
                        app.config.settings.max_parallel
                    ))
                    .size(12),
                );
            }
            if !skipped.is_empty() {
                let names = skipped
                    .iter()
                    .map(|&s| app.server_name(s))
                    .collect::<Vec<_>>()
                    .join(", ");
                col = col.push(
                    text(format!("Skipped (command does not apply): {names}"))
                        .size(12)
                        .style(text::warning),
                );
            }
            let style = if cmd.is_some_and(|c| c.confirm) {
                button::danger
            } else {
                button::primary
            };
            col.push(
                row![
                    cancel(),
                    button("Run").style(style).on_press(Message::ConfirmRun)
                ]
                .spacing(8),
            )
            .into()
        }
        Dialog::ConfirmCancel => column![
            text("Cancel the running command?").size(20),
            text(
                "Running commands get SIGTERM and 5 seconds to stop. Interrupting a package \
                 manager mid-upgrade can leave it half-finished (e.g. `dpkg --configure -a` \
                 needed afterwards). Servers that have not started yet are skipped."
            ),
            row![
                button("Keep running")
                    .style(button::secondary)
                    .on_press(Message::CloseDialog),
                button("Cancel command")
                    .style(button::danger)
                    .on_press(Message::ConfirmCancel)
            ]
            .spacing(8),
        ]
        .spacing(12)
        .into(),
        Dialog::HostKey {
            server,
            fingerprint,
            ..
        } => {
            let host = app
                .server(*server)
                .map_or(String::new(), |s| format!("{}:{}", s.host, s.port));
            column![
                text("Unknown host key").size(20),
                text(format!(
                    "Patchbay has never connected to {} ({host}) before. Compare this \
                     fingerprint with the one on the server \
                     (`ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub`) before trusting it.",
                    app.server_name(*server)
                )),
                text(fingerprint.as_str()).font(Font::MONOSPACE),
                row![
                    cancel(),
                    button("Trust and connect").on_press(Message::AcceptHostKey)
                ]
                .spacing(8),
            ]
            .spacing(12)
            .into()
        }
        Dialog::Secret {
            server,
            kind,
            input,
            retry,
            remember,
        } => {
            let what = kind.label();
            let mut col =
                column![text(format!("{what} for {}", app.server_name(*server))).size(20)]
                    .spacing(12);
            if *retry {
                let hint = match kind {
                    SecretKind::SudoPassword => {
                        "sudo rejected the password (or this user may not use sudo)."
                    }
                    _ => "The server rejected the last one.",
                };
                col = col.push(text(hint).style(text::danger));
            }
            col = col.push(
                text_input(what, input)
                    .secure(true)
                    .on_input(Message::SecretChanged)
                    .on_submit(Message::SubmitSecret),
            );
            col = col.push(if app.secrets.keyring_available() {
                Element::from(
                    checkbox(*remember)
                        .label("Remember in the system keyring")
                        .on_toggle(Message::SecretRemember),
                )
            } else {
                text("No system keyring found: kept in memory until Patchbay is closed.")
                    .size(12)
                    .into()
            });
            col.push(row![cancel(), button("Connect").on_press(Message::SubmitSecret)].spacing(8))
                .into()
        }
        Dialog::History(list) => history(list),
        Dialog::Import(rows) => import(rows),
        Dialog::ServerForm(form) => super::forms::server(app, form),
        Dialog::CommandForm(form) => super::forms::command(form),
    };
    container(body)
        .padding(20)
        .max_width(640)
        .width(Length::Shrink)
        .style(container::rounded_box)
        .into()
}

fn history(list: &[patchbay_core::history::JobSummary]) -> Element<'_, Message> {
    let mut rows = column![].spacing(4);
    if list.is_empty() {
        rows = rows.push(text("No commands have been run yet."));
    }
    for job in list {
        let when = job
            .started_at
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M");
        let result = if job.succeeded == job.servers {
            text(format!("✔ {}/{}", job.succeeded, job.servers)).style(text::success)
        } else {
            text(format!("✖ {}/{} ok", job.succeeded, job.servers)).style(text::danger)
        };
        rows = rows.push(
            button(
                row![
                    text(when.to_string()).width(Length::Fixed(140.0)),
                    text(&job.command_name).width(Length::Fill),
                    result,
                ]
                .spacing(8),
            )
            .style(button::secondary)
            .width(Length::Fill)
            .on_press(Message::OpenHistory(job.path.clone())),
        );
    }
    column![
        text("History").size(20),
        text("Click an entry to show its output.").size(12),
        scrollable(rows).height(Length::Fixed(360.0)),
        row![
            iced::widget::space::horizontal(),
            button("Close")
                .style(button::secondary)
                .on_press(Message::CloseDialog)
        ],
    ]
    .spacing(12)
    .width(Length::Fixed(600.0))
    .into()
}

fn import(rows: &[ImportRow]) -> Element<'_, Message> {
    let mut list = column![].spacing(6);
    if rows.is_empty() {
        list = list.push(text("No hosts found in ~/.ssh/config."));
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
        if let Some(key) = &h.identity_file {
            detail += &format!("  · key {key}");
        }
        let mut info = column![text(&h.alias), text(detail).size(12)];
        if let Some(why) = &r.blocked {
            info = info.push(text(why).size(12).style(text::warning));
        }
        let mut check = checkbox(r.selected);
        if r.blocked.is_none() {
            check = check.on_toggle(move |on| Message::ImportToggle(i, on));
        }
        list = list.push(row![check, info].spacing(8));
    }
    let count = rows
        .iter()
        .filter(|r| r.selected && r.blocked.is_none())
        .count();
    column![
        text("Import from ~/.ssh/config").size(20),
        text("Hosts with IdentityFile use that key, the others the SSH agent. Tags can be added afterwards.")
            .size(12),
        scrollable(list).height(Length::Fixed(320.0)),
        row![
            iced::widget::space::horizontal(),
            button("Cancel")
                .style(button::secondary)
                .on_press(Message::CloseDialog),
            button(text(format!("Import {count}")))
                .on_press_maybe((count > 0).then_some(Message::ImportConfirm)),
        ]
        .spacing(8),
    ]
    .spacing(12)
    .width(Length::Fixed(600.0))
    .into()
}
