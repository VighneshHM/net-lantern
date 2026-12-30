//! Running one lab script against the real recorder on tokio's paused clock.
//!
//! This mirrors the rig in `netlantern-core`'s recorder tests. The store runs
//! on its own thread, but `Db` waits for it through `spawn_blocking`,
//! so the paused clock does not advance while the store works. Time is moved
//! in small steps ([`STEP`]) so the run stops at a fine grain of scenario
//! time (the sleep, the end).

use std::sync::Arc;
use std::time::Duration;

use netlantern_core::recorder::{
    Confidence, Culprit, Episode, EpisodeKind, Recorder, RecorderConfig, Second, SubCause,
};
use netlantern_core::{
    Clock, Db, EndReason, EventBus, EventKind, Monitor, MonitorConfig, NoopNotifier, ScanConfig,
    ScanManager, ScanMode, Store, SystemClock, TokioClock,
};
use netlantern_platform::SimNetwork;
use tokio::sync::broadcast;
use tokio::time::Instant;

use crate::{Jitter, LabError, Loaded};

const STEP: Duration = Duration::from_millis(100);

/// The quick scan must be done before the earliest fault starts.
const SCAN_LIMIT: Duration = Duration::from_secs(40);

/// One stored episode, as the lab compares it.
#[derive(Clone, Debug, PartialEq)]
pub struct Actual {
    pub started_ms: i64,
    pub kind: EpisodeKind,
    pub culprit: Culprit,
    pub sub_cause: Option<SubCause>,
    pub confidence: Confidence,
}

/// One stored episode with its seconds, as the recorder wrote them.
#[derive(Clone, Debug, PartialEq)]
pub struct Recorded {
    pub episode: Episode,
    pub seconds: Vec<Second>,
}

/// Runs the script once and returns the stored episodes in start order.
/// `started_ms` is milliseconds since the SimNetwork was built.
pub fn run_once(loaded: &Loaded, j: Jitter) -> Result<Vec<Actual>, LabError> {
    let (epoch, recorded) = record(loaded, j)?;
    Ok(recorded
        .into_iter()
        .map(|r| Actual {
            started_ms: r.episode.started_at - epoch,
            kind: r.episode.kind,
            culprit: r.episode.verdict.culprit,
            sub_cause: r.episode.verdict.sub_cause,
            confidence: r.episode.verdict.confidence,
        })
        .collect())
}

/// Builds a current-thread runtime with paused time, runs the script once, returns the stored episodes
/// with their seconds in start order. Times are unchanged Unix ms on the run's `TokioClock`.
pub fn record_once(loaded: &Loaded, j: Jitter) -> Result<Vec<Recorded>, LabError> {
    Ok(record(loaded, j)?.1)
}

/// The run's start (Unix ms on its clock) and the recorded episodes.
fn record(loaded: &Loaded, j: Jitter) -> Result<(i64, Vec<Recorded>), LabError> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .map_err(|e| LabError::Usage(format!("cannot build the runtime: {e}")))?;
    rt.block_on(run(loaded, j))
}

/// Lets tokio time run until `t0 + ms`, in [`STEP`]s.
async fn run_until(t0: Instant, ms: u64) {
    let target = t0 + Duration::from_millis(ms);
    while Instant::now() < target {
        tokio::time::sleep(STEP.min(target - Instant::now())).await;
    }
}

async fn run(loaded: &Loaded, j: Jitter) -> Result<(i64, Vec<Recorded>), LabError> {
    let script = &loaded.script;
    let fail = |problem: String| LabError::Script {
        file: format!("{}.json", script.name),
        problem,
    };

    let sim = Arc::new(
        SimNetwork::from_json(&script.scenario_json(&loaded.base_json, j.shift_s))
            .map_err(|e| fail(e.to_string()))?,
    );
    let t0 = Instant::now();
    let clock = Arc::new(TokioClock::new(SystemClock.now_ms()));
    let epoch = clock.now_ms();
    let store = Store::new(Db::open_in_memory().map_err(|e| fail(e.to_string()))?);
    let bus = Arc::new(EventBus::new(16_384));
    let mut rx = bus.subscribe();
    let scans = Arc::new(ScanManager::new(
        sim.clone(),
        sim.clone(),
        Arc::clone(&bus),
        store.clone(),
        ScanConfig::default(),
    ));
    scans
        .start(ScanMode::Quick)
        .await
        .map_err(|e| fail(format!("quick scan: {e}")))?;
    loop {
        match rx.recv().await {
            Ok(e) if matches!(e.kind, EventKind::ScanDone { .. }) => break,
            Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
            Err(e) => return Err(fail(format!("event bus closed: {e}"))),
        }
    }
    drop(rx);
    if t0.elapsed() >= SCAN_LIMIT {
        return Err(fail(format!(
            "the quick scan took {:?}, past the earliest fault",
            t0.elapsed()
        )));
    }

    let monitor = Arc::new(Monitor::new(
        sim.clone(),
        sim.clone(),
        store.clone(),
        Arc::clone(&bus),
        Arc::clone(&scans),
        Arc::new(NoopNotifier),
        clock.clone(),
        MonitorConfig::default(),
    ));
    monitor.start();

    // Start the recorder at the next whole scenario second, plus the phase.
    let elapsed = t0.elapsed().as_millis() as u64;
    run_until(t0, (elapsed / 1000 + 1) * 1000 + j.phase_ms).await;
    let recorder = Recorder::new(
        sim.clone(),
        sim.clone(),
        store.clone(),
        Arc::clone(&bus),
        Arc::clone(&monitor),
        clock.clone(),
        RecorderConfig::default(),
    );
    recorder.start();

    let end_ms = script.run_s * 1000;
    if let Some(sleep) = script.sleep {
        let at = sleep.at_ms + j.shift_s * 1000;
        if at <= end_ms {
            run_until(t0, at).await;
            clock.jump((sleep.for_s * 1000) as i64);
        }
    }
    run_until(t0, end_ms).await;

    // Stopping discards an episode still open, so the run always returns.
    recorder.stop().await;
    monitor.stop(EndReason::Quit).await;
    let mut episodes = store
        .episodes(None, i64::MIN, i64::MAX)
        .await
        .map_err(|e| fail(format!("reading episodes: {e}")))?;
    episodes.sort_by_key(|e| e.started_at);
    let mut out = Vec::with_capacity(episodes.len());
    for e in episodes {
        let id =
            e.id.ok_or_else(|| fail("a stored episode has no id".into()))?;
        let (episode, seconds) = store
            .episode(id)
            .await
            .map_err(|err| fail(format!("reading episode {id:?}: {err}")))?
            .ok_or_else(|| fail(format!("episode {id:?} vanished")))?;
        out.push(Recorded { episode, seconds });
    }
    Ok((epoch, out))
}
