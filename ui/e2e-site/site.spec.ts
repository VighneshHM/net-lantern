import { expect, test, type Browser, type Page } from "@playwright/test";
import { findBannedClaims } from "../../site/test/claims.mjs";
import { collectRequests, heroReady, noHorizontalScroll, pokeDemoAndChips, scrollThrough } from "./helpers";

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
  await scrollThrough(page);
  await pokeDemoAndChips(page);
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
  // Still no sideways scroll after passing every section and using the demo and the chips.
  await scrollThrough(page, 400);
  await pokeDemoAndChips(page);
  await page.waitForTimeout(3500);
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

const IND_OPACITY = (page: Page) => page.locator(".nav-ind").evaluate((e) => getComputedStyle(e).opacity);

test("a_clicked_link_does_not_keep_the_underline", async ({ page }) => {
  // A mouse click focuses a link but not :focus-visible. Once the pointer leaves, the underline goes
  // back to the scroll-spy target (none at the top). The click handler below stops the anchor from
  // scrolling, because following a real anchor moves focus to its target and the link would no
  // longer be focused, which is the case this guards.
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("./");
  await page.evaluate(() => document.fonts.ready);
  const faq = page.getByRole("link", { name: "FAQ", exact: true });
  await faq.evaluate((el) => el.addEventListener("click", (e) => e.preventDefault()));
  await faq.click();
  expect(await faq.evaluate((el) => [el.matches(":focus"), el.matches(":focus-visible")])).toEqual([true, false]);
  await expect.poll(() => IND_OPACITY(page)).toBe("1"); // lit while hovered
  await page.mouse.move(5, 600);
  await expect.poll(() => IND_OPACITY(page)).toBe("0");
  expect(await faq.evaluate((el) => el.matches(":focus"))).toBe(true); // still focused, not underlined
});

test("a_keyboard_focused_link_keeps_the_underline_until_it_blurs", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("./");
  await page.evaluate(() => document.fonts.ready);
  const faq = page.getByRole("link", { name: "FAQ", exact: true });
  // Horizontal distance between the underline's centre and the FAQ link's centre.
  const underFaq = async () => {
    const i = (await page.locator(".nav-ind").boundingBox())!;
    const l = (await faq.boundingBox())!;
    return Math.abs(i.x + i.width / 2 - (l.x + l.width / 2));
  };
  for (let i = 0; i < 12 && !(await faq.evaluate((el) => el === document.activeElement)); i++) {
    await page.keyboard.press("Tab");
  }
  expect(await faq.evaluate((el) => [el.matches(":focus"), el.matches(":focus-visible")])).toEqual([true, true]);
  await expect.poll(() => IND_OPACITY(page)).toBe("1");
  await expect.poll(() => underFaq()).toBeLessThan(4);
  // The pointer passing over and leaving must not take the underline from a keyboard-focused link.
  await faq.hover();
  await page.mouse.move(5, 600);
  // A "stays lit" check needs a real wait: it must outlast the 80 ms leave delay and the 0.2 s fade.
  await page.waitForTimeout(400);
  await expect.poll(() => IND_OPACITY(page)).toBe("1");
  await expect.poll(() => underFaq()).toBeLessThan(4);
  await faq.evaluate((el) => (el as HTMLElement).blur());
  await expect.poll(() => IND_OPACITY(page)).toBe("0");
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
  // Nothing to aim and a counter that can never change, so the whole hint line is hidden.
  await expect(page.locator(".hero-hint")).toBeHidden();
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

// ---- Scan story, live demo and diagnosis ----

const rowsShown = (page: Page) => page.locator("[data-row]:not([hidden])");

test("demo_runs_when_scrolled_in", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("./");
  const btn = page.locator("[data-demo] button");
  await expect(btn).toHaveText("Run demo scan");
  await page.locator("#demo").scrollIntoViewIfNeeded();
  await expect(btn).toHaveText("Scanning…");
  await expect(btn).toBeEnabled(); // stays focusable while it runs
  await expect(page.locator("[data-dhead]")).toContainText(/Scanning… \d found/);
  await expect(rowsShown(page)).toHaveCount(6, { timeout: 5000 });
  await expect(page.locator("[data-dhead]")).toHaveText("6 devices found · 1 new");
  await expect(btn).toHaveText("Run demo scan");
  // The radar is decoration; only the quiet live region speaks, once at the end.
  await expect(page.locator(".radar")).toHaveAttribute("aria-hidden", "true");
  await expect(page.locator("[data-demo] [aria-live=polite]")).toHaveText("6 devices found · 1 new");
  expect(await page.locator(".devlist").getAttribute("aria-live")).toBeNull();
  // The button replays it.
  await btn.click();
  await expect(btn).toHaveText("Scanning…");
  await expect(rowsShown(page)).toHaveCount(6, { timeout: 5000 });
  await expect(btn).toHaveText("Run demo scan");
});

