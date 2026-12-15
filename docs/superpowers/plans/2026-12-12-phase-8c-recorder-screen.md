# Phase 8c (public): Recorder Screen and Demo Day Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Give the flight recorder a screen: a 24-hour strip, an episode list, episode details with evidence and a 1-second chart, and totals. Seed `--demo` with a recorded day so the screen can be shown without a real fault. This readies the free 0.2.0 release.

**Architecture:**
- **Server:** one new read-only route, `/api/recorder/coverage`, which says when the recorder was actually recording.
- **UI:** the screen is built from the existing recorder routes plus that one. Pure functions in `ui/src/lib/recorder.ts` turn episodes into strip segments and totals. WebSocket recorder events invalidate the recorder queries, so a new episode shows within 3 s.
- **Demo day:** a checked-in fixture of episodes and their 1-second seconds, produced by running real lab scripts through the real recorder (`netlantern-lab`). At `--demo` start it is shifted to end at "now" and written into the in-memory store. Every demo verdict is a real verdict of the engine.

**Tech Stack:** Rust (axum, tokio, rusqlite through `Store`), React 19, TanStack Query 5, react-router 7, uPlot 1.6, Tailwind 4, Vitest, Playwright.

**Spec:** `docs/superpowers/specs/2026-12-09-flight-recorder-and-office-design.md`. This plan covers:
- the recorder screen (5.1), limited to 24 h in the free tier (5.2);
- the demo day (5.5);
- the public half of the 8c row in section 8.

**Not in this plan (8c private half):** creating `net-lantern-pro`, long history, the evidence report, the home licence key and the Pro build. These live in another repository and get their own plan there once this branch is merged and tagged. They plug into the seams this plan adds in Task 5.

**Branch:** `phase-8c-recorder-screen`, cut from `phase-8b-fault-lab`. Rebase it onto `test` once 8b is merged.

## Global Constraints

- **Read-only:** the recorder routes are read-only. "Nothing here starts, stops or changes the recorder or what it stored" (`routes.rs`). The new route keeps that rule.
- **Ranges:** the public build shows 24 hours only (5.2: "the recorder screen for the last 24 hours"). 7 d and 30 d come from the private build through the seam (Task 5). No gating code in the public build (5.4).
- **Neutral wording:** "The wording in the app and in reports stays neutral ('the Wi-Fi connection dropped') and never says 'your PC' unless the reason code says the PC side caused it" (5.1).
- **Outages and degradations stay apart:** "Degradations are listed separately from outages everywhere. Headline outage numbers … count outages only" (5.1).
- **Detection:** "An episode is visible on the recorder screen within 3 s of its start" (7).
- **No new runtime dependencies** in `ui/package.json` or the Rust crates. Charts use uPlot, as `LatencyChart.tsx` does.
- **Demo data:** demo mode never touches user data; its database lives in memory (`host.rs`).
- **Commits:** each commit message is one plain sentence, with no prefix, no body and no trailer.
- **Build:** use `CARGO_TARGET_DIR=C:/Users/vighn/AppData/Local/Temp/nl-target` for cargo.
- **Checks before each commit:**
  - Rust: `cargo fmt --check` and `cargo clippy --workspace --all-targets -- -D warnings` must be clean.
  - UI: `npm run lint`, `npm test` and `npm run build` must pass in `ui/`.

## Culprit wording, colour groups and copy (decided here, Claude's call)

| Culprit | Label | Group |
|---|---|---|
| `wifi_connection` | Wi-Fi connection | link |
| `adapter` | Network adapter | link |
| `router` | Router | home |
| `modem_or_upstream` | Modem or upstream router | home |
| `isp` | Internet provider (ISP) | isp |
| `internet_beyond` | Internet connection (ISP or beyond) | isp |
| `wider_internet` | Wider internet | isp |
| `dns` | DNS (name lookups) | service |
| `sign_in_page` | Sign-in page | service |
| `not_sure` | Not sure | unknown |

