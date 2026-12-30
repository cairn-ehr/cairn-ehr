# Reattribution slice 5c-1 — the status light — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for
> tracking.

**Goal:** One small light per chart says whether anything administrative is outstanding, a press lists it with
the button that settles it, and the notes and allergies lose every move message but one short tag.

**Architecture:**
- **`cairn-node`:** both mark types gain the mover's key, and `StatementKind` gains the "none known" statement.
  No SQL changes.
- **Rust in the window:** a new module `record_status` reads marks, exception marks and note signatures in one
  snapshot. A pure function turns them into the state, the worded items and the tagged event ids.
- **Plain JS:** a new `record_status.js` draws the light, the panel and the tags. The notes pane's move marks go.

**Tech stack:** Rust (`cairn-node`, `cairn-gui-tauri`), plain JS (no npm, no bundler), PostgreSQL 18 read only.

**Spec:** [`specs/2026-12-02-reattribution-slice-5-window-design.md`](../specs/2026-12-02-reattribution-slice-5-window-design.md),
section *5c-1: the status light* (approved 2026-12-31). Issues: #1302 (tracking), #1311 (rulings 1, 2, 3, 7),
#1293, #1402, #1490.

## Calls made in writing this plan (for the maintainer to check)

1. **Before the first answer the light is neither green nor red:** a dotted circle, *…*, named *Record status:
   being read*. The design names no state for that moment.
2. **"Only the mover" is asked per person, not per key.** The node compares the actor of the move's key with the
   actor of *who's here*, so a mover who changed their key since still has the button.
3. **The sentence for everybody else** reads *It can be withdrawn by A, or by somebody who may countersign.* The
   design's word order would start a sentence with *someone not enrolled at this node* in small letters.
4. **When the marks cannot be read, the notes are still drawn, and offer no Move.** Today that failure takes the
   notes down with it, which the approved design rules out.
