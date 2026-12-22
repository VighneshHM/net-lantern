//! The verdict: which layer failed first, and how sure we are (pure).

use std::collections::BTreeMap;

use netlantern_platform::{DisconnectReason, LinkEvent};

use super::assess::{assess, first_degraded_at, first_miss_at, Assessment};
use super::config::{ms, RecorderConfig};
use super::evidence::lines;
use super::model::{
    Confidence, Culprit, EpisodeKind, Layer, LayerState, LinkKind, Missing, Probe, Second,
    SubCause, Verdict,
};

/// One finished episode, as the tracker hands it over: its seconds (context
/// before the start through the recovery), whether a clock gap cut it,
/// whether the route has a known ISP hop, and whether it was closed before it
/// recovered (the network stayed gone for `disconnected_hold`).
#[derive(Clone, Copy, Debug)]
pub struct EpisodeInput<'a> {
    pub seconds: &'a [Second],
    /// When the episode started; `seconds` also hold the context before it.
    pub started_at: i64,
    pub cut_by_gap: bool,
    pub isp_hop_known: bool,
    pub still_down: bool,
}

/// The per-second assessment of an episode, and the time each layer first
/// failed (outage) or first degraded (degradation).
pub(crate) struct Analysis<'a> {
    /// The real seconds, in order; long-episode marker seconds are left out.
    pub seconds: Vec<&'a Second>,
    /// One assessment per entry of `seconds`.
    pub assessments: Vec<Assessment>,
    pub kind: EpisodeKind,
    /// `f[layer]` for an outage, `d[layer]` for a degradation.
    pub times: BTreeMap<Layer, i64>,
    pub tolerance_ms: i64,
    pub rssi_floor_dbm: i32,
}

impl Analysis<'_> {
    /// The latest real second at or before `at` (the first one if none).
    pub fn second_at(&self, at: i64) -> Option<&Second> {
        self.seconds
            .iter()
            .rev()
            .find(|s| s.at <= at)
            .or(self.seconds.first())
            .copied()
    }

    /// The assessment of the latest real second at or before `at`.
    pub fn assessment_at(&self, at: i64) -> Option<&Assessment> {
        self.assessments.iter().rev().find(|a| a.at <= at)
    }

    /// Whether `layer` applied in any second of the episode.
    pub fn has_layer(&self, layer: Layer) -> bool {
        self.assessments
            .iter()
            .any(|a| a.states.contains_key(&layer))
    }

    /// The earliest failure (or degradation) time of any layer.
    pub fn start(&self) -> Option<i64> {
        self.times.values().min().copied()
    }

    /// Whether `at` lies in the episode proper (from its start, less the
    /// timing tolerance, onward) rather than in the context before it. With
    /// no start, every second counts.
    pub fn in_episode(&self, at: i64) -> bool {
        self.start().is_none_or(|t| at >= t - self.tolerance_ms)
    }
}

/// The marker second a long episode leaves where its middle was dropped
/// (see `tracker.rs`): exactly 1 ms after the last kept head second, with the
/// same link, nothing probed and nothing happened. It is no evidence of
/// anything. A real idle second sits on the tick grid, so it is never taken
/// for one.
fn is_marker(prev: Option<&Second>, s: &Second) -> bool {
    prev.is_some_and(|p| s.at == p.at + 1 && s.link == p.link)
        && s.router == Probe::NotProbed
        && s.upstream.is_empty()
        && s.isp == Probe::NotProbed
        && s.internet == Probe::NotProbed
        && s.dns == Probe::NotProbed
        && s.events.is_empty()
        && s.portal.is_none()
}

/// The episode's seconds split at its marker seconds, which are left out.
fn runs(seconds: &[Second]) -> Vec<&[Second]> {
    let mut out = vec![];
    let mut from = 0;
    for i in 0..seconds.len() {
        let prev = i.checked_sub(1).map(|j| &seconds[j]);
        if is_marker(prev, &seconds[i]) {
            out.push(&seconds[from..i]);
            from = i + 1;
        }
    }
    out.push(&seconds[from..]);
    out
}

/// Assesses every real second. Markers split the episode into runs that are
/// assessed on their own, so no look-back reaches across a dropped middle.
pub(crate) fn analyse<'a>(input: &EpisodeInput<'a>, cfg: &RecorderConfig) -> Analysis<'a> {
    let mut seconds = vec![];
    let mut assessments = vec![];
    let mut failed: BTreeMap<Layer, i64> = BTreeMap::new();
    let mut degraded: BTreeMap<Layer, i64> = BTreeMap::new();
    for run in runs(input.seconds) {
        for i in 0..run.len() {
            let window = &run[..=i];
            let a = assess(window, cfg);
            for (layer, state) in a.faults() {
                // A weak signal is context from before the start too (it
                // opens no episode). Any other fault before the start belongs
                // to the episode before this one, and nothing is backdated
                // into it.
                let context = state == LayerState::Degraded && layer == Layer::Link;
                if !context && a.at < input.started_at {
                    continue;
                }
                let floor = if context { i64::MIN } else { input.started_at };
                match state {
                    LayerState::Failed => {
                        // Backdated to the first miss of the run that failed it.
                        let t = first_miss_at(window, layer).unwrap_or(a.at);
                        failed.entry(layer).or_insert(t.max(floor));
                    }
                    LayerState::Degraded => {
                        // Backdated to the first slow or missed probe the
                        // loss window counted.
                        let t = first_degraded_at(window, layer, cfg).unwrap_or(a.at);
                        degraded.entry(layer).or_insert(t.max(floor));
                    }
                    _ => {}
                }
            }
            seconds.push(&run[i]);
            assessments.push(a);
        }
    }
    let (kind, times) = if failed.is_empty() {
        (EpisodeKind::Degradation, degraded)
    } else {
        (EpisodeKind::Outage, failed)
    };
    Analysis {
        seconds,
        assessments,
        kind,
        times,
        tolerance_ms: ms(cfg.tolerance),
        rssi_floor_dbm: cfg.rssi_floor_dbm,
    }
}

