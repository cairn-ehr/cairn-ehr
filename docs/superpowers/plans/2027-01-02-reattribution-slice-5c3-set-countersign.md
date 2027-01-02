# Reattribution slice 5c-3 (one countersignature for the set) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** the front door's tray lists waiting moves as groups, a medication line can be read there, and one press
countersigns (or declines) every ticked entry of a group, all of them or none.

**Architecture:** the window groups the node's waiting list by mover, *From*, *To* and basis. Opening a group reads
every entry in one snapshot and gives each its words. The press sends those words back; they are compared before the
key is asked for, and then one transaction files a follow-up per move. No database function, grant, table or wire
shape changes.

**Tech Stack:** Rust (`cairn-node`, the Tauri 2 window), plain JavaScript (no npm), PostgreSQL 18 (two comments only).

**Spec:** [`2026-12-02-reattribution-slice-5-window-design.md`](../specs/2026-12-02-reattribution-slice-5-window-design.md),
section "Design — 5c-3" (approved 2027-01-02), facts M1–M14, and "Not guaranteed (5c-3)". Issue #1302.

## Global Constraints

- **No database function, grant or table changes.** Generation and window floor stay 99. Two comments are corrected
  (Task 1).
- Every verdict the window can judge is said before the key is asked for. No confirmation dialog anywhere.
- All the ticked entries are filed, or none is. A commit with no answer is *NOT known* for the whole set (#814).
- A peer's text (an entry's words, a name, a reason) is set with `textContent` in an element of its own, never
  joined into a window sentence and never parsed. A floor refusal is this node's own sentence: it follows its lead
  in one text, as `led` does everywhere (ruling R5, made while building).
- No chart id is added to the light's payload.
- Every sentence is Rust's; the page words only its labels and button counts.
- Every source file stays under 500 lines. Every new command is registered in `main.rs` and invoked by the page.
- **Commands change hands in Task 7 only.** `command_registry_tests.rs` fails a command that is registered and not
  called by the page, or called and not registered, and the window is a binary crate, so an uncalled `pub fn` is a
  dead-code warning. So Tasks 4 and 5 write the new `_impl` functions and their `#[tauri::command]` forwarders
  under `#[allow(dead_code)] // registered with the page in Task 7`, register nothing, and keep the three old
  commands working as thin calls into the new code. Task 7 registers the new ones and deletes the old ones, their
  shims and every such `allow`.
- Pinned counts: a new `LocalDbFault`-wrapped read adds one to `db_errors_stay_legible.rs`'s per-file count; a new
  `pub fn` in `tests/common/mod.rs` is added to `identity_scaffolding_shared.rs`. New files under `cairn-gui/*/src`
  are read by the ROOT source guards: run those too.

## Review Focus

1. **Midnight passes between opening a group and the press.** A time worded *today 14:02* is worded differently
   then. Expected: the press is refused as not what was shown, and the group is read again. Pinned in Task 4.
2. **A group with many medication lines reads slowly.** Expected: the group says it could not be read, the connection
   survives, and each entry's own Decline still works. Pinned in Tasks 4 and 5.
3. **The page sends moves of two groups, or one move twice.** Expected: refused before the key; a repeated id is
   filed once at most. Pinned in Task 5.
4. **An entry whose events this node does not hold** sits in a group. Expected: it is counted in the summary, has
   no tick box and keeps its own Decline. Pinned in Tasks 2 and 4.
5. **The light's button is pressed after the move was settled elsewhere.** Expected: the chart leaves, and the
   front door says the move no longer waits. Pinned in Task 7.

## Paper-parity benchmark (§1.2)

- **Paper counterpart:** the records officer handed a bundle of misfiled sheets with one refiling slip reads each
  sheet against both folder labels and initials the slip once.
- **Steps:** paper N = 2, however many sheets (read them, initial the slip) → architecture M = 1 (one signature; each
  countersign is its own signed event, which costs no act) → window K = 2 (open the group, **Countersign N**).
- **Time + cognitive load:** ≤ 30 s from the front door to three entries countersigned, one of them a medication
  line, reading included and the passphrase typed once. ≤ 5 s from the light's button to the group open with focus
  on it. RUNBOOK §49, run by a human, with VoiceOver and plain Tab.

