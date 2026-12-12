use std::collections::{BTreeMap, HashMap};
use std::net::Ipv4Addr;

use serde::Deserialize;
use thiserror::Error;

use crate::{
    DisconnectReason, FirewallRuleState, InterfaceKind, LinkEvent, MacAddr, NearbyNetwork,
    NetbiosInfo, NetworkCategory, WifiConnection,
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
    /// Link events, each sent once when scenario time passes `at_s`.
    #[serde(default)]
    pub link_events: Vec<ScenarioLinkEvent>,
}

/// A link event scheduled at scenario second `at_s`.
#[derive(Clone, Debug, Deserialize)]
pub(super) struct ScenarioLinkEvent {
    pub at_s: u64,
    pub event: ScenarioLinkKind,
}

/// A [`LinkEvent`] without its timestamp, as a scenario file spells it.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(super) enum ScenarioLinkKind {
    WifiDisconnected {
        reason: DisconnectReason,
        #[serde(default)]
        raw_reason: Option<u32>,
    },
    WifiConnected {
        #[serde(default)]
        bssid: Option<String>,
    },
    WifiRoamed {
        #[serde(default)]
        from: Option<String>,
        #[serde(default)]
        to: Option<String>,
    },
    InterfaceDown,
    InterfaceUp,
    AddressChanged,
}

impl ScenarioLinkKind {
    /// The event stamped with `at` milliseconds.
    pub fn at(self, at: i64) -> LinkEvent {
        match self {
            ScenarioLinkKind::WifiDisconnected { reason, raw_reason } => {
                LinkEvent::WifiDisconnected {
                    at,
                    reason,
                    raw_reason,
                }
            }
            ScenarioLinkKind::WifiConnected { bssid } => LinkEvent::WifiConnected { at, bssid },
            ScenarioLinkKind::WifiRoamed { from, to } => LinkEvent::WifiRoamed { at, from, to },
            ScenarioLinkKind::InterfaceDown => LinkEvent::InterfaceDown { at },
            ScenarioLinkKind::InterfaceUp => LinkEvent::InterfaceUp { at },
            ScenarioLinkKind::AddressChanged => LinkEvent::AddressChanged { at },
        }
    }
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

/// One scheduled change to a device, route hop, internet host or the Wi-Fi
/// link, active in a (possibly repeating) window. Exactly one of `ip`, `hop`,
/// `host`, `wifi`, `interface`, `dns` and `portal` is set; the last four need no `set`.
#[derive(Debug, Deserialize)]
pub(super) struct TimelineEntry {
    /// A LAN device.
    pub ip: Option<Ipv4Addr>,
    /// An index into `route`.
    pub hop: Option<usize>,
    /// An internet host.
    pub host: Option<Ipv4Addr>,
    /// The Wi-Fi connection's state while the entry is active.
    pub wifi: Option<WifiOverride>,
    /// The network adapter's state while the entry is active.
    pub interface: Option<InterfaceOverride>,
    /// Whether DNS servers answer while the entry is active.
    pub dns: Option<DnsOverride>,
    /// A captive portal that redirects every HTTP request.
    pub portal: Option<PortalOverride>,
    pub from_s: u64,
    pub until_s: Option<u64>,
    pub every_s: Option<u64>,
    #[serde(default)]
    pub set: Override,
}

/// The adapter going away: `up: false` means nothing is connected.
#[derive(Clone, Copy, Debug, Deserialize)]
pub(super) struct InterfaceOverride {
    pub up: bool,
}

/// `answers: false` makes every DNS server time out.
#[derive(Clone, Copy, Debug, Deserialize)]
pub(super) struct DnsOverride {
    pub answers: bool,
}

/// Every HTTP request is answered with a 302 to `location`.
#[derive(Clone, Debug, Deserialize)]
pub(super) struct PortalOverride {
    pub location: String,
}

/// What `wifi_current` reports while a `wifi` timeline entry is active.
#[derive(Clone, Copy, Debug, Deserialize)]
pub(super) struct WifiOverride {
    /// `false` means no connection at all.
    pub connected: bool,
    /// Replaces the scenario connection's signal strength.
    pub rssi_dbm: i32,
}

impl TimelineEntry {
    /// Whether exactly one of the target fields is set.
    pub fn has_one_target(&self) -> bool {
        let set = [
            self.ip.is_some(),
            self.hop.is_some(),
            self.host.is_some(),
            self.wifi.is_some(),
            self.interface.is_some(),
            self.dns.is_some(),
            self.portal.is_some(),
        ];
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
