// Diagnosis trace: one layer every 430 ms, stopping at the first failure. The page holds the
// `dns` case's final state and all three verdicts; this module replays the trace and swaps them.
import { DIAG_CASES } from "./content.js";

const LOOK = {
  ok: ["s-up", "Pass"],
  warn: ["s-warn", "Slow"],
  fail: ["s-down", "Failed"],
  skip: ["idle", "Not checked"],
  check: ["s-new", "Tracing"],
  wait: ["idle", "Waiting"],
};
const stopOf = (states) => states.indexOf("fail") + 1 || states.length;

export function traceFrame(caseId, elapsedMs) {
  const final = DIAG_CASES[caseId];
  if (!final) throw new Error(`unknown case: ${caseId}`);
  const step = Math.max(0, Math.floor(elapsedMs / 430));
  if (step >= stopOf(final)) return { states: [...final], current: null, done: true };
  const states = final.map((s, i) => (i < step ? s : i === step ? "check" : "wait"));
  return { states, current: step, done: false };
}

export function init(root = document) {
  const box = root.querySelector("[data-diag]");
  if (!box || !("IntersectionObserver" in window)) return;
  const layers = [...box.querySelectorAll("[data-layer]")];
  const chips = [...box.querySelectorAll("[data-case]")].filter((c) => c.tagName === "BUTTON");
  const verdicts = [...box.querySelectorAll("[data-verdict]")];
  const packet = box.querySelector("[data-packet]");
  const say = box.querySelector("[data-dsay]"); // the only live region: the verdict, once the trace ends
  const calm = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  let id = "dns";
  let timer = 0;
  let key = "";

  function render(f) {
    const k = f.states.join();
    if (k === key) return;
    key = k;
    f.states.forEach((s, i) => {
      layers[i].dataset.s = s;
      const pill = layers[i].querySelector(".pill");
      pill.className = "pill " + LOOK[s][0];
      pill.lastElementChild.textContent = LOOK[s][1];
    });
    const stop = f.done ? stopOf(f.states) : f.current + 1;
    packet.style.left = ((stop - 0.5) / f.states.length) * 100 + "%";
    packet.dataset.s = !f.done ? "check" : f.states.includes("fail") ? "fail" : f.states.includes("warn") ? "warn" : "ok";
    verdicts.forEach((v) => (v.hidden = v.dataset.verdict !== (f.done ? id : "tracing")));
    if (f.done) say.textContent = box.querySelector(`[data-verdict="${id}"] strong`).textContent;
  }
  function run(next) {
    clearInterval(timer);
    timer = 0;
    id = next;
    chips.forEach((c) => c.setAttribute("aria-pressed", String(c.dataset.case === id)));
    key = "";
    if (calm) return render(traceFrame(id, Infinity));
    const t0 = performance.now();
    say.textContent = "Tracing the path…";
    render(traceFrame(id, 0));
    timer = setInterval(() => {
      const f = traceFrame(id, performance.now() - t0);
      render(f);
      if (f.done) {
        clearInterval(timer);
        timer = 0;
      }
    }, 100);
  }

  chips.forEach((c) => c.addEventListener("click", () => run(c.dataset.case)));
  const io = new IntersectionObserver(
    (entries) => {
      if (!entries.some((e) => e.isIntersecting)) return;
      io.disconnect();
      run(id);
    },
    { threshold: 0.35 },
  );
  if (!calm) io.observe(box);
  return () => {
    io.disconnect();
    clearInterval(timer);
    key = "";
    render(traceFrame(id, Infinity));
  };
}
