//! Small building blocks shared by all views.

use iced::widget::{Button, Space, button, column, container, row, text, tooltip};
use iced::{Alignment, Color, Element, Font, Length, Padding, Theme, font};

use crate::icons::{Icon, icon, tinted};
use crate::message::Message;
use crate::style;

pub const BOLD: Font = Font {
    weight: font::Weight::Semibold,
    ..Font::DEFAULT
};

pub fn heading<'a>(s: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(s).size(18).font(BOLD)
}

/// Upper-case small label above a section.
pub fn section<'a>(s: &str) -> iced::widget::Text<'a> {
    text(s.to_uppercase())
        .size(11)
        .font(BOLD)
        .style(style::muted_text)
}

pub fn muted<'a>(s: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(s).size(12).style(style::muted_text)
}

/// Icon-only button with a tooltip.
pub fn icon_button<'a>(i: Icon, tip: &'a str, on: Option<Message>) -> Element<'a, Message> {
    let b = button(tinted(i, 16.0, style::muted))
        .padding(7)
        .style(style::ghost)
        .on_press_maybe(on);
    tooltip(
        b,
        container(text(tip).size(12))
            .padding([4, 8])
            .style(container::rounded_box),
        tooltip::Position::Bottom,
    )
    .gap(4)
    .into()
}

/// Button with icon + label.
pub fn labeled<'a>(
    i: Icon,
    label: &'a str,
    style: impl Fn(&Theme, button::Status) -> button::Style + 'a,
    on: Option<Message>,
) -> Button<'a, Message> {
    let content = row![icon_for_button(i), text(label).size(14)]
        .spacing(7)
        .align_y(Alignment::Center);
    button(content)
        .padding([7, 14])
        .style(style)
        .on_press_maybe(on)
}

/// Icon that follows the button's text colour: we can't read it from the svg
/// style, so it is drawn in the theme's text colour – fine on all button kinds
/// except filled ones, which use [`labeled_filled`].
fn icon_for_button<'a>(i: Icon) -> iced::widget::Svg<'a> {
    icon(i, 15.0)
}

/// Filled (primary / danger) button with a white icon.
pub fn labeled_filled<'a>(
    i: Icon,
    label: impl text::IntoFragment<'a>,
    style: impl Fn(&Theme, button::Status) -> button::Style + 'a,
    on: Option<Message>,
) -> Button<'a, Message> {
    let fg = |t: &Theme| t.extended_palette().primary.base.text;
    let content = row![tinted(i, 15.0, fg), text(label).size(14).font(BOLD)]
        .spacing(7)
        .align_y(Alignment::Center);
    button(content)
        .padding([7, 14])
        .style(style)
        .on_press_maybe(on)
}

pub fn text_button<'a>(
    label: impl text::IntoFragment<'a>,
    style: impl Fn(&Theme, button::Status) -> button::Style + 'a,
    on: Option<Message>,
) -> Button<'a, Message> {
    button(text(label).size(14))
        .padding([7, 14])
        .style(style)
        .on_press_maybe(on)
}

/// Pill with optional icon.
pub fn badge<'a>(
    i: Option<Icon>,
    label: impl text::IntoFragment<'a>,
    color: impl Fn(&Theme) -> Color + 'a + Copy,
) -> Element<'a, Message> {
    let mut r = row![].spacing(4).align_y(Alignment::Center);
    if let Some(i) = i {
        r = r.push(tinted(i, 12.0, move |t| badge_fg(t, color(t))));
    }
    r = r.push(text(label).size(11).font(BOLD));
    container(r)
        .padding(Padding::from([2, 8]))
        .style(move |t: &Theme| style::badge(color(t))(t))
        .into()
}

fn badge_fg(theme: &Theme, c: Color) -> Color {
    if theme.extended_palette().is_dark {
        style::mix(c, Color::WHITE, 0.25)
    } else {
        style::mix(c, Color::BLACK, 0.2)
    }
}

pub fn status_dot<'a>(color: impl Fn(&Theme) -> Color + 'a) -> Element<'a, Message> {
    container(Space::new())
        .width(8)
        .height(8)
        .style(move |t: &Theme| style::dot(color(t))(t))
        .into()
}

/// Label stacked over an input.
pub fn field<'a>(label: &'a str, input: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    column![
        text(label).size(12).font(BOLD).style(style::muted_text),
        input.into()
    ]
    .spacing(5)
    .width(Length::Fill)
    .into()
}

/// Coloured banner for errors / notices.
pub fn banner<'a>(
    i: Icon,
    msg: impl text::IntoFragment<'a>,
    color: impl Fn(&Theme) -> Color + 'a + Copy,
) -> Element<'a, Message> {
    container(
        row![
            tinted(i, 15.0, move |t| badge_fg(t, color(t))),
            text(msg).size(13).width(Length::Fill)
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([8, 12])
    .width(Length::Fill)
    .style(move |t: &Theme| iced::widget::container::Style {
        border: iced::Border {
            radius: style::RADIUS_SM.into(),
            ..Default::default()
        },
        ..style::badge(color(t))(t)
    })
    .into()
}

pub fn hspace<'a>() -> Element<'a, Message> {
    iced::widget::space::horizontal().into()
}

/// Vertical scroll area with the slim app scrollbar and a gap before it.
pub fn vscroll<'a>(
    content: impl Into<Element<'a, Message>>,
) -> iced::widget::Scrollable<'a, Message> {
    use iced::widget::scrollable;
    scrollable(content)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new()
                .width(6)
                .scroller_width(6)
                .spacing(8),
        ))
        .style(style::scrollbar)
}
