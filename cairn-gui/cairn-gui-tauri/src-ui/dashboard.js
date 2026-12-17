// The dashboard's derived sections (design 2026-12-16-window-frame-design.md §6): what the
// dashboard shows that no node read gives it, drawn from what the tabs already show. Today that
// is the alerts section: every chart-level warning that lives in a tab, mirrored, so that no
// warning is visible only in a tab that is not showing (the design's first anti-goal).
//
// - It is drawn from the warnings THEMSELVES, by one observer on the tab pane: no script that
//   raises a warning has to know the dashboard exists, and a future one cannot forget to tell it.
// - Each line is a button that opens the warning's tab and moves focus to the warning.
// - The list makes no sound. A warning raised in a tab that is not showing would otherwise never
//   be spoken, so the hidden polite line `#dash-alerts-say` says it, once. An ambient warning (the
//   duplicate banner) is never said: it takes no focus and makes no sound by specification.
//
// Reads main.js's `el` and `cell`, and frame.js's `revealInTab`. Loads after frame.js and before
// funnel.js, whose boot can open a chart; it decides nothing clinical and reads nothing from the node.
"use strict";

/**
 * The chart-level warnings that live in a tab, by id (design §6). `#stat-not-read` is made at
 * runtime by med_stat.js, after `#versions-not-read`; until then it simply matches nothing.
 */
const ALERT_SOURCES = "#chart-stale, #chart-unshown, #chart-incomplete, #chart-withheld, #chart-elsewhere, #allergy-check-failed, #versions-not-read, #stat-not-read, #possible-duplicates, #record-links-error, #notes-withheld, #link-problems, #unlink-problems";

/** Every alert inside a tab panel, with an id or none (a field's refusal, a line's error). */
const ALERT_ROLES = '#tab-pane [role="tabpanel"] [role="alert"]';

/** The sources mirrored but never said: the duplicate banner is ambient (§5.12, design §6). */
const AMBIENT = "#possible-duplicates";

/**
 * A source's words, whitespace collapsed. Its text pieces are joined with a space first, so a
 * list (`#link-findings`, the banner's check lines) reads as words apart, never run together.
 */
function alertText(node) {
  const pieces = [];
  const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
  while (walker.nextNode()) pieces.push(walker.currentNode.nodeValue);
  return pieces.join(" ").replace(/\s+/g, " ").trim();
}

/**
 * The duplicate banner's line (design §6): "Possible duplicate records" and the count only when
 * the banner lists entries, so it never asserts duplicates nobody found; otherwise the banner's
 * own reason for being up — its read fault, else its check lines. When the banner holds entries
 * back ("N more …"), the count is a floor, "(2+)": the entries listed are not all there are.
 */
function duplicatesText() {
  const entries = el("duplicates-entries").children.length;
  const more = el("duplicates-more");
  const floor = !more.hidden && alertText(more) ? "+" : "";
  if (entries > 0) return alertText(el("duplicates-heading")) + " (" + entries + floor + ")";
  const error = el("duplicates-error");
  return alertText(error.hidden ? el("duplicates-checks") : error);
}

/**
 * Whether `node` is showing in its own tab: it has words, and neither it nor anything between it
 * and its tab panel is `hidden`. The panel's own `hidden` (a tab not selected) does not count:
 * that is exactly the case the mirror exists for.
 */
function shownInTab(node, text) {
  if (!text) return false;
  for (let at = node; at && at.getAttribute("role") !== "tabpanel"; at = at.parentElement) {
    if (at.hidden) return false;
  }
  return true;
}

/** A serial for each source with no id, so its key stays the same while the element does. */
const alertSerials = new WeakMap();
let alertSerialsGiven = 0;

/**
 * A line's key: its source and its words. Stable across redraws, so a warning already listed is
 * never said again; a reworded warning in the same place is a new one. A source with no id is
 * known by a serial of its own: if it is made again, its warning counts as new.
 */
function alertKey(node, text) {
  if (!node.id && !alertSerials.has(node)) alertSerials.set(node, "#" + alertSerialsGiven++);
  return (node.id || alertSerials.get(node)) + "\n" + text;
}

