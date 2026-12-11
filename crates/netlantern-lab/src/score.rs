//! Scoring lab runs: pairing expected and actual episodes, the confusion
//! matrix and the text report.

use std::collections::BTreeMap;

use netlantern_core::recorder::Culprit;

use crate::{Actual, Expected, Jitter};

/// What an episode is classed as: a culprit, or `None` for "no episode".
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Class {
    Culprit(Culprit),
    None,
}

/// One paired (or missed, or extra) episode.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub expected: Class,
    pub actual: Class,
    pub ok: bool,
    pub why: Option<String>,
}

/// Pairs and checks per the plan's scoring rules. `why` names the first failed check.
pub fn score(expect: &[Expected], actual: &[Actual], shift_s: u64) -> Vec<Mark> {
    let mut marks = Vec::new();
    for i in 0..expect.len().max(actual.len()) {
        marks.push(match (expect.get(i), actual.get(i)) {
            (Some(e), Some(a)) => {
                let why = first_failure(e, a, shift_s);
                Mark {
                    expected: Class::Culprit(e.culprit),
                    actual: Class::Culprit(a.culprit),
                    ok: why.is_none(),
                    why,
                }
            }
            (Some(e), None) => Mark {
                expected: Class::Culprit(e.culprit),
                actual: Class::None,
                ok: false,
                why: Some("missed".into()),
            },
            (None, Some(a)) => Mark {
                expected: Class::None,
                actual: Class::Culprit(a.culprit),
                ok: false,
                why: Some("extra".into()),
            },
            (None, None) => unreachable!(),
        });
    }
    marks
}

/// The name of the first check the pair fails, if any.
fn first_failure(e: &Expected, a: &Actual, shift_s: u64) -> Option<String> {
    if e.culprit != a.culprit {
        return Some("culprit".into());
    }
    if e.kind != a.kind {
        return Some("kind".into());
    }
    if e.sub_cause.is_some() && e.sub_cause != a.sub_cause {
        return Some("sub-cause".into());
    }
    if e.confidence.is_some_and(|c| c != a.confidence) {
        return Some("confidence".into());
    }
    let fault_ms = (e.at_s + shift_s) as i64 * 1000;
    let delay_ms = a.started_ms - fault_ms;
    if delay_ms > 3000 {
        return Some(format!(
            "started {:.1} s after the fault",
            delay_ms as f64 / 1000.0
        ));
    }
    if delay_ms < -1000 {
        return Some(format!(
            "started {:.1} s before the fault",
            -delay_ms as f64 / 1000.0
        ));
    }
    None
}

/// Short column/row label for a class.
fn label(c: Class) -> &'static str {
    match c {
        Class::None => "none",
        Class::Culprit(c) => match c {
            Culprit::WifiConnection => "wifi",
            Culprit::Adapter => "adapter",
            Culprit::Router => "router",
            Culprit::ModemOrUpstream => "upstream",
            Culprit::Isp => "isp",
            Culprit::InternetBeyond => "beyond",
            Culprit::WiderInternet => "wider",
            Culprit::Dns => "dns",
            Culprit::SignInPage => "signin",
            Culprit::NotSure => "notsure",
        },
    }
}

fn is_isp_side(c: Class) -> bool {
    matches!(
        c,
        Class::Culprit(Culprit::Isp) | Class::Culprit(Culprit::InternetBeyond)
    )
}

const CLASSES: [Class; 11] = [
    Class::Culprit(Culprit::WifiConnection),
    Class::Culprit(Culprit::Adapter),
    Class::Culprit(Culprit::Router),
    Class::Culprit(Culprit::ModemOrUpstream),
    Class::Culprit(Culprit::Isp),
    Class::Culprit(Culprit::InternetBeyond),
    Class::Culprit(Culprit::WiderInternet),
    Class::Culprit(Culprit::Dns),
    Class::Culprit(Culprit::SignInPage),
    Class::Culprit(Culprit::NotSure),
    Class::None,
];

#[derive(Clone, Debug)]
pub struct Failure {
    pub script: String,
    pub run: u32,
    pub jitter: Jitter,
    pub why: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub runs: u32,
    pub correct: u32,
    pub wrong_isp_side: u32,
    pub matrix: BTreeMap<(Class, Class), u32>,
    /// Per script: (runs, correct).
    pub scripts: BTreeMap<String, (u32, u32)>,
    /// Each failed run: script, run index, jitter, and its non-ok marks (or the error text).
    pub failures: Vec<Failure>,
    pub seed: u64,
}

