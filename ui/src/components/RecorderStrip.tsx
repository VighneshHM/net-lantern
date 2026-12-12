import { Link } from "react-router";
import type { Episode, Span } from "../api/recorder";
import {
  culpritLabel,
  formatDuration,
  segments,
  type Group,
  type Segment,
} from "../lib/recorder";
import { clockTime } from "../lib/time";

const W = 1000;
const H = 32;
const SIX_HOURS = 6 * 3_600_000;

export const GROUP_COLOUR: Record<Group, string> = {
  link: "var(--rec-link)",
  home: "var(--rec-home)",
  isp: "var(--rec-isp)",
  service: "var(--rec-service)",
  unknown: "var(--rec-unknown)",
};

const LEGEND: { group: Group; label: string }[] = [
  { group: "link", label: "Wi-Fi or adapter" },
  { group: "home", label: "Router or modem" },
  { group: "isp", label: "ISP or wider internet" },
  { group: "service", label: "DNS or sign-in page" },
  { group: "unknown", label: "Not sure" },
];

/** The parts of `window` that no coverage span touches. */
function gaps(coverage: Span[], window: Span): Span[] {
  const spans = coverage
    .map((c) => ({ start: Math.max(c.start, window.start), end: Math.min(c.end, window.end) }))
    .filter((c) => c.end > c.start)
    .sort((a, b) => a.start - b.start);
  const out: Span[] = [];
  let at = window.start;
  for (const s of spans) {
    if (s.start > at) out.push({ start: at, end: s.start });
    at = Math.max(at, s.end);
  }
  if (at < window.end) out.push({ start: at, end: window.end });
  return out;
}

/** Local times at a multiple of six hours inside the window. */
function ticks(window: Span): number[] {
  const d = new Date(window.start);
  d.setMinutes(0, 0, 0);
  d.setHours(Math.floor(d.getHours() / 6) * 6);
  const out: number[] = [];
  // Step by local clock, so a daylight-saving change does not shift the labels.
  for (let t = d.getTime(); t < window.end; ) {
    if (t >= window.start) out.push(t);
    const next = new Date(t);
    next.setHours(next.getHours() + 6);
    t = next.getTime() > t ? next.getTime() : t + SIX_HOURS;
  }
  return out;
}

function segmentLabel(seg: Segment, episode: Episode | undefined): string {
  if (seg.kind === "ongoing") return `Problem now, started ${clockTime(seg.start)}`;
  const e = episode;
  const start = e?.started_at ?? seg.start;
  const ms = e ? e.ended_at - e.started_at : seg.end - seg.start;
  const cause = e ? culpritLabel(e.verdict.culprit) : "Problem";
  const what = seg.kind === "outage" ? "outage" : "slow or lossy";
  const medium = e?.verdict.confidence === "medium" ? ", medium confidence" : "";
  return `${cause} ${what}, ${clockTime(start)}, ${formatDuration(ms)}${medium}`;
}

/**
 * The window as one 32 px bar: unrecorded time hatched, episodes coloured by
 * culprit group (outages solid, slow or lossy at 45 %), the open one unlinked.
 */
export function RecorderStrip({
  episodes,
  open,
  coverage,
  window,
  now,
}: {
  episodes: Episode[];
  open: number | null;
  coverage: Span[];
  window: Span;
  now: number;
}) {
  const span = window.end - window.start;
  const x = (t: number) => ((t - window.start) / span) * W;
  const byId = new Map(episodes.map((e) => [e.id, e]));

  return (
    <div className="flex flex-col gap-2">
      <svg
        width="100%"
        height={H}
        viewBox={`0 0 ${W} ${H}`}
        preserveAspectRatio="none"
        role="group"
        aria-label="Recorded connection over the selected range"
        className="block overflow-hidden rounded-lg border border-border"
      >
        <defs>
          <pattern
            id="rec-hatch"
            width="6"
            height="6"
            patternUnits="userSpaceOnUse"
            patternTransform="rotate(45)"
          >
            <rect width="6" height="6" fill="var(--surface-2)" />
            <line x1="0" y1="0" x2="0" y2="6" stroke="var(--border-strong)" strokeWidth="2" />
          </pattern>
        </defs>
        <rect x={0} y={0} width={W} height={H} fill="var(--surface)" />
        {gaps(coverage, window).map((g) => (
          <rect
            key={g.start}
            data-testid="unrecorded"
            x={x(g.start)}
            y={0}
            width={Math.max(x(g.end) - x(g.start), 1)}
            height={H}
            fill="url(#rec-hatch)"
          />
        ))}
        {ticks(window).map((t) => (
          <line
            key={t}
            x1={x(t)}
            x2={x(t)}
            y1={0}
            y2={H}
            stroke="var(--border-strong)"
            strokeWidth={1}
            vectorEffect="non-scaling-stroke"
          />
        ))}
        {segments(episodes, open, window, now).map((seg) => {
          // At least 3 units wide, and never pushed past the right edge.
          const width = Math.max(x(seg.end) - x(seg.start), 3);
          const rect = (
            <rect
              x={Math.min(x(seg.start), W - width)}
              y={0}
              width={width}
              height={H}
              fill={GROUP_COLOUR[seg.group]}
              fillOpacity={seg.kind === "degradation" ? 0.45 : 1}
            />
          );
          const label = segmentLabel(seg, byId.get(seg.episodeId));
          if (seg.episodeId === null) {
            return (
              <g key="ongoing" role="img" aria-label={label}>
                <title>{label}</title>
                {rect}
              </g>
            );
          }
          return (
            <Link key={seg.episodeId} to={`/recorder/${seg.episodeId}`} aria-label={label}>
              <title>{label}</title>
              {rect}
            </Link>
          );
        })}
      </svg>
      <div className="relative h-4 text-xs text-text-muted" aria-hidden="true">
        {ticks(window).map((t) => (
          <span
            key={t}
            className="absolute -translate-x-1/2"
            style={{ left: `${(x(t) / W) * 100}%` }}
          >
            {clockTime(t)}
          </span>
        ))}
      </div>
      <ul className="m-0 flex list-none flex-wrap gap-x-4 gap-y-1 p-0 text-xs text-text-muted">
        {LEGEND.map(({ group, label }) => (
          <li key={group} className="flex items-center gap-1.5">
            <span
              className="inline-block h-3 w-3 rounded-sm"
              style={{ background: GROUP_COLOUR[group] }}
            />
            {label}
          </li>
        ))}
        <li className="flex items-center gap-1.5">
          <span className="inline-block h-3 w-3 rounded-sm border border-border bg-surface-2" />
          Not recorded
        </li>
        <li>Faded bars were slow or lossy rather than down.</li>
      </ul>
    </div>
  );
}
