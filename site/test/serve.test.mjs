import { test, before, after } from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import http from "node:http";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("../scripts/serve.mjs", import.meta.url));
const PORT = 47861;
let child;

function get(path) {
  return new Promise((resolve, reject) => {
    // http.request keeps the raw path, so ".." is not normalised away client-side.
    const req = http.request({ host: "127.0.0.1", port: PORT, path, method: "GET" }, (res) => {
      res.resume();
      res.on("end", () => resolve(res));
    });
    req.on("error", reject);
    req.end();
  });
}

before(async () => {
  child = spawn(process.execPath, [script, "--port", String(PORT), "--base", "/net-lantern/"], {
    stdio: ["ignore", "pipe", "inherit"],
  });
  await new Promise((resolve, reject) => {
    child.on("error", reject);
    child.on("exit", (c) => reject(new Error(`server exited early (${c})`)));
    child.stdout.on("data", (d) => {
      if (String(d).includes("listening")) resolve();
    });
  });
});

after(() => child && child.kill());

test("serves_index_under_the_base", async () => {
  const res = await get("/net-lantern/");
  assert.equal(res.statusCode, 200);
  assert.match(res.headers["content-type"], /^text\/html/);
});

test("refuses_parent_paths", async () => {
  assert.equal((await get("/net-lantern/../package.json")).statusCode, 404);
  assert.equal((await get("/net-lantern/%2e%2e/package.json")).statusCode, 404);
});

test("unknown_files_are_404", async () => {
  assert.equal((await get("/net-lantern/nope.txt")).statusCode, 404);
  assert.equal((await get("/index.html")).statusCode, 404);
});
