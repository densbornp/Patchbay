use iced::widget::{Text, button, column, container, row, scrollable, text};
use iced::{Element, Font, Length};
use patchbay_core::exec::RunStatus;
use patchbay_core::ssh::OutputLine;

use crate::app::{App, JobView, RunPhase, ServerRun, Tab};
use crate::message::Message;

/// Right pane: summary + per-server output of the current job.
pub fn view(app: &App) -> Element<'_, Message> {
    let has_job = app.job.is_some();
    let mut title = row![text("Output").size(20).width(Length::Fill)]
        .spacing(6)
        .align_y(iced::Alignment::Center);
    if has_job {
        title = title
            .push(small_button("Copy", Message::CopyOutput))
            .push(small_button("Export…", Message::ExportOutput));
    }
    title = title.push(small_button("History", Message::ShowHistory));
    let mut pane = column![title].spacing(6);

    if let Some(err) = &app.error {
        pane = pane.push(text(err).style(text::danger));
    }
    if let Some(notice) = &app.notice {
        pane = pane.push(text(notice).style(text::success));
    }

    let Some(job) = &app.job else {
        pane = pane.push(text(
            "Pick a server (or tick several) and a command to run it.",
        ));
        return pane.width(Length::FillPortion(5)).into();
    };

    if job.from_history {
        let when = job
            .started_at
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M:%S");
        pane = pane.push(text(format!("From history · run at {when}")).size(12));
    }
    pane = pane.push(header(job, &job.command_name));
    pane = pane.push(tabs(job));
    pane = pane.push(match job.tab {
        Tab::Summary => summary(job),
        Tab::Server(id) => match job.runs.get(&id) {
            Some(run) => server_output(run),
            None => text("").into(),
        },
    });
    pane.width(Length::FillPortion(5)).into()
}

fn header<'a>(job: &'a JobView, command: &'a str) -> Element<'a, Message> {
    let total = job.servers.len();
    let done: Vec<&RunStatus> = job
        .runs
        .values()
        .filter_map(|r| match &r.phase {
            RunPhase::Done(s, _) => Some(s),
            _ => None,
        })
        .collect();
    let ok = done.iter().filter(|s| ***s == RunStatus::Success).count();
    let failed = done.len() - ok;
    let progress = format!(
        "{command} · {}/{total} done · {ok} ok{}",
        done.len(),
        if failed > 0 {
            format!(" · {failed} not ok")
        } else {
            String::new()
        }
    );

    let action: Element<'_, Message> = if job.is_active() {
        if job.cancel.is_cancelled() {
            text("Cancelling…").into()
        } else {
            button("Cancel")
                .style(button::danger)
                .on_press(Message::CancelJob)
                .into()
        }
    } else if failed > 0 {
        button(text(format!("Re-run on {failed} unsuccessful")))
            .on_press(Message::RerunFailed)
            .into()
    } else {
        text("").into()
    };
    row![text(progress).size(15).width(Length::Fill), action]
        .spacing(8)
        .align_y(iced::Alignment::Center)
        .into()
}

fn tabs(job: &JobView) -> Element<'_, Message> {
    let tab = |label: String, t: Tab| {
        button(text(label).size(13))
            .style(if job.tab == t {
                button::primary
            } else {
                button::secondary
            })
            .on_press(Message::ShowTab(t))
    };
    let mut bar = row![].spacing(4);
    if job.is_broadcast() {
        bar = bar.push(tab("Summary".into(), Tab::Summary));
    }
    for &id in &job.servers {
        let icon = icon(&job.runs[&id].phase);
        bar = bar.push(tab(format!("{icon} {}", job.label(id)), Tab::Server(id)));
    }
    scrollable(bar)
        .direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::new(),
        ))
        .into()
}

fn icon(phase: &RunPhase) -> &'static str {
    match phase {
        RunPhase::Queued => "…",
        RunPhase::Connecting | RunPhase::Running => "⟳",
        RunPhase::Done(RunStatus::Success, _) => "✔",
        RunPhase::Done(
            RunStatus::HostKeyUnknown { .. }
            | RunStatus::NeedsSecret { kind: _ }
            | RunStatus::SecretRejected { kind: _ }
            | RunStatus::Cancelled,
            _,
        ) => "⚠",
        RunPhase::Done(..) => "✖",
    }
}

fn summary(job: &JobView) -> Element<'_, Message> {
    let mut rows = column![].spacing(4);
    for &id in &job.servers {
        let run = &job.runs[&id];
        let took = match &run.phase {
            RunPhase::Done(_, d) if !d.is_zero() => format!("{:.1}s", d.as_secs_f32()),
            _ => String::new(),
        };
        rows = rows.push(
            row![
                button(text(job.label(id)))
                    .style(button::text)
                    .on_press(Message::ShowTab(Tab::Server(id)))
                    .width(Length::FillPortion(2)),
                status_text(&run.phase).width(Length::FillPortion(5)),
                text(took).width(Length::FillPortion(1)),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center),
        );
    }
    container(scrollable(rows.padding(6)).height(Length::Fill))
        .style(container::bordered_box)
        .into()
}

fn status_text(phase: &RunPhase) -> Text<'_> {
    match phase {
        RunPhase::Queued => text("waiting for a free slot"),
        RunPhase::Connecting => text("connecting…"),
        RunPhase::Running => text("running…"),
        RunPhase::Done(status, took) => {
            let took = format!("{:.1}s", took.as_secs_f32());
            match status {
                RunStatus::Success => text(format!("✔ exit 0 · {took}")).style(text::success),
                RunStatus::ExitCode { code: n } => text(format!("✖ exit {n}")).style(text::danger),
                RunStatus::TimedOut => text("✖ timed out").style(text::danger),
                RunStatus::Cancelled => text("cancelled"),
                RunStatus::Failed { error: e } | RunStatus::AuthFailed { error: e } => {
                    text(format!("✖ {e}")).style(text::danger)
                }
                RunStatus::HostKeyChanged { fingerprint } => text(format!(
                    "✖ HOST KEY CHANGED ({fingerprint}). Possible man-in-the-middle attack – \
                     connection refused. If the server was reinstalled, remove its old entry \
                     from known_hosts."
                ))
                .style(text::danger),
                RunStatus::HostKeyUnknown { .. } => text("⚠ host key not trusted"),
                RunStatus::NeedsSecret { kind } => text(format!("⚠ {} needed", kind.label())),
                RunStatus::SecretRejected { kind } => {
                    text(format!("⚠ {} was rejected", kind.label())).style(text::danger)
                }
            }
        }
    }
}

fn server_output(run: &ServerRun) -> Element<'_, Message> {
    let mut lines = column![].spacing(0);
    if run.dropped > 0 {
        lines = lines.push(text(format!("… {} earlier lines dropped", run.dropped)).size(12));
    }
    for line in &run.lines {
        lines = lines.push(match line {
            OutputLine::Stdout(s) => text(s).font(Font::MONOSPACE).size(13),
            OutputLine::Stderr(s) => text(s).font(Font::MONOSPACE).size(13).style(text::danger),
        });
    }
    let log = scrollable(lines.padding(6).width(Length::Fill))
        .anchor_bottom()
        .height(Length::Fill)
        .width(Length::Fill);
    column![
        status_text(&run.phase),
        container(log).style(container::bordered_box)
    ]
    .spacing(6)
    .into()
}

fn small_button(label: &str, message: Message) -> iced::widget::Button<'_, Message> {
    button(text(label).size(13))
        .style(button::secondary)
        .padding([3, 10])
        .on_press(message)
}