test("demo_ignores_clicks_while_it_runs", async ({ page }) => {
  await page.goto("./");
  await page.locator("#demo").scrollIntoViewIfNeeded();
  const btn = page.locator("[data-demo] button");
  await expect(btn).toHaveText("Scanning…");
  await page.waitForTimeout(1200);
  const before = await rowsShown(page).count();
  expect(before).toBeGreaterThanOrEqual(1);
  await btn.click(); // must not restart
  expect(await rowsShown(page).count()).toBeGreaterThanOrEqual(before);
});

test("nav_underline_follows_the_scroll_between_features_and_diagnosis", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("./");
  await page.evaluate(() => document.fonts.ready);
  const top = (id: string) =>
    page.evaluate((i) => document.getElementById(i)!.getBoundingClientRect().top + window.scrollY, id);
  const from = (await top("features")) - 80;
  const to = (await top("diagnose")) + 60;
  const ind = page.locator(".nav-ind");
  const seen: string[] = [];
  for (let y = from; y <= to; y += 250) {
    await page.evaluate((t) => window.scrollTo({ top: t, behavior: "instant" }), y);
    // Wait until the scroll-spy has settled on exactly one link, then check the underline.
    await expect.poll(() => page.locator(".toplink.on").count()).toBe(1);
    await expect(ind).toHaveCSS("opacity", "1");
    const on = (await page.locator(".toplink.on").textContent())!;
    if (seen[seen.length - 1] !== on) seen.push(on);
  }
  // Features, then the story keeps Features, then Live demo, then Diagnosis, in this order.
  expect(seen).toEqual(["Features", "Live demo", "Diagnosis"]);
});

test("diagnosis_chips_change_the_verdict", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("./");
  const chip = (n: string) => page.getByRole("button", { name: n, exact: true });
  const verdict = page.locator("[data-verdict]:not([hidden])");
  await expect(chip("Sites won't load")).toHaveAttribute("aria-pressed", "true");
  await expect(chip("Nothing works")).toHaveAttribute("aria-pressed", "false");
  await expect(verdict).toContainText("DNS is failing");
  await chip("Nothing works").click();
  await expect(verdict).toContainText("Tracing the path…");
  await expect(verdict).toContainText("Your internet connection is down", { timeout: 4000 });
  await expect(chip("Nothing works")).toHaveAttribute("aria-pressed", "true");
  await expect(chip("Sites won't load")).toHaveAttribute("aria-pressed", "false");
  expect(await page.locator("[data-layer] .pill").allTextContents()).toEqual([
    "Pass",
    "Pass",
    "Failed",
    "Not checked",
    "Not checked",
  ]);
  await chip("It's slow").click();
  await expect(verdict).toContainText("Slow because of weak Wi-Fi", { timeout: 4000 });
  expect(await page.locator("[data-layer] .pill").allTextContents()).toEqual(["Slow", "Pass", "Pass", "Pass", "Pass"]);
  await expect(page.locator("[data-diag] [aria-live=polite]")).toHaveText("Slow because of weak Wi-Fi");
});

