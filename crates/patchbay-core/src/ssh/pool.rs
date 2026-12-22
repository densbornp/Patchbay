//! Keeps SSH connections open between commands, so running several commands on
//! the same server (or re-running one) doesn't pay for a new handshake each time.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use tokio::sync::Mutex;
use uuid::Uuid;

use super::Session;
use crate::config::{AuthMethod, Server};

/// What a pooled connection was made with; if any of it changes, it's not reused.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ConnKey {
    host: String,
    port: u16,
    user: String,
    auth: String,
    jump_host: Option<Uuid>,
}

impl ConnKey {
    fn of(s: &Server) -> Self {
        let auth = match &s.auth {
            AuthMethod::Agent => "agent".into(),
            AuthMethod::KeyFile { path } => format!("key:{path}"),
            AuthMethod::Password => "password".into(),
        };
        Self {
            host: s.host.clone(),
            port: s.port,
            user: s.user.clone(),
            auth,
            jump_host: s.jump_host,
        }
    }
}

struct Pooled {
    session: Arc<Session>,
    key: ConnKey,
    last_used: Instant,
}

impl Pooled {
    /// Someone else holds the session: a command is running on it, or it is the jump
    /// host of another open connection. It must not be closed then.
    fn in_use(&self) -> bool {
        Arc::strong_count(&self.session) > 1
    }
}

type Slot = Arc<Mutex<Option<Pooled>>>;

pub struct SessionPool {
    /// One slot per server; its lock also prevents connecting twice at once.
    slots: std::sync::Mutex<HashMap<Uuid, Slot>>,
    /// `None`: pooling disabled, every connection is closed after use.
    idle_timeout: Option<Duration>,
    connects: AtomicUsize,
}

impl std::fmt::Debug for SessionPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionPool")
            .field("idle_timeout", &self.idle_timeout)
            .finish_non_exhaustive()
    }
}

impl SessionPool {
    pub fn new(idle_timeout: Duration) -> Self {
        Self {
            slots: Default::default(),
            idle_timeout: Some(idle_timeout),
            connects: AtomicUsize::new(0),
        }
    }

    /// A pool that never keeps connections (every run connects anew).
    pub fn disabled() -> Self {
        Self {
            idle_timeout: None,
            ..Self::new(Duration::ZERO)
        }
    }

    fn slot(&self, server: Uuid) -> Slot {
        self.slots
            .lock()
            .unwrap()
            .entry(server)
            .or_default()
            .clone()
    }

    /// Returns an open connection to `server`, reusing a pooled one if it is still
    /// alive, not idle for too long and made with the same settings. Otherwise
    /// `connect` is called. The bool says whether the connection was reused.
    pub async fn get<F, Fut, E>(
        &self,
        server: &Server,
        connect: F,
    ) -> Result<(Arc<Session>, bool), E>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<Session, E>>,
    {
        let slot = self.slot(server.id);
        let mut entry = slot.lock().await;
        let key = ConnKey::of(server);
        if let Some(p) = entry.as_mut() {
            let fresh = p.in_use() || self.idle_timeout.is_some_and(|t| p.last_used.elapsed() < t);
            if fresh && p.key == key && !p.session.is_closed() {
                p.last_used = Instant::now();
                return Ok((p.session.clone(), true));
            }
        }
        if let Some(old) = entry.take() {
            close_in_background(old.session);
        }
        let session = Arc::new(connect().await?);
        self.connects.fetch_add(1, Ordering::Relaxed);
        *entry = Some(Pooled {
            session: session.clone(),
            key,
            last_used: Instant::now(),
        });
        Ok((session, false))
    }

    /// Call when a run is done with the connection.
    pub async fn release(&self, server: Uuid) {
        let slot = self.slot(server);
        let mut entry = slot.lock().await;
        match (self.idle_timeout, entry.as_mut()) {
            (Some(_), Some(p)) => p.last_used = Instant::now(),
            (None, Some(_)) => close_in_background(entry.take().unwrap().session),
            _ => {}
        }
    }

    /// Drops a server's connection (it died, or the server was deleted).
    pub async fn invalidate(&self, server: Uuid) {
        let slot = self.slot(server);
        if let Some(old) = slot.lock().await.take() {
            close_in_background(old.session);
        }
    }

    /// Closes connections idle for longer than the timeout. Connections in use are kept,
    /// however long the command takes.
    pub fn evict_idle(&self) -> usize {
        let Some(timeout) = self.idle_timeout else {
            return 0;
        };
        let slots: Vec<Slot> = self.slots.lock().unwrap().values().cloned().collect();
        let mut evicted = 0;
        for slot in slots {
            let Ok(mut entry) = slot.try_lock() else {
                continue;
            };
            if entry.as_ref().is_some_and(|p| {
                (p.last_used.elapsed() >= timeout && !p.in_use()) || p.session.is_closed()
            }) {
                close_in_background(entry.take().unwrap().session);
                evicted += 1;
            }
        }
        evicted
    }

    /// Number of connections currently kept open.
    pub fn open_connections(&self) -> usize {
        let slots: Vec<Slot> = self.slots.lock().unwrap().values().cloned().collect();
        slots
            .iter()
            .filter(|s| s.try_lock().map_or(true, |e| e.is_some()))
            .count()
    }

    /// How many connections were established in total (for tests / diagnostics).
    pub fn connects(&self) -> usize {
        self.connects.load(Ordering::Relaxed)
    }
}

impl Default for SessionPool {
    /// Connections are closed after 5 minutes without use.
    fn default() -> Self {
        Self::new(Duration::from_secs(300))
    }
}

fn close_in_background(session: Arc<Session>) {
    if let Ok(rt) = tokio::runtime::Handle::try_current() {
        rt.spawn(async move {
            let _ = session.disconnect().await;
        });
    }
}
