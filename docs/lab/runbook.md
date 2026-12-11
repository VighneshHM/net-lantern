# Real-hardware runbook

Each case breaks one thing on your real network and says which verdict the recorder should give. Log every run as a row in [results.md](results.md), then run `cargo run -p xtask -- lab-tally`. The simulated lab (`cargo run -p xtask -- recorder-bench`) proves the engine on scripts; this runbook measures it on real equipment.

## Before you start

- **Start a recording copy and read the episodes** as described in [the phase 8a checkpoint](../checkpoints/phase-8a.md): the build and run commands for a separate copy on its own port and data folder (line 12), and how to open the URL it prints and then `/api/recorder/episodes` in the same browser (line 53).
- **Look up the expected verdict before each run** in `GET /api/recorder`. Is `path.isp` set? Is there a private hop? Cases R6, R7 and R10 depend on the answer.
- **Leave 2 minutes of healthy line between runs**, so one run's recovery is not the next run's start.

## Cases

| ID | Setup | Action and duration | Expected verdict |
|---|---|---|---|
| R0 (control) | Normal use | 30 minutes of normal use with no fault | No episode |
| R1 | This PC on the router's Wi-Fi | Power off the router | `wifi_connection`, sub `access_point_went_away` |
| R2 | This PC on the router's Wi-Fi | Turn off only the router's Wi-Fi radio | `wifi_connection`, sub `access_point_went_away` |
| R3 | This PC on Wi-Fi | Walk out of range and back | `wifi_connection` |
| R4 | This PC on Ethernet | Unplug this PC's Ethernet cable | `adapter` |
| R5 (optional) | This PC on Ethernet through a switch | Power off the router | `router` |
| R6 | Router connected to the ISP | Unplug the line (WAN, DSL or fibre) from the ISP's router | `isp` when `path.isp` is set, otherwise `internet_beyond` |
| R7 | A separate modem (there is a private hop) | Unplug the cable between the router and the modem | `modem_or_upstream` |
| R8 | This PC's adapter | Set the adapter's DNS to an unused address (192.0.2.53) for 60 s | `dns` |
| R9 | clumsy on this PC | Drop internet traffic, filter `ip.DstAddr == 1.1.1.1 or ip.DstAddr == 8.8.8.8`, 30% drop, for 90 s | A `wider_internet` degradation |
| R10 | Phone hotspot | Turn off the phone's mobile data for 60 s | `internet_beyond`, or `isp` when `path.isp` is set |
| R11 | A hotel-style sign-in network | Connect, before signing in | `sign_in_page` |

Notes:

- R5 needs a switch. Without one the PC's own link drops when the router powers off, and the verdict is `adapter`, which is correct for what the PC saw.
- R6: a cut line and an ISP fault look the same from the PC. Count the run as correct when the verdict is on the ISP side as described.
- R9: clumsy needs administrator rights. That is fine, it is for the author's test and not for the app.
- Power-off cases (R1, R2, R5) and cable pulls (R4, R6, R7) usually run 60 s; R3 as long as the walk takes.
