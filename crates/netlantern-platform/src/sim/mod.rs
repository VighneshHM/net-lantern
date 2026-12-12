//! A simulated network driven by a JSON scenario file, used by tests and
//! `netlantern --demo` in place of the real Windows implementation.

mod scenario;

use std::collections::{BTreeMap, HashMap};
use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

use async_trait::async_trait;

use crate::{
    lan_url_allowed, ArpEntry, FirewallProfileStatus, FirewallStatus, HopReply, HttpResponse,
    Interface, InterfaceKind, LinkEvent, MacAddr, MdnsHost, MdnsService, NearbyNetwork,
    NeighborState, NetIo, NetbiosInfo, NetworkCategory, PingReply, Platform, PlatformError,
    SsdpReply, TcpProbe, WifiConnection, LOCATION_PERMISSION,
};
use scenario::{
    Scenario, ScenarioDevice, ScenarioFirewall, ScenarioHop, ScenarioHost, ScenarioHttp,
    ScenarioLinkEvent, ScenarioWifi, TimelineEntry, WifiPermission,
};
use tokio::sync::broadcast;
use tokio::time::Instant;

pub use scenario::ScenarioError;

/// How long a reverse lookup for an unknown address takes to give up.
const DNS_WAIT: Duration = Duration::from_secs(1);

/// How long a Wi-Fi radio scan takes.
const WIFI_SCAN_WAIT: Duration = Duration::from_secs(1);

/// How many link events a slow subscriber may fall behind by.
const LINK_EVENT_CAPACITY: usize = 64;

/// An in-memory network implementing both [`Platform`] and [`NetIo`].
///
/// Delays use `tokio::time::sleep`, so tests running with a paused clock
/// (`start_paused = true`) get instant, deterministic "network latency".
#[derive(Debug)]
pub struct SimNetwork {
    name: String,
    interface: Option<Interface>,
    /// Ordered by address so the ARP table is deterministic.
    devices: BTreeMap<Ipv4Addr, ScenarioDevice>,
    dns: HashMap<String, Vec<Ipv4Addr>>,
    http: HashMap<String, ScenarioHttp>,
    wifi: Option<ScenarioWifi>,
    /// Outside hosts, ordered by address; never in ARP or discovery.
    internet: BTreeMap<Ipv4Addr, ScenarioHost>,
    /// The routers after the gateway, in order.
    route: Vec<ScenarioHop>,
    dns_down: Vec<Ipv4Addr>,
    timeline: Vec<TimelineEntry>,
    /// Construction time; scenario seconds are measured from here.
    started: Instant,
    /// Scenario seconds per real second.
    time_scale: u32,
    /// Behind a lock so a test can change it mid-run ([`SimNetwork::set_category`]).
    category: Mutex<NetworkCategory>,
    /// Replaces the interface's address in [`Platform::active_interface`]
    /// once a test has moved it ([`SimNetwork::set_interface_ip`]).
    moved_ip: Mutex<Option<Ipv4Addr>>,
    firewall: ScenarioFirewall,
    /// Scheduled link events, sent by a task started on the first
    /// [`Platform::link_events`] call.
    link_events: Vec<ScenarioLinkEvent>,
    link_tx: broadcast::Sender<LinkEvent>,
    link_task: OnceLock<()>,
}

/// A LAN device as it looks at one moment, after the timeline is applied.
struct EffectiveDevice<'a> {
    device: &'a ScenarioDevice,
    ping_ms: Option<u64>,
    arp: bool,
}

impl SimNetwork {
    /// Build a simulated network from scenario JSON text.
    pub fn from_json(json: &str) -> Result<SimNetwork, ScenarioError> {
        let scenario: Scenario = serde_json::from_str(json)?;
        for (n, entry) in scenario.timeline.iter().enumerate() {
            if !entry.has_one_target() {
                return Err(ScenarioError::Invalid(format!(
                    "timeline entry {n} must set exactly one of ip, hop, host, wifi, interface, dns or portal"
                )));
            }
            if entry.hop.is_some_and(|h| h >= scenario.route.len()) {
                return Err(ScenarioError::Invalid(format!(
                    "timeline entry {n} names a hop outside the route"
                )));
            }
        }
        Ok(SimNetwork {
            name: scenario.name,
            interface: scenario.interface.map(|i| Interface {
                ip: i.ip,
                prefix: i.prefix,
                gateway: i.gateway,
                dns_servers: i.dns,
                kind: i.kind,
                mac: i.mac,
            }),
            devices: scenario.devices.into_iter().map(|d| (d.ip, d)).collect(),
            dns: scenario.dns,
            http: scenario.http,
            wifi: scenario.wifi,
            internet: scenario.internet.into_iter().map(|h| (h.ip, h)).collect(),
            route: scenario.route,
            dns_down: scenario.dns_down,
            timeline: scenario.timeline,
            started: Instant::now(),
            time_scale: 1,
            category: Mutex::new(scenario.category),
            moved_ip: Mutex::new(None),
            firewall: scenario.firewall,
            link_events: scenario.link_events,
            link_tx: broadcast::channel(LINK_EVENT_CAPACITY).0,
            link_task: OnceLock::new(),
        })
    }

