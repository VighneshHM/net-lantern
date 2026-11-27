// Static server for the landing site, no dependencies.
// Usage: node site/scripts/serve.mjs [--port 47860] [--base /]
// Serves site/ under --base (GitHub Pages serves it under /net-lantern/), 404 elsewhere.
import http from "node:http";
import { readFile, stat } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".webp": "image/webp",
  ".ico": "image/x-icon",
  ".woff2": "font/woff2",
  ".txt": "text/plain; charset=utf-8",
  ".xml": "application/xml; charset=utf-8",
};

function arg(name, fallback) {
  const i = process.argv.indexOf(`--${name}`);
  return i !== -1 && process.argv[i + 1] ? process.argv[i + 1] : fallback;
}

const port = Number(arg("port", "47860"));
let base = arg("base", "/");
if (!base.startsWith("/")) base = `/${base}`;
if (!base.endsWith("/")) base += "/";

function send(res, status, body, type = "text/plain; charset=utf-8") {
  res.writeHead(status, { "content-type": type, "cache-control": "no-store" });
  res.end(body);
}

const server = http.createServer(async (req, res) => {
  if (req.method !== "GET" && req.method !== "HEAD") return send(res, 405, "method not allowed");
  try {
    const rawPath = (req.url || "/").split("?")[0].split("#")[0];
    let pathname;
    try {
      pathname = decodeURIComponent(rawPath);
    } catch {
      return send(res, 404, "not found");
    }
    if (pathname.includes("\0") || pathname.includes("\\")) return send(res, 404, "not found");
    if (pathname.split("/").includes("..") || rawPath.split("/").some((s) => s.toLowerCase().includes("%2e%2e"))) {
      return send(res, 404, "not found");
    }
    if (!pathname.startsWith(base)) return send(res, 404, "not found");

    let rel = pathname.slice(base.length);
    if (rel === "" || rel.endsWith("/")) rel += "index.html";
    const file = path.resolve(ROOT, rel);
    if (file !== ROOT && !file.startsWith(ROOT + path.sep)) return send(res, 404, "not found");
    const info = await stat(file).catch(() => null);
    if (!info || !info.isFile()) return send(res, 404, "not found");
    const body = await readFile(file);
    send(res, 200, req.method === "HEAD" ? "" : body, TYPES[path.extname(file).toLowerCase()] || "application/octet-stream");
  } catch {
    send(res, 500, "server error");
  }
});

server.listen(port, "127.0.0.1", () => {
  console.log(`listening on http://127.0.0.1:${port}${base}`);
});
