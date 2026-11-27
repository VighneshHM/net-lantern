// The hero's model: the home network map, its wiring, the sweeping beam and where the lamp
// stands. Pure functions, no DOM. Ported from the approved board (docs/design/landing-final.dc.html,
// startHero()) with the same constants, PRNG, jitter, indices, ordering and scoring.

export const GRID = { x0: 0.3, x1: 0.98, y0: 0.07, y1: 0.85, cols: 10, rows: 7, seed: 11 };
export const HALF_WIDTH = 0.19;

export const INFRA = [
  { lab: "Internet", x: 0.645, y: 0.0625, r: 9, kind: "ring", side: "right" },
  { lab: "ISP", x: 0.651, y: 0.234, r: 8, kind: "ring", side: "right" },
  { lab: "Router", x: 0.639, y: 0.516, r: 7.5, kind: "router", side: "right" },
  { lab: "Mesh point", x: 0.835, y: 0.33, r: 7.5, kind: "router", side: "right" },
  { lab: "Mesh point", x: 0.84, y: 0.68, r: 7.5, kind: "router", side: "below" },
  { lab: "Wi-Fi repeater", x: 0.483, y: 0.319, r: 7, kind: "repeater", side: "right", relay: 5 },
  { lab: "Phone hotspot", x: 0.775, y: 0.475, r: 6, kind: "hotspot", side: "left", relay: 4 },
];

export const PARENTS = [
  [32, "Printer", "above"],
  [66, "NAS", "right"],
  [8, "Smart hub", "right"],
  [62, "Game console", "right"],
  [59, "Speaker", "right"],
];

export const PROBLEMS = [
  [12, "DNS not answering"],
  [6, "Weak Wi-Fi signal"],
  [49, "Crowded Wi-Fi channel"],
  [42, "Packet loss to the router"],
  [54, "Router not replying"],
  [65, "Sign-in page blocking the internet"],
];

const SWEEP_MID = -0.45;
const SWEEP_AMP = 0.63;
const SWEEP_RATE = 0.0004;
const FRAME_MS = 16;
const AIM_EASE = 0.2; // per 16 ms frame
const FOLLOW_EASE = 0.1; // per 16 ms frame
const MAX_KIDS = 6;
const MAX_CHILDREN = 28;
const KID_RADIUS = 220;
const PEER_MIN = 80;
const PEERS = 5;

export function sweepAngle(tMs) {
  return SWEEP_MID + Math.sin(tMs * SWEEP_RATE) * SWEEP_AMP;
}

export function normAngle(a) {
  return Math.atan2(Math.sin(a), Math.cos(a));
}

/** 70 devices on a jittered 10 x 7 grid plus the infrastructure nodes, positions as fractions. */
export function createNodes() {
  const { x0, x1, y0, y1, cols, rows } = GRID;
  let s = GRID.seed;
  const r = () => {
    s = (s * 9301 + 49297) % 233280;
    return s / 233280;
  };
  const devices = [];
  const cw = (x1 - x0) / cols;
  const ch = (y1 - y0) / rows;
  for (let j = 0; j < rows; j++) {
    for (let i = 0; i < cols; i++) {
      devices.push({
        x: x0 + (i + 0.15 + r() * 0.7) * cw,
        y: y0 + (j + 0.15 + r() * 0.7) * ch,
        r: 2.4 + r() * 2.0,
      });
    }
  }
  let hub = 0;
  let hd = 9;
  devices.forEach((n, k) => {
    const d = Math.hypot(n.x - 0.66, n.y - 0.47);
    if (d < hd) {
      hd = d;
      hub = k;
    }
  });
  devices[hub].hub = 1;
  for (const [idx, lab] of PROBLEMS) {
    const i = idx === hub ? (idx + 1) % devices.length : idx;
    devices[i].bad = 1;
    devices[i].r = 5;
    devices[i].lab = lab;
  }
  for (const [idx, lab, side] of PARENTS) {
    const n = devices[idx];
    n.parent = 1;
    n.r = 5.8;
    n.plab = lab;
    n.side = side;
  }
  const infra = INFRA.map((n) => ({ ...n }));
  return { devices, infra };
}

function orient(p, q, r) {
  return Math.sign((q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x));
}
function crosses(a, b, c, d) {
  return orient(a, b, c) !== orient(a, b, d) && orient(c, d, a) !== orient(c, d, b);
}

/**
 * The links, from pixel distances at a w x h canvas. Each edge is
 * { a, b, width, dashed, kind } where kind is backbone, relay-up, relay, child, parent-up,
 * printer-up, direct or peer. Edges are in the reference's drawing order.
 */
export function wire(nodes, w, h) {
  const N = nodes.devices;
  const I = nodes.infra;
  const dist = (a, b) => Math.hypot((a.x - b.x) * w, (a.y - b.y) * h);
  const E = [];
  const push = (a, b, width, dashed, kind) => E.push({ a, b, width, dashed: !!dashed, kind });

  const bb = [
    [I[0], I[1]],
    [I[1], I[2]],
    [I[2], I[3]],
    [I[2], I[4]],
  ];
  for (const s of bb) push(s[0], s[1], 1.6, 0, "backbone");
  const routers = [I[2], I[3], I[4]];
  function nearestRouter(n) {
    let best = routers[0];
    let bd = Infinity;
    for (const rt of routers) {
      const d = dist(n, rt);
      if (d < bd) {
        bd = d;
        best = rt;
      }
    }
    return best;
  }
  function crossesBackbone(a, b) {
    return bb.some((s) => {
      if (s[0] === a || s[0] === b || s[1] === a || s[1] === b) return false;
      return crosses(a, b, s[0], s[1]);
    });
  }
  function segDist(p, a, b) {
    const ax = a.x * w;
    const ay = a.y * h;
    const dx = b.x * w - ax;
    const dy = b.y * h - ay;
    const qx = p.x * w;
    const qy = p.y * h;
    let u = ((qx - ax) * dx + (qy - ay) * dy) / (dx * dx + dy * dy);
    u = Math.max(0, Math.min(1, u));
    return Math.hypot(qx - ax - u * dx, qy - ay - u * dy);
  }
  function cleanUplink(rl) {
    const rs = routers.slice().sort((p, q) => dist(rl, p) - dist(rl, q));
    for (const rt of rs) {
      if (crossesBackbone(rl, rt)) continue;
      if (N.some((n) => segDist(n, rl, rt) < n.r + 5)) continue;
      return rt;
    }
    return rs[0];
  }

  const role = {};
  for (const p of PARENTS) role[p[0]] = "parent";

  // Relays pick their children first, devices only.
  for (const rl of [I[5], I[6]]) {
    push(rl, cleanUplink(rl), 1.3, 1, "relay-up");
    const c = [];
    N.forEach((n, i) => {
      if (role[i] || n.hub || n.bad) return;
      c.push([dist(n, rl), i]);
    });
    c.sort((a, b) => a[0] - b[0] || a[1] - b[1]);
    let got = 0;
    for (let q = 0; q < c.length && got < rl.relay; q++) {
      const i = c[q][1];
      if (crossesBackbone(N[i], rl)) continue;
      role[i] = "relay";
      push(N[i], rl, 1, 1, "relay");
      got++;
    }
  }

  // Parents take children in turns.
  const kids = PARENTS.map(() => 0);
  const printerKids = [];
  let total = 0;
  let badKids = 0;
  let progress = true;
  while (progress && total < MAX_CHILDREN) {
    progress = false;
    PARENTS.forEach((p, pi) => {
      if (total >= MAX_CHILDREN || kids[pi] >= MAX_KIDS) return;
      const pn = N[p[0]];
      let bestI = -1;
      let bd = Infinity;
      N.forEach((n, i) => {
        if (role[i] || n.hub) return;
        if (n.bad && badKids >= 3) return;
        const d = dist(n, pn);
        if (d > KID_RADIUS || d >= bd) return;
        if (crossesBackbone(n, pn)) return;
        bd = d;
        bestI = i;
      });
      if (bestI < 0) return;
      role[bestI] = "child";
      if (pi === 0) printerKids.push(bestI);
      kids[pi]++;
      total++;
      if (N[bestI].bad) badKids++;
      push(N[bestI], pn, 1, 0, "child");
      progress = true;
    });
  }
  for (const p of PARENTS) push(N[p[0]], nearestRouter(N[p[0]]), 1.3, 0, "parent-up");

  // Printer children also reach a router: fewest crossings, fewest dots passed, then nearest.
  for (const i of printerKids) {
    const n = N[i];
    let best = routers[0];
    let bs = Infinity;
    for (const rt of routers) {
      const sc =
        (crossesBackbone(n, rt) ? 100 : 0) +
        N.filter((m) => m !== n && segDist(m, n, rt) < m.r + 5).length +
        dist(n, rt) / 100;
      if (sc < bs) {
        bs = sc;
        best = rt;
      }
    }
    push(n, best, 1, 0, "printer-up");
  }

  // Everyone else goes straight to the nearest router.
  const direct = [];
  N.forEach((n, i) => {
    if (!role[i]) {
      push(n, nearestRouter(n), 1, 0, "direct");
      direct.push(i);
    }
  });

  // A few long peer links between directly connected devices.
  const pairs = [];
  direct.forEach((a, ai) => {
    direct.forEach((b, bi) => {
      if (bi <= ai) return;
      const d = dist(N[a], N[b]);
      if (d >= PEER_MIN) pairs.push([d, a, b]);
    });
  });
  pairs.sort((p, q) => p[0] - q[0] || p[1] - q[1] || p[2] - q[2]);
  const used = {};
  let peers = 0;
  for (let q = 0; q < pairs.length && peers < PEERS; q++) {
    const a = pairs[q][1];
    const b = pairs[q][2];
    if (used[a] || used[b] || crossesBackbone(N[a], N[b])) continue;
    used[a] = 1;
    used[b] = 1;
    peers++;
    push(N[a], N[b], 1, 0, "peer");
  }
  return E;
}

