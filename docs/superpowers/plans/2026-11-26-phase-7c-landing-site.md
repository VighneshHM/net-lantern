# Phase 7c: Landing Site Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A static landing page in `site/`, deployed to GitHub Pages, that explains Net Lantern and sends visitors to the Windows download. Its hero is the interactive lantern beam the author approved.

**Architecture:** Plain HTML, CSS and ES modules with no framework, no build step and no third-party requests. Each interactive section is a small module with a pure model, tested by `node --test`, and a thin DOM layer. Every section's text is in the HTML, so the page reads fine without JavaScript. The scripts only animate it. Playwright, already installed in `ui/`, tests the page end to end against a tiny local static server. A `pages.yml` workflow publishes `site/` from `main`.

**Tech Stack:** HTML5, CSS (custom properties), vanilla ES modules, Canvas 2D, Node 22+ built-in test runner, Playwright (from `ui/`), GitHub Actions Pages (`actions/upload-pages-artifact`, `actions/deploy-pages`).

**Spec:** `docs/superpowers/specs/2026-10-31-netlantern-design.md` (§9 "Landing page", §2.1, §6.2, §6.3, §6.6, §6.9, §6.11, §10.1, §12 phase 7, §14 deferred palette and background choices). Design source: the "Final mix" landing board (LandingMixCyan) in the mockup artifact linked in the spec. Its section-by-section summary, with copy, is in the controller's scratchpad and is restated where needed below.

## Global Constraints

- **Branch:** `phase-7c-landing-site`, stacked on `phase-7b-installer-release`, which is not merged yet.
- **No third-party requests at all:** no Google Fonts, CDNs, analytics or trackers. Fonts are IBM Plex Sans (400, 500, 600) and IBM Plex Mono (400, 500), self-hosted as latin `woff2` files copied from `ui/node_modules/@fontsource/ibm-plex-{sans,mono}/files/`, with the OFL licence text alongside. Space Grotesk from the mockup is replaced by IBM Plex Sans 600 for headings.
- **All internal URLs are relative.** The site is served from `https://vighneshhm.github.io/net-lantern/`, a sub-path, so a leading `/` breaks it.
- **Outbound links:** downloads `https://github.com/VighneshHM/net-lantern/releases/latest`, source `https://github.com/VighneshHM/net-lantern`. No version number is hard-coded anywhere on the page.
- **Palette (tokens in `site/css/tokens.css`):**
  - page `#070B10`, panel `#0D141B`, raised `#16202A`, border `#223040`, outline `#2C3E50`;
  - text `#E6EDF3`, muted `#A9B8C5`, dim `#93A4B3`;
  - accent (cyan) `#46C2E8`, text on accent `#04141B`;
  - ok `#56D364`, warn `#E3B341`, bad `#FF7B72`;
  - hero only: node `#3DDC84`, link `#46C2E8`, problem `#FF5C5C`, beam `#F59E0B`.
- **Logo:** `apps/desktop/icons/netlantern.svg`, copied to `site/img/logo.svg`. The favicon is `site/img/favicon.svg`, a copy of `apps/desktop/icons/netlantern-small.svg`.
- **Copy must match the built product.** These mockup claims are false and must not appear:
  - "open source": there is no licence. The footer says "All rights reserved".
  - "Deep scan needs admin rights" or "raw packets": the deep scan needs no admin. It is opt-in per network and connects to 100 common ports, reads banners and guesses the OS.
  - "traceroute".
  - "Open the dashboard" and "Open dashboard" buttons: the site cannot open the app.
  - A phone app, SNMP, or any feature the spec does not list.
  - The CLI is `netlantern --scan-once`, not `netlantern scan --quick`.
  - Every number on the page must match the spec: 5 layers; offline alert after 2 min (10 min for phones and tablets); internet latency alert > 100 ms for 2 checks; loss alert ≥ 10 % over 15 min; installer about 5 MB.
- **SmartScreen copy, verbatim from `.github/release-notes-footer.md`:** "Net Lantern isn't code-signed yet, so Windows SmartScreen may say "Windows protected your PC" the first time you run the installer. Check the file against SHA256SUMS.txt (below), then click **More info** and **Run anyway**."
  - On the site, "(below)" becomes "(on the release page)".
- **Writing style:** sentence case, plain words, contractions, no exclamation marks, no "simply" or "just".
- **Accessibility:**
  - one `h1`, landmarks (`header`, `nav`, `main`, `footer`) and a "Skip to content" link;
  - interactive chips are `button`s with `aria-pressed`, and the audience tabs are `role="tablist"`;
  - decorative canvases are `aria-hidden="true"`;
  - visible focus rings, touch targets ≥ 44 px, and status always written in text, not shown by colour alone.