/// Decides the episode's kind and verdict (spec 5.1): the lowest layer that
/// failed (or degraded) first, within the timing tolerance, is the culprit.
pub fn judge(input: &EpisodeInput<'_>, cfg: &RecorderConfig) -> (EpisodeKind, Verdict) {
    let analysis = analyse(input, cfg);
    let mut verdict = decide(input, &analysis);
    verdict.evidence = lines(input, &analysis, &verdict);
    (analysis.kind, verdict)
}

fn verdict(culprit: Culprit, confidence: Confidence, missing: Vec<Missing>) -> Verdict {
    Verdict {
        culprit,
        sub_cause: None,
        confidence,
        missing,
        evidence: vec![],
    }
}

/// The layer a culprit names, if it names one.
pub(crate) fn culprit_layer(c: Culprit) -> Option<Layer> {
    match c {
        Culprit::WifiConnection | Culprit::Adapter => Some(Layer::Link),
        Culprit::Router => Some(Layer::Router),
        Culprit::ModemOrUpstream => Some(Layer::Upstream),
        Culprit::Isp => Some(Layer::Isp),
        Culprit::InternetBeyond | Culprit::WiderInternet => Some(Layer::Internet),
        Culprit::Dns => Some(Layer::Dns),
        Culprit::SignInPage | Culprit::NotSure => None,
    }
}

fn decide(input: &EpisodeInput<'_>, a: &Analysis<'_>) -> Verdict {
    if input.cut_by_gap {
        return verdict(Culprit::NotSure, Confidence::Medium, vec![Missing::Asleep]);
    }
    if a.seconds
        .iter()
        .any(|s| a.in_episode(s.at) && s.portal == Some(true))
    {
        return verdict(Culprit::SignInPage, Confidence::High, vec![]);
    }
    // The lowest layer that failed at or before the moment the layers above
    // it failed, within the tolerance. A lower layer that failed later (the
    // router going down during an ISP outage, say) is most likely a second
    // fault, not the cause. The top layer always qualifies.
    let culprit = a.times.iter().find(|(layer, t)| {
        let higher = a.times.range(**layer..).skip(1).map(|(_, h)| *h).min();
        higher.is_none_or(|h| **t <= h + a.tolerance_ms)
    });
    let Some((&lowest, &t)) = culprit else {
        // Nothing crossed a threshold: nothing to name.
        return verdict(Culprit::NotSure, Confidence::Medium, vec![]);
    };

    let mut v = verdict(Culprit::NotSure, Confidence::High, vec![]);
    // But a lower layer failing later could also be the same fault seen late
    // (a router whose LAN side stops answering after its WAN side died, or a
    // Wi-Fi disconnect reported after pings stopped): the call is less sure.
    if a.times.keys().any(|l| *l < lowest) {
        v.confidence = Confidence::Medium;
        v.missing.push(Missing::MixedEvidence);
    }
    match lowest {
        Layer::Link => link_culprit(a, t, &mut v),
        // A roam that lost traffic is the Wi-Fi connection (spec 5.1), though
        // the link itself never went down.
        Layer::Router if a.kind == EpisodeKind::Outage && roamed_near(a, t) => {
            v.culprit = Culprit::WifiConnection;
        }
        Layer::Router => v.culprit = Culprit::Router,
        Layer::Upstream => v.culprit = Culprit::ModemOrUpstream,
        Layer::Isp => v.culprit = Culprit::Isp,
        Layer::Internet => {
            let isp_ok = a
                .assessment_at(t)
                .and_then(|x| x.states.get(&Layer::Isp))
                .is_some_and(|s| *s == LayerState::Ok);
            if input.isp_hop_known && isp_ok {
                v.culprit = Culprit::WiderInternet;
            } else {
                // No ISP hop, or one that can't be seen answering: the ISP and
                // the wider internet can't be told apart.
                v.culprit = Culprit::InternetBeyond;
                v.confidence = Confidence::Medium;
            }
        }
        Layer::Dns => v.culprit = Culprit::Dns,
    }

    // A router or hop below the culprit that also missed pings as it failed
    // (too few in a row to fail it) is no proof that it kept working: a blip
    // where the router misses too is no clear case against the ISP.
    // A hop already ignoring pings while traffic passed (discounted) says
    // nothing either way, and DNS failing while pings pass leaves them out.
    let discounted = |l: &Layer| a.assessment_at(t).is_some_and(|x| x.discounted.contains(l));
    if lowest <= Layer::Internet
        && !v.missing.contains(&Missing::MixedEvidence)
        && PING_LAYERS
            .iter()
            .any(|l| *l < lowest && !discounted(l) && missed_near(a, *l, t))
    {
        v.confidence = Confidence::Medium;
        v.missing.push(Missing::LowerLayerMissed);
    }

    // Layers at or below the culprit that went unprobed for more than 20%
    // of the episode (not its context before) lower the confidence.
    let episode: Vec<&Assessment> = a
        .assessments
        .iter()
        .filter(|x| a.in_episode(x.at))
        .collect();
    let total = episode.len();
    for layer in [
        Layer::Link,
        Layer::Router,
        Layer::Upstream,
        Layer::Isp,
        Layer::Internet,
        Layer::Dns,
    ]
    .into_iter()
    .filter(|l| *l <= lowest)
    {
        let unknown = episode
            .iter()
            .filter(|x| x.states.get(&layer) == Some(&LayerState::Unknown))
            .count();
        if unknown * 5 > total {
            v.confidence = Confidence::Medium;
            v.missing.push(Missing::ProbesMissing(layer));
        }
    }
    v
}

/// The pinged layers between this PC's link and the internet.
const PING_LAYERS: [Layer; 3] = [Layer::Router, Layer::Upstream, Layer::Isp];

