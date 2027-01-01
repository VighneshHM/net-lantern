//! The `netlantern` executable's building blocks, split out of `main.rs` so the
//! integration tests can reach them.

pub mod app;
pub mod cli;
pub mod demo_day;
pub mod host;
#[cfg(windows)]
pub mod instance;
pub mod logging;
pub mod notify;
pub mod report;