    /// Run the timeline `factor` times faster than real time (default 1).
    pub fn with_time_scale(mut self, factor: u32) -> SimNetwork {
        self.time_scale = factor;
        self
    }

    /// Test-only: the network's category changes, as when Windows moves the
    /// network to another profile. Not part of the scenario format.
    #[doc(hidden)]
    pub fn set_category(&self, category: NetworkCategory) {
        *self.category.lock().unwrap_or_else(PoisonError::into_inner) = category;
    }

    /// Test-only: the laptop gets a new address on the same network (a new
    /// DHCP lease). Only [`Platform::active_interface`] reports it.
    #[doc(hidden)]
    pub fn set_interface_ip(&self, ip: Ipv4Addr) {
        *self.moved_ip.lock().unwrap_or_else(PoisonError::into_inner) = Some(ip);
    }

    /// Whole scenario seconds since construction.
    fn elapsed_s(&self) -> u64 {
        let ms = self.started.elapsed().as_millis() * u128::from(self.time_scale);
        (ms / 1000) as u64
    }

    /// The device at `ip` as it is at scenario second `t`, or `None` when absent.
    fn effective(&self, ip: Ipv4Addr, t: u64) -> Option<EffectiveDevice<'_>> {
        let device = self.devices.get(&ip)?;
        let mut e = EffectiveDevice {
            device,
            ping_ms: device.ping_ms,
            arp: device.arp,
        };
        let mut present = device.present;
        for entry in self
            .timeline
            .iter()
            .filter(|x| x.ip == Some(ip) && x.active_at(t))
        {
            if let Some(p) = entry.set.present {
                present = p;
            }
            if let Some(p) = entry.set.ping_ms {
                e.ping_ms = p;
            }
            if let Some(a) = entry.set.arp {
                e.arp = a;
            }
        }
        present.then_some(e)
    }

    /// The outside host at `ip` as it is at scenario second `t`, with its ping
    /// time after the timeline is applied; `None` when unknown or switched off.
    fn effective_host(&self, ip: Ipv4Addr, t: u64) -> Option<(&ScenarioHost, Option<u64>)> {
        let host = self.internet.get(&ip)?;
        let mut ping_ms = host.ping_ms;
        let mut present = true;
        for entry in self
            .timeline
            .iter()
            .filter(|x| x.host == Some(ip) && x.active_at(t))
        {
            if let Some(p) = entry.set.present {
                present = p;
            }
            if let Some(p) = entry.set.ping_ms {
                ping_ms = p;
            }
        }
        present.then_some((host, ping_ms))
    }

    /// Round-trip time of route hop `index` at scenario second `t`; `None`
    /// when the router is silent.
    fn hop_ping_ms(&self, index: usize, t: u64) -> Option<u64> {
        let mut ping_ms = self.route.get(index)?.ping_ms;
        for entry in self
            .timeline
            .iter()
            .filter(|x| x.hop == Some(index) && x.active_at(t))
        {
            if let Some(p) = entry.set.ping_ms {
                ping_ms = p;
            }
        }
        ping_ms
    }

    /// Every present LAN device at the current scenario time, by address.
    fn present_devices(&self) -> Vec<EffectiveDevice<'_>> {
        let t = self.elapsed_s();
        self.devices
            .keys()
            .filter_map(|ip| self.effective(*ip, t))
            .collect()
    }

    /// True when the gateway is gone, so nothing outside the LAN answers.
    fn gateway_absent(&self) -> bool {
        let Some(iface) = &self.interface else {
            return false;
        };
        match self.effective(iface.gateway, self.elapsed_s()) {
            None => self.devices.contains_key(&iface.gateway),
            Some(g) => !g.arp && g.ping_ms.is_none(),
        }
    }

    /// Read and parse a scenario file.
    pub fn load(path: impl AsRef<Path>) -> Result<SimNetwork, ScenarioError> {
        Self::from_json(&std::fs::read_to_string(path)?)
    }

    /// The scenario's name (`"home"`, `"offline"`, ...).
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Every `Platform` call fails when the scenario has no interface.
    fn connected(&self) -> Result<&Interface, PlatformError> {
        if self.active(|e| e.interface.as_ref()).is_some_and(|i| !i.up) {
            return Err(PlatformError::NotConnected);
        }
        self.interface.as_ref().ok_or(PlatformError::NotConnected)
    }

    /// The value the last timeline entry active now supplies for `pick`.
    fn active<T>(&self, pick: fn(&TimelineEntry) -> Option<&T>) -> Option<&T> {
        let t = self.elapsed_s();
        self.timeline
            .iter()
            .filter(|e| e.active_at(t))
            .filter_map(pick)
            .next_back()
    }

    /// The Wi-Fi block, or the error every Wi-Fi call returns without usable data.
    fn wifi_data(&self) -> Result<&ScenarioWifi, PlatformError> {
        let wifi = self
            .wifi
            .as_ref()
            .ok_or_else(|| PlatformError::Unavailable {
                reason: "no Wi-Fi data in this scenario".into(),
            })?;
        match wifi.permission {
            WifiPermission::Granted => Ok(wifi),
            WifiPermission::Denied => Err(PlatformError::PermissionNeeded {
                what: LOCATION_PERMISSION.into(),
            }),
        }
    }

    /// Ping answer (round-trip time and TTL) for a LAN device or outside host.
    fn ping_answer(&self, ip: Ipv4Addr) -> Option<(Duration, u8)> {
        let (ping_ms, ttl) = if self.devices.contains_key(&ip) {
            let d = self.effective(ip, self.elapsed_s())?;
            (d.ping_ms, d.device.ttl)
        } else {
            if self.gateway_absent() {
                return None;
            }
            let (h, ping_ms) = self.effective_host(ip, self.elapsed_s())?;
            (ping_ms, h.ttl)
        };
        Some((Duration::from_millis(ping_ms?), ttl))
    }
}