**Sub-causes:**
- `access_point_went_away`: "The access point went away."
- `this_pc_disconnected`: "This PC disconnected from the Wi-Fi."

**Missing notes:**
- `asleep`: "This PC was asleep for part of it."
- `probes_missing` with a layer: "The {layer word} wasn't checked for part of it."
- `mixed_evidence`: "A lower layer also failed later, so this is medium confidence."

**Layer words:** link → "link", router → "router", upstream → "modem or upstream router", isp → "ISP hop", internet → "internet", dns → "DNS".

**Headline per episode:** `"{Outage|Slow or lossy connection}, {duration}. Likely cause: {label}, {high|medium} confidence."` For `not_sure` the sentence ends "Likely cause: not sure."

**Durations:**
- under 60 s: `"{s} s"`;
- under 1 h: `"{m} min {s} s"`, with `" {s} s"` dropped when s = 0;
- otherwise `"{h} h {m} min"`, with `" {m} min"` dropped when m = 0.

**Colours:**
- **Five groups**, each a CSS custom property set in `ui/src/styles`, light and dark: `--rec-link`, `--rec-home`, `--rec-isp`, `--rec-service`, `--rec-unknown`.
- **Kind:** outages are drawn solid and degradations at 45% opacity.
- **Strip background:** time not covered by recording is drawn as `--surface-2` with a diagonal hatch; recorded time with no episode is `--surface`.

---

### Task 1: Coverage route

**Files:**
- Modify: `crates/netlantern-core/src/store/recorder.rs`, adding `recorded_spans` with its tests.
- Modify: `crates/netlantern-server/src/routes.rs`, adding the route next to `recorder_aggregates`.
- Test: `crates/netlantern-server/tests/recorder_api.rs`.
- Modify: `ui/src/api/recorder.ts`, adding the `Span` type.

**Interfaces:**
- Produces: `Store::recorded_spans(&self, from: i64, to: i64) -> Result<Vec<(i64, i64)>, StoreError>`.
  - It returns half-open `[start, end)` Unix-ms spans in ascending order, merged from the `bucket_start` of every **router** aggregate in `[from, to)`.
  - Each bucket covers `[bucket_start, bucket_start + 10_000)`.
  - Two buckets join into one span when the next `bucket_start` is at most 15 000 ms after the previous one.
  - Spans are clipped to `[from, to)`.
- Produces: `GET /api/recorder/coverage?from&to`.
  - It returns `[{ "start": i64, "end": i64 }]`.
  - Range rules are the same as `recorder_range`: default 24 h, a 400 for `from > to` or a range over 400 days.
- Produces (TS): `export interface Span { start: number; end: number }`.

The router layer is probed every tick while the recorder is recording and connected (`runner.rs` `aggregate`). Its buckets therefore mark recorded time. Time spent not connected or asleep has no router bucket and counts as not recorded.

- [ ] **Step 1: Write the failing store tests** in `store/recorder.rs`:
  - `recorded_spans_merge_buckets_up_to_15_s_apart`: router buckets at 0, 10 000, 20 000 and 50 000 give `[(0, 30_000), (50_000, 60_000)]`.
  - `recorded_spans_ignore_other_layers`: only an internet bucket at 0 gives `[]`.
  - `recorded_spans_are_clipped_to_the_range`: buckets at 0 and 10 000 with `from = 5_000, to = 12_000` give `[(5_000, 12_000)]`.
- [ ] **Step 2: Run them to see them fail.** Run `cargo test -p netlantern-core recorded_spans`. Expected: compile error, because `recorded_spans` does not exist.
- [ ] **Step 3: Implement `recorded_spans`.** Write one `SELECT bucket_start … WHERE layer = 'router' AND bucket_start >= ?1 - 10000 AND bucket_start < ?2 ORDER BY bucket_start`, then merge in Rust.
- [ ] **Step 4: Write the failing API tests** in `tests/recorder_api.rs`, following the file's existing aggregate tests:
  - `coverage_returns_merged_spans`;
  - `coverage_rejects_from_after_to`, which expects a 400.
