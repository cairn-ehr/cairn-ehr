// The move sheet (reattribution slice 5c-2, #1302): what was entered on the wrong chart, and what
// of it goes to the right one with a single signature. "Wrong chart?" beside the patient's name
// opens it with the entries of ONE opening of the chart ticked (the one the person last worked in,
// `sheet_view.rs`); "Move to the correct patient" on an entry opens it with that entry ticked.
//
// On paper: one's own sheets are taken out of the wrong folder, filed in the right one, and a
// signed line is left where they were. Three acts, however many sheets; here one.
//
// This file draws what may move and says what the press still waits for; where it goes, the press
// and its outcome are move_sheet_to.js's. What is decided elsewhere (cairn-gui-tauri's
// `reattribution/sheet_view.rs`): which entries are listed, which are ticked, what stays, why, and
// every word about an entry. What IS decided here, each pinned in move_sheet_webview_tests.rs:
//  - The sheet stands in the page above the tabs, never in a dialog: the passphrase is typed in
//    the signer strip, outside it.
//  - No answer to "who received the dose?" is given for the clinician, and any answer but "the
//    patient on the other chart" takes the line off the move and says why.
//  - Once the sheet has been read, the ticks are the clinician's: reading it again ticks nothing
//    for them, whatever has changed.
//  - A person's text (an entry's words, a name) is drawn as text in an element of its own.
//
// Classic script, loaded right after notes_discard.js, sharing main.js's `el`, `cell`,
// `setMessage`, `invoke`, `say` and `displayedPatient`; notes.js's `noteDraft`, `signInFlight` and
// `signsSettled`; chart_stale.js's `sentences`; the save queues' waits (notes_save.js,
// med_list.js); dashboard.js's `focusInTab`; funnel.js's `failureText`;
// whos_here.js's `claimAsked` and `askWhosHere`; record_status.js's `rowHolding`,
// `syncStatusButtons` and `closeRecordStatus`: all read only when a chart is read or a button
// pressed, long after every script has loaded. notes_compound.js, allergy_overlays.js and main.js
// draw a `moveButton`; record_status.js's `readRecordStatus` calls `readMoveSheet` (and is called
// after every note, allergy or medication act that is signed), and its `syncStatusButtons` calls
// `syncMoveSheet`; notes.js's `clearNotes` calls `closeMoveSheet`.
"use strict";

/** What the reason starts as. The clinician may change it; both charts show it. */
const MOVE_REASON = "Filed in the wrong chart";
/** Shown until the first answer: an empty sheet would read as "nothing to move". */
const SHEET_READING = "Reading what was entered on this chart…";
/** Each thing "Sign and move" still waits for. */
const ADDING_TO_A_NOTE = "First sign or discard what you are adding to a note on this chart.";
const NO_DESTINATION = "Pick the patient it belongs to.";
const NOTHING_TICKED = "Tick what is to be moved.";
const DOSE_UNANSWERED = "Say who received each dose recorded as given.";
const NO_REASON = "Say why it is being moved.";
/** Leads the names of entries that came onto the open sheet and are not ticked. */
const NEW_HERE = "New on this sheet since you opened it, and not ticked: ";
/** Why pressing "Wrong chart?" or a Move opened nothing. */
const ACT_IN_FLIGHT = "Something on this chart is still being signed or saved. Press again when that is done.";

/**
 * The open sheet, or null: `entry`, the event or medication thread whose Move was pressed (null for
 * "Wrong chart?"); `opener`, the button pressed; and `seen`, null until the sheet has been read,
 * then what the clinician last had for each event drawn (`rememberTicks`). Replaced on each
 * opening, so a late answer knows its sheet is gone.
 */
let moveSheet = null;
/** The newest read of the sheet started; an older answer is dropped. */
let moveSheetRevision = 0;
/** Counts the dose questions drawn, so each one's radios form a group of their own. */
let moveDoseCount = 0;

/**
 * "Move to the correct patient" for `entry` (an event, or a medication line's thread); `name` says
 * which entry, for a screen reader: a list is otherwise a list of identical buttons.
 */
function moveButton(entry, name) {
  const button = cell("button", "Move to the correct patient", {
    type: "button",
    class: "move-open", // style.css: drawn as its siblings on an allergy line
    "aria-label": "Move to the correct patient: " + name,
  });
  button.addEventListener("click", () => openMoveSheet(entry, button));
  return button;
}

