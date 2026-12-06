// Move a misfiled note to the right chart (reattribution slice 5a, #1219): the "Move to the correct
// patient" row under each note, "Withdraw the move", and the marks a move leaves on both charts.
//
// On paper: a sheet filed in the wrong folder is taken out and filed in the right one, with a slip
// left behind; when a second person must agree, it waits, clipped to a "to be moved" slip, until
// they initial it or the first person tears the slip up. Here the move is one signed event and the
// node decides whether it takes effect at once or waits (cairn-gui-tauri's
// `reattribution/move_note.rs`, which words every outcome).
//
// What is decided elsewhere, not in this file: which charts are offered (this terminal's charts
// opened in this sitting, without the open record's own: `reattribution/destinations.rs`), every
// sentence of every mark (`reattribution/marks_view.rs`, and `exception_view.rs` for a move
// declined, taken back or uncounted: chart A never names chart B, nor B A), and every outcome and
// refusal. What IS decided here, each pinned in notes_move_webview_tests.rs:
//  - No destination is preselected, and Move does nothing until one is picked. That is the safety,
//    not a confirmation dialog (principle 3: a dialog is a step paper never charges).
//  - A peer's text (the mover's reason, the floor's reasons) is never joined into a sentence: it is
//    drawn as text in an element of its own, after a "Why: " label this file writes (`whyLine`).
//  - A refusal saying "The list has been read again." and an outcome NOT known are both followed by
//    a re-read of the chart (`behindTheRecord`), so the sentence is true and nothing is guessed.
//
// Classic script, loaded right after notes_discard.js, sharing main.js's `el`, `cell`, `setMessage`,
// `invoke`, `refresh`, `displayedPatient`, `renderedCharts`; notes.js's `noteDraft`, `notesRevision`,
// `signInFlight`, `noteStatus`; signer.js's credential helpers; funnel.js's `failureText` and its
// chart opener; chart_stale.js's `behindTheRecord`; leave_chart.js's `chartAct` and `closing`; person_menu.js's
// `refreshMenuCount`; and the save queues' waits (notes_save.js, med_list.js), all read only when a
// chart is read or a button pressed, long after every script has loaded. notes_compound.js's
// `withButtons` appends `moveControls`; notes.js's `renderNotes` calls `renderMoveMarks` and its
// `clearNotes` calls `clearMoveMarks`.
"use strict";

/** Counts the rows opened, so each row's radios form their own group and its ids are unique. */
let moveRowCount = 0;
/** What "Open …" says when a new note is being written: one draft at a time, so it waits. */
const OPEN_WAITS_FOR_DRAFT = "Sign or discard the note being written first, then open the chart.";
/**
 * The note read an outcome on screen must outlive (the act's own re-read), or null when none is
 * shown. The rule: an outcome stays through the act's own re-read and goes with the first note pane
 * drawn from a read sent after it, because that read shows the record as it is now, and the
 * outcome ("Not moved yet…", "Moved.") may no longer be true.
 */
let moveOutcomeRead = null;

/**
 * Where the note on screen may be moved: `{ rows, sentence }`, each row a person row (`row`) and
 * when it was opened here (`opened`). `patientId` is the chart on screen; the backend refuses any
 * other. Every row is then openable, as a search's rows are.
 */
async function loadMoveDestinations(patientId) {
  return invoke("move_destinations", { patientId });
}

/**
 * File the move: `args` is `{ patientId, eventId, to, reason, credential }`. Answers a MoveReport
 * `{ text, waits, reasons, behind_the_record }`, or rejects with an ErrorView.
 */
async function sendMove(args) {
  return invoke("move_note", args);
}

/**
 * Withdraw a move waiting on this chart: `args` is `{ patientId, moveId, credential }`. Answers
 * `{ text, behind_the_record }`, or rejects with an ErrorView.
 */
async function sendWithdraw(args) {
  return invoke("withdraw_note_move", args);
}

/**
 * What one compound note shows of moves, appended after its other buttons (notes_compound.js's
 * `withButtons`): a note that arrived here says so, with the mover's reason; a note whose move
 * waits says so, with its reason and "Withdraw the move"; any other note offers "Move to the
 * correct patient". The buttons follow the other notes' buttons' rule: none while the editor holds
 * a draft (one strip credential serves one act). A draft is never given these: it is not an event.
 */
function moveControls(compound) {
  const nodes = [];
  if (compound.moved_here) {
    const mark = compound.moved_here;
    nodes.push(cell("p", mark.words), whyLine(mark.reason));
  }
  nodes.push(...noteMoveMarks(compound));
  if (compound.move_waiting) {
    const waiting = compound.move_waiting;
    nodes.push(cell("p", waiting.words), whyLine(waiting.reason));
    if (noteDraft === null) nodes.push(withdrawButton(compound));
  } else if (compound.can_move && noteDraft === null) {
    nodes.push(moveButton(compound));
  }
  return nodes;
}

