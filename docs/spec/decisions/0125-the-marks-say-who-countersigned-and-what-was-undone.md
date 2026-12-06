# ADR-0125 — The marks say who countersigned, and what was undone

- **Status:** Accepted
- **Date:** 2026-12-06
- **Spec version at acceptance:** 0.127
- **Builds:** [ADR-0118](0118-reattribution-moves-whole-statements-by-overlay.md) slice 5's third PR (5b-2), on
  the floor of [ADR-0119](0119-reattribution-tier-3-is-the-two-person-rule.md) to
  [ADR-0124](0124-the-countersigners-tray.md). It answers #1295 (the marks named the filer and the filing time,
  not the countersigner), #1270's countersigned-then-withdrawn case, the declined-move mark ADR-0124 left out,
  and the maintainer's requirement that a move in effect with no countersignature that counts be findable
  (#1265, #1267).
- **Supersedes:** nothing. ADR-0123's "5b" and ADR-0124's "until 5b-2" sentences are history and stay as
  written.
- **Design:**
  [`superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md`](../../superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md),
  section "Design — 5b-2" (maintainer-approved 2026-12-06), plan
  [`superpowers/plans/2026-12-06-reattribution-slice-5b2-marks.md`](../../superpowers/plans/2026-12-06-reattribution-slice-5b2-marks.md).
  Built in draft PR #1308: `db/093` and `db/097` edited in place, `db/098` new, `SCHEMA_GENERATION` 98, window
  floor 98.
- **Issues:** [#1305](https://github.com/cairn-ehr/cairn-ehr/issues/1305) (tracking),
  [#1295](https://github.com/cairn-ehr/cairn-ehr/issues/1295),
  [#1270](https://github.com/cairn-ehr/cairn-ehr/issues/1270),
  [#1265](https://github.com/cairn-ehr/cairn-ehr/issues/1265),
  [#1267](https://github.com/cairn-ehr/cairn-ehr/issues/1267),
  [#1293](https://github.com/cairn-ehr/cairn-ehr/issues/1293),
  [#1298](https://github.com/cairn-ehr/cairn-ehr/issues/1298),
  [#1309](https://github.com/cairn-ehr/cairn-ehr/issues/1309).

## Context

After slice 5b-1 a move of another clinician's note can wait, be countersigned or be declined from the window,
but the two charts told only half of it. Four readers were misled or left out:

- A reader of either chart saw *Moved … by Dr A* with the time the move was filed, for a move that took effect
  hours later when Dr B countersigned it, and could conclude the note was on the chart before it was (#1295).
- A reader who saw a note on chart B after a countersign could find it gone again with nothing saying why: a
  withdraw signed at another node, which usually had not yet received the countersign, undid it (#1270).
- A mover whose move was declined learnt of it only by finding the waiting mark gone (ADR-0124, Not guaranteed).
- A move could be in effect on a node with no countersignature that counts. Chart B then showed the statement
  with nothing saying it came from another chart, and also a line saying a statement was waiting to be moved
  there.

Two facts about the floor shaped every sentence. First, the only time a node can vouch for is when **it**
recorded an event: `event_log.recorded_at` is this node's arrival time, a move and its follow-ups carry no
`t_effective`, and a hybrid logical clock is not a wall clock. Second, the rule that decides whether a move is
in effect (`cairn_reattribution_pending_state`, db/093) asked "does a withdrawal count" and "does a countersign
count" in inline `EXISTS` tests, so nothing else could ask *which* row counted.

Throughout, a **move** is a signed `identity.reattribute.asserted` event; its **follow-ups** are the countersign
and withdraw events that name it; **`from`** and **`to`** are the charts it moves a statement from and to;
**overlay rows** are its rows in `event_reattribution`, one per moved event, which make the event read on `to`.
A move is **uncounted** when it holds overlay rows while the rule says it is not in effect.

## Decision

1. **"Counts" has one home per follow-up, in db/093 section 4.** Two set-returning functions return the
   follow-up rows that name move `m` by its id and its content address and were filed under its `from`:
   `cairn_reattribution_counted_withdrawals(m)` (rows of `reattribution_withdrawal`) and
   `cairn_reattribution_naming_countersigns(m)` (rows of `reattribution_countersign`, with a column `counts`:
   true when the signer's key is not the mover's key and not another key of the mover's actor). That
   different-actor test has one home too, `cairn_reattribution_by_other_actor(signer, mover)` in the same
   section (`signer IS DISTINCT FROM mover AND NOT cairn_note_keys_share_actor(signer, mover)`); the `counts`
   column and db/098's `declined` ask it. The rule now asks `EXISTS` over the first, and over the second
   `WHERE counts`, in the same order as before, so its four answers are unchanged (pinned by the rule's earlier
   tests, unchanged, and `reattribution_uncounted.rs::the_rule_answers_as_before`). Section 4b adds the
   predicate **`cairn_reattribution_in_effect_uncounted(m)`**: `m` does not state `needs` 0,
   `cairn_reattribution_in_effect(m)` is false, and an `event_reattribution` row has `by_event = m.event_id`.
   None of these four functions is window-facing: each is revoked from `PUBLIC` with no grant, and the definers
   that read them run as the owner (`none_of_the_three_is_window_facing`, which calls all four).

2. **db/097's `arrived` and `left` marks name the countersigner, in place.** When the rule says a move is
   `'countersigned'`, `cairn_reattribution_marks` adds three keys to its `arrived` and `left` objects:
   `countersigner_key`, `countersigner_name` (`cairn_note_signer_name`, JSON null when this node cannot name the
   key) and `in_effect_at`. The countersign is the counting row whose event this node recorded first, then the
   lowest event id. `in_effect_at` is the later of the move's and that countersign's `recorded_at`: either may
   arrive first, and the move took effect here when the later one was recorded. A move that states `needs` 0 has
   none of the three keys. The file's header now says its columns, the four kinds and every released key are
   final, and that a key may be added. **An uncounted move is no longer returned as `waiting-here` or
   `waiting-to-arrive`**: its statement is not waiting to move, it has moved; db/098 marks it instead
   (`an_uncounted_move_is_not_waiting`). The edit lands with db/098, so no database stamped at generation 97
   holds it. A window below the floor still reads db/097 for the chart in hand (ADR-0111): it ignores the new
   keys, and gets no waiting line for an uncounted move. In `cairn-node`, `Mark` gains
   `countersigned: Option<Countersigned>`; a `countersigner_key` without `in_effect_at` is a read error, never a
   time guessed.

3. **db/098 is one new window-facing read, `cairn_reattribution_exception_marks(p_charts uuid[])`.** It is
   `STABLE`, `SECURITY DEFINER`, granted to `cairn_window`, revoked from `PUBLIC` and from `cairn_agent`
   (#1129), and listed in `db/window_door_surface.txt`. It marks the moves db/097 does not: a move the rule does
   not call in effect that someone acted on all the same. A candidate is a held, clear (not sealed),
   replay-eligible move with exactly one of its `from` and `to` among `p_charts`, each read through a guarded
   cast, so a chart that is not a uuid crosses nothing. Five kinds, in two groups:

   | Kind | On | When | `events` |
   |---|---|---|---|
   | `declined` | `from` | withdrawn; no countersign names it; a counted withdrawal is signed by another actor than the mover's | the move's named events, in its order |
   | `returned` | `from` | withdrawn; a countersign names it, counted or not | the same |
   | `taken-back` | `to` | withdrawn; a countersign names it, counted or not | never |
   | `arrived-uncounted` | `to` | uncounted | the named events its own overlay rows hold that read among `p_charts` now |
   | `left-uncounted` | `from` | uncounted | never |

   "Withdrawn" is the rule's `'withdrawn'` and not uncounted. The withdrawn group starts from the rows of
   `reattribution_withdrawal` and the uncounted group from the rows of `event_reattribution` grouped by move;
   each reaches its moves by `event_log`'s key, never by reading every move. A withdrawal by the mover alone,
   with no countersign naming the move, leaves no mark (5a's rule: the mover changed their mind and knows). A
   declined move leaves no mark on `to`. No object carries a chart id, and `taken-back` and `left-uncounted`
   carry no id of an event of the statement (every object carries `move`, the move's own id). db/098 also adds
   an index on `event_reattribution (by_event)`: the uncounted predicate's `EXISTS` and the withdraw applier's
   lookups find a move's overlay rows by `by_event` (and the uncounted group groups by it), and without the
   index each such lookup was a pass over the whole overlay.

4. **How long each mark lasts.** `declined` and `returned` are returned only while no other held, clear,
   replay-eligible move naming any of the same events (`cairn_reattribution_moves_naming`) is newer than this
   one in the overlay's own order (`cairn_hlc_overlay_wins`), whatever that newer move's state
   (`a_newer_move_replaces_declined_and_returned`). `taken-back` follows the slip's own rule instead: it is
   returned while none of the move's named events held here reads among `p_charts`, so it goes when the
   statement reads on this chart again and stays through a later move to a third chart
   (`taken_back_goes_only_when_the_statement_reads_here_again`). The two uncounted kinds last exactly as long as
   the predicate holds.

5. **Keys, and which row names the person.** Every object carries `move`, `kind`, `mover_key`, `mover_name`,
   `recorded_at` (the move's) and `event_types` (the sorted types of the events concerned that are held here).
   Every kind but `taken-back` adds `basis` and `reason`: the reader of a chart a statement was taken back from
   does not learn the mover's reason (the design's section 5: it was written about the other chart's patient, and
   the statement is not on this chart), and a hard rule belongs in the floor, so db/098 does not send them there; a
   bespoke window on the same door cannot show what it never receives (the raw object is pinned in
   `countersigned_then_withdrawn_marks_both_charts`). A statement that reads on chart B, counted or not
   (`arrived-uncounted`, db/097's `arrived`), still carries the reason. The withdrawn group adds
   `withdrawn_by_key`, `withdrawn_by_name` and `withdrawn_at`. When a countersign names the move, every kind adds
   `countersigner_key`, `countersigner_name`, `countersigned_at` and `countersign_counts`. The withdrawal named is,
   for `declined`, the counted withdrawal by another actor that this node recorded first, and otherwise the counted
   withdrawal recorded first, then the lowest event id. The countersign named is a counting row before one that
   does not count, then the one recorded first, then the lowest event id
   (`two_withdrawals_or_two_countersigns_name_the_first_recorded`). Every `…_at` is that row's event's
   `recorded_at`. Objects are ordered by the move's `recorded_at`, then `move`. In `cairn-node`,
   `reattribution_exception_marks::exception_marks` reads it for the charts the notes pane shows
   (`notes_pane_charts`); an unknown kind, a key its kind needs that is missing, or a `returned` or `taken-back`
   mark with no countersign (db/098 makes them those kinds because one names the move), is a read error, never a
   mark dropped. `ExceptionMark::reason` is empty on `taken-back`.

6. **The command line flags an uncounted move.** `cairn-node reattribution-pending` asks
   `reattribution_followup::uncounted`, a query of its own over the moves it lists, and under each one the
   predicate is true of prints an indented line, *IN EFFECT ON THIS NODE with no countersignature that counts*,
   ending *(countersigned with a key of the mover's own)* when a countersign names the move
   (`reattribution_cli.rs::reattribution_pending_flags_an_uncounted_move`). `pending()`, which the tray shares,
   keeps its shape. No remedy is printed.

7. **The window reads the exception marks in the notes' snapshot and places each one.** `note_list_impl` reads
   them inside the same snapshot as the notes and the marks, after the marks; a failure of that read fails the
   pane, never notes drawn without their marks (`exception_db_tests.rs`). `exception_view.rs` places and words
   them, as pure functions: a `declined`, `returned` or `arrived-uncounted` mark sits on the compound note
   holding any of its events, the newest of each kind by the move's `recorded_at`, in the compound's
   `move_declined`, `move_returned` and `moved_here_uncounted`; one that no shown note holds becomes a line
   beside the notes, led by what kind of statement it was (`statement_kind`); `taken-back` and `left-uncounted`
   are always lines beside the notes, in `MoveMarksView::exceptions`. A line carries its reason except on
   `taken-back`, and its move's id only on `left-uncounted`. `can_move` is false on a note that arrived
   uncounted (`moved_here_uncounted`), and otherwise unchanged: a declined or returned note can be filed again.
   The rule calls an uncounted move pending, and db/091's local door refuses a move naming an event a pending
   move names (check (e)), so a Move offered there could only be refused
   (`notes_compound_tests.rs::the_pane_places_each_exception_mark`). A name this node cannot give reads *someone
   not enrolled at this node*.

8. **The words.** `WHEN` is the notes' own time words for a `recorded_at`, `WHEN₂` for `in_effect_at`, and
   `KIND` is `statement_kind`'s words (*A note*, *An allergy line*, …). The mover's reason is never part of a
   sentence: it is drawn after *Why:* in an element of its own.

   | Mark | Words |
   |---|---|
   | Arrived, countersigned | *Moved here from another patient's chart by A, filed WHEN; countersigned by B. On this chart since WHEN₂.* |
   | Slip, countersigned | *KIND was moved to another patient's chart by A, filed WHEN; countersigned by B. Gone from this chart since WHEN₂.* |
   | Either, `needs` 0 | unchanged (*… by A, WHEN.*) |
   | Declined, on the note | *Not moved to another patient's chart: the move was declined by B (recorded here WHEN). Filed by A, WHEN.* |
   | Declined, beside | the same, starting *KIND was not moved* |
   | Returned, on the note | *Not moved to another patient's chart: the move was countersigned by B (recorded here WHEN) and withdrawn by C (recorded here WHEN). A withdrawal overrides a countersignature. This note may have been readable on the other chart in between. Filed by A, WHEN.* |
   | Returned, beside | the same, starting *KIND was not moved* and saying *It may have been readable …* |
   | Taken back | *KIND moved here from another patient's chart is not on this chart: the move was countersigned by B (recorded here WHEN) and withdrawn by C (recorded here WHEN). A withdrawal overrides a countersignature. It may have been readable here in between.* |
   | Arrived uncounted, on the note | *Moved here from another patient's chart by A, filed WHEN. This node holds no second signature that counts for this move, so it may be returned to the other chart.* |
   | Arrived uncounted, beside | the same, starting *KIND was moved here* |
   | Left uncounted | *KIND was moved to another patient's chart by A, filed WHEN. This node holds no second signature that counts for this move, so it may be returned to this chart.* |

   When the countersign that names a move does not count, *countersigned by B (recorded here WHEN)* reads
   *countersigned with a key of the mover's own (recorded here WHEN), which does not count,* and no name is
   joined, since the key is the mover's own. The two uncounted sentences then add *It was countersigned with a
   key of the mover's own (recorded here WHEN), which does not count.* The words say *a key of the mover's own*,
   not *another key of the mover's*: `counts` is false for the mover's key itself too, and a peer that skipped
   its own door can send a countersign signed with it. Each sentence is pinned in `exception_view_tests.rs` and
   `marks_view_tests.rs`.

9. **The webview draws them as text.** `notes_move.js` draws the three on-note marks after *Moved here* and
   before a waiting mark, each as its sentence then *Why:* and the reason, and the lines beside the notes in a
   new list, `note-move-exceptions` (labelled *Moves that are not in effect or not final*), between the slips
   and the waiting lines, and emptied with the slips (`clearMoveMarks`, which `clearNotes` calls). A reason is
   set as text in an element of its own; a line adds *Move:* and the id only when it has one. No new mark has a
   button.

10. **Generation 98, window floor 98.** db/098 is a door the window calls, so it lands in a new file (ADR-0111
    decision 2) and raises both. The floor ledger's entry says an older window misses *who countersigned a move
    and since when it has been in effect, that a move was declined or taken back, and that a move is in effect
    with no countersignature that counts*. No new event type, no wire change.

## Calls made, for the maintainer to check

**The maintainer's three choices** (2026-12-05, the third given with the approval on 2026-12-06):

1. A new mark sits on the note when the notes pane shows it, and otherwise as a line beside the notes.
2. A declined mark stays while its move is the newest move of that statement; filing again, or any later move,
   replaces it, and if nobody files again it stays for good.
3. A move in effect on a node with no countersignature that counts must be findable and identifiable, on both
   charts and at the command line.

**In the design** (its fourteen, as built):

1. The countersigned marks say *since WHEN*, not *countersigned by B, WHEN*: #1295's example sentence is not
   used.
2. The lifetime choice applies to `declined` and `returned`; `taken-back` follows the slip's rule.
3. A countersigned-then-withdrawn move is never called "declined", whoever withdrew it.
4. The taken-back line shows no reason and no move id: the reason was written about the other chart's patient,
   and nothing on this chart can act on the move.
5. The person named is the one whose signature this node recorded first, for the countersign and the withdrawal.
6. The sentences do not say "without sight of the countersignature" (#1270's phrase): a peer that skipped its
   own door could have seen it.
7. #1293's fallback, a line beside the notes for a mark no shown note holds, is built for the new kinds only.
8. A decline plus the mover's own withdrawal is marked as declined
   (`a_decline_beside_the_movers_own_withdrawal_is_marked`).
9. A decline reads *declined by B (recorded here WHEN)*; only 5a's *Filed by A, WHEN* keeps the bare time.
10. db/097's header is reworded (the kinds and released keys are final, keys may be added), and its edit lands
    with db/098.
11. A countersign that names a move but does not count still makes it `returned` or `taken-back`, worded as not
    counting; without it #1267's undo would leave no trace
    (`a_countersign_that_does_not_count_still_marks_the_undo`).
12. db/097's waiting kinds stop for an uncounted move, in place: a change to a released read, landing with
    generation 98.
13. The uncounted sentences name no remedy.
14. The tray is unchanged (but for its decline sentence, changed after the review of the whole branch, below),
    and an undo record for #1265's case is left to its own slice (#1309).

**In the plan** (its five):

1. Two Rust types, not one: `Mark` keeps its shape and gains one optional field; the five new kinds are
   `ExceptionMark`, in a module of their own.
2. The new wording lives in `reattribution/exception_view.rs`; `marks_view.rs` changes only for the two
   countersigned sentences.
3. `left-uncounted` shows the move's id, as a slip does; `taken-back` shows none.
4. The command line asks the predicate through a new function in `reattribution_followup.rs`, not through
   `pending()`.
5. No committed webview rig (#978, #1307): the new marks were walked once headlessly; the committed tests pin
   source text.

**During the build:**

1. **db/093 is 527 lines.** The plan placed the three functions beside the rule, and the review's fixes a
   fourth (the different-actor helper); no gate caps SQL files.
2. **#1267's path as the issue states it is not reachable through this node's doors.** A countersign signed with
   a key the registry does not hold is refused at the remote door (db/020 step 2), and a key the registry holds
   for another actor cannot be linked to the mover's (db/004's #166 check). The late-link fixture
   (`uncounted_kit::uncounted_by_late_link`) therefore writes the countersign's projection row as its applier
   would, links the key through the registry's own `cairn_actor_append`, and admits the countersign afterwards.
3. The two-connection test macro and the exception read helpers have one home,
   `tests/common/exception_marks_kit.rs`, so the two exception-mark suites share one kit.
   `reattribution_uncounted.rs` and `reattribution_marks_countersigner.rs`, also new here, each define their own
   `db_test!`, as seventeen earlier suites do.
4. The withdrawn kinds exclude a move the uncounted predicate is true of (design section 1(c)).
5. **The "does not count" sentence on an uncounted mark is added only when the countersign naming it does not
   count.** On a counting one the sentence would be false; that combination arises only in a state this node's
   doors do not reach (see *Not guaranteed*).
6. **A comma closes the not-counted clause:** *…, which does not count, and withdrawn by C*. Without it, read
   aloud, the countersign seemed to be what was withdrawn.
7. The webview was walked through the real `renderNotes` in headless Chromium, not only through the functions
   Task 6 added.

**After the review of the whole branch** (rulings made on its findings, built in the same PR):

1. **No Move on a note that arrived uncounted** (`notes_compound.rs`, `can_move`). The design said such a note
   "can be moved too"; db/091 check (e) refuses every local move of it (decision 7).
2. **The tray's decline says *Declined. The move was withdrawn.*** (`countersign_tray/view.rs`, `DECLINED`).
   Slice 5b-1 (ADR-0124) wrote *Declined. The move was withdrawn and moved nothing.* That is false when the
   declined move was in effect here uncounted: the tray lists such a move as waiting and offers Decline, and the
   decline undoes it, moving the statement back to its `from`. The shorter sentence is true in every state.
3. **The not-counted wording is *a key of the mover's own*** (decision 8), not *another key of the mover's*.
4. **`taken-back` carries no `reason` and no `basis`** from the floor (decision 5). The design kept the reason
   from chart B's reader in the window's view only; a key, once released, cannot be taken back, so the hard rule
   was moved into db/098 before release. Adding the keys back later would be an additive change.
5. **An index on `event_reattribution (by_event)`** in db/098 (decision 3), so the uncounted predicate costs one
   index lookup, not a pass over the overlay.

**After the final review** (the same PR):

1. **No approved sentence was reworded.** The review found seven that are false, or say more than this node
   knows, in a state the code can reach: *filed WHEN* in the new sentences, *moved here* on a taken-back line,
   an uncounted note that names no way out, *Not moved* after an older build's move is declined, *holds no
   second signature that counts* in the state no door reaches, the tray's *has changed*, and *since WHEN*. They
   are the design's own words, so they are listed for the maintainer in #1311 and under *Not guaranteed* below.
2. **The reader refuses a `declined` object that carries a countersign** (`parse_exception_mark`). db/098 never
   sends one; the sentence would have dropped it unseen.
3. **This node's own doors are pinned against an uncounted move** (`reattribution_uncounted_doors.rs`): until
   then every test ended one through the remote door, while the window's "no Move" and its Decline rest on the
   local one.
6. **One different-actor helper**, `cairn_reattribution_by_other_actor` (decision 1), for db/093 and db/098.
7. **The reader refuses a `returned` or `taken-back` mark with no countersign** (decision 5); the window's
   bare-word fallbacks for one stay, documented as unreachable.

**Corrections to the design's words, found by fact-checking this record against the code:**

- The design said `countersign_counts` is "always false on an `…-uncounted` kind" and that a withdrawn move
  whose rows "a deferred withdraw has not yet removed" is uncounted. No door of this node reaches a withdrawn
  move whose overlay rows stand (see *Not guaranteed*); only a test fixture builds it, and in that state a
  counted countersign beside the withdrawal would give `countersign_counts` true (by the SQL; no database
  test builds one with a countersign). The design now says so.
- The design's *Not guaranteed* said an older build's move (#1265) "leaves no mark once it is undone". Narrower:
  once it is undone nothing says it ever took effect here, but it is not unmarked. After a rebuild it holds no
  overlay rows and the rule calls it pending, so db/097 marks it as waiting again on both charts. After a
  withdraw by the mover nothing marks it; after a withdraw by anyone else the chart it left shows *declined*
  (`an_old_builds_undo_leaves_nothing_on_the_chart_it_was_on` pins the second).

## Paper parity (§1.2)

The paper counterpart is the refiling slip. It carries both sets of initials and the date the sheet went; a slip
the records officer refused is handed back to whoever wrote it; a sheet filed and then pulled back leaves a
struck slip in the folder it visited. Paper takes N = 0 acts to read any of these, the architecture forces M = 0
and the window takes K = 0: every mark is read with the notes. Paper's "hand the slip back" is the officer's one
act; here it is the Decline already signed in 5b-1. M ≤ N. Nothing is added to any gesture. Each mark is one
sentence, plus the mover's reason on its own line. The notes read gains one indexed lookup per countersigned
crossing move, one pass over the node's withdrawal rows, one over its overlay rows, one pass over the node's
move rows for each `declined` or `returned` mark that stands (#1298), and the uncounted predicate, asked of each
waiting or withdrawn crossing move and of each crossing move that holds overlay rows, each an `EXISTS` that is
one lookup in the `by_event` index. A human reads the new marks aloud in RUNBOOK §45. A figure outside that is a
finding to file, never a budget to change.

## Consequences

- **Built:** db/093's two "counts" functions, the different-actor helper and the uncounted predicate; db/097's
  countersigner keys and its waiting kinds' exclusion; db/098's `cairn_reattribution_exception_marks` and the
  `by_event` index; `cairn-node`'s `Mark::countersigned`, `reattribution_exception_marks.rs` and
  `reattribution_followup::uncounted` with the command line's flag; `cairn-gui-tauri`'s
  `reattribution/exception_view.rs`, the two countersigned sentences in `marks_view.rs`, the read in `notes.rs`,
  no Move on a note that arrived uncounted, and the tray's shorter decline sentence; `notes_move.js` and the
  `note-move-exceptions` list. No new event type, no wire change.
- **Not guaranteed:**
  - **Every time in a mark is when this node recorded the event**, not when it was signed. For an event signed
    at another node it is when it arrived, which can be days later after a partition. Two nodes can show
    different times for one move, and a node that received its events from a peer or a restore shows when it
    received them.
  - **Two countersigners in a partition:** each node names the one whose countersign it recorded first, so two
    nodes can name different people. Both signed.
  - **"May have been readable"**: the node does not know whether a withdrawn move ever took effect here or
    anywhere; the withdraw's applier deletes the overlay rows and records nothing about them.
  - **An older build's move (#1265), once undone, leaves nothing that says it ever took effect** (the correction
    above). Recording the undo is not built (#1309).
  - **The tray lists an uncounted move as waiting.** Its events no longer read on the move's `from`. For a note
    or an allergy line whose events this node holds and can open, the tray says *This has changed since the move
    was filed…*; for a medication line or a demographic entry it says that kind is not drawn here
    (`countersign_tray/detail.rs`, `drawable`, which tests the kind first and readability second). In every case
    only Decline is offered, and at the command line the floor refuses a countersign as stale (db/094 check 3).
    A withdraw, Decline included, returns the statement (a peer's by `a_withdraw_ends_it`; this node's own
    door by `reattribution_uncounted_doors.rs`, and the tray's Decline by `cairn-gui-tauri`'s
    `an_uncounted_move_is_marked_offers_no_move_and_a_decline_returns_it`), which is why the tray then says
    only *Declined. The move was withdrawn.* Only the charts and the command line say what the move is; the
    tray's *has changed* names the wrong cause (#1311).
  - **On this node an uncounted move ends only by a withdraw (the tray's Decline or `reattribution-withdraw`) or
    a rebuild.** The door refuses its countersign as stale and any new move of its statement as already waiting
    (db/091 check (e)), so the window offers no Move on a note that arrived uncounted
    (`reattribution_uncounted_doors.rs` pins both refusals). From a peer, a
    countersign that counts ends it too, and so does a newer move that takes every event; after a rebuild or
    such a newer move the old move reads as waiting on both charts again (`a_countersign_that_counts_ends_it`,
    `a_withdraw_ends_it`, `a_rebuild_ends_it`, `a_newer_peer_move_of_every_event_ends_it`).
  - **"On this chart since" is computed from the rows that count today.** For a move that was in effect
    uncounted and was then countersigned, the statement had been on the chart since before that time: the
    time shown is when this node recorded the countersign (`a_countersign_that_counts_ends_it` pins it). The
    same holds when a first countersign stopped counting (#1267) before a second arrived, and when the move
    was re-applied after another move of the statement was undone. The node records nothing about when a
    move's overlay rows were first written (#1311).
  - **The uncounted test asks only whether the move holds an overlay row.** A row db/091 wrote for a named
    event not held yet, which then arrived as a type that cannot move, is a row no reader honours, and the move
    is still marked uncounted (#1311). It needs a peer's move naming such an event.
  - **A counted mark and an uncounted mark can sit on one note,** when two moves took the statement to the
    same chart and the uncounted one holds the overlay row (#1310, #1311).
  - **A late-link move undone by a rebuild reads as waiting,** with nothing saying it took effect or that a
    countersign names it.
  - **"In between" assumes the countersign came first.** When this node recorded the countersign after the
    withdrawal (a decline here, then a peer's countersign arriving), the `returned` and `taken-back` sentences
    still say the statement may have been readable *in between*, and their two *recorded here* times run
    backwards.
  - **"No second signature that counts" is this node's answer.** Another node, with a different actor registry,
    can count the same countersign (#1267).
  - **A deferred move promoted later** took effect at its promotion, which can be after `in_effect_at`.
  - **A declined mark names whoever signed the withdraw**, and a decline carries no reason.
  - **A mover's own withdrawal of a move no countersign names leaves no mark.** When another person declined
    the same move at another node at the same time, the decline is marked. (A countersigned move the mover
    then withdrew is `returned` and `taken-back`, decision 4.)
  - **A declined or returned mark disappears when any newer move names the statement**, including one its own
    mover then withdrew: the chart can then show nothing.
  - **#1293 stands for the old kinds**, and a declined medication, allergy or demographic move shows as a line
    under the notes pane until 5c.
  - **A window older than generation 98 works against an upgraded node only as ADR-0111 allows below the
    floor:** it finishes the chart in hand and opens no other.
  - **A withdrawn move whose overlay rows still stand is handled defensively; no door of this node reaches it.**
    The withdraw's applier (`reattribution_withdraw_apply`, db/093 section 6b) writes its
    `reattribution_withdrawal` row and deletes the move's overlay rows in one transaction. A deferred withdraw
    writes no row at all: no applier runs for a deferred event, and when db/043's gate 4 promotes it, it runs the
    applier inside a subtransaction that a failure rolls back whole, the row with it. The only writer of overlay
    rows, db/091's `event_reattribution_apply`, takes the move's lock and asks `cairn_reattribution_in_effect`
    first, so a move or countersign arriving after a withdrawal writes none. db/098 classes such a state as
    uncounted, and its header says the handling is defensive (until the review of the whole branch it gave a
    reason, *a deferred withdraw has not removed them yet*, that is not a path this node has). Only a test fixture
    builds it (`a_withdrawn_move_whose_rows_stand_is_uncounted`, with no countersign); a counted countersign could
    stand beside the withdrawal there, and `countersign_counts` would then be true on an uncounted kind, for which
    the window adds no countersign sentence (build call 5; pinned without a database by
    `a_counting_countersign_on_an_uncounted_mark_adds_no_clause`). The sentence's *holds no second signature that
    counts* would be false of it (#1311). The command line lists only waiting moves, so it would not flag that
    state.
  - **`reattribution-pending` now needs the database owner's login,** because the predicate it asks is not
    window-facing. Before this slice its one read was `pending()`, which the window's login also runs (the tray
    does).
  - **db/094 still writes out the same-actor test in its own words**, in `cairn_reattribution_needs` (was each
    event signed or vouched for by the mover?) and in check 6 of `cairn_check_reattribution_followup_local`
    (the mover may not countersign their own move). db/094 is a released window-facing file, so it was left as
    it is; db/093 and db/098 ask `cairn_reattribution_by_other_actor`.
  - **The webview was walked only in headless Chromium against a stubbed `invoke`.** WebKit, the engine the
    window ships with, and the real IPC were not; RUNBOOK §45 is the human pass that covers them.
- **Next:** 5c, the allergy and medication lines at the window
  ([#1302](https://github.com/cairn-ehr/cairn-ehr/issues/1302)), then slice 6 (the wrong-mark repair, with
  #1282). Recording the undo of an older build's move is its own slice (#1309).
