import test from "node:test";
import assert from "node:assert/strict";
import {
  GRID,
  HALF_WIDTH,
  INFRA,
  PARENTS,
  PROBLEMS,
  sweepAngle,
  normAngle,
  createNodes,
  wire,
  inFollowZone,
  stepBeam,
  beamAngle,
  beamOf,
  litAmount,
  lanternSize,
  lampPosition,
  labelSide,
  labelItems,
  modelDt,
  TIME_SCALE,
  layoutLabels,
} from "../js/beam.js";

const W = 1440;
const H = 640;

function pt(n, w, h) {
  return { x: n.x * w, y: n.y * h };
}
function orient(p, q, r) {
  return Math.sign((q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x));
}
function segmentsCross(a, b, c, d) {
  return orient(a, b, c) !== orient(a, b, d) && orient(c, d, a) !== orient(c, d, b);
}

test("sweep_matches_the_approved_formula", () => {
  assert.equal(sweepAngle(0), -0.45);
  for (const t of [1000, 5000]) {
    assert.ok(Math.abs(sweepAngle(t) - (-0.45 + 0.63 * Math.sin(0.0004 * t))) < 1e-9);
  }
});

test("norm_angle_wraps", () => {
  assert.ok(Math.abs(normAngle(2 * Math.PI + 0.5) - 0.5) < 1e-12);
  assert.ok(Math.abs(normAngle(-2 * Math.PI - 0.5) + 0.5) < 1e-12);
  assert.ok(Math.abs(normAngle(Math.PI + 0.1) - (-Math.PI + 0.1)) < 1e-12);
  assert.ok(Math.abs(normAngle(0.3) - 0.3) < 1e-12);
});

test("the_network_is_deterministic", () => {
  const a = createNodes();
  const b = createNodes();
  assert.deepEqual(a, b);
  const ea = wire(a, W, H).map((e) => [e.a.x, e.a.y, e.b.x, e.b.y, e.width, e.dashed]);
  const eb = wire(b, W, H).map((e) => [e.a.x, e.a.y, e.b.x, e.b.y, e.width, e.dashed]);
  assert.deepEqual(ea, eb);
});

test("there_are_70_devices_7_infrastructure_nodes_5_parents_and_6_named_problems", () => {
  const { devices, infra } = createNodes();
  assert.equal(GRID.cols * GRID.rows, 70);
  assert.equal(devices.length, 70);
  assert.equal(infra.length, 7);
  assert.equal(INFRA.length, 7);
  assert.equal(PARENTS.length, 5);
  assert.equal(PROBLEMS.length, 6);
  assert.equal(devices.filter((d) => d.parent).length, 5);
  const bad = devices.filter((d) => d.bad);
  assert.equal(bad.length, 6);
  assert.deepEqual(
    bad.map((d) => d.lab).sort(),
    PROBLEMS.map((p) => p[1]).sort(),
  );
  for (const d of devices) {
    assert.ok(d.x >= GRID.x0 && d.x <= GRID.x1 && d.y >= GRID.y0 && d.y <= GRID.y1);
  }
  assert.equal(devices.filter((d) => d.hub).length, 1);
  assert.deepEqual(
    infra.map((n) => [n.lab, n.x, n.y, n.kind, n.side, n.relay || 0]),
    [
      ["Internet", 0.645, 0.0625, "ring", "right", 0],
      ["ISP", 0.651, 0.234, "ring", "right", 0],
      ["Router", 0.639, 0.516, "router", "right", 0],
      ["Mesh point", 0.835, 0.33, "router", "right", 0],
      ["Mesh point", 0.84, 0.68, "router", "below", 0],
      ["Wi-Fi repeater", 0.483, 0.319, "repeater", "right", 5],
      ["Phone hotspot", 0.775, 0.475, "hotspot", "left", 4],
    ],
  );
});

