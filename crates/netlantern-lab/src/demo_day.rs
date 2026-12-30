//! A day of real verdicts, recorded from the lab scripts into the `--demo` fixture.
//!
//! Each placed script runs once through the real recorder. Its episodes are
//! rebased so each starts at 0 and carry `offset_s`, how many seconds before
//! "now" the episode starts, so the demo can lay them out on today's clock.

use std::path::Path;

use netlantern_core::recorder::{Episode, Second};
use netlantern_platform::LinkEvent;
use serde::{Deserialize, Serialize};

use crate::{jitter, load_scripts, record_once, LabError, Recorded};

/// Script and `offset_s` of its first episode. A day with a bad evening.
const PLACEMENTS: &[(&str, i64)] = &[
    ("wifi-ap-went-away", 82_800),
    ("dns-down", 70_200),
    ("router-down", 61_200),
    ("router-wan-then-lan", 50_400),
    ("internet-lossy", 43_200),
    ("isp-down", 21_600),
    ("isp-flapping", 18_000),
    ("wider-internet-down", 16_200),
    ("sign-in-page", 9_000),
    ("router-slow", 3_600),
];

/// The fixture file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DemoDay {
    pub version: u32,
    pub episodes: Vec<DemoEpisode>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DemoEpisode {
    /// Seconds before "now" that the episode starts.
    pub offset_s: i64,
    pub script: String,
    pub episode: Episode,
    pub seconds: Vec<Second>,
}

fn shift_event(e: &mut LinkEvent, by: i64) {
    let at = match e {
        LinkEvent::WifiDisconnected { at, .. }
        | LinkEvent::WifiConnected { at, .. }
        | LinkEvent::WifiRoamed { at, .. }
        | LinkEvent::InterfaceDown { at }
        | LinkEvent::InterfaceUp { at }
        | LinkEvent::AddressChanged { at } => at,
    };
    *at -= by;
}

/// Subtracts the episode's start from every absolute time in it.
fn rebase(r: Recorded) -> Recorded {
    let Recorded {
        mut episode,
        mut seconds,
    } = r;
    let t0 = episode.started_at;
    episode.started_at -= t0;
    episode.ended_at -= t0;
    for ev in &mut episode.verdict.evidence {
        ev.at -= t0;
    }
    for s in &mut seconds {
        s.at -= t0;
        for ev in &mut s.events {
            shift_event(ev, t0);
        }
    }
    Recorded { episode, seconds }
}

/// Runs each placed script once with `jitter(1, script, 0)` and keeps every episode it expects.
pub fn demo_day(dir: &Path) -> Result<DemoDay, LabError> {
    let scripts = load_scripts(dir)?;
    let mut episodes = Vec::new();
    for (name, offset_s) in PLACEMENTS {
        let loaded = scripts
            .iter()
            .find(|l| l.script.name == *name)
            .ok_or_else(|| LabError::Usage(format!("demo day: no lab script named {name}")))?;
        let recorded = record_once(loaded, jitter(1, name, 0))?;
        let first = recorded.first().map_or(0, |r| r.episode.started_at);
        for r in recorded {
            // Seconds between the starts, so a repeat episode keeps its spacing.
            let gap_s = (r.episode.started_at - first) / 1000;
            let r = rebase(r);
            episodes.push(DemoEpisode {
                offset_s: offset_s - gap_s,
                script: (*name).to_string(),
                episode: r.episode,
                seconds: r.seconds,
            });
        }
    }
    episodes.sort_by_key(|e| std::cmp::Reverse(e.offset_s));
    Ok(DemoDay {
        version: 1,
        episodes,
    })
}
