//! Seeded, stable jitter: no `DefaultHasher`, no random source.

/// How a run is nudged: where in a second the recorder starts, and how many
/// whole seconds every script fault is shifted later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Jitter {
    pub phase_ms: u64,
    pub shift_s: u64,
}

fn fnv1a64(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// One splitmix64 step: advances `state` and returns the draw.
fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// The jitter for run `run` of `script` under `seed`.
pub fn jitter(seed: u64, script: &str, run: u32) -> Jitter {
    let mut state = seed ^ fnv1a64(script) ^ u64::from(run);
    let phase_ms = splitmix64(&mut state) % 1000;
    let shift_s = splitmix64(&mut state) % 5;
    Jitter { phase_ms, shift_s }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn jitter_is_deterministic_and_in_range() {
        assert_eq!(jitter(7, "router-down", 3), jitter(7, "router-down", 3));
        let mut phases = HashSet::new();
        let mut shifts = HashSet::new();
        for run in 0..1000 {
            let j = jitter(7, "router-down", run);
            assert!(j.phase_ms < 1000);
            assert!(j.shift_s <= 4);
            phases.insert(j.phase_ms);
            shifts.insert(j.shift_s);
        }
        assert!(phases.len() >= 4);
        assert!(shifts.len() >= 4);
    }

    #[test]
    fn jitter_differs_by_script_and_run() {
        assert_ne!(jitter(1, "a", 0), jitter(1, "b", 0));
        assert_ne!(jitter(1, "a", 0), jitter(1, "a", 1));
    }
}
