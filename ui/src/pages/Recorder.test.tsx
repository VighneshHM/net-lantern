import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, screen } from "@testing-library/react";
import { useLiveEvents } from "../api/events";
import { recEpisode, recStatus } from "../test/fixtures";
import { mockFetch, type MockRoutes } from "../test/mockFetch";
import { renderWithProviders, resetLive } from "../test/render";
import { Recorder } from "./Recorder";

const ext = vi.hoisted(() => ({
  ranges: [] as { id: string; label: string; ms: number }[],
  actions: [] as unknown[],
}));
vi.mock("@netlantern/extensions", () => ({
  extensionPages: [],
  recorderRanges: ext.ranges,
  recorderActions: ext.actions,
}));

const PUBLIC_RANGES = [{ id: "24h", label: "Last 24 hours", ms: 86_400_000 }];

function routes(over: MockRoutes = {}): MockRoutes {
  return {
    "GET /api/recorder": [200, recStatus()],
    "GET /api/recorder/episodes": [200, []],
    "GET /api/recorder/coverage": [200, []],
    ...over,
  };
}

beforeEach(() => {
  resetLive();
  ext.ranges.length = 0;
  ext.ranges.push(...PUBLIC_RANGES);
  ext.actions.length = 0;
});

describe("Recorder", () => {
  it("shows the status line for each recorder state", async () => {
    mockFetch(routes({ "GET /api/recorder": [200, recStatus({ state: "not_connected" })] }));
    const first = renderWithProviders(<Recorder />);
    expect(await screen.findByText("Not connected to a network")).toBeInTheDocument();
    first.unmount();

    mockFetch(routes({ "GET /api/recorder": [200, recStatus({ state: "stopped" })] }));
    const second = renderWithProviders(<Recorder />);
    expect(await screen.findByText("Not recording")).toBeInTheDocument();
    second.unmount();

    mockFetch(
      routes({
        "GET /api/recorder": [
          200,
          recStatus({
            state: "recording",
            since: new Date(2026, 11, 12, 8, 5).getTime(),
            open_episode_started_at: new Date(2026, 11, 12, 9, 30).getTime(),
          }),
        ],
      }),
    );
    renderWithProviders(<Recorder />);
    expect(await screen.findByText(/Recording since 08:05/)).toBeInTheDocument();
    expect(screen.getByText(/Problem now, started 09:30/)).toBeInTheDocument();
  });

  it("hides the range picker in the public build", async () => {
    mockFetch(routes());
    renderWithProviders(<Recorder />);
    expect(await screen.findByRole("heading", { level: 1, name: "Recorder" })).toBeInTheDocument();
    expect(screen.queryByRole("combobox")).toBeNull();
  });

  it("shows the range picker and the actions when the private build adds ranges", async () => {
    ext.ranges.push({ id: "7d", label: "Last 7 days", ms: 7 * 86_400_000 });
    ext.actions.push(<button key="x">Export report</button>);
    const calls = mockFetch(routes());
    renderWithProviders(<Recorder />);
    expect(await screen.findByRole("combobox", { name: "Range" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Export report" })).toBeInTheDocument();
    expect(calls.some((c) => c.path === "/api/recorder/episodes")).toBe(true);
  });

  it("lists episodes and totals from the server", async () => {
    const now = Date.now();
    mockFetch(
      routes({
        "GET /api/recorder/episodes": [
          200,
          [recEpisode({ id: 3, started_at: now - 3_600_000, ended_at: now - 3_500_000 })],
        ],
        "GET /api/recorder/coverage": [200, [{ start: now - 86_400_000, end: now }]],
      }),
    );
    renderWithProviders(<Recorder />);
    expect(await screen.findByText(/Outages: 1, /)).toBeInTheDocument();
    expect(screen.getAllByRole("link", { name: /Router outage/ })).toHaveLength(1);
  });

  it("a new episode appears after recorder.episode_started without a reload", async () => {
    class FakeSocket {
      static instances: FakeSocket[] = [];
      onmessage: ((e: { data: unknown }) => void) | null = null;
      onclose: (() => void) | null = null;
      constructor(public url: string) {
        FakeSocket.instances.push(this);
      }
      close() {}
      receive(seq: number, type: string, data?: unknown) {
        this.onmessage?.({ data: JSON.stringify({ seq, api_version: 1, type, data }) });
      }
    }
    function Live({ children }: { children: ReactNode }) {
      useLiveEvents(FakeSocket as unknown as typeof WebSocket);
      return children;
    }

    const r = routes();
    mockFetch(r);
    renderWithProviders(
      <Live>
        <Recorder />
      </Live>,
    );
    expect(await screen.findByText(/Recording since/)).toBeInTheDocument();
    expect(screen.queryByText(/Problem now/)).toBeNull();

    r["GET /api/recorder"] = [
      200,
      recStatus({ open_episode_started_at: Date.now() - 5_000 }),
    ];
    const ws = FakeSocket.instances[0];
    act(() => {
      ws.receive(1, "hello");
      ws.receive(2, "recorder.episode_started", { at: 1 });
    });
    expect(await screen.findByText(/Problem now, started/)).toBeInTheDocument();
    // The strip shows it too, inside the bar, though it began within the last minute.
    const rect = screen.getByLabelText(/^Problem now, started/).querySelector("rect")!;
    expect(Number(rect.getAttribute("x")) + Number(rect.getAttribute("width"))).toBeLessThanOrEqual(
      1000,
    );
    expect(Number(rect.getAttribute("width"))).toBeGreaterThanOrEqual(3);
  });
});