#[async_trait]
impl Platform for SimNetwork {
    async fn active_interface(&self) -> Result<Interface, PlatformError> {
        let mut interface = self.connected()?.clone();
        if let Some(ip) = *self.moved_ip.lock().unwrap_or_else(PoisonError::into_inner) {
            interface.ip = ip;
        }
        Ok(interface)
    }

    async fn ping(
        &self,
        ip: Ipv4Addr,
        timeout: Duration,
    ) -> Result<Option<PingReply>, PlatformError> {
        self.connected()?;
        let answer = self
            .ping_answer(ip)
            .and_then(|(rtt, ttl)| (rtt <= timeout).then_some(PingReply { rtt, ttl }));
        match answer {
            Some(reply) => {
                tokio::time::sleep(reply.rtt).await;
                Ok(Some(reply))
            }
            None => {
                tokio::time::sleep(timeout).await;
                Ok(None)
            }
        }
    }

    async fn ping_ttl(
        &self,
        ip: Ipv4Addr,
        ttl: u8,
        timeout: Duration,
    ) -> Result<HopReply, PlatformError> {
        let gateway = self.connected()?.gateway;
        let t = self.elapsed_s();
        // Who answers at this TTL, how long it takes, and whether it is the
        // target. A LAN target is one hop away, so it answers at any TTL.
        let answer = if self.devices.contains_key(&ip) {
            self.ping_answer(ip).map(|(rtt, _)| (ip, rtt, true))
        } else if ttl == 0 || self.gateway_absent() {
            None
        } else if ttl == 1 {
            self.ping_answer(gateway)
                .map(|(rtt, _)| (gateway, rtt, false))
        } else if let Some(hop) = self.route.get(usize::from(ttl) - 2) {
            self.hop_ping_ms(usize::from(ttl) - 2, t)
                .map(|ms| (hop.ip, Duration::from_millis(ms), false))
        } else {
            self.ping_answer(ip).map(|(rtt, _)| (ip, rtt, true))
        };
        match answer.filter(|(_, rtt, _)| *rtt <= timeout) {
            Some((from, rtt, reached)) => {
                tokio::time::sleep(rtt).await;
                Ok(if reached {
                    HopReply::Reached { from, rtt }
                } else {
                    HopReply::Expired { from, rtt }
                })
            }
            None => {
                tokio::time::sleep(timeout).await;
                Ok(HopReply::Silent)
            }
        }
    }

