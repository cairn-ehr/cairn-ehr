# Reattribution slice 5b-1 — the countersigner's tray — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for
> tracking.

**Goal:** A countersigner at the window sees every move waiting for a second signature, with both patients
and what moves drawn as the chart shows it, and countersigns or declines it with one press.

**Architecture:**
- **No new door function and no generation change.** The floor gains one grant (the countersigner list, to
  `cairn_window`; an added door-surface entry, which the surface guard allows at the same generation) and one
  owner-only sentence function for #1294.
- **The tray is window composition over reads that exist:** `reattribution_followup::pending` (already carries
  `dose_received_by`), `candidates_by_id`, `chart_facts` (date of birth, sex at birth), the mover's name, and,
  for the detail, the notes and allergy panes' own reads of the `from` chart, kept to the move's events.
- **Countersign and Decline** call `countersign_move` and `withdraw_move`, as 5a's withdraw does; the floor
  decides who may. Countersign re-runs the detail's "drawn" test in the command before signing.

**Tech stack:** PostgreSQL 18 (db/070, db/092, db/094 in place, ADR-0080), Rust (`cairn-node`,
`cairn-gui-tauri`), plain JS (no npm, no bundler).

**Spec:** [`specs/2026-12-02-reattribution-slice-5-window-design.md`](../specs/2026-12-02-reattribution-slice-5-window-design.md)
(section *Design — 5b*, approved 2026-12-05). Decisions: ADR-0118 to ADR-0123. Issues: #1301 (tracking),
#1284, #1294; #1219, #1226.

## Calls made in writing this plan (for the maintainer to check)

1. **"Is this move one the tray showed?" is asked of the node, not remembered.** Each act first checks the move
   is pending on this node now (`pending(None)` lists it). The tray is node-wide, so that is the same set, and
   `state.rs` (499 lines) gains nothing.
2. **The detail reads the panes' existing reads,** not a third `notes_sql!` variant: `list_patient_notes` and
   `allergies::read_list` over the `from` chart, keeping what the move names. A pending move's events still read
   under `from`, so nothing is missed; `note/read.rs` (535 lines) is not touched.
3. **A note's co-signatures count as drawn through its part's byline** (a `PartVouch` of a drawn part), and an
   allergy de-label or withdrawal through the line it targets, as the panes show them.
4. **The front door re-reads this tray from `worklist.js`'s `refreshTray`,** not from `funnel.js` (512 lines).
5. **In `--mock` the tray is empty** (hidden). The webview tests stub `invoke` with Rust-shaped payloads, as
   every webview suite does.
6. **#1294 adds a second sentence function in db/070** beside the move door's, so each sentence still has one
   home; the countersign door uses it with no extra tail.
7. **A new ADR-0124 records 5b-1,** with spec v0.126.

## Global Constraints

- **No new event type, no wire change.** `twin_registry.rs` and both projection counts do not move.
- **Generation stays 97, window floor 97.** The surface guard fails only a vanished entry; an added grant is
  allowed. Regenerate: `CAIRN_REGEN_DOOR_SURFACE=1 cargo test -p cairn-node --test window_door_surface`.
