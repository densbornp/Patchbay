//! Dev tool (feature `screenshot`): render a scene, save a PNG, exit.
//!
//! ```text
//! PATCHBAY_SCREENSHOT=shot.png PATCHBAY_SCENE=run PATCHBAY_THEME="Tokyo Night" \
//!   cargo run -p patchbay --features screenshot
//! ```
//! Scenes: `main` (default), `run`, `terminal`, `follow`, `paused`, `other`, `confirm`, `settings`, `server`, `command`, `history`,
//! `update` (dialog), `badge` (dialog closed), `downloading`, `update-settings`,
//! `changelog`, `changelog-update` (with a newer version found), `import-commands`, `overview`, `check`, `menu` (terminal right-click menu).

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
        "terminal" | "menu" => {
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
            if scene == "menu" {
                let menu = Task::perform(tokio::time::sleep(Duration::from_millis(2500)), |()| {
                    Message::TerminalMenu(
                        iced::Point::new(1180.0, 330.0),
                        iced::Rectangle::new(
                            iced::Point::new(680.0, 225.0),
                            iced::Size::new(620.0, 578.0),
                        ),
                    )
                });
                return Task::batch([run, menu, wait(3500)]);
            }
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
        "overview" => {
            // Made-up results, one server of each kind.
            let ids: Vec<_> = app.config.servers.iter().map(|s| s.id).collect();
            let results = [
                (12, 3, true, false),
                (0, 0, false, false),
                (1, 0, false, true),
                (0, 0, true, false),
            ];
            for (id, (updates, security, restart, outdated)) in ids.into_iter().zip(results) {
                let status = patchbay_core::status::ServerStatus {
                    checked_at: chrono::Utc::now(),
                    os: "Debian GNU/Linux 12 (bookworm)".into(),
                    updates,
                    security,
                    restart,
                    outdated,
                };
                app.status.insert(id, status);
            }
            wait(800)
        }
        "check" => Task::batch([app.update(Message::CheckServers), wait(2500)]),
        "settings" => Task::batch([app.update(Message::OpenSettings), wait(800)]),
        "server" => {
            let id = app.config.servers.first().map(|s| s.id);
            Task::batch([app.update(Message::EditServer(id)), wait(800)])
        }
        "command" => Task::batch([app.update(Message::EditCommand(first_cmd)), wait(800)]),
        "history" => Task::batch([app.update(Message::ShowHistory), wait(1200)]),
        "changelog" => Task::batch([app.update(Message::ShowChangelog), wait(800)]),
        "import-commands" => {
            let json = r#"{"format":"patchbay-commands","version":1,"commands":[
                {"name":"Uptime","script":"uptime"},
                {"name":"Upgrade Debian","description":"Update package lists, then upgrade everything",
                 "script":"apt-get update && apt-get -y upgrade","sudo":true,"only_tags":["debian"]},
                {"name":"Reboot","description":"Restart the server","script":"systemctl reboot",
                 "sudo":true,"confirm":true},
                {"name":"Disk usage","script":"df -h -x tmpfs -x devtmpfs"},
                {"name":"Free disk space","script":"df -h -x tmpfs -x devtmpfs"}
            ]}"#;
            let commands = patchbay_core::config::commands_file::parse(json).map(Some);
            let _ = app.update(Message::CommandsFileLoaded(commands));
            wait(800)
        }
        "update" | "badge" | "downloading" | "update-settings" | "changelog-update" => {
            app.install = patchbay_core::update::Install::Deb;
            let _ = app.update(Message::UpdateChecked {
                manual: false,
                result: Ok(Some(fake_update())),
            });
            match scene.as_str() {
                "badge" => {
                    let _ = app.update(Message::CloseDialog);
                }
                "downloading" => {
                    if let Some(a) = app.available.as_deref_mut() {
                        a.phase = crate::update::Phase::Downloading {
                            done: 7_340_032,
                            total: Some(12_582_912),
                        };
                    }
                }
                "changelog-update" => {
                    let _ = app.update(Message::CloseDialog);
                    let _ = app.update(Message::ShowChangelog);
                }
                "update-settings" => {
                    let _ = app.update(Message::CloseDialog);
                    let _ = app.update(Message::OpenSettings);
                }
                _ => {}
            }
            wait(800)
        }
        _ => wait(800),
    }
}

/// A made-up release, two versions ahead, with typical release notes.
fn fake_update() -> patchbay_core::update::Update {
    use patchbay_core::update::{Asset, ReleaseNotes, Update, Version};
    let v = |s: &str| Version::parse(s).unwrap();
    Update {
        version: v("0.3.0"),
        page: "https://github.com/densbornp/Patchbay/releases/tag/v0.3.0".into(),
        notes: vec![
            ReleaseNotes {
                version: v("0.3.0"),
                date: Some("2026-12-20".into()),
                body: "### Added\n- Patchbay updates itself: it checks for a new version at start \
                       and installs it with one click.\n- Jump hosts (`ProxyJump`) for servers \
                       behind a bastion.\n\n### Fixed\n- The terminal keeps following the output \
                       after switching tabs."
                    .into(),
            },
            ReleaseNotes {
                version: v("0.2.0"),
                date: Some("2026-12-10".into()),
                body: "### Changed\n- Faster reconnects when a pooled connection died.\n\
                       - Commands for other tags are listed under **Other commands**."
                    .into(),
            },
        ],
        asset: Some(Asset {
            name: "patchbay_0.3.0-1_amd64.deb".into(),
            url: String::new(),
            size: 12_582_912,
        }),
        checksums: None,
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
