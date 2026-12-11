use std::net::Ipv4Addr;
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{LinkEvent, MacAddr, NearbyNetwork, WifiConnection};

/// The kind of network adapter an [`Interface`] runs over.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InterfaceKind {
    Wifi,
    Ethernet,
    Other,
}

/// The laptop's active network interface.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Interface {
    pub ip: Ipv4Addr,
    /// Subnet prefix length (`24` for a `/24`).
    pub prefix: u8,
    pub gateway: Ipv4Addr,
    pub dns_servers: Vec<Ipv4Addr>,
    pub kind: InterfaceKind,
    pub mac: MacAddr,
}

/// A successful ICMP echo reply.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PingReply {
    pub rtt: Duration,
    pub ttl: u8,
}

/// What one TTL-limited echo came back as.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HopReply {
    /// The target itself answered.
    Reached { from: Ipv4Addr, rtt: Duration },
    /// A router on the way dropped the packet because its TTL ran out.
    Expired { from: Ipv4Addr, rtt: Duration },
    /// Nothing came back within the timeout.
    Silent,
}

/// Windows neighbor-cache states for an ARP entry.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NeighborState {
    Reachable,
    Stale,
    Delay,
    Probe,
    Incomplete,
    Unreachable,
    Permanent,
}

impl NeighborState {
    /// Whether the neighbor is believed to be on the network: false only for
    /// `Incomplete` (resolution never finished) and `Unreachable`.
    pub fn is_present(&self) -> bool {
        !matches!(self, NeighborState::Incomplete | NeighborState::Unreachable)
    }
}

/// One row of the OS ARP/neighbor table.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ArpEntry {
    pub ip: Ipv4Addr,
    pub mac: MacAddr,
    pub state: NeighborState,
}

/// Outcome of a TCP connect probe.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TcpProbe {
    /// The connection was accepted.
    Open,
    /// The host actively refused the connection.
    Closed,
    /// No answer at all (dropped by a firewall, or no such host).
    Filtered,
}

#[derive(Clone, PartialEq, Eq, Debug, Error)]
pub enum PlatformError {
    #[error("not connected to a network")]
    NotConnected,
    #[error("permission needed: {what}")]
    PermissionNeeded { what: String },
    #[error("unavailable: {reason}")]
    Unavailable { reason: String },
    #[error("I/O error: {message}")]
    Io { message: String },
    #[error("certificate rejected: {message}")]
    TlsCertificate { message: String },
}

/// The Windows network category (firewall profile) of the connected network.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkCategory {
    Public,
    Private,
    Domain,
}

/// What the inbound rules for a program say within one profile.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FirewallRuleState {
    Allowed,
    Blocked,
    NoRule,
}

/// The firewall's state for one profile.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FirewallProfileStatus {
    pub profile: NetworkCategory,
    pub firewall_on: bool,
    pub rule: FirewallRuleState,
}

/// The firewall's state for every profile.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FirewallStatus {
    pub profiles: Vec<FirewallProfileStatus>,
}

/// What the firewall will do with inbound connections on one network category.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FirewallVerdict {
    Allowed,
    Blocked,
    NotDecided,
    Off,
}

impl FirewallStatus {
    /// The verdict for the profile `category` maps to: firewall off is Off,
    /// Blocked is Blocked, Allowed is Allowed and NoRule is NotDecided. A
    /// missing profile is NotDecided.
    pub fn verdict_for(&self, category: NetworkCategory) -> FirewallVerdict {
        match self.profiles.iter().find(|p| p.profile == category) {
            None => FirewallVerdict::NotDecided,
            Some(p) if !p.firewall_on => FirewallVerdict::Off,
            Some(p) => match p.rule {
                FirewallRuleState::Blocked => FirewallVerdict::Blocked,
                FirewallRuleState::Allowed => FirewallVerdict::Allowed,
                FirewallRuleState::NoRule => FirewallVerdict::NotDecided,
            },
        }
    }
}

/// The OS seam for layer 2-4 probing. The Windows implementation arrives in
/// phase 1; [`crate::sim::SimNetwork`] stands in for tests and `--demo`.
#[async_trait]
pub trait Platform: Send + Sync {
    /// The interface the laptop is currently using, or `NotConnected`.
    async fn active_interface(&self) -> Result<Interface, PlatformError>;

    /// ICMP echo. `Ok(None)` means no reply within `timeout`.
    async fn ping(
        &self,
        ip: Ipv4Addr,
        timeout: Duration,
    ) -> Result<Option<PingReply>, PlatformError>;

    /// ICMP echo whose IP TTL is `ttl`, so the router `ttl` hops away answers
    /// with `Expired`. The default says nothing ever answers; implementations
    /// that can probe override it.
    async fn ping_ttl(
        &self,
        _ip: Ipv4Addr,
        _ttl: u8,
        _timeout: Duration,
    ) -> Result<HopReply, PlatformError> {
        Ok(HopReply::Silent)
    }

    /// A stream of Wi-Fi and interface changes as they happen. Each call
    /// returns a new receiver; events sent before it was made are not seen.
    /// The default stream never yields anything (and never closes);
    /// implementations that can watch the link override it.
    fn link_events(&self) -> tokio::sync::broadcast::Receiver<LinkEvent> {
        static SILENT: std::sync::OnceLock<tokio::sync::broadcast::Sender<LinkEvent>> =
            std::sync::OnceLock::new();
        SILENT
            .get_or_init(|| tokio::sync::broadcast::channel(1).0)
            .subscribe()
    }

    /// Actively resolve `ip` to a MAC address. `Ok(None)` means nobody answered.
    async fn arp_resolve(
        &self,
        ip: Ipv4Addr,
        timeout: Duration,
    ) -> Result<Option<MacAddr>, PlatformError>;

