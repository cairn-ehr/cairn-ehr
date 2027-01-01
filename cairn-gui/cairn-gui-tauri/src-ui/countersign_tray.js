// The front door's countersigner's tray (reattribution slice 5b-1, #1301): every move waiting for
// a second signature on this node, with both patients named. Decides nothing, and words nothing
// but its labels and the one failure Rust cannot see — the list failing to DRAW
// (`loadCountersignTray`): every sentence comes from Rust (`countersign_tray/view.rs`), every rule
// from the node. Classic script, loaded after worklist.js, whose `refreshTray` calls
// `refreshCountersignTray` on every front-door show, and BEFORE funnel.js, whose `boot()` calls
// `refreshTray` (load order, never a typeof guard — R5a's rule).
//
// The tray is a native <details>, as the duplicate tray is: closed by default, its <summary> the
// count, hidden only when nothing waits. Each move is a <details> of its own; opening it shows
// both patients (each with Open), the reason, the mover's dose statement, and what moves, read
// then (`countersign_move_detail`), with Countersign and Decline (`countersign_waiting_move`,
// `decline_waiting_move`) on it. A peer's text (a patient's name, a recorded value, the reason,
// a part's text) is set as text in an element of its own, after a label written here; a staff
// member's name this node read from its own vault (the mover's, a part's byline) is the one
// exception, as in 5a's marks. The acts use
// leave_chart.js's `chartAct` and signer.js's strip, both read only when a button is pressed.
"use strict";

/**
 * One counter per KIND of read, bumped when a read starts: an answer whose read is no longer the
 * newest is dropped, never drawn over a newer one (#752, worklist.js's pattern). The list counter
 * is also bumped where the list is emptied without a read, so an older answer cannot redraw it.
 */
let countersignCountRevision = 0;
let countersignListRevision = 0;

/** Re-read the count (every front-door show); re-read the list if the tray is open. */
async function refreshCountersignTray() {
  const revision = ++countersignCountRevision;
  // Whatever is on screen may be stale: it goes now, and any list read in flight is made stale
  // first, or it would land during the count's await and draw it back (worklist.js, PR #798).
  if (el("countersign-tray").open) {
    countersignListRevision += 1;
    clearCountersignList();
  }
  let counted;
  try {
    counted = await invoke("countersign_tray_count");
  } catch (failure) {
    counted = { summary: failureText(failure), status_line: null };
  }
  if (revision !== countersignCountRevision) return; // a newer count is on its way
  const tray = el("countersign-tray");
  tray.hidden = !counted.summary;
  el("countersign-tray-summary").textContent = counted.summary || "";
  setMessage(el("countersign-tray-status"), counted.status_line || "");
  if (!tray.hidden && tray.open) await loadCountersignTray();
}

/**
 * Read and draw the list, emptied when the read STARTS (#752): until the answer lands nothing
 * stale is offered. A failure to build the rows leaves it empty and says so.
 */
async function loadCountersignTray() {
  const revision = ++countersignListRevision;
  clearCountersignList();
  let list;
  try {
    list = await invoke("countersign_tray_list");
  } catch (failure) {
    list = { rows: [], error: failureText(failure) };
  }
  if (revision !== countersignListRevision) return; // a newer read is on its way
  let items;
  try {
    items = list.rows.map(waitingMoveItem);
  } catch (failure) {
    console.error(failure); // the stack, for whoever debugs it; the tray says the rest
    items = [];
    list = {
      rows: [],
      error: "The moves waiting for a second signature could not be shown: " + String(failure),
    };
  }
  setMessage(el("countersign-tray-error"), list.error || "");
  el("countersign-tray-list").replaceChildren(...items);
}

/** Empty the list and its error line; the count stays. */
function clearCountersignList() {
  el("countersign-tray-list").replaceChildren();
  setMessage(el("countersign-tray-error"), "");
}

