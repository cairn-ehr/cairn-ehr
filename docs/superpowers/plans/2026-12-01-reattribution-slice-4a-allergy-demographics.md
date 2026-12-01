# Reattribution slice 4a — allergies and demographics move — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for
> tracking.

**Goal:** An allergy line, a "no known allergies" statement or a demographic entry filed under the wrong chart
can be moved to the right one through this node's own door and the CLI, as a note can today.

**Architecture:**
- **One definition of a whole statement.** `cairn_statement_of(event)` (new, db/095) returns the closed set an
  event belongs to, for notes, allergies and demographics. The move door (db/091), the countersign door's "has it
  grown" check (db/094) and the CLI all read it.
- **Readers follow the event.** The two allergy doors that ask "is the target on this chart" and the count of a
  chart's unreadable allergy events read the chart an event is on *now*.
- **The duplicate check hears about it.** The re-fold queues every chart it rewrites when a matcher input moved.
- **CLI.** One verb, `cairn-node reattribute <event>`, with `note-reattribute` kept as its alias. No window
  change: that is slice 5. Medication is slice 4b.

**Tech stack:** PostgreSQL 18 (db/095 new; db/074, db/075, db/091, db/094 edited in place, ADR-0080), Rust
(`cairn-node`, `cairn-event` for the generation only).

**Spec:** [`specs/2026-12-01-reattribution-slice-4-other-streams-design.md`](../specs/2026-12-01-reattribution-slice-4-other-streams-design.md)
(approved 2026-12-01), section *Design — 4a*. Decisions: ADR-0118, ADR-0119, ADR-0120. Issues: #1219, #1226.

## Global Constraints

- **One definition.** No file but db/095 decides what a whole statement is. `cairn_note_statement` (db/091)
  stays and is called only by `cairn_statement_of` and by tests.
- **A statement is scoped to one chart:** `cairn_statement_of` returns only members that read under the same
  chart as its argument now (`cairn_chart_of`).
- **Fail closed.** An event that is not held, has no projection row (unreadable here), or is of a type this build
  does not move, has an empty statement and is refused.
- **`cairn_reattribution_needs` is not edited.** A demographic entry is signed by a device or node key, so every
  demographic move computes `needs` 1. Tests assert that; nothing loosens it.
- **An applier reads only events held and its tables** (ADR-0120). The door may read `event_log.body` of a
  demographic event (demographic bodies are clear) and `name_repudiation`.
