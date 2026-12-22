//! The recorder task: every second it probes each layer of the path, keeps
//! the seconds in a ring buffer, assesses them, tracks episodes, and judges
//! and stores each episode as it closes (spec 5.1). Every 10 s it stores
//! per-layer aggregates; once an hour it prunes old recorder data.
//!
//! Choices made here:
//! - The interface is read every 5 s, and at once when a disconnect or
//!   adapter event arrives or the router missed its last probe, alongside
//!   that second's probes (so a tick never runs past one probe timeout). A
//!   change of gateway, address or kind drops that second, its events and
//!   any open episode (published as discarded) and starts again.
//! - Windows reports interface up/down and address changes for every adapter
//!   (VPNs and virtual switches too) without saying which. Such an event is
//!   kept only when the active interface is gone or changed when it is read;
//!   while the active interface stands unchanged it was another adapter's,
//!   and it is dropped. Wi-Fi events are dropped on a wired interface.
//! - Only "not connected" counts as the interface going away; a read that
//!   fails otherwise or times out leaves the last interface standing. Gone
//!   while recording, the interface is recorded as a dropped link for
//!   `disconnected_hold`, so a router reboot that takes the Wi-Fi down is
//!   still an episode. Past that the open episode is judged and stored as it
//!   stands (never dropped), and the recorder idles until a network comes
//!   back.
//! - After a sleep the Wi-Fi may need a few seconds to reassociate. For up
//!   to `wake_grace`, until the link is back, seconds without a link are
//!   not recorded and disconnects are dropped, so waking up is no outage.
//! - The route is traced in a background task, so a slow trace never delays
//!   the 1 s probes. A trace on a working line leaves out hops that do not
//!   answer a plain ping; a retrace during an outage keeps the hops
//!   confirmed before, so a long ISP outage does not hide the ISP hop.
//! - The internet targets alternate; each target that misses a ping gets a
//!   TCP connect alongside its next ping, so one that blocks ICMP is judged
//!   by TCP on its own turns.

use std::collections::VecDeque;
use std::net::Ipv4Addr;
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures::future::join_all;
use futures::FutureExt;
use netlantern_platform::{Interface, InterfaceKind, LinkEvent, NetIo, Platform, PlatformError};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, MissedTickBehavior};

use super::assess::assess;
use super::config::{ms, RecorderConfig, RecorderRetention};
use super::model::{Episode, Layer, LayerState, LinkKind, LinkSnapshot, Probe, Second};
use super::path::{needs_retrace, trace, HopEcho, RoutePath};
use super::probe;
use super::targets::Targets;
use super::tracker::{EpisodeTracker, TrackerOutput};
use super::verdict::{judge, EpisodeInput};
use crate::diagnose::DiagnoseConfig;
use crate::events::{EventBus, EventKind};
use crate::monitor::{Clock, Faults, Monitor};
use crate::store::{Aggregate, Store};