/** A label the window wrote, then a value in an element of its own. */
function labelled(label, value) {
  const p = document.createElement("p");
  p.append(cell("span", label + " "), cell("span", value));
  return p;
}

/** One patient: each fact in its own element, so no peer text is joined into a sentence. */
function chartLine(label, chart) {
  const div = document.createElement("div");
  div.append(
    cell("p", label),
    cell("p", chart.name),
    labelled("Born:", chart.born),
    labelled("Age:", chart.age),
    labelled("Sex at birth:", chart.sex),
  );
  if (chart.kind) div.append(cell("p", chart.kind));
  div.append(openButton(chart.patient_id));
  return div;
}

/**
 * Open: the chart through funnel.js's `openChart`, as the duplicate tray's Review does (the list
 * read admitted both charts). A refusal is written into the tray's error line, shown only then.
 */
function openButton(patientId) {
  const open = document.createElement("button");
  open.type = "button";
  open.textContent = "Open";
  // Disabled while a registration saves, as the duplicate tray's Review is (funnel.js's
  // `setCandidatesEnabled`): `openChart` ignores a click then, and a dead button misleads.
  open.dataset.candidate = "true";
  open.disabled = registering;
  open.addEventListener("click", async () => {
    const errorLine = el("countersign-tray-error");
    setMessage(errorLine, "");
    await openChart(patientId, "countersign-tray-error");
    errorLine.hidden = !errorLine.textContent;
  });
  return open;
}

/**
 * One part of what moves, as its chart shows it: when, who, the text, and each older version the
 * pane shows under an allergy line ("Earlier: …", Rust's words), each its own element.
 */
function drawnPart(part) {
  const li = document.createElement("li");
  // A "none known" or "Entered in error" line words its when and who in its text: no empty cell.
  for (const value of [part.when, part.byline]) if (value) li.append(cell("p", value));
  li.append(cell("p", part.text, { class: "note-text" })); // its line breaks are part of it
  li.append(...part.earlier.map((earlier) => cell("p", earlier)));
  return li;
}

/**
 * Read and draw an opened row's detail into `box`: the parts the move names (Rust drew them from
 * the event bodies), then why it cannot be countersigned here, or the slot its acts go in.
 * Emptied when the read STARTS, and an answer whose read is no longer this box's newest is
 * dropped (#752), as the list's is: the box keeps its own counter.
 */
async function loadMoveDetail(moveId, box) {
  const revision = Number(box.dataset.revision || 0) + 1;
  box.dataset.revision = String(revision);
  box.replaceChildren();
  let detail;
  let settled = false; // the move no longer waits (NOT_WAITING): settled at another terminal
  try {
    detail = await invoke("countersign_move_detail", { moveId });
  } catch (failure) {
    settled = Boolean(failure && failure.retry && failure.retry.after_reread);
    detail = { parts: [], blocked: failureText(failure) };
  }
  if (String(revision) !== box.dataset.revision) return; // a newer read of this row is on its way
  if (settled) {
    // Its row is stale. The sentence goes on the outcome line, which a re-read of the list
    // cannot wipe, then the count and the list are read again.
    setMessage(el("countersign-tray-outcome"), detail.blocked);
    await refreshCountersignTray();
    return;
  }
  const parts = document.createElement("ol");
  try {
    parts.append(...detail.parts.map(drawnPart));
  } catch (failure) {
    // As the list's guard: never an opened row with no parts, no reason and no acts.
    console.error(failure); // the stack, for whoever debugs it; the row says the rest
    box.replaceChildren(
      cell("p", "What this move names could not be shown: " + String(failure)),
      moveActs(moveId, false),
    );
    return;
  }
  box.replaceChildren(parts);
  // Countersign only on Rust's yes; otherwise why not, and Decline alone (a countersigner may
  // decline what this window cannot draw).
  if (detail.can_countersign === true) box.append(moveActs(moveId, true));
  else box.append(cell("p", detail.blocked), moveActs(moveId, false));
}

