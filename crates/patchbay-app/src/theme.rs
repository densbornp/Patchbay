//! Themes: Patchbay's own light/dark palettes, all of iced's built-in themes,
//! "follow system", and an optional accent colour on top of any of them.

use iced::theme::{Mode, Palette};
use iced::{Color, Theme, color};
use patchbay_core::config::Appearance;

/// One entry of the theme picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeOption {
    pub id: String,
}

impl std::fmt::Display for ThemeOption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.id.as_str() {
            "system" => "Follow system (Patchbay Light / Dark)",
            "patchbay-light" => "Patchbay Light",
            "patchbay-dark" => "Patchbay Dark",
            other => other,
        })
    }
}

pub fn options() -> Vec<ThemeOption> {
    ["system", "patchbay-light", "patchbay-dark"]
        .into_iter()
        .map(String::from)
        .chain(Theme::ALL.iter().map(|t| t.to_string()))
        .map(|id| ThemeOption { id })
        .collect()
}

pub const PATCHBAY_LIGHT: Palette = Palette {
    background: color!(0xf7f8fa),
    text: color!(0x1c2128),
    primary: color!(0x4f5bd5),
    success: color!(0x1f883d),
    warning: color!(0xbf8700),
    danger: color!(0xcf222e),
};

pub const PATCHBAY_DARK: Palette = Palette {
    background: color!(0x15171c),
    text: color!(0xe3e6ec),
    primary: color!(0x7c87ff),
    success: color!(0x3fb950),
    warning: color!(0xd29922),
    danger: color!(0xf85149),
};

/// Accent colours offered in the settings (id, label, colour).
pub const ACCENTS: &[(&str, &str, Color)] = &[
    ("indigo", "Indigo", color!(0x6366f1)),
    ("blue", "Blue", color!(0x3b82f6)),
    ("teal", "Teal", color!(0x14b8a6)),
    ("green", "Green", color!(0x22c55e)),
    ("amber", "Amber", color!(0xf59e0b)),
    ("orange", "Orange", color!(0xf97316)),
    ("rose", "Rose", color!(0xf43f5e)),
    ("violet", "Violet", color!(0x8b5cf6)),
];

/// Interface sizes offered in the settings (label, factor).
pub const SCALES: &[(&str, f32)] = &[("Compact", 0.9), ("Normal", 1.0), ("Large", 1.15)];

pub fn accent(id: &str) -> Option<Color> {
    ACCENTS.iter().find(|(i, ..)| *i == id).map(|(.., c)| *c)
}

/// The theme to draw with, given the user's choice and the OS mode.
pub fn resolve(appearance: &Appearance, system: Mode) -> Theme {
    let (name, mut palette) = match appearance.theme.as_str() {
        "patchbay-light" => ("Patchbay Light".to_string(), PATCHBAY_LIGHT),
        "patchbay-dark" => ("Patchbay Dark".to_string(), PATCHBAY_DARK),
        "system" | "" => match system {
            Mode::Dark => ("Patchbay Dark".to_string(), PATCHBAY_DARK),
            _ => ("Patchbay Light".to_string(), PATCHBAY_LIGHT),
        },
        other => match Theme::ALL.iter().find(|t| t.to_string() == other) {
            Some(t) if appearance.accent.is_none() => return t.clone(),
            Some(t) => (t.to_string(), t.palette()),
            None => ("Patchbay Light".to_string(), PATCHBAY_LIGHT),
        },
    };
    if let Some(c) = appearance.accent.as_deref().and_then(accent) {
        palette.primary = c;
    }
    Theme::custom(name, palette)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_follows_os_mode() {
        let a = Appearance::default();
        assert!(resolve(&a, Mode::Dark).extended_palette().is_dark);
        assert!(!resolve(&a, Mode::Light).extended_palette().is_dark);
    }

    #[test]
    fn builtin_by_name_with_accent() {
        let mut a = Appearance {
            theme: "Tokyo Night".into(),
            ..Default::default()
        };
        assert_eq!(resolve(&a, Mode::Light), Theme::TokyoNight);
        a.accent = Some("rose".into());
        let t = resolve(&a, Mode::Light);
        assert_eq!(t.palette().primary, accent("rose").unwrap());
        assert_eq!(
            t.palette().background,
            Theme::TokyoNight.palette().background
        );
    }

    #[test]
    fn every_option_resolves() {
        for o in options() {
            let a = Appearance {
                theme: o.id,
                ..Default::default()
            };
            let _ = resolve(&a, Mode::Dark);
        }
    }
}
