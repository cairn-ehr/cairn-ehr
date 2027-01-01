// A note and all its later parts, drawn as ONE note (sign-in slice 3c-1), and "Add to this note".
//
// On paper, a note someone wrote more on — a second writer finishing it, a clinician adding a
// line an hour later — is one entry on the page, read serially: "Dr Herb, 19:30 …", what he
// wrote, "Dr Herb, 19:58 …", what he added. The node groups the signed events into such a
// compound and Rust words it (`notes_compound.rs`'s `CompoundView`, `notes_face.rs`): each part's
// "author, time and date" line above its text, the trouble under the first line when the
// signatures are not all well, and the audit trail at the foot, a "{n} parts" disclosure holding
// the state and each part's full byline (human pass, 2026-12-18). Every word is Rust's, set as text;
// only the "Add to this note", "Sign off this note" and "Co-sign as reviewed" buttons' labels and
// their accessible-name prefixes are this file's.
//
// "Add to this note" opens the editor on a fresh draft that names the compound's ROOT as the note
// it adds to (`noteDraft.addendumTo`); every save, Sign and Discard sends that target back, so a
// press inside the save debounce still makes an addendum. Pinned in
// notes_compound_webview_tests.rs.
//
// "Sign off this note" (slice 3c-2) is the co-signature at the foot of a paper page: one press
// signs every part of the note the presser has not yet signed. It sends back the part ids the
// pane SHOWED (`shown_parts`), so the node refuses a note that changed since it was read, rather
// than sign a part nobody saw. Pinned in notes_sign_off_webview_tests.rs.
//
// "Co-sign as reviewed" (slice 3c-3a) is a supervisor initialling a supervisee's entry as read,
// though no co-signature was owed. Its press is Sign off's, line for line (the same gate, flags,
// ids and re-read), but it settles with its OWN outcomes: it co-signs only the parts the presser's
// supervisees signed, never "every part". Pinned in notes_sign_off_webview_tests.rs.
//
// Classic script, loaded right before notes.js, sharing main.js's global scope (`cell`,
// `displayedPatient`, `invoke`, `refresh`), notes.js's `noteItem`, `noteDraft`,
// `startNote`, `noteStatus` and its in-flight flags (`noteSigning`, `noteSignInFlight`,
// `signInFlight`), signer.js's `signerCredential`/`clearSigner`, funnel.js's `failureText`,
// chart_stale.js's `behindTheRecord` and whos_here.js's `claimAsked`/`askWhosHere` — all read
// only when a chart is read or a button pressed, long after every script has loaded.
"use strict";

/**
 * One note (Rust's `CompoundView`), one part or many, as paper reads it: for each part its
 * "author, time and date" line, then its text exactly as typed; under the first line, the
 * trouble when Rust says the signatures are not all well (an unsigned part, a co-sign owed),
 * so it is never hidden in the trail; then, at the foot, the audit trail — a `<details>`
 * disclosure (keyboard-operable by default, closed until opened) holding the state and each part
 * drawn as the note it is (`noteItem`: its text, then its full byline). Its buttons follow
 * (`withButtons`).
 */
function compoundItem(compound) {
  const li = document.createElement("li");
  compound.segments.forEach((segment, i) => {
    li.append(spokenLine(segment.line, segment.line_spoken));
    if (i === 0 && compound.trouble) li.append(spokenLine(compound.trouble, compound.trouble_spoken));
    li.append(cell("p", segment.text, { class: "note-text" }));
  });
  const details = document.createElement("details");
  const parts = document.createElement("ol");
  parts.append(...compound.parts.map(noteItem));
  details.append(cell("summary", compound.parts_label));
  if (compound.state) details.append(cell("p", compound.state));
  details.append(parts);
  li.append(details);
  return withButtons(li, compound);
}

/**
 * One line of Rust's words: `shown` with its `?` mark, `spoken` with "unverified" — the shown
 * words hidden from a screen reader, the spoken ones from the eye, as a byline is (#973).
 */
function spokenLine(shown, spoken) {
  const line = document.createElement("p");
  line.append(
    cell("span", shown, { "aria-hidden": "true" }),
    cell("span", spoken, { class: "visually-hidden" }),
  );
  return line;
}

/**
 * `li`, with its buttons appended while the editor is free: "Add to this note" when this chart's
 * note may be added to, "Sign off this note" when Rust says it still needs a sign-off, and
 * "Co-sign as reviewed" when Rust says the person named in who's here may review it. Then, whatever
 * the editor holds, "Move to the correct patient" (move_sheet.js) unless a move holds the note.
 */
function withButtons(li, compound) {
  li.dataset.parts = compound.shown_parts.join(" "); // person_menu.js finds the part a menu row named
  if (compound.can_add && noteDraft === null) {
    // The accessible name says WHICH note: a list of notes is otherwise a list of identical buttons.
    const add = cell("button", "Add to this note", { type: "button", "aria-label": "Add to this note: " + compound.when });
    add.addEventListener("click", () => addToNote(compound));
    li.append(add);
  }
  if (compound.can_sign_off && noteDraft === null) li.append(signOffButton(compound));
  if (compound.can_review && noteDraft === null) li.append(reviewButton(compound));
  if (compound.can_move) li.append(moveButton(compound.root_event_id, compound.when));
  return li;
}

/**
 * "Add to this note": open the editor on a new draft adding to `compound`'s root, saying Rust's
 * "Adding to…" line for it (`adds_line` — the same words the draft reads back with once it
 * exists), and below it what its signature also covers (`covers_line`, with the ids `covers`).
 * Behind the same gate as New note: somebody must have said who is writing, so the picker asks
 * first and the editor opens once it is answered. Nothing opens while a press is in flight
 * (a sign-off holds the strip's credential with the editor free).
 */