- **Every window GRANT is paired with a REVOKE from `cairn_agent`** (#1129).
- **Nothing is drawn from a legibility twin** (#1233). Parts come from bodies, through the panes' reads.
- **Countersign is offered only for a move whose statement was drawn,** and the command re-checks before
  signing. Medication lines (5c) and demographic entries (#1211) get Decline and Open only.
- **A peer's text is never joined into a window sentence.** Reason, part text and names reach the screen
  through `textContent`, each in its own element after a label the window wrote; the new script's webview test
  asserts no `innerHTML`.
- **No confirmation dialog.** Countersign and Decline exist only on an opened row.
- **Every act joins the in-flight set** (`leave_chart.js`'s `actsInFlight`, #1002).
- **A new command is registered in `main.rs`** and invoked from the script, or `command_registry_tests.rs`
  fails. A new `.display_name` read needs its row in `patient_name_inventory_tests.rs`; a new direct
  `event_log` reader its row in `crates/cairn-node/tests/event_chart_readers.rs`.
- **Sentences fixed below are copied verbatim** into SQL, Rust, JS and tests.
- **Files stay under 500 lines.** `state.rs`, `funnel.js`, `note/read.rs` gain nothing; `main.rs` (421) gains
  five command lines; `index.html` gains the tray's markup only.
- **Test gating** (as 5a): DB tests on PG 18 (`PGHOST=127.0.0.1 PGPORT=5532`, `CAIRN_TEST_PG*` set), evidence
  only with `--nocapture` and no `skipped:` line; each test RED first, and a test green on first run is
  mutated once; never hide an exit code behind a pipe; a fresh scratch `CARGO_TARGET_DIR`; FOREGROUND only;
  the `cairn-gui` tree's gate from `cairn-gui/`, root source guards that sweep `cairn-gui/*/src` DB-free from
  the root.

## Review Focus

1. **The move is countersigned or declined at another terminal between drawing the row and the press.**
   Expected: the floor's sentence (*has already been countersigned* / *withdrawn*), the list read again, the
   row gone. Test in Task 5.
2. **The note gains an addendum after the row was opened, and Countersign is pressed on the stale row.**
   Expected: the command's re-check refuses before the key is asked for, with the CHANGED sentence. Test in
   Task 5.
3. **The countersigner is the mover.** Expected: Countersign refused in the floor's words (*the mover cannot
   countersign their own move*); Decline works (the mover may withdraw). Test in Task 5.
4. **A peer's reason or part text holds a newline, markup, or 4 000 characters.** Expected: drawn as text in
   its own element, wrapped. Test in Task 6.
5. **The node never answers the commit (#814).** Expected: *NOT known* wording and a re-read, never "not
   countersigned". Test in Task 5.

## Sentences (verbatim)

| Key | Text |
|---|---|
| `SUMMARY` | `Moves waiting for a second signature ({n})` |
| `DOSE_DESTINATION` | `The mover states that the patient on the "To" chart received every dose recorded as given.` |
| `DOSE_SOURCE` | `The mover states that the patient on the "From" chart received the dose recorded as given.` |
| `DOSE_UNKNOWN` | `The mover states that it is not known which patient received the dose recorded as given.` |
| `DOSE_UNREADABLE` | `The mover's statement of who received the dose recorded as given is not one this window can read.` |
| `NOT_DRAWN` | `This window cannot show {kind} yet, so it cannot be countersigned here. Decline it, or countersign it at the node's command line.` |
| `NOT_READABLE` | `Part of what this move names cannot be read on this node, so it cannot be countersigned here.` |
| `CHANGED` | `This has changed since the move was filed, so it cannot be countersigned: the mover must withdraw it and file it again.` |
| `COUNTERSIGNED` | `Countersigned. It now reads on the "To" chart.` |
| `COUNTERSIGNED_WAITS` | `Countersigned, but it has not moved on this node:` (then the floor's reasons, each its own line) |
| `DECLINED` | `Declined. The move was withdrawn; it stays on the "From" chart.` |
| `NOT_KNOWN_CS` | `Whether this was countersigned is NOT known: the node did not answer. The list has been read again.` |
| `NOT_KNOWN_DECLINE` | `Whether this was declined is NOT known: the node did not answer. The list has been read again.` |
| `NOT_WAITING` | `This move no longer waits for a second signature.` |
| `CS_OPEN_ADDITION` (db/070) | `someone is still adding to this note; once that addition is signed the move must be withdrawn and filed again, and once it is discarded it can be countersigned` |

A mover the node cannot name reads as 5a's `mover_words(None)` does (`marks_view.rs`).

---

### Task 1 — the floor: the countersigner list for the window, and #1294's sentence

**Files:**
- Modify: `db/092_countersigner.sql` (grants block: `GRANT EXECUTE ON FUNCTION cairn_countersigner_staff() TO
  cairn_window;` and its `REVOKE … FROM cairn_agent; -- #1129`; the header's "WHAT IS HERE" and the list's
  comment say the window reads it for the superuser panel).
- Modify: `db/070_note_addendum.sql` (new `cairn_reattribution_open_addition_countersign_refusal(p_ids uuid[])
  RETURNS text`, same `WHERE EXISTS`, text `CS_OPEN_ADDITION`, owner only, beside the move door's).
- Modify: `db/094_reattribution_doors.sql` check (4)'s tail: the medication refusal keeps `'%: %; it cannot be
  countersigned here as it stands'`; the open-addition case raises `'%: %'` with the new function's sentence.
  Rewrite the comment above it to say why the two tails differ.
- Modify: `db/window_door_surface.txt` (regenerated: one added `fn` line, header unchanged at 97).
- Test: `crates/cairn-node/tests/reattribution_open_addition.rs` (`STILL_ADDING_AT_COUNTERSIGN` becomes
  `"reattribution countersign: " + CS_OPEN_ADDITION`); a new test in
  `crates/cairn-node/tests/countersigner_window.rs` (or the existing countersigner suite, if one tests db/092's
  grants: `grep -ln cairn_countersigner_staff crates/cairn-node/tests`).

**Interfaces:**
- Produces: `cairn_countersigner_staff()` callable as `cairn_window` (`staff_id, display_name, role, holds`);
  `cairn_reattribution_open_addition_countersign_refusal(uuid[]) RETURNS text` (owner only).

- [ ] **Step 1: failing tests.** `the_window_reads_the_countersigner_list` (as window, via
  `common::owner_and_window`, a granted member reads `holds = true`); `cairn_agent_may_not` (`SET ROLE
  cairn_agent` → `42501`); the countersign half of the open-addition test now expects the new sentence, and a
  new `a_discarded_addition_lets_the_waiting_move_be_countersigned` pins the sentence's promise (discard the
  draft, countersign succeeds, the note reads under `to`).
- [ ] **Step 2: run, see them fail.** `cargo test -p cairn-node --test reattribution_open_addition --test
  countersigner_window -- --nocapture`
- [ ] **Step 3: the SQL edits above.**
- [ ] **Step 4: regenerate the door surface; run** the two suites, `window_door_surface`, `reattribution_cli`,
  and `cargo test -p cairn-node --lib`. Grep for the old sentence: `grep -rn "it can be moved once that
  addition" crates cairn-gui db docs` must show only the move door's own uses.
- [ ] **Step 5: commit** `fix(#1294): the countersign door's open-addition sentence is true of the waiting
  move; the window reads the countersigner list`.

### Task 2 — the countersigner toggle in the superuser panel

**Files:**
- Modify: `cairn-gui/cairn-gui-tauri/src/superuser_panel.rs` (`EnrollerView` gains `countersigner:
  Option<bool>`; `list_enrollers_impl` also calls `cairn_node::vault_admin::countersigner_list(&db)` under the
  same hold and joins by `staff_id`; a member absent from that list (a superuser or admin) gets `None`; new
  `set_countersigner` command + `set_countersigner_impl(state, credential, staff_id, grant) -> Result<String,
  String>` calling `cairn_node::vault_admin::set_countersigner`, shaped as `set_enroller_impl`).
- Modify: `cairn-gui/cairn-gui-tauri/src/main.rs` (register `superuser_panel::set_countersigner`).
- Modify: `cairn-gui/cairn-gui-tauri/src-ui/superuser.js` (a row with `countersigner !== null` gets a button
  `Countersigner: Grant` / `Countersigner: Withdraw` → `superuserAct("set_countersigner", { staffId, grant:
  !m.countersigner })`).
- Test: `cairn-gui/cairn-gui-tauri/src/superuser_panel_tests.rs`; the panel's webview suite if one exists
  (`grep -ln superuser src/*webview*`), else a case in the nearest one.

**Interfaces:**
- Consumes: `vault_admin::countersigner_list(&Client) -> Vec<CountersignerRow>`,
  `vault_admin::set_countersigner(...)` (read their signatures; do not change them).
- Produces: `EnrollerView.countersigner: Option<bool>`; command `set_countersigner { credential, staffId,
  grant }`.

- [ ] **Step 1: failing tests.** DB-gated: a superuser grants a member the right through
  `set_countersigner_impl`; `list_enrollers_impl` then shows `countersigner: Some(true)`; withdraw → `Some(false)`;
  an admin row is `None`; a non-superuser credential is refused in `set_enroller`'s words. Webview: the button's
  label follows the flag, and a `null` row has no countersigner button.
- [ ] **Step 2: run, see them fail.**
- [ ] **Step 3: implement.** The outcome sentences: `"{staff_id} may now countersign moves to another
  patient's chart."` / `"{staff_id} may no longer countersign moves to another patient's chart."`
- [ ] **Step 4: run** the suites and `command_registry_tests`.
- [ ] **Step 5: commit** `feat(#1301): the superuser panel grants and withdraws the countersigner right`.

### Task 3 — the tray: count and list

**Files:**
- Create: `cairn-gui/cairn-gui-tauri/src/countersign_tray/mod.rs` (commands and the async reads),
  `view.rs` (pure views and every sentence above except db/070's), `view_tests.rs`, `tests.rs` (DB-gated).
- Modify: `cairn-gui/cairn-gui-tauri/src/main.rs` (`mod countersign_tray;`, register `countersign_tray_count`,
  `countersign_tray_list`).
- Modify: `cairn-gui/cairn-gui-tauri/src/patient_name_inventory_tests.rs` if the build reads `.display_name`
  anywhere new (it should reach names only through `candidates_by_id`).

**Interfaces:**
- Consumes: `cairn_node::reattribution_followup::pending(&Client, None) -> Vec<PendingMove>`;
  `cairn_node::reattribution_marks::{statement_kind, StatementKind::words}`; `candidates_by_id` and the
  duplicate tray's `admit(state, candidates)` (`worklist/mod.rs`); `cairn_node::patient::compare::chart_facts`
  (one `ChartSet::single` per chart, or one call over all; `dob` with its precision, `sex_at_birth`);
  `cairn_note_signer_name(key)` for the mover; `marks_view::mover_words`.
- Produces:
  - `countersign_tray_count() -> TrayCountView` (`summary: Option<String>`: `SUMMARY`, `None` at 0 so the tray
    hides; a failed read is the summary's worded error, as the duplicate tray's).
  - `countersign_tray_list() -> CountersignListView { error: Option<String>, rows: Vec<WaitingMoveView> }`.
  - `WaitingMoveView { move_id: String, kind_words: String, mover: String, filed: String, tier3: bool,
    from: ChartLineView, to: ChartLineView, reason: String, dose: Option<String> }`.
  - `ChartLineView { patient_id: String, name: String, born: String, age: String, sex: String, kind: String }`
    (`born` "date of birth not recorded" when absent, the precision honoured as `chart_facts` gives it; `sex`
    "sex at birth not recorded" when absent; `name` through `name_with_kind`).
  - pure `dose_words(dose_received_by: Option<&str>) -> Option<&'static str>`: `destination`, `source`,
    `unknown` → the three `DOSE_*` sentences; any other present value → `DOSE_UNREADABLE`; absent → `None`.
  - `kind_words` from `statement_kind` over the move's event types, read in the same statement as `pending`
    (`SELECT event_type FROM event_log WHERE event_id = ANY(...)`; add the file's row to
    `event_chart_readers.rs` if that guard counts it).

- [ ] **Step 1: failing pure tests** (`view_tests.rs`): `dose_words` for all five inputs, never echoing an
  unknown value; `ChartLineView` for a precise date, a year-only date, none, a synthetic chart; the row order is
  `pending`'s (tier 3 first) unchanged; `SUMMARY` with n = 1 and n = 2; `None` at 0.
- [ ] **Step 2: failing DB tests** (`tests.rs`, `reattribution_kit` from cairn-node's tests is not reachable
  from this tree: build moves with the GUI tree's own test helpers as `move_note_db_tests.rs` does): a pending
  note move lists with both charts' names, date of birth and sex at birth; a needs-0 move does not list; a
  withdrawn one does not; both charts are admitted to `AppState::shown` (`open_chart` then opens each); a mover
  not enrolled here reads as `mover_words(None)`.
- [ ] **Step 3: run, see them fail; implement; run them green** (`--nocapture`, no `skipped:`).
- [ ] **Step 4: commit** `feat(#1301): the countersigner's tray lists the waiting moves with both patients`.

### Task 4 — the detail: what moves, drawn as the chart shows it

**Files:**
- Create: `cairn-gui/cairn-gui-tauri/src/countersign_tray/detail.rs`, `detail_tests.rs` (pure),
  `detail_db_tests.rs`.
- Modify: `countersign_tray/mod.rs` (register the module; `main.rs` registers `countersign_move_detail`).

**Interfaces:**
- Consumes: `pending` (Task 3); `cairn_node::note::read::list_patient_notes(tx, from)` and
  `notes_parts::note_row_view(note, tz, today)`; `allergies::read_list(state, from)` and
  `allergy_pane::pane(a, set, groups)`; `cairn_reattribution_statement(uuid)` (db/097, as `move_statement`
  reads it); `in_snapshot` (`cairn_node::medication::snapshot`).
- Produces:
  - `countersign_move_detail { moveId } -> Result<MoveDetailView, ErrorView>`.
  - `MoveDetailView { move_id: String, parts: Vec<DrawnPart>, blocked: Option<String>, can_countersign: bool }`.
  - `DrawnPart { when: String, byline: String, text: String }` (a note part: `NoteRowView`'s `when`, `byline`,
    `text`; an allergy line: its `recorded`, `signer`, `text`).
  - pure `drawable(kind: StatementKind, move_events: &[Uuid], statement_now: &[Uuid], drawn: &[Uuid],
    covered: &[Uuid], all_held_readable: bool) -> Result<(), &'static str>` where `drawn` are the ids whose rows
    were drawn and `covered` the ids shown through a drawn row (a note part's `PartVouch.event_id`s; an allergy
    challenge or retraction whose `target` is a drawn line). Checked in this order, first failure wins:
    kind not `Note`/`Allergy` → `NOT_DRAWN` (with the kind's words); not every move event held and readable →
    `NOT_READABLE`; `statement_now` (as a set) ≠ `move_events` (as a set) → `CHANGED`; a move event in neither
    `drawn` nor `covered` → `NOT_READABLE`. `Ok` → `can_countersign`.
  - async `drawn_detail(state, move: &PendingMove) -> Result<(Vec<DrawnPart>, Result<(), &'static str>),
    ErrorView>`: ONE snapshot for the notes or allergy read and the statement read, so the parts and the
    "still the same statement" answer come from one moment. Task 5 calls it again before signing.

- [ ] **Step 1: failing pure tests** for `drawable`: each of the four refusals, its order (a medication move
  whose statement also changed reads `NOT_DRAWN`), a note with a vouch covered through its part, an allergy
  line with a de-label covered through its target, sets compared regardless of order.
- [ ] **Step 2: failing DB tests**: a pending note move (root + addendum + co-sign) draws two parts, the byline
  saying co-signed, `can_countersign`; the same after an addendum is signed → `CHANGED`, no Countersign; a
  pending allergy-line move draws its line; a pending medication-line move → `NOT_DRAWN` with *a medication
  line*, and its row's `dose` is `DOSE_DESTINATION`; a move id that is not pending → `NOT_WAITING`.
- [ ] **Step 3: run, see them fail; implement; run green.**
- [ ] **Step 4: commit** `feat(#1301): the tray draws what a move names, as its chart shows it`.

### Task 5 — Countersign and Decline

**Files:**
- Create: `cairn-gui/cairn-gui-tauri/src/countersign_tray/act.rs`, `act_tests.rs` (pure outcomes),
  `act_db_tests.rs`.
- Modify: `main.rs` (register `countersign_waiting_move`, `decline_waiting_move`).

**Interfaces:**
- Consumes: `cairn_node::reattribution_followup::{countersign_move, withdraw_move, read_move}`,
  `state.signer_for_act`, `Reviewer`, `db.explain`, Task 4's `drawn_detail`, 5a's `key_locked`,
  `node_cannot_write`, `refused` (move them to a shared place only if `act.rs` cannot reach them).
- Produces: `countersign_waiting_move { moveId, credential } -> Result<ActReport, ErrorView>`,
  `decline_waiting_move { moveId, credential } -> Result<ActReport, ErrorView>`; `ActReport { text: String,
  reasons: Vec<String> }`.

**Order in `countersign_waiting_move_impl`** (pinned by a source guard in `act_tests.rs`, as 5a pins
`move_note`'s): (1) the mock check; (2) the move is pending now (`NOT_WAITING` otherwise); (3)
`drawn_detail`'s test is `Ok` (its sentence otherwise) — before the key is asked for; (4) `signer_for_act`;
(5) `countersign_move`. Decline: (1), (2), (4), `withdraw_move`. The outcome is worded from the state after the
act: `read_move` plus `cairn_reattribution_statement(events[0]).chart` — `to` → `COUNTERSIGNED`; still `from`
→ `COUNTERSIGNED_WAITS` with the floor's reasons; a commit with no answer (#814) → `NOT_KNOWN_*`.

- [ ] **Step 1: failing pure tests** for the outcome functions (each sentence; an unknown commit is never
  "not countersigned"; a refusal is the floor's words, prefixed by nothing the floor did not say).
- [ ] **Step 2: failing DB tests** (Review Focus 1, 2, 3, 5): countersign by a granted member moves the note
  (it lists on `to`); countersign by the mover → the floor's own sentence; decline by the mover and by a
  countersigner → withdrawn; a member without the right → the floor's standing sentence; countersign after a
  peer's withdraw → `NOT_WAITING`; an addendum signed after the detail was drawn → `CHANGED` with **no** key
  asked (assert the session key was not touched); the commit-unknown path through the test seam 5a used for
  #814 (`grep -n 814 src/reattribution/*tests*`).
- [ ] **Step 3: run, see them fail; implement; run green.**
- [ ] **Step 4: commit** `feat(#1301): Countersign and Decline from the tray, with the strip's signature`.

### Task 6 — the webview

**Files:**
- Create: `cairn-gui/cairn-gui-tauri/src-ui/countersign_tray.js` (classic script, loaded after `worklist.js`
  and before `funnel.js`; header in `worklist.js`'s style: what it decides, what Rust words, load order).
- Create: `cairn-gui/cairn-gui-tauri/src/countersign_tray_webview_tests.rs`.
- Modify: `src-ui/index.html` (below the duplicate tray: `<p id="countersign-tray-status" hidden>`, `<details
  id="countersign-tray" hidden>` with `<summary id="countersign-tray-summary">`, `<p
  id="countersign-tray-error" role="status" hidden>`, `<ol id="countersign-tray-list" aria-label="Moves waiting
  for a second signature">`, `<p id="countersign-tray-outcome" role="status" hidden>`; the script tag).
- Modify: `src-ui/worklist.js` (`refreshTray` also calls `refreshCountersignTray()`; one line and its
  comment).

**Behaviour:** the same revision counters and empty-on-read-start as `worklist.js` (#752). A row is a
`<details>`: its summary the kind, the mover, the filed time, a tier-3 mark; opening it draws the two chart
lines (each with **Open**, which calls `openChart` with that id), the reason after a `Why:` label, the dose
sentence when present, then calls `countersign_move_detail` and draws the parts in a box (each part's `when`,
`byline`, `text` in its own element) and either **Countersign** + **Decline** or the `blocked` sentence +
**Decline**. A press joins `actsInFlight`, takes `signerCredential()`, clears the strip as `superuserAct` does
(`clearSigner(true)`: a clinical act), shows the report in `countersign-tray-outcome` (text, then each reason
its own line), then re-reads the count and the list.

- [ ] **Step 1: failing webview tests**: no `innerHTML` in the script; a row's buttons absent until opened;
  `can_countersign: false` shows the blocked sentence and only Decline; a reason holding a newline,
  `<b>markup</b>` and 4 000 characters is one text node in its own element (Review Focus 4); every drawn element
  is **visible** (computed `display`, no hidden ancestor), not merely present; the outcome stays above a list
  re-read; Open calls `open_chart` with the row's chart id.
- [ ] **Step 2: run, see them fail; implement; run green**, plus `command_registry_tests`.
- [ ] **Step 3: commit** `feat(#1301): the countersigner's tray at the front door`.

### Task 7 — docs, issues, gates

**Files:**
- Create: `docs/spec/decisions/0124-the-countersigners-tray.md`; add it to `docs/spec/decisions/README.md` and
  `mkdocs.yml`'s nav; `docs/spec/index.md` to v0.126; a sentence in `docs/spec/identity.md` §5.5.
- Modify: `docs/developers/durable-rules.md` (a slice 5b-1 block: drawn from bodies never twins, with its
  tempting wrong fix "read `event_clear.twin`, it covers every type"; Countersign re-checks in the command; the
  open-addition sentence's two homes; each with its pin).
- Modify: `cairn-gui/cairn-gui-tauri/results/RUNBOOK.md` (§44: tray → signed countersign ≤ 15 s with the
  strip holding the countersigner's ID; a decline; a medication move's dose line and its Decline-only row; the
  toggle; VoiceOver and keyboard over the tray) and `TEMPLATE.md`.
- Modify: `docs/HANDOVER.md`, `docs/ROADMAP.md` (5b-1 built; ⇒ NEXT 5b-2, then 5c, then 6), the design doc's
  Status line.

- [ ] **Step 1: fact-check ADR-0124 sentence by sentence against the SQL and Rust** before any review reads it.
- [ ] **Step 2: issues.** File 5b-2's tracking issue (#1295, #1270, the declined-move mark, the floor raise) and
  a "decline carries no reason" issue if the maintainer wants one; comment the residue on #1301. Run
  `scripts/check_closing_keywords.py` on every commit message and the PR body **before** committing.
- [ ] **Step 3: the gates, in CI's order, after the last edit:** `cargo fmt --check`, clippy, `cargo doc`
  (`RUSTDOCFLAGS=-D warnings`), the docs build, `cargo deny`, the root DB suites this slice touched plus
  `scripts/run-db-gated-tests.sh` detached in a worktree at the branch head, and the GUI tree's gate with its DB
  tests (#905: CI does not run them).
- [ ] **Step 4: whole-branch review** asked to trace one question through every layer: *can a countersigner
  sign something other than what the tray drew, and can the tray draw anything a peer could forge?* Fix what it
  finds, or file it.
- [ ] **Step 5: commit, push, mark PR #1304 ready.**

## Paper-parity benchmark (§1.2)

- **Paper counterpart:** a records officer handed a refiling slip checks the sheet against the two folder
  labels and initials the slip, or hands it back.
- **Steps:** paper N = 2 (compare, initial) → architecture M = 1 (one signed countersign or withdraw event) →
  window K = 2 (open the row, press with the strip signed). M ≤ N.
- **Time + cognitive load:** ≤ 15 s from opening the tray to a signed countersign, the strip already holding
  the countersigner's ID; nothing to type. Measured by RUNBOOK §44, which this slice writes and a human runs.
  Outside the budget is a finding to file, never a budget to change.
