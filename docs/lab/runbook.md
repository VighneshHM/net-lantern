# Real-hardware runbook

Each case breaks one thing on your real network and says which verdict the recorder should give. Log every run as a row in [results.md](results.md), then run `cargo run -p xtask -- lab-tally`. The simulated lab (`cargo run -p xtask -- recorder-bench`) proves the engine on scripts; this runbook measures it on real equipment.

## Before you start

- **Start a recording copy and read the episodes** as described in [the phase 8a checkpoint](../checkpoints/phase-8a.md): the build and run commands for a separate copy on its own port and data folder (the commands at the top, under "For items 3 to 8"), and how to open the URL it prints and then `/api/recorder/episodes` in the same browser (item 8).
- **Look up the expected verdict before each run** in `GET /api/recorder`. Is `path.isp` set? Is there a private hop? Cases R6, R7 and R10 depend on the answer.
- **Leave 2 minutes of healthy line between runs**, so one run's recovery is not the next run's start.

## Cases

| ID | Setup | Action and duration | Expected verdict |
|---|---|---|---|
| R0 (control) | Normal use | 30 minutes of normal use with no fault | No episode |
| R1 | This PC on the router's Wi-Fi | Power off the router | `wifi_connection`, sub `access_point_went_away` (or `router` at medium confidence with mixed evidence, see the notes) |
| R2 | This PC on the router's Wi-Fi | Turn off only the router's Wi-Fi radio | `wifi_connection`, sub `access_point_went_away` |
| R3 | This PC on Wi-Fi | Walk out of range and back | `wifi_connection` (or `router` at medium confidence with mixed evidence, see the notes) |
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
- R1 and R3: when Windows reports the Wi-Fi disconnect more than 1.5 s after pings stopped, the recorder names the router (which stopped answering first) at medium confidence, with an evidence line saying the Wi-Fi connection also failed later. That is also acceptable. When logging it in [results.md](results.md), write `router` as Expected only if the stored evidence shows the disconnect arrived more than 1.5 s after pings stopped, and say so in Notes; otherwise Expected is `wifi_connection`.
- R9: clumsy needs administrator rights. That is fine, it is for the author's test and not for the app.
- R9: first check that the adapter's DNS server is not 1.1.1.1 or 8.8.8.8. clumsy's 30% drop would hit the recorder's own lookups too and cause a DNS episode.
- Power-off cases (R1, R2, R5) and cable pulls (R4, R6, R7) usually run 60 s; R3 as long as the walk takes.