function addToNote(compound) {
  if (displayedPatient === null || noteDraft !== null || signInFlight()) return;
  if (!claimAsked()) {
    askWhosHere(() => addToNote(compound));
    return;
  }
  startNote(compound.root_event_id, compound.adds_line, compound.covers_line, compound.covers);
}

/** The "Sign off this note" button; its accessible name says WHICH note, as Add's does. */
function signOffButton(compound) {
  const button = cell("button", "Sign off this note", { type: "button", "aria-label": "Sign off this note: " + compound.when });
  button.addEventListener("click", () => pressSignOff(compound, button));
  return button;
}

/**
 * A press of "Sign off this note". Behind the same gate as Add: somebody must have said who is
 * here, so the picker asks first and the press goes once it is answered. One strip credential
 * serves one act at a time, so nothing goes while the editor holds a draft or a Sign, Discard or
 * other sign-off is in flight, and the button is down until its own press settles. The press
 * rides the note pane's in-flight flags, so idle.js's re-lock and whos_here.js's switch wait for
 * it as for a Sign, and it settles with its outcome ("signed-off", "not-signed-off" or
 * "sign-off-unknown"), which the switch's picker words (`signOutcomeLine`): the switch closes
 * the chart, so without it the clinician would never learn how the press went.
 */
function pressSignOff(compound, button) {
  if (displayedPatient === null || noteDraft !== null || signInFlight()) return;
  if (!claimAsked()) {
    askWhosHere(() => pressSignOff(compound, button));
    return;
  }
  button.disabled = true;
  noteSignInFlight = true;
  noteSigning = signOffNote(compound)
    .catch((failure) => {
      console.error(failure);
      return "sign-off-unknown"; // a fault in this window mid-press: whether it signed off is not known
    })
    .finally(() => {
      noteSignInFlight = false;
      button.disabled = false;
    });
}

/**
 * Sign off `compound`: the part ids the pane showed and the strip's credential go to the node;
 * the strip is cleared both ways out (remembered as a signer unless refused or failed: an unknown outcome released the key too); then Rust's words
 * are said — signed off, refused (nothing signed), or NOT known (#814) — and the chart is read
 * again on every path, so the note's state line shows what the record now holds. Answers the
 * outcome for the picker: "signed-off", "not-signed-off" (nothing was written: a refusal, the
 * key's words, a node failure) or "sign-off-unknown" (an interrupted commit MAY have signed).
 */
async function signOffNote(compound) {
  const patient = displayedPatient;
  let said;
  let behind;
  let outcome;
  try {
    const report = await invoke("note_sign_off", {
      patientId: patient,
      rootEventId: compound.root_event_id,
      shownParts: compound.shown_parts,
      credential: signerCredential(),
    });
    clearSigner(true);
    said = report.text; // worded in Rust: `notes::sign_off::note_sign_off_impl`
    behind = report.behind_the_record;
    outcome = behind ? "sign-off-unknown" : "signed-off";
  } catch (failure) {
    clearSigner();
    said = failureText(failure); // already a whole sentence in Rust's words
    behind = behindTheRecord(failure);
    outcome = behind === "unknown" ? "sign-off-unknown" : "not-signed-off";
  }
  noteStatus(said);
  await refresh(said, behind);
  return outcome;
}

/** The "Co-sign as reviewed" button; its accessible name says WHICH note, as Sign off's does. */
function reviewButton(compound) {
  const button = cell("button", "Co-sign as reviewed", { type: "button", "aria-label": "Co-sign as reviewed: " + compound.when });
  button.addEventListener("click", () => pressReview(compound, button));
  return button;
}

/**
 * A press of "Co-sign as reviewed": `pressSignOff`, step for step (the who's-here gate, nothing
 * while the editor holds a draft or another press is in flight, the button down and the note
 * pane's in-flight flags held until it settles), settling with a review's own outcome
 * ("reviewed", "not-reviewed" or "review-unknown") for the switch's picker (`signOutcomeLine`).
 * Who's here only offered the button: the key the strip releases decides what is co-signed.
 */
function pressReview(compound, button) {
  if (displayedPatient === null || noteDraft !== null || signInFlight()) return;
  if (!claimAsked()) {
    askWhosHere(() => pressReview(compound, button));
    return;
  }
  button.disabled = true;
  noteSignInFlight = true;
  noteSigning = reviewNote(compound)
    .catch((failure) => {
      console.error(failure);
      return "review-unknown"; // a fault in this window mid-press: whether it co-signed is not known
    })
    .finally(() => {
      noteSignInFlight = false;
      button.disabled = false;
    });
}

/**
 * Co-sign `compound` as reviewed, as `signOffNote` signs off: the shown part ids and the strip's
 * credential go to the node, the strip is cleared both ways out, Rust's words are said, and the
 * chart is read again on every path. Answers "reviewed", "not-reviewed" (nothing was written) or
 * "review-unknown" (an interrupted commit MAY have co-signed).
 */
async function reviewNote(compound) {
  const patient = displayedPatient;
  let said;
  let behind;
  let outcome;
  try {
    const report = await invoke("note_review_cosign", {
      patientId: patient,
      rootEventId: compound.root_event_id,
      shownParts: compound.shown_parts,
      credential: signerCredential(),
    });
    clearSigner(true);
    said = report.text; // worded in Rust: `notes::review::note_review_cosign_impl`
    behind = report.behind_the_record;
    outcome = behind ? "review-unknown" : "reviewed";
  } catch (failure) {
    clearSigner();
    said = failureText(failure); // already a whole sentence in Rust's words
    behind = behindTheRecord(failure);
    outcome = behind === "unknown" ? "review-unknown" : "not-reviewed";
  }
  noteStatus(said);
  await refresh(said, behind);
  return outcome;
}
