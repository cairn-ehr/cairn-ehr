// The dashboard's derived sections (design 2026-12-16-window-frame-design.md §6): what the
// dashboard shows that no node read gives it, drawn from what the tabs already show.
//
// - The medication summary: the current drugs BY NAME, never a dose (a dose is read on its line,
//   beside its status and signature), each line with a warning marked and each the sign-off will
//   sign saying "needs signing"; the unsigned lines, greyed and saying so in words ("not checked"
//   too, until the node has checked them). Both kinds awaiting a signature carry "Sign…", which
//   opens the list and signs nothing; and above the names a copy of the chart's own warnings.
//   main.js's `drawList` hands it the rows it drew, and the redraw is queued with every other.
// - The alerts: every chart-level warning that lives in a tab, mirrored, and every warning on a
//   medication line, so that no warning is visible only in a tab that is not showing (the
//   design's first anti-goal).
//
// - Both are drawn from what the tabs show THEMSELVES, by one observer on the tab pane: no script
//   that raises a warning has to know the dashboard exists, and a future one cannot forget to
//   tell it. (The rows are the one hand-off: the table is re-made on every read.)
// - Each alert is a button that opens the warning's tab and moves focus to the warning.
// - The alerts list makes no sound. A warning raised in a tab that is not showing would otherwise
//   never be spoken, so the hidden polite line `#dash-alerts-say` says it, once. An ambient
//   warning (the duplicate banner) is never said: it takes no focus and makes no sound by
//   specification.
//
// Reads main.js's `el` and `cell`, frame.js's `revealInTab`, allergy_tags.js's `nameCell`, and
// med_list.js's `medLines` and `drugWords`. The last three load AFTER this file, so they are read
// inside functions only, and the first draw waits for DOMContentLoaded. Loads after frame.js and
// before funnel.js, whose boot can open a chart; it decides nothing clinical and reads nothing from
// the node.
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

/** The medication summary's sentences and words (design §6). */
const DASH_MEDS_NONE = "No current medications.";
const DASH_MEDS_NOT_SHOWN = "No medication list is shown.";
const DASH_WARNING = "warning";
const DASH_UNSIGNED = "unsigned";
const DASH_SIGN = "Sign…";
/** A line of the chart's list that the sign-off will sign: on the record, not yet signed. */
const DASH_NEEDS_SIGNING = "needs signing";

/**
 * The rows of the list on screen (main.js's `drawList`), or null while none is: not read yet, a
 * read in flight after the chart opened, a list that could not be drawn, no chart open. Null is
 * never "no medications": only a list drawn empty is.
 */
