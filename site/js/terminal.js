// The hero terminal: types the command, fills a progress bar, prints the result, shows a new
// prompt, loops. termFrame() is pure; start() drives the DOM.

export const TERM_LOOP_MS = 8600;

const CMD = "netlantern --scan-once";
const TYPE_END = 1150;
const SCAN_A = 1500;
const SCAN_B = 3100;
const BLOCKS = 8;

export function termFrame(t) {
  const n = Math.floor(Math.min(1, t / TYPE_END) * CMD.length);
  let scan = "";
  if (t >= SCAN_A) {
    const p = Math.min(1, (t - SCAN_A) / (SCAN_B - SCAN_A));
    const filled = Math.round(p * BLOCKS);
    scan = `scanning 192.168.1.0/24 [${"█".repeat(filled)}${"░".repeat(BLOCKS - filled)}] ${Math.round(p * 100)}%`;
  }
  return {
    cmd: CMD.slice(0, n),
    scan,
    l1: t >= SCAN_B ? "✓ 14 devices · 2.8 s" : "",
    l2: t >= 3600 ? "+ 1 new device since your last scan" : "",
    typingCursor: t < TYPE_END + 300,
    prompt: t >= 3900,
  };
}

/**
 * Drives the terminal element. Its rows carry data-t="cmd|scan|l1|l2|cur|prompt". Cursors and
 * the prompt toggle visibility only, so the box never changes size. Under reduced motion it
 * shows the final frame and starts no timer. Returns a stop function.
 */
export function start(el, reduced) {
  const parts = {};
  for (const p of el.querySelectorAll("[data-t]")) parts[p.dataset.t] = p;
  let last = "";
  function show(f) {
    const key = JSON.stringify(f);
    if (key === last) return;
    last = key;
    for (const k of ["cmd", "scan", "l1", "l2"]) if (parts[k]) parts[k].textContent = f[k];
    if (parts.cur) parts.cur.style.visibility = f.typingCursor ? "visible" : "hidden";
    if (parts.prompt) parts.prompt.style.visibility = f.prompt ? "visible" : "hidden";
  }
  if (reduced) {
    show(termFrame(TERM_LOOP_MS - 1));
    return () => {};
  }
  // The 60 ms timer runs only while the terminal is on screen and the tab is visible.
  let on = true;
  let timer = 0;
  let io = null;
  const t0 = Date.now();
  const tick = () => show(termFrame((Date.now() - t0) % TERM_LOOP_MS));
  function sync() {
    const run = on && !document.hidden;
    if (run && !timer) {
      tick();
      timer = setInterval(tick, 60);
    } else if (!run && timer) {
      clearInterval(timer);
      timer = 0;
    }
  }
  if ("IntersectionObserver" in window) {
    io = new IntersectionObserver((entries) => {
      on = entries[0].isIntersecting;
      sync();
    });
    io.observe(el);
  }
  document.addEventListener("visibilitychange", sync);
  show(termFrame(0));
  sync();
  return () => {
    clearInterval(timer);
    timer = 0;
    if (io) io.disconnect();
    document.removeEventListener("visibilitychange", sync);
  };
}
