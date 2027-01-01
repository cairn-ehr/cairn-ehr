# Reattribution slice 5c-2 (the move sheet) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** one sheet moves everything a clinician entered on the wrong chart (notes, allergies and medications) to the
right one, with one signature, all of it or none.

**Architecture:** one new read in the database (`db/099`) says which whole statements on a record hold something of a
person's from the last 24 h, and why each can or cannot move. The window draws it as a sheet in the panes' own words
and ticks the entries of one opening of the chart. One press signs every ticked statement in one transaction through
the door that exists. Nothing about the door, the wire or an event type changes.

**Tech Stack:** PostgreSQL 18 (SQL / PL/pgSQL), Rust (`cairn-node`, the Tauri 2 window), plain JavaScript (no npm).

**Spec:** [`2026-12-02-reattribution-slice-5-window-design.md`](../specs/2026-12-02-reattribution-slice-5-window-design.md),
section "5c-2: the move sheet" (approved 2026-12-31), facts L1–L15, and "Not guaranteed (5c-1 and 5c-2)". Issue #1302.

## Global Constraints

- **No door, event type or wire shape changes.** `db/099` adds reads only: generation 99, window floor 99, `REVOKE`
  from `cairn_agent`, every `GRANT` last in the transaction (#1074).
- Nothing is preselected: no destination, no answer to a dose question. No confirmation dialog anywhere.
- The key is asked for only after every check on the request has passed.
- A peer's text (an entry's words, a name, a floor reason) is set with `textContent` in an element of its own, never
  joined into a window sentence and never parsed.
