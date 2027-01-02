// The move sheet's other half (reattribution slices 5a and 5c-2, #1219, #1302): the chart the
// entries go to, the press, and what it did. move_sheet.js draws the entries.
//
// What is decided elsewhere (cairn-gui-tauri's `reattribution/`): which charts are offered (those
// opened at this terminal in this sitting, without the open record's own, or a search:
// `destinations.rs`), every verdict on the press and every word about what it did
// (`move_entries.rs`), and what the check of the right chart found (`after_move.rs`). What IS decided
// here, each pinned in move_sheet_to_webview_tests.rs:
//  - No destination is preselected, and the press does nothing until one is picked. That is the
//    safety, not a confirmation dialog (principle 3: a dialog is a step paper never charges).
//  - A person's text (a name, an entry's words, the floor's reasons) is never joined into a
//    sentence: it is drawn as text in an element of its own.
//  - A refusal filed nothing, so the sheet stays open and names the entry it is about. One saying
//    the sheet "has been read again" is followed by that re-read (`refresh`). An outcome NOT known
//    closes the sheet, as a move does: what it lists may have moved already.
//
// Classic script, loaded right after move_sheet.js, sharing main.js's `el`, `cell`, `setMessage`,
// `invoke`, `refresh`, `say`, `displayedPatient` and `renderedCharts`; notes.js's `noteDraft`,
// `notesRevision` and `signInFlight`; signer.js's credential helpers; funnel.js's `failureText` and
// `openChart`; chart_stale.js's `behindTheRecord`; leave_chart.js's `chartAct` and `closing`;
// person_menu.js's `refreshMenuCount`; record_status.js's `whyLine` and `syncStatusButtons`; and the
// save queues' waits (notes_save.js, med_list.js): all read only when a button is pressed or a chart
// is read, long after every script has loaded. notes.js's `renderNotes` and `clearNotes` take an
// outcome down (`clearMoveOutcome`).
"use strict";

/** What "Open …" says when a note is being written: one draft at a time, so it waits. */
const OPEN_WAITS_FOR_DRAFT = "Sign or discard the note being written first, then open the chart.";
/** The bottom line's word that the check of the right chart has something to say. */
const CHECK_THE_OTHER_CHART = "Check the medicines on the other chart against its allergies.";
/**
 * The note read an outcome on screen must outlive (the act's own re-read), or null when none is
 * shown. The rule: an outcome stays through the act's own re-read and goes with the first note pane
 * drawn from a read sent after it, because that read shows the record as it is now, and the
 * outcome ("Not moved yet…", "Moved…") may no longer be true. notes.js's `renderNotes` applies it:
 * it draws only the newest read sent, so `notesRevision` is then the read being drawn.
 */
let moveOutcomeRead = null;
/** The newest search for another patient started; an older answer is dropped. */
let moveSearchRevision = 0;

/** Draw this sitting's other charts as the first radios, or the node's sentence when there are none. */
async function fillDestinations() {
  const sheet = moveSheet;
  const current = () => moveSheet === sheet; // closed, or opened again, meanwhile: its own read speaks
  const status = el("move-sitting-status");
  try {
    const view = await invoke("move_destinations", { patientId: displayedPatient });
    if (!current()) return;
    el("move-sitting").replaceChildren(...view.rows.map((dest) => destinationRadio(dest.row, dest.opened)));
    setMessage(status, view.sentence);
  } catch (failure) {
    if (current()) setMessage(status, failureText(failure));
  }
}

/**
 * One destination, a person row (`CandidateView`) drawn as the front door draws one (name with its
 * kind, age, identity trust), then `tail` when there is one (when it was opened here, or a linked
 * row's label): a radio, never checked, whose value is the chart to move to.
 */
