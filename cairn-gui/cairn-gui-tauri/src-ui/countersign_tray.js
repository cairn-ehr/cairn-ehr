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
// both patients, the reason and the mover's dose statement. A peer's text (a name, a recorded
// value, the reason) is set as text in an element of its own, after a label written here.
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
  return div;
}

/** One waiting move: closed until opened, its summary what moves, who filed it, and when. */
function waitingMoveItem(row) {
  const li = document.createElement("li");
  const details = document.createElement("details");
  const summary = cell("summary", row.kind_words + " · moved by " + row.mover + " · filed " + row.filed);
  // The mark is Rust's (`CARE_MARK`), on a move the node ranks first.
  if (row.care_mark) summary.append(cell("strong", " · " + row.care_mark));
  details.append(summary, chartLine("From:", row.from), chartLine("To:", row.to));
  details.append(labelled("Basis:", row.basis), labelled("Why:", row.reason));
  if (row.care.length > 0) {
    // Each reason in the floor's own words, in an element of its own.
    const reasons = document.createElement("ul");
    reasons.append(...row.care.map((reason) => cell("li", reason)));
    details.append(cell("p", "Needs particular care because:"), reasons);
  }
  if (row.dose) details.append(cell("p", row.dose));
  li.append(details);
  return li;
}

el("countersign-tray").addEventListener("toggle", () => {
  if (el("countersign-tray").open) void loadCountersignTray();
});
