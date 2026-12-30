import type { Device } from "../api/queries";
import type { Alert } from "../api/alerts";
import type { MonitorStatus, MonitorTick } from "../api/monitor";
import type { Culprit, Episode, RecorderStatus } from "../api/recorder";

export function device(over: Partial<Device> = {}): Device {
  return {
    id: 1,
    ip: "192.168.1.10",
    mac: "aa:bb:cc:dd:ee:01",
    private_mac: false,
    vendor: null,
    hostname: null,
    name: null,
    display_name: "Device",
    type: "unknown",
    type_confidence: 0,
    starred: false,
    is_new: false,
    online: true,
    answers_ping: true,
    rtt_ms: 3,
    is_self: false,
    is_gateway: false,
    first_seen: 1_000,
    last_seen: 2_000,
    services: [],
    open_ports: [],
    ports: [],
    os_guess: null,
    deep_scanned_at: null,
    ...over,
  };
}

export function tick(over: Partial<MonitorTick> = {}): MonitorTick {
  return {
    ts: 1_000,
    network_id: 1,
    gateway_rtt_ms: 3,
    internet_rtt_ms: null,
    router_lost: 0,
    router_window: 30,
    dns_ms: null,
    wifi_rssi_dbm: null,
    ...over,
  };
}

export function monitorStatus(over: Partial<MonitorStatus> = {}): MonitorStatus {
  return {
    state: "monitoring",
    network_id: 1,
    session_started_at: 1_000,
    last: tick(),
    checks: [],
    ...over,
  };
}

export function alert(over: Partial<Alert> = {}): Alert {
  return {
    id: 1,
    rule: "internet_down",
    key: "internet_down",
    severity: "critical",
    title: "Internet is down",
    detail: "",
    suppressed: false,
    state: "open",
    incident_id: 1,
    opened_at: 1_000,
    acked_at: null,
    resolved_at: null,
    ...over,
  };
}

/** A stored recorder episode (outage, router, high confidence) unless overridden. */
export function recEpisode(over: Partial<Episode> & { culprit?: Culprit } = {}): Episode {
  const { culprit = "router", ...rest } = over;
  return {
    id: 1,
    network_id: 1,
    started_at: 1_000,
    ended_at: 2_000,
    kind: "outage",
    verdict: { culprit, sub_cause: null, confidence: "high", missing: [], evidence: [] },
    ...rest,
  };
}

export function recStatus(over: Partial<RecorderStatus> = {}): RecorderStatus {
  return {
    state: "recording",
    since: 1_000,
    open_episode_started_at: null,
    path: null,
    last: null,
    ...over,
  };
}
