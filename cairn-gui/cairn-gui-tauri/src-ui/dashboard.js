// The dashboard's derived sections (design 2026-12-16-window-frame-design.md §6): what the
// dashboard shows that no node read gives it, drawn from what the tabs already show.
//
// - The medication summary: drawn by dash_meds.js (loaded right after this file); its redraw is
//   queued here with every other, and the alerts below read its rows (`dashMedRows`).
// - The alerts: every chart-level warning that lives in a tab, mirrored, and every warning on a
//   medication line, so that no warning is visible only in a tab that is not showing (the
//   design's first anti-goal). Two lines come from no tab: what the record's status says that
//   affects treatment (`recordAlertLines`), which would otherwise need a press on the light.
//
// - Both are drawn from what the tabs show THEMSELVES, by one observer on the tab pane: no script
//   that raises a warning has to know the dashboard exists, and a future one cannot forget to
//   tell it. (The rows and the record's status are the two hand-offs: the table is re-made on
//   every read, and the status is outside the tab pane. Each script calls `queueDashRedraw`.)
// - Each alert is a button that opens the warning's tab and moves focus to the warning; a line
//   from the record's status opens the status panel (its own `open`).
// - The alerts list makes no sound. A warning raised in a tab that is not showing would otherwise
//   never be spoken, so the hidden polite line `#dash-alerts-say` says it, once. An ambient
//   warning (the duplicate banner, and the duplicate check's state in Identity) is never said: it
//   takes no focus and makes no sound by specification.
//
// Reads main.js's `el` and `cell`, frame.js's `revealInTab`, med_list.js's `medLines` and
// `drugWords`, dash_meds.js's `dashMedRows` and its four drawing functions, and record_status.js's
// `recordAlertLines`. The last three files load AFTER this one, so they are read inside functions
// only, and the first draw waits for DOMContentLoaded. Loads after frame.js and before funnel.js,
// whose boot can open a chart; it decides nothing clinical and reads nothing from the node.
"use strict";

/**
 * The chart-level warnings that live in a tab, by id (design §6). `#stat-not-read` is made at
 * runtime by med_stat.js, after `#versions-not-read`; until then it simply matches nothing.
 */
const ALERT_SOURCES = "#chart-stale, #chart-unshown, #chart-incomplete, #chart-withheld, #chart-elsewhere, #allergy-check-failed, #versions-not-read, #stat-not-read, #possible-duplicates, #duplicates-checks, #record-links-error, #notes-withheld, #link-problems, #unlink-problems";

/** Every alert inside a tab panel, with an id or none (a field's refusal, a line's error). */
const ALERT_ROLES = '#tab-pane [role="tabpanel"] [role="alert"]';

/**
 * The sources mirrored but never said: the duplicate banner and the duplicate check's state are
 * ambient (§5.12, design §6). Two sources since the maintainer's ruling of 2026-12-18 (human
 * pass): the check's lines sit in the Identity tab, and the banner on the medication list is
 * hidden when they are all it would say — a hidden source is never mirrored (`shownInTab`), so the
 * lines are mirrored from their own place, and their line opens Identity.
 */
const AMBIENT = "#possible-duplicates, #duplicates-checks";

/**
 * The tree walk's filter for `alertText`: a text piece is read, and a `hidden` element is skipped
 * with everything in it (`FILTER_REJECT`), since none of it is on screen.
 */
function visibleTextOnly(node) {
  if (node.nodeType === Node.TEXT_NODE) return NodeFilter.FILTER_ACCEPT;
  return node.hidden ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_SKIP;
}

/**
 * A source's words, whitespace collapsed. Its text pieces are joined with a space first, so a
 * list (`#link-findings`, the duplicate check's lines) reads as words apart, never run together.
 * Words inside a `hidden` part of the source are left out: the dashboard never mirrors words
 * that are not on screen.
 */
function alertText(node) {
  const pieces = [];
  const walker = document.createTreeWalker(node, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT, {
    acceptNode: visibleTextOnly,
  });
  while (walker.nextNode()) pieces.push(walker.currentNode.nodeValue);
  return pieces.join(" ").replace(/\s+/g, " ").trim();
}

/**
 * The duplicate banner's line (design §6): "Possible duplicate records" and the count only when
 * the banner lists entries, so it never asserts duplicates nobody found; otherwise the banner's
 * own reason for being up, the first part of it that is shown: its read fault, else its "N more"
 * sentence (entries held back, none listed). When the banner holds entries back beside those it
 * lists, the count is a floor, "(2+)": the entries listed are not all there are. The check's
 * state is not the banner's any more (the maintainer's ruling 2026-12-18): it is its own line,
 * `#duplicates-checks` in the Identity tab, worded by its own words.
 */
