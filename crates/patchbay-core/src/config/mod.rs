//! Configuration model and persistence.

mod model;
pub mod ssh_config;
mod store;

pub use model::*;
pub use store::ConfigStore;