    /// Sends each scenario link event once, when scenario time passes its
    /// `at_s`, stamped with scenario milliseconds. Events already due when the
    /// first receiver is made are sent at once.
    fn link_events(&self) -> broadcast::Receiver<LinkEvent> {
        let rx = self.link_tx.subscribe();
        self.link_task.get_or_init(|| {
            let Ok(runtime) = tokio::runtime::Handle::try_current() else {
                tracing::warn!("no tokio runtime, so simulated link events are off");
                return;
            };
            let mut events = self.link_events.clone();
            events.sort_by_key(|e| e.at_s);
            let tx = self.link_tx.clone();
            let started = self.started;
            let scale = u64::from(self.time_scale.max(1));
            runtime.spawn(async move {
                for e in events {
                    let ms = e.at_s.saturating_mul(1000);
                    tokio::time::sleep_until(started + Duration::from_millis(ms / scale)).await;
                    let at = i64::try_from(ms).unwrap_or(i64::MAX);
                    // No receivers left is fine: nobody is listening.
                    let _ = tx.send(e.event.at(at));
                }
            });
        });
        rx
    }

    async fn arp_resolve(
        &self,
        ip: Ipv4Addr,
        _timeout: Duration,
    ) -> Result<Option<MacAddr>, PlatformError> {
        self.connected()?;
        Ok(self
            .effective(ip, self.elapsed_s())
            .filter(|e| e.arp)
            .map(|e| e.device.mac))
    }

    async fn arp_table(&self) -> Result<Vec<ArpEntry>, PlatformError> {
        self.connected()?;
        Ok(self
            .present_devices()
            .into_iter()
            .filter(|e| e.arp)
            .map(|e| ArpEntry {
                ip: e.device.ip,
                mac: e.device.mac,
                state: NeighborState::Reachable,
            })
            .collect())
    }

    async fn tcp_probe(
        &self,
        ip: Ipv4Addr,
        port: u16,
        _timeout: Duration,
    ) -> Result<TcpProbe, PlatformError> {
        self.connected()?;
        let open_ports = if self.devices.contains_key(&ip) {
            self.effective(ip, self.elapsed_s())
                .map(|e| &e.device.open_ports)
        } else if self.gateway_absent() {
            None
        } else {
            self.effective_host(ip, self.elapsed_s())
                .map(|(h, _)| &h.open_ports)
        };
        Ok(match open_ports {
            Some(ports) if ports.contains(&port) => TcpProbe::Open,
            Some(_) => TcpProbe::Closed,
            None => TcpProbe::Filtered,
        })
    }

    async fn wifi_current(&self) -> Result<Option<WifiConnection>, PlatformError> {
        if self.active(|e| e.interface.as_ref()).is_some_and(|i| !i.up) {
            return Ok(None);
        }
        let iface = self.connected()?;
        if iface.kind != InterfaceKind::Wifi {
            return Ok(None);
        }
        let base = &self.wifi_data()?.current;
        let t = self.elapsed_s();
        let mut current = base.clone();
        for wifi in self
            .timeline
            .iter()
            .filter(|x| x.active_at(t))
            .filter_map(|x| x.wifi)
        {
            current = if wifi.connected {
                base.clone().map(|c| WifiConnection {
                    rssi_dbm: wifi.rssi_dbm,
                    ..c
                })
            } else {
                None
            };
        }
        Ok(current)
    }

    async fn wifi_scan(&self) -> Result<Vec<NearbyNetwork>, PlatformError> {
        tokio::time::sleep(WIFI_SCAN_WAIT).await;
        Ok(self.wifi_data()?.nearby.clone())
    }

    async fn network_category(&self) -> Result<NetworkCategory, PlatformError> {
        self.connected()?;
        Ok(*self.category.lock().unwrap_or_else(PoisonError::into_inner))
    }

    async fn firewall_status(
        &self,
        _exe: &Path,
        _port: u16,
    ) -> Result<FirewallStatus, PlatformError> {
        Ok(FirewallStatus {
            profiles: [
                NetworkCategory::Private,
                NetworkCategory::Public,
                NetworkCategory::Domain,
            ]
            .into_iter()
            .map(|profile| FirewallProfileStatus {
                profile,
                firewall_on: self.firewall.on,
                rule: self.firewall.rule.into(),
            })
            .collect(),
        })
    }

    async fn os_description(&self) -> String {
        "Simulated network".to_string()
    }
}