## Calls made while planning (for the maintainer to check; ADR-0128 records them)

1. **What was shown goes back as the words themselves,** not a digest: the JSON text of what the entry drew. No
   hashing dependency, and a difference can be read in a debugger. It costs a few kilobytes per press.
2. **The reasons for particular care are drawn from the group's read,** in the entries' snapshot, and no longer
   from the list. A group whose read fails shows the mark alone.
3. **The commands.** `countersign_group_detail`, `countersign_waiting_moves` and `decline_waiting_moves` are new.
   `decline_waiting_move` stays, for an entry's own Decline, and gains the check for a move in effect.
   `countersign_move_detail` and `countersign_waiting_move` go: a group of one is a set of one.
4. **The press checks that its moves are one group.** A page that sent moves of two groups would otherwise sign
   under one group's reasons for care.
5. **"Two waiting moves name the same entry" is judged over the whole waiting list,** not only inside the group: a
   duplicate filed by another mover stops the set just the same.
6. **A set of one keeps today's sentences and today's unprefixed refusal.** The leads below are for two or more.
7. **Sentences the design left open** are fixed in Tasks 4 and 5 and listed there under *Fixed words*.

## File structure

| File | Responsibility |
|---|---|
| `crates/cairn-node/src/reattribution_followup_set.rs` (new) | follow-ups of one kind for several moves, one transaction |
| `crates/cairn-node/src/reattribution_exception_marks.rs` | `exception_marks_of`: the marks of exactly the charts given |
| `crates/cairn-node/tests/reattribution_followup_set.rs` (new) | its database tests |
| `db/093_reattribution_countersign.sql`, `db/094_reattribution_doors.sql` | two lock comments corrected |
| `…/src/countersign_tray/group.rs` (new) | pure: the groups, a group's summary, which moves share an entry |
| `…/src/countersign_tray/medication.rs` (new) | pure: may a medication line be countersigned, and how it is drawn |
| `…/src/countersign_tray/group_detail.rs` (new, from `detail.rs`) | the group's one snapshot; command `countersign_group_detail` |
| `…/src/countersign_tray/detail.rs` | stays: pure drawing of a note and an allergy line |
| `…/src/countersign_tray/decline.rs` (new) | is a move in effect; may it be declined; the front door's sentences |
| `…/src/countersign_tray/act.rs`, `outcome.rs` (new) | the presses; pure wording of what a set did |
| `…/src/reattribution/{sheet_words,sheet_view,withdraw,after_move}.rs` | made callable from the tray |
| `…/src/record_status/view.rs`, `src-ui/record_status.js` | the button *Show it at the front door* |
| `…/src-ui/countersign_tray.js`, `countersign_group.js` (new), `leave_chart.js` | the page |

(`…` is `cairn-gui/cairn-gui-tauri`.)

---

### Task 1: several follow-ups in one transaction, and marks of exact charts

**Files:** create `crates/cairn-node/src/reattribution_followup_set.rs`, `crates/cairn-node/tests/reattribution_followup_set.rs`;
modify `crates/cairn-node/src/{lib.rs,reattribution_exception_marks.rs}`, `db/093_reattribution_countersign.sql`
(near line 400 and its cycle list), `db/094_reattribution_doors.sql` (section 2, *LOCKS*).

**Interfaces — produces:**

```rust
pub enum FollowUpSetFailure {
    Refused(usize, anyhow::Error),   // the floor refused the move at this index of `moves` (P0001)
    Failed(anyhow::Error),           // names no move; carries the unknown-commit marker when the commit got no answer
}
pub async fn follow_up_set(client: &mut tokio_postgres::Client, signer: &Reviewer<'_>, node_origin: &str,
    kind: FollowUp, moves: &[Uuid]) -> Result<Vec<Uuid>, FollowUpSetFailure>   // follow-up ids, in the order given

pub async fn exception_marks_of(client: &(impl GenericClient + Sync), charts: &[Uuid])
    -> anyhow::Result<Vec<ExceptionMark>>    // `exception_marks` becomes a call to this with the record's charts
```

`follow_up_set` calls `submit_followup` once per move in ascending order of move id, commits once, and refuses an
empty or repeating list as `Failed`. A refusal is `Refused` only when `floor_refusal_message` knows it, as
`reattribution_set.rs` does.

