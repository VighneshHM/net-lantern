import test from "node:test";
import assert from "node:assert/strict";
import { traceFrame } from "../js/diagnose.js";

const END = 5000;

test("dns_case_stops_at_dns", () => {
  const f = traceFrame("dns", END);
  assert.deepEqual(f.states, ["ok", "ok", "ok", "fail", "skip"]);
  assert.equal(f.done, true);
  assert.equal(f.current, null);
  assert.equal(traceFrame("dns", 4 * 430).done, true); // layer 5 is never traced
  assert.equal(traceFrame("dns", 4 * 430 - 1).done, false);
});

test("provider_case_stops_at_internet", () => {
  assert.deepEqual(traceFrame("provider", END).states, ["ok", "ok", "fail", "skip", "skip"]);
  assert.equal(traceFrame("provider", 3 * 430).done, true);
});

test("slow_case_never_fails", () => {
  assert.deepEqual(traceFrame("slow", END).states, ["warn", "ok", "ok", "ok", "ok"]);
  for (let t = 0; t < 3000; t += 50) assert.ok(!traceFrame("slow", t).states.includes("fail"));
  assert.equal(traceFrame("slow", 5 * 430).done, true);
});

test("states_before_current_are_final_and_after_are_waiting", () => {
  const f = traceFrame("dns", 2 * 430 + 10);
  assert.equal(f.current, 2);
  assert.equal(f.done, false);
  assert.deepEqual(f.states, ["ok", "ok", "check", "wait", "wait"]);
  const first = traceFrame("provider", 0);
  assert.equal(first.current, 0);
  assert.deepEqual(first.states, ["check", "wait", "wait", "wait", "wait"]);
  assert.equal(traceFrame("slow", 429).current, 0);
  assert.equal(traceFrame("slow", 430).current, 1);
});

test("unknown_case_throws", () => {
  assert.throws(() => traceFrame("nope", 0), /unknown case/);
});
