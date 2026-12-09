# Phase 8a: Flight Recorder Engine Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the engine that checks every layer each second, groups failures into episodes, decides which layer failed first, and stores the result. Also add the seams the private Pro/Office build will plug into.

**Architecture:**
- **New module:** a `recorder` module in `netlantern-core`, next to the existing 30 s `monitor`. The monitor is unchanged.
- **Pure core:** the per-second assessment, the episode tracker and the verdict are pure functions over plain data. They are unit-tested exhaustively.
- **I/O:** a thin runner does the I/O: a 1 s probe loop, link events from the platform, a ring buffer, store writes and bus events.
- **Platform:** gains a TTL-limited ping (for finding the ISP hop) and a stream of link events (Wi-Fi and interface changes). There is a Windows and a simulated implementation of each.
- **Server:** exposes read-only recorder routes.
- **Extension seam:** the public server, host and UI each get a small seam for extra routes, background tasks, longer retention and extra pages.

**Tech Stack:** Rust (tokio, axum, rusqlite, `windows` crate), React/TypeScript (Vite, Vitest), the existing `SimNetwork` simulator.

**Spec:** `docs/superpowers/specs/2026-12-09-flight-recorder-and-office-design.md`. Read sections 5.1, 5.4 and 7. Also read the v1 spec `docs/superpowers/specs/2026-10-31-netlantern-design.md`, sections 6.6, 6.8 and 6.11.

## Global Constraints

- **No admin rights** for anything in this phase (spec 2, anti-goals).
- **No radio scans:** the recorder never calls `Platform::wifi_scan` (spec 5.1). It reads Wi-Fi only through `wifi_current` and link events.
- **Outside addresses:** the recorder contacts only the addresses the v1 diagnosis already uses: 1.1.1.1, 8.8.8.8, the captive-portal URL, and the DNS name `www.microsoft.com`. It also pings the hops on the route to 1.1.1.1. Nothing is uploaded.
- **Timestamps:** every timestamp is in Unix milliseconds (`i64`), read from the `Clock` trait (`crates/netlantern-core/src/monitor/clock.rs`) so tests run on tokio's paused clock.
- **Probe timeouts:** each probe times out in 800 ms or less, so one round always fits inside the 1 s tick.
- **Footprint target** (spec 7): < 1% average CPU and < 60 MB RAM for the server process while recording.
- **Public build:** it contains no licence or gating code (spec 5.4). The paid features are absent, not switched off.
- **Default retention in the public build** *(plan-level call)*:
  - 10-second aggregates: 7 days.
  - Episodes: 30 days.

  The private build raises both through the retention seam (Task 9). Spec 5.1's 400 days applies to the private build.
- **Verdict wording** must never blame "your PC" unless the disconnect reason says the PC side caused it (spec 5.1).
- **Builds and commits:**
  - Build with `CARGO_TARGET_DIR=C:/Users/vighn/AppData/Local/Temp/nl-target`. The author's own `netlantern.exe` may lock `target\debug`; never kill it.
  - Commit messages are one plain sentence, with no prefix, no body and no co-author trailer.
- **Checks before each commit:** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and the task's tests.

## Review Focus

1. **The laptop sleeps or hibernates in the middle of an episode.** The episode is cut at the gap, its verdict is "not sure" with "asleep" as the missing evidence, and no hours-long outage is recorded. Owned by Task 7: `sleep_mid_episode_cuts_it_and_marks_it_not_sure`.
2. **The PC switches networks (another Wi-Fi network, a VPN comes up, Ethernet plugged in) while recording.** The recorder starts again on the new interface (new gateway, new route) without recording a router outage on the old one. Owned by Task 7: `switching_networks_restarts_without_a_false_outage`.
3. **The router ignores ping and answers only ARP.** The router layer is judged by ARP and is never reported as failed while ARP answers. Owned by Task 3 (`router_judged_by_arp_when_ping_never_answered`) and Task 7 (`a_router_that_ignores_ping_is_not_an_outage`).
4. **No hop beyond the router answers ping (CGNAT lines).** An internet failure is reported as "Internet connection (ISP or beyond)" with medium confidence, never as "ISP". Owned by Task 4 (`no_isp_hop_gives_internet_beyond_never_isp`) and Task 5 (`cgnat_and_silent_hops_are_classified`).
5. **One lost ping (a one-second blip) on an otherwise healthy line.** No episode is opened. Owned by Task 3: `a_single_missed_probe_is_not_a_failure`.

---

## Shared types (defined in Task 3, used everywhere after)

`crates/netlantern-core/src/recorder/model.rs`:

```rust
pub enum Layer { Link, Router, Upstream, Isp, Internet, Dns }        // bottom-up order; derive Ord
pub enum Probe { Answered { rtt_ms: f64 }, NoAnswer, NotProbed }
pub enum LinkKind { Wifi, Ethernet }
pub struct LinkSnapshot { pub kind: LinkKind, pub connected: bool, pub rssi_dbm: Option<i32>, pub bssid: Option<String> }
pub struct Second {                    // one row of the 1 s ring buffer
    pub at: i64,
    pub link: LinkSnapshot,
    pub events: Vec<LinkEvent>,        // link events that arrived during this second
    pub router: Probe,                 // ping, or ARP resolve when the gateway has never answered ping
    pub upstream: Vec<Probe>,          // one per private hop between router and ISP, in route order
    pub isp: Probe,                    // NotProbed when no ISP hop is known
    pub internet: Probe,               // 1.1.1.1 and 8.8.8.8 alternately, TCP 443 when ping is blocked
    pub dns: Probe,                    // NotProbed on seconds without a DNS check
    pub portal: Option<bool>,          // Some(true) when the captive-portal probe matched this second
}
pub enum LayerState { Ok, Degraded, Failed, Unknown }
pub enum EpisodeKind { Outage, Degradation }
pub enum Culprit { WifiConnection, Adapter, Router, ModemOrUpstream, Isp, InternetBeyond, WiderInternet, Dns, SignInPage, NotSure }
pub enum SubCause { AccessPointWentAway, ThisPcDisconnected }
pub enum Confidence { High, Medium }
pub enum Missing { Asleep, ProbesMissing(Layer), MixedEvidence }
pub struct Evidence { pub at: i64, pub layer: Option<Layer>, pub text: String }
pub struct Verdict { pub culprit: Culprit, pub sub_cause: Option<SubCause>, pub confidence: Confidence, pub missing: Vec<Missing>, pub evidence: Vec<Evidence> }
pub struct Episode { pub id: Option<EpisodeId>, pub network_id: Option<NetworkId>, pub started_at: i64, pub ended_at: i64, pub kind: EpisodeKind, pub verdict: Verdict }
pub struct EpisodeId(pub i64);
```

