//! Right panel: every server with its pending updates, from the last check.

use iced::widget::{checkbox, column, container, row, text};
use iced::{Alignment, Element, Length, Theme};
use patchbay_core::exec::RunStatus;
use patchbay_core::status::ServerStatus;

use super::output::{phase_color, status_badge};
use super::ui::{self, BOLD};
use crate::app::{App, RunPhase, Tab};
use crate::icons::Icon;
use crate::message::Message;
use crate::style;
use patchbay_core::config::Server;

pub fn view(app: &App) -> Element<'_, Message> {
    column![header(app), table(app)].spacing(12).into()
}

fn header(app: &App) -> Element<'_, Message> {
    let updates = app.servers_where(ServerStatus::needs_updates).len();
    let restarts = app.servers_where(ServerStatus::needs_restart).len();
    let total = app.config.servers.len();
    let unknown = total - app.servers_where(|s| !s.outdated).len();
    let checking = app.checking().is_some_and(|j| j.is_active());

    let mut parts = vec![];
    if updates > 0 {
        parts.push(format!("{updates} of {total} need updates"));
    }
    if restarts > 0 {
        parts.push(format!("{restarts} to restart"));
    }
    if unknown > 0 {
        parts.push(format!("{unknown} to check"));
    }
    let summary = if checking {
        "Checking for updates…".to_string()
    } else if parts.is_empty() {
        "Everything is up to date".to_string()
    } else {
        parts.join(" · ")
    };

    let check = if checking {
        ui::labeled_filled(
            Icon::Stop,
            "Cancel",
            style::danger,
            app.job
                .as_ref()
                .is_some_and(|j| !j.cancel.is_cancelled())
                .then_some(Message::CancelJob),
        )
    } else {
        let label = match app.selected.len() {
            0 => "Check all".to_string(),
            n => format!("Check {n} selected"),
        };
        ui::labeled_filled(
            Icon::Rerun,
            label,
            style::primary,
            (!app.is_busy()).then_some(Message::CheckServers),
        )
    };
    let top = row![
        column![
            text("Server status").size(18).font(BOLD),
            ui::muted(summary).size(13),
        ]
        .spacing(2)
        .width(Length::Fill),
        check,
        ui::icon_button(
            Icon::History,
            "History  (Ctrl+H)",
            Some(Message::ShowHistory)
        ),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let mut card = column![top].spacing(12);
    if updates > 0 || restarts > 0 {
        let mut actions = row![].spacing(8);
        if updates > 0 {
            actions = actions.push(ui::text_button(
                format!("Select {updates} with updates"),
                style::secondary,
                Some(Message::SelectNeedingUpdates),
            ));
        }
        if restarts > 0 {
            actions = actions.push(ui::text_button(
                format!("Restart {restarts}…"),
                style::secondary,
                (!app.is_busy()).then_some(Message::RestartNeeded),
            ));
        }
        card = card.push(actions);
    }
    container(card).padding(16).style(style::card).into()
}

fn table(app: &App) -> Element<'_, Message> {
    let mut rows = column![];
    for (i, s) in app.config.servers.iter().enumerate() {
        rows = rows.push(
            container(server_row(app, s))
                .padding([10, 14])
                .width(Length::Fill)
                .style(move |t: &Theme| container::Style {
                    background: (i % 2 == 1).then(|| style::alpha(t.palette().text, 0.025).into()),
                    ..Default::default()
                }),
        );
    }
    container(ui::vscroll(rows).height(Length::Fill))
        .padding([4, 0])
        .height(Length::Fill)
        .style(style::card)
        .into()
}

fn server_row<'a>(app: &'a App, s: &'a Server) -> Element<'a, Message> {
    let id = s.id;
    let status = app.status.get(&id);
    let mut info = column![text(&s.name).size(14).font(BOLD)]
        .spacing(1)
        .width(Length::FillPortion(5));
    info = match status {
        Some(st) => info
            .push(ui::muted(&st.os))
            .push(ui::muted(format!("Checked {}", when(st.checked_at)))),
        None => info.push(ui::muted(&s.host)),
    };

    let phase = app
        .checking()
        .and_then(|j| j.runs.get(&id))
        .map(|r| &r.phase);
    let mut badges = row![].spacing(6);
    match phase {
        // Being checked, or the last check failed: that's more relevant than old numbers.
        Some(RunPhase::Queued | RunPhase::Connecting) => {
            badges = badges.push(status_badge(phase.expect("matched")));
        }
        Some(p) if !p.is_done() => {
            badges = badges.push(ui::badge(None, "Checking…", |t: &Theme| {
                t.palette().primary
            }));
        }
        Some(p @ RunPhase::Done(st, _)) if *st != RunStatus::Success => {
            badges = badges.push(match st {
                RunStatus::ExitCode { .. } => {
                    ui::badge(Some(Icon::Alert), "Check failed", |t: &Theme| {
                        t.palette().danger
                    })
                }
                _ => status_badge(p),
            });
        }
        _ => {
            for b in status_badges(status) {
                badges = badges.push(b);
            }
        }
    }

    let mut line = row![
        checkbox(app.selected.contains(&id))
            .size(15)
            .on_toggle(move |on| Message::ServerToggled(id, on)),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    if let Some(p) = phase {
        line = line.push(ui::status_dot(phase_color(p)));
    }
    line = line
        .push(info)
        .push(container(badges.wrap().vertical_spacing(4)).width(Length::FillPortion(5)));
    if phase.is_some() {
        line = line.push(ui::text_button(
            "Output",
            style::ghost,
            Some(Message::ShowTab(Tab::Server(id))),
        ));
    }
    line.into()
}

fn status_badges<'a>(status: Option<&ServerStatus>) -> Vec<Element<'a, Message>> {
    let Some(s) = status else {
        return vec![ui::badge(None, "Not checked yet", style::muted)];
    };
    if s.outdated {
        return vec![ui::badge(None, "Changed since, check again", style::muted)];
    }
    let mut badges = vec![];
    if s.updates == 0 {
        badges.push(ui::badge(Some(Icon::Check), "Up to date", |t: &Theme| {
            t.palette().success
        }));
    } else {
        badges.push(ui::badge(
            Some(Icon::Download),
            updates_text(s.updates),
            |t: &Theme| t.palette().warning,
        ));
    }
    if s.security > 0 {
        badges.push(ui::badge(
            Some(Icon::Shield),
            format!("{} security", s.security),
            |t: &Theme| t.palette().danger,
        ));
    }
    if s.restart {
        badges.push(ui::badge(
            Some(Icon::Rerun),
            "Restart needed",
            |t: &Theme| t.palette().primary,
        ));
    }
    badges
}

fn updates_text(n: u32) -> String {
    match n {
        1 => "1 update".into(),
        n => format!("{n} updates"),
    }
}

/// One line for the sidebar, if there is something to do on the server.
pub fn short(s: &ServerStatus) -> Option<String> {
    let mut parts = vec![];
    if s.needs_updates() {
        parts.push(updates_text(s.updates));
    }
    if s.needs_restart() {
        parts.push("restart needed".into());
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// "14:05" today, "21 Dec, 14:05" otherwise.
fn when(at: chrono::DateTime<chrono::Utc>) -> String {
    let at = at.with_timezone(&chrono::Local);
    let format = if at.date_naive() == chrono::Local::now().date_naive() {
        "%H:%M"
    } else {
        "%-d %b, %H:%M"
    };
    at.format(format).to_string()
}
