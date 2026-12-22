//! Right panel: current job – header with progress, tabs, summary or terminal.

use iced::widget::{
    button, column, container, progress_bar, row, scrollable, stack, text, text_editor,
};
use iced::{Alignment, Color, Element, Font, Length, Theme};
use patchbay_core::exec::RunStatus;

use super::ui::{self, BOLD};
use crate::app::{App, JobView, RunPhase, ServerRun, Tab};
use crate::icons::{Icon, tinted};
use crate::message::Message;
use crate::style;
use crate::terminal::{MENU_SIZE, RightClick, StderrHighlighter};
use uuid::Uuid;

pub fn view(app: &App) -> Element<'_, Message> {
    let mut pane = column![].spacing(12);

    if let Some(badge) = super::update::badge(app) {
        pane = pane.push(row![ui::hspace(), badge]);
    }

    if let Some(err) = &app.error {
        pane = pane.push(ui::banner(Icon::Alert, err.as_str(), |t: &Theme| {
            t.palette().danger
        }));
    }
    if let Some(notice) = &app.notice {
        pane = pane.push(ui::banner(Icon::Check, notice.as_str(), |t: &Theme| {
            t.palette().success
        }));
    }

    if app.job.is_some() && !app.config.servers.is_empty() {
        pane = pane.push(switch(app.overview));
    }
    let content: Element<'_, Message> = match &app.job {
        _ if app.show_overview() => super::overview::view(app),
        None => empty_state(),
        Some(job) => column![header(job), tabs(job), body(job, app.output_paused)]
            .spacing(12)
            .into(),
    };
    pane = pane.push(content);

    container(pane.padding([16, 18]))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|t: &Theme| container::Style {
            border: iced::Border {
                color: style::line(t),
                width: 0.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        })
        .into()
}

/// Server status | Output
fn switch<'a>(overview: bool) -> Element<'a, Message> {
    let tab = |label: &'a str, on: bool| {
        button(text(label).size(13))
            .padding([5, 12])
            .style(style::pill(overview == on))
            .on_press(Message::ShowOverview(on))
    };
    row![tab("Server status", true), tab("Output", false)]
        .spacing(2)
        .into()
}

fn empty_state<'a>() -> Element<'a, Message> {
    let hint = |keys: &'a str, what: &'a str| {
        row![
            container(text(keys).size(11).font(Font::MONOSPACE))
                .padding([2, 6])
                .style(style::neutral_badge),
            ui::muted(what),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
    };
    container(
        column![
            container(tinted(Icon::Terminal, 30.0, |t: &Theme| t
                .palette()
                .primary))
            .padding(14)
            .style(|t: &Theme| style::badge(t.palette().primary)(t)),
            text("Nothing running").size(18).font(BOLD),
            ui::muted("Pick a server on the left, then run a command.").size(13),
            column![
                hint("Ctrl+A", "select all servers"),
                hint("Ctrl+H", "history"),
                hint("Ctrl+N", "add a server"),
            ]
            .spacing(6),
            ui::labeled(
                Icon::History,
                "Open history",
                style::secondary,
                Some(Message::ShowHistory)
            ),
        ]
        .spacing(12)
        .align_x(Alignment::Center),
    )
    .center(Length::Fill)
    .into()
}

struct Counts {
    total: usize,
    done: usize,
    ok: usize,
    failed: usize,
}

fn counts(job: &JobView) -> Counts {
    let mut c = Counts {
        total: job.servers.len(),
        done: 0,
        ok: 0,
        failed: 0,
    };
    for r in job.runs.values() {
        if let RunPhase::Done(s, _) = &r.phase {
            c.done += 1;
            if *s == RunStatus::Success {
                c.ok += 1;
            } else {
                c.failed += 1;
            }
        }
    }
    c
}

fn header(job: &JobView) -> Element<'_, Message> {
    let c = counts(job);
    let when = job
        .started_at
        .with_timezone(&chrono::Local)
        .format(if job.from_history {
            "%Y-%m-%d %H:%M"
        } else {
            "%H:%M"
        });
    let subtitle = format!(
        "{} · {} {when}",
        match c.total {
            1 => format!("on {}", job.label(job.servers[0])),
            n => format!("on {n} servers"),
        },
        if job.from_history {
            "from history,"
        } else {
            "started"
        },
    );

    let action: Element<'_, Message> = if job.is_active() {
        if job.cancel.is_cancelled() {
            ui::badge(None, "Cancelling…", |t: &Theme| t.palette().warning)
        } else {
            ui::labeled_filled(
                Icon::Stop,
                "Cancel",
                style::danger,
                Some(Message::CancelJob),
            )
            .into()
        }
    } else if c.failed > 0 {
        ui::labeled(
            Icon::Rerun,
            "Re-run failed",
            style::secondary,
            Some(Message::RerunFailed),
        )
        .into()
    } else {
        row![].into()
    };

    let top = row![
        column![
            text(&job.command_name).size(18).font(BOLD),
            ui::muted(subtitle).size(13),
        ]
        .spacing(2)
        .width(Length::Fill),
        action,
        ui::icon_button(
            Icon::Copy,
            "Copy output  (Ctrl+Shift+C)",
            Some(Message::CopyOutput)
        ),
        ui::icon_button(
            Icon::Export,
            "Export as text  (Ctrl+E)",
            Some(Message::ExportOutput)
        ),
        ui::icon_button(
            Icon::History,
            "History  (Ctrl+H)",
            Some(Message::ShowHistory)
        ),
        ui::icon_button(
            Icon::Close,
            if job.is_active() {
                "Close (once it has finished)"
            } else {
                "Close"
            },
            (!job.is_active()).then_some(Message::CloseJob)
        ),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let legend = |color: fn(&Theme) -> Color, label: String| {
        row![ui::status_dot(color), ui::muted(label).size(12)]
            .spacing(6)
            .align_y(Alignment::Center)
    };
    let mut stats = row![ui::muted(format!("{} of {} done", c.done, c.total)).size(12)]
        .spacing(14)
        .align_y(Alignment::Center);
    stats = stats.push(legend(|t| t.palette().success, format!("{} ok", c.ok)));
    if c.failed > 0 {
        stats = stats.push(legend(
            |t| t.palette().danger,
            format!("{} not ok", c.failed),
        ));
    }

    let progress = progress_bar(0.0..=c.total as f32, c.done as f32)
        .girth(6)
        .style(style::progress);

    container(column![top, progress, stats].spacing(10))
        .padding(16)
        .style(style::card)
        .into()
}

