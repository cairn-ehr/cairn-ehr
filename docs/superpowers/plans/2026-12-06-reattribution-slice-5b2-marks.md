# Reattribution slice 5b-2 — what the charts' readers see — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for
> tracking.

**Goal:** Both charts of a move say who countersigned it and since when it has been in effect, that a move
was declined or taken back, and that a move is in effect with no countersignature that counts.

**Architecture:**
- **db/093 in place:** the rule's two "counts" tests become two set-returning functions, and one predicate
  beside them names "in effect here with no countersignature that counts".
- **db/097 in place:** `arrived` and `left` gain three keys; the two waiting kinds stop for an uncounted move.
- **db/098, new:** one window-facing read, `cairn_reattribution_exception_marks`, with five kinds. It raises
  the generation and the window floor to 98.
- **`cairn-node`:** `Mark` gains the countersigner; a new module reads the exception marks; the CLI's pending
  list flags an uncounted move.
- **The window:** reads the exception marks in the notes' snapshot, places each on its note or beside the
  notes, and words it. Plain JS draws them.

**Tech stack:** PostgreSQL 18 (db/098 new; db/093, db/097 in place, ADR-0080), Rust (`cairn-event`,
`cairn-node`, `cairn-gui-tauri`), plain JS (no npm, no bundler).

**Spec:** [`specs/2026-12-02-reattribution-slice-5-window-design.md`](../specs/2026-12-02-reattribution-slice-5-window-design.md),
section *Design — 5b-2* (approved 2026-12-06). Decisions: ADR-0118 to ADR-0124. Issues: #1305 (tracking),
#1295, #1270, #1265, #1267, #1293, #1298, #1309.

## Calls made in writing this plan (for the maintainer to check)

