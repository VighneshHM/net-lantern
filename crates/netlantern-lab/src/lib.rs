//! The fault-injection lab: scripted faults run against the flight recorder.

pub mod jitter;
pub mod run;
pub mod script;

pub use jitter::{jitter, Jitter};
pub use run::{run_once, Actual};
pub use script::{load_scripts, Expected, LabError, LabScript, Loaded, Sleep};
