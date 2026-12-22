//! End-to-end flight recorder tests: the recorder runs on tokio's paused clock
//! against a simulated network's timeline and stores judged episodes.
//!
//! The store runs on its own thread, but `Db` waits for it through
//! `spawn_blocking`, so the paused clock does not advance while the store
//! works. Time is moved in small steps ([`STEP`]) so each `sleep` in the
//! tests stops at a fine grain of scenario time.

use std::collections::HashSet;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use netlantern_core::recorder::{
    Culprit, Layer, Missing, Probe, Recorder, RecorderConfig, RecorderState, SubCause,
};
use netlantern_core::{
    Clock, Confidence, Db, EndReason, Episode, EpisodeKind, Event, EventBus, EventKind, Monitor,
    MonitorConfig, NetworkId, NoopNotifier, ScanConfig, ScanManager, ScanMode, Store, SystemClock,
    TokioClock,
};
use netlantern_platform::{
    ArpEntry, HopReply, HttpResponse, Interface, LinkEvent, MacAddr, MdnsService, NearbyNetwork,
    NetIo, NetbiosInfo, PingReply, Platform, PlatformError, SimNetwork, SsdpReply, TcpProbe,
    WifiConnection,
};
use tokio::sync::broadcast;
use tokio::time::Instant;

const STEP: Duration = Duration::from_millis(100);

fn ip(s: &str) -> Ipv4Addr {
    s.parse().unwrap()
}

