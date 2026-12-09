//! The second-by-second judgement of every layer (pure).

use std::collections::BTreeMap;

use super::config::RecorderConfig;
use netlantern_platform::LinkEvent;

use super::model::{Layer, LayerState, LinkKind, Probe, Second};

/// The state of every applicable layer at one second.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Assessment {
    pub at: i64,
    pub states: BTreeMap<Layer, LayerState>,
}

/// How many seconds a duration spans at the configured tick (at least one).
fn ticks(d: std::time::Duration, cfg: &RecorderConfig) -> usize {
    let tick = cfg.tick.as_millis().max(1);
    ((d.as_millis() / tick) as usize).max(1)
}

fn disconnect_event(s: &Second) -> bool {
    s.events.iter().any(|e| {
        matches!(
            e,
            LinkEvent::WifiDisconnected { .. } | LinkEvent::InterfaceDown { .. }
        )
    })
}

/// Judges the LAST second of `window`, looking back through the earlier ones.
pub fn assess(window: &[Second], cfg: &RecorderConfig) -> Assessment {
    let mut states = BTreeMap::new();
    let Some(last) = window.last() else {
        return Assessment { at: 0, states };
    };
    let loss_n = ticks(cfg.loss_window, cfg);

    states.insert(Layer::Link, link_state(last, cfg));
    states.insert(
        Layer::Router,
        probe_state(window, |s| Some(s.router), cfg.router_slow_ms, loss_n, cfg),
    );
    if !last.upstream.is_empty() {
        let hops = last.upstream.len();
        let worst = (0..hops)
            .map(|i| {
                probe_state(
                    window,
                    move |s| s.upstream.get(i).copied(),
                    cfg.router_slow_ms,
                    loss_n,
                    cfg,
                )
            })
            .max_by_key(|st| severity(*st))
            .unwrap_or(LayerState::Unknown);
        states.insert(Layer::Upstream, worst);
    }
    // The ISP hop applies once any second in the look-back has probed one.
    let isp_known = window
        .iter()
        .rev()
        .take(loss_n)
        .any(|s| s.isp != Probe::NotProbed);
    if isp_known {
        states.insert(
            Layer::Isp,
            probe_state(window, |s| Some(s.isp), cfg.isp_slow_ms, loss_n, cfg),
        );
    }
    states.insert(
        Layer::Internet,
        probe_state(
            window,
            |s| Some(s.internet),
            cfg.internet_slow_ms,
            loss_n,
            cfg,
        ),
    );
    states.insert(Layer::Dns, dns_state(window, cfg));
    Assessment {
        at: last.at,
        states,
    }
}

fn severity(s: LayerState) -> u8 {
    match s {
        LayerState::Failed => 3,
        LayerState::Degraded => 2,
        LayerState::Ok => 1,
        LayerState::Unknown => 0,
    }
}

fn link_state(last: &Second, cfg: &RecorderConfig) -> LayerState {
    if !last.link.connected || disconnect_event(last) {
        return LayerState::Failed;
    }
    if last.link.kind == LinkKind::Wifi
        && last.link.rssi_dbm.is_some_and(|r| r < cfg.rssi_floor_dbm)
    {
        return LayerState::Degraded;
    }
    LayerState::Ok
}

/// Judges one probe layer. `pick` reads the layer's probe out of a second;
/// `None` (a hop that was not there yet) counts as not probed.
fn probe_state(
    window: &[Second],
    pick: impl Fn(&Second) -> Option<Probe>,
    slow_ms: f64,
    loss_n: usize,
    cfg: &RecorderConfig,
) -> LayerState {
    let probe = |s: &Second| pick(s).unwrap_or(Probe::NotProbed);
    let Some(last) = window.last() else {
        return LayerState::Unknown;
    };
    if probe(last) == Probe::NotProbed {
        return LayerState::Unknown;
    }
    let need = cfg.misses_to_fail.max(1) as usize;
    if window.len() >= need
        && window
            .iter()
            .rev()
            .take(need)
            .all(|s| probe(s) == Probe::NoAnswer)
    {
        return LayerState::Failed;
    }
    let recent = window.iter().rev().take(loss_n).map(probe);
    let (mut lost, mut slow) = (0u32, 0u32);
    for p in recent {
        match p {
            Probe::NoAnswer => lost += 1,
            Probe::Answered { rtt_ms } if rtt_ms > slow_ms => slow += 1,
            _ => {}
        }
    }
    if lost >= cfg.loss_degraded || slow >= cfg.slow_seconds {
        LayerState::Degraded
    } else {
        LayerState::Ok
    }
}

