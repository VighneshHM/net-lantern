import type { Probe, RecorderLayer, RecorderSecond } from "../api/recorder";

export interface SecondsSeries {
  /** Unix seconds, for uPlot. */
  ts: number[];
  router: (number | null)[];
  isp: (number | null)[];
  internet: (number | null)[];
  dns: (number | null)[];
  misses: { layer: RecorderLayer; at: number }[];
}

type Charted = "router" | "isp" | "internet" | "dns";
const LAYERS: Charted[] = ["router", "isp", "internet", "dns"];

function rtt(p: Probe): number | null {
  return typeof p === "object" ? p.answered.rtt_ms : null;
}

/** Column-per-layer series for the details chart; unanswered probes become gaps and misses. */
export function secondsSeries(seconds: RecorderSecond[]): SecondsSeries {
  const out: SecondsSeries = { ts: [], router: [], isp: [], internet: [], dns: [], misses: [] };
  for (const s of seconds) {
    const at = s.at / 1000;
    out.ts.push(at);
    for (const layer of LAYERS) {
      const p = s[layer];
      out[layer].push(rtt(p));
      if (p === "no_answer") out.misses.push({ layer, at });
    }
  }
  return out;
}
