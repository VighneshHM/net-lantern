import { expect, test } from "@playwright/test";
import { collectRequests, noHorizontalScroll } from "./helpers";

const ORIGIN = "http://127.0.0.1:47860/";

test("every_asset_loads_from_a_sub_path", async ({ page }) => {
  const { responses } = collectRequests(page);
  await page.goto("./");
  await page.evaluate(() => document.fonts.ready);
  await page.waitForLoadState("networkidle");
  expect(responses.filter((r) => r.status >= 400)).toEqual([]);
  expect(responses.filter((r) => r.type === "stylesheet").length).toBeGreaterThanOrEqual(2);
  expect(responses.filter((r) => r.type === "font" && r.status === 200).length).toBeGreaterThanOrEqual(1);
  const loaded = await page.evaluate(
    () => [...document.fonts].filter((f) => f.status === "loaded").length,
  );
  expect(loaded).toBeGreaterThanOrEqual(1);
});

test("no_third_party_requests", async ({ page }) => {
  const { requests } = collectRequests(page);
  await page.goto("./");
  await page.waitForLoadState("networkidle");
  expect(requests.length).toBeGreaterThan(0);
  const outside = requests.filter((r) => !r.url.startsWith(ORIGIN));
  expect(outside).toEqual([]);
});

test("no_horizontal_scroll_on_a_phone", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("./");
  expect(await noHorizontalScroll(page)).toBe(true);
});

test("has_one_h1_and_landmarks", async ({ page }) => {
  await page.goto("./");
  await expect(page.locator("h1")).toHaveCount(1);
  await expect(page.locator("header")).toHaveCount(1);
  await expect(page.locator("nav")).toHaveCount(1);
  await expect(page.locator("main")).toHaveCount(1);
  await expect(page.locator("footer")).toHaveCount(1);
});

test("skip_link_moves_focus_to_main", async ({ page }) => {
  await page.goto("./");
  await page.keyboard.press("Tab");
  const skip = page.getByRole("link", { name: "Skip to content" });
  await expect(skip).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.locator("main#content")).toBeFocused();
});

test("no_console_errors", async ({ page }) => {
  const errors: string[] = [];
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  page.on("pageerror", (e) => errors.push(String(e)));
  await page.goto("./");
  await page.waitForLoadState("networkidle");
  expect(errors).toEqual([]);
});

test("nav_underline_slides_to_the_hovered_link", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("./");
  await page.evaluate(() => document.fonts.ready);
  const ind = page.locator(".nav-ind");
  await expect(ind).toHaveCSS("opacity", "0");
  await page.getByRole("link", { name: "Features", exact: true }).hover();
  await expect(ind).toHaveCSS("opacity", "1");
  await page.waitForTimeout(450);
  const first = await ind.evaluate((e) => (e as HTMLElement).style.transform);
  await page.getByRole("link", { name: "Diagnosis", exact: true }).hover();
  await page.waitForTimeout(450);
  const second = await ind.evaluate((e) => (e as HTMLElement).style.transform);
  expect(second).not.toBe(first);
  await expect(ind).toHaveCSS("opacity", "1");
  expect(await ind.evaluate((e) => getComputedStyle(e).transitionDuration)).toContain("0.32s");
});

test("nav_underline_has_no_transition_under_reduced_motion", async ({ browser }) => {
  const ctx = await browser.newContext({
    reducedMotion: "reduce",
    viewport: { width: 1280, height: 800 },
    baseURL: "http://127.0.0.1:47860/net-lantern/",
  });
  const page = await ctx.newPage();
  await page.goto("./");
  const ind = page.locator(".nav-ind");
  expect(await ind.evaluate((e) => getComputedStyle(e).transitionDuration)).toMatch(/^0s(, 0s)*$/);
  await page.getByRole("link", { name: "Features", exact: true }).hover();
  await expect(ind).toHaveCSS("opacity", "1");
  await ctx.close();
});
