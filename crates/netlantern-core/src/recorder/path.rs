//! Finding the route to the internet: the private hops behind the gateway and
//! the ISP's first hop.

use std::net::Ipv4Addr;

use netlantern_platform::{HopReply, Platform};
use serde::{Deserialize, Serialize};

use super::config::RecorderConfig;

/// What kind of network an address on the route belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HopKind {
    /// RFC 1918 or link-local: inside someone's own network.
    Private,
    /// Carrier-grade NAT space, 100.64.0.0/10: the ISP's own network.
    Cgnat,
    Public,
}

pub fn hop_kind(ip: Ipv4Addr) -> HopKind {
    let o = ip.octets();
    if ip.is_private() || ip.is_link_local() {
        HopKind::Private
    } else if o[0] == 100 && (64..=127).contains(&o[1]) {
        HopKind::Cgnat
    } else {
        HopKind::Public
    }
}

/// The route beyond the gateway as last traced.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutePath {
    /// Private routers behind the gateway (a second NAT, a mesh node).
    pub upstream: Vec<Ipv4Addr>,
    /// The first hop that belongs to the ISP, when one answered.
    pub isp: Option<Ipv4Addr>,
    /// Unix ms when the trace ran.
    pub traced_at: i64,
}

/// Walks TTL 2 to `max_hops` (TTL 1 is the gateway), one probe each. Silent
/// hops are skipped; the target itself is never the ISP hop.
pub async fn trace(
    platform: &dyn Platform,
    gateway: Ipv4Addr,
    target: Ipv4Addr,
    cfg: &RecorderConfig,
    now: i64,
) -> RoutePath {
    let mut upstream = Vec::new();
    let mut isp = None;
    for ttl in 2..=cfg.max_hops {
        let reply = platform
            .ping_ttl(target, ttl, cfg.probe_timeout)
            .await
            .unwrap_or(HopReply::Silent);
        match reply {
            HopReply::Reached { .. } => break,
            HopReply::Silent => {}
            HopReply::Expired { from, .. } => {
                if from == gateway {
                    continue;
                }
                if hop_kind(from) == HopKind::Private {
                    if !upstream.contains(&from) {
                        upstream.push(from);
                    }
                } else {
                    isp = Some(from);
                    break;
                }
            }
        }
    }
    RoutePath {
        upstream,
        isp,
        traced_at: now,
    }
}

/// Whether the route should be traced again: it is stale, the ISP hop has been
/// silent for a while, or the gateway changed.
pub fn needs_retrace(
    path: &RoutePath,
    now: i64,
    isp_silent_since: Option<i64>,
    gateway_changed: bool,
    cfg: &RecorderConfig,
) -> bool {
    let ms = |d: std::time::Duration| i64::try_from(d.as_millis()).unwrap_or(i64::MAX);
    gateway_changed
        || now.saturating_sub(path.traced_at) >= ms(cfg.retrace_every)
        || isp_silent_since.is_some_and(|s| now.saturating_sub(s) >= ms(cfg.retrace_after_silent))
}

#[cfg(test)]
mod tests {
    use super::*;
    use netlantern_platform::SimNetwork;

    fn ip(s: &str) -> Ipv4Addr {
        s.parse().unwrap()
    }

