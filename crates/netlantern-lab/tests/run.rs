//! Running one lab script against the real recorder on a paused clock.

use std::path::Path;

use netlantern_core::recorder::{Confidence, Culprit, EpisodeKind};
use netlantern_lab::{load_scripts, run_once, Jitter, Loaded};

fn router_down() -> Loaded {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut all = load_scripts(&dir).unwrap();
    let at = all
        .iter()
        .position(|l| l.script.name == "router-down")
        .expect("router-down fixture");
    all.remove(at)
}

#[test]
fn router_down_gives_one_router_outage() {
    let got = run_once(
        &router_down(),
        Jitter {
            phase_ms: 0,
            shift_s: 0,
        },
    )
    .unwrap();
    assert_eq!(got.len(), 1, "{got:#?}");
    let a = &got[0];
    assert_eq!(a.culprit, Culprit::Router);
    assert_eq!(a.kind, EpisodeKind::Outage);
    assert_eq!(a.confidence, Confidence::High);
    assert!(
        (49_000..=53_000).contains(&a.started_ms),
        "started at {}",
        a.started_ms
    );
}

#[test]
fn a_shift_moves_the_episode() {
    let got = run_once(
        &router_down(),
        Jitter {
            phase_ms: 500,
            shift_s: 4,
        },
    )
    .unwrap();
    assert_eq!(got.len(), 1, "{got:#?}");
    assert!(
        (53_000..=57_000).contains(&got[0].started_ms),
        "started at {}",
        got[0].started_ms
    );
}

#[test]
fn an_episode_still_open_at_the_end_is_missed() {
    // The router recovers at 80 s; at 85 s the episode has not settled.
    let mut loaded = router_down();
    loaded.script.run_s = 85;
    let got = run_once(
        &loaded,
        Jitter {
            phase_ms: 0,
            shift_s: 0,
        },
    )
    .unwrap();
    assert_eq!(got, vec![]);
}

#[test]
fn bench_is_the_same_with_one_or_four_workers() {
    use netlantern_lab::bench::{bench, BenchOptions};
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let go = |workers| {
        bench(&BenchOptions {
            dir: dir.clone(),
            runs: 3,
            seed: 1,
            filter: None,
            workers,
        })
        .unwrap()
    };
    let (one, four) = (go(1), go(4));
    assert_eq!(one.render(), four.render());
    assert_eq!(one.accuracy(), Some(1.0), "{}", one.render());
}
