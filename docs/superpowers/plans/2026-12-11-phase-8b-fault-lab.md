# Phase 8b: Fault-Injection Lab Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Prove how accurate the flight recorder's verdict is. Timed fault scripts run the real recorder against the simulator many times with timing jitter, and a benchmark prints the confusion matrix and the accuracy. A real-hardware runbook, with a results log and a tally command, measures accuracy on real networks.

**Architecture:**
- **Simulator:** gains three timeline targets: the adapter going away, DNS going down, and a sign-in page.
- **New crate `crates/netlantern-lab`** (`publish = false`), which holds:
  - the lab-script format: a base scenario plus faults plus the expected episodes;
  - a runner that drives the real `Recorder` on a paused tokio clock against `SimNetwork`;
  - scoring and the confusion matrix;
  - a bench binary.
- **`xtask`:** stays light. `recorder-bench` runs the lab binary as a child process, and `lab-tally` counts the real-hardware results log.
- **Engine:** the recorder engine in `netlantern-core` is changed only where the bench shows a wrong verdict. Each such fix gets a unit test in the module that owns it.

**Tech Stack:** Rust (tokio with `test-util` for the paused clock, serde_json), the existing `SimNetwork` and `Recorder`.

**Spec:** `docs/superpowers/specs/2026-12-09-flight-recorder-and-office-design.md`:
- read section 5.1: the verdict list, and the paragraph headed "Fault-injection lab";
- read sections 7 and 8;
- read section 12, which records what the engine settled on in 8a. The lab's expectations follow it: 12.6's deviations are the intended behaviour, not bugs.

**Branch:** `phase-8b-fault-lab`, cut from `test` (see `docs/RELEASING.md`). The PR goes into `test`.

## Global Constraints

- **Target** (spec 5.1 and 7): 100% of scripted scenarios correct. A "not sure" verdict is correct only where the script expects `not_sure`.
- **Real runbook target** (spec 5.1 and 7): at least 90% correct over at least 30 runs, and zero wrong "ISP" verdicts. Wrong "Internet connection (ISP or beyond)" verdicts count as wrong "ISP" verdicts too, because the report puts both on the ISP side (spec 5.1).
- **Read-only engine:** the lab must not change recorder defaults (`RecorderConfig::default()`, spec 12.1) to make scripts pass. A default may change only for a real-world reason. That reason goes in the commit and in spec section 13.
- **No radio scans:** nothing in the lab calls `Platform::wifi_scan`.
- **Deterministic:** the same `--seed` gives the same jitter and the same result. Use no randomness source other than the seeded generator in Task 2. Never use `std`'s `DefaultHasher` for seeding, because its output is not stable across Rust versions.
- **Builds and commits:**
  - Build with `CARGO_TARGET_DIR=C:/Users/vighn/AppData/Local/Temp/nl-target`. The author's own `netlantern.exe` may lock `target\debug`; never kill it.
  - Commit messages are one plain sentence, with no prefix, no body and no co-author trailer.
- **Checks before each commit:** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and the task's tests.

## Review Focus

1. **A lab script with a mistake.** Examples: an unknown culprit name, a timeline entry that names no target, a missing base file, a fault before 40 s. The bench stops with an error naming the file and the problem. It does not panic in a worker thread or skip the script. Owned by Task 2: `a_bad_script_names_the_file_and_the_problem`.
2. **A `--script` filter that matches nothing.** The bench exits with an error. It never prints "100% of 0 runs". Owned by Task 4 (`an_empty_report_has_no_accuracy`) and Task 5 (`a_filter_matching_no_script_is_an_error`).
3. **An episode still open when a run ends.** Stopping the recorder drops it, so it counts as missed, and the run does not hang. Owned by Task 3: `an_episode_still_open_at_the_end_is_missed`.
4. **A malformed row in the real results log** (a wrong culprit word, a missing column). The tally rejects it with the line number; it does not silently miscount. Owned by Task 8: `a_malformed_row_names_its_line`.
5. **A run that never finishes in real time** (a deadlock under the paused clock). It is cut after 60 s of wall time and counted as a failed run with the reason "timed out". The bench never hangs. Owned by Task 5. The implementation is the per-run thread timeout; it is not unit-tested because a test would have to deadlock on purpose.

---

## The lab-script format (defined in Task 2, used everywhere after)

A script lives in `scenarios/lab/<name>.json`. Its base scenario lives in `scenarios/lab/base/<base>.json`; a base is an ordinary `SimNetwork` scenario with no faults.

```json
{
  "name": "router-down",
  "description": "The router stops answering ping and ARP while this PC stays on Ethernet.",
  "base": "ethernet-cgnat",
  "timeline": [
    { "ip": "192.168.1.1", "from_s": 50, "until_s": 80, "set": { "ping_ms": null, "arp": false } }
  ],
  "link_events": [],
  "sleep": null,
  "run_s": 130,
  "expect": [
    { "at_s": 50, "kind": "outage", "culprit": "router", "confidence": "high" }
  ]
}
```

These are the rules:

- **`timeline` and `link_events`:** use exactly the sim's own formats (`crates/netlantern-platform/src/sim/scenario.rs`). They are appended to the base's own lists.
- **Fault start times:** every script entry's `from_s`, and every link event's `at_s`, is either 0 (a whole-run condition) or at least 40. Faults start after the quick scan and the first route trace.
- **`sleep`:** `{ "at_ms": 65500, "for_s": 600 }`. At `at_ms` scenario milliseconds, the clock jumps forward `for_s` seconds without tokio time moving. This is `TokioClock::jump`, as in the 8a sleep test.
- **`expect`:**
  - It lists the stored episodes, in start order.
  - `[]` means no episode may be stored.
  - `sub_cause` and `confidence` are optional. When one is absent, it is not checked.
  - Names are the engine's serde names. Culprits are `wifi_connection`, `adapter`, `router`, `modem_or_upstream`, `isp`, `internet_beyond`, `wider_internet`, `dns`, `sign_in_page` and `not_sure`. Kinds are `outage` and `degradation`.
- **Jitter** (Task 2) shifts every script entry, link event and the sleep later by `shift_s` whole seconds (0 to 4). It also starts the recorder `phase_ms` (0 to 999) into a second. Base timelines are never shifted.

## Scoring (defined in Task 4)

- The stored episodes are sorted by `started_at`, and the i-th expected episode is paired with the i-th actual one.
- A pair is **correct** when all of these hold:
  - the culprits are equal;
  - the kinds are equal;
  - the sub-cause is equal, if the script expects one;
  - the confidence is equal, if the script expects one;
  - the actual start, in ms since the simulator was built, is within `[(at_s + shift_s)·1000 − 1000, (at_s + shift_s)·1000 + 3000]`. The 3 s is spec 7's detection target.
- An expected episode with no actual one is **missed** (the "actual" class is `none`). An actual episode with no expected one is **extra** (the "expected" class is `none`).
- A **run** is correct when every pair is correct and there are no missed or extra episodes.
- **Accuracy** is correct runs divided by all runs. It is `None` when there were no runs.
- **The confusion matrix** counts (expected class, actual class) for every pair, every missed episode and every extra episode.
- **Wrong ISP side** counts pairs and extras whose actual culprit is `isp` or `internet_beyond` while the expected class is something else. That includes the case where `isp` and `internet_beyond` are swapped.

---

### Task 1: Simulator timeline targets for the adapter, DNS and a sign-in page

**Files:**
- Modify: `crates/netlantern-platform/src/sim/scenario.rs` (`TimelineEntry`, `has_one_target`, and three new override structs)
- Modify: `crates/netlantern-platform/src/sim/mod.rs`: make `active_interface`, `ping`, `ping_ttl`, `arp_resolve`, `tcp_probe`, `wifi_current`, `dns_resolve` and `http_get` honour the new targets; put the tests in its `mod tests`.

**Interfaces:**
- Produces three new timeline targets, each mutually exclusive with `ip`, `hop`, `host` and `wifi`. None needs `set`.
  - `"interface": { "up": false }`:
    - `active_interface` returns `PlatformError::NotConnected`;
    - `ping`, `ping_ttl`, `arp_resolve`, `tcp_probe` and `dns_resolve` return `NotConnected`;
    - `wifi_current` returns `Ok(None)`.
  - `"dns": { "answers": false }`: every `dns_resolve` behaves as for a server listed in `dns_down`. It waits `DNS_WAIT`, then returns the timeout error.
  - `"portal": { "location": "http://login.example/" }`: every `http_get` returns status 302 with that `Location` and an empty body.
- Rust names: `TimelineEntry.interface: Option<InterfaceOverride { up: bool }>`, `TimelineEntry.dns: Option<DnsOverride { answers: bool }>`, `TimelineEntry.portal: Option<PortalOverride { location: String }>`.

- [ ] **Step 1: Write the failing tests** in `sim/mod.rs` `mod tests`, using the existing `scenario(route, timeline)` helper and paused time:
  - `an_interface_timeline_takes_the_adapter_away`: with `{"interface":{"up":false},"from_s":2,"until_s":4}`:
    - at 1 s, `active_interface()` is `Ok`;
    - at 3 s, it is `Err(PlatformError::NotConnected)`, `ping(gateway)` is `Err(NotConnected)`, and `wifi_current()` is `Ok(None)`;
    - at 5 s, it is `Ok` again.
  - `a_dns_timeline_stops_every_server_answering`: with `{"dns":{"answers":false},"from_s":2}`, `dns_resolve(iface.dns[0], "www.microsoft.com")` is `Ok` at 1 s and `Err(_)` at 3 s.
  - `a_portal_timeline_redirects_every_request`: with `{"portal":{"location":"http://login.example/"},"from_s":2}`, `http_get(connecttest_url, false)` gives status 200 at 1 s. At 3 s it gives status 302 with `location == Some("http://login.example/")`.
  - Extend `a_timeline_entry_must_name_exactly_one_target`: an entry with both `"interface"` and `"ip"` is rejected.

- [ ] **Step 2: Run the tests and see them fail**

  Run: `cargo test -p netlantern-platform sim::`
  Expected: the three new tests fail to compile (unknown fields).

- [ ] **Step 3: Implement.**
  - Add a private helper `fn active<T>(&self, pick: fn(&TimelineEntry) -> Option<&T>) -> Option<&T>` that returns the last active entry's value at `elapsed_s()`. Later entries win, as for the other targets.
  - The `interface` check goes inside the existing `connected()` helper, so every method that already calls it follows.
  - `http_get` checks the portal before the canned map lookup.

- [ ] **Step 4: Run the tests and see them pass**

  Run: `cargo test -p netlantern-platform`
  Expected: all pass, the existing sim tests included.

- [ ] **Step 5: Commit**: "Let simulator timelines take the adapter away, stop DNS answering and put up a sign-in page."