- No chart id, and nothing about another chart's statement, reaches the page.
- A commit with no answer is *NOT known* for the whole set (#814), never "not moved".
- Every source file stays under 500 lines (or does not grow past where it is now).
- Every new command is registered in `main.rs` and invoked by the page.

## Review Focus

1. **The sheet is opened a second time after a move** ("I forgot one"). Expected: an earlier, correct note is never
   ticked in place of what has left. Pinned in Task 1 (`gone`) and Task 4.
2. **The workstation slept or its clock was set** between opening the chart and pressing. Expected: the sheet lists
   the entries but ticks none of them by time. Pinned in Tasks 3 and 4.
3. **The record has a linked chart.** Entries on both move in one press, each from its own chart; while a link is
   doubted only the open chart's are listed. Pinned in Tasks 2 and 4.
4. **The mover started AND stopped a medicine on the wrong chart.** It is one line, theirs, and is named though it is
   not a current medicine. Pinned in Task 4.
5. **The chart is closed, or another is opened, while the sheet stands.** Expected: the sheet goes with the chart; a
   late answer draws nothing. Pinned in Task 6.

## Paper-parity benchmark (§1.2)

- **Paper counterpart:** taking one's sheets out of the wrong folder, putting them in the right one, and leaving a
  signed line where they were.
- **Steps:** paper N = 3 (take out, file, sign the line), however many sheets → architecture M = 1 (one signature; each
  statement is its own signed event, which costs no act) → window K = 1 (*Wrong chart?*: pick, sign, press). Each dose
  recorded as given adds one answer, which paper needs too.
- **Time + cognitive load:** ≤ 15 s from pressing *Wrong chart?* to three entries moved, with the destination in the
  list and no typing but the passphrase. RUNBOOK §48, run by a human.

## Calls made while planning (for the maintainer to check; ADR-0127 records them)

1. **The sheet never falls back to an earlier opening.** The opening ticked is the latest that holds *any* entry the
   person began, including one that cannot move and one already moved away. When nothing in it can move, nothing is
   ticked. Otherwise a second press of *Wrong chart?* would tick the correct note written earlier.
2. **A note belongs to the opening it was started in,** not the one it was signed in. Everything else belongs to the
   opening it was recorded in.
3. **The 24 h is the floor's own constant,** read inside the function, so the window cannot ask about a longer time.
   The person is named by staff id, so a key they have since replaced still counts as theirs.
4. **Opening times are measured, not read from a clock.** The window keeps when each opening began and ended on its
   own steady clock and converts when the sheet is read. If the workstation slept or its clock was set since, those
   times are not trusted and nothing is ticked by them.
5. **The sheet stands in the page, over the tabs, not in a dialog,** because the passphrase is typed in the signer
   strip, which a dialog would make unreachable.
6. **An entry on a chart this window cannot name in the panes' words** (a stopped medicine, a struck allergy) is
   named by what it is and when, never left out.
7. **Two sheets moving between the same linked charts at the same moment** can make the database stop one of them.
   Nothing of that one is filed, and it says so.

## File structure

| File | Responsibility |
|---|---|
| `db/099_reattribution_sheet.sql` (new) | the read: which statements, whose, movable or why not |
| `crates/cairn-node/src/reattribution_sheet.rs` (new) | asks it; typed, strict parse |
| `crates/cairn-node/src/reattribution_set.rs` (new) | signs and submits a set of moves in one transaction |
| `crates/cairn-node/tests/reattribution_sheet.rs`, `reattribution_sheet_more.rs`, `reattribution_set.rs` (new) | their database tests |
| `cairn-gui/cairn-gui-tauri/src/openings.rs` (new) | when a chart was open at this terminal; conversion to the node's clock |
| `…/src/reattribution/sheet.rs` (new) | the command that reads the sheet |
| `…/src/reattribution/sheet_view.rs`, `sheet_words.rs` (new) | pure: groups, ticks, wording |
| `…/src/reattribution/move_entries.rs` (from `move_note.rs`) | the press |
| `…/src/reattribution/after_move.rs` (new) | the medicine check on the right chart |
| `…/src-ui/move_sheet.js` (from `notes_move.js`), `move_sheet_to.js` (new) | the sheet; its destination and outcome |
| `cairn-gui-tab-medications/src/row_view.rs` | rows name their threads |
| `…/src/record_status/` and `src-ui/record_status.js` | the tag and *Go to* on medication rows |

---

### Task 1: the read (`db/099`) and its typed form

**Files:** create `db/099_reattribution_sheet.sql`, `crates/cairn-node/src/reattribution_sheet.rs`,
`crates/cairn-node/tests/reattribution_sheet.rs`, `…/reattribution_sheet_more.rs`; modify `crates/cairn-node/src/{db.rs,lib.rs}`,
`crates/cairn-event/src/schema_generation.rs`, `db/window_door_surface.txt`, `crates/cairn-node/tests/event_chart_readers.rs`.

**Interfaces — produces:**

```sql
cairn_reattribution_sheet(p_charts uuid[], p_staff text, p_node text, p_named uuid) RETURNS jsonb
-- { now, unread, gone: [time], statements: [ { chart, named, whole, placed_at, threads: [uuid], cannot, doses: [..],
--   events: [ { id, type, at, fresh, begins, adds, wrote, signed, others: [name|null] } ] } ] }
```

```rust
pub struct Sheet { pub now: DateTime<Utc>, pub unread: i64, pub gone: Vec<DateTime<Utc>>, pub statements: Vec<Statement> }
pub struct Statement { pub chart: Uuid, pub named: bool, pub whole: bool, pub placed_at: DateTime<Utc>,
    pub threads: Vec<Uuid>, pub cannot: Option<Cannot>, pub doses: Vec<Uuid>, pub events: Vec<Held> }
pub struct Held { pub id: Uuid, pub event_type: String, pub at: DateTime<Utc>, pub fresh: bool, pub begins: bool,
    pub adds: bool, pub wrote: bool, pub signed: bool, pub others: Vec<Option<String>> }
pub enum Cannot { Waiting, Uncounted, Reconciled, Adding, Unreadable }
impl Statement { pub fn begun_by_them(&self) -> bool }   // whole, and every `begins` event is wrote && fresh
pub async fn sheet(tx, charts: &ChartSet, staff: Option<&str>, node_origin: &str, named: Option<Uuid>) -> anyhow::Result<Sheet>
```

Rules the SQL fixes, each with a test:

- **Candidates:** note, note-signature, allergy (four types) and medication events (all but reconciliation and
  separation) that the person wrote or signed, recorded within `cairn_reattribution_window_ms()`, with
  `event_log.node_origin = p_node`, reading now on a chart of `p_charts`; plus `p_named` (an event id, or a medication
  thread resolved through `medication_statement`) whoever made it, if it reads on one of `p_charts`.
- **wrote** = a contributor `authored` or `drafted` whose key is that person's. **signed** = any other contributor of
  theirs but `recorded`, or the signer key. **others** = the distinct names of every other contributor but `recorded`.
- **begins** = a note that adds to nothing; an allergy entry that corrects nothing; a "none known"; a medication entry
  with no row in `medication_restore`. **adds** = a note that adds to another.
- **whole** = the beginning is held and real: at least one `begins`; every target an allergy entry corrects is in the
  statement; every thread of a medication line has its entry in the statement.
- **placed_at** = the note root's `recording_started`, else the earliest `begins` (else the earliest event) recorded.
- **cannot**, first that holds: an empty `cairn_statement_of` → `unreadable`; a pending move names it → `waiting`; an
  uncounted arrival holds it → `uncounted`; `cairn_reattribution_medication_refusal` with the dose statement the line
  would carry → `reconciled`; `cairn_reattribution_open_addition_refusal` → `adding`.
- **gone** = when each event they wrote in the window on these charts was placed, if it now reads elsewhere. Times only.
- **unread** = `cairn_allergy_unreadable_count(p_charts)` plus the sealed medication events without custody.

- [ ] Write `reattribution_sheet.rs` tests: a note, an allergy with its correction and a whole medication line each come
  back once, begun by them; a nurse's medicine the mover stopped is not begun by them, nor is one whose beginning has no
  custody; a nurse's note the mover signed is not theirs, their own timer-committed note is; an entry older than 24 h
  and one made at another node are not `fresh`; a chart not asked for is never answered; `cairn_agent` is refused and
  `cairn_window` is not.
- [ ] Write `reattribution_sheet_more.rs` tests: each `cannot`; standing and struck doses; `named` by event and by
  thread, somebody else's, and on another chart (nothing); `gone` after a move, with no id; `placed_at` of a note;
  `unread`; a malformed `contributors` from a peer raises nothing.
- [ ] Run both: they fail (the function does not exist).
- [ ] Write the SQL, the Rust read and the registrations; run until green; mutate `fresh` and `whole` once each and see
  the named test fail.
- [ ] Run the root guards `window_door_surface`, `event_chart_readers`, `schema_generation*`; commit.

### Task 2: a set of moves in one transaction

**Files:** create `crates/cairn-node/src/reattribution_set.rs`, `crates/cairn-node/tests/reattribution_set.rs`.

**Interfaces — produces:**

```rust
pub struct SetEntry { pub events: Vec<Uuid>, pub dose_received_by: Option<DoseReceivedBy> }   // as it was drawn
pub struct SetMoved { pub move_id: Uuid, pub needs: u8, pub reasons: Vec<String> }            // in the order given
pub struct SetFailure { pub entry: Option<usize>, pub why: Why }  pub enum Why { Changed, Refused(anyhow::Error) }
pub async fn set_changed(c, charts: &ChartSet, entries: &[SetEntry]) -> anyhow::Result<Option<usize>>
pub async fn move_set(client, mover, node_origin, charts: &ChartSet, to: Uuid, reason: &str, entries: &[SetEntry])
    -> Result<Vec<SetMoved>, SetFailure>
```

`move_set` reads each statement again inside its transaction (`cairn_reattribution_statement`), refuses `Changed` when
the chart is not one of `charts` or the set differs from `events`, then calls `submit_move` in order of the `from`
chart. It commits once; a commit with no answer is marked with `commit_failure`.

- [ ] Tests: three kinds move together and each has its overlay rows; the third refused by the floor leaves all three
  where they were and `entry` is its index; a statement that grew since it was drawn is `Changed` and files nothing;
  entries on two linked charts move each from its own chart; one that needs a countersignature waits while the others
  move; results come back in the order given.
- [ ] Red, implement, green, mutate (commit per entry instead of once: the second test must fail), commit.

### Task 3: when this chart was open

**Files:** create `cairn-gui/cairn-gui-tauri/src/openings.rs`; modify `whos_here.rs`, `funnel/commands.rs`.

**Interfaces — produces:**

```rust
pub struct Opening { pub chart: Uuid, pub from: Now, pub to: Option<Now> }
pub struct Openings(Vec<Opening>)             // open(chart, now), close(now), clear(), of(chart) -> Vec<Opening>
pub struct Span { pub from: DateTime<Utc>, pub to: Option<DateTime<Utc>> }
pub fn on_the_nodes_clock(o: &Opening, read_at: Now, node_now: DateTime<Utc>) -> Option<Span>  // None: not trusted
```

`Here` holds an `Openings` beside its `sitting`, cleared wherever the sitting is. `Here::opened(chart, at)` keeps its
signature; `Here::opened_at(chart, at, now)` carries the steady clock and the old form calls it with `Now::read()`.

- [ ] Tests: opening a chart ends the one before; closing ends it; naming another person clears them, a first naming
  does not; conversion with the node's clock an hour away from this machine's; a sleep or a clock step since the
  opening gives `None`.
- [ ] Red, implement, green, commit.

### Task 4: the sheet

**Files:** create `reattribution/{sheet.rs,sheet_view.rs,sheet_words.rs}` with `sheet_view_tests.rs`, `sheet_db_tests.rs`;
modify `reattribution/mod.rs`, `main.rs`, `cairn-gui-tab-medications/src/row_view.rs` (`threads: Vec<String>`).

**Interfaces — produces:** command `move_sheet(patientId, entry: Option<String>) -> SheetView`.

```rust
pub struct SheetView { pub heading: &'static str, pub groups: Vec<GroupView>, pub stays: Vec<StayView>,
    pub unsigned: Vec<Said>, pub unread: Option<&'static str>, pub nobody: Option<&'static str>, pub untimed: Option<&'static str> }
pub struct GroupView { pub heading: String, pub tick_these: bool, pub entries: Vec<EntryView> }
pub struct EntryView { pub key: String, pub events: Vec<String>, pub head: String, pub lines: Vec<String>,
    pub also: Vec<Said>, pub doses: Option<DoseView>, pub ticked: bool, pub go_to: String }
pub struct StayView { pub head: String, pub lines: Vec<String>, pub why: String, pub go_to: String }
pub struct Said { pub before: String, pub text: String }        // a window's words, then a peer's
pub struct DoseView { pub question: String, pub given: Vec<Said>, pub answers: Vec<AnswerView> }
pub struct AnswerView { pub value: &'static str, pub label: &'static str, pub remedy: Option<String> }
pub fn sheet_view(read: &SheetRead, tz: &Tz) -> SheetView        // pure
```

Fixed words: the headings *Entered by NAME when this chart was open from HH:MM*, *Entered by NAME at other times in the
last 24 hours*; *Stays on this chart: put right here*; *Anything you changed under Identity stays too.*; *Not signed yet,
so it stays here. Sign it first and it can move too.*; the three answers *the patient on the other chart*, *this
patient*, *not known*.

- [ ] Pure tests: one opening is ticked, the latest that holds any; the correct earlier note is not; reopening to put it
  right ticks the same; `gone` or a waiting entry in the latest opening ticks nothing earlier; a forgotten chart and an
  untrusted opening give one unticked group; a `named` entry is ticked whoever began it and the others are not; what
  stays says what they did and why; each `cannot` has its sentence and is never ticked; two current allergy lines under
  one tick; a medicine started and stopped by the mover is named; a dose question has no answer chosen; an answer other
  than *the other chart* carries the floor's remedy; nobody named.
- [ ] Database tests as `cairn_window` over `world()`: the sheet of a real note, allergy and line, in the panes' words;
  a nurse's medicine the mover stopped; a doubted link; an unsigned note and medication line; a slow read is an error
  and the connection survives.
- [ ] Red, implement, green, commit.

### Task 5: the press and the check after it

**Files:** `git mv` `move_note*.rs` → `move_entries*.rs`; create `after_move.rs`; modify every user of `move_note_impl`.

**Interfaces — produces:** command `move_entries(patientId, to, reason, entries: [{events, doseReceivedBy}], credential)`.

```rust
pub struct SetReport { pub text: String, pub moved: bool, pub waits: Vec<WaitView>, pub check: Option<CheckView>,
    pub behind_the_record: Option<Recorded> }
pub struct WaitView { pub entry: usize, pub reasons: Vec<String> }
pub struct MoveRefused { #[serde(flatten)] pub error: ErrorView, pub entry: Option<usize> }
pub struct CheckView { pub lead: String, pub found: Vec<Said>, pub notes: Vec<String> }
```

Order (pinned by a source guard, as `the_order_of_steps` is today): chart on screen → fixture → readable request,
reason, at least one entry, every dose answered → destination shown, registered, not this record's → `set_changed` →
key → `move_set` → the check, in its own snapshot with a 4 s limit, whose failure is a sentence and never an error.
Words: *Moved 3 entries.*; *Moved 2 entries. 1 waits for a second person's signature:*; *Not moved: …*.

- [ ] Port the existing tests to one-entry sets; add: three kinds with one signature as `cairn_window`; a changed entry
  refused before a wrong passphrase is looked at; a floor refusal names its entry and files none; the line with a
  nurse's dose waits while the rest move; the check both ways, when it cannot be made, and when an allergy of the set
  still waits.
- [ ] Red, implement, green, commit.

### Task 6: the page

**Files:** `git mv notes_move.js move_sheet.js`; create `move_sheet_to.js`; modify `index.html`, `style.css`, `notes.js`,
`notes_compound.js`, `allergy_overlays.js`, `allergies.js`, `main.js`, `record_status.js`; `record_status/{mod,view}.rs`;
`git mv notes_move_webview_tests.rs move_sheet_webview_tests.rs`.

- *Wrong chart?* beside the patient's name; *Move to the correct patient* on notes, live and de-labelled allergy lines,
  "none known" statements and medication rows; none on a line of a doubted chart.
- When nobody has been asked, *who's here* asks first.
- The sheet is a region over the tab panels. **Sign and move N** is down until a destination is picked, something is
  ticked and every dose question of a ticked line is answered *the patient on the other chart*. Escape and Cancel close
  it and give the focus back. Nothing else can be signed while it is in flight.
- After a refusal because an entry changed, the sheet is read again and says which one, keeping the destination.
- Medication rows carry the 5c-1 tag and answer *Go to*.

- [ ] Port the webview guards; add one per rule above; red, implement, green.
- [ ] Walk it headlessly in Chromium and WebKit, by computed visibility: test group 8 of the design, and Review Focus 5.
- [ ] Commit.

### Task 7: documents, review, gates

- [ ] ADR-0127 (checked sentence by sentence against the SQL), spec v0.129 (`index.md`, `identity.md` §5.5, ADR README,
  `mkdocs.yml`), RUNBOOK §48 and its TEMPLATE, a durable-rules block, HANDOVER, ROADMAP.
- [ ] A fresh whole-branch review; fix or file every finding.
- [ ] Every gate CI runs, after the last edit, in both workspaces; push; PR to `main` linked to #1302.
