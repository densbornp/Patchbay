//! Shared look: colours derived from the active theme, card/sidebar/terminal
//! containers, button variants. Views only use these, never raw colours.

use iced::widget::{button, container, progress_bar, text, text_input};
use iced::{Background, Border, Color, Shadow, Theme, Vector};

pub const RADIUS: f32 = 10.0;
pub const RADIUS_SM: f32 = 7.0;
pub const SIDEBAR_WIDTH: f32 = 300.0;
pub const COMMANDS_WIDTH: f32 = 360.0;

// ---- colour helpers -------------------------------------------------------

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

pub fn alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

fn is_dark(theme: &Theme) -> bool {
    theme.extended_palette().is_dark
}

/// Secondary text (labels, hosts, hints).
pub fn muted(theme: &Theme) -> Color {
    let p = theme.palette();
    mix(p.text, p.background, 0.42)
}

/// Hairline borders between surfaces.
pub fn line(theme: &Theme) -> Color {
    let p = theme.palette();
    mix(
        p.background,
        p.text,
        if is_dark(theme) { 0.13 } else { 0.11 },
    )
}

/// Main content background.
pub fn surface(theme: &Theme) -> Color {
    theme.palette().background
}

/// Slightly raised: cards, inputs.
pub fn raised(theme: &Theme) -> Color {
    let p = theme.palette();
    if is_dark(theme) {
        mix(p.background, p.text, 0.045)
    } else {
        Color::WHITE
    }
}

/// Sidebar: a shade away from the content.
pub fn sunken(theme: &Theme) -> Color {
    let p = theme.palette();
    if is_dark(theme) {
        mix(p.background, Color::BLACK, 0.22)
    } else {
        mix(p.background, p.text, 0.035)
    }
}

/// Hover / selection tint for list rows.
pub fn tint(theme: &Theme, strength: f32) -> Color {
    alpha(theme.palette().primary, strength)
}

// ---- text -----------------------------------------------------------------

pub fn muted_text(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(muted(theme)),
    }
}

pub fn primary_text(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(theme.palette().primary),
    }
}

// ---- containers -----------------------------------------------------------

pub fn app_background(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(surface(theme).into()),
        text_color: Some(theme.palette().text),
        ..Default::default()
    }
}

pub fn sidebar(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(sunken(theme).into()),
        border: Border {
            color: line(theme),
            width: 0.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

/// A card for something not available right now: no fill, no shadow.
pub fn card_inactive(theme: &Theme) -> container::Style {
    container::Style {
        background: None,
        border: Border {
            color: line(theme),
            width: 1.0,
            radius: RADIUS.into(),
        },
        ..Default::default()
    }
}

pub fn card(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(raised(theme).into()),
        border: Border {
            color: line(theme),
            width: 1.0,
            radius: RADIUS.into(),
        },
        shadow: Shadow {
            color: alpha(Color::BLACK, if is_dark(theme) { 0.25 } else { 0.05 }),
            offset: Vector::new(0.0, 1.0),
            blur_radius: 3.0,
        },
        ..Default::default()
    }
}

/// Dialog window: a card that floats.
pub fn dialog(theme: &Theme) -> container::Style {
    container::Style {
        shadow: Shadow {
            color: alpha(Color::BLACK, 0.35),
            offset: Vector::new(0.0, 12.0),
            blur_radius: 40.0,
        },
        ..card(theme)
    }
}

pub fn backdrop(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(alpha(Color::BLACK, if is_dark(theme) { 0.55 } else { 0.35 }).into()),
        ..Default::default()
    }
}

/// The output area: always a dark "terminal", independent of the theme.
pub fn terminal(theme: &Theme) -> container::Style {
    let bg = if is_dark(theme) {
        mix(surface(theme), Color::BLACK, 0.35)
    } else {
        Color::from_rgb8(0x1b, 0x1f, 0x27)
    };
    container::Style {
        background: Some(bg.into()),
        text_color: Some(Color::from_rgb8(0xd8, 0xdc, 0xe3)),
        border: Border {
            color: line(theme),
            width: 1.0,
            radius: RADIUS.into(),
        },
        ..Default::default()
    }
}

