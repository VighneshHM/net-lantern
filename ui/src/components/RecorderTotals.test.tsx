import { describe, expect, it } from "vitest";
import { screen } from "@testing-library/react";
import type { Totals } from "../lib/recorder";
import { renderWithProviders } from "../test/render";
import { RecorderTotals } from "./RecorderTotals";

function make(over: Partial<Totals> = {}): Totals {
  return {
    observedMs: 86_400_000,
    uptime: 0.998,
    outages: { count: 2, ms: 160_000 },
    degradations: { count: 1, ms: 600_000 },
    byCulprit: [
      { culprit: "router", outages: 2, degradations: 0, ms: 160_000 },
      { culprit: "isp", outages: 0, degradations: 1, ms: 600_000 },
    ],
    worstHours: [
      { hour: 18, ms: 500_000 },
      { hour: 9, ms: 100_000 },
    ],
    ...over,
  };
}

describe("RecorderTotals", () => {
  it("shows uptime with one decimal", () => {
    renderWithProviders(<RecorderTotals totals={make()} />);
    expect(screen.getByText("99.8%")).toBeInTheDocument();
  });

  it("shows a dash when nothing was observed", () => {
    renderWithProviders(
      <RecorderTotals
        totals={make({
          uptime: null,
          observedMs: 0,
          outages: { count: 0, ms: 0 },
          degradations: { count: 0, ms: 0 },
          byCulprit: [],
          worstHours: [],
        })}
      />,
    );
    expect(screen.getByText("—")).toBeInTheDocument();
    expect(screen.queryByText(/Worst hours/)).toBeNull();
  });

  it("lists outages and slow or lossy apart", () => {
    renderWithProviders(<RecorderTotals totals={make()} />);
    expect(screen.getByText("Outages: 2, 2 min 40 s")).toBeInTheDocument();
    expect(screen.getByText("Slow or lossy: 1, 10 min")).toBeInTheDocument();
    expect(screen.getByText("Worst hours: 18:00–19:00, 09:00–10:00")).toBeInTheDocument();
    expect(screen.getByRole("row", { name: /Router/ })).toBeInTheDocument();
    expect(screen.getByRole("row", { name: /Internet provider \(ISP\)/ })).toBeInTheDocument();
  });
});