- [ ] **Step 5: Add the route.** Add `.route("/api/recorder/coverage", get(recorder_coverage))` beside the other recorder routes. It returns `Vec<SpanOut>` with `#[derive(Serialize)] struct SpanOut { start: i64, end: i64 }`.
- [ ] **Step 6: Run the tests.** Run `cargo test -p netlantern-core recorded_spans` and `cargo test -p netlantern-server --test recorder_api`. Expected: PASS.
- [ ] **Step 7: Add the TS type.** Add `Span` to `ui/src/api/recorder.ts`.
- [ ] **Step 8: Commit.** Message: `Add the recorder coverage route that says when the recorder was recording.`

### Task 2: Demo-day fixture from the lab

**Files:**
- Modify: `crates/netlantern-lab/src/run.rs`. `run` returns full stored episodes; `run_once` maps them to `Actual` as today.
- Create: `crates/netlantern-lab/src/demo_day.rs`.
- Modify: `crates/netlantern-lab/src/lib.rs` and `src/main.rs`, adding the `demo-day` mode.
- Modify: `crates/xtask/src/main.rs`, adding the `demo-day` command.
- Create: `crates/netlantern/demo/demo-day.json`, which is generated (see Step 6).
- Test: `crates/netlantern-lab/tests/demo_day.rs`.

**Interfaces:**
- Produces: `pub fn record_once(loaded: &Loaded, j: Jitter) -> Result<Vec<Recorded>, LabError>` in `run.rs`.
  - `pub struct Recorded { pub episode: Episode, pub seconds: Vec<Second> }`, in start order.
  - Times are unchanged Unix ms on the run's `TokioClock`.
  - `run_once` becomes a map over `record_once`, so the bench is unchanged.
- Produces: the fixture format, `serde` types in `demo_day.rs`, shared with Task 3 by copying the same shape there (the `netlantern` crate does not depend on `netlantern-lab`):

  ```json
  { "version": 1,
    "episodes": [ { "offset_s": 81000, "script": "router-down", "episode": { …Episode… }, "seconds": [ …Second… ] } ] }
  ```

  - `offset_s` is how many seconds before "now" the episode starts.
  - Inside each entry, every time (`started_at`, `ended_at`, `evidence[].at`, `seconds[].at`, `events[].at`) is rebased so the episode starts at 0.
- Produces: `pub fn demo_day(dir: &Path) -> Result<DemoDay, LabError>`. It runs each entry of `PLACEMENTS` once with `jitter(1, script, 0)` and keeps every episode the script expects, which excludes healthy scripts.
- Produces: the binary mode `netlantern-lab demo-day --out PATH`, and the command `cargo run -p xtask -- demo-day`, which runs it in release mode and writes `crates/netlantern/demo/demo-day.json`.

`PLACEMENTS` (script, `offset_s` of its first episode). This is a day with a bad evening, so the "worst hours" total has something to show:

| Script | offset_s |
|---|---|
| `wifi-ap-went-away` | 82 800 |
| `dns-down` | 70 200 |
| `router-down` | 61 200 |
| `internet-lossy` | 43 200 |
| `isp-down` | 21 600 |
| `isp-flapping` | 18 000 |
| `wider-internet-down` | 16 200 |
| `sign-in-page` | 9 000 |
| `router-slow` | 3 600 |

A script that records more than one episode keeps their relative spacing: the second episode's `offset_s` is the first's minus the gap between their starts.

- [ ] **Step 1: Write the failing test.** Add `tests/demo_day.rs::the_demo_day_matches_its_scripts`. It runs `demo_day(<repo>/scenarios/lab)` and asserts:
  - every entry's culprit and kind equal its script's expected entry, in order;
  - `offset_s` values strictly decrease;
  - every entry's `episode.started_at == 0` and every `seconds[].at` is ≥ −120 000;
  - the serialized JSON is under 1 000 000 bytes.
