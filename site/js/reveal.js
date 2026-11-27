// Scroll reveal: content is visible by default. Only when this module runs, motion is allowed and
// IntersectionObserver exists does it arm the hidden state, then adds .in as elements scroll in.
export function init(root = document) {
  const els = [...root.querySelectorAll(".rv")];
  if (!els.length) return;
  const calm = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  if (calm || !("IntersectionObserver" in window)) {
    els.forEach((el) => el.classList.add("in"));
    return;
  }
  document.documentElement.classList.add("rv-armed");
  const io = new IntersectionObserver(
    (entries) => {
      for (const e of entries) {
        if (!e.isIntersecting) continue;
        e.target.classList.add("in");
        io.unobserve(e.target);
      }
    },
    { rootMargin: "0px 0px -8% 0px" },
  );
  els.forEach((el) => io.observe(el));
  return () => {
    io.disconnect();
    document.documentElement.classList.remove("rv-armed");
  };
}