/// Whether `layer` (a pinged layer) went unanswered within the timing
/// tolerance of `t`.
pub(crate) fn missed_near(a: &Analysis<'_>, layer: Layer, t: i64) -> bool {
    a.seconds
        .iter()
        .filter(|s| (s.at - t).abs() <= a.tolerance_ms)
        .any(|s| match layer {
            Layer::Router => s.router == Probe::NoAnswer,
            Layer::Upstream => s.upstream.contains(&Probe::NoAnswer),
            Layer::Isp => s.isp == Probe::NoAnswer,
            _ => false,
        })
}

fn is_wifi_event(e: &LinkEvent) -> bool {
    matches!(
        e,
        LinkEvent::WifiDisconnected { .. }
            | LinkEvent::WifiConnected { .. }
            | LinkEvent::WifiRoamed { .. }
    )
}

/// Whether this PC roamed to another access point within the timing
/// tolerance of `t`.
pub(crate) fn roamed_near(a: &Analysis<'_>, t: i64) -> bool {
    a.seconds
        .iter()
        .filter(|s| (s.at - t).abs() <= a.tolerance_ms)
        .flat_map(|s| s.events.iter())
        .any(|e| matches!(e, LinkEvent::WifiRoamed { .. }))
}

/// The link failed (or degraded) first, at `t`: this PC's adapter, or the
/// Wi-Fi connection with a sub-cause from the disconnect reason.
fn link_culprit(a: &Analysis<'_>, t: i64, v: &mut Verdict) {
    let from = t - a.tolerance_ms;
    let events: Vec<&LinkEvent> = a
        .seconds
        .iter()
        .filter(|s| s.at >= from)
        .flat_map(|s| s.events.iter())
        .collect();
    let ethernet = a
        .second_at(t)
        .is_some_and(|s| s.link.kind == LinkKind::Ethernet);
    let adapter_event = events.iter().any(|e| {
        matches!(
            e,
            LinkEvent::InterfaceDown { .. } | LinkEvent::AddressChanged { .. }
        )
    });
    let wifi_event = events.iter().any(|e| is_wifi_event(e));
    if ethernet || (adapter_event && !wifi_event) {
        v.culprit = Culprit::Adapter;
        return;
    }
    v.culprit = Culprit::WifiConnection;
    if a.kind == EpisodeKind::Degradation {
        // A weak signal, not a disconnect.
        return;
    }
    v.sub_cause = events
        .iter()
        .find_map(|e| match e {
            LinkEvent::WifiDisconnected { reason, .. } => Some(match reason {
                DisconnectReason::AccessPointWentAway => Some(SubCause::AccessPointWentAway),
                DisconnectReason::ThisPcDisconnected => Some(SubCause::ThisPcDisconnected),
                DisconnectReason::Unknown => None,
            }),
            _ => None,
        })
        .flatten();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recorder::evidence::evidence_lines;
    use crate::recorder::model::{Confidence, Culprit, Layer, LinkKind, Missing, Probe, SubCause};
    use crate::recorder::testutil::sec;
    use netlantern_platform::{DisconnectReason, LinkEvent};

    /// `n` copies of a token, space separated.
    fn r(tok: &str, n: usize) -> String {
        vec![tok; n].join(" ")
    }

    /// Builds seconds `0..n` from per-layer token strings. Probe tokens: `ok`,
    /// `miss`, `slow`, `none`; link tokens: `up`, `down`, `weak`. `upstream`
    /// is one private hop. Unlisted layers keep the healthy defaults of `sec`.
    fn secs(spec: &[(&str, &str)]) -> Vec<Second> {
        let rows: Vec<(&str, Vec<&str>)> = spec
            .iter()
            .map(|(l, s)| (*l, s.split_whitespace().collect()))
            .collect();
        let n = rows.iter().map(|(_, t)| t.len()).max().unwrap_or(0);
        (0..n)
            .map(|i| {
                let mut s = sec(i as i64);
                for (layer, toks) in &rows {
                    let Some(tok) = toks.get(i) else { continue };
                    let slow = match *layer {
                        "router" | "upstream" => 150.0,
                        "isp" => 200.0,
                        _ => 400.0,
                    };
                    let probe = match *tok {
                        "ok" => Probe::Answered { rtt_ms: 10.0 },
                        // "lost": a ping miss with TCP failing too.
                        "miss" | "lost" => Probe::NoAnswer,
                        "slow" => Probe::Answered { rtt_ms: slow },
                        _ => Probe::NotProbed,
                    };
                    match *layer {
                        "link" => match *tok {
                            "down" => s.link.connected = false,
                            "weak" => s.link.rssi_dbm = Some(-85),
                            _ => {}
                        },
                        "router" => s.router = probe,
                        "upstream" => s.upstream = vec![probe],
                        "isp" => s.isp = probe,
                        "internet" => {
                            s.internet = probe;
                            s.internet_tcp = *tok == "lost";
                        }
                        "dns" => s.dns = probe,
                        other => panic!("unknown layer {other}"),
                    }
                }
                s
            })
            .collect()
    }

    fn run(seconds: &[Second], isp_hop_known: bool) -> (EpisodeKind, Verdict) {
        let input = EpisodeInput {
            seconds,
            started_at: 0,
            cut_by_gap: false,
            isp_hop_known,
            still_down: false,
        };
        judge(&input, &RecorderConfig::default())
    }

    fn texts(v: &Verdict) -> Vec<String> {
        v.evidence.iter().map(|e| e.text.clone()).collect()
    }

    fn never_your_pc(v: &Verdict) {
        for t in texts(v) {
            assert!(!t.to_lowercase().contains("your pc"), "blames the PC: {t}");
        }
    }

    /// Ten good seconds, five missed, one good (the recovery).
    fn down5() -> String {
        format!("{} {} ok", r("ok", 10), r("miss", 5))
    }

    #[test]
    fn router_down_while_wifi_connected_is_router() {
        let s = secs(&[("router", &down5()), ("internet", &down5())]);
        let (kind, v) = run(&s, false);
        assert_eq!(kind, EpisodeKind::Outage);
        assert_eq!(v.culprit, Culprit::Router);
        assert_eq!(v.confidence, Confidence::High);
        assert!(v.missing.is_empty());
        let t = texts(&v);
        assert_eq!(t[0], "The router stopped answering.");
        assert_eq!(v.evidence[0].at, 10_000);
        assert_eq!(v.evidence[0].layer, Some(Layer::Router));
        assert!(
            t.iter()
                .any(|x| x
                    == "This PC stayed connected to Wi-Fi with a good signal (\u{2212}50 dBm).")
        );
        let last = v.evidence.last().unwrap();
        assert_eq!(last.text, "Everything answered again after 5 s.");
        assert_eq!(last.at, 15_000);
        never_your_pc(&v);
    }

    #[test]
    fn ap_reboot_seen_as_wifi_drop_says_access_point_went_away() {
        let mut s = secs(&[
            ("link", &format!("{} {} up", r("up", 10), r("down", 5))),
            ("router", &down5()),
            ("internet", &down5()),
        ]);
        s[10].events.push(LinkEvent::WifiDisconnected {
            at: 10_100,
            reason: DisconnectReason::AccessPointWentAway,
            raw_reason: None,
        });
        let (kind, v) = run(&s, false);
        assert_eq!(kind, EpisodeKind::Outage);
        assert_eq!(v.culprit, Culprit::WifiConnection);
        assert_eq!(v.sub_cause, Some(SubCause::AccessPointWentAway));
        assert_eq!(v.confidence, Confidence::High);
        assert!(texts(&v)[0].starts_with("The Wi-Fi connection dropped"));
        never_your_pc(&v);
    }

    #[test]
    fn unknown_disconnect_reason_has_no_sub_cause_and_stays_neutral() {
        let mut s = secs(&[
            ("link", &format!("{} {} up", r("up", 10), r("down", 5))),
            ("router", &down5()),
        ]);
        s[10].events.push(LinkEvent::WifiDisconnected {
            at: 10_100,
            reason: DisconnectReason::Unknown,
            raw_reason: None,
        });
        let (_, v) = run(&s, false);
        assert_eq!(v.culprit, Culprit::WifiConnection);
        assert_eq!(v.sub_cause, None);
        assert_eq!(texts(&v)[0], "The Wi-Fi connection dropped.");
        never_your_pc(&v);
        for t in texts(&v) {
            assert!(!t.contains("This PC disconnected"), "{t}");
        }
    }

    #[test]
    fn pc_side_disconnect_says_this_pc() {
        let mut s = secs(&[
            ("link", &format!("{} {} up", r("up", 10), r("down", 5))),
            ("router", &down5()),
            ("internet", &down5()),
        ]);
        s[10].events.push(LinkEvent::WifiDisconnected {
            at: 10_050,
            reason: DisconnectReason::ThisPcDisconnected,
            raw_reason: Some(1),
        });
        let (_, v) = run(&s, false);
        assert_eq!(v.culprit, Culprit::WifiConnection);
        assert_eq!(v.sub_cause, Some(SubCause::ThisPcDisconnected));
        assert!(texts(&v)[0].contains("This PC disconnected"));
    }

    #[test]
    fn isp_hop_fails_first_is_isp() {
        let s = secs(&[("isp", &down5()), ("internet", &down5())]);
        let (_, v) = run(&s, true);
        assert_eq!(v.culprit, Culprit::Isp);
        assert_eq!(v.confidence, Confidence::High);
        let t = texts(&v);
        assert!(
            t.contains(&"The router kept answering.".to_string()),
            "{t:?}"
        );
    }

    #[test]
    fn a_hop_silent_long_before_the_internet_failed_is_never_isp() {
        // The ISP hop went quiet at 3 s (a VPN came up); the internet only
        // failed from 10 s.
        let isp = format!("{} {}", r("ok", 3), r("miss", 13));
        let s = secs(&[("isp", &isp), ("internet", &down5())]);
        let (kind, v) = run(&s, true);
        assert_eq!(kind, EpisodeKind::Outage);
        assert_ne!(v.culprit, Culprit::Isp);
        assert_eq!(v.culprit, Culprit::InternetBeyond);
        assert_eq!(v.confidence, Confidence::Medium);
        assert_eq!(v.evidence[0].at, 10_000);
    }

    #[test]
    fn dns_failing_beside_a_silent_isp_hop_is_dns_without_a_false_isp_line() {
        let isp = format!("{} {}", r("ok", 5), r("miss", 13));
        let dns = format!("none ok {} miss miss {} ok", r("none", 8), r("none", 3));
        let s = secs(&[("isp", &isp), ("dns", &dns)]);
        let (kind, v) = run(&s, true);
        assert_eq!(kind, EpisodeKind::Outage);
        assert_eq!(v.culprit, Culprit::Dns);
        let t = texts(&v);
        assert!(!t.contains(&ISP_KEPT.to_string()), "{t:?}");
        assert!(t.contains(
            &"The ISP's first hop didn't answer test pings reliably, though traffic still passed."
                .to_string()
        ));
    }

    #[test]
    fn private_hop_fails_is_modem_or_upstream_never_isp() {
        let s = secs(&[
            ("upstream", &down5()),
            ("isp", &down5()),
            ("internet", &down5()),
        ]);
        let (_, v) = run(&s, true);
        assert_eq!(v.culprit, Culprit::ModemOrUpstream);
        assert_ne!(v.culprit, Culprit::Isp);
    }

    #[test]
    fn no_isp_hop_gives_internet_beyond_never_isp() {
        let s = secs(&[("internet", &down5())]);
        let (kind, v) = run(&s, false);
        assert_eq!(kind, EpisodeKind::Outage);
        assert_eq!(v.culprit, Culprit::InternetBeyond);
        assert_ne!(v.culprit, Culprit::Isp);
        assert_eq!(v.confidence, Confidence::Medium);
        assert!(texts(&v).contains(
            &"No equipment past your router answers test pings on this line, so the ISP and the wider internet can't be told apart."
                .to_string()
        ));
    }

    #[test]
    fn internet_fails_with_isp_ok_is_wider_internet() {
        let s = secs(&[("isp", &r("ok", 16)), ("internet", &down5())]);
        let (_, v) = run(&s, true);
        assert_eq!(v.culprit, Culprit::WiderInternet);
        assert_eq!(v.confidence, Confidence::High);
        assert!(texts(&v).contains(&"The ISP's first hop kept answering.".to_string()));
    }

    #[test]
    fn dns_only_is_dns() {
        let dns = format!("none ok {} miss miss {} ok", r("none", 9), r("none", 2));
        let s = secs(&[("dns", &dns)]);
        let (kind, v) = run(&s, false);
        assert_eq!(kind, EpisodeKind::Outage);
        assert_eq!(v.culprit, Culprit::Dns);
        assert_eq!(v.confidence, Confidence::High);
        assert_eq!(v.evidence[0].at, 11_000);
    }

    #[test]
    fn portal_is_sign_in_page() {
        let mut s = secs(&[("internet", &down5())]);
        s[12].portal = Some(true);
        let (_, v) = run(&s, false);
        assert_eq!(v.culprit, Culprit::SignInPage);
        assert_eq!(v.confidence, Confidence::High);
        assert!(!v.evidence.is_empty());
    }

    #[test]
    fn gap_is_not_sure_asleep() {
        let s = secs(&[("router", &format!("{} {}", r("ok", 10), r("miss", 5)))]);
        let input = EpisodeInput {
            seconds: &s,
            started_at: 0,
            cut_by_gap: true,
            isp_hop_known: false,
            still_down: false,
        };
        let (_, v) = judge(&input, &RecorderConfig::default());
        assert_eq!(v.culprit, Culprit::NotSure);
        assert_eq!(v.missing, vec![Missing::Asleep]);
        assert!(!v.evidence.is_empty());
    }

    #[test]
    fn a_lower_layer_failing_long_after_a_higher_one_is_not_the_culprit() {
        // The internet fails at 10 s; the router only at 20 s, while the
        // internet is still down. The router failed after the layers above
        // it, so the internet's failure is the one to name, as mixed evidence.
        let s = secs(&[
            ("internet", &format!("{} {} ok", r("ok", 10), r("miss", 15))),
            ("router", &format!("{} {} ok", r("ok", 20), r("miss", 5))),
        ]);
        let (kind, v) = run(&s, false);
        assert_eq!(kind, EpisodeKind::Outage);
        assert_eq!(v.culprit, Culprit::InternetBeyond);
        assert_eq!(v.confidence, Confidence::Medium);
        assert_eq!(v.missing, vec![Missing::MixedEvidence]);
    }

    #[test]
    fn a_roam_that_lost_traffic_is_the_wifi_connection() {
        // The lab's roam-lost-traffic: this PC roams to another access point
        // at 50 s and nothing answers for 3 s, while Wi-Fi stays connected.
        let down = format!("{} {} {}", r("ok", 50), r("miss", 3), r("ok", 5));
        let mut s = secs(&[("router", &down), ("isp", &down), ("internet", &down)]);
        s[50].events.push(LinkEvent::WifiRoamed {
            at: 50_100,
            from: None,
            to: None,
        });
        let (kind, v) = run(&s, true);
        assert_eq!(kind, EpisodeKind::Outage);
        assert_eq!(v.culprit, Culprit::WifiConnection);
        assert_eq!(v.sub_cause, None);
        assert_eq!(v.evidence[0].at, 50_000);
        assert_eq!(
            texts(&v)[0],
            "The Wi-Fi connection moved to another access point and traffic stopped."
        );
        never_your_pc(&v);
        // The same loss with no roam is the router.
        let s = secs(&[("router", &down), ("isp", &down), ("internet", &down)]);
        assert_eq!(run(&s, true).1.culprit, Culprit::Router);
    }

    #[test]
    fn the_isp_failing_before_the_router_is_isp() {
        // The lab's isp-then-router: the ISP hop and the internet stop
        // answering at 50 s, the router only at 60 s and until 75 s.
        let isp = format!("{} {} {}", r("ok", 50), r("miss", 40), r("ok", 5));
        let router = format!("{} {} {}", r("ok", 60), r("miss", 15), r("ok", 20));
        let s = secs(&[("router", &router), ("isp", &isp), ("internet", &isp)]);
        let (kind, v) = run(&s, true);
        assert_eq!(kind, EpisodeKind::Outage);
        assert_eq!(v.culprit, Culprit::Isp);
        // The router failing later keeps the ISP the culprit, less surely.
        assert_eq!(v.confidence, Confidence::Medium);
        assert_eq!(v.missing, vec![Missing::MixedEvidence]);
        assert_eq!(v.evidence[0].at, 50_000);
        never_your_pc(&v);
    }

    #[test]
    fn the_router_lan_side_dying_after_its_wan_side_is_isp_with_mixed_evidence() {
        // The lab's router-wan-then-lan: the router's WAN side dies at 50 s
        // (the ISP hop and the internet stop answering), and its LAN side
        // stops answering ping at 53 s, past the tolerance. The ISP is named,
        // but the router failing too makes it a medium-confidence call.
        let wan = format!("{} {} {}", r("ok", 50), r("miss", 30), r("ok", 5));
        let lan = format!("{} {} {}", r("ok", 53), r("miss", 27), r("ok", 5));
        let s = secs(&[("router", &lan), ("isp", &wan), ("internet", &wan)]);
        let (kind, v) = run(&s, true);
        assert_eq!(kind, EpisodeKind::Outage);
        assert_eq!(v.culprit, Culprit::Isp);
        assert_eq!(v.confidence, Confidence::Medium);
        assert_eq!(v.missing, vec![Missing::MixedEvidence]);
        assert_eq!(v.evidence[0].at, 50_000);
        let later = v
            .evidence
            .iter()
            .find(|e| e.layer == Some(Layer::Router) && e.at == 53_000)
            .expect("a line for the router failing later");
        assert_eq!(
            later.text,
            "The router also failed later, so which one failed first is less certain."
        );
        never_your_pc(&v);
    }

    #[test]
    fn the_router_failing_while_wifi_was_still_up_is_router() {
        // The lab's router-then-wifi: the router (and everything past it)
        // stops answering at 50 s; at 58 s the access point drops this PC
        // until 70 s.
        let down = format!("{} {} {}", r("ok", 50), r("miss", 20), r("ok", 5));
        let link = format!("{} {} {}", r("up", 58), r("down", 12), r("up", 5));
        let mut s = secs(&[
            ("link", &link),
            ("router", &down),
            ("isp", &down),
            ("internet", &down),
        ]);
        s[58].events.push(LinkEvent::WifiDisconnected {
            at: 58_100,
            reason: DisconnectReason::AccessPointWentAway,
            raw_reason: None,
        });
        let (kind, v) = run(&s, true);
        assert_eq!(kind, EpisodeKind::Outage);
        assert_eq!(v.culprit, Culprit::Router);
        // The Wi-Fi drop came later: still the router, less surely.
        assert_eq!(v.confidence, Confidence::Medium);
        assert_eq!(v.missing, vec![Missing::MixedEvidence]);
        assert_eq!(v.evidence[0].at, 50_000);
        assert!(texts(&v).contains(
            &"The Wi-Fi connection also failed later, so which one failed first is less certain."
                .to_string()
        ));
        never_your_pc(&v);
    }

    #[test]
    fn a_clean_single_layer_failure_has_no_mixed_evidence() {
        // The router, and everything past it, stops answering at 50 s;
        // nothing lower fails at any point.
        let down = format!("{} {} {}", r("ok", 50), r("miss", 20), r("ok", 5));
        let s = secs(&[("router", &down), ("isp", &down), ("internet", &down)]);
        let (kind, v) = run(&s, true);
        assert_eq!(kind, EpisodeKind::Outage);
        assert_eq!(v.culprit, Culprit::Router);
        assert_eq!(v.confidence, Confidence::High);
        assert!(!v.missing.contains(&Missing::MixedEvidence), "{v:?}");
        assert!(v.missing.is_empty());
    }

    #[test]
    fn within_tolerance_the_lower_layer_wins() {
        // The internet misses from 10.0 s; the router from 11.2 s.
        let mut s = secs(&[
            ("internet", &format!("{} {} ok", r("ok", 10), r("miss", 6))),
            ("router", &format!("{} {} ok", r("ok", 11), r("miss", 5))),
        ]);
        for x in s.iter_mut().skip(11) {
            x.at += 200;
        }
        let (_, v) = run(&s, false);
        assert_eq!(v.culprit, Culprit::Router);
        assert_eq!(v.evidence[0].at, 11_200);
    }

    #[test]
    fn ethernet_unplugged_is_adapter() {
        let mut s = secs(&[
            ("link", &format!("{} {} up", r("up", 10), r("down", 5))),
            ("router", &down5()),
            ("internet", &down5()),
        ]);
        for x in s.iter_mut() {
            x.link.kind = LinkKind::Ethernet;
            x.link.rssi_dbm = None;
        }
        s[10].events.push(LinkEvent::InterfaceDown { at: 10_000 });
        let (_, v) = run(&s, false);
        assert_eq!(v.culprit, Culprit::Adapter);
        assert_eq!(v.sub_cause, None);
        never_your_pc(&v);
    }

    #[test]
    fn interface_down_without_a_wifi_event_is_adapter_even_on_wifi() {
        let mut s = secs(&[("router", &down5()), ("internet", &down5())]);
        s[10].events.push(LinkEvent::InterfaceDown { at: 10_000 });
        let (_, v) = run(&s, false);
        assert_eq!(v.culprit, Culprit::Adapter);
    }

    #[test]
    fn degradation_uses_first_degraded_layer() {
        // The router turns slow at 10 s, the internet loses replies later.
        let router = format!("{} {} ok", r("ok", 10), r("slow", 8));
        let internet = format!("{} miss ok ok miss ok ok", r("ok", 13));
        let s = secs(&[
            ("router", &router),
            ("isp", &r("ok", 19)),
            ("internet", &internet),
        ]);
        let (kind, v) = run(&s, true);
        assert_eq!(kind, EpisodeKind::Degradation);
        assert_eq!(v.culprit, Culprit::Router);
        // Loss at the internet targets alone, with the ISP hop clean.
        let s = secs(&[
            ("isp", &r("ok", 20)),
            (
                "internet",
                &format!("{} lost ok lost ok ok ok", r("ok", 13)),
            ),
        ]);
        let (kind, v) = run(&s, true);
        assert_eq!(kind, EpisodeKind::Degradation);
        assert_eq!(v.culprit, Culprit::WiderInternet);
    }

    #[test]
    fn a_degradation_is_dated_from_its_first_slow_probe() {
        // The lab's internet-slow: the internet answers in 400 ms from 50 s
        // to 90 s while the ISP hop stays fast.
        let internet = format!("{} {} {}", r("ok", 50), r("slow", 40), r("ok", 12));
        let s = secs(&[("isp", &r("ok", 102)), ("internet", &internet)]);
        let (kind, v) = run(&s, true);
        assert_eq!(kind, EpisodeKind::Degradation);
        assert_eq!(v.culprit, Culprit::WiderInternet);
        assert_eq!(v.evidence[0].at, 50_000);
    }

    #[test]
    fn a_rate_limited_isp_ping_while_the_internet_answered_does_not_date_an_isp_degradation() {
        // The internet misses at 40 s and 43 s (degraded at 43, dated 40).
        // The ISP hop drops one rate-limited ping at 38 s, while the internet
        // answers, and another at 47 s. That first drop is no evidence, so
        // the ISP's degradation must not be dated before the internet's.
        let mut isp = vec!["ok"; 60];
        isp[38] = "miss";
        isp[47] = "miss";
        let mut internet = vec!["ok"; 60];
        internet[40] = "lost";
        internet[43] = "lost";
        let s = secs(&[("isp", &isp.join(" ")), ("internet", &internet.join(" "))]);
        let (kind, v) = run(&s, true);
        assert_eq!(kind, EpisodeKind::Degradation);
        assert_ne!(v.culprit, Culprit::Isp, "{v:?}");
        assert_eq!(v.culprit, Culprit::WiderInternet);
    }

    #[test]
    fn weak_signal_degradation_is_wifi_without_sub_cause() {
        let link = format!("{} {} up", r("up", 5), r("weak", 13));
        let router = format!("{} {} ok", r("ok", 10), r("slow", 8));
        let s = secs(&[("link", &link), ("router", &router)]);
        let (kind, v) = run(&s, false);
        assert_eq!(kind, EpisodeKind::Degradation);
        assert_eq!(v.culprit, Culprit::WifiConnection);
        assert_eq!(v.sub_cause, None);
        never_your_pc(&v);
    }

    #[test]
    fn unknown_probes_lower_confidence() {
        // The internet fails with a clean ISP hop, but the router went
        // unprobed for three of the episode's eight seconds (from 8.5 s).
        let router = format!("{} {} {}", r("ok", 11), r("none", 3), r("ok", 3));
        let s = secs(&[
            ("router", &router),
            ("isp", &r("ok", 17)),
            ("internet", &format!("{} ok", down5())),
        ]);
        let (_, v) = run(&s, true);
        assert_eq!(v.culprit, Culprit::WiderInternet);
        assert_eq!(v.confidence, Confidence::Medium);
        assert_eq!(v.missing, vec![Missing::ProbesMissing(Layer::Router)]);
    }

    #[test]
    fn long_episode_marker_seconds_are_not_evidence() {
        // A marker second (all probes not probed, 1 ms off the grid) between
        // the kept head and the sliding end must not count as missing probes.
        let mut s = secs(&[("router", &down5()), ("internet", &down5())]);
        let marker = |at: i64| Second {
            at,
            events: vec![],
            router: Probe::NotProbed,
            upstream: vec![],
            isp: Probe::NotProbed,
            internet: Probe::NotProbed,
            dns: Probe::NotProbed,
            portal: None,
            ..sec(0)
        };
        for k in [3, 7, 9, 12, 14] {
            let at = s[k - 1].at + 1;
            s.insert(k, marker(at));
        }
        let (_, v) = run(&s, false);
        assert_eq!(v.culprit, Culprit::Router);
        assert_eq!(v.confidence, Confidence::High);
        assert!(v.missing.is_empty());
    }

    const BEYOND: &str = "No equipment past your router answers test pings on this line, so the ISP and the wider internet can't be told apart.";
    const ISP_KEPT: &str = "The ISP's first hop kept answering.";

    fn no_false_isp_lines(v: &Verdict) {
        let t = texts(v);
        assert!(!t.iter().any(|x| x == BEYOND), "{t:?}");
        assert!(!t.iter().any(|x| x == ISP_KEPT), "{t:?}");
        assert!(
            t.iter().any(|x| x.contains("wasn't answering reliably")),
            "{t:?}"
        );
        never_your_pc(v);
    }

    #[test]
    fn isp_hop_known_but_degraded_is_internet_beyond_without_false_lines() {
        // The ISP hop loses replies at 7 s and 9 s (degraded, not failed);
        // the internet fails from 10 s.
        let isp = format!("{} miss ok miss {}", r("ok", 7), r("ok", 6));
        let s = secs(&[("isp", &isp), ("internet", &down5())]);
        let (kind, v) = run(&s, true);
        assert_eq!(kind, EpisodeKind::Outage);
        assert_eq!(v.culprit, Culprit::InternetBeyond);
        assert_eq!(v.confidence, Confidence::Medium);
        no_false_isp_lines(&v);
    }

    #[test]
    fn isp_hop_known_but_unknown_is_internet_beyond_without_false_lines() {
        // The ISP hop goes unprobed from the moment the internet fails.
        let isp = format!("{} {}", r("ok", 10), r("none", 6));
        let s = secs(&[("isp", &isp), ("internet", &down5())]);
        let (_, v) = run(&s, true);
        assert_eq!(v.culprit, Culprit::InternetBeyond);
        assert_eq!(v.confidence, Confidence::Medium);
        no_false_isp_lines(&v);
    }

    #[test]
    fn unprobed_router_during_the_episode_counts_despite_long_context() {
        // 120 s of healthy context, then a 20 s internet outage during which
        // the router went unprobed: 20 of 141 seconds overall, but nearly all
        // of the episode itself.
        let router = format!("{} {} ok", r("ok", 120), r("none", 20));
        let internet = format!("{} {} ok", r("ok", 120), r("miss", 20));
        let s = secs(&[
            ("router", &router),
            ("isp", &r("ok", 141)),
            ("internet", &internet),
        ]);
        let (_, v) = run(&s, true);
        assert_eq!(v.culprit, Culprit::WiderInternet);
        assert_eq!(v.confidence, Confidence::Medium);
        assert_eq!(v.missing, vec![Missing::ProbesMissing(Layer::Router)]);
    }

    #[test]
    fn a_portal_match_in_the_context_is_not_a_sign_in_page() {
        let down = format!("{} {} ok", r("ok", 120), r("miss", 5));
        let mut s = secs(&[("router", &down), ("internet", &down)]);
        s[60].portal = Some(true);
        let (_, v) = run(&s, false);
        assert_eq!(v.culprit, Culprit::Router);
        assert_eq!(v.confidence, Confidence::High);
    }

    #[test]
    fn a_real_idle_second_on_the_grid_is_not_a_marker() {
        // Seconds 12..=15 probed nothing at all, but sit on the tick grid:
        // they are real, so the router counts as unprobed for them.
        let router = format!("{} {} {} ok ok", r("ok", 12), r("none", 4), "ok");
        let internet = format!("{} miss miss {} miss ok", r("ok", 10), r("none", 4));
        let s = secs(&[("router", &router), ("internet", &internet)]);
        assert!(s[12..16].iter().all(|x| x.router == Probe::NotProbed
            && x.internet == Probe::NotProbed
            && x.isp == Probe::NotProbed
            && x.dns == Probe::NotProbed
            && x.upstream.is_empty()));
        let (_, v) = run(&s, false);
        assert_eq!(v.culprit, Culprit::InternetBeyond);
        assert!(
            v.missing.contains(&Missing::ProbesMissing(Layer::Router)),
            "{:?}",
            v.missing
        );
    }

    #[test]
    fn an_episode_closed_while_still_down_says_so_and_never_recovered() {
        let s = secs(&[
            ("link", &format!("{} {}", r("up", 10), r("down", 20))),
            ("router", &format!("{} {}", r("ok", 10), r("miss", 20))),
            ("internet", &format!("{} {}", r("ok", 10), r("miss", 20))),
        ]);
        let input = EpisodeInput {
            seconds: &s,
            started_at: 0,
            cut_by_gap: false,
            isp_hop_known: false,
            still_down: true,
        };
        let (kind, v) = judge(&input, &RecorderConfig::default());
        assert_eq!(kind, EpisodeKind::Outage);
        assert_eq!(v.culprit, Culprit::WifiConnection);
        let t = texts(&v);
        assert!(!t.iter().any(|x| x.contains("answered again")), "{t:?}");
        let last = v.evidence.last().unwrap();
        assert_eq!(
            last.text,
            "The connection was still down after 19 s, so recording paused until a network came back."
        );
        assert_eq!(last.at, 29_000);
    }

    #[test]
    fn double_nat_without_an_isp_hop_never_contradicts_itself() {
        // A modem (another router) between the router and the ISP answers;
        // nothing past it does.
        let s = secs(&[("upstream", &r("ok", 16)), ("internet", &down5())]);
        let (_, v) = run(&s, false);
        assert_eq!(v.culprit, Culprit::InternetBeyond);
        assert_eq!(v.confidence, Confidence::Medium);
        let t = texts(&v);
        assert!(!t.contains(&BEYOND.to_string()), "{t:?}");
        assert!(t.contains(
            &"No equipment further out than your modem answers test pings on this line, so the ISP and the wider internet can't be told apart."
                .to_string()
        ), "{t:?}");
        assert!(
            t.contains(&"The devices between your router and the ISP kept answering.".to_string()),
            "{t:?}"
        );
    }

    /// A router reboot: the router is down, comes back, and the Wi-Fi drops
    /// once more as it finishes booting. The second episode's context still
    /// holds the first one's failures; they are not its cause.
    #[test]
    fn a_failure_from_before_the_start_is_not_the_cause() {
        let s = secs(&[
            ("link", &format!("{} {} up", r("up", 30), r("down", 5))),
            (
                "router",
                &format!("{} {} {} ok", r("miss", 20), r("ok", 10), r("miss", 5)),
            ),
            (
                "internet",
                &format!("{} {} {} ok", r("miss", 20), r("ok", 10), r("miss", 5)),
            ),
        ]);
        let input = EpisodeInput {
            seconds: &s,
            started_at: 30_000,
            cut_by_gap: false,
            isp_hop_known: false,
            still_down: false,
        };
        let (kind, v) = judge(&input, &RecorderConfig::default());
        assert_eq!(kind, EpisodeKind::Outage);
        assert_eq!(v.culprit, Culprit::WifiConnection);
        assert!(
            v.evidence.iter().all(|e| e.at >= 30_000),
            "{:?}",
            v.evidence
        );
        assert!(
            texts(&v).contains(&"Everything answered again after 5 s.".to_string()),
            "{:?}",
            texts(&v)
        );
    }

    /// The router also missed pings as the ISP hop failed: no high-confidence
    /// "ISP", and never "the router kept answering".
    #[test]
    fn a_router_that_missed_pings_as_the_isp_failed_lowers_the_confidence() {
        let s = secs(&[
            ("router", &format!("{} miss ok miss ok ok", r("ok", 10))),
            ("isp", &format!("{} miss miss miss ok ok", r("ok", 10))),
            ("internet", &format!("{} miss miss ok ok ok", r("ok", 10))),
        ]);
        let (kind, v) = run(&s, true);
        assert_eq!(kind, EpisodeKind::Outage);
        assert_eq!(v.culprit, Culprit::Isp);
        assert_eq!(v.confidence, Confidence::Medium);
        assert!(
            v.missing.contains(&Missing::LowerLayerMissed),
            "{:?}",
            v.missing
        );
        let t = texts(&v);
        assert!(
            t.contains(&"The router also missed some pings at the same time.".to_string()),
            "{t:?}"
        );
        assert!(
            !t.contains(&"The router kept answering.".to_string()),
            "{t:?}"
        );
    }

    #[test]
    fn evidence_lines_matches_judge() {
        let s = secs(&[("router", &down5()), ("internet", &down5())]);
        let input = EpisodeInput {
            seconds: &s,
            started_at: 0,
            cut_by_gap: false,
            isp_hop_known: false,
            still_down: false,
        };
        let (_, v) = judge(&input, &RecorderConfig::default());
        assert_eq!(evidence_lines(&input, &v), v.evidence);
    }
}