- **Motion:** with `prefers-reduced-motion: reduce`, nothing animates. The hero draws one still frame, the count-ups show their final numbers, the ticker stops, and the demo and diagnosis show their end states. Animation loops pause when their section is off-screen (`IntersectionObserver`) or the tab is hidden.
- **Weight budget:** everything except fonts is < 150 KB uncompressed, of which JS is < 60 KB. Fonts are < 250 KB.
- **Commits:** one plain sentence each, no prefix, no body, no Co-Authored-By or other attribution.

## Review Focus

1. **Served from a sub-path.** Opening the page at `/net-lantern/` must load every asset, font and anchor. A root-relative path (`/css/...`) breaks only on GitHub Pages. Pinned by `every_asset_loads_from_a_sub_path` (Task 1), which serves `site/` under `/net-lantern/`.
2. **Phone width.** At 390 px wide there is no horizontal scroll. A finger dragging over the hero still scrolls the page, and the beam follows only while the finger touches the graph. Pinned by `no_horizontal_scroll_on_a_phone` (Task 1, re-run in Tasks 2–4) and `touch_does_not_block_scrolling` (Task 2).
3. **Reduced motion.** No `requestAnimationFrame` loop or timer keeps running, and every animated section shows its final state. Pinned by `reduced_motion_shows_end_states` (Task 4).
4. **A false product claim slipping through.** Pinned by `no_banned_claims` (Task 5), which greps the built page for "open source", "admin rights", "traceroute", "Open the dashboard", "SNMP", "phone app" and `scan --quick`.
5. **Privacy promise.** No request leaves the page's own origin. Pinned by `no_third_party_requests` (Task 1), which records every request during a full scroll and interaction.

---

### Task 1: Site skeleton, tokens, fonts, test harness and CI

