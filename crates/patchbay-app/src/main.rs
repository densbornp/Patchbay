// Release builds on Windows are GUI apps: no console window behind them.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
#[cfg(feature = "screenshot")]
mod dev;
mod forms;
mod icons;
mod message;
mod schedule;
mod style;
mod terminal;
mod theme;
mod update;
mod views;

fn main() -> iced::Result {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    iced::application(app::App::new, app::App::update, app::App::view)
        .title("Patchbay")
        .subscription(app::App::subscription)
        .theme(app::App::theme)
        .scale_factor(app::App::scale_factor)
        .window(iced::window::Settings {
            size: iced::Size::new(1320.0, 820.0),
            min_size: Some(iced::Size::new(1040.0, 600.0)),
            icon: window_icon(),
            #[cfg(target_os = "linux")]
            platform_specific: iced::window::settings::PlatformSpecific {
                // Matches the .desktop file, so Wayland shells show the right icon.
                application_id: APP_ID.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .run()
}

/// Reverse-DNS id used for the .desktop file, AppStream metadata and Wayland app id.
#[cfg(target_os = "linux")]
const APP_ID: &str = "com.burningstack.Patchbay";

/// Window/taskbar icon (macOS takes it from the app bundle instead).
fn window_icon() -> Option<iced::window::Icon> {
    let png = include_bytes!("../../../assets/icons/png/128.png");
    let mut decoder = png::Decoder::new(std::io::Cursor::new(&png[..]));
    decoder.set_transformations(
        png::Transformations::EXPAND | png::Transformations::ALPHA | png::Transformations::STRIP_16,
    );
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    iced::window::icon::from_rgba(buf, info.width, info.height).ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn window_icon_decodes() {
        assert!(super::window_icon().is_some());
    }
}