1. **Two Rust types, not one.** `Mark` (db/097's four kinds) keeps its shape and gains one optional field;
   the five new kinds are `ExceptionMark` in a module of their own. A reader of `MarkKind` never meets a kind
   db/097 does not return.
2. **The window's new wording lives in a new file,** `reattribution/exception_view.rs`, beside
   `marks_view.rs`. `marks_view.rs` changes only for the countersigned `arrived` and `left` sentences.
3. **`left-uncounted` shows the move's id, as a slip does; `taken-back` shows none** (design call 4).
4. **The CLI asks the predicate through a new function in `reattribution_followup.rs`,** not through
   `pending()`, which the tray shares.
5. **No committed webview rig** (#978, #1307): the new marks' visibility is walked once with the mock-invoke
   recipe and reported in the PR; the committed tests pin source text.

## Global Constraints

- **One definition of "counts".** Only `cairn_reattribution_counted_withdrawals`,
  `cairn_reattribution_naming_countersigns` and `cairn_reattribution_in_effect_uncounted` (db/093) say which
  follow-up counts and what "uncounted" is. No other SQL, Rust or JS restates the tests.
- **A door the window calls lands in a new file** (ADR-0111 decision 2): db/098. Its function is `STABLE`,
  `SECURITY DEFINER`, `SET search_path = public, pg_temp`, `REVOKE EXECUTE … FROM PUBLIC`, `GRANT EXECUTE … TO
  cairn_window`, `REVOKE EXECUTE … FROM cairn_agent` (#1129), and is added to `db/window_door_surface.txt`
  (regenerate: `CAIRN_REGEN_DOOR_SURFACE=1 cargo test -p cairn-node --test window_door_surface`).
- **db/093's three new functions are not window-facing** (`REVOKE EXECUTE … FROM PUBLIC`, no grant). Four
  at the build: `cairn_reattribution_by_other_actor` joined them (ADR-0125).
- **db/097's four kinds and every released key keep their meaning.** Keys may be added. Its header is
  reworded to say so.
- **A reader of every move skips sealed and deferred rows and casts nothing unchecked** (`NOT m.sealed`,
  `cairn_replay_eligible(m)`, a `CASE` around each cast), as db/097's read does.
- **Never an overlay sub-select inside an `OR`** (#1277). Candidates are gathered first, in a `MATERIALIZED`
  CTE, and only they are asked `cairn_chart_of`.
- **Generation.** `SCHEMA_GENERATION` 98, `WINDOW_FLOOR_GENERATION` 98.
- **No new event type, no wire change.** `twin_registry.rs` and both projection counts do not move.
- **Chart A never names chart B, and B never A.** `taken-back` and `left-uncounted` carry no `events`. No
  object carries a chart id.
- **A peer's text is never joined into a window sentence.** `reason` is drawn in an element of its own, after
  a label the window wrote, through `textContent`. Staff names are joined, as a byline is.
- **No new sentence says when someone signed.** Each new clause says *recorded here* or *since*.
- **Sentences fixed in Task 5 are copied verbatim** into Rust and tests.
- **Files stay under 500 lines.** `reattribution_marks.rs` (420) gains about 30. `notes.rs` (471) gains a few.
  `crates/cairn-node/tests/reattribution_marks.rs` (459) gains nothing: new tests go in new files.
- **Test gating.** DB-gated tests run on PG 18 (`PGHOST=127.0.0.1 PGPORT=5532`, `CAIRN_TEST_PG*` set). A green
  DB test is evidence only with `--nocapture` showing no `skipped:` line. Write each test RED first and see it
  fail; mutate once any test that is green on first run. Never pipe a test command in a way that hides its
  exit code. The IDE holds `target/`: use a fresh scratch `CARGO_TARGET_DIR`. Run in the FOREGROUND only. A
  `db/*.sql` edit needs a rebuild (`include_str!`). The `cairn-gui` tree is its own workspace: run its gate
  from `cairn-gui/`, and every root source guard that sweeps `cairn-gui/*/src` DB-free from the root.

## Review Focus

1. **A key this node cannot name** (a mover, countersigner or withdrawer enrolled elsewhere). Expected: every
   new sentence reads *someone not enrolled at this node*, never a blank or "null". Test in Task 5.
2. **Two withdrawals of one move (the mover's and another person's), or two countersigns.** Expected: one
   mark, naming the row this node recorded first by the rule in the design; the same answer on every read.
   Tests in Task 3.
3. **A mark whose events no shown note holds** (an allergy, medication or demographic move; a note whose body
   cannot be read here). Expected: one line beside the notes, worded by its kind; never dropped, never drawn
   twice. Test in Task 5.
4. **A follow-up row that names a move this node does not hold yet, or a move that is sealed or deferred.**
   Expected: no mark and no error; the notes pane still opens. Tests in Tasks 3 and 4.
5. **A peer's reason holding a newline, markup or 4 000 characters** on a new mark. Expected: drawn as text in
   its own element, wrapped, forging no line. Test in Task 6.

---

### Task 1 — db/093: one definition of "counts", and the uncounted predicate

**Files:**
- Modify: `db/093_reattribution_countersign.sql` (section 4: two functions before the rule, the rule rewritten
  to ask them; one predicate after `cairn_reattribution_in_effect`; the section's comment says who reads each).
- Modify: `crates/cairn-node/tests/event_chart_readers.rs` (`READERS`: db/093's count and reason, if the new
  reads move it) and any other guard that counts db/093's statements (run the DB-free guards to find them).
- Test: `crates/cairn-node/tests/reattribution_uncounted.rs` (new; `db_test!` and kits as in
  `reattribution_countersign_apply.rs`).

**Interfaces:**
- Consumes: `countersign_kit::{case, peer_move, admit, countersign, countersign_as, withdraw, rotate,
  overlay_rows, Case, Wire}`; `cairn_note_keys_share_actor(text, text)` (db/071); `event_reattribution`
  (db/005:282).
- Produces:
  - `cairn_reattribution_counted_withdrawals(m event_log) RETURNS SETOF reattribution_withdrawal`: rows with
    `reattribution = m.event_id`, `reattribution_address = m.content_address`, `filed_under = m.patient_id`.
  - `cairn_reattribution_naming_countersigns(m event_log) RETURNS TABLE(event_id uuid, signer_key_id text,
    counts boolean)`: the same three tests on `reattribution_countersign`; `counts` is `signer_key_id IS
    DISTINCT FROM m.signer_key_id AND NOT cairn_note_keys_share_actor(signer_key_id, m.signer_key_id)`.
  - `cairn_reattribution_in_effect_uncounted(m event_log) RETURNS boolean`: `(m.body ->> 'needs') IS DISTINCT
    FROM '0' AND NOT cairn_reattribution_in_effect(m) AND EXISTS (SELECT 1 FROM event_reattribution r WHERE
    r.by_event = m.event_id)`.
  - Test helpers in the new suite, reused by Tasks 2 to 4 through `#[path]`:
    `uncounted_by_old_build(c, k) -> Wire` (a `needs` 1 peer move admitted, then one `event_reattribution` row
    per named event inserted as the owner with the move's HLC and address: #1265's shape) and
    `uncounted_by_late_link(c, k) -> (Wire, Wire)` (a `needs` 1 peer move, a countersign signed with a key the
    registry does not hold, admitted so the move takes effect, then that key enrolled as another key of the
    mover's actor: #1267's shape). Put them in `crates/cairn-node/tests/common/uncounted_kit.rs`.

- [ ] **Step 1: the failing tests.**
  - `the_rule_answers_as_before`: for one move in each state (`needs` 0; pending; countersigned by another
    actor; countersigned by the mover's second key from `rotate`; withdrawn; countersigned then withdrawn),
    `cairn_reattribution_pending_state` returns `needs none`, `pending`, `countersigned`, `pending`,
    `withdrawn`, `withdrawn`.
  - `a_countersign_by_the_movers_own_actor_names_but_does_not_count`: `naming_countersigns` returns one row
    with `counts = false`; with another actor's, `counts = true`.
  - `a_follow_up_with_another_address_or_chart_is_not_returned`: both functions return no row for a follow-up
    whose address is not the move's, and for one filed under another chart.
  - `uncounted_is_overlay_rows_without_effect`: false for a pending move with no rows, for a `needs` 0 move
    and for a countersigned move; true for `uncounted_by_old_build` and for `uncounted_by_late_link`.
  - `none_of_the_three_is_window_facing`: on the window's login each call gets `42501`.
- [ ] **Step 2: run, see them fail** (`function … does not exist`).
  `cargo test -p cairn-node --test reattribution_uncounted -- --nocapture`
- [ ] **Step 3: write the three functions and rewrite the rule's two `EXISTS` arms to ask them.**
- [ ] **Step 4: run** the new suite, then every suite that pins the rule unchanged:
  `reattribution_countersign_apply`, `reattribution_countersign_door`, `reattribution_withdraw_apply`,
  `reattribution_pending`, `reattribution_followup_floor`, `reattribution_marks`, and the DB-free guards
  (`CAIRN_ALLOW_DB_SKIP=1 cargo test -p cairn-node --test event_chart_readers --test
  projection_invocation_sites --test floor_refusals_carry_no_errcode`).
- [ ] **Step 5: commit** `refactor(#1305): the rule's "counts" tests have one home each; a predicate names an
  uncounted move`.

### Task 2 — db/097: the countersigner on `arrived` and `left`; the waiting kinds stop for an uncounted move

**Files:**
- Modify: `db/097_reattribution_window.sql` (header lines 15–19 reworded: *the four kinds and every released
  key are final; keys may be added*; section 2's comment lists the three new keys and the waiting rule; the
  function).
- Modify: `crates/cairn-node/src/reattribution_marks.rs` (`Countersigned`, `Mark.countersigned`, the parse).
- Modify: every site that builds a `Mark` literal (`grep -rn 'Mark {' crates cairn-gui/cairn-gui-tauri/src`).
- Test: `crates/cairn-node/tests/reattribution_marks_countersigner.rs` (new; the harness of
  `reattribution_marks.rs`: `db_test!`, `read`, `kinds`).

**Interfaces:**
- Consumes: Task 1's three functions and `uncounted_kit`.
- Produces:
  - JSON keys on `arrived` and `left` objects of a `needs` 1 move: `countersigner_key` (text),
    `countersigner_name` (text or null), `in_effect_at` (timestamptz). The countersign is the `counts` row of
    `cairn_reattribution_naming_countersigns` whose event has the earliest `event_log.recorded_at`, then the
    lowest `event_id`. `in_effect_at = GREATEST(move.recorded_at, that event's recorded_at)`. A `needs` 0
    move's object has none of the three.
  - `pub struct Countersigned { pub name: Option<String>, pub in_effect_at: DateTime<Utc> }` and
    `Mark.countersigned: Option<Countersigned>`: `None` when all three keys are absent; an error when
    `countersigner_key` is present and `in_effect_at` is not.
  - `waiting-here` and `waiting-to-arrive` are not returned for a move
    `cairn_reattribution_in_effect_uncounted` is true of.

- [ ] **Step 1: the failing tests.**
  - `a_countersigned_move_names_its_countersigner`: after `peer_move(…, 1)` and `countersign`, `Left` on A and
    `Arrived` on B each have `countersigned.name == Some(<the countersigner's display name>)`.
  - `in_effect_at_is_the_later_arrival`: move then countersign gives `in_effect_at` equal to the countersign
    event's `recorded_at`; countersign admitted first, then the move, gives the move's `recorded_at`. Read
    both from `event_log` and compare exactly.
  - `a_move_that_never_waited_names_nobody`: a `needs` 0 move's marks have `countersigned == None`.
  - `two_countersigns_name_the_first_recorded`: two counted countersigns by different actors; the name is the
    first admitted, on every read.
  - `a_countersigner_not_enrolled_here_has_no_name`: `countersigned == Some(Countersigned { name: None, .. })`.
  - `an_uncounted_move_is_not_waiting`: for both `uncounted_kit` shapes, `kinds(read(A))` and `kinds(read(B))`
    hold no `WaitingHere`, `WaitingToArrive`, `Arrived` or `Left` for that move. Mutate once: without the new
    clause both waiting kinds appear.
  - `a_key_without_its_time_is_an_error`: `Mark` parsing of an object with `countersigner_key` and no
    `in_effect_at` fails (a unit test beside the parser, no database).
- [ ] **Step 2: run, see them fail.**
  `cargo test -p cairn-node --test reattribution_marks_countersigner -- --nocapture`
- [ ] **Step 3: edit db/097's function and header; add the Rust field and parse.**
- [ ] **Step 4: run** the new suite, `reattribution_marks`, `cargo test -p cairn-node --lib`, and the GUI
  tree's `marks_view_tests`, `notes_compound_tests`, `move_note_tests` (they build `Mark` literals).
- [ ] **Step 5: commit** `feat(#1295): a countersigned move's marks name the countersigner and since when;
  an uncounted move is not "waiting"`.

### Task 3 — db/098: the withdrawn group (`declined`, `returned`, `taken-back`), generation and floor 98

**Files:**
- Create: `db/098_reattribution_exception_marks.sql` (header in db/097's style: what, why a new file, ADR-0111
  decision 2, replay-safe, *kinds and released keys final, keys may be added*).
- Modify: `crates/cairn-node/src/db.rs` (the `include_str!` list, after `097_reattribution_window`).
- Modify: `crates/cairn-event/src/schema_generation.rs`: `SCHEMA_GENERATION = 98`, `WINDOW_FLOOR_GENERATION =
  98`, the doc lines, and a ledger entry `generation: 98, floor: 98`, why: *"raised: the window draws who
  countersigned a move and since when, a declined or taken-back move, and a move in effect with no
  countersignature that counts, from db/097's new keys and db/098. A window older than 98 names only the filer
  and the filing time and shows nothing for the rest"*, `old_window_misses: Some("who countersigned a move and
  since when it has been in effect, that a move was declined or taken back, and that a move is in effect with
  no countersignature that counts")`.
- Modify: every pinned figure the two bumps move: `grep -rn '\b97\b' crates/*/src crates/*/tests
  cairn-gui/*/src db --include='*.rs' --include='*.txt'` and read each hit (both trees pin the floor).
- Create: `crates/cairn-node/src/reattribution_exception_marks.rs`; `pub mod` it in `lib.rs`.
- Modify: `db/window_door_surface.txt` (regenerated); `crates/cairn-node/tests/event_chart_readers.rs`
  (`READERS`: a db/098 row, and the new Rust file if it reads `event_log`);
  `crates/cairn-node/tests/db_errors_stay_legible.rs` (the new module's one `LocalDbFault`-wrapped read).
- Test: `crates/cairn-node/tests/reattribution_exception_marks.rs` (new).

**Interfaces:**
- Consumes: Task 1's functions; `cairn_reattribution_pending_state`, `cairn_reattribution_moves_naming`,
  `cairn_hlc_overlay_wins`, `cairn_chart_of`, `cairn_note_signer_name`;
  `reattribution_marks::notes_pane_charts`.
- Produces:
  - `cairn_reattribution_exception_marks(p_charts uuid[]) RETURNS SETOF jsonb`, one object per (move, kind),
    ordered by the move's `recorded_at`, then `move`. This task returns three kinds:

    | `kind` | chart in `p_charts` | when | `events` |
    |---|---|---|---|
    | `declined` | `from` | state `withdrawn`; `naming_countersigns` empty; a counted withdrawal signed by another actor than the mover's | the move's named events, in order |
    | `returned` | `from` | state `withdrawn`; `naming_countersigns` not empty | the same |
    | `taken-back` | `to` | the same as `returned` | key absent |

    Keys on every object (corrected at the build: `taken-back` carries no `basis` and no `reason`, ADR-0125):
    `move`, `kind`, `mover_key`, `mover_name`, `recorded_at`, `basis`, `reason`, `event_types` (sorted types of the
    named events held here), `withdrawn_by_key`, `withdrawn_by_name`, `withdrawn_at`. When a countersign names the
    move: `countersigner_key`, `countersigner_name`, `countersigned_at`, `countersign_counts`.
    - The withdrawal named: for `declined`, the counted withdrawal by another actor whose event has the
      earliest `recorded_at` (then lowest `event_id`); for the other two, the earliest counted withdrawal.
    - The countersign named: a `counts` row before one that is not, then earliest `recorded_at`, then lowest
      `event_id`.
    - Lifetime: `declined` and `returned` are returned only while no move in
      `cairn_reattribution_moves_naming(move, named events)` wins `cairn_hlc_overlay_wins` against this move.
      `taken-back` is returned only while none of the move's named events held here reads inside `p_charts`.
    - It starts from `reattribution_withdrawal`'s rows and reaches each move by `event_log`'s key.
  - Rust, in `reattribution_exception_marks.rs`:

    ```rust
    pub enum ExceptionKind { Declined, Returned, TakenBack, ArrivedUncounted, LeftUncounted }
    pub struct Signed { pub name: Option<String>, pub recorded_at: DateTime<Utc> }
    pub struct NamingCountersign { pub name: Option<String>, pub recorded_at: DateTime<Utc>, pub counts: bool }
    pub struct ExceptionMark {
        pub move_id: Uuid,
        pub kind: ExceptionKind,
        pub mover_name: Option<String>,
        pub recorded_at: DateTime<Utc>,      // the move's
        pub reason: String,
        pub events: Vec<Uuid>,               // empty for TakenBack and LeftUncounted
        pub event_types: Vec<String>,
        pub withdrawn: Option<Signed>,       // Some for the three withdrawn kinds
        pub countersign: Option<NamingCountersign>,
    }
    pub async fn exception_marks(client: &(impl GenericClient + Sync), patient: Uuid)
        -> anyhow::Result<Vec<ExceptionMark>>;
    ```

    A `kind` it does not know is an error. A withdrawn kind without its `withdrawn_*` keys is an error.

- [ ] **Step 1: the failing tests** (read through `exception_marks` on the window's login; `xkinds(marks) ->
  Vec<(ExceptionKind, Uuid)>`):
  - `a_decline_marks_the_chart_the_statement_stayed_on`: a `needs` 1 peer move; a withdraw signed by a
    countersigner (`followup_as`). A: `[(Declined, move)]` with `events == k.set` and `withdrawn.name` the
    decliner's; B: `[]`.
  - `the_movers_own_withdrawal_marks_nothing`: A and B both `[]`.
  - `a_decline_beside_the_movers_own_withdrawal_is_marked`: both withdrawals admitted, in each order; A:
    `Declined`, naming the other actor.
  - `countersigned_then_withdrawn_marks_both_charts`: countersign, then the mover's withdraw. A: `Returned`
    with `events == k.set`, `countersign.counts == true`, both names; B: `TakenBack` with `events` empty. The
    raw jsonb of B's object has no `events` key and no value equal to either chart id (mutate: add the key in
    SQL and see the test fail). The same marks when the withdraw is admitted before the countersign.
  - `a_countersign_that_does_not_count_still_marks_the_undo`: `uncounted_by_late_link`, then the mover's
    withdraw. A: `Returned`, B: `TakenBack`, each with `countersign.counts == false`.
  - `an_old_builds_undo_leaves_nothing_on_the_chart_it_was_on`: `uncounted_by_old_build`, then a decline. A:
    `Declined`; B: `[]` (the design's Not guaranteed, pinned so a change is seen).
  - `a_newer_move_replaces_declined_and_returned`: after `Declined` (and, separately, `Returned`) a newer move
    of the same statement, in each state (waiting; in effect; filed then withdrawn by its mover), leaves A
    with no `Declined` or `Returned`.
  - `taken_back_goes_only_when_the_statement_reads_here_again`: after `TakenBack` on B, a newer move A→C in
    effect leaves it; a newer move A→B in effect removes it.
  - `two_withdrawals_or_two_countersigns_name_the_first_recorded` (Review Focus 2).
  - `a_follow_up_for_a_move_not_held_sealed_or_deferred_marks_nothing_and_raises_nothing` (Review Focus 4): a
    withdraw admitted before its move; a sealed move; a deferred move (`defer`); a move whose `from` is not a
    uuid.
  - `only_the_window_role_may_call_it`: `SET ROLE cairn_agent` gets `42501`.
  - `while_a_link_is_doubted_the_read_covers_the_opened_chart_alone` (as `reattribution_marks.rs` pins for
    `marks`).
- [ ] **Step 2: run, see them fail.**
  `cargo test -p cairn-node --test reattribution_exception_marks -- --nocapture`
- [ ] **Step 3: write db/098 (the three kinds), register the file, bump both constants and the ledger, write
  the Rust module.**
- [ ] **Step 4: regenerate the door surface; fix every pinned figure; run** the new suite, then
  `window_door_surface`, `event_chart_readers`, `db_errors_stay_legible`, `cargo test -p cairn-event`,
  `cargo test -p cairn-node --lib`, and the GUI tree's window-floor tests.
- [ ] **Step 5: commit** `feat(#1270): a declined move and a move countersigned then withdrawn are marked
  (db/098, floor 98)`.

### Task 4 — the uncounted group (`arrived-uncounted`, `left-uncounted`), and the CLI's flag

**Files:**
- Modify: `db/098_reattribution_exception_marks.sql` (the second group, `UNION ALL`).
- Modify: `crates/cairn-node/src/reattribution_followup.rs` (`uncounted`), `crates/cairn-node/src/main.rs`
  (`Cmd::ReattributionPending`), the guards that count either file's database calls.
- Test: `crates/cairn-node/tests/reattribution_exception_marks_uncounted.rs` (new),
  `crates/cairn-node/tests/reattribution_cli.rs` (one test added, or a new `reattribution_cli_uncounted.rs` if
  the file would pass 500 lines).

**Interfaces:**
- Consumes: Task 1's predicate and `uncounted_kit`; Task 3's function and `ExceptionMark`.
- Produces:
  - Two more kinds from `cairn_reattribution_exception_marks`, for a held, clear, replay-eligible move that
    `cairn_reattribution_in_effect_uncounted` is true of and that crosses `p_charts`:

    | `kind` | chart in `p_charts` | `events` |
    |---|---|---|
    | `arrived-uncounted` | `to` | the events its `event_reattribution` rows hold that read inside `p_charts` now, in the move's order |
    | `left-uncounted` | `from` | key absent |

    No `withdrawn_*` keys. The countersign keys as in Task 3 (`countersign_counts` is false whenever present in a
    state this node's doors reach; ADR-0125 names the fixture-only state where it could be true). A move that is
    `withdrawn` and still holds overlay rows is `…-uncounted`, not a withdrawn kind. The group starts from
    `event_reattribution`'s rows, grouped by `by_event`.
  - `pub async fn uncounted(client: &(impl GenericClient + Sync), moves: &[Uuid]) ->
    anyhow::Result<HashMap<Uuid, bool>>` in `reattribution_followup.rs`: the moves of `moves` the predicate is
    true of, each mapped to whether a countersign names it. Owner-only (the predicate is not window-facing).
  - The CLI prints, under such a row, exactly:
    `  IN EFFECT ON THIS NODE with no countersignature that counts` and, when a countersign names it,
    ` (countersigned with a key of the mover's own)` on the same line (*corrected at the build:* this said
    "another key of the mover's", false for the mover's own key, which a peer that skipped its door can
    send).

- [ ] **Step 1: the failing tests.**
  - `an_uncounted_move_marks_both_charts`, for each `uncounted_kit` shape: B: `[(ArrivedUncounted, move)]`
    with `events == k.set`; A: `[(LeftUncounted, move)]` with `events` empty and no `events` key in the raw
    jsonb. `countersign` is `None` in the old-build shape and `Some { counts: false, .. }` in the late-link one.
  - `a_countersign_that_counts_ends_it`: in the old-build shape, a counted countersign admitted; the exception
    read is empty on both charts and `marks` gives `Left` and `Arrived`.
  - `a_withdraw_ends_it`: the mover's withdraw; the statement lists on A again (`listed`), `overlay_rows == 0`,
    and no `…-uncounted` kind remains.
  - `a_rebuild_ends_it`: `reproject(c, "", true)`; no `…-uncounted` kind remains and the note lists on A.
  - `a_move_inside_one_record_marks_nothing` (both charts linked, as `reattribution_marks.rs`'s test).
  - The CLI: `reattribution_pending_flags_an_uncounted_move`: the run's stdout holds the line above for the
    uncounted move and not for an ordinary waiting one.
- [ ] **Step 2: run, see them fail.**
- [ ] **Step 3: add the group to db/098; write `uncounted`; print the line.**
- [ ] **Step 4: run** both new suites, `reattribution_exception_marks`, `reattribution_cli`,
  `db_errors_stay_legible`, `event_chart_readers`.
- [ ] **Step 5: commit** `feat(#1305): a move in effect with no countersignature that counts is marked on both
  charts and flagged in reattribution-pending`.

### Task 5 — the window: read, place, word

**Files:**
- Create: `cairn-gui/cairn-gui-tauri/src/reattribution/exception_view.rs`, `exception_view_tests.rs`; `mod` it
  in `reattribution/mod.rs`.
- Modify: `reattribution/marks_view.rs` and `marks_view_tests.rs` (the two countersigned sentences;
  `MoveMarksView.exceptions`).
- Modify: `notes.rs` (`note_list_impl`: the exception read inside the snapshot, after `marks`),
  `notes_compound.rs` (`compound_view` gains `exceptions: &[ExceptionMark]`; `CompoundView` gains three
  fields), `notes_parts.rs` (the pane builder passes them and builds the lines), every other caller of
  `compound_view` (`grep -rn 'compound_view(' cairn-gui/cairn-gui-tauri/src`; pass `&[]` where no chart's
  marks apply, as the tray's detail does for `marks`).
- Test: the two `_tests.rs` files above; `notes_compound_tests.rs`; a DB-gated test beside
  `move_note_db_tests.rs` for the snapshot.

**Interfaces:**
- Consumes: `cairn_node::reattribution_exception_marks::{exception_marks, ExceptionMark, ExceptionKind}`,
  `Mark.countersigned`, `marks_view::mover_words`, `cairn_node::note::view::instant`,
  `reattribution_marks::statement_kind`.
- Produces:

  ```rust
  #[derive(Debug, serde::Serialize)]
  pub struct ExceptionOnNoteView { pub words: String, pub reason: String }
  #[derive(Debug, serde::Serialize)]
  pub struct ExceptionLineView { pub words: String, pub reason: Option<String>, pub move_id: Option<String> }
  pub(crate) struct CompoundExceptions {
      pub(crate) move_declined: Option<ExceptionOnNoteView>,
      pub(crate) move_returned: Option<ExceptionOnNoteView>,
      pub(crate) moved_here_uncounted: Option<ExceptionOnNoteView>,
  }
  /// The newest mark of each on-note kind naming any of `parts`. Pure.
  pub(crate) fn compound_exceptions<Tz: TimeZone>(parts: &[Uuid], marks: &[ExceptionMark], tz: &Tz,
      today: NaiveDate) -> CompoundExceptions;
  /// The lines beside the notes: every TakenBack and LeftUncounted, and every Declined, Returned or
  /// ArrivedUncounted none of whose events is in `shown`. In the order read. Pure.
  pub(crate) fn exception_lines<Tz: TimeZone>(marks: &[ExceptionMark], shown: &HashSet<Uuid>, tz: &Tz,
      today: NaiveDate) -> Vec<ExceptionLineView>;
  ```

  `CompoundView` gains `move_declined`, `move_returned`, `moved_here_uncounted`; `MoveMarksView` gains
  `exceptions: Vec<ExceptionLineView>`. `can_move` is unchanged (corrected after the whole-branch review: it
  is false on a note carrying `moved_here_uncounted`, ADR-0125). `reason` is `None` and `move_id` is `None`
  on a `TakenBack` line; a `LeftUncounted` line carries both.

**The sentences** (`A` the mover, `B` the countersigner, `C` the withdrawer, each through `mover_words`;
`WHEN` through `instant`; `KIND` is `statement_kind(..).words()`):

- `C1` (the countersign clause): counted, `countersigned by B (recorded here WHEN)`; not counted,
  `countersigned with a key of the mover's own (recorded here WHEN), which does not count,` (the closing
  comma added at the build: without it "which does not count and withdrawn by C" read as the countersign
  being withdrawn; *corrected at the build:* "another key of the mover's" became "a key of the mover's own",
  true of the mover's own key too).
- `U1` (appended to both uncounted sentences when a countersign that does **not** count names the move; no
  clause when it counts, a ruling at the build): ` It was countersigned with a key of the mover's own
  (recorded here WHEN), which does not count.` (*corrected at the build*, as `C1`).

| Mark | Sentence |
|---|---|
| `Arrived`, countersigned | `Moved here from another patient's chart by A, filed WHEN; countersigned by B. On this chart since WHEN.` |
| `Left`, countersigned | `KIND was moved to another patient's chart by A, filed WHEN; countersigned by B. Gone from this chart since WHEN.` |
| `Arrived` / `Left`, `countersigned == None` | unchanged |
| `Declined`, on the note | `Not moved to another patient's chart: the move was declined by C (recorded here WHEN). Filed by A, WHEN.` |
| `Declined`, beside | `KIND was not moved to another patient's chart: the move was declined by C (recorded here WHEN). Filed by A, WHEN.` |
| `Returned`, on the note | `Not moved to another patient's chart: the move was C1 and withdrawn by C (recorded here WHEN). A withdrawal overrides a countersignature. This note may have been readable on the other chart in between. Filed by A, WHEN.` |
| `Returned`, beside | `KIND was not moved to another patient's chart: the move was C1 and withdrawn by C (recorded here WHEN). A withdrawal overrides a countersignature. It may have been readable on the other chart in between. Filed by A, WHEN.` |
| `TakenBack` | `KIND moved here from another patient's chart is not on this chart: the move was C1 and withdrawn by C (recorded here WHEN). A withdrawal overrides a countersignature. It may have been readable here in between.` |
| `ArrivedUncounted`, on the note | `Moved here from another patient's chart by A, filed WHEN. This node holds no second signature that counts for this move, so it may be returned to the other chart.` + `U1` |
| `ArrivedUncounted`, beside | `KIND was moved here from another patient's chart by A, filed WHEN. This node holds no second signature that counts for this move, so it may be returned to the other chart.` + `U1` |
| `LeftUncounted` | `KIND was moved to another patient's chart by A, filed WHEN. This node holds no second signature that counts for this move, so it may be returned to this chart.` + `U1` |

The second `WHEN` of the two countersigned sentences is `in_effect_at`.

- [ ] **Step 1: the failing tests** (pure, a fixed zone and `today`, as `marks_view_tests.rs`):
  - one test per row of the table, asserting the whole string; both forms of `C1`; `U1` present and absent.
  - `a_key_this_node_cannot_name_reads_as_not_enrolled` for `A`, `B` and `C` in turn (Review Focus 1).
  - `a_mark_no_shown_note_holds_becomes_one_line`: a `Declined` mark with `event_types` of an allergy line and
    `shown` empty gives one line starting `An allergy line was not moved`; the same mark with one of its
    events in `shown` gives no line and sits on that compound; a mark whose events are in two compounds sits
    on both and gives no line (Review Focus 3).
  - `the_newest_of_a_kind_wins_on_a_note`: two `Declined` marks naming one compound; the later
    `recorded_at`'s words.
  - `a_taken_back_line_has_no_reason_and_no_move_id`; `a_left_uncounted_line_has_both`.
  - `the_reason_is_never_in_the_words`: a reason holding a distinctive token is absent from every `words`.
  - DB-gated, `the_pane_reads_notes_marks_and_exceptions_in_one_snapshot`: a declined move filed, the pane
    read through `note_list_impl`; the compound carries `move_declined`. And
    `an_exception_read_that_fails_fails_the_pane`: with `SET ROLE` to a role lacking the function's grant, the
    pane read is an error, never notes without their marks.
- [ ] **Step 2: run, see them fail** (from `cairn-gui/`):
  `cargo test -p cairn-gui-tauri exception_view -- --nocapture`
- [ ] **Step 3: write `exception_view.rs`; change the two sentences in `marks_view.rs`; thread the read and
  the views.**
- [ ] **Step 4: run** the GUI tree's whole `cairn-gui-tauri` test set (DB-gated ones with `CAIRN_TEST_PG*`
  set), then from the root every source guard that sweeps `cairn-gui/*/src`
  (`CAIRN_ALLOW_DB_SKIP=1 cargo test -p cairn-node --test event_chart_readers --test db_errors_stay_legible`
  and the commit-site and patient-name inventories).
- [ ] **Step 5: commit** `feat(#1305): the notes pane words a countersigned, declined, taken-back and
  uncounted move`.

### Task 6 — the webview

**Files:**
- Modify: `cairn-gui/cairn-gui-tauri/src-ui/notes_move.js` (401 lines; if it would pass 500, a new
  `notes_move_marks.js` loaded after it in `index.html`), `src-ui/index.html` (one container,
  `note-move-exceptions`, beside `note-slips`), the stylesheet only if the slip's class does not already fit.
- Test: `cairn-gui/cairn-gui-tauri/src/notes_move_webview_tests.rs`.

**Interfaces:**
- Consumes: `compound.move_declined`, `compound.move_returned`, `compound.moved_here_uncounted` (each
  `{ words, reason }`); `pane.moves.exceptions` (each `{ words, reason, move_id }`, the last two nullable).
- Produces: each on-note mark drawn where `moved_here` is drawn, in the same shape (the sentence, then *Why:*
  and the reason in its own element). Each line drawn in `note-move-exceptions`: the sentence; *Why:* and the
  reason when present; *Move* and the id when present. `clearMoveMarks` empties the new container too.

- [ ] **Step 1: the failing tests** (source-text pins, as the file's existing ones):
  - the three compound fields and `pane.moves.exceptions` are each read;
  - every reason is set through `textContent` on an element of its own (no template string joins `reason`,
    Review Focus 5);
  - `clearMoveMarks` clears `note-move-exceptions`;
  - no new mark draws a button (nothing here is an act).
- [ ] **Step 2: run, see them fail.** `cargo test -p cairn-gui-tauri notes_move_webview -- --nocapture`
- [ ] **Step 3: write the drawing code.**
- [ ] **Step 4: run the tests; then walk it once** with the mock-invoke recipe (a copy of `src-ui`, a stub of
  `window.__TAURI__.core.invoke` returning a pane with every new mark and a reason holding a newline, markup
  and 4 000 characters, driven headless). For each mark assert **computed `display` is not `none` and no
  ancestor is hidden**, and that the reason forged no element. Put the walk's result in the PR body; the rig
  is not committed (#978, #1307).
- [ ] **Step 5: commit** `feat(#1305): the webview draws the new marks`.

### Task 7 — docs, issues, gates

**Files:**
- Create: `docs/spec/decisions/0125-the-marks-say-who-countersigned-and-what-was-undone.md`; add it to
  `docs/spec/decisions/README.md` and `mkdocs.yml`'s nav; `docs/spec/index.md` to v0.127; a sentence in
  `docs/spec/identity.md` §5.5.
- Modify: `docs/developers/durable-rules.md` (a slice 5b-2 block at the top: the one definition of "counts"
  and of "uncounted", with the tempting wrong fix "ask `in_effect` and look for rows inline"; why every time
  says *recorded here* or *since*; why `taken-back` follows the slip's rule and not "newest move"; why a
  countersign that does not count still marks an undo; each with its pin).
- Modify: `cairn-gui/cairn-gui-tauri/results/RUNBOOK.md` (§45: read each new mark aloud with VoiceOver and
  reach it by keyboard, on a note and beside the notes) and `TEMPLATE.md`.
- Modify: `docs/HANDOVER.md`, `docs/ROADMAP.md`; ADR-0124's and ADR-0123's "until 5b-2" lines are history and
  stay (ADRs are immutable); `CLAUDE.md` only if its status paragraph is now false.

- [ ] **Step 1: fact-check ADR-0125 sentence by sentence against the SQL and Rust** before anything else reads
  it. It records: the maintainer's three choices, the design's fourteen calls, this plan's five, and "Not
  guaranteed" as the design lists it.
- [ ] **Step 2: issues.** Comment on #1295, #1270, #1265, #1267, #1293 and #1298 with what this slice did and
  did not do; file anything a review finds and cannot fix. Check every commit message and the PR body with
  `scripts/check_closing_keywords.py` **before** committing.
- [ ] **Step 3: the gates, in CI's order, after the last edit:** `cargo fmt --check`, clippy, `cargo doc`
  (`RUSTDOCFLAGS=-D warnings`), the docs build (`uv run --with-requirements docs/requirements.txt -- mkdocs
  build --strict`), `cargo deny`, then `scripts/run-db-gated-tests.sh` detached in a worktree at the branch
  head (about two hours), and the GUI tree's gate with its DB tests.
- [ ] **Step 4: whole-branch review** asked to trace two questions through every layer: *can any state of a
  move (waiting, in effect, withdrawn by anyone, uncounted) leave a chart saying something false or nothing at
  all?* and *can anything chart A shows tell its reader who chart B's patient is?* Fix what it finds, or file
  it.
- [ ] **Step 5: commit, push, mark PR #1308 ready.**

## Paper-parity benchmark (§1.2)

- **Paper counterpart:** the refiling slip. It carries both sets of initials and the date the sheet went; a
  slip the records officer refused is handed back to whoever wrote it; a sheet filed and then pulled back
  leaves a struck slip in the folder it visited.
- **Steps:** paper N = 0 → architecture M = 0 → window K = 0. No new act: every mark is read with the notes.
  Paper's "hand the slip back" is the officer's one act; here it is the Decline already signed in 5b-1.
  M ≤ N.
- **Time + cognitive load:** nothing is added to any gesture. Each mark is one sentence, plus the mover's
  reason on its own line. The notes read gains one indexed lookup per countersigned crossing move, one pass
  over the node's withdrawal rows, one over its overlay rows, and one pass over the node's move rows for each
  `declined` or `returned` mark that stands (#1298). A human reads the new marks in RUNBOOK §45, which this
  slice writes. Outside that is a finding to file, never a budget to change.
