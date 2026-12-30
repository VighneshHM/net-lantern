import { describe, expect, it } from "vitest";
import type { Culprit, Episode, EpisodeKind } from "../api/recorder";
import {
  culpritGroup,
  culpritLabel,
  formatDuration,
  headline,
  missingText,
  segments,
  subCauseText,
  totals,
} from "./recorder";

const at = (h: number, m = 0, s = 0) => new Date(2026, 11, 12, h, m, s).getTime();

function ep(
  start: number,
  end: number,
  over: Partial<{
    kind: EpisodeKind;
    culprit: Culprit;
    confidence: "high" | "medium";
    id: number | null;
  }> = {},
): Episode {
  return {
    id: over.id === undefined ? 1 : over.id,
    network_id: 1,
    started_at: start,
    ended_at: end,
    kind: over.kind ?? "outage",
    verdict: {
      culprit: over.culprit ?? "router",
      sub_cause: null,
      confidence: over.confidence ?? "high",
      missing: [],
      evidence: [],
    },
  };
}

describe("formatDuration", () => {
  it("formats seconds, minutes and hours", () => {
    expect(formatDuration(3_000)).toBe("3 s");
    expect(formatDuration(160_000)).toBe("2 min 40 s");
    expect(formatDuration(120_000)).toBe("2 min");
    expect(formatDuration(3_900_000)).toBe("1 h 5 min");
    expect(formatDuration(7_200_000)).toBe("2 h");
  });
});

describe("wording", () => {
  it("labels and groups culprits", () => {
    expect(culpritLabel("modem_or_upstream")).toBe("Modem or upstream router");
    expect(culpritGroup("modem_or_upstream")).toBe("home");
    expect(culpritGroup("dns")).toBe("service");
    expect(culpritGroup("not_sure")).toBe("unknown");
  });

  it("words sub-causes and missing notes", () => {
    expect(subCauseText("access_point_went_away")).toBe("The access point went away.");
    expect(missingText("asleep")).toBe("This PC was asleep for part of it.");
    expect(missingText({ probes_missing: "upstream" })).toBe(
      "The modem or upstream router wasn't checked for part of it.",
    );
    expect(missingText("mixed_evidence")).toBe(
      "A lower layer also failed later, so this is medium confidence.",
    );
    expect(missingText("lower_layer_missed")).toBe(
      "A lower layer also missed some pings at the same time, so this is medium confidence.",
    );
  });

  it("writes the headline", () => {
    expect(headline(ep(0, 160_000))).toBe(
      "Outage, 2 min 40 s. Likely cause: Router, high confidence.",
    );
    expect(headline(ep(0, 3_000, { kind: "degradation", culprit: "not_sure" }))).toBe(
      "Slow or lossy connection, 3 s. Likely cause: not sure.",
    );
  });
});

describe("segments", () => {
  const window = { start: at(0), end: at(24) };

  it("clips an episode that started before the window", () => {
    const e = ep(window.start - 60_000, window.start + 60_000);
    const s = segments([e], null, window, at(12));
    expect(s).toHaveLength(1);
    expect(s[0].start).toBe(window.start);
    expect(s[0].end).toBe(window.start + 60_000);
  });

  it("adds the open episode as ongoing up to now", () => {
    const s = segments([], at(10), window, at(10, 5));
    expect(s).toEqual([
      { start: at(10), end: at(10, 5), group: "unknown", kind: "ongoing", episodeId: null },
    ]);
  });
});

describe("totals", () => {
  const window = { start: at(0), end: at(24) };

  it("counts outages and degradations apart", () => {
    const t = totals(
      [
        ep(at(10), at(10, 1)),
        ep(at(10, 30), at(10, 30, 30), { kind: "degradation", id: 2 }),
      ],
      [{ start: at(10), end: at(11) }],
      window,
    );
    expect(t.outages).toEqual({ count: 1, ms: 60_000 });
    expect(t.degradations).toEqual({ count: 1, ms: 30_000 });
    expect(t.observedMs).toBe(3_600_000);
    expect(t.uptime).toBe(1 - 60_000 / 3_600_000);
  });

  it("with no coverage and no episodes has null uptime", () => {
    const t = totals([], [], window);
    expect(t.observedMs).toBe(0);
    expect(t.uptime).toBeNull();
  });

  it("counts an episode outside coverage as observed", () => {
    const t = totals([ep(at(10), at(10, 1))], [], window);
    expect(t.observedMs).toBe(60_000);
    expect(t.uptime).toBe(0);
  });

  it("splits an episode across two hours in worstHours", () => {
    const t = totals([ep(at(18, 59, 30), at(19, 0, 30))], [], window);
    expect(t.worstHours).toHaveLength(2);
    expect(t.worstHours).toEqual(
      expect.arrayContaining([
        { hour: 18, ms: 30_000 },
        { hour: 19, ms: 30_000 },
      ]),
    );
  });

  it("sorts byCulprit by time, largest first", () => {
    const t = totals(
      [
        ep(at(1), at(1, 0, 10), { culprit: "dns", kind: "degradation", id: 1 }),
        ep(at(2), at(2, 1), { culprit: "isp", id: 2 }),
        ep(at(3), at(3, 0, 20), { culprit: "isp", kind: "degradation", id: 3 }),
      ],
      [],
      window,
    );
    expect(t.byCulprit).toEqual([
      { culprit: "isp", outages: 1, degradations: 1, ms: 80_000, mediumOutages: 0, mediumDegradations: 0 },
      { culprit: "dns", outages: 0, degradations: 1, ms: 10_000, mediumOutages: 0, mediumDegradations: 0 },
    ]);
  });

  it("counts the medium-confidence episodes per culprit", () => {
    const t = totals(
      [
        ep(at(1), at(1, 1), { id: 1, confidence: "medium" }),
        ep(at(2), at(2, 1), { id: 2 }),
        ep(at(3), at(3, 0, 20), { id: 3, kind: "degradation", confidence: "medium" }),
      ],
      [],
      window,
    );
    expect(t.byCulprit[0]).toMatchObject({
      culprit: "router",
      outages: 2,
      degradations: 1,
      mediumOutages: 1,
      mediumDegradations: 1,
    });
  });
});
