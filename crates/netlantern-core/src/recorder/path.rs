//! Finding the route to the internet: the private hops behind the gateway and
//! the ISP's first hop.

use std::net::Ipv4Addr;

use netlantern_platform::{HopReply, Platform};
use serde::{Deserialize, Serialize};

use super::config::{ms, RecorderConfig};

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
    gateway_changed
        || now.saturating_sub(path.traced_at) >= ms(cfg.retrace_every)
        || isp_silent_since.is_some_and(|s| now.saturating_sub(s) >= ms(cfg.retrace_after_silent))
}

/// Seconds of a working line a hop's echo record looks back over.
const ECHO_WINDOW: usize = 60;
/// Seconds needed before a hop can be judged.
const ECHO_MIN: usize = 30;
/// Separate bursts of answers a capped hop shows in its window: it answers now
/// and then all along. A hop that went quiet for a stretch is not capped (the
/// silent-hop rules handle it), however few of its pings it answered.
const ECHO_MIN_BURSTS: usize = 5;
/// How long a dropped hop stays out of the route (ms); after that the next
/// scheduled trace may bring it back, to be judged afresh.
const DROPPED_FOR_MS: i64 = 60 * 60 * 1000;

/// How the hops beyond the gateway answer plain pings while the internet
/// works. Some carriers and ISPs cap pings to their own equipment: such a hop
/// answers the trace's checks but only the odd ping of the recorder's, and
/// pinging it every second also uses up the allowance the internet pings
/// need. A hop that, in the last minute of a working line, answered fewer
/// than half of its pings yet kept answering now and then all along is
/// dropped from the route (an ISP hop left out makes the verdict "ISP or
/// beyond", never "ISP").
#[derive(Debug, Default)]
pub(crate) struct HopEcho {
    seen: std::collections::HashMap<Ipv4Addr, std::collections::VecDeque<bool>>,
    dropped: std::collections::HashMap<Ipv4Addr, i64>,
}

impl HopEcho {
    /// One second on a working line: whether `hop` answered its ping.
    /// Returns true when that drops the hop.
    pub fn note(&mut self, hop: Ipv4Addr, answered: bool, now: i64) -> bool {
        let seen = self.seen.entry(hop).or_default();
        seen.push_back(answered);
        if seen.len() > ECHO_WINDOW {
            seen.pop_front();
        }
        let answers = seen.iter().filter(|a| **a).count();
        let bursts = seen
            .iter()
            .zip(std::iter::once(&false).chain(seen.iter()))
            .filter(|(now, before)| **now && !**before)
            .count();
        if seen.len() >= ECHO_MIN && answers * 2 < seen.len() && bursts >= ECHO_MIN_BURSTS {
            self.seen.remove(&hop);
            self.dropped.insert(hop, now.saturating_add(DROPPED_FOR_MS));
            return true;
        }
        false
    }

    /// Whether `hop` is out of the route at `now`.
    pub fn is_dropped(&self, hop: Ipv4Addr, now: i64) -> bool {
        self.dropped.get(&hop).is_some_and(|until| now < *until)
    }

    /// `path` without the hops that are out at `now`.
    pub fn filter(&self, mut path: RoutePath, now: i64) -> RoutePath {
        path.upstream.retain(|h| !self.is_dropped(*h, now));
        if path.isp.is_some_and(|h| self.is_dropped(h, now)) {
            path.isp = None;
        }
        path
    }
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
    fn a_hop_answering_under_half_its_pings_is_dropped_for_an_hour() {
        let hop = ip("100.64.3.1");
        let mut echo = HopEcho::default();
        // One answer in five: judged once 30 seconds are in.
        let mut dropped_at = None;
        for i in 0..60 {
            if echo.note(hop, i % 5 == 0, i * 1000) {
                dropped_at = Some(i);
                break;
            }
        }
        assert_eq!(dropped_at, Some(29));
        assert!(echo.is_dropped(hop, 30_000));
        let path = RoutePath {
            upstream: vec![ip("192.168.0.1"), hop],
            isp: Some(hop),
            traced_at: 0,
        };
        let kept = echo.filter(path.clone(), 30_000);
        assert_eq!(kept.upstream, vec![ip("192.168.0.1")]);
        assert_eq!(kept.isp, None);
        // An hour on it may come back.
        assert!(!echo.is_dropped(hop, 29_000 + 3_600_000));
        assert_eq!(echo.filter(path.clone(), 29_000 + 3_600_000), path);
    }

    #[test]
    fn a_hop_that_goes_quiet_for_a_while_is_kept() {
        let hop = ip("100.64.3.1");
        let mut echo = HopEcho::default();
        // Answers for 30 s, then silent for 60 s, then answers again.
        for i in 0..120 {
            assert!(
                !echo.note(hop, !(30..90).contains(&i), i * 1000),
                "dropped at {i}"
            );
        }
    }

    #[test]
    fn a_hop_that_answers_most_pings_is_kept() {
        let hop = ip("100.64.3.1");
        let mut echo = HopEcho::default();
        // Quiet for 4 s in every 20 (the rate-limited hop of the lab).
        for i in 0..600 {
            assert!(!echo.note(hop, i % 20 >= 4, i * 1000), "dropped at {i}");
        }
        assert!(!echo.is_dropped(hop, 600_000));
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
