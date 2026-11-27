import { expect, test } from "@playwright/test";
import { collectRequests, heroReady, noHorizontalScroll } from "./helpers";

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
  await heroReady(page);
  expect(await noHorizontalScroll(page)).toBe(true);
  // Stacked: text first, then the 300 px canvas, then the hint line.
  const text = (await page.locator(".hero-text").boundingBox())!;
  const cv = (await page.locator("canvas[data-hero]").boundingBox())!;
  expect(cv.height).toBe(300);
  expect(cv.y).toBeGreaterThanOrEqual(text.y + text.height);
  const hint = (await page.locator(".hero-hint").boundingBox())!;
  expect(hint.y).toBeGreaterThanOrEqual(cv.y + cv.height - 0.5);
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

test("a_clicked_link_does_not_keep_the_underline", async ({ page }) => {
  // Covers the hover state after a click: once the pointer leaves a clicked (mouse-focused) link,
  // the underline goes back to the scroll-spy target. At the top of the page that target is none.
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("./");
  await page.evaluate(() => document.fonts.ready);
  const faq = page.getByRole("link", { name: "FAQ", exact: true });
  await faq.click();
  await expect(faq).toBeFocused();
  await page.mouse.move(5, 600);
  // Past the 80 ms leave delay and the 0.2 s fade, so a mid-fade value cannot pass.
  await page.waitForTimeout(400);
  expect(await page.locator(".nav-ind").evaluate((e) => getComputedStyle(e).opacity)).toBe("0");
});

// ---- The lantern beam hero ----

const HERO = "canvas[data-hero]";

test("hero_sweeps_by_default", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("./");
  await heroReady(page);
  const cv = page.locator(HERO);
  await expect(cv).toHaveAttribute("data-mode", "sweep");
  await expect(cv).toHaveAttribute("aria-hidden", "true");
  await expect(page.locator(".hero-hint")).toContainText(
    "Move your cursor over the network to aim the lantern",
  );
  await expect(page.locator(".hero-hint")).toContainText(/Problems found \d of 6/);
  // The beam moves on its own: the canvas changes between two frames.
  const a = await cv.evaluate((c) => (c as HTMLCanvasElement).toDataURL());
  await page.waitForTimeout(400);
  const b = await cv.evaluate((c) => (c as HTMLCanvasElement).toDataURL());
  expect(a).not.toBe(b);
  // The sweep finds problems on its own.
  await expect(cv).not.toHaveAttribute("data-found", "0", { timeout: 9000 });
  await expect(page.locator("h1")).toContainText("Find what's broken.");
});

test("cursor_in_the_graph_aims_the_beam", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("./");
  await heroReady(page);
  const cv = page.locator(HERO);
  const box = (await cv.boundingBox())!;
  await page.mouse.move(box.x + box.width * 0.8, box.y + box.height * 0.3);
  await page.mouse.move(box.x + box.width * 0.82, box.y + box.height * 0.32);
  await expect(cv).toHaveAttribute("data-mode", "follow");
  await expect(page.locator(".hero-hint")).toContainText("The lantern follows your cursor");
  await expect(cv).toHaveCSS("cursor", "crosshair");
  await page.mouse.move(box.x + box.width * 0.5, box.y + box.height + 200);
  await expect(cv).toHaveAttribute("data-mode", "sweep");
});

test("cursor_over_the_text_does_not", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("./");
  await heroReady(page);
  const box = (await page.locator(HERO).boundingBox())!;
  await page.locator("h1").hover();
  await page.mouse.move(box.x + 30, box.y + box.height * 0.95);
  // Inside the canvas but left of the zone, at (0.15W, 0.5H). The text column covers that point,
  // so the real mouse lands on the text; a pointer event sent to the canvas itself checks the zone.
  await page.mouse.move(box.x + box.width * 0.15, box.y + box.height * 0.5);
  await page.locator(HERO).evaluate((c) => {
    const r = c.getBoundingClientRect();
    c.dispatchEvent(
      new PointerEvent("pointermove", {
        pointerType: "mouse",
        clientX: r.left + r.width * 0.15,
        clientY: r.top + r.height * 0.5,
        bubbles: true,
      }),
    );
  });
  await page.waitForTimeout(400);
  await expect(page.locator(HERO)).toHaveAttribute("data-mode", "sweep");
  // Below the graph, over the hint line.
  await page.mouse.move(box.x + box.width * 0.6, box.y + box.height * 0.95);
  await page.waitForTimeout(500);
  await expect(page.locator(HERO)).toHaveAttribute("data-mode", "sweep");
  await expect(page.locator(".hero-hint")).toContainText(
    "Move your cursor over the network to aim the lantern",
  );
});