/** The cursor aims the beam only over the graph; when stacked, anywhere on the canvas. */
export function inFollowZone(x, y, w, h, stacked) {
  if (stacked) return true;
  return x > w * GRID.x0 - w * 0.03 && y < h * (GRID.y1 + 0.03);
}

/**
 * One step of the beam. state is { t, w, cAng }: time, follow weight and eased cursor angle.
 * input is { px, py, lx, ly }: the cursor (null when none) and the lamp, in CSS pixels.
 * At 16 ms a step is exactly the reference's frame; other steps compound the same easing.
 */
export function stepBeam(state, input, dtMs) {
  const k = dtMs / FRAME_MS;
  const t = state.t + dtMs;
  const sw = sweepAngle(t);
  let { w, cAng } = state;
  const aiming = input.px !== null && input.px !== undefined;
  if (aiming) {
    const ca = Math.atan2(input.py - input.ly, input.px - input.lx);
    if (w < 0.02) cAng = sw;
    cAng += normAngle(ca - cAng) * (1 - Math.pow(1 - AIM_EASE, k));
  }
  w += ((aiming ? 1 : 0) - w) * (1 - Math.pow(1 - FOLLOW_EASE, k));
  if (w < 0.001) w = 0;
  return { t, w, cAng };
}

export function beamAngle(state) {
  const sw = sweepAngle(state.t);
  return sw + state.w * normAngle(state.cAng - sw);
}

/** The beam to draw and light with: lamp, angle, reach and canvas size. */
export function beamOf(state, input, w, h) {
  const len = Math.max(w, h) * 1.15;
  const aiming = input.px !== null && input.px !== undefined;
  let reach = len;
  if (aiming || state.w > 0) {
    const cr = aiming
      ? Math.min(len, Math.hypot(input.px - input.lx, input.py - input.ly) * 1.35 + 120)
      : len;
    reach = len + (cr - len) * state.w;
  }
  return { x: input.lx, y: input.ly, angle: beamAngle(state), reach, width: w, height: h };
}

/** 1 on the beam's axis, falling to 0 at its edge, 0 beyond its reach. */
export function litAmount(node, beam) {
  const X = node.x * beam.width;
  const Y = node.y * beam.height;
  const a = Math.atan2(Y - beam.y, X - beam.x);
  const d = Math.abs(normAngle(a - beam.angle));
  if (Math.hypot(X - beam.x, Y - beam.y) > beam.reach) return 0;
  return Math.max(0, 1 - d / HALF_WIDTH);
}

// Real time runs at 16/16.667 so 60 Hz matches the reference, which added 16 ms per frame.
export const TIME_SCALE = 16 / (1000 / 60);
/** Model milliseconds for a real frame interval (clamped so a stalled tab does not jump). */
export function modelDt(realMs) {
  return Math.min(50, Math.max(0, realMs)) * TIME_SCALE;
}

const EDGE = 6; // keep labels this far inside the canvas
const LABEL_H = 12;

/** A right-side label flips to the left of its node when it would run past the canvas edge. */
export function labelSide(x, gap, textWidth, w) {
  return x + gap + textWidth > w - EDGE ? "left" : "right";
}

