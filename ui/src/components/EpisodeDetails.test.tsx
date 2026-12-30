import { describe, expect, it, vi } from "vitest";
import { screen } from "@testing-library/react";
import { Route, Routes } from "react-router";
import type { EpisodeDetail, RecorderSecond } from "../api/recorder";
import { recEpisode } from "../test/fixtures";
import { mockFetch } from "../test/mockFetch";
import { renderWithProviders } from "../test/render";
import { EpisodeDetails } from "./EpisodeDetails";

vi.mock("uplot", () => ({
  default: class {
    setSize() {}
    destroy() {}
  },
}));
vi.mock("uplot/dist/uPlot.min.css", () => ({}));

const T0 = new Date(2026, 11, 12, 9, 30, 0).getTime();

function second(at: number): RecorderSecond {
  const p = { answered: { rtt_ms: 5 } };
  return {
    at,
    link: { kind: "wifi", connected: true, rssi_dbm: null, bssid: null },
    events: [],
    router: p,
    upstream: [],
    isp: p,
    internet: "no_answer",
    dns: p,
    portal: null,
  };
}

function detail(over: Partial<EpisodeDetail["episode"]> = {}, seconds = [second(T0)]): EpisodeDetail {
  return {
    episode: recEpisode({ id: 7, started_at: T0, ended_at: T0 + 40_000, ...over }),
    seconds,
  };
}

function show(body: EpisodeDetail | 404, id = "7") {
  mockFetch({ "GET /api/recorder/episodes/7": body === 404 ? 404 : [200, body] });
  return renderWithProviders(
    <Routes>
      <Route path="recorder/:episodeId" element={<EpisodeDetails />} />
    </Routes>,
    `/recorder/${id}`,
  );
}

describe("EpisodeDetails", () => {
  it("shows the headline, sub-cause and evidence lines", async () => {
    const d = detail({
      verdict: {
        culprit: "wifi_connection",
        sub_cause: "access_point_went_away",
        confidence: "high",
        missing: [],
        evidence: [{ at: T0 + 5_000, layer: "link", text: "Wi-Fi dropped" }],
      },
    });
    show(d);
    expect(
      await screen.findByRole("heading", {
        name: "Outage, 40 s. Likely cause: Wi-Fi connection, high confidence.",
      }),
    ).toBeInTheDocument();
    expect(screen.getByText("The access point went away.")).toBeInTheDocument();
    expect(screen.getByText("What was seen")).toBeInTheDocument();
    expect(screen.getByText("09:30:05 Wi-Fi dropped")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "← Recorder" })).toHaveAttribute("href", "/recorder");
  });

  it("shows the day on the end time when it differs from the start day", async () => {
    show(
      detail({
        started_at: new Date(2026, 10, 11, 23, 50).getTime(),
        ended_at: new Date(2026, 10, 12, 0, 10).getTime(),
      }),
    );
    expect(await screen.findByText(/From .*23:50 to .*, 00:10/)).toBeInTheDocument();
  });

  it("shows the missing notes", async () => {
    const d = detail({
      verdict: {
        culprit: "router",
        sub_cause: null,
        confidence: "medium",
        missing: ["asleep", { probes_missing: "dns" }],
        evidence: [],
      },
    });
    show(d);
    expect(await screen.findByText("This PC was asleep for part of it.")).toBeInTheDocument();
    expect(screen.getByText("The DNS wasn't checked for part of it.")).toBeInTheDocument();
  });

  it("shows the not-stored message for a missing episode", async () => {
    show(404);
    expect(await screen.findByText("This episode is no longer stored.")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "← Recorder" })).toBeInTheDocument();
  });

  it("shows the not-stored message for an invalid id without fetching", async () => {
    const calls = mockFetch({});
    renderWithProviders(
      <Routes>
        <Route path="recorder/:episodeId" element={<EpisodeDetails />} />
      </Routes>,
      "/recorder/abc",
    );
    expect(await screen.findByText("This episode is no longer stored.")).toBeInTheDocument();
    expect(calls).toHaveLength(0);
  });

  it("shows the no-data message when seconds are empty", async () => {
    show(detail({}, []));
    expect(
      await screen.findByText("No second-by-second data was kept for this episode."),
    ).toBeInTheDocument();
  });
});
