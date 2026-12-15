//! The fault-injection lab: scripted faults run against the flight recorder.

pub mod bench;
pub mod demo_day;
pub mod jitter;
pub mod run;
pub mod score;
pub mod script;

pub use demo_day::{demo_day, DemoDay, DemoEpisode};
pub use jitter::{jitter, Jitter};
pub use run::{record_once, run_once, Actual, Recorded};
pub use score::{score, Class, Failure, Mark, Report};
pub use script::{load_scripts, Expected, LabError, LabScript, Loaded, Sleep};
