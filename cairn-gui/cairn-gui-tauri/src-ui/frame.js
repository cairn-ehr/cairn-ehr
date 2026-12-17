// The window's frame (design 2026-12-16-window-frame-design.md §5, §7): which tab of the tab
// pane is showing, and the rail. It decides nothing clinical and reads nothing from the node.
//
// - The tabs follow the WAI-ARIA tabs pattern: a click or an arrow key selects a tab, and every
//   other panel is hidden with `hidden` (it stays in the document, so the scripts that draw into
//   it keep working while it is not showing).
// - `revealInTab` is the one way an act moves focus into another tab: that tab opens first, or the
//   focus would land on a hidden element (link.js, unlink.js, med_list_delabel.js, person_menu.js,
//   funnel.js, leave_chart.js, whos_here.js, dashboard.js and dash_meds.js call it).
// - The chart open/close rule: a chart opens on the chart tab last chosen; its close always shows
//   "Open chart for patient…". Whether a chart is open is `#chart-view`'s `hidden`, set by the
//   scripts that open and close it (funnel.js, leave_chart.js); this file only watches it.
// - The two splitters (WAI-ARIA window splitters): the dashboard's height and the note/tabs
//   divide, dragged or moved by keys. They and the chart tab last chosen are the remembered layout
//   (§8): one per terminal, three numbers in browser storage and nothing that names a person, so a
//   shared terminal keeps no record of who used it. A stored value that is unreadable or out of
//   range is the default, never an error.
// - F6 and Shift+F6 move focus from region to region (§7).
//
// Reads main.js's `el`. Loads after main.js and before funnel.js, whose boot can open a chart.
"use strict";

/** The tabs shown only while a chart is open, by `data-tab` (the manifest's `TabId`s). */
const CHART_TABS = ["medications", "past-notes", "allergies", "demographics"];

/** The browser-storage key of the remembered layout: the one key this window stores. */
const LAYOUT_KEY = "cairn.frame.layout";

/** The layout before anything is remembered (design §8), in percentages. */
const LAYOUT_DEFAULTS = { dash: 25, split: 50, tab: "medications" };

/** What may be chosen and remembered on any window (design §8), in percentages. */
const LAYOUT_LIMITS = { dash: [0, 50], split: [20, 80] };

/** `value` held to `[low, high]`. Pure. */
function clampPercent(value, [low, high]) {
  return Math.min(Math.max(value, low), high);
}

/**
 * The remembered layout, each value checked: `dash` 0–50 and `split` 20–80 (finite numbers),
 * `tab` a chart tab; any other value, and storage that is empty, unreadable or refused, gives
 * the default. Never throws: a broken store must never break the window.
 */
function readLayout() {
  let stored = null;
  try {
    stored = JSON.parse(localStorage.getItem(LAYOUT_KEY));
  } catch (failure) {
    stored = null; // refused by the browser, or not JSON: the defaults
  }
  const saved = stored && typeof stored === "object" ? stored : {};
  const within = (value, low, high) => Number.isFinite(value) && value >= low && value <= high;
  return {
    dash: within(saved.dash, ...LAYOUT_LIMITS.dash) ? saved.dash : LAYOUT_DEFAULTS.dash,
    split: within(saved.split, ...LAYOUT_LIMITS.split) ? saved.split : LAYOUT_DEFAULTS.split,
    tab: CHART_TABS.includes(saved.tab) ? saved.tab : LAYOUT_DEFAULTS.tab,
  };
}

/**
 * The window's layout as CHOSEN: the dashboard's height and the note/tabs divide (percentages,
 * within `LAYOUT_LIMITS`), and `tab`, the chart tab a chart opens on — the last one chosen. Only
 * a splitter or a tab changes it; what this window can show of it is `layoutShown`.
 */
const layout = readLayout();

/** The two sizes as `applyLayout` last showed them: the chosen ones, held to this window. */
const layoutShown = { dash: layout.dash, split: layout.split };

/** Remember the layout for the next start. A browser that refuses keeps it for this session. */
function saveLayout() {
  try {
    localStorage.setItem(LAYOUT_KEY, JSON.stringify({ dash: layout.dash, split: layout.split, tab: layout.tab }));
  } catch (failure) {
    // Nothing to say: the window works the same, it only forgets the layout when it closes.
  }
}

/**
 * The dashboard's lowest height, in whole percent of the workspace, rounded up: its tallest
 * pinned head and its own bottom border. The name, the kind band and the allergy strip are the
 * wrong-chart affordance (design §2): no splitter position may squeeze them out of sight.
 */
function dashMinPercent() {
  const identity = el("identity");
  const heads = [...identity.querySelectorAll(".dash-head")].map((head) => head.offsetHeight);
  const need = Math.max(0, ...heads) + identity.offsetHeight - identity.clientHeight;
  const height = el("workspace").clientHeight;
  return height ? Math.ceil((100 * need) / height) : 0;
}

