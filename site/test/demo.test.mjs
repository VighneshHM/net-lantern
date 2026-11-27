import test from "node:test";
import assert from "node:assert/strict";
import { demoFrame } from "../js/demo.js";
import { DEMO_DEVICES } from "../js/content.js";

test("one_device_per_520_ms", () => {
  assert.equal(demoFrame(0, DEMO_DEVICES).shown, 0);
  assert.equal(demoFrame(519, DEMO_DEVICES).shown, 0);
  assert.equal(demoFrame(520, DEMO_DEVICES).shown, 1);
  assert.equal(demoFrame(1040, DEMO_DEVICES).shown, 2);
  assert.equal(demoFrame(1560, DEMO_DEVICES).headline, "Scanning… 3 found");
  assert.equal(demoFrame(3119, DEMO_DEVICES).done, false);
  assert.equal(demoFrame(-5, DEMO_DEVICES).shown, 0);
});

test("done_after_the_last_device_with_the_final_headline", () => {
  const f = demoFrame(6 * 520, DEMO_DEVICES);
  assert.deepEqual(f, { shown: 6, done: true, headline: "6 devices found · 1 new" });
  assert.equal(demoFrame(60000, DEMO_DEVICES).shown, 6);
});