test("wiring_at_1440x640_matches_the_reference", () => {
  const nodes = createNodes();
  const { devices, infra } = nodes;
  const edges = wire(nodes, W, H);
  const parentNodes = PARENTS.map((p) => devices[p[0]]);
  const kids = parentNodes.map((pn) => edges.filter((e) => e.kind === "child" && e.b === pn).length);
  assert.deepEqual(kids, [6, 6, 6, 5, 5]);
  // Each child link really is device-to-parent, 1 px, solid.
  for (const e of edges.filter((x) => x.kind === "child")) {
    assert.ok(devices.includes(e.a) && parentNodes.includes(e.b) && e.width === 1 && !e.dashed);
  }
  const relayKids = (rl) => edges.filter((e) => e.b === rl && devices.includes(e.a)).length;
  assert.equal(relayKids(infra[5]), 5);
  assert.equal(relayKids(infra[6]), 4);
  assert.equal(edges.filter((e) => e.kind === "peer").length, 5);
  for (const e of edges.filter((x) => x.kind === "peer")) {
    assert.ok(Math.hypot((e.a.x - e.b.x) * W, (e.a.y - e.b.y) * H) >= 80);
  }
  const routers = [infra[2], infra[3], infra[4]];
  const direct = edges.filter((e) => e.kind === "direct");
  assert.equal(direct.length, 28);
  for (const e of direct) assert.ok(routers.includes(e.b) && e.width === 1);
  const printerKids = edges.filter((e) => e.kind === "child" && e.b === parentNodes[0]).map((e) => e.a);
  const printerUp = edges.filter((e) => e.kind === "printer-up");
  assert.equal(printerUp.length, 6);
  for (const e of printerUp) assert.ok(printerKids.includes(e.a) && routers.includes(e.b));
  // Backbone and parent uplinks.
  const bb = edges.filter((e) => e.kind === "backbone");
  assert.deepEqual(
    bb.map((e) => [infra.indexOf(e.a), infra.indexOf(e.b), e.width]),
    [[0, 1, 1.6], [1, 2, 1.6], [2, 3, 1.6], [2, 4, 1.6]],
  );
  const up = edges.filter((e) => e.kind === "parent-up");
  assert.equal(up.length, 5);
  for (const e of up) assert.ok(parentNodes.includes(e.a) && routers.includes(e.b) && e.width === 1.3);
});

test("every_device_has_an_uplink", () => {
  const nodes = createNodes();
  const edges = wire(nodes, W, H).filter((e) => e.kind !== "peer");
  for (const d of nodes.devices) {
    assert.ok(edges.some((e) => e.a === d), "device without an uplink");
  }
});

test("no_child_link_crosses_the_backbone", () => {
  const nodes = createNodes();
  const edges = wire(nodes, W, H);
  const bb = edges.filter((e) => e.kind === "backbone");
  const kidLinks = edges.filter((e) => e.kind === "child" || e.kind === "relay");
  assert.ok(kidLinks.length > 0);
  for (const e of kidLinks) {
    for (const s of bb) {
      if ([s.a, s.b].includes(e.a) || [s.a, s.b].includes(e.b)) continue;
      assert.equal(
        segmentsCross(pt(e.a, W, H), pt(e.b, W, H), pt(s.a, W, H), pt(s.b, W, H)),
        false,
      );
    }
  }
});

test("relay_links_are_dashed_and_nothing_else_is", () => {
  const nodes = createNodes();
  const relays = [nodes.infra[5], nodes.infra[6]];
  const edges = wire(nodes, W, H);
  for (const e of edges) {
    const touchesRelay = relays.includes(e.a) || relays.includes(e.b);
    assert.equal(e.dashed, touchesRelay);
    if (touchesRelay) assert.equal(e.width, e.kind === "relay-up" ? 1.3 : 1);
  }
  assert.equal(edges.filter((e) => e.kind === "relay-up").length, 2);
});

test("follow_zone_excludes_the_text_corner_and_below_the_graph", () => {
  assert.equal(inFollowZone(100, 100, W, H, false), false); // over the text column
  assert.equal(inFollowZone(0.26 * W, 100, W, H, false), false);
  assert.equal(inFollowZone(0.28 * W, 100, W, H, false), true);
  assert.equal(inFollowZone(0.8 * W, 0.87 * H, W, H, false), true);
  assert.equal(inFollowZone(0.8 * W, 0.89 * H, W, H, false), false); // below the graph
  assert.equal(inFollowZone(10, 290, 390, 300, true), true); // stacked: everywhere
});

const LAMP = { lx: 85.6, ly: 512 };

test("entering_the_zone_blends_without_a_jump", () => {
  let s = { t: 3000, w: 0, cAng: 0 };
  s = stepBeam(s, { px: null, py: null, ...LAMP }, 16);
  const before = beamAngle(s);
  // Aim far from the sweep, straight up.
  s = stepBeam(s, { px: LAMP.lx, py: 0, ...LAMP }, 16);
  const after = beamAngle(s);
  const sweepMove = Math.abs(sweepAngle(s.t) - sweepAngle(s.t - 16));
  assert.ok(Math.abs(after - before) < sweepMove + 0.07, `jump of ${after - before}`);
  assert.ok(s.w > 0 && s.w < 0.2);
});

test("leaving_the_zone_returns_to_the_sweep", () => {
  let s = { t: 0, w: 0, cAng: 0 };
  for (let i = 0; i < 100; i++) s = stepBeam(s, { px: 1200, py: 100, ...LAMP }, 16);
  assert.ok(s.w > 0.99);
  assert.ok(Math.abs(beamAngle(s) - sweepAngle(s.t)) > 0.05);
  for (let i = 0; i < 200; i++) s = stepBeam(s, { px: null, py: null, ...LAMP }, 16);
  assert.equal(s.w, 0);
  assert.equal(beamAngle(s), sweepAngle(s.t));
});

