import { useState } from "react";
import { Link, useParams } from "react-router";
import { useEpisode } from "../api/recorder";
import { headline, missingText, subCauseText } from "../lib/recorder";
import { clockTimeWithDay, clockTimeSeconds } from "../lib/time";
import { SecondsChart } from "./SecondsChart";

const NOT_STORED = "This episode is no longer stored.";

function Back() {
  return (
    <Link to="/recorder" className="text-sm font-medium text-accent">
      ← Recorder
    </Link>
  );
}

function NotStored() {
  return (
    <div className="flex flex-col gap-3">
      <Back />
      <p className="m-0">{NOT_STORED}</p>
    </div>
  );
}

/** The page for one recorder episode: verdict, evidence, and the per-second probes. */
export function EpisodeDetails() {
  const { episodeId } = useParams();
  const id = /^\d+$/.test(episodeId ?? "") ? Number(episodeId) : null;
  const [now] = useState(() => Date.now());
  const query = useEpisode(id ?? -1, id !== null);

  if (id === null) return <NotStored />;
  if (query.isError) {
    return (
      <div className="flex flex-col gap-3">
        <Back />
        <p className="m-0 text-bad">Couldn&apos;t load this episode.</p>
      </div>
    );
  }
  if (query.isPending) return <p className="m-0 text-text-muted">Loading…</p>;
  if (query.data === null) return <NotStored />;

  const { episode, seconds } = query.data;
  const { verdict } = episode;

  return (
    <div className="flex flex-col gap-5">
      <Back />
      <header className="flex flex-col gap-1">
        <h1 className="m-0 text-2xl font-bold">{headline(episode)}</h1>
        <p className="m-0 text-sm text-text-muted">
          From {clockTimeWithDay(episode.started_at, now)} to {clockTimeWithDay(episode.ended_at, episode.started_at)}
        </p>
      </header>
      {(verdict.sub_cause !== null || verdict.missing.length > 0) && (
        <div className="flex flex-col gap-1">
          {verdict.sub_cause !== null && <p className="m-0">{subCauseText(verdict.sub_cause)}</p>}
          {verdict.missing.map((m, i) => (
            <p key={i} className="m-0 text-text-muted">
              {missingText(m)}
            </p>
          ))}
        </div>
      )}
      {verdict.evidence.length > 0 && (
        <section className="flex flex-col gap-2">
          <h2 className="m-0 text-sm font-medium text-text-muted">What was seen</h2>
          <ul className="m-0 flex list-none flex-col gap-1 p-0">
            {verdict.evidence.map((e, i) => (
              <li key={i}>{`${clockTimeSeconds(e.at)} ${e.text}`}</li>
            ))}
          </ul>
        </section>
      )}
      <section className="flex flex-col gap-3 rounded-xl border border-border bg-surface p-5">
        {seconds.length === 0 ? (
          <p className="m-0 text-text-muted">No second-by-second data was kept for this episode.</p>
        ) : (
          <SecondsChart seconds={seconds} start={episode.started_at} end={episode.ended_at} />
        )}
      </section>
    </div>
  );
}
