use crate::config::CommandTemplate;

/// Command lines needed to run a template on a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// Run as the login user.
    Plain(String),
    /// Run through sudo; how depends on whether sudo needs a password there.
    Sudo {
        /// `sudo -n`: works if sudo needs no password (NOPASSWD or root).
        no_password: String,
        /// `sudo -S`: the password is written to stdin, then stdin is redirected
        /// to /dev/null so the script itself can never read the password.
        with_password: String,
    },
}

/// Exit 0 iff sudo works without a password (locale-independent check).
pub const SUDO_NOPASSWD_CHECK: &str = "sudo -n true";
/// Exit 0 iff the password on stdin is accepted (`-k`: ignore cached credentials).
pub const SUDO_PASSWORD_CHECK: &str = "sudo -S -k -p '' true";

pub fn plan(cmd: &CommandTemplate) -> Plan {
    if !cmd.sudo {
        return Plan::Plain(cmd.script.clone());
    }
    Plan::Sudo {
        no_password: format!("sudo -n sh -c {}", shell_quote(&cmd.script)),
        with_password: format!(
            "sudo -S -p '' sh -c {}",
            shell_quote(&format!("exec </dev/null; {}", cmd.script))
        ),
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
            plan(&cmd),
            Plan::Sudo {
                no_password: "sudo -n sh -c 'apt-get update && apt-get -y upgrade'".into(),
                with_password:
                    "sudo -S -p '' sh -c 'exec </dev/null; apt-get update && apt-get -y upgrade'"
                        .into(),
            }
        );
    }
}