/**
 * The three marks a move can leave on a note without being an act (Rust words each, with the
 * mover's reason): declined, countersigned then withdrawn ("returned"), and arrived with no
 * countersignature that counts. Same shape as `moved_here`: the sentence, then "Why: " and the
 * reason in its own element. No button: there is nothing to press.
 */
function noteMoveMarks(compound) {
  const nodes = [];
  for (const mark of [compound.move_declined, compound.move_returned, compound.moved_here_uncounted]) {
    if (mark) nodes.push(cell("p", mark.words), whyLine(mark.reason));
  }
  return nodes;
}

/** "Why: " and a peer's text, the text set as text in an element of its own. */
function whyLine(text) {
  const line = cell("p", "", { class: "move-why" });
  line.append(cell("span", "Why: "), cell("span", text, { class: "note-text" }));
  return line;
}

/** "Move: " and the move's own id (how a clerk finds the move at the CLI), set as text. */
function moveIdLine(id) {
  const line = cell("p", "", { class: "move-why" });
  line.append(cell("span", "Move: "), cell("span", id, { class: "move-id" }));
  return line;
}

/** "Move to the correct patient": opens (or closes again) the row under the note. */
function moveButton(compound) {
  const button = cell("button", "Move to the correct patient", {
    type: "button",
    "aria-label": "Move to the correct patient: " + compound.when,
    "aria-expanded": "false",
  });
  button.addEventListener("click", () => {
    const open = button.nextElementSibling;
    const opening = !(open && open.classList.contains("move-row"));
    if (opening) button.after(moveRow(compound));
    else open.remove();
    button.setAttribute("aria-expanded", String(opening));
  });
  return button;
}

/**
 * The row: a group of destination radios (none checked), "Another patient" and its search, the
 * reason (prefilled, editable) with the hint that it shows on both charts, what moving it means,
 * and Move. The sitting's destinations are read as the row opens; every row the node returns is
 * drawn (each was admitted to the list on screen the move is checked against).
 */
function moveRow(compound) {
  const n = ++moveRowCount;
  const row = cell("div", "", { class: "move-row" });
  row.dataset.group = "move-to-" + n;
  const to = document.createElement("fieldset");
  to.append(
    cell("legend", "To:"),
    cell("ul", "", { class: "move-sitting" }),
    cell("ul", "", { class: "move-found" }),
    cell("p", "", { class: "move-list-status", hidden: "" }),
    cell("label", "Another patient:", { for: "move-search-" + n }),
    cell("input", "", { id: "move-search-" + n, class: "move-search", type: "text" }),
  );
  const search = cell("button", "Search", { type: "button" });
  search.addEventListener("click", () => void searchAnother(row));
  to.querySelector(".move-search").addEventListener("keydown", (e) => {
    if (e.key === "Enter") void searchAnother(row);
  });
  to.append(search, cell("p", "", { class: "move-search-status", hidden: "" }));
  const reason = cell("input", "", {
    id: "move-reason-" + n,
    class: "move-reason",
    type: "text",
    "aria-describedby": "move-hint-" + n,
  });
  reason.value = "Filed in the wrong chart";
  const move = cell("button", "Move", { type: "button", "aria-label": "Move: " + compound.when });
  move.addEventListener("click", () => pressMove(compound, row));
  row.append(
    // A refusal that keeps the row is said FIRST, and focused: Tab from it walks the row in order
    // (the destinations, the search, the reason, Move), whatever the refusal asks to change.
    cell("p", "", { class: "move-said", hidden: "" }),
    to,
    cell("label", "Why:", { for: "move-reason-" + n }),
    reason,
    cell("p", "This reason is shown on both charts. Do not name the patient.", { id: "move-hint-" + n }),
    cell("p", "Everyone who can read the other chart will be able to read this note."),
    move,
  );
  void fillDestinations(row);
  return row;
}

/** Draw this sitting's charts as the row's first radios, or the node's sentence when there are none. */
async function fillDestinations(row) {
  const status = row.querySelector(".move-list-status");
  try {
    const view = await loadMoveDestinations(displayedPatient);
    const radios = view.rows.map((dest) => destinationRadio(row, dest.row, dest.opened));
    row.querySelector(".move-sitting").replaceChildren(...radios);
    setMessage(status, view.sentence);
  } catch (failure) {
    setMessage(status, failureText(failure));
  }
}

