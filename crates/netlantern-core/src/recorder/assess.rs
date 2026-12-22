//! The second-by-second judgement of every layer (pure).

use std::collections::{BTreeMap, BTreeSet};

use super::config::{ms, RecorderConfig};
use netlantern_platform::LinkEvent;

use super::model::{Layer, LayerState, LinkKind, Probe, Second};

/// The state of every applicable layer at one second.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Assessment {
    pub at: i64,
    pub states: BTreeMap<Layer, LayerState>,
    /// Layers whose trouble is kept in `states` as evidence but counts as no
    /// fault (see `assess`).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub discounted: BTreeSet<Layer>,
}

impl Assessment {
    /// The layers that count as trouble: failed or degraded, and not
    /// discounted.
    pub fn faults(&self) -> impl Iterator<Item = (Layer, LayerState)> + '_ {
        self.states
            .iter()
            .filter(|(l, s)| {
                matches!(s, LayerState::Failed | LayerState::Degraded)
                    && !self.discounted.contains(l)
            })
            .map(|(l, s)| (*l, *s))
    }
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
        return Assessment {
            at: 0,
            states,
            discounted: BTreeSet::new(),
        };
    };
    let loss_n = ticks(cfg.loss_window, cfg);

    states.insert(Layer::Link, link_state(last, cfg));
    states.insert(
        Layer::Router,
        probe_state(
            window,
            |s| Some(s.router),
            cfg.router_slow_ms,
            loss_n,
            cfg,
            |_| true,
        ),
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
                    |_| true,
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
            probe_state(
                window,
                |s| Some(s.isp),
                cfg.isp_slow_ms,
                loss_n,
                cfg,
                |_| true,
            ),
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
            // Public hosts drop the odd ping while the internet works: a
            // lost ping counts as loss only when a TCP check ran that second
            // and failed too.
            |s| s.internet_tcp,
        ),
    );
    states.insert(Layer::Dns, dns_state(window, cfg));
    let discounted = discounted_hops(window, &states, cfg);
    Assessment {
        at: last.at,
        states,
        discounted,
    }
}

/// The ISP and upstream hops whose trouble is no fault. An outage means the
/// internet is unusable, so a hop that stops answering pings (or loses or
/// slows replies) while the internet still answers is not one: edge routers
/// rate-limit ICMP to themselves, and a VPN or a changed modem can leave a
/// stale hop. A hop's failure counts only once the internet stops answering
/// too, and only if the internet did not go on answering for longer than the
/// timing tolerance after the hop went quiet (then the hop was quiet before
/// the outage, and says nothing about it). A hop's degradation counts while
/// the internet is degraded or down.
fn discounted_hops(
    window: &[Second],
    states: &BTreeMap<Layer, LayerState>,
    cfg: &RecorderConfig,
) -> BTreeSet<Layer> {
    let internet = states.get(&Layer::Internet).copied();
    let answers = matches!(internet, Some(LayerState::Ok | LayerState::Degraded));
    let tolerance = ms(cfg.tolerance);
    [Layer::Upstream, Layer::Isp]
        .into_iter()
        .filter(|layer| match states.get(layer) {
            Some(LayerState::Failed) => {
                answers || internet_answered_during_misses(window, *layer, tolerance)
            }
            Some(LayerState::Degraded) => internet == Some(LayerState::Ok),
            _ => false,
        })
        .collect()
}

