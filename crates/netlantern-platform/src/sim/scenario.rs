use std::collections::{BTreeMap, HashMap};
use std::net::Ipv4Addr;

use serde::Deserialize;
use thiserror::Error;

use crate::{
    FirewallRuleState, InterfaceKind, MacAddr, NearbyNetwork, NetbiosInfo, NetworkCategory,
    WifiConnection,
};

/// Why a scenario could not be loaded.
#[derive(Debug, Error)]
pub enum ScenarioError {
    #[error("cannot read scenario file: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid scenario JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid scenario: {0}")]
    Invalid(String),
}

/// On-disk scenario format. Kept separate from the public [`crate::Interface`]
/// type so the file format can differ (`dns` here, `dns_servers` there).
#[derive(Debug, Deserialize)]
pub(super) struct Scenario {
    pub name: String,
    /// `null` means the laptop is not connected to any network.
    pub interface: Option<ScenarioInterface>,
    pub devices: Vec<ScenarioDevice>,
    /// Hostname -> addresses.
    pub dns: HashMap<String, Vec<Ipv4Addr>>,
    /// URL -> canned response.
    pub http: HashMap<String, ScenarioHttp>,
    /// Wi-Fi data; absent means the scenario has none.
    pub wifi: Option<ScenarioWifi>,
    /// Outside hosts: they answer ping and TCP probes but are not on the LAN.
    #[serde(default)]
    pub internet: Vec<ScenarioHost>,
    /// The routers after the gateway on the way to any internet host, in order.
    #[serde(default)]
    pub route: Vec<ScenarioHop>,
    /// DNS servers that never answer.
    #[serde(default)]
    pub dns_down: Vec<Ipv4Addr>,
    /// Changes over elapsed scenario time; later entries win, field by field.
    #[serde(default)]
    pub timeline: Vec<TimelineEntry>,
    /// The network category Windows gave the network; defaults to private.
    #[serde(default = "default_category")]
    pub category: NetworkCategory,
    /// The firewall, applied to all three profiles.
    #[serde(default)]
    pub firewall: ScenarioFirewall,
}

