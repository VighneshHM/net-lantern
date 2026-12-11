//! The lab-script format, validation, and building the scenario to run.

use std::path::Path;

use netlantern_core::recorder::{Confidence, Culprit, EpisodeKind, SubCause};
use netlantern_platform::SimNetwork;
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum LabError {
    #[error("{file}: {problem}")]
    Script { file: String, problem: String },
    #[error("{0}")]
    Usage(String),
    #[error("cannot read {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LabScript {
    pub name: String,
    pub description: String,
    pub base: String,
    #[serde(default)]
    pub timeline: Vec<Value>,
    #[serde(default)]
    pub link_events: Vec<Value>,
    #[serde(default)]
    pub sleep: Option<Sleep>,
    pub run_s: u64,
    pub expect: Vec<Expected>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Sleep {
    pub at_ms: u64,
    pub for_s: u64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expected {
    pub at_s: u64,
    pub kind: EpisodeKind,
    pub culprit: Culprit,
    #[serde(default)]
    pub sub_cause: Option<SubCause>,
    #[serde(default)]
    pub confidence: Option<Confidence>,
}

/// A script with its base scenario's JSON, ready to run.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub script: LabScript,
    pub base_json: String,
}

const TARGETS: [&str; 7] = ["ip", "hop", "host", "wifi", "interface", "dns", "portal"];

/// Faults may start at 0 (a whole-run condition) or after the quick scan.
const EARLIEST_FAULT_S: u64 = 40;
/// Time the recorder needs after the last fault to settle.
const SETTLE_S: u64 = 20;

fn script_err(file: &str, problem: impl Into<String>) -> LabError {
    LabError::Script {
        file: file.to_string(),
        problem: problem.into(),
    }
}

fn start_ok(s: u64) -> bool {
    s == 0 || s >= EARLIEST_FAULT_S
}

/// Check each expectation's enum words, so a typo names the field.
fn check_expect_words(file: &str, root: &Value) -> Result<(), LabError> {
    fn word<T: serde::de::DeserializeOwned>(v: &Value) -> bool {
        serde_json::from_value::<T>(v.clone()).is_ok()
    }
    let Some(list) = root.get("expect").and_then(Value::as_array) else {
        return Ok(());
    };
    for (i, e) in list.iter().enumerate() {
        let checks: [(&str, bool); 4] = [
            ("kind", e.get("kind").is_none_or(word::<EpisodeKind>)),
            ("culprit", e.get("culprit").is_none_or(word::<Culprit>)),
            (
                "sub_cause",
                e.get("sub_cause")
                    .is_none_or(|v| v.is_null() || word::<SubCause>(v)),
            ),
            (
                "confidence",
                e.get("confidence")
                    .is_none_or(|v| v.is_null() || word::<Confidence>(v)),
            ),
        ];
        for (field, ok) in checks {
            if !ok {
                return Err(script_err(
                    file,
                    format!("expect entry {i}: unknown {field} {}", e[field]),
                ));
            }
        }
    }
    Ok(())
}

impl LabScript {
    pub fn parse(file: &str, json: &str) -> Result<LabScript, LabError> {
        let root: Value =
            serde_json::from_str(json).map_err(|e| script_err(file, e.to_string()))?;
        check_expect_words(file, &root)?;
        let script: LabScript =
            serde_json::from_value(root).map_err(|e| script_err(file, e.to_string()))?;
        script.validate(file)?;
        Ok(script)
    }

    fn validate(&self, file: &str) -> Result<(), LabError> {
        let stem = file.strip_suffix(".json").unwrap_or(file);
        if self.name != stem {
            return Err(script_err(
                file,
                format!("name \"{}\" must equal the file name \"{stem}\"", self.name),
            ));
        }
        let mut latest = 0u64;
        for (n, entry) in self.timeline.iter().enumerate() {
            let targets = TARGETS.iter().filter(|t| entry.get(**t).is_some()).count();
            if targets != 1 {
                return Err(script_err(
                    file,
                    format!(
                        "timeline entry {n} must set exactly one of {}",
                        TARGETS.join(", ")
                    ),
                ));
            }
            let from = entry
                .get("from_s")
                .and_then(Value::as_u64)
                .ok_or_else(|| script_err(file, format!("timeline entry {n} needs a from_s")))?;
            if !start_ok(from) {
                return Err(script_err(
                    file,
                    format!("timeline entry {n}: faults must start at 0 or at 40 s or later"),
                ));
            }
            latest = latest.max(from);
            if let Some(until) = entry.get("until_s").and_then(Value::as_u64) {
                latest = latest.max(until);
            }
        }
        for (n, event) in self.link_events.iter().enumerate() {
            let at = event
                .get("at_s")
                .and_then(Value::as_u64)
                .ok_or_else(|| script_err(file, format!("link event {n} needs an at_s")))?;
            if !start_ok(at) {
                return Err(script_err(
                    file,
                    format!("link event {n}: faults must start at 0 or at 40 s or later"),
                ));
            }
            latest = latest.max(at);
        }
        for e in &self.expect {
            latest = latest.max(e.at_s);
        }
        if self.run_s < latest + SETTLE_S {
            return Err(script_err(
                file,
                format!(
                    "run_s {} must be at least {SETTLE_S} s after the last fault or expectation ({latest} s)",
                    self.run_s
                ),
            ));
        }
        if self.expect.windows(2).any(|w| w[0].at_s > w[1].at_s) {
            return Err(script_err(
                file,
                "expect must be in order of at_s".to_string(),
            ));
        }
        Ok(())
    }

    /// The base with the script's timeline and link events appended, shifted by `shift_s`.
    pub fn scenario_json(&self, base_json: &str, shift_s: u64) -> String {
        let Ok(mut base) = serde_json::from_str::<Value>(base_json) else {
            return base_json.to_string();
        };
        let Some(obj) = base.as_object_mut() else {
            return base_json.to_string();
        };
        append(
            obj,
            "timeline",
            &self.timeline,
            &["from_s", "until_s"],
            shift_s,
        );
        append(obj, "link_events", &self.link_events, &["at_s"], shift_s);
        base.to_string()
    }
}

fn append(
    obj: &mut serde_json::Map<String, Value>,
    key: &str,
    items: &[Value],
    shifted: &[&str],
    shift_s: u64,
) {
    let list = obj
        .entry(key.to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    let Some(list) = list.as_array_mut() else {
        return;
    };
    for item in items {
        let mut item = item.clone();
        for field in shifted {
            if let Some(n) = item.get(*field).and_then(Value::as_u64) {
                // A start of 0 is a whole-run condition and stays 0.
                if n == 0 && *field != "until_s" {
                    continue;
                }
                item[*field] = Value::from(n + shift_s);
            }
        }
        list.push(item);
    }
}

/// Every `*.json` directly in `dir` (not `base/`), sorted by name, each with its base read from `dir/base/<base>.json`.
pub fn load_scripts(dir: &Path) -> Result<Vec<Loaded>, LabError> {
    let io = |path: &Path, source| LabError::Io {
        path: path.display().to_string(),
        source,
    };
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(|e| io(dir, e))? {
        let path = entry.map_err(|e| io(dir, e))?.path();
        if path.is_file() && path.extension().is_some_and(|x| x == "json") {
            files.push(path);
        }
    }
    files.sort();
    let mut loaded = Vec::new();
    for path in files {
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let text = std::fs::read_to_string(&path).map_err(|e| io(&path, e))?;
        let script = LabScript::parse(&file, &text)?;
        let base_path = dir.join("base").join(format!("{}.json", script.base));
        let base_json = match std::fs::read_to_string(&base_path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(script_err(&file, format!("base {} not found", script.base)));
            }
            Err(e) => return Err(io(&base_path, e)),
        };
        SimNetwork::from_json(&script.scenario_json(&base_json, 0))
            .map_err(|e| script_err(&file, e.to_string()))?;
        loaded.push(Loaded { script, base_json });
    }
    Ok(loaded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use netlantern_core::recorder::{Confidence, Culprit};

    const ROUTER_DOWN: &str = r#"{
  "name": "router-down",
  "description": "The router stops answering ping and ARP while this PC stays on Ethernet.",
  "base": "ethernet-cgnat",
  "timeline": [
    { "ip": "192.168.1.1", "from_s": 50, "until_s": 80, "set": { "ping_ms": null, "arp": false } }
  ],
  "link_events": [],
  "sleep": null,
  "run_s": 130,
  "expect": [
    { "at_s": 50, "kind": "outage", "culprit": "router", "confidence": "high" }
  ]
}"#;

    fn with(edit: impl FnOnce(&mut Value)) -> String {
        let mut v: Value = serde_json::from_str(ROUTER_DOWN).unwrap();
        v["name"] = "x".into();
        edit(&mut v);
        v.to_string()
    }

    fn problem(json: &str) -> String {
        match LabScript::parse("x.json", json) {
            Err(LabError::Script { file, problem }) => {
                assert_eq!(file, "x.json");
                problem
            }
            other => panic!("expected a script error, got {other:?}"),
        }
    }

    #[test]
    fn parses_the_router_down_example() {
        let s = LabScript::parse("router-down.json", ROUTER_DOWN).unwrap();
        assert_eq!(s.expect[0].culprit, Culprit::Router);
        assert_eq!(s.expect[0].confidence, Some(Confidence::High));
        assert_eq!(s.run_s, 130);
    }

    #[test]
    fn scenario_json_appends_and_shifts() {
        let script = LabScript::parse(
            "x.json",
            &with(|v| {
                v["timeline"] = serde_json::json!([
                    {"ip": "192.168.1.1", "from_s": 50, "until_s": 80, "every_s": 10, "set": {}}
                ]);
                v["link_events"] = serde_json::json!([
                    {"at_s": 50, "event": {"type": "wifi_connected", "bssid": "AA:BB:CC:00:00:02"}}
                ]);
            }),
        )
        .unwrap();
        let base = r#"{"timeline":[{"ip":"192.168.1.1","from_s":0,"set":{}}]}"#;
        let out: Value = serde_json::from_str(&script.scenario_json(base, 3)).unwrap();
        let t = out["timeline"].as_array().unwrap();
        assert_eq!(t.len(), 2);
        assert_eq!(t[0]["from_s"], 0);
        assert_eq!(t[1]["from_s"], 53);
        assert_eq!(t[1]["until_s"], 83);
        assert_eq!(t[1]["every_s"], 10);
        assert_eq!(out["link_events"][0]["at_s"], 53);
    }

    #[test]
    fn a_whole_run_entry_is_not_shifted() {
        let script = LabScript::parse(
            "x.json",
            &with(|v| {
                v["timeline"] = serde_json::json!([
                    {"ip": "192.168.1.1", "from_s": 0, "until_s": 60, "set": {}}
                ]);
                v["link_events"] = serde_json::json!([
                    {"at_s": 0, "event": {"type": "wifi_connected", "bssid": "AA:BB:CC:00:00:02"}}
                ]);
            }),
        )
        .unwrap();
        let out: Value = serde_json::from_str(&script.scenario_json("{}", 3)).unwrap();
        assert_eq!(out["timeline"][0]["from_s"], 0);
        assert_eq!(out["timeline"][0]["until_s"], 63);
        assert_eq!(out["link_events"][0]["at_s"], 0);
    }

    #[test]
    fn a_bad_script_names_the_file_and_the_problem() {
        let p = problem(&with(|v| v["expect"][0]["culprit"] = "modem".into()));
        assert!(p.contains("culprit"), "{p}");
        let p = problem(&with(|v| {
            v["timeline"] = serde_json::json!([{"from_s": 50, "set": {}}]);
        }));
        assert!(p.contains("timeline"), "{p}");
        let p = problem(&with(|v| v["timeline"][0]["from_s"] = 10.into()));
        assert!(p.contains("40 s"), "{p}");
        let p = problem(&with(|v| v["run_s"] = 60.into()));
        assert!(p.contains("run_s"), "{p}");
        let p = problem(&with(|v| v["surprise"] = 1.into()));
        assert!(p.contains("unknown field"), "{p}");
    }

    #[test]
    fn a_script_must_be_ordered_and_named_for_its_file() {
        let p = problem(&with(|v| {
            v["expect"] = serde_json::json!([
                {"at_s": 70, "kind": "outage", "culprit": "router"},
                {"at_s": 50, "kind": "outage", "culprit": "router"}
            ]);
        }));
        assert!(p.contains("order"), "{p}");
        assert!(LabScript::parse("other.json", &with(|_| {})).is_err());
    }

    #[test]
    fn a_missing_base_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("x.json"),
            with(|v| v["base"] = "nope".into()),
        )
        .unwrap();
        match load_scripts(dir.path()) {
            Err(LabError::Script { file, problem }) => {
                assert_eq!(file, "x.json");
                assert!(problem.contains("base nope not found"), "{problem}");
            }
            other => panic!("expected a script error, got {other:?}"),
        }
    }
}
