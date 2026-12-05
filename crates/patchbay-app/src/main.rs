mod app;
#[cfg(feature = "screenshot")]
mod dev;
mod forms;
mod icons;
mod message;
mod style;
mod theme;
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
            ..Default::default()
        })
        .run()
}
