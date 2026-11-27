// Facts strip: the final numbers are in the HTML. When motion is allowed the numbers start at 0
// and count up once the strip scrolls into view.
export function countValue(target, elapsedMs, durationMs = 1200) {
  if (elapsedMs >= durationMs) return target;
  if (elapsedMs <= 0) return 0;
  const t = elapsedMs / durationMs;
  return Math.round(target * (1 - Math.pow(1 - t, 3)));
}

export function init(root = document) {
  const els = [...root.querySelectorAll("[data-count]")];
  if (!els.length || !("IntersectionObserver" in window)) return;
  if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;

  const show = (el, v) => {
    el.textContent = v + (el.dataset.suffix || "");
  };
  const frames = new Map(); // one pending animation frame per element
  let stopped = false;
  els.forEach((el) => show(el, 0));

  function run(el) {
    const target = Number(el.dataset.count);
    const start = performance.now();
    const tick = (now) => {
      if (stopped) return;
      show(el, countValue(target, now - start));
      if (now - start < 1200) frames.set(el, requestAnimationFrame(tick));
      else frames.delete(el);
    };
    frames.set(el, requestAnimationFrame(tick));
  }

  const io = new IntersectionObserver((entries) => {
    for (const e of entries) {
      if (!e.isIntersecting) continue;
      io.unobserve(e.target);
      run(e.target);
    }
  });
  els.forEach((el) => io.observe(el));

  return () => {
    io.disconnect();
    stopped = true;
    frames.forEach((id) => cancelAnimationFrame(id));
    frames.clear();
    els.forEach((el) => show(el, Number(el.dataset.count)));
  };
}