---

### Task 2: The `netlantern-lab` crate: script format, scenario building and jitter

**Files:**
- Create: `crates/netlantern-lab/Cargo.toml` with:
  - `publish = false`;
  - deps `netlantern-core` and `netlantern-platform` (by path), `serde`, `serde_json` and `thiserror` (workspace);
  - `tokio` with features `["macros", "rt", "sync", "time", "test-util"]`.
- Create: `crates/netlantern-lab/src/lib.rs`, `src/script.rs`, `src/jitter.rs`.

**Interfaces:**
- Produces, in `script.rs`:

```rust
#[derive(Debug, thiserror::Error)]
pub enum LabError {
    #[error("{file}: {problem}")] Script { file: String, problem: String },
    #[error("{0}")] Usage(String),
    #[error("cannot read {path}: {source}")] Io { path: String, source: std::io::Error },
}
#[derive(Clone, Debug, Deserialize)] #[serde(deny_unknown_fields)]
pub struct LabScript { pub name: String, pub description: String, pub base: String,
    #[serde(default)] pub timeline: Vec<serde_json::Value>,
    #[serde(default)] pub link_events: Vec<serde_json::Value>,
    #[serde(default)] pub sleep: Option<Sleep>, pub run_s: u64, pub expect: Vec<Expected> }
#[derive(Clone, Copy, Debug, Deserialize)] pub struct Sleep { pub at_ms: u64, pub for_s: u64 }
#[derive(Clone, Debug, Deserialize)] #[serde(deny_unknown_fields)]
pub struct Expected { pub at_s: u64, pub kind: EpisodeKind, pub culprit: Culprit,
    #[serde(default)] pub sub_cause: Option<SubCause>, #[serde(default)] pub confidence: Option<Confidence> }
/// A script with its base scenario's JSON, ready to run.
#[derive(Clone, Debug)] pub struct Loaded { pub script: LabScript, pub base_json: String }
impl LabScript {
    pub fn parse(file: &str, json: &str) -> Result<LabScript, LabError>;
    /// The base with the script's timeline and link events appended, shifted by `shift_s`.
    pub fn scenario_json(&self, base_json: &str, shift_s: u64) -> String;
}
/// Every `*.json` directly in `dir` (not `base/`), sorted by name, each with its base read from `dir/base/<base>.json`.
pub fn load_scripts(dir: &Path) -> Result<Vec<Loaded>, LabError>;
```

- Produces, in `jitter.rs`:
  - `pub struct Jitter { pub phase_ms: u64, pub shift_s: u64 }`;
  - `pub fn jitter(seed: u64, script: &str, run: u32) -> Jitter`. It computes `splitmix64(seed ^ fnv1a64(script) ^ run as u64)`, then:
    - `phase_ms` = the first draw `% 1000`;
    - `shift_s` = the second draw `% 5`.
  - `splitmix64` and FNV-1a are written inline (a few lines each), with no new dependency.
- `parse` validates, and every problem is a `LabError::Script` with `file` set:
  - Each timeline entry and link event is checked by building the shifted scenario with `SimNetwork::from_json`, which already rejects bad timeline entries.
  - Script `from_s` and `at_s` values must be 0 or ≥ 40 ("faults must start at 0 or at 40 s or later").
  - `run_s` must exceed every `until_s` and every `at_s`, and `expect[i].at_s` by at least 20.
  - `expect` must be in non-decreasing `at_s` order.
  - `name` must equal the file stem.
- `load_scripts` reports a missing base as `Script { file, problem: "base <name> not found" }`.

- [ ] **Step 1: Write the failing tests** (unit tests in `script.rs` and `jitter.rs`):
  - `parses_the_router_down_example`: the JSON in this plan's format section parses. Check `expect[0].culprit == Culprit::Router` and `confidence == Some(Confidence::High)`.
  - `scenario_json_appends_and_shifts`: take a base with one timeline entry (from 0) and a script entry from 50 to 80, with shift 3. The result has two timeline entries: the base one unchanged, and the script one at `from_s` 53 and `until_s` 56 + 27 = 83. Link-event `at_s` 50 becomes 53. `every_s` is not shifted.
  - `a_bad_script_names_the_file_and_the_problem`: each of the following gives `LabError::Script` whose `file` is `"x.json"` and whose `problem` contains the quoted word:
    - `"culprit": "modem"` → `"culprit"`;
    - an entry with neither `ip` nor `hop` → `"timeline"`;
    - `from_s` 10 → `"40 s"`;
    - `run_s` 60 with `until_s` 80 → `"run_s"`;
    - an unknown top-level key → `"unknown field"`.
  - `a_missing_base_is_reported`: a temp dir holding `x.json` with `"base": "nope"` gives `load_scripts` → `Script { file: "x.json", problem contains "base nope not found" }`.
  - `jitter_is_deterministic_and_in_range`: the same args give an equal `Jitter`. Over runs 0 to 999 of one seed and script, every `phase_ms` is < 1000 and every `shift_s` is ≤ 4, and both reach at least 4 distinct values.
  - `jitter_differs_by_script_and_run`: `jitter(1, "a", 0) != jitter(1, "b", 0)` and `jitter(1, "a", 0) != jitter(1, "a", 1)`. Derive `PartialEq` and `Debug` on `Jitter`.