#[async_trait]
impl NetIo for SimNetwork {
    async fn dns_resolve(
        &self,
        server: Ipv4Addr,
        name: &str,
    ) -> Result<Vec<Ipv4Addr>, PlatformError> {
        self.connected()?;
        let silent = self.active(|e| e.dns.as_ref()).is_some_and(|d| !d.answers);
        if silent || self.dns_down.contains(&server) || self.gateway_absent() {
            tokio::time::sleep(DNS_WAIT).await;
            return Err(PlatformError::Io {
                message: format!("DNS query to {server} timed out"),
            });
        }
        self.dns
            .get(name)
            .cloned()
            .ok_or_else(|| PlatformError::Io {
                message: format!("DNS name not found: {name}"),
            })
    }

    async fn http_get(
        &self,
        url: &str,
        _follow_redirects: bool,
    ) -> Result<HttpResponse, PlatformError> {
        if self.gateway_absent() {
            return Err(PlatformError::Io {
                message: "no route to the internet".into(),
            });
        }
        if let Some(portal) = self.active(|e| e.portal.as_ref()) {
            return Ok(HttpResponse {
                status: 302,
                location: Some(portal.location.clone()),
                server: None,
                body_prefix: String::new(),
            });
        }
        let canned = self.http.get(url).ok_or_else(|| PlatformError::Io {
            message: format!("no route to URL: {url}"),
        })?;
        if let Some(message) = &canned.tls_error {
            return Err(PlatformError::TlsCertificate {
                message: message.clone(),
            });
        }
        Ok(HttpResponse {
            status: canned.status,
            location: canned.location.clone(),
            server: canned.server.clone(),
            body_prefix: canned.body.clone(),
        })
    }

    async fn reverse_dns(
        &self,
        _server: Ipv4Addr,
        ip: Ipv4Addr,
    ) -> Result<Option<String>, PlatformError> {
        self.connected()?;
        match self.effective(ip, self.elapsed_s()) {
            Some(e) => Ok(e.device.rdns.clone()),
            None => {
                tokio::time::sleep(DNS_WAIT).await;
                Ok(None)
            }
        }
    }

    async fn mdns_browse(
        &self,
        _local: Ipv4Addr,
        window: Duration,
    ) -> Result<Vec<MdnsService>, PlatformError> {
        self.connected()?;
        tokio::time::sleep(window).await;
        Ok(self
            .present_devices()
            .into_iter()
            .map(|e| e.device)
            .filter(|device| device.mdns_multicast)
            .flat_map(|device| {
                device.mdns.iter().map(|m| MdnsService {
                    ip: device.ip,
                    service_type: m.service.clone(),
                    instance: m.instance.clone(),
                    hostname: m.hostname.clone(),
                    friendly_name: m.friendly_name.clone(),
                    model: m.model.clone(),
                })
            })
            .collect())
    }

    async fn ssdp_search(
        &self,
        _local: Ipv4Addr,
        window: Duration,
    ) -> Result<Vec<SsdpReply>, PlatformError> {
        self.connected()?;
        tokio::time::sleep(window).await;
        Ok(self
            .present_devices()
            .into_iter()
            .map(|e| e.device)
            .filter_map(|device| {
                let s = device.ssdp.as_ref()?;
                Some(SsdpReply {
                    ip: device.ip,
                    st: s.st.clone(),
                    server: s.server.clone(),
                    location: s.location.clone(),
                })
            })
            .collect())
    }

    async fn netbios_status(
        &self,
        ip: Ipv4Addr,
        timeout: Duration,
    ) -> Result<Option<NetbiosInfo>, PlatformError> {
        self.connected()?;
        match self.effective(ip, self.elapsed_s()) {
            Some(e) => Ok(e.device.netbios.clone()),
            None => {
                tokio::time::sleep(timeout).await;
                Ok(None)
            }
        }
    }

    async fn mdns_query(
        &self,
        ip: Ipv4Addr,
        timeout: Duration,
    ) -> Result<Option<MdnsHost>, PlatformError> {
        self.connected()?;
        let answering = self
            .effective(ip, self.elapsed_s())
            .map(|e| e.device)
            .filter(|d| d.mdns_reverse.is_some() || !d.mdns.is_empty());
        let Some(device) = answering else {
            tokio::time::sleep(timeout).await;
            return Ok(None);
        };
        Ok(Some(MdnsHost {
            ip,
            hostname: device.mdns_reverse.clone(),
            services: device
                .mdns
                .iter()
                .map(|m| MdnsService {
                    ip,
                    service_type: m.service.clone(),
                    instance: m.instance.clone(),
                    hostname: m.hostname.clone(),
                    friendly_name: m.friendly_name.clone(),
                    model: m.model.clone(),
                })
                .collect(),
        }))
    }