test("diagnosis_traces_when_scrolled_in", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("./");
  await page.locator("#diagnose").scrollIntoViewIfNeeded();
  await expect(page.locator("[data-verdict]:not([hidden])")).toContainText("Tracing the path…");
  await expect(page.locator("[data-layer] .pill").nth(0)).toHaveText("Tracing");
  await expect(page.locator("[data-verdict]:not([hidden])")).toContainText("DNS is failing", { timeout: 4000 });
  expect(await page.locator("[data-layer] .pill").allTextContents()).toEqual([
    "Pass",
    "Pass",
    "Pass",
    "Failed",
    "Not checked",
  ]);
});

test("story_steps_follow_scroll", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("./");
  const sec = page.locator("#story");
  await expect(sec).toHaveClass(/story-on/);
  await expect(sec).toHaveCSS("height", "2800px");
  await expect(page.locator(".story-pin")).toHaveCSS("position", "sticky");
  await expect(page.locator(".story-pin")).toHaveCSS("top", "80px");
  const goTo = async (p: number) => {
    const y = await page.evaluate((p) => {
      const r = document.getElementById("story")!.getBoundingClientRect();
      return r.top + window.scrollY + p * (r.height - window.innerHeight);
    }, p);
    await page.evaluate((t) => window.scrollTo({ top: t, behavior: "instant" }), y);
  };
  const active = page.locator(".sstep.on");
  await goTo(0.05);
  await expect(active).toContainText("Discover");
  await expect(page.locator(".pane:not([hidden])")).toHaveCount(1);
  await expect(page.locator("[data-sfound]")).not.toHaveText("14");
  await goTo(0.249);
  await expect(page.locator("[data-sfound]")).toHaveText("14");
  await goTo(0.4);
  await expect(active).toContainText("Identify");
  await expect(page.locator(".pane:not([hidden]) .devrow")).toHaveCount(5);
  await goTo(0.6);
  await expect(active).toContainText("Diagnose");
  await expect(active).toHaveAttribute("aria-current", "step");
  await expect(page.locator(".pane:not([hidden]) .layer")).toHaveCount(5);
  await expect(page.locator(".pane:not([hidden])")).toContainText("DNS is failing");
  await goTo(0.9);
  await expect(active).toContainText("Alert");
  await expect(page.locator(".pane:not([hidden])")).toContainText("Printer went offline");
  await expect(page.locator(".pane:not([hidden])")).toContainText("affected: printing only");
  // Inactive steps are dimmed.
  const first = page.locator(".sstep:not(.on)").first();
  await expect.poll(() => first.evaluate((e) => getComputedStyle(e).opacity)).toBe("0.45");
});

test("story_is_stacked_on_a_phone", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("./");
  await expect(page.locator("#story")).not.toHaveClass(/story-on/);
  expect(await page.locator("#story").evaluate((e) => e.getBoundingClientRect().height)).toBeLessThan(2800);
  await expect(page.locator(".story-pin")).toHaveCSS("position", "static");
  await expect(page.locator(".pane:not([hidden])")).toHaveCount(4);
  const ys = await page.locator(".pane").evaluateAll((els) => els.map((e) => e.getBoundingClientRect().top));
  expect([...ys].sort((a, b) => a - b)).toEqual(ys);
  await expect(page.locator(".sbar").first()).toBeHidden();
});

test("scan_sections_read_in_full_without_javascript", async ({ browser }) => {
  const ctx = await browser.newContext({ javaScriptEnabled: false, viewport: { width: 1280, height: 800 } });
  const page = await ctx.newPage();
  await page.goto("./");
  await expect(page.locator(".pane")).toHaveCount(4);
  for (const p of await page.locator(".pane").all()) await expect(p).toBeVisible();
  await expect(page.getByRole("heading", { name: "One scan, four steps" })).toBeVisible();
  await expect(page.locator("[data-sfound]")).toHaveText("14");
  await expect(rowsShown(page)).toHaveCount(6);
  await expect(page.locator("[data-dhead]")).toHaveText("6 devices found · 1 new");
  await expect(page.locator("[data-verdict]:not([hidden])")).toHaveCount(1);
  await expect(page.locator("[data-verdict]:not([hidden])")).toContainText("DNS is failing");
  expect(await page.locator("[data-layer] .pill").allTextContents()).toEqual([
    "Pass",
    "Pass",
    "Pass",
    "Failed",
    "Not checked",
  ]);
  await expect(page.getByRole("button", { name: "Sites won't load" })).toHaveAttribute("aria-pressed", "true");
  await ctx.close();
});

