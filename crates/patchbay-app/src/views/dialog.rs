use iced::widget::{button, center, column, container, opaque, row, stack, text, text_input};
use iced::{Color, Element, Font, Length};
use patchbay_core::SecretKind;

use crate::app::{App, Dialog};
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
    let name = |id| app.server(id).map_or("?", |s| s.name.as_str());
    let cancel = button("Cancel")
        .style(button::secondary)
        .on_press(Message::CloseDialog);

    let body: Element<'a, Message> = match dialog {
        Dialog::Confirm { server, command } => {
            let cmd = app.command(*command);
            column![
                text("Run this command?").size(20),
                text(format!(
                    "{} on {}",
                    cmd.map_or("?", |c| c.name.as_str()),
                    name(*server)
                )),
                text(cmd.map_or("", |c| c.script.as_str()))
                    .font(Font::MONOSPACE)
                    .size(13),
                row![
                    cancel,
                    button("Run")
                        .style(button::danger)
                        .on_press(Message::ConfirmRun)
                ]
                .spacing(8),
            ]
            .spacing(12)
            .into()
        }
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
                     fingerprint with the one on the server (`ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub`) \
                     before trusting it.",
                    name(*server)
                )),
                text(fingerprint.as_str()).font(Font::MONOSPACE),
                row![
                    cancel,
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
            ..
        } => {
            let what = match kind {
                SecretKind::Password => "Password",
                SecretKind::KeyPassphrase => "Key passphrase",
            };
            let mut col =
                column![text(format!("{what} for {}", name(*server))).size(20)].spacing(12);
            if *retry {
                col = col.push(text("The last one was rejected.").style(text::danger));
            }
            col.push(
                text_input(what, input)
                    .secure(true)
                    .on_input(Message::SecretChanged)
                    .on_submit(Message::SubmitSecret),
            )
            .push(text("Kept in memory until Patchbay is closed.").size(12))
            .push(row![cancel, button("Connect").on_press(Message::SubmitSecret)].spacing(8))
            .into()
        }
    };
    container(body)
        .padding(20)
        .max_width(520)
        .width(Length::Shrink)
        .style(container::rounded_box)
        .into()
}
