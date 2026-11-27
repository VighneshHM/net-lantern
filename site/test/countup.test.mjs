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