/// Whether the internet answered during `layer`'s run of misses that ends at
/// the last second, more than `tolerance_ms` after the run began.
fn internet_answered_during_misses(window: &[Second], layer: Layer, tolerance_ms: i64) -> bool {
    let Some(from) = first_miss_at(window, layer) else {
        return false;
    };
    window.iter().rev().take_while(|s| s.at >= from).any(|s| {
        s.at > from.saturating_add(tolerance_ms) && matches!(s.internet, Probe::Answered { .. })
    })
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
/// `None` (a hop that was not there yet) counts as not probed. A miss counts
/// towards the loss threshold only in seconds `counts_loss` accepts; misses in
/// a row fail the layer whatever it says.
fn probe_state(
    window: &[Second],
    pick: impl Fn(&Second) -> Option<Probe>,
    slow_ms: f64,
    loss_n: usize,
    cfg: &RecorderConfig,
    counts_loss: impl Fn(&Second) -> bool,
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
    let (mut lost, mut slow) = (0u32, 0u32);
    for s in window.iter().rev().take(loss_n) {
        match probe(s) {
            Probe::NoAnswer if counts_loss(s) => lost += 1,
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

/// DNS is checked every `dns_every`, and again on the next tick after a miss
/// (the runner sees to that). Like the pinged layers it fails only on
/// `misses_to_fail` missed checks in a row: one slow answer (a cold cache, a
/// busy resolver) is no outage.
fn dns_state(window: &[Second], cfg: &RecorderConfig) -> LayerState {
    let n = ticks(cfg.dns_every * 2, cfg);
    let need = cfg.misses_to_fail.max(1) as usize;
    let checks: Vec<Probe> = window
        .iter()
        .rev()
        .take(n)
        .map(|s| s.dns)
        .filter(|p| *p != Probe::NotProbed)
        .take(need)
        .collect();
    if checks.is_empty() {
        LayerState::Unknown
    } else if checks.len() == need && checks.iter().all(|p| *p == Probe::NoAnswer) {
        LayerState::Failed
    } else {
        LayerState::Ok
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

/// Where a degraded probe layer's trouble began: the `at` of the first
/// second, within the loss window ending at the last second of `window`,
/// where the layer's probe missed or answered slower than its threshold.
/// `None` for the link and DNS, which are not judged by the loss window, and
/// when no such second is found.
pub(crate) fn first_degraded_at(
    window: &[Second],
    layer: Layer,
    cfg: &RecorderConfig,
) -> Option<i64> {
    let bad = |p: &Probe, slow_ms: f64| match p {
        Probe::NoAnswer => true,
        Probe::Answered { rtt_ms } => *rtt_ms > slow_ms,
        Probe::NotProbed => false,
    };
    // As in the tracker's raw faults: a hop past the router that misses or
    // slows while the internet answers in time is no evidence (edge routers
    // rate-limit ICMP to themselves), so it cannot date a degradation.
    let hops_count = |s: &Second| !matches!(s.internet, Probe::Answered { rtt_ms } if rtt_ms <= cfg.internet_slow_ms);
    let troubled = |s: &Second| match layer {
        Layer::Router => bad(&s.router, cfg.router_slow_ms),
        Layer::Upstream => hops_count(s) && s.upstream.iter().any(|p| bad(p, cfg.router_slow_ms)),
        Layer::Isp => hops_count(s) && bad(&s.isp, cfg.isp_slow_ms),
        Layer::Internet => bad(&s.internet, cfg.internet_slow_ms),
        Layer::Link | Layer::Dns => false,
    };
    window
        .iter()
        .rev()
        .take(ticks(cfg.loss_window, cfg))
        .filter(|s| troubled(s))
        .map(|s| s.at)
        .min()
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

    /// Public internet hosts drop the odd ping while the internet works: a
    /// lost ping counts as loss only when a TCP check ran that second and
    /// failed too.
    #[test]
    fn an_internet_ping_miss_counts_as_loss_only_when_tcp_also_failed() {
        let mut w: Vec<Second> = (0..10).map(sec).collect();
        w[3].internet = Probe::NoAnswer;
        w[7].internet = Probe::NoAnswer;
        assert_eq!(state(&w, Layer::Internet), Some(LayerState::Ok));
        w[3].internet_tcp = true;
        w[7].internet_tcp = true;
        assert_eq!(state(&w, Layer::Internet), Some(LayerState::Degraded));
        // Two misses in a row still fail it, whatever was tried.
        let mut w: Vec<Second> = (0..10).map(sec).collect();
        w[8].internet = Probe::NoAnswer;
        w[9].internet = Probe::NoAnswer;
        assert_eq!(state(&w, Layer::Internet), Some(LayerState::Failed));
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

    /// Seconds `0..n` with an ISP hop and one upstream hop answering.
    fn with_hops(n: i64) -> Vec<Second> {
        (0..n)
            .map(|i| {
                let mut s = sec(i);
                s.isp = Probe::Answered { rtt_ms: 9.0 };
                s.upstream = vec![Probe::Answered { rtt_ms: 4.0 }];
                s
            })
            .collect()
    }

    #[test]
    fn a_silent_hop_while_the_internet_answers_is_discounted_but_kept() {
        let mut w = with_hops(10);
        for s in w.iter_mut().skip(7) {
            s.isp = Probe::NoAnswer;
            s.upstream = vec![Probe::NoAnswer];
        }
        let a = assess(&w, &cfg());
        // Still visible as evidence...
        assert_eq!(a.states[&Layer::Isp], LayerState::Failed);
        assert_eq!(a.states[&Layer::Upstream], LayerState::Failed);
        // ...but no fault.
        assert!(a.discounted.contains(&Layer::Isp));
        assert!(a.discounted.contains(&Layer::Upstream));
        assert_eq!(a.faults().count(), 0);
        // A hop that only loses some replies is no fault either.
        let mut w = with_hops(10);
        w[5].isp = Probe::NoAnswer;
        w[8].isp = Probe::NoAnswer;
        let a = assess(&w, &cfg());
        assert_eq!(a.states[&Layer::Isp], LayerState::Degraded);
        assert_eq!(a.faults().count(), 0);
    }

    #[test]
    fn a_silent_hop_counts_once_the_internet_fails_with_it() {
        let mut w = with_hops(12);
        for s in w.iter_mut().skip(9) {
            s.isp = Probe::NoAnswer;
            s.internet = Probe::NoAnswer;
        }
        let a = assess(&w, &cfg());
        assert!(a.discounted.is_empty());
        let faults: Vec<Layer> = a.faults().map(|(l, _)| l).collect();
        assert_eq!(faults, vec![Layer::Isp, Layer::Internet]);
    }

    #[test]
    fn a_hop_silent_well_before_the_internet_failed_does_not_count() {
        // The hop went quiet at 2 s (a VPN came up, say); the internet only
        // fails from 8 s. The old silence is not an ISP fault.
        let mut w = with_hops(12);
        for s in w.iter_mut().skip(2) {
            s.isp = Probe::NoAnswer;
        }
        for s in w.iter_mut().skip(8) {
            s.internet = Probe::NoAnswer;
        }
        let a = assess(&w, &cfg());
        assert_eq!(a.states[&Layer::Isp], LayerState::Failed);
        assert!(a.discounted.contains(&Layer::Isp));
        let faults: Vec<Layer> = a.faults().map(|(l, _)| l).collect();
        assert_eq!(faults, vec![Layer::Internet]);
    }

    #[test]
    fn dns_fails_on_two_misses_in_a_row_not_one() {
        let mut w: Vec<Second> = (0..12).map(sec).collect();
        w[1].dns = Probe::Answered { rtt_ms: 30.0 };
        // One slow (missed) answer is no failure.
        w[11].dns = Probe::NoAnswer;
        assert_eq!(state(&w, Layer::Dns), Some(LayerState::Ok));
        // The next lookup, a tick later, misses too: failed.
        w.push(sec(12));
        w[12].dns = Probe::NoAnswer;
        assert_eq!(state(&w, Layer::Dns), Some(LayerState::Failed));
        assert_eq!(first_miss_at(&w, Layer::Dns), Some(11_000));
        // An answer after the miss instead: fine.
        w[12].dns = Probe::Answered { rtt_ms: 30.0 };
        assert_eq!(state(&w, Layer::Dns), Some(LayerState::Ok));
        // Nothing checked yet: unknown.
        let w: Vec<Second> = (0..12).map(sec).collect();
        assert_eq!(state(&w, Layer::Dns), Some(LayerState::Unknown));
    }
}
