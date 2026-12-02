# Reattribution slice 4b — a medication line moves — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for
> tracking.

**Goal:** A medication line filed under the wrong chart can be moved to the right one through this node's own
door and the CLI, as a note, an allergy line and a demographic entry can today.

**Architecture:**
- **The unit is the line, and a line is a restore lineage.** `cairn_statement_of` (db/095) gains a medication
  branch that calls one helper in a new file, db/096. The members are every readable medication event on the
  chart whose thread is in the line, plus the set-aside versions beside those threads and their "checked"
  events.
- **Two medication rules at this node's doors**, from one function run where a move is filed and again where it
  is countersigned: a reconciled line is refused, and a line holding a standing given dose moves only when the
  move states `dose_received_by: "destination"`.
- **The tier.** A move naming a standing given dose computes `needs` 1 (ADR-0118 decision 9, which the tier
  function does not implement yet).
- **Readers follow the event.** A sign-off signed under another chart reads stale; the count of a chart's
  sealed medication events without custody counts the chart each event is on now.
- **CLI.** `cairn-node reattribute` gains `--dose-received-by`. No window change: that is slice 5.

**Tech stack:** PostgreSQL 18 (db/096 new; db/034, db/048, db/091, db/094, db/095 edited in place, ADR-0080),
Rust (`cairn-event`, `cairn-node`).

**Spec:** [`specs/2026-12-01-reattribution-slice-4-other-streams-design.md`](../specs/2026-12-01-reattribution-slice-4-other-streams-design.md)
(approved 2026-12-01), section *Design — 4b*. Decisions: ADR-0118, ADR-0119, ADR-0120, ADR-0121. Issues: #1219,
#1226.

## Calls made in writing this plan (for the maintainer to check)

The design says 4b's "own plan pins the detail". These are the details pinned, where they go beyond its words.

1. **A line is the whole restore lineage, not one thread.** The design's unit is "every event of one medication
   thread … and the set-aside versions (and their checked and restore events)". A restore (db/080) starts a
   *new* thread and stops the one it replaces, and the floor's "never two current lines" rule spans the whole
   tree (`cairn_medication_restore_lineage`). Moving one thread alone would put half the tree on each chart: the
   stopped original on A, its replacement on B. So the unit is every thread of the lineage, on the chart the
   named event is on.
2. **The tier function gains the given-dose reason.** The design says a line with a given dose needs a
   countersignature "already". It does not: `cairn_reattribution_needs` (db/094) checks signer, age and Tier 3
   only. Task 3 adds it.
3. **`dose_received_by` is judged only when the set holds a standing given dose.** With none, the key says
   nothing and is ignored, whatever its value.
4. **The refusal's remedy is reworded** from the design's "stop the line on this chart and chart it afresh on
   the other", because a stat line that was given is already stopped. Task 3 fixes the sentences.
5. **Thread membership is read from each event's clear payload**, as the sign-off's commitment reads it
   (`cairn_medication_thread_commitment`, db/034), not from the projections: `medication_statement` and its
   siblings keep one winning row per thread, so they cannot list a thread's events.
6. **Generation 96** (a new file, db/096). The window floor stays 90.
7. **The countersigner must see what the mover stated.** The CLI's `reattribution-pending` and
   `reattribution-countersign` print it. The window's read is slice 5's (an issue is filed, Task 6).

## Corrections made while building (2026-12-02)

The plan above and below is kept as written. Where the build differs, [ADR-0122](../../spec/decisions/0122-a-medication-line-moves-as-its-restore-lineage.md)
is the record:

- **Call 1 and Task 1:** db/096 does not consume `cairn_medication_restore_lineage`. That walk is the same from
  every thread only while each thread has one parent (#1281), so db/096 has its own two-way walk,
  `cairn_medication_line_threads`.
- **Call 3 is reversed:** a `dose_received_by` on a move that names no standing given dose is refused at this
  node's door, not ignored (the tray would otherwise show the countersigner a dose that does not exist).
- **Task 1's checked-event rule:** a check hangs off the version on its own chart first, else any held version
  with that id.
- **Refusal 1** refuses a group member outside the move; a group whose members are all threads of the moved line
  moves with it.
- **Tasks 2 and 5's rewrites of the two "medication cannot move" tests** were done in Task 1, which broke them.
- **Added:** db/031's #192 refusal reworded (it said "one chart for life"); an index on
  `medication_given(event_id)`.

## Global Constraints

- **One definition.** No file but db/095 decides what a whole statement is. Its medication branch calls
  `cairn_medication_line_events` (db/096), which nothing else calls but tests.
- **A statement is scoped to one chart**, contains its argument, and is `'{}'` otherwise (slice 4a's rules,
  `docs/developers/durable-rules.md`).
- **A reconciliation or separation event is never part of a line.** Its statement stays `'{}'`.
- **A check that guards what may move runs at filing AND at countersign, from one function** (slice 4a's rule).
  Both are local-door rules: a peer's move is admitted as stated (ADR-0118 decision 9).
- **An applier reads only events held and its tables** (ADR-0120). Nothing in this slice edits an applier.
- **Lock order** is unchanged: the move's lock, then charts in uuid order (Ruling R7). Nothing here adds a lock.
- **Additive only.** `dose_received_by` is a new optional payload key. Absent, the payload has exactly today's
  six keys. No existing key changes.
- **Never cast an unchecked payload.** A candidate event may be a peer's, deferred, never floor-checked: read a
  uuid from it only behind `pg_input_is_valid(…, 'uuid')` in a `CASE` (slice 3's rule on `AND` ordering).
- **"Events on this chart now" gathers candidates first**: signed under the chart, UNION moved to it, in a
  MATERIALIZED CTE; only then `cairn_chart_of`. Never an overlay sub-select inside an `OR` (slice 4a's rule).
- **Generation.** `SCHEMA_GENERATION` becomes 96; `WINDOW_FLOOR_GENERATION` stays 90.
- **Refusal sentences fixed below** are copied verbatim into the SQL and the tests.
- **Test gating.** DB-gated tests run on PG 18 (`PGHOST=127.0.0.1 PGPORT=5532`). A green DB test is evidence only
  with `--nocapture` showing no `skipped:` line. Write each test RED first and see it fail. Never pipe a test
  command in a way that hides its exit code. The IDE holds `target/`: use a scratch `CARGO_TARGET_DIR`. Run in
  the FOREGROUND only; a subagent waiting on a background job never wakes.
- **Fixtures.** Medication events in the "mover's own" cases are signed by the mover's human key
  (`World::mover()` / `World::author()`, `tests/common/reattribution_kit.rs`), as ADR-0053 authorship signs
  them; an event signed with the node key is "not the mover's" and computes `needs` 1.
- **Size.** Every SQL and test file stays under ~500 lines (db/091 is at 496: trim a comment if an edit crosses
  it). A new shared test helper goes in its own `tests/common/*_kit.rs` (included by `#[path]`), never in
  `tests/common/mod.rs`.
- **Scripted renames** use `perl -pi -e` or Python (BSD sed here); afterwards `git diff --stat` and grep for the
  old name.

## Review Focus

1. **A line that was restored.** X is charted, a version is set aside beside it, the version is restored as L1
   (X stopped). Naming any event of X, of the version or of L1 must give the same set, and the move must leave
   neither thread behind. Pinned in Task 1 and Task 2.
2. **A struck given dose.** A given dose entered in error (given, then its retraction) is not a standing given:
   the line moves without `dose_received_by` and the given-dose reason is absent. Pinned in Task 3.
3. **A line reconciled while its move waits.** The move was filed when the line stood alone; a colleague
   reconciles it with another line on the source chart before the countersign. Expected: the countersign is
   refused in the reconciled-line words; a withdraw is still admitted. Pinned in Task 3.
4. **A peer's event with a malformed payload on the chart.** A deferred medication event whose `medication_id`
   is not a uuid sits on the source chart. Expected: it is in no line, and no move on that chart raises a cast
   error. Pinned in Task 1.
5. **Signing again on the destination.** After the move the old sign-off reads stale on B; a new sign-off on B
   reads fresh; moved back to A, the newest sign-off (signed under B) reads stale there. Pinned in Task 4.

---

### Task 1 — the medication line, and generation 96

**Files:**
- Create: `db/096_reattribution_medication.sql` (header in the style of db/095: what, why, ADR-0118 decision 1,
  idempotent).
- Modify: `db/095_reattribution_streams.sql`: one new branch in `cairn_statement_of`, and its header comment
  (the "medication until slice 4b" clauses become "a reconciliation or separation event").
- Modify: `crates/cairn-node/src/db.rs` (the `include_str!` list, after `095_reattribution_streams`),
  `crates/cairn-event/src/schema_generation.rs` (`SCHEMA_GENERATION = 96`, its doc line, a ledger entry
  `generation: 96`, `floor: 90`, why: "not raised: db/096 adds no column or door an older window calls. A
  window older than 96 reads a moved line's old sign-off as stale and its sealed-medication count on the chart
  each event is on now, both from the database").
- Modify: every other pinned figure the bump moves: `grep -rn '\b95\b' crates/*/src crates/*/tests db
  --include='*.rs' --include='*.txt'` and read each hit.
- Create: `crates/cairn-node/tests/common/medication_line_kit.rs`.
- Test: `crates/cairn-node/tests/reattribution_medication_statement.rs`.
- Modify: `crates/cairn-node/tests/reattribution_statement_of.rs::nothing_for_what_cannot_move` (the medication
  case becomes a reconciliation event), `crates/cairn-node/tests/event_chart_readers.rs` (`READERS`: a new
  `db/096_reattribution_medication.sql` row; db/095's count and reason if they moved).

**Interfaces:**
- Consumes: `cairn_chart_of(uuid, uuid)`, `cairn_clear_payload(event_log) RETURNS jsonb` (NULL when this node
  cannot read the body), `cairn_medication_restore_lineage(p_companion uuid, p_patient uuid) RETURNS SETOF
  uuid` (db/080, rooted: the same tree from any thread in it), tables `medication_set_aside(version_id,
  alternative_to, patient_id)`, `event_reattribution(event_id, to_patient)`.
- Produces (db/096, all `STABLE`, `SET search_path = public, pg_temp`, `REVOKE EXECUTE … FROM PUBLIC`, no
  grant):
  - `cairn_medication_event_thread(p_type text, p_payload jsonb, p_chart uuid) RETURNS uuid`: the thread an
    event hangs off, or NULL.
  - `cairn_medication_line_events(p_event uuid, p_chart uuid) RETURNS uuid[]`: the members before
    `cairn_statement_of`'s own argument test and chart filter. `'{}'`, never NULL.
- Produces (test kit `medication_line_kit.rs`):
  `pub struct Line { pub thread: Uuid, pub statement: Uuid, pub dose_change: Uuid, pub hold: Uuid,
  pub release: Uuid, pub sign_off: Uuid }`, `impl Line { pub fn all(&self) -> Vec<Uuid> }` (sorted),
  `pub async fn line(c: &mut Client, w: &World, chart: Uuid) -> Line`,
  `pub async fn restored(c: &mut Client, w: &World, chart: Uuid) -> Restored` with
  `pub struct Restored { pub original: Line, pub version: Uuid, pub version_event: Uuid, pub checked: Uuid,
  pub stop: Uuid, pub restore_thread: Uuid, pub restore_event: Uuid }` and `impl Restored { pub fn all(&self) ->
  Vec<Uuid> }`, `pub async fn given(c: &mut Client, w: &World, chart: Uuid, thread: Uuid) -> Uuid` (the given
  event's id), `pub async fn strike(c: &mut Client, w: &World, chart: Uuid, thread: Uuid, given: Uuid) -> Uuid`,
  `pub async fn reconcile(c: &mut Client, w: &World, chart: Uuid, x: Uuid, y: Uuid) -> Uuid` (the
  reconciliation event's id), `pub async fn separate(…same…) -> Uuid`,
  `pub async fn event_ids_of_thread(c: &Client, thread: Uuid) -> Vec<Uuid>`.
  Built on the existing kits (`medication_kit`, `given_kit`, `set_aside_kit`, `med_restore_kit`,
  `version_settle_kit`) and `cairn_node::medication::*` orchestrators, signed by `w.author()`'s key. Where a
  kit returns a thread id, look the event id up by `(cairn_clear_payload ->> 'medication_id', event_type)`.
  If a door refuses one of these shapes (for example a sign-off after a hold), build the nearest shape the
  doors admit and say so in the kit's doc comment; every role in the two structs must be present.

**The rule.**

`cairn_medication_event_thread(p_type, p_payload, p_chart)`:

| `p_type` | The thread |
|---|---|
| `p_payload` is NULL, or the type is `clinical.medication-reconciliation.asserted` or `clinical.medication-separation.asserted`, or the type is not `LIKE 'clinical.medication%'` | NULL |
| `clinical.medication-set-aside.asserted` | `alternative_to`, when a valid uuid |
| `clinical.medication-set-aside-checked.asserted` | the `alternative_to` of the `medication_set_aside` row with that `version_id` on `p_chart` (lowest `alternative_to` when a peer sent two versions sharing an id); NULL when none |
| any other `clinical.medication…` type, present or future | `medication_id`, when a valid uuid |

`cairn_medication_line_events(p_event, p_chart)`:

1. `p_event`'s thread, by the function above. NULL → `'{}'`.
2. The line's threads: `cairn_medication_restore_lineage(<that thread>, p_chart)`.
3. The candidates: `event_log` rows signed under `p_chart`, UNION rows named by an `event_reattribution` row
   whose `to_patient` is `p_chart` (a MATERIALIZED CTE, as `cairn_allergy_unreadable_count` in db/095), of a
   type `LIKE 'clinical.medication%'`.
4. The members: candidates whose thread (the function above, over `cairn_clear_payload`) is one of the line's
   threads.

`cairn_statement_of`'s new branch, after the demographic branch and before the allergy `ELSE`:
`ELSIF v_type LIKE 'clinical.medication%' THEN v_members := cairn_medication_line_events(p_event, v_chart);`.
Its existing closing steps (the argument must be a member; keep members reading under `v_chart` now; sort) do
the rest.

- [ ] **Step 1: Write the kit and the failing tests** in `reattribution_medication_statement.rs` (fixture:
  `reattribution_kit::world`):
  - `from_every_event_of_a_line_it_is_the_whole_line`: for each id of `line(a).all()`,
    `statement_of(id) == line.all()`.
  - `a_restored_line_is_one_statement_from_any_event` (Review Focus 1): for each id of `restored(a).all()`
    (the original's events, the stop, the version event, the checked event, the restore event),
    `statement_of(id) == restored.all()`.
  - `a_second_line_on_the_chart_is_not_part_of_it`.
  - `a_given_dose_and_its_strike_are_part_of_the_line`.
  - `a_reconciliation_event_has_no_statement_and_is_in_no_line`: `reconcile(a, x, y)`; its statement is `[]`;
    it is absent from `statement_of(x.statement)`; `separate` likewise.
  - `an_orphan_version_is_a_statement_of_its_own`: a peer's set-aside version (admitted by the remote door,
    `medication_kit::apply_remote`) whose `alternative_to` names no thread held here → `[version_event]`.
  - `a_checked_event_of_an_unknown_version_has_no_statement`: a peer's checked event naming a `version_id` not
    held → `[]`.
  - `an_unreadable_event_is_in_no_line`: delete one member's `event_clear` row by hand (no custody); it is
    absent from the line's statement and its own statement is `[]`.
  - `a_malformed_peer_payload_raises_nothing` (Review Focus 4): insert a deferred `clinical.medication-x.asserted`
    row on `a` whose clear payload has `medication_id: "not-a-uuid"` (`countersign_kit::defer` shows how a row
    is deferred); `statement_of` of a line event on `a` equals `line.all()` and does not error.
  - `a_line_is_scoped_to_its_chart`: a peer's move takes the dose change to `b`
    (`countersign_kit::peer_move_of`); from it the statement is `[dose_change]`; from any other event,
    `line.all()` minus it.
  - In `reattribution_statement_of.rs::nothing_for_what_cannot_move`: replace the medication event with a
    reconciliation event.
- [ ] **Step 2:** Run `cargo test -p cairn-node --test reattribution_medication_statement -- --nocapture`.
  Expected: FAIL (the statement of a medication event is `[]`).
- [ ] **Step 3:** Implement db/096 and the branch; register the file; bump the generation and the ledger.
- [ ] **Step 4:** Run the file, `reattribution_statement_of`, `event_chart_readers`, then `cargo test -p
  cairn-event --test schema_generation` and `cargo test -p cairn-node --lib full_schema_list`. Expected: PASS,
  no `skipped:`.
- [ ] **Step 5:** Commit: `feat(#1219): a medication line is one statement, its whole restore lineage (db/096)`.

### Task 2 — a line moves through the door, and both charts read right

**Files:**
- Modify (pinned words and expectations only; no SQL change is expected, the doors already read
  `cairn_statement_of`): `crates/cairn-node/tests/reattribution_streams_door.rs::a_medication_event_is_refused`
  (becomes a reconciliation event, same sentence), and its header comment.
- Test: `crates/cairn-node/tests/reattribution_medication_move.rs`.

**Interfaces:**
- Consumes: Task 1's kit and functions; `reattribution_kit::{mv_set, world}`; `convergence_kit::{settle,
  assert_converged, assert_same, snapshot}`; `cairn_node::medication::read::list_patient_medications`;
  `countersign_kit::peer_move_of`.
- Produces: nothing new. If a test here fails for a reason in the SQL, fix it where it is and say so in the
  commit body; a table in the re-fold closure with neither `patient_id` nor `content_address` is a finding to
  report before fixing (`cairn_refold_charts`, db/091 section 3, refuses it by name).

- [ ] **Step 1: Write the failing tests** in `reattribution_medication_move.rs`:
  - `a_line_moves_whole`: `mv_set(a, b, &line.all())` is `Ok`; `list_patient_medications(a)` has no row of it;
    `(b)` has exactly one row, with the changed dose and no `wrong_chart` signal (`patient_conflict`,
    `outside_set` false); `elsewhere` and `groups_missing_from_chart` empty on both; no
    `medication_patient_conflict_flag` row; no `medication_thread_stray_chart` row naming either chart.
  - `leaving_out_any_event_is_refused_by_name`: for each id, the set without it is refused with
    `the move leaves out event {id}, which belongs to the same statement; a statement moves whole`.
  - `a_restored_line_moves_with_its_replacement` (Review Focus 1): `mv_set(a, b, &restored.all())`; on `b` the
    original reads stopped and the restore line current; `a` lists neither; the version reads beside its
    thread on `b` (`medication_set_aside.patient_id = b`). The set without the restore thread's events is
    refused by name.
  - `the_moved_line_is_written_to_where_it_is_now`: after the move, on `b` a dose change, a hold, a stop and a
    sign-off of the moved thread are admitted; the same four filed under `a` are refused (each door's own
    "not on this chart" words; assert on `a` and on the thread id, not the whole sentence).
  - `a_reconciliation_event_cannot_be_named`: `mv_set(a, b, &[reconciliation])` → `cannot be moved in this
    build`.
  - `the_move_converges_and_moves_back`: `settle(&["clinical.medication"])` before; move `restored.all()` plus
    a given dose and its strike; `assert_converged`; move back; `assert_same` with before.
- [ ] **Step 2:** Run the file. Expected: FAIL only where the build is missing something; with Task 1 in, most
  may pass at once. **A test green on its first run is untested until mutated**: for each that passes
  immediately, break the rule it pins (for example make `cairn_medication_line_events` return only
  `ARRAY[p_event]`), see it fail, restore, and record the mutation in the commit body.
- [ ] **Step 3:** Fix what failed.
- [ ] **Step 4:** Run the file, `reattribution_streams_door`, `reattribution_other_streams`,
  `reattribution_door`. Use a zsh **array** for the `--test` list and sum the `passed` counts (an unquoted
  `$args` runs zero tests, exit 0). Expected: PASS.
- [ ] **Step 5:** Commit: `test(#1219): a medication line moves whole and is written to where it is now`.

### Task 3 — the two medication rules, the tier, and the payload key

**Files:**
- Modify: `crates/cairn-event/src/reattribution.rs`: `pub enum DoseReceivedBy { Destination, Source, Unknown }`
  with `ALL`, `wire()` (`"destination"`, `"source"`, `"unknown"`) and `from_wire`, as `Basis` has them;
  `ReattributionAssertion` gains `pub dose_received_by: Option<DoseReceivedBy>`; the payload carries the key
  only when `Some`; the twin appends, when `Some`: `; who received the dose recorded as given: the patient on
  the destination chart` / `the patient on the source chart` / `not known`. Unit tests beside the existing
  ones: absent → exactly the six keys; each word round-trips; the twin.
- Modify: `crates/cairn-node/src/reattribution.rs`: `StatementMove` gains `pub dose_received_by:
  Option<DoseReceivedBy>`, passed through `reattribution_body`. Every constructor of `StatementMove`
  (`grep -rn 'StatementMove {' crates cairn-gui`) sets `None`.
- Modify: `db/096_reattribution_medication.sql`: `cairn_reattribution_medication_refusal`.
- Modify: `db/091_reattribution.sql`: the structural floor (section 2) refuses a present, non-null
  `dose_received_by` that is not a JSON string, at both doors: `reattribution: dose_received_by must be a
  string`; the local door (section 5), after check (d): one call to the refusal function.
- Modify: `db/094_reattribution_doors.sql`: the given-dose reason in `cairn_reattribution_needs`; one call to
  the refusal function in the countersign door after check (4).
- Test: `crates/cairn-node/tests/reattribution_medication_door.rs`.

**Interfaces:**
- Consumes: `medication_given(event_id, medication_id, patient_id)`, `medication_given_retraction(target)`,
  `medication_group_member(medication_id, group_id)`, `cairn_medication_event_thread` (Task 1),
  `countersign_door_kit::{holder, follow, needs_of, stating, refused}`.
- Produces (db/096): `cairn_reattribution_medication_refusal(p_ids uuid[], p_payload jsonb) RETURNS text`,
  `STABLE`, `SET search_path = public, pg_temp`, `REVOKE … FROM PUBLIC`, no grant. The refusal without a label,
  or NULL. `p_payload` is the MOVE's payload (`b -> 'payload'` at the move door, the move's `body` at the
  countersign door).

**A standing given dose** is a `medication_given` row with no `medication_given_retraction` row whose `target`
is its `event_id`.

**The refusals**, tested in this order (each sentence verbatim; `%` is the first matching id in uuid order):

1. A thread of a named event (the threads of `p_ids`, by `cairn_medication_event_thread` over
   `cairn_clear_payload`) shares a `medication_group_member.group_id` with another thread:
   `medication line % is reconciled with another line (group %); they must be separated before it can move`.
2. `dose_received_by` is present, not JSON null, and not one of the three words:
   `dose_received_by must be destination, source or unknown`.
3. `p_ids` holds a standing given dose and `dose_received_by` is absent or JSON null:
   `event % records a dose as given; the move must state who received it (dose_received_by)`.
4. … and it is `source`:
   `event % records a dose as given, and the move states that the patient on the source chart received it; the line stays on that chart, where the dose was given (stop it there if it is still current, and chart it afresh on the other chart)`.
5. … and it is `unknown`:
   `event % records a dose as given, and the move states that it is not known who received it; the line stays on the source chart, where the dose must stay visible (stop it there if it is still current, and chart it afresh on the other chart)`.

Otherwise NULL. With no standing given dose in `p_ids`, a well-formed `dose_received_by` is ignored.

**Where it runs.** The move door: `reattribution: <refusal>`, after check (d) (so the set is known to be one
whole statement) and before (e). The countersign door: `<label>: <refusal>` in the countersign branch only,
after check (4), as check (3) runs the name refusal; a withdraw is never refused by it.

**The tier.** In `cairn_reattribution_needs`'s loop, after the 24-hour reason: when `v_id` is a standing given
dose, add `event <id> records a dose as given`.

- [ ] **Step 1: Write the failing tests.** `cairn-event` unit tests (above), then in
  `reattribution_medication_door.rs`:
  - `a_reconciled_line_is_refused_and_moves_once_separated`: refused with sentence 1 naming the thread and the
    group; after `separate`, the same set moves.
  - `a_line_with_a_given_dose_needs_a_second_person`: all events the mover's own and minutes old; `needs_of` is
    1 with reason `event {given} records a dose as given`; stating 0 is refused.
  - `a_given_dose_without_the_statement_is_refused`: sentence 3.
  - `source_and_unknown_are_refused_with_the_remedy`: sentences 4 and 5.
  - `destination_moves_once_countersigned`: stated `destination`, `needs` 1: pending; the holder's countersign
    takes effect; `list_patient_medications(b)` lists the line; the given dose reads under `b`
    (`medication_given.patient_id`).
  - `a_struck_given_dose_does_not_ask` (Review Focus 2): given then struck; the line moves at `needs` 0 with no
    `dose_received_by`.
  - `a_word_outside_the_three_is_refused`: a hand-built body with `dose_received_by: "maybe"` → sentence 2; a
    JSON number → `dose_received_by must be a string`, and the same number through the remote door
    (`countersign_kit::try_admit`) is refused too (structural, both doors); `"maybe"` through the remote door
    is admitted (a peer's move is taken as stated).
  - `the_key_is_ignored_when_no_dose_was_given`: `dose_received_by: "source"` on a line with no given dose
    moves.
  - `a_line_reconciled_while_its_move_waits_is_not_countersigned` (Review Focus 3): pending, then `reconcile`;
    the countersign is refused with sentence 1 under the label `reattribution countersign`; a withdraw
    succeeds.
  - `a_dose_given_while_the_move_waits_is_caught_as_left_out`: pending, then a given dose on `a`; the
    countersign is refused with `leaves out event {given}, which belongs to the same statement now`.
  - `a_peers_move_of_a_reconciled_line_is_admitted_and_flagged`: `peer_move_of`; the line reads on `b`, and
    `medication_group_cross_patient` holds a row for the group.
- [ ] **Step 2:** Run. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run `cargo test -p cairn-event reattribution`, the new file, `reattribution_countersign_tier`,
  `reattribution_countersign_door`, `reattribution_door`, `reattribution_streams_door`,
  `reattribution_demographic_move`, `floor_refusals_carry_no_errcode`, then `cargo test --workspace --no-run`
  (the cross-crate arity check for `StatementMove`). Expected: PASS.
- [ ] **Step 5:** Commit: `feat(#1219): a reconciled line stays; a given dose moves only to the patient who received it`.

### Task 4 — readers: the sign-off, and the sealed count

**Files:**
- Modify: `db/034_medication_attestation.sql`: one more disjunct in `medication_thread_attestation.stale`.
  **No column is added or reordered** (the window reads this view; a `CREATE OR REPLACE VIEW` that changes its
  columns fails on replay).
- Modify: `db/048_sensitivity_stream.sql`: `cairn_patient_sealed_medication_without_custody` counts by the
  chart each event is on now. Signature, definer clause and grants unchanged.
- Modify: `crates/cairn-node/tests/event_chart_readers.rs` `READERS`: db/034 (count and reason: "the sign-off's
  signed chart against the chart it reads under: a sign-off given on another chart is stale"), db/048 (count;
  "sealed medication count: effective"), and reasons only for db/043 ("deferred sensitivity per chart: a
  sensitivity event never moves, signed"), db/078 ("does the chart exist: signed (registration never moves)"),
  db/082 ("the stop a give completes, signed in the same transaction as the give: signed is effective").
- Test: add to `crates/cairn-node/tests/reattribution_medication_move.rs` (split into
  `reattribution_medication_readers.rs` if it would pass ~450 lines).

**The sign-off rule** (spec *Design — 4b*): the disjunct is true when the sign-off's signed chart
(`event_log.patient_id` of `a.event_id`) differs from `a.patient_id`, the chart the re-fold projected it under.
Comment it beside #768's disjunct: a sign-off moved with its line was given while looking at another patient's
chart; moved back, the two agree and it counts again.

**The sealed count:** the two-arm MATERIALIZED CTE of db/095's `cairn_allergy_unreadable_count`, for one chart:
candidates signed under `p_patient` UNION moved to it, of a type `LIKE 'clinical.medication%'`; count those
sealed, with no `event_clear` row, whose `cairn_chart_of(event_id, patient_id)` is `p_patient`.

- [ ] **Step 1: Write the failing tests:**
  - `a_sign_off_given_on_another_chart_is_stale` (Review Focus 5): before the move
    `medication_thread_attestation.stale` is false for the thread; after the move to `b` it is true; a new
    sign-off on `b` reads false; after moving the line back to `a` it reads true (the newest sign-off was
    signed under `b`); and in a second case with no new sign-off, moved back reads false again.
  - `a_moved_sealed_event_without_custody_is_counted_where_it_is`: a peer's move takes a medication event to
    `b`; delete its `event_clear` row; `cairn_patient_sealed_medication_without_custody(b)` is 1 and `(a)` 0.
    Read as `cairn_agent` (`SET ROLE` as its own statement before the query; assert `current_user`).
- [ ] **Step 2:** Run. Expected: FAIL (stale stays false after the move; the count is on `a`).
- [ ] **Step 3:** Implement. Update `READERS`.
- [ ] **Step 4:** Run the file, `event_chart_readers`, the medication attestation suites
  (`grep -ln medication_thread_attestation crates/cairn-node/tests`), `safety_read_grants`, and the cairn-gui
  medication tests (`cd cairn-gui && cargo test -p cairn-gui-tauri med`). Expected: PASS.
- [ ] **Step 5:** Commit: `feat(#1219): a sign-off given on another chart is stale; the sealed count follows the event`.

### Task 5 — the CLI

**Files:**
- Modify: `crates/cairn-node/src/main.rs`: `Reattribute` gains `--dose-received-by <destination|source|unknown>`
  (`value_parser` over `DoseReceivedBy::from_wire`, as `parse_basis`). Help text: a medication line can be
  moved, with every line it was restored from or as; a line reconciled with another must be separated first; a
  line with a dose recorded as given needs this flag and a countersignature, and moves only with `destination`.
  Remove "medication cannot be moved yet".
- Modify: `crates/cairn-node/src/reattribution_followup.rs`: `MoveInfo` and `PendingMove` gain
  `pub dose_received_by: Option<String>`, read from the move's body (`body ->> 'dose_received_by'`; for the
  pending list a scalar sub-select on `event_log` by the listed move's id). `main.rs` prints, for a move
  carrying it, one line in `reattribution-pending` and before the countersign is signed:
  `the mover states who received the dose recorded as given: <word>`.
- Modify: `crates/cairn-node/tests/event_chart_readers.rs` (`reattribution_followup.rs`'s count),
  `crates/cairn-node/tests/db_errors_stay_legible.rs` only if a new `LocalDbFault` read was added.
- Test: `crates/cairn-node/tests/reattribution_cli_streams.rs` (192 lines today).

- [ ] **Step 1: Write the failing tests** (harness: the file's own `run`):
  - `reattribute_on_a_dose_change_moves_the_whole_line`: the output names every event of the line.
  - `a_given_dose_without_the_flag_is_refused_in_the_doors_words`: stderr contains `the move must state who
    received it`.
  - `with_destination_it_waits_and_the_tray_says_what_was_stated`: `--dose-received-by destination` prints
    `pending`; `reattribution-pending` prints `the mover states who received the dose recorded as given:
    destination`.
  - Replace `reattribute_on_a_medication_event_is_refused_in_the_doors_words` with
    `reattribute_on_a_reconciliation_event_is_refused_in_the_doors_words` (same sentence).
- [ ] **Step 2:** Run. Expected: FAIL (`unexpected argument '--dose-received-by'`).
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the file, `reattribution_cli`, `reattribution_pending`, `event_chart_readers`,
  `db_errors_stay_legible`, `cargo test -p cairn-node --lib reattribut`. Expected: PASS.
- [ ] **Step 5:** Commit: `feat(#1219): cairn-node reattribute moves a medication line and states who received a given dose`.

### Task 6 — docs, issues, gates

**Files:**
- Create: `docs/spec/decisions/0122-a-medication-line-moves-as-its-restore-lineage.md`: the unit and why (call
  1); membership from the clear payload (call 5); the given-dose rule and its three words; the tier's new
  reason; the reconciled-line refusal; the sign-off rule; the *Not guaranteed* list (the spec's 4b lines, plus:
  a peer's move of a reconciled line is admitted and only flagged; a sealed event this node cannot read is left
  behind by a local move; a `dose_received_by` is the mover's statement, which nothing can verify). Add its
  `mkdocs.yml` nav line and the ADR index row.
- Modify: `docs/spec/identity.md` §5.5's note; `docs/spec/index.md` (spec version).
- Modify: `docs/developers/durable-rules.md`: a slice-4b block (a line is a lineage, from one helper; the two
  medication rules run at both doors from one function; "standing given" has one definition; the sign-off
  disjunct; never cast an unchecked payload), each with its pin and tempting wrong fix. Update the slice-4a
  block's "medication (until 4b)" clauses.
- Modify: `docs/HANDOVER.md`, `docs/ROADMAP.md`: ⇒ next is slice 5 (the window), then 6; generation 96; grep
  both for `4b`, `95` and "medication cannot".
- GitHub: file **(i)** moving a reconciliation group whole (owed to slice 6); **(ii)** a de-label accepted
  because of a misfiled medication stays on the source chart's allergy (remedy today: the retraction);
  **(iii)** the window's countersign tray must show `dose_received_by` (slice 5; `cairn_reattribution_pending`
  cannot gain a column in place). Labels as #1276–#1279 carry.

- [ ] **Step 1:** Write the docs. Fact-check every ADR sentence against the SQL as merged. Reflow to the file's
  width; never split a backticked span.
- [ ] **Step 2:** File the issues. Run `scripts/check_closing_keywords.py` on each commit message and the PR body
  **before** committing.
- [ ] **Step 3:** Gates, each after the last edit, in CI's order: `cargo fmt --check`; `cargo clippy --workspace
  --all-targets --locked -- -D warnings`; `RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps`; the
  cairn-gui tree's fmt, clippy and tests; `uv run --with-requirements docs/requirements.txt -- mkdocs build
  --strict`; `crates/cairn-node/tests/paper_parity_plan_section.rs`; then `scripts/run-db-gated-tests.sh`
  detached (`nohup`, about two hours) and read its summary for the passed total and zero failures.
- [ ] **Step 4:** Commit: `docs(#1219): ADR-0122, durable rules, HANDOVER and ROADMAP for slice 4b`. Check the
  PR's state (`gh pr view <n> --json state`) before each push.

## Paper-parity benchmark (§1.2)

- **Paper counterpart:** the medication chart is taken out of the wrong patient's folder and put in the right
  one, and a slip is left where it was: *removed to another chart*, date, initials. Where a dose is already
  signed as given, paper has one more act before the sheet may move: establish which patient was dosed, and
  write it down.
- **Steps:** paper N = 3 human acts (pull, file, leave the slip), N = 4 with a given dose (establish who was
  dosed). The architecture forces M = 1 signed act for a line the mover charted within 24 hours with no dose
  given (the slip and the destination's mark are derived), and M = 2 with a given dose or a colleague's event
  on the line (the move, stating who received the dose in the same act, and one countersignature). M ≤ N in
  both. UI bundling target K = 1 at `needs` 0 (slice 5).
- **Time + cognitive load:** the mover names one event and a destination; the database finds the rest of the
  line, including the lines it was restored from or as, so nobody lists a line's dose changes and holds by
  hand. The one added question ("who received the dose?") is asked only when a dose is recorded as given.
  Budget: 10 s from deciding to move to seeing the line on the right chart (§5.5's tier-1 target). The
  measurement is owed by slice 5, the first runnable clinical surface. The CLI is not one.