/// How often the active interface is read when nothing prompts it.
const INTERFACE_EVERY: Duration = Duration::from_secs(5);
/// The length of one aggregate bucket.
const AGGREGATE_EVERY: Duration = Duration::from_secs(10);
/// How often old recorder data is pruned.
const PRUNE_EVERY: Duration = Duration::from_secs(3600);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecorderState {
    Recording,
    NotConnected,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecorderStatus {
    pub state: RecorderState,
    /// Unix ms when `state` began; `None` before the first tick.
    pub since: Option<i64>,
    pub open_episode_started_at: Option<i64>,
    /// The route as last traced, with only the hops that answer ping.
    pub path: Option<RoutePath>,
    /// The latest second recorded.
    pub last: Option<Second>,
}

/// Runs the flight recorder in the background. See the module docs.
pub struct Recorder {
    inner: Arc<Inner>,
    running: Mutex<Option<Running>>,
}

struct Running {
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}

struct Inner {
    platform: Arc<dyn Platform>,
    netio: Arc<dyn NetIo>,
    store: Store,
    bus: Arc<EventBus>,
    monitor: Arc<Monitor>,
    clock: Arc<dyn Clock>,
    cfg: RecorderConfig,
    /// The captive-portal URL and its expected answer, as the diagnosis uses.
    diag: DiagnoseConfig,
    faults: Faults,
    /// `last` is left `None` here and read from the ring.
    status: Mutex<RecorderStatus>,
    ring: Mutex<VecDeque<Second>>,
    ring_len: usize,
    /// How many of the latest seconds `assess` is given.
    look_back: usize,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether `every` has passed since `last` (always, the first time).
fn due(last: Option<i64>, now: i64, every: Duration) -> bool {
    last.is_none_or(|l| now.saturating_sub(l) >= ms(every))
}

fn ticks(d: Duration, tick: Duration) -> usize {
    let t = tick.as_millis().max(1);
    usize::try_from(d.as_millis() / t)
        .unwrap_or(usize::MAX)
        .max(1)
}

fn is_adapter_event(e: &LinkEvent) -> bool {
    matches!(
        e,
        LinkEvent::InterfaceDown { .. }
            | LinkEvent::InterfaceUp { .. }
            | LinkEvent::AddressChanged { .. }
    )
}

fn is_wifi_event(e: &LinkEvent) -> bool {
    matches!(
        e,
        LinkEvent::WifiDisconnected { .. }
            | LinkEvent::WifiConnected { .. }
            | LinkEvent::WifiRoamed { .. }
    )
}

/// The event stamped with `at`, the recorder's clock, in place of the
/// platform's own time.
fn restamp(mut e: LinkEvent, now: i64) -> LinkEvent {
    match &mut e {
        LinkEvent::WifiDisconnected { at, .. }
        | LinkEvent::WifiConnected { at, .. }
        | LinkEvent::WifiRoamed { at, .. }
        | LinkEvent::InterfaceDown { at }
        | LinkEvent::InterfaceUp { at }
        | LinkEvent::AddressChanged { at } => *at = now,
    }
    e
}

/// Whether two readings of the active interface are the same network
/// attachment: same gateway, address and kind.
fn same_attachment(a: &Interface, b: &Interface) -> bool {
    a.gateway == b.gateway && a.ip == b.ip && a.kind == b.kind
}

/// What one interface read found.
enum Read {
    Skipped,
    Iface(Interface),
    NotConnected,
    /// An error other than "not connected", or no answer in time.
    Failed,
}

/// What the recorder knows between ticks. Owned by the loop task.
struct LoopState {
    events: broadcast::Receiver<LinkEvent>,
    iface: Option<Interface>,
    last_iface_check: Option<i64>,
    /// When the active interface went away while recording.
    disconnected_since: Option<i64>,
    /// When the last tick finished.
    last_tick_end: Option<i64>,
    /// Set after a sleep: until then, or until the link is back, seconds
    /// without a link are not recorded (see `tick`).
    wake_until: Option<i64>,
    tracker: EpisodeTracker,
    gateway_answered_ping: bool,
    router_missed: bool,
    /// Which internet target to check, and which are set aside.
    targets: Targets,
    /// Per internet target: its last ping went unanswered, so try TCP
    /// alongside its next one.
    internet_missed: Vec<bool>,
    internet_failed: bool,
    /// Until then a TCP check joins every internet ping (after a miss).
    tcp_until: Option<i64>,
    dns_next: bool,
    last_dns: Option<i64>,
    last_wifi: Option<i64>,
    wifi_connected: bool,
    rssi_dbm: Option<i32>,
    bssid: Option<String>,
    path: Option<RoutePath>,
    tracing: Option<JoinHandle<RoutePath>>,
    /// The trace in progress started while the internet layer was failing.
    trace_while_failing: bool,
    isp_silent_since: Option<i64>,
    /// How the route's hops answer while the internet works.
    hop_echo: HopEcho,
    portal_due: bool,
    /// The portal was checked in the episode now open.
    portal_checked: bool,
    bucket_start: Option<i64>,
    last_prune: Option<i64>,
}

impl LoopState {
    fn new(events: broadcast::Receiver<LinkEvent>, cfg: &RecorderConfig) -> Self {
        Self {
            events,
            iface: None,
            last_iface_check: None,
            disconnected_since: None,
            last_tick_end: None,
            wake_until: None,
            tracker: EpisodeTracker::new(cfg),
            gateway_answered_ping: false,
            router_missed: false,
            targets: Targets::new(cfg.internet_targets.len()),
            internet_missed: vec![false; cfg.internet_targets.len()],
            internet_failed: false,
            tcp_until: None,
            dns_next: false,
            last_dns: None,
            last_wifi: None,
            wifi_connected: true,
            rssi_dbm: None,
            bssid: None,
            path: None,
            tracing: None,
            trace_while_failing: false,
            isp_silent_since: None,
            hop_echo: HopEcho::default(),
            portal_due: false,
            portal_checked: false,
            bucket_start: None,
            last_prune: None,
        }
    }

    /// Every link event that arrived, stamped `now`.
    fn drain(&mut self, now: i64) -> Vec<LinkEvent> {
        let mut out = Vec::new();
        loop {
            match self.events.try_recv() {
                Ok(e) => out.push(restamp(e, now)),
                Err(broadcast::error::TryRecvError::Lagged(_)) => {}
                Err(_) => return out,
            }
        }
    }

    fn stop_trace(&mut self) {
        if let Some(t) = self.tracing.take() {
            t.abort();
        }
    }
}

impl Recorder {
    pub fn new(
        platform: Arc<dyn Platform>,
        netio: Arc<dyn NetIo>,
        store: Store,
        bus: Arc<EventBus>,
        monitor: Arc<Monitor>,
        clock: Arc<dyn Clock>,
        cfg: RecorderConfig,
    ) -> Arc<Self> {
        let ring_len = ticks(cfg.ring, cfg.tick);
        let look_back = ticks(cfg.loss_window, cfg.tick)
            .max(ticks(cfg.dns_every, cfg.tick) * 2)
            .max(cfg.misses_to_fail as usize)
            + 1;
        Arc::new(Self {
            inner: Arc::new(Inner {
                platform,
                netio,
                store,
                bus,
                monitor,
                clock,
                cfg,
                diag: DiagnoseConfig::default(),
                faults: Faults::default(),
                status: Mutex::new(RecorderStatus {
                    state: RecorderState::Stopped,
                    since: None,
                    open_episode_started_at: None,
                    path: None,
                    last: None,
                }),
                ring: Mutex::new(VecDeque::with_capacity(ring_len)),
                ring_len,
                look_back,
            }),
            running: Mutex::new(None),
        })
    }

    /// Spawns the loop. A second call is a no-op.
    pub fn start(self: &Arc<Self>) {
        let mut running = lock(&self.running);
        if running.is_some() {
            return;
        }
        let (stop, stopped) = watch::channel(false);
        let task = tokio::spawn(Arc::clone(&self.inner).run(stopped));
        *running = Some(Running { stop, task });
    }

    /// Stops the loop: the tick in progress gets `stop_grace` to finish, then
    /// it is dropped. An episode still open is not stored.
    pub async fn stop(&self) {
        let running = lock(&self.running).take();
        if let Some(r) = running {
            let _ = r.stop.send(true);
            let _ = r.task.await;
        }
        let now = self.inner.clock.now_ms();
        let mut status = lock(&self.inner.status);
        if status.state != RecorderState::Stopped {
            status.state = RecorderState::Stopped;
            status.since = Some(now);
        }
        status.open_episode_started_at = None;
    }

    /// Drops what is kept in memory: the ring of seconds, the open episode
    /// marker and the traced route (so `status().last` is `None` too). For
    /// "Delete all data", after `stop`: nothing is published, and the open
    /// episode itself lived in the stopped loop, so it is already gone.
    pub fn forget(&self) {
        lock(&self.inner.ring).clear();
        let mut status = lock(&self.inner.status);
        status.open_episode_started_at = None;
        status.path = None;
        status.last = None;
    }

    pub fn status(&self) -> RecorderStatus {
        let mut status = lock(&self.inner.status).clone();
        status.last = lock(&self.inner.ring).back().cloned();
        status
    }

    /// How long this recorder keeps its episodes and aggregates.
    pub fn retention(&self) -> RecorderRetention {
        self.inner.cfg.retention
    }

    /// The ring buffer of recent seconds, oldest first.
    pub fn recent(&self) -> Vec<Second> {
        lock(&self.inner.ring).iter().cloned().collect()
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if let Some(r) = lock(&self.running).take() {
            r.task.abort();
        }
    }
}

impl Inner {
    async fn run(self: Arc<Self>, mut stopped: watch::Receiver<bool>) {
        let mut st = LoopState::new(self.platform.link_events(), &self.cfg);
        let mut interval = tokio::time::interval(self.cfg.tick);
        interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                biased;
                _ = stopped.changed() => break,
                _ = interval.tick() => {}
            }
            let began = self.clock.now_ms();
            let outcome = {
                let tick = AssertUnwindSafe(self.tick(&mut st)).catch_unwind();
                tokio::pin!(tick);
                tokio::select! {
                    r = &mut tick => Some(r),
                    _ = stopped.changed() => {
                        // Quitting: give the tick a moment, then drop it.
                        if let Ok(Err(_)) = tokio::time::timeout(self.cfg.stop_grace, &mut tick).await {
                            tracing::error!("a recorder tick panicked while stopping");
                        }
                        None
                    }
                }
            };
            match outcome {
                None => break,
                Some(Err(_)) => {
                    tracing::error!("a recorder tick panicked; the next tick runs as usual");
                }
                Some(Ok(())) => {}
            }
            // The sleep check measures from here, so a slow tick never looks
            // like a sleep. A tick's probes are cut off at the probe timeout,
            // so a tick that took longer than a sleep gap most likely slept
            // part-way through (its probes were out when the PC went to
            // sleep): then it measures from the tick's start, so the next
            // tick still sees the gap. The tick also awaits the store
            // (handle, aggregate, prune), which has no such cut-off, so a
            // store stall past the sleep gap is read as a sleep too: the safe
            // direction, as the episode is then cut as "not sure".
            let ended = self.clock.now_ms();
            st.last_tick_end = Some(if ended.saturating_sub(began) > ms(self.cfg.sleep_gap) {
                began
            } else {
                ended
            });
        }
        self.discard_open(&st);
        st.stop_trace();
    }

    fn set_state(&self, state: RecorderState, now: i64) {
        let mut status = lock(&self.status);
        if status.state != state || status.since.is_none() {
            status.state = state;
            status.since = Some(now);
        }
    }

    fn clear_ring(&self) {
        lock(&self.ring).clear();
    }

    /// Forgets the recording: any open episode is dropped unstored, and the
    /// ring, the route and what was learned about the gateway start afresh.
    fn reset(&self, st: &mut LoopState) {
        self.discard_open(st);
        st.tracker = EpisodeTracker::new(&self.cfg);
        st.stop_trace();
        st.iface = None;
        st.disconnected_since = None;
        st.wake_until = None;
        st.gateway_answered_ping = false;
        st.router_missed = false;
        st.internet_missed.iter_mut().for_each(|m| *m = false);
        st.targets.reset();
        st.internet_failed = false;
        st.tcp_until = None;
        st.dns_next = false;
        st.last_dns = None;
        st.last_wifi = None;
        st.wifi_connected = true;
        st.rssi_dbm = None;
        st.bssid = None;
        st.path = None;
        st.isp_silent_since = None;
        st.hop_echo = HopEcho::default();
        st.portal_due = false;
        st.portal_checked = false;
        st.bucket_start = None;
        self.clear_ring();
        let mut status = lock(&self.status);
        status.open_episode_started_at = None;
        status.path = None;
    }

    /// Publishes that the open episode, if any, is dropped unstored, so every
    /// published start has a closing event.
    fn discard_open(&self, st: &LoopState) {
        if !st.tracker.is_open() {
            return;
        }
        let started = lock(&self.status).open_episode_started_at.take();
        if let Some(started_at) = started {
            self.bus
                .publish(EventKind::RecorderEpisodeDiscarded { started_at });
        }
    }

    /// Starts recording on `iface`: a fresh start, a route trace and a
    /// captive-portal check.
    fn attach(&self, st: &mut LoopState, iface: Interface, now: i64) {
        if st.iface.is_some() {
            tracing::info!("the network changed; the recorder starts again on the new one");
        }
        self.reset(st);
        st.iface = Some(iface);
        st.portal_due = true;
        self.start_trace(st, now);
    }

    fn start_trace(&self, st: &mut LoopState, now: i64) {
        let (Some(iface), Some(&target)) = (&st.iface, self.cfg.internet_targets.first()) else {
            return;
        };
        let gateway = iface.gateway;
        let platform = Arc::clone(&self.platform);
        let cfg = self.cfg.clone();
        st.stop_trace();
        st.trace_while_failing = st.internet_failed;
        st.tracing = Some(tokio::spawn(async move {
            let path = trace(&*platform, gateway, target, &cfg, now).await;
            probe::echo_checked(&*platform, path, &cfg).await
        }));
        // The silent-ISP rule fires on every call while this is old enough,
        // so it starts again with each trace.
        st.isp_silent_since = None;
    }

    /// Takes a finished trace, and starts a new one when the route is due.
    fn poll_trace(&self, st: &mut LoopState, now: i64) {
        if st.tracing.as_ref().is_some_and(|t| t.is_finished()) {
            let done = st.tracing.take().and_then(FutureExt::now_or_never);
            let mut path = match done {
                Some(Ok(path)) => path,
                Some(Err(e)) => {
                    self.faults.note("recorder route trace", &e);
                    RoutePath {
                        upstream: vec![],
                        isp: None,
                        traced_at: now,
                    }
                }
                None => return,
            };
            if st.trace_while_failing {
                // Hops that stopped answering during an outage are part of
                // it: keep the ones confirmed before. Only a trace on a
                // working line may drop a hop.
                if let Some(old) = &st.path {
                    if path.isp.is_none() {
                        path.isp = old.isp;
                    }
                    if old.upstream.iter().any(|h| !path.upstream.contains(h)) {
                        path.upstream.clone_from(&old.upstream);
                    }
                }
            }
            let path = st.hop_echo.filter(path, now);
            lock(&self.status).path = Some(path.clone());
            st.path = Some(path);
        }
        if st.tracing.is_some() {
            return;
        }
        let retrace = match &st.path {
            None => true,
            Some(p) => needs_retrace(p, now, st.isp_silent_since, false, &self.cfg),
        };
        if retrace {
            self.start_trace(st, now);
        }
    }

    /// Records how the route's hops answered in a second the internet
    /// answered, and drops from the route those that mostly do not.
    fn note_hop_echo(&self, st: &mut LoopState, upstream: &[Probe], isp: Probe, now: i64) {
        let Some(path) = &st.path else {
            return;
        };
        let mut dropped = false;
        let hops = path
            .upstream
            .iter()
            .zip(upstream)
            .map(|(hop, probe)| (*hop, *probe))
            .chain(path.isp.map(|hop| (hop, isp)));
        for (hop, probe) in hops {
            if probe != Probe::NotProbed {
                let answered = matches!(probe, Probe::Answered { .. });
                if st.hop_echo.note(hop, answered, now) {
                    tracing::info!(%hop, "a hop on the route mostly ignores pings; it is no longer pinged");
                    dropped = true;
                }
            }
        }
        if dropped {
            let path = st.hop_echo.filter(path.clone(), now);
            lock(&self.status).path = Some(path.clone());
            st.path = Some(path);
        }
    }

    /// One read of the active interface, cut off at the probe timeout.
    async fn read_interface(&self) -> Read {
        let read =
            tokio::time::timeout(self.cfg.probe_timeout, self.platform.active_interface()).await;
        match read {
            Ok(Ok(iface)) => Read::Iface(iface),
            Ok(Err(PlatformError::NotConnected)) => Read::NotConnected,
            Ok(Err(e)) => {
                self.faults.note("recorder interface", &e);
                Read::Failed
            }
            Err(_) => {
                self.faults.note("recorder interface", &"timed out");
                Read::Failed
            }
        }
    }

    /// Whether this tick reads the interface: every 5 s, and at once when a
    /// disconnect or adapter event arrived or the router missed its last
    /// probe, so a network switch is seen before an episode can open; every
    /// tick while waking up.
    fn interface_due(&self, st: &LoopState, events: &[LinkEvent], now: i64) -> bool {
        st.wake_until.is_some()
            || events
                .iter()
                .any(|e| is_adapter_event(e) || matches!(e, LinkEvent::WifiDisconnected { .. }))
            || st.router_missed
            || due(st.last_iface_check, now, INTERFACE_EVERY)
    }

    async fn tick(&self, st: &mut LoopState) {
        let now = self.clock.now_ms();
        let began = Instant::now();

        // 1. A wall-clock gap (sleep): cut any open episode there.
        if st
            .last_tick_end
            .is_some_and(|l| now.saturating_sub(l) > ms(self.cfg.sleep_gap))
        {
            let out = st.tracker.gap(now);
            self.handle(st, out, false).await;
            self.clear_ring();
            st.isp_silent_since = None;
            st.last_iface_check = None;
            st.last_wifi = None;
            st.bucket_start = None;
            st.wake_until = Some(now.saturating_add(ms(self.cfg.wake_grace)));
        }

        // 2. Link events, 3. an interface to record on.
        let mut events = st.drain(now);
        if st.iface.is_none() {
            st.last_iface_check = Some(now);
            match self.read_interface().await {
                Read::Iface(iface) => self.attach(st, iface, now),
                _ => return self.set_state(RecorderState::NotConnected, now),
            }
            // Events from before the attachment are not about it.
            events.clear();
        }
        let Some((gateway, dns_server, iface_kind)) = st
            .iface
            .as_ref()
            .map(|i| (i.gateway, i.dns_servers.first().copied(), i.kind))
        else {
            return self.set_state(RecorderState::NotConnected, now);
        };
        let kind = match iface_kind {
            InterfaceKind::Wifi => LinkKind::Wifi,
            InterfaceKind::Ethernet | InterfaceKind::Other => LinkKind::Ethernet,
        };
        if kind != LinkKind::Wifi {
            // The radio's events are not about a wired interface.
            events.retain(|e| !is_wifi_event(e));
        }
        let read_due = self.interface_due(st, &events, now);
        if read_due {
            st.last_iface_check = Some(now);
        }
        self.poll_trace(st, now);

        // 4. Probes, and the interface read, all at once: they take at most
        // one probe timeout. The router's ARP fallback runs after them, in
        // what is left of the second.
        let cfg = &self.cfg;
        let wifi_due = kind == LinkKind::Wifi
            && (due(st.last_wifi, now, cfg.rssi_every)
                || events.iter().any(is_wifi_event)
                || st.wake_until.is_some());
        let dns_due = st.dns_next || due(st.last_dns, now, cfg.dns_every);
        let turn = st.targets.pick(now);
        let portal_due = std::mem::take(&mut st.portal_due);
        let (upstream_ips, isp_ip): (&[Ipv4Addr], Option<Ipv4Addr>) = match &st.path {
            Some(p) => (&p.upstream, p.isp),
            None => (&[], None),
        };
        // A TCP check joins the internet ping when this target's last ping
        // went unanswered (it may block ping), and for the loss window after
        // any internet ping miss: pings can be lost on the way while the
        // internet works, so a miss counts (towards an outage or towards
        // loss) only when TCP failed with it.
        let with_tcp = turn.is_some_and(|i| {
            st.internet_missed.get(i).copied().unwrap_or(false)
                || st.internet_failed
                || st.tcp_until.is_some_and(|until| now < until)
        });
        let (platform, netio, faults) = (&*self.platform, &*self.netio, &self.faults);
        let (read, router, upstream, isp, (internet, internet_pinged), dns, wifi, portal) = tokio::join!(
            async {
                if read_due {
                    self.read_interface().await
                } else {
                    Read::Skipped
                }
            },
            probe::ping(platform, faults, gateway, cfg),
            join_all(
                upstream_ips
                    .iter()
                    .map(|&hop| probe::ping(platform, faults, hop, cfg))
            ),
            async {
                match isp_ip {
                    Some(hop) => probe::ping(platform, faults, hop, cfg).await,
                    None => Probe::NotProbed,
                }
            },
            async {
                match turn {
                    Some(i) => {
                        probe::internet(platform, faults, cfg.internet_targets[i], with_tcp, cfg)
                            .await
                    }
                    None => (Probe::NotProbed, false),
                }
            },
            async {
                if dns_due {
                    probe::dns(netio, faults, dns_server, cfg).await
                } else {
                    Probe::NotProbed
                }
            },
            async {
                if wifi_due {
                    probe::wifi(platform, faults, cfg).await
                } else {
                    None
                }
            },
            async {
                if portal_due {
                    Some(probe::portal(netio, &self.diag, cfg).await)
                } else {
                    None
                }
            },
        );

        // The router's ARP fallback, never alongside the pings: on Windows an
        // ARP request makes the pings sent with it fail.
        let router_pinged = matches!(router, Probe::Answered { .. });
        let router = if router_pinged || st.gateway_answered_ping {
            router
        } else {
            let left = cfg.tick.saturating_sub(began.elapsed());
            probe::router_arp(platform, faults, gateway, left.min(cfg.probe_timeout)).await
        };

        // 5. What the interface read says (see the module docs).
        let read_ok = matches!(read, Read::Iface(_));
        match read {
            Read::Iface(iface) => {
                if st
                    .iface
                    .as_ref()
                    .is_some_and(|old| same_attachment(old, &iface))
                {
                    st.disconnected_since = None;
                    events.retain(|e| !is_adapter_event(e));
                    st.iface = Some(iface);
                } else {
                    // A new attachment: this second and its events were
                    // about the old one, so they are dropped.
                    self.attach(st, iface, now);
                    return self.set_state(RecorderState::Recording, now);
                }
            }
            Read::NotConnected => {
                st.disconnected_since.get_or_insert(now);
            }
            // A failed read says nothing: the last interface stands.
            Read::Failed | Read::Skipped => {}
        }
        if st
            .disconnected_since
            .is_some_and(|d| now.saturating_sub(d) > ms(self.cfg.disconnected_hold))
        {
            tracing::info!("not connected for a while; the recorder waits for a network");
            // The episode is judged and stored as it stands, never dropped.
            let out = st.tracker.cut();
            self.handle(st, out, true).await;
            self.reset(st);
            return self.set_state(RecorderState::NotConnected, now);
        }
        if let Some(until) = st.wake_until {
            // Waking up: the link drops and comes back as the Wi-Fi
            // reassociates. Its disconnects are part of waking, and a second
            // without a link is not recorded at all (so no fault, and no
            // empty second either), until the link is back or the grace
            // runs out; past that a missing link counts as usual.
            events.retain(|e| {
                !matches!(
                    e,
                    LinkEvent::WifiDisconnected { .. } | LinkEvent::InterfaceDown { .. }
                )
            });
            let wifi_up = match &wifi {
                Some(reading) => reading.is_some(),
                None => st.wifi_connected,
            };
            let linked =
                read_ok && st.disconnected_since.is_none() && (kind != LinkKind::Wifi || wifi_up);
            if linked || now >= until {
                st.wake_until = None;
            } else {
                return self.set_state(RecorderState::NotConnected, now);
            }
        }
        self.set_state(RecorderState::Recording, now);

        // 6. What the probes taught.
        if dns_due {
            st.last_dns = Some(now);
            // A miss is checked again on the next tick, so a real DNS outage
            // is told from one slow answer quickly.
            st.dns_next = dns == Probe::NoAnswer;
        }
        if wifi_due {
            st.last_wifi = Some(now);
        }
        if let Some(reading) = wifi {
            st.wifi_connected = reading.is_some();
            st.rssi_dbm = reading.as_ref().map(|c| c.rssi_dbm);
            st.bssid = reading.map(|c| c.bssid.to_string());
        }
        st.gateway_answered_ping |= router_pinged;
        st.router_missed = router == Probe::NoAnswer;
        if let Some(missed) = turn.and_then(|i| st.internet_missed.get_mut(i)) {
            *missed = !internet_pinged;
        }
        if turn.is_some() && !internet_pinged {
            st.tcp_until = Some(now.saturating_add(ms(cfg.loss_window)));
        }
        let internet_answered = matches!(internet, Probe::Answered { .. });
        if let Some(i) = turn {
            // A target that fails while another answers is set aside (see
            // `targets.rs`): blocked or misrouted on this line alone.
            if st.targets.note(i, internet_answered, now) == Some(3) {
                let target = cfg.internet_targets[i];
                tracing::info!(%target, "an internet target fails while another answers; it is checked less often");
            }
        }
        if internet_answered && st.internet_failed {
            // Check DNS right after the internet comes back.
            st.dns_next = true;
        }
        st.internet_failed = internet == Probe::NoAnswer;
        match isp {
            Probe::NoAnswer => {
                st.isp_silent_since.get_or_insert(now);
            }
            _ => st.isp_silent_since = None,
        }
        if internet_answered {
            self.note_hop_echo(st, &upstream, isp, now);
        }
        let link = match kind {
            LinkKind::Wifi => LinkSnapshot {
                kind,
                connected: st.disconnected_since.is_none() && st.wifi_connected,
                rssi_dbm: st.rssi_dbm,
                bssid: st.bssid.clone(),
            },
            LinkKind::Ethernet => LinkSnapshot {
                kind,
                connected: st.disconnected_since.is_none(),
                rssi_dbm: None,
                bssid: None,
            },
        };
        let second = Second {
            at: now,
            link,
            events,
            router,
            upstream,
            isp,
            internet,
            internet_tcp: with_tcp,
            dns,
            portal,
        };

        // 7. Ring, assessment, episodes.
        let assessment = {
            let mut ring = lock(&self.ring);
            if ring.len() >= self.ring_len {
                ring.pop_front();
            }
            ring.push_back(second.clone());
            let window = ring.make_contiguous();
            let from = window.len().saturating_sub(self.look_back);
            assess(&window[from..], cfg)
        };
        let state = |layer| assessment.states.get(&layer).copied();
        if state(Layer::Internet) == Some(LayerState::Failed)
            && state(Layer::Router) == Some(LayerState::Ok)
            && !st.portal_checked
        {
            // Once per episode: is a sign-in page in the way?
            st.portal_checked = true;
            st.portal_due = true;
        }
        let out = st.tracker.push(second, &assessment);
        self.handle(st, out, false).await;

        // 8. Aggregates, 9. pruning.
        self.aggregate(st, now).await;
        if due(st.last_prune, now, PRUNE_EVERY) {
            st.last_prune = Some(now);
            let r = self.store.prune_recorder(now, &cfg.retention).await;
            self.faults.ok("recorder prune", r);
        }
    }

    /// Publishes started episodes; judges, stores and publishes ended ones.
    /// `still_down`: the episodes end because the network stayed gone, not
    /// because it recovered.
    async fn handle(&self, st: &mut LoopState, out: Vec<TrackerOutput>, still_down: bool) {
        for o in out {
            match o {
                TrackerOutput::Started { at } => {
                    lock(&self.status).open_episode_started_at = Some(at);
                    self.bus.publish(EventKind::RecorderEpisodeStarted { at });
                }
                TrackerOutput::Ended {
                    started_at,
                    ended_at,
                    seconds,
                    cut_by_gap,
                } => {
                    lock(&self.status).open_episode_started_at = None;
                    st.portal_checked = false;
                    let input = EpisodeInput {
                        seconds: &seconds,
                        started_at,
                        cut_by_gap,
                        isp_hop_known: seconds.iter().any(|s| s.isp != Probe::NotProbed),
                        still_down,
                    };
                    let (kind, verdict) = judge(&input, &self.cfg);
                    tracing::info!(
                        kind = ?kind,
                        culprit = ?verdict.culprit,
                        sub_cause = ?verdict.sub_cause,
                        confidence = ?verdict.confidence,
                        missing = ?verdict.missing,
                        seconds = (ended_at - started_at) / 1000,
                        "recorder episode judged"
                    );
                    let mut episode = Episode {
                        id: None,
                        network_id: self.monitor.status().network_id,
                        started_at,
                        ended_at,
                        kind,
                        verdict,
                    };
                    // Stored with the settle seconds after it, from the ring.
                    let mut stored = seconds;
                    let last = stored.last().map_or(ended_at, |s| s.at);
                    stored.extend(lock(&self.ring).iter().filter(|s| s.at > last).cloned());
                    let r = self.store.insert_episode(&episode, &stored).await;
                    episode.id = self.faults.ok("recorder store episode", r);
                    self.bus
                        .publish(EventKind::RecorderEpisodeEnded { episode });
                }
            }
        }
    }

    /// Every `AGGREGATE_EVERY`, stores per-layer aggregates of the seconds
    /// recorded since the last bucket.
    async fn aggregate(&self, st: &mut LoopState, now: i64) {
        let Some(start) = st.bucket_start else {
            st.bucket_start = Some(now);
            return;
        };
        if now.saturating_sub(start) < ms(AGGREGATE_EVERY) {
            return;
        }
        st.bucket_start = Some(now);
        let network_id = self.monitor.status().network_id;
        let rows: Vec<Aggregate> = {
            let ring = lock(&self.ring);
            let bucket = || ring.iter().filter(|s| s.at >= start && s.at < now);
            let layers: [(Layer, Vec<Probe>); 5] = [
                (Layer::Router, bucket().map(|s| s.router).collect()),
                (
                    Layer::Upstream,
                    bucket().flat_map(|s| s.upstream.iter().copied()).collect(),
                ),
                (Layer::Isp, bucket().map(|s| s.isp).collect()),
                (Layer::Internet, bucket().map(|s| s.internet).collect()),
                (Layer::Dns, bucket().map(|s| s.dns).collect()),
            ];
            layers
                .into_iter()
                .filter_map(|(layer, probes)| summarize(network_id, layer, start, &probes))
                .collect()
        };
        let r = self.store.insert_aggregates(&rows).await;
        self.faults.ok("recorder aggregates", r);
    }
}

/// One layer's bucket; `None` when nothing was probed in it.
fn summarize(
    network_id: Option<crate::model::NetworkId>,
    layer: Layer,
    bucket_start: i64,
    probes: &[Probe],
) -> Option<Aggregate> {
    let (mut sent, mut lost) = (0u32, 0u32);
    let (mut min, mut max, mut sum) = (f64::INFINITY, f64::NEG_INFINITY, 0.0);
    for p in probes {
        match *p {
            Probe::Answered { rtt_ms } => {
                sent += 1;
                min = min.min(rtt_ms);
                max = max.max(rtt_ms);
                sum += rtt_ms;
            }
            Probe::NoAnswer => {
                sent += 1;
                lost += 1;
            }
            Probe::NotProbed => {}
        }
    }
    if sent == 0 {
        return None;
    }
    let answered = sent - lost;
    let (min_ms, avg_ms, max_ms) = match answered {
        0 => (None, None, None),
        n => (Some(min), Some(sum / f64::from(n)), Some(max)),
    };
    Some(Aggregate {
        network_id,
        layer,
        bucket_start,
        min_ms,
        avg_ms,
        max_ms,
        sent,
        lost,
    })
}