fn tabs(job: &JobView) -> Element<'_, Message> {
    let tab = |content: Element<'static, Message>, t: Tab| {
        button(content)
            .padding([5, 12])
            .style(style::pill(job.tab == t))
            .on_press(Message::ShowTab(t))
    };
    let mut bar = row![].spacing(2).align_y(Alignment::Center);
    if job.is_broadcast() {
        bar = bar.push(tab(text("Summary").size(13).into(), Tab::Summary));
    }
    for &id in &job.servers {
        let color = phase_color(&job.runs[&id].phase);
        let label = row![
            ui::status_dot(color),
            text(job.label(id).to_string()).size(13)
        ]
        .spacing(7)
        .align_y(Alignment::Center);
        bar = bar.push(tab(label.into(), Tab::Server(id)));
    }
    container(
        scrollable(bar.padding(3))
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().width(4).scroller_width(4),
            ))
            .style(style::scrollbar),
    )
    .style(|t: &Theme| container::Style {
        background: Some(style::sunken(t).into()),
        border: iced::Border {
            radius: style::RADIUS.into(),
            color: style::line(t),
            width: 1.0,
        },
        ..Default::default()
    })
    .into()
}

pub fn phase_color(phase: &RunPhase) -> fn(&Theme) -> Color {
    match phase {
        RunPhase::Queued => |t| style::alpha(style::muted(t), 0.5),
        RunPhase::Connecting | RunPhase::Running | RunPhase::Restarting => |t| t.palette().primary,
        RunPhase::Done(RunStatus::Success, _) => |t| t.palette().success,
        RunPhase::Done(RunStatus::Skipped, _) => |t| style::alpha(style::muted(t), 0.5),
        RunPhase::Done(status, _) if needs_attention(status) => |t| t.palette().warning,
        RunPhase::Done(..) => |t| t.palette().danger,
    }
}

/// Not really a failure: the user has to do something, or stopped it.
pub fn needs_attention(status: &RunStatus) -> bool {
    matches!(
        status.problem(),
        RunStatus::HostKeyUnknown { .. }
            | RunStatus::NeedsSecret { .. }
            | RunStatus::SecretRejected { .. }
            | RunStatus::Cancelled
    )
}

fn body(job: &JobView, paused: bool) -> Element<'_, Message> {
    match job.tab {
        Tab::Summary => summary(job),
        Tab::Server(id) => match job.runs.get(&id) {
            Some(run) => terminal(id, run, paused),
            None => text("").into(),
        },
    }
}