/**
 * Say that nothing opened because an act is in flight. ADDED to the bottom line, never put in its
 * place: that act may already have said its report there while its re-read is still out, and a
 * partial sign-off's report must never be replaced (#808, ADR-0060; dash_meds.js does the same).
 * Taken down again once the act is done, if the line still ends with it: "still being signed"
 * would then be untrue.
 */
function sayActInFlight() {
  const line = el("outcome").textContent;
  if (!line.endsWith(ACT_IN_FLIGHT)) say(sentences(line, ACT_IN_FLIGHT));
  void signsSettled().then(() => {
    const now = el("outcome").textContent;
    if (now.endsWith(ACT_IN_FLIGHT)) say(now.slice(0, -ACT_IN_FLIGHT.length).trimEnd());
  });
}

/**
 * Open the sheet for `entry`, or for "Wrong chart?" (`null`), replacing one already open. It lists
 * what the person here entered, so somebody must have said who is here: if nobody has, the picker
 * asks first. Nothing opens while an act is in flight, and it says so: opening would take down the
 * outcome of a move just pressed.
 */
function openMoveSheet(entry, opener) {
  if (displayedPatient === null) return;
  if (signInFlight()) return sayActInFlight();
  if (!claimAsked()) {
    askWhosHere(() => openMoveSheet(entry, opener));
    return;
  }
  closeMoveSheet(false);
  clearMoveOutcome(); // move_sheet_to.js
  closeRecordStatus(false); // its panel lies over the page, and would hide the sheet
  moveSheet = { entry, opener, seen: null };
  el("move-reason").value = MOVE_REASON;
  el("move-sheet").hidden = false;
  drawMoveSheet({ groups: [], stays: [], notices: [SHEET_READING] });
  el("move-sheet-heading").focus();
  void fillDestinations(); // move_sheet_to.js
  void readMoveSheet();
}

/**
 * Close the sheet, moving nothing, and empty it: one patient's entries never wait under another's
 * name. `focusBack`: focus returns to the button that opened it, or, when a re-read has re-made
 * that button or its tab is not showing, to "Wrong chart?".
 */
function closeMoveSheet(focusBack) {
  if (moveSheet === null) return;
  const { opener } = moveSheet;
  moveSheet = null;
  moveSheetRevision += 1; // a read in flight draws nothing
  el("move-sheet").hidden = true;
  for (const id of ["move-notices", "move-groups", "move-stays"]) el(id).replaceChildren();
  clearDestinations(); // move_sheet_to.js
  if (!focusBack) return;
  opener.focus();
  if (document.activeElement !== opener) el("wrong-chart").focus();
}

/**
 * Read the open sheet, and draw it; does nothing while none is open. Called when it opens, and by
 * record_status.js's `readRecordStatus` whenever something on the chart may have changed: a note
 * just signed can move too. What is typed and not yet saved is sent first, so that unsigned work is
 * listed as staying behind. A read or a drawing that failed leaves no entry up, and so nothing to
 * press: an old list must not stand for the present one.
 */
async function readMoveSheet() {
  if (moveSheet === null) return;
  const patient = displayedPatient;
  const { entry } = moveSheet;
  const revision = ++moveSheetRevision;
  try {
    await Promise.all([noteUnsaved ? saveNoteNow() : notesSaved(), flushMedLines()]);
    await medListSaved();
    if (revision !== moveSheetRevision) return;
    const view = await invoke("move_sheet", { patientId: patient, entry });
    if (revision !== moveSheetRevision) return;
    drawMoveSheet(view);
    moveSheet.seen = moveSheet.seen || new Map(); // from here on the ticks are the clinician's
  } catch (failure) {
    console.error(failure);
    if (revision !== moveSheetRevision) return;
    drawMoveSheet({ groups: [], stays: [], notices: [failureText(failure)] });
  }
}

/**
 * Keep what the clinician has for each entry on the sheet, before it is drawn again. By event, and
 * outside the page: an entry may come back with one event more, or after a read that failed, or
 * once somebody has finished adding to it.
 */
function rememberTicks() {
  if (moveSheet.seen === null) return;
  for (const li of sheetEntries()) {
    const was = {
      events: li.dataset.events,
      ticked: tickOf(li).checked,
      dose: doseOf(li),
      arrived: li.dataset.arrived === "true",
    };
    for (const id of li.dataset.events.split(" ")) moveSheet.seen.set(id, was);
  }
}

