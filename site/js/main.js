// Registry: each section module exports init(). Later tasks add an import line here.
// An init may return a teardown function; they are kept here so a section can be stopped.
import { init as initNav } from "./nav.js";
import { init as initHero } from "./hero.js";
import { init as initReveal } from "./reveal.js";
import { init as initCountup } from "./countup.js";
import { init as initAudience } from "./audience.js";
import { init as initStory } from "./story.js";
import { init as initDemo } from "./demo.js";
import { init as initDiagnose } from "./diagnose.js";

const inits = [initNav, initHero, initReveal, initCountup, initAudience, initStory, initDemo, initDiagnose];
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
