import { describe, expect, it } from "vitest";
import type { Probe, RecorderSecond } from "../api/recorder";
import { secondsSeries } from "./secondsSeries";

function sec(at: number, over: Partial<RecorderSecond> = {}): RecorderSecond {
  const p: Probe = { answered: { rtt_ms: 5 } };
  return {
    at,
    link: { kind: "wifi", connected: true, rssi_dbm: null, bssid: null },
    events: [],
    router: p,
    upstream: [],
    isp: p,
    internet: p,
    dns: p,
    portal: null,
    ...over,
  };
}

describe("secondsSeries", () => {
  it("maps answered probes to their rtt", () => {
    const s = secondsSeries([
      sec(1_000, { router: { answered: { rtt_ms: 3 } }, dns: { answered: { rtt_ms: 40 } } }),
      sec(2_000),
    ]);
    expect(s.ts).toEqual([1, 2]);
    expect(s.router).toEqual([3, 5]);
    expect(s.dns).toEqual([40, 5]);
    expect(s.isp).toEqual([5, 5]);
    expect(s.internet).toEqual([5, 5]);
    expect(s.misses).toEqual([]);
  });

  it("no_answer becomes null and a miss", () => {
    const s = secondsSeries([sec(1_000), sec(2_000, { internet: "no_answer" })]);
    expect(s.internet).toEqual([5, null]);
    expect(s.misses).toEqual([{ layer: "internet", at: 2 }]);
  });

  it("not_probed becomes null without a miss", () => {
    const s = secondsSeries([sec(1_000, { isp: "not_probed" })]);
    expect(s.isp).toEqual([null]);
    expect(s.misses).toEqual([]);
  });
});