impl Report {
    pub fn add(&mut self, script: &str, run: u32, j: Jitter, outcome: Result<Vec<Mark>, String>) {
        self.runs += 1;
        let entry = self.scripts.entry(script.to_string()).or_default();
        entry.0 += 1;
        let why = match outcome {
            Ok(marks) => {
                for m in &marks {
                    *self.matrix.entry((m.expected, m.actual)).or_default() += 1;
                    if m.expected != m.actual && is_isp_side(m.actual) {
                        self.wrong_isp_side += 1;
                    }
                }
                marks
                    .iter()
                    .filter(|m| !m.ok)
                    .map(|m| m.why.clone().unwrap_or_default())
                    .collect()
            }
            Err(text) => vec![text],
        };
        if why.is_empty() {
            entry.1 += 1;
            self.correct += 1;
        } else {
            self.failures.push(Failure {
                script: script.to_string(),
                run,
                jitter: j,
                why,
            });
        }
    }

    /// Correct runs over all runs; `None` when there were no runs.
    pub fn accuracy(&self) -> Option<f64> {
        (self.runs > 0).then(|| f64::from(self.correct) / f64::from(self.runs))
    }

    pub fn render(&self) -> String {
        use std::fmt::Write;
        let mut out = String::new();
        for (name, (runs, correct)) in &self.scripts {
            let _ = writeln!(out, "{name}  {correct}/{runs}");
        }
        let cols: Vec<Class> = CLASSES
            .iter()
            .copied()
            .filter(|c| self.matrix.iter().any(|((_, a), n)| a == c && *n > 0))
            .collect();
        if !cols.is_empty() {
            out.push('\n');
            let _ = write!(out, "{:<10}", "expected");
            for c in &cols {
                let _ = write!(out, "{:>9}", label(*c));
            }
            out.push('\n');
            for row in CLASSES {
                if !self.matrix.iter().any(|((e, _), n)| *e == row && *n > 0) {
                    continue;
                }
                let _ = write!(out, "{:<10}", label(row));
                for c in &cols {
                    let _ = write!(
                        out,
                        "{:>9}",
                        self.matrix.get(&(row, *c)).copied().unwrap_or(0)
                    );
                }
                out.push('\n');
            }
            out.push('\n');
        }
        match self.accuracy() {
            Some(a) => {
                let _ = writeln!(
                    out,
                    "Accuracy: {:.1}% ({}/{} runs), seed {}",
                    a * 100.0,
                    self.correct,
                    self.runs,
                    self.seed
                );
            }
            None => out.push_str("Accuracy: no runs\n"),
        }
        let _ = writeln!(out, "Wrong ISP-side verdicts: {}", self.wrong_isp_side);
        for f in &self.failures {
            let _ = writeln!(
                out,
                "{} run {} (phase {} ms, shift {} s): {}",
                f.script,
                f.run,
                f.jitter.phase_ms,
                f.jitter.shift_s,
                f.why.join("; ")
            );
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use netlantern_core::recorder::{Confidence, EpisodeKind, SubCause};

    fn exp(at_s: u64, culprit: Culprit) -> Expected {
        Expected {
            at_s,
            kind: EpisodeKind::Outage,
            culprit,
            sub_cause: None,
            confidence: None,
        }
    }

    fn act(started_ms: i64, culprit: Culprit) -> Actual {
        Actual {
            started_ms,
            kind: EpisodeKind::Outage,
            culprit,
            sub_cause: None,
            confidence: Confidence::High,
        }
    }

    fn jit() -> Jitter {
        Jitter {
            phase_ms: 0,
            shift_s: 0,
        }
    }

    #[test]
    fn an_exact_match_is_correct() {
        let marks = score(
            &[exp(50, Culprit::Router)],
            &[act(51_000, Culprit::Router)],
            0,
        );
        assert_eq!(marks.len(), 1);
        assert!(marks[0].ok);
        assert_eq!(marks[0].why, None);
    }

    #[test]
    fn the_wrong_culprit_is_a_mismatch_in_the_matrix() {
        let marks = score(&[exp(50, Culprit::Router)], &[act(51_000, Culprit::Isp)], 0);
        assert!(!marks[0].ok);
        assert_eq!(marks[0].why.as_deref(), Some("culprit"));
        let mut r = Report::default();
        r.add("s", 0, jit(), Ok(marks));
        assert_eq!(
            r.matrix[&(
                Class::Culprit(Culprit::Router),
                Class::Culprit(Culprit::Isp)
            )],
            1
        );
        assert_eq!(r.wrong_isp_side, 1);
    }

    #[test]
    fn a_late_start_fails_timing() {
        let marks = score(
            &[exp(50, Culprit::Router)],
            &[act(54_500, Culprit::Router)],
            0,
        );
        assert!(!marks[0].ok);
        assert!(marks[0].why.as_ref().unwrap().contains("4.5 s after"));
        let marks = score(
            &[exp(50, Culprit::Router)],
            &[act(54_500, Culprit::Router)],
            2,
        );
        assert!(marks[0].ok);
    }

    #[test]
    fn missing_and_extra_episodes_use_none() {
        let marks = score(
            &[exp(50, Culprit::Router), exp(80, Culprit::Dns)],
            &[act(51_000, Culprit::Router)],
            0,
        );
        assert_eq!(marks.len(), 2);
        assert_eq!(marks[1].expected, Class::Culprit(Culprit::Dns));
        assert_eq!(marks[1].actual, Class::None);
        assert!(!marks[1].ok);
        assert_eq!(marks[1].why.as_deref(), Some("missed"));

        let marks = score(&[], &[act(51_000, Culprit::Router)], 0);
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].expected, Class::None);
        assert_eq!(marks[0].actual, Class::Culprit(Culprit::Router));
        assert!(!marks[0].ok);
        assert_eq!(marks[0].why.as_deref(), Some("extra"));
    }

