# Phase 8b checkpoint

Things to run yourself. Write what happened on each "Result:" line. Nothing here changes the repository except the results file and the README line in step 5.

Build with a separate target dir so a running Net Lantern is never in the way (do not kill it):

```powershell
$env:CARGO_TARGET_DIR = "C:\Users\vighn\AppData\Local\Temp\nl-target"
```

1. **Run the simulated bench** and confirm 100%: `cargo run -p xtask -- recorder-bench --runs 30`. It should print "Accuracy: 100.0% (810/810 runs)" and "Wrong ISP-side verdicts: 0".

Result:

2. **Decide whether a late-disconnect `router` counts as correct for R1 and R3 before logging runs.** When Windows reports the Wi-Fi disconnect more than 1.5 s after pings stopped, the recorder names the router at medium confidence with mixed evidence. The runbook currently accepts it when the stored evidence shows the late disconnect.

Result:

3. **Do each runbook case you can, at least once** ([docs/lab/runbook.md](../lab/runbook.md)), and log each run as a row in [docs/lab/results.md](../lab/results.md).

Result:

4. **Run `cargo run -p xtask -- lab-tally`** and paste the output.

Result:

5. **Update the README's real-network line** ("Measured on real networks") with the tally.

Result:

6. **Sign off the engine changes** listed in spec section 13 (see 13.3): the `dns_every` default (10 s to 2 s) and the 8a behaviours that changed. Say which you accept. Reverting `dns_every` is one commit.

Result:

The 30-run target is cumulative across checkpoints (spec 8, last line): runs logged at earlier checkpoints count, and the target is met at 30 runs, at least 90% correct and 0 wrong ISP-side verdicts.
