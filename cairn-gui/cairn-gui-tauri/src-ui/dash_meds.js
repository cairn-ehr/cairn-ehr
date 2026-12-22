// The dashboard's medication summary (design 2026-12-16-window-frame-design.md §5.3), split from
// dashboard.js, which keeps the alerts mirror, the redraw and the one observer that queues it.
//
// - The current drugs BY NAME, each line with a warning marked. A dose is read on its line, beside
//   its status and signature — with one exception: a line the sign-off will sign is shown whole
//   (its dose, "needs signing", each warning in words), because it is signed from here.
// - The unsigned lines, greyed and saying so in words ("not checked" too, until the node has
//   checked them), each shown whole in the Medications tab's own words.
// - Signing there and then (the maintainer's ruling, 2026-12-17), only through the tab's own two
//   gestures: an unsigned entry's "Sign" runs the list's Sign for that one line
//   (med_list_sign.js's `pressMedListSign`), and `#dash-sign-off` presses the tab's `#sign-off`.
//   One press signs exactly what the dashboard shows, never more, and is never silent. Where a
//   line cannot be signed from here, its button is "Open in list…" and signs nothing. A line's
//   Sign pressed within 0.8 s of the summary's scroller changing signs nothing either: it was
//   aimed at what was there before (`DASH_READ_GUARD_MS`).
// - main.js's `drawList` hands it the rows it drew (`drawDashMeds`), and the redraw is queued with
//   every other (dashboard.js's `queueDashRedraw`, which calls the drawing functions here).
//
// Reads main.js's `el`, `cell`, `say`, `displayedPatient` and `renderedPatient`, frame.js's
// `revealInTab`, dashboard.js's `queueDashRedraw`, `alertText`, `shownInTab`, `focusInTab`,
// `focusHeading`, `lineWarnings`, `unsignedWarnings`, `unsignedWords`, `listedUnsigned`,
// `medRowOf` and `unsignedItemOf`, allergy_tags.js's `nameCell` and `NOT_CHECKED_TAG`, notes.js's
// `signInFlight`, chart_stale.js's `sentences`, med_list.js's `medLines`, `medList`,
// `medEditingLine`, `drawnTicked`, `tickDisabled`, `tickMedLine` and `MED_LIST_UNTICKED`,
// med_list_sign.js's `pressMedListSign` and `ownsTheList`, med_list_versions.js's `isSetAside`,
// and dashboard.js's `redrawDash` — all inside functions, after every script has loaded.
// Loads right after dashboard.js (whose alerts read `dashMedRows`); it decides nothing clinical
// and calls no command.
"use strict";

/** The medication summary's sentences and words (design §5.3). */
const DASH_MEDS_NONE = "No current medications.";
const DASH_MEDS_NOT_SHOWN = "No medication list is shown.";
const DASH_WARNING = "warning";
const DASH_UNSIGNED = "unsigned";
/** An unsigned entry's button when the line can be signed from here: it signs that line. */
const DASH_SIGN = "Sign";
/** Its button when the line cannot (not read, a reason owed, …): it opens the line in the list. */
const DASH_OPEN = "Open in list…";
/** A line of the chart's list that the sign-off will sign: on the record, not yet signed. */
const DASH_NEEDS_SIGNING = "needs signing";
/** What a line's Sign says when it is pressed inside the read guard: it signed nothing. */
const DASH_JUST_CHANGED = "The medication summary has just changed. Read the line, then press Sign again.";

/**
 * How long the summary's scroller must have stood still before a line's Sign may sign (ms), as
 * funnel.js's PROMPT_READ_GUARD_MS guards Register. A redraw can land just before the click: an
 * entry comes or goes and the one under the pointer is another line, or its words change, or its
 * "Open in list…" turns into "Sign" — or something above the Signs (a chart warning's copy, a
 * drug, the sign-off) comes, goes or rewraps and moves every Sign under the pointer. A press inside
 * the window was aimed at what was there before, so it ticks and signs nothing and says so; the
 * next press, once the summary was read, signs.
 */
const DASH_READ_GUARD_MS = 800;

/**
 * When the summary's scroller last changed (`Date.now()`), for the read guard: any of its lists
 * redrawn WITH a change (`showItems`), or `#dash-sign-off` shown, hidden or reworded. Never a
 * redraw that changed nothing: steady re-reads would lock Sign out.
 */