fn scenario_json(name: &str) -> String {
    let path = format!("{}/../../scenarios/{name}.json", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(path).unwrap()
}

/// The simulator as the platform, with a gateway that can move, an old
/// gateway that can go silent, a ping that can hang, and a record of what
/// was contacted.
struct Net {
    sim: Arc<SimNetwork>,
    /// Replaces the interface's gateway once set.
    gateway: Mutex<Option<Ipv4Addr>>,
    /// An address that answers neither ping nor ARP any more.
    silent: Mutex<Option<Ipv4Addr>>,
    /// Every ping never returns.
    hang_ping: AtomicBool,
    wifi_scans: AtomicUsize,
    /// Every address pinged, TCP-probed or resolved through, while recording.
    contacted: Mutex<HashSet<Ipv4Addr>>,
    recording: AtomicBool,
    /// While true the interface read fails with an error other than "not
    /// connected" (a flaky adapter query); the network itself is fine.
    iface_error: AtomicBool,
    /// Route traces started (TTL-2 probes sent).
    traces: AtomicUsize,
    /// While false the laptop has no network: no interface, nothing answers.
    connected: AtomicBool,
    /// As on Windows: a ping that overlaps an ARP request fails.
    arp_breaks_pings: AtomicBool,
    arps_started: AtomicUsize,
    arps_in_flight: AtomicUsize,
    /// Pings that overlapped an ARP request.
    overlaps: AtomicUsize,
    /// Hops that answer only every n-th ping (a carrier capping pings).
    throttled: Mutex<std::collections::HashMap<Ipv4Addr, (usize, usize)>>,
    /// Pings sent per address while recording.
    pings: Mutex<std::collections::HashMap<Ipv4Addr, usize>>,
    /// While true pings to 1.1.1.1 and 8.8.8.8 get no reply; TCP still works.
    drop_internet_pings: AtomicBool,
    /// Internet pings dropped by `drop_internet_pings`.
    pings_dropped: AtomicUsize,
    /// Addresses that answer neither ping nor TCP (a target blocked or
    /// misrouted on this line).
    dead: Mutex<HashSet<Ipv4Addr>>,
    /// TCP probes sent per address while recording.
    tcps: Mutex<std::collections::HashMap<Ipv4Addr, usize>>,
}

impl Net {
    fn new(sim: Arc<SimNetwork>) -> Self {
        Self {
            sim,
            gateway: Mutex::new(None),
            silent: Mutex::new(None),
            hang_ping: AtomicBool::new(false),
            wifi_scans: AtomicUsize::new(0),
            contacted: Mutex::new(HashSet::new()),
            recording: AtomicBool::new(false),
            connected: AtomicBool::new(true),
            traces: AtomicUsize::new(0),
            iface_error: AtomicBool::new(false),
            arp_breaks_pings: AtomicBool::new(false),
            arps_started: AtomicUsize::new(0),
            arps_in_flight: AtomicUsize::new(0),
            overlaps: AtomicUsize::new(0),
            throttled: Mutex::new(std::collections::HashMap::new()),
            pings: Mutex::new(std::collections::HashMap::new()),
            drop_internet_pings: AtomicBool::new(false),
            pings_dropped: AtomicUsize::new(0),
            dead: Mutex::new(HashSet::new()),
            tcps: Mutex::new(std::collections::HashMap::new()),
        }
    }

    fn note(&self, ip: Ipv4Addr) {
        if self.recording.load(Ordering::SeqCst) {
            self.contacted.lock().unwrap().insert(ip);
        }
    }

    fn is_silent(&self, ip: Ipv4Addr) -> bool {
        *self.silent.lock().unwrap() == Some(ip)
    }

    fn check(&self) -> Result<(), PlatformError> {
        if self.connected.load(Ordering::SeqCst) {
            Ok(())
        } else {
            Err(PlatformError::NotConnected)
        }
    }
}

#[async_trait]
impl Platform for Net {
    async fn active_interface(&self) -> Result<Interface, PlatformError> {
        self.check()?;
        if self.iface_error.load(Ordering::SeqCst) {
            return Err(PlatformError::Io {
                message: "adapter query failed".into(),
            });
        }
        let mut iface = self.sim.active_interface().await?;
        if let Some(g) = *self.gateway.lock().unwrap() {
            iface.gateway = g;
        }
        Ok(iface)
    }
    async fn ping(&self, ip: Ipv4Addr, t: Duration) -> Result<Option<PingReply>, PlatformError> {
        self.note(ip);
        self.check()?;
        if self.hang_ping.load(Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        if self.recording.load(Ordering::SeqCst) {
            *self.pings.lock().unwrap().entry(ip).or_default() += 1;
        }
        let throttled = self
            .throttled
            .lock()
            .unwrap()
            .get_mut(&ip)
            .map(|(every, n)| {
                *n += 1;
                (*n - 1) % *every != 0
            });
        let dropped = self.drop_internet_pings.load(Ordering::SeqCst)
            && (ip == self::ip("1.1.1.1") || ip == self::ip("8.8.8.8"));
        if dropped {
            self.pings_dropped.fetch_add(1, Ordering::SeqCst);
        }
        let dead = self.dead.lock().unwrap().contains(&ip);
        if throttled == Some(true) || dropped || dead {
            tokio::time::sleep(t).await;
            return Ok(None);
        }
        let arps_before = self.arps_started.load(Ordering::SeqCst);
        let arp_busy = self.arps_in_flight.load(Ordering::SeqCst) > 0;
        let reply = if self.is_silent(ip) {
            tokio::time::sleep(t).await;
            Ok(None)
        } else {
            self.sim.ping(ip, t).await
        };
        let overlapped = arp_busy || self.arps_started.load(Ordering::SeqCst) != arps_before;
        if overlapped && self.arp_breaks_pings.load(Ordering::SeqCst) {
            self.overlaps.fetch_add(1, Ordering::SeqCst);
            return Ok(None);
        }
        reply
    }
    async fn ping_ttl(
        &self,
        ip: Ipv4Addr,
        ttl: u8,
        t: Duration,
    ) -> Result<HopReply, PlatformError> {
        self.note(ip);
        if ttl == 2 && self.recording.load(Ordering::SeqCst) {
            self.traces.fetch_add(1, Ordering::SeqCst);
        }
        self.sim.ping_ttl(ip, ttl, t).await
    }
    fn link_events(&self) -> broadcast::Receiver<LinkEvent> {
        self.sim.link_events()
    }
    async fn arp_resolve(
        &self,
        ip: Ipv4Addr,
        t: Duration,
    ) -> Result<Option<MacAddr>, PlatformError> {
        self.check()?;
        if self.is_silent(ip) {
            return Ok(None);
        }
        if self.arp_breaks_pings.load(Ordering::SeqCst) {
            self.arps_started.fetch_add(1, Ordering::SeqCst);
            self.arps_in_flight.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(15)).await;
            self.arps_in_flight.fetch_sub(1, Ordering::SeqCst);
        }
        self.sim.arp_resolve(ip, t).await
    }
    async fn arp_table(&self) -> Result<Vec<ArpEntry>, PlatformError> {
        self.sim.arp_table().await
    }
    async fn tcp_probe(
        &self,
        ip: Ipv4Addr,
        port: u16,
        t: Duration,
    ) -> Result<TcpProbe, PlatformError> {
        self.note(ip);
        self.check()?;
        if self.recording.load(Ordering::SeqCst) {
            *self.tcps.lock().unwrap().entry(ip).or_default() += 1;
        }
        if self.dead.lock().unwrap().contains(&ip) {
            tokio::time::sleep(t).await;
            return Ok(TcpProbe::Filtered);
        }
        self.sim.tcp_probe(ip, port, t).await
    }
    async fn wifi_current(&self) -> Result<Option<WifiConnection>, PlatformError> {
        if !self.connected.load(Ordering::SeqCst) {
            return Ok(None);
        }
        self.sim.wifi_current().await
    }
    async fn wifi_scan(&self) -> Result<Vec<NearbyNetwork>, PlatformError> {
        self.wifi_scans.fetch_add(1, Ordering::SeqCst);
        self.sim.wifi_scan().await
    }
    async fn network_category(
        &self,
    ) -> Result<netlantern_platform::NetworkCategory, PlatformError> {
        self.sim.network_category().await
    }
    async fn firewall_status(
        &self,
        exe: &std::path::Path,
        port: u16,
    ) -> Result<netlantern_platform::FirewallStatus, PlatformError> {
        self.sim.firewall_status(exe, port).await
    }
    async fn os_description(&self) -> String {
        self.sim.os_description().await
    }
}

/// The simulator's lookups, with DNS answers that can go missing, and a
/// record of when the recorder asked.
struct Lookups {
    sim: Arc<SimNetwork>,
    /// How many of the next DNS lookups get no answer in time.
    dns_misses: AtomicUsize,
    /// While true no DNS lookup is answered.
    dns_down: AtomicBool,
    /// When each DNS lookup was asked.
    dns_at: Mutex<Vec<Instant>>,
}

#[async_trait]
impl NetIo for Lookups {
    async fn dns_resolve(
        &self,
        server: Ipv4Addr,
        name: &str,
    ) -> Result<Vec<Ipv4Addr>, PlatformError> {
        self.dns_at.lock().unwrap().push(Instant::now());
        let miss = self.dns_down.load(Ordering::SeqCst)
            || self
                .dns_misses
                .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                .is_ok();
        if miss {
            // Slower than the probe timeout.
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        self.sim.dns_resolve(server, name).await
    }
    async fn http_get(
        &self,
        url: &str,
        follow_redirects: bool,
    ) -> Result<HttpResponse, PlatformError> {
        self.sim.http_get(url, follow_redirects).await
    }
    async fn reverse_dns(
        &self,
        server: Ipv4Addr,
        ip: Ipv4Addr,
    ) -> Result<Option<String>, PlatformError> {
        self.sim.reverse_dns(server, ip).await
    }
    async fn mdns_browse(
        &self,
        local: Ipv4Addr,
        window: Duration,
    ) -> Result<Vec<MdnsService>, PlatformError> {
        self.sim.mdns_browse(local, window).await
    }
    async fn ssdp_search(
        &self,
        local: Ipv4Addr,
        window: Duration,
    ) -> Result<Vec<SsdpReply>, PlatformError> {
        self.sim.ssdp_search(local, window).await
    }
    async fn netbios_status(
        &self,
        ip: Ipv4Addr,
        timeout: Duration,
    ) -> Result<Option<NetbiosInfo>, PlatformError> {
        self.sim.netbios_status(ip, timeout).await
    }
}

struct Rig {
    sim: Arc<SimNetwork>,
    net: Arc<Net>,
    lookups: Arc<Lookups>,
    clock: Arc<TokioClock>,
    /// The clock's reading when the scenario started.
    epoch: i64,
    /// Tokio time when the scenario started.
    t0: Instant,
    store: Store,
    network: NetworkId,
    monitor: Arc<Monitor>,
    recorder: Arc<Recorder>,
    rx: broadcast::Receiver<Event>,
}

async fn rig(name: &str) -> Rig {
    rig_json(&scenario_json(name)).await
}

/// Builds the rig and runs a quick scan so the network is known; the
/// recorder is built but not started.
async fn rig_json(json: &str) -> Rig {
    let sim = Arc::new(SimNetwork::from_json(json).unwrap());
    let t0 = Instant::now();
    let epoch = SystemClock.now_ms();
    let clock = Arc::new(TokioClock::new(epoch));
    let net = Arc::new(Net::new(Arc::clone(&sim)));
    let store = Store::new(Db::open_in_memory().unwrap());
    let bus = Arc::new(EventBus::new(16_384));
    let mut rx = bus.subscribe();
    let scans = Arc::new(ScanManager::new(
        net.clone(),
        sim.clone(),
        Arc::clone(&bus),
        store.clone(),
        ScanConfig::default(),
    ));
    scans.start(ScanMode::Quick).await.unwrap();
    loop {
        match rx.recv().await {
            Ok(e) if matches!(e.kind, EventKind::ScanDone { .. }) => break,
            Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
            Err(e) => panic!("bus closed: {e}"),
        }
    }
    assert!(t0.elapsed() < Duration::from_secs(20), "the scan ran late");
    let network = scans.current_network().await.unwrap().unwrap();
    let monitor = Arc::new(Monitor::new(
        net.clone(),
        sim.clone(),
        store.clone(),
        Arc::clone(&bus),
        Arc::clone(&scans),
        Arc::new(NoopNotifier),
        clock.clone(),
        MonitorConfig::default(),
    ));
    let lookups = Arc::new(Lookups {
        sim: Arc::clone(&sim),
        dns_misses: AtomicUsize::new(0),
        dns_down: AtomicBool::new(false),
        dns_at: Mutex::new(vec![]),
    });
    let recorder = Recorder::new(
        net.clone(),
        lookups.clone(),
        store.clone(),
        Arc::clone(&bus),
        Arc::clone(&monitor),
        clock.clone(),
        RecorderConfig::default(),
    );
    Rig {
        sim,
        net,
        lookups,
        clock,
        epoch,
        t0,
        store,
        network,
        monitor,
        recorder,
        rx,
    }
}

impl Rig {
    fn start(&self) {
        self.net.recording.store(true, Ordering::SeqCst);
        self.recorder.start();
    }

    /// Lets tokio time run until `ms` scenario milliseconds.
    async fn run_until_ms(&self, ms: u64) {
        let target = self.t0 + Duration::from_millis(ms);
        while Instant::now() < target {
            tokio::time::sleep(STEP.min(target - Instant::now())).await;
        }
    }

    async fn run_until(&self, s: u64) {
        self.run_until_ms(s * 1000).await;
    }

    async fn episodes(&self) -> Vec<Episode> {
        self.store.episodes(None, i64::MIN, i64::MAX).await.unwrap()
    }

    /// The one stored episode.
    async fn only_episode(&self) -> Episode {
        let mut all = self.episodes().await;
        assert_eq!(all.len(), 1, "episodes: {all:#?}");
        all.remove(0)
    }

    /// Milliseconds since the scenario started, for a clock reading.
    fn rel(&self, at: i64) -> i64 {
        at - self.epoch
    }

    /// Every event published since the last drain.
    fn drain(&mut self) -> Vec<EventKind> {
        let mut out = Vec::new();
        loop {
            match self.rx.try_recv() {
                Ok(e) => out.push(e.kind),
                Err(broadcast::error::TryRecvError::Lagged(_)) => {}
                Err(_) => return out,
            }
        }
    }

    async fn stop(&self) {
        self.recorder.stop().await;
        self.monitor.stop(EndReason::Quit).await;
    }
}

fn started_events(events: &[EventKind]) -> usize {
    events
        .iter()
        .filter(|e| matches!(e, EventKind::RecorderEpisodeStarted { .. }))
        .count()
}

#[tokio::test(start_paused = true)]
async fn router_reboot_is_recorded_as_one_episode() {
    let r = rig("recorder-router-reboot").await;
    r.monitor.start();
    r.start();
    // Recovered at 60 s; the episode closes only after the settle time.
    r.run_until(66).await;
    assert!(r.episodes().await.is_empty(), "stored before it settled");
    r.run_until(100).await;

    let e = r.only_episode().await;
    assert_eq!(e.kind, EpisodeKind::Outage);
    assert_eq!(e.verdict.culprit, Culprit::WifiConnection);
    assert_eq!(e.verdict.sub_cause, Some(SubCause::AccessPointWentAway));
    assert_eq!(e.network_id, Some(r.network));
    let start = r.rel(e.started_at);
    assert!((30_000..=31_500).contains(&start), "started at {start}");
    // The end is the real recovery, not the close ~10 s later.
    let end = r.rel(e.ended_at);
    assert!((60_000..=61_500).contains(&end), "ended at {end}");

    let (_, seconds) = r.store.episode(e.id.unwrap()).await.unwrap().unwrap();
    assert!(seconds.first().unwrap().at < e.started_at - 10_000);
    assert!(
        seconds.last().unwrap().at > e.ended_at,
        "the settle seconds after the recovery are kept"
    );
    assert!(seconds
        .iter()
        .flat_map(|s| s.events.iter())
        .any(|ev| matches!(ev, LinkEvent::WifiDisconnected { .. })));
    // Link events are stamped with the recorder's clock, not the platform's.
    let ev_at = seconds
        .iter()
        .find(|s| !s.events.is_empty())
        .map(|s| s.at)
        .unwrap();
    assert!(r.rel(ev_at) >= 29_000);
    assert_eq!(r.net.wifi_scans.load(Ordering::SeqCst), 0);
    r.stop().await;
}

#[tokio::test(start_paused = true)]
async fn isp_hop_down_with_cgnat_route_is_isp() {
    let r = rig("recorder-cgnat-isp-down").await;
    r.start();
    r.run_until(25).await;
    let path = r.recorder.status().path.expect("traced");
    assert_eq!(path.isp, Some(ip("100.64.12.1")));
    r.run_until(90).await;

    let e = r.only_episode().await;
    assert_eq!(e.verdict.culprit, Culprit::Isp);
    assert_eq!(e.verdict.confidence, Confidence::High);
    let start = r.rel(e.started_at);
    assert!((30_000..=31_500).contains(&start), "started at {start}");
    r.stop().await;
}

#[tokio::test(start_paused = true)]
async fn an_isp_hop_that_rate_limits_ping_on_a_healthy_line_is_no_episode() {
    // The ISP hop drops pings for 4 s of every 20, and for 45 s from 100 s,
    // while the internet answers throughout.
    let mut r = rig("recorder-isp-hop-rate-limited").await;
    r.start();
    r.run_until(25).await;
    let path = r.recorder.status().path.expect("traced");
    assert_eq!(path.isp, Some(ip("100.64.12.1")));
    r.run_until(300).await;
    assert!(r.episodes().await.is_empty(), "{:#?}", r.episodes().await);
    assert_eq!(started_events(&r.drain()), 0, "no episode was even opened");
    // The hop's silence is still recorded, as evidence.
    let recent = r.recorder.recent();
    assert!(recent.iter().any(|s| s.isp == Probe::NoAnswer));
    assert!(recent
        .iter()
        .all(|s| matches!(s.internet, Probe::Answered { .. })));
    r.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_real_isp_outage_on_a_rate_limited_hop_is_still_isp() {
    // As above, plus a real ISP outage from 200 s to 230 s: the hop, the
    // route past it and the internet all go silent.
    let mut v: serde_json::Value =
        serde_json::from_str(&scenario_json("recorder-isp-hop-rate-limited")).unwrap();
    let outage: serde_json::Value = serde_json::from_str(&isp_down(&[(200, 230)])).unwrap();
    let timeline = v["timeline"].as_array_mut().unwrap();
    timeline.extend(outage["timeline"].as_array().unwrap().iter().cloned());
    let r = rig_json(&v.to_string()).await;
    r.start();
    r.run_until(300).await;
    let e = r.only_episode().await;
    assert_eq!(e.kind, EpisodeKind::Outage);
    assert_eq!(e.verdict.culprit, Culprit::Isp);
    assert_eq!(e.verdict.confidence, Confidence::High);
    let start = r.rel(e.started_at);
    assert!((200_000..=201_500).contains(&start), "started at {start}");
    r.stop().await;
}

/// The CGNAT scenario with every hop past the router silent.
fn silent_route() -> String {
    let mut v: serde_json::Value =
        serde_json::from_str(&scenario_json("recorder-cgnat-isp-down")).unwrap();
    for hop in v["route"].as_array_mut().unwrap() {
        hop["ping_ms"] = serde_json::Value::Null;
    }
    v.to_string()
}

#[tokio::test(start_paused = true)]
async fn silent_route_internet_down_is_internet_beyond() {
    let r = rig_json(&silent_route()).await;
    r.start();
    r.run_until(25).await;
    let path = r.recorder.status().path.expect("traced");
    assert_eq!(path.isp, None);
    r.run_until(90).await;

    let e = r.only_episode().await;
    assert_eq!(e.verdict.culprit, Culprit::InternetBeyond);
    assert_eq!(e.verdict.confidence, Confidence::Medium);
    r.stop().await;
}

#[tokio::test(start_paused = true)]
async fn an_isp_hop_that_never_answers_echo_is_not_probed() {
    // The hop answers the trace (TTL expired) but never a plain ping.
    let mut v: serde_json::Value =
        serde_json::from_str(&scenario_json("recorder-cgnat-isp-down")).unwrap();
    v["internet"]
        .as_array_mut()
        .unwrap()
        .retain(|h| h["ip"] != "100.64.12.1");
    let r = rig_json(&v.to_string()).await;
    r.start();
    r.run_until(25).await;
    let path = r.recorder.status().path.expect("traced");
    assert_eq!(path.isp, None);
    assert!(r
        .recorder
        .recent()
        .iter()
        .all(|s| s.isp == Probe::NotProbed));
    r.run_until(90).await;

    // Never "ISP" on a hop that was not seen answering.
    let e = r.only_episode().await;
    assert_eq!(e.verdict.culprit, Culprit::InternetBeyond);
    r.stop().await;
}

#[tokio::test(start_paused = true)]
async fn sleep_mid_episode_cuts_it_and_marks_it_not_sure() {
    let r = rig("recorder-sleep").await;
    r.start();
    // The router is down from 30 s to 44 s; the laptop sleeps for 10 minutes
    // at 45.5 s, before the episode has settled.
    r.run_until_ms(45_500).await;
    assert!(r.recorder.status().open_episode_started_at.is_some());
    let jump_at = r.clock.now_ms();
    r.clock.jump(600_000);
    r.run_until(120).await;

    let e = r.only_episode().await;
    assert_eq!(e.verdict.culprit, Culprit::NotSure);
    assert!(e.verdict.missing.contains(&Missing::Asleep));
    assert!(
        (jump_at - 2_000..=jump_at).contains(&e.ended_at),
        "ended {} ms before the jump",
        jump_at - e.ended_at
    );
    assert!(
        e.ended_at - e.started_at < 60_000,
        "no outage spans the sleep"
    );
    assert!(r.recorder.status().open_episode_started_at.is_none());
    r.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_sleep_that_starts_during_a_tick_still_cuts_the_episode() {
    // The lab's sleep-mid-episode run (phase 494 ms): the PC went to sleep
    // 6 ms into a tick, while that tick's probes were still out, so the tick
    // ended after the wake.
    let r = rig("recorder-sleep").await;
    r.start();
    // The router is down from 30 s; find the tick grid while it is.
    r.run_until(40).await;
    let last = r.rel(r.recorder.recent().last().expect("a second").at);
    // 300 ms into the next tick the silent router's probe is still waiting.
    r.run_until_ms((last + 1_300) as u64).await;
    r.clock.jump(600_000);
    r.run_until(120).await;

    let mut all = r.episodes().await;
    all.sort_by_key(|e| e.started_at);
    let e = all.first().expect("the episode cut by the sleep");
    assert_eq!(e.verdict.culprit, Culprit::NotSure, "{e:#?}");
    assert!(e.verdict.missing.contains(&Missing::Asleep));
    assert!(
        e.ended_at - e.started_at < 60_000,
        "no outage spans the sleep"
    );
    r.stop().await;
}

#[tokio::test(start_paused = true)]
async fn switching_networks_restarts_without_a_false_outage() {
    let mut r = rig("home").await;
    r.start();
    r.run_until(30).await;
    let before = r.recorder.status().path.expect("traced").traced_at;

    // A new network: a new address and router, and the old router is gone.
    r.sim.set_interface_ip(ip("192.168.1.77"));
    *r.net.gateway.lock().unwrap() = Some(ip("192.168.1.70"));
    *r.net.silent.lock().unwrap() = Some(ip("192.168.1.1"));
    let switched = r.clock.now_ms();
    r.run_until(100).await;

    assert!(r.episodes().await.is_empty());
    assert_eq!(started_events(&r.drain()), 0, "no episode was even opened");
    let status = r.recorder.status();
    assert_eq!(status.state, RecorderState::Recording);
    let path = status.path.expect("traced");
    assert!(path.traced_at > before && path.traced_at >= switched);
    let recent = r.recorder.recent();
    assert!(recent.len() > 30);
    assert!(recent
        .iter()
        .all(|s| matches!(s.router, Probe::Answered { .. })));
    assert!(r
        .net
        .contacted
        .lock()
        .unwrap()
        .contains(&ip("192.168.1.70")));
    r.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_router_that_ignores_ping_is_not_an_outage() {
    let mut r = rig("router-silent").await;
    r.start();
    r.run_until(140).await;
    assert!(r.episodes().await.is_empty());
    assert_eq!(started_events(&r.drain()), 0);
    let recent = r.recorder.recent();
    assert!(recent.len() > 100);
    assert!(recent
        .iter()
        .all(|s| matches!(s.router, Probe::Answered { .. })));
    r.stop().await;
}

/// On Windows an ARP request makes the pings sent alongside it fail, which
/// once read as a short ISP outage at every start.
#[tokio::test(start_paused = true)]
async fn the_router_arp_never_overlaps_a_ping_at_start() {
    let mut r = rig_json(&isp_down(&[])).await;
    r.net.arp_breaks_pings.store(true, Ordering::SeqCst);
    r.start();
    r.run_until(30).await;
    assert_eq!(r.net.overlaps.load(Ordering::SeqCst), 0);
    assert!(r.episodes().await.is_empty());
    assert_eq!(started_events(&r.drain()), 0);
    r.stop().await;
}

/// A router that never answers ping is checked by ARP every second, still
/// without breaking that second's other pings.
#[tokio::test(start_paused = true)]
async fn a_router_that_ignores_ping_is_checked_by_arp_without_breaking_pings() {
    let mut r = rig("router-silent").await;
    r.net.arp_breaks_pings.store(true, Ordering::SeqCst);
    r.start();
    r.run_until(140).await;
    assert!(r.net.arps_started.load(Ordering::SeqCst) > 100);
    assert_eq!(r.net.overlaps.load(Ordering::SeqCst), 0);
    assert!(r.episodes().await.is_empty());
    assert_eq!(started_events(&r.drain()), 0);
    let recent = r.recorder.recent();
    assert!(recent.len() > 100);
    assert!(recent
        .iter()
        .all(|s| matches!(s.router, Probe::Answered { .. })));
    r.stop().await;
}

/// A mobile carrier's network: a private carrier hop, then the ISP hop.
fn carrier() -> String {
    let mut v: serde_json::Value =
        serde_json::from_str(&scenario_json("recorder-cgnat-isp-down")).unwrap();
    v["timeline"] = serde_json::json!([]);
    v["route"] = serde_json::json!([
        {"ip": "192.168.193.209", "ping_ms": 30},
        {"ip": "100.64.12.1", "ping_ms": 35},
        {"ip": "203.0.113.9", "ping_ms": 40}
    ]);
    v["internet"].as_array_mut().unwrap().push(
        serde_json::json!({"ip": "192.168.193.209", "ping_ms": 30, "ttl": 254, "open_ports": []}),
    );
    v.to_string()
}

/// A carrier that caps pings: its hops answer the odd ping (so the trace
/// keeps them) but only one in five of the recorder's. On a working line they
/// are dropped from the route and no longer pinged.
#[tokio::test(start_paused = true)]
async fn hops_that_mostly_ignore_ping_on_a_working_line_are_dropped() {
    let mut r = rig_json(&carrier()).await;
    for hop in ["192.168.193.209", "100.64.12.1"] {
        r.net.throttled.lock().unwrap().insert(ip(hop), (5, 0));
    }
    r.start();
    r.run_until(25).await;
    let path = r.recorder.status().path.expect("traced");
    assert_eq!(path.upstream, vec![ip("192.168.193.209")]);
    assert_eq!(path.isp, Some(ip("100.64.12.1")));

    r.run_until(150).await;
    let path = r.recorder.status().path.expect("traced");
    assert!(path.upstream.is_empty(), "{path:?}");
    assert_eq!(path.isp, None);
    let pinged = |r: &Rig| {
        let p = r.net.pings.lock().unwrap();
        (
            p.get(&ip("192.168.193.209")).copied(),
            p.get(&ip("100.64.12.1")).copied(),
        )
    };
    let before = pinged(&r);
    r.run_until(250).await;
    assert_eq!(pinged(&r), before, "dropped hops are still pinged");
    assert!(r.episodes().await.is_empty(), "{:#?}", r.episodes().await);
    assert_eq!(started_events(&r.drain()), 0);
    r.stop().await;
}

/// Internet pings lost for two seconds in a row while TCP still connects
/// (pings capped or dropped on the way) are no outage.
#[tokio::test(start_paused = true)]
async fn lost_internet_pings_while_tcp_works_are_no_outage() {
    let mut r = rig("home").await;
    r.start();
    for at in [40, 70, 100] {
        r.run_until(at).await;
        r.net.drop_internet_pings.store(true, Ordering::SeqCst);
        r.run_until(at + 2).await;
        r.net.drop_internet_pings.store(false, Ordering::SeqCst);
    }
    r.run_until(160).await;
    assert!(r.episodes().await.is_empty(), "{:#?}", r.episodes().await);
    assert_eq!(started_events(&r.drain()), 0);
    r.stop().await;
}

/// One of the two internet targets is unreachable on this line (no ping, no
/// TCP) while the other works: the internet is fine, so no episode. The dead
/// target is soon checked only now and then.
#[tokio::test(start_paused = true)]
async fn a_dead_internet_target_while_the_other_answers_is_no_episode() {
    let mut r = rig("home").await;
    r.net.dead.lock().unwrap().insert(ip("1.1.1.1"));
    r.start();
    r.run_until(60).await;
    let early = r
        .net
        .pings
        .lock()
        .unwrap()
        .get(&ip("1.1.1.1"))
        .copied()
        .unwrap_or(0);
    r.run_until(600).await;
    assert!(r.episodes().await.is_empty(), "{:#?}", r.episodes().await);
    assert_eq!(started_events(&r.drain()), 0);
    let dead = r
        .net
        .pings
        .lock()
        .unwrap()
        .get(&ip("1.1.1.1"))
        .copied()
        .unwrap_or(0);
    let live = r
        .net
        .pings
        .lock()
        .unwrap()
        .get(&ip("8.8.8.8"))
        .copied()
        .unwrap_or(0);
    assert!(
        dead - early <= 10,
        "1.1.1.1 pinged {} times after the first minute",
        dead - early
    );
    assert!(live >= 500, "8.8.8.8 pinged only {live} times");
    r.stop().await;
}

/// Both targets going dead is still an internet outage, found as fast as
/// before, though one of them was set aside first.
#[tokio::test(start_paused = true)]
async fn both_internet_targets_dead_is_still_an_outage() {
    let mut r = rig("home").await;
    r.net.dead.lock().unwrap().insert(ip("1.1.1.1"));
    r.start();
    r.run_until(100).await;
    r.net.dead.lock().unwrap().insert(ip("8.8.8.8"));
    r.run_until(130).await;
    r.net.dead.lock().unwrap().clear();
    r.run_until(200).await;
    let eps = r.episodes().await;
    assert_eq!(eps.len(), 1, "{eps:#?}");
    assert_eq!(eps[0].kind, EpisodeKind::Outage);
    let start = r.rel(eps[0].started_at);
    assert!((100_000..=103_000).contains(&start), "started at {start}");
    r.stop().await;
}

/// Single internet pings lost now and then (two within ten seconds) while TCP
/// connects are no episode: public hosts drop the odd ping.
#[tokio::test(start_paused = true)]
async fn scattered_lost_internet_pings_while_tcp_works_are_no_episode() {
    let mut r = rig("home").await;
    r.start();
    for at in [40, 44, 47, 52, 55, 60, 63, 68, 71, 76] {
        r.run_until(at).await;
        r.net.drop_internet_pings.store(true, Ordering::SeqCst);
        r.run_until_ms(at * 1000 + 1000).await;
        r.net.drop_internet_pings.store(false, Ordering::SeqCst);
    }
    r.run_until(120).await;
    let dropped = r.net.pings_dropped.load(Ordering::SeqCst);
    assert!(dropped >= 8, "only {dropped} pings were dropped");
    assert!(r.episodes().await.is_empty(), "{:#?}", r.episodes().await);
    assert_eq!(started_events(&r.drain()), 0);
    r.stop().await;
}

#[tokio::test(start_paused = true)]
async fn healthy_line_records_aggregates_and_no_episodes() {
    let r = rig("home").await;
    r.start();
    r.run_until(80).await;
    assert!(r.episodes().await.is_empty());

    let rows = r.store.aggregates(None, i64::MIN, i64::MAX).await.unwrap();
    for layer in [Layer::Router, Layer::Internet, Layer::Dns] {
        assert!(rows.iter().any(|a| a.layer == layer), "no {layer:?} rows");
    }
    let router: Vec<_> = rows.iter().filter(|a| a.layer == Layer::Router).collect();
    assert!(router.len() >= 4, "{} router buckets", router.len());
    for a in &router {
        assert_eq!(a.lost, 0);
        assert!(a.sent >= 9 && a.sent <= 11, "sent {}", a.sent);
        assert!(a.min_ms.is_some() && a.avg_ms.is_some() && a.max_ms.is_some());
    }
    // Only the router and the two internet targets were contacted, and the
    // radio was never scanned.
    let allowed: HashSet<Ipv4Addr> = ["192.168.1.1", "1.1.1.1", "8.8.8.8"]
        .into_iter()
        .map(ip)
        .collect();
    let contacted = r.net.contacted.lock().unwrap().clone();
    assert!(contacted.is_subset(&allowed), "contacted {contacted:?}");
    assert_eq!(r.net.wifi_scans.load(Ordering::SeqCst), 0);
    let status = r.recorder.status();
    assert_eq!(status.state, RecorderState::Recording);
    assert!(status.last.is_some());
    assert!(r.recorder.recent().len() <= 600);
    r.stop().await;
}

#[tokio::test(start_paused = true)]
async fn events_are_published_for_start_and_end() {
    let mut r = rig("recorder-router-reboot").await;
    r.drain();
    r.start();
    r.run_until(100).await;
    let events = r.drain();
    let started: Vec<i64> = events
        .iter()
        .filter_map(|e| match e {
            EventKind::RecorderEpisodeStarted { at } => Some(*at),
            _ => None,
        })
        .collect();
    let ended: Vec<&Episode> = events
        .iter()
        .filter_map(|e| match e {
            EventKind::RecorderEpisodeEnded { episode } => Some(episode),
            _ => None,
        })
        .collect();
    assert_eq!(started.len(), 1);
    assert_eq!(ended.len(), 1);
    let start_pos = events
        .iter()
        .position(|e| matches!(e, EventKind::RecorderEpisodeStarted { .. }));
    let end_pos = events
        .iter()
        .position(|e| matches!(e, EventKind::RecorderEpisodeEnded { .. }));
    assert!(start_pos < end_pos);
    assert_eq!(ended[0].started_at, started[0]);
    assert!(
        ended[0].id.is_some(),
        "the stored episode's id is published"
    );
    assert_eq!(ended[0], &r.only_episode().await);
    r.stop().await;
}

#[tokio::test(start_paused = true)]
async fn stop_returns_within_grace() {
    let r = rig("home").await;
    r.net.hang_ping.store(true, Ordering::SeqCst);
    r.start();
    r.run_until(30).await;
    // Probes are cut at their timeout, so seconds keep coming.
    assert!(r.recorder.recent().len() > 5);
    let asked = Instant::now();
    r.recorder.stop().await;
    assert!(
        asked.elapsed() <= RecorderConfig::default().stop_grace + Duration::from_millis(100),
        "stop took {:?}",
        asked.elapsed()
    );
    assert_eq!(r.recorder.status().state, RecorderState::Stopped);
    let n = r.recorder.recent().len();
    r.run_until(40).await;
    assert_eq!(r.recorder.recent().len(), n, "nothing recorded after stop");
    r.monitor.stop(EndReason::Quit).await;
}

#[tokio::test(start_paused = true)]
async fn another_adapters_interface_event_is_not_an_outage() {
    // Windows reports up/down for every adapter (a VPN, a virtual switch)
    // without saying which; the active interface stays as it was.
    let mut v: serde_json::Value = serde_json::from_str(&scenario_json("home")).unwrap();
    v["link_events"] = serde_json::json!([
        {"at_s": 30, "event": {"type": "interface_down"}},
        {"at_s": 31, "event": {"type": "address_changed"}},
        {"at_s": 32, "event": {"type": "interface_up"}}
    ]);
    let mut r = rig_json(&v.to_string()).await;
    r.start();
    r.run_until(80).await;
    assert!(r.episodes().await.is_empty());
    assert_eq!(started_events(&r.drain()), 0);
    assert!(r.recorder.recent().iter().all(|s| s.events.is_empty()));
    r.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_short_loss_of_the_interface_is_an_episode_and_a_long_one_is_stored_then_idles() {
    let mut r = rig("home").await;
    r.start();
    r.run_until(30).await;
    r.net.connected.store(false, Ordering::SeqCst);
    r.run_until(50).await;
    r.net.connected.store(true, Ordering::SeqCst);
    r.run_until(90).await;
    let e = r.only_episode().await;
    let (start, end) = (r.rel(e.started_at), r.rel(e.ended_at));
    assert!((30_000..=36_500).contains(&start), "started at {start}");
    assert!((50_000..=56_500).contains(&end), "ended at {end}");
    assert_eq!(e.kind, EpisodeKind::Outage);
    assert_eq!(e.verdict.culprit, Culprit::WifiConnection);
    assert_eq!(
        e.verdict.sub_cause, None,
        "no reason code, so no side named"
    );

    // Gone for longer than the hold (10 min): the episode is judged and
    // stored as it stands, then the recorder idles.
    r.drain();
    r.net.connected.store(false, Ordering::SeqCst);
    r.run_until(90 + 660).await;
    let events = r.drain();
    assert_eq!(started_events(&events), 1);
    assert!(discarded(&events).is_empty(), "nothing is discarded");
    let ended: Vec<&Episode> = events
        .iter()
        .filter_map(|e| match e {
            EventKind::RecorderEpisodeEnded { episode } => Some(episode),
            _ => None,
        })
        .collect();
    assert_eq!(ended.len(), 1);
    let mut all = r.episodes().await;
    all.sort_by_key(|e| e.started_at);
    assert_eq!(all.len(), 2, "{all:#?}");
    let long = &all[1];
    assert_eq!(ended[0], long);
    assert!(matches!(
        long.verdict.culprit,
        Culprit::WifiConnection | Culprit::NotSure
    ));
    let (start, end) = (r.rel(long.started_at), r.rel(long.ended_at));
    assert!((90_000..=96_500).contains(&start), "started at {start}");
    assert!(end - start >= 600_000, "lasted {} ms", end - start);
    assert!(long
        .verdict
        .evidence
        .iter()
        .all(|x| !x.text.contains("answered again")));
    let status = r.recorder.status();
    assert_eq!(status.state, RecorderState::NotConnected);
    assert!(status.open_episode_started_at.is_none());
    assert!(r.recorder.recent().is_empty());
    r.net.connected.store(true, Ordering::SeqCst);
    r.run_until(90 + 760).await;
    assert_eq!(r.episodes().await.len(), 2);
    assert_eq!(r.recorder.status().state, RecorderState::Recording);
    r.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_three_minute_loss_of_the_network_is_one_stored_episode() {
    // A router reboot that takes the Wi-Fi away for three minutes.
    let mut r = rig("home").await;
    r.start();
    r.run_until(30).await;
    r.net.connected.store(false, Ordering::SeqCst);
    r.run_until(210).await;
    r.net.connected.store(true, Ordering::SeqCst);
    r.run_until(260).await;
    let e = r.only_episode().await;
    assert_eq!(e.kind, EpisodeKind::Outage);
    assert!(matches!(
        e.verdict.culprit,
        Culprit::WifiConnection | Culprit::NotSure
    ));
    let (start, end) = (r.rel(e.started_at), r.rel(e.ended_at));
    assert!((30_000..=36_500).contains(&start), "started at {start}");
    assert!((210_000..=216_500).contains(&end), "ended at {end}");
    assert!(discarded(&r.drain()).is_empty());
    r.stop().await;
}

/// The CGNAT scenario with the ISP down in each of `windows` (seconds).
fn isp_down(windows: &[(u64, u64)]) -> String {
    let mut v: serde_json::Value =
        serde_json::from_str(&scenario_json("recorder-cgnat-isp-down")).unwrap();
    let template = v["timeline"].as_array().unwrap().clone();
    let mut timeline = vec![];
    for (from, until) in windows {
        for entry in &template {
            let mut e = entry.clone();
            e["from_s"] = serde_json::json!(from);
            e["until_s"] = serde_json::json!(until);
            timeline.push(e);
        }
    }
    v["timeline"] = serde_json::Value::Array(timeline);
    v.to_string()
}

#[tokio::test(start_paused = true)]
async fn a_long_silent_isp_hop_is_retraced_but_kept_and_stays_isp() {
    let r = rig_json(&isp_down(&[(30, 170)])).await;
    r.start();
    r.run_until(25).await;
    assert_eq!(r.net.traces.load(Ordering::SeqCst), 1);
    r.run_until(150).await;
    // Silent for 60 s: traced again. The retrace ran during the outage, so
    // the confirmed ISP hop is kept.
    assert!(r.net.traces.load(Ordering::SeqCst) >= 2);
    assert_eq!(
        r.recorder.status().path.unwrap().isp,
        Some(ip("100.64.12.1"))
    );
    r.run_until(240).await;
    // At most one retrace a minute, never one a tick.
    assert!(r.net.traces.load(Ordering::SeqCst) <= 3);
    let e = r.only_episode().await;
    assert_eq!(e.verdict.culprit, Culprit::Isp);
    r.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_second_isp_outage_soon_after_a_long_one_is_still_isp() {
    let r = rig_json(&isp_down(&[(30, 150), (300, 330)])).await;
    r.start();
    r.run_until(400).await;
    let mut all = r.episodes().await;
    all.sort_by_key(|e| e.started_at);
    assert_eq!(all.len(), 2, "episodes: {all:#?}");
    for e in &all {
        assert_eq!(e.verdict.culprit, Culprit::Isp, "{e:#?}");
    }
    assert!((300_000..=301_500).contains(&r.rel(all[1].started_at)));
    r.stop().await;
}

/// The home scenario with `link_events` added.
fn home_with_events(events: serde_json::Value) -> serde_json::Value {
    let mut v: serde_json::Value = serde_json::from_str(&scenario_json("home")).unwrap();
    v["link_events"] = events;
    v
}

fn count(events: &[EventKind], pick: fn(&EventKind) -> bool) -> usize {
    events.iter().filter(|e| pick(e)).count()
}

#[tokio::test(start_paused = true)]
async fn switching_networks_with_link_events_records_no_outage() {
    // The old Wi-Fi and its adapter go down as the new network comes up.
    let v = home_with_events(serde_json::json!([
        {"at_s": 30, "event": {"type": "wifi_disconnected", "reason": "unknown"}},
        {"at_s": 30, "event": {"type": "interface_down"}}
    ]));
    let mut r = rig_json(&v.to_string()).await;
    r.start();
    r.run_until(30).await;
    r.sim.set_interface_ip(ip("192.168.1.77"));
    *r.net.gateway.lock().unwrap() = Some(ip("192.168.1.70"));
    *r.net.silent.lock().unwrap() = Some(ip("192.168.1.1"));
    r.run_until(100).await;

    assert!(r.episodes().await.is_empty(), "{:#?}", r.episodes().await);
    let events = r.drain();
    let started = count(&events, |e| {
        matches!(e, EventKind::RecorderEpisodeStarted { .. })
    });
    let ended = count(&events, |e| {
        matches!(e, EventKind::RecorderEpisodeEnded { .. })
    });
    assert_eq!(started, 0, "no episode was opened");
    assert_eq!(ended, 0);
    r.stop().await;
}

#[tokio::test(start_paused = true)]
async fn wifi_events_on_an_ethernet_line_are_not_an_outage() {
    // On a cable, the laptop's radio drops a Wi-Fi network it was not using.
    let mut v = home_with_events(serde_json::json!([
        {"at_s": 30, "event": {"type": "wifi_disconnected", "reason": "access_point_went_away"}},
        {"at_s": 34, "event": {"type": "wifi_roamed"}}
    ]));
    v["interface"]["kind"] = serde_json::json!("ethernet");
    let mut r = rig_json(&v.to_string()).await;
    r.start();
    r.run_until(80).await;
    assert!(r.episodes().await.is_empty(), "{:#?}", r.episodes().await);
    assert_eq!(started_events(&r.drain()), 0);
    assert!(r.recorder.recent().iter().all(|s| s.events.is_empty()));
    r.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_failing_interface_read_is_not_a_lost_link() {
    let mut r = rig("home").await;
    r.start();
    r.run_until(30).await;
    r.net.iface_error.store(true, Ordering::SeqCst);
    r.run_until(60).await;
    assert_eq!(r.recorder.status().state, RecorderState::Recording);
    r.net.iface_error.store(false, Ordering::SeqCst);
    r.run_until(100).await;
    assert!(r.episodes().await.is_empty(), "{:#?}", r.episodes().await);
    assert_eq!(started_events(&r.drain()), 0);
    assert!(r.recorder.recent().iter().all(|s| s.link.connected));
    r.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_target_that_blocks_ping_falls_back_to_tcp_on_its_own_turns() {
    // 8.8.8.8 drops ICMP but accepts TCP 443; 1.1.1.1 answers ping.
    let mut v: serde_json::Value = serde_json::from_str(&scenario_json("home")).unwrap();
    for host in v["internet"].as_array_mut().unwrap() {
        if host["ip"] == "8.8.8.8" {
            host["ping_ms"] = serde_json::Value::Null;
        }
    }
    let mut r = rig_json(&v.to_string()).await;
    r.start();
    r.run_until(120).await;
    assert!(r.episodes().await.is_empty(), "{:#?}", r.episodes().await);
    assert_eq!(started_events(&r.drain()), 0);
    let missed = r
        .recorder
        .recent()
        .iter()
        .filter(|s| s.internet == Probe::NoAnswer)
        .count();
    assert!(missed <= 1, "{missed} internet misses");
    r.stop().await;
}

/// The `started_at` of every discarded-episode event.
fn discarded(events: &[EventKind]) -> Vec<i64> {
    events
        .iter()
        .filter_map(|e| match e {
            EventKind::RecorderEpisodeDiscarded { started_at } => Some(*started_at),
            _ => None,
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn a_network_switch_discards_the_open_episode_with_an_event() {
    // The router was down from 30 s to 44 s; the episode is still settling
    // when the laptop moves to another network.
    let mut r = rig("recorder-sleep").await;
    r.start();
    r.run_until(47).await;
    let open = r.recorder.status().open_episode_started_at.expect("open");
    r.sim.set_interface_ip(ip("192.168.1.77"));
    *r.net.gateway.lock().unwrap() = Some(ip("192.168.1.23"));
    r.run_until(120).await;
    assert!(r.episodes().await.is_empty());
    let events = r.drain();
    assert_eq!(discarded(&events), vec![open]);
    assert!(r.recorder.status().open_episode_started_at.is_none());
    r.stop().await;
}

#[tokio::test(start_paused = true)]
async fn stopping_discards_the_open_episode_with_an_event() {
    let mut r = rig("recorder-sleep").await;
    r.start();
    r.run_until(36).await;
    let open = r.recorder.status().open_episode_started_at.expect("open");
    r.drain();
    r.recorder.stop().await;
    assert_eq!(discarded(&r.drain()), vec![open]);
    assert!(r.episodes().await.is_empty());
    r.monitor.stop(EndReason::Quit).await;
}

#[tokio::test(start_paused = true)]
async fn forget_clears_the_ring_route_and_last_second() {
    let r = rig("router-silent").await;
    r.start();
    r.run_until(30).await;
    r.stop().await;
    assert!(!r.recorder.recent().is_empty());
    assert!(r.recorder.status().last.is_some());

    r.recorder.forget();
    assert!(r.recorder.recent().is_empty());
    let status = r.recorder.status();
    assert!(status.last.is_none());
    assert!(status.path.is_none());
    assert!(status.open_episode_started_at.is_none());
}

/// The gaps between the DNS lookups asked at or after `from_s` scenario
/// seconds, in whole seconds.
fn dns_gaps(r: &Rig, from_s: u64) -> Vec<u64> {
    let from = r.t0 + Duration::from_secs(from_s);
    let at: Vec<Instant> = r
        .lookups
        .dns_at
        .lock()
        .unwrap()
        .iter()
        .copied()
        .filter(|t| *t >= from)
        .collect();
    at.windows(2)
        .map(|w| (w[1] - w[0]).as_millis().div_ceil(1000) as u64)
        .collect()
}

#[tokio::test(start_paused = true)]
async fn one_slow_dns_answer_is_no_episode_and_is_checked_again_at_once() {
    let mut r = rig("home").await;
    r.start();
    r.run_until(30).await;
    r.lookups.dns_misses.store(1, Ordering::SeqCst);
    r.run_until(90).await;
    assert!(r.episodes().await.is_empty(), "{:#?}", r.episodes().await);
    assert_eq!(started_events(&r.drain()), 0);
    // The first lookup from 30 s missed; the next follows on the next tick,
    // then the normal 2 s cadence resumes.
    let gaps = dns_gaps(&r, 30);
    assert!(gaps.len() >= 4, "{gaps:?}");
    assert_eq!(gaps[0], 1, "{gaps:?}");
    assert!(gaps[1..].iter().all(|g| *g == 2), "{gaps:?}");
    r.stop().await;
}

#[tokio::test(start_paused = true)]
async fn two_missed_dns_lookups_in_a_row_are_a_dns_episode() {
    let r = rig("home").await;
    r.start();
    r.run_until(30).await;
    r.lookups.dns_down.store(true, Ordering::SeqCst);
    r.run_until(45).await;
    // While it fails, DNS is checked every tick.
    assert!(
        dns_gaps(&r, 36).iter().all(|g| *g == 1),
        "{:?}",
        dns_gaps(&r, 36)
    );
    r.lookups.dns_down.store(false, Ordering::SeqCst);
    r.run_until(120).await;
    let e = r.only_episode().await;
    assert_eq!(e.kind, EpisodeKind::Outage);
    assert_eq!(e.verdict.culprit, Culprit::Dns);
    let (start, end) = (r.rel(e.started_at), r.rel(e.ended_at));
    assert!((30_000..=33_000).contains(&start), "started at {start}");
    assert!((45_000..=48_000).contains(&end), "ended at {end}");
    // Back to the normal cadence once it answers.
    let gaps = dns_gaps(&r, 60);
    assert!(!gaps.is_empty() && gaps.iter().all(|g| *g == 2), "{gaps:?}");
    r.stop().await;
}

#[tokio::test(start_paused = true)]
async fn waking_from_sleep_while_the_wifi_reconnects_is_no_episode() {
    // The laptop sleeps for 10 minutes at 30 s and wakes with its Wi-Fi
    // still reassociating: Windows reports a disconnect and no network for
    // about 10 s, then reconnects.
    let v = home_with_events(serde_json::json!([
        {"at_s": 31, "event": {"type": "wifi_disconnected", "reason": "unknown"}},
        {"at_s": 40, "event": {"type": "wifi_connected", "bssid": "50:C7:BF:3A:11:05"}}
    ]));
    let mut r = rig_json(&v.to_string()).await;
    r.start();
    r.run_until(30).await;
    r.net.connected.store(false, Ordering::SeqCst);
    r.clock.jump(600_000);
    r.run_until(40).await;
    r.net.connected.store(true, Ordering::SeqCst);
    r.run_until(100).await;
    assert!(r.episodes().await.is_empty(), "{:#?}", r.episodes().await);
    assert_eq!(started_events(&r.drain()), 0);
    let recent = r.recorder.recent();
    assert!(recent.len() > 40);
    // The reconnecting seconds were not recorded as a dropped link, nor as
    // empty seconds.
    assert!(recent.iter().all(|s| s.link.connected));
    assert!(recent.iter().all(|s| s.router != Probe::NotProbed));
    assert_eq!(r.recorder.status().state, RecorderState::Recording);
    r.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_link_still_down_after_the_wake_grace_is_an_episode() {
    let r = rig("home").await;
    r.start();
    r.run_until(30).await;
    r.net.connected.store(false, Ordering::SeqCst);
    r.clock.jump(600_000);
    let woke = r.clock.now_ms();
    r.run_until(90).await;
    r.net.connected.store(true, Ordering::SeqCst);
    r.run_until(150).await;
    let e = r.only_episode().await;
    assert_eq!(e.kind, EpisodeKind::Outage);
    assert_eq!(e.verdict.culprit, Culprit::WifiConnection);
    // It starts when the 20 s grace runs out and ends at the reconnect.
    let start = e.started_at - woke;
    assert!(
        (19_000..=23_000).contains(&start),
        "started {start} ms after waking"
    );
    let end = r.rel(e.ended_at) - 600_000;
    assert!((90_000..=96_500).contains(&end), "ended at {end}");
    r.stop().await;
}