function duplicatesText() {
  const entries = el("duplicates-entries").children.length;
  const more = el("duplicates-more");
  const floor = !more.hidden && alertText(more) ? "+" : "";
  if (entries > 0) return alertText(el("duplicates-heading")) + " (" + entries + floor + ")";
  for (const id of ["duplicates-error", "duplicates-more"]) {
    const part = el(id);
    const text = alertText(part);
    if (!part.hidden && text) return text;
  }
  return "";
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
 * Every warning on a line of the chart's list, in the order the table draws them under it. The
 * ONE place that says what counts as a warning on a line: the summary marks a line, and the
 * alerts list its warnings, from this alone, so a later kind (an interaction, a dosing warning)
 * is added here and nowhere else.
 */
function lineWarnings(row) {
  return row.flags.concat(row.allergy_marks);
}

/**
 * Every warning on an unsigned line, as its row in the list draws them. None while the node has
 * not read the line: `line.view` is null while it is typed and until the read lands.
 */
function unsignedWarnings(line) {
  if (!line.view) return [];
  return line.view.check.marks.concat(line.view.check.warning_notes);
}

/**
 * An unsigned line's words: the drug as the node read it, else the words as typed. A line whose
 * read found no drug (directions only) keeps its typed words, so its entry is never blank.
 */
function unsignedWords(line) {
  const typed = line.snapshot ? line.snapshot.text : line.content.line_text;
  return line.view ? drugWords(line.view.parts) || typed : typed;
}

/**
 * The unsigned lines the summary lists: those with words. A line just pressed, nothing typed yet,
 * is not a medication yet; listing it would read " — unsigned" with a nameless "Sign…".
 */
function listedUnsigned() {
  return medLines.filter((line) => unsignedWords(line) !== "");
}

/** The table row main.js's `renderRow` drew for line `group`, or null. Looked up each time:
 *  every read re-makes the rows. */
function medRowOf(group) {
  return el("med-rows").querySelector('tr[data-med-group="' + CSS.escape(group) + '"]');
}

/** The item med_list.js drew for unsigned line `id`, or null. */
function unsignedItemOf(id) {
  return el("med-list").querySelector('li[data-line="' + CSS.escape(id) + '"]');
}

/**
 * The alerts for each medication line's own warnings: `<drug>: <warning>` for a line of the
 * chart's list, `<words> (unsigned): <warning>` for an unsigned line, each opening its line. Keyed
 * on the line's id, never its element: main.js re-makes every table row on each read, and a key
 * tied to the element would make every warning new, and say it again, on each re-read while
 * Medications is hidden.
 */
function medAlertLines() {
  const lines = [];
  for (const row of dashMedRows || []) {
    const tr = medRowOf(row.group_id);
    for (const warning of tr ? lineWarnings(row) : []) {
      const text = row.primary + ": " + warning;
      lines.push({ key: "med:" + row.group_id + "\n" + text, text, source: tr, ambient: false });
    }
  }
  for (const line of listedUnsigned()) {
    const li = unsignedItemOf(line.id);
    for (const warning of li ? unsignedWarnings(line) : []) {
      const text = unsignedWords(line) + " (unsigned): " + warning;
      lines.push({ key: "unsigned:" + line.id + "\n" + text, text, source: li, ambient: false });
    }
  }
  return lines;
}

/**
 * The alerts as they stand: first what the record's status says that affects treatment, whose lines
 * carry `open`, what a press does instead of going to `source`; then one
 * `{ key, text, source, ambient }` per source that is shown in its tab, in document order, each
 * element once (a source may match both selectors); then each medication line's own warnings. It
 * reads the page and changes nothing on it.
 */
function alertLines() {
  const lines = [];
  lines.push(...recordAlertLines());
  for (const source of document.querySelectorAll(ALERT_SOURCES + ", " + ALERT_ROLES)) {
    const text = source.matches("#possible-duplicates") ? duplicatesText() : alertText(source);
    if (!shownInTab(source, text)) continue;
    lines.push({ key: alertKey(source, text), text, source, ambient: source.matches(AMBIENT) });
  }
  lines.push(...medAlertLines());
  return lines;
}

/** The lines the alerts list last drew, and the keys `#dash-alerts-say` holds the words of. */
let drawnAlerts = [];
let saidAlerts = [];

/**
 * Open the tab that holds `node` and move focus onto it. `tabIndex = -1` lets an element that is
 * not a control (a paragraph, a table row, a list item) take focus without joining the Tab order.
 */
function focusInTab(node) {
  revealInTab(node);
  node.tabIndex = -1;
  node.focus();
}

/**
 * Focus a section's heading (`id`): where focus goes when the entry or line it was on is gone,
 * so it is never lost to the page (a keyboard user would start again from the top) and never
 * handed to a control the clinician did not choose. `tabIndex = -1` lets the heading take it.
 */
function focusHeading(id) {
  const heading = el(id);
  heading.tabIndex = -1;
  heading.focus();
}

/**
 * One line of the list: a button with the warning's words, which opens it in its tab, or as the
 * line itself says (`open`). The line is looked up again when it is pressed: a line's table row is
 * re-made on every read, and the list is not redrawn for that (its key is the same).
 */
function alertItem(line) {
  const button = cell("button", line.text, { type: "button" });
  button.addEventListener("click", () => {
    const now = alertLines().find((other) => other.key === line.key);
    if (now && now.open) now.open();
    else if (now) focusInTab(now.source);
  });
  const li = document.createElement("li");
  li.append(button);
  return li;
}

/**
 * Draw the list, only when its lines' keys changed: a redraw that rebuilt the same lines would
 * take focus off a line the clinician is on (and a re-read re-makes every table row, the source
 * of a line's own warning, without changing its key). When it does change, a line that had focus
 * and is still listed gets it back (its key is the same; its button is new), so a keyboard user
 * resting on one warning is not thrown to the top of the page by another coming or going; one
 * whose line resolved goes to the section's heading. "No warnings on this chart" shows only when
 * it is empty. The pinned heading carries the count, so a dashboard dragged short still says that
 * warnings are listed below it.
 */
function drawAlertList(lines) {
  const same =
    lines.length === drawnAlerts.length && lines.every((line, i) => line.key === drawnAlerts[i].key);
  if (same) return;
  const list = el("dash-alerts-list");
  const at = [...list.children].findIndex((li) => li.contains(document.activeElement));
  const focused = at >= 0 ? drawnAlerts[at].key : null; // the list's items are drawnAlerts, in order
  list.replaceChildren(...lines.map(alertItem));
  const back = lines.findIndex((line) => line.key === focused);
  if (back >= 0) list.children[back].querySelector("button").focus();
  else if (focused !== null) focusHeading("dash-alerts-heading");
  el("dash-alerts-none").hidden = lines.length > 0;
  el("dash-alerts-count").textContent = lines.length > 0 ? " (" + lines.length + ")" : "";
}

/** Whether `source` is in the tab on screen. One that is in no tab (the record's status) never is. */
function inShowingTab(source) {
  const panel = source.closest('[role="tabpanel"]');
  return panel !== null && !panel.hidden;
}

/**
 * Say, once, a warning the clinician would not otherwise hear: one new since the last redraw,
 * not ambient, and not raised in the tab that is showing (one there is read there).
 * The announcer keeps its words while every warning it said is still listed, so a redraw with
 * nothing new is no change at all, and nothing is said twice. Once any of them is no longer
 * listed, it is emptied: it never holds a resolved warning's words. A removal is not spoken, and
 * the warnings still listed are already known, so they are not said again.
 */
function announceAlerts(lines) {
  const before = new Set(drawnAlerts.map((line) => line.key));
  const listed = new Set(lines.map((line) => line.key));
  const fresh = lines.filter(
    (line) => !before.has(line.key) && !line.ambient && !inShowingTab(line.source),
  );
  const say = el("dash-alerts-say");
  if (fresh.length > 0) {
    // A new element each time: a second warning may have the same words as the first, and setting a
    // node's text to what it already is can be no change, so nothing would be spoken.
    say.replaceChildren(cell("span", fresh.map((line) => line.text).join(" ")));
    saidAlerts = fresh.map((line) => line.key);
  } else if (saidAlerts.some((key) => !listed.has(key))) {
    say.textContent = "";
    saidAlerts = [];
  }
}

/** Redraw the dashboard's derived sections from the tabs and the lists as they stand now. */
function redrawDash() {
  drawChartWarningCopy();
  drawDashMedList();
  drawDashUnsigned();
  drawDashSignOff();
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

// Any warning shown, hidden or reworded anywhere in the tabs, any tab selected (a panel's
// `hidden`), any unsigned line drawn, changed or taken away (med_list.js draws each in the tab),
// and any control enabled or disabled (`#sign-off` taken away by a stale chart, a tick box while a
// Sign is in flight) queues a redraw. The dashboard is outside the tab pane, so drawing it is not
// seen. The observer and the first draw wait for DOMContentLoaded: the scripts whose names the
// drawing reads load after this one.
document.addEventListener("DOMContentLoaded", () => {
  new MutationObserver(queueDashRedraw).observe(el("tab-pane"), {
    subtree: true,
    childList: true,
    characterData: true,
    attributes: true,
    attributeFilter: ["hidden", "disabled"],
  });
  redrawDash();
});