/**
 * The tick and the answer about doses that `entry` is drawn with. Rust's tick stands on the first
 * drawing only. After that nothing is ticked for the clinician: an entry keeps what they last had,
 * and one that was not there before (`arrived`) comes unticked, because they have looked the sheet
 * over and it would leave unseen with the rest (a note signed here meanwhile may well be this
 * patient's). `syncMoveSheet` names it until it is ticked. An answer holds for the very same
 * events only: one dose more is a new question.
 */
function standingChoice(entry) {
  if (moveSheet.seen === null) return { ticked: entry.ticked, dose: null, arrived: false };
  const was = entry.events.map((id) => moveSheet.seen.get(id)).filter(Boolean);
  const same = was.find((one) => one.events === entry.events.join(" "));
  return {
    ticked: was.length > 0 && was.every((one) => one.ticked),
    dose: same ? same.dose : null,
    arrived: was.every((one) => one.arrived), // true of none at all: nothing of it was here before
  };
}

/**
 * Draw a `move_sheet` answer (Rust's `SheetView`). The destination and the reason are not part of
 * it and stay as they are. Focus that was on something this re-makes goes to the heading, never to
 * the top of the page.
 */
function drawMoveSheet(view) {
  rememberTicks();
  const focusedIn = el("move-sheet").contains(document.activeElement);
  el("move-notices").replaceChildren(...view.notices.map((text) => cell("p", text)));
  el("move-groups").replaceChildren(...view.groups.map(groupBlock));
  el("move-stays").replaceChildren(...view.stays.map(stayItem));
  if (focusedIn && !el("move-sheet").contains(document.activeElement)) el("move-sheet-heading").focus();
  syncStatusButtons(); // record_status.js: each "Go to it" that leads somewhere, and the press
}

/** One group of entries (an opening of the chart, or the entry chosen), with "Tick these". */
function groupBlock(group) {
  const block = document.createElement("section");
  const list = document.createElement("ul");
  list.append(...group.entries.map(entryItem));
  block.append(cell("h3", group.heading));
  if (group.tick_these) {
    const tick = cell("button", "Tick these", { type: "button", "aria-label": "Tick these: " + group.heading });
    tick.addEventListener("click", () => {
      for (const li of list.children) tickOf(li).checked = !tickOf(li).disabled;
      syncMoveSheet();
    });
    block.append(tick);
  }
  block.append(list);
  return block;
}

/**
 * One entry: its tick, labelled with what it is and its words, then what somebody else put into it
 * (which moves too), then the question its given doses ask.
 */
function entryItem(entry) {
  const standing = standingChoice(entry);
  const li = cell("li", "", { class: "move-entry" });
  li.dataset.events = entry.events.join(" ");
  const tick = cell("input", "", { type: "checkbox", class: "move-tick" });
  li.dataset.arrived = String(standing.arrived);
  tick.checked = standing.ticked;
  const label = document.createElement("label");
  label.append(tick, cell("span", entry.head, { class: "move-head" }));
  label.append(...entry.lines.map((line) => cell("span", line, { class: "move-line" })));
  li.append(label);
  for (const text of entry.also) {
    const line = cell("p", "", { class: "move-also" });
    line.append(cell("span", "Also holds: "), cell("span", text));
    li.append(line);
  }
  if (entry.doses !== null) li.append(doseQuestion(entry.doses, tick, standing.dose, label));
  return li;
}

/**
 * "Who received the dose…?", with nothing chosen (ADR-0122): only the clinician knows, and a guess
 * would file a dose with a patient who never had it. Any answer but the patient on the other chart
 * takes the line off the move and says why; that one puts it on. `answered`: what the clinician had
 * answered on this same entry before the sheet was read again. `words`: the entry's own label (what
 * it is, and the drug), which the question is described by: two lines with a dose given in the same
 * minute ask in the same words, and someone tabbing into the answers must hear which medicine.
 */
function doseQuestion(doses, tick, answered, words) {
  const set = document.createElement("fieldset");
  const why = cell("p", "", { class: "move-dose-stays", role: "status", hidden: "" });
  const show = (choice) => {
    tick.disabled = choice.stays !== null;
    setMessage(why, choice.stays);
  };
  const name = "move-dose-" + ++moveDoseCount;
  words.id = name + "-of";
  set.setAttribute("aria-describedby", words.id);
  set.append(cell("legend", doses.question));
  for (const choice of doses.answers) {
    const radio = cell("input", "", { type: "radio", name, value: choice.value, class: "move-dose" });
    radio.addEventListener("change", () => {
      show(choice);
      tick.checked = !tick.disabled;
    });
    if (choice.value === answered) {
      radio.checked = true;
      show(choice);
    }
    const label = cell("label", choice.label);
    label.prepend(radio);
    set.append(label);
  }
  set.append(why);
  return set;
}

