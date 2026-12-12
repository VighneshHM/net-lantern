//! Recorder settings. Defaults are Claude's calls, tuned at the checkpoint.

use std::net::Ipv4Addr;
use std::time::Duration;

/// A duration in whole milliseconds, saturating at `i64::MAX` (so
/// `Duration::MAX` reads as "forever", never as a negative number).
pub(crate) fn ms(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}

/// How long each kind of recorder data is kept. `Duration::MAX` keeps it
/// forever.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecorderRetention {
    pub aggregates: Duration,
    pub episodes: Duration,
}

impl Default for RecorderRetention {
    fn default() -> Self {
        Self {
            aggregates: Duration::from_secs(7 * 24 * 3600),
            episodes: Duration::from_secs(30 * 24 * 3600),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecorderConfig {
    pub tick: Duration,
    pub probe_timeout: Duration,
    pub rssi_every: Duration,
    pub dns_every: Duration,
    /// All-good time that closes an episode.
    pub settle: Duration,
    /// Timing tolerance for probe phase when picking the first failing layer.
    pub tolerance: Duration,
    /// Length of the in-memory ring of seconds.
    pub ring: Duration,
    /// Time kept before an episode starts (and kept at both ends of a long one).
    pub context: Duration,
    /// An episode past this length keeps only its start and a sliding end.
    pub long_episode: Duration,
    pub misses_to_fail: u32,
    pub sleep_gap: Duration,
    /// After a sleep, how long a missing link (not connected, a disconnect,
    /// the Wi-Fi reassociating) is taken as part of waking up rather than as
    /// a fault. It ends early at the first second the link is back.
    pub wake_grace: Duration,
    pub loss_window: Duration,
    /// Misses within `loss_window` that make a layer degraded.
    pub loss_degraded: u32,
    /// Seconds within `loss_window` above the slow threshold that make a layer degraded.
    pub slow_seconds: u32,
    pub router_slow_ms: f64,
    pub isp_slow_ms: f64,
    pub internet_slow_ms: f64,
    pub rssi_floor_dbm: i32,
    pub max_hops: u8,
    pub retrace_every: Duration,
    pub retrace_after_silent: Duration,
    pub internet_targets: Vec<Ipv4Addr>,
    pub tcp_fallback_port: u16,
    pub retention: RecorderRetention,
    /// How long the interface may be gone (not connected) while the
    /// recorder keeps recording it as a dropped link. Past it the open
    /// episode is judged and stored as it stands, and the recorder idles.
    pub disconnected_hold: Duration,
    /// How long `stop` lets the tick in progress finish.
    pub stop_grace: Duration,
}

impl Default for RecorderConfig {
    fn default() -> Self {
        Self {
            tick: Duration::from_secs(1),
            probe_timeout: Duration::from_millis(800),
            rssi_every: Duration::from_secs(2),
            dns_every: Duration::from_secs(2),
            settle: Duration::from_secs(10),
            tolerance: Duration::from_millis(1500),
            ring: Duration::from_secs(600),
            context: Duration::from_secs(120),
            long_episode: Duration::from_secs(30 * 60),
            misses_to_fail: 2,
            sleep_gap: Duration::from_secs(5),
            wake_grace: Duration::from_secs(20),
            loss_window: Duration::from_secs(10),
            loss_degraded: 2,
            slow_seconds: 5,
            router_slow_ms: 100.0,
            isp_slow_ms: 150.0,
            internet_slow_ms: 250.0,
            rssi_floor_dbm: -80,
            max_hops: 8,
            retrace_every: Duration::from_secs(15 * 60),
            retrace_after_silent: Duration::from_secs(60),
            internet_targets: vec![Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(8, 8, 8, 8)],
            tcp_fallback_port: 443,
            retention: RecorderRetention::default(),
            disconnected_hold: Duration::from_secs(10 * 60),
            stop_grace: Duration::from_secs(2),
        }
    }
}

impl RecorderConfig {
    /// Every duration divided by `factor` (at least 10 ms), for demo time
    /// scaling. Counts, thresholds and retention are left alone.
    pub fn scaled(&self, factor: u32) -> RecorderConfig {
        let f = factor.max(1);
        let s = |d: Duration| (d / f).max(Duration::from_millis(10));
        RecorderConfig {
            tick: s(self.tick),
            probe_timeout: s(self.probe_timeout),
            rssi_every: s(self.rssi_every),
            dns_every: s(self.dns_every),
            settle: s(self.settle),
            tolerance: s(self.tolerance),
            ring: s(self.ring),
            context: s(self.context),
            long_episode: s(self.long_episode),
            sleep_gap: s(self.sleep_gap),
            wake_grace: s(self.wake_grace),
            loss_window: s(self.loss_window),
            retrace_every: s(self.retrace_every),
            retrace_after_silent: s(self.retrace_after_silent),
            disconnected_hold: s(self.disconnected_hold),
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_demo_scaling_of_the_hold_and_wake_grace() {
        let d = RecorderConfig::default();
        assert_eq!(d.disconnected_hold, Duration::from_secs(600));
        assert_eq!(d.wake_grace, Duration::from_secs(20));
        let s = d.scaled(10);
        assert_eq!(s.disconnected_hold, Duration::from_secs(60));
        assert_eq!(s.wake_grace, Duration::from_secs(2));
    }

    /// The first lookup at or after `fault`, with lookups every `every` from `last_ok`.
    fn first_lookup_after(last_ok: Duration, every: Duration, fault: Duration) -> Duration {
        let mut at = last_ok;
        while at < fault {
            at += every;
        }
        at
    }

    #[test]
    fn a_dns_outage_is_seen_within_the_3_s_detection_target() {
        // The dns-down lab script, run 0 (phase 571 ms, shift 4 s): the last
        // good lookup was at 50.571 s and DNS stopped answering at 54 s. The
        // first missed lookup, where the episode starts, must come within
        // spec 7's 3 s, and so must it for a fault right after any lookup.
        let d = RecorderConfig::default();
        let fault = Duration::from_millis(54_000);
        let seen = first_lookup_after(Duration::from_millis(50_571), d.dns_every, fault);
        assert!(seen - fault <= Duration::from_secs(3), "seen {seen:?}");
        let worst = first_lookup_after(Duration::ZERO, d.dns_every, Duration::from_millis(1));
        assert!(
            worst - Duration::from_millis(1) <= Duration::from_secs(3),
            "{worst:?}"
        );
    }

    #[test]
    fn ms_saturates() {
        assert_eq!(ms(Duration::from_millis(1500)), 1500);
        assert_eq!(ms(Duration::MAX), i64::MAX);
    }
}
