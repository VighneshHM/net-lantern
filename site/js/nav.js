// Header behaviour: solid after 16 px of scroll, scroll-progress bar, one sliding underline
// under the link row, scroll-spy, and a menu button on narrow screens.

// Sections that have no nav link keep the previous link lit, so the underline never
// disappears between two links. Only the hero ("top") and the problem ("compare") clear it.
const HOLDS = new Set(["story", "how", "audience"]);
const CLEARS = new Set(["top", "compare"]);

export function init() {
  const hdr = document.querySelector("[data-hdr]");
  const row = document.querySelector("[data-nav]");
  const ind = document.querySelector("[data-ind]");
  const bar = document.querySelector("[data-progress]");
  const menu = document.querySelector("[data-menu]");
  if (!hdr || !row || !ind) return;

  const links = [...row.querySelectorAll("a[data-key]")];
  const byKey = new Map(links.map((a) => [a.dataset.key, a]));
  let active = null; // scroll-spy key
  let hover = null; // hovered or focused key
  let leaveTimer = 0;
  let measures = {};
  let last = null; // last measured target, kept so the bar fades out in place

  function measure() {
    const m = {};
    for (const [key, el] of byKey) {
      if (!el.offsetWidth) continue;
      // The underline sits under the label (inside the padding), 8 px above the link's
      // bottom edge, on whichever line of a wrapped row the link is on.
      const cs = getComputedStyle(el);
      const pl = parseFloat(cs.paddingLeft) || 0;
      const pr = parseFloat(cs.paddingRight) || 0;
      m[key] = {
        x: el.offsetLeft + pl,
        y: el.offsetTop + el.offsetHeight - 8 - ind.offsetHeight,
        w: el.offsetWidth - pl - pr,
      };
    }
    measures = m;
    render();
  }

  function render() {
    const target = hover || (byKey.has(active) ? active : null);
    for (const [key, el] of byKey) el.classList.toggle("on", key === active);
    if (target && measures[target]) {
      last = measures[target];
      ind.style.width = `${last.w}px`;
      ind.style.transform = `translate(${last.x}px, ${last.y}px)`;
      ind.style.opacity = "1";
    } else {
      if (last) {
        ind.style.width = `${last.w}px`;
        ind.style.transform = `translate(${last.x}px, ${last.y}px)`;
      }
      ind.style.opacity = "0";
    }
  }

  function setHover(key) {
    clearTimeout(leaveTimer);
    if (hover !== key) {
      hover = key;
      render();
    }
  }
  function clearHover() {
    clearTimeout(leaveTimer);
    leaveTimer = setTimeout(() => {
      hover = null;
      render();
    }, 80);
  }
  for (const [key, el] of byKey) {
    el.addEventListener("mouseenter", () => setHover(key));
    el.addEventListener("mouseleave", () => {
      // Keep the underline on a link that has keyboard focus. A mouse click also focuses the
      // link, but not :focus-visible, so the scroll-spy takes over again once the pointer leaves.
      if (!el.matches(":focus-visible")) clearHover();
    });
    el.addEventListener("focus", () => setHover(key));
    el.addEventListener("blur", clearHover);
    el.addEventListener("click", () => closeMenu());
  }

  // Scroll-spy. Works under reduced motion too.
  if ("IntersectionObserver" in window) {
    const io = new IntersectionObserver(
      (entries) => {
        for (const e of entries) {
          if (!e.isIntersecting) continue;
          const sec = e.target.getAttribute("data-sec");
          if (HOLDS.has(sec)) continue;
          if (byKey.has(sec) || CLEARS.has(sec)) {
            active = byKey.has(sec) ? sec : null;
            render();
          }
        }
      },
      { rootMargin: "-45% 0px -50% 0px" },
    );
    const observe = () => document.querySelectorAll("[data-sec]").forEach((el) => io.observe(el));
    observe();
  }

  // Scroll: header turns solid, progress bar grows.
  let raf = 0;
  function applyScroll() {
    raf = 0;
    const doc = document.documentElement;
    const y = window.scrollY || doc.scrollTop || 0;
    const max = Math.max(1, doc.scrollHeight - window.innerHeight);
    if (bar) bar.style.width = `${(Math.min(1, y / max) * 100).toFixed(2)}%`;
    hdr.classList.toggle("scrolled", y > 16);
  }
  window.addEventListener(
    "scroll",
    () => {
      if (!raf) raf = requestAnimationFrame(applyScroll);
    },
    { passive: true },
  );
  applyScroll();

  // Menu button (under 760 px, max-width 759.98px, the CSS hides the links until it is opened).
  function closeMenu() {
    hdr.classList.remove("open");
    if (menu) menu.setAttribute("aria-expanded", "false");
  }
  if (menu) {
    menu.addEventListener("click", () => {
      const open = hdr.classList.toggle("open");
      menu.setAttribute("aria-expanded", String(open));
    });
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && hdr.classList.contains("open")) {
        closeMenu();
        menu.focus();
      }
    });
  }

  window.addEventListener("resize", measure);
  if (document.fonts && document.fonts.ready) document.fonts.ready.then(measure);
  measure();
}
