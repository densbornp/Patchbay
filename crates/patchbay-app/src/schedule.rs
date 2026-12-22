//! Checking the servers for updates regularly, with a desktop notification on news.

use chrono::{DateTime, TimeDelta, Utc};
use patchbay_core::config::Server;
use patchbay_core::status::StatusMap;

/// Choices in the settings, in hours (0 = off).
pub const INTERVALS: [Interval; 5] = [
    Interval(0),
    Interval(6),
    Interval(12),
    Interval(24),
    Interval(168),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Interval(pub u64);

impl std::fmt::Display for Interval {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            0 => f.write_str("Never"),
            24 => f.write_str("Every day"),
            168 => f.write_str("Every week"),
            h => write!(f, "Every {h} hours"),
        }
    }
}

/// Whether it's time for the next check. `last_try` is the last scheduled one since the
/// app was started; before the first one, the age of the results counts.
pub fn due(
    hours: u64,
    last_try: Option<DateTime<Utc>>,
    servers: &[Server],
    status: &StatusMap,
    now: DateTime<Utc>,
) -> bool {
    if hours == 0 || servers.is_empty() {
        return false;
    }
    let old = |t: DateTime<Utc>| now - t >= TimeDelta::hours(hours.min(24 * 365) as i64);
    match last_try {
        Some(t) => old(t),
        None => servers
            .iter()
            .any(|s| status.get(&s.id).is_none_or(|st| old(st.checked_at))),
    }
}

/// Text for a notification, or `None` if the check found nothing that wasn't known before.
pub fn news(servers: &[Server], before: &StatusMap, after: &StatusMap) -> Option<String> {
    let is_news = servers.iter().any(|s| {
        let Some(new) = after.get(&s.id) else {
            return false;
        };
        let old = before.get(&s.id).filter(|o| !o.outdated);
        (new.needs_updates() && old.is_none_or(|o| new.updates > o.updates))
            || (new.needs_updates() && old.is_none_or(|o| new.security > o.security))
            || (new.needs_restart() && old.is_none_or(|o| !o.restart))
    });
    if !is_news {
        return None;
    }
    let current = || servers.iter().filter_map(|s| after.get(&s.id));
    let updates = current().filter(|s| s.needs_updates()).count();
    let restarts = current().filter(|s| s.needs_restart()).count();
    let security: u32 = current()
        .filter(|s| s.needs_updates())
        .map(|s| s.security)
        .sum();
    let count = |n: usize, one: &str, many: &str| match n {
        1 => format!("1 server {one}"),
        n => format!("{n} servers {many}"),
    };
    let mut lines = vec![];
    if updates > 0 {
        let mut line = count(updates, "needs updates", "need updates");
        if security > 0 {
            line += &format!(" ({security} security)");
        }
        lines.push(line);
    }
    if restarts > 0 {
        lines.push(count(restarts, "needs a restart", "need a restart"));
    }
    Some(lines.join("\n"))
}

/// Shows a desktop notification. It's only a convenience, so errors are just logged.
pub fn notify(text: String) {
    // The notification services are called synchronously: not on the UI thread.
    std::thread::spawn(move || {
        #[cfg(target_os = "macos")]
        let _ = notify_rust::set_application("com.burningstack.Patchbay");
        let mut n = notify_rust::Notification::new();
        n.appname("Patchbay").summary("Patchbay").body(&text);
        #[cfg(target_os = "linux")]
        n.icon(crate::APP_ID)
            .hint(notify_rust::Hint::DesktopEntry(crate::APP_ID.into()));
        if let Err(e) = n.show() {
            tracing::warn!(error = %e, "could not show a notification");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use patchbay_core::status::ServerStatus;
    use uuid::Uuid;

    fn server() -> Server {
        Server {
            id: Uuid::new_v4(),
            name: "s".into(),
            host: "h".into(),
            port: 22,
            user: "u".into(),
            auth: Default::default(),
            tags: vec![],
            jump_host: None,
        }
    }

    fn status(updates: u32, security: u32, restart: bool, hours_ago: i64) -> ServerStatus {
        ServerStatus {
            checked_at: Utc::now() - TimeDelta::hours(hours_ago),
            os: String::new(),
            updates,
            security,
            restart,
            outdated: false,
        }
    }

    #[test]
    fn due_by_age_then_by_last_try() {
        let s = [server()];
        let now = Utc::now();
        let at = |h| StatusMap::from([(s[0].id, status(0, 0, false, h))]);
        assert!(!due(0, None, &s, &at(100), now), "off");
        assert!(!due(24, None, &[], &at(100), now), "no servers");
        assert!(due(24, None, &s, &StatusMap::new(), now), "never checked");
        assert!(due(24, None, &s, &at(25), now));
        assert!(!due(24, None, &s, &at(23), now));
        // An unreachable server keeps its old result: don't try again every 30 s.
        let tried = Some(now - TimeDelta::hours(1));
        assert!(!due(24, tried, &s, &at(100), now));
        assert!(due(1, tried, &s, &at(0), now));
    }

    #[test]
    fn only_news_are_reported() {
        let s = [server(), server()];
        let map = |a: ServerStatus, b: ServerStatus| StatusMap::from([(s[0].id, a), (s[1].id, b)]);
        let before = map(status(3, 1, false, 24), status(0, 0, false, 24));
        assert_eq!(news(&s, &before, &before), None);
        let fewer = map(status(1, 0, false, 0), status(0, 0, false, 0));
        assert_eq!(news(&s, &before, &fewer), None);
        let after = map(status(4, 2, false, 0), status(1, 0, true, 0));
        assert_eq!(
            news(&s, &before, &after).as_deref(),
            Some("2 servers need updates (2 security)\n1 server needs a restart")
        );
        assert!(news(&s, &StatusMap::new(), &before).is_some());
    }
}