test("easing_is_frame_rate_independent", () => {
  const input = { px: 1200, py: 100, ...LAMP };
  const start = { t: 1000, w: 0.3, cAng: -0.2 };
  let a = start;
  for (let i = 0; i < 8; i++) a = stepBeam(a, input, 16);
  let b = start;
  for (let i = 0; i < 4; i++) b = stepBeam(b, input, 32);
  let c = stepBeam(start, input, 128);
  for (const s of [b, c]) {
    assert.ok(Math.abs(s.t - a.t) < 1e-9);
    assert.ok(Math.abs(s.w - a.w) < 1e-9);
    assert.ok(Math.abs(s.cAng - a.cAng) < 1e-9);
  }
  // At 16 ms per frame it is exactly the reference's per-frame easing.
  const one = stepBeam(start, input, 16);
  assert.ok(Math.abs(one.w - (0.3 + (1 - 0.3) * 0.1)) < 1e-12);
  const ca = Math.atan2(100 - LAMP.ly, 1200 - LAMP.lx);
  assert.ok(Math.abs(one.cAng - (-0.2 + normAngle(ca + 0.2) * 0.2)) < 1e-12);
});

test("lit_is_one_on_axis_zero_outside_and_zero_beyond_reach", () => {
  const beam = { x: 100, y: 500, angle: 0, reach: 1000, width: W, height: H };
  assert.equal(litAmount({ x: 600 / W, y: 500 / H }, beam), 1);
  const off = Math.tan(HALF_WIDTH + 0.01) * 500;
  assert.equal(litAmount({ x: 600 / W, y: (500 - off) / H }, beam), 0);
  const half = Math.tan(HALF_WIDTH / 2) * 500;
  assert.ok(Math.abs(litAmount({ x: 600 / W, y: (500 - half) / H }, beam) - 0.5) < 1e-9);
  assert.equal(litAmount({ x: 1200 / W, y: 500 / H }, beam), 0);
});

test("lantern_size_is_clamped", () => {
  assert.equal(lanternSize(1440), 40);
  assert.equal(lanternSize(390), 28);
  assert.equal(lanternSize(3000), 48);
});

test("lamp_halo_stays_16px_clear_of_the_terminal", () => {
  for (const w of [1280, 1440, 1920]) {
    const h = 640;
    const L = lanternSize(w);
    // The text column's left padding is clamp(24px, 4vw, 64px) and the terminal sits 72 px further in.
    const termLeft = Math.min(64, Math.max(24, 0.04 * w)) + 72;
    const term = { left: termLeft, top: 420, height: 136 };
    const p = lampPosition({ width: w, height: h, L, stacked: false, term });
    assert.ok(p.x + 0.7 * L <= termLeft - 16 + 1e-9, `halo overlaps at ${w}`);
    assert.ok(p.x - 0.7 * L >= 0, `halo off the left edge at ${w}`);
    assert.equal(p.y, Math.min(Math.round(420 + 68), h - 0.4 * L - 14));
  }
  // Stacked: bottom-left of the canvas.
  const s = lampPosition({ width: 390, height: 300, L: 28, stacked: true, term: null });
  assert.deepEqual(s, { x: Math.max(390 * 0.075, 28 * 0.3 + 6), y: 240 });
});

test("every_grid_cell_centre_is_lit_during_one_full_sweep", () => {
  const L = lanternSize(W);
  const lx = lampPosition({ width: W, height: H, L, stacked: false, term: { left: 129.6, top: 420, height: 136 } }).x;
  const cw = (GRID.x1 - GRID.x0) / GRID.cols;
  const ch = (GRID.y1 - GRID.y0) / GRID.rows;
  for (const ly of [0.7 * H, 0.8 * H, H - 30]) {
    const lit = new Set();
    for (let t = 0; t <= (2 * Math.PI) / 0.0004; t += 16) {
      const s = { t, w: 0, cAng: 0 };
      const beam = beamOf(s, { px: null, py: null, lx, ly }, W, H);
      for (let j = 0; j < GRID.rows; j++) {
        for (let i = 0; i < GRID.cols; i++) {
          const n = { x: GRID.x0 + (i + 0.5) * cw, y: GRID.y0 + (j + 0.5) * ch };
          if (litAmount(n, beam) > 0) lit.add(j * GRID.cols + i);
        }
      }
    }
    assert.equal(lit.size, 70, `only ${lit.size} cells lit with the lamp at y=${ly}`);
  }
});

// About 6.1 px per character at 11 px IBM Plex Sans 500.
const measure = (txt) => txt.length * 6.1;

