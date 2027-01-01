# Changelog

## Unreleased

## 0.2.1

- The app's startup is now a library function, so other builds can add their own features.

## 0.2.0

- A flight recorder checks the link, router and internet every second, groups failures into episodes and records which layer failed first. It contacts only the addresses diagnosis already uses and the hops on the route to 1.1.1.1; nothing is uploaded.
- A simulated fault lab tests the recorder's verdicts: 27 fault scripts, each run with timing jitter, scored by a benchmark command and a confusion matrix. A real-hardware runbook and a tally command measure the same thing on real networks.
- The recorder now checks DNS every 2 s instead of every 10 s, so a short DNS outage is seen and dated within about 3 s. A lower layer that fails after a higher one no longer gives "not sure", and a router outage that starts with a Wi-Fi roam is blamed on the Wi-Fi connection. Episodes close 10 s after the real recovery, and a slow or lossy stretch starts at its first slow or missed probe.
- The new Recorder screen shows the last 24 hours as a strip, with totals by likely cause and a list of the problems the recorder saw. Open one to read what it concluded in plain words, the evidence behind it and a chart of the second-by-second checks. Episodes are kept for 30 days.
- Starting `--demo` with no scenario now opens with a recorded day of 12 problems, taken from real recorder verdicts on the fault lab's scripts, so the Recorder screen has something to show.

## 0.1.0

- Quick scan and deep scan find every device on your home network, with its address, maker and open services.
- Give devices your own names and star the ones you care about.
- Layer-by-layer diagnosis checks your link, router, internet and DNS in turn and tells you where a problem starts.
- Wi-Fi quality shows signal strength and channel crowding.
- Monitoring watches the network over time and raises alerts when a new device joins, a starred device goes offline or the connection degrades.
- The network map draws your devices on a map.
- Open the dashboard from your phone on the same network.
- The desktop app lives in the system tray and can start at login.
- It checks for updates, can copy debug info for a bug report, and can delete all of its data.
