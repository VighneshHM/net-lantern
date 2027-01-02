import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, within } from "@testing-library/react";
import { AppRoutes } from "../App";
import { alert } from "../test/fixtures";
import { mockFetch } from "../test/mockFetch";
import { renderWithProviders, resetLive } from "../test/render";

/** The private build's pages; empty (as in the public build) unless a test fills it. */
const ext = vi.hoisted(() => ({
  pages: [] as {
    path: string;
    label: string;
    navOrder: number;
    element: ReactNode;
  }[],
}));
vi.mock("@netlantern/extensions", () => ({
  extensionPages: ext.pages,
  recorderRanges: [{ id: "24h", label: "Last 24 hours", ms: 86_400_000 }],
  recorderActions: [],
  // Not the public name, so the brand test shows the seam is used.
  productName: "Net Lantern Pro",
}));

function renderAt(path: string) {
  return renderWithProviders(<AppRoutes />, path);
}

beforeEach(() => {
  ext.pages.length = 0;
  resetLive();
  mockFetch({ "GET /api/network": 200, "GET /api/devices": [200, []] });
});

describe("Shell", () => {
  it("no_extension_pages_by_default", () => {
    renderAt("/");
    expect(
      within(screen.getByRole("navigation", { name: "App" }))
        .getAllByRole("link")
        .map((l) => l.textContent),
    ).toEqual(["Dashboard", "Recorder", "Devices", "Map", "Diagnose", "Alerts", "Settings"]);
  });

  it("extension_pages_get_a_route_and_a_nav_link", () => {
    ext.pages.push(
      {
        path: "office",
        label: "Office",
        navOrder: 20,
        element: <h1>Office page</h1>,
      },
      { path: "pro", label: "Pro", navOrder: 10, element: <h1>Pro page</h1> },
    );
    renderAt("/office");
    // After the built-in links, in navOrder.
    expect(
      within(screen.getByRole("navigation", { name: "App" }))
        .getAllByRole("link")
        .map((l) => l.textContent),
    ).toEqual(["Dashboard", "Recorder", "Devices", "Map", "Diagnose", "Alerts", "Settings", "Pro", "Office"]);
    expect(screen.getByRole("heading", { level: 1, name: "Office page" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Office" })).toHaveAttribute("aria-current", "page");
    expect(screen.getByRole("link", { name: "Pro" })).not.toHaveAttribute("aria-current");
  });

  it("the nav has a Recorder link after Dashboard", () => {
    renderAt("/");
    const links = within(screen.getByRole("navigation", { name: "App" })).getAllByRole("link");
    const labels = links.map((l) => l.textContent);
    expect(labels.indexOf("Recorder")).toBe(labels.indexOf("Dashboard") + 1);
    expect(screen.getByRole("link", { name: "Recorder" })).toHaveAttribute("href", "/recorder");
  });

  it("shows seven nav links and marks the active one", () => {
    renderAt("/devices");
    expect(
      within(screen.getByRole("navigation", { name: "App" })).getAllByRole("link"),
    ).toHaveLength(7);
    expect(screen.getByRole("link", { name: "Devices" })).toHaveAttribute("aria-current", "page");
    expect(screen.getByRole("link", { name: "Dashboard" })).not.toHaveAttribute("aria-current");
  });

  it("renders the page for the current route", () => {
    renderAt("/devices");
    expect(screen.getByRole("heading", { level: 1, name: "Devices" })).toBeInTheDocument();
  });

  it("renders the Settings page for the settings route", async () => {
    renderAt("/settings");
    expect(await screen.findByRole("heading", { level: 1, name: "Settings" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Settings" })).toHaveAttribute("aria-current", "page");
  });

  it("does not make the brand a link, and names the edition", () => {
    renderAt("/");
    expect(screen.getByText("Net Lantern Pro")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Dashboard" })).toHaveAttribute("aria-current", "page");
  });

  it("shows the active alert count in the nav", async () => {
    mockFetch({
      "GET /api/network": 200,
      "GET /api/devices": [200, []],
      "GET /api/alerts": [200, [alert({ id: 1 }), alert({ id: 2 })]],
    });
    renderAt("/devices");
    const link = await screen.findByRole("link", { name: "Alerts, 2 active" });
    expect(link).toHaveTextContent("Alerts (2)");
  });

  it("hides the count when there are no active alerts", async () => {
    mockFetch({
      "GET /api/network": 200,
      "GET /api/devices": [200, []],
      "GET /api/alerts": [200, []],
    });
    renderAt("/devices");
    expect(await screen.findByRole("link", { name: "Alerts" })).toHaveTextContent(/^Alerts$/);
  });
});
