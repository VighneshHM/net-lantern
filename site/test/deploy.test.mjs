import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const site = fileURLToPath(new URL("..", import.meta.url));
const repo = path.resolve(site, "..");

function walk(dir, rel = "") {
  const out = [];
  for (const e of fs.readdirSync(path.join(dir, rel), { withFileTypes: true })) {
    const r = rel ? `${rel}/${e.name}` : e.name;
    if (e.isDirectory()) out.push(...walk(dir, r));
    else out.push(r);
  }
  return out;
}

// The text of every run: step, so a check can look inside shell commands only.
function runBlocks(wf) {
  const lines = wf.split("\n");
  const out = [];
  for (let i = 0; i < lines.length; i++) {
    const m = lines[i].match(/^(\s*)(?:- )?run:\s*(.*)$/);
    if (!m) continue;
    out.push(m[2]);
    if (/^[|>]/.test(m[2])) {
      const indent = m[1].length;
      for (let j = i + 1; j < lines.length; j++) {
        const ind = lines[j].match(/^(\s*)/)[1].length;
        if (lines[j].trim() && ind <= indent) break;
        out.push(lines[j]);
      }
    }
  }
  return out.join("\n");
}

test("the_pages_files_exist", () => {
  for (const f of ["index.html", "404.html", "robots.txt", "img/og.png"]) {
    assert.ok(fs.existsSync(path.join(site, f)), `${f} is missing`);
  }
});

test("the_pages_copy_leaves_out_tests_and_scripts_and_nothing_else_leaks", () => {
  const wf = fs.readFileSync(path.join(repo, ".github/workflows/pages.yml"), "utf8");
  const runs = runBlocks(wf);
  assert.match(runs, /--exclude='?\/?test\/?'?/);
  assert.match(runs, /--exclude='?\/?scripts\/?'?/);
  assert.ok(!runs.includes("${{"), "no expression inside a run block");
  const shipped = walk(site).filter((f) => !f.startsWith("test/") && !f.startsWith("scripts/"));
  // Only pages, styles, scripts, images, fonts and robots.txt ship: no stray notes or editor files.
  assert.deepEqual(shipped.filter((f) => !/\.(html|css|js|svg|png|woff2|txt)$/.test(f)), []);
  assert.ok(shipped.includes("index.html"));
});
