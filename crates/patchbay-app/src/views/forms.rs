use iced::widget::{checkbox, column, container, pick_list, row, text, text_editor, text_input};
use iced::{Alignment, Element, Font, Length, Theme};
use patchbay_core::SecretKind;
use patchbay_core::exec::RunStatus;

use super::dialog::{fit_window, frame, scroll_body};
use super::ui;
use crate::app::App;
use crate::forms::{AuthKind, CommandForm, ServerForm, TestState};
use crate::icons::Icon;
use crate::message::{CommandFormMsg as C, Message, ServerFormMsg as S};
use crate::style;

fn input<'a>(
    placeholder: &'a str,
    value: &'a str,
    on: impl Fn(String) -> Message + 'a,
) -> text_input::TextInput<'a, Message> {
    text_input(placeholder, value)
        .on_input(on)
        .padding([8, 10])
        .size(14)
        .style(style::input)
}

fn errors(list: &[String]) -> Element<'_, Message> {
    if list.is_empty() {
        return column![].into();
    }
    ui::banner(Icon::Alert, list.join("\n"), |t: &Theme| t.palette().danger)
}

fn footer<'a>(
    is_new: bool,
    confirm_delete: bool,
    save: Message,
    delete: Message,
    extra: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut r = row![].spacing(8).align_y(Alignment::Center);
    if !is_new {
        r = r.push(ui::labeled(
            Icon::Trash,
            if confirm_delete {
                "Really delete?"
            } else {
                "Delete"
            },
            if confirm_delete {
                style::danger
            } else {
                style::danger_ghost
            },
            Some(delete),
        ));
    }
    r = r.push(ui::hspace());
    if let Some(extra) = extra {
        r = r.push(extra);
    }
    r.push(ui::text_button(
        "Cancel",
        style::secondary,
        Some(Message::CloseDialog),
    ))
    .push(ui::labeled_filled(
        Icon::Check,
        "Save",
        style::primary,
        Some(save),
    ))
    .into()
}

pub fn server<'a>(app: &'a App, f: &'a ServerForm) -> Element<'a, Message> {
    fit_window(move |height| server_dialog(app, f, height))
}

fn server_dialog<'a>(app: &'a App, f: &'a ServerForm, height: f32) -> Element<'a, Message> {
    let sf = |m: fn(String) -> S| move |v| Message::ServerForm(m(v));
    let mut body = column![
        row![
            ui::field("Name", input("web-01", &f.name, sf(S::Name))),
            ui::field("Tags", input("prod, debian", &f.tags, sf(S::Tags))),
        ]
        .spacing(12),
        row![
            container(ui::field(
                "Host",
                input("web-01.example.lan or 10.0.0.5", &f.host, sf(S::Host))
            ))
            .width(Length::FillPortion(3)),
            container(ui::field("Port", input("22", &f.port, sf(S::Port))))
                .width(Length::FillPortion(1)),
        ]
        .spacing(12),
        row![
            ui::field("User", input("admin", &f.user, sf(S::User))),
            ui::field(
                "Login with",
                pick_list(AuthKind::ALL, Some(f.auth), |a| Message::ServerForm(
                    S::Auth(a)
                ))
                .padding([8, 10])
                .text_size(14)
                .style(style::pick_list)
                .menu_style(style::menu)
                .width(Length::Fill),
            ),
        ]
        .spacing(12),
    ]
    .spacing(14);

    let options = jump_options(app, f.id);
    if options.len() > 1 {
        let current = options.iter().find(|o| o.id == f.jump_host).cloned();
        body = body.push(ui::field(
            "Connect through (jump host)",
            pick_list(options, current, |o| Message::ServerForm(S::JumpHost(o.id)))
                .placeholder("Unknown server")
                .padding([8, 10])
                .text_size(14)
                .style(style::pick_list)
                .menu_style(style::menu)
                .width(Length::Fill),
        ));
    }

    if f.auth == AuthKind::KeyFile {
        body = body.push(ui::field(
            "Key file",
            input("~/.ssh/id_ed25519", &f.key_path, sf(S::KeyPath)),
        ));
    }

    let mut secrets = column![ui::section("Credentials")].spacing(10);
    let mut secret_row = row![].spacing(12);
    if let Some(kind) = f.auth.secret() {
        let stored = !f.is_new && app.secrets.has_in_memory(f.id, kind);
        let placeholder = match (kind, stored) {
            (_, true) => "known – leave empty to keep",
            (SecretKind::KeyPassphrase, false) => "only if the key is encrypted",
            _ => "asked when needed",
        };
        secret_row = secret_row.push(ui::field(
            kind.label(),
            input(placeholder, &f.secret, sf(S::Secret)).secure(true),
        ));
    }
    secret_row = secret_row.push(ui::field(
        "sudo password",
        input("asked when needed", &f.sudo_password, sf(S::SudoPassword)).secure(true),
    ));
    secrets = secrets.push(secret_row);
    if app.secrets.keyring_available() {
        secrets = secrets.push(
            checkbox(f.remember)
                .label("Remember passwords in the system keyring")
                .size(15)
                .text_size(13)
                .on_toggle(|v| Message::ServerForm(S::Remember(v))),
        );
    } else {
        secrets = secrets.push(ui::muted(
            "No system keyring found: passwords are kept in memory only.",
        ));
    }
    body = body.push(secrets);

    if let Some(result) = test_result(&f.test) {
        body = body.push(result);
    }
    body = body.push(errors(&f.errors));

    let test = ui::labeled(
        Icon::Terminal,
        if matches!(f.test, TestState::Running) {
            "Testing…"
        } else {
            "Test connection"
        },
        style::secondary,
        (!matches!(f.test, TestState::Running)).then_some(Message::ServerForm(S::Test)),
    );
    frame(
        Icon::Server,
        if f.is_new {
            "Add server"
        } else {
            "Edit server"
        },
        scroll_body(body, height),
        footer(
            f.is_new,
            f.confirm_delete,
            Message::ServerForm(S::Save),
            Message::ServerForm(S::Delete),
            Some(test.into()),
        ),
        620.0,
    )
}

