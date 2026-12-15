//! The demo-day fixture: a day of real verdicts recorded from the lab scripts.

use std::path::Path;

use netlantern_lab::{demo_day, load_scripts};

#[test]
fn the_demo_day_matches_its_scripts() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenarios/lab");
    let day = demo_day(&dir).unwrap();
    let scripts = load_scripts(&dir).unwrap();

    let mut at = 0;
    for l in &scripts {
        let entries: Vec<_> = day
            .episodes
            .iter()
            .filter(|e| e.script == l.script.name)
            .collect();
        if entries.is_empty() {
            continue;
        }
        assert_eq!(entries.len(), l.script.expect.len(), "{}", l.script.name);
        for (e, want) in entries.iter().zip(&l.script.expect) {
            assert_eq!(e.episode.verdict.culprit, want.culprit, "{}", e.script);
            assert_eq!(e.episode.kind, want.kind, "{}", e.script);
        }
        at += entries.len();
    }
    assert_eq!(at, day.episodes.len(), "an entry names an unknown script");
    assert!(day.episodes.len() >= 9);
    // At least one medium-confidence verdict, so the demo shows a hedged cause.
    assert!(day
        .episodes
        .iter()
        .any(|e| e.episode.verdict.confidence == netlantern_core::recorder::Confidence::Medium));

    assert!(day
        .episodes
        .windows(2)
        .all(|w| w[0].offset_s > w[1].offset_s));
    for e in &day.episodes {
        assert_eq!(e.episode.started_at, 0, "{}", e.script);
        assert!(e.seconds.iter().all(|s| s.at >= -120_000), "{}", e.script);
    }
    let json = serde_json::to_string(&day).unwrap();
    assert!(json.len() < 1_000_000, "{} bytes", json.len());
}
