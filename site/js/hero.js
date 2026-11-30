// The lantern beam hero: canvas drawing, lantern, pointer, animation loop and layout measuring.
// The model lives in beam.js and the terminal in terminal.js. Ported from the approved board
// (docs/design/landing-final.dc.html, startHero() and decode()).
import {
  HALF_WIDTH,
  createNodes,
  wire,
  stepBeam,
  beamOf,
  litAmount,
  lanternSize,
  lampPosition,
  inFollowZone,
  labelItems,
  layoutLabels,
  modelDt,
} from "./beam.js";
import { start as startTerminal } from "./terminal.js";

const STACKED = "(max-width: 759.98px)";
const HINT_IDLE = "Move your cursor over the network to aim the lantern";
const HINT_TOUCH = "Touch the network to aim the lantern";
const HINT_FOLLOW = "The lantern follows your cursor";
const LABEL_FONT = '500 11px "IBM Plex Sans", sans-serif';
const CHIP_FONT = '500 12px "IBM Plex Sans", sans-serif';
const TAU = 6.283;

function media(q) {
  return !!(window.matchMedia && window.matchMedia(q).matches);
}

/** Starts the hero. Returns a teardown that stops every timer, loop, observer and listener. */
export function init() {
  const sec = document.querySelector("[data-hero-sec]");
  if (!sec) return () => {};
  const reduced = media("(prefers-reduced-motion: reduce)");
  const stops = [];
  const term = sec.querySelector(".hero-term");
  if (term) stops.push(startTerminal(term, reduced));
  const dec = sec.querySelector("[data-decode]");
  if (dec && !reduced) stops.push(decode(dec));
  const cv = sec.querySelector("canvas[data-hero]");
  if (cv && cv.getContext) stops.push(startCanvas(sec, cv, term, reduced));
  return () => stops.forEach((stop) => stop());
}

// The headline's second line resolves from random glyphs, left to right, over 1.4 s.
function decode(el) {
  const target = el.textContent;
  const glyphs = "!<>-_/[]{}=+*^?#01";
  const start = Date.now();
  const timer = setInterval(() => {
    const t = Math.min(1, (Date.now() - start) / 1400);
    const shown = Math.floor(t * target.length);
    el.textContent = target
      .split("")
      .map((ch, i) => (i < shown || ch === " " ? ch : glyphs[Math.floor(Math.random() * glyphs.length)]))
      .join("");
    if (t >= 1) clearInterval(timer);
  }, 45);
  return () => clearInterval(timer);
}

