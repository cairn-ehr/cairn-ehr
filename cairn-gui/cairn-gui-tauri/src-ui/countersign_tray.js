// The front door's countersigner's tray (reattribution slices 5b-1, #1301, and 5c-3, #1302): every
// move waiting for a second signature on this node, in groups, with both patients named. This file
// is the list, and the tray's opening and re-reading; an opened group and its presses are
// countersign_group.js's. Decides nothing, and words nothing but its labels and the one failure
// Rust cannot see — the list failing to DRAW (`readCountersignList`): every sentence comes from
// Rust (`countersign_tray/view.rs`), every rule from the node. Classic script, loaded after
// worklist.js, whose `refreshTray` calls `refreshCountersignTray` on every front-door show, and
// BEFORE funnel.js, whose `boot()` calls `refreshTray` (load order, never a typeof guard — R5a's
// rule).
//
// The tray is a native <details>, as the duplicate tray is: closed by default, its <summary> the
// count, hidden only when nothing waits. A peer's text (a patient's name, a recorded value, the
// reason) is set as text in an element of its own, after a label written here; a staff member's
// name this node read from its own vault (the mover's, in a group's summary) is the one
// exception, as in 5a's marks.
"use strict";

/**
 * One counter per KIND of read, bumped when a read starts: an answer whose read is no longer the
 * newest is dropped, never drawn over a newer one (#752, worklist.js's pattern). The list counter
 * is also bumped where the list is emptied without a read, so an older answer cannot redraw it.
 */
let countersignCountRevision = 0;
let countersignListRevision = 0;
/** The newest list read, so the light's button can wait for it. */
let countersignListRead = Promise.resolve();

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

/** Start a list read and remember it as the newest. */
function loadCountersignTray() {
  countersignListRead = readCountersignList();
  return countersignListRead;
}

/** Wait until the newest list read has landed: a read overtaken by a newer one draws nothing. */
async function newestCountersignList() {
  let read;
  do {
    read = countersignListRead;
    await read;
  } while (read !== countersignListRead);
}

/**
 * Read and draw the list, emptied when the read STARTS (#752): until the answer lands nothing
 * stale is offered. A failure to build the rows leaves it empty and says so.
 */
async function readCountersignList() {
  const revision = ++countersignListRevision;
  clearCountersignList();
  let list;
  try {
    list = await invoke("countersign_tray_list");
  } catch (failure) {
    list = { groups: [], error: failureText(failure) };
  }
  if (revision !== countersignListRevision) return; // a newer read is on its way
  let items;
  try {
    items = list.groups.map(groupItem);
  } catch (failure) {
    console.error(failure); // the stack, for whoever debugs it; the tray says the rest
    items = [];
    list = {
      groups: [],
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

/** Open the tray and wait for its newest list. Hidden (nothing waits), there is nothing to open. */
async function openCountersignTray() {
  const tray = el("countersign-tray");
  if (tray.hidden) return;
  if (!tray.open) {
    // Setting `open` queues "toggle", whose listener below starts the read: wait for it first.
    const toggled = new Promise((resolve) => tray.addEventListener("toggle", resolve, { once: true }));
    tray.open = true;
    await toggled;
  }
  await newestCountersignList();
}

/**
 * The status light's "Show it at the front door": leave the chart (stop if it did not leave), let
 * the tray's own re-read finish (it clears an open list), open the tray, then the group holding
 * the move, with focus on its summary. When no group holds it, the node is asked for that one
 * move, and its refusal (it no longer waits) is said on the outcome line.
 */
async function showMoveAtFrontDoor(moveId) {
  if (!(await findAnotherPatient())) return;
  setMessage(el("countersign-tray-outcome"), ""); // an earlier press's words are not about this one
  await refreshCountersignTray();
  await openCountersignTray();
  const group = groupHolding(moveId);
  if (group) {
    group.open = true;
    const summary = group.querySelector("summary");
    revealInTab(summary).focus();
    return;
  }
  // An answer here means it waits but no group lists it: the list's own error line says why.
  const said = await invoke("countersign_group_detail", { moveIds: [moveId] }).then(() => "", failureText);
  if (!said) return;
  setMessage(el("countersign-tray-outcome"), said);
  revealInTab(el("countersign-tray-outcome"));
}

el("countersign-tray").addEventListener("toggle", () => {
  if (el("countersign-tray").open) void loadCountersignTray();
  else countersignUnticked.clear(); // countersign_group.js: unticks last as long as the tray is open
});
