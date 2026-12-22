//! State and validation of the server / command editor dialogs.

use iced::widget::text_editor;
use patchbay_core::SecretKind;
use patchbay_core::config::{AuthMethod, CommandTemplate, Config, Server};
use patchbay_core::exec::RunStatus;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthKind {
    Agent,
    KeyFile,
    Password,
}

impl AuthKind {
    pub const ALL: [AuthKind; 3] = [AuthKind::Agent, AuthKind::KeyFile, AuthKind::Password];

    /// The login secret this method may need.
    pub fn secret(self) -> Option<SecretKind> {
        match self {
            AuthKind::Agent => None,
            AuthKind::KeyFile => Some(SecretKind::KeyPassphrase),
            AuthKind::Password => Some(SecretKind::Password),
        }
    }
}

impl std::fmt::Display for AuthKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            AuthKind::Agent => "SSH agent",
            AuthKind::KeyFile => "Key file",
            AuthKind::Password => "Password",
        })
    }
}

#[derive(Debug, Clone, Default)]
pub enum TestState {
    #[default]
    Idle,
    Running,
    Done(RunStatus),
}

pub struct ServerForm {
    /// Fixed from the start, so secrets and host keys can be handled before saving.
    pub id: Uuid,
    pub is_new: bool,
    pub name: String,
    pub host: String,
    pub port: String,
    pub user: String,
    pub auth: AuthKind,
    pub jump_host: Option<Uuid>,
    pub key_path: String,
    pub tags: String,
    /// New login password / key passphrase; empty = keep the stored one.
    pub secret: String,
    /// New sudo password; empty = keep the stored one.
    pub sudo_password: String,
    pub remember: bool,
    pub test: TestState,
    pub confirm_delete: bool,
    pub errors: Vec<String>,
}

impl ServerForm {
    pub fn new(remember: bool) -> Self {
        Self {
            id: Uuid::new_v4(),
            is_new: true,
            name: String::new(),
            host: String::new(),
            port: "22".into(),
            user: std::env::var("USER")
                .or_else(|_| std::env::var("USERNAME"))
                .unwrap_or_default(),
            auth: AuthKind::Agent,
            jump_host: None,
            key_path: "~/.ssh/id_ed25519".into(),
            tags: String::new(),
            secret: String::new(),
            sudo_password: String::new(),
            remember,
            test: TestState::Idle,
            confirm_delete: false,
            errors: vec![],
        }
    }

    pub fn edit(server: &Server, remember: bool) -> Self {
        let (auth, key_path) = match &server.auth {
            AuthMethod::Agent => (AuthKind::Agent, "~/.ssh/id_ed25519".into()),
            AuthMethod::KeyFile { path } => (AuthKind::KeyFile, path.clone()),
            AuthMethod::Password => (AuthKind::Password, String::new()),
        };
        Self {
            id: server.id,
            is_new: false,
            name: server.name.clone(),
            host: server.host.clone(),
            port: server.port.to_string(),
            user: server.user.clone(),
            auth,
            key_path,
            tags: server.tags.join(", "),
            jump_host: server.jump_host,
            ..Self::new(remember)
        }
    }

