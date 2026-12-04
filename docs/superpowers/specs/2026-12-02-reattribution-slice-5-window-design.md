# Reattribution slice 5: the window — design

- **Date:** 2026-12-02
- **Status:** APPROVED by the maintainer 2026-12-02 (PR #1291). Plan for 5a:
  [`plans/2026-12-02-reattribution-slice-5a-window-notes.md`](../plans/2026-12-02-reattribution-slice-5a-window-notes.md).
  5a BUILT (PR #1291, ADR-0123). **Section "Design — 5b" APPROVED by the maintainer 2026-12-05** (#1301). Plan for
  5b-1: [`plans/2026-12-05-reattribution-slice-5b1-countersign-tray.md`](../plans/2026-12-05-reattribution-slice-5b1-countersign-tray.md).
  5b-1 BUILT (PR #1304, ADR-0124); 5b-2 is #1305.
- **Issues:** #1219 (reattribution), #1226 (wrong-chart entry, the whole-project review's Critical finding),
  #1284 (the tray must show who the mover says received a given dose), #1270 (a late withdraw undoes a
  countersigned move silently).
- **Builds:** [ADR-0118](../../spec/decisions/0118-reattribution-moves-whole-statements-by-overlay.md) (the
  window is its slice 5), on the floor of slices 2, 3, 4a and 4b (PRs #1261, #1264, #1275, #1280;
  `db/091`–`db/096`).
- **Maintainer's choices (2026-12-02):** the destination is picked from **the charts the mover recently opened at
  this terminal, or found by search**; the slice is built as **three PRs, notes end to end first** (5a, 5b, 5c);
  the recent list is **this sitting's charts**: one list for the terminal, emptied by the idle re-lock and when
  a different person is named.

## Intent

A clinician who has saved a note into the wrong patient's chart can put it right from the window, in one act,
in under ten seconds. Today the repair exists only as `cairn-node reattribute`, which no clinician at a
terminal will run. §5.5 rates the misfiled note "often ≥ weekly per clinician" and says a repair slower than
ten seconds loses to copy-and-paste, or to not fixing it. Until the window has the gesture, #1226 stays a
Critical finding in practice.

The second need is legibility. A note the CLI moves today appears on the destination chart with nothing saying
it came from elsewhere, though its signature is over bytes that name another chart; the source chart shows
nothing left. Both charts must say what happened.

## What the tree says (checked 2026-12-02)

| # | Fact | Where |
|---|---|---|
| W1 | The window has no reattribution code. `reattribut` appears nowhere under `cairn-gui/`. | grep |
| W2 | The window holds **one** chart open (`AppState.chart: Mutex<Option<OpenChart>>`). ADR-0118's "picker pre-filled from the author's open charts" has nothing to read. | `cairn-gui-tauri/src/state.rs` |
| W3 | Who's-here keeps, in window memory only, **one** bookmark per named person: the chart they last opened here. Nobody named, nothing remembered, and nobody is named until a note is started or a name is picked. A chart opened by registering it is not remembered. | `whos_here.rs` `Here::remember_chart`; `funnel/commands.rs` |
| W4 | `move_statement` cannot run on the window's login. Its first read calls `cairn_effective_chart(el)` (a whole-row argument, no grant) and `cairn_statement_of` (revoked from PUBLIC, and it runs with the caller's rights over tables the window cannot read). | `crates/cairn-node/src/reattribution.rs`; db/005, db/095 |
| W5 | `submit_move`, `read_move`, `countersign_move`, `withdraw_move` and `pending` **can** run as `cairn_window`: every function they call is on the door surface. | `db/window_door_surface.txt` |
| W6 | No read gives the window the marks. The note, allergy and medication reads return only the chart a row is on now, and the three overlay tables have no window grant. The window's **login** can still work out that an event moved, and between which charts (`cairn_chart_of`, `event_log.body` and the pending read are window-facing), so "chart A never names chart B" is a rule about what the window **shows**, not about what its login could ask. | `note/read.rs` `NOTES_SQL`; db/005, db/094, db/095 |
| W7 | `cairn_reattribution_pending` returns a fixed column list with no `dose_received_by`; a return type cannot change in place. | db/094; #1284 |
| W8 | The window shows no individual demographic entries anywhere (the header shows a name and an age). | `funnel.js` |
| W9 | The "Same person as…" panel already has an in-chart patient search that leaves the open record's own charts out of its list. It admits its whole result to `AppState::shown`, own charts included, and `shown` is emptied every time a chart is opened. | `link/search.rs`, `funnel/commands.rs` |
| W10 | Stop and Withhold are the house pattern for "a reason and a signature in one press, no dialog". Every string reaches the screen through `textContent`; no script uses `innerHTML`. | `main.js`, `holds.js` |
| W11 | The window floor's ledger already says a raise is owed "when the window draws the moved-note marks". | `cairn-event/src/schema_generation.rs`, entry 91 |
| W12 | `cairn_note_signer_name(key)` is window-facing: a mover's key can be shown as a name. | door surface |
| W13 | The move door does not refuse a move between two charts of one linked record. | db/091 |
| W14 | A patient row carries a name, an age in years, the identity trust word and the kind mark. It has no sex and no date of birth. | `cairn-patient-search` `Candidate`; `funnel/view.rs` |
| W15 | **A move strands an open addition.** A draft that adds to a note stays on its chart, and the note floor refuses an addendum whose note does not read on the draft's chart now (rule 6a). The move door never looks at drafts. So after a move, an open "add to this note" draft can be neither signed nor committed by the timer. True of the CLI since slice 2. | db/064 rule 6a, db/070, db/091 |

## Goals

**5a (this PR): a note moves from the window, and both charts say so.**

1. On a note, **Move to the correct patient**: pick the destination, give a reason, sign. One press files it.
2. The destination list is the charts opened at this terminal in this sitting (since the last idle re-lock or
   change of named person), newest first, without the open record's own charts. A search finds anyone else.
3. The outcome is said in words taken from the state after the act: moved, or waiting for a second signature,
   and why.
4. **The chart the note left** shows a slip: *a note was moved to another patient's chart*, by whom, when,
   why. It never names the other patient and never shows the note's text.
5. **The chart the note arrived on** marks the note: *moved here from another patient's chart*, by whom, when.
6. **While a move waits** for a countersignature, the note stays where it is, marked as waiting; the chart it
   would arrive on says that a statement is waiting to be moved there. Whoever filed the move can withdraw it
   from the note.
7. The marks are read by one window-facing function that is **general over streams** and can gain fields
   without changing shape, so 5b and 5c add no second read.
8. A note someone is still adding to is not moved until that addition is signed or discarded (W15).
9. The window floor rises to the new generation: a window too old to draw the marks is refused by a node that
   has them.

**5b (next PR): the second person.** The countersigner's tray at the front door (every pending move on the
node), countersign and decline with a signature, the mover's statement of who received a given dose (#1284) in
the tray and on the countersign row, the countersigner capability's toggle in the superuser panel, and a mark
for a move a late withdraw undid (#1270).

**5c (last PR): the other lines.** The same gesture on an allergy line and on a medication line, with the
given-dose question (ADR-0122).

## Non-goals

- **Moving a demographic entry from the window** (W8). There is no entry to press. It stays on the CLI until
  the window shows demographic entries (#1211).
- **The wrong-mark repair and the emptied chart** (slice 6, with #1282).
- **A basis other than `misfiled`** at the window. `identity-theft`, `wrong-mark` and the rest are rare,
  deliberate acts and stay on the CLI.
- **Notifying anyone.** No inbox exists (ADR-0118). 5b's tray is a list someone opens.
- **Escaping in the CLI** (#1285). The window never builds a sentence out of a peer's text (Constraints).

## Anti-goals

- **A confirmation dialog.** Principle 3 forbids it as a safety mechanism. The safeguards are: no destination
  is selected by default, each row carries enough to recognise the patient, and a wrong move is repaired by
  moving the note again from where it now reads.
- **A recent list that outlives the sitting it came from.** The idle re-lock empties it, and so does naming a
  different person.
- **A slip that tells chart A's readers who chart B's patient is,** or shows them the moved text. What reaches
  the webview for a slip carries no chart id and no event id of what left (W6).
- **A window sentence a peer can forge.** A peer's reason is free text; it is always drawn in an element of its
  own, after a label the window wrote, and never joined into a window sentence.

## Approaches

**How the destination is named** (the maintainer picked the first):

1. **Recent charts and a search, on the wrong chart, in one act.** Meets ADR-0118's K = 1 and the ten seconds.
   The mover does not see the destination chart before filing, so a second misfile is possible and is repaired
   by a second move. **Chosen.**
2. **Carry it:** "pick up" on the wrong chart, open the right one, "file here". It is paper's own affordance and
   shows the destination before filing, but it is three acts where the design promised one, and needs state
   that must survive leaving a chart and be dropped on idle.
3. **Search only.** No remembered charts at all; typing a name every time puts the ten seconds at risk.

**How it is built** (the maintainer picked the first):

1. **Notes end to end, then the second person, then the other lines** (5a, 5b, 5c). The frequent case works
   after 5a. Until 5b, a move that needs a second person is countersigned by the CLI. **Chosen.**
2. Every mark and a read-only tray first, every gesture second. One floor raise, but no clinician can move
   anything after the first PR.
3. One PR. About twenty tasks under one review.

## Design — 5a

### 1. The floor: `db/097_reattribution_window.sql` (generation 97, window floor 97)

A new file, because a door the window calls lands in a new file (ADR-0111 decision 2). Two functions, both
`SECURITY DEFINER`, both granted to `cairn_window` only, both added to `db/window_door_surface.txt`.

- **`cairn_reattribution_statement(p_event uuid)`** returns the chart the event reads under now, the whole
  statement it belongs to (`cairn_statement_of`, the one definition) and its type. It exists because
  `cairn_statement_of` runs with the caller's rights (W4). It returns only event ids and a chart id, for an
  event the window can already read. `move_statement` reads this function instead of its two ungranted calls,
  so **the CLI and the window move through one path**.
- **`cairn_reattribution_marks(p_charts uuid[])`** returns `SETOF jsonb`, one object per move that marks these
  charts. jsonb, because a function's return type cannot change in place (W7) and 5b needs more fields
  (#1284's `dose_received_by`, the countersigner, #1270's undone move): a key can be added later, a column
  cannot. Every object carries `move`, `kind`, `mover_key`, `recorded_at`, `basis`, `reason` and
  `event_types`. `kind` is one of four:

  | `kind` | when | also carries |
  |---|---|---|
  | `arrived` | an event reads under one of `p_charts` now and was signed under a chart outside them | `events`: those events |
  | `left` | an event reads under no chart of `p_charts` now, and a move in effect took it out of them | nothing more: no event id, no chart id |
  | `waiting-here` | a pending move names events that read under `p_charts` | `events`; `move` is what a withdraw names |
  | `waiting-to-arrive` | a pending move's `to` is one of `p_charts` | nothing more |

  - **Which move marks an event.** An overlay row holds only the winning move, which may be a later one that
    never crossed these charts' edge (signed under B, moved to A, then to A′ of the same linked record). So for
    each event the mark is **the latest move in effect that crossed the edge of `p_charts`**: into them for
    `arrived`, out of them for `left`. One event gives at most one `arrived` or one `left`, never two (A→B→A→C
    leaves one slip on A, not two). Rows are then gathered per move.
  - A move within `p_charts` (two charts of one linked record, W13) marks nothing: the record reads as one.
  - A peer's move is admitted as stated, so a peer that states a false `from` can put a slip on a chart the
    note was never on (Not guaranteed).
  - It follows db/095's rule for "events on these charts now": gather candidates first, never an overlay
    sub-select inside an `OR`; skip sealed and deferred moves and cast nothing unchecked, as
    `cairn_reattribution_pending` does.
  - It is general over streams. The window, not the function, turns `event_types` into "a note".

- **The move door gains one refusal, at this node's door only** (db/091 in place, as slices 4a and 4b added
  theirs): a note with an open draft that adds to it is not moved (W15). *Someone is still adding to this
  note; it can be moved once that addition is signed or discarded.* A peer's move is admitted as stated, so a
  peer's move can still strand a draft here (Not guaranteed). The countersign door asks the same question, from
  the same function, as every rule that guards what may move does (slice 4a's rule).

**The floor raise.** `SCHEMA_GENERATION` 97, `WINDOW_FLOOR_GENERATION` 97, one ledger entry whose
`old_window_misses` says *that a note was moved from or to another patient's chart*.

### 2. `cairn-node`

- `reattribution.rs`: `move_statement` reads `cairn_reattribution_statement`. No other change to the move.
- A new read module, `reattribution_marks.rs`: `marks(client, charts)` returning typed rows (an unknown `kind`
  is skipped, not an error: a later build may add one), and a pure
  function from a row's `event_types` to the kind of statement it names (*a note*, *an allergy line*, *a
  medication line*, *a demographic entry*, or *a record* for a mix or a type this build does not know). The CLI
  does not use it in 5a.

### 3. The window's memory: recent charts

`Here` (who's-here's memory) gains a short list of recently opened charts, newest first, each chart once, at
most five, each with the time it was opened here. It is in window memory only and forgotten on restart, as
bookmarks are.

- **It is the terminal's, for one sitting** (the maintainer's choice). A chart joins it when it is opened,
  whether or not anyone is named: in the commonest misfile both charts were opened before the clinician was
  named (W3), so a per-person list would be empty exactly when it is needed.
- **It is emptied by the idle re-lock, and when a different person is named** (a pick of the person already
  named, or the first pick after "not asked", keeps it: that is the same sitting).
- A chart opened by registering it joins the list too: the patient just registered is a likely right chart.
- The "back to your last chart" offer and its per-person bookmark are unchanged.

### 4. The window's commands (`cairn-gui-tauri/src/reattribution/`)

- **`move_destinations`** returns the recent charts without the open record's own charts, each as the front
  door draws a person row (name through `name_with_kind`, so a synthetic or unregistered chart is marked; age;
  identity trust; W14) plus *opened here at HH:MM*. It admits them to `AppState::shown` itself, because
  opening a chart emptied it (W9).
- **The search** is the "Same person as…" panel's command, reused as it is (W9). A row is a person; the move
  goes to **the chart that row would open** (for a linked record, one chart of it).
- **`move_note { event, to, reason, credential }`**, in this order, pinned by a source guard:
  1. the displayed patient, and that `event` is a part of a **committed** note the open chart shows (a draft
     is not an event and has no gesture);
  2. the mock check;
  3. `to` is a chart a list has shown (`AppState::shown`) and is not one of the open record's own charts;
  4. `signer_for_act`;
  5. `move_statement` with basis `misfiled`.
  
  It answers with the move's id, whether it took effect or waits, and the floor's reasons when it waits. A
  refusal is the floor's sentence. A commit that may have landed is treated as one that did (#814): re-read,
  never "failed".
- **`withdraw_note_move { move, credential }`** calls `withdraw_move`. The floor decides who may.
- **The notes read** returns the marks with the notes, **read in the notes' own snapshot** (the pane already
  reads inside one): a note must never be drawn without its mark because two reads straddled a move. What it
  sends the webview for `left` and `waiting-to-arrive` is words, a name and a time, and for `left` the move's
  id; never a chart id.

### 5. What the clinician sees (`src-ui/notes_move.js`, a new file; `notes.js` is at its size limit)

On every note, once per compound note:

```
Note 14:02  Dr H   "chest pain, ECG ..."
  [ Move to the correct patient ]
  +---------------------------------------------------+
  | To:  ( ) SMITH, John  71   opened here 13:55      |
  |      ( ) [SYNTHETIC] TEST, Ann  34   13:20        |
  |      Another patient: [            ] [ Search ]   |
  | Why: [ Filed in the wrong chart                 ] |
  | Everyone who can read the other chart will be     |
  | able to read this note.                           |
  |                                    [ Move ]       |
  +---------------------------------------------------+
```

- No destination is selected when the row opens, and **Move** does nothing until one is.
- The reason starts as *Filed in the wrong chart* and can be edited (call 1 below).
- The signature is the strip's, as for Stop.
- The sentence about who can read it is ADR-0118's: the act discloses the note to the other chart's readers.

After the act the notes are read again and the words come from what that read shows:

- **Moved:** the note is gone from this chart, a slip stands in the list, and the row says *Moved.* with
  **Open SMITH, John**, which opens the destination as any shown chart is opened. Opening it and seeing the note
  is where the ten seconds end.
- **Waiting:** the note is still here, marked, and the row says *Not moved yet: it needs a second person's
  signature.* with the floor's reasons beneath, each in its own line.

The marks:

| Where | Words |
|---|---|
| On a note that arrived | *Moved here from another patient's chart by NAME, WHEN.* then, in its own element, *Why:* and the reason |
| In the list, where a note left | *A note was moved to another patient's chart by NAME, WHEN.* *Why:* reason. *Move* id |
| On a note whose move waits | *Waiting for a second signature before it moves to another patient's chart. Filed by NAME, WHEN.* **Withdraw the move** |
| On the chart a waiting move names as its destination | *A note is waiting to be moved here from another patient's chart. Filed by NAME, WHEN.* |

A mover the node cannot name (a peer's key not enrolled here, #1206) reads *by someone not enrolled at this
node*, never a blank.

### 6. What a reader of each chart can and cannot learn

- Chart A's readers learn that something left, what kind, who moved it, when and why, and the move's id. Not
  the other patient, not the text.
- Chart B's readers see the note, and that it was signed under another chart. Not which.
- The mover, straight after the act, is offered the destination by name. That is the session's knowledge (they
  picked it), not the chart's, and it is gone when the note list is next read.

## Design — 5b (two PRs: 5b-1 the countersigner's tray, 5b-2 what the charts' readers see)

**Maintainer's choices (2026-12-04):** the countersigner judges **in the tray**, which must show "enough to
verify that they are countersigning what they think they are countersigning", in context; with **date of
birth and sex** on both patients that should suffice, and the rare doubtful case opens both charts. Built as
**two PRs**: 5b-1 closes the gap that matters now (a waiting move is countersigned only at the CLI) and needs
no window-floor raise; 5b-2 changes the marks, which every chart reader sees, and raises the floor.

**Approaches considered.** (1) One PR for all of #1301: about twelve tasks, and the floor raise rides with
the tray. (2) **Two PRs, chosen**: smaller reviews, and a problem in the marks cannot hold back the
countersign. (3) The tray only, marks pushed to 5c: dropped, because #1295 makes today's marks mislead and 5c
is already full. Separately, **where the countersigner decides**: in the tray (chosen: it serves every kind
of move, including the allergy, medication and demographic moves only the CLI can file until 5c), or on the
chart beside 5a's Withdraw (closer to paper, but a waiting allergy or medication move could not be
countersigned until 5c draws its marks).

### What the tree says (checked 2026-12-04)

| # | Fact | Where |
|---|---|---|
| T1 | **Decline needs no new door.** The floor lets the mover or a countersigner withdraw (check 6); 5a's window already calls `withdraw_move`. A withdraw carries **no reason** (`ReattributionFollowUp` has none). | db/094 §2; `cairn-event/src/reattribution_followup.rs` |
| T2 | The countersign signs over the move's stored address, looked up by id at sign time (`submit_followup`), and the door's check 4 refuses it if the statement has gained or lost any part since the move was filed. So a tray drawn **from the events the move names** shows what the signature covers; any change between drawing and signing is refused. | `crates/cairn-node/src/reattribution_followup.rs`; db/094 check 4 |
| T3 | `cairn_reattribution_pending()` is window-facing, node-wide when given NULL, tier 3 first. Its charts are uuids and the mover a key. | db/094 §3 |
| T4 | The move's body, including `dose_received_by`, is readable by the window (`event_log.body`; `read_move` reads it). **#1284 needs no new function.** | `read_move`; door surface |
| T5 | Real date of birth and sex at birth live in `patient_demographic` (`dob` with its precision facet, `sex-at-birth`), **not** in `patient_chart.dob`/`sex` (fed only by the walking skeleton's `patient.amended`) nor the funnel header's `born` (the typed registration date or the row's age). One reader already exists and handles precision: `cairn_node::patient::compare::chart_facts`, which the "Same person as…" panel uses. | db/002, db/011; `patient/compare.rs` |
| T6 | **The window cannot read who holds the countersigner right.** `cairn_countersigner_staff()` (staff id, display name, role, holds) is owner only. The token door `cairn_vault_set_countersigner` and its prior `cairn_vault_countersigner_prior` are window-facing. The enroller list is read through a companion call in one statement (`vault_admin::enrollers`). | db/092; `crates/cairn-node/src/vault_admin.rs` |
| T7 | **A legibility twin is never checked against its body (#1233).** A peer can sign a move whose twin says one thing and whose body another. The window can read `event_clear.twin`, but a tray drawn from twins would not show what is signed. | #1233; door surface |
| T8 | The duplicate tray (R5b, `worklist.js` + `src/worklist/`) is the front door's pattern: a `<details>` whose summary is the count, hidden when there is nothing, re-read on every return to the front door, emptied when a read starts, stale answers dropped by a revision counter. | `src-ui/worklist.js` |
| T9 | #1294's sentence is composed in one function, `cairn_reattribution_open_addition_refusal` (db/070); no Rust or JS copies it. | db/070 |

### 5b-1: the countersigner's tray

**The floor (no window-floor raise).** Two in-place edits, no new door function:

- `GRANT EXECUTE ON FUNCTION cairn_countersigner_staff() TO cairn_window` (paired REVOKE from `cairn_agent`,
  #1129), in db/092 in place, and its line in `db/window_door_surface.txt`. It shows display names and roles,
  which the window already reads (`cairn_whos_here_directory`). If the surface guard requires a new generation for a
  surface change, the generation rises to 98 with **the window floor left at 97**: an older window never calls
  it and loses nothing (the ledger entry says so).
- **#1294**: the countersign half of the open-addition sentence becomes true of the waiting move: *someone is
  still adding to this note; once that addition is signed the move must be withdrawn and filed again, and once
  it is discarded the move can be countersigned*. One function composes it (T9); its pins change with it.

**`cairn-node`.** A tray read (`reattribution_tray.rs` or beside `pending`) that, for each pending move,
returns the move's fields, its `dose_received_by` (T4; `reattribution_followup::pending()` already returns
it), and for each chart its name, kind, and date of birth and sex at birth through `chart_facts` (T5; "not
recorded" when absent). The CLI's `reattribution-pending` may print date of birth and sex too (a
builder's call; it costs one format line).

**The window's commands** (`cairn-gui-tauri/src/reattribution/`, new files beside 5a's):

- **`countersign_tray_count`** and **`countersign_tray_list`**, shaped as the duplicate tray's (T8). The list
  admits both charts of every row to `AppState::shown`, so **Open From** and **Open To** work as any shown chart
  opens.
- **`countersign_move_detail { move }`** draws what is to be signed. **Every part comes from the move's named
  events, read through the same body read its pane uses**, never through a twin (T7):
  - a note: as the notes pane shows it, parts and co-signatures (vouches have no `clinical_note` row, so they
    come through the pane's own vouch read, as on the chart); the parts through a third `notes_sql!` WHERE, as
    the menu's is, so the columns cannot drift from the chart's;
  - an allergy line or a "no known allergies" statement: the allergy pane's read of the `from` chart, keeping
    the rows whose event ids the move names (allergy rows carry `event_id`);
  - **a medication line: not drawn in 5b-1; the mover's dose statement, Decline and Open only** (the
    maintainer's choice, 2026-12-04). Its statement is the whole restore lineage, up to ~15 event types across
    five or more reads keyed by group and thread, not by event; 5c builds that rendering for the move gesture
    and adds Countersign here. Until then a medication move is countersigned at the CLI;
  - a demographic entry: **not drawn in 5b-1; Decline and Open only** (builder-check call).
    `patient_demographic` holds only the winning value per field and no event id, and no demographic pane
    exists (W8, #1211). A demographic move is filed only at the CLI and is countersigned there until #1211.
  **"Drawn" means the statement, as its pane shows it**, not each event one by one: coverage is proved by
  asking `cairn_reattribution_statement` (5a) whether the statement the move's first event belongs to **now**
  is still the named set (the floor's own check 4 test). If it is not, the detail says so in the floor's terms (*this has changed
  since the move was filed; the mover must withdraw it and file again*) and **Countersign is not offered**.
- **Countersign is offered only for a move whose statement the detail drew.** Enforced in the command, not
  only by the hidden button (builder-check call): `countersign_move` re-runs the detail's "drawable" test
  inside its own transaction and refuses before signing. No second memory in `AppState`; the floor already
  refuses sealed, unreadable and stale moves (check 4), so the command closes only "readable, but this build
  does not draw it".
- A kind this build does not draw (a medication line or demographic entry in 5b-1, or a type it does not
  know), a body this node cannot open (sealed, no custody), or an event not held: the detail says which, and
  only **Decline** and **Open** remain. Nobody signs what they could not see.
- **`countersign_move { move, credential }`** and **`decline_move { move, credential }`**: the strip's
  signature, the in-flight set (#1002), the floor deciding who may (T1). The outcome is worded from the state
  after the act (moved, or the floor's refusal in its own words); a commit that may have landed is treated as
  landed (#814): re-read, never "failed". Each checks first that `move` is one the tray list has shown, as
  `move_note` checks its destination.
- **`list_enrollers` gains whether each member holds the countersigner right**, through a companion call to
  `cairn_countersigner_staff()` (T6), and **`set_countersigner { staff_id, grant, credential }`** calls the
  token door as `set_enroller` does. A superuser or admin row shows no countersigner button (the floor refuses
  them as holders, db/092).

**What the countersigner sees** (`src-ui/countersign_tray.js`, a new file; front door, below the duplicate
tray):

```
▸ Moves waiting for a second signature (2)
▾ A note · moved by Dr A Smith · filed 3 Dec 14:02          [tier 3 rows first, marked]
  From:  JONES, Mary   born 12 Mar 1972 (54)  female at birth      [Open]
  To:    JONES, Marie  born  2 Jul 1975 (51)  female at birth      [Open]
  Why:   Filed in the wrong chart
  ┌ what moves, as signed ──────────────────────────────┐
  │ 3 Dec 13:40  Dr A Smith  Chest pain, onset 2 h …     │
  │ + addendum 13:55 …                                    │
  └──────────────────────────────────────────────────────┘
  [medication line only] The mover states that the patient on the "To" chart
  received every dose recorded as given.
  [ Countersign ]  [ Decline ]                  ← the strip signs either
```

- A row is closed until opened; **Countersign** and **Decline** exist only on an open row, so nothing is
  signed from a list line.
- The mover's reason and the parts' text are drawn as text, each in its own element after a label the window
  wrote (5a's rule: no window sentence joins a peer's text).
- After either act the list is re-read and the row is gone; the outcome sentence stays above the list.
- A mover the node cannot name reads *someone not enrolled at this node* (5a's rule).

### 5b-2: what the charts' readers see (outline; its own design pass before its plan)

- **#1295**: the marks carry the countersigner and when the move took effect here: *Moved here … by Dr A,
  filed 14:02; countersigned by Dr B, 18:30.* New keys in `cairn_reattribution_marks`.
- **#1270**: a move that was countersigned on some node and then undone by a withdraw signed without sight of
  that countersign is marked on both charts: who countersigned, who withdrew, that the withdraw won. A read;
  the rows are held.
- **A declined move** (a waiting move withdrawn by someone other than its mover) leaves a mark on the chart
  the note stayed on, so the mover learns it was declined and by whom (proposed here; 5a draws nothing for a
  withdrawn move). No reason exists to show (T1).
- An older window would draw the old, misleading words, so **the window floor rises to 98** (or the next
  generation free) with this PR.

### Paper-parity benchmark (§1.2) — 5b

- **Paper counterpart:** a records officer handed a refiling slip checks the sheet against the two folder
  labels and initials the slip (or hands it back).
- **Steps:** paper N = 2 (compare, initial) → architecture M = 1 (one signed countersign or withdraw event) →
  window K = 2 (open the row, press with the strip signed). The open is the paper "compare": nothing in it is a
  confirmation.
- **Time + cognitive load:** ≤ 15 s from opening the tray to a signed countersign, the strip already holding
  the countersigner's ID; a RUNBOOK section (§44) this slice writes and a human runs. Outside the budget is a
  finding to file.

### Not guaranteed (5b)

- **The tray is at the front door, so anyone at the terminal can read a waiting move's text and both
  patients' names**, as anyone can open any chart without signing in today; the tray adds that the two charts
  are connected. Showing it only to a countersigner needs a signed-in session the window does not have.
- **A decline carries no reason** (T1); adding one is a wire change.
- **Identity lines are name, date of birth, age, sex at birth and kind.** Two patients alike on all five are
  told apart by opening both charts.
- **Until 5c, a waiting medication move is countersigned only at the CLI;** until #1211, a demographic one.
  The tray lists both, with Decline and Open.
- **Until 5b-2, the marks name the filer and the filing time** (#1295), and a move a late withdraw undid is
  unmarked (#1270).

### Calls made in 5b, for the maintainer to check

1. **The tray is node-wide and visible to anyone at the front door** (as the duplicate tray is); the floor
   decides who may sign.
2. **Countersign is offered only for a move whose statement the tray drew from bodies, as its pane shows it,**
   with coverage proved by the floor's set test; otherwise only Decline and Open. In 5b-1 that is notes and
   allergy lines; medication lines wait for 5c (the maintainer's choice), demographic entries for #1211.
3. **The parts are drawn from bodies, never twins** (#1233).
4. **No decline reason** in 5b (no wire change); file an issue if it is wanted.
5. **The countersigner toggle sits in each member's row of the superuser panel**, beside Grant/Withdraw
   enroller, worded *Countersigner: Grant / Withdraw*.
6. **The window floor stays at 97 in 5b-1** and rises in 5b-2.

## Outline — 5b and 5c (each gets its own design section and plan before it is built)

**5b.** A tray at the front door, shaped as the possible-duplicate tray is, over
`cairn_reattribution_pending()`: both charts named (a countersigner must know who the patients are), tier 3
first. A row opens the move: its parts, the mover, the reason, and for a medication line the mover's statement
of who received the dose, read by a new function beside the pending read (#1284). **Countersign** and
**Decline** each take the strip's signature; the floor decides who may. The capability's toggle joins the
enroller's in the superuser panel. A move a late withdraw undid is marked on both charts (#1270). Owes the
measurement *tray to a signed countersign ≤ 15 s*.

**5c.** The gesture on an allergy line and a medication line. A line holding a standing given dose asks *Who
received the dose recorded as given?* before it can be filed; only *the patient on the other chart* files, and
the other two answers show the floor's remedy (ADR-0122). A moved line's allergy-override reason is marked as
written about another patient's allergy.

## Not guaranteed (to be said in the ADR and HANDOVER)

- **Until 5b, a move that waits is countersigned or declined only by the CLI.** The window says it waits and
  lets its filer withdraw it.
- **Until 5c, a misfiled allergy or medication line moves only by the CLI,** though once moved its mark shows
  (the read is general); 5a draws marks in the notes pane only, so an allergy or medication mark waits for 5c.
- **The mover can pick the wrong destination.** Nothing shows them the destination chart first, and a row is a
  name, an age and the time it was opened here: two patients of one name and age differ only by that time
  (W14; the header's missing date of birth is #673). The repair is a second move from the chart the note now
  reads on.
- **A peer's move can strand an open addition here, and can put a slip on a chart the note was never on**
  (a peer's move is admitted as stated).
- **The window's login can ask which chart a note went to** (W6). The slip does not show it.
- **A refusal can show another chart's id.** The floor's "reads under chart X, not Y" sentence names a chart
  id (never a name). The window asks where the note is before it files, so this shows only when a move lands
  between that check and the door.
- **A chart a note only passed through keeps a slip.** Moved A→B and then back, B shows *a note was moved to
  another patient's chart*. That is true (B held it for a time), and B's readers learn nothing more.
- **A moved note's text was readable on chart A until it moved,** and nothing records who read it (ADR-0118
  decision 3).
- **A window older than generation 97 is refused by an upgraded node,** as every floor raise does.
- **The recent list is this terminal's and this sitting's.** A clinician who opened the right chart at another
  terminal, or before the list was last emptied, searches. **Whoever sits down before the idle re-lock can see
  which charts were opened here in the last minutes** (they can already search and open any chart without
  signing in, so this adds recency, not identity or content).

## Constraints

- No new event type, no wire change. The twin registry and both projection counts are untouched.
- `cairn_reattribution_marks` returns jsonb so that it can gain keys; a key, once released, keeps its meaning.
- Every string from the database reaches the screen through `textContent`; the new script's webview test
  asserts no `innerHTML`, as its siblings do.
- A new command is registered in `main.rs` and invoked from the script, or `command_registry_tests.rs` fails.
- A new read of `.display_name` needs its row in `patient_name_inventory_tests.rs`.
- The act joins the in-flight set, so no pane reads the strip while it runs (#1002).
- Files stay under 500 lines; `notes.js` gains only the call that mounts the new script's row.

## Paper-parity benchmark (§1.2)

- **Paper counterpart:** a sheet filed in the wrong folder is taken out, filed in the right one, and a slip is
  left where it was: *removed to another chart*, date, initials.
- **Steps:** paper N = 3 (pull the sheet, file it, leave the slip) → architecture M = 1 (one attested event;
  the slip and the mark are derived) → window K = 1 (*Move to the correct patient*: pick, sign, press). When a
  second person is needed, paper has the same extra act.
- **Time + cognitive load:** ≤ 10 s from pressing *Move to the correct patient* to seeing the note on the right
  chart, with the destination in the recent list; the reason needs no typing. Measured by a new RUNBOOK section
  (§43) this slice writes and a human runs. Outside the budget is a finding to file, never a budget to change.

## Tests (what must be shown, not how)

1. As `cairn_window`: `move_statement` moves a note (it fails today, W4), and the CLI's suites still pass
   through the same path.
2. `cairn_reattribution_marks`, as `cairn_window`: a note moved A→B gives `left` on A and `arrived` on B; moved
   back gives nothing on A and `left` on B; A→B→A→C gives **one** `left` on A; signed under B, moved to A, then
   to A′ of A's linked record, read over {A, A′}, gives one `arrived` naming the **first** move; a pending move
   gives `waiting-here` on its source and `waiting-to-arrive` on its destination and neither `left` nor
   `arrived`; a withdrawn one gives nothing; a move within one linked record gives nothing; a sealed or deferred
   move raises nothing; a `left` object holds no event id and no chart id; an unprivileged role cannot call it.
   **Each of these is mutated once to show it has teeth** (a test green on first run is untested).
2a. The move door and the countersign door refuse a note with an open addition, and move it once the addition
   is signed or discarded; a peer's move is not refused.
3. The recent list: newest first, once each, capped, a registered chart included, a chart opened with nobody
   named included; emptied by the re-lock and by naming a different person, kept by naming the same person
   again or the first person; `move_destinations` leaves out the open record's charts and admits what it
   returns.
4. `move_note`: refuses a destination no list showed; refuses an event the open chart does not show; the
   outcome for a move that took effect and for one that waits; a refusal carries the floor's words. **The
   payload the webview receives** for a chart with a slip holds neither the other chart's id nor the id of any
   event that left.
5. The marks and the notes come from one snapshot.
6. The webview: no destination preselected; **Move** inert until one is; each mark **visible** (computed
   display and hidden ancestors, not text alone); a reason holding a newline or markup is drawn as text in its
   own element.
7. The floor guards: door surface, generation and ledger, command registry, name inventory, the per-file
   direct-reader counts if a new file reads `event_log`.

## Calls made here, for the maintainer to check

1. **The reason is pre-filled with *Filed in the wrong chart*.** The gesture's own name asserts exactly that,
   paper's slip gives no reason at all, and a blank required field would make every move a typing task. The
   risk is a move for some other cause carrying a stock reason nobody read. Say if it should start blank.
2. **The recent list holds five charts, with the time each was opened here,** and the first naming after "not
   asked" keeps it.
3. **The window files only basis `misfiled`.**
4. **Chart B is never named on chart A, and chart A never on chart B,** in any mark (ADR-0118's rule for A,
   extended to B).
5. **A slip shows the kind of statement but none of its content,** not even its clinical time.
6. **The filer's withdraw is in 5a,** not 5b, so a wrong destination on a waiting move can be undone from the
   window.
7. **The floor rises to 97 in 5a.** 5b and 5c raise it again only if they add something an older window would
   miss.
8. **A move between two charts of one linked record is not offered** (the destination list leaves the record's
   own charts out), though the floor allows it (W13).
9. **A note someone is still adding to is refused, not moved with its draft** (W15). The person adding may
   believe they are writing about the patient whose chart they have open, so the draft must not follow by
   itself; stranding it loses their words. This is a new refusal at the floor's local door, and it also fixes
   the CLI.
10. **A search row for a linked record moves the note to the chart that row would open.**
11. **The marks read returns jsonb,** so 5b's fields are added keys, not a second function.
12. **A new ADR (0123) records these,** with spec v0.125.

