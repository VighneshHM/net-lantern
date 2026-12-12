//! The fault-injection lab: scripted faults run against the flight recorder.

pub mod bench;
pub mod jitter;
pub mod run;
pub mod score;
pub mod script;

pub use jitter::{jitter, Jitter};
pub use run::{run_once, Actual};
pub use score::{score, Class, Failure, Mark, Report};
pub use script::{load_scripts, Expected, LabError, LabScript, Loaded, Sleep};
