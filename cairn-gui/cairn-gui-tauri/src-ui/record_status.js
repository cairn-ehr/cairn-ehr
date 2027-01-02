// The status light (reattribution slice 5c-1, #1302): one small button at the right-hand corner of
// the pinned patient head, saying whether anything administrative is outstanding on this record,
// and the panel it opens, listing each thing with the button that settles it. On paper: the ward
// clerk's coloured flag on the spine of the folder, with the slips and unsigned sheets behind it.
//
// What is decided elsewhere, not in this file: the state, the count, the spoken name, every
// sentence, which item may be withdrawn and by whom (cairn-gui-tauri's `record_status/`), and what a
// withdraw did (`reattribution/withdraw.rs`). What IS decided here, each pinned in
// record_status_webview_tests.rs or record_status_tags_webview_tests.rs:
//  - What was not read is never green. No answer yet is "…"; a read that failed, or one that could
//    not look everywhere, is "?". A failure replaces the last answer rather than leaving it up.
//  - The panel is not a dialog, and a press elsewhere does not close it: the passphrase for
//    "Withdraw the move" is typed in the signer strip, outside it. The light again, Escape in it,
//    a "Go to" and leaving the chart close it.
//  - A person's text (the mover's reason) is drawn as text in an element of its own (`whyLine`).
//  - The panes keep ONE short tag of a move (`tagRows`): an entry that may be another patient's must
//    say so where it is read. Everything more is in the panel, which the tag opens.
//  - What affects treatment is among the dashboard's alerts too (`recordAlertLines`), so that it is
//    seen without a press: an allergy line waiting to arrive, and a status that could not be read.
//
// Classic script, loaded right after move_sheet_to.js, sharing main.js's `el`, `cell`, `setMessage`,
// `invoke`, `refresh`, `say` and `displayedPatient`; move_sheet.js's `readMoveSheet` and
// `syncMoveSheet`; countersign_tray.js's `showMoveAtFrontDoor`; notes.js's `noteDraft`,
// `signInFlight` and `signsSettled`; signer.js's credential helpers; dashboard.js's `focusInTab`
// and `queueDashRedraw`; funnel.js's `failureText`; chart_stale.js's `behindTheRecord` and
// leave_chart.js's `chartAct`: all read only when a chart is read or a key pressed, long after
// every script has loaded. notes.js's `readNotes` and allergies.js's `afterSigned` call `readRecordStatus`; main.js's `clearChart` calls `clearRecordStatus`;
// notes.js's `renderNotes` and allergies.js's `renderAllergies` call `tagRows`.
"use strict";

/** The light's name before the first answer, and when the read failed. Every other is Rust's. */
const BEING_READ = "Record status: being read";
const NOT_READ = "Record status: could not be read";
/** What the dashboard's alerts say when the read failed: what nobody can tell from this screen. */
const NOT_READ_ALERT = "Whether an entry here may be another patient's could not be read.";

/** Each state's shape: with the count beside it, the state is told without the colour. */
const LIGHT_SHAPES = { red: "■", unknown: "■", amber: "▲", green: "○", reading: "◌" };

/** What a row that may be another patient's says, in full: the reason is a press away. */
const MAYBE_ANOTHERS = "may be another patient's";

/** The space kept between the panel and the window's edges (px). */
const PANEL_GAP = 8;
/** However low on the page the head is, at least this much of the panel shows (px). */
const PANEL_LEAST = 200;

/**
 * The status of the chart on screen: the last answer (Rust's `RecordStatusView`), or
 * `{ failed: text }` when the read failed, or null while the first is being read.
 */
let recordStatus = null;
/** The newest status read started; an older answer is dropped. */
let statusRevision = 0;

/**
 * Read the status of `patient`. The last answer stays up meanwhile, so the light does not blink on
 * every act. A read for a chart the clinician has left is not started (it would outdate the read of
 * the one on screen), and its answer is dropped, as is one a newer read has overtaken. A fault
 * drawing the answer is said as a failure too: a light nobody could draw must not stay green.
 *
 * It gives way first. The window has one connection to its node, which answers in the order it was
 * asked, and the notes, allergies and medications must not wait for the light. What calls this
 * sends those reads in the same turn, so giving up one turn puts this read after them; it does not
 * wait for their answers. An open move sheet is read again with it: what may have changed the
 * status may have changed what can move (move_sheet.js).
 */
async function readRecordStatus(patient) {
  await null;
  if (patient !== displayedPatient) return;
  void readMoveSheet();
  const revision = ++statusRevision;
  try {
    const view = await invoke("record_status", { patientId: patient });
    if (patient === displayedPatient && revision === statusRevision) showRecordStatus(view);
  } catch (failure) {
    console.error(failure); // it may be a fault drawing the answer, not the backend's
    if (patient === displayedPatient && revision === statusRevision) showRecordStatus({ failed: failureText(failure) });
  }
}