// Counts the frames, intervals and timeouts that the three scan modules ask for (the hero and the
// terminal have their own checks), told apart by the script that made the call.
async function countingContext(browser: Browser, reducedMotion: "reduce" | "no-preference") {
  const ctx = await browser.newContext({
    reducedMotion,
    viewport: { width: 1280, height: 800 },
    baseURL: ORIGIN + "net-lantern/",
  });
  await ctx.addInitScript(() => {
    const w = window as unknown as Record<string, unknown> & { __calls: string[] };
    w.__calls = [];
    for (const name of ["requestAnimationFrame", "setInterval", "setTimeout"]) {
      const orig = (w[name] as (...a: unknown[]) => unknown).bind(window);
      w[name] = (...a: unknown[]) => {
        if (/\/js\/(demo|diagnose|story)\.js/.test(new Error().stack || "")) w.__calls.push(name);
        return orig(...a);
      };
    }
  });
  return ctx;
}
const calls = (page: Page) => page.evaluate(() => (window as unknown as { __calls: string[] }).__calls);

test("the_call_counter_sees_calls_when_motion_is_allowed", async ({ browser }) => {
  // Control for the reduced-motion test below: the same wrapper must record calls here.
  const ctx = await countingContext(browser, "no-preference");
  const page = await ctx.newPage();
  await page.goto("./");
  await scrollThrough(page, 400);
  await pokeDemoAndChips(page);
  const seen = await calls(page);
  expect(seen).toContain("setInterval");
  expect(seen).toContain("requestAnimationFrame");
  await ctx.close();
});

test("reduced_motion_shows_end_states", async ({ browser }) => {
  const ctx = await countingContext(browser, "reduce");
  const page = await ctx.newPage();
  await page.goto("./");
  await expect(page.locator("canvas[data-hero]")).toHaveAttribute("data-mode", "sweep");
  await expect(page.locator("#story")).not.toHaveClass(/story-on/);
  await expect(page.locator(".pane:not([hidden])")).toHaveCount(4);
  await scrollThrough(page, 400);
  await page.locator("#demo").scrollIntoViewIfNeeded();
  await expect(rowsShown(page)).toHaveCount(6);
  await expect(page.locator("[data-dhead]")).toHaveText("6 devices found · 1 new");
  // Nothing to replay, so the demo button is not offered.
  await expect(page.locator("[data-demo] button")).toBeHidden();
  await page.locator("#diagnose").scrollIntoViewIfNeeded();
  await expect(page.locator("[data-verdict]:not([hidden])")).toContainText("DNS is failing");
  // Using the chips shows the end state at once, still with no timer.
  await pokeDemoAndChips(page);
  await expect(page.locator("[data-verdict]:not([hidden])")).toContainText("Your internet connection is down");
  expect(await page.locator("[data-layer] .pill").allTextContents()).toEqual([
    "Pass",
    "Pass",
    "Failed",
    "Not checked",
    "Not checked",
  ]);
  await expect(rowsShown(page)).toHaveCount(6);
  await page.waitForTimeout(1000);
  expect(await calls(page)).toEqual([]);
  await ctx.close();
});

