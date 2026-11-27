import test from "node:test";
import assert from "node:assert/strict";
import { termFrame, TERM_LOOP_MS } from "../js/terminal.js";

const CMD = "netlantern --scan-once";

test("types_the_command_then_scans_then_prints", () => {
  assert.equal(TERM_LOOP_MS, 8600);

  const f0 = termFrame(0);
  assert.deepEqual(f0, { cmd: "", scan: "", l1: "", l2: "", typingCursor: true, prompt: false });

  const f600 = termFrame(600);
  assert.equal(f600.cmd, CMD.slice(0, Math.floor((600 / 1150) * CMD.length)));
  assert.ok(f600.cmd.length > 0 && f600.cmd.length < CMD.length);
  assert.equal(f600.scan, "");
  assert.equal(f600.typingCursor, true);

  const f1200 = termFrame(1200);
  assert.equal(f1200.cmd, CMD);
  assert.equal(f1200.typingCursor, true);
  assert.equal(f1200.scan, "");

  const f2300 = termFrame(2300);
  assert.equal(f2300.scan, "scanning 192.168.1.0/24 [████░░░░] 50%");
  assert.equal(f2300.typingCursor, false);
  assert.equal(f2300.l1, "");

  const f3200 = termFrame(3200);
  assert.equal(f3200.scan, "scanning 192.168.1.0/24 [████████] 100%");
  assert.equal(f3200.l1, "✓ 14 devices · 2.8 s");
  assert.equal(f3200.l2, "");
  assert.equal(f3200.prompt, false);

  const f3700 = termFrame(3700);
  assert.equal(f3700.l2, "+ 1 new device since your last scan");
  assert.equal(f3700.prompt, false);

  const f4000 = termFrame(4000);
  assert.equal(f4000.prompt, true);
});

test("the_bar_has_8_blocks", () => {
  for (const t of [1500, 1900, 2300, 2700, 3100, 5000]) {
    const bar = termFrame(t).scan.match(/\[(.*)\]/)[1];
    assert.equal([...bar].length, 8);
    assert.match(bar, /^█*░*$/);
  }
  assert.equal(termFrame(1500).scan, "scanning 192.168.1.0/24 [░░░░░░░░] 0%");
});

test("the_final_frame_is_complete", () => {
  assert.deepEqual(termFrame(TERM_LOOP_MS - 1), {
    cmd: CMD,
    scan: "scanning 192.168.1.0/24 [████████] 100%",
    l1: "✓ 14 devices · 2.8 s",
    l2: "+ 1 new device since your last scan",
    typingCursor: false,
    prompt: true,
  });
  assert.deepEqual(termFrame(99999), termFrame(TERM_LOOP_MS - 1));
});
