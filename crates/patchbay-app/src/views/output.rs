use iced::widget::{column, container, scrollable, text};
use iced::{Element, Font, Length};
use patchbay_core::exec::RunStatus;
use patchbay_core::ssh::OutputLine;

use crate::app::{App, RunPhase};
use crate::message::Message;

/// Right pane: live output of the current run.
pub fn view(app: &App) -> Element<'_, Message> {
    let mut pane = column![text("Output").size(20)].spacing(6);

    if let Some(err) = &app.error {
        pane = pane.push(text(err).style(text::danger));
    }

    let Some(run) = &app.run else {
        pane = pane.push(text("Pick a server and a command to run it."));
        return pane.width(Length::FillPortion(5)).into();
    };

    let server = app.server(run.server).map_or("?", |s| s.name.as_str());
    let command = app.command(run.command).map_or("?", |c| c.name.as_str());
    pane = pane.push(text(format!("{command} on {server}")).size(15));

    let status = match &run.phase {
        RunPhase::Connecting => text("Connecting…"),
        RunPhase::Running => text("Running…"),
        RunPhase::Done(status, took) => {
            let took = format!("{:.1}s", took.as_secs_f32());
            match status {
                RunStatus::Success => text(format!("✔ exit 0 · {took}")).style(text::success),
                RunStatus::ExitCode(n) => text(format!("✖ exit {n} · {took}")).style(text::danger),
                RunStatus::TimedOut => text(format!("✖ timed out · {took}")).style(text::danger),
                RunStatus::Cancelled => text("cancelled"),
                RunStatus::Failed(e) | RunStatus::AuthFailed(e) => {
                    text(format!("✖ {e}")).style(text::danger)
                }
                RunStatus::HostKeyChanged { fingerprint } => text(format!(
                    "✖ HOST KEY CHANGED ({fingerprint}). Possible man-in-the-middle attack – \
                     connection refused. If the server was reinstalled, remove its old entry \
                     from known_hosts."
                ))
                .style(text::danger),
                RunStatus::HostKeyUnknown { .. } => text("Waiting for host key approval"),
                RunStatus::NeedsSecret(_) => text("Waiting for credentials"),
            }
        }
    };
    pane = pane.push(status);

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
    pane = pane.push(container(log).style(container::bordered_box));

    pane.width(Length::FillPortion(5)).into()
}