test("story_pin_fits_the_viewport", async ({ page }) => {
  const fits = [
    { width: 1366, height: 650 },
    { width: 1280, height: 720 },
    { width: 1440, height: 700 },
    { width: 1920, height: 1080 },
  ];
  for (const vp of fits) {
    await page.setViewportSize(vp);
    await page.goto("./");
    await expect(page.locator("#story")).toHaveClass(/story-on/);
    for (const p of [0.1, 0.4, 0.6, 0.9]) {
      await page.evaluate((p) => {
        const r = document.getElementById("story")!.getBoundingClientRect();
        window.scrollTo({ top: r.top + window.scrollY + p * (r.height - window.innerHeight), behavior: "instant" });
      }, p);
      await page.waitForTimeout(80);
      const m = await page.evaluate(() => {
        const pin = document.querySelector(".story-pin")!.getBoundingClientRect();
        const stage = document.querySelector(".pane:not([hidden])") as HTMLElement;
        const left = document.querySelector(".story-l") as HTMLElement;
        const steps = document.querySelector(".ssteps") as HTMLElement;
        return {
          bottom: pin.bottom,
          vh: window.innerHeight,
          // 2 px of slack for the panel's corner marks and subpixel rounding
          stage: stage.scrollHeight - stage.clientHeight,
          left: left.scrollHeight - left.clientHeight,
          steps: steps.scrollHeight - steps.clientHeight,
        };
      });
      const tag = `${vp.width}x${vp.height} at ${p}`;
      expect(m.bottom, tag).toBeLessThanOrEqual(m.vh - 8);
      expect(m.stage, tag).toBeLessThanOrEqual(2);
      expect(m.left, tag).toBeLessThanOrEqual(2);
      expect(m.steps, tag).toBeLessThanOrEqual(2);
    }
  }
});

test("story_is_stacked_on_a_short_window", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 560 });
  await page.goto("./");
  await expect(page.locator("#story")).not.toHaveClass(/story-on/);
  await expect(page.locator(".story-pin")).toHaveCSS("position", "static");
  expect(await page.locator("#story").evaluate((e) => e.getBoundingClientRect().height)).toBeLessThan(2800);
  await expect(page.locator(".pane:not([hidden])")).toHaveCount(4);
  await expect(page.locator(".sbar").first()).toBeHidden();
});

// ---- Download, FAQ, closing call to action, head metadata and the 404 page ----

const RELEASES = "https://github.com/VighneshHM/net-lantern/releases/latest";

test("download_links_go_to_the_latest_release", async ({ page }) => {
  await page.goto("./");
  const links = page.locator(`a[href="${RELEASES}"]`);
  expect(await links.count()).toBeGreaterThanOrEqual(1);
  const btn = page.locator("#download").getByRole("link", { name: "Download for Windows" });
  await expect(btn).toHaveAttribute("href", RELEASES);
  await expect(btn).toHaveAttribute("rel", /noopener/);
  // Every external release link opts out of the opener, and no version number is hard-coded.
  for (const rel of await links.evaluateAll((els) => els.map((e) => e.getAttribute("rel") || ""))) {
    expect(rel).toContain("noopener");
  }
  const text = (await page.locator("body").innerText()).toLowerCase();
  expect(text).not.toMatch(/\bv\d+\.\d+|\bversion \d/);
  // The closing section points at #download and #demo.
  const cta = page.locator('section[aria-label="Get started"]');
  await expect(cta.getByRole("heading", { name: "Hit Scan. See everything." })).toBeVisible();
  await expect(cta.getByRole("link", { name: "Download for Windows" })).toHaveAttribute("href", "#download");
  await expect(cta.getByRole("link", { name: "Watch a scan" })).toHaveAttribute("href", "#demo");
});

test("download_cards_show_now_and_later", async ({ page }) => {
  await page.goto("./");
  const dl = page.locator("#download");
  await expect(dl.getByRole("heading", { name: "Get Net Lantern" })).toBeVisible();
  await expect(dl.getByText("Available now", { exact: true })).toBeVisible();
  await expect(dl.getByText("Later", { exact: true })).toHaveCount(2);
  for (const h of ["Windows 11", "macOS and Linux", "Raspberry Pi, always on"]) {
    await expect(dl.getByRole("heading", { name: h })).toBeVisible();
  }
});