The comments say what is now true: a set holds both charts' locks while it asks for the next move's lock; this opens
no pair of transactions beyond cycle (iii), because every local follow-up waits at the clock row first; the database
stops one side (40P01) and nothing is filed.

- [ ] Tests: three waiting moves are countersigned and each statement reads on *To*; of three, one whose statement
  grew is refused, `Refused(i, _)` names its index in the order GIVEN, none is countersigned and all three still
  wait; three withdraws, all or none; a repeated id files nothing; `exception_marks_of(&[to])` marks a move in
  effect uncounted that `exception_marks_of(&[from, to])` does not (M8).
- [ ] Run: red (no such function).
- [ ] Implement; green. Mutate once (commit after each move): the second test must fail.
- [ ] Correct the two comments. Run the DB-free root guards, then commit.

### Task 2: groups in the list

**Files:** create `…/src/countersign_tray/group.rs`, `group_tests.rs`; modify `countersign_tray/{mod.rs,view.rs,view_tests.rs,tests.rs}`.

**Interfaces — produces:**

```rust
pub fn grouped(moves: &[PendingMove]) -> Vec<Vec<&PendingMove>>   // key: (mover_key, from, to, basis); a group
                                                                  // stands where its first move stood
pub fn same_group(moves: &[&PendingMove]) -> bool
pub fn shares_an_entry(m: &PendingMove, all: &[PendingMove]) -> bool   // another waiting move names one of its events
pub struct GroupView { pub key: String /* its first move's id */, pub summary: String, pub single: bool,
    pub care_mark: Option<&'static str>, pub basis: String, pub from: ChartLineView, pub to: ChartLineView,
    pub reason: Option<String> /* when every entry gives the same */, pub moves: Vec<GroupMoveView> }
pub struct GroupMoveView { pub move_id: String, pub kind_words: String, pub filed: String,
    pub reason: Option<String> /* when the group's is None */, pub dose: Option<String> }
pub struct CountersignListView { pub error: Option<String>, pub groups: Vec<GroupView> }   // `rows` goes
```

Fixed words: a group of one keeps today's summary, *KIND · moved by A · recorded here WHEN*. A group of more reads
*N entries · moved by A · recorded here WHEN*, with *from* before the earliest time when the times differ. The
tray's count stays the number of waiting moves. `TrayRead.care` and the list's Tier-3 reasons read go (Task 4 reads
them).

- [ ] Pure tests: two movers, two destinations and two bases each give separate groups; Tier 3 first is kept; the
  summary for one, for three at one time, for three at different times; `reason` once when all agree, else per move;
  a move whose events are not held is counted and worded *A record*; `shares_an_entry` across two movers.
- [ ] Red, implement, green (port `view_tests.rs` and `tests.rs` to groups), commit.

### Task 3: a medication line's words and its verdict

**Files:** create `…/src/countersign_tray/medication.rs`, `medication_tests.rs`; modify
`…/src/reattribution/{sheet_words.rs,sheet_view.rs}`.

**Interfaces — produces:**

```rust
// sheet_words.rs (moved out of sheet_view.rs, which then calls them: one wording for mover and countersigner)
pub(crate) fn medication_words(threads: &[Uuid], rows: &[MedListRowView]) -> Vec<String>   // "{primary}, {dose_cell}{state}"
pub(crate) fn said_at(e: &Held) -> DateTime<Utc>
pub(crate) fn known(e: &Held) -> bool          // false exactly when `what(e)` is "another entry"

// medication.rs — pure
pub const NAMED_LEAD: &str = "In this move, named here and not shown in full:";
pub const NOBODY_NAMED: &str = "nobody this node can name";
pub fn medication_verdict(move_events: &[Uuid], statement_now: &[Uuid], line: Option<&Statement>,
    rows: &[MedListRowView], all_held_readable: bool) -> Result<(), &'static str>
pub fn medication_drawing<Tz: TimeZone>(line: &Statement, rows: &[MedListRowView], tz: &Tz, today: NaiveDate)
    -> (Vec<DrawnPart>, Vec<String>)           // the rows' words; then one line per event named
```