Every type here derives `Clone, Debug, PartialEq, Serialize, Deserialize`, and every enum serializes as `snake_case`, as the existing models do. `Second` is stored as JSON (Task 6) and served by the API (Task 8). `LinkEvent` comes from the platform (Task 2).

---

### Task 1: TTL-limited ping and a simulated route

**Files:**
- Modify: `crates/netlantern-platform/src/platform.rs` (add types and trait method), `crates/netlantern-platform/src/lib.rs` (re-exports)
- Modify: `crates/netlantern-platform/src/win/icmp.rs`, `crates/netlantern-platform/src/win/platform.rs`
- Modify: `crates/netlantern-platform/src/sim/mod.rs`, `crates/netlantern-platform/src/sim/scenario.rs`
- Test: in-file `#[cfg(test)]` modules of `sim/mod.rs` and `platform.rs`

**Interfaces:**
- Produces:
  ```rust
  pub enum HopReply { Reached { from: Ipv4Addr, rtt: Duration }, Expired { from: Ipv4Addr, rtt: Duration }, Silent }
  // on trait Platform:
  async fn ping_ttl(&self, ip: Ipv4Addr, ttl: u8, timeout: Duration) -> Result<HopReply, PlatformError>;
  ```
- **Default method:** give `ping_ttl` a default body returning `Ok(HopReply::Silent)`. About ten test wrappers in `crates/netlantern-core/tests/*.rs` implement `Platform`, and they must keep compiling unchanged. Wrappers that delegate to a `SimNetwork` may forward it when a test needs it.
- **Scenario field:** `route: Vec<ScenarioHop>`, where `ScenarioHop { ip: Ipv4Addr, ping_ms: Option<u64> }`. These are the hops after the gateway on the way to any internet host, in order. Hop TTL `n` (counting from 1) is the gateway for `n = 1` and `route[n-2]` after that. Past the end of the route, the internet host itself answers `Reached`.
- **Timeline:** `TimelineEntry` gains optional `hop: Option<usize>` and `host: Option<Ipv4Addr>`, so a timeline can switch a route hop or an internet host on or off. The `ip` field stays required for LAN entries, so make it `Option<Ipv4Addr>` and validate that exactly one of `ip`, `hop` or `host` is set.

- [ ] **Step 1: Write the failing tests in `sim/mod.rs`:**
  - `ttl_1_expires_at_the_gateway`: with route `[10.0.0.1, 100.64.0.1, 203.0.113.1]`, `ping_ttl(1.1.1.1, 1)` returns `Expired { from: gateway }`, `ttl 2` returns `Expired { from: 10.0.0.1 }`, `ttl 3` returns `Expired { from: 100.64.0.1 }`, and `ttl 5` returns `Reached { from: 1.1.1.1 }`.
  - `a_silent_hop_is_silent`: a hop with `ping_ms: null` returns `Silent` for its TTL.
  - `a_timeline_can_take_a_hop_down`: a hop entry with `from_s: 10, until_s: 20, set: { ping_ms: null }` is `Silent` at 15 s and answers at 25 s (paused clock).
  - `a_timeline_can_take_an_internet_host_down`: the same check with `host: 1.1.1.1` and a plain `ping`.
- [ ] **Step 2: Run** `cargo test -p netlantern-platform sim::`. Expected: FAIL (no `ping_ttl`, no `route`).
- [ ] **Step 3: Implement.**
  - **Sim:** the delay is the hop's `ping_ms`. Existing scenarios load unchanged: `route` defaults to empty, which means hop 2 onward is the host itself.
  - **Windows:** `IcmpSendEcho` with `RequestOptions = IP_OPTION_INFORMATION { Ttl: ttl, .. }`. `IP_TTL_EXPIRED_TRANSIT` gives `Expired { from: reply.Address }`, `IP_SUCCESS` with the target address gives `Reached`, and anything else gives `Silent`. Reuse `IcmpHandle` and the aligned buffer from `ping_blocking`. Run it in `spawn_blocking` like `ping`.
- [ ] **Step 4: Run** `cargo test -p netlantern-platform` (PASS). On Windows, also run a manual smoke check with the example from Task 5's Step 4, or an `#[ignore]` test `real_ttl_1_expires_at_the_gateway` that the author runs with `--ignored`.
- [ ] **Step 5: Commit:** `Add a TTL-limited ping to the platform, with simulated route hops and hop timelines.`

---

### Task 2: Link events (Wi-Fi and interface changes)

**Files:**
- Create: `crates/netlantern-platform/src/link.rs` (types and the pure reason mapping), `crates/netlantern-platform/src/win/events.rs`
- Modify: `crates/netlantern-platform/src/platform.rs`, `lib.rs`, `win/mod.rs`, `win/platform.rs`, `sim/mod.rs`, `sim/scenario.rs`