/**
 * Hold `answer` as the status of the chart on screen, and draw it. The dashboard's alerts are asked
 * for first, so they follow even an answer that cannot be drawn.
 */
function showRecordStatus(answer) {
  recordStatus = answer;
  queueDashRedraw();
  drawLight();
  drawPanel();
  tagRows();
}

/** The answer when it is a status, or null: nothing read yet, or the read failed. */
function statusRead() {
  return recordStatus !== null && !recordStatus.failed ? recordStatus : null;
}

/**
 * The lines this record's status puts among the dashboard's alerts (dashboard.js's `alertLines`):
 * an allergy line waiting to arrive, in Rust's words, or a status that could not be read. None
 * while the first answer is awaited: nothing has failed yet. Nor for "unknown", a link in doubt,
 * which has its own warning on the page. Each is known by what it opens, so the same answer read
 * again is no new warning and another waiting allergy is one. A press opens the panel at that item,
 * or at its heading, under which the failure's own words stand.
 */
function recordAlertLines() {
  if (recordStatus === null) return [];
  const source = el("record-status");
  const view = statusRead();
  if (view === null) {
    const open = () => openRecordStatus(null);
    return [{ key: "record-status:not-read", text: NOT_READ_ALERT, source, ambient: false, open }];
  }
  const waiting = view.allergy_alert;
  if (waiting === null) return [];
  const open = () => openRecordStatus(waiting.item);
  return [{ key: "record-status:" + waiting.item, text: waiting.text, source, ambient: false, open }];
}

/**
 * Draw the light: a shape, and the count, "?" (not read, or not everywhere) or "…" (being read).
 * Both are hidden from a screen reader, which hears the name instead.
 */
function drawLight() {
  const view = statusRead();
  let light = { state: "reading", mark: "…", name: BEING_READ };
  if (view !== null) {
    const mark = view.state === "unknown" ? "?" : view.count > 0 ? String(view.count) : "";
    light = { state: view.state, mark, name: view.spoken };
  } else if (recordStatus !== null) {
    light = { state: "unknown", mark: "?", name: NOT_READ };
  }
  const button = el("record-status");
  button.dataset.state = light.state;
  button.setAttribute("aria-label", light.name);
  button.replaceChildren(
    cell("span", LIGHT_SHAPES[light.state], { "aria-hidden": "true" }),
    cell("span", light.mark, { "aria-hidden": "true" }),
  );
}

/**
 * Draw what the panel lists, open or not. Focus that was on an item goes back to it: a re-read
 * re-makes every item, and a keyboard user must not be thrown to the top of the page by one. Focus
 * anywhere else is left alone.
 */
function drawPanel() {
  const view = statusRead();
  const panel = el("record-status-panel");
  const active = document.activeElement;
  const from = panel.contains(active) ? active.closest("li") : null;
  const unread = recordStatus === null ? BEING_READ : recordStatus.failed;
  setMessage(el("record-status-doubt"), view ? view.doubt : unread);
  el("record-status-none").hidden = !(view && view.state === "green");
  drawItems("attention", view ? view.attention : []);
  drawItems("moved", view ? view.moved : []);
  syncStatusButtons();
  placePanel();
  if (from !== null) focusItem(from.dataset.item, active.dataset.act);
}

/** "Why: " and a person's text (the mover's reason, the floor's), set as text in an element of its own. */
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

/** Draw one of the two lists, `group` ("attention" or "moved"); an empty one has no heading. */
function drawItems(group, items) {
  el("record-status-" + group).replaceChildren(...items.map(statusItem));
  el("record-status-" + group + "-heading").hidden = items.length === 0;
}

/**
 * One item (Rust's `ItemView`): its sentence, who may settle it when no button here does, the
 * mover's reason, the move's id (how a clerk finds it at the CLI), then its buttons.
 */
function statusItem(item) {
  const li = document.createElement("li");
  li.dataset.item = item.key;
  li.tabIndex = -1; // it can take focus: a tag opens the panel at its item
  li.append(cell("p", item.words));
  if (item.settle !== null) li.append(cell("p", item.settle));
  if (item.reason !== null) li.append(whyLine(item.reason));
  if (item.move_id !== null) li.append(moveIdLine(item.move_id));
  if (item.can_withdraw) {
    li.append(itemButton(item, "withdraw", "Withdraw the move", () => withdrawMoveOf(item)));
  }
  if (item.go_to.length > 0) {
    const go = itemButton(item, "go-to", item.go_to_label, () => goToEntry(item));
    go.dataset.ids = item.go_to.join(" ");
    li.append(go);
  }
  if (item.show_at_front_door) {
    li.append(itemButton(item, "front-door", "Show it at the front door", () => void showMoveAtFrontDoor(item.move_id)));
  }
  return li;
}

