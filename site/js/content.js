// Data the three scan sections need. All visible text lives in index.html; only what the
// models compute from is here.
export const STORY_STEPS = ["Discover", "Identify", "Diagnose", "Alert"];
// The demo's six devices (names, vendors and radar spots are the rows in the HTML).
export const DEMO_DEVICES = Array.from({ length: 6 }, (_, i) => ({ isNew: i === 5 }));
// Layer states per example problem: Wi-Fi link, Router, Internet, DNS, Website.
export const DIAG_CASES = {
  slow: ["warn", "ok", "ok", "ok", "ok"],
  dns: ["ok", "ok", "ok", "fail", "skip"],
  provider: ["ok", "ok", "fail", "skip", "skip"],
};
