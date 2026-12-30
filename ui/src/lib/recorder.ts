/**
 * Pure helpers behind the recorder screen: wording, the strip's segments and
 * the day's totals. Nothing here reads the clock; `now` is passed in.
 */
import type {
  Culprit,
  Episode,
  EpisodeKind,
  Missing,
  RecorderLayer,
  Span,
  SubCause,
} from "../api/recorder";

export type Group = "link" | "home" | "isp" | "service" | "unknown";

const CULPRITS: Record<Culprit, { label: string; group: Group }> = {
  wifi_connection: { label: "Wi-Fi connection", group: "link" },
  adapter: { label: "Network adapter", group: "link" },
  router: { label: "Router", group: "home" },
  modem_or_upstream: { label: "Modem or upstream router", group: "home" },
  isp: { label: "Internet provider (ISP)", group: "isp" },
  internet_beyond: { label: "Internet connection (ISP or beyond)", group: "isp" },
  wider_internet: { label: "Wider internet", group: "isp" },
  dns: { label: "DNS (name lookups)", group: "service" },
  sign_in_page: { label: "Sign-in page", group: "service" },
  not_sure: { label: "Not sure", group: "unknown" },
};

const LAYER_WORDS: Record<RecorderLayer, string> = {
  link: "link",
  router: "router",
  upstream: "modem or upstream router",
  isp: "ISP hop",
  internet: "internet",
  dns: "DNS",
};

/** "ISP hop", "router" and the like, for one layer. */
export function layerWord(l: RecorderLayer): string {
  return LAYER_WORDS[l];
}

export function culpritLabel(c: Culprit): string {
  return CULPRITS[c].label;
}

export function culpritGroup(c: Culprit): Group {
  return CULPRITS[c].group;
}

/** Rounds to whole seconds, then "3 s", "2 min 40 s", "2 min", "1 h 5 min", "2 h". */
export function formatDuration(ms: number): string {
  const total = Math.round(ms / 1000);
  if (total < 60) return `${total} s`;
  if (total < 3600) {
    const m = Math.floor(total / 60);
    const s = total % 60;
    return s === 0 ? `${m} min` : `${m} min ${s} s`;
  }
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  return m === 0 ? `${h} h` : `${h} h ${m} min`;
}

export function headline(e: Episode): string {
  const what = e.kind === "outage" ? "Outage" : "Slow or lossy connection";
  const duration = formatDuration(e.ended_at - e.started_at);
  const { culprit, confidence } = e.verdict;
  const cause =
    culprit === "not_sure" ? "not sure" : `${culpritLabel(culprit)}, ${confidence} confidence`;
  return `${what}, ${duration}. Likely cause: ${cause}.`;
}

export function subCauseText(s: SubCause): string {
  return s === "access_point_went_away"
    ? "The access point went away."
    : "This PC disconnected from the Wi-Fi.";
}

export function missingText(m: Missing): string {
  if (m === "asleep") return "This PC was asleep for part of it.";
  if (m === "mixed_evidence") return "A lower layer also failed later, so this is medium confidence.";
  if (m === "lower_layer_missed")
    return "A lower layer also missed some pings at the same time, so this is medium confidence.";
  return `The ${LAYER_WORDS[m.probes_missing]} wasn't checked for part of it.`;
}

export interface Segment {
  start: number;
  end: number;
  group: Group;
  kind: EpisodeKind | "ongoing";
  episodeId: number | null;
}

/** Episodes clipped to the window, plus the open one as `[open, now)`, sorted by start. */
export function segments(
  episodes: Episode[],
  open: number | null,
  window: Span,
  now: number,
): Segment[] {
  const out: Segment[] = [];
  for (const e of episodes) {
    const start = Math.max(e.started_at, window.start);
    const end = Math.min(e.ended_at, window.end);
    if (end <= start) continue;
    out.push({
      start,
      end,
      group: culpritGroup(e.verdict.culprit),
      kind: e.kind,
      episodeId: e.id,
    });
  }
  if (open !== null) {
    const start = Math.max(open, window.start);
    const end = Math.min(now, window.end);
    if (end > start) out.push({ start, end, group: "unknown", kind: "ongoing", episodeId: null });
  }
  return out.sort((a, b) => a.start - b.start);
}