function startCanvas(sec, cv, term, reduced) {
  const x = cv.getContext("2d");
  const hint = sec.querySelector("[data-hint]");
  const count = sec.querySelector("[data-found-count]");
  const touchUI = media("(hover: none)");
  const nodes = createNodes();
  const N = nodes.devices;
  const I = nodes.infra;
  let W = 1;
  let H = 1;
  let E = [];
  let L = 40;
  let lx = 0;
  let ly = 0;
  let state = { t: reduced ? 900 : 0, w: 0, cAng: 0 };
  let px = null;
  let py = null;
  let touching = false;
  let following = false;
  let mode = "sweep";
  let heroOn = true;
  let raf = 0;
  let last = 0;
  let labelAt = new Map();
  const seen = {};

  // Label positions are fixed for a size: right labels that would clip flip left, overlaps move down.
  function placeLabels() {
    x.font = LABEL_FONT;
    const items = labelItems(nodes, W, H, (txt) => x.measureText(txt).width);
    const placed = layoutLabels(items, W, H, E);
    labelAt = new Map(items.map((it, i) => [it.owner, placed[i]]));
  }
  function drawLabel(n, text, l) {
    const p = labelAt.get(n);
    if (!p) return;
    x.font = LABEL_FONT;
    x.fillStyle = l > 0 ? "#E6EDF3" : "#93A4B3";
    x.textAlign = p.align;
    x.fillText(text, p.tx, p.ty);
    x.textAlign = "left";
  }

  function setHint() {
    if (hint) hint.textContent = following ? HINT_FOLLOW : touchUI ? HINT_TOUCH : HINT_IDLE;
  }
  // Under reduced motion nothing can be aimed and the counter can never change, so the whole line is hidden.
  const hintLine = sec.querySelector(".hero-hint");
  if (reduced && hintLine) hintLine.hidden = true;
  else setHint();

  function rr(a, b, c, d, rad) {
    x.beginPath();
    if (x.roundRect) x.roundRect(a, b, c, d, rad);
    else x.rect(a, b, c, d);
  }

  function drawLantern() {
    const u = L;
    x.lineWidth = Math.max(1, u * 0.045);
    x.strokeStyle = "#374151";
    x.fillStyle = "#1F2937";
    x.beginPath();
    x.arc(lx, ly - u * 0.5, u * 0.1, 0, TAU);
    x.stroke();
    x.beginPath();
    x.moveTo(lx - u * 0.15, ly - u * 0.4);
    x.lineTo(lx + u * 0.15, ly - u * 0.4);
    x.lineTo(lx + u * 0.26, ly - u * 0.29);
    x.lineTo(lx - u * 0.26, ly - u * 0.29);
    x.closePath();
    x.fill();
    x.stroke();
    rr(lx - u * 0.23, ly - u * 0.29, u * 0.46, u * 0.57, u * 0.06);
    x.fill();
    x.stroke();
    const g = x.createRadialGradient(lx, ly, 0, lx, ly, u * 0.26);
    g.addColorStop(0, "#FCD34D");
    g.addColorStop(1, "#F59E0B");
    x.fillStyle = g;
    rr(lx - u * 0.15, ly - u * 0.22, u * 0.3, u * 0.44, u * 0.04);
    x.fill();
    x.fillStyle = "#1F2937";
    rr(lx - u * 0.29, ly + u * 0.28, u * 0.58, u * 0.1, u * 0.03);
    x.fill();
    x.stroke();
  }

  function draw() {
    x.clearRect(0, 0, W, H);
    const t = state.t;
    const w = state.w;
    const beam = beamOf(state, { px, py, lx, ly }, W, H);
    const ang = beam.angle;
    const reach = beam.reach;
    const half = HALF_WIDTH;

    // The beam wedge, starting at the glass.
    const gs = L * 0.15;
    const pa = ang + Math.PI / 2;
    const ox = Math.cos(pa) * gs;
    const oy = Math.sin(pa) * gs;
    x.fillStyle = `rgba(245,158,11,${0.09 + 0.05 * w})`;
    x.beginPath();
    x.moveTo(lx - ox, ly - oy);
    x.lineTo(lx + Math.cos(ang - half) * reach, ly + Math.sin(ang - half) * reach);
    x.lineTo(lx + Math.cos(ang + half) * reach, ly + Math.sin(ang + half) * reach);
    x.lineTo(lx + ox, ly + oy);
    x.closePath();
    x.fill();

    const lit = (n) => litAmount(n, beam);
    for (const e of E) {
      const l = Math.max(lit(e.a), lit(e.b));
      x.strokeStyle = l > 0 ? "#46C2E8" : "#15303b";
      x.globalAlpha = l > 0 ? 0.4 + 0.6 * l : 1;
      x.lineWidth = e.width;
      x.setLineDash(e.dashed ? [4, 4] : []);
      x.beginPath();
      x.moveTo(e.a.x * W, e.a.y * H);
      x.lineTo(e.b.x * W, e.b.y * H);
      x.stroke();
    }
    x.setLineDash([]);
    x.globalAlpha = 1;

    const labels = [];
    let newFound = false;
    x.textBaseline = "middle";
    N.forEach((n, i) => {
      const l = lit(n);
      const X = n.x * W;
      const Y = n.y * H;
      if (n.bad && l > 0.15) {
        if (!seen[i]) {
          seen[i] = 1;
          newFound = true;
        }
        const p = (t % 1300) / 1300;
        x.strokeStyle = "#FF5C5C";
        x.globalAlpha = (1 - p) * 0.85 * l;
        x.lineWidth = 2;
        x.beginPath();
        x.arc(X, Y, n.r + 4 + p * 16, 0, TAU);
        x.stroke();
        x.globalAlpha = 1;
        labels.push([n, X, Y, l]);
      }
      x.fillStyle = n.bad ? (l > 0.15 ? "#FF5C5C" : "#4a2a2c") : l > 0 ? "#3DDC84" : "#1f3d2c";
      x.globalAlpha = l > 0 ? 0.55 + 0.45 * l : 1;
      x.beginPath();
      x.arc(X, Y, n.r + (l > 0 ? 1.6 * l : 0), 0, TAU);
      x.fill();
      x.globalAlpha = 1;
      if (n.parent) drawLabel(n, n.plab, l);
    });

    for (const n of I) {
      const l = lit(n);
      const X = n.x * W;
      const Y = n.y * H;
      x.globalAlpha = l > 0 ? 0.55 + 0.45 * l : 1;
      x.fillStyle = l > 0 ? "#3DDC84" : "#1f3d2c";
      x.beginPath();
      x.arc(X, Y, n.r + (l > 0 ? 1.2 * l : 0), 0, TAU);
      x.fill();
      x.strokeStyle = l > 0 ? "#46C2E8" : "#2a5566";
      let ringR = n.r + 4;
      if (n.kind === "ring") {
        ringR = n.r + 2;
        x.lineWidth = 1.2;
        x.beginPath();
        x.arc(X, Y, ringR, 0, TAU);
        x.stroke();
      } else if (n.kind === "router") {
        x.lineWidth = 1.4;
        x.beginPath();
        x.arc(X, Y, ringR, 0, TAU);
        x.stroke();
      } else if (n.kind === "repeater") {
        x.lineWidth = 1;
        x.beginPath();
        x.arc(X, Y, n.r + 2, 0, TAU);
        x.stroke();
        ringR = n.r + 5;
        x.lineWidth = 1.2;
        x.setLineDash([3, 3]);
        x.beginPath();
        x.arc(X, Y, ringR, 0, TAU);
        x.stroke();
        x.setLineDash([]);
      } else {
        ringR = n.r + 3;
        x.lineWidth = 1.2;
        x.setLineDash([3, 3]);
        x.beginPath();
        x.arc(X, Y, ringR, 0, TAU);
        x.stroke();
        x.setLineDash([]);
      }
      x.globalAlpha = 1;
      drawLabel(n, n.lab, l);
    }

    // Problem chips.
    x.font = CHIP_FONT;
    for (const [n, X, Y, l] of labels) {
      const txt = n.lab;
      const tw = x.measureText(txt).width + 16;
      let cx = X + 10;
      if (cx + tw > W - 6) cx = X - 10 - tw;
      x.globalAlpha = Math.min(1, l * 1.6);
      x.fillStyle = "#2a1013";
      x.strokeStyle = "#5a2326";
      x.lineWidth = 1;
      rr(cx, Y - 11, tw, 22, 6);
      x.fill();
      x.stroke();
      x.fillStyle = "#FF8A82";
      x.fillText(txt, cx + 8, Y + 0.5);
      x.globalAlpha = 1;
    }

    // A flat halo behind the lantern, then the lantern.
    x.fillStyle = `rgba(245,158,11,${0.1 + 0.1 * w})`;
    x.beginPath();
    x.arc(lx, ly, L * 0.7, 0, TAU);
    x.fill();
    drawLantern();

    if (newFound) {
      const found = String(Object.keys(seen).length);
      cv.dataset.found = found;
      if (count) count.textContent = found;
    }
    const m = w > 0.5 ? "follow" : "sweep";
    if (m !== mode) {
      mode = m;
      cv.dataset.mode = m;
    }
  }

  const stacked = () => media(STACKED);

  function setFollow(f) {
    if (f !== following) {
      following = f;
      setHint();
    }
  }

  // The terminal's layout box within the hero, from offsets (the entrance animation transforms
  // bounding boxes).
  function termBox() {
    if (!term) return null;
    let el = term;
    let tx = 0;
    let ty = 0;
    while (el && el !== sec) {
      tx += el.offsetLeft;
      ty += el.offsetTop;
      el = el.offsetParent;
    }
    return el === sec ? { left: tx, top: ty, height: term.offsetHeight } : null;
  }

  function resize() {
    const r = cv.getBoundingClientRect();
    W = Math.max(1, Math.round(r.width));
    H = Math.max(1, Math.round(r.height));
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    cv.width = Math.round(W * dpr);
    cv.height = Math.round(H * dpr);
    x.setTransform(dpr, 0, 0, dpr, 0, 0);
    L = lanternSize(W);
    const st = stacked();
    const p = lampPosition({ width: W, height: H, L, stacked: st, term: st ? null : termBox() });
    lx = p.x;
    ly = p.y;
    cv.dataset.lamp = `${Math.round(lx * 10) / 10},${Math.round(ly * 10) / 10}`;
    E = wire(nodes, W, H);
    placeLabels();
    if (!raf) draw();
  }

  function frame(now) {
    const dt = last ? modelDt(now - last) : 16;
    last = now;
    state = stepBeam(state, { px, py, lx, ly }, dt);
    draw();
    raf = requestAnimationFrame(frame);
  }
  function start() {
    if (!raf && !reduced) {
      last = 0;
      raf = requestAnimationFrame(frame);
    }
  }
  function stop() {
    if (raf) cancelAnimationFrame(raf);
    raf = 0;
  }

  function pos(e) {
    const r = cv.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  }
  function onMove(e) {
    if (e.pointerType === "touch" && !touching) return;
    const [X, Y] = pos(e);
    if (inFollowZone(X, Y, W, H, stacked())) {
      px = X;
      py = Y;
      cv.style.cursor = "crosshair";
      setFollow(true);
    } else {
      px = null;
      cv.style.cursor = "";
      setFollow(false);
    }
  }
  function onDown(e) {
    if (e.pointerType !== "touch") return;
    const [X, Y] = pos(e);
    if (inFollowZone(X, Y, W, H, stacked())) {
      touching = true;
      px = X;
      py = Y;
      setFollow(true);
    }
  }
  function onUp(e) {
    if (e.pointerType === "touch") {
      touching = false;
      px = null;
      setFollow(false);
    }
  }
  function onLeave() {
    if (!touching) {
      px = null;
      cv.style.cursor = "";
      setFollow(false);
    }
  }
  function onVis() {
    if (document.hidden || !heroOn) stop();
    else start();
  }

  let gone = false;
  let ro = null;
  let io = null;
  resize();
  if (document.fonts && document.fonts.ready) {
    document.fonts.ready.then(() => {
      if (!gone) resize();
    });
  }
  if ("ResizeObserver" in window) {
    ro = new ResizeObserver(resize);
    ro.observe(cv);
    ro.observe(sec);
  } else {
    window.addEventListener("resize", resize);
  }
  if (!reduced) {
    cv.addEventListener("pointermove", onMove);
    cv.addEventListener("pointerdown", onDown);
    cv.addEventListener("pointerup", onUp);
    cv.addEventListener("pointercancel", onUp);
    cv.addEventListener("pointerleave", onLeave);
    document.addEventListener("visibilitychange", onVis);
    if ("IntersectionObserver" in window) {
      io = new IntersectionObserver((entries) => {
        heroOn = entries[0].isIntersecting;
        onVis();
      });
      io.observe(sec);
    }
    onVis();
  }
  return () => {
    gone = true;
    stop();
    if (ro) ro.disconnect();
    else window.removeEventListener("resize", resize);
    if (io) io.disconnect();
    cv.removeEventListener("pointermove", onMove);
    cv.removeEventListener("pointerdown", onDown);
    cv.removeEventListener("pointerup", onUp);
    cv.removeEventListener("pointercancel", onUp);
    cv.removeEventListener("pointerleave", onLeave);
    document.removeEventListener("visibilitychange", onVis);
  };
}