- [ ] **Step 2: Run it to see it fail.** Run `cargo test -p netlantern-lab --test demo_day`. Expected: compile error.
- [ ] **Step 3: Refactor `run`** to return `Vec<Recorded>`, and add `record_once`. Run `cargo test -p netlantern-lab`. Expected: the existing tests still pass.
- [ ] **Step 4: Implement `demo_day.rs`** and the `demo-day` mode in `main.rs`. `parse_args` takes `demo-day --out PATH` as the first argument; the bench flags are unchanged otherwise. Then add the xtask command.
- [ ] **Step 5: Run the test.** Run `cargo test -p netlantern-lab --test demo_day`. Expected: PASS. If the size assertion fails, trim each entry's seconds to start at most 60 s before the episode and say so in the report.
- [ ] **Step 6: Generate the fixture.** Run `cargo run -p xtask -- demo-day`. Expected: it prints `wrote crates/netlantern/demo/demo-day.json (N episodes)` with N ≥ 9. Write the file minified, with no pretty-printing.
- [ ] **Step 7: Commit.** Message: `Add the demo-day command that records a day of real verdicts from the lab scripts into a demo fixture.`

### Task 3: Seed the demo day at `--demo`

**Files:**
- Create: `crates/netlantern/src/demo_day.rs`.
- Modify: `crates/netlantern/src/host.rs`, to seed after `open_backend` for a bare `--demo`.
- Modify: `crates/netlantern/src/lib.rs`.
- Test: in `demo_day.rs` and `crates/netlantern/tests/host.rs`.

**Interfaces:**
- Consumes: the fixture format from Task 2, deserialized by a private copy of its types, and `Store::insert_episode` and `Store::insert_aggregates`.
- Produces: `pub async fn seed(store: &Store, now_ms: i64) -> Result<usize, String>`. It returns the number of episodes written.
  - Each entry is shifted by `now_ms - offset_s * 1000`, with every time inside it moved by the same delta, and stored with `network_id: None`.
  - It writes router `Aggregate` rows (`sent: 10, lost: 0, avg_ms: Some(2.0)`, min and max the same) every 10 s from `now_ms - 86_400_000` to `now_ms`.
  - It writes none in `[now_ms - 30_600_000, now_ms - 27_000_000)`, a one-hour stretch with no recording so the strip shows a gap. In that hour there are no episodes, so the PC reads as asleep.
- The fixture is embedded with `include_str!("../demo/demo-day.json")`.
- Only a bare `--demo` seeds (`Backend::Demo { scenario: None, .. }`). `--demo=<file>` stays as it is, and `--time-scale` does not change the seed.

- [ ] **Step 1: Write the failing tests** in `demo_day.rs` (`#[tokio::test]`, in-memory store):
  - `seeding_writes_every_fixture_episode_inside_the_last_24_hours`: the count equals the fixture's, and every stored `started_at` is in `[now - 86_400_000, now)` and `ended_at <= now`.
  - `seeding_leaves_an_hour_unrecorded`: `store.recorded_spans(now - 86_400_000, now)` has exactly 2 spans, and the gap between them is 3 600 000 ms ± 10 000.
- [ ] **Step 2: Run them to see them fail.** Run `cargo test -p netlantern demo_day`. Expected: compile error.
- [ ] **Step 3: Implement `seed`** and call it from the host start path for a bare demo. A seed failure logs `tracing::warn!` and the app starts without the day.
- [ ] **Step 4: Add the host test.** Add `a_bare_demo_starts_with_a_recorded_day` to `tests/host.rs`, following its existing demo tests: `GET /api/recorder/episodes` returns at least 9 episodes.
- [ ] **Step 5: Run the tests.** Run `cargo test -p netlantern`. Expected: PASS.
- [ ] **Step 6: Commit.** Message: `Seed a bare demo with a recorded day of episodes so the recorder screen has something to show.`

### Task 4: Recorder data hooks and pure functions

