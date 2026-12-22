//! Sharing predefined commands as a JSON file.
//!
//! ```json
//! {
//!   "format": "patchbay-commands",
//!   "version": 1,
//!   "commands": [
//!     {
//!       "name": "Upgrade Debian",
//!       "description": "apt update + upgrade",
//!       "script": "apt-get update && apt-get -y upgrade",
//!       "sudo": true,
//!       "confirm": false,
//!       "timeout_secs": 1800,
//!       "only_tags": ["debian"]
//!     }
//!   ]
//! }
//! ```
//!
//! Ids are not exported: imported commands get new ones.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::CommandTemplate;

/// Value of the `format` field.
pub const FORMAT: &str = "patchbay-commands";
/// Newest file version this build reads and the one it writes.
pub const VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
struct CommandsFile {
    format: String,
    version: u32,
    commands: Vec<SharedCommand>,
}

/// A command as stored in the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedCommand {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub script: String,
    #[serde(default)]
    pub sudo: bool,
    #[serde(default)]
    pub confirm: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only_tags: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wait_for_restart: bool,
}

impl From<&CommandTemplate> for SharedCommand {
    fn from(c: &CommandTemplate) -> Self {
        Self {
            name: c.name.clone(),
            description: c.description.clone(),
            script: c.script.clone(),
            sudo: c.sudo,
            confirm: c.confirm,
            timeout_secs: c.timeout_secs,
            only_tags: c.only_tags.clone(),
            wait_for_restart: c.wait_for_restart,
        }
    }
}

impl SharedCommand {
    /// A new command (fresh id) for the config.
    pub fn into_template(self) -> CommandTemplate {
        CommandTemplate {
            id: Uuid::new_v4(),
            name: self.name,
            description: self.description,
            script: self.script,
            sudo: self.sudo,
            confirm: self.confirm,
            timeout_secs: self.timeout_secs,
            only_tags: self.only_tags,
            wait_for_restart: self.wait_for_restart,
        }
    }

    /// Why it can't be imported next to `existing`, if it can't.
    pub fn conflict(&self, existing: &[CommandTemplate]) -> Option<String> {
        let name = self.name.trim();
        if existing
            .iter()
            .any(|c| c.name.trim().eq_ignore_ascii_case(name))
        {
            return Some("already in your commands".into());
        }
        existing
            .iter()
            .find(|c| c.script.trim() == self.script.trim() && c.sudo == self.sudo)
            .map(|c| format!("same script as \"{}\"", c.name))
    }
}

/// Pretty JSON of these commands.
pub fn export(commands: &[CommandTemplate]) -> String {
    let file = CommandsFile {
        format: FORMAT.into(),
        version: VERSION,
        commands: commands.iter().map(SharedCommand::from).collect(),
    };
    let mut json = serde_json::to_string_pretty(&file).expect("plain data serializes");
    json.push('\n');
    json
}

/// Reads a commands file. Commands without a name or script are skipped.
pub fn parse(json: &str) -> Result<Vec<SharedCommand>, String> {
    let file: CommandsFile = serde_json::from_str(json).map_err(|e| {
        if e.is_syntax() || e.is_eof() {
            format!("not valid JSON ({e})")
        } else {
            format!("not a Patchbay commands file ({e})")
        }
    })?;
    if file.format != FORMAT {
        return Err(format!(
            "not a Patchbay commands file (format \"{}\")",
            file.format
        ));
    }
    if file.version > VERSION {
        return Err(format!(
            "made by a newer Patchbay (file version {}), please update",
            file.version
        ));
    }
    Ok(file
        .commands
        .into_iter()
        .map(|mut c| {
            c.name = c.name.trim().to_string();
            c
        })
        .filter(|c| !c.name.is_empty() && !c.script.trim().is_empty())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(name: &str, script: &str) -> CommandTemplate {
        SharedCommand {
            name: name.into(),
            description: String::new(),
            script: script.into(),
            sudo: false,
            confirm: false,
            timeout_secs: None,
            only_tags: vec![],
            wait_for_restart: false,
        }
        .into_template()
    }

    #[test]
    fn export_and_parse_round_trip() {
        let mut c = template("Upgrade", "apt-get -y upgrade");
        c.sudo = true;
        c.wait_for_restart = true;
        c.timeout_secs = Some(600);
        c.only_tags = vec!["debian".into()];
        let json = export(&[c.clone(), template("Uptime", "uptime")]);
        assert!(json.contains("\"format\": \"patchbay-commands\""));
        assert!(!json.contains(&c.id.to_string()), "ids are not exported");
        let back = parse(&json).unwrap();
        assert_eq!(back.len(), 2);
        assert_eq!(back[0], SharedCommand::from(&c));
        assert_ne!(back[0].clone().into_template().id, c.id);
    }

    #[test]
    fn optional_fields_may_be_missing() {
        let json = r#"{"format":"patchbay-commands","version":1,
            "commands":[{"name":" Reboot ","script":"reboot"},{"name":"","script":"x"}]}"#;
        let c = parse(json).unwrap();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].name, "Reboot");
        assert!(!c[0].sudo && c[0].only_tags.is_empty());
    }

    #[test]
    fn rejects_other_files() {
        assert!(parse("not json").unwrap_err().contains("not valid JSON"));
        assert!(
            parse(r#"{"servers":[]}"#)
                .unwrap_err()
                .contains("not a Patchbay")
        );
        let other = r#"{"format":"something","version":1,"commands":[]}"#;
        assert!(parse(other).unwrap_err().contains("format \"something\""));
        let newer = r#"{"format":"patchbay-commands","version":2,"commands":[]}"#;
        assert!(parse(newer).unwrap_err().contains("newer Patchbay"));
    }

    #[test]
    fn conflicts_by_name_or_script() {
        let existing = [template("Upgrade", "apt-get -y upgrade")];
        let c = |name: &str, script: &str| SharedCommand::from(&template(name, script));
        assert_eq!(
            c("upgrade ", "other").conflict(&existing).as_deref(),
            Some("already in your commands")
        );
        assert_eq!(
            c("Upgrade all", " apt-get -y upgrade")
                .conflict(&existing)
                .as_deref(),
            Some("same script as \"Upgrade\"")
        );
        let mut with_sudo = c("Upgrade as root", "apt-get -y upgrade");
        with_sudo.sudo = true;
        assert_eq!(with_sudo.conflict(&existing), None);
        assert_eq!(c("Uptime", "uptime").conflict(&existing), None);
    }
}