- [ ] **Step 2: Run them and see them fail** (`cargo test -p netlantern-lab`): they don't compile yet.
- [ ] **Step 3: Implement** per the Interfaces block.
- [ ] **Step 4: Run them and see them pass.**
- [ ] **Step 5: Commit**: "Add the lab crate with the fault-script format, scenario building and seeded jitter."

---

### Task 3: Run one script against the real recorder

**Files:**
- Create: `crates/netlantern-lab/src/run.rs`
- Test: `crates/netlantern-lab/tests/run.rs`, plus two fixture scripts in `crates/netlantern-lab/tests/fixtures/` (`router-down.json`, the format example verbatim) and `fixtures/base/ethernet-cgnat.json`.
  - Build that base from `scenarios/recorder-cgnat-isp-down.json` with these changes: drop its `timeline`; set `kind` to `ethernet`; set `wifi.current` to `null`.
  - Task 6 copies the base to `scenarios/lab/base/`.

**Interfaces:**
- Consumes: `LabScript`, `Loaded`, `Jitter` (Task 2), and the public `netlantern_core` API that `crates/netlantern-core/tests/recorder.rs` uses to build its rig.
- Produces:

```rust
#[derive(Clone, Debug, PartialEq)]
pub struct Actual { pub started_ms: i64, pub kind: EpisodeKind, pub culprit: Culprit,
    pub sub_cause: Option<SubCause>, pub confidence: Confidence }
/// Builds a current-thread runtime with paused time, runs the script once, returns the stored episodes in start order.
/// `started_ms` is milliseconds since the SimNetwork was built.
pub fn run_once(loaded: &Loaded, j: Jitter) -> Result<Vec<Actual>, LabError>;
```

- **How it works:** it mirrors `rig_json` in `crates/netlantern-core/tests/recorder.rs`, with these differences:
  - **Platform:** `SimNetwork` itself is the `Platform` and the `NetIo`. There is no wrapper.
  - **Runtime:** `tokio::runtime::Builder::new_current_thread().enable_time().start_paused(true).build()`.
  - **Start order:**
    - Build `SimNetwork::from_json(&script.scenario_json(base, j.shift_s))` inside the runtime, and record `t0 = Instant::now()` and `epoch` from the `TokioClock`.
    - Run the quick scan and wait for `ScanDone`, then start the monitor.
    - Wait until the next whole scenario second plus `j.phase_ms`, then start the recorder.
  - **Advancing time:** move tokio time in 100 ms steps to `run_s`. If the script has a sleep, call `clock.jump(for_s * 1000)` once tokio time reaches `at_ms + shift_s * 1000`.
  - **Finish:** stop the recorder and then the monitor, then read `store.episodes(None, i64::MIN, i64::MAX)`.
  - `started_ms = e.started_at - epoch`.

- [ ] **Step 1: Write the failing tests** in `tests/run.rs`, loading fixtures with `load_scripts`:
  - `router_down_gives_one_router_outage`: with jitter `{phase_ms: 0, shift_s: 0}` there is exactly one `Actual`. It has `culprit == Culprit::Router`, `kind == EpisodeKind::Outage`, `confidence == Confidence::High`, and `(49_000..=53_000).contains(&started_ms)`.
  - `a_shift_moves_the_episode`: with `{phase_ms: 500, shift_s: 4}`, the one episode starts in `53_000..=57_000`.
  - `an_episode_still_open_at_the_end_is_missed`: the same script with `run_s` set to 85 in memory (the router recovers at 80, and the settle time has not passed). The result is `Ok(vec![])`, and the call returns, so the test does not time out.

- [ ] **Step 2: Run them and see them fail** (`cargo test -p netlantern-lab --test run`).
- [ ] **Step 3: Implement `run_once`.**
- [ ] **Step 4: Run them and see them pass.**
- [ ] **Step 5: Commit**: "Run a lab script once against the real recorder on a paused clock."

---

### Task 4: Scoring, the confusion matrix and the report

**Files:**
- Create: `crates/netlantern-lab/src/score.rs` (pure; unit tests in the same file)