/**
 * Show the layout, held to this window: the sizes go to the workspace's `--dash` and `--split`,
 * and each splitter says its value and limits to assistive technology. Only `layoutShown` is held:
 * `layout` keeps what was chosen, so a tall-headed chart or a short window never changes the
 * next chart's dashboard, nor what is remembered.
 */
function applyLayout() {
  // Not a number (a drag over a workspace with no size): the default.
  for (const size of ["dash", "split"]) {
    if (!Number.isFinite(layout[size])) layout[size] = LAYOUT_DEFAULTS[size];
  }
  // On a window so short that the heads alone are taller than half of it, the heads win: the
  // ceiling rises to them rather than cutting off a name or a band. Even past 100%: on a window
  // shorter than the heads, the grid outgrows the workspace and the page scrolls, so nothing is
  // clipped and the bottom line is still reachable (a cap at 100 clipped the heads).
  const low = dashMinPercent();
  const high = Math.max(LAYOUT_LIMITS.dash[1], low);
  layoutShown.dash = clampPercent(layout.dash, [low, high]);
  layoutShown.split = clampPercent(layout.split, LAYOUT_LIMITS.split);
  const workspace = el("workspace");
  workspace.style.setProperty("--dash", layoutShown.dash + "%");
  workspace.style.setProperty("--split", layoutShown.split + "%");
  for (const [id, value, [min, max]] of [
    ["dash-splitter", layoutShown.dash, [low, high]],
    ["pane-splitter", layoutShown.split, LAYOUT_LIMITS.split],
  ]) {
    el(id).setAttribute("aria-valuemin", String(min));
    el(id).setAttribute("aria-valuemax", String(max));
    el(id).setAttribute("aria-valuenow", String(value));
  }
}

/** Each splitter: the layout value it moves, and its key that lessens it and the one that adds. */
const SPLITTERS = {
  "dash-splitter": { size: "dash", less: "ArrowUp", more: "ArrowDown" },
  "pane-splitter": { size: "split", less: "ArrowLeft", more: "ArrowRight" },
};

/**
 * A splitter's keys: an arrow moves it 2 points from where it is shown; Home and End go to its
 * limits. The result is chosen (held to `LAYOUT_LIMITS`), then shown as this window allows.
 */
function onSplitterKey(event) {
  const { size, less, more } = SPLITTERS[event.currentTarget.id];
  // Home and End ask for the impossible ends; the limits hold them.
  const now = layoutShown[size];
  const to = { [less]: now - 2, [more]: now + 2, Home: 0, End: 100 }[event.key];
  if (to === undefined) return;
  event.preventDefault();
  layout[size] = clampPercent(to, LAYOUT_LIMITS[size]);
  applyLayout();
  saveLayout();
}

/**
 * A drag: the pointer is captured on press, so the splitter follows it anywhere in the window,
 * and its value is the pointer's place within the workspace. The capture's loss ends the drag —
 * let go, cancelled (a touch the system took) or taken away — and saves where it was left.
 */
function onSplitterDrag(event) {
  const splitter = event.currentTarget;
  const { size } = SPLITTERS[splitter.id];
  if (event.type === "pointerdown") {
    splitter.setPointerCapture(event.pointerId);
    event.preventDefault(); // no text selected on the way, and focus stays where the typing is
  } else if (event.type === "lostpointercapture") {
    saveLayout();
  } else if (splitter.hasPointerCapture(event.pointerId)) {
    const box = el("workspace").getBoundingClientRect();
    const at =
      size === "dash"
        ? Math.round((100 * (event.clientY - box.top)) / box.height)
        : Math.round((100 * (event.clientX - box.left)) / box.width);
    layout[size] = clampPercent(at, LAYOUT_LIMITS[size]);
    applyLayout();
  }
}

/** Every tab button, in the order they are read. */
function tabButtons() {
  return [...el("tabs").querySelectorAll('[role="tab"]')];
}

/**
 * Select tab `name` (one of `CHART_TABS`, "open-chart" or "staff") and hide every other panel.
 * Any other name does nothing. Focus is not moved: a caller that wants it there moves it.
 */
function openTab(name) {
  if (!CHART_TABS.includes(name) && name !== "open-chart" && name !== "staff") return;
  for (const tab of tabButtons()) {
    const on = tab.dataset.tab === name;
    tab.setAttribute("aria-selected", String(on));
    tab.tabIndex = on ? 0 : -1; // Tab enters the tab list at the selected tab; arrows move within it
    el(tab.getAttribute("aria-controls")).hidden = !on;
  }
  if (CHART_TABS.includes(name)) {
    layout.tab = name;
    saveLayout();
  }
}

/**
 * Open the tab whose panel holds `node`, if that panel is hidden. Returns `node`, so a caller
 * chains `.focus()` or `.scrollIntoView()` onto it.
 */
function revealInTab(node) {
  const panel = node.closest('[role="tabpanel"]');
  if (panel && panel.hidden) openTab(el(panel.getAttribute("aria-labelledby")).dataset.tab);
  return node;
}