/// Colour of stderr lines in the terminal.
pub const TERMINAL_STDERR: Color = Color::from_rgb8(0xff, 0x8a, 0x80);

/// Selectable output text inside the terminal container.
pub fn terminal_text(
    theme: &Theme,
    _: iced::widget::text_editor::Status,
) -> iced::widget::text_editor::Style {
    iced::widget::text_editor::Style {
        background: Color::TRANSPARENT.into(),
        border: Border::default(),
        placeholder: Color::from_rgb8(0x8b, 0x93, 0xa1),
        value: Color::from_rgb8(0xd8, 0xdc, 0xe3),
        selection: alpha(theme.palette().primary, 0.4),
    }
}

pub fn terminal_dim(_: &Theme) -> text::Style {
    text::Style {
        color: Some(Color::from_rgb8(0x8b, 0x93, 0xa1)),
    }
}

/// A small coloured pill (status, tags, flags).
pub fn badge(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |theme| container::Style {
        background: Some(alpha(color, if is_dark(theme) { 0.18 } else { 0.12 }).into()),
        text_color: Some(if is_dark(theme) {
            mix(color, Color::WHITE, 0.25)
        } else {
            mix(color, Color::BLACK, 0.2)
        }),
        border: Border {
            radius: 999.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub fn neutral_badge(theme: &Theme) -> container::Style {
    badge(muted(theme))(theme)
}

/// Round status dot.
pub fn dot(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(color.into()),
        border: Border {
            radius: 999.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Square with the accent colour behind the logo icon.
pub fn logo(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(theme.palette().primary.into()),
        border: Border {
            radius: 8.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

// ---- buttons --------------------------------------------------------------

fn base_button(bg: Option<Color>, text: Color, border: Color) -> button::Style {
    button::Style {
        background: bg.map(Background::Color),
        text_color: text,
        border: Border {
            color: border,
            width: if border.a > 0.0 { 1.0 } else { 0.0 },
            radius: RADIUS_SM.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

fn disabled(style: button::Style) -> button::Style {
    button::Style {
        background: style.background.map(|b| match b {
            Background::Color(c) => Background::Color(alpha(c, c.a * 0.45)),
            other => other,
        }),
        text_color: alpha(style.text_color, 0.45),
        ..style
    }
}

/// Filled accent button for the main action.
pub fn primary(theme: &Theme, status: button::Status) -> button::Style {
    let p = theme.extended_palette().primary;
    let bg = match status {
        button::Status::Hovered => p.strong.color,
        button::Status::Pressed => mix(p.strong.color, Color::BLACK, 0.1),
        _ => p.base.color,
    };
    let s = base_button(Some(bg), p.base.text, Color::TRANSPARENT);
    if status == button::Status::Disabled {
        disabled(s)
    } else {
        s
    }
}

/// Colours of the "update available" badge: violet → pink → orange in every theme,
/// so it stands out from the accent colour.
const UPDATE_GRADIENT: [Color; 3] = [
    Color::from_rgb(0.545, 0.361, 0.965),
    Color::from_rgb(0.925, 0.282, 0.600),
    Color::from_rgb(0.976, 0.451, 0.086),
];

/// Bright gradient pill for "a new version is available".
pub fn update_badge(_: &Theme, status: button::Status) -> button::Style {
    let lift = match status {
        button::Status::Hovered => 0.12,
        button::Status::Pressed => -0.08,
        _ => 0.0,
    };
    let shade = |c: Color| {
        if lift >= 0.0 {
            mix(c, Color::WHITE, lift)
        } else {
            mix(c, Color::BLACK, -lift)
        }
    };
    let gradient = iced::gradient::Linear::new(iced::Radians(std::f32::consts::FRAC_PI_2))
        .add_stop(0.0, shade(UPDATE_GRADIENT[0]))
        .add_stop(0.55, shade(UPDATE_GRADIENT[1]))
        .add_stop(1.0, shade(UPDATE_GRADIENT[2]));
    button::Style {
        background: Some(iced::Background::Gradient(gradient.into())),
        text_color: Color::WHITE,
        border: Border {
            radius: 999.0.into(),
            ..Default::default()
        },
        shadow: iced::Shadow {
            color: alpha(UPDATE_GRADIENT[1], 0.35),
            offset: iced::Vector::new(0.0, 2.0),
            blur_radius: 10.0,
        },
        snap: true,
    }
}

/// Outlined, quiet button.
pub fn secondary(theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => mix(raised(theme), theme.palette().text, 0.06),
        button::Status::Pressed => mix(raised(theme), theme.palette().text, 0.1),
        _ => raised(theme),
    };
    let s = base_button(Some(bg), theme.palette().text, line(theme));
    if status == button::Status::Disabled {
        disabled(s)
    } else {
        s
    }
}

/// No background until hovered (toolbar icons, list actions).
pub fn ghost(theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => Some(alpha(theme.palette().text, 0.07)),
        button::Status::Pressed => Some(alpha(theme.palette().text, 0.12)),
        _ => None,
    };
    let s = base_button(bg, muted(theme), Color::TRANSPARENT);
    let s = if matches!(status, button::Status::Hovered | button::Status::Pressed) {
        button::Style {
            text_color: theme.palette().text,
            ..s
        }
    } else {
        s
    };
    if status == button::Status::Disabled {
        disabled(s)
    } else {
        s
    }
}

pub fn danger(theme: &Theme, status: button::Status) -> button::Style {
    let d = theme.extended_palette().danger;
    let bg = match status {
        button::Status::Hovered => d.strong.color,
        button::Status::Pressed => mix(d.strong.color, Color::BLACK, 0.1),
        _ => d.base.color,
    };
    let s = base_button(Some(bg), d.base.text, Color::TRANSPARENT);
    if status == button::Status::Disabled {
        disabled(s)
    } else {
        s
    }
}

/// Danger, but only red text until hovered.
pub fn danger_ghost(theme: &Theme, status: button::Status) -> button::Style {
    let d = theme.palette().danger;
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => Some(alpha(d, 0.12)),
        _ => None,
    };
    base_button(bg, d, Color::TRANSPARENT)
}

/// Selectable list row (servers). `selected` = focused.
pub fn list_row(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let bg = match (selected, status) {
            (true, _) => Some(tint(theme, 0.16)),
            (false, button::Status::Hovered) => Some(alpha(theme.palette().text, 0.06)),
            (false, button::Status::Pressed) => Some(alpha(theme.palette().text, 0.1)),
            _ => None,
        };
        base_button(bg, theme.palette().text, Color::TRANSPARENT)
    }
}

/// Segmented control / tab pill.
pub fn pill(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let p = theme.palette();
        let (bg, fg) = match (selected, status) {
            (true, _) => (Some(raised(theme)), p.text),
            (false, button::Status::Hovered) => (Some(alpha(p.text, 0.06)), p.text),
            _ => (None, muted(theme)),
        };
        let mut s = base_button(
            bg,
            fg,
            if selected {
                line(theme)
            } else {
                Color::TRANSPARENT
            },
        );
        if selected {
            s.shadow = Shadow {
                color: alpha(Color::BLACK, 0.08),
                offset: Vector::new(0.0, 1.0),
                blur_radius: 2.0,
            };
        }
        s
    }
}

/// Tag chip in the sidebar.
pub fn chip(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let p = theme.palette();
        let (bg, fg, border) = if selected {
            (tint(theme, 0.18), p.primary, alpha(p.primary, 0.5))
        } else if status == button::Status::Hovered {
            (alpha(p.text, 0.06), p.text, line(theme))
        } else {
            (Color::TRANSPARENT, muted(theme), line(theme))
        };
        button::Style {
            border: Border {
                color: border,
                width: 1.0,
                radius: 999.0.into(),
            },
            ..base_button(Some(bg), fg, border)
        }
    }
}

/// Round colour swatch (accent picker).
pub fn swatch(color: Color, selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| button::Style {
        background: Some(color.into()),
        text_color: Color::WHITE,
        border: Border {
            color: if selected {
                theme.palette().text
            } else if status == button::Status::Hovered {
                alpha(theme.palette().text, 0.4)
            } else {
                Color::TRANSPARENT
            },
            width: 2.0,
            radius: 999.0.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

// ---- inputs ---------------------------------------------------------------

pub fn input(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let p = theme.palette();
    let border = match status {
        text_input::Status::Focused { .. } => p.primary,
        text_input::Status::Hovered => mix(line(theme), p.text, 0.2),
        _ => line(theme),
    };
    text_input::Style {
        background: raised(theme).into(),
        border: Border {
            color: border,
            width: 1.0,
            radius: RADIUS_SM.into(),
        },
        icon: muted(theme),
        placeholder: alpha(muted(theme), 0.8),
        value: p.text,
        selection: tint(theme, 0.35),
    }
}

pub fn progress(theme: &Theme) -> progress_bar::Style {
    progress_bar::Style {
        background: alpha(theme.palette().text, 0.08).into(),
        bar: theme.palette().primary.into(),
        border: Border {
            radius: 999.0.into(),
            ..Default::default()
        },
    }
}

/// Slim, quiet scrollbar: transparent rail, muted thumb, accent while dragged.
pub fn scrollbar(
    theme: &Theme,
    status: iced::widget::scrollable::Status,
) -> iced::widget::scrollable::Style {
    use iced::widget::scrollable::{AutoScroll, Rail, Scroller, Status, Style};
    let p = theme.extended_palette();
    let (hovered, dragged) = match status {
        Status::Active { .. } => (false, false),
        Status::Hovered {
            is_vertical_scrollbar_hovered: v,
            is_horizontal_scrollbar_hovered: h,
            ..
        } => (v || h, false),
        Status::Dragged { .. } => (true, true),
    };
    let thumb = if dragged {
        p.primary.base.color
    } else {
        alpha(p.background.base.text, if hovered { 0.35 } else { 0.18 })
    };
    let rail = Rail {
        background: None,
        border: Border::default(),
        scroller: Scroller {
            background: thumb.into(),
            border: Border {
                radius: 4.0.into(),
                ..Border::default()
            },
        },
    };
    Style {
        container: container::Style::default(),
        vertical_rail: rail,
        horizontal_rail: rail,
        gap: None,
        auto_scroll: AutoScroll {
            background: alpha(p.background.base.color, 0.9).into(),
            border: Border {
                radius: 999.0.into(),
                width: 1.0,
                color: line(theme),
            },
            shadow: Shadow::default(),
            icon: muted(theme),
        },
    }
}

/// Scrollbar for the terminal, which is dark in every theme.
pub fn terminal_scrollbar(
    theme: &Theme,
    status: iced::widget::scrollable::Status,
) -> iced::widget::scrollable::Style {
    use iced::widget::scrollable::Status;
    let mut s = scrollbar(theme, status);
    let a = match status {
        Status::Active { .. } => 0.2,
        _ => 0.4,
    };
    s.vertical_rail.scroller.background = alpha(Color::WHITE, a).into();
    s
}

/// Drop-down that matches [`input`].
pub fn pick_list(
    theme: &Theme,
    status: iced::widget::pick_list::Status,
) -> iced::widget::pick_list::Style {
    use iced::widget::pick_list::Status;
    let p = theme.palette();
    let border = match status {
        Status::Opened { .. } => p.primary,
        Status::Hovered => mix(line(theme), p.text, 0.2),
        Status::Active => line(theme),
    };
    iced::widget::pick_list::Style {
        text_color: p.text,
        placeholder_color: alpha(muted(theme), 0.8),
        handle_color: muted(theme),
        background: raised(theme).into(),
        border: Border {
            color: border,
            width: 1.0,
            radius: RADIUS_SM.into(),
        },
    }
}

/// The open list of a [`pick_list`].
pub fn menu(theme: &Theme) -> iced::overlay::menu::Style {
    let p = theme.palette();
    iced::overlay::menu::Style {
        background: raised(theme).into(),
        border: Border {
            color: line(theme),
            width: 1.0,
            radius: RADIUS_SM.into(),
        },
        text_color: p.text,
        selected_text_color: p.text,
        selected_background: tint(theme, 0.18).into(),
        shadow: Shadow {
            color: alpha(Color::BLACK, 0.18),
            offset: Vector::new(0.0, 6.0),
            blur_radius: 18.0,
        },
    }
}