    async fn tcp_banner(
        &self,
        ip: Ipv4Addr,
        port: u16,
        _timeout: Duration,
    ) -> Result<Option<String>, PlatformError> {
        self.connected()?;
        Ok(self
            .effective(ip, self.elapsed_s())
            .map(|e| e.device)
            .filter(|d| d.open_ports.contains(&port))
            .and_then(|d| d.banners.get(&port).cloned()))
    }

    async fn lan_http_get(
        &self,
        url: &str,
        _follow_redirects: bool,
    ) -> Result<HttpResponse, PlatformError> {
        if !lan_url_allowed(url) {
            return Err(PlatformError::Io {
                message: "only LAN addresses are allowed".into(),
            });
        }
        // Certificate problems do not matter on the LAN, so `tls_error` is ignored.
        if let Some(portal) = self.active(|e| e.portal.as_ref()) {
            return Ok(HttpResponse {
                status: 302,
                location: Some(portal.location.clone()),
                server: None,
                body_prefix: String::new(),
            });
        }
        let canned = self.http.get(url).ok_or_else(|| PlatformError::Io {
            message: "connection refused".into(),
        })?;
        Ok(HttpResponse {
            status: canned.status,
            location: canned.location.clone(),
            server: canned.server.clone(),
            body_prefix: canned.body.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HopReply;

    fn ip(s: &str) -> Ipv4Addr {
        s.parse().unwrap()
    }

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    /// A small scenario with a three-hop route, plus extra top-level JSON.
    fn scenario(route: &str, timeline: &str) -> SimNetwork {
        let json = format!(
            r#"{{
                "name": "t",
                "interface": {{"ip": "192.168.1.23", "prefix": 24, "gateway": "192.168.1.1",
                    "dns": ["192.168.1.1"], "kind": "wifi", "mac": "F4:8E:38:9A:20:7C"}},
                "devices": [{{"ip": "192.168.1.1", "mac": "AA:BB:CC:00:00:01", "ping_ms": 2}}],
                "dns": {{}}, "http": {{}},
                "internet": [{{"ip": "1.1.1.1", "ping_ms": 20}}],
                "route": {route},
                "timeline": {timeline}
            }}"#
        );
        SimNetwork::from_json(&json).unwrap()
    }

    const ROUTE: &str = r#"[{"ip": "10.0.0.1", "ping_ms": 8},
        {"ip": "100.64.0.1", "ping_ms": 12}, {"ip": "203.0.113.1", "ping_ms": 15}]"#;

    async fn ttl(net: &SimNetwork, target: &str, ttl: u8) -> HopReply {
        net.ping_ttl(ip(target), ttl, secs(2)).await.unwrap()
    }