/** Whether a chart is open: what it has always meant, `#chart-view` is showing. */
function chartIsOpen() {
  return !el("chart-view").hidden;
}

/** Whether the open/close rule last saw a chart open; null before it first ran. */
let chartWasOpen = null;

/**
 * The chart open/close rule: with a chart open, Find another patient shows and the chart opens on
 * the chart tab last chosen; with none, Find another patient hides and "Open chart for patient…"
 * shows, whichever tab was showing (design §5.4). Only a change runs it: a close with no chart
 * open (a who's-here switch from the Staff tab) writes the same `hidden` again and moves no tab.
 *
 * This assumes the observer runs between a close and the next open. Today every reopen awaits
 * the node (an IPC) after the close, so it does. If a close and an open ever landed in one
 * microtask checkpoint, this would see "open" twice and skip the open: the new chart would open
 * on whichever tab the old one showed, not on the chart tab last chosen.
 */
function followChart() {
  const open = chartIsOpen();
  if (open === chartWasOpen) return;
  chartWasOpen = open;
  el("close-chart").hidden = !open;
  openTab(open ? layout.tab : "open-chart");
}

/**
 * Arrow keys between the tabs, wrapping; Home and End to the ends. A tab that is not displayed
 * (the chart's tabs with no chart open, the front door's with one) is skipped.
 */
function onTabKey(event) {
  const shown = tabButtons().filter((tab) => getComputedStyle(tab).display !== "none");
  const at = shown.indexOf(event.target);
  if (at < 0) return;
  const step = { ArrowRight: at + 1, ArrowLeft: at - 1, Home: 0, End: shown.length - 1 }[event.key];
  if (step === undefined) return;
  const next = shown[(step + shown.length) % shown.length];
  event.preventDefault();
  openTab(next.dataset.tab);
  next.focus();
}

/** Focusable elements, for F6 (those hidden, disabled or out of the Tab order are skipped). */
const FOCUSABLE = "button, input, select, textarea, summary, a[href], [tabindex]";

/**
 * F6 (`back`: Shift+F6): focus to the next region's first control, wrapping — the title bar, the
 * rail, then the dashboard and the note when a chart is open, then the tabs. A region with no
 * control showing is passed over. Nothing moves while `<main>` is inert: the who's-here picker or
 * the terminal lock has the keyboard, and F6 must not reach under it.
 */
function cycleRegion(back) {
  if (document.querySelector("main").inert) return;
  const ids = chartIsOpen()
    ? ["title-bar", "rail", "identity", "notes", "tab-pane"]
    : ["title-bar", "rail", "tab-pane"];
  const regions = ids.map(el);
  // The region focus is in, or the last one it is past (a splitter, the bottom line); -1 before all.
  const active = document.activeElement;
  let at = -1;
  for (let i = 0; i < regions.length; i++) {
    if (regions[i].compareDocumentPosition(active) & Node.DOCUMENT_POSITION_FOLLOWING) at = i;
  }
  if (at < 0 && back) at = 0; // so that Shift+F6 from before all goes to the last region
  for (let step = 1; step <= regions.length; step++) {
    const region = regions[(at + (back ? -step : step) + 2 * regions.length) % regions.length];
    const first = [...region.querySelectorAll(FOCUSABLE)].find(
      (node) => node.tabIndex >= 0 && !node.disabled && node.getClientRects().length > 0,
    );
    if (first) {
      first.focus();
      return;
    }
  }
}

el("tabs").addEventListener("click", (event) => {
  const tab = event.target.closest('[role="tab"]');
  if (tab) openTab(tab.dataset.tab);
});
el("tabs").addEventListener("keydown", onTabKey);
el("rail-staff").addEventListener("click", () => {
  openTab("staff");
  el("tab-staff").focus();
});
el("dash-allergies-all").addEventListener("click", () => {
  openTab("allergies");
  el("tab-allergies").focus();
});
for (const id of Object.keys(SPLITTERS)) {
  el(id).addEventListener("keydown", onSplitterKey);
  for (const type of ["pointerdown", "pointermove", "lostpointercapture"]) {
    el(id).addEventListener(type, onSplitterDrag);
  }
}
document.addEventListener("keydown", (event) => {
  if (event.key !== "F6") return;
  event.preventDefault();
  cycleRegion(event.shiftKey);
});
// The limits follow the window and the heads: a resize of the workspace, or a head that grew
// (a longer allergy strip, a band that wraps), clamps the dashboard again before it is painted.
const frameSizes = new ResizeObserver(applyLayout);
frameSizes.observe(el("workspace"));
for (const head of document.querySelectorAll(".dash-head")) frameSizes.observe(head);
applyLayout();
// Run after whichever script opened or closed the chart, so no script has to know about the tabs.
new MutationObserver(followChart).observe(el("chart-view"), { attributes: true, attributeFilter: ["hidden"] });
followChart();