#[derive(Debug, Clone, PartialEq)]
struct JumpOption {
    id: Option<uuid::Uuid>,
    name: String,
}

impl std::fmt::Display for JumpOption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

/// Servers that can be the jump host of `server`: all that don't go through it themselves.
fn jump_options(app: &App, server: uuid::Uuid) -> Vec<JumpOption> {
    let direct = JumpOption {
        id: None,
        name: "None, connect directly".into(),
    };
    let possible = app.config.servers.iter().filter(|s| {
        s.id != server
            && app
                .config
                .jump_hosts(s)
                .is_ok_and(|chain| chain.iter().all(|j| j.id != server))
    });
    std::iter::once(direct)
        .chain(possible.map(|s| JumpOption {
            id: Some(s.id),
            name: s.name.clone(),
        }))
        .collect()
}

fn test_result(state: &TestState) -> Option<Element<'_, Message>> {
    let ok = |t: &Theme| t.palette().success;
    let bad = |t: &Theme| t.palette().danger;
    let warn = |t: &Theme| t.palette().warning;
    Some(match state {
        TestState::Idle | TestState::Running => return None,
        TestState::Done(status) => match status {
            RunStatus::Success => ui::banner(Icon::Check, "Connected and logged in.", ok),
            RunStatus::HostKeyUnknown { fingerprint, .. } => column![
                ui::banner(
                    Icon::Shield,
                    "Unknown host key – compare the fingerprint with the server's before trusting it.",
                    warn
                ),
                container(text(fingerprint.as_str()).font(Font::MONOSPACE).size(13))
                    .padding([8, 12])
                    .width(Length::Fill)
                    .style(style::terminal),
                ui::labeled(Icon::Check, "Trust and test again", style::secondary, Some(Message::ServerForm(S::TrustKey))),
            ]
            .spacing(8)
            .into(),
            RunStatus::HostKeyChanged { fingerprint } => ui::banner(
                Icon::Alert,
                format!("HOST KEY CHANGED ({fingerprint}) – possible man-in-the-middle attack."),
                bad,
            ),
            RunStatus::NeedsSecret { kind } => {
                ui::banner(Icon::Lock, format!("{} needed – enter it above.", kind.label()), warn)
            }
            RunStatus::SecretRejected { kind } => {
                ui::banner(Icon::Lock, format!("{} was rejected.", kind.label()), bad)
            }
            RunStatus::Failed { error } | RunStatus::AuthFailed { error } => {
                ui::banner(Icon::Alert, error.as_str(), bad)
            }
            RunStatus::JumpHost { name, .. } => ui::banner(
                Icon::Alert,
                format!(
                    "Test the connection to {name} first: {}.",
                    patchbay_core::history::describe(status)
                ),
                bad,
            ),
            other => ui::banner(Icon::Alert, patchbay_core::history::describe(other), bad),
        },
    })
}

pub fn command(f: &CommandForm) -> Element<'_, Message> {
    let cf = |m: fn(String) -> C| move |v| Message::CommandForm(m(v));
    let body = column![
        row![
            ui::field("Name", input("Upgrade (apt)", &f.name, cf(C::Name))),
            ui::field(
                "Description",
                input("optional", &f.description, cf(C::Description))
            ),
        ]
        .spacing(12),
        ui::field(
            "Script",
            text_editor(&f.script)
                .placeholder("apt-get update && apt-get -y upgrade")
                .font(Font::MONOSPACE)
                .size(13)
                .padding(10)
                .height(Length::Fixed(130.0))
                .on_action(|a| Message::CommandForm(C::Script(a))),
        ),
        ui::muted("Runs in the login shell; chain steps with &&.").size(12),
        row![
            checkbox(f.sudo)
                .label("Run with sudo")
                .size(15)
                .text_size(13)
                .on_toggle(|v| Message::CommandForm(C::Sudo(v))),
            checkbox(f.confirm)
                .label("Ask before running (upgrades, reboots)")
                .size(15)
                .text_size(13)
                .on_toggle(|v| Message::CommandForm(C::Confirm(v))),
        ]
        .spacing(20),
        checkbox(f.wait_for_restart)
            .label("Restarts the server: wait until it is back")
            .size(15)
            .text_size(13)
            .on_toggle(|v| Message::CommandForm(C::WaitForRestart(v))),
        row![
            ui::field(
                "Timeout (seconds)",
                input("default from settings", &f.timeout, cf(C::Timeout))
            ),
            ui::field(
                "Only for tags",
                input("empty = all servers", &f.only_tags, cf(C::Tags))
            ),
        ]
        .spacing(12),
        errors(&f.errors),
    ]
    .spacing(14);
    frame(
        Icon::Terminal,
        if f.is_new {
            "New command"
        } else {
            "Edit command"
        },
        body,
        footer(
            f.is_new,
            f.confirm_delete,
            Message::CommandForm(C::Save),
            Message::CommandForm(C::Delete),
            None,
        ),
        640.0,
    )
}
