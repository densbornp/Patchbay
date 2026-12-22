//! Core of Patchbay: everything that is not GUI.
//!
//! * [`config`]  – servers, groups and predefined commands (TOML on disk)
//! * [`ssh`]     – connecting, authenticating and host-key verification
//! * [`exec`]    – running a command on one or many servers, streaming output as events
//! * [`secrets`] – passwords/passphrases in memory and the OS keyring
//! * [`history`] – past jobs with their output, export as text
//! * [`status`]  – pending updates per server, from the built-in check
//! * [`update`]  – checking GitHub releases, downloading and installing a new version
//!
//! The GUI crate only talks to this crate through [`exec::run_job`] and the
//! [`exec::ExecEvent`] stream, so the core can be tested (and later reused by a CLI)
//! without any UI.

pub mod config;
pub mod error;
pub mod exec;
pub mod history;
pub mod secrets;
pub mod ssh;
pub mod status;
pub mod update;

pub use error::{Error, Result};
pub use secrets::{SecretKind, SecretStore};
