import { useMemo, useState } from "react";
import { recorderActions, recorderRanges } from "@netlantern/extensions";
import { useCoverage, useEpisodes, useRecorderStatus, type RecorderStatus } from "../api/recorder";
import { EpisodeList } from "../components/EpisodeList";
import { RecorderStrip } from "../components/RecorderStrip";
import { RecorderTotals } from "../components/RecorderTotals";
import { totals } from "../lib/recorder";
import { clockTime } from "../lib/time";
import { useNow } from "../lib/useNow";

function statusLine(s: RecorderStatus): string {
  let line =
    s.state === "recording"
      ? s.since === null
        ? "Recording"
        : `Recording since ${clockTime(s.since)}`
      : s.state === "not_connected"
        ? "Not connected to a network"
        : "Not recording";
  if (s.open_episode_started_at !== null) {
    line += `. Problem now, started ${clockTime(s.open_episode_started_at)}`;
  }
  return line;
}

export function Recorder() {
  const [rangeId, setRangeId] = useState(recorderRanges[0].id);
  const range = recorderRanges.find((r) => r.id === rangeId) ?? recorderRanges[0];
  const now = useNow();
  // Whole minutes, so the query keys hold still between refreshes.
  const to = Math.floor(now / 60_000) * 60_000;
  const query = useMemo(() => ({ from: to - range.ms, to }), [to, range.ms]);
  const window = useMemo(() => ({ start: query.from, end: query.to }), [query]);

  const status = useRecorderStatus();
  const episodes = useEpisodes(query);
  const coverage = useCoverage(query);

  const sums = useMemo(
    () => totals(episodes.data ?? [], coverage.data ?? [], window),
    [episodes.data, coverage.data, window],
  );

  const period = /^last\b/i.test(range.label)
    ? `the ${range.label.toLowerCase()}`
    : range.label.toLowerCase();

  return (
    <>
      <div className="flex flex-col gap-1">
        <h1 className="m-0 text-2xl font-bold">Recorder</h1>
        {status.data && <p className="m-0 text-sm text-text-muted">{statusLine(status.data)}</p>}
      </div>
      {(recorderRanges.length > 1 || recorderActions.length > 0) && (
        <div className="flex flex-wrap items-center gap-3">
          {recorderRanges.length > 1 && (
            <select
              aria-label="Range"
              value={range.id}
              onChange={(e) => setRangeId(e.target.value)}
              className="min-h-11 rounded-lg border border-border-strong bg-surface-2 px-3 text-sm text-text"
            >
              {recorderRanges.map((r) => (
                <option key={r.id} value={r.id}>
                  {r.label}
                </option>
              ))}
            </select>
          )}
          {recorderActions}
        </div>
      )}
      {episodes.isError || coverage.isError ? (
        <p role="alert" className="m-0 text-bad">
          Couldn&apos;t load the recorder.
        </p>
      ) : (
        <>
          <RecorderStrip
            episodes={episodes.data ?? []}
            open={status.data?.open_episode_started_at ?? null}
            coverage={coverage.data ?? []}
            window={window}
            now={to}
          />
          <RecorderTotals totals={sums} />
          <EpisodeList episodes={episodes.data ?? []} now={to} period={period} />
        </>
      )}
    </>
  );
}