/**
 * One destination, a person row (`CandidateView`) drawn as the front door draws one (name with its
 * kind, age, identity trust), then `tail` when there is one (when it was opened here, or a linked
 * row's label): a radio in the row's group, never checked, whose value is the chart to move to.
 */
function destinationRadio(row, candidate, tail) {
  const input = cell("input", "", { type: "radio", name: row.dataset.group, value: candidate.patient_id });
  input.dataset.name = candidate.name; // for the "Open …" offer after the move
  const text = candidate.name + " — " + candidate.age + " — identity " + candidate.trust;
  const label = cell("label", tail ? text + " — " + tail : text);
  label.prepend(input);
  const li = document.createElement("li");
  li.append(label);
  return li;
}

/**
 * "Another patient": the link panel's own search (`link_search`: it leaves this record's charts
 * out and admits its rows to the list on screen the move is checked against). A result row is a
 * person; its radio's value is the chart opening that person would open, the first member.
 */
async function searchAnother(row) {
  // Per row, not one counter: two Move rows can be open, and each drops only its OWN older answer.
  const revision = Number(row.dataset.searchRevision || 0) + 1;
  row.dataset.searchRevision = String(revision);
  const form = { revision, raw_name: row.querySelector(".move-search").value, birth_date: "" };
  const found = row.querySelector(".move-found");
  const status = row.querySelector(".move-search-status");
  if (!form.raw_name.trim()) {
    found.replaceChildren();
    setMessage(status, "");
    return;
  }
  try {
    const answer = await invoke("link_search", { form, charts: renderedCharts || [] });
    if (String(revision) !== row.dataset.searchRevision) return; // a newer search is on its way
    const radios = answer.people.map((person) => destinationRadio(row, person.members[0], person.label));
    found.replaceChildren(...radios);
    setMessage(status, answer.summary);
  } catch (failure) {
    if (String(revision) !== row.dataset.searchRevision) return;
    found.replaceChildren();
    setMessage(status, failureText(failure));
  }
}

/**
 * A press of Move. Nothing until a destination is checked, while the editor holds a draft, or while
 * another act is in flight. Then one act in flight (`chartAct`): the move with the strip's
 * credential, the strip cleared both ways out, Rust's words said in the notes' live region. A
 * refusal that filed nothing and leaves the screen true keeps the row open, its words in the row,
 * for another pick. Every other answer (moved, waiting, NOT known, or a refusal saying the list
 * is read again) is said beside the slips, with the floor's reasons when it waits and "Open …"
 * when it moved, and the chart is read again: that read shows where the note now is.
 */
function pressMove(compound, row) {
  const picked = row.querySelector("input[type=radio]:checked");
  if (picked === null || noteDraft !== null || signInFlight()) return;
  const patient = displayedPatient;
  const reason = row.querySelector(".move-reason").value;
  const destination = { chartId: picked.value, name: picked.dataset.name };
  void chartAct(async () => {
    clearMoveOutcome();
    let said;
    let behind = null;
    let report = null;
    try {
      report = await sendMove({
        patientId: patient,
        eventId: compound.root_event_id,
        to: picked.value,
        reason,
        credential: signerCredential(),
      });
      clearSigner(true);
      said = report.text; // worded in Rust: `reattribution::move_note`
      behind = report.behind_the_record;
    } catch (failure) {
      clearSigner();
      said = failureText(failure); // already a whole sentence in Rust's words
      behind = behindTheRecord(failure);
    }
    noteStatus(said);
    if (report === null && !behind) {
      // Refused, nothing filed, and the screen is still true: the row stays for another pick.
      // Focus goes to the reason it was refused (WebKit gives a clicked button no focus to keep).
      const refusal = row.querySelector(".move-said");
      setMessage(refusal, said);
      refusal.tabIndex = -1;
      refusal.focus();
      return;
    }
    const outcome = [cell("p", said)];
    if (report !== null) outcome.push(...report.reasons.map(whyLine));
    if (report !== null && !report.waits && !behind) outcome.push(openOffer(destination));
    showMoveOutcome(outcome);
    await refresh(said, behind);
  }, "note-status");
}

/** The "Withdraw the move" button; its accessible name says which note, as Move's does. */
function withdrawButton(compound) {
  const button = cell("button", "Withdraw the move", {
    type: "button",
    "aria-label": "Withdraw the move: " + compound.when,
  });
  button.addEventListener("click", () => withdrawMove(compound.move_waiting));
  return button;
}

/**
 * A press of "Withdraw the move" (the slip torn up): one act in flight, the strip's credential,
 * the strip cleared both ways, Rust's words said, and the chart read again on every path, so the
 * note shows Move again, or what the record now holds.
 */