function segHitsBox(a, b, box) {
  // Liang-Barsky clip of segment a-b against the box.
  let t0 = 0;
  let t1 = 1;
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  for (const [p, q] of [
    [-dx, a.x - box.l],
    [dx, box.r - a.x],
    [-dy, a.y - box.t],
    [dy, box.b - a.y],
  ]) {
    if (p === 0) {
      if (q < 0) return false;
    } else {
      const r = q / p;
      if (p < 0) t0 = Math.max(t0, r);
      else t1 = Math.min(t1, r);
      if (t0 > t1) return false;
    }
  }
  return true;
}

test("a_right_label_flips_left_when_it_would_clip", () => {
  assert.equal(labelSide(300, 10, 60, 390), "right"); // ends at 370, inside 384
  assert.equal(labelSide(330, 10, 60, 390), "left"); // ends at 400
  const nodes = createNodes();
  const items = labelItems(nodes, 390, 300, measure);
  const moved = (p, i) => p.side !== items[i].side;
  // Without links to avoid, a clipping right label goes left.
  const plain = layoutLabels(items, 390);
  const sideOf = (text) => plain[items.findIndex((it) => it.text === text)].side;
  assert.equal(sideOf("Speaker"), "left");
  assert.equal(sideOf("Smart hub"), "left");
  assert.equal(plain[items.findIndex((it) => it.owner === nodes.infra[3])].side, "left"); // upper Mesh point
  // With links, each of the three still leaves the right side.
  const placed = layoutLabels(items, 390, 300, wire(nodes, 390, 300));
  for (const owner of [nodes.devices[59], nodes.devices[8], nodes.infra[3]]) {
    const i = items.findIndex((it) => it.owner === owner);
    assert.ok(moved(placed[i], i), `${items[i].text} stayed on the right`);
  }
});

for (const [w, h] of [
  [390, 300],
  [760, 640],
  [1440, 640],
]) {
  test(`no_label_is_clipped_or_overlapping_at_${w}`, () => {
    const nodes = createNodes();
    const items = labelItems(nodes, w, h, measure);
    const placed = layoutLabels(items, w, h, wire(nodes, w, h));
    assert.equal(placed.length, 12);
    placed.forEach((p, i) => {
      assert.ok(p.box.l >= 6 - 1e-9 && p.box.r <= w - 6 + 1e-9, `${items[i].text} clipped at ${w}`);
      placed.forEach((o, j) => {
        if (j <= i) return;
        const hit = p.box.l < o.box.r && o.box.l < p.box.r && p.box.t < o.box.b && o.box.t < p.box.b;
        assert.equal(hit, false, `${items[i].text} overlaps ${items[j].text} at ${w}`);
      });
    });
    if (w >= 1440) assert.ok(placed.every((p, i) => p.side === items[i].side), "nothing flips on wide screens");
  });
}

test("a_flipped_label_crosses_no_more_of_its_own_links", () => {
  const w = 390;
  const h = 300;
  const nodes = createNodes();
  const edges = wire(nodes, w, h);
  const items = labelItems(nodes, w, h, measure);
  const placed = layoutLabels(items, w, h, edges);
  let flipped = 0;
  items.forEach((it, i) => {
    if (it.side !== "right" || placed[i].side === "right") return;
    flipped++;
    const own = edges.filter((e) => e.a === it.owner || e.b === it.owner);
    const seg = (e) => [pt(e.a, w, h), pt(e.b, w, h)];
    const ty = it.y + 0.5;
    const unflipped = { l: it.x + it.gap, r: it.x + it.gap + it.width, t: ty - 6, b: ty + 6 };
    const count = (box) => own.filter((e) => segHitsBox(...seg(e), box)).length;
    assert.ok(
      count(placed[i].box) <= count(unflipped),
      `${it.text} moved onto more of its links (${count(placed[i].box)} vs ${count(unflipped)})`,
    );
  });
  assert.ok(flipped >= 3);
});

test("sixty_hertz_runs_at_the_reference_frame_speed", () => {
  // The reference adds 16 ms of model time per frame; at 60 Hz a frame is 16.667 ms.
  assert.ok(Math.abs(TIME_SCALE - 0.96) < 1e-12);
  assert.ok(Math.abs(modelDt(1000 / 60) - 16) < 1e-9);
  let s = { t: 0, w: 0, cAng: 0 };
  for (let i = 0; i < 60; i++) s = stepBeam(s, { px: null, py: null, ...LAMP }, modelDt(1000 / 60));
  assert.ok(Math.abs(s.t - 960) < 1e-9);
  assert.ok(Math.abs(beamAngle(s) - sweepAngle(960)) < 1e-12);
  // A stalled frame is clamped to 50 ms of real time.
  assert.equal(modelDt(5000), 48);
  assert.equal(modelDt(-3), 0);
});
