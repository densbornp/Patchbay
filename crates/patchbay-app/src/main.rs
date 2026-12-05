mod app;
mod forms;
mod message;
mod views;

fn main() -> iced::Result {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    iced::application(app::App::new, app::App::update, app::App::view)
        .title("Patchbay")
        .subscription(app::App::subscription)
        .window_size((1200.0, 760.0))
        .run()
}
