//! Many jittered runs of every lab script, scored into one report.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

use crate::{jitter, load_scripts, run_once, score, Jitter, LabError, Loaded, Mark, Report};

/// How long one run may take, in wall-clock time, before it counts as stuck.
const RUN_TIMEOUT: Duration = Duration::from_secs(60);

pub struct BenchOptions {
    pub dir: PathBuf,
    pub runs: u32,
    pub seed: u64,
    pub filter: Option<String>,
    pub workers: usize,
}

type Outcome = Result<Vec<Mark>, String>;

/// Run one job on its own thread, so a hung run can be abandoned.
fn run_job(loaded: &Loaded, j: Jitter) -> Outcome {
    let (tx, rx) = mpsc::channel();
    let owned = loaded.clone();
    std::thread::spawn(move || {
        let _ = tx.send(run_once(&owned, j));
    });
    match rx.recv_timeout(RUN_TIMEOUT) {
        Ok(Ok(actual)) => Ok(score(&loaded.script.expect, &actual, j.shift_s)),
        Ok(Err(e)) => Err(e.to_string()),
        Err(mpsc::RecvTimeoutError::Timeout) => Err("timed out".to_string()),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err("run panicked".to_string()),
    }
}

/// Loads the scripts (an error stops everything), keeps those whose name contains `filter`,
/// runs each `runs` times (run r uses `jitter(seed, name, r)`), and scores them.
pub fn bench(opts: &BenchOptions) -> Result<Report, LabError> {
    let mut scripts = load_scripts(&opts.dir)?;
    if let Some(f) = &opts.filter {
        scripts.retain(|l| l.script.name.contains(f.as_str()));
        if scripts.is_empty() {
            return Err(LabError::Usage(format!("no lab script matches \"{f}\"")));
        }
    }
    let jobs: Vec<(usize, u32, Jitter)> = scripts
        .iter()
        .enumerate()
        .flat_map(|(i, l)| {
            (0..opts.runs).map(move |r| (i, r, jitter(opts.seed, &l.script.name, r)))
        })
        .collect();
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<Outcome>>> = Mutex::new(vec![None; jobs.len()]);
    std::thread::scope(|s| {
        for _ in 0..opts.workers.max(1) {
            s.spawn(|| loop {
                let n = next.fetch_add(1, Ordering::SeqCst);
                let Some(&(i, _, j)) = jobs.get(n) else { break };
                let outcome = run_job(&scripts[i], j);
                results.lock().unwrap()[n] = Some(outcome);
            });
        }
    });
    let mut report = Report {
        seed: opts.seed,
        ..Report::default()
    };
    let results = results.into_inner().unwrap();
    for ((i, r, j), outcome) in jobs.into_iter().zip(results) {
        let outcome = outcome.unwrap_or_else(|| Err("run never finished".to_string()));
        report.add(&scripts[i].script.name, r, j, outcome);
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn a_filter_matching_no_script_is_an_error() {
        let opts = BenchOptions {
            dir: Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
            runs: 1,
            seed: 1,
            filter: Some("zzz".into()),
            workers: 1,
        };
        assert!(matches!(bench(&opts), Err(LabError::Usage(_))));
    }
}