test("smartscreen_text_is_verbatim", async ({ page }) => {
  await page.goto("./");
  const card = page.locator("#download");
  const text = (await card.innerText()).replace(/\s+/g, " ");
  expect(text).toContain(
    `Net Lantern isn't code-signed yet, so Windows SmartScreen may say "Windows protected your PC" the first time you run the installer. Check the file against SHA256SUMS.txt (on the release page), then click More info and Run anyway.`,
  );
  expect(text).toContain(
    "Check the download with Get-FileHash .\\NetLantern-<version>-setup.exe -Algorithm SHA256 and compare it with SHA256SUMS.txt on the release page. The letter case doesn't matter.",
  );
  await expect(card.locator("strong", { hasText: "More info" })).toBeVisible();
  await expect(card.locator("strong", { hasText: "Run anyway" })).toBeVisible();
});

test("faq_first_item_open_and_toggles_with_the_keyboard", async ({ page }) => {
  await page.goto("./");
  const items = page.locator("#faq details");
  await expect(items).toHaveCount(7);
  await expect(items.first()).toHaveAttribute("open", "");
  expect(await page.locator("#faq details[open]").count()).toBe(1);
  await expect(items.first().locator("summary")).toHaveText("Do I need my router password?");
  const second = items.nth(1).locator("summary");
  await second.focus();
  await page.keyboard.press("Enter");
  await expect(items.nth(1)).toHaveAttribute("open", "");
  await page.keyboard.press("Space");
  await expect(items.nth(1)).not.toHaveAttribute("open", "");
  await expect(page.locator("#faq").getByRole("heading", { name: "Questions, answered" })).toBeVisible();
});

test("faq_and_closing_read_without_javascript", async ({ browser }) => {
  const ctx = await browser.newContext({ javaScriptEnabled: false });
  const page = await ctx.newPage();
  await page.goto("./");
  await expect(page.getByText("No. That information lives on each device")).toBeHidden();
  await page.locator("#faq summary", { hasText: "Can it show other devices" }).click();
  await expect(page.getByText("No. That information lives on each device")).toBeVisible();
  await expect(page.getByRole("heading", { name: "Hit Scan. See everything." })).toBeVisible();
  await ctx.close();
});

test("no_banned_claims", async ({ page }) => {
  await page.goto("./");
  // Open every FAQ answer so the whole page text is visible text.
  await page.evaluate(() => document.querySelectorAll("#faq details").forEach((d) => ((d as HTMLDetailsElement).open = true)));
  const text = (await page.locator("body").innerText()).toLowerCase();
  expect(findBannedClaims(text)).toEqual([]);
  expect(text).toContain("no admin rights needed");
  // No exclamation marks in the written copy (the hero headline scrambles random characters while it settles).
  const copy = await page.locator("h2, h3, p, li, summary, a, button").allInnerTexts();
  expect(copy.filter((t) => t.includes("!"))).toEqual([]);
});

test("head_has_title_description_and_og_image", async ({ page, request }) => {
  await page.goto("./");
  await expect(page).toHaveTitle("Net Lantern: see every device on your Wi-Fi and find what's broken");
  const meta = (sel: string) => page.locator(sel).getAttribute("content");
  expect((await meta('meta[name="description"]'))!.length).toBeGreaterThan(60);
  expect(await meta('meta[property="og:title"]')).toBeTruthy();
  expect(await meta('meta[property="og:description"]')).toBeTruthy();
  expect(await meta('meta[property="og:type"]')).toBe("website");
  expect(await meta('meta[name="theme-color"]')).toBe("#070B10");
  const og = (await meta('meta[property="og:image"]'))!;
  // Crawlers need an absolute URL, so the tag names the live Pages path; the file is checked here.
  expect(og).toBe("https://vighneshhm.github.io/net-lantern/img/og.png");
  const res = await request.get("img/og.png");
  expect(res.status()).toBe(200);
  expect(res.headers()["content-type"]).toContain("image/png");
  const body = await res.body();
  expect(body.length).toBeLessThan(150 * 1024);
  expect(body.readUInt32BE(16)).toBe(1200);
  expect(body.readUInt32BE(20)).toBe(630);
  expect((await request.get("robots.txt")).status()).toBe(200);
});