test("touch_does_not_block_scrolling", async ({ browser }) => {
  const ctx = await browser.newContext({
    viewport: { width: 390, height: 844 },
    hasTouch: true,
    isMobile: true,
    baseURL: "http://127.0.0.1:47860/net-lantern/",
  });
  const page = await ctx.newPage();
  await page.goto("./");
  await heroReady(page);
  const cv = page.locator(HERO);
  await expect(cv).toHaveCSS("touch-action", "pan-y");
  await expect(page.locator(".hero-hint")).toContainText("Touch the network to aim the lantern");
  const fire = (type: string) =>
    cv.evaluate((c, type) => {
      const r = c.getBoundingClientRect();
      c.dispatchEvent(
        new PointerEvent(type, {
          pointerType: "touch",
          clientX: r.left + r.width * 0.7,
          clientY: r.top + r.height * 0.3,
          bubbles: true,
        }),
      );
    }, type);
  // A finger passing over the graph without pressing does not take the beam.
  await fire("pointermove");
  await page.waitForTimeout(400);
  await expect(cv).toHaveAttribute("data-mode", "sweep");
  await fire("pointerdown");
  await fire("pointermove");
  await expect(cv).toHaveAttribute("data-mode", "follow");
  await fire("pointerup");
  await expect(cv).toHaveAttribute("data-mode", "sweep");
  // The page still scrolls over the hero.
  await page.evaluate(() => window.scrollTo(0, 400));
  expect(await page.evaluate(() => window.scrollY)).toBeGreaterThan(0);
  await ctx.close();
});

for (const vp of [
  { width: 1280, height: 720 },
  { width: 1440, height: 900 },
]) {
  test(`the_lantern_does_not_overlap_the_buttons_or_the_terminal_${vp.width}`, async ({ page }) => {
    await page.setViewportSize(vp);
    await page.goto("./");
    await heroReady(page);
    // Let the entrance animations finish (the button shine loops forever, so only "rise").
    await page.evaluate(() =>
      Promise.all(
        document
          .getAnimations()
          .filter((a) => (a as CSSAnimation).animationName === "rise")
          .map((a) => a.finished),
      ),
    );
    const cvl = page.locator(HERO);
    const cv = (await cvl.boundingBox())!;
    const [lx, ly] = (await cvl.getAttribute("data-lamp"))!.split(",").map(Number);
    const L = Math.max(28, Math.min(48, (cv.width * 40) / 1440));
    const r = 0.7 * L; // the halo
    const lamp = { x: cv.x + lx - r, y: cv.y + ly - r, width: 2 * r, height: 2 * r };
    const overlaps = (a: typeof lamp, b: typeof lamp) =>
      a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;
    const btns = await page.locator(".hero-btns .btn").all();
    expect(btns.length).toBe(2);
    for (const b of [...btns, page.locator(".hero-term")]) {
      expect(overlaps(lamp, (await b.boundingBox())!)).toBe(false);
    }
    const term = (await page.locator(".hero-term").boundingBox())!;
    expect(lamp.x + lamp.width).toBeLessThanOrEqual(term.x - 15);
    expect(lamp.x).toBeGreaterThanOrEqual(cv.x);
    // Level with the terminal's middle.
    expect(Math.abs(cv.y + ly - (term.y + term.height / 2))).toBeLessThan(2);
    // Both buttons on one row.
    const b0 = (await btns[0].boundingBox())!;
    const b1 = (await btns[1].boundingBox())!;
    expect(b0.y).toBe(b1.y);
    expect(b0.height).toBe(44);
  });
}