fn summary(job: &JobView) -> Element<'_, Message> {
    let mut rows = column![].spacing(0);
    for (i, &id) in job.servers.iter().enumerate() {
        let run = &job.runs[&id];
        let took = match &run.phase {
            RunPhase::Done(_, d) if !d.is_zero() => format!("{:.1}s", d.as_secs_f32()),
            _ => String::new(),
        };
        let host = job
            .labels
            .get(&id)
            .map_or(String::new(), |(_, h)| h.clone());
        let line = row![
            ui::status_dot(phase_color(&run.phase)),
            column![
                text(job.label(id).to_string()).size(14).font(BOLD),
                ui::muted(host),
            ]
            .spacing(1)
            .width(Length::FillPortion(3)),
            container(status_badge(&run.phase)).width(Length::FillPortion(4)),
            ui::muted(took).width(Length::Fixed(60.0)),
            ui::text_button(
                "Output",
                style::ghost,
                Some(Message::ShowTab(Tab::Server(id)))
            ),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        rows = rows.push(container(line).padding([10, 14]).width(Length::Fill).style(
            move |t: &Theme| container::Style {
                border: iced::Border {
                    color: if i == 0 {
                        iced::Color::TRANSPARENT
                    } else {
                        style::line(t)
                    },
                    width: 0.0,
                    radius: 0.0.into(),
                },
                background: (i % 2 == 1).then(|| style::alpha(t.palette().text, 0.025).into()),
                ..Default::default()
            },
        ));
    }
    container(ui::vscroll(rows).height(Length::Fill))
        .padding([4, 0])
        .height(Length::Fill)
        .style(style::card)
        .into()
}

/// Status as a coloured pill with a short text.
pub fn status_badge(phase: &RunPhase) -> Element<'_, Message> {
    let warn = |t: &Theme| t.palette().warning;
    let bad = |t: &Theme| t.palette().danger;
    match phase {
        RunPhase::Queued => ui::badge(Some(Icon::Clock), "Waiting", style::muted),
        RunPhase::Connecting => ui::badge(None, "Connecting…", |t: &Theme| t.palette().primary),
        RunPhase::Running => ui::badge(None, "Running…", |t: &Theme| t.palette().primary),
        RunPhase::Restarting => ui::badge(Some(Icon::Rerun), "Restarting…", |t: &Theme| {
            t.palette().primary
        }),
        RunPhase::Done(status, _) => match status {
            RunStatus::Success => {
                ui::badge(Some(Icon::Check), "exit 0", |t: &Theme| t.palette().success)
            }
            RunStatus::ExitCode { code } => ui::badge(None, format!("exit {code}"), bad),
            RunStatus::TimedOut => ui::badge(Some(Icon::Clock), "timed out", bad),
            RunStatus::Cancelled => ui::badge(None, "cancelled", warn),
            RunStatus::Skipped => ui::badge(None, "skipped", style::muted),
            RunStatus::JumpHost { .. } => text(patchbay_core::history::describe(status))
                .size(12)
                .style(text::danger)
                .into(),
            RunStatus::Failed { error } | RunStatus::AuthFailed { error } => {
                text(error.as_str()).size(12).style(text::danger).into()
            }
            RunStatus::HostKeyChanged { .. } => {
                ui::badge(Some(Icon::Alert), "HOST KEY CHANGED", bad)
            }
            RunStatus::HostKeyUnknown { .. } => {
                ui::badge(Some(Icon::Shield), "host key not trusted", warn)
            }
            RunStatus::NeedsSecret { kind } => {
                ui::badge(Some(Icon::Lock), format!("{} needed", kind.label()), warn)
            }
            RunStatus::SecretRejected { kind } => {
                ui::badge(Some(Icon::Lock), format!("{} rejected", kind.label()), bad)
            }
        },
    }
}

/// Long explanation shown above the output for some statuses.
fn status_detail(phase: &RunPhase) -> Option<String> {
    match phase {
        RunPhase::Done(RunStatus::HostKeyChanged { fingerprint }, _) => Some(format!(
            "The host key changed ({fingerprint}). This can be a man-in-the-middle attack, \
             so the connection was refused. If the server was reinstalled, remove its old \
             entry from known_hosts."
        )),
        RunPhase::Done(RunStatus::Failed { error } | RunStatus::AuthFailed { error }, _) => {
            Some(error.clone())
        }
        RunPhase::Done(status @ RunStatus::JumpHost { .. }, _) => {
            Some(patchbay_core::history::describe(status))
        }
        RunPhase::Done(RunStatus::Skipped, _) => {
            Some("Not started, because the command failed on another server before.".into())
        }
        _ => None,
    }
}

