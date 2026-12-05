use iced::widget::{
    Column, button, checkbox, column, pick_list, row, text, text_editor, text_input,
};
use iced::{Element, Font, Length};
use patchbay_core::SecretKind;
use patchbay_core::exec::RunStatus;

use crate::app::App;
use crate::forms::{AuthKind, CommandForm, ServerForm, TestState};
use crate::message::{CommandFormMsg as C, Message, ServerFormMsg as S};

/// Label + input in one row.
fn field<'a>(label: &'a str, input: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    row![text(label).width(Length::Fixed(150.0)), input.into()]
        .spacing(8)
        .align_y(iced::Alignment::Center)
        .into()
}

fn input<'a>(
    placeholder: &'a str,
    value: &'a str,
    on: impl Fn(String) -> S + 'a,
) -> Element<'a, Message> {
    text_input(placeholder, value)
        .on_input(move |v| Message::ServerForm(on(v)))
        .into()
}

fn errors(list: &[String]) -> Column<'_, Message> {
    list.iter().fold(column![].spacing(2), |c, e| {
        c.push(text(e).style(text::danger))
    })
}

fn buttons<'a>(
    is_new: bool,
    confirm_delete: bool,
    save: Message,
    delete: Message,
    extra: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut r = row![].spacing(8).align_y(iced::Alignment::Center);
    if !is_new {
        let label = if confirm_delete {
            "Really delete?"
        } else {
            "Delete"
        };
        r = r.push(button(label).style(button::danger).on_press(delete));
    }
    r = r.push(iced::widget::space::horizontal());
    if let Some(extra) = extra {
        r = r.push(extra);
    }
    r.push(
        button("Cancel")
            .style(button::secondary)
            .on_press(Message::CloseDialog),
    )
    .push(button("Save").on_press(save))
    .into()
}

pub fn server<'a>(app: &'a App, f: &'a ServerForm) -> Element<'a, Message> {
    let title = if f.is_new {
        "Add server"
    } else {
        "Edit server"
    };
    let mut col = column![
        text(title).size(20),
        field("Name", input("web-01", &f.name, S::Name)),
        field(
            "Host",
            input("web-01.example.lan or 10.0.0.5", &f.host, S::Host)
        ),
        field("Port", input("22", &f.port, S::Port)),
        field("User", input("admin", &f.user, S::User)),
        field(
            "Login with",
            pick_list(AuthKind::ALL, Some(f.auth), |a| Message::ServerForm(
                S::Auth(a)
            ))
        ),
    ]
    .spacing(10);

    if f.auth == AuthKind::KeyFile {
        col = col.push(field(
            "Key file",
            input("~/.ssh/id_ed25519", &f.key_path, S::KeyPath),
        ));
    }
    if let Some(kind) = f.auth.secret() {
        let stored = !f.is_new && app.secrets.has_in_memory(f.id, kind);
        let placeholder = match (kind, stored) {
            (_, true) => "(known – leave empty to keep)",
            (SecretKind::KeyPassphrase, false) => "only if the key is encrypted",
            _ => "leave empty to be asked when needed",
        };
        col = col.push(field(
            kind.label(),
            text_input(placeholder, &f.secret)
                .secure(true)
                .on_input(|v| Message::ServerForm(S::Secret(v))),
        ));
    }
    col = col.push(field(
        "sudo password",
        text_input("leave empty to be asked when needed", &f.sudo_password)
            .secure(true)
            .on_input(|v| Message::ServerForm(S::SudoPassword(v))),
    ));
    if app.secrets.keyring_available() {
        col = col.push(
            checkbox(f.remember)
                .label("Remember passwords in the system keyring")
                .on_toggle(|v| Message::ServerForm(S::Remember(v))),
        );
    }
    col = col.push(field("Tags", input("prod, debian", &f.tags, S::Tags)));
    col = col.push(text("Tags group servers and limit which commands are offered.").size(12));

    col = col.push(test_result(&f.test));
    col = col.push(errors(&f.errors));

    let test = button("Test connection")
        .style(button::secondary)
        .on_press_maybe(
            (!matches!(f.test, TestState::Running)).then_some(Message::ServerForm(S::Test)),
        );
    col.push(buttons(
        f.is_new,
        f.confirm_delete,
        Message::ServerForm(S::Save),
        Message::ServerForm(S::Delete),
        Some(test.into()),
    ))
    .into()
}

fn test_result(state: &TestState) -> Element<'_, Message> {
    match state {
        TestState::Idle => column![].into(),
        TestState::Running => text("Connecting…").into(),
        TestState::Done(status) => match status {
            RunStatus::Success => text("✔ Connected and logged in.")
                .style(text::success)
                .into(),
            RunStatus::HostKeyUnknown { fingerprint, .. } => column![
                text("Unknown host key. Compare the fingerprint with the server's before trusting it:"),
                text(fingerprint.as_str()).font(Font::MONOSPACE),
                button("Trust and test again").on_press(Message::ServerForm(S::TrustKey)),
            ]
            .spacing(6)
            .into(),
            RunStatus::HostKeyChanged { fingerprint } => text(format!(
                "✖ HOST KEY CHANGED ({fingerprint}) – possible man-in-the-middle attack."
            ))
            .style(text::danger)
            .into(),
            RunStatus::NeedsSecret { kind } => {
                text(format!("⚠ {} needed – enter it above.", kind.label())).into()
            }
            RunStatus::SecretRejected { kind } => text(format!("✖ {} was rejected.", kind.label()))
                .style(text::danger)
                .into(),
            RunStatus::Failed { error: e } | RunStatus::AuthFailed { error: e } => {
                text(format!("✖ {e}")).style(text::danger).into()
            }
            other => text(format!("{other:?}")).into(),
        },
    }
}

pub fn command(f: &CommandForm) -> Element<'_, Message> {
    let title = if f.is_new {
        "Add command"
    } else {
        "Edit command"
    };
    let ti = |placeholder, value, on: fn(String) -> C| {
        text_input(placeholder, value).on_input(move |v| Message::CommandForm(on(v)))
    };
    column![
        text(title).size(20),
        field("Name", ti("Upgrade (apt)", &f.name, C::Name)),
        field(
            "Description",
            ti("optional", &f.description, C::Description)
        ),
        text("Script (runs in the login shell; use && to chain)"),
        text_editor(&f.script)
            .placeholder("apt-get update && apt-get -y upgrade")
            .font(Font::MONOSPACE)
            .height(Length::Fixed(120.0))
            .on_action(|a| Message::CommandForm(C::Script(a))),
        checkbox(f.sudo)
            .label("Run with sudo")
            .on_toggle(|v| Message::CommandForm(C::Sudo(v))),
        checkbox(f.confirm)
            .label("Ask for confirmation before running (upgrades, reboots)")
            .on_toggle(|v| Message::CommandForm(C::Confirm(v))),
        field(
            "Timeout (seconds)",
            ti("default from settings", &f.timeout, C::Timeout)
        ),
        field(
            "Only for tags",
            ti("empty = all servers", &f.only_tags, C::Tags)
        ),
        errors(&f.errors),
        buttons(
            f.is_new,
            f.confirm_delete,
            Message::CommandForm(C::Save),
            Message::CommandForm(C::Delete),
            None
        ),
    ]
    .spacing(10)
    .into()
}
