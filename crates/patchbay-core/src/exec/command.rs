use crate::config::CommandTemplate;

/// Builds the command line sent to the server.
///
/// With `sudo = true` the whole script runs as root through `sudo -n sh -c '...'`
/// (`-n` = never prompt: fails immediately if sudo would need a password, instead
/// of hanging). Password-based sudo comes with the keyring in phase 4.
pub fn remote_command(cmd: &CommandTemplate) -> String {
    if cmd.sudo {
        format!("sudo -n sh -c {}", shell_quote(&cmd.script))
    } else {
        cmd.script.clone()
    }
}

/// POSIX single-quote escaping: `it's` -> `'it'\''s'`.
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_single_quotes() {
        assert_eq!(shell_quote("echo 'hi'"), r"'echo '\''hi'\'''");
    }

    #[test]
    fn sudo_wraps_whole_script() {
        let cmd: CommandTemplate = toml::from_str(
            "name = \"x\"\nscript = \"apt-get update && apt-get -y upgrade\"\nsudo = true",
        )
        .unwrap();
        assert_eq!(
            remote_command(&cmd),
            "sudo -n sh -c 'apt-get update && apt-get -y upgrade'"
        );
    }
}
