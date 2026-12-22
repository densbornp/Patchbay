use iced::widget::{Space, button, column, container, pick_list, row, text, text_input};
use iced::{Alignment, Element, Length, Theme};

use super::dialog::{fit_window, frame, scroll_body};
use super::ui::{self, BOLD};
use crate::app::App;
use crate::forms::SettingsForm;
use crate::icons::{Icon, tinted};
use crate::message::{Message, SettingsMsg as M};
use crate::schedule::{INTERVALS, Interval};
use crate::style;
use crate::theme::{self, ThemeOption};

pub fn view<'a>(app: &'a App, f: &'a SettingsForm) -> Element<'a, Message> {
    fit_window(move |height| dialog(app, f, height))
}

fn dialog<'a>(app: &'a App, f: &'a SettingsForm, height: f32) -> Element<'a, Message> {
    let a = &app.config.appearance;
    let current = ThemeOption {
        id: a.theme.clone(),
    };

    let theme_pick = pick_list(theme::options(), Some(current), |o| {
        Message::Settings(M::Theme(o.id))
    })
    .padding([8, 10])
    .text_size(14)
    .style(style::pick_list)
    .menu_style(style::menu)
    .width(Length::Fill);

    let mut swatches = row![swatch_default(a.accent.is_none())].spacing(8);
    for (id, label, color) in theme::ACCENTS {
        let selected = a.accent.as_deref() == Some(id);
        let b = button(if selected {
            Element::from(tinted(Icon::Check, 14.0, |_| iced::Color::WHITE))
        } else {
            Space::new().width(14).height(14).into()
        })
        .padding(6)
        .style(style::swatch(*color, selected))
        .on_press(Message::Settings(M::Accent(Some(id.to_string()))));
        swatches = swatches.push(iced::widget::tooltip(
            b,
            container(text(*label).size(12))
                .padding([4, 8])
                .style(container::rounded_box),
            iced::widget::tooltip::Position::Bottom,
        ));
    }

    let mut scales = row![].spacing(2);
    for (label, factor) in theme::SCALES {
        let on = (a.scale - factor).abs() < 0.01;
        scales = scales.push(
            button(text(*label).size(13))
                .padding([5, 14])
                .style(style::pill(on))
                .on_press(Message::Settings(M::Scale(*factor))),
        );
    }
    let scales = container(scales.padding(3)).style(|t: &Theme| container::Style {
        background: Some(style::sunken(t).into()),
        border: iced::Border {
            radius: style::RADIUS.into(),
            color: style::line(t),
            width: 1.0,
        },
        ..Default::default()
    });

    let num = |placeholder: &'a str, value: &'a str, on: fn(String) -> M| {
        text_input(placeholder, value)
            .on_input(move |v| Message::Settings(on(v)))
            .padding([8, 10])
            .size(14)
            .style(style::input)
    };

    let mut body = column![
        column![
            ui::section("Appearance"),
            ui::field("Theme", theme_pick),
            ui::field("Accent colour", swatches),
            ui::field("Interface size", scales),
        ]
        .spacing(12),
        column![
            ui::section("Connections"),
            row![
                ui::field("Servers at once", num("8", &f.max_parallel, M::MaxParallel)),
                ui::field(
                    "Connect timeout (s)",
                    num("10", &f.connect_timeout, M::ConnectTimeout)
                ),
                ui::field(
                    "Command timeout (s)",
                    num("1800", &f.command_timeout, M::CommandTimeout)
                ),
                ui::field(
                    "Restart timeout (s)",
                    num("900", &f.restart_timeout, M::RestartTimeout)
                ),
            ]
            .spacing(12),
        ]
        .spacing(12),
        column![
            ui::section("Server status"),
            ui::field(
                "Check all servers for updates while Patchbay is open",
                pick_list(INTERVALS, Some(Interval(f.server_check_hours)), |i| {
                    Message::Settings(M::ServerCheck(i.0))
                })
                .padding([8, 10])
                .text_size(14)
                .style(style::pick_list)
                .menu_style(style::menu)
                .width(Length::Fill),
            ),
            ui::muted("Shows a notification when there is something new. Never asks for passwords: store them in the keyring."),
        ]
        .spacing(12),
        updates(app, f),
    ]
    .spacing(22);
    if !f.errors.is_empty() {
        body = body.push(ui::banner(Icon::Alert, f.errors.join("\n"), |t: &Theme| {
            t.palette().danger
        }));
    }

    frame(
        Icon::Settings,
        "Settings",
        scroll_body(body, height),
        row![
            ui::muted("Theme changes are previewed live."),
            ui::hspace(),
            ui::text_button(
                "Cancel",
                style::secondary,
                Some(Message::Settings(M::Cancel))
            ),
            ui::labeled_filled(
                Icon::Check,
                "Save",
                style::primary,
                Some(Message::Settings(M::Save))
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        640.0,
    )
}

/// "Theme default" swatch: half theme colour.
fn swatch_default<'a>(selected: bool) -> Element<'a, Message> {
    button(
        text("A")
            .size(12)
            .font(BOLD)
            .width(14)
            .align_x(iced::alignment::Horizontal::Center),
    )
    .padding(6)
    .style(move |t: &Theme, s| style::swatch(style::muted(t), selected)(t, s))
    .on_press(Message::Settings(M::Accent(None)))
    .into()
}

fn updates<'a>(app: &'a App, f: &'a SettingsForm) -> Element<'a, Message> {
    use crate::update::CheckState;
    let checking = app.update_check == CheckState::Checking;
    let status: Element<'a, Message> = match (&app.update_check, app.available.as_deref()) {
        (CheckState::Checking, _) => ui::muted("Checking…").size(13).into(),
        (CheckState::Failed(e), _) => text(format!("Check failed: {e}"))
            .size(13)
            .style(|t: &Theme| text::Style {
                color: Some(t.palette().danger),
            })
            .into(),
        (_, Some(a)) => text(format!(
            "Version {} is available, see the badge at the top right.",
            a.update.version
        ))
        .size(13)
        .style(style::primary_text)
        .into(),
        (CheckState::UpToDate, None) => ui::muted("You have the newest version.").size(13).into(),
        (CheckState::Idle, None) => ui::muted(format!(
            "You have version {}.",
            patchbay_core::update::current_version()
        ))
        .size(13)
        .into(),
    };
    column![
        ui::section("Updates"),
        iced::widget::checkbox(f.check_updates)
            .label("Check for a new version when Patchbay starts")
            .size(15)
            .text_size(13)
            .on_toggle(|on| Message::Settings(M::CheckUpdates(on))),
        row![
            ui::labeled(
                Icon::Rerun,
                "Check now",
                style::secondary,
                (!checking).then_some(Message::CheckForUpdates)
            ),
            status,
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    ]
    .spacing(12)
    .into()
}
