//! The recorder's probes: I/O only, one function per layer, each cut off at
//! the probe timeout. Every failure becomes `NoAnswer`, and is logged once
//! per kind through [`Faults`].

use std::future::Future;
use std::net::Ipv4Addr;
use std::time::Duration;

use futures::future::join_all;
use netlantern_platform::{NetIo, Platform, TcpProbe, WifiConnection};
use tokio::time::Instant;

use super::config::RecorderConfig;
use super::model::Probe;
use super::path::RoutePath;
use crate::diagnose::{portal_matches, DiagnoseConfig};
use crate::monitor::Faults;

/// The name the DNS layer resolves (as the v1 diagnosis does).
pub(crate) const DNS_NAME: &str = "www.microsoft.com";

fn ms_since(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

/// `fut`'s result, or `None` when it did not finish within `limit`.
async fn within<T>(limit: Duration, fut: impl Future<Output = T>) -> Option<T> {
    tokio::time::timeout(limit, fut).await.ok()
}

/// One ICMP echo. `NoAnswer` on no reply, a timeout or an error.
pub(crate) async fn ping(
    platform: &dyn Platform,
    faults: &Faults,
    ip: Ipv4Addr,
    cfg: &RecorderConfig,
) -> Probe {
    let reply = within(cfg.probe_timeout, platform.ping(ip, cfg.probe_timeout)).await;
    match reply.and_then(|r| faults.ok("recorder ping", r)).flatten() {
        Some(r) => Probe::Answered {
            rtt_ms: r.rtt.as_secs_f64() * 1000.0,
        },
        None => Probe::NoAnswer,
    }
}

/// The router: a ping, plus (while the gateway has never answered a ping in
/// this recording) an ARP resolve run alongside it, which counts as an answer.
/// Returns the probe and whether the ping itself was answered.
pub(crate) async fn router(
    platform: &dyn Platform,
    faults: &Faults,
    gateway: Ipv4Addr,
    with_arp: bool,
    cfg: &RecorderConfig,
) -> (Probe, bool) {
    let arp = async {
        if !with_arp {
            return Probe::NoAnswer;
        }
        let start = Instant::now();
        let mac = within(
            cfg.probe_timeout,
            platform.arp_resolve(gateway, cfg.probe_timeout),
        )
        .await;
        match mac
            .and_then(|r| faults.ok("recorder arp resolve", r))
            .flatten()
        {
            Some(_) => Probe::Answered {
                rtt_ms: ms_since(start),
            },
            None => Probe::NoAnswer,
        }
    };
    let (pinged, arp) = tokio::join!(ping(platform, faults, gateway, cfg), arp);
    match pinged {
        Probe::Answered { .. } => (pinged, true),
        _ => (arp, false),
    }
}

/// An internet target: a ping, plus (when the last ping here went unanswered)
/// a TCP connect to the fallback port alongside it, which counts as an
/// answer when it is accepted. Returns the probe and whether the ping itself
/// was answered.
pub(crate) async fn internet(
    platform: &dyn Platform,
    faults: &Faults,
    target: Ipv4Addr,
    with_tcp: bool,
    cfg: &RecorderConfig,
) -> (Probe, bool) {
    let tcp = async {
        if !with_tcp {
            return Probe::NoAnswer;
        }
        let start = Instant::now();
        let probe = within(
            cfg.probe_timeout,
            platform.tcp_probe(target, cfg.tcp_fallback_port, cfg.probe_timeout),
        )
        .await;
        match probe.and_then(|r| faults.ok("recorder tcp probe", r)) {
            Some(TcpProbe::Open) => Probe::Answered {
                rtt_ms: ms_since(start),
            },
            _ => Probe::NoAnswer,
        }
    };
    let (pinged, tcp) = tokio::join!(ping(platform, faults, target, cfg), tcp);
    match pinged {
        Probe::Answered { .. } => (pinged, true),
        _ => (tcp, false),
    }
}

/// One lookup of [`DNS_NAME`] through the system's first DNS server;
/// `NotProbed` when the interface has none.
pub(crate) async fn dns(
    netio: &dyn NetIo,
    faults: &Faults,
    server: Option<Ipv4Addr>,
    cfg: &RecorderConfig,
) -> Probe {
    let Some(server) = server else {
        return Probe::NotProbed;
    };
    let start = Instant::now();
    let r = within(cfg.probe_timeout, netio.dns_resolve(server, DNS_NAME)).await;
    match r.and_then(|r| faults.ok("recorder dns lookup", r)) {
        Some(addrs) if !addrs.is_empty() => Probe::Answered {
            rtt_ms: ms_since(start),
        },
        _ => Probe::NoAnswer,
    }
}

/// The Wi-Fi connection: `Some(None)` when Windows says there is none,
/// `None` when it could not be read (then the last reading stands).
pub(crate) async fn wifi(
    platform: &dyn Platform,
    faults: &Faults,
    cfg: &RecorderConfig,
) -> Option<Option<WifiConnection>> {
    let r = within(cfg.probe_timeout, platform.wifi_current()).await?;
    faults.ok("recorder wifi reading", r)
}

/// Whether the captive-portal check lands on a sign-in page; false when it
/// does not finish within the probe timeout.
pub(crate) async fn portal(netio: &dyn NetIo, diag: &DiagnoseConfig, cfg: &RecorderConfig) -> bool {
    within(cfg.probe_timeout, portal_matches(netio, diag))
        .await
        .unwrap_or(false)
}

/// Whether `ip` answers a plain ping at least once in `tries`.
async fn answers_echo(
    platform: &dyn Platform,
    ip: Ipv4Addr,
    tries: u32,
    cfg: &RecorderConfig,
) -> bool {
    for _ in 0..tries {
        let r = within(cfg.probe_timeout, platform.ping(ip, cfg.probe_timeout)).await;
        if matches!(r, Some(Ok(Some(_)))) {
            return true;
        }
    }
    false
}

/// The traced route with only the hops that answer a plain ping: a hop that
/// answers the trace (TTL expired) but never an echo would read as down every
/// second, so it is left out (an ISP hop left out makes the verdict "ISP or
/// beyond", never "ISP").
pub(crate) async fn echo_checked(
    platform: &dyn Platform,
    path: RoutePath,
    cfg: &RecorderConfig,
) -> RoutePath {
    const TRIES: u32 = 3;
    let upstream =
        join_all(path.upstream.iter().map(|&hop| async move {
            answers_echo(platform, hop, TRIES, cfg).await.then_some(hop)
        }));
    let isp = async {
        match path.isp {
            Some(hop) if answers_echo(platform, hop, TRIES, cfg).await => Some(hop),
            _ => None,
        }
    };
    let (upstream, isp) = tokio::join!(upstream, isp);
    RoutePath {
        upstream: upstream.into_iter().flatten().collect(),
        isp,
        traced_at: path.traced_at,
    }
}
