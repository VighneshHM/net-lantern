import { test } from "node:test";
import assert from "node:assert/strict";
import { BANNED, findBannedClaims } from "./claims.mjs";

test("flags_the_mockups_false_deep_scan_sentence", () => {
  assert.ok(findBannedClaims("Deep scan needs admin rights.".toLowerCase()).includes("deep scan needs admin"));
  assert.ok(findBannedClaims("the quick scan needs admin rights.").includes("scan needs admin rights."));
});

test("allows_the_true_admin_sentences", () => {
  assert.deepEqual(findBannedClaims("Neither needs admin rights.".toLowerCase()), []);
  assert.deepEqual(findBannedClaims("About 5 MB, no admin rights needed.".toLowerCase()), []);
});

test("flags_every_other_banned_phrase", () => {
  for (const phrase of BANNED) assert.deepEqual(findBannedClaims(`x ${phrase} y`), [phrase]);
  for (const p of ["open source", "requires admin", "needs admin rights to", "raw packets", "packet driver", "traceroute", "open the dashboard", "snmp", "phone app", "scan --quick"]) {
    assert.ok(BANNED.includes(p), p);
  }
});