/** A button on `item`, known by `act` across redraws; its accessible name says which item. */
function itemButton(item, act, text, press) {
  const button = cell("button", text, { type: "button", "aria-label": text + ": " + item.words });
  button.dataset.act = act;
  button.addEventListener("click", press);
  return button;
}

/**
 * Which of the panel's buttons, and of the move sheet's, lead anywhere now. Withdraw is down while
 * the editor holds a draft or an act is in flight (one strip credential serves one act), "Go to" is
 * not offered while no row on screen holds the entry, and "Sign and move" says what it waits for
 * (move_sheet.js's `syncMoveSheet`). Asked on every draw, when the editor opens or closes
 * (notes.js's `showEditor`), when the lists are drawn again, and once the act in flight settles:
 * that act's own re-read is drawn before it does, and would leave Withdraw down.
 */
function syncStatusButtons() {
  for (const button of document.querySelectorAll("#record-status-panel [data-act], #move-sheet [data-act]")) {
    const focused = document.activeElement === button;
    if (button.dataset.act === "withdraw") button.disabled = noteDraft !== null || signInFlight();
    else if (button.dataset.act === "go-to") button.hidden = rowHolding(button.dataset.ids.split(" ")) === null;
    // Never lost to the page: Escape must still close the panel.
    if (focused && (button.disabled || button.hidden)) button.closest("li").focus();
  }
  syncMoveSheet();
  if (signInFlight()) void signsSettled().then(syncStatusButtons);
}

/** Focus the item `key`: its button `act` when that can take focus, else the item, else the heading. */
function focusItem(key, act) {
  const items = [...el("record-status-panel").querySelectorAll("li")];
  const li = items.find((other) => other.dataset.item === key) || null;
  const button = li && act ? li.querySelector('[data-act="' + act + '"]') : null;
  for (const node of [button, li, el("record-status-heading")]) {
    if (node === null) continue;
    node.focus();
    if (document.activeElement === node) return; // a button that is down or hidden takes no focus
  }
}

/**
 * Open the panel. From the light (no `itemKey`) focus stays on the light: WebKit gives a clicked
 * button none, and Escape must work there. From anywhere else it goes to the item `itemKey`, or
 * to the heading when there is no such item (or `null`: the panel itself is what is opened).
 */
function openRecordStatus(itemKey) {
  el("record-status-panel").hidden = false;
  el("record-status").setAttribute("aria-expanded", "true");
  drawPanel();
  if (itemKey === undefined) el("record-status").focus();
  else focusItem(itemKey);
}

/** Close the panel; what was said in it goes too. `toLight`: focus returns to the light. */
function closeRecordStatus(toLight) {
  el("record-status-panel").hidden = true;
  el("record-status").setAttribute("aria-expanded", "false");
  setMessage(el("record-status-said"), "");
  if (toLight) el("record-status").focus();
}

/** The chart changed (main.js's `clearChart`): the last one's status goes, and cannot come back. */
function clearRecordStatus() {
  statusRevision += 1;
  closeRecordStatus(false);
  showRecordStatus(null);
}

/**
 * Put the open panel under the light, inside the window: the light's own section is narrow and the
 * dashboard clips what overflows it, so the panel lies over the page (`position: fixed`) at a place
 * only a script can work out. It starts below the whole pinned head the light stands in, so the
 * patient's name and band stay in sight while a button of it is pressed. A panel too long for the
 * window scrolls, and is then a Tab stop, so the keyboard can scroll it.
 */
function placePanel() {
  const panel = el("record-status-panel");
  if (panel.hidden) return;
  const light = el("record-status");
  const under = light.closest(".dash-head").getBoundingClientRect().bottom;
  const { clientWidth, clientHeight } = document.documentElement;
  const top = Math.max(PANEL_GAP, Math.min(under, clientHeight - PANEL_LEAST));
  const left = Math.max(PANEL_GAP, Math.min(light.getBoundingClientRect().left, clientWidth - PANEL_GAP - panel.offsetWidth));
  panel.style.top = top + "px";
  panel.style.left = left + "px";
  panel.style.maxHeight = clientHeight - top - PANEL_GAP + "px";
  panel.tabIndex = panel.scrollHeight > panel.clientHeight ? 0 : -1;
}

/** Every row on screen that shows entries of this chart: the notes, the allergies, the medications. */
function entryRows() {
  const rows = "#note-list > li[data-parts], #allergy-details li[data-shown], #med-rows > tr[data-threads]";
  return [...document.querySelectorAll(rows)];
}

/**
 * The ids of what `row` shows, as Rust sent them: its events (`shown_parts`, `shown_ids`), or a
 * medication line's threads, which is what that list knows its lines by.
 */
