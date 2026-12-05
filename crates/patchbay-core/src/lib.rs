//! Core of Patchbay: everything that is not GUI.
//!
//! * [`config`]  – servers, groups and predefined commands (TOML on disk)
//! * [`ssh`]     – connecting, authenticating and host-key verification
//! * [`exec`]    – running a command on one or many servers, streaming output as events
//!
//! The GUI crate only talks to this crate through [`exec::Executor`] and the
//! [`exec::ExecEvent`] stream, so the core can be tested (and later reused by a CLI)
//! without any UI.

pub mod config;
pub mod error;
pub mod exec;
pub mod ssh;

pub use error::{Error, Result, SecretKind};
