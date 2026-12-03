# ADR-0123 — The window moves a note, and both charts say so

- **Status:** Accepted
- **Date:** 2026-12-03
- **Spec version at acceptance:** 0.125
- **Builds:** [ADR-0118](0118-reattribution-moves-whole-statements-by-overlay.md) slice 5's first PR, on the floor
  of [ADR-0119](0119-reattribution-tier-3-is-the-two-person-rule.md) to
  [ADR-0122](0122-a-medication-line-moves-as-its-restore-lineage.md). It delivers ADR-0118's "standing mark on both
  charts" for notes, and its "the screen that performs it must say so". The window holds one chart open, so
  ADR-0118's picker "pre-filled from the author's open charts" becomes this sitting's charts at this terminal
  (decision 4).
- **Design:** [`superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md`](../../superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md)
  (maintainer-approved 2026-12-02; slice 5a of three), plan
  [`superpowers/plans/2026-12-02-reattribution-slice-5a-window-notes.md`](../../superpowers/plans/2026-12-02-reattribution-slice-5a-window-notes.md).
  Built in PR #1291: `db/097_reattribution_window.sql`, with `db/070`, `db/091` and `db/094` edited in place,
  `SCHEMA_GENERATION` 97, window floor 97.
- **Issues:** [#1219](https://github.com/cairn-ehr/cairn-ehr/issues/1219),
  [#1226](https://github.com/cairn-ehr/cairn-ehr/issues/1226).

## Context

After slice 4b a misfiled note, allergy line, demographic entry or medication line could be moved, but only by
`cairn-node reattribute`, which no clinician at a terminal will run. §5.5 rates the misfiled note "often ≥ weekly
per clinician", and a repair slower than ten seconds loses to copy-and-paste or to not fixing it. And a moved note
appeared on its destination with nothing saying it came from elsewhere, while its source chart showed nothing left.

The window could not run the CLI's path: `move_statement`'s first read called `cairn_effective_chart(el)` (a
whole-row argument the window has no grant for) and `cairn_statement_of` (revoked from PUBLIC). Nothing gave the
window the marks. And a move stranded an open "add to this note" draft: the draft keeps its chart, and db/064 rule
6a refuses an addendum whose note does not read on the draft's chart, so it could be neither signed nor committed
by the timer. This was true of the CLI since slice 2.

## Decision

1. **One path.** `cairn_reattribution_statement(p_event)` (db/097 section 1, `SECURITY DEFINER`, granted to
   `cairn_window` only) returns the chart the event reads under now (`cairn_chart_of`), its whole statement
   (`cairn_statement_of`, the definition the doors check against) and its type; no row when the event is not
   held, `'{}'` when it belongs to no statement this node can move or read. It answers for any event id its caller
   names and returns ids and a type only. `move_statement` (`crates/cairn-node/src/reattribution.rs`) reads it, so
   the CLI and the window move a statement by one function.

2. **The marks are one window-facing read, general over streams.** `cairn_reattribution_marks(p_charts)` (db/097
   section 2, `SECURITY DEFINER`, `cairn_window` only) returns `SETOF jsonb`, one object per (move, kind), ordered
   by `recorded_at` then `move`. Every object has `move`, `kind`, `mover_key`, `mover_name`
   (`cairn_note_signer_name`: NULL when this node cannot name the key), `recorded_at` (when this node recorded the
   move), `basis`, `reason` and `event_types` (the sorted types of the events the mark is about). jsonb because a
   function's return type cannot change in place and slice 5b adds keys; a released key keeps its meaning.

   | `kind` | when | also carries |
   |---|---|---|
   | `arrived` | an event reads under `p_charts` now, was signed under a chart outside them, and a move in effect took it in | `events` |
   | `left` | an event reads outside `p_charts` now, and a move in effect took it out of them | nothing: no event id, no chart id |
   | `waiting-here` | a pending move (db/093's rule) whose `from` is in `p_charts` and `to` outside | `events` (what a withdraw names is `move`) |
   | `waiting-to-arrive` | a pending move whose `to` is in `p_charts` and `from` outside | nothing |

   A move with both charts in `p_charts` (two charts of one linked record) marks nothing. Sealed and deferred
   moves are skipped, and every uuid is cast behind `pg_input_is_valid`, so a peer's malformed body reads as no
   chart or no event, never as an error in the window's read. The candidates are the events named by the moves
   that cross the edge of `p_charts`, gathered in a MATERIALIZED CTE before `cairn_chart_of` is asked; no overlay
   sub-select sits in an `OR`.

3. **Which move marks an event: the latest move in effect that crossed the edge the way the event reads now,**
   not the overlay's winning move. The winner may be a later move that never crossed this record's edge (signed
   under B, moved to A, then to A′ of A's linked record: A's record shows one `arrived` naming the first move).
   An event reads either inside or outside, so it gets one mark at most (A→B→A→C leaves one slip on A).
   "Latest" is the overlay's own order (db/091's upsert, `cairn_hlc_overlay_wins`): the move's HLC wall, counter,
   node origin in byte order, then content address, so a mark agrees with the overlay about which of two
   simultaneous moves won.

4. **The destinations are this sitting's charts, or a search.** Who's-here's memory (`whos_here.rs`, `Here`)
   keeps the charts opened at this terminal, newest first, each once, at most five, each with the time it was
   opened here: chart ids and times only, in window memory, forgotten on restart. A chart joins when it is opened
   (`open_chart_impl`) or registered (`open_after_registering`), whether or not anyone is named. The list has an
   owner (a staff id or nobody): naming a person when the owner is someone else empties it, "Don't know" when the
   owner is somebody empties it, the first naming after nobody keeps it, and the idle re-lock empties it and its
   owner (`Here::end_sitting`). A refused pick changes neither. `move_destinations` drops the open record's own
   charts (`chart_set_of`, doubted links included), reads each remaining chart's person row afresh
   (`candidates_by_id`), admits each to `AppState::shown`, and draws it as the front door draws a person row (name
   with its kind mark, age, identity trust) plus "opened here HH:MM". With none it says *No other chart was opened
   at this terminal in this sitting. Search for the patient.* **Another patient** is the link panel's search
   (`link_search`), which leaves out every row holding a chart the window displays for this record and admits
   its whole result to `shown` (the record's own charts are then refused by `move_note`, decision 5); a linked
   person's row offers one radio, its first chart.

5. **`move_note` checks everything before it asks for the key, in a pinned order** (`move_note.rs`,
   `the_order_of_steps`): the chart on screen; fixture mode; readable ids and a reason that is not blank (*Say why
   it is being moved.*); the destination is in `shown` (*That chart was not in a list on screen. Pick it again.*),
   is registered on this node (*That chart is not registered on this node, so nothing can be moved to it here.*:
   the floor's check (b) would refuse it in words carrying its id; the destinations list leaves such a chart out)
   and is not one of the open record's charts (*That is this patient's own chart.*); the event is a note that reads
   now under a chart the notes pane shows (*This note is not on this chart now. The list has been read again.*),
   and its statement is not empty (*This note cannot be moved: part of it cannot be read on this node yet.*); then
   the strip's key; then `move_statement` with basis `misfiled`. The pane's charts are `notes_pane_charts`
   (`crates/cairn-node/src/reattribution_marks.rs`): the person's charts, or the open chart alone while a link in
   the set is doubted. The webview sends the compound's root event, and `move_statement` reads the whole
   statement at the press, so a note that grew since its row was drawn moves whole.

6. **The outcome is said from the state after the act.** *Moved.*, or *Not moved yet: it needs a second person's
   signature.* with the floor's reasons beneath, each after a "Why:" label; a failure of the move itself is the
   node's own sentence (for a refusal, the floor's) led by *Not moved:*; a commit with no ordinary answer is
   *Whether this note was moved is NOT known…* and the chart is read again (#814). The report carries no move id.
   The outcome shows beside the slips (`#note-move-outcome`), with **Open {name}** when the note moved.

7. **`withdraw_note_move` withdraws only a move waiting on the chart on screen.** Before the key it reads the
   marks of the pane's charts and refuses a move that is not one of their `waiting-here` marks (*That move is not
   waiting on this chart now. The list has been read again.*), so no move id from the webview is resolved against
   another chart. Then `withdraw_move`; the floor decides who may (the mover or a countersigner). The button,
   **Withdraw the move**, stands on the waiting note in place of **Move to the correct patient**.

8. **What each chart shows** (`marks_view.rs`; `{who}` is the mover's name or *someone not enrolled at this
   node*, `{when}` the notes' own time words for `recorded_at`, `{Kind}` from the event types: *A note*, *An
   allergy line*, *A medication line*, *A demographic entry*, or *A record* for a mix or an unknown type):

   | Where | Words |
   |---|---|
   | On a note that arrived | *Moved here from another patient's chart by {who}, {when}.* then *Why:* and the reason |
   | Beside the notes, where a statement left | *{Kind} was moved to another patient's chart by {who}, {when}.* *Why:* reason. *Move:* the move's id |
   | On a note whose move waits | *Waiting for a second signature before it moves to another patient's chart. Filed by {who}, {when}.* *Why:* reason, and **Withdraw the move** |
   | Beside the notes, on the chart a waiting move names as its destination | *{Kind} is waiting to be moved here from another patient's chart. Filed by {who}, {when}.* |

   An `arrived` or `waiting-here` mark sits on the compound note holding any of its events (the newest, if
   several). What reaches the webview for a slip is its words, the reason and the move's id; for a waiting-to-
   arrive line, its words: never a chart id or an id of an event that moved. A reason is always drawn as text in
   an element of its own after a label the window wrote. The marks are read inside the notes' own snapshot,
   after the notes, so a note is never drawn from one moment and its mark from another.

9. **A note someone is still adding to is not moved.** `cairn_reattribution_open_addition_refusal(p_ids)` (db/070,
   beside the column it reads; no grant) answers *someone is still adding to this note; it can be moved once that
   addition is signed or discarded* when a `note_draft` row's `addendum_to` is one of the statement's events.
   db/091's move door calls it after the medication refusal; db/094's countersign door calls it after check (4)
   and appends *; it cannot be countersigned here as it stands*. A withdraw is never refused by it, and a peer's
   move is admitted as stated. db/070's header door now takes the chart lock SHARED after the draft's advisory lock
   before it makes a new header; a move takes both chart locks EXCLUSIVE and takes no draft lock, so a header is
   made either before a move takes the chart (and the move sees it) or after a move that took effect commits (and
   the header door answers `no-such-note`); after a move that waits, the note still reads here, so the header is
   made and the countersign door's refusal catches it. The draft does not follow its note: its writer may believe
   they are writing about the patient whose chart they have open.

10. **Generation 97, window floor 97.** The ledger entry's `old_window_misses` is *that a note was moved from or
    to another patient's chart*: a window older than 97 would show a moved note with nothing saying it came from
    another chart, and nothing on the chart it left.

## Calls made, for the maintainer to check

**In the design** (its twelve, as built):

1. The reason starts as *Filed in the wrong chart* and can be edited; the row says *This reason is shown on both
   charts. Do not name the patient.*
2. The recent list holds five charts with the time each was opened here, and the first naming after "not asked"
   keeps it.
3. The window files only basis `misfiled`.
4. Chart B is never named on chart A, nor A on B, in any mark. Outside the marks, two things can: the mover's
   own **Open {name}** after the move, and a floor refusal naming a chart id in a race (both in Not guaranteed).
5. A slip shows the kind of statement and none of its content, not even its clinical time.
6. The filer's withdraw is in 5a, so a wrong destination on a waiting move can be undone from the window.
7. The floor rises to 97 in 5a; 5b and 5c raise it again only if they add something an older window would miss.
8. A move between two charts of one linked record is not offered, though the floor allows it: the destinations
   leave the record's charts out, and `move_note` refuses them.
9. A note someone is still adding to is refused, not moved with its draft. It is a new refusal at this node's
   doors, and it fixes the CLI too.
10. A search row for a linked record moves the note to that row's first chart. (The design said "the chart that
    row would open"; the front door offers a linked person one button per chart, so there is no single such
    chart. The record reads as one either way.)
11. The marks read returns jsonb.
12. This ADR, with spec v0.125.

**In the plan** (its six):

1. The recent list holds chart ids and opening times, not patient rows; each row is read fresh.
2. The sitting's owner rule (decision 4).
3. The mover's name comes back from the marks read; the window makes no second call per mark.
4. The marks are read by their own function beside the notes read, inside the pane's snapshot, not folded into
   `list_patient_notes`.
5. **Move to the correct patient** is not shown on a note whose move already waits (the floor allows one waiting
   move per statement); **Withdraw the move** stands there instead.
6. `left` and `waiting-to-arrive` objects carry no event ids, so the least is handed over by construction.

**During the build** (rulings 1 to 16):

1. The marking move is chosen in the overlay's own order (decision 3), not by event id as the plan said.
2. `notes.js` gains two lines: the `renderMoveMarks(pane)` call and `clearMoveMarks()` in `clearNotes`. Without
   the second, chart A's slips and outcome would stay on screen under the next chart.
3. The move writes no `gesture_timing` row: db/044's `gesture_kind` CHECK admits none. §1.2 is measured by RUNBOOK
   §43's stopwatch ([#1297](https://github.com/cairn-ehr/cairn-ehr/issues/1297)).
4. The marks read's candidates are the events the crossing moves name, not "signed under the charts UNION moved to
   them" as the plan said: either kind of mark needs such a move, so the set is sufficient and smaller.
5. The "mover not enrolled here" test uses an enrolled actor that no vault member holds: the remote door refuses
   a wholly unenrolled signer. It is the case `cairn_note_signer_name` answers NULL for.
6. The countersign sentence is the move door's plus the countersign tail, appended as for the medication refusal.
7. The open-addition function lives in db/070, not db/091 as planned: db/091 stays at 500 lines, and the local
   door's rules are no longer all in its section 5 (a comment at the call site points to db/070).
8. Withdraw first requires the move to be a `waiting-here` mark of the pane's charts (decision 7).
9. In `--mock` mode the destinations follow the sitting; a chart registered in a mock window is not listed.
10. The floor's waiting reasons pass through unchanged, event ids included: they name parts of the note on the
    chart the mover is looking at, and #855's rule forbids parsing floor text
    ([#1296](https://github.com/cairn-ehr/cairn-ehr/issues/1296): word them by part).
11. The plan expected a note that grew since its row was drawn to get the floor's "leaves out event" refusal. It
    cannot, from the window: `move_statement` reads the whole statement at the press, so the note moves whole.
    The test pins that.
12. `list_patient_notes` keeps its own two reads, because it also counts what a doubt withholds, so the rule
    "the person's charts, or the open chart alone while a link is doubted" is in two places
    (`list_patient_notes` and `notes_pane_charts`). A change to the doubt rule must change both.
13. A move's outcome shows in `#note-move-outcome` beside the slips, not in the note's row (the re-read redraws or
    removes the row). It survives exactly its act's own re-read and is cleared by the first note read sent after
    it.
14. **Open {name}** runs as one act in flight (`chartAct`): every pending save of this chart lands first, it opens
    only if the same draft-free chart is still on screen, and it gives way to a close already under way.
15. The whole-branch review ran before this ADR was written, so the ADR describes the code as it merges.
16. The countersign sentence's tail is inexact for a waiting move and is filed for 5b
    ([#1294](https://github.com/cairn-ehr/cairn-ehr/issues/1294)) rather than reworded now: no window shows that
    refusal until 5b's tray.

**Corrections to the design's words, found by fact-checking this record against the code:**

- `waiting-here` is a pending move whose `from` is one of the charts read, not "a pending move [that] names
  events that read under `p_charts`": where its events read now is not asked (see Not guaranteed, the stale
  waiting move).
- `move_note` "answers with the move's id": it does not; the report is the outcome words, whether it waits, the
  floor's reasons, and whether the outcome is known.
- The order of `move_note`'s checks is decision 5's: the destination is checked before the note, not after.
- "5a draws marks in the notes pane only, so an allergy or medication mark waits for 5c" is half true: a slip and
  a waiting-to-arrive line of any kind are drawn beside the notes; only `arrived` and `waiting-here` marks of
  other streams are not drawn.
- `{when}` is when this node recorded the move: for a move filed here, when it was filed; for a peer's, when it
  arrived here. It is never when a countersigned move took effect.

## Paper parity (§1.2)

The paper counterpart is a sheet filed in the wrong folder, taken out, filed in the right one, with a slip left
where it was: *removed to another chart*, date, initials. Paper takes N = 3 acts (pull the sheet, file it, leave
the slip). The architecture forces M = 1: one attested event, from which the slip and the mark are derived. The
window bundles it into K = 1 gesture: **Move to the correct patient**, pick, sign, press. When a second person is
needed, paper has the same extra act (a countersignature). M ≤ N. The budget is **≤ 10 s from pressing Move to the
correct patient to seeing the note on the right chart**, with the destination in the recent list and the reason
untyped, measured by RUNBOOK §43, which a human runs. A figure outside the budget is a finding to file, never a
budget to change.

## Consequences

- **Built:** `cairn_reattribution_statement` and `cairn_reattribution_marks` (`db/097`); the open-addition refusal
  and the header door's chart lock (`db/070`), called by the move door (`db/091`) and the countersign door
  (`db/094`); `move_statement`'s first read; `cairn_node::reattribution_marks` (`marks`, `notes_pane_charts`,
  `statement_kind`); the window's sitting, `move_destinations`, `move_note`, `withdraw_note_move`, the marks in
  the notes pane and `src-ui/notes_move.js`. No new event type, no wire change.
- **Not guaranteed:**
  - **Until 5b, a move that waits is countersigned only at the CLI**
    ([#1301](https://github.com/cairn-ehr/cairn-ehr/issues/1301)). A countersigner can withdraw it from the source
    chart's note in the window (the window lets anyone press Withdraw; the floor refuses all but the mover and a
    countersigner), but no tray lists it.
  - **Until 5c, a misfiled allergy or medication line moves only at the CLI**
    ([#1302](https://github.com/cairn-ehr/cairn-ehr/issues/1302)). Its slip, and a line waiting to arrive, show
    beside the notes because the marks read is general; its `arrived` and `waiting-here` marks are drawn nowhere.
    A demographic entry has no window gesture at all: the window shows no entry to press (#1211).
  - **A mark that matches no note the pane shows is not drawn**: an `arrived` or `waiting-here` mark of a
    non-note statement, or of a note whose body this node cannot read. **A local waiting move made stale by a
    peer's move has no Withdraw in the window,** and its destination keeps saying a note is waiting to be moved
    there until it is withdrawn at the CLI ([#1293](https://github.com/cairn-ehr/cairn-ehr/issues/1293)).
  - **The mover can pick the wrong destination.** Nothing shows the destination chart first, and a row is a name,
    an age, the identity trust and the time it was opened here: two patients of one name and age can differ only
    by that time (the move search has no date-of-birth field either; #673). The repair is a second move from the
    chart the note now reads on.
  - **Concurrent crossing moves under a partition can leave a chart with no slip.** Node 1 moves a note X→A while
    node 2 moves it X→C; both take effect and the overlay keeps one, say X→C. A held the note and it vanishes
    from A with no slip, because the move that brought it there crossed into A and no move has `from` = A. The
    same defect leaves the true source chart without a slip when a peer's move states a false `from`, which also
    puts a slip on a chart the note was never on ([#1292](https://github.com/cairn-ehr/cairn-ehr/issues/1292),
    a decision).
  - **A peer's move can strand an open addition here** (it is admitted as stated;
    [#1303](https://github.com/cairn-ehr/cairn-ehr/issues/1303)). Pinned by
    `reattribution_open_addition.rs::a_peers_move_is_admitted_and_strands_the_draft`.
  - **A stuck addendum draft blocks its note's move until it is resolved** (a part whose writer has no vault key,
    `cairn_note_draft_stuck`, db/067); it shows on the same chart as the note. An abandoned draft does not block
    for ever: the quarantine timer commits it (default 180 minutes, at most 30 days), and it then moves with its
    note.
  - **A chart joined to the open record only by a doubted link is never a destination:** it counts as the
    record's own chart. Unlink first.
  - **The marks name the filer and the time this node recorded the move,** not when a countersigned move took
    effect and not the countersigner: "Moved here … by X, 14:02" can predate the note's arrival by hours
    ([#1295](https://github.com/cairn-ehr/cairn-ehr/issues/1295), 5b).
  - **Open {name} stays on chart A's screen after the act's own re-read** until the next note read, a chart
    change or the idle re-lock. It is the mover's own knowledge (they picked the destination), but it is visible
    to the next person at the terminal until then.
  - **A refusal can show another chart's id.** The floor's "event X reads under chart Y, not Z" names a chart id
    (never a name). The window asks where the note is before it files, so this shows only when a move lands
    between that check and the door.
  - **The window's login can ask which chart a note went to** (`cairn_reattribution_statement` and
    `cairn_chart_of` answer it). The slip does not show it.
  - **A chart a note only passed through keeps a slip.** Moved A→B and back, B shows that a note was moved to
    another patient's chart. That is true, and B's readers learn nothing more.
  - **A moved note's text was readable on chart A until it moved,** and nothing records who read it (ADR-0118
    decision 3). A pending move does not put either chart into the `under-review` trust state (`chart_trust`,
    db/023, has no branch for it yet); its marks are on the note and beside the notes only.
  - **Every notes-pane read reads every move held on the node** to find the ones crossing this record's edge
    ([#1298](https://github.com/cairn-ehr/cairn-ehr/issues/1298)).
  - **The floor's waiting reasons show raw event ids** ([#1296](https://github.com/cairn-ehr/cairn-ehr/issues/1296)),
    and **the countersign door's open-addition sentence is inexact** for a waiting move
    ([#1294](https://github.com/cairn-ehr/cairn-ehr/issues/1294)).
  - **The recent list is this terminal's and this sitting's.** A clinician who opened the right chart at another
    terminal, or before the list was last emptied, searches. Whoever sits down before the idle re-lock can see
    which charts were opened here in the last minutes (they can already search and open any chart without
    signing in, so this adds recency, not identity or content).
  - **A window older than generation 97 is refused by an upgraded node,** as every floor raise does.
- **Next:** 5b, the countersigner's tray ([#1301](https://github.com/cairn-ehr/cairn-ehr/issues/1301), with #1284,
  #1270, #1294, #1295), then 5c, the allergy and medication lines
  ([#1302](https://github.com/cairn-ehr/cairn-ehr/issues/1302)), then slice 6 (the wrong-mark repair, with #1282).
