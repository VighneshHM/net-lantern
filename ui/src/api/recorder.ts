/**
 * The flight recorder's API types and query hooks (`/api/recorder/*`). The
 * types mirror the server's serde output.
 */
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { apiFetch, unwrap } from "./client";

/** A half-open `[start, end)` stretch of Unix ms, from `/api/recorder/coverage`. */
export interface Span {
  start: number;
  end: number;
}

/** Bottom-up order. */
export type RecorderLayer = "link" | "router" | "upstream" | "isp" | "internet" | "dns";

/** Rust's externally tagged enum: a bare string, or a one-key object. */
export type Probe = { answered: { rtt_ms: number } } | "no_answer" | "not_probed";

export type LinkKind = "wifi" | "ethernet";

export interface LinkSnapshot {
  kind: LinkKind;
  connected: boolean;
  rssi_dbm: number | null;
  bssid: string | null;
}

export type DisconnectReason = "access_point_went_away" | "this_pc_disconnected" | "unknown";

/** `at` is Unix ms. */
export type LinkEvent =
  | { type: "wifi_disconnected"; at: number; reason: DisconnectReason; raw_reason: number | null }
  | { type: "wifi_connected"; at: number; bssid: string | null }
  | { type: "wifi_roamed"; at: number; from: string | null; to: string | null }
  | { type: "interface_down"; at: number }
  | { type: "interface_up"; at: number }
  | { type: "address_changed"; at: number };

/** One row of the 1 s ring buffer; `at` is Unix ms. */
export interface RecorderSecond {
  at: number;
  link: LinkSnapshot;
  events: LinkEvent[];
  router: Probe;
  upstream: Probe[];
  isp: Probe;
  internet: Probe;
  dns: Probe;
  portal: boolean | null;
}

export type RecorderState = "recording" | "not_connected" | "stopped";

export interface RoutePath {
  upstream: string[];
  isp: string | null;
  traced_at: number;
}

export interface RecorderStatus {
  state: RecorderState;
  since: number | null;
  open_episode_started_at: number | null;
  path: RoutePath | null;
  last: RecorderSecond | null;
}

export type EpisodeKind = "outage" | "degradation";

export type Culprit =
  | "wifi_connection"
  | "adapter"
  | "router"
  | "modem_or_upstream"
  | "isp"
  | "internet_beyond"
  | "wider_internet"
  | "dns"
  | "sign_in_page"
  | "not_sure";

export type SubCause = "access_point_went_away" | "this_pc_disconnected";

export type Confidence = "high" | "medium";

export type Missing =
  | "asleep"
  | { probes_missing: RecorderLayer }
  | "mixed_evidence"
  | "lower_layer_missed";

export interface Evidence {
  at: number;
  layer: RecorderLayer | null;
  text: string;
}

export interface Verdict {
  culprit: Culprit;
  sub_cause: SubCause | null;
  confidence: Confidence;
  missing: Missing[];
  evidence: Evidence[];
}

/** A stored episode. Lists carry no seconds; the detail has them. */
export interface Episode {
  id: number | null;
  network_id: number | null;
  started_at: number;
  ended_at: number;
  kind: EpisodeKind;
  verdict: Verdict;
}

export interface EpisodeDetail {
  episode: Episode;
  seconds: RecorderSecond[];
}

/** One 10-second bucket of one layer's probes. */
export interface RecorderAggregate {
  network_id: number | null;
  layer: RecorderLayer;
  bucket_start: number;
  min_ms: number | null;
  avg_ms: number | null;
  max_ms: number | null;
  sent: number;
  lost: number;
}

/** The recorder's WebSocket events (`type` and `data`, as in `ServerEvent`). */
export type RecorderEvent =
  | { type: "recorder.episode_started"; data: { at: number } }
  | { type: "recorder.episode_ended"; data: { episode: Episode } }
  | { type: "recorder.episode_discarded"; data: { started_at: number } };

export interface RecorderRange {
  from: number;
  to: number;
}

export function useRecorderStatus() {
  return useQuery({
    queryKey: ["recorder", "status"],
    queryFn: async () => unwrap(await apiFetch<RecorderStatus>("/api/recorder")),
    refetchInterval: 30_000,
    retry: false,
  });
}

export function useEpisodes(range: RecorderRange) {
  return useQuery({
    queryKey: ["recorder", "episodes", range],
    queryFn: async () =>
      unwrap(
        await apiFetch<Episode[]>(`/api/recorder/episodes?from=${range.from}&to=${range.to}`),
      ),
    // The key's `to` moves every minute; keep showing the last answer meanwhile.
    placeholderData: keepPreviousData,
    retry: false,
  });
}

export function useCoverage(range: RecorderRange) {
  return useQuery({
    queryKey: ["recorder", "coverage", range],
    queryFn: async () =>
      unwrap(await apiFetch<Span[]>(`/api/recorder/coverage?from=${range.from}&to=${range.to}`)),
    placeholderData: keepPreviousData,
    retry: false,
  });
}

/** One stored episode with its seconds; `null` when it is not stored (404). */
export function useEpisode(id: number, enabled = true) {
  return useQuery({
    enabled,
    queryKey: ["recorder", "episode", id],
    queryFn: async () => {
      const res = await apiFetch<EpisodeDetail>(`/api/recorder/episodes/${id}`);
      if (!res.ok && res.status === 404) return null;
      return unwrap(res);
    },
    retry: false,
  });
}
