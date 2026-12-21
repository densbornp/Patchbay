use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Everything Patchbay knows about, persisted as one TOML file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub settings: Settings,
    #[serde(default, rename = "server")]
    pub servers: Vec<Server>,
    #[serde(default, rename = "command")]
    pub commands: Vec<CommandTemplate>,
    #[serde(default)]
    pub appearance: Appearance,
}

/// How the GUI looks. Interpreted by the app; stored here so it's saved with the config.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    /// `system` (follow the OS light/dark mode), `patchbay-light`, `patchbay-dark`,
    /// or the name of a built-in theme such as `Tokyo Night`.
    pub theme: String,
    /// Accent colour id (`indigo`, `teal`, ...); `None` = the theme's own.
    pub accent: Option<String>,
    /// Interface size factor (1.0 = normal).
    pub scale: f32,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            accent: None,
            scale: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Max. number of servers a broadcast talks to at the same time.
    pub max_parallel: usize,
    pub connect_timeout_secs: u64,
    /// Default per-command timeout; a command template may override it.
    pub command_timeout_secs: u64,
    /// Look for a new Patchbay version when the app starts.
    pub check_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            max_parallel: 8,
            connect_timeout_secs: 10,
            command_timeout_secs: 1800,
            check_updates: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Server {
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    pub name: String,
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    pub user: String,
    #[serde(default)]
    pub auth: AuthMethod,
    /// Free-form tags, used for grouping and bulk selection ("prod", "debian", ...).
    #[serde(default)]
    pub tags: Vec<String>,
}

fn default_port() -> u16 {
    22
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AuthMethod {
    /// Use the running ssh-agent (Pageant on Windows). Recommended.
    #[default]
    Agent,
    /// Private key file; its passphrase, if any, lives in the OS keyring.
    KeyFile { path: String },
    /// Password stored in the OS keyring, never in this file.
    Password,
}

/// A predefined command the user can run on one or many servers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandTemplate {
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Shell command line executed on the remote host.
    pub script: String,
    /// Run through `sudo`; the sudo password (if needed) comes from the keyring.
    #[serde(default)]
    pub sudo: bool,
    /// Ask before running (e.g. reboot).
    #[serde(default)]
    pub confirm: bool,
    pub timeout_secs: Option<u64>,
    /// Only offer this command for servers carrying one of these tags (empty = all).
    #[serde(default)]
    pub only_tags: Vec<String>,
}

impl Config {
    /// What a new user starts with: no servers, two example update commands.
    pub fn first_start() -> Self {
        Self {
            commands: example_commands(),
            ..Self::default()
        }
    }
}

/// Example commands for a fresh config (users can edit or delete them).
pub fn example_commands() -> Vec<CommandTemplate> {
    let example = |name: &str, script: &str, tag: &str| CommandTemplate {
        id: Uuid::new_v4(),
        name: name.into(),
        description: String::new(),
        script: script.into(),
        sudo: true,
        confirm: false,
        timeout_secs: None,
        only_tags: vec![tag.into()],
    };
    vec![
        example(
            "Update Debian based servers",
            // Unattended: no questions; keep config files the admin has changed.
            "export DEBIAN_FRONTEND=noninteractive && apt-get update && \
             apt-get -o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold \
             upgrade -y && apt-get autoremove -y",
            "debian",
        ),
        example(
            "Update Fedora based servers",
            // needs-restarting exits with 1 if a reboot is recommended: not a failure.
            "dnf upgrade --refresh -y && \
             if command -v flatpak >/dev/null; then flatpak update -y; fi && \
             { dnf needs-restarting || true; }",
            "fedora",
        ),
    ]
}

impl CommandTemplate {
    pub fn applies_to(&self, server: &Server) -> bool {
        self.only_tags.is_empty() || self.only_tags.iter().any(|t| server.tags.contains(t))
    }
}