    /// Validates the form against the rest of the config.
    pub fn to_server(&self, config: &Config) -> Result<Server, Vec<String>> {
        let mut errors = vec![];
        let name = self.name.trim();
        if name.is_empty() {
            errors.push("Name is required.".into());
        } else if config
            .servers
            .iter()
            .any(|s| s.id != self.id && s.name.eq_ignore_ascii_case(name))
        {
            errors.push(format!("A server named \"{name}\" already exists."));
        }
        let host = self.host.trim();
        if host.is_empty() || host.contains(char::is_whitespace) {
            errors.push("Host must be a hostname or IP address without spaces.".into());
        }
        let port = match self.port.trim().parse::<u16>() {
            Ok(p) if p > 0 => p,
            _ => {
                errors.push("Port must be a number between 1 and 65535.".into());
                22
            }
        };
        if self.user.trim().is_empty() {
            errors.push("User is required.".into());
        }
        let auth = match self.auth {
            AuthKind::Agent => AuthMethod::Agent,
            AuthKind::Password => AuthMethod::Password,
            AuthKind::KeyFile if self.key_path.trim().is_empty() => {
                errors.push("Key file path is required.".into());
                AuthMethod::Agent
            }
            AuthKind::KeyFile => AuthMethod::KeyFile {
                path: self.key_path.trim().into(),
            },
        };
        if !errors.is_empty() {
            return Err(errors);
        }
        let server = Server {
            id: self.id,
            name: name.into(),
            host: host.into(),
            port,
            user: self.user.trim().into(),
            auth,
            tags: split_tags(&self.tags),
            jump_host: self.jump_host,
        };
        config.jump_hosts(&server).map_err(|e| vec![e])?;
        Ok(server)
    }
}

pub struct CommandForm {
    pub id: Uuid,
    pub is_new: bool,
    pub name: String,
    pub description: String,
    pub script: text_editor::Content,
    pub sudo: bool,
    pub confirm: bool,
    pub wait_for_restart: bool,
    pub timeout: String,
    pub only_tags: String,
    pub confirm_delete: bool,
    pub errors: Vec<String>,
}

impl CommandForm {
    pub fn new() -> Self {
        Self {
            id: Uuid::new_v4(),
            is_new: true,
            name: String::new(),
            description: String::new(),
            script: text_editor::Content::new(),
            sudo: false,
            confirm: false,
            wait_for_restart: false,
            timeout: String::new(),
            only_tags: String::new(),
            confirm_delete: false,
            errors: vec![],
        }
    }

    pub fn edit(c: &CommandTemplate) -> Self {
        Self {
            id: c.id,
            is_new: false,
            name: c.name.clone(),
            description: c.description.clone(),
            script: text_editor::Content::with_text(&c.script),
            sudo: c.sudo,
            confirm: c.confirm,
            wait_for_restart: c.wait_for_restart,
            timeout: c.timeout_secs.map(|t| t.to_string()).unwrap_or_default(),
            only_tags: c.only_tags.join(", "),
            ..Self::new()
        }
    }

    pub fn to_command(&self, config: &Config) -> Result<CommandTemplate, Vec<String>> {
        let mut errors = vec![];
        let name = self.name.trim();
        if name.is_empty() {
            errors.push("Name is required.".into());
        } else if config
            .commands
            .iter()
            .any(|c| c.id != self.id && c.name.eq_ignore_ascii_case(name))
        {
            errors.push(format!("A command named \"{name}\" already exists."));
        }
        let script = self.script.text().trim().to_string();
        if script.is_empty() {
            errors.push("Script is required.".into());
        }
        let timeout_secs = match self.timeout.trim() {
            "" => None,
            t => match t.parse::<u64>() {
                Ok(n) if n > 0 => Some(n),
                _ => {
                    errors.push("Timeout must be a positive number of seconds.".into());
                    None
                }
            },
        };
        if !errors.is_empty() {
            return Err(errors);
        }
        Ok(CommandTemplate {
            id: self.id,
            name: name.into(),
            description: self.description.trim().into(),
            script,
            sudo: self.sudo,
            confirm: self.confirm,
            timeout_secs,
            only_tags: split_tags(&self.only_tags),
            wait_for_restart: self.wait_for_restart,
        })
    }
}

/// "prod, debian  web" -> ["prod", "debian", "web"] (deduplicated, order kept).
pub fn split_tags(s: &str) -> Vec<String> {
    let mut tags: Vec<String> = vec![];
    for t in s.split([',', ' ']).map(str::trim).filter(|t| !t.is_empty()) {
        if !tags.iter().any(|x| x == t) {
            tags.push(t.to_string());
        }
    }
    tags
}

