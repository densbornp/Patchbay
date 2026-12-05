//! Dev tool (feature `screenshot`): render a scene, save a PNG, exit.
//!
//! ```text
//! PATCHBAY_SCREENSHOT=shot.png PATCHBAY_SCENE=run PATCHBAY_THEME="Tokyo Night" \
//!   cargo run -p patchbay --features screenshot
//! ```
//! Scenes: `main` (default), `run`, `terminal`, `follow`, `paused`, `other`, `confirm`, `settings`, `server`, `command`, `history`.

use std::time::Duration;

use iced::Task;

use crate::app::App;
use crate::message::Message;

pub fn enabled() -> bool {
    std::env::var_os("PATCHBAY_SCREENSHOT").is_some()
}

/// Started from `App::new`: wait for the config, then set up the scene.
pub fn start() -> Task<Message> {
    Task::perform(tokio::time::sleep(Duration::from_millis(1500)), |()| {
        Message::DevScene
    })
}

/// Sets up the scene, then takes the screenshot once it has rendered.
pub fn scene(app: &mut App) -> Task<Message> {
    let scene = std::env::var("PATCHBAY_SCENE").unwrap_or_else(|_| "main".into());
    let wait = |ms| {
        Task::perform(tokio::time::sleep(Duration::from_millis(ms)), |()| ())
            .then(|()| iced::window::latest())
            .then(|id| iced::window::screenshot(id.expect("a window")))
            .map(Message::DevShot)
    };
    let first_cmd = app
        .config
        .commands
        .iter()
        .find(|c| !c.confirm)
        .or(app.config.commands.first())
        .map(|c| c.id);
    match scene.as_str() {
        "run" => {
            let _ = app.update(Message::SelectAll(true));
            // Skip demo servers that would stop the scene with a passphrase prompt.
            let servers: Vec<_> = app
                .targets()
                .iter()
                .filter(|s| !s.name.contains("encrypted"))
                .map(|s| s.id)
                .collect();
            let run = match first_cmd {
                Some(c) => app.dev_start_job(c, servers),
                None => Task::none(),
            };
            Task::batch([run, wait(4000)])
        }
        "terminal" => {
            let server = app.config.servers.first().map(|s| s.id);
            let slow = app
                .config
                .commands
                .iter()
                .find(|c| c.name.starts_with("Simulated"))
                .map(|c| c.id)
                .or(first_cmd);
            let run = match (slow, server) {
                (Some(c), Some(s)) => app.dev_start_job(c, vec![s]),
                _ => Task::none(),
            };
            Task::batch([run, wait(3500)])
        }
        "follow" | "paused" => {
            let server = app.config.servers.first().map(|s| s.id);
            let lots = app
                .config
                .commands
                .iter()
                .find(|c| c.name.starts_with("Lots of output"))
                .map(|c| c.id);
            let run = match (lots, server) {
                (Some(c), Some(s)) => app.dev_start_job(c, vec![s]),
                _ => Task::none(),
            };
            if scene == "paused" {
                // Like a user scrolling up after 2 s: pause, jump to the top.
                let pause = Task::perform(tokio::time::sleep(Duration::from_secs(2)), |()| {
                    Message::DevPause
                });
                Task::batch([run, pause, wait(5000)])
            } else {
                Task::batch([run, wait(5000)])
            }
        }
        "other" => {
            // db-01 is the only fedora server: the debian/arch commands become "other".
            app.focused = app
                .config
                .servers
                .iter()
                .find(|s| s.name == "db-01")
                .map(|s| s.id);
            let down = Task::perform(tokio::time::sleep(Duration::from_millis(300)), |()| {
                Message::DevSnapEnd("commands")
            });
            Task::batch([down, wait(1000)])
        }
        "confirm" => {
            let _ = app.update(Message::SelectAll(true));
            let t = first_cmd.map_or(Task::none(), |c| app.update(Message::RunCommand(c)));
            Task::batch([t, wait(800)])
        }
        "settings" => Task::batch([app.update(Message::OpenSettings), wait(800)]),
        "server" => {
            let id = app.config.servers.first().map(|s| s.id);
            Task::batch([app.update(Message::EditServer(id)), wait(800)])
        }
        "command" => Task::batch([app.update(Message::EditCommand(first_cmd)), wait(800)]),
        "history" => Task::batch([app.update(Message::ShowHistory), wait(1200)]),
        _ => wait(800),
    }
}

pub fn save(shot: &iced::window::Screenshot) -> Task<Message> {
    let path = std::env::var("PATCHBAY_SCREENSHOT").expect("checked in enabled()");
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        let file = std::io::BufWriter::new(std::fs::File::create(&path)?);
        let mut enc = png::Encoder::new(file, shot.size.width, shot.size.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()?.write_image_data(&shot.rgba)?;
        Ok(())
    })();
    match result {
        Ok(()) => eprintln!("screenshot saved to {path}"),
        Err(e) => eprintln!("screenshot failed: {e}"),
    }
    iced::exit()
}
