//! Small line icons (24×24, 2px stroke), drawn for Patchbay. Tinted with the
//! current text colour (or a given one) so they work in every theme.

use std::sync::LazyLock;

use iced::widget::{Svg, svg};
use iced::{Color, Length, Theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Logo,
    Plus,
    Close,
    Check,
    Play,
    Stop,
    Search,
    Edit,
    Trash,
    History,
    Copy,
    Export,
    Import,
    Settings,
    Server,
    Terminal,
    Alert,
    Rerun,
    Lock,
    Shield,
    Tag,
    Clock,
    ChevronDown,
    ChevronRight,
    ArrowDown,
    Download,
    Sparkles,
}

const fn path(icon: Icon) -> &'static str {
    match icon {
        Icon::Logo => {
            r#"<circle cx="6" cy="7" r="2.2"/><circle cx="18" cy="7" r="2.2"/><circle cx="6" cy="17" r="2.2"/><circle cx="18" cy="17" r="2.2"/><path d="M8.2 7.6c4 1.2 5.6 7.6 7.6 8.8"/><path d="M8.2 16.4c2.5-.8 4-3.6 7.6-8.8"/>"#
        }
        Icon::Plus => r#"<path d="M12 5v14M5 12h14"/>"#,
        Icon::Close => r#"<path d="M18 6 6 18M6 6l12 12"/>"#,
        Icon::Check => r#"<path d="M20 6 9 17l-5-5"/>"#,
        Icon::Play => r#"<path d="M7 4.5v15l12.5-7.5z"/>"#,
        Icon::Stop => r#"<rect x="6" y="6" width="12" height="12" rx="2"/>"#,
        Icon::Search => r#"<circle cx="11" cy="11" r="7"/><path d="m20 20-4-4"/>"#,
        Icon::Edit => {
            r#"<path d="M4 20h4L19.5 8.5a2.1 2.1 0 0 0-4-4L4 16z"/><path d="m13.5 6.5 4 4"/>"#
        }
        Icon::Trash => {
            r#"<path d="M4 7h16M9 7V4.5h6V7M6.5 7l1 13h9l1-13"/><path d="M10 11v5M14 11v5"/>"#
        }
        Icon::History => {
            r#"<path d="M3.5 12a8.5 8.5 0 1 0 2.5-6"/><path d="M3.5 4v4.5H8"/><path d="M12 8v4.5l3 2"/>"#
        }
        Icon::Copy => {
            r#"<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M15 9V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h3"/>"#
        }
        Icon::Export => {
            r#"<path d="M12 15V4M7.5 8.5 12 4l4.5 4.5"/><path d="M5 14v4a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-4"/>"#
        }
        Icon::Import => {
            r#"<path d="M12 4v11M7.5 10.5 12 15l4.5-4.5"/><path d="M5 14v4a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-4"/>"#
        }
        Icon::Settings => {
            r#"<path d="M4 6h9M17 6h3M4 12h3M11 12h9M4 18h11M19 18h1"/><circle cx="15" cy="6" r="2"/><circle cx="9" cy="12" r="2"/><circle cx="17" cy="18" r="2"/>"#
        }
        Icon::Server => {
            r#"<rect x="3.5" y="4" width="17" height="7" rx="2"/><rect x="3.5" y="13" width="17" height="7" rx="2"/><path d="M7.5 7.5h.01M7.5 16.5h.01"/>"#
        }
        Icon::Terminal => r#"<path d="m5 7 5 5-5 5M12 18h7"/>"#,
        Icon::Alert => r#"<path d="M12 4 2.5 20h19z"/><path d="M12 10v4.5M12 17.5h.01"/>"#,
        Icon::Rerun => r#"<path d="M20 12a8 8 0 1 1-2.4-5.7"/><path d="M20 4v5h-5"/>"#,
        Icon::Lock => {
            r#"<rect x="5" y="11" width="14" height="9" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/>"#
        }
        Icon::Shield => r#"<path d="M12 3.5 5 6v5.5c0 4.2 3 7.6 7 9 4-1.4 7-4.8 7-9V6z"/>"#,
        Icon::Tag => r#"<path d="M3.5 12V4.5h7.5L20 13.5 13.5 20z"/><path d="M8 8.5h.01"/>"#,
        Icon::Clock => r#"<circle cx="12" cy="12" r="8.5"/><path d="M12 7.5V12l3 2"/>"#,
        Icon::ChevronDown => r#"<path d="m6 9 6 6 6-6"/>"#,
        Icon::ChevronRight => r#"<path d="m9 6 6 6-6 6"/>"#,
        Icon::ArrowDown => r#"<path d="M12 5v14M6 13l6 6 6-6"/>"#,
        Icon::Download => r#"<path d="M12 4v11M7 10l5 5 5-5"/><path d="M5 20h14"/>"#,
        Icon::Sparkles => {
            r#"<path d="M10 3.5 11.8 8.7 17 10.5l-5.2 1.8L10 17.5l-1.8-5.2L3 10.5l5.2-1.8z"/><path d="M18 14.5l.9 2.1 2.1.9-2.1.9-.9 2.1-.9-2.1-2.1-.9 2.1-.9z"/>"#
        }
    }
}

const ALL: [Icon; 27] = [
    Icon::Logo,
    Icon::Plus,
    Icon::Close,
    Icon::Check,
    Icon::Play,
    Icon::Stop,
    Icon::Search,
    Icon::Edit,
    Icon::Trash,
    Icon::History,
    Icon::Copy,
    Icon::Export,
    Icon::Import,
    Icon::Settings,
    Icon::Server,
    Icon::Terminal,
    Icon::Alert,
    Icon::Rerun,
    Icon::Lock,
    Icon::Shield,
    Icon::Tag,
    Icon::Clock,
    Icon::ChevronDown,
    Icon::ChevronRight,
    Icon::ArrowDown,
    Icon::Download,
    Icon::Sparkles,
];

static HANDLES: LazyLock<Vec<svg::Handle>> = LazyLock::new(|| {
    ALL.iter()
        .map(|&icon| {
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{}</svg>"##,
                path(icon)
            );
            svg::Handle::from_memory(svg.into_bytes())
        })
        .collect()
});

fn handle(icon: Icon) -> svg::Handle {
    let i = ALL.iter().position(|&x| x == icon).expect("icon in ALL");
    HANDLES[i].clone()
}

/// Icon in the surrounding text colour.
pub fn icon<'a>(icon: Icon, size: f32) -> Svg<'a> {
    svg(handle(icon))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(|theme: &Theme, _| svg::Style {
            color: Some(theme.palette().text),
        })
}

/// Icon in a fixed or theme-derived colour.
pub fn tinted<'a>(icon: Icon, size: f32, color: impl Fn(&Theme) -> Color + 'a) -> Svg<'a> {
    svg(handle(icon))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |theme: &Theme, _| svg::Style {
            color: Some(color(theme)),
        })
}