test("the_terminal_never_changes_size", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("./");
  await heroReady(page);
  const term = page.locator(".hero-term");
  await expect(term).toHaveAttribute("role", "img");
  expect(await term.getAttribute("aria-label")).toBeTruthy();
  const sizes = new Set<string>();
  const promptStates = new Set<string>();
  for (let i = 0; i < 20; i++) {
    const s = await term.evaluate((e) => {
      const el = e as HTMLElement;
      const rows = [...el.querySelectorAll<HTMLElement>(".term-row")].map((r) => r.offsetHeight);
      const cur = el.querySelector<HTMLElement>("[data-t=cur]")!;
      const prompt = el.querySelector<HTMLElement>("[data-t=prompt]")!;
      return {
        size: `${el.offsetWidth}x${el.offsetHeight}`,
        rows,
        cur: cur.offsetWidth,
        prompt: getComputedStyle(prompt).visibility,
      };
    });
    sizes.add(s.size);
    promptStates.add(s.prompt);
    // Every row keeps its 22 px and the cursor its 8 px, shown or hidden.
    expect(s.rows).toEqual([22, 22, 22, 22, 22]);
    expect(s.cur).toBe(8);
    await page.waitForTimeout(250);
  }
  expect([...sizes]).toHaveLength(1);
  expect([...sizes][0]).toMatch(/x136$/);
  // The samples cover both the hidden and the shown prompt.
  expect([...promptStates].sort()).toEqual(["hidden", "visible"]);
  await expect(term).toContainText("netlantern --scan-once");
});

test("reduced_motion_draws_one_still_hero_frame", async ({ browser }) => {
  const ctx = await browser.newContext({
    reducedMotion: "reduce",
    viewport: { width: 1440, height: 900 },
    baseURL: "http://127.0.0.1:47860/net-lantern/",
  });
  const page = await ctx.newPage();
  await page.goto("./");
  // No decode: the line reads in full from the first moment.
  expect(await page.locator("[data-decode]").textContent()).toBe("Find what's broken.");
  await heroReady(page);
  expect(await page.locator("[data-decode]").textContent()).toBe("Find what's broken.");
  // Nothing to aim, so no aiming hint; the counter stays.
  await expect(page.locator("[data-hint]")).toBeHidden();
  await expect(page.locator(".hero-hint")).toContainText(/Problems found \d of 6/);
  const cv = page.locator(HERO);
  const a = await cv.evaluate((c) => (c as HTMLCanvasElement).toDataURL());
  await page.waitForTimeout(500);
  const b = await cv.evaluate((c) => (c as HTMLCanvasElement).toDataURL());
  expect(b).toBe(a);
  await expect(page.locator(".hero-term")).toContainText("+ 1 new device since your last scan");
  await expect(page.locator("h1")).toContainText("Find what's broken.");
  await ctx.close();
});

test("sections_appear_in_order", async ({ page }) => {
  await page.goto("./");
  const order = await page.evaluate(() => {
    const ids = ["compare", "features", "how", "audience", "privacy"];
    return ids.map((id) => {
      const el = document.getElementById(id);
      return el ? el.getBoundingClientRect().top + window.scrollY : -1;
    });
  });
  expect(order.every((y) => y >= 0)).toBe(true);
  expect([...order].sort((a, b) => a - b)).toEqual(order);
});

test("audience_tabs_switch_with_the_keyboard", async ({ page }) => {
  await page.goto("./");
  const tabs = page.getByRole("tab");
  await expect(tabs).toHaveCount(4);
  await expect(tabs.nth(0)).toHaveAttribute("aria-selected", "true");
  await expect(page.getByRole("tabpanel")).toContainText("Know every device in the house");
  await tabs.nth(0).focus();
  await page.keyboard.press("ArrowRight");
  await expect(tabs.nth(1)).toBeFocused();
  await expect(tabs.nth(1)).toHaveAttribute("aria-selected", "true");
  await expect(tabs.nth(0)).toHaveAttribute("aria-selected", "false");
  await expect(page.getByRole("tabpanel")).toContainText("Find the lag before the match");
  await page.keyboard.press("End");
  await expect(tabs.nth(3)).toBeFocused();
  await expect(page.getByRole("tabpanel")).toContainText("See networking concepts live");
  await page.keyboard.press("ArrowRight");
  await expect(tabs.nth(0)).toBeFocused();
  await page.keyboard.press("Home");
  await expect(tabs.nth(0)).toBeFocused();
});

