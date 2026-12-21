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
        /// `sudo -S`: the password is written to stdin first.
        with_password: String,
    },
}

/// Exit 0 iff sudo works without a password (locale-independent check).
pub const SUDO_NOPASSWD_CHECK: &str = "sudo -n true";
/// Exit 0 iff the password on stdin is accepted (`-k`: ignore cached credentials).
pub const SUDO_PASSWORD_CHECK: &str = "sudo -S -k -p '' true";

/// Line written to stdin to stop a sudo command (see [`cancellable`]).
pub const CANCEL_LINE: &str = "patchbay-cancel";

/// Wraps a script that runs as root so that it can be stopped: the login user may not
/// signal root's processes, so `SIGTERM` through the SSH channel doesn't reach them.
/// Instead a watcher, also running as root, waits for [`CANCEL_LINE`] on stdin and
/// then terminates its whole process group, which includes the script's children.
///
/// The script gets /dev/null as stdin, so it can neither read the sudo password nor
/// wait for input. The watcher is started from a subshell so that a `wait` in the
/// script doesn't wait for it. It ends when the channel (stdin) is closed.
fn cancellable(script: &str) -> String {
    format!(
        "exec 3<&0 </dev/null; \
         ( while read -r l <&3; do [ \"$l\" = {CANCEL_LINE} ] && kill -TERM 0; done & ) \
         >/dev/null 2>&1; exec 3<&-; {script}"
    )
}

pub fn plan(cmd: &CommandTemplate) -> Plan {
    if !cmd.sudo {
        return Plan::Plain(cmd.script.clone());
    }
    let script = shell_quote(&cancellable(&cmd.script));
    Plan::Sudo {
        no_password: format!("sudo -n sh -c {script}"),
        with_password: format!("sudo -S -p '' sh -c {script}"),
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
        let Plan::Sudo {
            no_password,
            with_password,
        } = plan(&cmd)
        else {
            panic!("not a sudo plan");
        };
        assert!(no_password.starts_with("sudo -n sh -c 'exec 3<&0 </dev/null; "));
        assert!(with_password.starts_with("sudo -S -p '' sh -c 'exec 3<&0 </dev/null; "));
        for line in [no_password, with_password] {
            assert!(line.ends_with("; apt-get update && apt-get -y upgrade'"));
        }
    }
}
