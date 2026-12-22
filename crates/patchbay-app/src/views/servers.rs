//! Sidebar: brand, search, tags, server list.

use iced::widget::{button, checkbox, column, container, row, text, text_input};
use iced::{Alignment, Element, Length, Theme};

use super::output::needs_attention;
use super::ui::{self, BOLD};
use crate::app::{App, RunPhase};
use crate::icons::{Icon, tinted};
use crate::message::Message;
use crate::style;
use patchbay_core::exec::RunStatus;

pub fn view(app: &App) -> Element<'_, Message> {
    let brand = row![
        container(tinted(Icon::Logo, 18.0, |t: &Theme| {
            t.extended_palette().primary.base.text
        }))
        .padding(6)
        .style(style::logo),
        column![
            text("Patchbay").size(16).font(BOLD),
            ui::muted("Server updates over SSH").size(11),
        ]
        .spacing(1),
        ui::hspace(),
        ui::icon_button(Icon::Settings, "Settings", Some(Message::OpenSettings)),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let search = text_input("Search servers…", &app.search)
        .on_input(Message::Search)
        .padding([8, 10])
        .size(14)
        .style(style::input);

    let servers = &app.config.servers;
    let selected = app.selected.len();
    let header = row![
        ui::section("Servers"),
        ui::muted(format!("{}", servers.len())),
        ui::hspace(),
        ui::icon_button(
            Icon::Import,
            "Import from ~/.ssh/config",
            Some(Message::ImportSshConfig)
        ),
        ui::icon_button(
            Icon::Plus,
            "Add server  (Ctrl+N)",
            Some(Message::EditServer(None))
        ),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let all = !servers.is_empty() && selected == servers.len();
    let selection = row![
        checkbox(all)
            .label(if selected == 0 {
                "Select all".to_string()
            } else {
                format!("{selected} selected")
            })
            .size(15)
            .text_size(13)
            .on_toggle(Message::SelectAll),
    ]
    .align_y(Alignment::Center);

    let mut col = column![brand, search].spacing(14);

    let tags = app.tags();
    if !tags.is_empty() {
        let mut chips = row![].spacing(6);
        for tag in tags {
            let on = servers
                .iter()
                .filter(|s| s.tags.iter().any(|t| t == tag))
                .all(|s| app.selected.contains(&s.id));
            chips = chips.push(
                button(text(tag).size(12))
                    .padding([3, 10])
                    .style(style::chip(on))
                    .on_press(Message::SelectTag(tag.to_string())),
            );
        }
        col = col.push(
            column![
                ui::section("Select by tag"),
                chips.wrap().vertical_spacing(6)
            ]
            .spacing(8),
        );
    }

    col = col.push(column![header, selection].spacing(4));

    let q = app.search.trim().to_lowercase();
    let mut list = column![].spacing(2);
    let mut shown = 0;
    for s in servers.iter().filter(|s| {
        q.is_empty()
            || s.name.to_lowercase().contains(&q)
            || s.host.to_lowercase().contains(&q)
            || s.tags.iter().any(|t| t.to_lowercase().contains(&q))
    }) {
        shown += 1;
        let id = s.id;
        let dot_color = status_color(app, id);
        let detail = format!(
            "{}@{}{}",
            s.user,
            s.host,
            if s.port == 22 {
                String::new()
            } else {
                format!(":{}", s.port)
            }
        );
        let detail = match s.jump_host.and_then(|j| app.server(j)) {
            Some(jump) => format!("{detail} via {}", jump.name),
            None => detail,
        };
        let mut info = column![
            text(&s.name).size(14).font(BOLD),
            ui::muted(detail).size(12),
        ]
        .spacing(1)
        .width(Length::Fill);
        if let Some(todo) = app.status.get(&id).and_then(super::overview::short) {
            info = info.push(text(todo).size(12).style(text::warning));
        }
        let row_content = row![
            checkbox(app.selected.contains(&id))
                .size(15)
                .on_toggle(move |on| Message::ServerToggled(id, on)),
            ui::status_dot(dot_color),
            info,
            ui::icon_button(
                Icon::Edit,
                "Edit server",
                Some(Message::EditServer(Some(id)))
            ),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        list = list.push(
            button(row_content)
                .padding([6, 8])
                .width(Length::Fill)
                .style(style::list_row(app.focused == Some(id)))
                .on_press(Message::ServerFocused(id)),
        );
    }
    if servers.is_empty() {
        list = list.push(
            container(
                column![
                    tinted(Icon::Server, 28.0, style::muted),
                    text("No servers yet").size(14).font(BOLD),
                    ui::muted("Add one, or import your ~/.ssh/config."),
                    row![
                        ui::labeled(
                            Icon::Plus,
                            "Add server",
                            style::secondary,
                            Some(Message::EditServer(None))
                        ),
                        ui::labeled(
                            Icon::Import,
                            "Import",
                            style::secondary,
                            Some(Message::ImportSshConfig)
                        ),
                    ]
                    .spacing(8)
                ]
                .spacing(8)
                .align_x(Alignment::Center),
            )
            .padding([24, 8])
            .center_x(Length::Fill),
        );
    } else if shown == 0 {
        list = list.push(container(ui::muted("No server matches the search.")).padding(10));
    }

    col = col.push(ui::vscroll(list).height(Length::Fill));
    col = col.push(footer(app));

    container(col.padding(16))
        .width(Length::Fixed(style::SIDEBAR_WIDTH))
        .height(Length::Fill)
        .style(style::sidebar)
        .into()
}

/// Bottom of the sidebar: running version, opens the changelog.
fn footer(app: &App) -> Element<'_, Message> {
    let version = button(
        row![
            tinted(Icon::History, 13.0, style::muted),
            text(format!(
                "Version {}",
                patchbay_core::update::current_version()
            ))
            .size(12)
            .style(style::muted_text),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([4, 8])
    .style(style::ghost)
    .on_press(Message::ShowChangelog);
    let mut r = row![
        iced::widget::tooltip(
            version,
            container(text("What's new").size(12))
                .padding([4, 8])
                .style(container::rounded_box),
            iced::widget::tooltip::Position::Top,
        ),
        ui::hspace(),
    ]
    .align_y(Alignment::Center);
    if let Some(a) = app.available.as_deref() {
        r = r.push(
            iced::widget::mouse_area(ui::badge(
                Some(Icon::Sparkles),
                format!("{} available", a.update.version),
                |t: &Theme| t.palette().primary,
            ))
            .on_press(Message::ShowUpdate)
            .interaction(iced::mouse::Interaction::Pointer),
        );
    }
    column![
        container(iced::widget::Space::new())
            .width(Length::Fill)
            .height(1)
            .style(|t: &Theme| container::Style {
                background: Some(style::line(t).into()),
                ..Default::default()
            }),
        r,
    ]
    .spacing(8)
    .into()
}

/// Dot colour from the server's state in the current job.
fn status_color(app: &App, server: uuid::Uuid) -> impl Fn(&Theme) -> iced::Color + 'static {
    #[derive(Clone, Copy)]
    enum S {
        None,
        Busy,
        Ok,
        Bad,
        Attention,
    }
    let s = match app.job.as_ref().and_then(|j| j.runs.get(&server)) {
        None => S::None,
        Some(r) if r.is_skipped() => S::None,
        Some(r) => match &r.phase {
            RunPhase::Queued | RunPhase::Connecting | RunPhase::Running | RunPhase::Restarting => {
                S::Busy
            }
            RunPhase::Done(RunStatus::Success, _) => S::Ok,
            RunPhase::Done(status, _) if needs_attention(status) => S::Attention,
            RunPhase::Done(..) => S::Bad,
        },
    };
    move |t: &Theme| {
        let p = t.palette();
        match s {
            S::None => style::alpha(style::muted(t), 0.45),
            S::Busy => p.primary,
            S::Ok => p.success,
            S::Bad => p.danger,
            S::Attention => p.warning,
        }
    }
}