test("audience_tabs_ignore_modified_arrows_and_panels_are_focusable", async ({ page }) => {
  await page.goto("./");
  const tabs = page.getByRole("tab");
  await tabs.nth(0).focus();
  for (const combo of ["Alt+ArrowRight", "Control+ArrowRight", "Shift+End", "Meta+Home"]) {
    await page.keyboard.press(combo);
    await expect(tabs.nth(0)).toBeFocused();
    await expect(tabs.nth(0)).toHaveAttribute("aria-selected", "true");
  }
  await expect(page.getByRole("tabpanel")).toHaveAttribute("tabindex", "0");
  await page.getByRole("tabpanel").focus();
  await expect(page.getByRole("tabpanel")).toBeFocused();
});

test("page_reads_without_javascript", async ({ browser }) => {
  const ctx = await browser.newContext({ javaScriptEnabled: false });
  const page = await ctx.newPage();
  await page.goto("./");
  for (const name of [
    "Fixing Wi-Fi shouldn't mean guessing",
    "Everything you need to understand your home network",
    "Three steps. No router login.",
    "Built for every kind of home and small network",
    "Runs on your laptop. Your data stays there.",
  ]) {
    await expect(page.getByRole("heading", { name })).toBeVisible();
  }
  await expect(page.locator(".fact-n")).toHaveText(["0", "1", "5", "100%"]);
  await expect(page.getByText("Find the lag before the match")).toBeVisible();
  await expect(page.getByText("See networking concepts live")).toBeVisible();
  await ctx.close();
});

test("facts_count_up_to_their_final_numbers", async ({ page }) => {
  await page.goto("./");
  await page.locator("section[aria-label=Facts]").scrollIntoViewIfNeeded();
  await expect(page.locator("[data-count]")).toHaveText(["0", "1", "5", "100%"], { timeout: 5000 });
});

test("reveal_content_becomes_visible_after_scrolling", async ({ page }) => {
  await page.goto("./");
  await expect(page.locator("html.rv-armed")).toHaveCount(1);
  const head = page.locator("#features .rv").first();
  await head.scrollIntoViewIfNeeded();
  await expect.poll(() => head.evaluate((e) => getComputedStyle(e).opacity), { timeout: 5000 }).toBe("1");
});

test("sections_show_final_state_under_reduced_motion", async ({ browser }) => {
  const ctx = await browser.newContext({ reducedMotion: "reduce" });
  const page = await ctx.newPage();
  await page.goto("./");
  await expect(page.locator("html.rv-armed")).toHaveCount(0);
  const opacities = await page
    .locator(".rv")
    .evaluateAll((els) => els.map((e) => getComputedStyle(e).opacity));
  expect(opacities.length).toBeGreaterThan(0);
  expect(opacities.every((o) => o === "1")).toBe(true);
  const dur = await page.locator(".ticker-track").evaluate((e) => getComputedStyle(e).animationName);
  expect(dur).toBe("none");
  await ctx.close();
});

test("ticker_is_duplicated_for_a_seamless_loop_and_hidden_from_readers", async ({ page }) => {
  await page.goto("./");
  const t = page.locator(".ticker");
  await expect(t).toHaveAttribute("aria-label", "Example monitor log");
  await expect(t.locator("[aria-hidden=true] ")).not.toHaveCount(0);
  await expect(t.locator(".ticker-track > span")).toHaveCount(16);
  await expect(t.locator(".ticker-track > span[aria-hidden=true]")).toHaveCount(8);
});
