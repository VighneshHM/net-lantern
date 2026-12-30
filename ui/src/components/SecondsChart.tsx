import { useEffect, useRef } from "react";
import uPlot from "uplot";
import "uplot/dist/uPlot.min.css";
import type { RecorderSecond } from "../api/recorder";
import { layerWord } from "../lib/recorder";
import { secondsSeries } from "../lib/secondsSeries";

const HEIGHT = 260;
// 12 px rows fit the 10 px labels; the labels sit in the y axis' column, left of the markers.
const ROW = 12;
const ROWS = ["router", "isp", "internet", "dns"] as const;
const BAND = ROW * ROWS.length + 6;

function token(name: string, fallback: string): string {
  const v = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  return v === "" ? fallback : v;
}

/** Second-by-second round trips for one episode, with misses marked under the plot. */
export function SecondsChart({
  seconds,
  start,
  end,
}: {
  seconds: RecorderSecond[];
  /** Episode start and end, Unix ms; shaded on the plot. */
  start: number;
  end: number;
}) {
  const host = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const el = host.current;
    if (!el) return;
    const s = secondsSeries(seconds);
    const colours = {
      router: token("--accent", "#46C2E8"),
      isp: token("--rec-isp", "#4DA3FF"),
      internet: token("--warn", "#E3B341"),
      dns: token("--rec-service", "#3FD0B0"),
    };
    const muted = token("--text-muted", "#93A4B3");
    const grid = token("--border", "#223040");
    const bad = token("--bad", "#FF7B72");
    const axis = { stroke: muted, grid: { stroke: grid }, ticks: { stroke: grid } };
    const width = () => Math.max(el.clientWidth, 200);
    const data = [s.ts, s.router, s.isp, s.internet, s.dns] as unknown as uPlot.AlignedData;

    const chart = new uPlot(
      {
        width: width(),
        height: HEIGHT,
        padding: [null, null, BAND, null],
        cursor: { drag: { x: false, y: false } },
        scales: { x: { time: true } },
        axes: [axis, { ...axis, size: 60, values: (_u, v) => v.map((n) => `${n} ms`) }],
        series: [
          {},
          { label: "Router", stroke: colours.router, width: 2 },
          { label: "ISP hop", stroke: colours.isp, width: 2 },
          { label: "Internet", stroke: colours.internet, width: 2 },
          { label: "DNS", stroke: colours.dns, width: 2 },
        ],
        hooks: {
          drawClear: [
            (u) => {
              const { ctx, bbox } = u;
              const x0 = Math.max(u.valToPos(start / 1000, "x", true), bbox.left);
              const x1 = Math.min(u.valToPos(end / 1000, "x", true), bbox.left + bbox.width);
              if (x1 <= x0) return;
              ctx.save();
              ctx.globalAlpha = 0.12;
              ctx.fillStyle = bad;
              ctx.fillRect(x0, bbox.top, x1 - x0, bbox.height);
              ctx.restore();
            },
          ],
          draw: [
            (u) => {
              const { ctx, bbox } = u;
              const r = devicePixelRatio;
              const top = u.ctx.canvas.height - BAND * r + 3 * r;
              ctx.save();
              ctx.font = `${10 * r}px sans-serif`;
              ctx.textBaseline = "middle";
              ctx.textAlign = "right";
              ROWS.forEach((layer, i) => {
                const y = top + (i + 0.5) * ROW * r;
                ctx.fillStyle = muted;
                const word = layerWord(layer);
                ctx.fillText(word.charAt(0).toUpperCase() + word.slice(1), bbox.left - 8 * r, y);
                ctx.fillStyle = bad;
                for (const m of s.misses) {
                  if (m.layer !== layer) continue;
                  const x = u.valToPos(m.at, "x", true);
                  if (x < bbox.left || x > bbox.left + bbox.width) continue;
                  ctx.fillRect(x - r, y - 3 * r, 2 * r, 6 * r);
                }
              });
              ctx.restore();
            },
          ],
        },
      },
      data,
      el,
    );
    const observer = new ResizeObserver(() => chart.setSize({ width: width(), height: HEIGHT }));
    observer.observe(el);
    return () => {
      observer.disconnect();
      chart.destroy();
    };
  }, [seconds, start, end]);

  return <div ref={host} className="w-full min-w-0 overflow-hidden" />;
}