- **Lock order** is unchanged: the move's lock, then charts in uuid order (Ruling R7). Nothing here adds a lock.
- **Window-facing SQL** passes columns, never a whole `event_log` row, and each `GRANT … TO cairn_window` is
  paired with `REVOKE … FROM cairn_agent` (#1129).
- **Generation.** `SCHEMA_GENERATION` becomes 95; `WINDOW_FLOOR_GENERATION` stays 90 (an older window's reads
  keep working).
- **Refusal sentences fixed by the spec** are copied verbatim into the SQL and the tests (Task 2, Task 4).
- **Test gating.** DB-gated tests run on PG 18 (`PGHOST=127.0.0.1 PGPORT=5532`). A green DB test is evidence only
  with `--nocapture` showing no `skipped:` line. Write each test RED first and see it fail. Never pipe a test
  command in a way that hides its exit code. The IDE holds `target/`: use a scratch `CARGO_TARGET_DIR`.
- **Fixtures.** The mover and the allergy author are the same human (`World::mover()` and `World::author()` in
  `tests/common/reattribution_kit.rs`): an allergy signed with a human author is signed by that human's key
  (ADR-0053), which is what makes it "the mover's own".
- **Size.** Every SQL and test file stays under ~500 lines. A new shared test helper goes in its own
  `tests/common/*_kit.rs` (included by `#[path]`), not in `tests/common/mod.rs`.
- **Scripted renames** use `perl -pi -e` or Python (BSD sed here); afterwards `git diff --stat` and grep for the
  old name.

## Review Focus

1. **An allergy this node cannot read** (sealed, no key) named in a move. It has no projection row, so its
   statement is empty. Expected: refused with the "cannot be moved in this build, or cannot be read on this node"
   sentence, not a crash and not a partial move. Pinned in Task 2.
2. **A retraction or challenge whose target is not held or not readable.** Expected: empty statement, refused the
   same way; never moved alone away from the line it belongs to. Pinned in Task 1.
3. **An allergy line moved onto a chart that states "no known allergies".** Expected: the entry reads on that
   chart and the "none" is still listed, exactly as when a peer's entry arrives by sync; nothing raises. Pinned in
   Task 3.
4. **Moving a line back after a correction was written on the destination.** The set then holds events signed
   under both charts. Expected: `cairn_statement_of` returns all of them, the move back succeeds, and both charts
   read as before the first move plus the correction on the source. Pinned in Task 3.
5. **A peer's move naming a chart this node has not registered.** The re-fold must not queue an unknown chart
   for the duplicate check. Expected: only charts in `patient_chart` are queued. Pinned in Task 4.

---

### Task 1 — `cairn_statement_of`, and generation 95

**Files:**
- Create: `db/095_reattribution_streams.sql` (header comment in the style of db/094: what, why, ADR-0118
  decision 1, idempotent).
- Modify: `crates/cairn-node/src/db.rs` (the `include_str!` list, after `094_reattribution_doors`),
  `crates/cairn-event/src/schema_generation.rs` (`SCHEMA_GENERATION = 95`, its doc line, and a ledger entry
  `generation: 95`, not raised, why: "db/095 adds no column or door an older window calls").
- Modify: every other pinned figure the bump moves. Find them: `grep -rn '\b94\b' crates/*/src crates/*/tests db
  --include='*.rs' --include='*.txt'` and read each hit; `db/window_door_surface.txt`'s header is regenerated in
  Task 3.
- Create: `crates/cairn-node/tests/common/allergy_line_kit.rs`.
- Test: `crates/cairn-node/tests/reattribution_statement_of.rs`.

**Interfaces:**
- Consumes: `cairn_note_statement(p_root uuid) RETURNS uuid[]`, `cairn_chart_of(p_event uuid, p_signed uuid)
  RETURNS uuid`, `cairn_event_type_movable(text)`; tables `clinical_note(event_id, refs)`,
  `clinical_note_attestation(event_id, target)`, `clinical_allergy(event_id, refs)`,
  `clinical_allergy_none(event_id)`, `clinical_allergy_challenge(event_id, target)`,
  `clinical_allergy_retraction(event_id, target)`.
- Produces:
  - SQL `cairn_statement_of(p_event uuid) RETURNS uuid[]`: `LANGUAGE sql` or `plpgsql`, `STABLE`,
    `SET search_path = public, pg_temp`, `REVOKE EXECUTE … FROM PUBLIC`, no grant. Sorted ascending. `'{}'`
    (never NULL) when empty.
  - Test kit `allergy_line_kit.rs`:
    `pub struct Line { pub entry: Uuid, pub correction: Uuid, pub challenge: Uuid, pub retract_entry: Uuid,
    pub retract_challenge: Uuid }`, `impl Line { pub fn all(&self) -> Vec<Uuid> }` (sorted),
    `pub async fn line(c: &mut Client, w: &World, chart: Uuid) -> Line`,
    `pub async fn entry(c: &mut Client, w: &World, chart: Uuid, term: &str, corrects: Option<Uuid>) -> Uuid`,
    `pub async fn none_with_retraction(c: &mut Client, w: &World, chart: Uuid) -> (Uuid, Uuid)`,
    `pub async fn statement_of(c: &Client, event: Uuid) -> Vec<Uuid>`.
    Built on `cairn_node::allergy::sign::{sign_allergy, sign_allergy_none, sign_allergy_challenge,
    sign_allergy_retraction}` with `NodeKey::Full(&w.node_sk)` and `&w.author()`.
    `line` builds: an entry; a correction of it; a challenge whose target is the correction (the standing entry);
    a retraction of that challenge; and a retraction whose target is the correction. If a door refuses one of
    these (for example retracting an entry that has a standing challenge), build the nearest shape the doors
    admit and say so in the kit's doc comment; the five roles must all be present.

**The rule** (the spec's table, as the function must compute it):

| `p_event` is found in | Members before the chart filter |
|---|---|
| `clinical_note` | walk `refs` `addendum-to` up to the part that adds to nothing; `cairn_note_statement` of it |
| `clinical_note_attestation` | the same, starting from its `target` |
| `clinical_allergy`, or `clinical_allergy_challenge` / `clinical_allergy_retraction` whose `target` leads to an entry | every entry joined to it by `correction-of` in either direction (recursive, over `refs @> [{rel: correction-of, event: <id>}]`); every challenge whose `target` is one of those entries; every retraction whose `target` is one of those entries or challenges |
| `clinical_allergy_none`, or a retraction whose `target` is one | that row and every retraction whose `target` is it |
| `event_log` with type `demographic.field.asserted` or `demographic.identifier.asserted` | that event alone |
| anywhere else, or nowhere | none |

Then keep only members `m` with `cairn_chart_of(m, <m's signed chart>) = cairn_chart_of(p_event, <its signed
chart>)`. A retraction whose `target` is in none of the three allergy tables has no members (Review Focus 2).

- [ ] **Step 1: Write the kit and the failing tests** in `reattribution_statement_of.rs` (fixture:
  `reattribution_kit::world`):
  - `from_every_member_of_an_allergy_line_it_is_the_whole_line`: for each of the five ids of `line(a)`,
    `statement_of(id) == line.all()`.
  - `a_second_line_on_the_chart_is_not_part_of_it`: a second `entry(a, "latex", None)`; its statement is itself
    alone and is absent from the first line's.
  - `a_none_statement_carries_its_retraction`: from either id of `none_with_retraction(a)`, both ids.
  - `a_note_from_any_part`: with `reattribution_kit::compound(a)` → `(root, vouch, addendum)`, the statement
    from each of the three equals `cairn_note_statement(root)`.
  - `a_demographic_event_is_alone`: one id from `assert_demographics` (see `reattribution_other_streams.rs`'s
    `fact` helper for the call) → `[id]`.
  - `nothing_for_what_cannot_move`: a medication event (`medication_kit::add_med`), a registration event, and
    `Uuid::now_v7()` each give `[]`.
  - `a_retraction_of_something_unheld_has_no_statement` (Review Focus 2): delete the target's row from
    `clinical_allergy` by hand (the unreadable case), then the retraction's statement is `[]` and so is the
    entry's.
  - `a_statement_is_scoped_to_its_chart`: move one member of a line to `b` with a peer's move
    (`countersign_kit::peer_move_of`, admitted as stated); from that member the statement is `[member]`; from any
    other, `line.all()` minus it.
- [ ] **Step 2:** Run `cargo test -p cairn-node --test reattribution_statement_of -- --nocapture`. Expected: FAIL,
  `function cairn_statement_of(uuid) does not exist`.
- [ ] **Step 3:** Implement the function; register the file; bump the generation and the ledger.
- [ ] **Step 4:** Run the file, then `cargo test -p cairn-event --test schema_generation`. Expected: PASS, no
  `skipped:`.
- [ ] **Step 5:** Commit: `feat(#1219): cairn_statement_of, one definition of a whole statement (db/095)`.

### Task 2 — the doors read it

**Files:**
- Modify: `db/091_reattribution.sql` section 5, checks (c) and (d), and the section's header comment.
- Modify: `db/094_reattribution_doors.sql` check (4) (about lines 259–278).
- Modify (pinned words): `crates/cairn-node/tests/reattribution_door.rs` (lines 58, 146, 302),
  `reattribution_countersign_door.rs` (lines 317, 330, 389), `reattribution_race.rs:125`, and any other test
  `grep -rn 'belongs to note\|part of note\|one whole note\|must be one note\|has grown since'
  crates/cairn-node/tests` finds.
- Test: `crates/cairn-node/tests/reattribution_streams_door.rs`.

**Interfaces:**
- Consumes: `cairn_statement_of` (Task 1), the kit (Task 1), `countersign_door_kit::{holder, follow, needs_of}`,
  `reattribution_kit::{mv_set, world}`.
- Produces: the refusal sentences below, each prefixed `reattribution: ` as today.

**The move door, check (c).** Keep, per event: held; reads under `from` now; the discarded-draft refusal. Remove
the note-only type test.

**The move door, check (d).** Replace the root search with:

- `v_whole := cairn_statement_of(p_ids[1])`. When it is empty:
  `event % (type %) cannot be moved in this build, or cannot be read on this node` (the event and its
  `event_type`). *My call, differing from the spec's sentence by the last clause:* an allergy this node cannot
  read has an empty statement too, and "in this build" alone would be untrue for it.
- An id in `v_whole` and not in `p_ids`:
  `the move leaves out event %, which belongs to the same statement; a statement moves whole`.
- An id in `p_ids` and not in `v_whole`:
  `event % is not part of the statement event % belongs to (or cannot be read on this node)` (the stray id, then
  `p_ids[1]`).

Checks (0), (a), (b), (e), (f) are untouched.

**The countersign door, check (4).** `v_whole := cairn_statement_of(v_ids[1])`; drop the root search and its
"does not name one whole note" refusal (an empty statement is caught by the second refusal below). Refusals,
keeping the existing `'%: move % …'` label prefix:

- grown: `%: the statement has grown since move %: event % was added to it; withdraw the move and file a new one`
- stale: `%: move % is stale: event % is no longer part of the statement it names (or cannot be read on this
  node); withdraw it and file a new move`

- [ ] **Step 1: Write the failing tests** in `reattribution_streams_door.rs`:
  - `an_allergy_line_moves_whole`: `mv_set(a, b, &line.all())` is `Ok`; `clinical_allergy` holds the line's
    entries under `b` and none under `a`.
  - `leaving_out_any_member_is_refused_by_name`: for each of the five ids, the set without it is refused with
    `the move leaves out event {id}, which belongs to the same statement; a statement moves whole`.
  - `an_extra_event_is_refused`: the line plus a second entry → `event {extra} is not part of the statement event
    {first} belongs to`.
  - `a_medication_event_is_refused`: → `(type clinical.medication.asserted) cannot be moved in this build` (use
    the type `medication_kit::add_med` writes).
  - `an_unreadable_allergy_is_refused` (Review Focus 1): delete the entry's `clinical_allergy` row, name the entry
    alone → the same sentence, containing `or cannot be read on this node`.
  - `a_none_statement_moves_with_its_retraction`.
  - `a_part_left_behind_is_sent_after_its_line_and_the_move_reversed`: a peer's move takes all of a line but its
    challenge to `b`; `mv_set(a, b, &[challenge])` succeeds (it is a statement of its own on `a`); then
    `mv_set(b, a, &line.all())` succeeds and `a` lists the whole line again. The same for a note with one
    addendum left behind.
  - `a_line_a_colleague_retracted_needs_one`: a second enrolled human (`countersign_door_kit::holder`) retracts
    the entry; `needs_of` is 1 with reason `event {retraction} was not signed or vouched for by the mover`;
    stating 0 is refused; stating 1 pends, the holder's countersign takes effect (rows under `b`), and in a second
    case the mover's withdraw leaves everything under `a`.
  - `a_countersign_after_a_new_correction_is_refused`: a pending move, then a correction written on `a`; the
    countersign is refused with `the statement has grown since move`.
- [ ] **Step 2:** Run the file. Expected: FAIL (`only a note can be moved in this build`).
- [ ] **Step 3:** Edit db/091 and db/094. Update the pinned words in the three existing test files.
- [ ] **Step 4:** Run `reattribution_streams_door`, `reattribution_door`, `reattribution_countersign_door`,
  `reattribution_countersign_tier`, `reattribution_race`, `reattribution_notes`, `reattribution_pending`,
  `reattribution_withdraw_apply`, `reattribution_countersign_apply`. Use a zsh **array** for the `--test` list
  and sum the `passed` counts (memory: an unquoted `$args` runs zero tests, exit 0). Expected: PASS.
- [ ] **Step 5:** Commit: `feat(#1219): the move and countersign doors take any whole statement`.

### Task 3 — allergy readers follow the event

**Files:**
- Modify: `db/074_clinical_allergy.sql` (the `correction-of` target check, about line 207),
  `db/075_allergy_overlays.sql` (`cairn_allergy_target_type`). In both, `patient_id = (b ->> 'patient_id')::uuid`
  becomes `cairn_chart_of(event_id, patient_id) = (b ->> 'patient_id')::uuid`, with a one-line comment saying why
  (a moved line is corrected and retracted on the chart it is on now).
- Modify: `db/095_reattribution_streams.sql`: add `cairn_allergy_unreadable_count`.
- Modify: `crates/cairn-node/src/allergy/read.rs`: `UNREADABLE_SQL` becomes
  `SELECT cairn_allergy_unreadable_count($1::text[]::uuid[])`; fix the doc comment above it.
- Modify: `db/window_door_surface.txt` (regenerate: `CAIRN_REGEN_DOOR_SURFACE=1 cargo test -p cairn-node --test
  window_door_surface`, then read the diff: the header line and one new `fn` row, nothing else).
- Modify: `crates/cairn-node/tests/event_chart_readers.rs` `READERS`: `allergy/read.rs` (count falls by one;
  reason for what remains, read from the file), `db/074` and `db/075` (reason: `effective (cairn_chart_of)`),
  a new `db/095_reattribution_streams.sql` row, and `db/091` / `db/094` if their counts moved in Task 2.
- Create: `crates/cairn-node/tests/common/convergence_kit.rs`: a **verbatim move** of `snapshot`, `assert_same`,
  `settle` and `assert_converged` out of `reattribution_other_streams.rs` (554 lines today), made `pub`. Check the
  line ranges twice; that file's test count is unchanged before and after.
- Test: `crates/cairn-node/tests/reattribution_allergy_move.rs`.

**Interfaces:**
- Produces: SQL `cairn_allergy_unreadable_count(p_charts uuid[]) RETURNS bigint`, `LANGUAGE sql STABLE SECURITY
  DEFINER SET search_path = public, pg_temp`; `REVOKE … FROM PUBLIC`; `GRANT EXECUTE … TO cairn_window`;
  `REVOKE … FROM cairn_agent`. It counts `event_log` rows of the four allergy types with no row in their
  projection table (the four clauses of today's `UNREADABLE_SQL`, unchanged), among events **signed under one of
  the charts or named by an `event_reattribution` row whose `to_patient` is one of them**, keeping those whose
  `cairn_chart_of(event_id, patient_id)` is one of the charts. Both index paths first, as `cairn_refold_charts`
  writes them; never `cairn_chart_of` over every allergy event on the node.
- Consumes: `convergence_kit::{settle, assert_converged, assert_same, snapshot}`,
  `cairn_node::allergy::read::list_patient_allergies`.

- [ ] **Step 1: Write the failing tests** in `reattribution_allergy_move.rs`:
  - `after_the_move_the_line_reads_on_the_new_chart_only`: `list_patient_allergies(a)` has no entry, challenge
    or retraction of the line; `(b)` has all of them.
  - `a_moved_line_is_corrected_and_retracted_where_it_is_now`: on `b`, `entry(b, …, corrects: Some(moved))` and a
    retraction of the moved entry are admitted; the same two on `a` are refused (`is not an allergy entry on this
    chart`, and db/075's own target refusal).
  - `moved_back_after_a_correction_on_the_destination` (Review Focus 4): move to `b`, correct on `b`,
    `statement_of(entry)` includes the correction, move the whole set back; `a` lists the corrected line and `b`
    nothing.
  - `moved_onto_a_chart_that_says_no_known_allergies` (Review Focus 3): `b` holds a "none"; after the move
    `list_patient_allergies(b)` returns the entry and still lists the "none"; no error.
  - `an_unreadable_moved_allergy_is_counted_on_the_destination`: move an entry to `b` with a peer's move, delete
    its `clinical_allergy` row; `SET ROLE cairn_window` (as a separate statement, memory: *SET; BEGIN in one batch
    is a trap*), then `list_patient_allergies(b).unreadable == 1` and `(a).unreadable == 0`.
  - `the_move_converges_and_moves_back`: `settle` before; move; `assert_converged(&["clinical.allergy"], …)`;
    move back; `assert_same` with before.
- [ ] **Step 2:** Run. Expected: FAIL (the correction on `b` is refused; the count is 0 on `b`).
- [ ] **Step 3:** Implement. Regenerate the door surface. Update `READERS`.
- [ ] **Step 4:** Run the file, `allergy_read`, `reattribution_other_streams`, `event_chart_readers`,
  `window_door_surface`, `projection_invocation_sites`, and the cairn-gui allergy tests
  (`cd cairn-gui && cargo test -p cairn-gui-tauri allergy`, memory: *three Cargo trees* for the gate commands).
  Expected: PASS.
- [ ] **Step 5:** Commit: `feat(#1219): a moved allergy line is corrected, retracted and counted where it is`.

### Task 4 — demographics: two refusals, and the duplicate check's queue

**Files:**
- Modify: `db/091_reattribution.sql`: two refusals in check (c)'s loop; the queueing in `cairn_refold_charts`.
- Test: `crates/cairn-node/tests/reattribution_demographic_move.rs`.

**Interfaces:**
- Consumes: `event_log.body` of a `demographic.field.asserted` event (`field`, `value`, `facets.use`,
  `provenance`; confirm the keys against `db/011`'s applier and `db/030` before writing), `name_repudiation
  (subject, value)`, `match_pending (patient_id, reason)`, `patient_chart (patient_id)`.
- Produces: no new function.

**The two refusals** (in check (c), after "reads under `from` now"; spec sentences, verbatim):

- A `demographic.field.asserted` event with `field = 'name'`, `facets.use = 'callsign'` and
  `provenance = 'system:john-doe-registration'`:
  `a callsign names the chart, not the person; it does not move`.
- A `demographic.field.asserted` event with `field = 'name'` whose `value` has a `name_repudiation` row for
  `(p_from, value)`: `this name was struck as false on the chart it is on; it stays there, with the entry that
  says why`.

**The queue.** In `cairn_refold_charts`, once `v_tables` is closed: when it holds `patient_name`,
`patient_demographic` or `patient_identifier`, insert one `match_pending` row (`reason` `'change'`) for each of
`p_charts` that has a `patient_chart` row, and `pg_notify('cairn_match_pending', '')`, as `cairn_match_enqueue`
(db/056) does. Comment why: a chart left with no row of a table fires no trigger, and a withdraw's undo (db/093)
calls this function directly.

- [ ] **Step 1: Write the failing tests** (fixture: `countersign_kit::case` for a countersigner; demographic
  facts through `assert_demographics`, as `reattribution_other_streams.rs`'s `fact`):
  - `a_demographic_move_always_needs_a_second_person`: `needs_of` is 1 for an entry made seconds ago by the
    mover's own device; stating 0 is refused.
  - `a_displaced_sex_returns_and_a_name_and_address_leave`: spike 2's case through the real door: three moves,
    each countersigned; A reads its earlier sex again and holds no moved name or address; B reads the moved,
    newer sex and both names.
  - `an_identifier_moves`: `patient_identifier` holds it under `b` only.
  - `a_struck_name_is_refused`: strike the name on `a` (the repudiation path `identity_repudiate` tests use),
    then moving that name's event is refused with the sentence above.
  - `a_john_doe_callsign_is_refused`: register a John Doe, name its callsign event → the sentence above.
  - `both_charts_are_queued_even_one_left_with_no_name`: `TRUNCATE match_pending`; move A's only name; rows for
    both `a` and `b`.
  - `a_withdraw_that_undoes_an_effect_queues_both`: a peer's move in effect, then a withdraw arriving after;
    `match_pending` again holds both.
  - `an_unregistered_chart_is_not_queued` (Review Focus 5): call `cairn_refold_charts(ARRAY[a, <random uuid>],
    ARRAY['demographic.field.asserted'])` directly; only `a` is queued.
  - `the_move_converges_and_moves_back`: `convergence_kit`, prefixes `["demographic"]`.
- [ ] **Step 2:** Run. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the file, `reattribution_other_streams`, `reattribution_withdraw_apply`, and the matcher
  queue's own test (`grep -ln match_pending crates/cairn-node/tests`). Do **not** run the matcher's DB pytest
  beside it (memory: shared `cairn_test` DDL replay deadlocks). Expected: PASS.
- [ ] **Step 5:** Commit: `feat(#1219): a demographic entry moves; a struck name and a callsign do not`.

### Task 5 — the CLI

**Files:**
- Modify: `crates/cairn-node/src/reattribution.rs`:
  - `NoteMove` → `pub struct StatementMove<'a> { pub event: Uuid, pub to: Uuid, pub reason: &'a str, pub basis:
    Basis }`.
  - `move_note` → `pub async fn move_statement(client, mover, node_origin, m: &StatementMove<'_>) ->
    anyhow::Result<Moved>`. It reads, for `m.event` of any type: the chart it is on now, and
    `cairn_statement_of(event_id)`. Errors: `event {id} is not held on this node`; empty statement →
    `event {id} cannot be moved in this build, or cannot be read on this node`.
  - `submit_move` and `reattribution_body` take `&StatementMove`. No other change.
- Modify: every caller (`grep -rn 'NoteMove\|move_note\|note_move' crates cairn-gui`): `main.rs`,
  `tests/common/reattribution_kit.rs`, `tests/reattribution_notes.rs`, `tests/reattribution_other_streams.rs`,
  the comment at `tests/db_errors_stay_legible.rs:723`, and the reason text in `event_chart_readers.rs`.
- Modify: `crates/cairn-node/src/main.rs`: the variant becomes `Reattribute`, with
  `#[command(alias = "note-reattribute")]`, a positional `event: Option<Uuid>` and `--note <uuid>`
  (`conflicts_with = "event"`, `required_unless_present = "event"`). Help text: allergy lines, "no known
  allergies" statements and demographic entries can be moved; a demographic entry always waits for a
  countersignature (nobody signs one); medication cannot be moved yet. The printed lines keep today's words, with
  `note {id}` when `--note` was given and `the statement of event {id}` otherwise. Rename the help test at about
  line 7086 if `find_subcommand_mut("note-reattribute")` no longer resolves.
- Test: `crates/cairn-node/tests/reattribution_cli_streams.rs` (new; `reattribution_cli.rs` is at 396 lines).

- [ ] **Step 1: Write the failing tests** (harness copied from `reattribution_cli.rs`'s `run`, calling
  `reattribute <event>`):
  - `reattribute_on_a_note_root_and_on_an_addendum_moves_the_same_note`.
  - `reattribute_on_an_allergy_challenge_moves_the_whole_line`: the output names 5 events.
  - `reattribute_on_a_demographic_event_prints_pending`: contains `pending` and `reattribution-countersign
    --move`.
  - `reattribute_on_a_medication_event_is_refused_in_the_doors_words`: stderr contains `cannot be moved in this
    build`.
  - `note_reattribute_still_works`: the old spelling with `--note` moves a note and prints `moved note`.
- [ ] **Step 2:** Run. Expected: FAIL (`unrecognized subcommand 'reattribute'`).
- [ ] **Step 3:** Implement; do the rename; `git diff --stat` and grep for `NoteMove` and `move_note`.
- [ ] **Step 4:** Run the file, `reattribution_cli`, `cargo test -p cairn-node --lib reattribut`,
  `db_errors_stay_legible`, `event_chart_readers`, then `cargo test --workspace --no-run` (the cross-crate arity
  check). Expected: PASS.
- [ ] **Step 5:** Commit: `feat(#1219): cairn-node reattribute moves any statement`.

### Task 6 — docs, issues, gates

**Files:**
- Create: `docs/spec/decisions/0121-a-statement-is-one-definition-and-one-chart.md`: `cairn_statement_of` as the
  one definition; the one-chart scope and why (a split statement must stay movable); demographic moves always
  need a second person and why; the callsign and struck-name refusals; the *Not guaranteed* list from the spec
  (4a's lines); what 4b still owes.
- Modify: `docs/spec/identity.md` §5.5's note; `docs/spec/index.md` (spec version); the ADR index.
- Modify: `docs/developers/durable-rules.md`: a slice-4a block (one definition; a new stream adds a branch there
  and nowhere else; a door asking "is the target on this chart" reads `cairn_chart_of`; the re-fold queues the
  duplicate check).
- Modify: `docs/HANDOVER.md`, `docs/ROADMAP.md`: ⇒ next is slice 4b (medication), then 5, 6; generation 95; grep
  both for `94` and for "only a note".
- GitHub: file **(i)** "a demographic entry carries no human author, so every move of one needs two people"
  (labels as #1265–#1274 carry); comment on **#1269** with the allergy under-warn case (a peer's late correction
  stays on the old chart).

- [ ] **Step 1:** Write the docs. Fact-check every ADR sentence against the SQL as merged (memory: *SDD evidence
  + ADR fact-check*). Reflow to the file's width; never split a backticked span.
- [ ] **Step 2:** File the issue and the comment. Run `scripts/check_closing_keywords.py` on each commit message
  and the PR body **before** committing.
- [ ] **Step 3:** Gates, each after the last edit, in CI's order: `cargo fmt --check`; `cargo clippy --workspace
  --all-targets --locked -- -D warnings`; `RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps`; the
  cairn-gui tree's fmt, clippy and tests; `uv run --with-requirements docs/requirements.txt -- mkdocs build
  --strict`; then `scripts/run-db-gated-tests.sh` detached (`nohup`, about two hours; memory: *long gates*) and
  read its summary for the passed total and zero failures.
- [ ] **Step 4:** Commit: `docs(#1219): ADR-0121, durable rules, HANDOVER and ROADMAP for slice 4a`. Check
  `gh pr view 1275 --json state` before the push; mark the PR ready when the gates are green.

## Paper-parity benchmark (§1.2)

- **Paper counterpart:** the allergy sticker or the registration sheet is taken out of the wrong folder and put
  in the right one, and a slip is left where it was: *removed to another chart*, date, initials.
- **Steps:** paper N = 3 human acts (pull, file, leave the slip). The architecture forces M = 1 signed act for
  an allergy line the mover entered within 24 hours (the slip and the destination's mark are derived), and M = 2
  where a countersignature is needed. A demographic entry always takes M = 2, where a clerk re-files a
  registration sheet alone: heavier than paper in people, though M does not exceed N. Filed as an issue (Task 6).
  UI bundling target K = 1 at `needs` 0 (slice 5).
- **Time + cognitive load:** the mover names one event and a destination; the database finds the rest of the
  statement, so nobody has to list a line's corrections and retractions by hand. Budget: 10 s from deciding to
  move to seeing the line on the right chart (§5.5's tier-1 target). The measurement is owed by slice 5, the
  first runnable clinical surface. The CLI is not one.
