//! The plain-language evidence lines behind a verdict (pure).
//!
//! One line per fact. The text carries no times: the UI formats each line's
//! `at` as a local `HH:MM:SS`.

use super::config::RecorderConfig;
use super::model::{
    Culprit, EpisodeKind, Evidence, Layer, LinkKind, Missing, Probe, Second, SubCause, Verdict,
};
use super::verdict::{analyse, culprit_layer, missed_near, roamed_near, Analysis, EpisodeInput};

/// The evidence lines for `verdict`, judged with the default recorder
/// settings. `judge` builds the same lines with the episode's own settings.
pub fn evidence_lines(input: &EpisodeInput<'_>, verdict: &Verdict) -> Vec<Evidence> {
    lines(input, &analyse(input, &RecorderConfig::default()), verdict)
}

const INTERNET_BEYOND: &str = "No equipment past your router answers test pings on this line, \
so the ISP and the wider internet can't be told apart.";

/// As [`INTERNET_BEYOND`], when a device past the router (a modem or
/// another router) answers, so the line never contradicts the one saying it
/// kept answering.
const BEYOND_MODEM: &str = "No equipment further out than your modem answers test pings on this \
line, so the ISP and the wider internet can't be told apart.";

const ISP_UNRELIABLE: &str =
    "The ISP's first hop wasn't answering reliably, so the fault could be there or further out.";

pub(crate) fn lines(input: &EpisodeInput<'_>, a: &Analysis<'_>, v: &Verdict) -> Vec<Evidence> {
    let mut out = vec![];
    let mut push =
        |at: i64, layer: Option<Layer>, text: String| out.push(Evidence { at, layer, text });
    let outage = a.kind == EpisodeKind::Outage;
    let first = a.seconds.first().map_or(0, |s| s.at);
    let last = a.seconds.last().map_or(0, |s| s.at);
    let layer = culprit_layer(v.culprit);
    // When the culprit's trouble began (or the episode's, failing that).
    let began = layer
        .and_then(|l| a.times.get(&l).copied())
        .or(a.start())
        .unwrap_or(first);

    match v.culprit {
        Culprit::SignInPage => {
            let at = a
                .seconds
                .iter()
                .find(|s| a.in_episode(s.at) && s.portal == Some(true))
                .map_or(began, |s| s.at);
            push(
                at,
                None,
                "A sign-in page took over web traffic on this network.".into(),
            );
        }
        Culprit::NotSure => {
            if v.missing.contains(&Missing::Asleep) {
                push(
                    last,
                    None,
                    "This PC went to sleep or stopped recording during this episode, \
                     so what happened next wasn't seen."
                        .into(),
                );
            }
            if v.missing.contains(&Missing::MixedEvidence) {
                push(
                    began,
                    None,
                    "The layers failed in an order that doesn't point to one cause.".into(),
                );
            }
        }
        c => {
            let l = layer.expect("a layer culprit");
            push(began, Some(l), first_line(c, v.sub_cause, outage, a, began));
            if c == Culprit::InternetBeyond {
                if input.isp_hop_known {
                    // The hop is known but wasn't seen answering: say so,
                    // rather than that no hop answers on this line.
                    push(began, Some(Layer::Isp), ISP_UNRELIABLE.into());
                } else {
                    let modem_answers = a.seconds.iter().any(|s| {
                        s.upstream
                            .iter()
                            .any(|p| matches!(p, Probe::Answered { .. }))
                    });
                    let text = if modem_answers {
                        BEYOND_MODEM
                    } else {
                        INTERNET_BEYOND
                    };
                    push(began, Some(Layer::Internet), text.into());
                }
            }
            for below in below_lines(l, a, v, began) {
                push(began, below.0, below.1);
            }
            if v.missing.contains(&Missing::MixedEvidence) {
                // The lowest layer that failed (or degraded) after the culprit.
                if let Some((&later, &at)) = a.times.iter().find(|(x, _)| **x < l) {
                    push(at, Some(later), later_line(later, outage, a, at));
                }
            }
        }
    }

    if !input.cut_by_gap && last > began {
        let after = duration(last - began);
        let text = if input.still_down {
            format!(
                "The connection was still down after {after}, \
                 so recording paused until a network came back."
            )
        } else if outage {
            format!("Everything answered again after {after}.")
        } else {
            format!("Everything was back to normal after {after}.")
        };
        push(last, None, text);
    }
    out
}