**Interfaces:**
- Consumes: `Expected` (Task 2), `Actual` and `Jitter` (Task 3).
- Produces:

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Class { Culprit(Culprit), None }   // needs PartialOrd, Ord and Hash on Culprit: add them to its derive in recorder/model.rs (declaration order = matrix order)
#[derive(Clone, Debug, PartialEq)]
pub struct Mark { pub expected: Class, pub actual: Class, pub ok: bool, pub why: Option<String> }
/// Pairs and checks per "Scoring" above. `why` names the first failed check:
/// "culprit", "kind", "sub-cause", "confidence", "started 4.2 s after the fault", "missed", "extra".
pub fn score(expect: &[Expected], actual: &[Actual], shift_s: u64) -> Vec<Mark>;
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub runs: u32, pub correct: u32, pub wrong_isp_side: u32,
    pub matrix: BTreeMap<(Class, Class), u32>,
    /// Per script: (runs, correct).
    pub scripts: BTreeMap<String, (u32, u32)>,
    /// Each failed run: script, run index, jitter, and its non-ok marks (or the error text).
    pub failures: Vec<Failure>,
    pub seed: u64,
}
pub struct Failure { pub script: String, pub run: u32, pub jitter: Jitter, pub why: Vec<String> }
impl Report {
    pub fn add(&mut self, script: &str, run: u32, j: Jitter, outcome: Result<Vec<Mark>, String>);
    pub fn accuracy(&self) -> Option<f64>;   // None when runs == 0
    pub fn render(&self) -> String;
}
```

- **`render` prints, in this order:**
  1. One line per script: `name  correct/runs`.
  2. The confusion matrix. Rows are expected and columns are actual. The short labels are `wifi adapter router upstream isp beyond wider dns signin notsure none`. A column is shown only if it has a non-zero count.
  3. `Accuracy: 100.0% (520/520 runs), seed 1`, or `Accuracy: no runs` when there were none.
  4. `Wrong ISP-side verdicts: 0`.
  5. Each failure as `script run N (phase P ms, shift S s): why; why`. The failures can be listed without a cap, because a failing bench is read to be fixed.
- **Run errors:** an `Err(text)` passed to `add` counts as a failed run, with `why = [text]`. Its pairs don't enter the matrix.

- [ ] **Step 1: Write the failing tests:**
  - `an_exact_match_is_correct`: expected router outage at 50, actual router outage at 51_000 ms, shift 0. The result is one ok mark.
  - `the_wrong_culprit_is_a_mismatch_in_the_matrix`: expected router, actual isp. The mark is not ok, with why "culprit". After `add`, `matrix[(Router, Isp)] == 1` and `wrong_isp_side == 1`.
  - `a_late_start_fails_timing`: an actual start at 54_500 ms for `at_s` 50, shift 0, is not ok, and its why contains "4.5 s after". With shift 1 and a start at 54_500, it is ok.
  - `missing_and_extra_episodes_use_none`: 2 expected and 1 actual give a `(Culprit, None)` mark; 0 expected and 1 actual give a `(None, Culprit)` mark. Neither is ok.
  - `unchecked_fields_are_ignored`: when `sub_cause` and `confidence` are `None` in the expectation, the actual values don't matter.
  - `not_sure_is_correct_only_when_expected`: expected `not_sure` with actual `not_sure` is ok. Expected `router` with actual `not_sure` is not ok.
  - `an_empty_report_has_no_accuracy`: `Report::default().accuracy() == None`, and `render()` contains "Accuracy: no runs".
  - `render_shows_totals_and_failures`: after two runs (one ok, one with the wrong culprit), the rendered text contains "Accuracy: 50.0% (1/2 runs)", "Wrong ISP-side verdicts: 1" and the failing script's name with "run 1".

- [ ] **Step 2: Run them and see them fail.** **Step 3: Implement.** **Step 4: Run them and see them pass.**
- [ ] **Step 5: Commit**: "Score lab runs into a confusion matrix and an accuracy report."

---

### Task 5: The bench: many jittered runs, the lab binary and `xtask recorder-bench`

**Files:**
- Create: `crates/netlantern-lab/src/bench.rs`, `crates/netlantern-lab/src/main.rs` (bin `netlantern-lab`)
- Modify: `crates/xtask/src/main.rs` (the `recorder-bench` command)
- Test: unit tests in `bench.rs` and `main.rs` (argument parsing), plus a fixture test in `tests/run.rs`

**Interfaces:**
- Consumes: `load_scripts`, `jitter`, `run_once`, `score` and `Report`.
- Produces:

```rust
pub struct BenchOptions { pub dir: PathBuf, pub runs: u32, pub seed: u64, pub filter: Option<String>, pub workers: usize }
/// Loads the scripts (an error stops everything), keeps those whose name contains `filter`,
/// runs each `runs` times (run r uses jitter(seed, name, r)), and scores them.
pub fn bench(opts: &BenchOptions) -> Result<Report, LabError>;
```

- **Workers:** `workers` threads take (script, run) jobs from a shared queue (`std::thread::scope`). The default is `std::thread::available_parallelism()`.
- **Timeout:** each job runs `run_once` on its own thread. The worker waits with `recv_timeout(60 s)`. On timeout the run is recorded as `Err("timed out")` and the stuck thread is left behind.
- **Order:** results are added to the report in (script, run) order, so the output is the same whatever the number of workers.
- **A filter that keeps no script** returns `LabError::Usage("no lab script matches \"<filter>\"")`.
- **Binary arguments:** `netlantern-lab [--runs N] [--seed S] [--script NAME] [--dir PATH]`.
  - Defaults: runs 20, seed 1, and `dir` = `concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios/lab")`.
  - It prints `render()`.
  - Exit codes: 0 when `accuracy() == Some(1.0)`; 1 when runs completed but some failed; 2 on a `LabError` (the message goes to stderr).
- **`xtask recorder-bench [args…]`** runs `cargo run --release -q -p netlantern-lab -- args…` through `std::process::Command`, passes the exit code through, and adds no dependency.
  - Ruling: spec 5.1 names `cargo xtask recorder-bench`. This repo has no `cargo xtask` alias, so the command is `cargo run -p xtask -- recorder-bench`.
  - The child process keeps xtask light, so the release workflow's `cargo run -p xtask -- version` doesn't compile the engine.

- [ ] **Step 1: Write the failing tests:**
  - `parse_args` (a pure `fn parse_args(args: &[String]) -> Result<BenchOptions, LabError>` in `main.rs`):
    - `[]` gives the defaults;
    - `["--runs","5","--seed","9","--script","router"]` sets each value;
    - `["--runs","x"]` and `["--bogus"]` give `Usage`.
  - `a_filter_matching_no_script_is_an_error` (in `bench.rs`, using the Task 3 fixtures dir): `bench` with filter `"zzz"` returns `Err(LabError::Usage(_))`.
  - `bench_is_the_same_with_one_or_four_workers` (in `tests/run.rs`, fixtures dir, runs 3): the `render()` output with `workers: 1` and with `workers: 4` is equal. The accuracy is `Some(1.0)`.