function idsOf(row) {
  return (row.dataset.parts || row.dataset.shown || row.dataset.threads).split(" ");
}

/** The row that shows one of `ids`, or null. Rust's `go_to` holds only this chart's own. */
function rowHolding(ids) {
  return entryRows().find((row) => idsOf(row).some((id) => ids.includes(id))) || null;
}

/**
 * Put the tag on every row that shows an entry which may be another patient's, and take every other
 * one off; a row gets one, whatever it shows. Called after each draw of the notes, the allergies, the
 * medications and the status: they are read on their own, and whichever is drawn last must leave the tags
 * right. A status that failed or was not read tags nothing; the light says "?" then. A tag that had
 * keyboard focus hands it to the new one on its row: most answers come without the rows being
 * drawn again, and must not throw a keyboard user to the top of the page, nor scroll it.
 */
function tagRows() {
  const active = document.activeElement;
  const focusedRow = active && active.classList.contains("move-tag") ? active.closest("li, tr") : null;
  for (const old of document.querySelectorAll(".move-tag")) old.remove();
  const view = statusRead();
  if (view === null) return;
  for (const row of entryRows()) {
    const ids = idsOf(row);
    const tag = view.tags.find((other) => ids.includes(other.id));
    if (!tag) continue;
    const button = cell("button", MAYBE_ANOTHERS, {
      type: "button",
      class: "move-tag",
      "aria-label": "May be another patient's: see the record status",
    });
    button.addEventListener("click", () => openRecordStatus(tag.item));
    (row.cells ? row.cells[0] : row).prepend(button); // a table row holds only cells
    if (row === focusedRow) button.focus({ preventScroll: true });
  }
}

/**
 * "Go to the entry" / "Go to the note": its tab opens with focus on it. The row is looked up at the
 * press, because every read re-makes the rows. The panel closes first: it lies over the lists, and
 * would hide the entry it leads to.
 */
function goToEntry(item) {
  const row = rowHolding(item.go_to);
  if (row === null) return;
  closeRecordStatus(false);
  focusInTab(row);
}

/**
 * A press of "Withdraw the move" (the slip torn up), as move_sheet_to.js's `signAndMove`: one
 * act in flight, the strip's credential, the strip cleared both ways, Rust's words said, and the chart
 * read again on every path, so the light and the lists show what the record now holds.
 */
function withdrawMoveOf(item) {
  if (noteDraft !== null || signInFlight()) return;
  const patient = displayedPatient;
  void chartAct(async () => {
    setMessage(el("record-status-said"), "");
    let said;
    let behind = null;
    try {
      const report = await invoke("withdraw_reattribution", {
        patientId: patient,
        moveId: item.move_id,
        credential: signerCredential(),
      });
      clearSigner(true);
      said = report.text;
      behind = report.behind_the_record;
    } catch (failure) {
      console.error(failure);
      clearSigner();
      said = failureText(failure);
      behind = behindTheRecord(failure);
    }
    sayInPanel(said);
    say(said); // in the bottom line too, which outlives the panel
    await refresh(said, behind);
    return said; // for a switch of who's here, should the panel have been closed meanwhile
  }, "record-status-said");
  syncStatusButtons(); // down at once, and back when it settles
}

/** Say an act's outcome in the panel, with focus on it; not when it was closed meanwhile. */
function sayInPanel(text) {
  if (el("record-status-panel").hidden) return;
  setMessage(el("record-status-said"), text);
  el("record-status-said").focus();
}

/** Escape in the panel or on the light closes the panel, unless something in it took the key. */
function onStatusKey(event) {
  if (event.key !== "Escape" || event.defaultPrevented || el("record-status-panel").hidden) return;
  event.preventDefault();
  closeRecordStatus(true);
}

el("record-status").addEventListener("click", () => {
  if (el("record-status-panel").hidden) openRecordStatus();
  else closeRecordStatus(true);
});
for (const id of ["record-status", "record-status-panel"]) el(id).addEventListener("keydown", onStatusKey);

// The panel follows the light: when the window or the title bar changes size (a hint under the
// signer strip pushes the page down), and when a page too tall for its window scrolls.
for (const type of ["resize", "scroll"]) window.addEventListener(type, placePanel);
const statusPlace = new ResizeObserver(placePanel);
for (const id of ["title-bar", "workspace"]) statusPlace.observe(el(id));

// The notes and the allergies are read on their own and may be drawn after the status is.
const goToRows = new MutationObserver(syncStatusButtons);
goToRows.observe(el("note-list"), { childList: true });
goToRows.observe(el("allergy-details"), { childList: true, subtree: true });
// Main.js draws the medications without the tags. Only the rows themselves are watched: a tag is put
// inside one, and must not call this again.
new MutationObserver(() => {
  tagRows();
  syncStatusButtons();
}).observe(el("med-rows"), { childList: true });

drawLight();