function destinationRadio(candidate, tail) {
  const input = cell("input", "", { type: "radio", name: "move-to", value: candidate.patient_id });
  input.dataset.name = candidate.name; // for the words after the move, and its "Open …"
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
async function searchAnother() {
  const revision = ++moveSearchRevision;
  const form = { revision, raw_name: el("move-search").value, birth_date: "" };
  let people = [];
  let said = "";
  if (form.raw_name.trim()) {
    try {
      const answer = await invoke("link_search", { form, charts: renderedCharts || [] });
      people = answer.people;
      said = answer.summary;
    } catch (failure) {
      said = failureText(failure);
    }
    if (revision !== moveSearchRevision) return; // a newer search is on its way, or the sheet closed
  }
  el("move-found").replaceChildren(...people.map((person) => destinationRadio(person.members[0], person.label)));
  setMessage(el("move-search-status"), said);
  syncMoveSheet(); // a picked row may have gone with the last results
}

/** The destination picked, `{ chartId, name }`, or null. */
function pickedDestination() {
  const picked = el("move-to").querySelector("input[type=radio]:checked");
  return picked === null ? null : { chartId: picked.value, name: picked.dataset.name };
}

/** The sheet closed: no destination, search or refusal waits for the next one. */
function clearDestinations() {
  moveSearchRevision += 1;
  el("move-search").value = "";
  for (const id of ["move-sitting", "move-found"]) el(id).replaceChildren();
  for (const id of ["move-sitting-status", "move-search-status", "move-said"]) setMessage(el(id), "");
}

/**
 * "Sign and move": one act in flight (`chartAct`), the strip's credential, the strip cleared both
 * ways out, and Rust's words said. A refusal keeps the sheet open; anything else closes it and puts
 * the outcome on the page, with focus. The chart is read again unless nothing was filed and the
 * screen is still true.
 */
function signAndMove() {
  const destination = pickedDestination();
  if (moveSheet === null || signInFlight() || moveWaitsFor() !== null) return;
  const patient = displayedPatient;
  const ticked = tickedEntries();
  void chartAct(async () => {
    setMessage(el("move-said"), "");
    let said;
    let behind = null;
    let report = null;
    let about = null;
    try {
      report = await invoke("move_entries", {
        patientId: patient,
        to: destination.chartId,
        reason: el("move-reason").value,
        entries: ticked.map((li) => ({ events: li.dataset.events.split(" "), doseReceivedBy: doseOf(li) })),
        credential: signerCredential(),
      });
      clearSigner(true);
      said = outcomeInShort(report);
      behind = report.behind_the_record;
    } catch (failure) {
      console.error(failure);
      clearSigner();
      said = failureText(failure); // already a whole sentence in Rust's words
      behind = behindTheRecord(failure);
      about = ticked[failure && failure.entry] || null;
    }
    say(said); // in the bottom line too, which outlives both
    if (report === null && behind !== "unknown") {
      sayInSheet(said, about);
      if (!behind) return said;
    } else {
      closeMoveSheet(false);
      showMoveOutcome(report === null ? [cell("p", said)] : outcomeLines(report, ticked, destination));
    }
    await refresh(said, behind);
    return said; // for a switch of who's here, which takes the page's own words away
  }, "outcome");
  syncStatusButtons(); // down at once, and back when it settles
}

/**
 * Say a refusal at the top of the sheet, with the entry it is about (`li`, as it was drawn when the
 * press was made), and focus it: Tab from it walks the sheet in order, whatever it asks to change.
 */
function sayInSheet(said, li) {
  const refusal = el("move-said");
  refusal.replaceChildren(cell("p", said), ...(li === null ? [] : [wordsOf(li)]));
  refusal.hidden = false;
  refusal.focus();
}

/** What an entry is and its words, copied as text from the sheet's line for it. */
function wordsOf(li) {
  const words = document.createElement("div");
  for (const part of li.querySelectorAll(".move-head, .move-line")) {
    words.append(cell("p", part.textContent, { class: part.className }));
  }
  return words;
}

/**
 * The outcome for the bottom line, which is all that is left of it when the chart closes at once (a
 * who's-here switch, the re-lock). It names no patient and no drug, so it only says that the other
 * chart has to be looked at; `outcomeLines` says why, in the region that goes with the chart.
 */
function outcomeInShort(report) {
  const { check } = report;
  const words = [report.text.replace(/:$/, ".")]; // the list its colon leads is not here
  if (check === null) return words[0];
  if (check.found.length + check.unchecked.length > 0) words.push(CHECK_THE_OTHER_CHART);
  return words.concat(check.notes).join(" ");
}

/**
 * The outcome: Rust's sentence (`reattribution::move_entries`), each entry that waits with the
 * floor's reasons, what to look at on the right chart, and "Open …" once anything is there.
 */
function outcomeLines(report, ticked, destination) {
  const lines = [cell("p", report.text)];
  for (const wait of report.waits) lines.push(wordsOf(ticked[wait.entry]), ...wait.reasons.map(whyLine));
  if (report.check !== null) lines.push(...checkLines(report.check, destination.name));
  if (report.moved) lines.push(openOffer(destination));
  return lines;
}

/**
 * What the check of the right chart (Rust's `CheckView`) says. A newly written medication line is
 * checked against the allergies before it is signed; a moved one skips that check, so it is made
 * after the move and said here.
 */
function checkLines(check, name) {
  const lines = [];
  const list = (lead, items) => {
    const said = cell("p", lead + " ", { class: "allergy-prominent" });
    said.append(cell("span", name));
    const ul = document.createElement("ul");
    ul.append(...items);
    lines.push(said, ul);
  };
  if (check.found.length > 0) {
    list("Check these medicines on the chart of", check.found.map((found) => {
      const li = cell("li", "");
      li.append(cell("span", found.drug, { class: "move-head" }));
      li.append(...found.warnings.map((warning) => cell("span", warning, { class: "move-line" })));
      return li;
    }));
  }
  if (check.unchecked.length > 0) {
    list("Not checked against the allergies on the chart of", check.unchecked.map((drug) => cell("li", drug)));
  }
  return lines.concat(check.notes.map((note) => cell("p", note)));
}

/** "Open {name}", offered once a move has taken effect: `openDestination` says how it opens. */
function openOffer(destination) {
  const button = cell("button", "Open " + destination.name, { type: "button" });
  button.addEventListener("click", () => openDestination(destination));
  return button;
}

/**
 * Open the destination after a move took effect, as any shown chart is opened (it was
 * admitted to the list on screen by the sheet that offered it). Not through `closeChart`, whose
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
function openDestination(destination) {
  const patient = displayedPatient;
  if (noteDraft !== null) return say(OPEN_WAITS_FOR_DRAFT);
  void chartAct(async () => {
    await flushMedLines();
    await Promise.all([notesSaved(), medListSaved()]);
    if (displayedPatient === patient && noteDraft !== null) return say(OPEN_WAITS_FOR_DRAFT);
    if (displayedPatient !== patient || noteDraft !== null || closing !== null) return;
    await openChart(destination.chartId, "outcome");
    void refreshMenuCount(); // person_menu.js: as `leaveChart` does when a chart leaves
  }, "outcome");
}

/**
 * Show a move's outcome where the sheet was, and move focus to it. Called right BEFORE the act's
 * `refresh`, whose note read is therefore `notesRevision + 1`: the outcome outlives that read's
 * drawing and no other (`moveOutcomeRead`).
 */
function showMoveOutcome(nodes) {
  const region = el("move-outcome");
  region.replaceChildren(...nodes);
  region.hidden = false;
  moveOutcomeRead = notesRevision + 1;
  region.focus();
}

function clearMoveOutcome() {
  el("move-outcome").replaceChildren();
  el("move-outcome").hidden = true;
  moveOutcomeRead = null;
}

el("move-search-go").addEventListener("click", () => void searchAnother());
el("move-search").addEventListener("keydown", (event) => {
  if (event.key === "Enter") void searchAnother();
});
el("move-sign").addEventListener("click", signAndMove);
