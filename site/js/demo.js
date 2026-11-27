// Live demo: one device appears every 520 ms. The rows and radar blips are in the HTML (so the page
// reads in full without JavaScript and under reduced motion); this module only reveals them in turn.
import { DEMO_DEVICES } from "./content.js";

export function demoFrame(elapsedMs, devices) {
  const n = devices.length;
  const shown = Math.max(0, Math.min(n, Math.floor(elapsedMs / 520)));
  const done = shown >= n;
  const fresh = devices.filter((d) => d.isNew).length;
  return { shown, done, headline: done ? `${n} devices found · ${fresh} new` : `Scanning… ${shown} found` };
}

export function init(root = document) {
  const box = root.querySelector("[data-demo]");
  if (!box || !("IntersectionObserver" in window)) return;
  const rows = [...box.querySelectorAll("[data-row]")];
  const blips = [...box.querySelectorAll("[data-blip]")];
  const head = box.querySelector("[data-dhead]");
  const say = box.querySelector("[data-dsay]"); // the only live region: told at start and at the end
  const bar = box.querySelector("[data-dbar]");
  const btn = box.querySelector("button");
  const calm = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  let timer = 0;
  let t0 = 0;
  let shownNow = -1;

  function render(f) {
    if (f.shown === shownNow) return;
    shownNow = f.shown;
    rows.forEach((r, i) => (r.hidden = i >= f.shown));
    blips.forEach((b, i) => b.classList.toggle("lit", i < f.shown));
    head.textContent = f.headline;
    bar.style.width = (f.shown / DEMO_DEVICES.length) * 100 + "%";
  }
  function finish() {
    clearInterval(timer);
    timer = 0;
    box.classList.remove("scanning");
    btn.textContent = "Run demo scan";
    say.textContent = head.textContent;
  }
  function run() {
    if (timer || calm) return;
    box.classList.add("scanning");
    btn.textContent = "Scanning…";
    say.textContent = "Scanning…";
    shownNow = -1;
    t0 = performance.now();
    render(demoFrame(0, DEMO_DEVICES));
    timer = setInterval(() => {
      const f = demoFrame(performance.now() - t0, DEMO_DEVICES);
      render(f);
      if (f.done) finish();
    }, 100);
  }

  btn.addEventListener("click", run);
  const io = new IntersectionObserver(
    (entries) => {
      if (!entries.some((e) => e.isIntersecting)) return;
      io.disconnect();
      run();
    },
    { threshold: 0.35 },
  );
  if (calm) btn.hidden = true; // nothing to replay: the finished scan is already shown
  else io.observe(box);
  return () => {
    io.disconnect();
    clearInterval(timer);
    btn.removeEventListener("click", run);
    render(demoFrame(1e9, DEMO_DEVICES));
    box.classList.remove("scanning");
    btn.textContent = "Run demo scan";
  };
}
