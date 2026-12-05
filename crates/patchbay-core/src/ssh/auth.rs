//! Resolves an [`AuthMethod`](crate::config::AuthMethod) into credentials:
//! ssh-agent, key file (+ passphrase from keyring) or password from keyring.
//!
//! TODO (phase 2): agent via `russh::keys::agent`, key files via `russh::keys::load_secret_key`.
//! TODO (phase 4): secrets via the `keyring` crate (Secret Service / Windows Credential
//! Manager / macOS Keychain). Secrets are never written to the TOML config.
