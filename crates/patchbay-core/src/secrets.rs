//! Passwords and passphrases.
//!
//! Secrets live in memory for the running session and, if the user wants, in the
//! OS keyring (Secret Service on Linux, Credential Manager on Windows, Keychain on
//! macOS) under service `patchbay`, account `<server id>/<kind>`. They are never
//! written to the config file.
//!
//! Keyring calls block (D-Bus, possibly an unlock prompt), so call [`SecretStore::get`]
//! and friends from a blocking context, e.g. `tokio::task::spawn_blocking`.

use std::collections::HashMap;
use std::sync::Mutex;

use uuid::Uuid;

const SERVICE: &str = "patchbay";

/// Which secret of a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecretKind {
    /// SSH login password (`auth = password`).
    Password,
    /// Passphrase of the private key file (`auth = key_file`).
    KeyPassphrase,
    /// Password for `sudo` on the server.
    SudoPassword,
}

impl SecretKind {
    fn key(self) -> &'static str {
        match self {
            SecretKind::Password => "password",
            SecretKind::KeyPassphrase => "key-passphrase",
            SecretKind::SudoPassword => "sudo-password",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SecretKind::Password => "Password",
            SecretKind::KeyPassphrase => "Key passphrase",
            SecretKind::SudoPassword => "sudo password",
        }
    }

    pub const ALL: [SecretKind; 3] = [
        SecretKind::Password,
        SecretKind::KeyPassphrase,
        SecretKind::SudoPassword,
    ];
}

pub struct SecretStore {
    memory: Mutex<HashMap<(Uuid, SecretKind), String>>,
    use_keyring: bool,
}

impl std::fmt::Debug for SecretStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecretStore")
            .field("use_keyring", &self.use_keyring)
            .finish_non_exhaustive() // never print secrets
    }
}

impl SecretStore {
    /// Uses the OS keyring if one is reachable, else memory only.
    pub fn new() -> Self {
        let use_keyring = match keyring::Entry::store_status() {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!(error = %e, "no OS keyring available, secrets stay in memory");
                false
            }
        };
        Self {
            memory: Mutex::default(),
            use_keyring,
        }
    }

    /// Never touches the OS keyring (tests, or when the user opts out).
    pub fn memory_only() -> Self {
        Self {
            memory: Mutex::default(),
            use_keyring: false,
        }
    }

    pub fn keyring_available(&self) -> bool {
        self.use_keyring
    }

    pub fn get(&self, server: Uuid, kind: SecretKind) -> Option<String> {
        if let Some(s) = self.memory.lock().unwrap().get(&(server, kind)) {
            return Some(s.clone());
        }
        let secret = self.entry(server, kind)?.get_password().ok()?;
        self.memory
            .lock()
            .unwrap()
            .insert((server, kind), secret.clone());
        Some(secret)
    }

    /// Stores a secret for this session; with `remember` also in the OS keyring.
    pub fn set(
        &self,
        server: Uuid,
        kind: SecretKind,
        secret: String,
        remember: bool,
    ) -> Result<(), String> {
        let result = match (remember, self.entry(server, kind)) {
            (true, Some(entry)) => entry.set_password(&secret).map_err(|e| e.to_string()),
            (true, None) if self.use_keyring => Err("keyring entry unavailable".into()),
            _ => Ok(()),
        };
        self.memory.lock().unwrap().insert((server, kind), secret);
        result
    }

    /// Forgets a secret in memory and in the keyring (e.g. after it was rejected).
    pub fn forget(&self, server: Uuid, kind: SecretKind) {
        self.memory.lock().unwrap().remove(&(server, kind));
        if let Some(entry) = self.entry(server, kind) {
            match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => {}
                Err(e) => tracing::warn!(error = %e, "could not delete keyring entry"),
            }
        }
    }

    pub fn forget_server(&self, server: Uuid) {
        for kind in SecretKind::ALL {
            self.forget(server, kind);
        }
    }

    /// Whether a secret is known, without asking the keyring to unlock for nothing.
    pub fn has_in_memory(&self, server: Uuid, kind: SecretKind) -> bool {
        self.memory.lock().unwrap().contains_key(&(server, kind))
    }

    fn entry(&self, server: Uuid, kind: SecretKind) -> Option<keyring::Entry> {
        if !self.use_keyring {
            return None;
        }
        keyring::Entry::new(SERVICE, &format!("{server}/{}", kind.key())).ok()
    }
}

impl Default for SecretStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_roundtrip() {
        let s = SecretStore::memory_only();
        let id = Uuid::new_v4();
        assert_eq!(s.get(id, SecretKind::Password), None);
        s.set(id, SecretKind::Password, "pw".into(), true).unwrap();
        assert_eq!(s.get(id, SecretKind::Password).as_deref(), Some("pw"));
        assert_eq!(s.get(id, SecretKind::SudoPassword), None);
        s.forget_server(id);
        assert_eq!(s.get(id, SecretKind::Password), None);
    }

    #[test]
    fn debug_does_not_leak() {
        let s = SecretStore::memory_only();
        s.set(
            Uuid::new_v4(),
            SecretKind::Password,
            "hunter2".into(),
            false,
        )
        .unwrap();
        assert!(!format!("{s:?}").contains("hunter2"));
    }
}

/// Writes to the real OS keyring – run manually: `cargo test -p patchbay-core -- --ignored keyring`
#[cfg(test)]
#[test]
#[ignore]
fn keyring_roundtrip() {
    let s = SecretStore::new();
    assert!(s.keyring_available(), "no OS keyring");
    let id = Uuid::new_v4();
    s.set(id, SecretKind::SudoPassword, "test-secret".into(), true)
        .unwrap();
    // A fresh store has nothing in memory, so this must come from the keyring.
    let fresh = SecretStore::new();
    assert_eq!(
        fresh.get(id, SecretKind::SudoPassword).as_deref(),
        Some("test-secret")
    );
    fresh.forget_server(id);
    assert_eq!(SecretStore::new().get(id, SecretKind::SudoPassword), None);
}
