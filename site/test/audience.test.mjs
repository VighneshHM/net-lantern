import test from "node:test";
import assert from "node:assert/strict";
import { nextTab } from "../js/audience.js";

test("arrow_keys_wrap", () => {
  assert.equal(nextTab(0, "ArrowRight", 4), 1);
  assert.equal(nextTab(3, "ArrowRight", 4), 0);
  assert.equal(nextTab(1, "ArrowLeft", 4), 0);
  assert.equal(nextTab(0, "ArrowLeft", 4), 3);
});

test("home_and_end_jump", () => {
  assert.equal(nextTab(2, "Home", 4), 0);
  assert.equal(nextTab(1, "End", 4), 3);
  assert.equal(nextTab(2, "x", 4), 2);
});
