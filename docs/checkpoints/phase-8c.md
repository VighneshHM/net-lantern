# Phase 8c checkpoint

Things to run yourself. Write what happened on each "Result:" line. Items 1 to 3 change nothing in the repository; item 4 is the 0.2.0 release.

Build with a separate target dir so a running Net Lantern is never in the way (do not kill it):

```powershell
$env:CARGO_TARGET_DIR = "$env:TEMP\nl-target"
```

1. **Open `--demo` and read the recorder screen and three episode details for plain wording.** Check the headline, the sub-cause, the missing notes and the evidence lines, and that outages and slow or lossy stretches read as separate things. Read the second-by-second chart too (the shaded episode, the gaps and the miss band under the plot, with its row labels) and the medium-confidence demo episode (`router-wan-then-lan`: "Internet provider (ISP)", medium confidence, with the mixed-evidence note). The controller has already viewed one demo episode's chart in a browser: the shading, gaps and miss band render, and the band labels were fixed in the final review wave.

Result: 2026-12-16, all reads fine. The strip, legend, totals, a Router outage (chart and miss band), the medium-confidence ISP outage and a Sign-in page or DNS episode read plainly; nothing to change.

2. **Run the real build for a day, read the strip and check an episode against what you saw.**

Result: 2026-12-19 and 2026-12-22, two runs on the author's home line. The 19 Dec run stored about 53 "wider internet" episodes, none of them a real drop; they came from scattered single lost pings to 1.1.1.1 and 8.8.8.8, and one 2 s ISP verdict at high confidence came while the router was missing pings too. PR 17 fixed both: lost internet pings count as loss only when a TCP check fails beside them, and a verdict drops to medium confidence when a lower layer also missed pings. The 22 Dec run (12:31 to 17:31, on that build) stored no episodes, against 39 on 19 Dec in the same hours, and router, ISP-hop and DNS checks lost nothing. Reading its aggregates showed the internet layer losing exactly half its checks: on this line 1.1.1.1 had stopped answering ping and TCP while 8.8.8.8 worked, which held one slow-or-lossy episode open all afternoon (an open episode is not stored when the app stops). PR 18 sets such a target aside for a while (spec 14.5). The day run was cut to these two runs for the release; a full day on the final build is left for the next checkpoint.

3. **Repeat the 8b runbook cases the network allows** ([docs/lab/runbook.md](../lab/runbook.md); spec section 8: the runbook is repeated at every checkpoint). Log each run in [docs/lab/results.md](../lab/results.md).

Result: 2026-12-22, 5 runs logged (R1, R3, R8, R10 and an extra with this PC's Wi-Fi turned off), all 5 verdicts correct, 0 wrong ISP-side verdicts; the tally's target (30 runs) is not met yet. R6 was skipped: the router is a fibre ONT and its WAN side can't be unplugged. The runs found three engine faults, fixed in PRs 14 to 16 (spec 14.5): a false ISP outage at every start, an episode blamed on the one before it, and capped pings on a phone hotspot read as faults. R2, R4, R9 and R11 are left for later checkpoints.

4. **Do the release per [docs/RELEASING.md](../RELEASING.md).** Branch `release/0.2.0` from `test` and bump `Cargo.toml` and `apps/desktop/src-tauri/Cargo.toml` to `0.2.0`. Retitle the CHANGELOG "Unreleased" to "0.2.0" and add a fresh empty "## Unreleased" above it. Merge `release/0.2.0` into `test`, then open the release pull request from `test` into `main` and merge it. Tag `main` (`v0.2.0`) and publish the draft.

Result: 2027-01-01, 0.2.0 released. `release/0.2.0` was merged into `test` (PR 19) and `test` into `main` (PR 20). `v0.2.0` was tagged on `main` at 94e00d9, and the Release workflow's draft was published. Two CI failures on the release branch were fixed on the way: an unneeded `mut` in a new recorder test, and a demo e2e test that hard-coded version 0.1.0 (it now accepts any version).

5. **Then start the private half's plan in `net-lantern-pro`.**

Result:
