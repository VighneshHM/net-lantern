# Net Lantern: Flight Recorder and Office Watchdog — Design

Status: draft for the author's approval (2026-12-09).
Builds on: `docs/superpowers/specs/2026-10-31-netlantern-design.md` (the v1 design, "the v1 spec" below). Everything in the v1 spec still holds unless this document changes it. Changes to v1 decisions are marked **(changes v1)**.

Marks used below: *(Claude's call)* means Claude proposed it and the author has not confirmed it yet; everything else was decided with the author.

## 1. Intent and why

Net Lantern 0.1.0 works, but it does what free tools already do (Fing, Advanced IP Scanner, Wi-Fi analyzers). It neither stands out as a portfolio project nor gives anyone a reason to pay. The author wants both:

1. **An outstanding portfolio and résumé project:** hard, measurable engineering that a reviewer can see and verify.
2. **A product that sells:** the author expects sales to come realistically from small offices, with the home version bringing people in.

Research (forum threads, competitor pages and pricing, 2026-12) found one pain that comes up again and again and that no tool solves well:

> **"My internet keeps dropping, and nobody can tell me whose fault it is."** The ISP blames the router, the user blames the ISP, and the technician finds nothing because the fault isn't happening during the visit. The tools that log outages (Net Uptime Monitor, free; PingPlotter, $6.99–$29/month) record *that* something failed, as ping charts. None of them sees this PC's Wi-Fi side (signal, roaming, adapter drops), and none says in plain words which layer failed.

Net Lantern already runs on the PC, already diagnoses layer by layer (v1 spec 6.6), and already monitors in the background with incidents (6.8, 6.9). It is well placed to become the tool that answers that question continuously, with evidence.

**Product shape (decided):** one engine, sold two ways.

- **Home: the Flight Recorder.** Runs quietly in the tray, checks each layer every second, and when the connection breaks, records which layer failed first. It produces an evidence report the user can hand to their ISP, landlord or IT person. This brings people in and carries the portfolio story.
- **Office: the Watchdog.** The same engine on an always-on Windows machine in a small office with no IT person. It watches the internet and the devices that matter, alerts someone who isn't at that PC, and keeps monthly uptime reports. This is what sells.

**How it sells (decided):** at first there is no self-serve checkout. The office tier says "Contact us": the author sets it up on the customer's own machine. The author hosts nothing and holds none of the customer's data. Cloud comes later.

**Positioning against competitors:**

| Competitor | What they do well | Where Net Lantern differs |
|---|---|---|
| PingPlotter ($6.99–$29/month) | Latency and loss over time, hop by hop | Sees this PC's Wi-Fi side and names the failing layer in plain words; an evidence report written for a non-technical reader |
| Net Uptime Monitor (free) | Simple outage log | Says *where* each outage happened, not only when |
| Fing (Free to Professional tiers; 24/7 needs the paid Agent) | Device discovery and naming, new-device alerts | Local-only with no account; the flight recorder; office reports |
| Domotz ($35 per site per month) | MSP monitoring across many sites, cloud | For one office, set up for them in an afternoon, understood without IT knowledge, no cloud |
| NetSpot (Pro around $149 one-time; Home discontinued) | Wi-Fi heatmaps | Heatmap as one feature inside the watchdog |

## 2. Goals, non-goals, anti-goals

**Goals**
- Record every connection problem on this PC continuously and say which layer failed first: this PC's Wi-Fi, this PC's adapter, the router, the ISP, the wider internet, DNS, or a sign-in page.
- Prove the accuracy of that verdict with a fault-injection lab and publish the measured number.
- Produce an evidence report a non-technical person can hand to their ISP.
- Run unattended on an office's Windows machine, watch the important devices, and alert people who are not at that machine.
- Bring in the competitor features that fit a local-only, single-site product (section 6).
- Present it as a portfolio piece: a case study, the accuracy benchmark, a demo, and an updated site.

**Non-goals (this design)**
- Cloud dashboard, accounts, remote access from outside the office network, multi-site views. Planned later.
- macOS, Linux, Docker, NAS or Raspberry Pi builds. Windows only for now; new platform code stays behind the existing `Platform` / `NetIo` traits so a port stays possible.
- MSP tooling: ticketing (PSA) integrations, many-client management, configuration backup of switches.
- Self-serve checkout and payments. Sales start as "Contact us".
- Per-device bandwidth use, packet capture, intrusion detection (unchanged from v1).

**Anti-goals (a failure even if it technically works)**
- Sending any scan, device or history data to the author or any service the user didn't turn on. Speed tests and alert channels are opt-in and say exactly what they send.
- **Blaming the ISP when the evidence doesn't show it.** The verdict must say "not sure" rather than guess. A wrong "it's your ISP" in a report the user sends to their ISP damages trust in the product more than any missing feature.
- An evidence report that leaks device names, MAC addresses or the user's internal addresses by default.
- Anything that can disturb the network: blocking devices, ARP spoofing, deauth, or probing the ISP's equipment beyond ordinary ping and traceroute. (Fing's device blocking is deliberately not copied.)
- Needing admin rights for the home version. (The office service install needs admin once, done by the author during setup.)
- Guessing passwords or trying default credentials on routers or printers.

## 3. Constraints and realities

- **Windows 11 and Windows Server 2019 or later** *(Claude's call for the Server versions)*. The office host is whatever always-on Windows PC or server the customer already has.
- **Builds on the existing code** (Rust workspace: `netlantern-core`, `netlantern-platform`, `netlantern-server`, `netlantern`, the Tauri app in `apps/desktop`, the React UI in `ui/`, SQLite store). The existing monitor (30 s ticks, samples with 5-minute rollups, incidents) is extended, not replaced.
- **An office server is usually wired**, so it cannot see anyone's Wi-Fi. The Wi-Fi half of the flight recorder only works on laptops. The office setup therefore has two parts: the watchdog on the always-on host, plus a companion on staff laptops that reports Wi-Fi problems to it (section 5.3).
- **Footprint:** checking every second must stay cheap: < 1% average CPU and < 60 MB RAM for the server process *(Claude's call: v1's 50 MB target plus headroom for the in-memory ring buffer)*.
- **Solo author with Claude building**, using the existing phase process (plan, subagent-driven build, review, author checkpoint).
- **Source split (decided by the author, 2026-12-09): the paid parts are private.** Section 5.4 describes the split.

## 4. Approaches considered

### 4.1 Which problem to build around
| Option | Trade-off | Outcome |
|---|---|---|
| A. Flight recorder for flaky internet | Unique, measurable, strong portfolio story; home users pay little | **Chosen, as the engine and the free/cheap tier** |
| B. "Is it me?" for people working from home (calls, VPN) | Bigger market, but a slow enterprise sale | Not now; much of it comes free with A (call-quality score, 6.2) |
| C. Watchdog for a small office with no IT person | Crowded (Fing, Domotz), but where realistic sales are | **Chosen, as the paid tier, built on A** |

### 4.2 Build order
| Option | Trade-off | Outcome |
|---|---|---|
| 1. Engine first: flight recorder, then office, then borrowed features | Everything the office tier sells on is proven first; strongest portfolio piece early; first sale later | **Chosen** |
| 2. Office first | Sellable in weeks, but a smaller Domotz with nothing that sets it apart; monitoring core reworked later | Not chosen |
| 3. Everything at once | Spread thin; nothing finished enough to demo or sell for a long time | Not chosen |

### 4.3 Platform
| Option | Trade-off | Outcome |
|---|---|---|
| Windows only, new code behind the platform traits | Fits what small offices have, reuses tested code, the companion is Windows anyway | **Chosen** |
| Also Linux/Docker now | Reaches NAS and mini-PC hosts, but means rewriting all Windows network code before selling | Later, when a paying customer asks |

### 4.4 Delivery of office alerts
| Option | Trade-off | Outcome |
|---|---|---|
| Local only: alerts go out through email, Teams, Slack or a push service the customer already has | No servers for the author, no customer data held | **Chosen for now** |
| Our own cloud dashboard | Phone view of every office, but accounts, hosting, security and running costs from day one | Later |

## 5. The design

### 5.1 The flight recorder (engine)

**What it watches, and how often** *(Claude's call for the rates; the builder tunes them against the footprint target and records changes)*:

| Layer | Signal | Rate |
|---|---|---|
| This PC's Wi-Fi | Windows WLAN notifications (disconnect, connect, roam to another BSSID, signal change) as events; RSSI and link rate from `wifi_current` | Events as they happen; RSSI every 2 s |
| This PC's adapter | Interface up/down and address changes (Windows interface-change notifications) as events | As they happen |
| Router | Ping to the gateway; ARP resolve as a fallback when ping is blocked | Every 1 s |
| ISP | Ping to every private hop between the router and the ISP (if any) and to the ISP's first hop (the first public or 100.64.0.0/10 address), found by a TTL-limited trace; re-traced when the route changes or a hop stops answering for a long time | Every 1 s |
| Internet | Ping to 1.1.1.1 and 8.8.8.8 in turn, TCP 443 when ping is blocked (as v1) | Every 1 s |
| DNS | Resolve a known name through the system resolver; on failure, also through 1.1.1.1 (as v1 6.6) | Every 2 s (10 s in 8a; changed in 8b, see 13), and immediately when the internet layer recovers |
| Sign-in page | The v1 captive-portal probe | When the internet layer fails while the router is fine, and at each network change |

Wi-Fi radio scans (`wifi_scan`) stay on demand only (v1 6.7), because a scan disturbs the connection and would show up as a fault.

**From samples to episodes.** An **episode** is a stretch of time where at least one layer is failing (probes not answering, or degraded past a threshold). An episode starts at the first failed probe of any layer and ends when every layer has passed for a settling time (default 10 s, *Claude's call*). Short blips count: a 3-second drop is an episode. A user-facing "outage" is an episode where the internet was unusable. A "degradation" is one where it worked but badly (loss or latency past the thresholds).

**The verdict.** For each episode, a pure function (like v1's diagnosis judge) decides the **culprit layer**: the lowest layer that failed, at or before the moment the layers above it failed, with timing tolerance for probe phase (*Claude's call*: 1.5 s). Possible verdicts:

- **Wi-Fi connection:** a WLAN disconnect, a roam that lost traffic, or signal below the floor while the router stopped answering. This verdict means the link between this PC and the access point, **not** necessarily this PC's fault *(Claude's call)*. When the PC is on Wi-Fi and the access point *is* the router, a router reboot or power loss shows up first as a Wi-Fi disconnect. The verdict uses the WLAN disconnect reason code where Windows gives one to add a sub-cause: "the access point went away" (the network vanished or the access point dropped the PC) versus "this PC disconnected" (local roaming, the adapter, or power saving). The wording in the app and in reports stays neutral ("the Wi-Fi connection dropped") and never says "your PC" unless the reason code says the PC side caused it.
- **This PC's adapter:** the interface went down or lost its address with no Wi-Fi event (Ethernet unplugged, driver reset).
- **The router:** the router stopped answering (ping and ARP) while this PC stayed connected to Wi-Fi or Ethernet.
- **Modem or upstream router:** the router answered, but a hop between it and the ISP did not. Such a hop has a private address and isn't the ISP's (double NAT behind an ISP modem-router, an office firewall in front of the ISP's router, a modem the customer owns). This sits on the customer's side, so it is never counted as the ISP *(Claude's call)*.
- **The ISP:** everything on the customer's side answered, but the ISP's first hop did not. The **ISP's first hop** is the first hop on the route with a public address or a carrier-grade NAT address (100.64.0.0/10), because CGNAT equipment is always the ISP's *(Claude's call)*.
- **Internet connection (ISP or beyond):** the customer's side answered, the internet targets did not, and no ISP hop on this line answers ping (common with CGNAT). Medium confidence. It replaces both "ISP" and "wider internet" when the ISP hop can't be seen *(Claude's call; this resolves an earlier contradiction with the risk table)*.
- **The wider internet:** the router and the ISP hop answered, but the internet targets did not.
- **DNS:** everything answered, but name lookups failed.
- **Sign-in page:** the captive-portal probe matched.
- **Not sure:** a probe was missing (for example, the PC was asleep for part of it). The report states what was missing. (Mixed evidence no longer gives "not sure": the culprit is still named, at medium confidence, and the report says a lower layer also failed later; changed in 8b, see 13.)

**Degradations** use the same rule with thresholds instead of failures: the culprit is the lowest layer whose loss or latency crossed its threshold first. Loss at the internet targets with a clean router and ISP hop is "wider internet". Loss at the ISP hop with a clean router is "ISP" (with the rate-limiting caveat in 6.1). Degradations are listed separately from outages everywhere. Headline outage numbers and ISP credit summaries count outages only *(Claude's call)*.

**What the report counts as "the ISP side"** *(Claude's call)*: verdicts "ISP" (high confidence) are counted as the ISP's. "Internet connection (ISP or beyond)" is reported as its own line, "beyond your network", and is included in the credit-claim windows because the customer's side was shown working. Wi-Fi, adapter, router and modem or upstream router verdicts are never counted against the ISP.

Each verdict carries a **confidence** (high, medium) and its **evidence**: the probe results that decided it, with timestamps. Monitoring sessions from v1 (sleep, network left) still mark gaps, and an episode that crosses a gap is cut at the gap.

**Storage** *(Claude's call; must fit the storage target in 7)*:
- 1-second samples live in an in-memory ring buffer of the last 10 minutes.
- When an episode happens, the full 1-second data from 2 minutes before to 2 minutes after is saved with the episode.
- Outside episodes, 10-second aggregates (min, average, max, loss) are stored for 7 days. The existing 5-minute rollups stay for 30 days in the free tier and 400 days when unlocked.
- Episodes and their evidence are kept for 400 days.

**The recorder screen.** A new screen in the UI:
- A strip for the last 24 hours, 7 days or 30 days, coloured by verdict.
- A list of episodes: when, how long, which layer, and confidence.
- Episode details with the evidence in plain language ("Your router stopped answering at 14:02:07. This PC stayed connected to Wi-Fi with a good signal. The internet came back when the router did, 2 min 40 s later."), plus a chart of the 1-second data.
- Totals: uptime percentage, count and total time by layer, worst hours of the day.

**The evidence report.**
- **Format:** a self-contained HTML file the user saves and can print to PDF from the browser *(Claude's call: no PDF library and no server, and it opens anywhere)*.
- **Contents:** the date range; the line details the user types in (ISP name, account or reference number; never looked up online); a summary ("27 outages in 14 days, 3 h 12 min in total; 21 were on the ISP side"); a table of episodes with start, end, duration, culprit layer and confidence; daily charts; and a methods section explaining what was measured and how the verdict is reached.
- **Privacy:** internal addresses, device names and MACs are hidden by default and can be shown with a checkbox. It reuses the redaction from the debug-info feature.
- **For ISP credit claims:** a summary of outage windows that matches what providers ask for (start and end times, total time, ticket numbers the user adds).

**Fault-injection lab (proving the accuracy).** This is the centre of the portfolio story.
- **Simulated lab:** the existing simulator (`netlantern-platform/src/sim`) gains timed fault scripts: each layer failing, flapping, degrading, two layers failing in sequence, a PC sleeping mid-episode, an ISP hop that never answers ping. A benchmark command (`cargo xtask recorder-bench`, *Claude's call*) runs every script many times with timing jitter and prints the confusion matrix (expected layer against verdict) and the accuracy. Target: 100% of scripted scenarios correct, "not sure" allowed only where the script says the evidence is ambiguous.
- **Real-hardware runbook:** a checklist the author runs on real networks with known causes: unplug the WAN cable, power off the router, turn off the router's Wi-Fi, walk out of range, set an unused DNS server, add loss with a traffic-shaping tool such as clumsy on another PC between router and modem where possible, use a hotel-style sign-in network. Each run is recorded with the expected and actual verdict. The README and site publish the measured accuracy and the number of runs. Target: at least 90% correct with no wrong "ISP" verdicts *(Claude's call for the target)*.

### 5.2 The home tier
- **Free:** live status, the recorder screen for the last 24 hours, episode verdicts and evidence, everything in v1.
- **Pro (unlock):** history up to 400 days, the evidence report export, ISP credit summaries, and later the borrowed features that suit home use (6.1, 6.2, 6.4).
- **How it's unlocked:** an offline licence key, signed by the author's private key and checked in the app with the public key. No activation server *(Claude's call)*. Price and payment are for the author to decide (10). Until then, keys are issued by hand.

### 5.3 The office watchdog

**Service mode.**
- Net Lantern can run as a Windows service on the office host, so it runs without anyone logged in and restarts on failure.
- Installed by the author during setup with an admin command (`netlantern service install`, *Claude's call*) or an installer option. The home installer stays per-user and needs no admin.
- The service hosts the same server. Notifications that need a desktop (toasts) are replaced by the alert channels below.

**Office dashboard on the network.**
- The dashboard is reachable from other office PCs on the LAN.
- Access uses a local admin password set during setup, which becomes a session cookie like today's tokens, plus optional read-only viewer accounts *(Claude's call)*. The v1 Host and Origin checks still apply.
- **HTTPS from the start for the office tier** *(Claude's recommendation, given when the author asked; changes v1's plain HTTP for the office tier only)*:
  - **Certificate:** at service install, the host creates its own small certificate authority and issues itself a certificate for its LAN name and address.
  - **Office PCs:** the setup runbook installs that authority on the office PCs that open the dashboard, with a one-click script the author runs during setup. Browsers then show a normal padlock instead of a "Not secure" warning on the login page.
  - **Laptop companions:** they don't depend on that install. Pairing pins the host certificate's fingerprint, shown next to the pairing code.
  - **Renewal:** a certificate renews itself before it expires. The authority is valid for 10 years.
  - **Home edition:** phone access stays plain HTTP with its token, as in v1.

**Watched devices.**
- v1's starred devices become **watched devices**, each with a display name, an optional group ("Front desk", "Back office"), and optional business hours. Alerts outside business hours wait until the morning unless marked urgent.
- Uptime is tracked per device and per group.

**Alert channels.**
- **Email** through the customer's own mail server (SMTP with their credentials, stored encrypted with Windows DPAPI).
- **Microsoft Teams** and **Slack** incoming webhooks.
- **ntfy** for phone push, either the public server or one they host.
- **A generic JSON webhook.**

Each rule picks its channels. Every channel has a "send test" button. A reminder repeats while an alert stays open (default every 4 hours, *Claude's call*). Messages say what is down, since when, the likely layer, and a link to the dashboard on the LAN.

**Reports.** A monthly uptime report covers internet uptime with outages by layer, each watched device's uptime, the longest incidents, and new devices seen. It is emailed on the 1st and saved as an HTML file on the host. A weekly summary is optional.

**The laptop companion.**
- The desktop app on a staff laptop can be **paired** with the office host by entering a pairing code shown on the host's dashboard.
- A paired laptop runs the flight recorder as usual and also sends its episodes (verdict, times, Wi-Fi details: SSID, BSSID, channel, signal) to the host over the LAN. It sends nothing else.
- The host merges them into an office view. "4 laptops lost Wi-Fi on the same access point within 30 seconds" points at the access point. "Only one laptop did" points at that laptop.
- Laptops that leave the office simply stop reporting. Nothing is sent from outside the office network.

**Licensing.** An office licence key per site, offline and signed like the home key, entered during setup.

### 5.4 Public and private code (decided: paid parts private)

The author keeps the free product and the engine public for portfolio value, and keeps the paid parts private.

- **Public repository (`VighneshHM/net-lantern`, as today):**
  - everything in v1;
  - the whole flight-recorder engine: probes, events, episodes, the verdict function, storage;
  - the fault-injection lab and benchmark;
  - the recorder screen with 24 hours of history;
  - the free borrowed features that suit home use, if the author chooses (decided per feature when its phase is planned).

  The engine and its measured accuracy are the portfolio story, so they stay visible.
- **Private repository (`net-lantern-pro`, name is *Claude's call*):**
  - the Pro features: long history, the evidence report export, credit summaries;
  - the whole office tier: service mode, the LAN login, watched-device groups and hours, alert channels, reports, the companion pairing and the office view;
  - licence keys and checking;
  - the commercial build and release pipeline.

  It depends on the public crates at pinned versions (git tags), and adds its own crates and UI pages.
- **No gating code in the public build** *(Claude's call)*. The public build doesn't contain the paid features at all, so there's nothing to unlock or strip out. Licence checks live only in the private build.
- **Extension points:** the public code exposes the seams the private build plugs into, and nothing more. These are:
  - a way for an extra crate to add server routes and background tasks;
  - a way for extra UI pages to register in the nav;
  - retention settings that the private build can raise.

  These seams are designed in phase 8a so that no public code needs reworking later.
- **Releases:** the public repo keeps releasing the free edition (as 0.1.0 did). The private repo builds "Net Lantern Pro" and "Net Lantern Office" installers that the author hands to customers directly.
- **Licence for the public repo:** stays "no licence" (all rights reserved, source visible) unless the author picks one later.
- **The case study** describes the private parts at the level of design, without their code.

### 5.5 Portfolio and sales presentation
- **Case study** (`docs/case-study.md`, and a page on the site): the problem, the layered model, how the verdict works, the lab and its confusion matrix, the measured accuracy on real faults, the performance numbers, and what was hard.
- **The site:** new positioning ("Find out whose fault it is"). It keeps the hero and adds a flight-recorder section, an office section with "Contact us", and the accuracy number.
- **The demo:** `--demo` gains a scripted day with episodes, so the recorder and the report can be shown without a real fault. Also a short demo video or GIF.
- **"Contact us":** a `mailto:` link or a simple form that sends to an address the author chooses. The site stays static, with no third-party requests (the site's v1 rule) *(Claude's call: mailto, so there's no form backend)*.

## 6. Features borrowed from competitors

These come after the flight recorder and the office core, in roughly this order. Each fits local-only and single-site.

### 6.1 Path tracing over time (from PingPlotter)
A full hop-by-hop trace to the internet targets, repeated every 30 s while the recorder runs, and every 2 s during an episode. It shows loss and latency per hop over time and goes into the evidence report. It uses TTL-limited ICMP echo (no admin). It explains that hops which rate-limit ping can look lossy when they aren't, a common misreading.

### 6.2 Call-quality score (from PingPlotter Professional)
Jitter and an estimated MOS (voice quality, 1 to 5) from the 1-second internet probes, using the standard E-model simplification. It shows as "Calls would sound: good / fair / poor" and is recorded per episode. This also covers much of the work-from-home case (4.1 B).

### 6.3 Better device naming and new-device alerts (from Fing)
Read more of what devices already announce: UPnP device descriptions (model, manufacturer), mDNS TXT records (model), and HTTP page titles from the deep scan. The new-device alert exists (v1 6.9). The office tier adds a "known devices" list, so unknown ones stand out.

### 6.4 Network security check (from Fing)
A read-only check with plain-language findings:
- whether the router exposes UPnP, and its port mappings (readable without logging in);
- open or WEP or WPA1 Wi-Fi security on this network;
- the router's admin page served over plain HTTP;
- DNS answers that differ from 1.1.1.1 for well-known names (possible hijack);
- devices on the network with commonly risky open ports (Telnet, SMB to the internet-facing side and similar, from the existing port scan).

It never tries passwords (anti-goal).

### 6.5 Printer and device status over SNMP (from Domotz) **(changes v1: SNMP was a non-goal)**
Read-only SNMP v1/v2c with the community the customer gives (default `public`). For printers it uses the standard Printer MIB: online, paper out, jammed, toner or ink low, with alerts. Small offices care about this. Any other SNMP device shows only uptime and the description. SNMP v3 and writes are out of scope.

### 6.6 Speed-test history (from Fing and Domotz)
- **What it does:** scheduled download and upload tests, off by default.
- **Settings:** the user picks the schedule, default 3 per day when turned on.
- **Provider:** Cloudflare's public speed-test endpoints, chosen because M-Lab publishes test records including the client's IP *(Claude's call)*.
- **Results:** stored as history, compared with the plan speed the user types in, and included in the reports.
- **Disclosure:** the settings screen says it sends test traffic to Cloudflare.

### 6.7 Wi-Fi heatmap (from NetSpot)
The user loads a floor-plan image, walks the office with a laptop, and clicks where they're standing. At each point the app records 5 seconds of signal, link rate, access point (BSSID) and ping to the router, using `wifi_current` only. It draws a heatmap (inverse-distance weighting) per access point and overall, and marks dead spots. Surveys are saved per site and can go into the office report. No radio scans during the survey.

## 7. Success criteria (initial targets, tuned at phase reviews)

| Area | Target |
|---|---|
| Verdict accuracy, simulated lab | 100% of scripted scenarios |
| Verdict accuracy, real runbook | ≥ 90% correct over at least 30 runs; zero wrong "ISP" verdicts |
| Detection | An episode is visible on the recorder screen within 3 s of its start |
| Footprint while recording | < 1% average CPU, < 60 MB RAM (server process) |
| Storage | Database < 100 MB after 30 days of recording with 10 watched devices |
| Office alert delivery | Alert in Teams or email within 60 s of the debounce firing |
| Office setup | The author can set up a new site in under 30 minutes with a written runbook |
| Evidence report | Readable by a non-technical person; checked with at least one such reader |

## 8. Delivery phases

Each phase gets its own implementation plan and author checkpoint, as before.

| Phase | Contents | Release |
|---|---|---|
| 8a | Engine: 1 s probes, WLAN and interface events, first-hop discovery, ring buffer, episodes, verdict function, storage; the extension points for the private build (5.4) | — |
| 8b | Fault-injection lab: sim fault scripts, benchmark command, confusion matrix; real-hardware runbook | — |
| 8c | Public: recorder screen (24 h), demo day; free release 0.2.0. Private: set up `net-lantern-pro`, long history, evidence report, home licence key; Pro build | 0.2.0 (free and Pro) |
| 9a | Service mode, office dashboard login on the LAN over HTTPS (local certificate authority and the trust script), watched devices with groups and hours | — |
| 9b | Alert channels, reminders, monthly reports | — |
| 9c | Laptop companion pairing and the office Wi-Fi view; office licence key; setup runbook | 0.3.0 (office) |
| 10a | Path tracing and call-quality score | |
| 10b | Device naming improvements, security check, SNMP printer status | |
| 10c | Speed-test history, Wi-Fi heatmap | 0.4.0 |
| 11 | Case study, site update with "Contact us", demo video | |

The real-hardware runbook from 8b is repeated at every phase checkpoint after it, so the accuracy number stays current.

## 9. Risks

| Risk | Impact | How we find out | Fallback |
|---|---|---|---|
| The ISP's first hop doesn't answer ping on many lines (common with CGNAT and some ISPs) | "Router vs ISP" can't be separated | 8a on the author's network and a second network | Verdict "Internet connection (ISP or beyond)" with medium confidence (5.1) |
| 1 s probing costs too much CPU or battery on laptops | Users turn it off | 8a footprint measurement | 2 s on battery; adaptive rate (fast only during episodes) |
| WLAN notifications behave differently for an unpackaged exe or in a service | Missing Wi-Fi events | 8a spike | Poll `wifi_current` faster and infer events |
| Windows service context lacks Wi-Fi or ICMP access | Office host can't probe | 9a spike, early | Run as a per-user process with auto-login, documented |
| Customers' mail servers need OAuth (Microsoft 365 disabled basic SMTP auth) | Email alerts fail | 9b with a real 365 tenant | Teams or ntfy as the main channel; SMTP relay guidance |
| The public/private seam leaks or needs rework (private features need public internals) | Private build breaks on every public change | Phase 8a designs the extension points; 8c is the first private feature | Widen the seam in the public repo, versioned; pin the private build to tags |
| Scope grows past the author's time | Stalls before anything sells | Phase reviews | Cut line: 8a to 9b is the sellable minimum; 9c and 10 are optional |

## 10. Open questions for the author

1. ~~Source and licence~~ **Decided 2026-12-09:** the paid parts are private (5.4).
2. **Prices:** the home Pro price (one-time or yearly) and how the office tier is priced (setup fee, monthly per site).
3. ~~HTTPS on the office LAN~~ HTTPS from the start for the office tier (5.3), as Claude recommended.
4. **Contact address** for "Contact us".

## 11. Left to the builder
Probe rates and thresholds within the footprint target (recorded when tuned); the exact episode and storage schema; the timing tolerance in the verdict; how first-hop discovery re-traces; chart rendering; the report's visual layout within the site and app style; the licence key format; the service account the Windows service runs as; ntfy and webhook payload shapes; the heatmap interpolation details; module layout.

## 12. Phase 8a record (what the engine settled on)

Written at the 8a checkpoint. The values below are copied from `RecorderConfig::default()` in `crates/netlantern-core/src/recorder/config.rs`. They are Claude's calls and are tuned at the checkpoint.

### 12.1 Defaults

| Setting | Default | Meaning |
|---|---|---|
| `tick` | 1 s | Probe round interval |
| `probe_timeout` | 800 ms | Per-probe timeout, so a round fits in the tick |
| `rssi_every` | 2 s | Wi-Fi signal read (`wifi_current`, never a scan) |
| `dns_every` | 2 s (10 s in 8a; changed in 8b, see 13) | DNS probe: one lookup sent straight to the interface's first DNS server (see 12.6). After a missed lookup the next one runs on the next tick, and the layer fails only on `misses_to_fail` misses in a row |
| `settle` | 10 s | All-good time that closes an episode |
| `tolerance` | 1500 ms | Probe phase tolerance when picking the first failing layer |
| `ring` | 600 s | In-memory ring of seconds |
| `context` | 120 s | Time kept before an episode starts (and at both ends of a long one) |
| `long_episode` | 30 min | Past this an episode keeps only its start and a sliding end |
| `misses_to_fail` | 2 | Consecutive misses that fail a layer (DNS lookups included) |
| `sleep_gap` | 5 s | A gap this long between ticks is treated as sleep |
| `wake_grace` | 20 s | After a sleep, seconds with no link (not connected, a disconnect, the Wi-Fi reassociating) are not recorded for up to this long, until the link is back; past it a missing link counts as usual. Scaled in the demo like the other durations |
| `loss_window` | 10 s | Window for loss and slowness counts |
| `loss_degraded` | 2 | Misses in the window that make a layer degraded. An internet ping miss counts only when a TCP check ran beside it and failed too (changed in 8c, see 14.5) |
| `slow_seconds` | 5 | Slow seconds in the window that make a layer degraded |
| `router_slow_ms` | 100 | Slow threshold, router |
| `isp_slow_ms` | 150 | Slow threshold, ISP hop |
| `internet_slow_ms` | 250 | Slow threshold, internet |
| `rssi_floor_dbm` | -80 | Signal below this counts as weak |
| `max_hops` | 8 | Hops traced toward 1.1.1.1 |
| `retrace_every` | 15 min | Re-trace interval |
| `retrace_after_silent` | 60 s | Re-trace after the ISP hop has been silent this long |
| `internet_targets` | 1.1.1.1, 8.8.8.8 | Internet probes |
| `tcp_fallback_port` | 443 | TCP connect fallback when ping gets no reply |
| `disconnected_hold` | 10 min | How long a gone interface is recorded as a dropped link. Past it the open episode is judged and stored as it stands (its last evidence line says the connection was still down) and the recorder idles until a network comes back |
| `stop_grace` | 2 s | How long `stop` lets the tick in progress finish |

### 12.2 Retention

Public build: 10-second aggregates 7 days, episodes 30 days. The private build raises both through the retention seam (Task 9 of the 8a plan). The 400 days in 5.1 applies to the private build.

### 12.3 Spike result: WLAN notifications

`WlanRegisterNotification` delivered callbacks to the unpackaged `netlantern.exe`, so the polling fallback in the risk table is not needed. Caveat: the real 30 s run (`real_events_print_for_30_s`) was not exercised with Wi-Fi being toggled; that is checkpoint item 2.

### 12.4 Footprint

Release build of `netlantern.exe` (HEAD 5275493), run on the machine the implementer ran on (a 16-logical-core Windows machine; not confirmed to be the author's laptop) against the real network (no `--demo`), own port and throwaway data folder, 30 minutes, 180 samples every 10 s (`Get-Process`, total processor time and working set). The figures come from process metrics and the log only: the recorder's status API answered 401 to the implementer's session during the run, so nothing was read through the API.

- Average CPU: 0.18% of one core (3.19 s of CPU in 1794 s); 0.011% when normalised by the 16 logical cores.
- Working set: average 29.1 MB, peak 29.7 MB, minimum 28.3 MB (no growth over the run).
- Targets met: below 1% average CPU and below 60 MB RAM. No fallback (adaptive probe rate) was needed.
- Note: the log shows the recorder judged two real episodes during the run: an Outage with culprit ISP lasting 43 s about a minute after start, and a Degradation with culprit WiderInternet. Neither was investigated, so both are unconfirmed and may be false positives. The ISP one fits the fault fixed after the final review (an ISP hop that stops answering pings while the internet still answers was recorded as an ISP outage; see 12.6), so it may not happen with the current build. Checkpoint item 8 asks the author to inspect them.

### 12.5 Event kinds

The recorder publishes three event kinds on the bus: `recorder.episode_started`, `recorder.episode_ended` and `recorder.episode_discarded` (published for a dropped episode that had published a start: on a network switch or when the recorder stops). An episode still open when the network has been gone for `disconnected_hold` is stored and ends with `recorder.episode_ended`, not discarded.

### 12.6 Deviations from 5.1

- **DNS probe.** It sends one lookup straight to the interface's first DNS server, not through the system resolver, and there is no second lookup through 1.1.1.1 on failure. An interface with no DNS server leaves the layer unprobed.
- **DNS failure needs two misses in a row.** One slow answer (a cold cache, a busy resolver) is no outage. After a miss the next lookup runs on the next tick rather than after `dns_every`, so a real DNS outage is still seen within about 2 s; once lookups answer again the normal 2 s cadence resumes (changed in 8b, see 13).
- **After-context.** 5.1 says the 1-second data from 2 minutes before to 2 minutes after an episode is saved. The engine stores about 120 s before the start, but after the recovery only the roughly 10 s settle tail.
- **ISP and upstream hops only count once the internet fails.** An ISP or private upstream hop that stops answering pings, or loses or slows replies, while the internet targets still answer opens and holds no episode: ISP edge routers rate-limit ICMP to themselves, and a double-NAT modem that is removed, or a full-tunnel VPN that comes up, leaves a stale hop that goes silent. Such a hop is kept in the stored seconds as evidence, and its failure counts once the internet stops answering too, unless the internet went on answering for longer than the timing tolerance after the hop went quiet (then the silence predates the outage). Cost: a pure ISP-hop outage with the internet still working is not recorded.
- **Waking from sleep.** For up to `wake_grace` after a sleep, until the link is back, seconds with no link are not recorded and disconnect events are dropped, so a Wi-Fi that is still reassociating is not stored as a dropped connection. Cost: a genuine drop right at wake is missed for up to 20 s.
- **A network gone for long.** Past `disconnected_hold` (10 min) the open episode is judged over what was seen and stored, never dropped, with `ended_at` at the last recorded second.

## 13. Phase 8b record (the fault lab)

### 13.1 What was built

- **The lab.** `netlantern-lab` runs fault scripts against the simulated network and the real recorder engine, with timing jitter (a seeded probe phase and a 0 to 4 s shift of the fault times), and scores each run against the script's expectations (culprit, kind, sub-cause, confidence where the script names one, and a start-time window).
- **Scripts.** 27 scripts in `scenarios/lab/` on 4 bases in `scenarios/lab/base/` (wifi-cgnat, ethernet-cgnat, double-nat, silent-isp): 15 from the first batch (each layer failing, healthy lines that must stay quiet), 11 from the second (flapping, degraded, sequential and sleep-interrupted faults) and `router-wan-then-lan` from the final review (the router's LAN side failing 3 s after its WAN side).
- **Bench command.** `cargo run -p xtask -- recorder-bench --runs 30` (options: `--seed`, `--script`, `--dir`). This deviates from the plan's `cargo xtask`: the repository has no cargo alias for it, so the command is run through `cargo run -p xtask --`, which starts the lab in a release-mode child process.
- **CI.** The `check` job runs `cargo run -p xtask -- recorder-bench --runs 5 --seed 1` after `cargo test`.
- **Real hardware.** `docs/lab/runbook.md` (cases R0 to R11), `docs/lab/results.md` (the log) and `cargo run -p xtask -- lab-tally`, which totals the log and checks the section 7 target (at least 30 runs, at least 90% correct, 0 wrong ISP-side verdicts).

### 13.2 Result

`cargo run -p xtask -- recorder-bench --runs 30` (seed 1): 27 scripts, 810 runs, **100.0% correct (810/810)**, **0 wrong ISP-side verdicts**, a fully diagonal confusion matrix. Real-network accuracy has not been measured yet; that is the author's runbook (see `docs/checkpoints/phase-8b.md`).

Before the fixes the first batch scored 94.4% (425/450, all 25 failures in `dns-down`) and the full set 69.1% (539/780). Every failure turned out to be the engine (or, once, a default) disagreeing with this spec, and each was fixed test-first; no timing window or expectation was loosened.

**Expectations set to `not_sure`:** only `sleep-mid-episode`. A PC asleep through part of an outage leaves probes missing, so "not sure (asleep)" is the correct verdict by 5.1, and the episode must be cut at the sleep rather than reported as a ten-minute outage. No other script expects `not_sure`. The sleep falls in the middle of the router outage (57.5 s, router silent 50 to 64 s). The script timeline stops while the PC sleeps, so the router is still silent on waking and a second episode, naming the router, is expected 600 s later on the recorder clock.

**What the scoring window measures.** The +3 s window checks the start-time accuracy of the stored episode (its backdated `started_at`), not 7's "visible within 3 s". When an episode is published is not measured by the lab: a slowness degradation, for one, is published only at its fifth slow second, though it is dated from its first.

**Staggered layers.** The scripts stagger layers only by the 3 s of `router-wan-then-lan` and the 8 to 10 s of `isp-then-router` and `router-then-wifi`. Known gap, not covered by a lab script and not a regression: an ISP hop with sparse drops or slow replies during an internet degradation can still yield `isp` at high confidence, because `first_degraded_at` dates the ISP hop from the seconds that coincide with the internet's trouble.

### 13.3 Engine changes made in 8b

**These change recorded 8a behaviour and need the author's sign-off.** Each was exposed by a lab script, written down as a failing test and then fixed.

1. **`dns_every` default 10 s to 2 s** (`0dcca60`). Exposed by `dns-down`: 25 of 30 runs started the episode 6 to 10 s after the fault, because a DNS outage was first seen by the next lookup. With a 10 s cadence, DNS outage starts are stamped up to 10 s late (the lab's +3 s start-time accuracy window; when the episode becomes visible, 7's 3 s target, is not measured) and a DNS outage shorter than the gap between lookups can be missed entirely (against 5.1's "a 3-second drop is an episode"). At 2 s a DNS outage of 3 s or less can still be missed: at the worst phase the first miss lands 2 s after the fault starts and the retry on the next tick, at 3 s, already answers. Cost: one UDP lookup to the interface's first DNS server every 2 s instead of every 10 s. The two-misses rule and retry-on-next-tick are unchanged. **The 8a footprint (0.18% CPU, 29 MB, 12.4) was measured at the 10 s cadence and has not been re-measured.** Alternatives not taken: keep 10 s and make the lab's scoring window cadence-aware for DNS, or backdate a DNS episode's start to the last good lookup (which contradicts 5.1's "first failed probe"). Reverting is one commit.
2. **Mixed evidence names a culprit at medium confidence** (`1f27cac`, then `d9e6d38`). Exposed by `isp-then-router` and `router-then-wifi`. When a lower layer failed later than a higher one, 8a answered "not sure". The verdict now names the lowest layer whose failure is no later than the earliest higher-layer failure plus the tolerance, which is what 5.1 says ("the lowest layer that failed, at or before the moment the layers above it failed"). But when any lower layer failed (or degraded) later, the verdict is medium confidence with `Missing::MixedEvidence`, and an evidence line says which layer also failed later: the lower layer can be the same fault seen late (a router whose LAN side stops answering after its WAN side died, a Wi-Fi disconnect reported more than 1.5 s after pings stopped), so the call is not high confidence (found in the final review; lab script `router-wan-then-lan`). "Not sure" remains for missing probes and sleep.
3. **Roam rule** (`db9b6a2`). Exposed by `roam-lost-traffic`. A router outage that starts with a Wi-Fi roam (a `WifiRoamed` event within the tolerance of the router's failure) is blamed on the Wi-Fi connection, with no sub-cause, as 5.1 lists "a roam that lost traffic" under Wi-Fi connection. The evidence line reads "The Wi-Fi connection moved to another access point and traffic stopped."
4. **Episode close** (`f74b59f`). Exposed by `router-flapping`. An episode now also closes once the first second after the last raw fault is at least the settle time old and no layer is failed, so it closes 10 s after the real recovery instead of about 20 s (the loss window no longer re-counts the episode's own misses). Flapping drops 17 s apart are separate episodes instead of one 63 s outage. 12.6's "roughly 10 s settle tail" after-context is now accurate. Two 8a tests that pinned the close at recovery plus 18 s were updated; `ended_at` is unchanged.
5. **Degradation dating** (`5611585`, then `b688455`). Exposed by `router-slow`, `internet-slow`, `internet-lossy` and `isp-lossy`. A degradation started at the second its threshold was crossed (the fifth slow second, or the second miss), 3 to 5 s after the trouble began. It now starts at its first slow or missed probe, as outages already did. ISP and upstream hop misses (or slow replies) from seconds when the internet answered in time are ignored when dating, mirroring 12.6's rule for rate-limited hops, so a rate-limited ISP ping cannot turn an internet degradation into an ISP verdict (found in review; test `a_rate_limited_isp_ping_while_the_internet_answered_does_not_date_an_isp_degradation`).
6. **Sleep check** (`e17a684`, `runner.rs`). Exposed by `sleep-mid-episode` (1 of 30 runs). A sleep that begins while a tick is waiting on probes finishes the tick after waking, so the next tick saw only a short gap and the sleep went undetected, leaving a ten-minute router episode. A tick that itself lasts longer than `sleep_gap` is now measured from the tick's start, so the episode is still cut as asleep.
7. **Reopen clamp** (`4e62cb4`). Found in review. When the settle time is shorter than the loss window, a reopened episode could be dated to misses that belonged to the previous, closed episode. A reopened episode never starts before the previous one ended.

The scripts also silence everything past a dead router (the ISP hop and the internet hosts) while the router is down, as a real dead router would; `wifi-ap-went-away`, `wifi-pc-disconnected` and `router-down` were changed the same way for the plan's silence-past-a-dead-layer rule (ledger ruling R6) (`97b9862`).

**Spec text edited for consistency:** 5.1 (DNS cadence, the "not sure" bullet) and 12.1 (`dns_every`) and 12.6 (DNS cadence), each marked "changed in 8b, see 13".

### 13.4 Known follow-ups (minor, not fixed)

- The sleep check can misfire on a slow store write (a tick over 5 s); the error is in the safe direction (an episode cut as asleep).
- The roam evidence wording is not accurate when the link truly dropped as well.
- The lab's simulator `http_get` ignores an interface being down, and applies the portal override to LAN `http_get` calls too.

## 14. Phase 8c record (public half)

### 14.1 What was built

- **Routes.** The screen is at `/recorder` (the 24-hour strip, the totals, the episode list and a "Problem now" line while an episode is open) and `/recorder/:id` (one episode). The API gained `GET /api/recorder/coverage`, which returns the spans of time the recorder was recording in a range as `[{start, end}]`. The strip draws what is not covered as "not recorded" rather than as a good stretch.
- **Episode details.** A headline, the sub-cause when there is one, notes on what was missing, the evidence lines and a chart of the second-by-second probes around the episode.
- **Free build limit.** The screen shows the last 24 hours. Episodes are stored for 30 days (12.4); only the screen's window is limited.
- **The demo day.** A bare `--demo` opens with a recorded day. `crates/netlantern/demo/demo-day.json` holds 12 episodes (about 277 KB) with their real verdicts, produced by running 10 of the lab scripts through the recorder engine; one of them (`router-wan-then-lan`) is a medium-confidence verdict with mixed evidence. At start the demo places each episode at its fixed offset before now (the latest starts about an hour ago, the earliest almost 23 hours ago) and writes router aggregates every 10 s for 24 hours, except one unrecorded hour from 8.5 to 7.5 hours ago, so the strip shows a gap. A demo started with a scenario file is not seeded. Regenerate the file with `cargo run -p xtask -- demo-day`.

### 14.2 Wording and colours

Culprit labels, and the colour group each belongs to (five CSS custom properties in `ui/src/styles`, light and dark):

| Culprit | Label | Group |
|---|---|---|
| `wifi_connection` | Wi-Fi connection | `--rec-link` |
| `adapter` | Network adapter | `--rec-link` |
| `router` | Router | `--rec-home` |
| `modem_or_upstream` | Modem or upstream router | `--rec-home` |
| `isp` | Internet provider (ISP) | `--rec-isp` |
| `internet_beyond` | Internet connection (ISP or beyond) | `--rec-isp` |
| `wider_internet` | Wider internet | `--rec-isp` |
| `dns` | DNS (name lookups) | `--rec-service` |
| `sign_in_page` | Sign-in page | `--rec-service` |
| `not_sure` | Not sure | `--rec-unknown` |

- **Headline.** "{Outage|Slow or lossy connection}, {duration}. Likely cause: {label}, {high|medium} confidence." For `not_sure` it ends "Likely cause: not sure."
- **Durations.** Under 60 s: "42 s". Under an hour: "3 min 5 s" (the seconds are dropped when zero). Otherwise "1 h 20 min" (the minutes are dropped when zero).
- **Sub-causes.** `access_point_went_away` reads "The access point went away." and `this_pc_disconnected` reads "This PC disconnected from the Wi-Fi."
- **Missing notes.** Asleep: "This PC was asleep for part of it." Missing probes: "The {layer} wasn't checked for part of it." (link, router, modem or upstream router, ISP hop, internet, DNS). Mixed evidence: "A lower layer also failed later, so this is medium confidence." Lower layer missed: "A lower layer also missed some pings at the same time, so this is medium confidence."
- **Strip.** The legend names the groups "Wi-Fi or adapter", "Router or modem", "ISP or wider internet" (the `--rec-isp` group also covers `internet_beyond` and `wider_internet`, so it is not credited to the provider alone), "DNS or sign-in page" and "Not sure". A medium-confidence verdict is said in the segment's label and marked in the by-cause totals (for example "4 (1 medium)"). An outage is drawn solid and a degradation at 45% opacity. Time with no recording is `--surface-2` with a diagonal hatch; recorded time with no episode is `--surface`.
- **Lists.** Outages and slow or lossy episodes are listed apart in the totals. Wi-Fi drops are never described as "your PC".

### 14.3 Seams in `extensions.ts`

Two exports widen the 5.4 seams. Both have public defaults, and the private build replaces the module (`NL_UI_EXTENSIONS`) to change them. The replacement module must export `recorderRanges` and `recorderActions` as well as `extensionPages`, or the private build fails to bundle.

- `recorderRanges`: the ranges the screen offers. The public build has one, "Last 24 hours". The private build adds 7 days and 30 days (5.1).
- `recorderActions`: extra controls in the screen's header. Empty here; the private build puts its report export there.

### 14.4 Known limits

- The strip and the totals ask for a window rounded to the minute, while the strip's end follows the live time, so the two can differ by under a minute.
- The demo day is a fixture regenerated by hand. Nothing checks that it still matches what the generator and the engine produce, so it can go stale after an engine change until `demo-day` is run again.
- The second-by-second chart is drawn on a canvas, and that drawing has no automated test. The data behind it is tested; the picture is checked by eye.
- The end-to-end test reads the demo day: at least 9 episodes, a Router episode with a "Likely cause: Router" heading and an evidence line.

### 14.5 Engine changes from the real-hardware runs

Found while running the 8c checkpoint on the author's home line and a phone hotspot. Each has a regression test.

1. **ARP after the pings** (PR 14). Windows fails pings that overlap a `SendARP` call after about 125 ms, which recorded a false ISP outage at every start. The router's ARP check now runs only after the tick's pings, in the time left, and only when the router answered no ping.
2. **Faults before an episode's start are not its cause** (PR 15). An episode that began soon after another took the earlier one's failures as its cause. Only the link's weak-signal context is read from before the start.
3. **Capped pings** (PR 16). Carrier networks answer only some pings to hops on the route. A hop that answers under half of at least 30 pings, in at least 5 separate bursts, while the internet answers, is no longer pinged for an hour. A TCP check joins the internet ping after any internet ping miss, so lost pings alone never make an outage.
4. **Internet loss needs TCP to fail too.** Public hosts such as 1.1.1.1 and 8.8.8.8 drop the odd ping while the internet works, and 2 such drops in 10 s made about 50 "slow or lossy" episodes in an afternoon at home. After an internet ping miss, a TCP check joins every internet ping for `loss_window`, and an internet miss counts towards `loss_degraded` only when its TCP check failed as well. Misses in a row still fail the layer as before. The episode is still dated from the first missed ping. Cost: loss that hits ICMP but not TCP is no longer recorded.
5. **A lower layer that missed lowers the confidence.** When the router, an upstream hop or the ISP hop missed a ping within the timing tolerance of the culprit's failure (too few in a row to fail it), the verdict is medium confidence with `Missing::LowerLayerMissed`, and that layer's evidence line says it "also missed some pings at the same time" rather than that it kept answering. Hops discounted for ignoring pings, and DNS verdicts, are left out. Found on a 2-second high-confidence ISP outage in which the router missed 2 of 3 pings.
6. **A dead internet target is set aside.** On the author's line 1.1.1.1 stopped answering ping and TCP while 8.8.8.8 worked, so every other internet check failed and one "slow or lossy" episode stayed open for 5 hours (dropped unstored when the app closed). A target that fails, ping and TCP, while another target was last seen answering is now set aside: for a minute, doubling each time it fails again on its return, up to an hour, and the other targets are checked in its place. While every target fails it is never set aside, so an internet outage is found as fast as before, and the last target is never set aside. Cost: a lossy line checks one target less for a minute after each loss on it.
