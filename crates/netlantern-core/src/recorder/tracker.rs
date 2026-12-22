//! Groups faulty seconds into episodes (pure).

use std::collections::VecDeque;

use netlantern_platform::LinkEvent;

use super::assess::{first_degraded_at, first_miss_at, Assessment};
use super::config::{ms, RecorderConfig};
use super::model::{Layer, LayerState, Probe, Second};

/// What the tracker reports.
///
/// `Ended.ended_at` is the real recovery time: the timestamp of the first
/// second after the last second with any raw fault (a missed probe on any
/// layer, a disconnect or link-down, a disconnected link, or a probe slower
/// than the layer's threshold). It does not depend on the loss window that
/// keeps a layer Degraded afterwards. The episode itself only closes after the
/// settle time (of clean assessment, or of no raw fault with no layer
/// failed), so this output arrives later than `ended_at`. For a gap cut, `ended_at` is the last pushed second; `gap`
/// ignores its argument.
///
/// `Ended.seconds` runs from the context before the start to `ended_at`; the
/// after-context is not included. Consumers must not assume a 1 s grid: a long
/// episode drops its middle and leaves one marker second (all probes
/// `NotProbed`) 1 ms after the last kept head second, off the grid.
#[derive(Clone, Debug, PartialEq)]
pub enum TrackerOutput {
    Started {
        at: i64,
    },
    Ended {
        started_at: i64,
        ended_at: i64,
        seconds: Vec<Second>,
        cut_by_gap: bool,
    },
}

/// An episode in progress.
struct Open {
    started_at: i64,
    seconds: Vec<Second>,
    /// Set once the episode is long: the number of leading seconds kept for
    /// good. Everything after it is a sliding window.
    head_len: Option<usize>,
    /// Start of the current run of assessed-clean seconds.
    good_since: Option<i64>,
    /// First second after the last raw fault; `None` while faults continue.
    recovery_at: Option<i64>,
}

/// Groups faulty seconds into episodes. An episode opens at the first faulty
/// second (backdated to the first missed probe) and closes once every layer
/// has been fine for the settle time.
pub struct EpisodeTracker {
    context_ms: i64,
    settle_ms: i64,
    long_ms: i64,
    slow_ms: [f64; 3],
    cfg: RecorderConfig,
    /// When the last episode ended; a new one never starts before it.
    last_ended: Option<i64>,
    /// Recent seconds from before the episode, for context and backdating.
    history: VecDeque<Second>,
    open: Option<Open>,
}

/// A layer problem that opens or holds an episode: any failure, or a
/// degradation of anything but the Wi-Fi signal alone (a permanently weak
/// signal is context for a verdict, not an episode).
fn is_faulty(a: &Assessment) -> bool {
    a.faults()
        .any(|(layer, state)| state == LayerState::Failed || layer != Layer::Link)
}

/// Any raw fault in one second, whatever the assessment says: a missed probe,
/// a lost link or disconnect event, or a probe over its slow threshold. ISP
/// and upstream hops count only in a second the internet did not answer.
/// `slow_ms` is router (and upstream), ISP, internet.
fn raw_fault(s: &Second, slow_ms: &[f64; 3]) -> bool {
    let bad = |p: &Probe, limit: Option<f64>| match p {
        Probe::NoAnswer => true,
        Probe::Answered { rtt_ms } => limit.is_some_and(|l| *rtt_ms > l),
        Probe::NotProbed => false,
    };
    // A hop past the router that misses while the internet answers is no
    // fault (see `assess`).
    let hops_count = !matches!(s.internet, Probe::Answered { .. });
    !s.link.connected
        || s.events.iter().any(|e| {
            matches!(
                e,
                LinkEvent::WifiDisconnected { .. } | LinkEvent::InterfaceDown { .. }
            )
        })
        || bad(&s.router, Some(slow_ms[0]))
        || (hops_count
            && (s.upstream.iter().any(|p| bad(p, Some(slow_ms[0])))
                || bad(&s.isp, Some(slow_ms[1]))))
        || bad(&s.internet, Some(slow_ms[2]))
        || bad(&s.dns, None)
}

