import { describe, expect, it } from "vitest";
import { screen } from "@testing-library/react";
import { recEpisode } from "../test/fixtures";
import { renderWithProviders } from "../test/render";
import { RecorderStrip } from "./RecorderStrip";

const at = (h: number, m = 0, s = 0) => new Date(2026, 11, 12, h, m, s).getTime();
const window = { start: at(0), end: at(18) };
const now = at(18);

describe("RecorderStrip", () => {
  it("renders one labelled link per finished episode", () => {
    renderWithProviders(
      <RecorderStrip
        episodes={[
          recEpisode({ id: 7, started_at: at(14, 2), ended_at: at(14, 4, 40), culprit: "router" }),
          recEpisode({
            id: 8,
            started_at: at(9),
            ended_at: at(9, 10),
            kind: "degradation",
            culprit: "isp",
          }),
        ]}
        open={null}
        coverage={[window]}
        window={window}
        now={now}
      />,
    );
    const outage = screen.getByRole("link", { name: "Router outage, 14:02, 2 min 40 s" });
    expect(outage).toHaveAttribute("href", "/recorder/7");
    expect(
      screen.getByRole("link", { name: /Internet provider \(ISP\) slow or lossy, 09:00, 10 min/ }),
    ).toHaveAttribute("href", "/recorder/8");
    expect(screen.getAllByRole("link")).toHaveLength(2);
  });

  it("says medium confidence in the segment label and gives it hover text", () => {
    const { container } = renderWithProviders(
      <RecorderStrip
        episodes={[
          recEpisode({
            id: 7,
            started_at: at(14, 2),
            ended_at: at(14, 4, 40),
            verdict: {
              culprit: "router",
              sub_cause: null,
              confidence: "medium",
              missing: [],
              evidence: [],
            },
          }),
        ]}
        open={null}
        coverage={[window]}
        window={window}
        now={now}
      />,
    );
    const label = "Router outage, 14:02, 2 min 40 s, medium confidence";
    expect(screen.getByRole("link", { name: label })).toBeInTheDocument();
    expect(container.querySelector("a title")?.textContent).toBe(label);
  });

  it("names the wider internet in the provider legend entry", () => {
    renderWithProviders(
      <RecorderStrip episodes={[]} open={null} coverage={[window]} window={window} now={now} />,
    );
    expect(screen.getByText("ISP or wider internet")).toBeInTheDocument();
    expect(screen.queryByText("Internet provider")).toBeNull();
  });

  it("renders the ongoing episode without a link", () => {
    renderWithProviders(
      <RecorderStrip
        episodes={[]}
        open={at(17, 30)}
        coverage={[window]}
        window={window}
        now={now}
      />,
    );
    expect(screen.queryAllByRole("link")).toHaveLength(0);
    expect(screen.getByLabelText("Problem now, started 17:30")).toBeInTheDocument();
  });

  it("marks unrecorded time", () => {
    renderWithProviders(
      <RecorderStrip
        episodes={[]}
        open={null}
        coverage={[
          { start: at(0), end: at(6) },
          { start: at(8), end: at(12) },
        ]}
        window={window}
        now={now}
      />,
    );
    // The gaps are 06:00-08:00 and 12:00-18:00.
    expect(screen.getAllByTestId("unrecorded")).toHaveLength(2);
  });

  it("has hour ticks every six hours and a legend of the groups", () => {
    renderWithProviders(
      <RecorderStrip episodes={[]} open={null} coverage={[window]} window={window} now={now} />,
    );
    expect(screen.getByText("06:00")).toBeInTheDocument();
    expect(screen.getByText("12:00")).toBeInTheDocument();
    expect(screen.getByText("Router or modem")).toBeInTheDocument();
    expect(screen.getByText("Not recorded")).toBeInTheDocument();
  });

  it("draws an episode that started 10 s ago inside the strip", () => {
    const { container } = renderWithProviders(
      <RecorderStrip
        episodes={[]}
        open={now - 10_000}
        coverage={[window]}
        window={window}
        now={now}
      />,
    );
    const rect = screen.getByLabelText(/^Problem now, started 17:59/).querySelector("rect")!;
    const x = Number(rect.getAttribute("x"));
    const width = Number(rect.getAttribute("width"));
    expect(width).toBeGreaterThanOrEqual(3);
    expect(x + width).toBeLessThanOrEqual(1000);
    expect(container.querySelector("svg")).toBeTruthy();
  });
});
