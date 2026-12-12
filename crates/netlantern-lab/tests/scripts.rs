//! Every lab script in `scenarios/lab` passes once, so `cargo test` keeps the lab honest.

use std::path::Path;

use netlantern_lab::bench::{bench, BenchOptions};

#[test]
fn every_lab_script_passes_once() {
    let opts = BenchOptions {
        dir: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenarios/lab"),
        runs: 1,
        seed: 1,
        filter: None,
        workers: std::thread::available_parallelism().map_or(1, usize::from),
    };
    let report = bench(&opts).expect("the lab scripts load");
    assert_eq!(report.accuracy(), Some(1.0), "\n{}", report.render());
}