impl EpisodeTracker {
    pub fn new(cfg: &RecorderConfig) -> Self {
        Self {
            context_ms: ms(cfg.context),
            settle_ms: ms(cfg.settle),
            long_ms: ms(cfg.long_episode),
            slow_ms: [cfg.router_slow_ms, cfg.isp_slow_ms, cfg.internet_slow_ms],
            cfg: cfg.clone(),
            last_ended: None,
            history: VecDeque::new(),
            open: None,
        }
    }

    pub fn push(&mut self, second: Second, assessment: &Assessment) -> Vec<TrackerOutput> {
        let faulty = is_faulty(assessment);
        let Some(open) = self.open.as_mut() else {
            return self.push_closed(second, assessment, faulty);
        };

        let at = second.at;
        if raw_fault(&second, &self.slow_ms) {
            open.recovery_at = None;
        } else if open.recovery_at.is_none() {
            open.recovery_at = Some(at);
        }
        open.seconds.push(second);
        if faulty {
            open.good_since = None;
        } else if open.good_since.is_none() {
            open.good_since = Some(at);
        }

        if open.head_len.is_none() && at - open.started_at > self.long_ms {
            let head_end = open.started_at + self.context_ms;
            open.head_len = Some(open.seconds.iter().take_while(|s| s.at < head_end).count());
        }
        if let Some(head) = open.head_len {
            let keep_from = at - self.context_ms;
            let drop = open.seconds[head..]
                .iter()
                .take_while(|s| s.at < keep_from)
                .count();
            open.seconds.drain(head..head + drop);
        }

        // Settled once every layer has been assessed fine for the settle
        // time, or once every probe has passed for it with no layer failed:
        // a layer the loss window still holds degraded with no raw fault
        // left is only counting the episode's own misses again.
        let settled = |since: Option<i64>| since.is_some_and(|t| at - t >= self.settle_ms);
        let failed = assessment
            .faults()
            .any(|(_, state)| state == LayerState::Failed);
        if settled(open.good_since) || (!failed && settled(open.recovery_at)) {
            let ended_at = open.recovery_at.or(open.good_since).unwrap_or(at);
            return self.close(ended_at, false);
        }
        vec![]
    }

    /// The runner saw a clock gap (sleep, hibernate): any open episode ends
    /// there, cut, and what came before is no context for what comes after.
    pub fn gap(&mut self, _at: i64) -> Vec<TrackerOutput> {
        self.history.clear();
        let Some(open) = &self.open else {
            return vec![];
        };
        let ended_at = open.seconds.last().map_or(open.started_at, |s| s.at);
        self.close(ended_at, true)
    }

