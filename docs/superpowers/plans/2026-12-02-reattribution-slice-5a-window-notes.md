# Reattribution slice 5a — a note moves from the window — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for
> tracking.

**Goal:** A clinician moves a misfiled note to the right patient's chart from the window in one act, and both
charts say what happened.

**Architecture:**
- **One new floor file, db/097**, with two window-facing definer reads: the statement an event belongs to (so
  `move_statement` runs on the window's login and the CLI and window share one path), and the marks of a set of
  charts as `SETOF jsonb`.
- **One new local-door refusal:** a note with an open draft adding to it is not moved (db/091 and db/094 in
  place, from one function; db/070's header door takes the chart lock so the two cannot cross).
- **The window** remembers this sitting's opened charts (ids and times only), offers them and a search as
  destinations, files the move with the strip's signature, and draws the marks the notes read now carries.

**Tech stack:** PostgreSQL 18 (db/097 new; db/070, db/091, db/094 in place, ADR-0080), Rust (`cairn-event`,
`cairn-node`, `cairn-gui-tauri`), plain JS (no npm, no bundler).

**Spec:** [`specs/2026-12-02-reattribution-slice-5-window-design.md`](../specs/2026-12-02-reattribution-slice-5-window-design.md)
(approved 2026-12-02), section *Design — 5a*. Decisions: ADR-0118 to ADR-0122. Issues: #1219, #1226.

## Calls made in writing this plan (for the maintainer to check)

1. **The recent list holds chart ids and opening times, not patient rows.** `move_destinations` reads each
   patient's row fresh (`candidates_by_id`), as the tray does. No extra patient name sits in window memory, a
   renamed patient reads right, and a chart opened by registering joins the list with no special case.
2. **Who owns the sitting.** The list has an owner (a staff id, or nobody). Naming a person when the owner is
   someone else empties it. Picking "Don't know" when the owner is somebody empties it. The first naming after
   nobody keeps it. The idle re-lock empties it.
3. **The mover's name comes back from the marks read** (`cairn_note_signer_name`, already window-facing), so
   the window makes no second call per mark.
4. **The marks are read by their own function beside the notes read,** inside the pane's existing snapshot,
   not folded into `list_patient_notes` (which a dozen suites construct and call).
5. **The Move button is not shown on a note whose move already waits** (the floor allows one pending move per
   statement); **Withdraw the move** stands there instead.
6. **`cairn_reattribution_marks` reports `left` and `waiting-to-arrive` without event ids,** so the least is
   handed over by construction and the payload test is about the function, not only the command.

## Global Constraints

- **One path.** The CLI and the window both move through `cairn_node::reattribution::move_statement`.
- **A door the window calls lands in a new file** (ADR-0111 decision 2): db/097. Every function in it is
  `SECURITY DEFINER`, `SET search_path = public, pg_temp`, `REVOKE EXECUTE … FROM PUBLIC`, `GRANT EXECUTE … TO
  cairn_window`, and is added to `db/window_door_surface.txt` (regenerate:
  `CAIRN_REGEN_DOOR_SURFACE=1 cargo test -p cairn-node --test window_door_surface`).
- **A rule that guards what may move runs at filing AND at countersign, from one function,** at this node's
  doors only. A peer's move is admitted as stated (ADR-0118 decision 9). A withdraw is never refused by it.
- **"Events on these charts now" gathers candidates first** (signed under the charts, UNION moved to them, in a
  MATERIALIZED CTE), then asks `cairn_chart_of`. Never an overlay sub-select inside an `OR`.
- **A reader of every move skips sealed and deferred rows and casts nothing unchecked** (`NOT m.sealed`,
  `cairn_replay_eligible(m)`, `CASE` around each cast), as `cairn_reattribution_pending` does.
- **Lock order:** the move's lock, then charts in uuid order (Ruling R7). The one lock this slice adds is the
  chart lock SHARED in db/070's header branch, taken after the draft's advisory lock; the move door takes no
  draft lock, so no cycle is possible.
- **Generation.** `SCHEMA_GENERATION` 97, `WINDOW_FLOOR_GENERATION` 97.
- **No new event type.** `twin_registry.rs` and both projection counts do not move.
- **Chart A never names chart B on screen, and B never A.** What a command sends the webview for a slip or a
  "waiting to arrive" line holds no chart id and no event id of the statement.
- **A peer's text is never joined into a window sentence.** `reason` is drawn in an element of its own, after a
  label the window wrote, through `textContent`.
- **No confirmation dialog.** No destination is preselected; **Move** does nothing until one is.
- **Sentences fixed below are copied verbatim** into SQL, Rust, JS and tests.
- **Files stay under 500 lines.** `notes.js` (484) and `state.rs` (499) gain nothing; `funnel/commands.rs`
  (443) and `notes.rs` (467) gain a few lines each.
- **Test gating.** DB-gated tests run on PG 18 (`PGHOST=127.0.0.1 PGPORT=5532`, `CAIRN_TEST_PG*` set). A green
  DB test is evidence only with `--nocapture` showing no `skipped:` line. Write each test RED first and see it
  fail; mutate once any test that is green on first run. Never pipe a test command in a way that hides its
  exit code. The IDE holds `target/`: use a fresh scratch `CARGO_TARGET_DIR`. Run in the FOREGROUND only. The
  `cairn-gui` tree is its own workspace with its own `Cargo.lock`; run its gate from `cairn-gui/`, and every
  root source guard that sweeps `cairn-gui/*/src` DB-free from the root.

## Review Focus

1. **The clinician picks a patient whose chart was just linked to the open one, or the open chart itself by
   search.** Expected: refused in words (*That is this patient's own chart*), nothing filed. Test in Task 5.
2. **The note was moved (or grew) at another terminal between drawing the row and pressing Move.** Expected:
   *This note is not on this chart now*, with no other chart's id on screen, the list read again, nothing
   half-done; a note that grew gets the floor's "leaves out event" sentence. Tests in Task 5.
3. **The reason is emptied, or is only spaces.** Expected: refused before the key is asked for (*Say why it is
   being moved*). Test in Task 5.
4. **A peer's reason holds a newline, markup, or 4 000 characters.** Expected: drawn as text in its own
   element, wrapped, forging no line. Test in Task 6.
5. **The answer to the commit never arrives (#814).** Expected: *Whether this note was moved is NOT known*,
   then a re-read; never "not moved". Test in Task 5.

---

### Task 1 — db/097: the statement read, `move_statement` on the window's login, generation and floor 97

**Files:**
- Create: `db/097_reattribution_window.sql` (header in db/095's style: what, why, ADR-0111 decision 2,
  replay-safe, "return shapes are final").
- Modify: `crates/cairn-node/src/db.rs` (the `include_str!` list, after `096_reattribution_medication`).
- Modify: `crates/cairn-event/src/schema_generation.rs`: `SCHEMA_GENERATION = 97`, `WINDOW_FLOOR_GENERATION =
  97`, the doc lines, and a ledger entry `generation: 97, floor: 97`, why: *"raised: the window draws a moved
  note's marks from db/097. A window older than 97 shows a note moved to a chart with nothing saying it came
  from another, and nothing on the chart it left"*, `old_window_misses: Some("that a note was moved from or to
  another patient's chart")`.
- Modify: every pinned figure the two bumps move: `grep -rn '\b96\b\|\b90\b' crates/*/src crates/*/tests
  cairn-gui/*/src db --include='*.rs' --include='*.txt'` and read each hit (the floor's `90` is pinned in
  window-floor tests in both trees).
- Modify: `crates/cairn-node/src/reattribution.rs` (`move_statement`'s first read).
- Modify: `db/window_door_surface.txt` (regenerated), `crates/cairn-node/tests/event_chart_readers.rs`
  (`READERS`: a `db/097_reattribution_window.sql` row with its count and reason).
- Test: `crates/cairn-node/tests/reattribution_window_statement.rs`.

**Interfaces:**
- Consumes: `cairn_statement_of(uuid) RETURNS uuid[]` (db/095), `cairn_chart_of(uuid, uuid)`,
  `common::owner_and_window(base) -> (Client, Client)`, `common::expect_as_window`,
  `reattribution_kit::{world, signed, compound, note_move, World}`.
- Produces: `cairn_reattribution_statement(p_event uuid) RETURNS TABLE(chart uuid, events uuid[], event_type
  text)`: no row when the event is not held; `events` is `'{}'` when it has no statement.

- [ ] **Step 1: the failing tests** (`db_test!` as in `reattribution_pending.rs`; the window client from
  `owner_and_window`):
  - `the_window_login_moves_a_note`: a note signed on A by `w.mover()`; `move_statement(&mut window, &w.mover(),
    ORIGIN, &note_move(root, b))` through `expect_as_window`; assert `needs == 0` and the note lists on B.
  - `the_statement_read_answers_as_the_door_does`: for a compound (root, addendum, sign-off), from each member:
    `events` equals `cairn_statement_of(member)` read as owner, `chart` is A; after the move, `chart` is B.
  - `an_event_not_held_gives_no_row`, `an_event_with_no_statement_gives_an_empty_set` (a registration event).
  - `only_the_window_role_may_call_it`: `SET ROLE cairn_agent` gets `42501`.
- [ ] **Step 2: run, see them fail** (`permission denied for function cairn_effective_chart` or `function
  cairn_reattribution_statement does not exist`).
  `cargo test -p cairn-node --test reattribution_window_statement -- --nocapture`
- [ ] **Step 3: write db/097's first function, register the file, bump both constants and the ledger.**
- [ ] **Step 4: `move_statement` reads `SELECT chart::text, array(SELECT x::text FROM unnest(events) x),
  event_type FROM cairn_reattribution_statement($1::text::uuid)`**; its two error sentences are unchanged.
- [ ] **Step 5: regenerate the door surface; fix every pinned figure; run** the new suite, then
  `reattribution_cli`, `reattribution_cli_streams`, `reattribution_notes`, `window_door_surface`,
  `event_chart_readers`, `cargo test -p cairn-event`, and `cargo test -p cairn-node --lib` (the loader list).
- [ ] **Step 6: commit** `feat(#1219): the window's login can move a statement (db/097, floor 97)`.

### Task 2 — the marks read

**Files:**
- Modify: `db/097_reattribution_window.sql` (second function).
- Create: `crates/cairn-node/src/reattribution_marks.rs`; register in `crates/cairn-node/src/lib.rs`.
- Test: `crates/cairn-node/tests/reattribution_marks.rs`; unit tests in the module for the pure function.
- Modify: `db/window_door_surface.txt`, `event_chart_readers.rs` (db/097's count).

**Interfaces:**
- Consumes: `event_reattribution(event_id, to_patient, by_event)`, `cairn_reattribution_in_effect(event_log)`,
  `cairn_reattribution_pending_state(event_log)`, `cairn_replay_eligible(event_log)`,
  `cairn_note_signer_name(text)`, `crate::patient::person::person_charts`,
  `crate::medication::read::set_has_doubted_link`; kits `countersign_kit::{case, peer_move, countersign,
  withdraw, defer}`, `reattribution_kit::{mv, compound}`.
- Produces (SQL): `cairn_reattribution_marks(p_charts uuid[]) RETURNS SETOF jsonb`. Every object has `move`,
  `kind`, `mover_key`, `mover_name` (null when the key is not enrolled here), `recorded_at`, `basis`, `reason`,
  `event_types` (text array). `arrived` and `waiting-here` also have `events` (uuid array). `left` and
  `waiting-to-arrive` have no `events` key and no chart id anywhere. Ordered by `recorded_at`, `move`.
  - **For each event, the marking move is the latest (by the move's HLC wall, counter, then event id) move in
    effect that names it and crosses the edge of `p_charts`:** `from` outside and `to` inside for `arrived`
    (and the event reads inside now, signed outside); `from` inside and `to` outside for `left` (and the event
    reads outside now). Objects are then gathered per `(move, kind)`.
  - `waiting-here`: a pending move with `from` in `p_charts`. `waiting-to-arrive`: a pending move with `to` in
    `p_charts` and `from` outside.
  - A move with both charts in `p_charts` gives nothing.
- Produces (Rust, `reattribution_marks.rs`):
  ```rust
  pub enum MarkKind { Arrived, Left, WaitingHere, WaitingToArrive }
  pub struct Mark {
      pub move_id: Uuid, pub kind: MarkKind, pub mover_name: Option<String>,
      pub recorded_at: chrono::DateTime<chrono::Utc>, pub reason: String,
      pub events: Vec<Uuid>, pub event_types: Vec<String>,
  }
  pub enum StatementKind { Note, AllergyLine, MedicationLine, DemographicEntry, Record }
  /// Pure. Every type `clinical.note…` → Note; `clinical.allergy…` → AllergyLine; `clinical.medication…` →
  /// MedicationLine; `demographic.…` → DemographicEntry; empty, mixed or anything else → Record.
  pub fn statement_kind(event_types: &[String]) -> StatementKind;
  impl StatementKind { pub fn words(self) -> &'static str }  // "A note", "An allergy line",
                                                             // "A medication line", "A demographic entry", "A record"
  /// The marks of the charts `list_patient_notes(patient)` shows: the person's charts, or `patient` alone
  /// when a link in the set is doubted. An object whose `kind` this build does not know is skipped.
  pub async fn marks(client: &(impl GenericClient + Sync), patient: Uuid) -> anyhow::Result<Vec<Mark>>;
  ```

- [ ] **Step 1: the failing tests**, each read as the window (`owner_and_window`), with a helper
  `kinds(marks) -> Vec<(MarkKind, Uuid)>`:
  - `a_moved_note_leaves_a_slip_and_arrives_marked`: A→B: A has one `Left` naming the move and
    `event_types` all `clinical.note…`; B has one `Arrived` whose `events` are the compound's three.
  - `moved_back_marks_only_the_chart_it_passed_through`: A→B→A: nothing on A, one `Left` on B.
  - `out_back_and_out_again_leaves_one_slip`: A→B→A→C: exactly one `Left` on A, naming the third move.
  - `a_later_move_inside_the_record_keeps_the_first_mark`: note signed under B, moved to A, A linked to A′,
    moved A→A′; `marks(A)` has one `Arrived` naming the **first** move.
  - `a_move_inside_one_record_marks_nothing`.
  - `a_waiting_move_marks_both_charts_and_moves_nothing`: a `needs` 1 move: `WaitingHere` on the source with the
    events, `WaitingToArrive` on the destination; no `Left`, no `Arrived`. Countersigned: becomes `Left` and
    `Arrived`. Withdrawn instead: nothing.
  - `a_slip_carries_no_event_and_no_chart`: the raw jsonb of a `left` and of a `waiting-to-arrive` object has
    no `events` key, and its text contains neither chart's uuid nor any moved event's uuid.
  - `a_sealed_or_deferred_move_raises_nothing_and_marks_nothing` (`countersign_kit::defer`).
  - `a_mover_not_enrolled_here_has_no_name` (`peer_move` signed by a key this node never enrolled).
  - `only_the_window_role_may_call_it`.
  - unit: `statement_kind` for each of the five, including a mixed set and an empty one.
- [ ] **Step 2: run, see them fail.** `cargo test -p cairn-node --test reattribution_marks -- --nocapture`
- [ ] **Step 3: write the function and the module.** Read `mover_key` in SQL for the name only; the Rust `Mark`
  does not carry it.
- [ ] **Step 4: run green, then mutate each test's cause once** (drop "latest", drop the edge test, drop `NOT
  sealed`, include `events` on `left`) and see the matching test go red; restore from a scratch copy, never
  `git checkout`.
- [ ] **Step 5: regenerate the door surface, update `event_chart_readers.rs`, commit** `feat(#1219): the marks
  a move leaves on both charts, read by the window`.

### Task 3 — a note someone is still adding to is not moved

**Files:**
- Modify: `db/091_reattribution.sql` (a section 5b function, called in `cairn_check_reattribution_local` after
  the `cairn_reattribution_medication_refusal` call), `db/094_reattribution_doors.sql` (the countersign branch,
  beside its call of the medication refusal), `db/070_note_addendum.sql` (the header branch).
- Test: `crates/cairn-node/tests/reattribution_open_addition.rs`; one case added to
  `crates/cairn-node/tests/reattribution_race.rs`.
- Modify: `crates/cairn-node/tests/event_chart_readers.rs` only if a count moved.

**Interfaces:**
- Consumes: `note_draft(draft_id, patient_id, addendum_to)`; an open draft is a row there (a spend deletes it);
  `cairn_note_draft_addendum_part_save(p_draft, p_patient, p_terminal, p_writer, p_narrative, p_stated_time,
  p_addendum_to)`; `cairn_lock_chart(uuid, boolean)`.
- Produces: `cairn_reattribution_open_addition_refusal(p_ids uuid[]) RETURNS text` (`STABLE`, no grant): the
  sentence when a `note_draft` row's `addendum_to` is one of `p_ids`, else NULL.
  - At the move door: `reattribution: someone is still adding to this note; it can be moved once that addition
    is signed or discarded`.
  - At the countersign door the same sentence ends `; it cannot be countersigned here as it stands`.
- Produces (db/070): in the `IF NOT FOUND` branch, `PERFORM cairn_lock_chart(p_patient, false);` before the
  `clinical_note` existence test, so a header is made either before a move takes the chart or after it has
  committed (and then answers `no-such-note`).

- [ ] **Step 1: the failing tests:**
  - `a_note_with_an_open_addition_is_refused`: save an addendum draft to the root, `mv` fails with the sentence;
    discard the draft, `mv` succeeds.
  - `it_moves_once_the_addition_is_signed`: sign the addendum; the move's set now holds it and moves.
  - `an_addition_to_any_part_counts`: the draft adds to a later part, not the root.
  - `a_draft_adding_to_another_note_does_not_block`.
  - `an_addition_begun_while_the_move_waits_is_not_countersigned`: `needs` 1 move filed, then a draft, then the
    countersign is refused with the countersign wording; a withdraw is still admitted.
  - `a_peers_move_is_admitted_and_strands_the_draft` (the Not-guaranteed case, pinned so nobody "fixes" it at the
    remote door).
  - race (`reattribution_race.rs`'s two-session harness, watching the second backend's own lock wait): session 1
    holds a move of the note open; session 2's `cairn_note_draft_addendum_part_save` waits on the chart lock and
    answers `no-such-note` once the move commits.
- [ ] **Step 2: run, see them fail.**
- [ ] **Step 3: write the function, its two calls, and the db/070 line.** No other draft door changes.
- [ ] **Step 4: run green**, plus `note_addendum_sign`, `note_draft*`, `reattribution_door`,
  `reattribution_countersign_door`, `reattribution_race`.
- [ ] **Step 5: commit** `fix(#1219): a note someone is still adding to is not moved`.

### Task 4 — this sitting's charts, and the destinations

**Files:**
- Modify: `cairn-gui/cairn-gui-tauri/src/whos_here.rs` (`Here`), `whos_here_tests.rs`.
- Modify: `cairn-gui/cairn-gui-tauri/src/funnel/commands.rs` (`open_chart_impl`, `open_after_registering`).
- Create: `cairn-gui/cairn-gui-tauri/src/reattribution/mod.rs`, `destinations.rs`, `destinations_tests.rs`.
- Create: `cairn-gui/cairn-gui-tauri/src-ui/notes_move.js` holding only `loadMoveDestinations(patientId)` (one
  `invoke("move_destinations", …)`), and its script tag in `index.html` after `notes_discard.js`:
  `command_registry_tests.rs` fails a registered command no script invokes, and no commit may be red.
- Modify: `cairn-gui/cairn-gui-tauri/src/main.rs` (`mod reattribution;`, `generate_handler!`).

**Interfaces:**
- Consumes: `cairn_node::patient::candidate_read::candidates_by_id(client, ids, today)`,
  `crate::funnel::view::{candidate_view, CandidateView}`, `AppState::{shown, displayed_patient, whos_here}`,
  `cairn_node::patient::person::person_charts`.
- Produces (`whos_here.rs`):
  ```rust
  pub const SITTING_CAP: usize = 5;
  impl Here {
      /// Remember that `chart` was opened now: newest first, once each, at most SITTING_CAP.
      pub fn opened(&mut self, chart: Uuid, at: chrono::DateTime<chrono::Utc>);
      /// This sitting's charts, newest first.
      pub fn sitting(&self) -> &[(Uuid, chrono::DateTime<chrono::Utc>)];
  }
  ```
  `Here::pick` applies call 2's owner rule; `Here::forget_claim` is unchanged, and a new `Here::end_sitting()`
  (empties the list and its owner) is called by `relock_impl` only. `whos_here_pick_impl` calls
  `forget_claim` before `pick`, so the owner is its own field, not read from the claim.
- Produces (`reattribution/destinations.rs`):
  ```rust
  #[derive(serde::Serialize)]
  pub struct DestinationView { pub row: CandidateView, pub opened: String }   // "opened here 13:55"
  #[derive(serde::Serialize)]
  pub struct DestinationsView { pub rows: Vec<DestinationView>, pub sentence: Option<String> }
  pub async fn move_destinations_impl(state: &AppState, patient_id: &str) -> Result<DestinationsView, ErrorView>;
  #[tauri::command] pub async fn move_destinations(state, patient_id: String) -> Result<DestinationsView, ErrorView>;
  ```
  It drops the open record's own charts (`person_charts`), reads the rest fresh, **inserts each into
  `state.shown`**, and formats the time in the terminal's zone as the notes do (`notes_time.rs`). With no row:
  `sentence = Some("No other chart was opened at this terminal in this sitting. Search for the patient.")`.
  The mock (`state.is_mock()`) answers one fixture row, admitted to `shown`.

- [ ] **Step 1: failing unit tests** (`whos_here_tests.rs`): `opened_keeps_five_newest_first_once_each`;
  `a_chart_opened_with_nobody_named_is_remembered`; `the_first_naming_keeps_the_sitting`;
  `naming_someone_else_empties_it`; `dont_know_after_a_named_person_empties_it`;
  `naming_the_same_person_again_keeps_it`; `the_relock_empties_it`; `the_bookmark_offer_is_unchanged`.
- [ ] **Step 2: failing tests** (`destinations_tests.rs`, `AppState::mock`, and one DB test in the style of
  `notes_review_db_tests.rs`): `the_open_records_own_charts_are_left_out`; `every_row_is_admitted_to_shown`
  (open a chart, which empties `shown`, then call, then `open_chart_impl` on a row succeeds);
  `an_empty_sitting_says_to_search`; `a_registered_chart_joins_the_sitting`.
- [ ] **Step 3: implement.** `open_chart_impl` and `open_after_registering` each call
  `state.whos_here.lock().await.opened(patient, Utc::now())`.
- [ ] **Step 4: run** `cargo test -p cairn-gui-tauri whos_here` and `… reattribution` from `cairn-gui/`; then
  `command_registry_tests` and `patient_name_inventory_tests`.
- [ ] **Step 5: commit** `feat(#1219): the window remembers this sitting's charts as move destinations`.

### Task 5 — the move, the withdraw, and the marks in the notes pane

**Files:**
- Create: `cairn-gui/cairn-gui-tauri/src/reattribution/move_note.rs`, `move_note_tests.rs`,
  `move_note_db_tests.rs`, `marks_view.rs`, `marks_view_tests.rs`.
- Modify: `cairn-gui/cairn-gui-tauri/src/notes.rs` (`note_list_impl`: read `marks` inside the existing
  `in_snapshot` closure, pass them on), `notes_parts.rs` (`NotePane`, `note_pane`), `notes_compound.rs`
  (`CompoundView`), `main.rs`, `src-ui/notes_move.js` (two more one-line wrappers, `sendMove(args)` and
  `sendWithdraw(args)`, so the registry test stays green).

**Interfaces:**
- Consumes: Task 2's `marks`, `Mark`, `MarkKind`, `statement_kind`; `cairn_node::reattribution::{move_statement,
  StatementMove, Moved}`; `cairn_node::reattribution_followup::withdraw_move`; `cairn_event::reattribution::Basis`;
  `cairn_node::chart_link::Reviewer`; `AppState::signer_for_act`; `link/unlink.rs`'s attempt shape (resolve,
  mock, checks, key, write, `commit_outcome_unknown_event`); `notes::NoteSignReport { text, behind_the_record }`.
- Produces (`marks_view.rs`, all pure):
  ```rust
  #[derive(serde::Serialize)] pub struct MovedHereView { pub words: String, pub reason: String }
  #[derive(serde::Serialize)] pub struct WaitingView  { pub words: String, pub reason: String, pub move_id: String }
  #[derive(serde::Serialize)] pub struct SlipView     { pub words: String, pub reason: String, pub move_id: String }
  #[derive(serde::Serialize, Default)]
  pub struct MoveMarksView { pub slips: Vec<SlipView>, pub arriving: Vec<String> }
  pub(crate) fn mover_words(name: Option<&str>) -> String;   // the name, or "someone not enrolled at this node"
  ```
  Sentences (`{who}` from `mover_words`, `{when}` the notes' own time words, `{Kind}` from `statement_kind`):
  - arrived: `Moved here from another patient's chart by {who}, {when}.`
  - slip: `{Kind} was moved to another patient's chart by {who}, {when}.`
  - waiting here: `Waiting for a second signature before it moves to another patient's chart. Filed by {who},
    {when}.`
  - arriving: `{Kind} is waiting to be moved here from another patient's chart. Filed by {who}, {when}.`
- Produces (`CompoundView`): `pub moved_here: Option<MovedHereView>`, `pub move_waiting: Option<WaitingView>`,
  `pub can_move: bool` (true when no part of the compound is in a `WaitingHere` mark). A mark belongs to the
  compound holding any of its `events`.
- Produces (`NotePane`): `pub moves: MoveMarksView`.
- Produces (`move_note.rs`):
  ```rust
  #[derive(serde::Serialize)]
  pub struct MoveReport { pub text: String, pub waits: bool, pub reasons: Vec<String>,
                          pub behind_the_record: Option<Recorded> }
  pub async fn move_note_impl(state: &AppState, patient_id: &str, event_id: &str, to: &str, reason: &str,
                              credential: Option<Credential>) -> Result<MoveReport, ErrorView>;
  pub async fn withdraw_note_move_impl(state: &AppState, patient_id: &str, move_id: &str,
                              credential: Option<Credential>) -> Result<NoteSignReport, ErrorView>;
  ```
  plus the two `#[tauri::command]`s `move_note` and `withdraw_note_move`.
  - **Order in `move_note_impl`, pinned by `source_guard::rust_fn`:** `displayed_patient` → mock → parse ids,
    reason not blank (*Say why it is being moved.*), `to` in `state.shown` (*That chart was not in a list on
    screen. Pick it again.*) and not one of the open record's charts (*That is this patient's own chart.*) →
    the note is on this chart now (next bullet) → `signer_for_act` → `move_statement` with `Basis::Misfiled`,
    `dose_received_by: None`.
  - Outcomes: `needs == 0` → `text: "Moved."`, `waits: false`. Otherwise `text: "Not moved yet: it needs a
    second person's signature."`, `waits: true`, `reasons` the floor's. A floor refusal: its own sentence, led
    by `Not moved: `. An unknown commit: `Whether this note was moved is NOT known: no ordinary answer came
    back while saving it (event {id}: {cause}). The chart shows whether it moved.` with
    `behind_the_record: Some(Recorded::Unknown)`.
  - Withdraw: `The move was withdrawn. The note stays on this chart.`; a refusal led by `Not withdrawn: `.
  - **The floor's "reads under chart X, not Y" refusal names the other chart's id, so the command asks first:**
    before the key, it reads `cairn_reattribution_statement(event)`; when the chart it answers is not one of
    the open record's charts (or there is no row) it refuses *This note is not on this chart now. The list has
    been read again.* and the script re-reads. A move that lands between that read and the door still shows
    the floor's sentence (a chart id, never a name): stated in the ADR, not parsed (#855's rule).

- [ ] **Step 1: failing pure tests** (`marks_view_tests.rs`): each sentence verbatim; an unenrolled mover; a
  mark attaches to the compound holding **any** of its events (an addendum's id); `can_move` false under a
  waiting mark; a `Left` mark of note types reads `A note was moved…`, of unknown types `A record was moved…`;
  the serialised `SlipView` and `arriving` strings contain no uuid but the slip's own `move_id`.
- [ ] **Step 2: failing command tests** (`move_note_tests.rs`, mock; `move_note_db_tests.rs`, DB, run locally:
  CI does not run this crate's DB tests, #905): the five Review Focus cases 1, 2, 3 and 5 as named there;
  `a_move_by_its_author_takes_effect` (the note list on A no longer holds it, `moves.slips` has one, B's pane
  marks it `moved_here`); `a_move_of_anothers_note_waits` (`waits`, the pane's `move_waiting`, `can_move`
  false, B's `moves.arriving` has one); `the_filer_withdraws_a_waiting_move`; `a_note_with_an_open_addition_is_
  refused_in_the_floors_words`; `the_order_of_steps` (source guard); `the_marks_are_read_in_the_notes_snapshot`
  (source guard: in `note_list_impl`, the `marks(` call sits inside the `in_snapshot` closure, after
  `list_patient_notes(`).
- [ ] **Step 3: implement**, the marks read first (so the DB tests can assert the pane), then the two commands.
- [ ] **Step 4: run** the crate's tests from `cairn-gui/` with the DB env set, `--nocapture`, no `skipped:`.
- [ ] **Step 5: commit** `feat(#1219): the window moves a note, withdraws a waiting move, and reads the marks`.

### Task 6 — the webview

**Files:**
- Modify: `cairn-gui/cairn-gui-tauri/src-ui/notes_move.js` (Tasks 4 and 5 made its three wrappers).
- Create: `cairn-gui/cairn-gui-tauri/src/notes_move_webview_tests.rs`.
- Modify: `src-ui/index.html` (a `<ul id="note-slips">` and a
  `<p id="note-arriving">` region beside `note-discards`), `src-ui/notes_compound.js` (`withButtons` appends
  what `moveControls(compound)` returns, one line), `src-ui/notes.js` only where the pane is rendered (one call:
  `renderMoveMarks(pane)`), `src-ui/style.css`, `src/main.rs` (the test module).

**Interfaces:**
- Consumes: `loadMoveDestinations`, `sendMove`, `sendWithdraw`, `cell`, `el`, `signerCredential`,
  `clearSigner`, `signInFlight`, `noteDraft`,
  `displayedPatient`, `refresh`, `failureText`, `behindTheRecord`, `openChart(patientId, statusId)`, the link
  panel's form builder and `invoke("link_search", { form, charts })`; Task 4's and Task 5's commands and views.
- Produces: `moveControls(compound) -> Node[]` (the mark line or lines, then either the **Move to the correct
  patient** button or **Withdraw the move**); `renderMoveMarks(pane)`; `pressMove(compound, row)`;
  `withdrawMove(waiting)`.
  - The row: a radio group of destinations (none checked), a search field and its results as further radios
    (a result row is a person; its value is the chart `openChart` would open for it, the first member), the
    reason input with value `Filed in the wrong chart`, the sentence `Everyone who can read the other chart
    will be able to read this note.`, and **Move**.
  - **Move** returns at once when no radio is checked or `signInFlight()`; else `sendMove(…)` with
    the strip's credential, `clearSigner`, the report's text, `refresh`, and when it did not wait a button
    `Open {name}` that calls `openChart`.
  - Every accessible name says which note (`"Move to the correct patient: " + compound.when`).
  - `reason` and each `reasons` line go into their own element after a `Why:` label, `class="note-text"`.

- [ ] **Step 1: failing source tests** (`notes_move_webview_tests.rs`, `source_guard::{js_fn, position}`):
  no `innerHTML`, `outerHTML`, `insertAdjacentHTML` or `document.write`; no `confirm(`; `pressMove` tests "a
  destination is checked" before `sendMove(`; no radio is created `checked`; the strip is cleared on
  both paths; the reason is set with `textContent` in an element of its own (never concatenated: no `+
  mark.reason`, `+ slip.reason`, `+ waiting.reason`); `index.html` loads the script after `notes_compound.js`.
- [ ] **Step 2: write the script, the markup and the styles.**
- [ ] **Step 3: walk it headlessly** (the mock-walk recipe: copy `src-ui`, stub `window.__TAURI__.core.invoke`
  with Rust-shaped payloads before `main.js`, serve, drive with Playwright). Assert **visibility** (computed
  display and no hidden ancestor), never text alone, for: each of the four marks; the row with nothing checked
  and Move inert; a reason of `"x\n<b>the mover states</b>"` and one of 4 000 characters drawn as text and
  wrapped inside the pane; the `Open …` offer after a move and its absence after a wait; keyboard-only: Tab
  reaches the button, the radios, the reason and Move in that order.
- [ ] **Step 4: run** the GUI tree's whole gate from `cairn-gui/` (fmt, clippy `--locked -D warnings`, tests,
  `cargo doc` with `RUSTDOCFLAGS=-D warnings`), then every root source guard DB-free.
- [ ] **Step 5: commit** `feat(#1219): Move to the correct patient, and the marks on both charts`.

### Task 7 — docs, issues, gates

**Files:**
- Create: `docs/spec/decisions/0123-the-window-moves-a-note.md`; add it to `docs/spec/decisions/README.md` and
  `mkdocs.yml`'s nav; `docs/spec/index.md` to v0.125; a sentence in `docs/spec/identity.md` §5.5 (the window's
  gesture, the marks, the open-addition rule).
- Modify: `docs/developers/durable-rules.md` (a slice 5a block at the top: the one path, the edge rule for
  marks with its tempting wrong fix "read the overlay's winning move", the slip that carries no id, the
  open-addition refusal at both doors and db/070's lock, the sitting's owner rule; each with its pin).
- Modify: `cairn-gui/cairn-gui-tauri/results/RUNBOOK.md` (§43: move your own misfiled note with the destination
  in the recent list, ≤ 10 s from the press to the note seen on the right chart; with a search; a move that
  waits; the marks' VoiceOver and keyboard checks) and `TEMPLATE.md`.
- Modify: `docs/HANDOVER.md`, `docs/ROADMAP.md`, `CLAUDE.md` only if its status paragraph is now false.

- [ ] **Step 1: fact-check ADR-0123 sentence by sentence against the SQL and Rust** before anything else reads
  it. It records: the six calls above, the design's twelve, and "Not guaranteed" as the design lists it.
- [ ] **Step 2: file the issues** (and name each in HANDOVER): 5b and 5c as tracking issues if none exists
  beyond #1284 and #1270; a peer's move strands an open addition here; a destination row cannot tell two
  patients of one name and age apart (comment on #673); a demographic entry has no window gesture (comment on
  #1211). Check every commit message and the PR body with `scripts/check_closing_keywords.py` **before**
  committing.
- [ ] **Step 3: the gates, in CI's order, after the last edit:** `cargo fmt --check`, clippy, `cargo doc`, the
  docs build (`uv run --with-requirements docs/requirements.txt -- mkdocs build`), `cargo deny`, then
  `scripts/run-db-gated-tests.sh` detached in a worktree at the branch head (about two hours), and the GUI
  tree's gate with its DB tests.
- [ ] **Step 4: whole-branch review** asked to trace one question through every layer: *can anything the window
  shows for chart A tell its reader who chart B's patient is, and can a note ever be drawn without its mark?*
  Fix what it finds, or file it.
- [ ] **Step 5: commit, push, mark PR #1291 ready.**

## Paper-parity benchmark (§1.2)

- **Paper counterpart:** a sheet filed in the wrong folder is taken out, filed in the right one, and a slip is
  left where it was: *removed to another chart*, date, initials.
- **Steps:** paper N = 3 (pull the sheet, file it, leave the slip) → architecture M = 1 (one attested event;
  the slip and the mark are derived) → window K = 1 (*Move to the correct patient*: pick, sign, press). When a
  second person is needed, paper has the same extra act. M ≤ N.
- **Time + cognitive load:** ≤ 10 s from pressing *Move to the correct patient* to seeing the note on the right
  chart, with the destination in the recent list and the reason untyped. Measured by RUNBOOK §43, which this
  slice writes and a human runs. Outside the budget is a finding to file, never a budget to change.
