// Audience tabs. All four panels are in the HTML and all show without JavaScript; this module
// reveals the tab row and shows one panel at a time.
export function nextTab(index, key, count) {
  if (key === "ArrowRight") return (index + 1) % count;
  if (key === "ArrowLeft") return (index - 1 + count) % count;
  if (key === "Home") return 0;
  if (key === "End") return count - 1;
  return index;
}

export function init(root = document) {
  const list = root.querySelector("[data-tabs]");
  if (!list) return;
  const tabs = [...list.querySelectorAll('[role="tab"]')];
  const panels = tabs.map((t) => document.getElementById(t.getAttribute("aria-controls")));
  if (!tabs.length || panels.some((p) => !p)) return;

  function select(i, focus) {
    tabs.forEach((t, j) => {
      t.setAttribute("aria-selected", String(j === i));
      t.tabIndex = j === i ? 0 : -1;
      panels[j].hidden = j !== i;
    });
    if (focus) tabs[i].focus();
  }
  tabs.forEach((t, i) => {
    t.addEventListener("click", () => select(i, false));
    t.addEventListener("keydown", (e) => {
      if (e.ctrlKey || e.altKey || e.metaKey || e.shiftKey) return; // leave browser shortcuts alone
      const j = nextTab(i, e.key, tabs.length);
      if (j === i && !["Home", "End", "ArrowLeft", "ArrowRight"].includes(e.key)) return;
      e.preventDefault();
      select(j, true);
    });
  });
  list.hidden = false;
  select(0, false);
}
