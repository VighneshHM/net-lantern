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

7. **Footprint numbers.** Measured by Claude on the machine the implementer ran on (16 logical cores; it is not known whether that is your laptop), see below. Run the same 30-minute check on your laptop if you want your own figure, and write both here.

Result:

8. **`GET /api/recorder/episodes`** shows all of the above, each with sensible evidence text. The dashboard session cookie is set by opening the URL that `netlantern.exe` prints; then open `http://127.0.0.1:47895/api/recorder/episodes` in the same browser. Also inspect the two episodes from the footprint run (an Outage with culprit ISP lasting 43 s, and a Degradation with culprit WiderInternet; see the note below): they were never investigated and may be false positives. They are in the throwaway data folder of that run if it still exists; otherwise say whether a 30-minute run of the current build on your line records anything similar, and whether your line had a real problem at the time.

Result:

## Footprint (measured by Claude)

Release build of `netlantern.exe` (HEAD 5275493), run on the machine the implementer ran on (16 logical cores; not confirmed to be your laptop) against the real network (no `--demo`), own port and throwaway data folder, 30 minutes, 180 samples every 10 s (`Get-Process`, total processor time and working set). The figures come from process metrics and the log only: `/api/recorder/status` answered 401 to Claude's session during the run, so nothing was read through the API.

- Average CPU: 0.18% of one core (3.19 s of CPU in 1794 s); 0.011% when normalised by the 16 logical cores.
- Working set: average 29.1 MB, peak 29.7 MB, minimum 28.3 MB (no growth over the run).
- Targets met: below 1% average CPU and below 60 MB RAM. No fallback (adaptive probe rate) was needed.
- Note: the log shows the recorder judged two real episodes during the run: an Outage with culprit ISP lasting 43 s about a minute after start, and a Degradation with culprit WiderInternet. Neither was investigated, so both are unconfirmed and may be false positives. The ISP one fits a fault fixed after the final review (an ISP hop that stops answering pings while the internet still answers was recorded as an ISP outage), so it may not recur with the current build. Item 8 asks you to inspect them.

## Test suite at this checkpoint

- `cargo test --workspace`: 897 passed, 0 failed, 10 ignored (the ignored ones use the real machine or network), after the final-review fixes.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo fmt --all -- --check`: clean.
- `ui`: `npm run lint` clean; `npm test` 357 passed in 35 files; `npm run build` succeeded (from the Task 10 run; the final-review fixes did not touch `ui`).

## Known limits at this checkpoint

These came out of the reviews and are accepted for 8a.

- The stored seconds of an episode include about 120 s before it started and only the roughly 10 s settle tail after it, not 2 minutes of after-context (a deviation from spec 5.1, recorded in spec 12.6).
- The DNS probe sends one lookup straight to the interface's first DNS server, not through the system resolver, and does not fall back to 1.1.1.1 on failure (both deviations from spec 5.1). DNS fails only on two missed lookups in a row; after a miss the next lookup runs on the next tick, and the 10 s cadence resumes once lookups answer.
- An ISP or upstream hop that stops answering pings while the internet still answers is no episode (ISP routers rate-limit ICMP; a VPN or removed modem leaves a stale hop). Its silence is kept as evidence and counts once the internet fails too. A pure ISP-hop outage with working internet is therefore not recorded.
- After a disconnect the recorder holds `disconnected_hold` (10 min), recording the link as dropped. Past that the open episode is judged and stored as it stands (its last line says the connection was still down), and the recorder idles until a network comes back. The event `recorder.episode_discarded` is published only for an episode dropped by a network switch or by stopping the recorder, after it had published a start.
- After a sleep, seconds with no link are not recorded for up to `wake_grace` (20 s), until the link is back, and disconnects in that time are ignored; a genuine drop right at wake is missed for up to 20 s.
- Router, Wi-Fi and adapter link events are not tied to a specific adapter, except that Wi-Fi events are ignored while the active interface is wired.
- An episode's `ended_at` is the real recovery time; the episode is stored about 10 s later (after the settle time).
- Delete all data stops, clears and restarts the recorder. Extensions get no reset hook; they can watch `data.reset` on the event bus.
- The Windows reason-code table lacks AP-deauth and radio-off codes, so a disconnect with no clear reason is `Unknown` and the verdict stays neutral ("The Wi-Fi connection dropped"). Item 2 should report which reasons really appear.
