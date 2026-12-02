# ADR-0122 — A medication line moves whole, and a given dose only to the patient who received it

- **Status:** Accepted
- **Date:** 2026-12-02
- **Spec version at acceptance:** 0.124
- **Amends:** [ADR-0118](0118-reattribution-moves-whole-statements-by-overlay.md) decision 1 in two points: the
  medication unit is a *line* (every thread joined by a restore), not one thread; and its sentence "a medication
  thread still belongs to one chart for life" no longer holds, because a reattribution moves a line. It builds
  ADR-0118 decisions 8 and 9 (the last as amended by
  [ADR-0119](0119-reattribution-tier-3-is-the-two-person-rule.md)) for the medication stream, on
  [ADR-0121](0121-a-statement-is-one-definition-and-one-chart.md)'s one definition of a statement.
- **Design:** [`superpowers/specs/2026-12-01-reattribution-slice-4-other-streams-design.md`](../../superpowers/specs/2026-12-01-reattribution-slice-4-other-streams-design.md)
  (maintainer-approved 2026-12-01; slice 4b of two), section *Design — 4b*; plan
  [`superpowers/plans/2026-12-02-reattribution-slice-4b-medication.md`](../../superpowers/plans/2026-12-02-reattribution-slice-4b-medication.md).
  Built in PR #1280: `db/096_reattribution_medication.sql`, with `db/031`, `db/034`, `db/048`, `db/091`, `db/094`
  and `db/095` edited in place, `SCHEMA_GENERATION` 96, window floor unchanged at 90.