test("not_found_page_links_home", async ({ page }) => {
  await page.goto("404.html");
  await expect(page.getByRole("heading", { name: "Page not found" })).toBeVisible();
  const home = page.getByRole("link", { name: /back to the home page/i });
  await expect(home).toHaveAttribute("href", "/net-lantern/");
  await expect(page.locator("header")).toHaveCount(1);
  await expect(page.locator("footer")).toHaveCount(1);
  expect(await noHorizontalScroll(page)).toBe(true);
  // It is served at any depth on Pages, so its CSS must load from the absolute Pages path too.
  const sheets = await page
    .locator('link[rel="stylesheet"]')
    .evaluateAll((els) => els.map((e) => e.getAttribute("href")));
  for (const s of sheets) expect(s!.startsWith("/net-lantern/")).toBe(true);
  await home.click();
  await expect(page).toHaveURL(ORIGIN + "net-lantern/");
});

test("weight_budget", async ({ page }) => {
  // Raw (uncompressed) body sizes of everything the page loads. og.png is not loaded by the page and
  // is checked on its own (under 150 KB) in head_has_title_description_and_og_image.
  const sizes: Promise<{ type: string; url: string; raw: number }>[] = [];
  page.on("response", (r) => {
    const type = r.request().resourceType();
    sizes.push(
      r.body().then(
        (b) => ({ type, url: r.url(), raw: b.length }),
        () => ({ type: "none", url: r.url(), raw: 0 }),
      ),
    );
  });
  await page.goto("./");
  await page.evaluate(() => document.fonts.ready);
  await page.waitForLoadState("networkidle");
  const all = await Promise.all(sizes);
  const sum = (f: (x: { type: string; url: string }) => boolean) =>
    all.filter(f).reduce((n, x) => n + x.raw, 0);
  const js = sum((x) => x.type === "script");
  const fonts = sum((x) => x.type === "font");
  const nonFont = sum((x) => x.type !== "font" && !x.url.endsWith("/img/og.png"));
  const detail = JSON.stringify({ js, fonts, nonFont, files: all.map((x) => `${x.url.split("/net-lantern/")[1] || "/"} ${x.raw}`) });
  expect(js, detail).toBeLessThan(60 * 1024);
  expect(fonts, detail).toBeLessThan(250 * 1024);
  expect(nonFont, detail).toBeLessThan(150 * 1000);
});

test("nav_underline_never_disappears_between_links", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("./");
  await page.evaluate(() => document.fonts.ready);
  const top = (id: string) =>
    page.evaluate((i) => document.getElementById(i)!.getBoundingClientRect().top + window.scrollY, id);
  const from = (await top("features")) - 80;
  const to = (await top("faq")) + 200;
  const ind = page.locator(".nav-ind");
  const seen: string[] = [];
  for (let y = from; y <= to; y += 200) {
    await page.evaluate((t) => window.scrollTo({ top: t, behavior: "instant" }), y);
    await expect.poll(() => page.locator(".toplink.on").count()).toBe(1);
    await expect(ind).toHaveCSS("opacity", "1");
    const on = (await page.locator(".toplink.on").textContent())!;
    if (seen[seen.length - 1] !== on) seen.push(on);
  }
  expect(seen).toEqual(["Features", "Live demo", "Diagnosis", "Download", "FAQ"]);
});