    #[test]
    fn unchecked_fields_are_ignored() {
        let mut a = act(51_000, Culprit::Router);
        a.sub_cause = Some(SubCause::ThisPcDisconnected);
        a.confidence = Confidence::Medium;
        let marks = score(&[exp(50, Culprit::Router)], &[a.clone()], 0);
        assert!(marks[0].ok);

        let mut e = exp(50, Culprit::Router);
        e.sub_cause = Some(SubCause::AccessPointWentAway);
        let marks = score(&[e.clone()], &[a.clone()], 0);
        assert_eq!(marks[0].why.as_deref(), Some("sub-cause"));
        e.sub_cause = None;
        e.confidence = Some(Confidence::High);
        let marks = score(&[e], &[a], 0);
        assert_eq!(marks[0].why.as_deref(), Some("confidence"));
    }

    #[test]
    fn not_sure_is_correct_only_when_expected() {
        let marks = score(
            &[exp(50, Culprit::NotSure)],
            &[act(51_000, Culprit::NotSure)],
            0,
        );
        assert!(marks[0].ok);
        let marks = score(
            &[exp(50, Culprit::Router)],
            &[act(51_000, Culprit::NotSure)],
            0,
        );
        assert!(!marks[0].ok);
    }

    #[test]
    fn an_empty_report_has_no_accuracy() {
        let r = Report::default();
        assert_eq!(r.accuracy(), None);
        assert!(r.render().contains("Accuracy: no runs"));
    }

    #[test]
    fn render_shows_totals_and_failures() {
        let mut r = Report {
            seed: 1,
            ..Report::default()
        };
        let good = score(
            &[exp(50, Culprit::Router)],
            &[act(51_000, Culprit::Router)],
            0,
        );
        r.add("router-outage", 0, jit(), Ok(good));
        let bad = score(&[exp(50, Culprit::Router)], &[act(51_000, Culprit::Isp)], 0);
        r.add("router-outage", 1, jit(), Ok(bad));
        let text = r.render();
        assert!(text.contains("Accuracy: 50.0% (1/2 runs)"), "{text}");
        assert!(text.contains("Wrong ISP-side verdicts: 1"), "{text}");
        assert!(text.contains("router-outage run 1"), "{text}");
        assert!(text.contains("router-outage  1/2"), "{text}");
    }
}
