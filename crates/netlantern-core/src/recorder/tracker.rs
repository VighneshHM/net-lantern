//! Groups faulty seconds into episodes (pure).

use std::collections::VecDeque;

use super::assess::{first_miss_at, Assessment};
use super::config::RecorderConfig;
use super::model::{Layer, LayerState, Probe, Second};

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
    /// Start of the current run of fault-free seconds.
    good_since: Option<i64>,
}

/// Groups faulty seconds into episodes. An episode opens at the first faulty
/// second (backdated to the first missed probe) and closes once every layer
/// has been fine for the settle time.
pub struct EpisodeTracker {
    context_ms: i64,
    settle_ms: i64,
    long_ms: i64,
    /// Recent seconds from before the episode, for context and backdating.
    history: VecDeque<Second>,
    open: Option<Open>,
}

/// A layer problem that opens or holds an episode: any failure, or a
/// degradation of anything but the Wi-Fi signal alone (a permanently weak
/// signal is context for a verdict, not an episode).
fn is_faulty(a: &Assessment) -> bool {
    a.states.iter().any(|(layer, state)| match state {
        LayerState::Failed => true,
        LayerState::Degraded => *layer != Layer::Link,
        _ => false,
    })
}

impl EpisodeTracker {
    pub fn new(cfg: &RecorderConfig) -> Self {
        Self {
            context_ms: cfg.context.as_millis() as i64,
            settle_ms: cfg.settle.as_millis() as i64,
            long_ms: cfg.long_episode.as_millis() as i64,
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

        match open.good_since {
            Some(good) if at - good >= self.settle_ms => self.close(good, false),
            _ => vec![],
        }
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
        let keep_from = at - self.context_ms - 60_000;
        while self.history.front().is_some_and(|s| s.at < keep_from) {
            self.history.pop_front();
        }
        if !faulty {
            return vec![];
        }
        let window = self.history.make_contiguous();
        let started_at = assessment
            .states
            .iter()
            .filter(|(_, st)| **st == LayerState::Failed)
            .filter_map(|(layer, _)| first_miss_at(window, *layer))
            .min()
            .unwrap_or(at);
        let seconds = self
            .history
            .iter()
            .filter(|s| s.at >= started_at - self.context_ms)
            .cloned()
            .collect();
        self.open = Some(Open {
            started_at,
            seconds,
            head_len: None,
            good_since: None,
        });
        vec![TrackerOutput::Started { at: started_at }]
    }

    /// Ends the open episode at `ended_at`; seconds after it stay as history.
    fn close(&mut self, ended_at: i64, cut_by_gap: bool) -> Vec<TrackerOutput> {
        let Some(open) = self.open.take() else {
            return vec![];
        };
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
        // Router down for seconds 200..=204. The loss rule keeps the layer
        // degraded until the misses leave the 10 s window, so the first good
        // second is 213, and the episode closes 10 good seconds after that.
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
                assert_eq!(*ended_at, 213_000);
                assert!(!cut_by_gap);
                // 120 s of context before the start, through the end.
                assert_eq!(seconds.first().unwrap().at, 80_000);
                assert_eq!(seconds.last().unwrap().at, 213_000);
                assert_eq!(seconds.len(), 134);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn it_stays_open_until_10_good_seconds_have_passed() {
        // Good from 213 on: still open after 222, closed at 223.
        let (t, out) = run(223, |s| (200..205).contains(&s));
        assert!(t.is_open());
        assert_eq!(out.len(), 1);
        let (t, out) = run(224, |s| (200..205).contains(&s));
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

    #[test]
    fn flapping_within_the_settle_time_stays_one_episode() {
        // Down 20-22, up 5 s, down 28-30, then good.
        let (t, out) = run(90, |s| (20..23).contains(&s) || (28..31).contains(&s));
        assert!(!t.is_open());
        let started = out
            .iter()
            .filter(|o| matches!(o, TrackerOutput::Started { .. }))
            .count();
        let ended = out
            .iter()
            .filter(|o| matches!(o, TrackerOutput::Ended { .. }))
            .count();
        assert_eq!((started, ended), (1, 1));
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