fn terminal(server: Uuid, run: &ServerRun, paused: bool) -> Element<'_, Message> {
    let mut lines = column![].spacing(4).padding([12, 14]);
    if run.dropped > 0 {
        lines = lines.push(
            text(format!("… {} earlier lines dropped", run.dropped))
                .font(Font::MONOSPACE)
                .size(12)
                .style(style::terminal_dim),
        );
    }
    if run.lines.is_empty() {
        lines = lines.push(
            text(match run.phase {
                RunPhase::Queued => "Waiting for a free slot…",
                RunPhase::Connecting => "Connecting…",
                RunPhase::Running => "Running…",
                RunPhase::Restarting => "Restarting…",
                RunPhase::Done(..) => "(no output)",
            })
            .font(Font::MONOSPACE)
            .size(13)
            .style(style::terminal_dim),
        );
    } else {
        // Read-only editor: text can be selected and copied (Ctrl+C), not changed.
        lines = lines.push(
            text_editor(&run.text.content)
                .on_action(move |a| Message::TerminalAction(server, a))
                .font(Font::MONOSPACE)
                .size(13)
                .padding(0)
                .style(style::terminal_text)
                .highlight_with::<StderrHighlighter>(run.text.stderr.clone(), |_, _| {
                    iced::advanced::text::highlighter::Format {
                        color: Some(style::TERMINAL_STDERR),
                        font: None,
                    }
                }),
        );
    }

    let toolbar = row![
        status_badge(&run.phase),
        ui::hspace(),
        ui::muted("Select text to copy part of it").size(12),
        ui::labeled(
            Icon::Copy,
            "Copy all",
            style::secondary,
            (!run.lines.is_empty()).then_some(Message::CopyOutput),
        )
        .padding([4, 10]),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let mut col = column![toolbar].spacing(10);
    if let Some(detail) = status_detail(&run.phase) {
        col = col.push(ui::banner(Icon::Alert, detail, |t: &Theme| {
            t.palette().danger
        }));
    }
    let scroll = RightClick::new(
        container(
            scrollable(lines.width(Length::Fill))
                .id(crate::app::terminal_id())
                .on_scroll(Message::TerminalScrolled)
                .direction(scrollable::Direction::Vertical(
                    scrollable::Scrollbar::new()
                        .width(6)
                        .scroller_width(6)
                        .margin(3),
                ))
                .style(style::terminal_scrollbar)
                .height(Length::Fill)
                .width(Length::Fill),
        )
        .height(Length::Fill)
        .style(style::terminal),
        Message::TerminalMenu,
    );

    // While the user reads older output, offer a way back to the live end.
    let terminal: Element<'_, Message> = if paused {
        stack![
            scroll,
            container(ui::labeled_filled(
                Icon::ArrowDown,
                "Follow output",
                style::primary,
                Some(Message::FollowOutput),
            ))
            .align_right(Length::Fill)
            .align_bottom(Length::Fill)
            .padding([14, 22]),
        ]
        .into()
    } else {
        scroll.into()
    };
    col.push(terminal).into()
}

/// The terminal's right-click menu on top of the whole window; a click anywhere else
/// closes it.
pub fn with_context_menu<'a>(
    app: &'a App,
    base: impl Into<Element<'a, Message>>,
    at: iced::Point,
) -> Element<'a, Message> {
    let has_selection = app.shown_run().is_some_and(|r| r.text.has_selection());
    let has_output = app.shown_run().is_some_and(|r| !r.lines.is_empty());
    let item = |i: Icon, label: &'a str, keys: &'a str, on: Option<Message>| {
        button(
            row![
                crate::icons::icon(i, 14.0),
                text(label).size(13).width(Length::Fill),
                ui::muted(keys).size(11),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([6, 10])
        .width(Length::Fill)
        .style(style::ghost)
        .on_press_maybe(on)
    };
    let menu = container(
        column![
            item(
                Icon::Copy,
                "Copy",
                "Ctrl+C",
                has_selection.then_some(Message::CopySelection)
            ),
            item(
                Icon::Copy,
                "Copy all",
                "Ctrl+Shift+C",
                has_output.then_some(Message::CopyOutput)
            ),
        ]
        .spacing(2),
    )
    .padding(4)
    .width(MENU_SIZE.width)
    .style(style::dialog);

    let dismiss = iced::widget::mouse_area(
        container(iced::widget::Space::new())
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .on_press(Message::CloseTerminalMenu)
    .on_right_press(Message::CloseTerminalMenu);
    let placed = container(iced::widget::opaque(menu)).padding(iced::Padding {
        top: at.y,
        left: at.x,
        ..iced::Padding::ZERO
    });
    stack![base.into(), dismiss, placed].into()
}
