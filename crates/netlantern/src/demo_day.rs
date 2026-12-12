//! The recorded day a bare `--demo` starts with, so the recorder screen has
//! something to show. The fixture is made by `netlantern-lab`'s demo-day
//! command; its times are rebased so each episode starts at 0.

use netlantern_core::recorder::{Episode, Layer, Second};
use netlantern_core::{Aggregate, Store};
use netlantern_platform::LinkEvent;
use serde::Deserialize;

const FIXTURE: &str = include_str!("../demo/demo-day.json");

const DAY_MS: i64 = 86_400_000;
const BUCKET_MS: i64 = 10_000;
/// The unrecorded hour: `[now - 30_600_000, now - 27_000_000)`.
const GAP_START_AGO_MS: i64 = 30_600_000;
const GAP_END_AGO_MS: i64 = 27_000_000;

#[derive(Deserialize)]
struct DemoDay {
    episodes: Vec<DemoEpisode>,
}

#[derive(Deserialize)]
struct DemoEpisode {
    /// Seconds before "now" that the episode starts.
    offset_s: i64,
    episode: Episode,
    seconds: Vec<Second>,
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
    *at += by;
}

/// Moves every absolute time in the entry forward by `by` ms.
fn shift(entry: &mut DemoEpisode, by: i64) {
    let e = &mut entry.episode;
    e.started_at += by;
    e.ended_at += by;
    for ev in &mut e.verdict.evidence {
        ev.at += by;
    }
    for s in &mut entry.seconds {
        s.at += by;
        for ev in &mut s.events {
            shift_event(ev, by);
        }
    }
}

/// Writes the demo day ending at `now_ms` into `store`: the fixture's
/// episodes and a day of router buckets with one unrecorded hour. Returns the
/// number of episodes written.
pub async fn seed(store: &Store, now_ms: i64) -> Result<usize, String> {
    let day: DemoDay = serde_json::from_str(FIXTURE)
        .map_err(|e| format!("The built-in demo day is broken: {e}"))?;
    let mut written = 0;
    for mut entry in day.episodes {
        let by = now_ms - entry.offset_s * 1000;
        shift(&mut entry, by);
        entry.episode.network_id = None;
        store
            .insert_episode(&entry.episode, &entry.seconds)
            .await
            .map_err(|e| format!("Could not store a demo episode: {e}"))?;
        written += 1;
    }

    let gap = (now_ms - GAP_START_AGO_MS)..(now_ms - GAP_END_AGO_MS);
    let rows: Vec<Aggregate> = (0..DAY_MS / BUCKET_MS)
        .map(|i| now_ms - DAY_MS + i * BUCKET_MS)
        .filter(|start| !gap.contains(start))
        .map(|bucket_start| Aggregate {
            network_id: None,
            layer: Layer::Router,
            bucket_start,
            min_ms: Some(2.0),
            avg_ms: Some(2.0),
            max_ms: Some(2.0),
            sent: 10,
            lost: 0,
        })
        .collect();
    store
        .insert_aggregates(&rows)
        .await
        .map_err(|e| format!("Could not store the demo recording: {e}"))?;
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use netlantern_core::Db;

    const NOW: i64 = 1_800_000_000_000;

    fn store() -> Store {
        Store::new(Db::open_in_memory().unwrap())
    }

    fn fixture_len() -> usize {
        serde_json::from_str::<DemoDay>(FIXTURE)
            .unwrap()
            .episodes
            .len()
    }

    #[tokio::test]
    async fn seeding_writes_every_fixture_episode_inside_the_last_24_hours() {
        let store = store();
        let n = seed(&store, NOW).await.unwrap();
        assert_eq!(n, fixture_len());
        let stored = store.episodes(None, NOW - DAY_MS, NOW).await.unwrap();
        assert_eq!(stored.len(), n);
        for e in stored {
            assert!(e.started_at >= NOW - DAY_MS && e.started_at < NOW, "{e:?}");
            assert!(e.ended_at <= NOW, "{e:?}");
        }
    }

    #[tokio::test]
    async fn seeding_leaves_an_hour_unrecorded() {
        let store = store();
        seed(&store, NOW).await.unwrap();
        let spans = store.recorded_spans(NOW - DAY_MS, NOW).await.unwrap();
        assert_eq!(spans.len(), 2, "{spans:?}");
        let gap = spans[1].0 - spans[0].1;
        assert!((gap - 3_600_000).abs() <= 10_000, "gap was {gap} ms");
    }
}
