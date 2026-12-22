//! The flight recorder: per-second assessment, episodes and (later) verdicts.

mod assess;
mod config;
mod evidence;
mod model;
mod path;
mod probe;
mod runner;
mod targets;
mod tracker;
mod verdict;

pub use assess::{assess, Assessment};
pub(crate) use config::ms;
pub use config::{RecorderConfig, RecorderRetention};
pub use evidence::evidence_lines;
pub use model::{
    Confidence, Culprit, Episode, EpisodeId, EpisodeKind, Evidence, Layer, LayerState, LinkKind,
    LinkSnapshot, Missing, Probe, Second, SubCause, Verdict,
};
pub use path::{hop_kind, needs_retrace, trace, HopKind, RoutePath};
pub use runner::{Recorder, RecorderState, RecorderStatus};
pub use tracker::{EpisodeTracker, TrackerOutput};
pub use verdict::{judge, EpisodeInput};

#[cfg(test)]
pub(crate) mod testutil {
    use super::*;

    /// A healthy second at `s` seconds: Wi-Fi connected, router and internet
    /// answering, no upstream hops, no ISP hop, no DNS check.
    pub fn sec(s: i64) -> Second {
        Second {
            at: s * 1000,
            link: LinkSnapshot {
                kind: LinkKind::Wifi,
                connected: true,
                rssi_dbm: Some(-50),
                bssid: None,
            },
            events: vec![],
            router: Probe::Answered { rtt_ms: 2.0 },
            upstream: vec![],
            isp: Probe::NotProbed,
            internet: Probe::Answered { rtt_ms: 20.0 },
            internet_tcp: false,
            dns: Probe::NotProbed,
            portal: None,
        }
    }
}