- [ ] **Step 2: Run them and see them fail.** **Step 3: Implement.** **Step 4: Run them and see them pass.**
- [ ] **Step 5: Check the xtask command by hand:** run `cargo run -p xtask -- recorder-bench --dir crates/netlantern-lab/tests/fixtures --runs 3`. It prints the report ending in "Accuracy: 100.0% (3/3 runs), seed 1", and the exit code is 0.
- [ ] **Step 6: Commit**: "Add the recorder bench, which runs every lab script with jitter and prints the confusion matrix."

---

### Task 6: Lab scripts, part 1: each layer failing, plus controls

**Files:**
- Create: `scenarios/lab/base/{wifi-cgnat,ethernet-cgnat,double-nat,silent-isp}.json`
- Create: `scenarios/lab/<name>.json`, one per row below.
- Create: `crates/netlantern-lab/tests/scripts.rs`
- Modify: `crates/netlantern-core/src/recorder/*`, only for engine fixes the bench proves are needed (see Step 4).

**The bases.** All four start from `scenarios/recorder-cgnat-isp-down.json` with its `timeline` removed: gateway 192.168.1.1, an ISP hop at 100.64.12.1 that also answers plain ping (it is listed in `internet`), and 1.1.1.1 and 8.8.8.8.
- `wifi-cgnat`: as above, on Wi-Fi.
- `ethernet-cgnat`: `kind` is `ethernet` and `wifi.current` is `null`. Task 3's fixture base is the same file.
- `double-nat`: Wi-Fi. The route is `[192.168.0.1 (5 ms), 100.64.12.1]`, and 192.168.0.1 is added to `internet` with a 5 ms ping, so it answers echo. The ISP hop is route index 1.
- `silent-isp`: `wifi-cgnat` with 100.64.12.1 removed from `internet`. The hop answers the trace, but never a plain ping.

**Two rules for writing faults:**
- **Silence everything past a dead layer.** For example, a dead ISP hop also needs every internet host silenced. The simulator does not chain the failures.
- **Use `"present": false`** for internet hosts that must fail, so the TCP 443 fallback fails too.

| Script | Base | Fault (from 50 s unless noted) | `expect` |
|---|---|---|---|
| `wifi-ap-went-away` | wifi-cgnat | Router silent (`ping_ms` null, `arp` false) 50–80; `wifi` `{connected:false, rssi -90}` 50–78; link events `wifi_disconnected` (`access_point_went_away`) at 50 and `wifi_connected` at 78 | outage, `wifi_connection`, sub `access_point_went_away` |
| `wifi-pc-disconnected` | wifi-cgnat | `wifi` off 50–60; router silent 50–60; `wifi_disconnected` (`this_pc_disconnected`) at 50 and `wifi_connected` at 60 | outage, `wifi_connection`, sub `this_pc_disconnected` |
| `adapter-unplugged` | ethernet-cgnat | `interface` `{up:false}` 50–70; `interface_down` at 50 and `interface_up` at 70 | outage, `adapter` |
| `router-down` | ethernet-cgnat | The format example | outage, `router`, high |
| `modem-down` | double-nat | Hops 0 and 1 silent; hosts 192.168.0.1, 100.64.12.1, 1.1.1.1 and 8.8.8.8 absent; 50–80 | outage, `modem_or_upstream` |
| `isp-down` | wifi-cgnat | Hop 0 silent; hosts 100.64.12.1, 1.1.1.1 and 8.8.8.8 absent; 50–80 | outage, `isp`, high |
| `isp-hop-no-echo` | silent-isp | Hop 0 silent; 1.1.1.1 and 8.8.8.8 absent; 50–80 | outage, `internet_beyond`, medium |
| `wider-internet-down` | wifi-cgnat | 1.1.1.1 and 8.8.8.8 absent 50–80 | outage, `wider_internet` |
| `dns-down` | wifi-cgnat | `dns` `{answers:false}` 50–80 | outage, `dns` |
| `sign-in-page` | wifi-cgnat | `portal` `{location:"http://login.example/"}` 50–90; 1.1.1.1 and 8.8.8.8 absent 50–90 | outage, `sign_in_page` |
| `healthy` | wifi-cgnat | None; `run_s` 240 | `[]` |
| `isp-hop-rate-limited` | wifi-cgnat | Hop 0 and host 100.64.12.1 silent 4 s of every 20 (`from_s` 45, `until_s` 49, `every_s` 20); `run_s` 240 | `[]` |
| `router-ignores-ping` | ethernet-cgnat | Router `ping_ms` null from 0, `arp` true; `run_s` 180 | `[]` |
| `one-second-blip` | wifi-cgnat | Router silent 50–51 | `[]` |
| `weak-signal-working` | wifi-cgnat | `wifi` `{connected:true, rssi -85}` 50–90 | `[]` |

`run_s` is 130 unless the table says otherwise.

**`tests/scripts.rs`** has one test, `every_lab_script_passes_once`:
- It calls `bench` on `scenarios/lab` with runs 1, seed 1 and the default workers.
- It asserts `accuracy() == Some(1.0)`, and on failure prints `render()`.
- This test is what keeps `cargo test --workspace` honest about the lab.

