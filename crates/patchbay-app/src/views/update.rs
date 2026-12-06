//! "Update available" dialog and the badge in the top-right corner.

use iced::widget::{button, column, container, markdown, progress_bar, row, text};
use iced::{Alignment, Color, Element, Length, Theme};
use patchbay_core::update::{Install, current_version};

use super::dialog::frame;
use super::ui::{self, BOLD};
use crate::app::App;
use crate::icons::{Icon, tinted};
use crate::message::Message;
use crate::style;
use crate::update::{Available, Phase, percent};

/// Colourful pill that opens the update dialog; `None` while there's no update.
pub fn badge(app: &App) -> Option<Element<'_, Message>> {
    let a = app.available.as_deref()?;
    let icon = match a.phase {
        Phase::Failed(_) => Icon::Alert,
        Phase::Ready => Icon::Sparkles,
        _ => Icon::Download,
    };
    Some(
        iced::widget::tooltip(
            button(
                row![
                    tinted(icon, 14.0, |_| Color::WHITE),
                    text(a.badge_label()).size(13).font(BOLD),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([6, 14])
            .style(style::update_badge)
            .on_press(Message::ShowUpdate),
            container(text("A new version of Patchbay is available").size(12))
                .padding([4, 8])
                .style(container::rounded_box),
            iced::widget::tooltip::Position::Bottom,
        )
        .into(),
    )
}

pub fn view<'a>(app: &'a App, a: &'a Available) -> Element<'a, Message> {
    let theme = app.theme();
    let mut md = markdown::Settings::with_text_size(14, &theme);
    md.h1_size = 17.0.into();
    md.h2_size = 16.0.into();
    md.h3_size = 15.0.into();
    md.h4_size = 14.0.into();
    md.spacing = 10.0.into();

    let mut notes = column![].spacing(18);
    for n in &a.notes {
        let mut head = row![text(format!("Version {}", n.version)).size(15).font(BOLD)]
            .spacing(8)
            .align_y(Alignment::Center);
        if let Some(date) = &n.date {
            head = head.push(ui::muted(date.as_str()).size(12));
        }
        notes = notes
            .push(column![head, markdown::view(&n.items, md).map(Message::OpenUrl)].spacing(8));
    }
    let notes = container(ui::vscroll(notes.padding([2, 4])).height(Length::Shrink))
        .padding([12, 14])
        .max_height(340)
        .width(Length::Fill)
        .style(style::card);

    let intro = column![
        row![
            text(format!("Patchbay {}", a.update.version))
                .size(22)
                .font(BOLD),
            ui::badge(Some(Icon::Sparkles), "New", |t: &Theme| t.palette().primary),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
        ui::muted(format!(
            "You have version {}. {}",
            current_version(),
            match &app.install {
                Install::Manual => "This copy can't update itself.".to_string(),
                i => format!("Updates via the {}.", i.label()),
            }
        ))
        .size(13),
    ]
    .spacing(4);

    let mut body = column![intro, column![ui::section("What's new"), notes].spacing(8)].spacing(16);

    match &a.phase {
        Phase::Ready if a.update.asset.is_none() => {
            let why = match app.install {
                Install::Manual => {
                    "Portable and self-built copies are updated by hand: download the new \
                     version from the release page."
                }
                _ => {
                    "The release has no package for this system. Download it from the release page."
                }
            };
            body = body.push(ui::banner(Icon::Download, why, |t: &Theme| {
                t.palette().primary
            }));
        }
        Phase::Ready if app.is_busy() => {
            body = body.push(ui::banner(
                Icon::Clock,
                "A command is still running. Update when it has finished.",
                |t: &Theme| t.palette().warning,
            ));
        }
        Phase::Ready => {}
        Phase::Downloading { done, total } => {
            let mb = |b: u64| b as f32 / 1_048_576.0;
            let size = match total {
                Some(t) => format!("{:.1} of {:.1} MB", mb(*done), mb(*t)),
                None => format!("{:.1} MB", mb(*done)),
            };
            body = body.push(
                column![
                    row![
                        text("Downloading…").size(13).font(BOLD),
                        ui::hspace(),
                        ui::muted(size).size(12)
                    ],
                    progress_bar(0.0..=100.0, percent(*done, *total).unwrap_or(0) as f32)
                        .girth(6)
                        .style(style::progress),
                ]
                .spacing(6),
            );
        }
        Phase::Installing => {
            let hint = match app.install {
                Install::Deb | Install::Rpm => {
                    "Installing… Enter your password if the system asks for it. \
                     Patchbay restarts when it's done."
                }
                Install::Msi { .. } => "Starting the installer… Patchbay closes and restarts.",
                _ => "Installing… Patchbay restarts when it's done.",
            };
            body = body.push(ui::banner(Icon::Download, hint, |t: &Theme| {
                t.palette().primary
            }));
        }
        Phase::Failed(e) => {
            body = body.push(ui::banner(
                Icon::Alert,
                format!("Update failed: {e}"),
                |t: &Theme| t.palette().danger,
            ));
        }
    }

    let page = Message::OpenUrl(a.update.page.clone());
    let main: Element<'_, Message> = if a.update.asset.is_none() {
        ui::labeled_filled(
            Icon::Download,
            "Open download page",
            style::primary,
            Some(page.clone()),
        )
        .into()
    } else {
        let label = match a.phase {
            Phase::Failed(_) => "Try again",
            _ => "Update now",
        };
        let ready = !a.in_progress() && !app.is_busy();
        ui::labeled_filled(
            Icon::Download,
            label,
            style::primary,
            ready.then_some(Message::InstallUpdate),
        )
        .into()
    };
    let later = if a.phase == Phase::Installing {
        None
    } else {
        Some(Message::CloseDialog)
    };
    let footer = row![
        ui::text_button("Release page", style::ghost, Some(page)),
        ui::hspace(),
        ui::text_button(
            if a.in_progress() { "Hide" } else { "Later" },
            style::secondary,
            later
        ),
        main,
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    frame(Icon::Sparkles, "Update available", body, footer, 620.0)
}
