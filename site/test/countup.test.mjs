import test from "node:test";
import assert from "node:assert/strict";
import { countValue } from "../js/countup.js";

test("starts_at_zero_and_ends_exactly_at_target", () => {
  for (const target of [0, 1, 5, 100, 14]) {
    assert.equal(countValue(target, 0), 0);
    assert.equal(countValue(target, 1200), target);
    assert.equal(countValue(target, 5000), target);
  }
  assert.equal(countValue(100, 500, 500), 100);
});

test("is_monotonic", () => {
  let prev = -1;
  for (let t = 0; t <= 1300; t += 10) {
    const v = countValue(100, t);
    assert.ok(v >= prev, `value fell at ${t} ms`);
    prev = v;
  }
});

test("rounds_to_integers", () => {
  for (let t = 0; t <= 1200; t += 7) {
    assert.ok(Number.isInteger(countValue(5, t)));
    assert.ok(Number.isInteger(countValue(100, t)));
  }
});

test("teardown_restores_the_final_numbers_and_stops_every_frame", () => {
  const saved = { window: globalThis.window, raf: globalThis.requestAnimationFrame, caf: globalThis.cancelAnimationFrame };
  const pending = new Map();
  let nextId = 1;
  let observer;
  globalThis.requestAnimationFrame = (fn) => (pending.set(nextId, fn), nextId++);
  globalThis.cancelAnimationFrame = (id) => pending.delete(id);
  globalThis.window = {
    matchMedia: () => ({ matches: false }),
    IntersectionObserver: class {
      constructor(cb) { observer = this; this.cb = cb; }
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  };
  globalThis.IntersectionObserver = globalThis.window.IntersectionObserver;
  const mk = (n, suffix = "") => ({ dataset: { count: String(n), suffix }, textContent: "" });
  const els = [mk(0), mk(1), mk(5), mk(100, "%")];
  return import("../js/countup.js").then(({ init }) => {
    try {
      const stop = init({ querySelectorAll: () => els });
      observer.cb(els.map((target) => ({ isIntersecting: true, target })));
      assert.equal(pending.size, 4, "one frame per element");
      const late = [...pending.values()];
      stop();
      assert.equal(pending.size, 0, "teardown cancels all four frames");
      late.forEach((fn) => fn(performance.now() + 50)); // a frame that slipped through must not write
      assert.deepEqual(els.map((e) => e.textContent), ["0", "1", "5", "100%"]);
    } finally {
      globalThis.window = saved.window;
      globalThis.requestAnimationFrame = saved.raf;
      globalThis.cancelAnimationFrame = saved.caf;
      delete globalThis.IntersectionObserver;
    }
  });
});