- [ ] **Step 1: Write the bases and scripts** in the table, plus `tests/scripts.rs`.
- [ ] **Step 2: Run the bench:** `cargo run -p xtask -- recorder-bench --runs 30`. Record the printed accuracy and every failure in the task report.
- [ ] **Step 3: Sort every failure into one of three kinds** (use superpowers:systematic-debugging, and read the stored seconds of a failing run if needed):
  - **(a) The script is wrong.** For example, a layer past a dead one was left answering, or a row's expectation contradicts spec 5.1 or 12.6. Fix the script, and say why in the report.
  - **(b) The engine is wrong.** Spec 5.1 and 12 say one verdict, and the engine gives another.
  - **(c) The case is genuinely ambiguous**, and the evidence the recorder can see cannot separate the causes. Change the expectation to `not_sure` only if the engine already says not sure. Otherwise it is (b).
  - Never weaken a timing window or an expectation to hide a (b).
- [ ] **Step 4: Fix each (b)** in the owning module (`assess.rs`, `tracker.rs` or `verdict.rs`). Each fix starts with a failing unit test in that module, built from the failing run's seconds. Each fix is its own commit, and its message names the scenario. Re-run `cargo test -p netlantern-core` after each fix.
- [ ] **Step 5: Re-run** `cargo run -p xtask -- recorder-bench --runs 30` until it prints "Accuracy: 100.0%" and "Wrong ISP-side verdicts: 0". Then run `cargo test --workspace`.
- [ ] **Step 6: Commit** the scripts and the test: "Add lab scripts for each layer failing and for healthy lines that must stay quiet."

---

### Task 7: Lab scripts, part 2: flapping, degrading, two faults in sequence and sleep

**Files:**
- Create: `scenarios/lab/<name>.json` for each row below.
- Modify: `crates/netlantern-core/src/recorder/*`, only as in Task 6, Step 4.

| Script | Base | Fault | `expect` |
|---|---|---|---|
| `router-flapping` | ethernet-cgnat | Router silent in four entries: 50–53, 70–73, 90–93 and 110–113; `run_s` 160 | 4 × outage, `router`, at 50, 70, 90, 110 |
| `wifi-flapping` | wifi-cgnat | Three drops at 50–53, 75–78 and 100–103. Each has `wifi` off, the router silent, and a `wifi_disconnected` (`access_point_went_away`) and `wifi_connected` pair; `run_s` 150 | 3 × outage, `wifi_connection`, at 50, 75, 100 |
| `isp-flapping` | wifi-cgnat | `isp-down`'s fault at 50–54, 80–84 and 110–114; `run_s` 160 | 3 × outage, `isp`, at 50, 80, 110 |
| `router-slow` | ethernet-cgnat | Router `ping_ms` 300, 50–90 | degradation, `router` |
| `internet-slow` | wifi-cgnat | 1.1.1.1 and 8.8.8.8 `ping_ms` 400, 50–90 | degradation, `wider_internet` |
| `internet-lossy` | wifi-cgnat | 1.1.1.1 and 8.8.8.8 absent for 1 s of every 3, one entry per window: 50–51, 53–54, …, 107–108 (20 windows per host); `run_s` 160 | degradation, `wider_internet` |
| `isp-lossy` | wifi-cgnat | As `internet-lossy`, plus hop 0 and host 100.64.12.1 silent in the same seconds | degradation, `isp` |
| `isp-then-router` | ethernet-cgnat | `isp-down`'s fault 50–90, then the router silent 60–75 | 1 × outage, `isp` (the ISP failed first) |
| `router-then-wifi` | wifi-cgnat | Router silent 50–70; at 58, `wifi` off and `wifi_disconnected` (`access_point_went_away`) until 70, then `wifi_connected` at 70 | 1 × outage, `router` (the router failed while Wi-Fi was still up) |
| `roam-lost-traffic` | wifi-cgnat | A `wifi_roamed` event at 50; the router silent 50–53; Wi-Fi stays connected | outage, `wifi_connection` |
| `sleep-mid-episode` | wifi-cgnat | Router silent 50–64; `sleep` `{at_ms: 65500, for_s: 600}`; `run_s` 150 | outage, `not_sure`, at 50 |

**Repeating windows.** An entry with `every_s` repeats forever from `from_s`, with `until_s − from_s` as the window length (see `TimelineEntry::active_at`). The flapping and lossy rows must end, so they list each window as its own entry and don't use `every_s`.

**Degradation thresholds** are in spec 12.1. Router slow is 100 ms, internet slow is 250 ms, and degradation needs 5 slow seconds or 2 misses in the 10 s window. The values above sit well past them, so jitter cannot flip them.

- [ ] **Step 1: Write the scripts.**
- [ ] **Steps 2 to 5:** as in Task 6, Steps 2 to 5. `tests/scripts.rs` already covers the new files.
- [ ] **Step 6: Commit** the scripts: "Add lab scripts for flapping, degraded, sequential and sleep-interrupted faults."

---

### Task 8: CI, the real-hardware runbook, the tally, and the record

**Files:**
- Modify: `.github/workflows/ci.yml`: add a step after `cargo test`, named `Recorder bench`, that runs `cargo run -p xtask -- recorder-bench --runs 5 --seed 1`.
- Create: `docs/lab/runbook.md`, `docs/lab/results.md`
- Modify: `crates/xtask/src/main.rs` (the `lab-tally [path]` command, which defaults to `docs/lab/results.md`)
- Modify: `README.md` (an "Accuracy" section), `CHANGELOG.md` (Unreleased), and the spec (a new section 13, "Phase 8b record")
- Create: `docs/checkpoints/phase-8b.md`