/**
 * The alerts as they stand: one `{ key, text, source, ambient }` per source that is shown in its
 * tab, in document order, each element once (a source may match both selectors). It reads the
 * page and changes nothing on it. Later kinds of line (a medication line's own warnings) are
 * appended here.
 */
function alertLines() {
  const lines = [];
  for (const source of document.querySelectorAll(ALERT_SOURCES + ", " + ALERT_ROLES)) {
    const text = source.matches(AMBIENT) ? duplicatesText() : alertText(source);
    if (!shownInTab(source, text)) continue;
    lines.push({ key: alertKey(source, text), text, source, ambient: source.matches(AMBIENT) });
  }
  return lines;
}

/** The lines the alerts list last drew, and the keys `#dash-alerts-say` holds the words of. */
let drawnAlerts = [];
let saidAlerts = [];

/**
 * One line of the list: a button with the warning's words. Pressing it opens the warning's tab
 * and moves focus onto the warning itself (`tabIndex = -1` lets a paragraph take focus without
 * putting it in the Tab order).
 */
function alertItem(line) {
  const button = cell("button", line.text, { type: "button" });
  button.addEventListener("click", () => {
    revealInTab(line.source);
    line.source.tabIndex = -1;
    line.source.focus();
  });
  const li = document.createElement("li");
  li.append(button);
  return li;
}

/**
 * Draw the list, only when its lines changed: a redraw that rebuilt the same lines would take
 * focus off a line the clinician is on. "No warnings on this chart" shows only when it is empty.
 */
function drawAlertList(lines) {
  const same =
    lines.length === drawnAlerts.length &&
    lines.every((line, i) => line.key === drawnAlerts[i].key && line.source === drawnAlerts[i].source);
  if (same) return;
  el("dash-alerts-list").replaceChildren(...lines.map(alertItem));
  el("dash-alerts-none").hidden = lines.length > 0;
}

/**
 * Say, once, a warning the clinician would not otherwise hear: one new since the last redraw,
 * not ambient, raised in a tab that is not showing (one in the tab on screen is read there).
 * The announcer keeps its words until every warning it said has gone, so a redraw with nothing
 * new is no change at all, and nothing is said twice.
 */
function announceAlerts(lines) {
  const before = new Set(drawnAlerts.map((line) => line.key));
  const fresh = lines.filter(
    (line) => !before.has(line.key) && !line.ambient && line.source.closest('[role="tabpanel"]').hidden,
  );
  const say = el("dash-alerts-say");
  if (fresh.length > 0) {
    say.textContent = fresh.map((line) => line.text).join(" ");
    saidAlerts = fresh.map((line) => line.key);
  } else if (saidAlerts.length > 0 && !lines.some((line) => saidAlerts.includes(line.key))) {
    say.textContent = "";
    saidAlerts = [];
  }
}

/** Redraw the alerts list and its announcer from the tabs as they stand now. */
function redrawDash() {
  const lines = alertLines();
  announceAlerts(lines);
  drawAlertList(lines);
  drawnAlerts = lines;
}

/** Whether a redraw is already queued for the burst of changes in progress. */
let dashRedrawQueued = false;

/**
 * Queue one redraw for a burst of changes: a chart read sets many warnings, some across promise
 * steps, and the list is drawn once when it is done rather than once per change.
 */
function queueDashRedraw() {
  if (dashRedrawQueued) return;
  dashRedrawQueued = true;
  setTimeout(() => {
    dashRedrawQueued = false;
    redrawDash();
  }, 0);
}

// Any warning shown, hidden or reworded anywhere in the tabs, and any tab selected (a panel's
// `hidden`), queues a redraw. The dashboard is outside the tab pane, so drawing it is not seen.
new MutationObserver(queueDashRedraw).observe(el("tab-pane"), {
  subtree: true,
  childList: true,
  characterData: true,
  attributes: true,
  attributeFilter: ["hidden"],
});
redrawDash();