    fn net(route: &str) -> SimNetwork {
        let json = format!(
            r#"{{
                "name": "t",
                "interface": {{"ip": "192.168.1.23", "prefix": 24, "gateway": "192.168.1.1",
                    "dns": ["192.168.1.1"], "kind": "wifi", "mac": "F4:8E:38:9A:20:7C"}},
                "devices": [{{"ip": "192.168.1.1", "mac": "AA:BB:CC:00:00:01", "ping_ms": 2}}],
                "dns": {{}}, "http": {{}},
                "internet": [{{"ip": "1.1.1.1", "ping_ms": 20}}],
                "route": {route},
                "timeline": []
            }}"#
        );
        SimNetwork::from_json(&json).unwrap()
    }

    async fn run(route: &str) -> RoutePath {
        trace(
            &net(route),
            ip("192.168.1.1"),
            ip("1.1.1.1"),
            &RecorderConfig::default(),
            5_000,
        )
        .await
    }

    #[test]
    fn cgnat_and_silent_hops_are_classified() {
        for s in [
            "10.0.0.1",
            "10.255.255.255",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.0.1",
            "169.254.1.1",
        ] {
            assert_eq!(hop_kind(ip(s)), HopKind::Private, "{s}");
        }
        for s in ["100.64.0.0", "100.100.1.1", "100.127.255.255"] {
            assert_eq!(hop_kind(ip(s)), HopKind::Cgnat, "{s}");
        }
        for s in ["100.128.0.1", "100.63.255.255", "172.32.0.1", "203.0.113.9"] {
            assert_eq!(hop_kind(ip(s)), HopKind::Public, "{s}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn trace_finds_double_nat_then_isp() {
        let p = run(r#"[{"ip": "192.168.0.1", "ping_ms": 4},
            {"ip": "100.64.3.1", "ping_ms": 10}, {"ip": "203.0.113.9", "ping_ms": 14}]"#)
        .await;
        assert_eq!(p.upstream, vec![ip("192.168.0.1")]);
        assert_eq!(p.isp, Some(ip("100.64.3.1")));
        assert_eq!(p.traced_at, 5_000);
    }

    #[tokio::test(start_paused = true)]
    async fn trace_with_silent_isp_hops_returns_none() {
        let p = run(r#"[{"ip": "192.168.0.1", "ping_ms": 4},
            {"ip": "100.64.3.1", "ping_ms": null}, {"ip": "203.0.113.9", "ping_ms": null}]"#)
        .await;
        assert_eq!(p.upstream, vec![ip("192.168.0.1")]);
        assert_eq!(p.isp, None);
    }

    #[tokio::test(start_paused = true)]
    async fn silent_hops_are_skipped_on_the_way_to_the_isp() {
        let p = run(r#"[{"ip": "192.168.0.1", "ping_ms": null},
            {"ip": "100.64.3.1", "ping_ms": 10}]"#)
        .await;
        assert!(p.upstream.is_empty());
        assert_eq!(p.isp, Some(ip("100.64.3.1")));
    }

    #[tokio::test(start_paused = true)]
    async fn the_target_is_never_the_isp_hop() {
        let p = run(r#"[{"ip": "192.168.0.1", "ping_ms": 4}]"#).await;
        assert_eq!(p.upstream, vec![ip("192.168.0.1")]);
        assert_eq!(p.isp, None);
        let p = run("[]").await;
        assert!(p.upstream.is_empty());
        assert_eq!(p.isp, None);
    }

    #[test]
    fn retrace_rules() {
        let cfg = RecorderConfig::default();
        let path = RoutePath {
            upstream: vec![],
            isp: Some(ip("100.64.3.1")),
            traced_at: 1_000_000,
        };
        let min = 60_000;
        assert!(!needs_retrace(
            &path,
            1_000_000 + 14 * min,
            None,
            false,
            &cfg
        ));
        assert!(needs_retrace(
            &path,
            1_000_000 + 15 * min,
            None,
            false,
            &cfg
        ));
        let t = 1_000_000 + 2 * min;
        assert!(!needs_retrace(&path, t, Some(t - 59_000), false, &cfg));
        assert!(needs_retrace(&path, t, Some(t - 60_000), false, &cfg));
        assert!(needs_retrace(&path, t, None, true, &cfg));
        assert!(!needs_retrace(&path, t, None, false, &cfg));
    }

    #[tokio::test]
    #[ignore = "uses the real network"]
    async fn real_trace_prints_the_route() {
        let platform = netlantern_platform::WindowsPlatform::new();
        let iface = platform.active_interface().await.unwrap();
        let p = trace(
            &platform,
            iface.gateway,
            ip("1.1.1.1"),
            &RecorderConfig::default(),
            0,
        )
        .await;
        println!("gateway {} route {:?}", iface.gateway, p);
    }
}