**Files:**
- Create: `site/index.html` (head, skip link, header with logo, wordmark and nav, an empty `<main id="content">`, footer)
- Create: `site/css/tokens.css`, `site/css/site.css`
- Create: `site/fonts/` (5 woff2 files plus `OFL.txt`), `site/img/logo.svg`, `site/img/favicon.svg`
- Create: `site/js/main.js` (imports each section module's `init()` when it exists; Task 1 has only `nav.js`)
- Create: `site/js/nav.js` (sticky header turning solid after 16 px of scroll, scroll-spy underline on the current section link, and on screens under 760 px a menu button that opens the links)
- Create: `site/scripts/serve.mjs`, a static server on `node:http` with no dependencies. It takes `--port` (default 47860) and `--base` (default `/`). It serves `site/` under that base with correct content types, returns 404 outside it, and refuses `..`.
- Create: `site/test/serve.test.mjs`
- Create: `ui/playwright.site.config.ts` (`testDir: "./e2e-site"`, `webServer: node ../site/scripts/serve.mjs --port 47860 --base /net-lantern/`, `baseURL: http://127.0.0.1:47860/net-lantern/`)
- Create: `ui/e2e-site/site.spec.ts`
- Modify: `ui/package.json` (scripts `"e2e:site": "playwright test -c playwright.site.config.ts"` and `"test:site": "node --test ../site/test/"`). Modify `ui/vite.config.ts` to exclude `e2e-site/**` from vitest.
- Modify: `.github/workflows/ci.yml` (after the existing e2e step in the `check` job, add `npm run test:site` and `npm run e2e:site` in `ui`)

**Interfaces:**
- Produces: the page shell and token names (`--bg`, `--panel`, `--raised`, `--border`, `--outline`, `--text`, `--muted`, `--dim`, `--accent`, `--accent-ink`, `--ok`, `--warn`, `--bad`, `--node`, `--link`, `--problem`, `--beam`) and fonts (`--font-sans`, `--font-mono`).
- Produces utility classes for later tasks: `.wrap` (max 1200 px, 24 px gutter), `.panel`, `.eyebrow`, `.pill` with `.ok` `.warn` `.bad` `.new` `.idle`, `.btn`, `.btn-primary`, `.btn-ghost`, `.section`. Produces a `site/js/main.js` registry where later tasks add `import { init } from "./<module>.js"`.
- Produces the Playwright site helpers, exported from `ui/e2e-site/helpers.ts`: `collectRequests(page)` and `noHorizontalScroll(page)`.
- Nav links: Features `#features`, Live demo `#demo`, Diagnosis `#diagnose`, Download `#download`, FAQ `#faq`. The header button "Download" goes to `#download`.

- [ ] **Step 1: Write the failing tests.**
  - `site/test/serve.test.mjs`:
    - `serves_index_under_the_base` returns 200 and `text/html` for `/net-lantern/`;
    - `refuses_parent_paths` returns 404 for `/net-lantern/../package.json`;
    - `unknown_files_are_404`.
  - `ui/e2e-site/site.spec.ts`:
    - `every_asset_loads_from_a_sub_path`: no response ≥ 400 and every stylesheet and font loaded;
    - `no_third_party_requests`: every request URL starts with `http://127.0.0.1:47860/`;
    - `no_horizontal_scroll_on_a_phone`: 390×844, `scrollWidth <= clientWidth`;
    - `has_one_h1_and_landmarks`;
    - `skip_link_moves_focus_to_main`;
    - `no_console_errors`.
- [ ] **Step 2: Run** `cd ui && npm run test:site` and `npm run e2e:site`. Expected: FAIL.
- [ ] **Step 3: Implement** the shell, the tokens, the fonts and their `@font-face` rules (`font-display: swap`), the server and the configs. The temporary `h1` is the hero headline "See every device on your Wi-Fi. Find what's broken.", which Task 2 restyles. The footer reads `Net Lantern · built with Rust and Tauri`, then "View on GitHub", then `Copyright © 2026 Net Lantern's author. All rights reserved.`
- [ ] **Step 4: Run** both commands again (PASS), then `npm run lint` and `npm test` in `ui`, to confirm that vitest ignores `e2e-site`.
- [ ] **Step 5: Commit** `Add the landing site skeleton with its tokens, self-hosted fonts, a local static server and site tests in CI.`

---

### Task 2: The lantern beam hero

**Files:**
- Create: `site/js/beam.js` (pure model, no DOM), `site/js/hero.js` (canvas, pointer and loop)
- Create: `site/test/beam.test.mjs`
- Modify: `site/index.html` (hero section), `site/css/site.css`, `site/js/main.js`, `ui/e2e-site/site.spec.ts`

**Interfaces:**
- Produces from `beam.js`:
  ```js
  export const BEAM = { halfWidth: 0.19, lamp: [0.09, 0.92], zone: { minX: 0.27, maxY: 0.88 },
    grid: { x0: 0.30, x1: 0.98, y0: 0.07, y1: 0.85, cols: 9, rows: 6 }, seed: 11 };
  export const PROBLEMS = ["DNS not answering", "Weak Wi-Fi signal", "Crowded Wi-Fi channel",
    "Packet loss to the router", "Router not replying", "Sign-in page blocking the internet"];
  export function sweepAngle(tMs) {}            // -0.62 + 0.42 * Math.sin(0.0006 * tMs)
  export function normAngle(a) {}               // into (-PI, PI]
  export function createNetwork(seed) {}        // { nodes: [{x,y,r,hub?,problem?}], edges: [[i,j]] }, coordinates 0..1
  export function inFollowZone(x, y, w, h, stacked) {} // stacked layout: the whole canvas is the zone
  export function stepBeam(state, input, dtMs) {}      // state {t, w, cursorAngle}; input {pointer: {x,y}|null, lamp:{x,y}}; returns new state
  export function beamAngle(state) {}           // sweepAngle(t) + w * normAngle(cursorAngle - sweepAngle(t))
  export function litAmount(node, beam) {}      // 0..1: max(0, 1 - |angle diff| / halfWidth), 0 beyond beam.reach
  ```
- Network rules:
  - jittered grid: each node sits in its cell at a random offset of 0.15–0.85 of the cell, with radius 2.4–4.6;
  - the hub is the node nearest (0.66, 0.47), with radius 6.5;
  - the problem nodes are cells 4, 10, 16, 29, 39 and 51 (shifted by one if a cell is the hub), with radius 5, labelled from `PROBLEMS` in that order;
  - edges: each node's 2 nearest neighbours, plus its 3rd nearest with probability 0.35, plus the hub's 7 nearest; no duplicates;
  - PRNG: `s = (s * 9301 + 49297) % 233280; return s / 233280`.
- Easing is frame-rate independent:
  - `k(dt) = 1 - (1 - k16) ** (dt / 16)`;
  - the cursor angle uses `k16 = 0.2`, and the follow weight `w` uses `k16 = 0.1`, moving towards 1 while a pointer is in the zone and towards 0 otherwise;
  - when `w < 0.02` on entry, `cursorAngle` starts from the current sweep angle, so the beam never jumps.
- Reach while following: `min(len, dist(lamp, pointer) * 1.35 + 120)`, blended with `len = 1.15 * max(w, h)` by `w`.

**Drawing** (`hero.js`), in the order the prototype used:
1. the beam wedge, filled `rgba(245,158,11, 0.09 + 0.05 * w)`;
2. the links: cyan, with alpha `0.4 + 0.6 * lit` when lit, and `#15303b` when not lit;
3. the nodes: green `#3DDC84` when lit, `#1f3d2c` when not lit;
4. the problem nodes: `#FF5C5C` once lit above 0.15, otherwise `#4a2a2c`, with a pulsing ring (period 1300 ms) and a label chip (background `#2a1013`, border `#5a2326`, text `#FF8A82`, 12 px, flipped left near the right edge);
5. the lamp, a 5 px amber dot.

The counter under the graph reads "Problems found N of 6". It counts each problem node once, the first time it is lit above 0.15.

**Layout:**
- **Wide screens (≥ 760 px):** the text sits on the left at max 400 px and the canvas fills the hero behind it. The headline is the `h1` "See every device on your Wi-Fi." with a second line "Find what's broken." On load, the second line decodes from the glyphs `!<>-_/[]{}=+*^?#01` over 1.4 s. There is no RGB glitch.
- **Hero copy:**
  - pill: "Runs on your laptop · no account · nothing uploaded";
  - sub: "Join a network and hit Scan. Net Lantern finds every connected device, then traces the path from your Wi-Fi to the internet and shows which layer is failing.";
  - buttons: primary "Download for Windows" (`#download`) and ghost "Watch a scan" (`#demo`);
  - terminal chip: `$ netlantern --scan-once` then "14 devices · 2.8 s";
  - hint: "Move your cursor over the network to aim the lantern". It reads "The lantern follows your cursor" while following. On touch screens it reads "Touch the network to aim the lantern".
- **Narrow screens (< 760 px):** the text first, then the canvas below it at 300 px high. The whole canvas is the follow zone.
- **Canvas behaviour:** the canvas has `aria-hidden="true"` and `touch-action: pan-y`.
  - Touch follows only between `pointerdown` and `pointerup` or `pointercancel` inside the canvas.
  - The cursor is `crosshair` only inside the zone.
  - For tests, the canvas exposes `data-mode="sweep|follow"` (follow while `w > 0.5`) and `data-found="<n>"`.
  - The loop pauses off-screen and when the tab is hidden.
  - Reduced motion draws one frame at `t = 900` and never starts the loop.
- **Device pixel ratio:** capped at 2. The canvas resizes with a `ResizeObserver`.

- [ ] **Step 1: Write the failing tests.**
  - `site/test/beam.test.mjs`:
    - `sweep_matches_the_prototype`: `sweepAngle(0) === -0.62`, and the value is within ±1e-9 of the formula at 1000 ms and 5000 ms;
    - `norm_angle_wraps`;
    - `the_network_is_deterministic`: the same seed gives the same nodes;
    - `the_network_has_54_nodes_one_hub_and_six_named_problems`;
    - `every_node_has_an_edge_and_no_edge_repeats`;
    - `follow_zone_excludes_the_text_corner_and_below_the_graph`: (0.1W, 0.5H) and (0.6W, 0.95H) are out; (0.6W, 0.5H) is in; when stacked, everywhere is in;
    - `entering_the_zone_blends_without_a_jump`: the first `stepBeam` with a pointer changes `beamAngle` by less than 0.05 rad;
    - `leaving_the_zone_returns_to_the_sweep`: after 2000 ms with no pointer, `w < 0.01`;
    - `easing_is_frame_rate_independent`: 60 steps of 16 ms and 30 steps of 32 ms end within 0.01 rad;
    - `lit_is_one_on_axis_zero_outside_and_zero_beyond_reach`.
  - `ui/e2e-site/site.spec.ts`:
    - `hero_sweeps_by_default`: `data-mode=sweep`, and two canvas snapshots 500 ms apart differ;
    - `cursor_in_the_graph_aims_the_beam`: moving the mouse to (0.7W, 0.4H) gives `data-mode=follow` within 1 s;
    - `cursor_over_the_text_does_not`: moving to (0.12W, 0.5H) keeps `sweep`;
    - `touch_does_not_block_scrolling`: at 390 px, a touch scroll gesture starting on the canvas changes `scrollY`;
    - `no_horizontal_scroll_on_a_phone` still passes.
- [ ] **Step 2: Run** `npm run test:site` and `npm run e2e:site` in `ui`. Expected: FAIL.
- [ ] **Step 3: Implement** `beam.js`, then `hero.js`, the markup and the CSS.
- [ ] **Step 4: Run** both (PASS). Then open the page with `node site/scripts/serve.mjs` and Playwright's screenshot of the hero at 1280×800 and at 390×844. Look at both images and check that nothing overlaps the headline.
- [ ] **Step 5: Commit** `Add the lantern beam hero that sweeps a network of devices and follows the cursor over the graph.`

---

### Task 3: The story sections (static content with light motion)

**Files:**
- Modify: `site/index.html`, `site/css/site.css`, `site/js/main.js`, `ui/e2e-site/site.spec.ts`
- Create: `site/js/countup.js`, `site/js/reveal.js`, `site/js/audience.js`
- Create: `site/test/countup.test.mjs`, `site/test/audience.test.mjs`

**Interfaces:**
- Produces from `countup.js`: `export function countValue(target, elapsedMs, durationMs = 1200)` (ease-out cubic, an integer, exact `target` at `elapsed >= duration`) and `export function init(root)`.
- Produces from `audience.js`: `export function nextTab(index, key, count)` (ArrowRight and ArrowLeft wrap, Home and End jump) and `export function init(root)`.
- Produces from `reveal.js`: `export function init(root)`. It adds `.in` to `.rv` elements as they scroll in, and adds all of them at once under reduced motion or without `IntersectionObserver`.

**Sections, in order after the hero.** The copy is from the mockup with the corrections listed under Global Constraints. Use this exact text.

1. **Facts strip** (four cells, count-up when scrolled in):
   - "0" router passwords needed;
   - "1" small installer, about 5 MB;
   - "5" layers traced, in order;
   - "100%" on your laptop, nothing uploaded.
2. **Log ticker:** an `aria-label="Example monitor log"` marquee of 46 s that pauses on hover and focus and stops under reduced motion. Its lines:
   - `14:05:12 ping 192.168.1.1 2 ms` (ok)
   - `14:05:12 dns example.com 24 ms` (ok)
   - `14:05:13 mdns _ipp._tcp HP-LaserJet` (new)
   - `14:05:14 ping 192.168.1.40 timeout` (bad)
   - `14:05:14 http nas:5000 200 OK` (ok)
   - `14:05:15 loss 192.168.1.102 10%` (warn)
   - `14:05:16 new device 24:6F:28:3A:9F:21` (new)
   - `14:05:17 wifi -54 dBm ch 36` (ok)
3. **The problem** `#compare`:
   - eyebrow "The problem"; h2 "Fixing Wi-Fi shouldn't mean guessing".
   - "Without Net Lantern":
     - Hunt for the router password and its admin page
     - Guess which device is which from a list of MAC addresses
     - Restart everything and hope the internet comes back
     - Find out the printer is offline when you need to print
   - "With Net Lantern":
     - Hit Scan. No router login and no admin rights
     - Devices named by vendor and what they announce, ready to rename
     - The exact failing layer, with a fix to try
     - A desktop alert when a device you starred goes offline
4. **Features** `#features`: eyebrow "Features", h2 "Everything you need to understand your home network", and a 6-card bento. Card 1 spans 2 columns and card 6 spans all 3; under 900 px it is one column. Each card has a small HTML/CSS or inline-SVG visual from the mockup, with the corrections below.
   - "Quick and deep scans": "The quick scan finds devices in seconds. The opt-in deep scan checks 100 common ports, reads service banners and guesses each device's OS. Neither needs admin rights." Visual pills: "Quick scan · seconds" and "Deep scan · opt-in".
   - "Name your devices": "Unnamed devices show their own name or address. Rename one once and it sticks across scans, so anything new stands out." The visual shows "HP-LaserJet-M110w → Printer · Saved".
   - "Find the failing layer": "Internet down or slow? Net Lantern checks your Wi-Fi link, router, internet, DNS and a website in order and tells you which one broke, with a fix to try." The visual is the pills Wi-Fi → Router → Internet → DNS (bad), with "DNS is failing. The internet itself is up."
   - "Wi-Fi quality": "Signal strength, your channel and how crowded nearby channels are, so you know when the Wi-Fi itself is the problem." The visual is signal bars and "-54 dBm · channel 36 · 2 neighbours".
   - "Monitoring and alerts": "Keeps watching after the scan. Desktop alerts when a starred device goes offline, your internet goes down or slows, or a new device joins." The visual is a latency line with one spike and "Latency spike · alert sent · recovered in 3 min".
   - "Network map": "Every device drawn around your router and colored by status. Click one for details. Open it from your phone's browser too." The visual is the mockup's hub-and-spoke SVG.
5. **How it works** `#how`: eyebrow "How it works", h2 "Three steps. No router login."
   - 1 "Connect to Wi-Fi": "Join the network on your laptop. Net Lantern finds your address, subnet and router on its own."
   - 2 "Hit Scan": "It pings the subnet, reads the ARP table and listens for devices announcing themselves to build the list."
   - 3 "Troubleshoot": "Run a diagnosis, check Wi-Fi quality, and leave it watching with alerts."
6. **Who it's for** `#audience`: eyebrow "Who it's for", h2 "Built for every kind of home and small network", and tabs Home, Gamers, Small office, Students using the mockup's text, with two corrections:
   - Gamers' last point: "Alert when internet latency stays above 100 ms".
   - Students: tag "LEARN NETWORKING", title "See networking concepts live", body "ARP, DNS, mDNS and ping stop being theory when you watch them work on your own network.", points "Every layer explained in the diagnosis" / "Open ports and banners from the deep scan" / "A device list you can compare with your router's".
7. **Privacy** `#privacy`: h2 "Runs on your laptop. Your data stays there." Body: "Scan results, device names and history live in a local file on your laptop. Nothing is uploaded. A diagnosis contacts a few public addresses, such as 1.1.1.1, to test your internet, and Net Lantern checks GitHub for new versions only if you say yes. Only scan networks you own or have permission to scan."

- [ ] **Step 1: Write the failing tests.**
  - `countup.test.mjs`:
    - `starts_at_zero_and_ends_exactly_at_target`;
    - `is_monotonic`;
    - `rounds_to_integers`.
  - `audience.test.mjs`:
    - `arrow_keys_wrap`;
    - `home_and_end_jump`.
  - e2e:
    - `sections_appear_in_order` checks the ids `compare`, `features`, `how`, `audience` and `privacy` in document order;
    - `audience_tabs_switch_with_the_keyboard` checks `aria-selected`, the panel text changing to "Find the lag before the match" and focus following;
    - `page_reads_without_javascript` uses a `javaScriptEnabled: false` context: all section headings are visible and the facts show their final numbers in the HTML;
    - re-run `no_horizontal_scroll_on_a_phone`.
- [ ] **Step 2: Run** the two commands. Expected: FAIL.
- [ ] **Step 3: Implement** the sections, the CSS and the modules. The final numbers are written in the HTML, and `countup.js` animates from 0 only when motion is allowed.
- [ ] **Step 4: Run** the two commands (PASS). Then take Playwright screenshots of the page at 1280 and 390 wide and look at them for overlap, overflow and contrast.
- [ ] **Step 5: Commit** `Add the facts, log ticker, comparison, features, how it works, audience and privacy sections to the landing site.`

---

### Task 4: Scan story, live demo and diagnosis trace

**Files:**
- Create: `site/js/story.js`, `site/js/demo.js`, `site/js/diagnose.js`, `site/js/content.js` (the data below, exported as constants)
- Create: `site/test/story.test.mjs`, `site/test/demo.test.mjs`, `site/test/diagnose.test.mjs`
- Modify: `site/index.html`, `site/css/site.css`, `site/js/main.js`, `ui/e2e-site/site.spec.ts`

**Interfaces:**
- Produces from `story.js`: `export function stepFor(progress)`, which maps 0..1 to 0..3 as `Math.min(3, Math.floor(progress * 4))` and clamps negatives to 0, plus `export function init(root)`.
- Produces from `demo.js`: `export function demoFrame(elapsedMs, devices)`, which returns `{ shown: n, done: bool, headline }` with one device every 520 ms, plus `export function init(root)`.
- Produces from `diagnose.js`: `export function traceFrame(caseId, elapsedMs)`, which returns `{ states: string[5], current: i|null, done: bool }` with one layer every 430 ms, stopping at the first `failed`, plus `export function init(root)`.
- Produces from `content.js`: `STORY_STEPS`, `DEMO_DEVICES`, `DIAG_CASES`.

**Scan story** `#story` (eyebrow "Scan story", h2 "One scan, four steps"):
- **Wide screens:** the left column of steps is sticky (`position: sticky; top: 96px`) inside a 2800 px section, and the stage on the right swaps per step. Under 760 px the section is stacked and not sticky, and every stage is shown in order.
- **Steps:**
  - 01 Discover: "Ping every address on your network and read the ARP table to see who answers."
  - 02 Identify: "Match vendors from MAC addresses and pick up names from mDNS, SSDP and NetBIOS."
  - 03 Diagnose: "Check Wi-Fi, router, internet, DNS and a website, and stop at the first failure."
  - 04 Alert: "Keep watching. Raise a desktop alert and build an incident timeline."
- **Stages** (the mockup's, corrected):
  - **Step 1:** a 64-cell grid that lights up, with "{n} devices answered" counting up to 14.
  - **Step 2:** the mockup's 5 device rows.
  - **Step 3:** 5 layer cards (Wi-Fi Pass, Router Pass, Internet Pass, DNS Failed, Website Not checked) and "DNS is failing / The internet is up, but names don't resolve. Try setting DNS to 1.1.1.1."
  - **Step 4:** the toast "Net Lantern · now / Printer went offline / 192.168.1.40 hasn't replied for 2 minutes.", then the timeline 13:57 last reply · 13:59 detected · 13:59 alerted · 13:59 affected: printing only · 14:09 recovered.

**Live demo** `#demo`:
- **Copy:** eyebrow "Live demo"; h2 "Watch a scan sweep the network". Body: "Devices appear as Net Lantern finds them, with their name, vendor and status. Unnamed ones show their own name or address until you rename them." The step list: "01 ping every address", "02 read the ARP table", "03 listen for mDNS, SSDP and NetBIOS", "04 match vendors from MAC addresses".
- **Panel:** "Home-WiFi-5G · 192.168.1.0/24", a radar with a sweep line and blips, a progress bar, and a list using the mockup's 6 devices.
- **Headline:** "Scanning… N found", then "6 devices found · 1 new".
- **Button:** "Run demo scan", which reads "Scanning…" while running. It runs once when scrolled in, and the button replays it.
- The radar is drawn on canvas or SVG with no conic gradient, and it is `aria-hidden`. The list is `aria-live="polite"`.

**Diagnosis** `#diagnose`:
- **Copy:** eyebrow "When something breaks"; h2 "“The internet is down.” Net Lantern traces where."
- **Chips:** "It's slow", "Sites won't load" (selected by default) and "Nothing works".
- **Layers:** 01 Wi-Fi link, 02 Router, 03 Internet, 04 DNS, 05 Website.
- **States:** Pass (ok), Slow (warn), Failed (bad), Not checked (idle), with "Tracing" on the current layer.
- **Cases:**
  - `slow`: layer states Slow, Pass, Pass, Pass, Pass, matching how the app warns on layer 1 while the rest pass (spec §9.1 journey A). The mockup marked all five Slow. Title "Slow because of weak Wi-Fi". Body "Your signal is -82 dBm, so packets are lost before they reach the router, and everything after it slows down." Fix "Move closer to the router, switch to 5 GHz, or add a mesh point."
  - `dns`: Pass, Pass, Pass, Failed, Not checked. Title "DNS is failing". Body "You reach the internet (1.1.1.1 answered in 19 ms), but names don't resolve, so websites look down even though the internet is up." Fix "Restart the router, or set this laptop's DNS to 1.1.1.1."
  - `provider`: Pass, Pass, Failed, Not checked, Not checked. Title "Your internet connection is down". Body "Your Wi-Fi and router are fine, but nothing gets past the router. The problem is between your router and your provider." Fix "Check the modem lights, restart the modem, or check your provider's outage page."
- **Behaviour:** the trace runs when scrolled in and on each chip click. During the run the verdict shows "Tracing the path…".
- **Reduced motion:** the final state appears at once.
- **Without JavaScript:** the HTML holds the `dns` case's final state.

- [ ] **Step 1: Write the failing tests.**
  - `story.test.mjs`:
    - `progress_maps_to_four_steps`: 0 → 0, 0.24 → 0, 0.25 → 1, 0.99 → 3, 1 → 3, −0.1 → 0.
  - `demo.test.mjs`:
    - `one_device_per_520_ms`;
    - `done_after_the_last_device_with_the_final_headline`: "6 devices found · 1 new".
  - `diagnose.test.mjs`:
    - `dns_case_stops_at_dns`;
    - `provider_case_stops_at_internet`;
    - `slow_case_never_fails`;
    - `states_before_current_are_final_and_after_are_waiting`;
    - `unknown_case_throws`.
  - e2e:
    - `demo_runs_when_scrolled_in`: the list reaches 6 rows within 5 s;
    - `diagnosis_chips_change_the_verdict`: clicking "Nothing works" gives "Your internet connection is down" and `aria-pressed` updates;
    - `story_steps_follow_scroll` at 1280 px: scrolling to 60 % of the section makes step 03 active;
    - `reduced_motion_shows_end_states`: `page.emulateMedia({ reducedMotion: "reduce" })`, then the demo shows 6 rows, the diagnosis shows the dns verdict, the hero `data-mode` is `sweep` and no frame is requested over 1 s. Check this by wrapping `requestAnimationFrame` in an init script that counts calls;
    - re-run `no_horizontal_scroll_on_a_phone` and `no_third_party_requests` with full scrolling.
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.** Keep all texts and data in `content.js` and the HTML, not inside rendering code.
- [ ] **Step 4: Run** (PASS) and take the screenshots again. Look at the demo and the diagnosis at both widths.
- [ ] **Step 5: Commit** `Add the scroll-driven scan story, the live demo scan and the diagnosis trace to the landing site.`

---

### Task 5: Download, FAQ, final call to action, Pages deploy, docs and checkpoint

**Files:**
- Modify: `site/index.html`, `site/css/site.css`
- Create: `.github/workflows/pages.yml`
- Create: `site/robots.txt` (allow everything), and `site/404.html` (the same header and footer, "Page not found", a link to `./`)
- Modify: `README.md` (one line near the top linking the site), `docs/superpowers/specs/2026-10-31-netlantern-design.md`
- Create: `docs/checkpoints/phase-7c.md`
- Modify: `ui/e2e-site/site.spec.ts`

**Download** `#download`:
- **Copy:** eyebrow "Download"; h2 "Get Net Lantern".
- **Card 1 (highlighted):** pill "Available now"; h3 "Windows 11"; body "A desktop app that lives in your tray and keeps watching. About 5 MB, installs for your user only, no admin rights needed. Open its dashboard from your phone on the same Wi-Fi too."; primary button "Download for Windows", linking to the releases URL.
- **Card 1, under the button:** the SmartScreen paragraph (constraint text), then "Check the download with `Get-FileHash .\NetLantern-<version>-setup.exe -Algorithm SHA256` and compare it with SHA256SUMS.txt on the release page. The letter case doesn't matter."
- **Card 2:** pill "Later"; "macOS and Linux"; "The same app on the same core. Not available yet."
- **Card 3:** pill "Later"; "Raspberry Pi, always on"; "Round-the-clock monitoring from a small box on your network. Not available yet."

**FAQ** `#faq`:
- **Layout:** eyebrow "FAQ", h2 "Questions, answered". Native `<details>`, with the first item open.
- **Do I need my router password?** "No. Net Lantern works from your laptop's own connection: it pings the network, reads your laptop's ARP table and listens for devices announcing themselves."
- **Will it work on any Wi-Fi?** "It works on any network you join, but only scan networks you own or have permission to scan. Public and office networks often keep devices apart, so you'll see fewer of them there."
- **Does it need admin rights?** "No. Installing, the quick scan and the deep scan all run as your normal user. The only admin step is optional: Windows asks once to allow phone access through the firewall."
- **Why does Windows warn me when I run the installer?** "Net Lantern isn't code-signed yet, so SmartScreen doesn't know it. Check the file's checksum against the release page, then choose More info and Run anyway."
- **Can I use it from my phone?** "Yes. Turn on phone access in Settings and scan the QR code with your phone on the same Wi-Fi. It stays off on networks Windows marks as Public."
- **Can it show other devices' CPU and memory?** "No. That information lives on each device and isn't visible from your Wi-Fi."
- **Is anything uploaded?** "No. Results, device names and history stay in a local file on your laptop. A diagnosis contacts a few public addresses to test your internet, and the update check, if you turn it on, asks GitHub for the latest version number."

**Final call to action:**
- h2 "Hit Scan. See everything."
- p "Know what's on your network and why it's slow, without logging into the router."
- buttons: primary "Download for Windows" (`#download`) and ghost "Watch a scan" (`#demo`).

**Head metadata:**
- `<title>Net Lantern: see every device on your Wi-Fi and find what's broken</title>`;
- `meta description`;
- Open Graph `og:title`, `og:description`, `og:type=website`, and `og:image` pointing to `img/og.png`. Make `img/og.png` (1200×630, < 150 KB) from a Playwright screenshot of the hero at 1200×630.
- `theme-color #070B10`.

**`pages.yml`:**
- **Triggers:** `push` to `main` with paths `site/**` and `.github/workflows/pages.yml`, plus `workflow_dispatch`.
- **Permissions:** `contents: read`, `pages: write` and `id-token: write`. Concurrency group `pages`.
- **Build job:**
  - `actions/checkout@v4` with `persist-credentials: false`, then `actions/configure-pages@v5`;
  - copy `site/` to `_site/` without `test/` and `scripts/`;
  - `actions/upload-pages-artifact@v3` with path `_site`.
- **Deploy job:** `actions/deploy-pages@v4`, with environment `github-pages` and the URL from its output.
- **No `${{ }}` inside `run:`.**

**Spec (*(Phase 7c: …)* notes):**
- §9 "Landing page":
  - the hero is the lantern beam the author chose instead of the 3D globe;
  - the palette is cyan with green nodes, cyan links, red problems and an amber beam;
  - there are no third-party requests and the fonts are self-hosted;
  - the sections are listed as built;
  - the claim corrections are listed.
- §14: palette and background decided.
- §12, phase 7 row: what 7c delivered.

**`docs/checkpoints/phase-7c.md`** (format of `phase-7b.md`):
1. enable Pages (Settings, Pages, Source: GitHub Actions) after merging, run the Pages workflow, and open the URL;
2. the hero sweeps, follows the cursor only over the graph, and finds all six problems;
3. the same on a real phone, including scrolling over the hero;
4. reduced motion (Windows: Settings, Accessibility, Visual effects, Animation effects off);
5. the download button reaches the latest release;
6. the page loads fast on a phone over mobile data;
7. the text reads true to you;
8. the link preview (paste the URL into a chat app);
9. the learning check: what GitHub Pages serves, why the paths are relative, and what `prefers-reduced-motion` is for.
- Before merging, preview locally with `node site/scripts/serve.mjs`, then open `http://127.0.0.1:47860/`.

- [ ] **Step 1: Write the failing tests.**
  - `download_links_go_to_the_latest_release`;
  - `smartscreen_text_is_verbatim`;
  - `faq_first_item_open_and_toggles_with_the_keyboard`;
  - `no_banned_claims`: the page text, lower-cased, contains none of these exact phrases: "open source", "requires admin", "needs admin rights to", "raw packets", "packet driver", "traceroute", "open the dashboard", "snmp", "phone app", "scan --quick". The true phrases "no admin rights needed" and "neither needs admin rights" are allowed;
  - `head_has_title_description_and_og_image` (the image returns 200);
  - `not_found_page_links_home`;
  - `weight_budget`: the summed transfer sizes of non-font responses are < 150 KB, JS < 60 KB and fonts < 250 KB.
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement** the remaining sections and files. Validate `pages.yml` with the YAML check used in Phase 7b.
- [ ] **Step 4: Run** `npm run test:site`, `npm run e2e:site`, `npm run lint`, `npm test` and `npm run e2e` in `ui`, and `cargo run -q -p xtask -- check-version v0.1.0`. Take the final screenshots at 1280 and 390 wide and look at the whole page.
- [ ] **Step 5: Commit** `Add the download, FAQ and closing sections, deploy the landing site to GitHub Pages, and record Phase 7c in the spec and checkpoint.`
