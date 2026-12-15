import { describe, expect, it } from "vitest";
import { screen, within } from "@testing-library/react";
import { recEpisode } from "../test/fixtures";
import { renderWithProviders } from "../test/render";
import { EpisodeList } from "./EpisodeList";

const at = (h: number, m = 0, s = 0) => new Date(2026, 11, 12, h, m, s).getTime();

describe("EpisodeList", () => {
  it("lists newest first with the culprit label", () => {
    renderWithProviders(
      <EpisodeList
        now={at(18)}
        episodes={[
          recEpisode({ id: 1, started_at: at(9), ended_at: at(9, 5), culprit: "dns" }),
          recEpisode({
            id: 2,
            started_at: at(14, 2),
            ended_at: at(14, 4, 40),
            culprit: "router",
          }),
        ]}
      />,
    );
    const rows = screen.getAllByRole("row").slice(1);
    expect(rows).toHaveLength(2);
    expect(within(rows[0]).getByText("Router")).toBeInTheDocument();
    expect(within(rows[0]).getByText("2 min 40 s")).toBeInTheDocument();
    expect(within(rows[0]).getByText("Outage")).toBeInTheDocument();
    expect(within(rows[0]).getByText("High")).toBeInTheDocument();
    expect(within(rows[0]).getByRole("link", { name: "14:02" })).toHaveAttribute(
      "href",
      "/recorder/2",
    );
    expect(within(rows[1]).getByText("DNS (name lookups)")).toBeInTheDocument();
    for (const h of ["When", "How long", "Kind", "Likely cause", "Confidence"]) {
      expect(screen.getByRole("columnheader", { name: h })).toBeInTheDocument();
    }
  });

  it("shows the empty state", () => {
    renderWithProviders(<EpisodeList now={at(18)} episodes={[]} />);
    expect(screen.getByText("No problems recorded in the last 24 hours.")).toBeInTheDocument();
    expect(screen.queryByRole("table")).toBeNull();
  });
});
