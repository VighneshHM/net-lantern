# Phase 8a checkpoint

Things to run yourself, on your Windows 11 laptop with your real router. Write what happened on each "Result:" line. Items 3 to 6 interrupt your own network for a minute or so; do them when nobody else needs it. Nothing here changes the repository.

Build and run with separate target dirs so a running Net Lantern is never in the way (do not kill it):

```powershell
$env:CARGO_TARGET_DIR = "C:\Users\vighn\AppData\Local\Temp\nl-target"
cargo build --release -p netlantern
```

For items 3 to 8, run a separate copy on its own port and data folder, then read the episodes with the dashboard session it prints:

```powershell
& "$env:CARGO_TARGET_DIR\release\netlantern.exe" --port 47895 --data-dir "$env:TEMP\nl-recorder-check" --no-browser
```

Items 1 and 2 are the two ignored tests that touch the real machine:

```powershell
cargo test -p netlantern-core real_trace_prints_the_route -- --ignored --nocapture
cargo test -p netlantern-platform real_events_print_for_30_s -- --ignored --nocapture
```

1. **Real TTL trace** (`real_trace_prints_the_route`). Does the ISP hop look right? Is it a public or a CGNAT (100.64.0.0/10) address? Does it answer ping at all?

Result:

2. **Real link events** (`real_events_print_for_30_s`) while you toggle Wi-Fi, turn off the router's Wi-Fi, and walk out of range. Which reasons appear? Write down each one. (The Windows reason table lacks AP-deauth and radio-off codes, so a disconnect with no clear reason shows as `Unknown`; say which of your actions did that.)

Result:

3. **Pull the router's WAN cable for 60 s.** One episode, with verdict ISP, internet beyond, or modem or upstream, whichever matches what the line is.

Result:

4. **Power off the router for 60 s.** One episode, "Wi-Fi connection" with "the access point went away" (or "Router" on Ethernet).

Result:

5. **Set an unused DNS server** (a made-up address on your adapter). Verdict DNS. Put the setting back afterwards.

Result:

6. **Sleep the laptop for 5 minutes during a WAN-cable pull.** The episode is cut at the sleep and shows "Not sure (asleep)", not a five-minute outage.

Result:

7. **Footprint numbers.** Measured on the build machine, see below. Run the same 30-minute check on your laptop if you want your own figure, and write both here.

Result:

8. **`GET /api/recorder/episodes`** shows all of the above, each with sensible evidence text. The dashboard session cookie is set by opening the URL that `netlantern.exe` prints; then open `http://127.0.0.1:47895/api/recorder/episodes` in the same browser.

Result:

## Footprint (measured by Claude)

Release build of `netlantern.exe` (HEAD 5275493), run on the build machine against the real network (no `--demo`), own port and throwaway data folder, 30 minutes, 180 samples every 10 s (`Get-Process`, total processor time and working set). The machine has 16 logical cores.

- Average CPU: 0.18% of one core (3.19 s of CPU in 1794 s); 0.011% when normalised by the 16 logical cores.
- Working set: average 29.1 MB, peak 29.7 MB, minimum 28.3 MB (no growth over the run).
- Targets met: below 1% average CPU and below 60 MB RAM. No fallback (adaptive probe rate) was needed.
- Note: the recorder judged two real episodes during the run (an Outage with culprit ISP lasting 43 s about a minute after start, and a Degradation with culprit WiderInternet). They are the first real-network verdicts to look at when you do items 3 and 8.

## Test suite at this checkpoint

- `cargo test --workspace`: 875 passed, 0 failed, 10 ignored (the ignored ones use the real machine or network).
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo fmt --all -- --check`: clean.
- `ui`: `npm run lint` clean; `npm test` 357 passed in 35 files; `npm run build` succeeded.

## Known limits at this checkpoint

These came out of the reviews and are accepted for 8a.

- The stored seconds of an episode include about 120 s before it started and only the roughly 10 s settle tail after it, not 2 minutes of after-context.
- The DNS probe uses the system resolver only.
- After a disconnect the recorder holds `disconnected_hold` (120 s), recording the link as dropped, then idles and drops that open episode unstored. The event `recorder.episode_discarded` is published for any dropped episode that had already published a start.
- Router, Wi-Fi and adapter link events are not tied to a specific adapter, except that Wi-Fi events are ignored while the active interface is wired.
- An episode's `ended_at` is the real recovery time; the episode is stored about 10 s later (after the settle time).
- Delete all data stops, clears and restarts the recorder. Extensions get no reset hook; they can watch `data.reset` on the event bus.
- The Windows reason-code table lacks AP-deauth and radio-off codes, so a disconnect with no clear reason is `Unknown` and the verdict stays neutral ("The Wi-Fi connection dropped"). Item 2 should report which reasons really appear.
