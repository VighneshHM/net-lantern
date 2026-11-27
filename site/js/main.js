// Registry: each section module exports init(). Later tasks add an import line here.
import { init as initNav } from "./nav.js";

const inits = [initNav];

function start() {
  for (const init of inits) {
    try {
      init();
    } catch (err) {
      console.warn("section failed to start", err);
    }
  }
}

if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start);
else start();
