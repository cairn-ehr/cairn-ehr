# Reattribution slice 5: the window — design

- **Date:** 2026-12-02
- **Status:** APPROVED by the maintainer 2026-12-02 (PR #1291). Plan for 5a:
  [`plans/2026-12-02-reattribution-slice-5a-window-notes.md`](../plans/2026-12-02-reattribution-slice-5a-window-notes.md).
  5a BUILT (PR #1291, ADR-0123). **Section "Design — 5b" APPROVED by the maintainer 2026-12-05** (#1301). Plan for
  5b-1: [`plans/2026-12-05-reattribution-slice-5b1-countersign-tray.md`](../plans/2026-12-05-reattribution-slice-5b1-countersign-tray.md).
  5b-1 BUILT (PR #1304, ADR-0124); 5b-2 is #1305. Plan for 5b-2:
  [`plans/2026-12-06-reattribution-slice-5b2-marks.md`](../plans/2026-12-06-reattribution-slice-5b2-marks.md).
  5b-2 BUILT (PR #1308, ADR-0125). **Section "Design — 5c"** (revised 2026-12-31, #1302, PR #1488): 5c-1 and
  5c-2 APPROVED by the maintainer 2026-12-31; 5c-3 and 5c-4 are outlines. Plan for 5c-1:
  [`plans/2026-12-31-reattribution-slice-5c1-status-light.md`](../plans/2026-12-31-reattribution-slice-5c1-status-light.md).
  5c-1 BUILT (PR #1488, ADR-0126). Plan for 5c-2:
  [`plans/2027-01-01-reattribution-slice-5c2-move-sheet.md`](../plans/2027-01-01-reattribution-slice-5c2-move-sheet.md).
  5c-2 BUILT (PR #1494, ADR-0127). **Section "Design — 5c-3"** APPROVED by the maintainer
  2027-01-02 (PR #1502); nothing of it is built. Plan for 5c-3:
  [`plans/2027-01-02-reattribution-slice-5c3-set-countersign.md`](../plans/2027-01-02-reattribution-slice-5c3-set-countersign.md).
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

### 5b-2: what the charts' readers see

Designed in its own section below, **"Design — 5b-2"** (2026-12-05). In short: a countersigned move's marks name
the countersigner and when the move took effect here (#1295); a move countersigned and then withdrawn is marked
on both charts (#1270); a declined move is marked on the chart its statement stayed on; the window floor rises
to 98.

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

## Design — 5b-2: what the charts' readers see (2026-12-05; issue #1305)

**Approved by the maintainer 2026-12-06**, with choice 3 below added at the approval.

**Maintainer's choices (2026-12-05).** (1) A new mark sits **on the note when the notes pane shows it, and
otherwise as a line beside the notes**, where the slips are. (2) A declined mark **stays while its move is the
newest move of that statement**: a move filed again, or any later move of the statement, replaces it; if nobody
files again it stays for good. (3) Given with the approval, 2026-12-06: **a move in effect on a node with no
countersignature that counts must be findable and identifiable**, on both charts and at the CLI (#1265,
#1267; section 1(d) and the `…-uncounted` kinds).

**Intent.** After 5b-1 a move can wait, be countersigned or be declined from the window, but the charts tell
only half of it. Four readers are misled or left out:

- A reader of either chart sees *Moved … by Dr A, 14:02* for a move that took effect at 18:30 when Dr B
  countersigned it, and concludes the note was on the chart four hours before it was (#1295).
- A reader who saw a note on chart B, after a countersign, finds it gone again with nothing saying why: a
  withdraw signed elsewhere, without sight of the countersign, undid it (#1270).
- A mover whose move was declined learns of it only by finding the waiting mark gone (ADR-0124, Not
  guaranteed).
- A move can be in effect on a node with no countersignature that counts (U10). Chart B then shows the
  statement with nothing saying it came from another chart, **and** a line saying a statement is waiting to
  be moved here; a rebuild or a withdraw returns it with no trace.

### What the tree says (checked 2026-12-05)

| # | Fact | Where |
|---|---|---|
| U1 | `event_log.recorded_at` is **this node's arrival time**, not on the wire. A move and its follow-ups carry no `t_effective`. An HLC is not a clock. So the only time a node can vouch for is when it recorded an event. | db/001:108; `reattribution.rs:97`; `reattribution_followup.rs:108` |
| U2 | `reattribution_countersign` and `reattribution_withdrawal` hold the follow-up's event id, the move's id and address, the signer's key and `filed_under`; indexed on the move; no time (join `event_log` by its key). | db/093 §3 |
| U3 | This node's door refuses a withdraw of a countersigned move and a countersign of a withdrawn one. So a move that both a counted countersign and a counted withdrawal name was acted on at two nodes that had not met (or by a peer that skipped its own door). **Two other undos have no counted countersign:** a move an older build applied at once (#1265), and a move whose countersign stopped counting when a late actor link made its signer the mover's own actor (#1267). | db/094 check 2; db/093 §6b |
| U4 | "The mover" is the move's signer key or another key of the same actor (`cairn_note_keys_share_actor`). | db/094 check 6 |
| U5 | The rule's two arms ("a withdrawal counts", "a countersign counts") are inline `EXISTS` tests in `cairn_reattribution_pending_state`. Nothing else can ask *which* row counted. | db/093 §4 |
| U6 | db/097's four kinds are final: `marks()` raises on a kind it does not know, and ignores keys it does not know. The generation changes only when a new file lands; a door the window calls lands in a new file. | `reattribution_marks.rs`; `schema_generation.rs`; ADR-0111 d2 |
| U7 | In the tray, **Decline is the only button** for a medication line or a demographic entry (ADR-0124), so those are the likeliest declines, and neither has a note in the pane. `compound_marks` silently drops a mark that matches no shown note (#1293 item 1). | ADR-0124; `marks_view.rs` |
| U8 | The withdraw's applier deletes the move's overlay rows. Nothing records whether the move ever took effect on this node. | db/093 §6b |
| U10 | **A `needs` 1 move can hold overlay rows while the rule calls it `'pending'`:** an older build applied it at once (#1265), or its countersign stopped counting after a late actor link (#1267). db/097's read then gives no `arrived` or `left` (it asks `in_effect`) and gives both waiting kinds (it asks `pending`). The tray lists it as waiting; a countersign is refused as stale (its events read under `to`); a withdraw undoes it. | db/097 §2; db/094 check 3; db/093 §6b |
| U11 | `event_reattribution` (one row per moved event: `event_id`, `to_patient`, `by_event`, …) has no index on `by_event`. `reattribution_followup::pending()` is one read shared by the CLI (owner) and the tray (the window's login). | db/005:282; `main.rs`; `countersign_tray/mod.rs` |
| U9 | `cairn_reattribution_moves_naming(move, ids)` returns every other held, replay-eligible move naming one of the events; it reads every move row on the node (#1298). | db/093 §6a |

### Goals

- Close **#1295** and **#1270**'s case (countersigned, then withdrawn), and draw the declined mark (#1305).
- Every sentence states only what this node can vouch for (principle 4): who signed, and when **this node**
  recorded it.
- A declined or undone move of **any** kind of statement shows somewhere (U7).
- A move in effect here with no countersignature that counts is marked on both charts while it stands, is
  flagged in the CLI's pending list, and is marked after it is undone wherever a countersign still names it
  (the maintainer's choice 3).

### Non-goals

- No new event type, no wire change, no decline reason (a wire change; 5b's call 4 stands).
- **#1293** for the old kinds: an `arrived` or `waiting-here` mark that matches no shown note is still dropped,
  and a stale waiting move still has no Withdraw. 5c draws the allergy and medication panes' own marks.
- **#1292** (a chart with no slip after crossing moves) and **#1296** (event ids in the waiting reasons).
- The tray's and the waiting marks' *Filed by NAME, WHEN* keep their words (ADR-0123 ruling 8).
- No dismissal of a mark: that would be a new signed event.
- **Repairing** an uncounted move (#1265's heal, #1267's pinned answer) and **recording an undo** so the
  old-build case stays findable afterwards (a table outside the rebuildable projections: its own slice,
  #1309). The tray is unchanged: it still lists such a move as waiting.

### Anti-goals

- A **new** sentence that says when someone signed. The node knows only when it recorded the signature (U1),
  so each new clause says *recorded here* or *since*. (5a's *Filed by NAME, WHEN* keeps its words: a non-goal.)
- A sentence that says a note **was** readable on the other chart. The node cannot know (U8): it says *may
  have been*.
- A second definition of "this countersign counts" or "this withdrawal counts" (U5).
- A mark that names the other chart, or, on the destination chart, an event of the statement (5a's rule).

### Approaches

1. **Chosen: new keys in place on db/097's read, and one new function in a new `db/098` for the new kinds.**
   The existing read keeps its one question (*where does each event read now, and which move took it there*)
   and gains only who countersigned and since when. The new function answers a different question (*which
   moves were withdrawn after someone else had acted on them*), per move and not per event. The new file
   raises the generation, which the floor raise needs anyway (U6).
2. A second version of the marks function in `db/098`: dropped. Two copies of "which move marks an event"
   would have to be kept in step, or db/097's copy deleted from a file older windows were built against.
3. The new kinds added to db/097's function in place, with an empty `db/098` to raise the generation: dropped.
   It breaks db/097's "four kinds are final" rule, and it mixes a per-event rule with a per-move one.

### 1. The floor

**(a) One definition of "counts", in db/093 in place.** Two set-returning functions, each returning the
follow-up rows that name move `m`, and `cairn_reattribution_pending_state` rewritten to ask them (`EXISTS
(SELECT 1 FROM …)`), so its answers do not change:

- `cairn_reattribution_counted_withdrawals(m event_log)`: rows of `reattribution_withdrawal` naming `m` by id
  and address, filed under `m.patient_id`.
- `cairn_reattribution_naming_countersigns(m event_log)`: the same three tests on `reattribution_countersign`,
  with a column `counts`: true when the signer is a different actor from the mover (U4). The rule asks `WHERE
  counts`; the marks also read the rows that do not.

And one predicate beside the rule, **`cairn_reattribution_in_effect_uncounted(m event_log)`**: `m` states
`needs` other than 0, `cairn_reattribution_in_effect(m)` is false, and an `event_reattribution` row has
`by_event = m.event_id`. It is the one definition of "in effect here with no countersignature that counts"
(U10) for db/097, db/098 and the CLI.

None of the three is window-facing (four at the build: the different-actor test both row functions share
became `cairn_reattribution_by_other_actor`, ADR-0125). The rule's existing tests must stay green unchanged:
that is the proof the refactor moved nothing.

**(b) db/097 in place: the countersigner on `arrived` and `left`.** The file's header says its functions'
return shapes are final; its own section 2 and ADR-0123 ruling 2 say this read is jsonb *because a later slice
adds keys*. The header is reworded to match: the four kinds and every released key are final, and keys may be
added. The edit lands in the same merge as `db/098`, so no generation-97 database ever holds it. When the
mark's move states `needs` 1 (so it is in effect by a countersign), its object gains three keys:

- `countersigner_key`, `countersigner_name` (`cairn_note_signer_name`, NULL when this node cannot name the key);
- `in_effect_at`: `GREATEST(the move's recorded_at, the countersign's recorded_at)`. Either can arrive first;
  the move took effect here when the later one was recorded.

"The countersign" is the counted row whose event this node recorded **first** (then lowest event id): the one
that made the move take effect here. A `needs` 0 move's object carries none of the three keys.

**The waiting kinds stop lying (U10).** `waiting-here` and `waiting-to-arrive` are no longer returned for a
move `cairn_reattribution_in_effect_uncounted` is true of: its statement is not waiting to move here, it is
here. db/098's `…-uncounted` kinds mark it instead.

**(c) `db/098_reattribution_exception_marks.sql` (generation 98, window floor 98).** One function,
`cairn_reattribution_exception_marks(p_charts uuid[]) RETURNS SETOF jsonb`: `STABLE`, `SECURITY DEFINER`,
granted to `cairn_window`, revoked from `PUBLIC` and `cairn_agent` (#1129), listed in
`db/window_door_surface.txt`. It marks the moves db/097's read does not: a move the rule does not call in
effect, that someone acted on all the same.

A move is a candidate when it is held, clear (not sealed), replay-eligible, states `needs` other than 0, and
exactly one of its `from` and `to` is in `p_charts` (db/097's guarded casts: a chart that is not a uuid
crosses nothing). Five kinds, in two groups:

| Kind | On | When | `events` |
|---|---|---|---|
| `declined` | `from` | withdrawn; **no** countersign names it; a counted withdrawal is signed by an actor other than the mover's | the move's named events, in its order |
| `returned` | `from` | withdrawn; a countersign names it, counted or not | the same |
| `taken-back` | `to` | withdrawn; a countersign names it, counted or not | **never** (5a's rule) |
| `arrived-uncounted` | `to` | `cairn_reattribution_in_effect_uncounted` | the events its overlay rows hold that read inside `p_charts` now |
| `left-uncounted` | `from` | `cairn_reattribution_in_effect_uncounted` | **never** |

"Withdrawn" is `cairn_reattribution_pending_state(m) = 'withdrawn'` and not in effect uncounted (a withdrawn
move whose overlay rows still stand is `…-uncounted`). *Corrected at the build:* this said such rows stand
because "a deferred withdraw has not yet removed" them. No door of this node reaches that state: a deferred
withdraw writes no withdrawal row, the withdraw's applier writes its row and deletes the rows in one
transaction, and a move or countersign arriving after a withdrawal writes none. Only a test fixture builds it,
and db/098's handling of it is defensive (ADR-0125, Not guaranteed).

- **The withdrawn group starts from the withdrawal rows**, never from every move: it reads every row of
  `reattribution_withdrawal` on the node (one per withdraw ever signed; no chart index, and none is added),
  and each row leads to its move by `event_log`'s key. **The uncounted group starts from the overlay rows**
  (`event_reattribution`, one per moved event on the node), grouped by move. *Corrected at the build:* this
  said no index on `by_event` is added (U11); one is added in db/098, because the uncounted predicate, this
  group and the withdraw applier all look rows up by it.
- A withdrawal by the mover, with no countersign naming the move, leaves **no mark** (5a's rule stands: the
  mover changed their mind and knows).
- A countersign takes precedence: a move both countersigned and withdrawn is `returned` / `taken-back`,
  whoever withdrew it. **A countersign that names the move but does not count** (a key of the mover's own:
  another key of the mover's actor, or, from a peer that skipped its door, the mover's key itself) is
  included: it is the trace #1267 leaves after its undo, and the words say it does not count.
- **Lifetime.** `declined` and `returned` are returned only while **no other held, clear, replay-eligible
  move naming any of the same events is newer** than this one, in the overlay's own order (`hlc_wall`,
  `hlc_counter`, `node_origin` in byte order, `content_address`), whatever that newer move's state.
  `cairn_reattribution_moves_naming` (U9) finds the others. It reads every move row (#1298), once per
  `declined` or `returned` candidate, on every read while the mark stands. **`taken-back` follows the slip's
  own rule instead** (db/097's `left`): it is returned while **none of the move's named events held here reads
  inside `p_charts`**. A statement that a later move brings to this chart after all shows its `arrived` mark,
  and the line saying it *is not on this chart* goes. A later move to some third chart does not remove it:
  readers of this chart may have read the statement there. The two `…-uncounted` kinds last exactly as long
  as the predicate holds: a countersign that counts, a withdraw, a rebuild or a newer move that takes every
  event ends them.
- **Keys.** Every object: `move`, `kind`, `mover_key`, `mover_name`, `recorded_at` (the move's), `event_types`
  (of the events concerned that are held here); every kind but `taken-back` adds `basis` and `reason`
  (*corrected at the build:* this said every object; chart B's reader does not learn the reason, section 5, so
  the floor does not send it there). The withdrawn group adds `withdrawn_by_key`, `withdrawn_by_name`,
  `withdrawn_at`. Every kind adds, **when a countersign names the move**, `countersigner_key`,
  `countersigner_name`, `countersigned_at` and `countersign_counts` (false on an `…-uncounted` kind in every
  state this node's doors reach; *corrected at the build:* this said "always false", but in the fixture-only
  state above, a withdrawn move whose rows still stand, a counted countersign gives true). `declined`,
  `returned` and `arrived-uncounted` add `events`. No chart id anywhere.
- **Which row names the person.** The withdrawal: for `declined`, the counted withdrawal **by another actor**
  that this node recorded first; for the other two, the counted withdrawal recorded first. The countersign:
  the naming row this node recorded first, a counted one before one that is not. `…_at` is that row's
  event's `recorded_at`.
- Ordered by the move's `recorded_at`, then `move`, as db/097's read is.
- It casts nothing unchecked and skips sealed and deferred moves, as db/097's read does.

**(d) The CLI finds them.** `cairn-node reattribution-pending` marks each row
 `cairn_reattribution_in_effect_uncounted` is true of: *IN EFFECT ON THIS NODE with no countersignature that
 counts*, and why when a countersign names it (*countersigned with a key of the mover's own*; *corrected at the
 build:* this said *another key of the mover's*, false for the mover's own key, which a peer that skipped its
 door can send). It asks the predicate in a query of its own, as the database's owner: `pending()` is shared
 with the tray (U11) and keeps its shape. Whether the output also names the remedy (withdraw it, which returns
 the statement, then file again) is the builder's call, **only if a test shows the withdraw does that** (a
 remedy naming a command is a claim).

**The window floor.** `SCHEMA_GENERATION` 98, `WINDOW_FLOOR_GENERATION` 98, with a ledger entry whose
`old_window_misses` is *who countersigned a move and since when it has been in effect, that a move was
declined or taken back, and that a move is in effect with no countersignature that counts*.

### 2. `cairn-node`

- `reattribution_marks.rs` (420 lines): `Mark` gains `countersigned: Option<Countersigned>` (`name:
  Option<String>`, `in_effect_at`), read from the three new keys; all three absent is `None`, and a
  `countersigner_key` without `in_effect_at` is an error, never a guess.
- A new module beside it (the file would pass 500 lines otherwise) with `ExceptionMark`, its five kinds, and
  `exception_marks(client, patient)`. It resolves the charts through `notes_pane_charts`, as `marks` does. A
  kind it does not know is an error, never skipped (db/097's rule, for the same reason: a dropped mark hides a
  move).
- `main.rs`'s `reattribution-pending` prints section 1(d)'s line.

### 3. The window

- **One snapshot.** `note_list_impl` reads the exception marks inside the notes' snapshot, after the marks
  (5a's rule: a note is never drawn against marks read at another moment).
- **Placing a mark (the maintainer's choice 1), a pure function in `marks_view.rs` or a file beside it.** A
  `declined`, `returned` or `arrived-uncounted` mark sits on the compound note that holds **any** of its
  events. One that no shown compound holds becomes a line beside the notes, worded by its statement kind
  (`statement_kind`). `taken-back` and `left-uncounted` are always lines beside the notes. A compound shows at
  most one of each kind: the newest by the move's `recorded_at` (as `mark_on` picks today).
- **Views.** A compound gains `move_declined`, `move_returned` and `moved_here_uncounted` (each `words` +
  `reason`); `MoveMarksView` gains one list of lines (`words` + `reason`) for the marks beside the notes. The
  mover's reason stays in its own field, drawn in its own element after a label the window wrote (5a's
  rule). Names are joined into sentences, as a byline is; a key this node cannot name reads *someone not
  enrolled at this node*.
- **`can_move` is unchanged for a declined or returned note**, which can be moved again; filing again replaces
  the mark.
  *Corrected at the build:* this said a note that arrived uncounted can be moved too. It cannot: the rule calls
  its move pending, and db/091 check (e) refuses any local move of a statement a pending move names, so
  `can_move` is false on such a note (ADR-0125).
- **Webview** (`notes_move.js`, 401 lines; a new file if it would pass 500): the three on-note marks beside
  `moved_here`, the lines beside the slips. Cleared with the slips when the chart changes.

### 4. The words

`WHEN` is the notes' own time words for a `recorded_at`. `KIND` is `statement_kind`'s words (*A note*, *An
allergy line*, …).

| Mark | Words |
|---|---|
| On a note that arrived, countersigned | *Moved here from another patient's chart by A, filed WHEN; countersigned by B. On this chart since WHEN₂.* then *Why:* reason |
| Slip, countersigned | *KIND was moved to another patient's chart by A, filed WHEN; countersigned by B. Gone from this chart since WHEN₂.* *Why:* reason. *Move* id |
| Either, `needs` 0 | unchanged (*… by A, WHEN.*) |
| Declined, on the note | *Not moved to another patient's chart: the move was declined by B (recorded here WHEN). Filed by A, WHEN.* *Why:* reason |
| Declined, beside the notes | *KIND was not moved to another patient's chart: the move was declined by B (recorded here WHEN). Filed by A, WHEN.* *Why:* reason |
| Returned, on the note | *Not moved to another patient's chart: the move was countersigned by B (recorded here WHEN) and withdrawn by C (recorded here WHEN). A withdrawal overrides a countersignature. This note may have been readable on the other chart in between. Filed by A, WHEN.* *Why:* reason |
| Returned, beside the notes | the same, starting *KIND was not moved …* and saying *It may have been readable …* |
| Taken back (the destination chart) | *KIND moved here from another patient's chart is not on this chart: the move was countersigned by B (recorded here WHEN) and withdrawn by C (recorded here WHEN). A withdrawal overrides a countersignature. It may have been readable here in between.* |

| Arrived uncounted, on the note | *Moved here from another patient's chart by A, filed WHEN. This node holds no second signature that counts for this move, so it may be returned to the other chart.* then *Why:* reason |
| Arrived uncounted, beside the notes | *KIND was moved here from another patient's chart by A, filed WHEN. This node holds no second signature …* (the same) |
| Left uncounted (the slip's place) | *KIND was moved to another patient's chart by A, filed WHEN. This node holds no second signature that counts for this move, so it may be returned to this chart.* *Why:* reason. *Move* id |

**When the countersign that names a move does not count** (`countersign_counts` false), the clause
*countersigned by B (recorded here WHEN)* reads *countersigned with a key of the mover's own (recorded here
WHEN), which does not count,* (with its closing comma, added at the build: without it *which does not count
and withdrawn by C* read as the countersign being withdrawn), and the two uncounted sentences add *It was
countersigned with a key of the mover's own (recorded here WHEN), which does not count.* No name is joined:
it is the mover's. *Corrected at the build:* both said *another key of the mover's*, false for the mover's own
key, which a peer that skipped its door can send.

`WHEN₂` is `in_effect_at`. The taken-back line shows no reason and no move id: the mover's reason was
written about the other chart's patient, and nothing on this chart can act on the move.

Why the countersigned sentence carries a "since" and not *countersigned by B, 18:30* (#1295's own example):
the time is when this node recorded the countersign, which for a peer's can be long after it was signed (U1).
"On this chart since" is true on every node and is what the reader needs.

### 5. What a reader of each chart can and cannot learn

- Chart A (`from`): that a move of this statement was declined, or countersigned and then withdrawn; by whom;
  when this node recorded each. Not the other patient.
- Chart B (`to`): that a statement of some kind was moved here and is not here; who countersigned and who
  withdrew. Not which statement, not from which chart, not the mover's reason.
- Nobody learns from a mark whether the statement was ever shown on chart B at this node (U8).
- An uncounted move: chart B's readers learn the statement came from another chart and may go back; chart
  A's that one left and may return. Neither learns the other patient.

### Paper-parity benchmark (§1.2) — 5b-2

- **Paper counterpart:** the refiling slip. It carries both sets of initials and the date the sheet went; a
  slip the records officer refused is handed back to whoever wrote it; a sheet filed and then pulled back
  leaves a struck slip in the folder it visited.
- **Steps:** paper N = 0 → architecture M = 0 → window K = 0. No new act: every mark is read with the notes.
  Paper's "hand the slip back" is one act by the officer; here the Decline already signed in 5b-1 is that act.
- **Time + cognitive load:** nothing added to any gesture. Each mark is one sentence, plus the mover's reason
  on its own line. The notes read gains one indexed lookup per countersigned crossing move, one pass over the
  node's withdrawal rows, one over its overlay rows, and one pass over the node's move rows for each
  `declined` or `returned` mark that stands (no worse than db/097's own pass over every move, #1298). A human
  reads the new marks aloud in a RUNBOOK section this slice writes (VoiceOver and keyboard, as §43's marks
  pass). Outside that is a finding to file.

### Not guaranteed (5b-2)

- **Every time in a mark is when this node recorded the event**, not when it was signed. For an event signed
  at another node it is when it arrived, which can be days later after a partition. Two nodes can show
  different times for one move, and a node that received its events from a peer or a restore shows when it
  received them.
- **Two countersigners in a partition:** each node names the one whose countersign it recorded first, so two
  nodes can name different people. Both signed.
- **"May have been readable"**: the node does not know whether a withdrawn move ever took effect here or
  anywhere (U8).
- **An uncounted move that an older build applied (#1265) leaves no mark once it is undone**, by a withdraw
  or a rebuild: no countersign names it, and the node holds nothing that says it ever took effect (U8). While
  it stands it is marked. Recording the undo is not built (#1309). *Corrected at the build:* nothing says it
  took effect, but it is not unmarked: after a rebuild it is pending again and db/097 marks it as waiting on
  both charts, and after a withdraw by anyone but the mover the chart it left shows `declined` (ADR-0125).
- **The tray lists an uncounted move as waiting.** Its Countersign is refused as stale; Decline withdraws it
  and returns the statement (U10). Only the charts and the CLI say what it is.
- **"No second signature that counts" is this node's answer.** Another node, with a different actor registry,
  can count the same countersign (#1267).
- **A deferred move promoted later** took effect at its promotion, which can be after `in_effect_at`.
  *Found at the final review:* "since" can also be later than the truth. For a move that was in effect
  uncounted and was then countersigned, the statement was on the chart before the time shown (ADR-0125, Not
  guaranteed; #1311).
- **A declined mark names whoever signed the withdraw**, and a decline carries no reason.
- **A mover's own withdrawal of a move no countersign names leaves no mark.** When another person declined
  the same move at another node at the same time, the decline is marked (a counted withdrawal by another
  actor exists).
- **A declined or returned mark disappears when any newer move names the statement**, including one its own
  mover then withdrew: the chart can then show nothing.
- **#1293 stands for the old kinds**, and a declined medication, allergy or demographic move shows under the
  notes pane until 5c.
- **A window older than generation 98 works against an upgraded node only as ADR-0111 allows below the floor:**
  it finishes the chart in hand and opens no other. *Corrected at the build:* this said it "is refused by an
  upgraded node", which is true only when it launches.

### Tests (what must be shown, not how)

- The refactor: db/093's rule gives the same four answers as before (its existing tests, unchanged).
- A countersigned move's `arrived` and `left` marks carry the countersigner and `in_effect_at`; a `needs` 0
  move's carry neither; a countersign by the mover's own actor names nobody and marks nothing.
- `in_effect_at` is the later of the two, in both arrival orders.
- Each new kind appears on the right chart and only there; `taken-back` and `left-uncounted` carry no
  `events`, and no kind a chart id (mutate the fixture: a test green on its first run is untested).
- The mover's own withdrawal marks nothing; a decline by another actor marks; a decline plus the mover's own
  withdrawal marks.
- A newer move of the statement, in each state (waiting, in effect, withdrawn), removes `declined` and
  `returned`. `taken-back` goes only when the statement reads on this chart again, and stays through a later
  move to a third chart.
- An uncounted move, in both shapes (overlay rows written under a move with no countersign; a countersign
  that stops counting when the actor registry links its key to the mover's): `arrived-uncounted` on `to` with
  its events, `left-uncounted` on `from` without; **neither waiting kind**; no `arrived`, no `left`. A
  countersign that counts turns them into `arrived` and `left`. A withdraw returns the statement and leaves
  `returned` and `taken-back` in the second shape, and nothing on `to` in the first.
- The CLI's pending list flags exactly those moves.
- Sealed and deferred moves, and a body with a chart or event that is not a uuid, raise nothing and mark
  nothing.
- The window: every sentence in the table, pinned without a database; a mark with no shown compound becomes
  a beside line; the snapshot holds notes, marks and exception marks together.
- The webview: each new mark is **visible** (computed display, no hidden ancestor), not only present in text.
- The window-floor ledger and the guards that pin a new window-facing function.

### Calls made in 5b-2, for the maintainer to check

1. **The countersigned marks say "since WHEN", not "countersigned by B, WHEN"** (U1). #1295's example
   sentence is not used.
2. **The maintainer's lifetime choice is applied to `declined` and `returned`. `taken-back` follows the
   slip's rule**: it stays until the statement reads on that chart again (builder check, question 1).
3. **A countersigned-then-withdrawn move is never called "declined"**, whoever withdrew it.
4. **The taken-back line shows no reason and no move id.**
5. **The person named is the one whose signature this node recorded first** (countersign and withdrawal).
6. **The sentences do not say "without sight of the countersignature"** (#1270's phrase): a peer that skipped
   its door could have seen it. They say what happened and that a withdrawal overrides.
7. **#1293's fallback is built for the new kinds only.**
8. **"A decline plus the mover's own withdrawal" is marked as declined.**
9. **A decline reads *declined by B (recorded here WHEN)***, as the countersign and withdrawal clauses do;
   only 5a's *Filed by A, WHEN* keeps the bare time (builder check, question 2).
10. **db/097's header is reworded** (kinds and released keys final, keys may be added), and its edit lands
    with `db/098` (builder check, question 4).
11. **A countersign that names a move but does not count still makes it `returned` / `taken-back`**, worded
    as not counting; without it #1267's undo would leave no trace (builder check, question 3; the
    maintainer's choice 3).
12. **db/097's waiting kinds stop for an uncounted move**, in place: a behaviour change to a released read,
    landing with generation 98.
13. **The uncounted sentences name no remedy.** A countersign is refused as stale and a withdraw returns the
    statement; which is right is the reader's judgement, and the CLI is where an operator acts.
14. **The tray is unchanged**, and the undo record for #1265's case is left to its own slice (#1309). *Corrected
    at the build:* its decline sentence lost *and moved nothing*, false after declining a move that was in
    effect here uncounted (ADR-0125).

## Design — 5c (revised 2026-12-31; issue #1302): a status light, one move sheet, one countersignature

**Status: APPROVED by the maintainer 2026-12-31**, the 7 days of call 2 included. A builder check against the code was folded in on
2026-12-31 (by reading; nothing was run). It replaces the per-line design of 2026-12-29 (git
holds it), after the maintainer's rulings of 2026-12-31:

1. **The unit is what the author entered, not the line.** Somebody who finds they were in the wrong chart moves
   **all** they entered on it in that session to the correct patient with **one** signature, plus a
   countersignature where one is needed. Every design minimises the human acts asked for.
2. **#1311's ruling 7 reads *Both signatures were recorded here by WHEN₂.***
3. **Administrative status leaves the clinical display.** A small, unobtrusive status light says that a signature
   is missing or something else needs attention. Pressing it shows what is wrong and what resolves it.
4. The shape below (the light, the sheet, the build order, and the two things that stay visible) was agreed in
   conversation the same day.

### Intent

A wrong-chart error is found late, by a tired person, with several entries already made. On paper they pull their
sheets out of the folder and put them in the right one. Today the window moves one note at a time and cannot move an
allergy or a medication at all, and it spreads the moves' paperwork over the clinical page.

### Approaches

1. **One sheet and one light, for every kind of entry. Chosen.** One gesture, one order of checks, one place where
   the paperwork is read.
2. A Move row in each pane, and "move all" added later. The first PR is smaller, and the same thing is built twice.
3. One new event that moves many statements. It would be one signed object, but it changes the wire and the floor
   for something the clinician cannot see: one press can already sign several events (medication sign-off does).

### Build order: four PRs

| PR | What it brings |
|---|---|
| **5c-1** | The status light takes over every move message and the missing note signatures. |
| **5c-2** | The move sheet: notes, allergies and medications, one signature. |
| **5c-3** | The countersigner signs a whole set once, medication lines included. |
| **5c-4** | Unsigned work (the note being written, unsigned medication lines) goes with the move. |

5c-1 and 5c-2 are designed here. 5c-3 and 5c-4 are outlined, and each gets its own design section and approval.

### What the tree says (checked 2026-12-29 and 2026-12-31)

| # | Fact | Where |
|---|---|---|
| L1 | The floor moves a note, an allergy line, a "none known" statement and a medication line whole. The window's own commands move notes only. | db/095, db/096; `move_note.rs` |
| L2 | `submit_move` runs inside its caller's transaction, so several moves can be filed all or none. One key release can sign them all. | `crates/cairn-node/src/reattribution.rs` |
| L3 | A move needs no countersignature when the mover signed or vouched for every event of it, all were recorded in the last 24 h, no dose recorded as given stands, and it is not Tier 3. | db/094 `cairn_reattribution_needs` |
| L4 | **A line somebody else began, which the mover only changed, is one statement.** Moving it takes the other person's work, and this patient's real medicine, with it. | db/095, db/096 |
| L5 | The window remembers this sitting's charts, each with when it was last opened, by the terminal's clock. The idle re-lock and a change of person (*Don't know* after somebody included) end the sitting. It holds five charts. | `whos_here.rs` `Here::sitting` |
| L6 | Who is at the keyboard is a claim, made before any key is released. | `whos_here.rs` |
| L7 | The window reads statements and marks through definer functions. Nothing it may call answers "which statements on this chart did this person begin". | db/062, db/097 |
| L8 | The marks and exception marks cover every kind of statement. Today they are drawn in and beside the notes; an "arrived" or "waiting" mark of any other kind is drawn nowhere (#1293). | `marks_view.rs`, `exception_view.rs` |
| L9 | The dashboard mirrors a fixed list of warnings from the tabs, and does not mirror the moves' (#1402). | `dashboard.js` `ALERT_SOURCES` |
| L10 | The allergy floor joins concurrent corrections into one statement, so one line can be more than one line on screen, possibly naming different allergens. | db/095; `allergy/thread.rs` |
| L11 | A medication line reconciled with another cannot move; only the command line can separate them (#1282). | db/096 section 5 |
| L12 | `recorded_at` is when **this node** recorded an event: a peer's entry arrives with today's time, however old it is. The node that made it is `node_origin`. Which terminal it was made at is recorded nowhere. | db/001 |
| L13 | A note the quarantine timer committed is signed by the node, its writer named as `drafted`. A part one person wrote and another signed names the writer as `drafted`, the signer as `attested`. | `contributor.rs`; `note/commit.rs` |
| L14 | **Withdrawing an uncounted arrival returns only the events the move named.** What was added on the second chart since (a dose given, a correction) stays there. A give apart from its order is shown on neither chart, and the first chart shows the order as still to be given. The door does not check for it. | db/093 section 6b; db/094 section 2; `stat_read.rs` |
| L15 | The floor refuses to move a note while anybody has an addition to it open, at any terminal. | db/070 |

---

### 5c-1: the status light

**BUILT 2027-01-01 (PR #1488), recorded in ADR-0126.** The corrections below say where the build differs.

**Goals.** (1) One light per chart says whether anything administrative is outstanding. (2) Pressing it lists each
item with the button that settles it. (3) The notes, allergies and medications lose every move message but one short
tag. (4) What affects treatment stays visible without a press. (5) A status that could not be read never looks like
"nothing outstanding".

**Non-goals.** Moving the existing *Alerts and warnings* into the light (#1402 keeps that; the light is built so
that a later slice can hand it items). Item-by-item acknowledgement. Any database change.

**Where.** At the right-hand corner of the dashboard's pinned patient head, so it never scrolls away. It is a small
button. Pressing it opens a panel below it, on the page, never a dialog; pressing again, or Escape, closes it.
*Decided at the build:* the panel starts below the whole pinned head, so the patient's name stays in sight; a *Go to*
closes it, because it covered the entry it led to; a press elsewhere does not, because the passphrase for Withdraw is
typed outside it.

**What it shows.** Never colour alone: shape, count and spoken name say the same thing.

| State | Drawn | When |
|---|---|---|
| Red | a filled square, with the count | an entry here may be another patient's (a move waits, or arrived without a countersignature that counts); an entry left without a countersignature that counts; an allergy line, or something whose kind this node cannot tell, waits to arrive |
| Red, *?* | a filled square, *?* | the status could not be read; or a link of this record is in doubt, so the linked charts' entries, still listed under Allergies, were not looked at |
| Amber | a triangle, with the count | a note's signatures are not all well (`notes_face.rs`'s own test, `in_trouble`), or a note here cannot be read, so nobody can say; anything else waits to arrive; a move of an entry here was declined, or a move to or from here was countersigned and then withdrawn, and this node recorded that in the last 7 days, by its own clock |
| Green | a small open circle, no count | nothing above |
| Being read (*added at the build*) | a dotted circle, *…* | before the first answer; spoken *Record status: being read* |

The spoken name is *Record status: 2 things need attention*, *…: nothing outstanding* or *…: could not be read*. The
worst state wins, and the count is of red and amber items together.

**The panel.** Items in two groups: *Needs attention* (red first), then *What moved* (the history, which never
colours the light: what arrived, the slips of what left, and the declined and withdrawn moves older than 7 days that
the node still marks; a move its own mover withdrew leaves no mark). Each item is its sentence, *Why:* and the
mover's reason, the move's id, and what settles it. *Corrected at the build:* what waits to arrive shows no *Why:*
(the reason is free text and could name the allergen or the other patient), nor does what was taken back (ADR-0125).

| Item | Buttons |
|---|---|
| A move from this chart waits | **Withdraw the move** · **Go to the entry** |
| An entry arrived without a countersignature that counts | **Withdraw the move**, for its mover only (#1311 ruling 3; below) · **Go to the entry** |
| An entry left without one | none; it says who may settle it, and where (the front door's tray) |
| Something waits to arrive | none; it says *Someone who may countersign finds it at the front door, under "Moves waiting for a second signature".* (5c-3 makes it a button) |
| A note's signatures are not all well | **Go to the note**, where its own words say what is wrong and **Sign off this note** stands when that settles it |
| A note here cannot be read | none; it says how many |
| Declined, or countersigned and then withdrawn | **Go to the entry**, on the chart that holds it |

*Go to the entry* opens its tab with focus on it. It is not offered when no row on screen holds the entry; the
sentence then names its kind, so nothing is dropped (#1293). *Decided at the build:* rows are notes and allergy lines;
a medication line has no *Go to* and no tag until 5c-2. A note is one item, named by the writer and time of its first
part, however many of its parts are in trouble.

**What stays on the page:**

- **The tag.** An entry a move waits to take, or that arrived without a countersignature that counts, carries *may
  be another patient's* on its row, in the notes and allergy lists (the medication list in 5c-2). It is a button that
  opens the panel at that item.
- **The alert.** While an allergy line waits to arrive, the dashboard's alerts say *An allergy line is waiting to be
  moved here from another patient's chart.* The allergen is not named (ADR-0118). A waiting "none known" statement
  raises no alert. *Corrected at the build:* ADR-0118 does not say this; ADR-0126 decision 5 does, with its reason:
  what waits is another patient's until a second person agrees. Several waiting lines give one alert, which opens the
  newest. The two alerts of this section stand first in the list.
- **The failure.** When the status cannot be read, the alerts say *Whether an entry here may be another patient's
  could not be read.* The notes and allergies are drawn as usual, with no tag. *Decided at the build:* when the notes
  pane itself cannot read the marks, it still draws the notes, and offers Move on none.
- A note's own byline, *went in unsigned* included: who stands behind the words is part of reading them.

**One read.** One command reads the marks, the exception marks and the notes' owed signatures in one snapshot, over
the charts the notes pane uses (while a link is in doubt, the opened chart alone). It answers the state, the items in
words, and the ids of the events on this chart that carry the tag. It is read whenever the chart is read and after
every act. The page puts tags on whichever rows hold those ids, again after any pane redraws itself. An allergy row
holds its older versions', de-label's and withdrawal's ids too (`allergy_shows`, which moves from the tray to
`allergy_pane.rs`). The slips, the marks and the exception lines leave the notes pane. *Corrected at the build:* not
after every act. It is read whenever the notes are read, asked for after the notes, allergies and medications (the
window has one connection, and clinical content comes first), and after an allergy act; a stat dose given or struck, a
set-aside version settled and medication lines signed do not read it again when they succeed.

**Withdraw** is today's command with three changes. It takes a waiting move from this chart, or an uncounted arrival
on it, of any kind, and no other item. Its outcome says what happened: *The move was withdrawn. KIND stays on this
chart.*, or for an uncounted arrival *The move was withdrawn. KIND has gone back to the other chart.* And for an
uncounted arrival (L14):

- the button is there only when *who's here* names the mover; anybody else reads *A, or somebody who may countersign,
  can withdraw it*. *Reworded at the build:* *It can be withdrawn by A, when named under "Who's here?", or by
  somebody who may countersign, at the front door under "Moves waiting for a second signature".* (a mover who had not
  named themselves read their own name and saw no button; the middle words are left out when this node cannot name
  A);
- **if anything has been added since the move, it is refused before the key**, naming what was added: *A dose was
  recorded on this chart since. Withdrawing would leave it behind.* The way out is a new move, not a withdrawal, and
  an uncounted arrival cannot be moved until it is settled, so the sentence says to ask whoever runs the node.
  *Decided at the build:* it refuses too when the node cannot read the statement, and so cannot tell whether it grew.
  And it refuses while somebody's unsigned work on this chart, or on a chart linked to it, refers to it: *Someone is
  still writing an addition to it, on this chart or one linked to it. Withdrawing would leave that behind. Ask them to
  discard it: once it is signed, the move cannot be withdrawn here.* *Someone is still writing a medication line that
  refers to it, on this chart or one linked to it. Withdrawing would leave that behind. Ask them to remove it: once it
  is signed, the move cannot be withdrawn here.* A waiting move is never refused for unsigned work. *Known gaps*
  (#1490): it does not see an addition this node holds but cannot open, a medication line reconciled with another
  since, or anything recorded, or begun, between the check and the signature; the tray's Decline and the command line
  make none of these checks. No check here, in the window or in the door, sees what was recorded or is being written
  at another node and has not arrived, or words typed at a terminal that has not saved them yet.

While a note is open in the editor, or another act is in flight, the panel's act buttons are down, as the notes' are
today.

**The words.** `KIND` is the statement's words. `StatementKind` gains *A "none known" allergy statement* (all types
`clinical.allergy…`, one of them `clinical.allergy-none.asserted`, none `clinical.allergy.asserted`): "an allergy
line was moved" says the opposite of what a "none known" was. The tray treats it as it treats an allergy line.

| Item | Sentence |
|---|---|
| arrived | *KIND was moved here from another patient's chart by A, recorded here WHEN.* |
| slip | *KIND was moved to another patient's chart by A, recorded here WHEN.* |
| either, countersigned | *…by A, recorded here WHEN; countersigned by B. Both signatures were recorded here by WHEN₂.* |
| waiting here | *KIND is waiting for a second signature before it moves to another patient's chart. Filed by A, recorded here WHEN.* |
| waiting to arrive | *KIND is waiting to be moved here from another patient's chart. Filed by A, recorded here WHEN.* |
| taken back | *A move of KIND to this chart was withdrawn: it was countersigned by B (recorded here WHEN) and withdrawn by C (recorded here WHEN). A withdrawal overrides a countersignature. It may have been readable here in between.* |
| declined, returned, uncounted | today's sentences, with *recorded here WHEN* for *filed WHEN*, naming the kind for *this note* |

The front-door tray's *filed WHEN* becomes *recorded here WHEN* too (#1311 ruling 1).

**Paper-parity benchmark (§1.2) — 5c-1**

- **Paper counterpart:** the ward clerk's coloured flag on the spine of the folder; the slips and unsigned sheets
  are behind it.
- **Steps:** paper N = 2 (see the flag, turn to the flagged sheet) → architecture M = 1 (a read) → window K = 1
  (press the light).
- **Time + cognitive load:** ≤ 5 s from opening the chart to naming what is outstanding; no reading needed when it is
  green. RUNBOOK §47, run by a human.

**Tests (what must be shown) — 5c-1**

1. Each state from each kind of item, and the worst wins. A failed read, a doubted link, an unreadable note and a
   waiting move of unknown kind are never green. Mutated once.
2. Every mark and exception mark of every kind of statement gives exactly one item, and the light's payload for the
   chart something left holds no event id of it and no chart id.
3. The tag is on the right rows, on an older allergy version and on both current versions of one line included; it
   survives an unrelated allergy write; a doubted chart's line has none.
4. The alert: for an allergy line, not for "none known"; the failure sentence is in the alerts.
5. Withdraw: refused before the key for a move that is not this chart's, and for a declined or arriving one;
   accepted for an allergy line's and a medication line's. For an uncounted arrival: its own outcome sentence, no
   button for anybody but the mover, and **a stat order given since it arrived is not withdrawn**.
6. In the page, by computed visibility: nothing but the tag is left in the panes; keyboard and focus; a reason with
   markup or a newline is drawn as text.
7. Every sentence above; no *filed WHEN* left in a move sentence.

---

### 5c-2: the move sheet

**BUILT 2027-01-02 (PR #1494), recorded in ADR-0127,** whose "Calls made" say what the build decided beyond this page.
The build differs from it in four things: the sheet also names unsigned work among what *stays*; a note is placed in
the opening it was started in; an opening in which the author did anything at all keeps an earlier one from being
ticked, though it holds nothing to tick; and a sheet read again ticks nothing new, names what came unticked, and says
*Sign it, then tick it here, and it can move too*.

**Goals.** (1) One press of **Sign and move** moves everything the author entered while they had this chart open.
(2) The same sheet moves a single entry of any kind. (3) Nothing that was on the chart before them is taken along by
that press. (4) All of it is filed or none is. (5) The move says what else to look at on the right chart.

**Non-goals.** Demographic entries and what a registration wrote (#1211). Reconciled lines (#1282). Undoing the
author's changes to other people's entries. A basis other than `misfiled`. Unsigned work (5c-4).

**Anti-goals.** *This patient's own medicine leaving with the mistake* (L4). *An allergy that vanishes silently.*
*An entry left behind without a word.*

**Two ways in, one sheet:**

- **Wrong chart?**, a small button beside the patient's name. The sheet opens with the entries of one opening ticked (below).
- **Move to the correct patient**, on a note, a live or de-labelled allergy line, a "none known" statement or a
  medication line. The sheet opens with that entry ticked, whoever wrote it, and the author's others below, unticked.

```
Move to the correct patient                                          [Cancel]
 To:  ( ) JONES, Marie   51 y   opened here 13:55      Another patient: [      ]
 Entered by Dr A when this chart was open from 14:01
  [x] Progress note 14:02 · Chest pain, onset 2 h …
  [x] Allergy: penicillin, rash
  [x] Amoxicillin 500 mg three times a day
        also holds: dose recorded as given 14:10, Nurse B
        Who received the dose recorded as given 14:10?
        ( ) the patient on the other chart  ( ) this patient  ( ) not known
 Entered by Dr A earlier                                        [Tick these]
  [ ] Progress note 09:15 · …
 Stays on this chart: put right here
      Warfarin: you stopped it. It was here before.                  [Go to it]
      Anything you changed under Identity stays too.
 Why: [Filed in the wrong chart]   This reason is shown on both charts. Do not name the patient.
 Everyone who can read the other chart will be able to read these.
                                                              [Sign and move 3]
```

**What is listed.** The entries are the floor's statements, each on one line with a tick.

- **By whom:** the person named under *who's here*. When nobody is named, *who's here* asks first, as it does for a
  note. This only fills the list. Who signs is the strip's, and the floor judges the signature.
- **Entered by them** means all of:
  - they **wrote** the statement's beginning: named on it as `authored`, or as `drafted` when somebody else or the
    timer signed it (L13). Signing for a nurse's words does not make them the doctor's entry;
  - it **is** a beginning: a note that adds to nothing, an allergy that corrects nothing, a medication that restores
    nothing. When the beginning is unreadable, or on another chart, the first event left may be the mover's own stop
    or correction of somebody else's medicine, so the statement stays;
  - it was recorded in the last 24 h (the floor's window) **and made at this node** (L12).
- **What else it holds.** Every event in it by somebody else is named under it, by what, who and when. It moves too,
  and the floor then asks for a countersignature.
- **Ticked:** the entries of **one** opening of the chart, the latest in this sitting that holds any. A clinician who
  wrote a correct note at 09:05 and came back by mistake at 09:30 gets the 09:30 entries ticked and the 09:05 note
  not; and coming back again to put it right changes nothing. Each earlier opening is its own group with **Tick
  these**. The sitting keeps each opening's start and end, on the node's clock, because the entries' times are the
  node's. A chart the sitting no longer knows (L5) has one group, unticked.
- **Stays on this chart:** any other statement holding something of theirs from the last 24 h. It says what they did
  (*you stopped it*, *you added to it*, *you corrected it*) and offers *Go to it*.
- **Cannot be moved,** in the same group with its reason: already waiting to move; arrived uncounted; reconciled with
  another line (*separate them first, at the node's command line*); somebody is adding to it now (L15); a note part of
  which cannot be read here. It is never ticked, so it never holds the others back.
- When the chart holds allergy or medication events this node cannot read, one line says that part of what is moved
  may stay behind.
- An allergy entry that is several current lines (L10) lists each under the one tick.
- A line with doses recorded as given names each and asks who received them, with nothing preselected (ADR-0122).
  Any answer but *the patient on the other chart* unticks it and shows the floor's remedy.
- A single entry opened by its own **Move** is ticked whoever began it, whenever, and wherever it was made.
- An unsigned note or medication line of theirs is named: *Not signed yet, so it stays here. Sign it first and it can
  move too.* (Until 5c-4.)
- A last line says what the sheet never holds: *Anything you changed under Identity stays too.*

**The destination** is as today: this sitting's other charts, or a search. Nothing is preselected; that is the safety.
**Sign and move** is down until a destination is picked, something is ticked and every dose question is answered.

**The press.** One command, in `move_note.rs`'s order: the chart on screen, a readable request and a reason, the
destination, every entry, and only then the key. Each entry is sent with the events it was drawn from. If the
floor's statement now differs, or an entry is no longer on this chart, nothing is filed, the key is not asked for,
and the sheet is read again saying which changed. Then all the moves are signed and submitted in one transaction, in
chart order so that two such sets cannot block each other. If the floor refuses one, none is filed and the refusal
names the entry in words. A commit with no answer is *NOT known* for the whole set (#814).

**The outcome** stands on the page with focus: *Moved 3 entries.*, or *Moved 2 entries. 1 waits for a second person's
signature:* with that entry and the floor's reasons, and **Open NAME**. What needs no countersignature moves at once,
so an allergy is not held up by a dose.

**Medicines on the right chart.** A moved line skips the allergy check a newly written one meets. After the move the
window runs the medication list's own allergy check on the destination and names each moved medicine it marks, and
each medicine already there that a moved allergy marks: *Check on NAME's chart: amoxicillin, against their allergy to
penicillin.* If the check could not be made, or not for one of them, it says so. **When an allergy of the set still
waits, it says that the check did not include it.** It changes nothing and holds nothing up.

**Database.** One new read for the window, in a new file `db/099`: for a set of charts, a person's key and a time,
each statement on those charts holding an event that person signed or wrote since then, with its events, their types,
writers, times and nodes, its medication threads, whether its beginning is held and is a real one, its standing given
doses, and why it cannot move if it cannot. "Wrote it" is a new question; the floor's "signed or vouched for" (which
decides the countersignature) is a different one and is not reused for it. Generation 99,
window floor 99, `REVOKE` from `cairn_agent`. No new event type, no change to any door.

**What replaces what.** The sheet replaces the Move row under each note; `notes_move.js` goes. The medication rows
gain the tag of 5c-1.

**Paper-parity benchmark (§1.2) — 5c-2**

- **Paper counterpart:** taking one's sheets out of the wrong folder, putting them in the right one, and leaving a
  signed line where they were.
- **Steps:** paper N = 3, however many sheets → architecture M = 1 (one signature; each statement is its own signed
  event, which costs no act) → window K = 1 (*Wrong chart?*: pick, sign, press). Each dose recorded as given adds one
  answer, which paper needs too.
- **Time + cognitive load:** ≤ 15 s from pressing *Wrong chart?* to three entries moved, with the destination in the
  list and no typing but the passphrase. RUNBOOK §48, run by a human.

**Tests (what must be shown) — 5c-2**

1. As `cairn_window`: a note, an allergy with a correction and a medication line move with one signature; each has its
   slip and arrival. One refused by the floor leaves all where they were. Mutated once.
2. **A medicine somebody else began, stopped by the mover this sitting, is not tickable and does not move** by
   *Wrong chart?*; nor when its beginning cannot be read here. A nurse's note the mover signed is not the mover's. The
   mover's own timer-committed note is.
3. A line the mover began and a nurse gave a dose of: ticked, names the nurse's dose, asks who received it, waits; the
   rest move at once. A note a nurse is adding to is not ticked, and the rest move.
4. Ticked by default: one opening; a correct note from an earlier opening of the same sitting is not; reopening to
   put it right; a sitting that has forgotten the chart; a terminal whose clock is wrong; **a peer's old entry that
   arrives while the chart is open is not listed**.
5. Two current allergy lines of one statement are both named before the press. A statement changed since it was drawn
   is refused before the key.
6. The new read answers no chart outside those asked for, and is refused to `cairn_agent`.
7. The clash sentence both ways, when the check fails, and when the allergy that would clash still waits.
8. In the page, by computed visibility: no destination preselected; the button's count; *Cancel*, Escape and focus;
   nothing else can be signed while it is in flight.

---

### Outline — 5c-3: one countersignature for the set

**Superseded by *Design — 5c-3* below (2027-01-02),** which differs from this outline in three things: the group's
key also holds the basis; a medication line's superseded entries are named, not drawn (the maintainer's choice); and
Decline checks what the light's Withdraw checks before it undoes a move that is already in effect.

- The tray groups waiting moves by mover, *From* and *To*. No wire change is needed. Opening the group draws every
  entry, each ticked; **Countersign 3** or **Decline 3** acts on the ticked ones drawn, in one transaction. A move
  that joined the group after it was drawn is not signed.
- Medication lines are drawn there, with the mover's dose statement. **To settle:** the panes keep one winning row per
  thread, so a line's superseded entries are in the move and on no screen.
- The light's *waits to arrive* and *waits to leave* items gain a button that leaves the chart and opens the tray at
  that group.
- The tray's sentence for an uncounted move (#1311 ruling 6).
- Until this is built, a move of a line with a dose recorded as given is countersigned at the command line.

### Outline — 5c-4: unsigned work goes too

The commonest moment to notice the wrong chart is while writing. The author's own unsigned note and medication lines
appear on the sheet, ticked, and arrive on the right chart still unsigned. **To settle:** whether anything is left on
the first chart (a discarded note leaves a signed marker, a deleted medication line leaves nothing); a note other
people also wrote in; a draft already open on the destination.

### Not guaranteed (5c-1 and 5c-2)

- **What was done because of the wrong entry is not undone:** a drug withheld or given, a signed override reason
  (#1283).
- **The first chart may read "not yet asked" for allergies afterwards.** That is true, and somebody must ask.
- **Until a waiting move takes effect, the right chart lacks the entry.** An allergy raises the alert, without its
  name.
- **An addition to somebody else's note cannot move alone;** nor can a note be retracted (#1226).
- **Demographic entries made on the wrong chart are not on the sheet;** its last line says so (#1211).
- **"This sitting" is one terminal's memory, and an entry does not say which terminal made it.** Entries the same
  person makes at another terminal while the chart is open here are ticked with the rest. An entry older than 24 h, or
  made at another node, moves only by its own *Move to the correct patient*.
- **A dose recorded on the second chart in the moment between the check and the withdrawal** is still left behind
  (L14). Only a check in the floor closes that, for the tray's Decline and the command line too:
  #1490.
- **Two medication lines the author reconciled or separated** stay so; that act is in no statement.
- **A discarded note's marker stays where it is.**
- **The tag and the row are two reads;** for a moment after a peer's event arrives they can disagree.
- An entry this node cannot read stays behind (#1277, #1269).

### Left to the builder

File layout (every file under 500 lines), CSS, how the sheet reuses the panes' words for each entry, the names of the
commands. Every string reaches the screen through `textContent`; every new command is registered and invoked.

### Calls made here, for the maintainer to check

1. **Red** is for what may mislead treatment and for "could not be read"; **amber** is for paperwork.
2. **A declined move keeps the light amber for 7 days,** then becomes history. Without a limit it would never go out,
   because nothing records that anybody has seen it.
3. **A note that needs a signature lights amber;** the existing *Alerts and warnings* are left as they are.
4. **"Mine" means the person who wrote the beginning of the line.** Anything else they touched is listed, not moved.
   **Ticked** means one opening of the chart, the latest that holds any of their entries.
5. **What can move at once does,** and only the rest waits.
6. **The allergy check runs after the move, on the right chart,** and only informs.
7. **Unsigned work is a fourth PR.** Until then a half-written note must be signed before it can move.
8. ADR-0126 (spec v0.128) records 5c-1 and #1311's rulings 1, 2, 3 and 7; ADR-0127 (v0.129) records 5c-2.

## Design — 5c-3: one countersignature for the set (2027-01-02; issue #1302)

- **Status:** APPROVED by the maintainer 2027-01-02 (PR #1502). Nothing of it is built. A fresh reviewer's builder
  check and fact check are folded in.
- **The maintainer's choice (2027-01-02):** the tray shows a medication line as the move sheet shows it to the
  mover, and then names every event in the move by what it is, who made it and when, without its content. The
  window shows a line's earlier doses on no screen today; that is #1501 and is not built here.

### Intent

One *Sign and move* can leave three entries waiting. Today the countersigner opens three rows and types a passphrase
three times, and a medication line among them cannot be countersigned in the window at all. On paper the records
officer is handed the bundle with one slip, reads each sheet against both folder labels and initials the slip once.

### What the tree says (checked 2027-01-02, and again by a fresh reviewer)

| # | Fact | Where |
|---|---|---|
| M1 | The waiting list gives each move's mover key, both charts, basis, reason, events and whether it is Tier 3. Nothing on the wire ties the moves of one *Sign and move* together: each is its own event. | db/094 section 3; ADR-0127 |
| M2 | A countersign or a withdraw is filed inside its caller's transaction, as a move is. The commands that exist wrap one each. | `reattribution_followup.rs` `submit_followup` |
| M3 | Each follow-up ticks the node's clock first, which holds the one clock row until the commit. The door then takes the move's lock and both charts' locks. | `submit_followup`; db/094 section 2 |
| M4 | The door refuses a countersign when a named event no longer reads under *From*. So a move already in effect without a countersignature that counts (#1265, #1267) cannot be countersigned at this node. It can only be withdrawn. | db/094 section 2, check (3) |
| M5 | The tray offers Countersign only for a note, an allergy line or a "none known" statement. | `countersign_tray/detail.rs` `drawable` |
| M6 | A medication row shows the drug, the current dose and directions and its state. No screen of the window shows an earlier dose (#1501). A line reconciled with another is ONE row that carries both lines' threads. | `cairn-gui-tab-medications` `row_view.rs` |
| M7 | The window may ask the move sheet's read for ONE statement, whoever made it (`p_staff` NULL, `p_named` its first event): each event's id, type, when THIS NODE recorded it, when a dose was given, and the names of its contributors other than the recording node (the people who attested it; never the signing key, and no roles); its medication threads; its standing given doses. An event with no such contributor names nobody. The call also computes parts the tray throws away, and reads every move on the node once per statement. The words for each kind of event exist, in functions private to the sheet. | db/099 sections 2 to 4; `reattribution/sheet_words.rs`, `sheet_view.rs` |
| M8 | The window may read which moves are in effect without a countersignature that counts: the mark carries the move's id and, on *To*, the events that read there. The read marks a move only when exactly one of its two charts is among those asked for. The test itself (db/093) is not the window's to call. | db/098 `cairn_reattribution_exception_marks` |
| M9 | The tray's Decline asks only whether the move still waits. The light's Withdraw also refuses an arrival that has grown or is being added to. Those checks take a chart's id; only the command around them is tied to the chart on screen. Their sentences say *this chart*. | `countersign_tray/act.rs`; `reattribution/withdraw.rs` |
| M10 | The light's items for what waits to arrive, and for what left or arrived without a countersignature that counts, name the tray in words. The item for what waits to leave does not. None has a button that goes there. Every item of a move carries the move's id. | `record_status/view.rs` |
| M11 | After a move, the medication list's allergy check runs on the destination, for what moved at once, in a hold of the connection of its own. Nothing runs it when a waiting entry arrives later by countersignature. Its sentences say *the other chart*. | `reattribution/after_move.rs` |
| M12 | Withdrawing a move in effect deletes its overlay rows and then re-runs every other move in effect that names the same events. So the entry goes back to *From* unless another move holds it too. | db/093 section 6b |
| M13 | Leaving a chart re-reads the tray, which clears an open list. *Find another patient* does not say whether the chart left; `closeChart` does. | `leave_chart.js`; `countersign_tray.js` |
| M14 | A peer's duplicate of a move is admitted as stated, so two waiting moves can name the same entry. The door countersigns one and refuses the other as stale. | db/094 section 3; check (3) |

### Goals

1. One press countersigns every entry of a set that the countersigner has read. One press declines them.
2. A medication line can be read and countersigned in the tray.
3. Nothing is signed that was not drawn, as it was drawn. An entry that joined the group after it was drawn is not
   signed, nor one whose words or reasons for care would now be drawn differently.
4. All the ticked entries are filed, or none is.
5. The light's items about a move that waits, or lacks a countersignature that counts, get a button that goes to it.
6. A move already in effect is said as that (#1311 ruling 6), and declining it does not strand what was added since.

### Non-goals

A set id on the wire. A check in the database door for #1490. Showing a line's earlier doses (#1501). Unsigned work
(5c-4). Ending the uncounted state (#1309). Demographic entries (#1211). A reason for a decline (ADR-0124 call 4).

### Anti-goals

*A countersigner signing for an entry they never saw.* *One press declining a set when one entry was meant.* *A
count on a button that is not the number of entries the press acts on.*

### Approaches

1. **Group in the window; several follow-ups in one transaction. Chosen.** No wire change and no change to any
   database function.
2. A set id in the move's body. "The set" would be exact. It changes the wire for something no reader can see, every
   older move lacks it, and a peer's is unchecked.
3. One row per move as today, with the key held across presses. It saves passphrases and nothing else: three
   presses are three acts, and a key left open at the front door is what ADR-0124 decision 9 closed.

For a medication line the maintainer chose between three: **the move sheet's line plus every event named**
(chosen); every event worded from its body, earlier doses included (keeps ADR-0124 decision 6 whole, and needs the
read #1501 asks for); or Countersign only for a line whose every event a list already shows (leaves a line with a
dose change at the command line).

### The group

The tray lists **groups**. A group is the waiting moves with the same mover's key, the same *From*, the same *To*
and the same basis. Tier 3 depends on exactly the two charts and the basis (db/094 section 1b), so a group is
Tier 3 whole or not at all. A group stands where its first move stood in the node's order (Tier 3 first).

```
Moves waiting for a second signature (4)
 ▸ A note · moved by Dr C · recorded here 09:40
 ▾ 3 entries · moved by Dr A · recorded here from 14:12
     From:  SMITH, John    62 y  …                                          [Open]
     To:    JONES, Marie   51 y  …                                          [Open]
     Basis: filed in the wrong chart        Why: Filed in the wrong chart
     [x] A note · recorded here 14:12
           today 14:02 · signed by Dr A
           Chest pain, onset 2 h …
     [x] An allergy line · recorded here 14:12
           recorded 2027-01-02 · signed by Dr A
           Penicillin: rash
     [x] A medication line · recorded here 14:12
           Amoxicillin, 500 mg — 500 mg three times a day
           In this move, named here and not shown in full:
             the entry itself, recorded here 14:05, Dr A
             a signature, recorded here 14:05, Dr A
             a dose recorded as given 14:10, Nurse B
           The mover states that the patient on the "To" chart received every dose recorded as given.
                                                    [Countersign 3]  [Decline 3]
```

- The tray's count stays the number of waiting moves. A group's summary is *N entries · moved by A · recorded here
  WHEN*, with *from* before the earliest time when the times differ.
- **A group of one reads as a row does today:** its summary names the kind, it has no tick box, and its buttons are
  **Countersign** and **Decline**.
- Opened, a group shows both patients once, the basis, the Tier-3 reasons, and *Why:* once when every entry gives the
  same reason, else under each entry.
- Every entry is drawn when the group is opened, in ONE snapshot. Each entry that can be countersigned has a tick
  box, **ticked**. The countersigner reads and unticks; nothing else is preselected for them.
- **Countersign N** and **Decline N** act on the ticked entries, and N is their number. With none ticked both are
  down.
- An entry that cannot be countersigned here has no tick box. It shows its reason (ADR-0124 decision 6's sentences,
  or one of this section's) and a **Decline** of its own, which is today's single decline. So the group's Decline
  never takes in an entry the countersigner did not tick.
- **Two waiting moves that name the same entry** (M14) cannot both be countersigned, and one refusal would stop the
  whole set. Neither has a tick box. Each says *Another waiting move names this same entry. Decline one of them, and
  the other can be countersigned.*
- **When the group cannot be read** (the read fails or runs past its limit), the group says so, with the error. Its
  entries are still listed, by kind and time, from the list. None has a tick box; each keeps its own Decline
  (ADR-0124 decision 7: a read that fails must not hold a decline hostage). The medication entries' read is given
  the move sheet's limit (8 s), inside the 15 s the whole hold of the connection may take.

### A medication line

Read in the group's snapshot: the medication list of *From* (`list_patient_medications`, `build_view`), and the
move sheet's read of the line's statement (M7). It is drawn as:

- **the line the move sheet shows the mover** (`sheet_view.rs` `words_of`: drug, dose cell, state), one per row the
  line stands as. The mover and the countersigner sign for the same words;
- *In this move, named here and not shown in full:* then **every** event of the move, the line's beginning
  included: what it is (the sheet's words), *recorded here WHEN* (a dose by when it was given, as the sheet says it),
  and who the node names on it. The stop that a given stat dose signed with it is not a line of its own
  (`completed_by_a_dose`), and counts as named through its dose. An event on which this node can name nobody says
  *nobody this node can name*, never *someone not enrolled at this node*: the read names attesters, and an event may
  have none (M7);
- the mover's statement of who received a dose recorded as given, as today (#1284).

It can be countersigned when all of these hold; the first that fails gives the sentence:

1. every event of the move is held and can be opened (*…cannot be read on this node…*, today's);
2. the statement is still the move's set (*This has changed since the move was filed…*, today's);
3. at least one row of the list stands for the statement's threads, and every event is of a kind the sheet's words
   know (*Part of what this move names is not shown on the chart…*, today's). An event of a type this build cannot
   name is never signed for as *another entry*;
4. **no row that stands for it carries a thread outside the statement** (M6). Such a row is two lines recorded as
   the same drug, and its words may be the other line's. It says the floor's own reason before the key: *It is
   recorded as the same drug as another line: separate them first, at the node's command line.*

**This changes ADR-0124 decision 6 for medication lines only:** "drawn, or shown through a drawn row" gains a third
way, *named*. Notes and allergy lines keep the rule as it is. The new ADR says so, and says what it costs: the
countersigner does not see an earlier dose, a superseded signature or a drug code (#1501).

### The press

**What was shown goes back with the press.** The read gives the group's Tier-3 reasons and each entry's words a
fingerprint (the words themselves, or a digest of them; the builder's choice). The page sends the ids of the ticked
moves, each with its fingerprint, and the group's.

**Countersign N**, in ADR-0124 decision 6's order, over the whole set:

1. Fixture mode refuses.
2. In ONE snapshot each ticked move is read as an opened row is: it still waits; it can be countersigned (the tests
   above); and its words, and the group's reasons for care, are what was shown. If one fails, nothing is signed, the
   key is not asked for, the group is read again, and the outcome names the entry (its kind and time) and the
   reason: today's sentences, or *This is not what was shown when the group was opened. It has been read again.*
3. The key, once.
4. One transaction files a countersign per move, in the order of the moves' ids. If the floor refuses one, none is
   filed. A fault that is not the floor's verdict names no entry. A commit with no answer is *NOT known* for the
   whole set (#814).

A move that joined the group after it was drawn was never sent, so it is not signed. The tray is read again after
every act, and the newcomer is then listed.

**A refusal by the floor** reads *Nothing was countersigned. The node refused KIND, recorded here WHEN:* and the
floor's sentence. The floor judges the signer and the mover's key at the first entry it meets (db/094 checks (5)
and (6)), and those hold for every entry of a group. Its sentence then says whom it is about (*the mover cannot
countersign their own move…*), so the lead names where it was raised and does not say that unticking helps.

**Decline N** is the same with a withdraw per move. Its step 2 asks that each still waits, and that none is already
in effect (below); it reads neither words nor panes (ADR-0124 decision 7).

`cairn-node` gains one function beside `countersign_move` and `withdraw_move`: the follow-ups of one kind for a
list of moves, in one transaction. It fails in two ways, as `reattribution_set.rs` does: the floor refused the entry
at an index, or a fault that names no entry (which carries the unknown-commit marker when the commit got no answer).

**Locks.** Two local sets never meet: each waits at the node's clock row before it holds any lock (M3). After its
first follow-up a set holds both charts' locks while it asks for the next move's lock, which is the order ruling R7
forbade for a single follow-up. **Corrected 2027-01-02, after approval, by the review of the first task:** this
section said that a set "opens no new pair of transactions that stop each other". That was wrong. A peer's
follow-up of one of the set's later moves, being applied, holds that move's lock and asks for the charts the set
holds, while the set asks for that move's lock. The moves of a group share both charts, so this is the cycle R7
closed, open again across a set. The database detects it and stops one side (40P01), which writes nothing. If it is
the set, none of it is filed and the outcome says so, naming no entry. If it is the peer's event, the sync applies it
again. Closing it needs every move's lock taken before the first follow-up, which the window may not do without a
database change: #1503. The two comments that say every path takes the move's lock before the charts' (db/093 near
its cycle list, db/094 section 2) say this.

**The outcome** stands outside the tray, as today. *Countersigned 3 entries. They now read on the "To" chart.*, or
for each entry that does not, its kind and time with ADR-0124 decision 8's line (*It still reads on the "From"
chart.*, …). *Declined 3 entries. The moves were withdrawn.*

**Medicines on the "To" chart.** A countersigned medication line arrives without the allergy check a newly written
one meets, and so does an allergy that arrives beside a medicine already there. 5c-2 runs that check only for what
moved at once (M11), so for an entry that waited nobody is told. After a countersign is recorded, and after the act
has let go of the connection, the tray runs 5c-2's check (`check_after`) on *To* for what now reads there, with
nothing given as still waiting. What it finds is drawn as the move sheet draws it (each medicine with the
medication list's own warnings, and the medicines it could not check), under *Check these medicines on the "To"
chart:*. When the check cannot be made: *What arrived could not be checked against the allergies and medicines on
the "To" chart. Look at both there.* The move sheet's own sentences say *the other chart*, which at the front door
could be either. It changes nothing and holds nothing up.

### A move already in effect

The tray asks the exception marks of each group's *To* chart, alone (M8), which of its moves are in effect without
a countersignature that counts. Such an entry:

- says *This move is already in effect here without a countersignature that counts. Declining withdraws it, and the
  entry goes back unless another move holds it too.* (#1311 ruling 6; M12), and never *This has changed since the
  move was filed*;
- is drawn as that sentence alone: its events no longer read on *From*, and **Open** on the *To* chart leads to the
  light, which lists it with *Go to the entry*;
- has no tick box, because this node's door refuses to countersign it (M4), and a **Decline** of its own.

**Every decline asks first whether its move is in effect,** the single one and each of **Decline N**'s, by that same
read, before the key. **Decline N** is refused when one of its moves is: the group is read again and that entry
loses its tick box. A single **Decline** of such a move then makes the checks of the light's Withdraw (ADR-0126) on
the *To* chart, and is refused before the key with that command's sentences, said for the front door:

| When | Sentence |
|---|---|
| a dose was given there since | *A dose was recorded on the "To" chart since. Declining would leave it behind. Ask whoever runs the node.* |
| anything else was added since | *Something was added to it on the "To" chart since. Declining would leave it behind. Ask whoever runs the node.* |
| an addition to it is being written | *Someone is still writing an addition to it, on the "To" chart or one linked to it. Declining would leave that behind. Ask them to discard it: once it is signed, the move cannot be declined here.* |
| a medication line that refers to it is being written | *Someone is still writing a medication line that refers to it, on the "To" chart or one linked to it. Declining would leave that behind. Ask them to remove it: once it is signed, the move cannot be declined here.* |
| the statement cannot be read | *Whether anything was added to it since cannot be read here, so the move was not declined. Ask whoever runs the node.* |

The light now sends people to the tray, so the tray must not undo what the light would refuse (#1490). A decline of
a move that only waits is checked for none of this: nothing has moved. **This narrows ADR-0124 decision 7** ("reads
neither the statement nor the pane") to moves that wait. #1490 stays open for the database door and the command
line, and `withdraw.rs`'s note that the tray's Decline makes none of these checks is corrected.

### The light's button

Each item of the light about a move that waits, or lacks a countersignature that counts, gets **Show it at the front
door**: what waits to leave, what waits to arrive, what left without a countersignature that counts, and what
arrived without one when the reader is not its mover. Where an item already says who may settle it (M10), that
sentence stays.

The press leaves the chart as *Find another patient* does: every act in flight settles and every queued save lands
first, and when the chart does not leave, nothing more happens (the builder makes the leaving say whether it left,
M13). At the front door the tray's own re-read finishes first, because it clears an open list. Then the tray is
opened, the group holding that move is opened, and focus goes to its summary. If the move no longer waits, the tray
says its own *This move no longer waits for a second signature.*

The page passes the move's id, which the item already carries. The light's payload gains no chart id. The tray is
visible to anyone at the front door (ADR-0124 call 1), so the button shows nobody anything they could not already
open.

### Database

No function, grant or table changes. Two comments are corrected (*Locks*, above). Every read named here exists and
is the window's to call. Generation and window floor stay 99.

### Paper-parity benchmark (§1.2) — 5c-3

- **Paper counterpart:** the records officer handed a bundle of misfiled sheets with one refiling slip reads each
  sheet against both folder labels and initials the slip once.
- **Steps:** paper N = 2, however many sheets (read them, initial the slip) → architecture M = 1 (one signature; each
  countersign is its own signed event, which costs no act) → window K = 2 (open the group, **Countersign N**).
- **Time + cognitive load:** ≤ 30 s from the front door to three entries countersigned, one of them a medication
  line, reading included and the passphrase typed once. ≤ 5 s from the light's button to the group open with focus
  on it. RUNBOOK §49, run by a human, with VoiceOver and plain Tab.

### Tests (what must be shown) — 5c-3

1. As `cairn_window`: a note, an allergy line and a medication line of one mover between two charts are one group.
   One press countersigns all three, and each reads on *To*. Mutated once.
2. At the node's function: of three moves, one whose statement grew is refused by the floor; none is countersigned
   and all still wait. At the window: a signer without the countersigner right gets the floor's sentence under the
   lead above, and nothing is filed.
3. Refused before the key, by name, with nothing signed: an entry changed after the group was drawn; an entry whose
   words differ from what was shown (two reconciled lines separated since); a group whose reasons for care differ
   (a dispute opened since). A move that joined after the group was drawn is not signed, and is listed after the
   re-read.
4. Two movers, two destinations or two bases give separate groups. Tier 3 stands first. A group of one has no tick
   box and no count. Two waiting moves of one entry have no tick box, and after one is declined the other has.
5. A medication line: its words are the move sheet's; every event of the move is named, the beginning included; a
   given dose is named by when it was given; the stop that dose signed is not a line of its own; an event nobody is
   named on says so. Not tickable: a line with an event type the build cannot name, a line no row of the list
   stands for, a line with an event that cannot be opened, **a line reconciled with another**.
6. **Decline N** withdraws all or none. An untickable entry is never taken in by it. A group whose read fails lists
   its entries, each with a Decline that works.
7. A move already in effect: its own sentence, never *has changed*; no tick box; found whatever
   other groups' charts the tray reads, because each *To* is asked alone. Its Decline is refused before the key when a dose was given on *To* since, and goes
   through when nothing was added. **Decline N** is refused when one of its moves is in effect. A decline of a
   waiting move is never refused for what is on *To*.
8. After a countersign the check names a moved medicine that an allergy on *To* marks, and a medicine on *To* that
   a moved allergy marks; it says when it could not be made; it runs after the act has let go of the connection.
9. The light's button: it leaves the chart, opens the tray and the group after the tray's own re-read, and focuses
   it; it does nothing more when the chart does not leave; the light's payload still holds no chart id.
10. In the page, by computed visibility, in Chromium and WebKit: the ticks; the counts follow the ticks; both buttons
    down with none ticked; each button's spoken name says which group it acts on; a reason with markup is text.
11. The order of steps is pinned, as `act_tests.rs::the_order_of_steps` pins it for one move.
12. Every sentence above, each in every state it is shown in.

### Not guaranteed (5c-3)

- **A group is not "what was filed together".** Two sets that one mover filed between the same two charts read as
  one group. What moved at once, needing no second signature, is not in it.
- **A medication line's earlier doses, superseded signatures and drug codes are named, not shown** (#1501). **Who is
  named on an event is who attested it,** as this node read it; the time is when this node recorded it.
- **The fingerprint is of the words this window draws.** What it does not draw (an earlier dose) is covered by the
  set test alone: an event's body never changes, and a new event changes the set.
- **The checks before a decline of a move in effect are the window's.** The command line and the database door make
  none, and `withdraw.rs`'s known gaps stand (#1490).
- **A set can deadlock with a peer's follow-up of one of its moves being applied** (#1503). The database then stops
  one side. If it is the set, nothing is filed, and the outcome says so, naming no entry.
- **The allergy check after a countersign informs the countersigner,** who may not be the one treating. The
  medication list on *To* marks the same line for whoever opens that chart.
- **A move in effect inside one linked record** (its two charts linked since) is marked by the tray, which asks *To*
  alone, and not by the light, which asks the whole record (db/098 marks a move only when it crosses).

### Left to the builder

File layout (every file under 500 lines: `detail.rs` is 390 and `countersign_tray.js` 273, so the group and the
medication drawing get files of their own), the names of the commands, CSS, the fingerprint's form, how the sheet's
words and `withdraw.rs`'s checks are made callable from the tray. Every string reaches the screen through
`textContent`; every new command is registered and invoked.

### Calls made in 5c-3, for the maintainer to check

1. **The group's key holds the basis** as well as the mover and the two charts, so that "needs particular care" is
   true of the whole group.
2. **Everything that can be countersigned is ticked when the group opens.** The reading is the check; an unticked
   list would add one press per entry and no safety.
3. **Tick boxes only on entries that can be countersigned.** Anything else keeps a Decline of its own.
4. **All or none,** for Countersign and for Decline, as the move sheet files.
5. **A group of one looks as a row does today.**
6. **Every event of a medication line is named, the beginning included,** and the line's words are the move sheet's.
   An event type this build cannot name blocks Countersign; an event nobody is named on does not, and says so.
7. **What was shown goes back with the press,** so a line whose words changed with no event added (two lines
   separated) and a dispute opened since are refused before the key.
8. **A line reconciled with another is not offered,** with the floor's reason, before the key.
9. **Two waiting moves of one entry are not offered together.**
10. **Every decline first asks whether its move is in effect; one that is makes the light's Withdraw checks**
    (#1490's window half). This narrows ADR-0124 decision 7.
11. **The sentence for a move in effect** is not the ruling's *declining returns the statement*: another move may
    hold the entry too (M12), so it says *goes back unless another move holds it too*.
12. **The allergy check runs after a countersign too,** and tells the countersigner. It closes a gap 5c-2 left: an
    entry that waited was never checked against the chart it arrived on.
13. **A floor refusal names the entry it was raised at,** and does not say that unticking it helps.
14. **The button reads *Show it at the front door*** and leaves the chart as *Find another patient* does.
15. **No database function changes;** generation and window floor stay 99. Two lock comments are corrected.
16. **The budget is 30 s for three entries,** reading included. RUNBOOK §44's 15 s stays for one.
17. ADR-0128 (spec v0.130) records this slice, and that it changes ADR-0124 decisions 6 and 7 as said above.

## Outline — 5b and 5c (each gets its own design section and plan before it is built)

**5b.** A tray at the front door, shaped as the possible-duplicate tray is, over
`cairn_reattribution_pending()`: both charts named (a countersigner must know who the patients are), tier 3
first. A row opens the move: its parts, the mover, the reason, and for a medication line the mover's statement
of who received the dose, read by a new function beside the pending read (#1284). **Countersign** and
**Decline** each take the strip's signature; the floor decides who may. The capability's toggle joins the
enroller's in the superuser panel. A move a late withdraw undid is marked on both charts (#1270). Owes the
measurement *tray to a signed countersign ≤ 15 s*.

**5c.** Superseded by *Design — 5c* above (revised 2026-12-31).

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

