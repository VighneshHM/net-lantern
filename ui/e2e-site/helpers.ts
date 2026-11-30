import type { Page } from "@playwright/test";

/** Records every request the page makes (URL and resource type) and every response status. */
export function collectRequests(page: Page) {
  const requests: { url: string; type: string }[] = [];
  const responses: { url: string; status: number; type: string }[] = [];
  page.on("request", (r) => requests.push({ url: r.url(), type: r.resourceType() }));
  page.on("response", (r) =>
    responses.push({ url: r.url(), status: r.status(), type: r.request().resourceType() }),
  );
  return { requests, responses };
}

/** True when the page does not scroll sideways. */
export async function noHorizontalScroll(page: Page): Promise<boolean> {
  return page.evaluate(
    () => document.documentElement.scrollWidth <= document.documentElement.clientWidth,
  );
}

/** Waits until the hero canvas has measured its layout (fonts loaded, lamp placed) and settles. */
export async function heroReady(page: Page) {
  await page.evaluate(() => document.fonts.ready);
  await page.locator("canvas[data-hero][data-lamp]").waitFor({ state: "attached" });
  await page.waitForTimeout(150);
}

/** Scrolls from the top to the bottom in steps (instant jumps), so every scroll-driven section runs. */
export async function scrollThrough(page: Page, step = 500) {
  const h = await page.evaluate(() => document.documentElement.scrollHeight);
  for (let y = 0; y <= h; y += step) {
    await page.evaluate((top) => window.scrollTo({ top, behavior: "instant" }), y);
    await page.waitForTimeout(30);
  }
}

/** Clicks the demo button and the three diagnosis chips. */
export async function pokeDemoAndChips(page: Page) {
  const demo = page.locator("[data-demo] button");
  if (await demo.isVisible()) await demo.click(); // hidden under reduced motion
  for (const name of ["It's slow", "Sites won't load", "Nothing works"]) {
    await page.getByRole("button", { name, exact: true }).click();
  }
}