function withdrawMove(waiting) {
  if (noteDraft !== null || signInFlight()) return;
  const patient = displayedPatient;
  void chartAct(async () => {
    clearMoveOutcome();
    let said;
    let behind = null;
    try {
      const report = await sendWithdraw({
        patientId: patient,
        moveId: waiting.move_id,
        credential: signerCredential(),
      });
      clearSigner(true);
      said = report.text;
      behind = report.behind_the_record;
    } catch (failure) {
      clearSigner();
      said = failureText(failure);
      behind = behindTheRecord(failure);
    }
    noteStatus(said);
    showMoveOutcome([cell("p", said)]);
    await refresh(said, behind);
  }, "note-status");
}

/**
 * "Open {name}" after a move took effect: the destination, opened as any shown chart is (it was
 * admitted to the list on screen by the row that offered it). Not through `closeChart`, whose
 * `close_chart` forgets that list. So the open is itself ONE act in flight (`chartAct`): no other
 * act can start on this chart while it runs (its answer would land under the next chart's header,
 * #1130), and a second click does nothing. Inside it, nothing happens while a draft is in the
 * editor; every pending save of this chart is sent and lands first; and the open goes ahead only if
 * that draft-free chart is still the one on screen AND no close is under way. A close started
 * meanwhile (the idle re-lock, a who's-here switch, the person menu) waits for this act
 * (`signsSettled`), while `openChart` waits for the close (`await closing`): opening then would
 * deadlock both, so the open gives way and the close goes ahead. The person menu's count is read
 * again after, as a close reads it.
 */
function openOffer(destination) {
  const button = cell("button", "Open " + destination.name, { type: "button" });
  button.addEventListener("click", () => openDestination(destination));
  return button;
}

function openDestination(destination) {
  const patient = displayedPatient;
  if (noteDraft !== null) return noteStatus(OPEN_WAITS_FOR_DRAFT);
  void chartAct(async () => {
    await flushMedLines();
    await Promise.all([notesSaved(), medListSaved()]);
    if (displayedPatient === patient && noteDraft !== null) return noteStatus(OPEN_WAITS_FOR_DRAFT);
    if (displayedPatient !== patient || noteDraft !== null || closing !== null) return;
    await openChart(destination.chartId, "note-status");
    void refreshMenuCount(); // person_menu.js: as `leaveChart` does when a chart leaves
  }, "note-status");
}

/**
 * Show an act's outcome beside the slips and move focus to its first line. Called right BEFORE
 * the act's `refresh`, whose note read is therefore `notesRevision + 1`: the outcome outlives that
 * read's drawing and no other (`moveOutcomeRead`).
 */
function showMoveOutcome(nodes) {
  const region = el("note-move-outcome");
  region.replaceChildren(...nodes);
  region.hidden = false;
  moveOutcomeRead = notesRevision + 1;
  nodes[0].tabIndex = -1;
  nodes[0].focus();
}

function clearMoveOutcome() {
  el("note-move-outcome").replaceChildren();
  el("note-move-outcome").hidden = true;
  moveOutcomeRead = null;
}

/**
 * Draw the marks that sit beside the notes rather than on one (Rust's `NotePane.moves`): a slip
 * for each statement moved away, with the mover's reason, and one line for each note waiting to
 * be moved here. An outcome on screen goes once a read sent after the act's own is drawn.
 */
function renderMoveMarks(pane) {
  // `renderNotes` draws only the newest read sent, so `notesRevision` is the read being drawn.
  if (moveOutcomeRead !== null && notesRevision > moveOutcomeRead) clearMoveOutcome();
  el("note-slips").replaceChildren(...pane.moves.slips.map(slipItem));
  el("note-arriving").replaceChildren(...pane.moves.arriving.map((line) => cell("p", line)));
  el("note-move-exceptions").replaceChildren(...pane.moves.exceptions.map(exceptionItem));
}

/**
 * One line of what a move left that is neither a slip nor an arrival (Rust's `exceptions`): the
 * sentence, then "Why: " and the reason and "Move: " and the id, each only when there is one (a
 * taken-back line has neither). Text only; no button.
 */
function exceptionItem(line) {
  const li = document.createElement("li");
  li.append(cell("p", line.words));
  if (line.reason !== null) li.append(whyLine(line.reason));
  if (line.move_id !== null) li.append(moveIdLine(line.move_id));
  return li;
}

function slipItem(slip) {
  const li = document.createElement("li");
  li.append(cell("p", slip.words), whyLine(slip.reason), moveIdLine(slip.move_id));
  return li;
}

/** Take the marks and the last outcome down with the chart (notes.js's `clearNotes`). */
function clearMoveMarks() {
  el("note-slips").replaceChildren();
  el("note-arriving").replaceChildren();
  el("note-move-exceptions").replaceChildren();
  clearMoveOutcome();
}