/// DNS is checked every `dns_every`, so the latest check decides, and a single
/// miss is enough.
fn dns_state(window: &[Second], cfg: &RecorderConfig) -> LayerState {
    let n = ticks(cfg.dns_every * 2, cfg);
    match window
        .iter()
        .rev()
        .take(n)
        .map(|s| s.dns)
        .find(|p| *p != Probe::NotProbed)
    {
        Some(Probe::NoAnswer) => LayerState::Failed,
        Some(_) => LayerState::Ok,
        None => LayerState::Unknown,
    }
}

fn is_miss(s: &Second, layer: Layer) -> Option<bool> {
    // `None` means "this second says nothing about the layer" (skip it).
    match layer {
        Layer::Link => Some(!s.link.connected || disconnect_event(s)),
        Layer::Router => Some(s.router == Probe::NoAnswer),
        Layer::Upstream => Some(s.upstream.contains(&Probe::NoAnswer)),
        Layer::Isp => Some(s.isp == Probe::NoAnswer),
        Layer::Internet => Some(s.internet == Probe::NoAnswer),
        Layer::Dns => match s.dns {
            Probe::NotProbed => None,
            p => Some(p == Probe::NoAnswer),
        },
    }
}

/// The `at` of the first second of the run of misses that ends at the last
/// second of `window`, for one layer. `None` when the last second is no miss.
pub(crate) fn first_miss_at(window: &[Second], layer: Layer) -> Option<i64> {
    let mut first = None;
    for s in window.iter().rev() {
        match is_miss(s, layer) {
            Some(true) => first = Some(s.at),
            Some(false) => break,
            None => {}
        }
    }
    first
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recorder::model::{LinkKind, Probe};
    use crate::recorder::testutil::sec;
    use netlantern_platform::{DisconnectReason, LinkEvent};

    fn cfg() -> RecorderConfig {
        RecorderConfig::default()
    }

    fn state(w: &[Second], l: Layer) -> Option<LayerState> {
        assess(w, &cfg()).states.get(&l).copied()
    }

    #[test]
    fn a_single_missed_probe_is_not_a_failure() {
        let mut w: Vec<Second> = (0..10).map(sec).collect();
        w[9].router = Probe::NoAnswer;
        let s = state(&w, Layer::Router);
        assert!(matches!(
            s,
            Some(LayerState::Ok) | Some(LayerState::Degraded)
        ));
        assert_ne!(s, Some(LayerState::Failed));
        // And with a healthy second after it.
        w.push(sec(10));
        assert_eq!(state(&w, Layer::Router), Some(LayerState::Ok));
    }

    #[test]
    fn two_misses_fail_and_backdate_to_the_first() {
        let mut w: Vec<Second> = (0..10).map(sec).collect();
        w[8].router = Probe::NoAnswer;
        w[9].router = Probe::NoAnswer;
        let a = assess(&w, &cfg());
        assert_eq!(a.at, 9000);
        assert_eq!(a.states[&Layer::Router], LayerState::Failed);
        assert_eq!(first_miss_at(&w, Layer::Router), Some(8000));
    }

    #[test]
    fn router_judged_by_arp_when_ping_never_answered() {
        // The runner puts the ARP result in `router`; an answer keeps it Ok.
        let mut w: Vec<Second> = (0..10).map(sec).collect();
        for s in w.iter_mut().skip(5) {
            s.internet = Probe::NoAnswer;
        }
        let a = assess(&w, &cfg());
        assert_eq!(a.states[&Layer::Router], LayerState::Ok);
        assert_eq!(a.states[&Layer::Internet], LayerState::Failed);
    }

    #[test]
    fn disconnect_event_fails_the_link_at_once() {
        let mut w: Vec<Second> = (0..5).map(sec).collect();
        w[4].events.push(LinkEvent::WifiDisconnected {
            at: 4100,
            reason: DisconnectReason::AccessPointWentAway,
            raw_reason: None,
        });
        assert_eq!(state(&w, Layer::Link), Some(LayerState::Failed));
        let mut w: Vec<Second> = (0..5).map(sec).collect();
        w[4].events.push(LinkEvent::InterfaceDown { at: 4100 });
        assert_eq!(state(&w, Layer::Link), Some(LayerState::Failed));
        let mut w: Vec<Second> = (0..5).map(sec).collect();
        w[4].link.connected = false;
        assert_eq!(state(&w, Layer::Link), Some(LayerState::Failed));
    }

    #[test]
    fn weak_signal_degrades_the_link() {
        let mut w: Vec<Second> = (0..5).map(sec).collect();
        w[4].link.rssi_dbm = Some(-85);
        assert_eq!(state(&w, Layer::Link), Some(LayerState::Degraded));
        // On Ethernet a stray RSSI means nothing.
        w[4].link.kind = LinkKind::Ethernet;
        assert_eq!(state(&w, Layer::Link), Some(LayerState::Ok));
    }

    #[test]
    fn slow_internet_for_5_of_10_seconds_degrades() {
        let mut w: Vec<Second> = (0..10).map(sec).collect();
        for s in w.iter_mut().skip(5) {
            s.internet = Probe::Answered { rtt_ms: 400.0 };
        }
        assert_eq!(state(&w, Layer::Internet), Some(LayerState::Degraded));
        // Four slow seconds are not enough.
        let mut w: Vec<Second> = (0..10).map(sec).collect();
        for s in w.iter_mut().skip(6) {
            s.internet = Probe::Answered { rtt_ms: 400.0 };
        }
        assert_eq!(state(&w, Layer::Internet), Some(LayerState::Ok));
    }

    #[test]
    fn not_probed_is_unknown_not_failed() {
        let mut w: Vec<Second> = (0..10).map(sec).collect();
        w[9].router = Probe::NotProbed;
        assert_eq!(state(&w, Layer::Router), Some(LayerState::Unknown));
        let mut w: Vec<Second> = (0..10).map(sec).collect();
        w[8].router = Probe::NoAnswer;
        w[9].router = Probe::NotProbed;
        assert_eq!(state(&w, Layer::Router), Some(LayerState::Unknown));
    }

    #[test]
    fn layers_that_do_not_apply_are_absent() {
        let w: Vec<Second> = (0..10).map(sec).collect();
        let a = assess(&w, &cfg());
        assert!(!a.states.contains_key(&Layer::Upstream));
        assert!(!a.states.contains_key(&Layer::Isp));
        assert!(a.states.contains_key(&Layer::Router));
        assert!(a.states.contains_key(&Layer::Internet));
        let mut w = w;
        w[9].upstream = vec![Probe::Answered { rtt_ms: 5.0 }];
        w[9].isp = Probe::Answered { rtt_ms: 9.0 };
        let a = assess(&w, &cfg());
        assert_eq!(a.states[&Layer::Upstream], LayerState::Ok);
        assert_eq!(a.states[&Layer::Isp], LayerState::Ok);
    }

    #[test]
    fn upstream_is_the_worst_of_its_hops() {
        let mut w: Vec<Second> = (0..10).map(sec).collect();
        for s in w.iter_mut() {
            s.upstream = vec![
                Probe::Answered { rtt_ms: 5.0 },
                Probe::Answered { rtt_ms: 6.0 },
            ];
        }
        w[8].upstream[1] = Probe::NoAnswer;
        w[9].upstream[1] = Probe::NoAnswer;
        assert_eq!(state(&w, Layer::Upstream), Some(LayerState::Failed));
    }

    #[test]
    fn dns_fails_on_a_single_miss() {
        let mut w: Vec<Second> = (0..12).map(sec).collect();
        w[3].dns = Probe::Answered { rtt_ms: 30.0 };
        w[11].dns = Probe::NoAnswer;
        assert_eq!(state(&w, Layer::Dns), Some(LayerState::Failed));
        w[11].dns = Probe::NotProbed;
        assert_eq!(state(&w, Layer::Dns), Some(LayerState::Ok));
    }
}