**Files:**
- Modify: `ui/src/api/recorder.ts`, adding the hooks.
- Modify: `ui/src/api/events.ts`, for recorder event invalidation and adding `["recorder"]` to the `data.reset` list.
- Create: `ui/src/lib/recorder.ts` and `ui/src/lib/recorder.test.ts`.
- Test: `ui/src/api/events.test.ts`.

**Interfaces:**
- Produces, in `api/recorder.ts`. Query keys all start with `"recorder"`; `range` is `{ from: number; to: number }`.
  - `useRecorderStatus()`, key `["recorder", "status"]`.
  - `useEpisodes(range)`, key `["recorder", "episodes", range]`.
  - `useCoverage(range)`, key `["recorder", "coverage", range]`.
  - `useEpisode(id: number)`, key `["recorder", "episode", id]`. A 404 resolves to `null`, not an error.
- Produces, in `lib/recorder.ts` (all pure; `now` passed in):
  - `culpritLabel(c: Culprit): string` and `culpritGroup(c: Culprit): "link" | "home" | "isp" | "service" | "unknown"`. Both follow the table above.
  - `formatDuration(ms: number): string`. Rounds to whole seconds; see the duration rules above.
  - `headline(e: Episode): string`, `subCauseText(s: SubCause): string` and `missingText(m: Missing): string`, with the exact copy above.
  - `interface Segment { start: number; end: number; group: Group; kind: EpisodeKind | "ongoing"; episodeId: number | null }`.
  - `segments(episodes: Episode[], open: number | null, window: Span, now: number): Segment[]`. Episodes are clipped to the window. An open episode is a segment `[open, now)` of kind `"ongoing"` and group `"unknown"`. The list is sorted by start.
  - `interface Totals { observedMs: number; uptime: number | null; outages: { count: number; ms: number }; degradations: { count: number; ms: number }; byCulprit: { culprit: Culprit; outages: number; degradations: number; ms: number }[]; worstHours: { hour: number; ms: number }[] }`.
  - `totals(episodes: Episode[], coverage: Span[], window: Span): Totals`.
    - `observedMs` is the length of the union of coverage and episode spans, clipped to the window.
    - `uptime` is `1 - outageUnionMs / observedMs`, or `null` when `observedMs` is 0.
    - `byCulprit` is sorted by `ms` descending, and only culprits with episodes appear.
    - `worstHours` holds the top 3 local hours of the day (`Date#getHours`) by episode time (outages plus degradations), excluding hours with 0. An episode is split across the hours it spans.

**WebSocket:**
- `recorder.episode_started` invalidates `["recorder", "status"]`.
- `recorder.episode_ended` and `recorder.episode_discarded` invalidate `["recorder"]`.
- `data.reset` also invalidates `["recorder"]`.

- [ ] **Step 1: Write the failing tests** in `lib/recorder.test.ts`. Build dates with `new Date(2026, 11, 12, h, m, s).getTime()`, so the tests hold in any timezone.
  - `formatDuration`:
    - `3_000 → "3 s"`
    - `160_000 → "2 min 40 s"`
    - `120_000 → "2 min"`
    - `3_900_000 → "1 h 5 min"`
    - `7_200_000 → "2 h"`
  - `headline` for a router outage of 160 s at high confidence gives `"Outage, 2 min 40 s. Likely cause: Router, high confidence."`
  - `headline` for a `not_sure` degradation of 3 s gives `"Slow or lossy connection, 3 s. Likely cause: not sure."`
  - `segments clips an episode that started before the window`: an episode from window.start − 60 000 to window.start + 60 000 gives one segment starting at window.start.
  - `segments adds the open episode as ongoing up to now`.
  - `totals counts outages and degradations apart`: one 60 s outage and one 30 s degradation over 1 h of coverage gives `outages {1, 60_000}`, `degradations {1, 30_000}` and an `uptime` of `1 - 60_000/3_600_000`.
  - `totals with no coverage and no episodes has null uptime`.
  - `totals counts an episode outside coverage as observed`: a 60 s outage and empty coverage give `observedMs` 60 000 and `uptime` 0.
  - `worstHours splits an episode across two hours`: an outage from 18:59:30 to 19:00:30 gives `[{hour:18, ms:30_000}, {hour:19, ms:30_000}]`, in either order with ties.
  - `byCulprit sorts by time, largest first`.