    fn expired(from: &str, ms: u64) -> HopReply {
        HopReply::Expired {
            from: ip(from),
            rtt: Duration::from_millis(ms),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn ttl_1_expires_at_the_gateway() {
        let net = scenario(ROUTE, "[]");
        assert_eq!(ttl(&net, "1.1.1.1", 1).await, expired("192.168.1.1", 2));
        assert_eq!(ttl(&net, "1.1.1.1", 2).await, expired("10.0.0.1", 8));
        assert_eq!(ttl(&net, "1.1.1.1", 3).await, expired("100.64.0.1", 12));
        assert_eq!(
            ttl(&net, "1.1.1.1", 5).await,
            HopReply::Reached {
                from: ip("1.1.1.1"),
                rtt: Duration::from_millis(20)
            }
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_hop_is_silent() {
        let net = scenario(
            r#"[{"ip": "10.0.0.1", "ping_ms": null}, {"ip": "100.64.0.1", "ping_ms": 12}]"#,
            "[]",
        );
        assert_eq!(ttl(&net, "1.1.1.1", 2).await, HopReply::Silent);
        assert_eq!(ttl(&net, "1.1.1.1", 3).await, expired("100.64.0.1", 12));
    }

    #[tokio::test(start_paused = true)]
    async fn a_timeline_can_take_a_hop_down() {
        let net = scenario(
            ROUTE,
            r#"[{"hop": 0, "from_s": 10, "until_s": 20, "set": {"ping_ms": null}}]"#,
        );
        tokio::time::sleep(secs(15)).await;
        assert_eq!(ttl(&net, "1.1.1.1", 2).await, HopReply::Silent);
        tokio::time::sleep(secs(10)).await;
        assert_eq!(ttl(&net, "1.1.1.1", 2).await, expired("10.0.0.1", 8));
    }

    #[tokio::test(start_paused = true)]
    async fn a_timeline_can_take_an_internet_host_down() {
        let net = scenario(
            ROUTE,
            r#"[{"host": "1.1.1.1", "from_s": 10, "until_s": 20, "set": {"ping_ms": null}}]"#,
        );
        tokio::time::sleep(secs(15)).await;
        assert_eq!(net.ping(ip("1.1.1.1"), secs(1)).await.unwrap(), None);
        assert_eq!(ttl(&net, "1.1.1.1", 5).await, HopReply::Silent);
        tokio::time::sleep(secs(10)).await;
        assert!(net.ping(ip("1.1.1.1"), secs(1)).await.unwrap().is_some());
    }

    /// The test scenario with Wi-Fi data and extra top-level JSON fields.
    fn wifi_scenario(extra: &str) -> SimNetwork {
        let json = format!(
            r#"{{
                "name": "t",
                "interface": {{"ip": "192.168.1.23", "prefix": 24, "gateway": "192.168.1.1",
                    "dns": ["192.168.1.1"], "kind": "wifi", "mac": "F4:8E:38:9A:20:7C"}},
                "devices": [], "dns": {{}}, "http": {{}},
                "wifi": {{"current": {{"ssid": "Home", "bssid": "AA:BB:CC:00:00:01",
                    "rssi_dbm": -55, "channel": 36, "band": "5ghz", "width_mhz": 80,
                    "phy": "Wi-Fi 6 (802.11ax)", "rx_rate_mbps": 866, "tx_rate_mbps": 866,
                    "security": "WPA2-Personal"}}}},
                {extra}
            }}"#
        );
        SimNetwork::from_json(&json).unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn scenario_link_events_arrive_in_order() {
        use crate::{DisconnectReason, LinkEvent};
        let net = wifi_scenario(
            r#""link_events": [
                {"at_s": 9, "event": {"type": "wifi_connected", "bssid": "AA:BB:CC:00:00:02"}},
                {"at_s": 5, "event": {"type": "wifi_disconnected",
                    "reason": "access_point_went_away", "raw_reason": 163851}}
            ]"#,
        );
        let mut events = net.link_events();
        let started = Instant::now();
        let first = tokio::time::timeout(secs(30), events.recv())
            .await
            .expect("no first event")
            .unwrap();
        assert_eq!(started.elapsed(), secs(5));
        assert_eq!(
            first,
            LinkEvent::WifiDisconnected {
                at: 5000,
                reason: DisconnectReason::AccessPointWentAway,
                raw_reason: Some(163851),
            }
        );
        let second = tokio::time::timeout(secs(30), events.recv())
            .await
            .expect("no second event")
            .unwrap();
        assert_eq!(started.elapsed(), secs(9));
        assert_eq!(
            second,
            LinkEvent::WifiConnected {
                at: 9000,
                bssid: Some("AA:BB:CC:00:00:02".into()),
            }
        );
        // Each event is sent once; a second subscriber sees nothing old.
        let mut late = net.link_events();
        tokio::time::sleep(secs(60)).await;
        assert!(matches!(
            late.try_recv(),
            Err(tokio::sync::broadcast::error::TryRecvError::Empty)
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn wifi_timeline_changes_wifi_current() {
        let net = wifi_scenario(
            r#""timeline": [
                {"wifi": {"connected": true, "rssi_dbm": -80}, "from_s": 10, "until_s": 20},
                {"wifi": {"connected": false, "rssi_dbm": -90}, "from_s": 20, "until_s": 30}
            ]"#,
        );
        let rssi = |w: Option<WifiConnection>| w.map(|w| w.rssi_dbm);
        assert_eq!(rssi(net.wifi_current().await.unwrap()), Some(-55));
        tokio::time::sleep(secs(15)).await;
        assert_eq!(rssi(net.wifi_current().await.unwrap()), Some(-80));
        tokio::time::sleep(secs(10)).await;
        assert_eq!(net.wifi_current().await.unwrap(), None);
        tokio::time::sleep(secs(10)).await;
        assert_eq!(rssi(net.wifi_current().await.unwrap()), Some(-55));
    }

    #[test]
    fn a_wifi_timeline_entry_names_no_other_target() {
        let ok = r#"{"name": "t", "interface": null, "devices": [], "dns": {}, "http": {},
            "timeline": [{"wifi": {"connected": false, "rssi_dbm": -90}, "from_s": 0}]}"#;
        assert!(SimNetwork::from_json(ok).is_ok());
        let both = r#"{"name": "t", "interface": null, "devices": [], "dns": {}, "http": {},
            "timeline": [{"ip": "192.168.1.1", "wifi": {"connected": false, "rssi_dbm": -90},
                "from_s": 0, "set": {}}]}"#;
        assert!(matches!(
            SimNetwork::from_json(both),
            Err(ScenarioError::Invalid(_))
        ));
    }

    /// A wifi scenario with a DNS name, a connectivity URL and the given timeline.
    fn lab_scenario(timeline: &str) -> SimNetwork {
        let json = format!(
            r#"{{
                "name": "t",
                "interface": {{"ip": "192.168.1.23", "prefix": 24, "gateway": "192.168.1.1",
                    "dns": ["192.168.1.1"], "kind": "wifi", "mac": "F4:8E:38:9A:20:7C"}},
                "devices": [{{"ip": "192.168.1.1", "mac": "AA:BB:CC:00:00:01", "ping_ms": 2}}],
                "dns": {{"www.microsoft.com": ["13.107.4.52"]}},
                "http": {{"http://www.msftconnecttest.com/connecttest.txt":
                    {{"status": 200, "body": "Microsoft Connect Test"}}}},
                "wifi": {{"current": {{"ssid": "Home", "bssid": "AA:BB:CC:00:00:01",
                    "rssi_dbm": -55, "channel": 36, "band": "5ghz", "width_mhz": 80,
                    "phy": "Wi-Fi 6 (802.11ax)", "rx_rate_mbps": 866, "tx_rate_mbps": 866,
                    "security": "WPA2-Personal"}}}},
                "timeline": {timeline}
            }}"#
        );
        SimNetwork::from_json(&json).unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn an_interface_timeline_takes_the_adapter_away() {
        let net = lab_scenario(r#"[{"interface": {"up": false}, "from_s": 2, "until_s": 4}]"#);
        tokio::time::sleep(secs(1)).await;
        assert!(net.active_interface().await.is_ok());
        tokio::time::sleep(secs(2)).await;
        assert!(matches!(
            net.active_interface().await,
            Err(PlatformError::NotConnected)
        ));
        assert!(matches!(
            net.ping(ip("192.168.1.1"), secs(1)).await,
            Err(PlatformError::NotConnected)
        ));
        assert_eq!(net.wifi_current().await.unwrap(), None);
        tokio::time::sleep(secs(2)).await;
        assert!(net.active_interface().await.is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn a_dns_timeline_stops_every_server_answering() {
        let net = lab_scenario(r#"[{"dns": {"answers": false}, "from_s": 2}]"#);
        let server = ip("192.168.1.1");
        tokio::time::sleep(secs(1)).await;
        assert!(net.dns_resolve(server, "www.microsoft.com").await.is_ok());
        tokio::time::sleep(secs(2)).await;
        assert!(net.dns_resolve(server, "www.microsoft.com").await.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn a_portal_timeline_redirects_every_request() {
        let net =
            lab_scenario(r#"[{"portal": {"location": "http://login.example/"}, "from_s": 2}]"#);
        let url = "http://www.msftconnecttest.com/connecttest.txt";
        tokio::time::sleep(secs(1)).await;
        assert_eq!(net.http_get(url, false).await.unwrap().status, 200);
        tokio::time::sleep(secs(2)).await;
        let resp = net.http_get(url, false).await.unwrap();
        assert_eq!(resp.status, 302);
        assert_eq!(resp.location.as_deref(), Some("http://login.example/"));
        assert_eq!(resp.body_prefix, "");
    }

    #[test]
    fn a_timeline_entry_must_name_exactly_one_target() {
        for entry in [
            r#"{"from_s": 0, "set": {}}"#,
            r#"{"ip": "192.168.1.1", "hop": 0, "from_s": 0, "set": {}}"#,
            r#"{"interface": {"up": false}, "ip": "192.168.1.1", "from_s": 0, "set": {}}"#,
        ] {
            let json = format!(
                r#"{{"name": "t", "interface": null, "devices": [], "dns": {{}}, "http": {{}},
                    "timeline": [{entry}]}}"#
            );
            assert!(matches!(
                SimNetwork::from_json(&json),
                Err(ScenarioError::Invalid(_))
            ));
        }
    }
}
