//! Which internet target to check each second (pure).
//!
//! The recorder takes the internet targets in turn. A target can be
//! unreachable on one line alone (blocked or misrouted there) while the
//! internet works, and checking it would read as endless loss. So a target
//! that fails (ping and TCP both) while another target was last seen
//! answering is set aside: for a minute at first, doubling each time it fails
//! again on its return, up to an hour. While the other targets fail too, it is
//! never set aside, so a real internet outage is seen on every target. The
//! last target is never set aside.

const FIRST_MS: i64 = 60_000;
const MAX_MS: i64 = 3_600_000;

pub(crate) struct Targets {
    next: usize,
    /// Per target: whether its last check answered (`None` before any).
    last: Vec<Option<bool>>,
    until: Vec<Option<i64>>,
    strikes: Vec<u32>,
}

impl Targets {
    pub fn new(n: usize) -> Self {
        Self {
            next: 0,
            last: vec![None; n],
            until: vec![None; n],
            strikes: vec![0; n],
        }
    }

    /// Forgets everything (a new network).
    pub fn reset(&mut self) {
        *self = Self::new(self.last.len());
    }

    fn set_aside(&self, i: usize, now: i64) -> bool {
        self.until[i].is_some_and(|u| now < u)
    }

    /// The target to check now, in turn among those not set aside.
    pub fn pick(&mut self, now: i64) -> Option<usize> {
        let n = self.last.len();
        if n == 0 {
            return None;
        }
        let i = (0..n)
            .map(|k| (self.next + k) % n)
            .find(|&i| !self.set_aside(i, now))
            .unwrap_or(self.next % n);
        self.next = i + 1;
        Some(i)
    }

    /// Records target `i`'s check. When it failed while another target, not
    /// set aside, was last seen answering, it is set aside; returns how many
    /// times in a row that has happened.
    pub fn note(&mut self, i: usize, answered: bool, now: i64) -> Option<u32> {
        self.last[i] = Some(answered);
        if answered {
            self.strikes[i] = 0;
            self.until[i] = None;
            return None;
        }
        let others_answer = (0..self.last.len())
            .any(|j| j != i && !self.set_aside(j, now) && self.last[j] != Some(false));
        if !others_answer {
            return None;
        }
        self.strikes[i] += 1;
        let ms = (FIRST_MS << (self.strikes[i] - 1).min(6)).min(MAX_MS);
        self.until[i] = Some(now + ms);
        Some(self.strikes[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_take_turns() {
        let mut t = Targets::new(2);
        let picks: Vec<_> = (0..4).map(|s| t.pick(s * 1000).unwrap()).collect();
        assert_eq!(picks, [0, 1, 0, 1]);
    }

    #[test]
    fn a_target_that_fails_while_the_other_answers_is_set_aside_longer_each_time() {
        let mut t = Targets::new(2);
        assert_eq!(t.pick(0), Some(0));
        assert_eq!(t.note(0, false, 0), Some(1));
        // Only the other target for the next minute.
        for s in 1..60 {
            assert_eq!(t.pick(s * 1000), Some(1));
            t.note(1, true, s * 1000);
        }
        // Back after a minute, fails again: two minutes.
        assert_eq!(t.pick(60_000), Some(0));
        assert_eq!(t.note(0, false, 60_000), Some(2));
        assert_eq!(t.pick(179_000), Some(1));
        assert_eq!(t.pick(180_000), Some(0));
        // At most an hour.
        for k in 3..12 {
            t.note(0, false, 0);
            assert_eq!(t.strikes[0], k);
        }
        assert_eq!(t.until[0], Some(MAX_MS));
        // Answering brings it back for good.
        t.note(0, true, 0);
        assert_eq!(t.until[0], None);
        assert_eq!(t.strikes[0], 0);
    }

    #[test]
    fn a_target_is_not_set_aside_while_the_others_fail_too() {
        // Both were last seen failing (an outage under way).
        let mut t = Targets::new(2);
        t.last = vec![Some(false), Some(false)];
        assert_eq!(t.note(0, false, 1000), None);
        assert_eq!(t.note(1, false, 1500), None);
        assert_eq!(t.pick(2000), Some(0));
        assert_eq!(t.pick(3000), Some(1));
    }

    #[test]
    fn the_last_target_is_never_set_aside() {
        let mut t = Targets::new(2);
        assert_eq!(t.note(0, false, 0), Some(1));
        assert_eq!(t.note(1, false, 1000), None);
        let mut one = Targets::new(1);
        assert_eq!(one.note(0, false, 0), None);
        assert_eq!(one.pick(1000), Some(0));
    }
}