export interface Totals {
  observedMs: number;
  uptime: number | null;
  outages: { count: number; ms: number };
  degradations: { count: number; ms: number };
  byCulprit: {
    culprit: Culprit;
    outages: number;
    degradations: number;
    /** How many of `outages` / `degradations` carry only medium confidence. */
    mediumOutages: number;
    mediumDegradations: number;
    ms: number;
  }[];
  worstHours: { hour: number; ms: number }[];
}

/** Sorted, merged spans. */
function union(spans: Span[]): Span[] {
  const sorted = spans.filter((s) => s.end > s.start).sort((a, b) => a.start - b.start);
  const out: Span[] = [];
  for (const s of sorted) {
    const last = out[out.length - 1];
    if (last && s.start <= last.end) last.end = Math.max(last.end, s.end);
    else out.push({ ...s });
  }
  return out;
}

function clip(s: Span, window: Span): Span {
  return { start: Math.max(s.start, window.start), end: Math.min(s.end, window.end) };
}

const sumMs = (spans: Span[]) => spans.reduce((n, s) => n + (s.end - s.start), 0);

export function totals(episodes: Episode[], coverage: Span[], window: Span): Totals {
  const clipped = episodes
    .map((e) => ({ e, span: clip({ start: e.started_at, end: e.ended_at }, window) }))
    .filter((x) => x.span.end > x.span.start);

  const observedMs = sumMs(
    union([...coverage.map((c) => clip(c, window)), ...clipped.map((x) => x.span)]),
  );
  const outageUnionMs = sumMs(
    union(clipped.filter((x) => x.e.kind === "outage").map((x) => x.span)),
  );
  const uptime = observedMs === 0 ? null : 1 - outageUnionMs / observedMs;

  const outages = { count: 0, ms: 0 };
  const degradations = { count: 0, ms: 0 };
  const culprits = new Map<
    Culprit,
    {
      outages: number;
      degradations: number;
      mediumOutages: number;
      mediumDegradations: number;
      ms: number;
    }
  >();
  const hours = new Map<number, number>();

  for (const { e, span } of clipped) {
    const ms = span.end - span.start;
    const bucket = e.kind === "outage" ? outages : degradations;
    bucket.count += 1;
    bucket.ms += ms;

    const c = culprits.get(e.verdict.culprit) ?? {
      outages: 0,
      degradations: 0,
      mediumOutages: 0,
      mediumDegradations: 0,
      ms: 0,
    };
    const medium = e.verdict.confidence === "medium" ? 1 : 0;
    if (e.kind === "outage") {
      c.outages += 1;
      c.mediumOutages += medium;
    } else {
      c.degradations += 1;
      c.mediumDegradations += medium;
    }
    c.ms += ms;
    culprits.set(e.verdict.culprit, c);

    // Split across local-hour boundaries.
    let t = span.start;
    while (t < span.end) {
      const d = new Date(t);
      const next = new Date(
        d.getFullYear(),
        d.getMonth(),
        d.getDate(),
        d.getHours() + 1,
        0,
        0,
        0,
      ).getTime();
      const stop = Math.min(next, span.end);
      hours.set(d.getHours(), (hours.get(d.getHours()) ?? 0) + (stop - t));
      t = stop;
    }
  }

  return {
    observedMs,
    uptime,
    outages,
    degradations,
    byCulprit: [...culprits.entries()]
      .map(([culprit, v]) => ({ culprit, ...v }))
      .sort((a, b) => b.ms - a.ms),
    worstHours: [...hours.entries()]
      .filter(([, ms]) => ms > 0)
      .map(([hour, ms]) => ({ hour, ms }))
      .sort((a, b) => b.ms - a.ms || a.hour - b.hour)
      .slice(0, 3),
  };
}