- **Issues:** [#1219](https://github.com/cairn-ehr/cairn-ehr/issues/1219),
  [#1226](https://github.com/cairn-ehr/cairn-ehr/issues/1226).

## Context

After slice 4a a misfiled note, allergy line or demographic entry could be moved to the right chart. A medication
event still had no statement, so this node's door refused it. A drug charted on the wrong patient stayed there: the
remedy was to stop it and chart it again on the other chart, which leaves a false line in one record and loses the
line's history in the other.

A medication line differs from the other streams in three ways, and the design left each to this slice:

1. **It is not one event or one chain.** A line is a thread (`medication_id`) of many events, and a thread can be
   replaced by a restore: db/080 stops the old thread and starts a new one that names a set-aside version.
2. **It can record something done to a patient.** A dose recorded as *given* is a fact about the person who
   received it, not about the chart it was written on.
3. **It carries judgements made while looking at one patient's chart:** a sign-off of the list, and membership of
   a reconciliation group ("these two lines are the same drug").

## Decision

1. **The unit is the line, and a line is every thread joined by a restore.** The design named the unit as "every
   event of one medication thread … and the set-aside versions (and their "checked" and restore events)". A
   restore's own events are a second thread, so a single thread cannot be the unit: moved alone, the stopped
   original would read on one chart and its replacement on the other. `cairn_medication_line_threads(thread,
   chart)` (db/096 section 2) returns the connected set of threads on a chart, where two threads are joined when a
   restore on one names a set-aside version beside the other. `cairn_statement_of` (db/095) has one new branch, for
   every `clinical.medication…` type, which calls `cairn_medication_line_events` (db/096 section 3); nothing else
   calls it but tests.

2. **The walk is db/096's own, in both directions.** db/080's `cairn_medication_restore_lineage` walks up from its
   argument and then down. That gives the same set from every thread only while each thread has at most one
   parent. A peer can break that in two ways: two versions sharing a `version_id`, or two assertions of one
   restore thread that restore two different versions. The doors compare a move's set with the statement of its
   first event only, so a set that depended on the starting thread would let a move leave a line behind. db/096
   walks the same edges to a fixed point, so the set is the same from any thread in it. Where every thread has at
   most one parent the two walks agree. db/080's function is unchanged
   ([#1281](https://github.com/cairn-ehr/cairn-ehr/issues/1281)).

3. **Each event's own thread is read from its clear payload,** as the sign-off's commitment reads it
   (`cairn_medication_thread_commitment`, db/034): `medication_statement` and its siblings keep one winning row
   per thread and cannot list a thread's events. The restore edges between threads, and the version a check
   names, are read from the `medication_set_aside` and `medication_restore` projections. The candidates are the
   medication events signed under the chart or moved to it, gathered first; each is placed on a thread by
   `cairn_medication_event_thread` (db/096 section 1):

   | The event is | Its thread is |
   |---|---|
   | a reconciliation or a separation | none: it names two threads, and is part of no line |
   | a set-aside version | the thread it was set aside beside (`alternative_to`) |
   | a check of a version | the `alternative_to` of a held version with that `version_id`: the lowest among those on the chart, else the lowest among any held |
   | any other `clinical.medication…` event, of a type this build knows or not | its `medication_id` |
   | an event whose body this node cannot read | none |

   Every uuid is read behind `pg_input_is_valid`: a candidate may be a peer's event that no floor here has checked,
   and a malformed one must be no member, never an error inside every move on the chart.

4. **ADR-0121's rules hold unchanged.** A statement contains the event it was asked about, is scoped to the chart
   that event is on now, and is `'{}'` otherwise. A reconciliation or separation event therefore has no statement
   and a move naming it is refused by name: in the empty-statement words when it is the first event named ("cannot
   be moved in this build, or it or the statement it belongs to cannot be read on this node"), and as an event that
   is not part of the statement otherwise.

5. **A reconciled line is not moved alone.** When a thread of the line shares a reconciliation group
   (`medication_group_member`) with a thread that is not in the move, this node's doors refuse:
   *"medication line X is reconciled with another line (group G); they must be separated before it can move"*. A
   group whose members are all threads of the moved line is not refused: its membership is keyed by thread and
   reads with the line on the destination, while the reconciliation event that made it stays filed under the
   source chart. Moving a group that spans several lines as one set is not built
   ([#1282](https://github.com/cairn-ehr/cairn-ehr/issues/1282)).

6. **The given-dose rule** (maintainer, 2026-12-01). A *standing given dose* is a `medication_given` row that no
   `medication_given_retraction` of the same thread (`medication_id`) on the same chart names as its target
   (`cairn_medication_given_standing`, db/096 section 4, the one definition). The chart's read shows a dose struck
   only by a strike on the same chart, and the strike's own door admits one only on the dose's thread; a strike on
   another chart, or under another thread (even another thread of the same line), leaves the dose standing. (A
   strike left on another chart still voids the stop a stat dose completed: that is keyed by thread, not chart,
   db/082 section 2.) A move naming a standing given dose:
   - **needs a countersignature**: `cairn_reattribution_needs` (db/094) gains the reason *"event X records a dose
     as given"*. ADR-0118 decision 9 already said so; the function did not implement it, because no medication
     event could be named until now;
   - **must state who received the dose**, in a new optional payload key, `dose_received_by`: `destination`,
     `source` or `unknown`. Absent, the doors refuse: *"event X records a dose as given; the move must state who
     received it (dose_received_by)"*;
   - **moves only with `destination`.** With `source` the doors refuse: *"… the move states that the patient on
     the source chart received it; the line stays on that chart, where the dose was given (stop it there if it is
     still current, and chart it afresh on the other chart)"*. With `unknown`: *"… it is not known who received it;
     the line stays on the source chart, where the dose must stay visible (stop it there if it is still current,
     and chart it afresh on the other chart)"*. A drug that may be in one patient's body must stay visible on that
     patient's chart.

   A dose struck as entered in error is not standing, and asks nothing. A move that names no standing given dose
   and still states `dose_received_by` is refused: *"the move states who received a dose (dose_received_by), but
   none of its events records a dose as given that still stands (a dose struck as entered in error is not one)"*.
   A statement about nothing does not go into a permanent record. A `dose_received_by` that is present, not JSON
   null, and not one of the three words (a number, an object, a fourth word) is refused: *"dose_received_by must
   be destination, source or unknown"*. JSON null reads as absent. The key is additive: a payload without it has
   exactly the six keys of ADR-0118, and the twin states it in words when present.

7. **The medication rules of decisions 5 and 6 run where a move is filed and again where it is countersigned,
   from one function** (`cairn_reattribution_medication_refusal`, db/096 section 5; ADR-0121 decision 6's
   pattern). A line can be reconciled while its move waits. A dose given or struck while it waits is a new event
   of the line, so the countersign door's existing set check refuses it as left out. At the countersign door each
   refusal ends *"; it cannot be countersigned here as it stands"*; a withdraw is never refused by any of them.
   They are judged only by this node's move and countersign doors, never for a peer's move, which is admitted as
   stated (ADR-0118 decision 9). The remote-apply door does not judge the key at all, not even its JSON type: an
   older node admits any value there, and refusing one here would pen an event its peers hold.

8. **A sign-off given on another chart does not count.** In `medication_thread_attestation` (db/034) a sign-off
   whose signed chart differs from the chart it reads under now is `stale`, which the list shows as out of date,
   to be signed again. #768 already forced this for a sign-off filed under the wrong chart; a move makes the same
   fact true by another route. The verdict is about the newest sign-off of the thread: signed again on the
   destination it reads fresh, and a line moved back with no newer sign-off reads fresh again.

9. **The sealed-medication count follows the event.** `cairn_patient_sealed_medication_without_custody` (db/048)
   counts the sealed medication events this node cannot read on the chart each is on now. It is the only sign a
   reader of the destination chart is shown that a peer moved a medication event there which this node cannot
   read.

10. **The other readers the design named are looked at and stay as they are:** db/043's deferred sensitivity (a
    sensitivity event never moves), db/078's "does the chart exist" (registration never moves) and db/082's "the
    stop a give completes" (signed in the same transaction as the give, so its signed chart is its chart). The
    medication doors that ask "is this line on this chart" read the projections, which the re-fold rewrites, so a
    moved line is written to on the chart it is on now and refused on the chart it left. That refusal (db/031's
    #192 guard) said "a medication_id belongs to one chart for life"; it now says *"a medication line is on one
    chart, and every new event of it must be filed under that chart; only a reattribution moves a line"*.

11. **The CLI.** `cairn-node reattribute <event> --to <chart> --reason …` moves the line any of its events belongs
    to, and takes `--dose-received-by destination|source|unknown`. `reattribution-pending` and
    `reattribution-countersign` print what the mover stated (the stored word, as it is), the second before it
    signs, so the second person is shown what they agree to. The window's tray does not show it yet
    ([#1284](https://github.com/cairn-ehr/cairn-ehr/issues/1284)).

12. **Generation 96, window floor 90.** db/096 adds no column or door an older window calls
    (`WINDOW_FLOOR_LEDGER`'s generation-96 entry).

## Paper parity (§1.2)

The paper counterpart is the medication chart taken out of the wrong patient's folder and put in the right one, with
a slip left where it was: *removed to another chart*, date, initials. Where a dose is already signed as given, paper
has one more act before the sheet may move: establish which patient was dosed, and write it down. Paper takes 3 acts
(pull, file, leave the slip), and 4 with a given dose. The architecture forces 1 signed act for a line whose every
event the mover signed and this node recorded within the last 24 h, with no standing given dose and no Tier-3
condition, and 2 with a standing given dose or a colleague's event on the line: the move, which states who received
the dose in the same act, and one countersignature. The count does not exceed paper's in either case. **One case
does exceed it:** two misfiled lines reconciled as one drug take 4 signed acts (separate, move, move, reconcile
again) against paper's 3 for one sheet, an `M > N` defect owned by
[#1282](https://github.com/cairn-ehr/cairn-ehr/issues/1282). The mover names one event and a destination; the
database finds the rest of the line, including the lines it was restored from or as. The question "who received the
dose?" is asked only when a dose is recorded as given and stands. The budget, 10 s from deciding to move to seeing
the line on the right chart (§5.5's tier-1 target), is measured by slice 5, the first runnable clinical surface.

## Consequences

- **Built:** `cairn_medication_event_thread`, `cairn_medication_line_threads`, `cairn_medication_line_events`,
  `cairn_medication_given_standing` and `cairn_reattribution_medication_refusal` (`db/096`); the medication branch
  of `cairn_statement_of` (`db/095`); the tier's given-dose reason and the countersign door's call (`db/094`); the
  move door's call (`db/091`); the sign-off disjunct (`db/034`); the sealed count (`db/048`); the reworded #192
  refusal (`db/031`); `DoseReceivedBy` in `cairn-event`; the CLI flag and the two printed lines. No window draws a
  mark on a moved medication line yet: slice 5.
- **Not guaranteed:**
  - **`dose_received_by` is the mover's statement, and nothing can verify it.** The second signature is the only
    check. A mover and a countersigner who are both wrong move a given dose off the chart of the patient who
    received it. The move is reversed by another move.
  - **A peer's move is admitted as stated** (ADR-0118 decision 9): one that carries a standing given dose with no
    `dose_received_by`, or with `source` or `unknown`, or with a value this build does not know, or that states the
    key with no standing given dose, takes effect here when its `needs` is met. A holder on this node is refused
    the countersign by decision 6's rules; a holder elsewhere may give it.
  - **A peer's move of a reconciled line is admitted,** and the group then spans two charts. It is listed by
    `medication_group_cross_patient` and never refused. A peer's move that names a reconciliation or separation
    event this node holds cannot take effect here: the re-fold cannot rebuild `medication_group_member` for a
    chart and raises, so the puller pens the move (`needs` 0) or the countersign that would put it into effect
    (`needs` 1) (ADR-0118 decision 8; [#1282](https://github.com/cairn-ehr/cairn-ehr/issues/1282)).
  - **A reconciliation this node cannot read, or has not yet received, does not hold its line back.** The line
    moves alone; when the key or the event arrives, the group spans two charts, listed and never refused
    ([#1290](https://github.com/cairn-ehr/cairn-ehr/issues/1290)).
  - **A group wholly inside a moved line reads on the destination, but the reconciliation (and any separation)
    that made it stays filed under the source chart:** it is in no line.
  - **A medication event this node holds but cannot read is in no line and stays behind** when its line moves, as
    for notes and allergies. A move that names it is refused; no door counts what a move leaves out. If it is a
    given dose, the dose stays on the source chart, and the move asks nothing about it
    ([#1290](https://github.com/cairn-ehr/cairn-ehr/issues/1290)).
  - **An unreadable or shredded link cuts a line in two.** The restore edges are read from the projections of the
    set-aside version and the restore assertion. Where this node cannot read one of them, the original line and
    its replacement are two statements here, and a local move takes one readable half and leaves the other
    ([#1290](https://github.com/cairn-ehr/cairn-ehr/issues/1290)).
  - **A set-aside version a peer moved alone cuts a restored line in two.** A restore edge needs the version and
    the restore assertion on the same chart, as db/080's lineage does for the chart's read. After a peer's move
    of the version alone, the stopped original and its replacement are two statements here, and a local move
    takes one and leaves the other ([#1289](https://github.com/cairn-ehr/cairn-ehr/issues/1289)).
  - **A strike this node cannot read, or one left on another chart or filed under another thread (even another
    thread of the same line), leaves its given dose standing here,** so the move must still say who received a
    dose that was in fact struck (it fails closed). A strike left on another chart still voids the stop its stat
    dose completed (the void is keyed by thread, db/082 section 2), so the destination shows the dose as given and
    the line as current; db/031's guard flags the strike. A peer's strike filed under the dose's own thread and
    chart is believed without the checks its authoring door ran.
  - **A given event whose applier skipped it** (a peer's give that names no time,
    [#1116](https://github.com/cairn-ehr/cairn-ehr/issues/1116)) is a member of its line and is not a standing
    given dose: the move asks nothing about it and needs no countersignature for it, and a move that states
    `dose_received_by` over it is refused in words that are untrue for it ("none of its events records a dose as
    given that still stands").
  - **A peer's strike filed under another thread, naming a dose on the dose's chart,** makes the chart show that
    dose as struck (the chart's read pairs by chart and target) while this node's door still asks who received it
    ([#1286](https://github.com/cairn-ehr/cairn-ehr/issues/1286)). It fails closed.
  - **A part that arrives after its line moved is left behind** on the source chart
    ([#1269](https://github.com/cairn-ehr/cairn-ehr/issues/1269)). A dose change or correction, a stop, a hold or
    release, a coding, a set-aside version, a given dose or a strike is flagged by db/031's guard
    (`medication_patient_conflict_flag`), because its thread now stands on another chart. A late sign-off is listed
    by `medication_attestation_misfiled` and reads out of date (db/034, #768). A late check is flagged by nothing.
    Nothing sends any of them after the line.
  - **A later move can drop what a late part wrote.** A coding or coding correction that arrives after its line
    moved writes the line's one `medication_coding` row under the chart the line is on now, though the event
    still reads under the chart it left. A later move of any medication line to or from that chart re-folds it:
    the row is deleted and the late event is not replayed, so the line reads with its earlier coding until a
    reprojection ([#1288](https://github.com/cairn-ehr/cairn-ehr/issues/1288)). Found by reading; no test
    reproduces it yet.
  - **A de-label accepted because of a misfiled medication stays on the source chart's allergy**
    ([#1283](https://github.com/cairn-ehr/cairn-ehr/issues/1283)). The moved line's own allergy-override reason
    travels as signed, and was written about the source patient's allergy; what the window says about it is slice
    5's.
  - **A check of a version held nowhere on this node has no statement,** and cannot be moved here.
  - **Two versions sharing a `version_id` on one chart:** a check naming that id hangs off the lower
    `alternative_to` only, and so moves with that line.
  - **A medication move's re-fold takes locks no earlier move took, under the chart locks:** a per-stop lock for
    each replayed stop (db/031), and for each strike that voids a stop the shred-refold lock and a per-stop lock
    (db/082), in the inverse of db/082's stated order. A late-custody heal of a strike on the same charts can
    therefore deadlock with a move; Postgres aborts one side with `40P01`, which is retried.
  - **An older node (generation 91 to 95) applies a peer's medication move,** because its apply side is general,
    but its own door refuses to make one; its tier (generation 94 and 95) has no given-dose reason; a moved
    sign-off reads there as a signature; and its sealed count stays on the chart an event was signed under. A
    generation-91 or 92 node applies a peer's `needs` 1 move at once
    ([#1265](https://github.com/cairn-ehr/cairn-ehr/issues/1265)), so a given dose moves there before any
    countersignature.
  - **Every window today, of any build, shows a moved line's old sign-off as out of date** with no word about a
    move, and asks nothing about a given dose: no window has a move gesture until slice 5.
  - **The CLI prints a peer's stated word, and its reason, as received,** unescaped
    ([#1285](https://github.com/cairn-ehr/cairn-ehr/issues/1285)).
  - **The medication walk reads the clear payload of every medication event on the chart** for each statement
    read (bounded by the chart, never the node); there is no index on `event_reattribution.to_patient`.
- **Next:** slice 5 (the window: gesture, tray, *under-review* marks, the countersigner's view of
  `dose_received_by`, and the §1.2 measurements), then slice 6 (the wrong-mark repair, with moving a reconciled
  group whole).
