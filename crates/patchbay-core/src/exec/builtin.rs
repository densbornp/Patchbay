//! Commands Patchbay brings along. They run like the user's own ones (same prompts,
//! output, cancel, parallelism) but are not part of the config.

use std::sync::LazyLock;

use uuid::Uuid;

use crate::config::CommandTemplate;

/// "Check for updates": its output is read by [`crate::status::ServerStatus::from_output`].
pub const CHECK_ID: Uuid = Uuid::from_u128(0x7061_7463_6862_4179_8000_0000_0000_0001);
/// "Restart": reboots a server and waits until it is back.
pub const RESTART_ID: Uuid = Uuid::from_u128(0x7061_7463_6862_4179_8000_0000_0000_0002);

static BUILTIN: LazyLock<[CommandTemplate; 2]> = LazyLock::new(|| {
    [
        CommandTemplate {
            id: CHECK_ID,
            name: "Check for updates".into(),
            description: "Refreshes the package lists, installs nothing".into(),
            script: include_str!("check.sh").into(),
            sudo: true,
            confirm: false,
            timeout_secs: Some(300),
            only_tags: vec![],
            wait_for_restart: false,
        },
        CommandTemplate {
            id: RESTART_ID,
            name: "Restart".into(),
            description: "Restarts the server and waits until it is back".into(),
            script: "if command -v systemctl >/dev/null; then systemctl reboot; else reboot; fi"
                .into(),
            sudo: true,
            confirm: true,
            timeout_secs: Some(120),
            only_tags: vec![],
            wait_for_restart: true,
        },
    ]
});

/// The built-in command with this id.
pub fn builtin(id: Uuid) -> Option<&'static CommandTemplate> {
    BUILTIN.iter().find(|c| c.id == id)
}