/** One thing that does not move: what it is, its words, why, and the way to it when it is on screen. */
function stayItem(stay) {
  const li = document.createElement("li");
  li.tabIndex = -1; // it takes the focus of a "Go to it" that no longer leads anywhere
  li.append(cell("p", stay.head, { class: "move-head" }));
  li.append(...stay.lines.map((line) => cell("p", line, { class: "move-line" })), cell("p", stay.why));
  if (stay.go_to.length > 0) {
    const go = cell("button", "Go to it", { type: "button", "aria-label": "Go to it: " + stay.head });
    go.dataset.act = "go-to"; // record_status.js's `syncStatusButtons` hides it while no row holds it
    go.dataset.ids = stay.go_to.join(" ");
    go.addEventListener("click", () => {
      const row = rowHolding(stay.go_to);
      if (row !== null) focusInTab(row); // the sheet stays open above it
    });
    li.append(go);
  }
  return li;
}

/** Every entry on the sheet, as its `<li>`. */
function sheetEntries() {
  return [...el("move-groups").querySelectorAll(".move-entry")];
}

function tickOf(li) {
  return li.querySelector(".move-tick");
}

/** The answer given to the dose question of `li`, or null: none given, or none asked. */
function doseOf(li) {
  const answer = li.querySelector(".move-dose:checked");
  return answer === null ? null : answer.value;
}

/** "Note 14:02": what an entry is, in Rust's words, none of them a person's text. */
function headOf(li) {
  return li.querySelector(".move-head").textContent;
}

/** The entries to be moved. */
function tickedEntries() {
  return sheetEntries().filter((li) => tickOf(li).checked);
}

/**
 * What the press still waits for, in the sheet's own order, or null when it may go. A draft that
 * ADDS to a note holds it up, because the note must not leave while it is being added to, and the
 * node knows of such a draft only once something in it was saved. Any other draft does not: the
 * note being written here stays, and the sheet says so.
 */
function moveWaitsFor() {
  if (noteDraft !== null && noteDraft.addendumTo !== null) return ADDING_TO_A_NOTE;
  if (pickedDestination() === null) return NO_DESTINATION;
  const ticked = tickedEntries();
  if (ticked.length === 0) return NOTHING_TICKED;
  const asked = (li) => li.querySelector(".move-dose") !== null;
  if (ticked.some((li) => asked(li) && doseOf(li) === null)) return DOSE_UNANSWERED;
  return el("move-reason").value.trim() === "" ? NO_REASON : null;
}

/**
 * Make the button say how many entries it moves, and the lines above it what came onto the sheet
 * unticked (or it would stay behind without a word) and what the press waits for. The button's words
 * are written only when they change: a press straight after typing the reason runs this between the
 * mouse going down and coming up, and WebKit drops the click when the text under it is replaced.
 */
function syncMoveSheet() {
  if (moveSheet === null) return;
  const count = tickedEntries().length;
  const waits = moveWaitsFor();
  const press = el("move-sign");
  const words = count === 0 ? "Sign and move" : "Sign and move " + count;
  if (press.textContent !== words) press.textContent = words;
  press.disabled = waits !== null || signInFlight();
  setMessage(el("move-waits"), waits);
  const left = sheetEntries().filter((li) => li.dataset.arrived === "true" && !tickOf(li).checked);
  setMessage(el("move-new"), left.length === 0 ? "" : NEW_HERE + left.map(headOf).join("; ") + ".");
}

el("wrong-chart").addEventListener("click", () => openMoveSheet(null, el("wrong-chart")));
// Neither Cancel nor Escape closes a sheet whose press is in flight: it would not stop the press.
el("move-cancel").addEventListener("click", () => {
  if (!signInFlight()) closeMoveSheet(true);
});
el("move-sheet").addEventListener("keydown", (event) => {
  if (event.key !== "Escape" || event.defaultPrevented || signInFlight()) return;
  event.preventDefault();
  closeMoveSheet(true);
});
// Every tick, answer and destination: each control's own listener has run by then.
el("move-sheet").addEventListener("change", syncMoveSheet);
el("move-reason").addEventListener("input", syncMoveSheet);
