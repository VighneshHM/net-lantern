import test from "node:test";
import assert from "node:assert/strict";
import { stepFor } from "../js/story.js";

test("progress_maps_to_four_steps", () => {
  assert.equal(stepFor(0), 0);
  assert.equal(stepFor(0.24), 0);
  assert.equal(stepFor(0.25), 1);
  assert.equal(stepFor(0.5), 2);
  assert.equal(stepFor(0.99), 3);
  assert.equal(stepFor(1), 3);
  assert.equal(stepFor(-0.1), 0);
});