The verdict, first failure wins: not all held and openable → `NOT_READABLE`; the statement now is not the move's set
→ `CHANGED`; `line` is `None`, or no row stands for its threads, or an event is not `known` → `NOT_SHOWN`; a row
that stands for it carries a thread outside `line.threads` → `cannot_words(Cannot::Reconciled)`.

A named line is *WHAT, recorded here WHEN, WHO*; a dose recorded as given is *WHAT WHEN-GIVEN, WHO*. WHO is the
names in `others` joined with *and* (`mover_words` for one the node cannot name), or `NOBODY_NAMED` when there are
none. The stop a given dose signed (`completed_by_a_dose`) has no line.

- [ ] Pure tests: design test group 5, each case one test; `sheet_view`'s existing tests stay green unchanged.
- [ ] Red, implement, green, commit.

### Task 4: the group's read

**Files:** create `…/src/countersign_tray/group_detail.rs`, `group_detail_tests.rs`, `group_detail_db_tests.rs`,
`decline.rs` (its read half); modify `countersign_tray/{mod.rs,detail.rs,view.rs}`, `main.rs`; `git mv` the
database tests of `detail_db_tests.rs` that read a move into the new file.

**Interfaces — consumes:** Tasks 1–3. **Produces:**

```rust
pub struct GroupDetailView { pub care: Vec<String>, pub entries: Vec<EntryDetailView> }
pub struct EntryDetailView { pub move_id: String, pub parts: Vec<DrawnPart>, pub named_lead: Option<&'static str>,
    pub named: Vec<String>, pub blocked: Option<String>, pub can_countersign: bool, pub shown: String }
pub(super) struct EntryDrawn { pub m: PendingMove, pub kind: StatementKind, pub parts: Vec<DrawnPart>,
    pub named: Vec<String>, pub verdict: Result<(), &'static str>, pub in_effect: bool }
pub(super) struct GroupDrawn { pub care: Vec<String>, pub entries: Vec<EntryDrawn> }   // the waiting ones, in the order asked
pub(super) fn shown(e: &EntryDrawn) -> String            // pure: JSON of parts, named, dose words and blocked
pub(super) async fn drawn_group(state: &AppState, moves: &[Uuid]) -> Result<GroupDrawn, ErrorView>
pub(super) async fn in_effect(tx: &(impl GenericClient + Sync), to: Uuid) -> anyhow::Result<HashMap<Uuid, Vec<Uuid>>>
    // decline.rs: move id → the events that read on `to`, from `exception_marks_of(&[to])`, ArrivedUncounted only
// command: countersign_group_detail(moveIds: Vec<String>) -> Result<GroupDetailView, ErrorView>
```

`drawn_group` reads in ONE snapshot: the waiting list; the asked moves that still wait (none → `NOT_WAITING`; not
`same_group` → refused); their reasons for care (the read `mod.rs` made); `in_effect` of *To*; for each entry its
types, `statement_now` and `openable`; the notes, allergy and medication reads of *From*, each once and only when an
entry needs it; and last, under `SET LOCAL statement_timeout = '8s'`, `reattribution_sheet::sheet(tx, {from}, None,
node, Some(first event))` per medication entry, taking its `named` statement.

Until Task 7, `countersign_move_detail_impl` stays, as `drawn_group` of that one move.

An entry's verdict, first that holds: in effect → `IN_EFFECT`, drawn as that alone; `shares_an_entry` →
`SAME_ENTRY`; a medication line → Task 3's; else `detail::drawable`.

Fixed words:

- `IN_EFFECT`: *This move is already in effect here without a countersignature that counts. Declining withdraws it,
  and the entry goes back unless another move holds it too.*
- `SAME_ENTRY`: *Another waiting move names this same entry. Decline one of them, and the other can be
  countersigned.*