/// Settings dialog. Appearance changes apply immediately (live preview) and are
/// reverted on cancel; the rest is validated on save.
pub struct SettingsForm {
    pub original: patchbay_core::config::Appearance,
    pub max_parallel: String,
    pub connect_timeout: String,
    pub command_timeout: String,
    pub restart_timeout: String,
    pub check_updates: bool,
    pub server_check_hours: u64,
    pub errors: Vec<String>,
}

impl SettingsForm {
    pub fn new(config: &Config) -> Self {
        Self {
            original: config.appearance.clone(),
            max_parallel: config.settings.max_parallel.to_string(),
            connect_timeout: config.settings.connect_timeout_secs.to_string(),
            command_timeout: config.settings.command_timeout_secs.to_string(),
            restart_timeout: config.settings.restart_timeout_secs.to_string(),
            check_updates: config.settings.check_updates,
            server_check_hours: config.settings.server_check_hours,
            errors: vec![],
        }
    }

    pub fn to_settings(&self) -> Result<patchbay_core::config::Settings, Vec<String>> {
        let mut errors = vec![];
        let mut num = |v: &str, what: &str, max: u64| match v.trim().parse::<u64>() {
            Ok(n) if (1..=max).contains(&n) => n,
            _ => {
                errors.push(format!("{what} must be a number from 1 to {max}."));
                1
            }
        };
        let max_parallel = num(&self.max_parallel, "Parallel connections", 256) as usize;
        let connect_timeout_secs = num(&self.connect_timeout, "Connect timeout", 600);
        let command_timeout_secs = num(&self.command_timeout, "Command timeout", 86_400);
        let restart_timeout_secs = num(&self.restart_timeout, "Restart timeout", 86_400);
        if !errors.is_empty() {
            return Err(errors);
        }
        Ok(patchbay_core::config::Settings {
            max_parallel,
            connect_timeout_secs,
            command_timeout_secs,
            restart_timeout_secs,
            server_check_hours: self.server_check_hours,
            check_updates: self.check_updates,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_split_and_deduplicated() {
        assert_eq!(
            split_tags(" prod, debian  web,prod,"),
            ["prod", "debian", "web"]
        );
    }

    #[test]
    fn server_form_validates() {
        let config = Config::default();
        let mut f = ServerForm::new(true);
        f.port = "70000".into();
        let errors = f.to_server(&config).unwrap_err();
        assert_eq!(errors.len(), 3, "{errors:?}"); // name, host, port

        f.name = "web".into();
        f.host = "web.lan".into();
        f.port = "2222".into();
        f.auth = AuthKind::KeyFile;
        f.tags = "a, b".into();
        let s = f.to_server(&config).unwrap();
        assert_eq!(s.port, 2222);
        assert_eq!(s.tags, ["a", "b"]);
        assert!(matches!(s.auth, AuthMethod::KeyFile { .. }));
    }

    #[test]
    fn duplicate_names_rejected_but_own_name_ok() {
        let mut config = Config::default();
        let mut f = ServerForm::new(true);
        (f.name, f.host) = ("web".into(), "h".into());
        let s = f.to_server(&config).unwrap();
        config.servers.push(s.clone());
        // Editing the same server keeps its name.
        assert!(ServerForm::edit(&s, true).to_server(&config).is_ok());
        // A different server may not take it.
        let mut other = ServerForm::new(true);
        (other.name, other.host) = ("WEB".into(), "h2".into());
        assert!(other.to_server(&config).is_err());
    }

    #[test]
    fn command_form_validates_timeout() {
        let config = Config::default();
        let mut f = CommandForm::new();
        f.name = "x".into();
        f.script = text_editor::Content::with_text("uptime");
        f.timeout = "abc".into();
        assert!(f.to_command(&config).is_err());
        f.timeout = "60".into();
        assert_eq!(f.to_command(&config).unwrap().timeout_secs, Some(60));
    }
}