fn default_category() -> NetworkCategory {
    NetworkCategory::Private
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub(super) struct ScenarioFirewall {
    pub on: bool,
    pub rule: ScenarioRule,
}

impl Default for ScenarioFirewall {
    fn default() -> Self {
        ScenarioFirewall {
            on: true,
            rule: ScenarioRule::Allowed,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ScenarioRule {
    Allowed,
    Blocked,
    None,
}

impl From<ScenarioRule> for FirewallRuleState {
    fn from(r: ScenarioRule) -> Self {
        match r {
            ScenarioRule::Allowed => FirewallRuleState::Allowed,
            ScenarioRule::Blocked => FirewallRuleState::Blocked,
            ScenarioRule::None => FirewallRuleState::NoRule,
        }
    }
}

/// A router on the way out to the internet.
#[derive(Debug, Deserialize)]
pub(super) struct ScenarioHop {
    pub ip: Ipv4Addr,
    /// Round-trip time in milliseconds; `null` means the router stays silent.
    pub ping_ms: Option<u64>,
}

/// One scheduled change to a device, route hop or internet host, active in a
/// (possibly repeating) window. Exactly one of `ip`, `hop`, `host` is set.
#[derive(Debug, Deserialize)]
pub(super) struct TimelineEntry {
    /// A LAN device.
    pub ip: Option<Ipv4Addr>,
    /// An index into `route`.
    pub hop: Option<usize>,
    /// An internet host.
    pub host: Option<Ipv4Addr>,
    pub from_s: u64,
    pub until_s: Option<u64>,
    pub every_s: Option<u64>,
    pub set: Override,
}

impl TimelineEntry {
    /// Whether exactly one of `ip`, `hop` and `host` is set.
    pub fn has_one_target(&self) -> bool {
        let set = [self.ip.is_some(), self.hop.is_some(), self.host.is_some()];
        set.into_iter().filter(|s| *s).count() == 1
    }

    /// Whether the entry applies at elapsed scenario second `t`.
    pub fn active_at(&self, t: u64) -> bool {
        if t < self.from_s {
            return false;
        }
        let Some(until) = self.until_s else {
            return true;
        };
        let length = until.saturating_sub(self.from_s);
        match self.every_s {
            Some(every) if every > 0 => (t - self.from_s) % every < length,
            _ => t < until,
        }
    }
}

/// Fields a timeline entry changes; an absent field means "unchanged".
#[derive(Debug, Default, Deserialize)]
pub(super) struct Override {
    pub present: Option<bool>,
    /// `Some(None)` (JSON `null`) stops the device answering ping.
    #[serde(default, deserialize_with = "double_option")]
    pub ping_ms: Option<Option<u64>>,
    pub arp: Option<bool>,
}

fn double_option<'de, D>(d: D) -> Result<Option<Option<u64>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<u64>::deserialize(d).map(Some)
}

#[derive(Debug, Deserialize)]
pub(super) struct ScenarioInterface {
    pub ip: Ipv4Addr,
    pub prefix: u8,
    pub gateway: Ipv4Addr,
    pub dns: Vec<Ipv4Addr>,
    pub kind: InterfaceKind,
    pub mac: MacAddr,
}

#[derive(Debug, Deserialize)]
pub(super) struct ScenarioDevice {
    pub ip: Ipv4Addr,
    /// Whether the device exists on the network at all; a timeline can change it.
    #[serde(default = "default_present")]
    pub present: bool,
    pub mac: MacAddr,
    /// Round-trip time in milliseconds; `null` means the device ignores ping.
    pub ping_ms: Option<u64>,
    #[serde(default = "default_ttl")]
    pub ttl: u8,
    /// Whether the device shows up in ARP (resolve and neighbor table).
    #[serde(default = "default_arp")]
    pub arp: bool,
    #[serde(default)]
    pub open_ports: Vec<u16>,
    #[serde(default)]
    pub mdns: Vec<ScenarioMdns>,
    pub ssdp: Option<ScenarioSsdp>,
    pub netbios: Option<NetbiosInfo>,
    /// Reverse-DNS (PTR) name.
    pub rdns: Option<String>,
    /// The name its reverse mDNS PTR answers with (unicast queries only).
    pub mdns_reverse: Option<String>,
    /// Whether it answers multicast mDNS browsing; unicast queries always work.
    #[serde(default = "default_multicast")]
    pub mdns_multicast: bool,
    /// Greeting text per TCP port, sent on connect when the port is open.
    #[serde(default)]
    pub banners: BTreeMap<u16, String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct ScenarioMdns {
    pub service: String,
    pub instance: String,
    pub hostname: Option<String>,
    pub friendly_name: Option<String>,
    pub model: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct ScenarioSsdp {
    pub st: String,
    pub server: Option<String>,
    pub location: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct ScenarioHttp {
    pub status: u16,
    #[serde(default)]
    pub body: String,
    pub location: Option<String>,
    /// The `Server` header.
    pub server: Option<String>,
    /// When set, the request fails with a certificate error and `status` is ignored.
    pub tls_error: Option<String>,
}

fn default_ttl() -> u8 {
    64
}

fn default_present() -> bool {
    true
}

fn default_multicast() -> bool {
    true
}

fn default_arp() -> bool {
    true
}

#[derive(Debug, Deserialize)]
pub(super) struct ScenarioWifi {
    #[serde(default)]
    pub permission: WifiPermission,
    pub current: Option<WifiConnection>,
    #[serde(default)]
    pub nearby: Vec<NearbyNetwork>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum WifiPermission {
    #[default]
    Granted,
    Denied,
}

/// A host outside the LAN: it has no MAC and never appears in ARP or discovery.
#[derive(Debug, Deserialize)]
pub(super) struct ScenarioHost {
    pub ip: Ipv4Addr,
    /// Round-trip time in milliseconds; `null` means the host ignores ping.
    pub ping_ms: Option<u64>,
    #[serde(default = "default_ttl")]
    pub ttl: u8,
    #[serde(default)]
    pub open_ports: Vec<u16>,
}