- [ ] **Step 2: Run them to see them fail.** Run `npm test -- src/lib/recorder.test.ts` in `ui/`. Expected: FAIL, because the module is not found.
- [ ] **Step 3: Implement `lib/recorder.ts`.**
- [ ] **Step 4: Write the event tests.** Add to `events.test.ts`, following its existing invalidation tests:
  - `recorder episode_started invalidates the recorder status`;
  - `recorder episode_ended invalidates every recorder query`;
  - `data.reset invalidates recorder queries`.
- [ ] **Step 5: Implement the hooks and the events wiring.**
- [ ] **Step 6: Run the tests.** Run `npm test` in `ui/`. Expected: PASS.
- [ ] **Step 7: Commit.** Message: `Add the recorder data hooks, live invalidation and the pure functions for the strip and totals.`

### Task 5: Recorder page, strip, totals, list and the private-build seams

**Files:**
- Create: `ui/src/pages/Recorder.tsx` and `ui/src/pages/Recorder.test.tsx`.
- Create: `ui/src/components/RecorderStrip.tsx`, `RecorderTotals.tsx` and `EpisodeList.tsx`, each with a `.test.tsx`.
- Modify: `ui/src/App.tsx`, adding the routes `recorder` and `recorder/:episodeId`. `:episodeId` renders a placeholder until Task 6.
- Modify: `ui/src/components/Shell.tsx`, adding the nav item "Recorder" after "Dashboard", with an icon in the existing style.
- Modify: `ui/src/extensions.ts`, adding the seams.
- Modify: `ui/src/styles/*`, adding the five `--rec-*` tokens.

**Interfaces:**
- Consumes: the Task 4 hooks and functions.
- Produces (seams, in `extensions.ts`, public defaults shown):

  ```ts
  /** A range the recorder screen offers. The public build offers 24 hours only. */
  export interface RecorderRange { id: string; label: string; ms: number }
  export const recorderRanges: RecorderRange[] = [{ id: "24h", label: "Last 24 hours", ms: 86_400_000 }];
  /** Extra controls in the recorder screen's header (the private build's report export). Empty here. */
  export const recorderActions: ReactNode[] = [];
  ```

**Page layout, top to bottom:**
1. **Heading** "Recorder", followed by a status line built from `useRecorderStatus`:
   - `recording` → "Recording since {time}";
   - `not_connected` → "Not connected to a network";
   - `stopped` → "Not recording".
   - While `open_episode_started_at` is set, add "Problem now, started {time}".
2. **Range picker:** shown only when `recorderRanges.length > 1`, followed by `recorderActions`.
3. **Strip:** an SVG 100% wide and 32 px high.
   - Segments come from `segments(…)`; not-recorded time comes from the gaps in coverage.
   - Each segment is a `<rect>` with an `aria-label`, for example `"Router outage, 14:02, 2 min 40 s"`, and is a link to `/recorder/{id}`. An ongoing segment is not a link.
   - Hour ticks every 6 h, and a legend of the five groups.
4. **Totals:**
   - uptime as a percent with one decimal, or "—" when null;
   - "Outages: {count}, {duration}" and "Slow or lossy: {count}, {duration}";
   - the by-culprit table;
   - "Worst hours: 18:00–19:00, …", or nothing when empty.
5. **Episode list:** newest first, with columns When, How long, Kind, Likely cause and Confidence. Each row links to its details.
   - Empty state: "No problems recorded in the last 24 hours."

