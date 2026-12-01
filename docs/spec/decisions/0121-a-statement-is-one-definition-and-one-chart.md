# ADR-0121 — A statement has one definition, and it is scoped to one chart

- **Status:** Accepted
- **Date:** 2026-12-01
- **Spec version at acceptance:** 0.123
- **Amends:** nothing. It builds [ADR-0118](0118-reattribution-moves-whole-statements-by-overlay.md) decisions 1, 5,
  6 and 9, the last as amended by [ADR-0119](0119-reattribution-tier-3-is-the-two-person-rule.md), for the allergy
  and demographic streams.
- **Design:** [`superpowers/specs/2026-12-01-reattribution-slice-4-other-streams-design.md`](../../superpowers/specs/2026-12-01-reattribution-slice-4-other-streams-design.md)
  (maintainer-approved 2026-12-01; slice 4a of two). Built in PR #1275: `db/095_reattribution_streams.sql`, with
  `db/074`, `db/075`, `db/091` and `db/094` edited in place, `SCHEMA_GENERATION` 95, window floor unchanged at 90.
- **Issues:** [#1219](https://github.com/cairn-ehr/cairn-ehr/issues/1219),
  [#1226](https://github.com/cairn-ehr/cairn-ehr/issues/1226).

## Context

Slices 2 and 3 move a misfiled note ([ADR-0120](0120-the-countersigner-capability-and-withdraw.md)). Every other
event was refused at this node's door with "only a note can be moved in this build". An allergy filed under the
wrong chart therefore left a false allergy on one patient and none on the other, and a misfiled demographic entry
stayed where it was. The apply side was already general: `cairn_event_type_movable` (db/005) admits every
`clinical.*` and `demographic.*` type.

What was missing was at this node's door and in its readers. The door knew one kind of statement, a note
(`cairn_note_statement`), and the countersign door's "has it grown" check knew the same one. Readers of the allergy
stream still compared an event's signed chart. Slice 4 is built as two PRs: 4a (this ADR) for allergies and
demographics, 4b for medication.

## Decision

1. **One function says which whole statement an event belongs to: `cairn_statement_of(event) RETURNS uuid[]`**
   (db/095 section 1). The move door's set check (db/091 section 5, check (d)), the countersign door's check (4)
   (db/094) and the CLI (`reattribution.rs`'s `move_statement`) all read it. It works from any member, not only a
   root, and returns the members sorted ascending, or `'{}'`, never NULL:

   | The event is | The statement is |
   |---|---|
   | a note part, or a vouch of one | `cairn_note_statement` of the root reached by walking `addendum-to` up from the part (a vouch starts at its target) |
   | an allergy entry; a challenge whose target is an entry; a retraction whose target is an entry or such a challenge | every entry joined to that entry by `correction-of` in either direction, step by step; every challenge whose target is one of those entries; every retraction whose target is one of those entries or challenges |
   | a "no known allergies" statement, or a retraction whose target is one | that statement and every retraction of it |
   | a `demographic.field.asserted` or `demographic.identifier.asserted` event | that event alone |
   | anything else (medication until 4b) | nothing |

   Notes and allergies are read from their projections, as `cairn_note_statement` is, so a member this node cannot
   read is not in the statement. `cairn_note_statement` stays, and `cairn_statement_of` calls it. **A new stream
   adds a branch in `cairn_statement_of` and nowhere else.**
   - **Rejected: per-stream branches inside the door.** The countersign door and the CLI would each need the same
     branches, three copies of one rule that could disagree about what a move must name.
   - **Rejected: a registry table from event type to a statement function.** Four shapes do not earn a table and
     dynamic SQL inside a door.
2. **A statement always contains the event it was asked about, and the function fails closed.** When the shape
   above would not include the event, the statement is empty. That covers a challenge whose target is a "no known
   allergies" statement or another challenge, and a retraction whose target is a retraction: db/075 checks a
   target's type only at the authoring door, so a peer can deliver any of these. The statement is also empty when
   the event is not held, when its type is not movable at all (`cairn_event_type_movable`), when it is of a type
   this build does not move (medication), or when it is a note part or an allergy event this node cannot read (no
   row in its projection). An empty statement is refused by both doors.
3. **A statement is scoped to one chart.** Of the members the table gives, only those reading under the same chart
   as the named event now (`cairn_chart_of`) are returned. Without it, a statement already split across two charts
   could never move again: check (c) refuses a set naming events on two charts, and check (d) refuses a set naming
   one half as leaving out the other. With it, a part left behind on A (a peer's addendum or correction that
   arrived after its statement moved, #1269) is a statement of its own there and can be sent after its line, and
   the original move can be reversed. A local move still takes every member on the chart, so it cannot split a
   statement that is whole on one chart. The filter is in `cairn_statement_of`, so it applies to notes too:
   `note-reattribute` on a note that is already split now names the half on the named event's chart, where
   before every set it could name was refused.
4. **The move door's check (d) is equality with one statement.** The set named must equal
   `cairn_statement_of` of its first event. The door refuses, in these words:
   - an empty statement: *"event X (type T) cannot be moved in this build, or cannot be read on this node"*;
   - a member left out: *"the move leaves out event X, which belongs to the same statement; a statement moves
     whole"*;
   - an extra event: *"event X is not part of the statement event Y belongs to (or cannot be read on this node)"*.

   Equality with one statement replaces slice 2's "exactly one part that is not an addendum" test. Check (c)
   keeps "held", "reads under `from` now" and the discarded-draft refusal, and loses the type refusal, which an
   empty statement now gives.
5. **The countersign door's check (4) reads the same function**, on the move's first named event, and refuses
   with: *"move M leaves out event X, which belongs to the same statement now (added since, or never named);
   withdraw the move and file a new one"*. The plan's sentence, "the statement has grown since move", was
   replaced during the build, because it is not true of every move that reaches it: a peer's move is admitted as
   stated (ADR-0118 decision 9), and it may simply never have named the part. When the statement is empty (an
   event this node cannot read, or a type it does not move), no event is left out, and the door's next check
   refuses the move as stale: *"move M is stale: event X is no longer part of the statement it names (or cannot be
   read on this node); withdraw it and file a new move"*.
6. **Two demographic names do not move through this node's door** (ADR-0118 decision 5). Both refusals are in
   check (c), for a `demographic.field.asserted` event whose `field` is `name`:
   - **A John Doe's callsign.** A name whose `facets.use` is `callsign` and whose `provenance` is
     `system:john-doe-registration`, the predicate db/030 uses to find the callsign the registration wrote, is
     refused: *"a callsign names the chart, not the person; it does not move"*. Moved, it would put a placeholder
     into the destination's matching input and leave the John Doe chart with no header name. A name typed in with
     use `callsign` but without that provenance is not refused, and moves.
   - **A name struck as false on the chart it is on.** When `name_repudiation` (db/025) holds a row for `from` and
     exactly the entry's value, the door refuses: *"this name was struck as false on the chart it is on; it stays
     there, with the entry that says why"*. Moved, it would escape a strike keyed on its source chart and read as
     current. The comparison is plain equality on the stored value, as the name projection's anti-join uses.

   These refusals bind this node's own door only. The structural floor runs the local checks only when
   `cairn.remote_apply` is not on, so a peer's move of a callsign or a struck name is admitted as stated
   (ADR-0118 decision 9), as any peer's move is.
7. **Every demographic move needs a countersignature,** and this ADR keeps that rather than loosening the tier.
   `cairn_reattribution_needs` (db/094) is not edited. It counts an event as the mover's only when a key of the
   mover's actor signed it, or when the mover vouched for it with an `attested` note vouch, which only a note part
   can carry. The verbs that write demographic entries sign them with a machine's key, never a clinician's:
   `cairn-node patient-demographics` with an enrolled device actor's key, the terminal service's registration
   with the node's. A test pins that an entry signed by the node's key needs 1, with the reason *"event X was not
   signed or vouched for by the mover"*. The record does not say which person entered the entry, so nobody can
   move it as their own. A clerk who put an address on the wrong chart therefore needs a second person, where paper
   needs none (filed as [#1276](https://github.com/cairn-ehr/cairn-ehr/issues/1276)).
8. **The allergy readers that decide "on this chart" read the chart an event is on now.**
   - db/074's correction door looks for the `correction-of` target among allergy entries whose
     `cairn_chart_of(event_id, patient_id)` is the correction's chart; db/075's `cairn_allergy_target_type`, which
     the challenge and retraction doors use, does the same. Without these, an allergy moved to B could be
     corrected, de-labelled or entered in error only from A, the chart it is no longer on.
   - The count of a chart's unreadable allergy events, the sign on B that a peer moved there an allergy line this
     node cannot read, is now db/095's `cairn_allergy_unreadable_count(uuid[])`, which `allergy/read.rs`
     calls. It counts allergy events of the four types with no projection row whose chart now is one of the
     charts asked about. It is a SECURITY DEFINER granted to `cairn_window` and revoked from `cairn_agent`
     (#1129), because the window runs this read and holds no grant on `event_reattribution`; it returns a number,
     never a row.
   - The count **gathers its candidates first**: the allergy events signed under one of the charts (the chart
     index) UNION those the overlay moved to one, in a MATERIALIZED CTE, and only then asks `cairn_chart_of`. An
     overlay sub-select inside an `OR` is never pulled up by the planner, which then scans every allergy event on
     the node. `event_reattribution` has no index on `to_patient` yet; a `shortcut:` comment in db/095 says to add
     one when moves are common.
9. **The re-fold queues the duplicate check.** A moved name, sex, date of birth or identifier changes what both
   charts match. db/056's triggers fire on INSERT and UPDATE, and a chart the move left with no row of a table
   (A's only name moved away) is only deleted from, so it would never be checked again. `cairn_refold_charts`
   (db/091 section 3) therefore inserts a `change` row into `match_pending`, and notifies, for every chart it
   re-folds that has a `patient_chart` row, whenever its table closure holds `patient_name`,
   `patient_demographic` or `patient_identifier`. It is in the re-fold, not in the move's applier, because a
   withdraw's undo (db/093) calls the re-fold directly.
10. **One CLI verb, `cairn-node reattribute <event> --to <chart>`,** moves the statement any of its events belongs
    to. `note-reattribute` is an alias of it, and `--note <id>` is kept as the older spelling. The CLI reads the
    event's chart now and its statement in one read, and the floor checks the same set again.
11. **Generation 95, window floor 90.** db/095 adds one door the window can call and removes none, so an older
    window keeps working (`WINDOW_FLOOR_LEDGER`'s generation-95 entry).

## Paper parity (§1.2)

The paper counterpart is the allergy sticker or the registration sheet taken out of the wrong folder and put in the
right one, with a slip left where it was: *removed to another chart*, date, initials. Paper takes 3 acts (pull, file,
leave the slip). The architecture forces 1 signed act for an allergy line whose every event the mover signed within
the last 24 h (the slip and the destination's mark are derived), and 2 where a countersignature is needed. A
demographic entry always takes 2, which is heavier than paper in people, though the count does not exceed paper's
(#1276). The mover names one event and a destination; the database finds the rest of the statement. The budget, 10 s
from deciding to move to seeing the line on the right chart (§5.5's tier-1 target), is measured by slice 5, the first
runnable clinical surface.

## Consequences

- **Built:** `cairn_statement_of`, `cairn_allergy_unreadable_count`, the edited doors and readers, the re-fold's
  queueing and the `reattribute` verb (`db/095`, generation 95). The window draws no mark on a moved allergy or
  demographic entry yet, as it draws none on a moved note: slice 5.
- **Not guaranteed:**
  - **A part that arrives after its statement moved is left behind** on the source chart
    ([#1269](https://github.com/cairn-ehr/cairn-ehr/issues/1269),
    [#1263](https://github.com/cairn-ehr/cairn-ehr/issues/1263) item 1). For an allergy this can under-warn: a
    peer's correction arriving after the line moved to B projects on A, and B keeps the uncorrected allergen until
    someone sends the correction after its line. A late retraction or challenge left on A only over-warns on B.
    Nothing yet tells anyone a part was left behind.
  - **A part this node holds but cannot read is not in the statement and stays behind** when its statement moves,
    as for notes since slice 2.
  - **A peer-signed retraction of a retraction, or a peer's challenge of a "no known allergies" statement or of
    another challenge,** is in no statement (decision 2). It cannot be moved, and it stays on the source chart when
    the line it hangs off moves.
  - **A de-label accepted because of a misfiled medication stays on the source chart's allergy.** Nothing links a
    challenge to the medication line that prompted it; the remedy is the existing retraction. Slice 4b files the
    issue.
  - **A window built before generation 95 counts unreadable allergy events by the chart they were signed under.**
    Against a generation-95 node it counts a moved unreadable allergy on the chart it left, and not on the one it
    reads under. The window floor stays 90 by design (decision 11).
  - **An older node (generation 91 to 94) applies a peer's allergy or demographic move,** because its apply side is
    already general, but its own door still refuses to make one, its db/074 and db/075 doors look for a target on
    the chart it was signed under, and its re-fold does not queue the duplicate check.
  - **No test reaches the countersign door's empty-statement path** for a peer's `needs` 1 move of a statement this
    node cannot read or does not move. By reading the code it refuses with the stale sentence (decision 5).
  - **`cairn_refold_charts` cannot use the chart index:** its candidate filter puts the overlay sub-select inside
    an `OR` (slice 2's code, unchanged here;
    [#1277](https://github.com/cairn-ehr/cairn-ehr/issues/1277)).
- **Slice 4b still owes:** medication. A medication line moves whole (every event of its thread, including given
  records, sign-offs and set-aside versions), as a new branch in `cairn_statement_of`; the given-dose rule (a line
  holding a standing given record moves only when the mover states that the destination's patient received every
  dose, `dose_received_by`); a sign-off whose signed chart differs from the chart it reads under now counts as out
  of date; a line in a reconciliation group is refused until it is separated; and db/043, db/048, db/078 and db/082's
  readers routed or justified. A moved medication line's allergy-override reason was written about the source
  patient's allergy; what the window says about it is slice 5's.
- **Next:** slice 4b (medication), then slice 5 (the window: gesture, tray, *under-review* marks, and the §1.2
  measurements), then slice 6 (the wrong-mark repair).
