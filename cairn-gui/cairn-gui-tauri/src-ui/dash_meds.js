// The dashboard's medication summary (design 2026-12-16-window-frame-design.md §6), split from
// dashboard.js, which keeps the alerts mirror, the redraw and the one observer that queues it.
//
// - The current drugs BY NAME, never a dose (a dose is read on its line, beside its status and
//   signature), each line with a warning marked and each the sign-off will sign saying "needs
//   signing"; the unsigned lines, greyed and saying so in words ("not checked" too, until the node
//   has checked them). Both kinds awaiting a signature carry "Sign…", which opens the list and
//   signs nothing; and above the names a copy of the chart's own warnings.
// - main.js's `drawList` hands it the rows it drew (`drawDashMeds`), and the redraw is queued with
//   every other (dashboard.js's `queueDashRedraw`, which calls the three drawing functions here).
//
// Reads main.js's `el` and `cell`, frame.js's `revealInTab`, dashboard.js's `queueDashRedraw`,
// `alertText`, `shownInTab`, `focusInTab`, `lineWarnings`, `unsignedWarnings`, `unsignedWords`,
// `listedUnsigned`, `medRowOf` and `unsignedItemOf`, and allergy_tags.js's `nameCell` and
// `NOT_CHECKED_TAG` — all inside functions, after every script has loaded. Loads right after
// dashboard.js (whose alerts read `dashMedRows`); it decides nothing clinical and reads nothing
// from the node.
"use strict";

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