function segHitsBox(ax, ay, bx, by, box) {
  let t0 = 0;
  let t1 = 1;
  const dx = bx - ax;
  const dy = by - ay;
  const sides = [
    [-dx, ax - box.l],
    [dx, box.r - ax],
    [-dy, ay - box.t],
    [dy, box.b - ay],
  ];
  for (const [p, q] of sides) {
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

// Where a clipping right label may go, in order of preference: left, nudged up or down a few
// pixels, then above or below.
const CANDIDATES = [
  ["left", 0],
  ["left", -8],
  ["left", 8],
  ["left", -14],
  ["left", 14],
  ["above", 0],
  ["below", 0],
];

function placeOne(it, side, w) {
  let tx;
  let ty = it.y + 0.5;
  let align;
  let left;
  if (side === "right") {
    tx = it.x + it.gap;
    align = "left";
    left = tx;
  } else if (side === "left") {
    tx = it.x - it.gap;
    align = "right";
    left = tx - it.width;
  } else {
    // Above or below. A label moved here from the side clears the node by its side gap.
    tx = Math.max(EDGE + it.width / 2, Math.min(w - EDGE - it.width / 2, it.x));
    const g = it.side === side ? it.gap : it.gap + 4;
    ty = side === "above" ? it.y - g : it.y + g;
    align = "center";
    left = tx - it.width / 2;
  }
  return { tx, ty, align, side, box: { l: left, r: left + it.width, t: ty - LABEL_H / 2, b: ty + LABEL_H / 2 } };
}

/**
 * Places node labels. Each item is { owner, x, y, side, gap, width }: the node, its centre in
 * pixels, the side ("right", "left", "above" or "below"), the gap from the centre (horizontal
 * for right and left, vertical for above and below) and the text width. Returns
 * { tx, ty, align, side, box } per item, for textBaseline "middle".
 * - A right label that would clip moves to the left (nudged up or down a few pixels if that
 *   helps), above or below, whichever crosses fewest of the node's own links; ties keep the
 *   CANDIDATES order. edges (from wire) and h give the crossing count; without them it goes left.
 * - Centred labels stay inside the canvas.
 * - A label that still overlaps an earlier one moves the smallest distance up or down that
 *   clears it.
 */
export function layoutLabels(items, w, h = 1, edges = []) {
  const boxes = [];
  return items.map((it) => {
    let p = placeOne(it, it.side, w);
    if (it.side === "right" && labelSide(it.x, it.gap, it.width, w) === "left") {
      const own = edges.filter((e) => e.a === it.owner || e.b === it.owner);
      const hits = (q) =>
        own.filter((e) => segHitsBox(e.a.x * w, e.a.y * h, e.b.x * w, e.b.y * h, q.box)).length;
      let best = null;
      for (const [side, dy] of CANDIDATES) {
        const q = placeOne(it, side, w);
        q.ty += dy;
        q.box.t += dy;
        q.box.b += dy;
        const n = hits(q);
        if (!best || n < best.n) best = { q, n };
      }
      p = best.q;
    }
    const clear = (dy) =>
      !boxes.some((o) => p.box.l < o.r && o.l < p.box.r && p.box.t + dy < o.b && o.t < p.box.b + dy);
    // The smallest shift that clears every earlier label, down before up at equal distance.
    let shift = 0;
    for (let k = 1; !clear(shift) && k <= 30; k++) shift = k % 2 ? ((k + 1) / 2) * 2 : -(k / 2) * 2;
    p.box.t += shift;
    p.box.b += shift;
    p.ty += shift;
    boxes.push(p.box);
    return p;
  });
}

/** The outer ring radius an infrastructure node is drawn with. */
export function ringRadius(n) {
  if (n.kind === "ring") return n.r + 2;
  if (n.kind === "router") return n.r + 4;
  if (n.kind === "repeater") return n.r + 5;
  return n.r + 3;
}

/**
 * The labels to place, parents first (in device order) then infrastructure, with the reference's
 * gaps. measure(text) returns the text width in pixels.
 */
export function labelItems(nodes, w, h, measure) {
  const items = [];
  for (const n of nodes.devices) {
    if (!n.parent) continue;
    const gap = n.side === "above" ? n.r + 9 : n.side === "below" ? n.r + 10 : n.r + 6;
    items.push({ owner: n, text: n.plab, x: n.x * w, y: n.y * h, side: n.side, gap, width: measure(n.plab) });
  }
  for (const n of nodes.infra) {
    const ringR = ringRadius(n);
    const gap = n.side === "below" ? ringR + 10 : ringR + 5;
    items.push({ owner: n, text: n.lab, x: n.x * w, y: n.y * h, side: n.side, gap, width: measure(n.lab) });
  }
  return items;
}

export function lanternSize(w) {
  return Math.max(28, Math.min(48, (w * 40) / 1440));
}

/**
 * Where the lamp stands. layout is { width, height, L, stacked, term } with term the terminal's
 * layout box within the hero ({ left, top, height }) or null. Beside the terminal, level with its
 * middle, the halo 16 px clear of it; stacked, at the canvas's bottom left.
 */
export function lampPosition(layout) {
  const { width, height, L, stacked, term } = layout;
  if (!stacked && term) {
    return {
      x: Math.max(L * 0.7 + 8, term.left - L * 0.7 - 16),
      y: Math.min(Math.round(term.top + term.height / 2), height - L * 0.4 - 14),
    };
  }
  return { x: Math.max(width * 0.075, L * 0.3 + 6), y: Math.round(height * 0.8) };
}
