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

test("nav_underline_follows_the_link_onto_a_wrapped_row", async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 800 });
  await page.goto("./");
  await page.evaluate(() => document.fonts.ready);
  // The row fits on one line at 800 px; narrow it so it wraps for sure, then let nav.js re-measure.
  await page.addStyleTag({ content: ".navrow { flex: 0 1 220px !important; max-width: 220px; }" });
  await page.evaluate(() => window.dispatchEvent(new Event("resize")));
  const links = page.locator(".navrow a.toplink");
  const boxes = await links.evaluateAll((els) => els.map((e) => e.getBoundingClientRect().top));
  // Hover a link on the first line and one on the last line; the bar sits at each one's bottom edge.
  const ind = page.locator(".nav-ind");
  for (const n of [0, boxes.indexOf(Math.max(...boxes))]) {
    const link = links.nth(n);
    await link.hover();
    await expect(ind).toHaveCSS("opacity", "1");
    await page.waitForTimeout(450);
    const l = (await link.boundingBox())!;
    const i = (await ind.boundingBox())!;
    const bottom = i.y + i.height;
    expect(bottom).toBeGreaterThan(l.y + l.height - 12);
    expect(bottom).toBeLessThanOrEqual(l.y + l.height + 0.5);
    expect(i.x).toBeGreaterThanOrEqual(l.x - 0.5);
    expect(i.x + i.width).toBeLessThanOrEqual(l.x + l.width + 0.5);
  }
});

test("header_and_footer_targets_are_at_least_44px", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("./");
  await page.evaluate(() => document.fonts.ready);
  const small = await page.evaluate(() =>
    [...document.querySelectorAll("header a, header button, footer a, footer button")]
      .map((e) => ({ text: (e.textContent || "").trim(), r: e.getBoundingClientRect(), nav: e.classList.contains("toplink") }))
      .filter((x) => x.r.width > 0 && x.r.height > 0)
      .filter((x) => x.r.height < 44 || (x.nav && x.r.width < 44))
      .map((x) => `${x.text} ${x.r.width}x${x.r.height}`),
  );
  expect(small).toEqual([]);
});

test("keyboard_focus_keeps_the_underline_after_the_mouse_leaves", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("./");
  await page.evaluate(() => document.fonts.ready);
  const faq = page.getByRole("link", { name: "FAQ", exact: true });
  await faq.focus();
  await faq.hover();
  await page.mouse.move(5, 600);
  await page.waitForTimeout(300);
  await expect(page.locator(".nav-ind")).toHaveCSS("opacity", "1");
});