The window is `{ from: now - range.ms, to: now }`, with `now` from `useNow` (`lib/useNow.ts`), re-evaluated every 30 s. The query range is rounded down to the minute so the keys stay stable.

- [ ] **Step 1: Write the failing component tests**, mocking the hooks as other page tests do:
  - `RecorderStrip`:
    - `renders one labelled link per finished episode`;
    - `renders the ongoing episode without a link`;
    - `marks unrecorded time` (an element with `data-testid="unrecorded"` per coverage gap).
  - `RecorderTotals`:
    - `shows uptime with one decimal`, e.g. `99.8%`;
    - `shows a dash when nothing was observed`;
    - `lists outages and slow or lossy apart`.
  - `EpisodeList`:
    - `lists newest first with the culprit label`;
    - `shows the empty state`.
  - `Recorder`:
    - `shows the status line for each recorder state`;
    - `hides the range picker in the public build`;
    - `a new episode appears after recorder.episode_started without a reload`. Mock the WebSocket the way `events.test.ts` does, and assert the "Problem now" line appears once the status refetches.
  - `Shell`: `the nav has a Recorder link after Dashboard`.
- [ ] **Step 2: Run them to see them fail.** Run `npm test` in `ui/`. Expected: FAIL on the missing modules.
- [ ] **Step 3: Implement** the seams, tokens, components, page, route and nav.
- [ ] **Step 4: Run all the checks.** Run `npm test`, `npm run lint` and `npm run build` in `ui/`. Expected: PASS.
- [ ] **Step 5: Commit.** Message: `Add the recorder screen with the 24-hour strip, totals and episode list, and the seams for the private build's ranges and actions.`

### Task 6: Episode details

**Files:**
- Create: `ui/src/components/EpisodeDetails.tsx` and `EpisodeDetails.test.tsx`.
- Create: `ui/src/components/SecondsChart.tsx`.
- Create: `ui/src/lib/secondsSeries.ts` and `secondsSeries.test.ts`.
- Modify: `ui/src/App.tsx`, so the `recorder/:episodeId` route renders `EpisodeDetails`.

**Interfaces:**
- Consumes: `useEpisode(id)` and the Task 4 copy functions.
- Produces: `secondsSeries(seconds: RecorderSecond[]): { ts: number[]; router: (number|null)[]; isp: (number|null)[]; internet: (number|null)[]; dns: (number|null)[]; misses: { layer: RecorderLayer; at: number }[] }`.
  - `ts` is in Unix seconds, for uPlot.
  - An answered probe gives its `rtt_ms`; `no_answer` gives `null` and adds a miss; `not_probed` gives `null` with no miss.

**Layout:**
1. A back link "← Recorder".
2. `headline(e)` as the heading, followed by "From {date time} to {time}".
3. The sub-cause sentence, if any, and each missing note.
4. **"What was seen"**: the evidence lines as a list, each "{HH:MM:SS} {text}", where `text` is the engine's evidence text unchanged.
5. **The chart:** uPlot with four RTT series (router, ISP hop, internet, DNS), using the same token colours as `LatencyChart` where layers match. Misses are drawn as small markers on a band under the plot, one row per layer. The episode's start and end are shaded.

If `useEpisode` resolves to `null`, show "This episode is no longer stored." with the back link. If an episode has no seconds, show the text sections and "No second-by-second data was kept for this episode." instead of the chart.

- [ ] **Step 1: Write the failing tests.**
  - `secondsSeries`:
    - `maps answered probes to their rtt`;
    - `no_answer becomes null and a miss`;
    - `not_probed becomes null without a miss`.
  - `EpisodeDetails`:
    - `shows the headline, sub-cause and evidence lines`;
    - `shows the missing notes`;
    - `shows the not-stored message for a missing episode`;
    - `shows the no-data message when seconds are empty`.
