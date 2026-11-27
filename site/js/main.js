// Registry: each section module exports init(). Later tasks add an import line here.
// An init may return a teardown function; they are kept here so a section can be stopped.
import { init as initNav } from "./nav.js";
import { init as initHero } from "./hero.js";

const inits = [initNav, initHero];
export const teardowns = [];

function start() {
  for (const init of inits) {
    try {
      const stop = init();
      if (typeof stop === "function") teardowns.push(stop);
    } catch (err) {
      console.warn("section failed to start", err);
    }
  }
}

if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start);
else start();