    /// Ends the open episode at its last pushed second although it has not
    /// recovered (the runner stopped waiting for the network to come back).
    /// What came before is no context for what comes after.
    pub fn cut(&mut self) -> Vec<TrackerOutput> {
        self.history.clear();
        let Some(open) = &self.open else {
            return vec![];
        };
        let ended_at = open.seconds.last().map_or(open.started_at, |s| s.at);
        let out = self.close(ended_at, false);
        self.history.clear();
        out
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    fn push_closed(
        &mut self,
        second: Second,
        assessment: &Assessment,
        faulty: bool,
    ) -> Vec<TrackerOutput> {
        let at = second.at;
        self.history.push_back(second);
        // Enough to cover the context plus the run of misses being backdated.
        let keep_from = at.saturating_sub(self.context_ms).saturating_sub(60_000);
        while self.history.front().is_some_and(|s| s.at < keep_from) {
            self.history.pop_front();
        }
        if !faulty {
            return vec![];
        }
        let window = self.history.make_contiguous();
        // Backdated to the first missed probe of a failure, or the first
        // slow or missed probe of a degradation.
        let started_at = assessment
            .faults()
            .filter_map(|(layer, st)| match st {
                LayerState::Failed => first_miss_at(window, layer),
                _ => first_degraded_at(window, layer, &self.cfg),
            })
            .min()
            .unwrap_or(at)
            .min(at)
            // The look-back may still hold the last episode's misses (the loss
            // window can outlast the settle time): never reach back into it.
            .max(self.last_ended.unwrap_or(i64::MIN));
        let seconds: Vec<Second> = self
            .history
            .iter()
            .filter(|s| s.at >= started_at - self.context_ms)
            .cloned()
            .collect();
        let mut recovery_at = None;
        for s in seconds.iter().filter(|s| s.at >= started_at) {
            if raw_fault(s, &self.slow_ms) {
                recovery_at = None;
            } else if recovery_at.is_none() {
                recovery_at = Some(s.at);
            }
        }
        self.open = Some(Open {
            started_at,
            seconds,
            head_len: None,
            good_since: None,
            recovery_at,
        });
        vec![TrackerOutput::Started { at: started_at }]
    }

    /// Ends the open episode at `ended_at`; seconds after it stay as history.
    fn close(&mut self, ended_at: i64, cut_by_gap: bool) -> Vec<TrackerOutput> {
        let Some(open) = self.open.take() else {
            return vec![];
        };
        self.last_ended = Some(ended_at);
        let Open {
            started_at,
            mut seconds,
            head_len,
            ..
        } = open;
        let split = seconds.iter().take_while(|s| s.at <= ended_at).count();
        let after = seconds.split_off(split);
        self.history = seconds
            .iter()
            .filter(|s| s.at >= ended_at - self.context_ms)
            .chain(after.iter())
            .cloned()
            .collect();
        if cut_by_gap {
            self.history.clear();
        }
        if let Some(head) = head_len.filter(|h| *h > 0 && *h < seconds.len()) {
            // Mark where the middle was dropped: an empty second one
            // millisecond after the last kept head second.
            let prev = &seconds[head - 1];
            let marker = Second {
                at: prev.at + 1,
                link: prev.link.clone(),
                events: vec![],
                router: Probe::NotProbed,
                upstream: vec![],
                isp: Probe::NotProbed,
                internet: Probe::NotProbed,
                internet_tcp: false,
                dns: Probe::NotProbed,
                portal: None,
            };
            seconds.insert(head, marker);
        }
        vec![TrackerOutput::Ended {
            started_at,
            ended_at,
            seconds,
            cut_by_gap,
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recorder::assess::assess;
    use crate::recorder::model::Probe;
    use crate::recorder::testutil::sec;

    /// Feeds seconds `0..n` through assess and the tracker; `bad` marks seconds
    /// where the router fails.
    fn run(n: i64, bad: impl Fn(i64) -> bool) -> (EpisodeTracker, Vec<TrackerOutput>) {
        let cfg = RecorderConfig::default();
        let mut t = EpisodeTracker::new(&cfg);
        let mut window: Vec<Second> = vec![];
        let mut out = vec![];
        for s in 0..n {
            let mut x = sec(s);
            if bad(s) {
                x.router = Probe::NoAnswer;
            }
            window.push(x.clone());
            let a = assess(&window, &cfg);
            out.extend(t.push(x, &a));
        }
        (t, out)
    }

    #[test]
    fn a_single_missed_probe_opens_no_episode() {
        let (t, out) = run(60, |s| s == 30);
        assert!(out.is_empty());
        assert!(!t.is_open());
    }

    #[test]
    fn episode_opens_at_the_first_failure_and_closes_after_10_good_seconds() {
        // Router down for seconds 200..=204, recovering at 205. The loss rule
        // keeps the layer degraded until 213, but that only counts the same
        // misses again: the episode closes 10 s after the real recovery, at
        // 215, and ended_at is that recovery.
        let (t, out) = run(240, |s| (200..205).contains(&s));
        assert!(!t.is_open());
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], TrackerOutput::Started { at: 200_000 });
        match &out[1] {
            TrackerOutput::Ended {
                started_at,
                ended_at,
                seconds,
                cut_by_gap,
            } => {
                assert_eq!(*started_at, 200_000);
                assert_eq!(*ended_at, 205_000);
                assert!(!cut_by_gap);
                // 120 s of context before the start, through the end.
                assert_eq!(seconds.first().unwrap().at, 80_000);
                assert_eq!(seconds.last().unwrap().at, 205_000);
                assert_eq!(seconds.len(), 126);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn it_stays_open_until_10_good_seconds_have_passed() {
        // Every probe answers from 205 on: still open after 214, closed at
        // 215.
        let (t, out) = run(215, |s| (200..205).contains(&s));
        assert!(t.is_open());
        assert_eq!(out.len(), 1);
        let (t, out) = run(216, |s| (200..205).contains(&s));
        assert!(!t.is_open());
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn context_is_limited_to_the_pushed_history() {
        let (_, out) = run(60, |s| (10..13).contains(&s));
        match &out[1] {
            TrackerOutput::Ended { seconds, .. } => assert_eq!(seconds.first().unwrap().at, 0),
            other => panic!("unexpected {other:?}"),
        }
    }

    /// Like `run`, with a config and a free-form edit of each second.
    fn run_with(
        cfg: &RecorderConfig,
        n: i64,
        edit: impl Fn(i64, &mut Second),
    ) -> (EpisodeTracker, Vec<TrackerOutput>) {
        let mut t = EpisodeTracker::new(cfg);
        let mut window: Vec<Second> = vec![];
        let mut out = vec![];
        for s in 0..n {
            let mut x = sec(s);
            edit(s, &mut x);
            window.push(x.clone());
            let a = assess(&window, cfg);
            out.extend(t.push(x, &a));
        }
        (t, out)
    }

    fn counts(out: &[TrackerOutput]) -> (usize, usize) {
        let started = out
            .iter()
            .filter(|o| matches!(o, TrackerOutput::Started { .. }))
            .count();
        (started, out.len() - started)
    }

    fn link_down(s: i64, x: &mut Second, ranges: &[std::ops::Range<i64>]) {
        if ranges.iter().any(|r| r.contains(&s)) {
            x.link.connected = false;
        }
    }

    #[test]
    fn flapping_within_the_settle_time_stays_one_episode() {
        // The link drops 20-22 and 28-30; the loss rule does not hold a link
        // failure, so only the settle time bridges the 5 clean seconds.
        let cfg = RecorderConfig::default();
        let (t, out) = run_with(&cfg, 90, |s, x| link_down(s, x, &[20..23, 28..31]));
        assert!(!t.is_open());
        assert_eq!(counts(&out), (1, 1));
        // With no settle time the same flap is two episodes.
        let none = RecorderConfig {
            settle: std::time::Duration::ZERO,
            ..RecorderConfig::default()
        };
        let (_, out) = run_with(&none, 90, |s, x| link_down(s, x, &[20..23, 28..31]));
        assert_eq!(counts(&out), (2, 2));
    }

    #[test]
    fn a_clean_stretch_of_at_least_the_settle_time_splits_the_episode() {
        // 12 clean seconds between the drops.
        let cfg = RecorderConfig::default();
        let (t, out) = run_with(&cfg, 90, |s, x| link_down(s, x, &[20..23, 35..38]));
        assert!(!t.is_open());
        assert_eq!(counts(&out), (2, 2));
    }

    #[test]
    fn router_drops_17_s_apart_are_one_episode_each() {
        // The lab's router-flapping: the router misses 50-52, 70-72, 90-92
        // and 110-112. Every probe answers for 17 s between the drops, longer
        // than the settle time, although the loss window still counts each
        // drop's own misses for 10 s after it.
        let drops = [50..53, 70..73, 90..93, 110..113];
        let (t, out) = run(160, |s| drops.iter().any(|r| r.contains(&s)));
        assert!(!t.is_open());
        assert_eq!(counts(&out), (4, 4));
        let spans: Vec<(i64, i64)> = out
            .iter()
            .filter_map(|o| match o {
                TrackerOutput::Ended {
                    started_at,
                    ended_at,
                    ..
                } => Some((*started_at, *ended_at)),
                _ => None,
            })
            .collect();
        assert_eq!(
            spans,
            vec![
                (50_000, 53_000),
                (70_000, 73_000),
                (90_000, 93_000),
                (110_000, 113_000)
            ]
        );
    }

    #[test]
    fn ended_at_is_the_recovery_for_link_only_and_dns_only_faults() {
        let cfg = RecorderConfig::default();
        let ended = |out: &[TrackerOutput]| match &out[1] {
            TrackerOutput::Ended {
                started_at,
                ended_at,
                ..
            } => (*started_at, *ended_at),
            other => panic!("unexpected {other:?}"),
        };
        // Link down 100..=102: a 3 s blip is recorded as 3 s.
        let (_, out) = run_with(&cfg, 160, |s, x| link_down(s, x, &[100..103, 0..0]));
        assert_eq!(ended(&out), (100_000, 103_000));
        // DNS checks miss at 100 and 101 and answer at 102.
        let (_, out) = run_with(&cfg, 160, |s, x| match s {
            100 | 101 => x.dns = Probe::NoAnswer,
            102 => x.dns = Probe::Answered { rtt_ms: 20.0 },
            _ => {}
        });
        assert_eq!(ended(&out), (100_000, 102_000));
    }

    #[test]
    fn one_missed_dns_check_opens_no_episode() {
        let cfg = RecorderConfig::default();
        let (t, out) = run_with(&cfg, 160, |s, x| match s {
            90 => x.dns = Probe::Answered { rtt_ms: 20.0 },
            100 => x.dns = Probe::NoAnswer,
            101 => x.dns = Probe::Answered { rtt_ms: 20.0 },
            _ => {}
        });
        assert!(out.is_empty(), "{out:?}");
        assert!(!t.is_open());
    }

    #[test]
    fn a_pure_degradation_ends_at_the_last_slow_second() {
        let cfg = RecorderConfig::default();
        let (_, out) = run_with(&cfg, 160, |s, x| {
            if (100..110).contains(&s) {
                x.internet = Probe::Answered { rtt_ms: 400.0 };
            }
        });
        match &out[1] {
            TrackerOutput::Ended { ended_at, .. } => assert_eq!(*ended_at, 110_000),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn a_degradation_starts_at_its_first_slow_or_missed_probe() {
        let cfg = RecorderConfig::default();
        let started = |out: &[TrackerOutput]| match out.first() {
            Some(TrackerOutput::Started { at }) => *at,
            other => panic!("unexpected {other:?}"),
        };
        // The lab's router-slow: the router answers in 300 ms from 50 s. The
        // fifth slow second (54 s) makes it degraded; the trouble began at
        // the first.
        let (_, out) = run_with(&cfg, 130, |s, x| {
            if (50..90).contains(&s) {
                x.router = Probe::Answered { rtt_ms: 300.0 };
            }
        });
        assert_eq!(started(&out), 50_000);
        // The lab's internet-lossy: the internet misses one second in three
        // from 50 s, TCP failing with it. The second miss (53 s) makes it
        // degraded; the first missed probe was at 50 s.
        let (_, out) = run_with(&cfg, 160, |s, x| {
            if (50..110).contains(&s) && (s - 50) % 3 == 0 {
                x.internet = Probe::NoAnswer;
                x.internet_tcp = true;
            }
        });
        assert_eq!(started(&out), 50_000);
    }

    #[test]
    fn a_reopened_episode_never_starts_before_the_last_one_ended() {
        // With a settle time (5 s) shorter than the loss window (10 s), the
        // router misses at 20 s and 22 s close an episode at 28 s that ended
        // at 23 s. A miss at 29 s degrades the router again, counting the old
        // misses still in the window; the new episode must not be dated back
        // into the old one.
        let cfg = RecorderConfig {
            settle: std::time::Duration::from_secs(5),
            ..RecorderConfig::default()
        };
        let (_, out) = run_with(&cfg, 60, |s, x| {
            if [20, 22, 29].contains(&s) {
                x.router = Probe::NoAnswer;
            }
        });
        let first_end = out
            .iter()
            .find_map(|o| match o {
                TrackerOutput::Ended { ended_at, .. } => Some(*ended_at),
                _ => None,
            })
            .expect("the first episode ended");
        assert_eq!(first_end, 23_000);
        let starts: Vec<i64> = out
            .iter()
            .filter_map(|o| match o {
                TrackerOutput::Started { at } => Some(*at),
                _ => None,
            })
            .collect();
        assert_eq!(starts.len(), 2, "{starts:?}");
        assert!(starts[1] >= first_end, "reopened at {}", starts[1]);
    }

    #[test]
    fn a_weak_signal_alone_opens_no_episode() {
        let cfg = RecorderConfig::default();
        let (t, out) = run_with(&cfg, 90, |s, x| {
            if s >= 10 {
                x.link.rssi_dbm = Some(-85);
            }
        });
        assert!(out.is_empty());
        assert!(!t.is_open());
    }

    #[test]
    fn a_silent_isp_or_upstream_hop_while_the_internet_answers_opens_no_episode() {
        // For five minutes the hops drop pings in bursts (an edge router
        // rate-limiting ICMP), once for a whole minute, while the internet
        // answers every second.
        let cfg = RecorderConfig::default();
        let (t, out) = run_with(&cfg, 300, |s, x| {
            x.isp = Probe::Answered { rtt_ms: 9.0 };
            x.upstream = vec![Probe::Answered { rtt_ms: 4.0 }];
            if s % 20 < 5 || (100..160).contains(&s) {
                x.isp = Probe::NoAnswer;
            }
            if s % 30 < 3 {
                x.upstream = vec![Probe::NoAnswer];
            }
        });
        assert!(out.is_empty(), "{out:?}");
        assert!(!t.is_open());
    }

    #[test]
    fn a_silent_hop_does_not_hold_or_stretch_an_internet_outage() {
        // The internet and the ISP hop fail together at 100..110; the hop
        // keeps dropping pings afterwards while the internet answers.
        let cfg = RecorderConfig::default();
        let (t, out) = run_with(&cfg, 200, |s, x| {
            x.isp = Probe::Answered { rtt_ms: 9.0 };
            if (100..110).contains(&s) {
                x.internet = Probe::NoAnswer;
            }
            if s >= 100 {
                x.isp = Probe::NoAnswer;
            }
        });
        assert!(!t.is_open());
        assert_eq!(counts(&out), (1, 1));
        match &out[1] {
            TrackerOutput::Ended {
                started_at,
                ended_at,
                ..
            } => assert_eq!((*started_at, *ended_at), (100_000, 110_000)),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn gap_ends_an_open_episode_as_cut() {
        let (mut t, out) = run(30, |s| s >= 20);
        assert_eq!(out.len(), 1);
        assert!(t.is_open());
        let out = t.gap(90_000);
        assert!(!t.is_open());
        match &out[..] {
            [TrackerOutput::Ended {
                started_at,
                ended_at,
                cut_by_gap,
                seconds,
            }] => {
                assert_eq!(*started_at, 20_000);
                assert_eq!(*ended_at, 29_000);
                assert!(*cut_by_gap);
                assert_eq!(seconds.last().unwrap().at, 29_000);
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(t.gap(100_000).is_empty());
    }

    #[test]
    fn cut_ends_an_open_episode_where_it_stands_not_by_gap() {
        let (mut t, out) = run(60, |s| s >= 20);
        assert_eq!(out.len(), 1);
        let out = t.cut();
        assert!(!t.is_open());
        match &out[..] {
            [TrackerOutput::Ended {
                started_at,
                ended_at,
                cut_by_gap,
                seconds,
            }] => {
                assert_eq!((*started_at, *ended_at), (20_000, 59_000));
                assert!(!cut_by_gap);
                assert_eq!(seconds.last().unwrap().at, 59_000);
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(t.cut().is_empty());
    }

    #[test]
    fn a_long_episode_keeps_its_start_and_a_sliding_end() {
        // Down from 100 s for 40 minutes, then good.
        let end = 100 + 40 * 60;
        let (t, out) = run(end + 60, |s| (100..end).contains(&s));
        assert!(!t.is_open());
        match &out[1] {
            TrackerOutput::Ended {
                started_at,
                seconds,
                ..
            } => {
                assert_eq!(*started_at, 100_000);
                // Far fewer than the 2400+ seconds that went by.
                assert!(seconds.len() < 600, "kept {}", seconds.len());
                // Head, one marker gap, then the tail up to the end.
                let gaps = seconds
                    .windows(2)
                    .filter(|w| w[1].at - w[0].at > 1000)
                    .count();
                assert_eq!(gaps, 1);
                assert_eq!(seconds[0].at, 0);
                assert!(seconds.iter().any(|s| s.at == 100_000));
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