/// The culprit layer's first failure (or degradation).
fn first_line(
    c: Culprit,
    sub: Option<SubCause>,
    outage: bool,
    a: &Analysis<'_>,
    at: i64,
) -> String {
    let s = |o: &str, d: &str| if outage { o.to_string() } else { d.to_string() };
    match c {
        Culprit::WifiConnection => match (outage, sub) {
            (true, Some(SubCause::ThisPcDisconnected)) => {
                "This PC disconnected from the Wi-Fi network.".into()
            }
            (true, Some(SubCause::AccessPointWentAway)) => {
                "The Wi-Fi connection dropped: the access point went away.".into()
            }
            (true, None) if roamed_near(a, at) => {
                "The Wi-Fi connection moved to another access point and traffic stopped.".into()
            }
            (true, None) => "The Wi-Fi connection dropped.".into(),
            (false, _) => match a.second_at(at).and_then(|s| s.link.rssi_dbm) {
                Some(r) => format!("The Wi-Fi signal became weak ({}).", dbm(r)),
                None => "The Wi-Fi signal became weak.".into(),
            },
        },
        Culprit::Adapter => s(
            "This PC's network adapter went down or lost its address.",
            "This PC's network adapter had trouble.",
        ),
        Culprit::Router => s(
            "The router stopped answering.",
            "The router's replies became slow or were lost.",
        ),
        Culprit::ModemOrUpstream => s(
            "A device between your router and the ISP (a modem or another router) stopped answering.",
            "A device between your router and the ISP (a modem or another router) became slow or lost replies.",
        ),
        Culprit::Isp => s(
            "The ISP's first hop stopped answering.",
            "The ISP's first hop became slow or lost replies.",
        ),
        Culprit::InternetBeyond | Culprit::WiderInternet => s(
            "Sites on the internet stopped answering.",
            "Sites on the internet became slow or lost replies.",
        ),
        Culprit::Dns => s(
            "Name lookups (DNS) failed.",
            "Name lookups (DNS) became slow.",
        ),
        Culprit::SignInPage | Culprit::NotSure => String::new(),
    }
}

/// A layer below the culprit that failed (or degraded) only later, which
/// makes the order of failures, and so the verdict, less certain.
fn later_line(layer: Layer, outage: bool, a: &Analysis<'_>, at: i64) -> String {
    let name = match layer {
        Layer::Link => match a.second_at(at).map(|s| s.link.kind) {
            Some(LinkKind::Ethernet) => "This PC's network connection",
            _ => "The Wi-Fi connection",
        },
        Layer::Router => "The router",
        Layer::Upstream => "A device between your router and the ISP",
        Layer::Isp => "The ISP's first hop",
        Layer::Internet => "Sites on the internet",
        Layer::Dns => "Name lookups (DNS)",
    };
    if outage {
        format!("{name} also failed later, so which one failed first is less certain.")
    } else {
        format!("{name} also had trouble later, so which one started first is less certain.")
    }
}

/// The state of the layers below the culprit, bottom up.
fn below_lines(
    culprit: Layer,
    a: &Analysis<'_>,
    v: &Verdict,
    at: i64,
) -> Vec<(Option<Layer>, String)> {
    let mut out = vec![];
    let unprobed = |l: Layer| v.missing.contains(&Missing::ProbesMissing(l));
    let names = [
        (Layer::Router, "The router"),
        (
            Layer::Upstream,
            "The devices between your router and the ISP",
        ),
        (Layer::Isp, "The ISP's first hop"),
        (Layer::Internet, "Sites on the internet"),
    ];
    if culprit > Layer::Link {
        if let Some(s) = a.second_at(at) {
            out.push((Some(Layer::Link), link_line(s, a.rssi_floor_dbm)));
        }
    }
    for (layer, name) in names {
        // For "ISP or beyond" the ISP hop wasn't seen answering.
        let isp_unseen = layer == Layer::Isp && v.culprit == Culprit::InternetBeyond;
        if layer >= culprit || !a.has_layer(layer) || isp_unseen {
            continue;
        }
        let quiet = a
            .assessment_at(at)
            .is_some_and(|x| x.discounted.contains(&layer));
        let missed = v.missing.contains(&Missing::LowerLayerMissed) && missed_near(a, layer, at);
        let text = if missed {
            format!("{name} also missed some pings at the same time.")
        } else if quiet {
            // A hop that stopped answering pings while traffic still passed.
            format!("{name} didn't answer test pings reliably, though traffic still passed.")
        } else if unprobed(layer) {
            format!("{name} went unchecked for much of this time.")
        } else {
            format!("{name} kept answering.")
        };
        out.push((Some(layer), text));
    }
    out
}

fn link_line(s: &Second, floor: i32) -> String {
    match (s.link.kind, s.link.rssi_dbm) {
        (LinkKind::Ethernet, _) => "This PC stayed connected over Ethernet.".into(),
        (LinkKind::Wifi, Some(r)) => {
            let quality = if r >= floor { "good" } else { "weak" };
            format!(
                "This PC stayed connected to Wi-Fi with a {quality} signal ({}).",
                dbm(r)
            )
        }
        (LinkKind::Wifi, None) => "This PC stayed connected to Wi-Fi.".into(),
    }
}

/// `-52` as "−52 dBm", with a real minus sign.
fn dbm(r: i32) -> String {
    if r < 0 {
        format!("\u{2212}{} dBm", r.unsigned_abs())
    } else {
        format!("{r} dBm")
    }
}

/// A length of time in plain words: "45 s", "2 min 40 s", "1 h 5 min".
fn duration(ms: i64) -> String {
    let secs = (ms + 500) / 1000;
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    match (h, m, s) {
        (0, 0, s) => format!("{s} s"),
        (0, m, 0) => format!("{m} min"),
        (0, m, s) => format!("{m} min {s} s"),
        (h, 0, _) => format!("{h} h"),
        (h, m, _) => format!("{h} h {m} min"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_read_plainly() {
        assert_eq!(duration(5_000), "5 s");
        assert_eq!(duration(160_000), "2 min 40 s");
        assert_eq!(duration(120_000), "2 min");
        assert_eq!(duration(3_900_000), "1 h 5 min");
        assert_eq!(duration(7_200_000), "2 h");
    }

    #[test]
    fn dbm_uses_a_real_minus_sign() {
        assert_eq!(dbm(-52), "\u{2212}52 dBm");
    }
}
