/** A short "how long ago" for `ms` (unix ms), measured at `now`. */
export function formatAgo(ms: number, now: number): string {
  const s = Math.max(0, Math.floor((now - ms) / 1000));
  if (s < 60) return "just now";
  const min = Math.floor(s / 60);
  if (min < 60) return `${min} min ago`;
  const h = Math.floor(min / 60);
  if (h < 24) return `${h} h ago`;
  const d = Math.floor(h / 24);
  return `${d} ${d === 1 ? "day" : "days"} ago`;
}

const pad = (n: number) => String(n).padStart(2, "0");

/** Local 24-hour clock time, "14:02". */
export function clockTime(ms: number): string {
  const d = new Date(ms);
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** `clockTime`, with the day ("12 Dec, 14:02") when `ms` is not on the same local day as `now`. */
export function clockTimeWithDay(ms: number, now: number): string {
  if (new Date(ms).toDateString() === new Date(now).toDateString()) return clockTime(ms);
  const day = new Date(ms).toLocaleDateString([], { day: "numeric", month: "short" });
  return `${day}, ${clockTime(ms)}`;
}

/** Local 24-hour clock time with seconds, "14:02:09". */
export function clockTimeSeconds(ms: number): string {
  return `${clockTime(ms)}:${pad(new Date(ms).getSeconds())}`;
}
