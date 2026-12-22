//! Reads hosts from an OpenSSH client config (`~/.ssh/config`) for importing.
//!
//! Follows ssh's rules for the options Patchbay uses: blocks apply in file order to
//! every alias their `Host` patterns match (`*`, `?`, `!negation`), and the first
//! value obtained for an option wins. `Match` blocks and `Include` are not followed.

use std::path::Path;

/// One concrete `Host` alias with its effective options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshHost {
    pub alias: String,
    /// `HostName`, or the alias itself.
    pub hostname: String,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub identity_file: Option<String>,
    /// The jump host(s) this host is only reachable through.
    pub proxy_jump: Option<String>,
    /// A command that makes the connection (not supported).
    pub proxy_command: Option<String>,
}

#[derive(Debug, Default)]
struct Block {
    /// `None` = before the first `Host` line (applies to all), or a `Match` block.
    patterns: Option<Vec<String>>,
    is_match: bool,
    options: Vec<(String, String)>,
}

pub fn parse(text: &str) -> Vec<SshHost> {
    let mut blocks = vec![Block::default()];
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = split_option(line);
        let key = key.to_ascii_lowercase();
        match key.as_str() {
            "host" => blocks.push(Block {
                patterns: Some(value.split_whitespace().map(unquote).collect()),
                ..Default::default()
            }),
            "match" => blocks.push(Block {
                is_match: true,
                ..Default::default()
            }),
            _ => blocks
                .last_mut()
                .unwrap()
                .options
                .push((key, unquote(value))),
        }
    }

    // Concrete aliases: Host entries without wildcards or negation.
    let mut aliases: Vec<String> = vec![];
    for b in &blocks {
        for p in b.patterns.iter().flatten() {
            if !p.contains(['*', '?', '!']) && !aliases.contains(p) {
                aliases.push(p.clone());
            }
        }
    }

    aliases
        .into_iter()
        .map(|alias| {
            let get = |name: &str| -> Option<String> {
                blocks
                    .iter()
                    .filter(|b| {
                        !b.is_match && b.patterns.as_ref().is_none_or(|p| matches(p, &alias))
                    })
                    .flat_map(|b| &b.options)
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| v.clone())
            };
            SshHost {
                hostname: get("hostname")
                    .map(|h| h.replace("%h", &alias).replace("%%", "%"))
                    .unwrap_or_else(|| alias.clone()),
                user: get("user"),
                port: get("port").and_then(|p| p.parse().ok()),
                identity_file: get("identityfile"),
                proxy_jump: get("proxyjump").filter(|v| v != "none"),
                proxy_command: get("proxycommand").filter(|v| v != "none"),
                alias,
            }
        })
        .collect()
}

pub async fn read(path: &Path) -> std::io::Result<Vec<SshHost>> {
    Ok(parse(&tokio::fs::read_to_string(path).await?))
}

/// `Key value`, `Key=value` or `Key = value`.
fn split_option(line: &str) -> (&str, &str) {
    let end = line
        .find(|c: char| c.is_whitespace() || c == '=')
        .unwrap_or(line.len());
    let (key, rest) = line.split_at(end);
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('=').unwrap_or(rest).trim();
    (key, rest)
}

fn unquote(s: &str) -> String {
    s.trim().trim_matches('"').to_string()
}

/// ssh's Host matching: any positive pattern matches and no negated one does.
fn matches(patterns: &[String], alias: &str) -> bool {
    let mut hit = false;
    for p in patterns {
        if let Some(neg) = p.strip_prefix('!') {
            if glob(neg, alias) {
                return false;
            }
        } else if glob(p, alias) {
            hit = true;
        }
    }
    hit
}

fn glob(pattern: &str, s: &str) -> bool {
    fn go(p: &[u8], s: &[u8]) -> bool {
        match (p.first(), s.first()) {
            (None, None) => true,
            (Some(b'*'), _) => go(&p[1..], s) || (!s.is_empty() && go(p, &s[1..])),
            (Some(b'?'), Some(_)) => go(&p[1..], &s[1..]),
            (Some(a), Some(b)) if a.eq_ignore_ascii_case(b) => go(&p[1..], &s[1..]),
            _ => false,
        }
    }
    go(pattern.as_bytes(), s.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = r#"
# global defaults
ServerAliveInterval 60

Host web-01 web-02
    HostName %h.example.lan
    User deploy

Host db-01
    HostName=10.0.0.20
    Port = 2222
    IdentityFile "~/.ssh/db key"

Host internal-*
    ProxyJump bastion

Host internal-app
    HostName 192.168.1.5

Host *.lan !nope.lan
    User lanuser

Host plain.lan nope.lan

Match host foo
    User matchuser

Host *
    User fallback
    Port 22
"#;

    fn host<'a>(hosts: &'a [SshHost], alias: &str) -> &'a SshHost {
        hosts.iter().find(|h| h.alias == alias).unwrap()
    }

    #[test]
    fn parses_concrete_hosts_only() {
        let hosts = parse(CONFIG);
        let aliases: Vec<_> = hosts.iter().map(|h| h.alias.as_str()).collect();
        assert_eq!(
            aliases,
            [
                "web-01",
                "web-02",
                "db-01",
                "internal-app",
                "plain.lan",
                "nope.lan"
            ]
        );
    }

    #[test]
    fn first_value_wins_and_wildcards_apply() {
        let hosts = parse(CONFIG);
        let web = host(&hosts, "web-02");
        assert_eq!(web.user.as_deref(), Some("deploy"));
        assert_eq!(web.hostname, "web-02.example.lan");
        assert_eq!(web.port, Some(22)); // from `Host *`
        let db = host(&hosts, "db-01");
        assert_eq!(db.hostname, "10.0.0.20");
        assert_eq!(db.port, Some(2222));
        assert_eq!(db.identity_file.as_deref(), Some("~/.ssh/db key"));
        assert_eq!(db.user.as_deref(), Some("fallback"));
        let app = host(&hosts, "internal-app");
        assert_eq!(app.proxy_jump.as_deref(), Some("bastion"));
        assert_eq!(app.hostname, "192.168.1.5");
    }

    #[test]
    fn negation_and_match_blocks() {
        let hosts = parse(CONFIG);
        assert_eq!(host(&hosts, "plain.lan").user.as_deref(), Some("lanuser"));
        assert_eq!(host(&hosts, "nope.lan").user.as_deref(), Some("fallback"));
        assert_eq!(host(&hosts, "nope.lan").hostname, "nope.lan");
    }
}
