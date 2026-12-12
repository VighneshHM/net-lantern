# Changelog

## Unreleased

- A flight recorder, still without a screen, checks the link, router and internet every second, groups failures into episodes and records which layer failed first. It contacts only the addresses diagnosis already uses and the hops on the route to 1.1.1.1; nothing is uploaded.
- A simulated fault lab tests the recorder's verdicts: 26 fault scripts, each run with timing jitter, scored by a benchmark command and a confusion matrix. A real-hardware runbook and a tally command measure the same thing on real networks.
- The recorder now checks DNS every 2 s instead of every 10 s, so a short DNS outage is seen and dated within about 3 s. A lower layer that fails after a higher one no longer gives "not sure", and a router outage that starts with a Wi-Fi roam is blamed on the Wi-Fi connection. Episodes close 10 s after the real recovery, and a slow or lossy stretch starts at its first slow or missed probe.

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