test("a_clicked_link_hands_the_underline_back_to_the_scroll_spy", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("./");
  await page.evaluate(() => document.fonts.ready);
  await page.getByRole("link", { name: "Features", exact: true }).click();
  await page.mouse.move(5, 600);
  // The click jumps to #features, so once the page has scrolled there the scroll-spy lights Features.
  // (Asserting "no link is lit" here only passed when the check ran before the jump finished.)
  await expect.poll(() => page.locator(".toplink.on").textContent()).toBe("Features");
  await page.evaluate(() => {
    const el = document.getElementById("download")!;
    window.scrollTo({ top: el.getBoundingClientRect().top + window.scrollY - 60, behavior: "instant" });
  });
  await expect.poll(() => page.locator(".toplink.on").textContent()).toBe("Download");
  await expect(page.locator(".nav-ind")).toHaveCSS("opacity", "1");
  // The underline slides to sit under the Download link, not under the clicked Features link.
  await expect
    .poll(async () => {
      const ind = (await page.locator(".nav-ind").boundingBox())!;
      const link = (await page.locator(".toplink.on").boundingBox())!;
      return Math.abs(ind.x + ind.width / 2 - (link.x + link.width / 2));
    })
    .toBeLessThan(4);
});

test("closing_ripples_stop_under_reduced_motion", async ({ browser }) => {
  const ctx = await browser.newContext({ reducedMotion: "reduce" });
  const page = await ctx.newPage();
  await page.goto("./");
  const names = await page
    .locator(".ripple span")
    .evaluateAll((els) => els.map((e) => getComputedStyle(e).animationName));
  expect(names.length).toBe(3);
  expect(names.every((n) => n === "none")).toBe(true);
  await ctx.close();
  const ctx2 = await browser.newContext();
  const p2 = await ctx2.newPage();
  await p2.goto("./");
  const running = await p2.locator(".ripple span").first().evaluate((e) => getComputedStyle(e).animationName);
  expect(running).not.toBe("none");
  await ctx2.close();
});

test("download_faq_and_closing_fit_a_phone", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("./");
  expect(await noHorizontalScroll(page)).toBe(true);
  const small = await page.evaluate(() =>
    [...document.querySelectorAll("#download a, #faq summary, section[aria-label='Get started'] a")]
      .map((e) => ({ t: (e.textContent || "").trim().slice(0, 30), h: e.getBoundingClientRect().height }))
      .filter((x) => x.h < 44),
  );
  expect(small).toEqual([]);
});

for (const vp of [
  { width: 390, height: 844 },
  { width: 768, height: 1024 },
  { width: 1280, height: 720 },
]) {
  test(`header_stays_one_row_${vp.width}`, async ({ page }) => {
    await page.setViewportSize(vp);
    await page.goto("./");
    await page.evaluate(() => document.fonts.ready);
    const hdr = page.locator("header.hdr");
    const h = (await hdr.boundingBox())!.height;
    expect(h).toBeLessThanOrEqual(72);
    // In-page jumps leave the target's heading fully below the sticky header.
    const below = async (heading: string) => {
      await expect.poll(async () => {
        const bar = (await hdr.boundingBox())!;
        const t = (await page.locator(heading).first().boundingBox())!;
        return t.y >= bar.y + bar.height;
      }).toBe(true);
    };
    if (vp.width < 760) await page.getByRole("button", { name: "Menu" }).click();
    await page.getByRole("link", { name: "Download", exact: true }).first().click();
    await below("#download h2");
    expect((await hdr.boundingBox())!.height).toBeLessThanOrEqual(vp.width < 760 ? 400 : 72);
    await page.evaluate(() => window.scrollTo({ top: 0, behavior: "instant" }));
    await page.getByRole("link", { name: "Watch a scan" }).first().click();
    await below("#demo h2");
  });
}

test("terminal_rows_fit_at_360", async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 800 });
  await page.goto("./");
  await heroReady(page);
  // Wait for the longest line (the scan at 100%), then no row may be wider than the box.
  await expect
    .poll(() => page.locator(".term-row").allInnerTexts().then((r) => r.some((t) => t.includes("100%"))), { timeout: 20000 })
    .toBe(true);
  const over = await page.locator(".term-row").evaluateAll((rows) =>
    rows.map((r) => ({ t: r.textContent, s: r.scrollWidth, c: r.clientWidth })).filter((r) => r.s > r.c),
  );
  expect(over).toEqual([]);
});