5. **When the node cannot tell whether an uncounted arrival has grown, Withdraw is refused** and says so.
6. **A note's item names it by writer and time** (*A note's signatures are not all well: Nurse A, 19:30 18 Dec 2026
   (stated).*), in the spoken form for everyone: *unverified Nurse A*, never a bare *?* (#973).
7. **The panel does not close on a press elsewhere:** the passphrase for *Withdraw the move* is typed outside it.

## Global Constraints

- **No database change.** `SCHEMA_GENERATION` and `WINDOW_FLOOR_GENERATION` stay 98. No new event type, no wire change.
- **Chart A never names chart B, and B never A.** No item for a move that left, was taken back or waits to arrive
  carries an event id. No view carries a chart id of another record.
- **A peer's text is never joined into a window sentence.** `reason` is a field of its own, drawn through
  `whyLine` (`textContent`). Staff names are joined, as a byline is.
- **An allergen waiting to arrive is never named** (ADR-0118).
- **Never colour alone.** Shape, count and spoken name say the same thing.
- **A state that was not read is never green.**
- **No confirmation dialog.** The panel is not modal.
- **Every sentence below is copied verbatim** into Rust and its tests. The kinds' sentences are the table *The
  words* in the spec's 5c-1 section.
- **One act in flight.** An act goes through `chartAct`; the strip's credential is cleared on both ways out; an
  outcome not known (#814) is never said as "not done".
- **Files under 500 lines.** `notes.js` is at 500 and `main.js` at 513: neither may grow. `move_note.rs` shrinks.
- **Code comments** say why and how a part fits, for a junior reader. No `salt`, `nonce` or `iv` as a name.
- **Test gating.** DB-gated tests count only with `--nocapture` and no `skipped:` line. Every test is seen RED
  first; one that is green on first run is mutated once. Never hide an exit code behind a pipe. Use a scratch
  `CARGO_TARGET_DIR`. FOREGROUND only in a subagent. `cairn-gui` is its own workspace; the root's source guards
  that sweep `cairn-gui/*/src` run from the root with `CAIRN_ALLOW_DB_SKIP=1`.

## Review Focus

1. **The clinician presses the light, then types the passphrase in the strip, then presses Withdraw.** Expected:
   the panel is still open and the typed passphrase is still there. Task 5.
2. **The chart is changed while a status read is in flight, or with the panel open.** Expected: nothing of the
   first patient is ever drawn under the second; the panel is closed. Task 5.
3. **One note with two parts named by two different moves, or two current versions of one allergy line.**
   Expected: one tag per row, one item per move, and the tag opens an item that is about that row. Tasks 2 and 6.
4. **Nobody picked in *who's here*, *Don't know*, or a mover this node cannot name.** Expected: no Withdraw on an
   uncounted arrival, and a sentence that still reads as one. Tasks 2 and 3.
5. **The panel is open and the chart is read again** (a peer's event, an act elsewhere). Expected: focus stays on
   the same item, or goes to the panel's heading when that item is gone; it is never lost to the page. Task 5.

## Paper-parity benchmark (§1.2)

- **Paper counterpart:** the ward clerk's coloured flag on the spine of the folder; the slips and unsigned sheets
  are behind it.
- **Steps:** paper *N* = 2 (see the flag, turn to the flagged sheet) → architecture *M* = 1 (one read) → window
  *K* = 1 (press the light). `M ≤ N`.
- **Time + cognitive load:** ≤ 5 s from opening the chart to naming what is outstanding; nothing to read when it is
  green. Measured by a human in RUNBOOK §47.

## File structure

Paths under `cairn-gui/cairn-gui-tauri/` unless they start with `crates/`.

| File | Change |
|---|---|
| `crates/cairn-node/src/reattribution_marks.rs` | `Mark.mover_key`; `StatementKind::AllergyNone` |
| `crates/cairn-node/src/reattribution_exception_marks.rs` | `ExceptionMark.mover_key` |
| `src/reattribution/marks_view.rs`, `exception_view.rs` | shrink to one sentence function each, and `mover_words` |
| `src/reattribution/withdraw.rs` (new) | the Withdraw command, moved out of `move_note.rs` and widened |
| `src/record_status/mod.rs` (new) | the command and its one-snapshot read |
| `src/record_status/view.rs` (new) | pure: the state, the items, the tags |
| `src/allergy_pane.rs` | `allergy_shows` moves here; each row carries `shown_ids` |
| `src/notes.rs`, `notes_parts.rs`, `notes_compound.rs` | the marks leave the pane; `can_move` stays |
| `src-ui/record_status.js` (new) | the light, the panel, the tags, Withdraw |
| `src-ui/notes_move.js`, `notes.js`, `allergies.js`, `main.js`, `dashboard.js`, `index.html`, `style.css` | callers |

---

### Task 1: The node says who moved it, and what a "none known" is

**Files:**
- Modify: `crates/cairn-node/src/reattribution_marks.rs`, `crates/cairn-node/src/reattribution_exception_marks.rs`
- Modify: `src/countersign_tray/view.rs` (`not_drawn`), `src/countersign_tray/detail.rs` (`drawable`, `PaneRead`)
- Modify: every `Mark { … }` / `ExceptionMark { … }` literal in tests (`grep -rn "mover_name:"`)
- Test: the unit tests in the two node files; `src/countersign_tray/detail_tests.rs`, `detail_db_tests.rs`

**Interfaces:**
- Produces: `Mark.mover_key: String`; `ExceptionMark.mover_key: String` (both from the jsonb's `mover_key`, an
  error when absent); `StatementKind::AllergyNone`, whose `words()` is `A "none known" allergy statement`.

- [ ] **Step 1: Failing tests.** In `reattribution_marks.rs`:

```rust
#[test]
fn a_none_known_statement_is_not_an_allergy_line() {
    let none = "clinical.allergy-none.asserted";
    let struck = "clinical.allergy-retraction.asserted";
    assert_eq!(kind(&[none]), StatementKind::AllergyNone);
    assert_eq!(kind(&[none, struck]), StatementKind::AllergyNone);
    // An allergy anywhere in it is the warning that matters.
    assert_eq!(kind(&[none, "clinical.allergy.asserted"]), StatementKind::AllergyLine);
    // A strike alone does not say what it struck: the warning kind.
    assert_eq!(kind(&[struck]), StatementKind::AllergyLine);
    assert_eq!(kind(&[none, "clinical.note.asserted"]), StatementKind::Record);
    assert_eq!(StatementKind::AllergyNone.words(), "A \"none known\" allergy statement");
}
```

  Extend `the_words_are_the_windows` with the new kind. In both parsers' tests: a mark carries
  `mover_key == "k"`, and one without `mover_key` is an error. In `detail_tests.rs`: `drawable(AllergyNone, …)`
  answers what `drawable(AllergyLine, …)` answers for the same ids. In `detail_db_tests.rs`: a waiting move of a
  "none known" statement is drawn with its words and can be countersigned.

- [ ] **Step 2: Run them; see them fail to compile, then fail.**
  `cargo test -p cairn-node --lib reattribution` and, from `cairn-gui/`,
  `cargo test -p cairn-gui-tauri countersign_tray -- --nocapture`

- [ ] **Step 3: Implement.** The tray treats `AllergyNone` exactly as `AllergyLine` in `drawable`, in the detail's
  read, and in `not_drawn` (`a "none known" allergy statement`).

- [ ] **Step 4: Run both again.** Expected: PASS, no `skipped:`.

- [ ] **Step 5: Commit** `feat: the marks name the mover's key and tell a "none known" from an allergy (#1302)`

---

### Task 2: The sentences and the state, as pure functions

**Files:**
- Modify: `src/reattribution/marks_view.rs`, `src/reattribution/exception_view.rs` (add; the old functions stay until
  Task 6)
- Modify: `src/notes_face.rs` (`in_trouble` becomes `pub(crate)`)
- Create: `src/record_status/view.rs`, `src/record_status/view_tests.rs`, `src/record_status/mod.rs` (declares them)
- Test: `marks_view_tests.rs`, `exception_view_tests.rs`, `view_tests.rs`

**Interfaces:**
- Consumes: Task 1's types; `notes_face::{in_trouble, face_line}`; `UnshownNotes::sentence()`.
- Produces:

```rust
// marks_view.rs / exception_view.rs: every kind, always led by the statement's kind
pub(crate) fn mark_words<Tz: TimeZone>(m: &Mark, tz: &Tz, today: NaiveDate) -> String;
pub(crate) fn exception_words<Tz: TimeZone>(m: &ExceptionMark, tz: &Tz, today: NaiveDate) -> String;

// record_status/view.rs
pub struct StatusRead {                 // what one snapshot read
    pub marks: Vec<Mark>,
    pub exceptions: Vec<ExceptionMark>,
    pub notes: PatientNoteList,
    pub in_doubt: bool,                 // the record's chart set holds a doubted link
    pub claims_moves: HashSet<Uuid>,    // moves whose mover is the person named in who's here
    pub now: DateTime<Utc>,             // the node's clock
}
#[derive(Serialize)] pub struct RecordStatusView {
    pub state: &'static str,            // "red" | "unknown" | "amber" | "green"
    pub count: usize,                   // red and amber items together
    pub spoken: String,
    pub doubt: Option<&'static str>,
    pub attention: Vec<ItemView>,       // red first, then amber; newest first within each
    pub moved: Vec<ItemView>,           // the history, newest first
    pub tags: Vec<TagView>,
    pub allergy_alert: Option<&'static str>,
}
#[derive(Serialize)] pub struct ItemView {
    pub key: String,                    // "{move_id}:{kind word}", "note:{root id}", "notes-unshown"
    pub tone: &'static str,             // "red" | "amber" | "history"
    pub words: String,
    pub settle: Option<String>,         // who may settle it and where, when no button does
    pub reason: Option<String>,
    pub move_id: Option<String>,        // shown, and what Withdraw names
    pub can_withdraw: bool,
    pub go_to: Vec<String>,             // event ids of the entry on THIS chart; empty when it is not here
    pub go_to_label: &'static str,      // "Go to the entry" | "Go to the note"
}
#[derive(Serialize)] pub struct TagView { pub event_id: String, pub item: String }

pub(crate) fn status_view<Tz: TimeZone>(read: &StatusRead, tz: &Tz) -> RecordStatusView;
/// The entries a move holds: named by a waiting move from here, or by an arrival that does not count.
pub(crate) fn held_by_moves(marks: &[Mark], exceptions: &[ExceptionMark]) -> HashSet<Uuid>;
```

**The sentences this task fixes** (the rest are in the spec's table):

| Where | Text |
|---|---|
| `spoken` | `Record status: nothing outstanding` · `Record status: 1 thing needs attention` · `Record status: 2 things need attention` · `Record status: could not be read` |
| `doubt` | `A link of this record is in doubt, so the linked charts' entries were not looked at.` |
| `allergy_alert` | `An allergy line is waiting to be moved here from another patient's chart.` |
| settle, waits to arrive | `Someone who may countersign finds it at the front door, under "Moves waiting for a second signature".` |
| settle, left uncounted | `Somebody who may countersign can settle it at the front door, under "Moves waiting for a second signature".` |
| settle, arrived uncounted, not the mover | `It can be withdrawn by A, or by somebody who may countersign.` |
| a note's signatures | `A note's signatures are not all well: {face_line, spoken}.` |
| notes that cannot be read | `UnshownNotes::sentence()`, unchanged |

- [ ] **Step 1: Failing tests for the words.** One assertion on the whole string for each row of the spec's table, for
  a note and for an allergy line; both countersigned forms with `Both signatures were recorded here by`; a mover this
  node cannot name; no sentence contains `m.reason`. One test runs every kind of both types and asserts that no
  sentence contains `, filed `, `On this chart since` or `Gone from this chart`.

- [ ] **Step 2: Failing tests for the state** (`view_tests.rs`), each with a one-mark `StatusRead`:

```rust
#[test] fn each_kind_colours_the_light_as_the_design_says()      // a table: (read, state, count)
#[test] fn the_worst_state_wins_and_the_count_is_red_and_amber_together()
#[test] fn a_doubted_link_an_unreadable_note_and_an_unknown_kind_are_never_green()
#[test] fn an_undone_move_is_amber_for_seven_days_by_the_nodes_clock()   // 7 days: amber; 7 days + 1 s: history
#[test] fn every_mark_of_every_statement_kind_gives_exactly_one_item()   // 4 + 5 kinds × 6 StatementKinds
#[test] fn what_left_or_waits_to_arrive_carries_no_event_id()    // no uuid in the JSON but the move's own
#[test] fn only_the_mover_is_offered_withdraw_on_an_uncounted_arrival()  // and the settle sentence otherwise
#[test] fn a_waiting_move_from_here_can_always_be_withdrawn()
#[test] fn two_moves_naming_two_parts_of_one_note_give_two_items_and_a_tag_each()
#[test] fn an_allergy_line_waiting_to_arrive_raises_the_alert_and_a_none_known_does_not()
```

  The table of the first test: waiting here red; arrived uncounted red; left uncounted red; waiting to arrive red for
  `AllergyLine` and `Record`, amber for the other four; declined, returned, taken back amber; arrived and left
  history, so green; a note in trouble amber; notes that cannot be read amber. In doubt: `unknown`, whatever else.

- [ ] **Step 3: Run; see them fail.** From `cairn-gui/`: `cargo test -p cairn-gui-tauri record_status`, then
  `cargo test -p cairn-gui-tauri reattribution::` (cargo takes one filter a run).

- [ ] **Step 4: Implement.** `unknown` is only ever `in_doubt` here (a failed read is an `Err`, Task 3). In doubt the
  items are still listed and `spoken` is the could-not-be-read name. Until Task 5 calls it, `record_status/mod.rs`
  carries `#![allow(dead_code)] // Task 5 registers the command`.

- [ ] **Step 5: Run; PASS. Mutate once:** make `Record` amber on arrival, see red, put it back.

- [ ] **Step 6: Commit** `feat: the record status, worded and graded by pure functions (#1302)`

---

### Task 3: One read, one snapshot

**Files:**
- Modify: `src/record_status/mod.rs`
- Create: `src/record_status/db_tests.rs`

**Interfaces:**
- Consumes: `status_view`; `cairn_node::reattribution_marks::marks`, `exception_marks`, `list_patient_notes`,
  `patient::person::person_charts`, `medication::read::set_has_doubted_link`, `medication::snapshot::in_snapshot`.
- Produces: `pub async fn record_status_impl(state: &AppState, patient_id: &str) -> Result<RecordStatusView, ErrorView>`
  and `#[tauri::command] record_status` (JS key `patientId`; registered in Task 5).

- [ ] **Step 1: Failing DB tests** on `move_note::db_tests::world`:

```rust
async fn a_waiting_move_is_red_and_tags_every_part_of_the_note()
async fn the_chart_a_note_left_is_told_nothing_of_where_it_went()  // chart B's id and the note's ids absent from the JSON
async fn a_waiting_allergy_line_and_a_waiting_medication_line_are_items_here()   // #1293
async fn an_uncounted_arrival_offers_withdraw_to_its_mover_only()  // Sue here: true; Zed, nobody, Don't know: false
async fn a_mover_who_has_a_new_key_is_still_the_mover()
async fn a_doubted_link_is_unknown_and_tags_nothing_of_the_linked_chart()
async fn a_node_that_refuses_the_marks_is_an_error_never_green()   // `window_without` the marks function
async fn fixture_mode_is_green_with_no_items()
```

  The uncounted arrival: file Sue's move (it waits), then write the overlay rows an older build wrote, with the two
  statements of `crates/cairn-node/tests/common/uncounted_kit.rs` `old_build_rows`, as a helper
  `pub(crate) async fn uncounted_arrival(…) -> Uuid` in this file. Task 4 uses it.

- [ ] **Step 2: Run with `--nocapture`; see them fail.**

- [ ] **Step 3: Implement.** Everything in one `in_snapshot`. The mover test, for the uncounted arrivals only:
  `SELECT cairn_note_key_actor($1) = cairn_note_staff_actor($2)`, where NULL is *no*. A failure answers
  `chart_read_failed(db.explain(e))`.

- [ ] **Step 4: Run; PASS, no `skipped:`. Commit** `feat: one snapshot reads a record's status (#1302, #1293)`

---

### Task 4: Withdraw, for every kind and for an uncounted arrival

**Files:**
- Create: `src/reattribution/withdraw.rs`, `withdraw_tests.rs`, `withdraw_db_tests.rs`
- Modify: `src/reattribution/move_note.rs` (`led`, `not_known`, `read_failed`, `NOT_HERE` become `pub(super)`),
  `src/reattribution/mod.rs`

**Interfaces:**
- Produces: `pub async fn withdraw_impl(state, patient_id: &str, move_id: &str, credential: Option<Credential>) ->
  Result<NoteSignReport, ErrorView>` and `#[tauri::command] withdraw_reattribution` (JS keys `patientId, moveId,
  credential`; registered in Task 5). The old command stays until Task 6.

**The words** (`KIND` is `StatementKind::words()`, unchanged):

| When | Text |
|---|---|
| waiting, withdrawn | `The move was withdrawn. KIND stays on this chart.` |
| uncounted, withdrawn | `The move was withdrawn. KIND has gone back to the other chart.` |
| a dose since | `A dose was recorded on this chart since. Withdrawing would leave it behind. Ask whoever runs the node.` |
| anything else since | `Something was added to it on this chart since. Withdrawing would leave it behind. Ask whoever runs the node.` |
| not known whether it grew | `Whether anything was added to it since cannot be read here, so the move was not withdrawn. Ask whoever runs the node.` |
| neither waits nor is uncounted here | today's `NOT_WAITING`, read again (`stale`) |

- [ ] **Step 1: Failing tests.** Pure: the outcome for both arms and every kind, and #814's *NOT known*. Source guard:
  in `withdraw_impl` the checks come before `signer_for_act`, which comes before `withdraw_move`
  (`source_guard::position`, as `the_order_of_steps`). DB:

```rust
async fn a_waiting_allergy_lines_move_is_withdrawn_and_the_line_stays()
async fn a_waiting_medication_lines_move_is_withdrawn()
async fn an_uncounted_arrival_goes_back_and_says_so()
async fn a_dose_given_since_it_arrived_refuses_before_the_key()   // no withdraw event; the give still reads with its order
async fn an_addition_since_it_arrived_refuses_before_the_key()
async fn a_declined_an_arriving_and_another_charts_move_are_refused_before_the_key()
```

  "Before the key" is shown by passing no credential: the answer is the refusal, never *enter your passphrase*.

- [ ] **Step 2: Run; see them fail.**

- [ ] **Step 3: Implement.** The added events are the union of `cairn_reattribution_statement(e).events` over the
  mark's events, less the mark's events; a statement of `'{}'` or no row is "cannot be read". The sentence is the
  dose's when any added event is a `clinical.medication-given.asserted` (`countersign_tray::event_types`). The check
  and the act are two transactions; the comment says so and names #1490, which keeps the floor's own check.

- [ ] **Step 4: Run; PASS, no `skipped:`. Commit**
  `feat: withdraw any waiting or uncounted move, never parting a dose from its order (#1302, #1490)`

---

### Task 5: The light and the panel

**Files:**
- Create: `src-ui/record_status.js`, `src/record_status_webview_tests.rs`
- Modify: `src-ui/index.html`, `style.css`, `notes.js`, `allergies.js`, `main.js`, `src/main.rs`,
  `src/command_registry_tests.rs`, `src/frame_webview_tests.rs`

**Interfaces:**
- Consumes: `record_status`, `withdraw_reattribution`; `whyLine`, `moveIdLine` (notes_move.js); `focusInTab`
  (dashboard.js); `chartAct`, `signInFlight`, `behindTheRecord`, `clearSigner`, `signerCredential`, `refresh`.
- Produces: `recordStatus` (the last answer, `{ failed: text }`, or null while being read),
  `readRecordStatus(patient)`, `clearRecordStatus()`, `openRecordStatus(itemKey)`, `rowHolding(ids)`.

**Markup,** in `#dash-patient .dash-head`, before `#kind-band`:

```html
<button id="record-status" type="button" aria-expanded="false" aria-controls="record-status-panel"></button>
<div id="record-status-panel" role="region" aria-labelledby="record-status-heading" hidden>
  <h2 id="record-status-heading" tabindex="-1">Record status</h2>
  <p id="record-status-said" tabindex="-1" hidden></p>
  <p id="record-status-doubt" hidden></p>
  <p id="record-status-none" hidden>Nothing outstanding</p>
  <h3 id="record-status-attention-heading" hidden>Needs attention</h3>
  <ul id="record-status-attention" aria-labelledby="record-status-attention-heading"></ul>
  <h3 id="record-status-moved-heading" hidden>What moved</h3>
  <ul id="record-status-moved" aria-labelledby="record-status-moved-heading"></ul>
</div>
```

- [ ] **Step 1: Failing source guards:**
  - the light stands in the pinned head, before the name; the panel right after it; neither has `role="dialog"` or
    `aria-modal`, and the script calls no `showModal`;
  - `readRecordStatus` drops an answer for another chart or an older read (`patient === displayedPatient && revision
    === statusRevision`), and its `catch` sets the failed state;
  - `drawLight` sets `aria-label` from Rust's `spoken`, and both of its own names are the literals
    `Record status: could not be read` and `Record status: being read`; it reads no colour from the answer;
  - a reason goes through `whyLine` and an id through `moveIdLine`; no `innerHTML`, no template string;
  - `withdrawMoveOf` guards on `noteDraft !== null || signInFlight()`, runs in `chartAct(…, "record-status-said")`,
    clears the strip on both paths and ends in `refresh(said, behind)`;
  - `clearChart` calls `clearRecordStatus`, which also raises `statusRevision` and hides the panel;
  - the script reads no field of `RecordStatusView`, `ItemView` or `TagView` that Rust does not send (`fields_read_in`);
  - the registry test lists `record_status.js`; `REGIONS` lists the new ids.

- [ ] **Step 2: Run; see them fail.**

- [ ] **Step 3: Implement.**
  - **When it reads:** `readNotes(patient)` begins with `void readRecordStatus(patient)` (so every chart read and
    every note act reads it), and so does allergies.js's `afterSigned`. While a re-read runs, the last answer stays.
  - **Drawn:** `data-state` on the button and `■`, `▲`, `○` or `◌` with the count, `?` or `…`, in `aria-hidden` spans.
    The panel is `position: fixed` (the dashboard clips what overflows it, and the head's height sets the dashboard's
    lowest height, so the panel must not count in it); script sets its place under the button on open and on resize;
    `max-height` and its own scroll; `overflow-wrap: anywhere`.
  - **Closing:** the button again, or Escape inside the panel or on the button, which returns focus to the button. A
    press elsewhere does not close it. Leaving the chart does.
  - **Items:** words, `settle`, reason, id, then **Withdraw the move** when `can_withdraw`, and `go_to_label` only when
    `rowHolding(go_to)` finds a row. Accessible names add the item's words. Withdraw is `disabled` while a draft is
    open or an act is in flight, set on every draw and by `showEditor` (notes.js).
  - **A redraw** keeps focus on the same button of the same item key, else moves it to the heading, and touches focus
    only when it was inside the panel. Nothing is drawn into a closed panel's focus.
  - **After Withdraw** the outcome is said in `#record-status-said` with focus on it. It goes with the next press or
    when the panel closes; `refresh` says it in the bottom line as well.
  - **`rowHolding(ids)`:** the first `#note-list > li` whose `data-parts` holds one of the ids, else the first `li` of
    `#allergy-details` whose `data-shown` does (Task 6 writes it).

- [ ] **Step 4: Run the guards; PASS. Commit** `feat: the status light and its panel (#1302)`

---

### Task 6: The panes keep one tag

**Files:**
- Modify: `src/allergy_pane.rs`, `src/countersign_tray/detail.rs`, `src/notes.rs`, `src/notes_parts.rs`,
  `src/notes_compound.rs`, `src/reattribution/{marks_view,exception_view,move_note,mod}.rs`, `src/main.rs`
- Modify: `src-ui/record_status.js`, `notes_move.js`, `notes.js`, `allergies.js`, `index.html`, `style.css`
- Delete: `src/notes_move_exceptions_webview_tests.rs`
- Test: `notes_parts_tests.rs`, `notes_compound_tests.rs`, `notes_tests.rs`, `allergy_overlays_pure_tests.rs`,
  `notes_move_webview_tests.rs`, `record_status_webview_tests.rs`, `exception_db_tests.rs`

**Interfaces:**
- Consumes: `held_by_moves` (Task 2), `rowHolding` (Task 5).
- Produces: `shown_ids: Vec<String>` on `AllergyLine`, `NoneLineView` and `EnteredInErrorLine` (its own id first, then
  `allergy_shows`); `note_pane(list, opened, terminal, claim, claim_actor, failed, held: Option<&HashSet<Uuid>>, now,
  tz)`; `tagRows()`.

- [ ] **Step 1: Failing tests.**
  - `allergy_pane`: a corrected line's `shown_ids` holds its older version's id; a de-labelled line's, its de-label's; a
    struck line's, its withdrawal's; two current versions of one line each hold their own.
  - `compound_view`: `can_move` is false when any part is in `held`, true when none is, and **false for every note when
    `held` is `None`**. `NotePane` and `CompoundView` serialise none of `moves`, `moved_here`, `move_waiting`,
    `move_declined`, `move_returned`, `moved_here_uncounted`.
  - DB: with the marks function refused (`window_without`), `note_list_impl` still answers the notes, with no Move.
  - Webview guards: `renderNotes` and `renderAllergies` each end in `tagRows()`, and so does the draw of a status
    answer; every allergy row writer sets `data-shown`; `tagRows` removes old tags first, adds at most one per row, and
    its button calls `openRecordStatus` with that tag's item; a failed or unread status leaves no tag; index.html holds
    none of `note-slips`, `note-move-exceptions`, `note-arriving`; the text is exactly `may be another patient's`.

- [ ] **Step 2: Run; see them fail.**

- [ ] **Step 3: Implement.** In `note_list_impl` the marks are read **last** in the snapshot and an error there is
  `None`, logged: a refused statement ends the transaction, and nothing is read after it. Remove `MovedHereView`,
  `WaitingView`, `SlipView`, `MoveMarksView`, `CompoundMarks`, `compound_marks`, `move_marks_view`,
  `ExceptionOnNoteView`, `ExceptionLineView`, `CompoundExceptions`, `Place`, `newest_on`, `compound_exceptions`,
  `exception_lines`, the old withdraw command and its tests, and in JS `noteMoveMarks`, `withdrawButton`,
  `withdrawMove`, `sendWithdraw`, `exceptionItem`, `slipItem`, `renderMoveMarks` and `clearMoveMarks`. Move's own
  outcome (`#note-move-outcome`) keeps its rule. The tag's accessible name is `May be another patient's: see the
  record status`.

- [ ] **Step 4: Prove nothing dropped:** `grep -rn` for each removed name finds nothing in `src`, `src-ui` or
  `crates`. Every sentence test of the removed functions has its counterpart in Task 2's; list the pairs in the
  commit body.

- [ ] **Step 5: Run the whole crate's tests; PASS, no `skipped:`. Commit**
  `feat: the panes keep one tag; every move message is in the panel (#1302, #1293, #1311)`

---

### Task 7: What affects treatment is seen without a press

**Files:**
- Modify: `src-ui/dashboard.js`, `src-ui/record_status.js`
- Test: `src/frame_dashboard_webview_tests.rs`, `src/record_status_webview_tests.rs`

**Interfaces:**
- Produces: `recordAlertLines()` in record_status.js, answering `{ key, text, source, ambient, open }`; dashboard.js's
  lines may carry `open`, a function pressed instead of `focusInTab(source)`.

- [ ] **Step 1: Failing guards.** `alertLines` pushes `...recordAlertLines()`; the failure text is exactly `Whether an
  entry here may be another patient's could not be read.`; the allergy text is Rust's `allergy_alert`; neither is
  ambient; `announceAlerts` counts a line whose source is in no tab panel as not on screen (today `closest(…).hidden`
  would throw there); a status draw queues `queueDashRedraw()`.

- [ ] **Step 2: Run; see them fail. Step 3: Implement.** Both lines open the panel: the allergy one at its item, the
  failure at the heading, where the failure's own words are shown.

- [ ] **Step 4: Run; PASS. Commit** `feat: a waiting allergy and an unread status are in the alerts (#1302, #1402)`

---

### Task 8: The tray's word, the walk, and the documents

**Files:**
- Modify: `src-ui/countersign_tray.js:248`, `src/countersign_tray_webview_tests.rs`
- Create: `docs/spec/decisions/0126-one-light-per-chart-says-what-is-outstanding.md`
- Modify: `mkdocs.yml`, `docs/spec/decisions/README.md`, `docs/spec/index.md` (v0.128), the spec's window section that
  cites ADR-0123 to 0125, `results/RUNBOOK.md` (§47; §43 to §45 where they describe marks in the notes pane),
  `results/TEMPLATE.md`, `docs/developers/durable-rules.md`, `docs/HANDOVER.md`, `docs/ROADMAP.md`

- [ ] **Step 1:** Failing guard: the tray's summary says ` · recorded here ` and no ` · filed `. Implement. PASS.

- [ ] **Step 2: The headless walk** (the house recipe: copied `src-ui`, stubbed `invoke`, Chromium and WebKit). Assert
  computed visibility, never `textContent` alone. Every state drawn; the panel fully inside the window at 1000 × 720
  and at the narrow width; Review Focus 1, 2, 3 and 5; Escape and focus; a reason holding `<b>`, a newline and 4 000
  characters; a tag surviving an unrelated allergy write; nothing but the tag left in the panes; *Go to* opening
  the right tab; the light readable without colour (greyscale screenshot). Its summary goes in the PR.

- [ ] **Step 3: The documents.** ADR-0126 records the maintainer's ruling 3, the four states and their reasons, the 7
  days, the one read, the wording rulings 1, 2, 3 and 7 of #1311, and *Not guaranteed*. Check it sentence by sentence
  against the code. RUNBOOK §47: the ≤ 5 s stopwatch, the light in greyscale, VoiceOver on light, panel and tag,
  Withdraw with a typed passphrase, plain Tab.

- [ ] **Step 4: Every gate CI runs, in its order, after the last edit** (`.github/workflows/rust.yml`, `docs-check.yml`):
  fmt, clippy, `cargo doc` with `-D warnings`, tests in both workspaces, the root source guards, `mkdocs build`.

- [ ] **Step 5: Commit** `docs: ADR-0126, spec v0.128, RUNBOOK §47`; update PR #1488's body; comment on #1293, #1311
  and #1402 with what is built and what is left.