    /// A snapshot of the OS neighbor table.
    async fn arp_table(&self) -> Result<Vec<ArpEntry>, PlatformError>;

    /// TCP connect probe against `ip:port`.
    async fn tcp_probe(
        &self,
        ip: Ipv4Addr,
        port: u16,
        timeout: Duration,
    ) -> Result<TcpProbe, PlatformError>;

    /// The Wi-Fi connection in use. `Ok(None)` means there is no Wi-Fi adapter
    /// or it is not connected; `PermissionNeeded` (`"location"`) means Windows
    /// is hiding the details.
    async fn wifi_current(&self) -> Result<Option<WifiConnection>, PlatformError>;

    /// Trigger a radio scan and return the networks it found. `Unavailable`
    /// when there is no adapter; `PermissionNeeded` as for [`Platform::wifi_current`].
    async fn wifi_scan(&self) -> Result<Vec<NearbyNetwork>, PlatformError>;

    /// The category Windows gave the connected network, or `NotConnected`.
    async fn network_category(&self) -> Result<NetworkCategory, PlatformError>;

    /// Inbound TCP rules whose program is `exe` (case-insensitive path
    /// compare), for every profile. Block wins over allow within a profile.
    async fn firewall_status(
        &self,
        exe: &std::path::Path,
        port: u16,
    ) -> Result<FirewallStatus, PlatformError>;

    /// A short description of the operating system for the debug info, such as
    /// "Windows 11 (build 26200)". Never fails: "unknown" when it cannot be read.
    async fn os_description(&self) -> String;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_incomplete_and_unreachable_are_absent() {
        use NeighborState::*;
        for state in [Reachable, Stale, Delay, Probe, Permanent] {
            assert!(state.is_present(), "{state:?} should be present");
        }
        for state in [Incomplete, Unreachable] {
            assert!(!state.is_present(), "{state:?} should be absent");
        }
    }

    #[test]
    fn interface_serializes_with_the_api_field_names() {
        let iface = Interface {
            ip: "192.168.1.23".parse().unwrap(),
            prefix: 24,
            gateway: "192.168.1.1".parse().unwrap(),
            dns_servers: vec!["192.168.1.1".parse().unwrap()],
            kind: InterfaceKind::Wifi,
            mac: "F4:8E:38:9A:20:7C".parse().unwrap(),
        };
        let json = serde_json::to_value(&iface).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "ip": "192.168.1.23",
                "prefix": 24,
                "gateway": "192.168.1.1",
                "dns_servers": ["192.168.1.1"],
                "kind": "wifi",
                "mac": "F4:8E:38:9A:20:7C",
            })
        );
        assert_eq!(serde_json::from_value::<Interface>(json).unwrap(), iface);
    }

    #[test]
    fn enums_serialize_as_snake_case() {
        fn json<T: Serialize>(value: T) -> String {
            serde_json::to_string(&value).unwrap()
        }
        assert_eq!(json(InterfaceKind::Ethernet), "\"ethernet\"");
        assert_eq!(json(InterfaceKind::Other), "\"other\"");
        assert_eq!(json(NeighborState::Incomplete), "\"incomplete\"");
        assert_eq!(json(TcpProbe::Filtered), "\"filtered\"");
    }

    #[test]
    fn errors_have_readable_messages() {
        assert_eq!(
            PlatformError::NotConnected.to_string(),
            "not connected to a network"
        );
        assert_eq!(
            PlatformError::PermissionNeeded {
                what: "administrator rights".into()
            }
            .to_string(),
            "permission needed: administrator rights"
        );
        assert_eq!(
            PlatformError::TlsCertificate {
                message: "unknown issuer".into()
            }
            .to_string(),
            "certificate rejected: unknown issuer"
        );
    }

    fn profile(
        profile: NetworkCategory,
        firewall_on: bool,
        rule: FirewallRuleState,
    ) -> FirewallProfileStatus {
        FirewallProfileStatus {
            profile,
            firewall_on,
            rule,
        }
    }

    #[test]
    fn firewall_verdict_uses_the_current_profile_and_block_wins() {
        use FirewallRuleState::*;
        use NetworkCategory::*;
        let status = FirewallStatus {
            profiles: vec![
                profile(Private, true, Allowed),
                profile(Public, true, Blocked),
                profile(Domain, true, NoRule),
            ],
        };
        assert_eq!(status.verdict_for(Private), FirewallVerdict::Allowed);
        assert_eq!(status.verdict_for(Public), FirewallVerdict::Blocked);
        assert_eq!(status.verdict_for(Domain), FirewallVerdict::NotDecided);

        let off = FirewallStatus {
            profiles: vec![profile(Private, false, Blocked)],
        };
        assert_eq!(off.verdict_for(Private), FirewallVerdict::Off);
        assert_eq!(off.verdict_for(Public), FirewallVerdict::NotDecided);
    }

    #[test]
    fn category_and_firewall_serialize_snake_case() {
        fn json<T: Serialize>(value: T) -> String {
            serde_json::to_string(&value).unwrap()
        }
        assert_eq!(json(NetworkCategory::Public), "\"public\"");
        assert_eq!(json(NetworkCategory::Domain), "\"domain\"");
        assert_eq!(json(FirewallRuleState::NoRule), "\"no_rule\"");
        assert_eq!(json(FirewallVerdict::NotDecided), "\"not_decided\"");
        assert_eq!(
            serde_json::to_value(profile(
                NetworkCategory::Private,
                true,
                FirewallRuleState::Blocked
            ))
            .unwrap(),
            serde_json::json!({"profile": "private", "firewall_on": true, "rule": "blocked"})
        );
    }
}
