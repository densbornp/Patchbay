//! Configuration model and persistence.

pub mod commands_file;
mod model;
pub mod ssh_config;
mod store;

pub use model::*;
pub use store::ConfigStore;