- [ ] **Step 2: Run them to see them fail.** Run `npm test` in `ui/`. Expected: FAIL.
- [ ] **Step 3: Implement.** Follow `LatencyChart.tsx` for the uPlot lifecycle: create in an effect, destroy on unmount, resize with the container.
- [ ] **Step 4: Run all the checks.** Run `npm test`, `npm run lint` and `npm run build` in `ui/`. Expected: PASS.
- [ ] **Step 5: Commit.** Message: `Add episode details with the verdict in plain words, the evidence lines and a chart of the second-by-second probes.`

### Task 7: End-to-end, docs and the 8c record

**Files:**
- Modify: `ui/e2e/demo.spec.ts`.
- Modify: `README.md`, adding a Recorder section.
- Modify: `CHANGELOG.md`. Fix "26 fault scripts" to 27, and add the recorder screen and the demo day under Unreleased.
- Modify: the spec, adding "## 14. Phase 8c record (public half)".
- Create: `docs/checkpoints/phase-8c.md`.

- [ ] **Step 1: Write the e2e test.** Add to the serial demo describe: `demo: the recorder shows a recorded day`.
  - Click the "Recorder" link.
  - Expect the text "Recording since".
  - Expect at least 9 rows in the episode list.
  - Click the first row whose "Likely cause" cell is "Router".
  - Expect the heading to contain "Likely cause: Router".
  - Expect at least one evidence line.
- [ ] **Step 2: Run it.** Run `npm run e2e` in `ui/`, which uses the existing demo server setup. Expected: PASS. If the Playwright browsers are missing on the machine, say so in the report rather than skipping the test.
- [ ] **Step 3: Write the docs.**
  - **README:** what the screen shows, that the free build keeps 24 hours on screen (episodes are stored 30 days), and that `--demo` opens with a recorded day.
  - **Spec 14:** the new route; the demo-day fixture and how to regenerate it (`cargo run -p xtask -- demo-day`); the culprit wording and colour groups as decided above; and the two new seams in `extensions.ts`, as widening the 5.4 seams.
  - **Checkpoint `phase-8c.md`, author items:**
    1. Open `--demo` and read the recorder screen and three episode details for plain wording.
    2. Run the real build for a day, read the strip and check an episode against what you saw.
    3. Repeat the 8b runbook cases the network allows (spec section 8: the runbook is repeated at every checkpoint).
    4. Do the release per `docs/RELEASING.md`: branch `release/0.2.0` from `test` and bump `Cargo.toml` and `apps/desktop/src-tauri/Cargo.toml` to `0.2.0`. Retitle the CHANGELOG "Unreleased" to "0.2.0", then merge, tag `v0.2.0` and publish the draft.
    5. Then start the private half's plan in `net-lantern-pro`.
- [ ] **Step 4: Run the full checks.**
  - `cargo fmt --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
  - In `ui/`: `npm run lint`, `npm test` and `npm run build`

  Expected: all PASS.
- [ ] **Step 5: Commit.** Message: `Add the recorder e2e test, the README and changelog lines, and the phase 8c record and checkpoint.`

## Review Focus

1. **An episode that straddles the window's start.** One that started 25 h ago and ended 23 h ago is clipped in the strip and totals but still listed (Task 4, `segments clips…`; Task 5, the list uses the server's overlap rule).
2. **Time not recorded.** Sleep, no network or a fresh install must not read as 100% uptime or as a problem. It shows hatched and is excluded from uptime (Task 1 coverage; Task 4 `null` uptime; Task 3's unrecorded hour; Task 5 `marks unrecorded time`).
3. **An episode open right now.** It shows within 3 s as "Problem now" and an ongoing segment, but it is not in the totals until it ends (Task 4 events; Task 5 `a new episode appears…`).
4. **An episode pruned or never stored** (an old link, after "Delete all data"). It shows "no longer stored", not an error page, and `data.reset` clears the screen (Task 4 `data.reset…`; Task 6 the not-stored test).
5. **Mixed-evidence and not-sure verdicts.** Their medium confidence and missing notes are shown, never dropped, so a medium-confidence ISP call never reads as certain (Task 6 `shows the missing notes`).
