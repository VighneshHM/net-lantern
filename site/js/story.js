// Scan story: on wide screens the stage follows the scroll through a tall section; stacked
// (narrow, reduced motion, no JavaScript) every step and stage is simply shown in order.
import { STORY_STEPS } from "./content.js";

export function stepFor(progress) {
  return Math.max(0, Math.min(STORY_STEPS.length - 1, Math.floor(progress * STORY_STEPS.length)));
}

export function init(root = document) {
  const sec = root.querySelector("[data-story]");
  if (!sec) return;
  const steps = [...sec.querySelectorAll(".sstep")];
  const panes = [...sec.querySelectorAll(".pane")];
  const cells = [...sec.querySelectorAll(".cell")];
  const found = sec.querySelector("[data-sfound]");
  const label = sec.querySelector("[data-sfound-l]");
  const wide = window.matchMedia("(min-width: 760px) and (min-height: 600px)");
  const calm = window.matchMedia("(prefers-reduced-motion: reduce)");
  let raf = 0;
  let lastLit = -1;

  function light(lit) {
    if (lit === lastLit) return;
    lastLit = lit;
    cells.forEach((c, i) => c.classList.toggle("on", i < lit));
    const n = cells.filter((c, i) => i < lit && c.classList.contains("hot")).length;
    found.textContent = n;
    label.textContent = n === 1 ? "device answered" : "devices answered";
  }

  function paint() {
    raf = 0;
    const r = sec.getBoundingClientRect();
    const total = r.height - window.innerHeight;
    const p = total > 0 ? Math.max(0, Math.min(1, -r.top / total)) : 0;
    const s = stepFor(p);
    const local = p * 4 - s;
    steps.forEach((el, i) => {
      el.classList.toggle("on", i === s);
      if (i === s) el.setAttribute("aria-current", "step");
      else el.removeAttribute("aria-current");
      el.querySelector(".sbar i").style.width = (i < s ? 100 : i === s ? Math.round(local * 100) : 0) + "%";
    });
    panes.forEach((el, i) => (el.hidden = i !== s));
    light(s > 0 ? 64 : Math.floor(local * 64));
  }
  const queue = () => raf || (raf = requestAnimationFrame(paint));

  let live = false;
  function sync() {
    const want = wide.matches && !calm.matches;
    if (want === live) return;
    live = want;
    sec.classList.toggle("story-on", want);
    if (want) {
      window.addEventListener("scroll", queue, { passive: true });
      window.addEventListener("resize", queue);
      paint();
    } else {
      window.removeEventListener("scroll", queue);
      window.removeEventListener("resize", queue);
      cancelAnimationFrame(raf);
      raf = 0;
      panes.forEach((el) => (el.hidden = false));
      light(64);
    }
  }
  wide.addEventListener("change", sync);
  calm.addEventListener("change", sync);
  sync();

  return () => {
    wide.removeEventListener("change", sync);
    calm.removeEventListener("change", sync);
    window.removeEventListener("scroll", queue);
    window.removeEventListener("resize", queue);
    cancelAnimationFrame(raf);
    sec.classList.remove("story-on");
    panes.forEach((el) => (el.hidden = false));
    light(64);
  };
}