/** The acts of an opened row: Countersign (only when Rust drew the whole statement), Decline. */
function moveActs(moveId, canCountersign) {
  const acts = cell("div", "", { class: "countersign-acts" });
  // Each command named as a literal, so the command-registry guard sees it.
  const countersign = (credential) => invoke("countersign_waiting_move", { moveId, credential });
  const decline = (credential) => invoke("decline_waiting_move", { moveId, credential });
  if (canCountersign) acts.append(actButton("Countersign", countersign, moveId));
  acts.append(actButton("Decline", decline, moveId));
  return acts;
}

/**
 * A button whose press is `pressAct(send)`: `send` takes the strip's credential. Described by its
 * row's summary, so a screen reader says which move it acts on; the label stays the window's.
 */
function actButton(label, send, moveId) {
  const button = cell("button", label, { type: "button", "aria-describedby": moveSummaryId(moveId) });
  button.addEventListener("click", () => pressAct(send));
  return button;
}

/**
 * A press of Countersign or Decline: one act in flight (leave_chart.js's `chartAct`, #1002: one
 * strip credential serves one act at a time), signed with the strip's credential, the strip
 * cleared both ways out. Rust's sentence, then each of its reasons, each its own element of text,
 * go on the outcome line (outside the tray, so the re-read that follows cannot wipe it); then the
 * count and the list are read again, so a settled move's row is gone. The node decides who may.
 * The run resolves the words it said, space-joined, for `chartAct` to settle with (a who's-here
 * switch repeats them in its picker; the outcome line's own text would run its lines together).
 */
function pressAct(send) {
  void chartAct(async () => {
    const outcome = el("countersign-tray-outcome");
    setMessage(outcome, "");
    let said;
    let reasons = [];
    try {
      const report = await send(signerCredential());
      clearSigner(true);
      said = report.text; // worded in Rust: `countersign_tray::act`
      reasons = report.reasons;
    } catch (failure) {
      clearSigner();
      said = failureText(failure); // the floor's own words, or why nothing was signed
    }
    outcome.replaceChildren(cell("p", said), ...reasons.map((reason) => cell("p", reason)));
    outcome.hidden = false;
    await refreshCountersignTray();
    return [said, ...reasons].join(" ");
  }, "countersign-tray-outcome");
}

/** The id of a row's <summary>, made from the move id alone (Rust's uuid, never peer text). */
function moveSummaryId(moveId) {
  return "countersign-move-" + moveId;
}

/** One waiting move: closed until opened, its summary what moves, by whom, and when it was recorded here. */
function waitingMoveItem(row) {
  const li = document.createElement("li");
  const details = document.createElement("details");
  const summary = cell("summary", row.kind_words + " · moved by " + row.mover + " · recorded here " + row.filed);
  // The mark is Rust's (`CARE_MARK`), on a move the node ranks first.
  if (row.care_mark) summary.append(cell("strong", " · " + row.care_mark));
  summary.id = moveSummaryId(row.move_id); // what each act button of this row is described by
  details.append(summary, chartLine("From:", row.from), chartLine("To:", row.to));
  details.append(labelled("Basis:", row.basis), labelled("Why:", row.reason));
  if (row.care.length > 0) {
    // Each reason in the floor's own words, in an element of its own.
    const reasons = document.createElement("ul");
    reasons.append(...row.care.map((reason) => cell("li", reason)));
    details.append(cell("p", "Needs particular care because:"), reasons);
  }
  if (row.dose) details.append(cell("p", row.dose));
  // What moves, read when the row is opened (never before: the read is the node's, now).
  const box = document.createElement("div");
  details.append(box);
  details.addEventListener("toggle", () => {
    if (details.open) void loadMoveDetail(row.move_id, box);
  });
  li.append(details);
  return li;
}

el("countersign-tray").addEventListener("toggle", () => {
  if (el("countersign-tray").open) void loadCountersignTray();
});
