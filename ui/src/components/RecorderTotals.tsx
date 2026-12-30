import { culpritLabel, formatDuration, type Totals } from "../lib/recorder";

const hour = (h: number) => `${String(h).padStart(2, "0")}:00`;
const count = (n: number, medium: number) => (medium > 0 ? `${n} (${medium} medium)` : `${n}`);
const nextHour = (h: number) => hour((h + 1) % 24);

export function RecorderTotals({ totals }: { totals: Totals }) {
  const { uptime, outages, degradations, byCulprit, worstHours } = totals;
  return (
    <section aria-label="Totals" className="flex flex-col gap-3">
      <div className="flex flex-wrap items-baseline gap-x-8 gap-y-2">
        <div>
          <div className="text-xs text-text-muted">Uptime</div>
          <div className="text-3xl font-bold">
            {uptime === null ? "—" : `${(Math.floor(uptime * 1000 + 1e-9) / 10).toFixed(1)}%`}
          </div>
        </div>
        <p className="m-0 text-sm">Outages: {outages.count}, {formatDuration(outages.ms)}</p>
        <p className="m-0 text-sm">
          Slow or lossy: {degradations.count}, {formatDuration(degradations.ms)}
        </p>
      </div>
      {byCulprit.length > 0 && (
        <table className="w-full max-w-xl border-collapse text-sm">
          <thead>
            <tr className="text-left text-text-muted">
              <th className="py-1 pr-4 font-medium">Likely cause</th>
              <th className="py-1 pr-4 font-medium">Outages</th>
              <th className="py-1 pr-4 font-medium">Slow or lossy</th>
              <th className="py-1 font-medium">Total time</th>
            </tr>
          </thead>
          <tbody>
            {byCulprit.map((c) => (
              <tr key={c.culprit} className="border-t border-border">
                <td className="py-1 pr-4">{culpritLabel(c.culprit)}</td>
                <td className="py-1 pr-4">{count(c.outages, c.mediumOutages)}</td>
                <td className="py-1 pr-4">{count(c.degradations, c.mediumDegradations)}</td>
                <td className="py-1">{formatDuration(c.ms)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {worstHours.length > 0 && (
        <p className="m-0 text-sm text-text-muted">
          Worst hours: {worstHours.map((w) => `${hour(w.hour)}–${nextHour(w.hour)}`).join(", ")}
        </p>
      )}
    </section>
  );
}