**`docs/lab/runbook.md`.** Each case has a short ID, its setup, the action and its duration, and the expected verdict. Before the cases, the runbook says three things:
- **How to start a recording copy and read the episodes:** reuse the instructions from `docs/checkpoints/phase-8a.md`, lines 12 and 53, by reference.
- **Look up the expected verdict before each run** in `GET /api/recorder`. Is `path.isp` set? Is there a private hop?
- **Leave 2 minutes of healthy line between runs.**

The cases:
- R1: power off the router while this PC is on its Wi-Fi → `wifi_connection`, sub `access_point_went_away`.
- R2: turn off only the router's Wi-Fi radio → `wifi_connection`, sub `access_point_went_away`.
- R3: walk out of range and back → `wifi_connection`.
- R4: unplug this PC's Ethernet cable → `adapter`.
- R5: with this PC on Ethernet through a switch, power off the router → `router`. Optional; it needs a switch. Note: without a switch the PC's link drops, and the verdict is `adapter`, which is correct for what the PC saw.
- R6: unplug the line (WAN or DSL or fibre) from the ISP's router → `isp` when `path.isp` is set, otherwise `internet_beyond`. Note: a cut line and an ISP fault look the same from the PC. Count the run as correct when the verdict is on the ISP side as described.
- R7: with a separate modem (there is a private hop), unplug the cable between router and modem → `modem_or_upstream`.
- R8: set this PC's adapter DNS to an unused address (192.0.2.53) for 60 s → `dns`.
- R9: drop internet traffic with clumsy on this PC, filtering `ip.DstAddr == 1.1.1.1 or ip.DstAddr == 8.8.8.8` at 30% drop for 90 s → a `wider_internet` degradation. Note that clumsy needs admin. That is fine: it's for the author's test, not for the app.
- R10: on a phone hotspot, turn off the phone's mobile data for 60 s → `internet_beyond`, or `isp` when `path.isp` is set.
- R11: a hotel-style sign-in network, connected before signing in → `sign_in_page`.
- R0 (control): 30 minutes of normal use with no fault → no episode.

**`docs/lab/results.md`** holds one markdown table with this header row:

`| Date | Build | Network | Case | Expected | Actual | Kind | Notes |`

- `Expected` and `Actual` are culprit serde names, or `none`.
- `Build` is the short git hash.
- The table starts empty, apart from its header.

**`xtask lab-tally`:**
- **Parsing:** it reads the first table in the file and skips the header and separator rows. Each other row must have 8 cells, and `Expected` and `Actual` must be one of the 10 culprit names or `none`.
- **Errors:** a bad row is an error, `line N: <problem>`, with exit code 1.
- **Output:**
  - `Runs: N`;
  - `Correct: C (P%)`;
  - `Wrong ISP-side verdicts: W` (actual `isp` or `internet_beyond` while the expected value is different);
  - `Target: met` or `Target: not met (needs ≥ 30 runs, ≥ 90% correct, 0 wrong ISP-side)`.
- **Exit code:** 0 when parsing succeeded.
- It is a pure function, `fn tally(text: &str) -> Result<Tally, String>`, plus printing.

**README "Accuracy" section:**
- the simulated lab result, with the number of scripts, runs and the accuracy from the last `--runs 30` bench;
- the command to reproduce it;
- the line "Measured on real networks: not yet measured", to be updated from `lab-tally` after the author's runs;
- a link to the runbook.

**Spec section 13, "Phase 8b record":**
- the bench command and the deviation from `cargo xtask` (Task 5's ruling);
- the script count and the result;
- every engine change made in Tasks 6 and 7, with the scenario that showed it;
- any expectation set to `not_sure`, with why.

**`docs/checkpoints/phase-8b.md`** asks the author to:
1. run `cargo run -p xtask -- recorder-bench --runs 30` and confirm 100%;
2. do each runbook case they can, at least once, and log each run in `results.md`;
3. run `cargo run -p xtask -- lab-tally` and paste the output;
4. update the README's real-network line.

It also states that the 30-run target is cumulative across checkpoints (spec 8, last line).

- [ ] **Step 1: Write the failing tally tests** (in `xtask/src/main.rs` `mod tests`):
  - `tallies_runs_and_wrong_isp_side`: 3 rows (router/router, router/isp, none/none) give runs 3, correct 2 and wrong ISP-side 1. The output says "Target: not met".
  - `a_malformed_row_names_its_line`: a row with `Actual` set to `modem` on file line 5 gives `Err` containing "line 5". A row with 7 cells also gives `Err` naming its line.
  - `an_empty_table_has_zero_runs`: the result is runs 0, the target is not met, and there is no division by zero.
- [ ] **Step 2: Run them and see them fail.** **Step 3: Implement `lab-tally`.** **Step 4: Run them and see them pass.**
- [ ] **Step 5: Write** the runbook, the results template, the CI step, the README section, CHANGELOG, spec section 13 and the checkpoint. Then run `cargo run -p xtask -- recorder-bench --runs 30` and copy the real numbers into README and the spec.
- [ ] **Step 6: Run the full checks:** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and `cargo run -p xtask -- lab-tally`. The tally prints "Runs: 0".
- [ ] **Step 7: Commit**: "Add the real-hardware runbook, the results tally, the CI bench step and the phase 8b record."
