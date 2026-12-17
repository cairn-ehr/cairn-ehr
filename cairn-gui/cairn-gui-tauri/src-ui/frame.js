// The window's frame (design 2026-12-16-window-frame-design.md §5, §7): which tab of the tab
// pane is showing, and the rail. It decides nothing clinical and reads nothing from the node.
//
// - The tabs follow the WAI-ARIA tabs pattern: a click or an arrow key selects a tab, and every
//   other panel is hidden with `hidden` (it stays in the document, so the scripts that draw into
//   it keep working while it is not showing).
// - `revealInTab` is the one way an act moves focus into another tab: that tab opens first, or the
//   focus would land on a hidden element (link.js, unlink.js, med_list_delabel.js, person_menu.js,
//   funnel.js, leave_chart.js and whos_here.js call it).
// - The chart open/close rule: a chart opens on the chart tab last chosen; its close always shows
//   "Open chart for patient…". Whether a chart is open is `#chart-view`'s `hidden`, set by the
//   scripts that open and close it (funnel.js, leave_chart.js); this file only watches it.
//
// Reads main.js's `el`. Loads after main.js and before funnel.js, whose boot can open a chart.
"use strict";

/** The tabs shown only while a chart is open, by `data-tab` (the manifest's `TabId`s). */
const CHART_TABS = ["medications", "past-notes", "allergies", "demographics"];

/**
 * The window's layout: the dashboard's height and the note/tabs divide (percentages, for the
 * splitters), and `tab`, the chart tab a chart opens on — the last one chosen.
 */
const layout = { dash: 25, split: 50, tab: "medications" };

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
  if (CHART_TABS.includes(name)) layout.tab = name;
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

/**
 * The chart open/close rule: with a chart open, Find another patient shows and the chart opens on
 * the chart tab last chosen; with none, Find another patient hides and "Open chart for patient…"
 * shows, whichever tab was showing (design §5.4).
 */
function followChart() {
  const open = chartIsOpen();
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
// Run after whichever script opened or closed the chart, so no script has to know about the tabs.
new MutationObserver(followChart).observe(el("chart-view"), { attributes: true, attributeFilter: ["hidden"] });
followChart();