**Interfaces:**
- Produces:
  ```rust
  pub enum DisconnectReason { AccessPointWentAway, ThisPcDisconnected, Unknown }
  pub enum LinkEvent {
      WifiDisconnected { at: i64, reason: DisconnectReason, raw_reason: Option<u32> },
      WifiConnected { at: i64, bssid: Option<String> },
      WifiRoamed { at: i64, from: Option<String>, to: Option<String> },
      InterfaceDown { at: i64 },
      InterfaceUp { at: i64 },
      AddressChanged { at: i64 },
  }
  pub fn disconnect_reason(wlan_reason_code: u32) -> DisconnectReason;   // pure, in link.rs
  // on trait Platform (sync, not async):
  fn link_events(&self) -> tokio::sync::broadcast::Receiver<LinkEvent>;
  ```
  - **Default method:** `link_events` gets a default body returning the receiver of a channel that never sends (keep the sender in a `OnceLock` so the receiver doesn't close), for the same reason as `ping_ttl` in Task 1.
  - **Derives:** `LinkEvent` and `DisconnectReason` derive `Clone, Debug, PartialEq, Serialize, Deserialize` (`snake_case`, tagged `#[serde(tag = "type")]`), because they are stored inside `Second`.

  `at` is Unix milliseconds from `SystemTime` on Windows, and scenario time in the sim. The runner (Task 7) re-stamps events with its own `Clock` when they arrive, so the source clock only has to be roughly right.
- **Scenario field:** `link_events: Vec<ScenarioLinkEvent>`, where `ScenarioLinkEvent { at_s: u64, event: <LinkEvent without at> }`. Also a timeline field `wifi: { connected: bool, rssi_dbm: i32 }`, so `wifi_current` changes over time. The sim emits each event once, when scenario time passes `at_s`, from a background task started on the first `link_events()` call.

- [ ] **Step 0 (spike, 30 min cap):** on the author's machine, check that `WlanRegisterNotification` (`WLAN_NOTIFICATION_SOURCE_ACM | WLAN_NOTIFICATION_SOURCE_MSM`) delivers callbacks to the unpackaged exe. Use a throwaway example in `crates/netlantern/examples/`, deleted before the commit. Record the result in the task report.
  - **If it doesn't deliver:** the Windows implementation instead polls `wifi_current` every 1 s and derives the same events: connected flipped, BSSID changed. The reason is then always `Unknown`. Note it in the risk log (spec 9).
- [ ] **Step 1: Write failing tests.**
  - `link.rs`: `reason_codes_map_to_the_two_sides`, a table test. Every reason code below has its expected `DisconnectReason`.
    - **`AccessPointWentAway`:** network no longer available, AP-initiated disassociation or deauthentication, association lost, and the AP's beacons stopped.
    - **`ThisPcDisconnected`:** the user or the OS disconnected, the driver was disconnected, a radio-off or power-saving reason, and an interface removal.
    - **`Unknown`:** anything else.

    The builder takes the exact constant values from the `windows` crate (`WLAN_REASON_CODE_*`, and `L2_REASON_CODE_*` / `DOT11_*` as the MSM notifications report them), and lists them in the table with a comment on each.
  - `sim/mod.rs`: `scenario_link_events_arrive_in_order` (paused clock: events at 5 s and 9 s arrive in order with their payloads), and `wifi_timeline_changes_wifi_current`.
- [ ] **Step 2: Run** `cargo test -p netlantern-platform`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - **Windows (`win/events.rs`):** a lazily started background registration that sends into a `broadcast::Sender<LinkEvent>` with capacity 64. It covers:
    - `WlanRegisterNotification` for ACM `disconnected`, `connection_complete` and `roaming_end`;
    - `NotifyIpInterfaceChange` for interface up and down;
    - `NotifyUnicastIpAddressChange` for address changes.

    Unregister on drop, and never panic inside a callback: log once through `tracing` and keep going.
  - **Sim:** as described in the Interfaces block.
- [ ] **Step 4: Run** the tests (PASS). Then run an `#[ignore]` Windows test `real_events_print_for_30_s`. It prints events while the author toggles Wi-Fi, and is noted for the checkpoint.
- [ ] **Step 5: Commit:** `Add link events for Wi-Fi and interface changes, with disconnect reasons and simulated event timelines.`

---

### Task 3: The second-by-second assessment and the episode tracker (pure)

**Files:**
- Create: `crates/netlantern-core/src/recorder/mod.rs`, `recorder/model.rs` (the shared types above), `recorder/config.rs`, `recorder/assess.rs`, `recorder/tracker.rs`
- Modify: `crates/netlantern-core/src/lib.rs` (`pub mod recorder;` plus re-exports of the model and config types)

**Interfaces:**
- Produces:
  ```rust
  pub struct RecorderConfig { /* fields and defaults below */ }
  pub struct RecorderRetention { pub aggregates: Duration, pub episodes: Duration }
  pub struct Assessment { pub at: i64, pub states: BTreeMap<Layer, LayerState> }
  pub fn assess(window: &[Second], cfg: &RecorderConfig) -> Assessment;   // judges the LAST second of `window`, looking back
  pub struct EpisodeTracker { /* private */ }
  pub enum TrackerOutput { Started { at: i64 }, Ended { started_at: i64, ended_at: i64, seconds: Vec<Second>, cut_by_gap: bool } }
  impl EpisodeTracker {
      pub fn new(cfg: &RecorderConfig) -> Self;
      pub fn push(&mut self, second: Second, assessment: &Assessment) -> Vec<TrackerOutput>;
      pub fn gap(&mut self, at: i64) -> Vec<TrackerOutput>;   // the runner saw a clock gap: end any open episode, cut_by_gap = true
      pub fn is_open(&self) -> bool;
  }
  ```
- **`RecorderConfig` defaults** *(Claude's calls; tuned at the checkpoint and recorded in the spec)*:

  | Group | Defaults |
  |---|---|
  | Timing | `tick` 1 s; `probe_timeout` 800 ms; `rssi_every` 2 s; `dns_every` 10 s |
  | Episodes | `settle` 10 s; `tolerance` 1500 ms; `ring` 600 s; `context` 120 s |
  | Failure and gaps | `misses_to_fail` 2; `sleep_gap` 5 s |
  | Loss | `loss_window` 10 s; `loss_degraded` 2 of 10 |
  | Latency (degraded when above for 5 of the last 10 s) | `router_slow_ms` 100.0; `isp_slow_ms` 150.0; `internet_slow_ms` 250.0 |
  | Wi-Fi | `rssi_floor_dbm` −80 |
  | Route tracing | `max_hops` 8; `retrace_every` 15 min; `retrace_after_silent` 60 s |
  | Internet | `internet_targets` [1.1.1.1, 8.8.8.8]; `tcp_fallback_port` 443 |
  | Retention | `retention` { aggregates 7 days, episodes 30 days } |

  Also add `scaled(factor)`, like `MonitorConfig::scaled`, for demo time scaling.
- **Assessment rules:**
  - **Link:**
    - *Failed* when `link.connected == false`, or this second carries `WifiDisconnected` or `InterfaceDown`.
    - *Degraded* when on Wi-Fi with `rssi_dbm` below the floor.
  - **Router, Upstream[i], Isp, Internet:**
    - *Failed* when the last `misses_to_fail` probes of that layer are all `NoAnswer`.
    - *Degraded* when the loss or latency rule in the table above trips.
    - *Unknown* when the probe is `NotProbed`.
    - *Ok* otherwise.
  - **Dns:** *Failed* when the latest DNS probe in the window is `NoAnswer`. DNS is checked every 10 s, so a single miss is enough.
  - **Upstream** is one layer: the worst state of any upstream hop.
  - **Layers that don't apply are left out of `states`:** Upstream when the route has no private hops, and Isp when no ISP hop is known. They are not counted as `Unknown`, so they never lower confidence (Task 4 rule 7). Test: `layers_that_do_not_apply_are_absent`.
  - A failure is **backdated** to the first miss of the run. `Assessment.at` stays the judged second, and the tracker records the start as the first miss's `at`.

- [ ] **Step 1: Write failing tests (`assess.rs`, `tracker.rs`):**
  - `a_single_missed_probe_is_not_a_failure`: router `NoAnswer` once between answers gives `Ok` (or `Degraded` by the loss rule), never `Failed`, and the tracker opens no episode.
  - `two_misses_fail_and_backdate_to_the_first`.
  - `router_judged_by_arp_when_ping_never_answered`. The runner puts the ARP result in `router`, so assess treats it like any probe. The test pins that an `Answered` from ARP keeps the router `Ok` even when `internet` fails.
  - `disconnect_event_fails_the_link_at_once`.
  - `weak_signal_degrades_the_link`.
  - `slow_internet_for_5_of_10_seconds_degrades`.
  - `not_probed_is_unknown_not_failed`.
  - `episode_opens_at_the_first_failure_and_closes_after_10_good_seconds`: `Ended.seconds` contains every second from `started_at − context` to `ended_at`, as far as the pushed history reaches.
  - `flapping_within_the_settle_time_stays_one_episode`.
  - `gap_ends_an_open_episode_as_cut`.
- [ ] **Step 2: Run** `cargo test -p netlantern-core recorder::`. Expected: FAIL.
- [ ] **Step 3: Implement** `assess` and `EpisodeTracker`.
  - **Tracker memory:** the tracker keeps `context` worth of seconds before an episode, and every second during it.
  - **Long episodes** *(plan-level call, to bound memory and storage)*: once an episode runs past 30 minutes, keep its first 120 s and from then on keep a sliding 120 s. The `Ended` output then holds the start, the end, and a marker `Second` gap between them.
- [ ] **Step 4: Run** the tests (PASS).
- [ ] **Step 5: Commit:** `Add the recorder's per-second layer assessment and the episode tracker.`

---

### Task 4: The verdict (pure)

**Files:**
- Create: `crates/netlantern-core/src/recorder/verdict.rs`, `recorder/evidence.rs`

**Interfaces:**
- Consumes: Task 3's model types, `assess`, and `LinkEvent` / `DisconnectReason` (Task 2).
- Produces:
  ```rust
  pub struct EpisodeInput<'a> { pub seconds: &'a [Second], pub cut_by_gap: bool, pub isp_hop_known: bool }
  pub fn judge(input: &EpisodeInput<'_>, cfg: &RecorderConfig) -> (EpisodeKind, Verdict);
  pub fn evidence_lines(input: &EpisodeInput<'_>, verdict: &Verdict) -> Vec<Evidence>;   // called by judge
  ```

**The algorithm** (spec 5.1; the signature doesn't determine it, so it is fixed here):

1. **Assess first:** run `assess` over each second of the episode. For each layer, find its first `Failed` time, `f[layer]`, and its first `Degraded` time, `d[layer]`.
2. **Episode kind:** `Outage` if any layer has an `f`, otherwise `Degradation`. The steps below use `f` for an outage and `d` for a degradation.
3. **Gap:** if `cut_by_gap`, the verdict is `NotSure` with `missing = [Asleep]`.
4. **Sign-in page:** if any second has `portal == Some(true)`, the verdict is `SignInPage`, high confidence.
5. **Lowest layer:** let `L` be the lowest layer that has a time. If `t[L] <= min(t[higher layers]) + tolerance`, `L` is the culprit layer. Otherwise the verdict is `NotSure` with `missing = [MixedEvidence]`.
6. **Map the layer to a culprit:**
   - **Link:**
     - On Ethernet, or when an `InterfaceDown` or `AddressChanged` event came with no Wi-Fi event in the episode, the culprit is `Adapter`.
     - Otherwise it is `WifiConnection`. The sub-cause comes from the first `WifiDisconnected` reason: `AccessPointWentAway`, `ThisPcDisconnected`, or `None` when it is `Unknown` or the failure was a degraded signal.
   - **Router:** `Router`.
   - **Upstream:** `ModemOrUpstream`.
   - **Isp:** `Isp`.
   - **Internet:**
     - When `isp_hop_known` and the ISP layer was `Ok` through `t[Internet]`, the culprit is `WiderInternet`.
     - When `!isp_hop_known`, it is `InternetBeyond` with **medium** confidence.
   - **Dns:** `Dns`.
7. **Confidence:** high by default. It is medium for `InternetBeyond`, and for any culprit where a layer at or below it was `Unknown` in more than 20% of the episode's seconds. That layer is added to `missing` as `ProbesMissing(layer)`.

**Evidence text** (plain language, one line per fact, with `HH:MM:SS` local times formatted by the UI from `at`; the text itself carries no times):
- the culprit layer's first failure ("The router stopped answering.");
- the state of the layers below it ("This PC stayed connected to Wi-Fi with a good signal (−52 dBm).");
- the recovery ("Everything answered again after 2 min 40 s.").

Wording rules:
- `WifiConnection` without `ThisPcDisconnected` uses "The Wi-Fi connection dropped", never "your PC".
- `InternetBeyond` says "No equipment past your router answers test pings on this line, so the ISP and the wider internet can't be told apart."

- [ ] **Step 1: Write failing tests** (`verdict.rs`). Build seconds with a small helper, `secs(&[("router", "ok ok miss miss miss ok"), ...])`, defined in the test module.
  - `router_down_while_wifi_connected_is_router`.
  - `ap_reboot_seen_as_wifi_drop_says_access_point_went_away`: a `WifiDisconnected { reason: AccessPointWentAway }` while the router stops answering at the same second gives `WifiConnection` with sub-cause `AccessPointWentAway`, and no evidence line contains "your PC".
  - `pc_side_disconnect_says_this_pc`.
  - `isp_hop_fails_first_is_isp`.
  - `private_hop_fails_is_modem_or_upstream_never_isp`.
  - `no_isp_hop_gives_internet_beyond_never_isp`.
  - `internet_fails_with_isp_ok_is_wider_internet`.
  - `dns_only_is_dns`.
  - `portal_is_sign_in_page`.
  - `gap_is_not_sure_asleep`.
  - `higher_layer_failing_long_before_a_lower_one_is_not_sure_mixed`.
  - `within_tolerance_the_lower_layer_wins`: the router fails 1.2 s after the internet, and the verdict is `Router`.
  - `ethernet_unplugged_is_adapter`.
  - `degradation_uses_first_degraded_layer`.
  - `unknown_probes_lower_confidence`.
- [ ] **Step 2: Run** `cargo test -p netlantern-core recorder::verdict`. Expected: FAIL.
- [ ] **Step 3: Implement** `judge` and `evidence_lines`.
- [ ] **Step 4: Run** the tests (PASS).
- [ ] **Step 5: Commit:** `Add the recorder verdict that names the layer that failed first, with plain-language evidence.`

---

### Task 5: Finding the route (private hops and the ISP hop)

**Files:**
- Create: `crates/netlantern-core/src/recorder/path.rs`

**Interfaces:**
- Consumes: `Platform::ping_ttl` (Task 1).
- Produces:
  ```rust
  pub enum HopKind { Private, Cgnat, Public }
  pub fn hop_kind(ip: Ipv4Addr) -> HopKind;          // RFC 1918 and link-local → Private; 100.64.0.0/10 → Cgnat; else Public
  pub struct RoutePath { pub upstream: Vec<Ipv4Addr>, pub isp: Option<Ipv4Addr>, pub traced_at: i64 }
  pub async fn trace(platform: &dyn Platform, gateway: Ipv4Addr, target: Ipv4Addr, cfg: &RecorderConfig, now: i64) -> RoutePath;
  pub fn needs_retrace(path: &RoutePath, now: i64, isp_silent_since: Option<i64>, gateway_changed: bool, cfg: &RecorderConfig) -> bool;
  ```
- **How `trace` works:** TTL runs from 2 to `max_hops` (TTL 1 is the gateway). Each TTL gets one probe with `probe_timeout`.
  - Private hops are collected into `upstream` until the first `Cgnat` or `Public` hop, which becomes `isp`.
  - Silent hops are skipped.
  - When nothing beyond the gateway answers, the result is `isp: None`, and `upstream` holds whatever private hops answered.
  - A hop that is the target itself (`Reached`) is never the ISP hop. If the first non-private answer is `Reached`, `isp` is `None`.

- [ ] **Step 1: Write failing tests:**
  - `cgnat_and_silent_hops_are_classified`: `hop_kind` covers 10/8, 172.16/12, 192.168/16, 169.254/16, 100.64.0.0 to 100.127.255.255 as Cgnat, and 100.128.0.1 as Public.
  - `trace_finds_double_nat_then_isp`: sim route `[192.168.0.1, 100.64.3.1, 203.0.113.9]` gives upstream `[192.168.0.1]` and isp `100.64.3.1`.
  - `trace_with_silent_isp_hops_returns_none`.
  - `the_target_is_never_the_isp_hop`.
  - `retrace_rules`: retrace after 15 min, after 60 s of a silent ISP hop, and on a gateway change; no retrace otherwise.
- [ ] **Step 2: Run** `cargo test -p netlantern-core recorder::path`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the tests (PASS). Add an `#[ignore]` real test, `real_trace_prints_the_route`, for the checkpoint.
- [ ] **Step 5: Commit:** `Add route tracing that finds private upstream hops and the ISP's first hop.`

---

### Task 6: Recorder storage (schema v4)

**Files:**
- Create: `crates/netlantern-core/src/store/recorder.rs`
- Modify: `crates/netlantern-core/src/store/migrations.rs` (add `SCHEMA_V4`), `store/mod.rs`, `store/reset.rs` ("Delete all data" also clears the new tables)

**Interfaces:**
- Produces, as methods on `Store`:
  ```rust
  pub async fn insert_episode(&self, e: &Episode, seconds: &[Second]) -> Result<EpisodeId, StoreError>;
  pub async fn episodes(&self, network: Option<NetworkId>, from: i64, to: i64) -> Result<Vec<Episode>, StoreError>;   // newest first, overlapping [from, to)
  pub async fn episode(&self, id: EpisodeId) -> Result<Option<(Episode, Vec<Second>)>, StoreError>;
  pub async fn insert_aggregates(&self, rows: &[Aggregate]) -> Result<(), StoreError>;
  pub async fn aggregates(&self, network: Option<NetworkId>, from: i64, to: i64) -> Result<Vec<Aggregate>, StoreError>;
  pub async fn prune_recorder(&self, now: i64, r: &RecorderRetention) -> Result<(), StoreError>;
  pub struct Aggregate { pub network_id: Option<NetworkId>, pub layer: Layer, pub bucket_start: i64, pub min_ms: Option<f64>, pub avg_ms: Option<f64>, pub max_ms: Option<f64>, pub sent: u32, pub lost: u32 }
  ```
- **Schema v4:**
  ```sql
  CREATE TABLE recorder_episodes(id INTEGER PRIMARY KEY, network_id INTEGER REFERENCES networks(id) ON DELETE SET NULL,
      started_at INTEGER NOT NULL, ended_at INTEGER NOT NULL, kind TEXT NOT NULL, culprit TEXT NOT NULL,
      confidence TEXT NOT NULL, verdict TEXT NOT NULL /* JSON Verdict */, seconds BLOB NOT NULL /* JSON Vec<Second> */);
  CREATE INDEX recorder_episodes_time ON recorder_episodes(network_id, started_at);
  CREATE TABLE recorder_aggregates(network_id INTEGER, layer TEXT NOT NULL, bucket_start INTEGER NOT NULL,
      min_ms REAL, avg_ms REAL, max_ms REAL, sent INTEGER NOT NULL, lost INTEGER NOT NULL);
  CREATE INDEX recorder_aggregates_time ON recorder_aggregates(network_id, bucket_start);
  ```

- [ ] **Step 1: Write failing tests** (`store/recorder.rs`, using `Store` in memory as the other store tests do):
  - `an_episode_round_trips_with_its_seconds`.
  - `episodes_overlapping_the_range_come_newest_first`.
  - `prune_drops_old_episodes_and_aggregates_by_their_own_retention`.
  - `delete_all_data_clears_recorder_tables`.
  - `upgrade_from_v3_keeps_existing_data`: open a v3 database built by the existing migration list, then upgrade it.
- [ ] **Step 2: Run** `cargo test -p netlantern-core store::recorder`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p netlantern-core` (PASS).
- [ ] **Step 5: Commit:** `Store recorder episodes with their seconds and 10-second aggregates, with their own retention.`

---

### Task 7: The recorder runner

**Files:**
- Create: `crates/netlantern-core/src/recorder/runner.rs`, `recorder/probe.rs`
- Modify: `crates/netlantern-core/src/events.rs` (new event kinds), `crates/netlantern-core/src/diagnose/probe.rs` (extract `pub(crate) async fn portal_matches(netio: &dyn NetIo, cfg: &DiagnoseConfig) -> bool` from `fill_internet`'s portal request and `judge::classify_portal`, used by both)
- Create: `scenarios/recorder-router-reboot.json`, `scenarios/recorder-cgnat-isp-down.json`, `scenarios/recorder-sleep.json`

**Interfaces:**
- Consumes: everything from Tasks 1–6, plus `Monitor::status().network_id`, `Clock`, `EventBus`, and `Store`.
- Produces:
  ```rust
  pub struct Recorder { /* private */ }
  pub enum RecorderState { Recording, NotConnected, Stopped }
  pub struct RecorderStatus { pub state: RecorderState, pub since: Option<i64>, pub open_episode_started_at: Option<i64>, pub path: Option<RoutePath>, pub last: Option<Second> }
  impl Recorder {
      pub fn new(platform: Arc<dyn Platform>, netio: Arc<dyn NetIo>, store: Store, bus: Arc<EventBus>,
                 monitor: Arc<Monitor>, clock: Arc<dyn Clock>, cfg: RecorderConfig) -> Arc<Self>;
      pub fn start(self: &Arc<Self>);
      pub async fn stop(&self);                 // bounded like Monitor::stop
      pub fn status(&self) -> RecorderStatus;
      pub fn recent(&self) -> Vec<Second>;     // the ring buffer, oldest first
  }
  // events.rs
  EventKind::RecorderEpisodeStarted { at: i64 }            // serde rename "recorder.episode_started"
  EventKind::RecorderEpisodeEnded { episode: Episode }     // serde rename "recorder.episode_ended"
  ```

**Loop behaviour** (each 1 s tick, with `MissedTickBehavior::Skip`):
1. **Interface:** read `active_interface()` every 5 s. On a change of gateway, address or kind, close any open episode without storing it, clear the ring, retrace, and keep going. On `NotConnected`, set the state to `NotConnected` and idle.
2. **Gaps:** if `now − last_tick_end > sleep_gap`, call `tracker.gap(...)`.
3. **Probes, run concurrently, each with `probe_timeout`:**
   - Router: ping, or `arp_resolve` while the gateway has not answered a ping in this recording.
   - Each upstream hop and the ISP hop: plain `ping`.
   - Internet: alternate the targets; on `NoAnswer`, a TCP connect to 443 counts as answered.
   - DNS: every `dns_every`, and right after the internet layer recovers.
   - Wi-Fi: `wifi_current` every `rssi_every`.
   - Link events: drain them into this second, re-stamped with `Clock`.
4. **Portal:** run `portal_matches` once per episode, the first time the internet layer fails while the router is `Ok`. Also run it once after each interface change.
5. **Assess and track:**
   - Push the second into the ring, `assess`, and push it into the tracker.
   - On `Started`, publish `RecorderEpisodeStarted`.
   - On `Ended`, run `judge`, take `network_id` from `monitor.status()`, store the episode, publish `RecorderEpisodeEnded`, and log the verdict at INFO without addresses.
6. **Aggregates:** every 10 s, aggregate the ring's last 10 seconds per layer and write them.
7. **Prune:** once an hour, run `prune_recorder`.

**Failure handling:** a store or probe error never stops the loop. Each kind is logged once, as `monitor::sampler::Faults` does.

- [ ] **Step 1: Write failing integration tests** (`crates/netlantern-core/tests/recorder.rs`, `SimNetwork` with `start_paused = true` and `TokioClock`):
  - `router_reboot_is_recorded_as_one_episode` (`recorder-router-reboot.json`): the gateway stops answering ping and ARP from 30 s to 60 s, and a `WifiDisconnected { AccessPointWentAway }` arrives at 30 s. Exactly one episode is stored, with culprit `WifiConnection`, sub-cause `AccessPointWentAway`, and an end about 10 s after recovery.
  - `isp_hop_down_with_cgnat_route_is_isp` and `silent_route_internet_down_is_internet_beyond` (`recorder-cgnat-isp-down.json`, plus a variant with every hop silent).
  - `sleep_mid_episode_cuts_it_and_marks_it_not_sure` (`recorder-sleep.json` plus `TokioClock::jump(600_000)` mid-episode): one episode, `NotSure` with `Asleep`, `ended_at` at the jump, and no episode spanning the 10 minutes.
  - `switching_networks_restarts_without_a_false_outage`: use `SimNetwork::set_interface_ip` and a gateway change mid-run. No episode is stored, the path is retraced, and recording continues.
  - `a_router_that_ignores_ping_is_not_an_outage`: a gateway with `ping_ms: null` and `arp: true` runs for 2 minutes with no episodes.
  - `healthy_line_records_aggregates_and_no_episodes`.
  - `events_are_published_for_start_and_end`.
  - `stop_returns_within_grace`.
- [ ] **Step 2: Run** `cargo test -p netlantern-core --test recorder`. Expected: FAIL.
- [ ] **Step 3: Implement** `probe.rs` (one function per layer, returning `Probe`) and `runner.rs`.
- [ ] **Step 4: Run** `cargo test -p netlantern-core` (PASS), then clippy and fmt.
- [ ] **Step 5: Commit:** `Add the recorder runner that probes every layer each second and stores judged episodes.`

---

### Task 8: Recorder API and host wiring

**Files:**
- Modify: `crates/netlantern-server/src/state.rs` (`AppState.recorder: Arc<Recorder>`, built but not started, like `monitor`), `crates/netlantern-server/src/routes.rs`, `crates/netlantern/src/host.rs` (start and stop it beside the monitor; scale its config in demo like `MonitorConfig::scaled`), `apps/desktop/src-tauri` (only if it builds `AppState` itself: start and stop the same way)
- Test: `crates/netlantern-server/tests/` (a new `recorder_api.rs`, following the existing API test style with `reqwest` and a session cookie)

**Interfaces:**
- Produces these routes (all behind the existing guard and session):
  - `GET /api/recorder`: `RecorderStatus` as JSON.
  - `GET /api/recorder/recent`: the ring buffer as `Vec<Second>`.
  - `GET /api/recorder/episodes?from=<ms>&to=<ms>`: a list of `Episode` without seconds. It defaults to the last 24 h, and the maximum range is 400 days. A larger range or `from > to` is a 400 in the existing `ApiError` style.
  - `GET /api/recorder/episodes/{id}`: `{ episode: Episode, seconds: Vec<Second> }`, or 404.
  - `GET /api/recorder/aggregates?from&to`: `Vec<Aggregate>`, with the same range rules.
  - The WebSocket `/api/events` carries the two new event kinds with no change to `ws.rs` beyond what serde gives.

- [ ] **Step 1: Write failing tests:**
  - `recorder_status_is_served`.
  - `episodes_default_to_the_last_24_hours`.
  - `episode_detail_includes_seconds_and_404s_when_missing`.
  - `bad_ranges_are_400`.
  - `recorder_routes_need_a_session`.
  - `episode_events_reach_the_websocket`.
- [ ] **Step 2: Run** `cargo test -p netlantern-server --test recorder_api`. Expected: FAIL.
- [ ] **Step 3: Implement.** Also add the new types to the UI's API types in `ui/src/api/` so 8c can use them. These are types only, with a `tsc` check and no screens.
- [ ] **Step 4: Run** `cargo test --workspace`, and in `ui` run `npm run lint && npm test` (PASS). Then start `netlantern --demo` and confirm `GET /api/recorder` reports `recording`.
- [ ] **Step 5: Commit:** `Serve the recorder status, recent seconds, episodes and aggregates, and start the recorder with the host.`

---

### Task 9: Extension points for the private build

**Files:**
- Create: `crates/netlantern-server/src/extension.rs`, `ui/src/extensions.ts`
- Modify: `crates/netlantern-server/src/lib.rs`, `routes.rs`, `crates/netlantern/src/host.rs` (`HostOptions.extensions`), `ui/src/App.tsx`, `ui/src/components/Shell.tsx`, `ui/vite.config.ts`, `ui/tsconfig*.json`

**Interfaces:**
- Produces (Rust):
  ```rust
  pub trait Extension: Send + Sync {
      fn name(&self) -> &'static str;
      fn routes(&self) -> axum::Router<AppState> { axum::Router::new() }      // merged INSIDE the guard and session layers; paths must start with /api/x/<name>/
      fn start(&self, state: &AppState) {}                                     // called after monitor and recorder start
      fn stop(&self) -> futures::future::BoxFuture<'static, ()> { Box::pin(async {}) }   // awaited on quit, within the existing quit bound
      fn recorder_retention(&self) -> Option<RecorderRetention> { None }       // the largest of all extensions wins over the default
  }
  pub fn router_with(state: AppState, extensions: &[Arc<dyn Extension>]) -> Router;   // `router(state)` becomes `router_with(state, &[])`
  // HostOptions gains: pub extensions: Vec<Arc<dyn Extension>>   (empty in every public binary)
  ```
- Produces (UI):
  ```ts
  export interface UiExtensionPage { path: string; label: string; navOrder: number; element: React.ReactNode }
  export const extensionPages: UiExtensionPage[];   // public file exports []
  ```
  `App.tsx` adds a `<Route>` per page inside `Shell`. `Shell` adds nav links sorted by `navOrder` after the built-in links. `vite.config.ts` resolves the import `@netlantern/extensions` to `NL_UI_EXTENSIONS` when that environment variable is set, and to `src/extensions.ts` otherwise. Add the matching `paths` entry in tsconfig.

- [ ] **Step 1: Write failing tests:**
  - Rust (`crates/netlantern-server/tests/extension.rs`):
    - `extension_routes_are_served_behind_the_guard`: a test extension's `/api/x/test/ping` answers with a session and is refused without one, and with a foreign `Host` header.
    - `an_extension_route_outside_its_prefix_is_rejected_at_build`: `router_with` panics with a clear message naming the extension.
    - `largest_recorder_retention_wins`.
    - `extensions_start_and_stop_with_the_host` (host test, `Backend::Memory`).
  - UI (`ui/src/App.test.tsx`, `Shell.test.tsx`): `extension_pages_get_a_route_and_a_nav_link`, using `vi.mock("@netlantern/extensions")` with one page, and `no_extension_pages_by_default`.
- [ ] **Step 2: Run** `cargo test -p netlantern-server --test extension` and, in `ui`, `npm test`. Expected: FAIL.
- [ ] **Step 3: Implement.** The public binaries (`netlantern.exe` and the Tauri app) pass `extensions: vec![]`.
- [ ] **Step 4: Run** `cargo test --workspace`, and in `ui` run `npm run lint && npm test && npm run build` (PASS).
- [ ] **Step 5: Commit:** `Add extension points for extra server routes, background tasks, recorder retention and UI pages.`

---

### Task 10: Footprint check, docs and the phase checkpoint

**Files:**
- Create: `docs/checkpoints/phase-8a.md`
- Modify: `docs/superpowers/specs/2026-12-09-flight-recorder-and-office-design.md` (record the defaults table from Task 3, the retention call, the spike result from Task 2, and the measured footprint), `README.md` (one short "Flight recorder (in progress)" note under the features, with what it contacts), `CHANGELOG.md` (Unreleased section)

- [ ] **Step 1: Measure the footprint.**
  - Run the release build for 30 minutes on the author's machine, or on the build machine if that isn't possible: `netlantern.exe` against the real network, or `--demo` with a note saying so.
  - Sample CPU and working set every 10 s with a PowerShell `Get-Process` loop.
  - Expected: < 1% average CPU and < 60 MB RAM. If it misses, apply the risk-table fallback (adaptive rate: 2 s probes when no episode is open) and measure again.
- [ ] **Step 2: Write `docs/checkpoints/phase-8a.md`** with numbered items, each with a blank `Result:` line for the author:
  1. Real TTL trace (`real_trace_prints_the_route`): does the ISP hop look right? Is it a public or CGNAT address?
  2. Real link events (`real_events_print_for_30_s`) while toggling Wi-Fi, turning off the router's Wi-Fi, and walking out of range: which reasons appear?
  3. Pull the router's WAN cable for 60 s: one episode, verdict ISP, internet beyond, or modem or upstream, whichever matches the line.
  4. Power off the router for 60 s: one episode, Wi-Fi connection with "the access point went away" (or Router on Ethernet).
  5. Set an unused DNS server: verdict DNS.
  6. Sleep the laptop for 5 minutes during a WAN-cable pull: the episode is cut, Not sure (asleep).
  7. Footprint numbers from Step 1.
  8. `GET /api/recorder/episodes` shows all of the above with sensible evidence text.
- [ ] **Step 3: Run the full suite** (`cargo test --workspace`, clippy, fmt, and in `ui` `npm run lint && npm test && npm run build`) and note the counts in the checkpoint.
- [ ] **Step 4: Commit:** `Record the recorder's defaults, footprint and the phase 8a checkpoint.`