- `GROUP_UNREAD` (the page's box, before the error): *What is named here could not be read, so nothing of it can be
  countersigned now:*

- [ ] Pure tests: each verdict in its order; `shown` differs when a part's words, a named line, the dose words or
  the reason differ, and when `today` differs (Review Focus 1); it does not differ for the same read twice.
- [ ] Database tests as `cairn_window`: a note, an allergy line and a medication line of one mover are one group,
  all three countersignable, the medication line in the move sheet's words with every event named; a line
  reconciled with another; a line with an event that cannot be opened; two waiting moves of one entry; a move in
  effect is found when *To* alone is asked, whatever other groups exist; a slow read is an error and the connection
  survives (Review Focus 2); a move that no longer waits is absent.
- [ ] Red, implement, green, commit.

### Task 5: the presses

**Files:** create `…/src/countersign_tray/outcome.rs`, `outcome_tests.rs`, `decline_tests.rs`, `decline_db_tests.rs`;
modify `countersign_tray/{act.rs,act_tests.rs,act_db_tests.rs,decline.rs}`, `reattribution/{withdraw.rs,after_move.rs,move_entries.rs}`, `main.rs`.

**Interfaces — consumes:** Tasks 1 and 4. **Produces:**

```rust
// withdraw.rs: the checks say WHAT they found; each caller words it for where it stands
pub(crate) enum Since { Dose, Added, BeingAddedTo, LineRefers, CannotTell }
pub(crate) async fn grown(tx: &Transaction<'_>, events: &[Uuid]) -> anyhow::Result<Option<Since>>
pub(crate) async fn being_written(tx: &Transaction<'_>, patient: Uuid, events: &[Uuid]) -> anyhow::Result<Option<Since>>
// after_move.rs
pub(crate) async fn check_after(state: &AppState, to: Uuid, moved: &[Uuid], waiting: &[Uuid],
    could_not: &'static str) -> Option<CheckView>

// act.rs
pub struct Ticked { pub move_id: String, pub shown: String }
pub struct ActReport { pub text: String, pub reasons: Vec<String>, pub check: Option<CheckView> }
// commands: countersign_waiting_moves(moves: Vec<Ticked>, care: Vec<String>, credential)
//           decline_waiting_moves(moveIds: Vec<String>, credential)
//           decline_waiting_move(moveId, credential)          — kept
```

The light's five withdraw sentences do not change (`Since` words them for *this chart* in `withdraw.rs`; its note
that the tray's Decline makes none of these checks is corrected). `decline.rs` words them for the front door,
exactly as the design's table gives them.

Order, pinned by `the_order_of_steps` (a source guard, as today):

- **Countersign:** `is_mock()` → ids readable and not repeated → `drawn_group(` → every sent move waits, its verdict
  is `Ok`, its `shown` equals what was sent, `care` equals what was sent → `signer_for_act(` → `follow_up_set(` →
  where each reads now → the connection is let go → `check_after(` on *To* for those that read there.
- **Decline of a set:** `is_mock()` → ids → one snapshot: each waits, all one group, none in effect →
  `signer_for_act(` → `follow_up_set(`. It never calls `drawn_group(`.
- **Decline of one:** `is_mock()` → one snapshot: it waits; if in effect, `grown(` then `being_written(` on *To* →
  `signer_for_act(` → `withdraw_move(`. A move that only waits is asked neither.

Until Task 7, `countersign_waiting_move_impl` stays: it draws the group of that one move and calls the set's
code with what it has just drawn.

Fixed words (a set of one uses today's; these are for two or more; KIND is `StatementKind::words()` with a small
first letter, WHEN is the move's `filed`):

- before the key, naming the entry: *KIND, recorded here WHEN:* then the reason, in the same text;
- `NOT_AS_SHOWN`: *This is not what was shown when the group was opened. It has been read again.*
- `IN_EFFECT_ALONE`: *This move is already in effect here, so it is declined on its own. The group has been read
  again.*
- a floor refusal: *Nothing was countersigned. The node refused KIND, recorded here WHEN:* (*Nothing was
  declined. …*), then the floor's sentence;
- a fault that names no entry: *Nothing was countersigned.* (*Nothing was declined.*) then the cause;
- *Countersigned N entries. They now read on the "To" chart.*
- *Countersigned N entries. Not all of them read on the "To" chart on this node:* then per entry *KIND, recorded
  here WHEN:* with today's `STILL_ON_FROM`, `ON_ANOTHER_CHART` or `NOT_HELD_NOW`;
- *Countersigned N entries. Where they read now could not be read:* then the read's error;
- *Declined N entries. The moves were withdrawn.*
- *Whether these were countersigned is NOT known: the node did not answer. The list has been read again.* (*…
  declined …*)
- the check: *Check these medicines on the "To" chart:*, *Not checked against the allergies on the "To" chart:*,
  and when it cannot be made *What arrived could not be checked against the allergies and medicines on the "To"
  chart. Look at both there.*

- [ ] Pure tests: every sentence above in every state it is shown in, for one and for three; the five front-door
  sentences; the light's five unchanged.
- [ ] Database tests as `cairn_window`: design tests 1, 2 (window half), 3, 6, 7 and 8; moves of two groups and a
  repeated id are refused before a wrong passphrase is looked at (Review Focus 3); a decline of a waiting move is
  never refused for what is on *To*; after one of two moves of the same entry is declined the other can be
  countersigned; the check runs after the connection is let go (a source guard on the order).
- [ ] Red, implement, green. Mutate once (drop the `shown` comparison): design test 3 must fail. Commit.

### Task 6: the light's button

**Files:** modify `…/src/record_status/{view.rs,view_tests.rs}`.

**Interfaces — produces:** `ItemView.show_at_front_door: bool`, true for a mark that waits to leave or waits to
arrive, and for an exception that left uncounted or arrived uncounted when the reader is not its mover. Every such
item already carries `move_id`. The sentences that say who may settle an item stay.

- [ ] Pure tests: the four kinds that get it, each other kind that does not, the mover of an uncounted arrival does
  not; the serialised payload holds no chart id (the existing guard, extended).
- [ ] Red, implement, green, commit.

### Task 7: the page

**Files:** create `…/src-ui/countersign_group.js`, `…/src/countersign_group_webview_tests.rs`; modify
`src-ui/{countersign_tray.js,leave_chart.js,record_status.js,index.html,style.css}`, `countersign_tray_webview_tests.rs`,
`leave_chart_webview_tests.rs`, `record_status_webview_tests.rs`, `command_registry_tests.rs` if it lists commands.

- The list draws groups. A group is a `<details>` whose summary is Rust's; opened, it shows both patients once, the
  basis, *Why:* once or per entry, and reads `countersign_group_detail` with its move ids, dropping a stale answer as
  today.
- Each entry that can be countersigned has a tick box, ticked. **Countersign N** and **Decline N** carry the number
  ticked and are down at none. A group of one has no tick box and the labels **Countersign** and **Decline**. Every
  act button is described by its group's summary.
- An entry that cannot be countersigned shows its reason and a **Decline** of its own (`decline_waiting_move`).
- A group whose read failed shows `GROUP_UNREAD` and the error, then its entries by kind and time from the list,
  each with its own Decline.
- A medication entry draws its parts, then `named_lead` and each named line, then the dose statement.
- The press sends each ticked move's id with its `shown`, and the group's `care`. The outcome line shows Rust's
  sentence, its reasons and the check. After every press the tray is read again; after a refusal the group that
  held the first ticked move is opened again.
- `findAnotherPatient` resolves true when the chart left, false otherwise. `showMoveAtFrontDoor(moveId)` (the
  light's button, label *Show it at the front door*): leave the chart; stop if it did not leave; await the tray's
  own re-read; open the tray and await its newest list read; open the group holding the move and focus its summary.
  When no group holds it, ask `countersign_group_detail` for that one id and say its refusal on the outcome line
  (Review Focus 5).

- `main.rs` registers `countersign_group_detail`, `countersign_waiting_moves` and `decline_waiting_moves`;
  `countersign_move_detail`, `countersign_waiting_move`, their shims and every `allow(dead_code)` of Tasks 4 and 5
  go.

- [ ] Port the tray's webview guards to groups; add one per rule above; red, implement, green.
- [ ] Walk it headlessly in Chromium and WebKit by computed visibility: design test groups 9 and 10, and Review
  Focus 5.
- [ ] Commit.

### Task 8: documents, review, gates

- [ ] ADR-0128 (checked sentence by sentence against the code and SQL; says it changes ADR-0124 decisions 6 and 7),
  spec v0.130 (`index.md`, `identity.md` §5.5, ADR README, `mkdocs.yml`), RUNBOOK §49 and its TEMPLATE, a
  durable-rules block, HANDOVER, ROADMAP.
- [ ] A fresh whole-branch review, briefed to trace a first run end to end; fix or file every finding.
- [ ] Every gate CI runs, after the last edit, in both workspaces; push; PR #1502 out of draft, linked to #1302.
