//! SSH layer on top of `russh`.
//!
//! TODO (phase 2): implement [`session::Session::connect`] and [`session::Session::exec`].

pub mod auth;
pub mod known_hosts;
pub mod session;

pub use session::Session;
