import { Link } from "react-router";
import type { Episode } from "../api/recorder";
import { culpritLabel, formatDuration } from "../lib/recorder";
import { clockTimeWithDay } from "../lib/time";

const th = "py-2 pr-4 text-left font-medium text-text-muted";

/** The episodes, newest first, each linking to its details. */
export function EpisodeList({
  episodes,
  now,
  period = "the last 24 hours",
}: {
  episodes: Episode[];
  now: number;
  /** Finishes "No problems recorded in …". */
  period?: string;
}) {
  if (episodes.length === 0) {
    return <p className="m-0 text-text-muted">No problems recorded in {period}.</p>;
  }
  const sorted = [...episodes].sort((a, b) => b.started_at - a.started_at);
  return (
    <table className="w-full border-collapse text-sm">
      <thead>
        <tr>
          <th className={th}>When</th>
          <th className={th}>How long</th>
          <th className={th}>Kind</th>
          <th className={th}>Likely cause</th>
          <th className={th}>Confidence</th>
        </tr>
      </thead>
      <tbody>
        {sorted.map((e) => {
          const when = clockTimeWithDay(e.started_at, now);
          const { culprit, confidence } = e.verdict;
          return (
            <tr key={e.id ?? e.started_at} className="border-t border-border">
              <td className="py-2 pr-4">
                {e.id === null ? (
                  when
                ) : (
                  <Link to={`/recorder/${e.id}`} className="font-medium text-accent">
                    {when}
                  </Link>
                )}
              </td>
              <td className="py-2 pr-4">{formatDuration(e.ended_at - e.started_at)}</td>
              <td className="py-2 pr-4">{e.kind === "outage" ? "Outage" : "Slow or lossy"}</td>
              <td className="py-2 pr-4">{culpritLabel(culprit)}</td>
              <td className="py-2 pr-4">
                {culprit === "not_sure" ? "—" : confidence === "high" ? "High" : "Medium"}
              </td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}