let dashMedsChangedAt = 0;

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
 * list does), so another entry coming or going does not throw the clinician off this one: the
 * button with the same words, else the one in the same place (a "Sign" just pressed reads "Open
 * in list…" while the Sign is in flight, and the clinician stays on it). Never a "Sign" they were
 * not already on: an Enter meant for "Open in list…" or "warning" must not sign. Then the entry
 * itself takes the focus, so it is neither lost to the page nor handed to a signature; and when
 * the entry is gone (its line signed, removed), the section's heading does. Every list drawn here
 * is in `#dash-meds`.
 */
function showItems(list, items) {
  const drawn = items.map(([key, li]) => key + "\t" + li.textContent).join("\n");
  if (dashDrawn.get(list.id) === drawn) return;
  dashDrawn.set(list.id, drawn);
  dashMedsChangedAt = Date.now(); // the read guard starts again (`DASH_READ_GUARD_MS`)
  const active = document.activeElement;
  const at = list.contains(active) ? active.closest("li") : null;
  const was = at ? [at.dataset.key, active.textContent, [...at.querySelectorAll("button")].indexOf(active)] : null;
  for (const [key, li] of items) li.dataset.key = key;
  list.replaceChildren(...items.map(([, li]) => li));
  if (!was) return;
  const entry = [...list.children].find((li) => li.dataset.key === was[0]);
  const buttons = entry ? [...entry.querySelectorAll("button")] : [];
  const candidate = buttons[was[2]];
  const same = buttons.find((b) => b.textContent === was[1]);
  const button = same || (candidate && candidate.textContent !== DASH_SIGN ? candidate : null);
  if (button) {
    button.focus();
  } else if (entry) {
    entry.tabIndex = -1;
    entry.focus();
  } else {
    focusHeading("dash-meds-heading");
  }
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
 * is never read without them: one item per warning shown in the Medications tab. At the top of
 * the section's scrolling body, not its pinned head: a head that never scrolls cannot hold
 * sentences of any length (three of them filled a whole short window). Not a live region: the
 * alerts list carries the same warnings, and its announcer says them.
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
 * The dose of a line the sign-off will sign, as the table words it (its `dose_cell`). Called ONLY
 * for such a line: it is signed from the dashboard (`#dash-sign-off`), so it is read whole here
 * first. Any other dose read off the dashboard, away from its line, its status and its signature,
 * is the hazard (design §5.3).
 */
function doseToSign(row) {
  return row.dose_cell;
}

/**
 * The drugs by name (design §5.3): each line that is current, that the sign-off will sign (every
 * line it signs is on the dashboard, whatever its status), or that carries a warning (a ceased
 * line with a flag must still be seen). Its words are the name cell's own (the drug, its source
 * chart on a combined record, its allergy tag), then its status when that is not "current": a
 * reworded label makes every entry say its status, never hides one. A line the sign-off will sign
 * is shown whole — its dose, "needs signing", each warning in words — and carries no Sign of its
 * own: the node's sign-off signs every such line in one gesture (`#dash-sign-off`). It is on the
 * record, so it is not greyed. Then the sentence for no entry, which tells "no list on screen"
 * from "no current medications".
 */
function drawDashMedList() {
  const rows = (dashMedRows || []).filter((row) => row.current || row.will_be_signed || lineWarnings(row).length > 0);
  const items = rows.map((row) => {
    const status = row.status_label === "current" ? "" : " — " + row.status_label;
    const dose = row.will_be_signed ? " " + doseToSign(row) : "";
    const warned = lineWarnings(row).map((warning) => " · " + warning).join("");
    const signing = row.will_be_signed ? " — " + DASH_NEEDS_SIGNING + warned : "";
    const li = cell("li", nameCell(row).textContent + dose + status + signing);
    const open = () => {
      const tr = medRowOf(row.group_id);
      if (tr) focusInTab(tr);
    };
    if (lineWarnings(row).length > 0) li.append(" ", warningButton(row.primary, open));
    return [row.group_id, li];
  });
  showItems(el("dash-med-list"), items);
  const empty = el("dash-med-empty");
  empty.textContent = dashMedRows === null ? DASH_MEDS_NOT_SHOWN : DASH_MEDS_NONE;
  empty.hidden = dashMedRows !== null && (rows.length > 0 || listedUnsigned().length > 0);
}

/**
 * `#dash-sign-off`: the tab's sign-off, there and then. It mirrors `#sign-off` — its words and its
 * `disabled` — and is hidden while that cannot sign (nothing to sign off, a list being read, a
 * stale chart: chart_stale.js takes it away) or no list is drawn. It sits straight after the lines
 * it signs, each listed whole (`drawDashMedList`), and scrolls with them: it is never read apart
 * from them.
 */
function drawDashSignOff() {
  const tab = el("sign-off");
  const here = el("dash-sign-off");
  const focused = document.activeElement === here; // read first: hiding it takes the focus away
  const was = [here.textContent, here.hidden];
  here.textContent = tab.textContent;
  here.disabled = tab.disabled;
  here.hidden = tab.disabled || dashMedRows === null;
  // It sits above the unsigned entries: shown, hidden or rewrapped, it moves their Signs.
  if (was[0] !== here.textContent || was[1] !== here.hidden) dashMedsChangedAt = Date.now();
  // Its sign-off done (or taken away): the clinician stays in the section, not at the page's top.
  if (focused && here.hidden) focusHeading("dash-meds-heading");
}

/**
 * A press of `#dash-sign-off`: the tab's own button's press — the one handler (main.js's
 * `chartAct(signOff, …)`), with its in-flight guard, its passphrase and its outcome in the bottom
 * line. The mirror is redrawn a queued task after `#sign-off` changes, so a press in between may
 * show words the tab no longer has: then the dashboard is redrawn now and nothing is signed.
 */
function pressDashSignOff() {
  const tab = el("sign-off");
  const here = el("dash-sign-off");
  if (tab.disabled || tab.textContent !== here.textContent) {
    redrawDash();
    return;
  }
  el("sign-off").click();
}

el("dash-sign-off").addEventListener("click", pressDashSignOff);

/**
 * "Open in list…" on an unsigned entry: the line's tick box, in the Medications tab, where the
 * tick and Sign sit beside the line's warnings and read-back. It ticks and signs nothing. A box
 * that cannot be ticked yet (the line not read, or waiting for its reason) or is not shown (a line
 * set aside has none, med_list_versions.js) cannot take focus: the line does.
 */
function openUnsigned(id) {
  const li = unsignedItemOf(id);
  if (!li) return;
  const tick = li.querySelector('input[type="checkbox"]');
  if (tick.disabled || tick.hidden) focusInTab(li);
  else revealInTab(tick).focus();
}

/** The words a line was typed as (the editor's, while it is open on it): what it is named by. */
function typedWords(line) {
  return line.snapshot ? line.snapshot.text : line.content.line_text;
}

/** A part of a line's row as the tab shows it: its words, or none while it is hidden. */
function rowWords(node) {
  return node.hidden ? "" : alertText(node);
}

/**
 * The row's state words (`drawLine`'s `r.state`), less "not ticked: Sign leaves it unsigned": that
 * is true of the tab's Sign and false of the entry's own, which ticks the line before it signs.
 * Every other state (unfinished, a duplicate) is kept.
 */
function entryState(r) {
  const parts = rowWords(r.state).split(" · ");
  return parts.filter((words) => words !== MED_LIST_UNTICKED).join(" · ");
}

/**
 * An unsigned line whole, in the Medications tab's own words, so it is read before it is signed
 * from here: its press word and its words as typed, then what med_list.js's `drawLine` shows on
 * its row — the read-back, the tag, each mark and warning note, the reason given against a
 * warning (it is signed with the line), its state (`entryState`), its note, and
 * med_list_versions.js's source and what it restores. Read off the row, so they are the tab's
 * words exactly; a part the row hides is left out. The typed words and the reason are the line's
 * own, as typed: the row shows them in controls (its text button hides while the editor is open
 * on the line).
 */
function wholeLine(line) {
  const r = line.row;
  if (!r) return typedWords(line); // not drawn yet: med_list.js draws a row for every line it holds
  const reasoned = !r.reasonRow.hidden && line.reason.trim() !== "";
  const reason = reasoned ? rowWords(r.reasonRow) + ": " + line.reason.trim() : "";
  const parts = [r.readback, r.tag, ...r.marks.children].map(rowWords);
  parts.push(reason, entryState(r), rowWords(r.note));
  if (r.own) parts.push(rowWords(r.own.source), rowWords(r.own.restores));
  const shown = parts.filter((words) => words !== "");
  return [rowWords(r.kind) + " " + typedWords(line), ...shown].join(" · ");
}

/**
 * Whether an unsigned line can be signed from the dashboard, alone. Its tick box in the tab must
 * be one the clinician could tick now (med_list.js's `tickDisabled`: read, no reason owed, the
 * list on this terminal, no Sign in flight); the chart's list must be drawn (without it the Sign
 * does nothing, med_list_sign.js's `signMedList`, and the tick would be made for no Sign); the
 * line must not be open in the editor (which draws its warnings there, not on the entry, so a tick
 * here would vouch for warnings not shown); and no line may be set aside (a Sign also records a
 * version set aside beside a charted line, med_list_sign.rs, and no entry shows that it would: one
 * press would sign more than its line).
 */
function signableHere(line) {
  return !tickDisabled(line) && renderedPatient !== null && medEditingLine !== line && !medLines.some(isSetAside);
}

/**
 * "Sign" on an unsigned entry: this line, and no other, there and then. `shown`: the entry's words
 * as drawn. The entry is redrawn a queued task after the tab, so at the press it is asked again:
 * when the line's words are no longer `shown` (a re-read added a warning the entry does not show
 * yet), the dashboard is redrawn now and the line opened in the list, and nothing is ticked or
 * signed; a line that can no longer be signed from here is opened in the list too. A press within
 * `DASH_READ_GUARD_MS` of the summary's scroller changing ticks and signs nothing and says so,
 * added to the bottom line (never in place of a re-read's words, never twice): it was aimed at
 * what was there before. Otherwise a line not drawn ticked is ticked first — the vouch a hand
 * tick makes, for the warnings the entry shows — then the tab's own Sign runs for this line alone.
 * The words it settles with are said in the bottom line, so a press made with another tab showing
 * is never silent. When the bottom line changed during the press, a re-read wrote it (a stale
 * refusal re-reads: the chart read again, and what changed): it is never cut, and the words are
 * added to it only if it lacks them. They are compared as chart_stale.js's `sentences` writes them,
 * capitalised and closed, since Rust's refusals are not. Words left there by an earlier act never
 * count: the same refusal twice is said twice. Not once the chart is left or another person is
 * here: the next read, or the who's-here picker (whos_here.js's `signOutcomeLine`), says them
 * where they belong.
 */
async function signLine(line, shown) {
  if (signInFlight()) return; // one act at a time, as the tab's own Sign
  if (!medLines.includes(line) || !signableHere(line)) {
    openUnsigned(line.id);
    return;
  }
  if (entryWords(line) !== shown) {
    redrawDash();
    openUnsigned(line.id);
    return;
  }
  if (Date.now() - dashMedsChangedAt < DASH_READ_GUARD_MS) {
    // The redraw that armed the guard is often a re-read that just said what changed: added to,
    // never cut. Cleared first, so a repeat press is said again; the sentence is never doubled.
    const out = el("outcome").textContent;
    say("");
    say(out.endsWith(DASH_JUST_CHANGED) ? out : sentences(out, DASH_JUST_CHANGED));
    return;
  }
  const patient = displayedPatient;
  const writer = medList.writer;
  const before = el("outcome").textContent;
  // A tick made here outlives a refused Sign, as a hand tick does: the tab's next Sign takes it.
  if (!drawnTicked(line)) tickMedLine(line, true);
  const said = await pressMedListSign(line.id);
  if (!said || patient !== displayedPatient || !ownsTheList(writer)) return;
  const now = el("outcome").textContent;
  const kept = now.includes(said.words) || now.includes(sentences(said.words));
  if (now !== before) {
    // A re-read wrote the line during the press: never cut it; add the words only if it lacks them.
    if (!kept) say(sentences(now, said.words));
    return;
  }
  // Unchanged: an earlier act's words, or the same words set again, which is no change to the
  // page and so announces nothing. Cleared first, then said: the line as it stands when it already
  // says them (so what a re-read added stays), else the words. No words settled: the line cleared,
  // never an earlier act's words said again (empty is in every line).
  say("");
  say(kept && said.words !== "" ? now : said.words);
}

/**
 * The button at the end of an unsigned entry, named for its line: "Sign", which signs it
 * (`signLine`, given the entry's words `shown`), where it can be signed from here; otherwise
 * "Open in list…", which takes the clinician to it and signs nothing.
 */
function unsignedButton(line, shown) {
  const typed = typedWords(line);
  if (!signableHere(line)) {
    const open = cell("button", DASH_OPEN, { type: "button", "aria-label": "Open in list: " + typed });
    open.addEventListener("click", () => openUnsigned(line.id));
    return open;
  }
  const sign = cell("button", DASH_SIGN, { type: "button", "aria-label": "Sign: " + typed });
  sign.addEventListener("click", () => void signLine(line, shown));
  return sign;
}

/**
 * An unsigned entry's words: the line whole as it stands now (`wholeLine`), greyed by the
 * stylesheet and saying "unsigned" in words. Until the node has checked the line against the
 * allergies (not read yet, or read unverified) it says the tab's own "not checked" — once: the
 * row's tag says it already, except while the editor is open on the line. Silence never reads as
 * checked. The same words are drawn and checked again at a press (`signLine`).
 */
function entryWords(line) {
  const whole = wholeLine(line);
  const unread = !line.view || line.view.check.unverified;
  const unchecked = unread && !whole.includes(NOT_CHECKED_TAG) ? " · " + NOT_CHECKED_TAG : "";
  return whole + " — " + DASH_UNSIGNED + unchecked;
}

/**
 * The unsigned lines with words (med_list.js's `medLines`, in list order), each its entry's words
 * (`entryWords`) and its button (`unsignedButton`); one with a warning carries "warning" first.
 */
function drawDashUnsigned() {
  const items = listedUnsigned().map((line) => {
    const words = unsignedWords(line);
    const shown = entryWords(line);
    const li = cell("li", shown);
    if (unsignedWarnings(line).length > 0) {
      li.append(" ", warningButton(words, () => {
        const item = unsignedItemOf(line.id);
        if (item) focusInTab(item);
      }));
    }
    li.append(" ", unsignedButton(line, shown));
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
