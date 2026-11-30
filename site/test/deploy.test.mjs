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
  const lines = wf.split(/\r?\n/);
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

// js-yaml is a dependency of the UI's tooling; it is imported from there by a relative path.
const yaml = (await import(new URL("../../ui/node_modules/js-yaml/dist/js-yaml.mjs", import.meta.url))).default;

test("the_pages_workflow_has_the_agreed_triggers_permissions_and_checkout", () => {
  const wf = yaml.load(fs.readFileSync(path.join(repo, ".github/workflows/pages.yml"), "utf8"));
  assert.deepEqual(wf.on.push.branches, ["main"]);
  assert.deepEqual(wf.on.push.paths, ["site/**", ".github/workflows/pages.yml"]);
  assert.ok("workflow_dispatch" in wf.on);
  assert.deepEqual(wf.permissions, { contents: "read", pages: "write", "id-token": "write" });
  assert.equal(wf.concurrency.group, "pages");
  const checkout = wf.jobs.build.steps.find((s) => String(s.uses).startsWith("actions/checkout@"));
  assert.equal(checkout.with["persist-credentials"], false);
  assert.equal(wf.jobs.deploy.environment.name, "github-pages");
});

test("the_page_copy_has_no_exclamation_marks", () => {
  const html = fs.readFileSync(path.join(site, "index.html"), "utf8");
  const text = html
    .replace(/<!--[\s\S]*?-->/g, "")
    .replace(/<(script|style)[\s\S]*?<\/\1>/g, "")
    .replace(/<[^>]*>/g, " ");
  assert.ok(!text.includes("!"), "an exclamation mark is in the page text");
});

test("the_run_block_reader_gives_the_same_answer_for_crlf_and_lf", () => {
  const lf = fs.readFileSync(path.join(repo, ".github/workflows/pages.yml"), "utf8").replace(/\r\n/g, "\n");
  const crlf = lf.replace(/\n/g, "\r\n");
  assert.ok(runBlocks(lf).includes("rsync"));
  assert.equal(runBlocks(crlf), runBlocks(lf));
  assert.match(runBlocks(crlf), /--exclude='?\/?test\/?'?/);
});