let dashMedRows = null;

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
 * list (`#link-findings`, the banner's check lines) reads as words apart, never run together.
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
 * sentence (entries held back, none listed), else its check lines. When the banner holds entries
 * back beside those it lists, the count is a floor, "(2+)": the entries listed are not all there
 * are.
 */
function duplicatesText() {
  const entries = el("duplicates-entries").children.length;
  const more = el("duplicates-more");
  const floor = !more.hidden && alertText(more) ? "+" : "";
  if (entries > 0) return alertText(el("duplicates-heading")) + " (" + entries + floor + ")";
  for (const id of ["duplicates-error", "duplicates-more", "duplicates-checks"]) {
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
 * The alerts as they stand: one `{ key, text, source, ambient }` per source that is shown in its
 * tab, in document order, each element once (a source may match both selectors); then each
 * medication line's own warnings. It reads the page and changes nothing on it.
 */
function alertLines() {
  const lines = [];
  for (const source of document.querySelectorAll(ALERT_SOURCES + ", " + ALERT_ROLES)) {
    const text = source.matches(AMBIENT) ? duplicatesText() : alertText(source);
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
 * One line of the list: a button with the warning's words, which opens it in its tab. The source
 * is looked up again when it is pressed: a line's table row is re-made on every read, and the
 * list is not redrawn for that (its key is the same).
 */
function alertItem(line) {
  const button = cell("button", line.text, { type: "button" });
  button.addEventListener("click", () => {
    const now = alertLines().find((other) => other.key === line.key);
    if (now) focusInTab(now.source);
  });
  const li = document.createElement("li");
  li.append(button);
  return li;
}

/**
 * Draw the list, only when its lines' keys changed: a redraw that rebuilt the same lines would
 * take focus off a line the clinician is on (and a re-read re-makes every table row, the source
 * of a line's own warning, without changing its key). When it does change, a line that had focus and is still
 * listed gets it back (its key is the same; its button is new), so a keyboard user resting on one
 * warning is not thrown to the top of the page by another coming or going. "No warnings on this
 * chart" shows only when it is empty.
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
  el("dash-alerts-none").hidden = lines.length > 0;
}

/**
 * Say, once, a warning the clinician would not otherwise hear: one new since the last redraw,
 * not ambient, raised in a tab that is not showing (one in the tab on screen is read there).
 * The announcer keeps its words while every warning it said is still listed, so a redraw with
 * nothing new is no change at all, and nothing is said twice. Once any of them is no longer
 * listed, it is emptied: it never holds a resolved warning's words. A removal is not spoken, and
 * the warnings still listed are already known, so they are not said again.
 */
function announceAlerts(lines) {
  const before = new Set(drawnAlerts.map((line) => line.key));
  const listed = new Set(lines.map((line) => line.key));
  const fresh = lines.filter(
    (line) => !before.has(line.key) && !line.ambient && line.source.closest('[role="tabpanel"]').hidden,
  );
  const say = el("dash-alerts-say");
  if (fresh.length > 0) {
    say.textContent = fresh.map((line) => line.text).join(" ");
    saidAlerts = fresh.map((line) => line.key);
  } else if (saidAlerts.some((key) => !listed.has(key))) {
    say.textContent = "";
    saidAlerts = [];
  }
}

/** What each summary list last drew, by the list's id: a list is rebuilt only when it changes. */
const dashDrawn = new Map();

/**
 * Put `items` (each `[key, li]`) in `list`, only when they changed: a rebuild would take focus
 * off a button the clinician is on, and every re-read redraws the same entries. When they did
 * change, a button that had focus gets it back on the entry with the same key (as the alerts
 * list does), so another entry coming or going does not throw the clinician off this one.
 */
function showItems(list, items) {
  const drawn = items.map(([key, li]) => key + "\t" + li.textContent).join("\n");
  if (dashDrawn.get(list.id) === drawn) return;
  dashDrawn.set(list.id, drawn);
  const active = document.activeElement;
  const was = list.contains(active) ? [active.closest("li").dataset.key, active.textContent] : null;
  for (const [key, li] of items) li.dataset.key = key;
  list.replaceChildren(...items.map(([, li]) => li));
  if (!was) return;
  const entry = [...list.children].find((li) => li.dataset.key === was[0]);
  const button = entry && [...entry.querySelectorAll("button")].find((b) => b.textContent === was[1]);
  if (button) button.focus();
}

/**
 * The "Sign…" button on a summary entry, named for its line: `open` takes the clinician to where
 * the line is signed. It signs nothing itself.
 */
function signButton(name, open) {
  const label = "Sign " + name + ": open the medication list";
  const button = cell("button", DASH_SIGN, { type: "button", "aria-label": label });
  button.addEventListener("click", open);
  return button;
}

/**
 * The "warning" button on a summary entry, named for its line. `open` finds the line when it is
 * pressed (the line's element may have been re-made since) and moves focus onto it.
 */
function warningButton(name, open) {
  const button = cell("button", DASH_WARNING, { type: "button", "aria-label": "Warning on " + name });
  button.addEventListener("click", open);
  return button;
}

/**
 * The chart's own warnings ("this list may be incomplete"), copied above the names so the summary
 * is never read without them: one item per warning shown in the Medications tab. Not a live
 * region: the alerts list carries the same warnings, and its announcer says them.
 */
function drawChartWarningCopy() {
  const items = [];
  for (const p of el("chart-warnings").querySelectorAll("p")) {
    const text = alertText(p);
    if (shownInTab(p, text)) items.push([p.id, cell("li", text)]);
  }
  showItems(el("dash-med-warnings"), items);
}

/**
 * The drugs by name (design §6): each line that is current, or that carries a warning (a ceased
 * line with a flag must still be seen). Its words are the name cell's own (the drug, its source
 * chart on a combined record, its allergy tag), then its status when that is not "current": a
 * reworded label makes every entry say its status, never hides one. A line the sign-off will
 * sign says "needs signing" and carries "Sign…" to its row, so it never reads as signed (it is
 * on the record, so it is not greyed). Then the sentence for no entry, which tells "no list on
 * screen" from "no current medications".
 */
function drawDashMedList() {
  const rows = (dashMedRows || []).filter((row) => row.current || lineWarnings(row).length > 0);
  const items = rows.map((row) => {
    const status = row.status_label === "current" ? "" : " — " + row.status_label;
    const signing = row.will_be_signed ? " — " + DASH_NEEDS_SIGNING : "";
    const li = cell("li", nameCell(row).textContent + status + signing);
    const open = () => {
      const tr = medRowOf(row.group_id);
      if (tr) focusInTab(tr);
    };
    if (lineWarnings(row).length > 0) li.append(" ", warningButton(row.primary, open));
    if (row.will_be_signed) li.append(" ", signButton(row.primary, open));
    return [row.group_id, li];
  });
  showItems(el("dash-med-list"), items);
  const empty = el("dash-med-empty");
  empty.textContent = dashMedRows === null ? DASH_MEDS_NOT_SHOWN : DASH_MEDS_NONE;
  empty.hidden = dashMedRows !== null && (rows.length > 0 || listedUnsigned().length > 0);
}

/**
 * "Sign…" on an unsigned entry: the line's tick box, in the Medications tab, where the tick and
 * Sign sit beside the line's warnings and read-back. It ticks and signs nothing. A box that cannot
 * be ticked yet (the line not read, or waiting for its reason) cannot take focus: the line does.
 */
function openUnsigned(id) {
  const li = unsignedItemOf(id);
  if (!li) return;
  const tick = li.querySelector('input[type="checkbox"]');
  if (tick.disabled) focusInTab(li);
  else revealInTab(tick).focus();
}

/**
 * The unsigned lines with words (med_list.js's `medLines`, in list order), greyed by the
 * stylesheet and saying "unsigned" in words, as each stands now: the node's reading once it has
 * read the line, the words as typed until then. Until the node has checked the line against the
 * allergies (not read yet, or read unverified) it says the tab's own "not checked": silence never
 * reads as checked. Each ends with "Sign…"; one with a warning carries "warning" first.
 */
function drawDashUnsigned() {
  const items = listedUnsigned().map((line) => {
    const words = unsignedWords(line);
    const unchecked = !line.view || line.view.check.unverified ? " · " + NOT_CHECKED_TAG : "";
    const li = cell("li", words + " — " + DASH_UNSIGNED + unchecked);
    if (unsignedWarnings(line).length > 0) {
      li.append(" ", warningButton(words, () => {
        const item = unsignedItemOf(line.id);
        if (item) focusInTab(item);
      }));
    }
    li.append(" ", signButton(words, () => openUnsigned(line.id)));
    return [line.id, li];
  });
  showItems(el("dash-med-unsigned"), items);
}

/**
 * main.js's hand-off: `rows` is the list it just drew, or null when it took the list down. Kept
 * for every later redraw (a warning shown, a tab selected, an unsigned line typed). The redraw is
 * QUEUED, never run here: main.js is mid-draw (a list that fails takes `#chart-unshown` down, then
 * puts it back), and a redraw now would see the warning gone and back and say it again; a throw
 * here would also abort main.js's own drawing.
 */
function drawDashMeds(rows) {
  dashMedRows = rows;
  queueDashRedraw();
}

/** Redraw the dashboard's derived sections from the tabs and the lists as they stand now. */
function redrawDash() {
  drawChartWarningCopy();
  drawDashMedList();
  drawDashUnsigned();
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
// `hidden`), and any unsigned line drawn, changed or taken away (med_list.js draws each in the
// tab), queues a redraw. The dashboard is outside the tab pane, so drawing it is not seen. The
// observer and the first draw wait for DOMContentLoaded: the scripts whose names the drawing reads
// load after this one.
document.addEventListener("DOMContentLoaded", () => {
  new MutationObserver(queueDashRedraw).observe(el("tab-pane"), {
    subtree: true,
    childList: true,
    characterData: true,
    attributes: true,
    attributeFilter: ["hidden"],
  });
  redrawDash();
});
