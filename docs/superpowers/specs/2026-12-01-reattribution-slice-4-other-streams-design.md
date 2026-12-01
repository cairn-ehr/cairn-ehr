# Reattribution slice 4: allergies, demographics and medication — design

- **Date:** 2026-12-01
- **Issues:** #1219 (reattribution), #1226 (wrong-chart entry, the whole-project review's Critical finding)
- **Builds:** [ADR-0118](../../spec/decisions/0118-reattribution-moves-whole-statements-by-overlay.md) decisions 1,
  5, 6 and 9, as amended by [ADR-0119](../../spec/decisions/0119-reattribution-tier-3-is-the-two-person-rule.md).
- **Follows:** slice 2 (PR #1261, `db/091`: a note moved by its author) and slice 3 (PR #1264, `db/092`–`db/094`:
  one countersignature, and withdraw).
- **Maintainer's choices (2026-12-01):** a medication line carrying a *given* dose moves only when **the mover
  states who received it** (the given-dose rule below); the slice is built as **two PRs**, 4a then 4b.

## Intent

Today only a note can be moved to the right chart. A medication line, an allergy line or a demographic entry
filed under the wrong chart stays there: db/091's local door refuses it with "only a note can be moved in this
build". For an allergy that leaves a false allergy on one patient and none on the other. This slice lets all
three streams move, by the mechanism slices 2 and 3 built, which already serves every `clinical.*` and
`demographic.*` type at the apply side (`cairn_event_type_movable`, db/005; spike 2 ran all three streams).

What is missing is at this node's own door and its readers:

1. the door knows only one kind of whole statement, a note (`cairn_note_statement`);
2. readers that the inventory (`event_chart_readers.rs`) marks "other streams" still read an event's *signed*
   chart;
3. a medication line carries judgements made about the patient it was filed under (a dose recorded as given, a
   sign-off), which a note does not, and the design so far has no rule for them.

## Goals

**4a (first PR): the general door, allergies, demographics.**

1. One function says which whole statement an event belongs to, for every movable stream. The move door, the
   countersign door's "has it grown" check and the CLI all read it.
2. An **allergy line** moves whole: the entry, every correction in its chain, every de-label challenge of one of
   those entries, and every retraction of any of them. A **"no known allergies"** statement moves with its
   retractions.
3. A **demographic entry** (one `demographic.field.asserted` or `demographic.identifier.asserted` event) moves
   alone. A name struck as false on the source chart is refused (ADR-0118 decision 5).
4. `cairn-node reattribute <event>` moves the statement that event belongs to. `note-reattribute` keeps working.
5. Every allergy and demographic reader marked "other streams" reads the chart the event is on now, or says why
   not.

**4b (second PR): medication.**

6. A **medication line** moves whole: every event on its thread (below).
7. **The given-dose rule** (maintainer, 2026-12-01).
8. **A sign-off given on another chart does not count** on the chart the line moved to.
9. A line in a reconciliation group is refused until it is separated.

## Non-goals

- **The window.** No gesture, tray or mark (slice 5). This slice is the floor, the CLI and the reads.
- **Moving several statements in one event**, and the emptied chart (slice 6, the wrong-mark repair).
- **Moving a reconciliation group whole** (owed to slice 6; an issue is filed by 4b).
- **A part that arrives after its statement moved** (#1269, #1263 item 1). Unchanged and still open; see
  *Not guaranteed*.
- **Re-judging at the remote door.** A peer's move is admitted as stated (ADR-0118 decision 9).

## Anti-goals (a failure even if it "works")

- **A statement split across two charts by a local move.** Half an allergy line on each chart is worse than a
  misfiled one: the retraction on A no longer hides the entry on B.
- **A second definition of "whole statement".** The door, the grown check and the CLI must read one function, or
  they will disagree about what a move must name.
- **A given dose that leaves the chart of the patient who received it** (the reason for the given-dose rule).
- **A signature read as given on a chart its signer never looked at** (#768's lesson).

## Approaches considered

1. **One PR for all three streams.** Rejected: slice 3 alone was about 1,500 lines of SQL and left ten follow-up
   issues, and medication carries every hard rule here.
2. **Two PRs: 4a the general door with allergies and demographics, 4b medication.** **Chosen by the maintainer.**
   4a proves the generalised door on the two streams whose units are simple and carry no executed effect.
3. **Three PRs, one per stream.** Rejected: allergies and demographics each add little once the door is general,
   so the third PR mostly buys another two-hour gate.

Within 4a, for how the door learns a statement's shape:

- **(a) One function, `cairn_statement_of(event)`, returning the closed set, with one branch per stream.**
  **Chosen** (my call). One place to read, and the door's two set checks ("leaves out", "is not part of") stay
  as they are.
- **(b) Per-stream branches inside the door.** Rejected: the countersign door's grown check and the CLI would
  each need the same branches (three copies of one rule).
- **(c) A registry table mapping event type to a statement function.** Rejected for now: four entries do not
  earn a table and dynamic SQL in a door.

## Design — 4a

A new file, `db/095_reattribution_streams.sql` (generation 95). The window floor stays 90: the floor is the
oldest window this schema still serves, and an older window's own reads keep working. In-place edits to db/091,
db/094, db/074 and db/075 ride the content hash (ADR-0080).

### 1. `cairn_statement_of(p_event uuid) RETURNS uuid[]`

The whole statement the event belongs to, sorted, read from the projections exactly as `cairn_note_statement`
is (so a part this node cannot read is not in it). It works from **any** member, not only a root. Empty when the
event is not held, is not readable, or is of a type this build does not move.

**Scoped to one chart:** of the members the table below gives, only those reading under the same chart as
`p_event` now (`cairn_effective_chart`) are returned. Without this a statement that already straddles two charts
could never be moved again: check (c) refuses a set naming both halves ("reads under chart …") and check (d)
refuses a set naming one ("leaves out"). With it, a part left behind on A (#1269) is a statement of its own
there and can be sent after its line, and the original move can be reversed. A local move still takes every
member on the chart with it, so it cannot split a statement that is whole. This applies to notes too (the
filter is in `cairn_statement_of`, not in `cairn_note_statement`).

| The event is | The statement is |
|---|---|
| a note part, or a vouch of one | `cairn_note_statement` of the part's root (walk `addendum-to` up; a vouch starts at its target) |
| an allergy entry, a challenge, or a retraction whose target is an entry or a challenge | every entry connected to it by `correction-of` in either direction; every challenge whose target is one of those; every retraction whose target is one of those entries or challenges |
| a "no known allergies" statement, or a retraction whose target is one | that statement and every retraction of it |
| a `demographic.field.asserted` or `demographic.identifier.asserted` event | that event alone |
| anything else (medication until 4b) | empty |

`cairn_note_statement` stays, called by it. STABLE, `REVOKE … FROM PUBLIC`; granted to nobody new (the CLI runs
as the owner; the window's use is slice 5's decision).

### 2. The move door (db/091 section 5, checks (c) and (d))

- (c) keeps "held" and "reads under `from` now", and keeps the discarded-draft refusal. The type refusal becomes:
  the event's statement is empty → *"event X (type T) cannot be moved in this build, or it or the statement it
  belongs to cannot be read on this node"*. (The last clause was added when the plan was written, and again
  after the final review, so that it is true for a readable part whose entry or note is not: an allergy this
  node cannot read has an empty statement too, and "in this build" alone would be untrue for it.)
- (d) becomes: `v_whole := cairn_statement_of(p_ids[1])`; the set must equal it. The two existing refusals stay,
  worded for a statement instead of a note: *"the move leaves out event X, which belongs to the same statement; a
  statement moves whole"* and *"event X is not part of the statement event Y belongs to (or cannot be read on
  this node)"*. The "exactly one part that is not an addendum" test goes: equality with one statement implies it.
- A new check for a demographic name: when the event is a `demographic.field.asserted` with `field = 'name'`
  and `name_repudiation` holds a row for `(from, that value)`, refuse: *"this name was struck as false on the
  chart it is on; it stays there, with the entry that says why"* (ADR-0118 decision 5; premise P8, never run).
- A new check for a John Doe callsign: a name with `facets.use = 'callsign'` and provenance
  `system:john-doe-registration` is refused: *"a callsign names the chart, not the person; it does not move"*.
  It is born with the registration (db/030 reads it under its signed chart), and moved it would put an
  "Unknown-…" name into the destination's matching input.
- (e) one pending move per statement, and (f) the tier, are unchanged. `cairn_reattribution_needs` needs no edit:
  its "vouched for" clause reads only note vouches, so an event counts as the mover's only when the mover's key
  signed it. An allergy line a colleague later retracted therefore needs a countersignature.
- **Every demographic move needs a countersignature.** No human signs a demographic entry: the CLI signs with
  the device actor's key and registration with the node's, and the recorder "bears no responsibility"
  (`patient/demographic.rs`). The record cannot say whose entry it is, so nobody can move it as their own. This
  is the existing rule failing closed, and 4a keeps it (my call) and files an issue: a clerk who put an address
  on the wrong chart needs a second person to move it, where paper needs none. The everyday remedy stays what it
  is today (enter it again on the right chart; a newer entry wins on the wrong one). The move matters for the
  wrong-mark repair, which needs a countersignature anyway.

### 3. The countersign door's grown check (db/094, check (4))

Reads `cairn_statement_of` of the move's first named event instead of `cairn_note_statement`. Same refusal.

### 4. Readers that must read the chart an event is on now

| Reader | Today | Change |
|---|---|---|
| db/074, a correction's target "on this chart" | `event_log.patient_id = body patient_id` | `cairn_chart_of(event_id, patient_id) = body patient_id` |
| db/075 `cairn_allergy_target_type` (challenge and retraction doors) | the same | the same |
| `allergy/read.rs` `UNREADABLE_SQL` (the count of a chart's unreadable allergy events) | `e.patient_id = ANY (charts)`, run with the window's rights | a new definer function in db/095 that counts over the events signed under the charts **or moved to them**, keeping those that read under one of the charts now |

Without the first two, an allergy moved to B could be corrected or retracted only from A, the chart it is no
longer on. The third is the only sign on B that a peer moved an allergy line there which this node cannot read.
The window runs that read itself (`cairn-gui-tauri/src/allergies.rs`) and holds no grant on
`event_reattribution`, so the count becomes a window-facing function: one new row in
`db/window_door_surface.txt`. It must use both index paths (signed here, moved here), as `cairn_refold_charts`
does, never `cairn_chart_of` over every allergy event on the node. `event_chart_readers.rs` is updated (counts
and reasons); db/043 and db/048's "other streams" rows are medication and sensitivity and stay for 4b.

### 5. The matcher's queue

A moved name, date of birth or identifier changes what both charts match. db/056's triggers fire on INSERT and
UPDATE, so the re-fold's re-inserts queue a chart that still has rows. A chart left with **no** row of a table
queues nothing, so `cairn_refold_charts` queues every chart it re-folds whenever its table closure holds one of
the matcher's inputs (`patient_name`, `patient_demographic`, `patient_identifier`). It goes there, not in the
move's applier, because a withdraw's undo calls `cairn_refold_charts` directly (db/093). How (a direct insert
into the queue, or a helper) is the builder's.

### 6. The CLI

`cairn-node reattribute <event> --to <chart> --reason … [--basis …]`: the same flags and output as
`note-reattribute`, with `<event>` any event of the statement. In `reattribution.rs`, `move_note` becomes a
generic `move_statement` reading `cairn_statement_of` (`submit_move` is already generic); `note-reattribute`
calls it. Countersign, withdraw and pending already work on any move.

### What the two charts read after a move (data only; drawing is slice 5)

- **Allergy.** The line leaves A's list and reads on B, where the medication check sees it at once (the check
  reads the chart's allergies when a list is read or a line is charted). A's medications are no longer checked
  against it.
- **Demographics.** A's field falls back to the value the moved entry displaced (spike 2, finding 2). B's field
  is picked by the ordinary rule from its own entries and the arrived one.

## Design — 4b (decided here; its own plan pins the detail)

- **The unit:** every event of one medication thread: the statement, dose changes and corrections, coding and
  its corrections, withholds and releases, the stop, given records and their retractions, sign-offs, and the
  set-aside versions (and their "checked" and restore events) that hang off the thread by `alternative_to`.
  `cairn_statement_of` gains the branch. A reconciliation or separation event is never part of a line.
- **The given-dose rule.** A line holding a given record that has not been withdrawn:
  - needs a countersignature (ADR-0118 decision 9, already);
  - is moved only when the move states `dose_received_by: "destination"`: an additive key in the reattribution
    payload, by which the mover attests that the patient on the destination chart received every dose recorded
    as given;
  - is **refused** when the mover says the source patient received it, or that it is not known (CLI
    `--dose-received-by destination|source|unknown`). The refusal gives the remedy: *stop the line on this
    chart and chart it afresh on the other*. "Not known" is refused (my call) because a drug that may be in A's
    body must stay visible on A's chart.
  - The local door refuses a set with a standing given record and no `dose_received_by`. The remote door admits
    a peer's move as stated.
- **The sign-off rule.** In `medication_thread_attestation` (db/034), a sign-off whose signed chart differs from
  the chart it reads under now is `stale` ("out of date, sign again"). #768 already forces this for a sign-off
  filed under the wrong chart; a move makes the same fact true by another route. Moved back, it counts again.
- **Reconciliation groups.** The local door refuses a line that is a member of a group (`medication_group_member`),
  naming the group: *separate it first*. (A peer's move naming a reconciliation event already raises in the
  re-fold and is penned.)
- **Readers:** db/048's sealed medication count, db/043's deferred sensitivity, db/082's given/stop check and
  db/078's draft doors are looked at and routed or justified.

## Not guaranteed (say so in the ADR and HANDOVER)

- **A part that arrives after its statement moved is left behind** (#1269, #1263). For allergies this can
  under-warn: a peer's *correction* of an allergy, arriving after the line moved to B, projects on A; B keeps the
  uncorrected allergen. A late retraction or challenge left on A only over-warns on B. 4a comments on #1269 with
  this case.
- **A de-label accepted because of a misfiled medication stays on the source chart's allergy.** Nothing links a
  challenge to the medication line that prompted it. The remedy is the existing retraction; 4b files an issue.
- **A statement with a part this node cannot read moves without that part** (as notes do since slice 2).
- **A moved line's allergy-override reason was written about the source patient's allergy.** It travels as
  signed. What the window says about it is slice 5's.
- **An older node** (generation 91 to 94) applies a peer's allergy, demographic or medication move already: the
  apply side has been general since slice 2. Its own door still refuses to make one.

## Constraints

- An applier reads only events held and its tables; doors may read the clock and the registry (ADR-0120).
- Lock order: the move's lock, then charts in uuid order (Ruling R7). Nothing here adds a lock.
- A whole-row `event_log` reference is a grant on every column: readers the window calls pass columns
  (`cairn_chart_of`), never the row.
- Additive only: `dose_received_by` (4b) is a new optional payload key; no existing key changes.
- New pinned counts: none expected in 4a (no new event type, no new projection, no new `LocalDbFault` read
  beyond the CLI's); the builder checks `hex_decode_helper.rs` and `db_errors_stay_legible.rs` anyway.

## Paper-parity benchmark (§1.2)

- **Paper counterpart:** the allergy sticker, the medication chart or the registration sheet is taken out of the
  wrong folder and put in the right one, and a slip is left where it was: *removed to another chart*, date,
  initials. For a chart with a dose signed as given, paper has the same extra act: establish who was dosed.
- **Steps:** paper N = 3 (pull, file, leave the slip) → architecture M = 1 signed event at `needs` 0 (the slip
  and the destination mark are derived), plus one countersign where paper has one. `dose_received_by` is a field
  of that one event, not a second act. Window target K = 1 (slice 5). M ≤ N. **One case is heavier than paper:**
  a demographic entry always takes a second person (design 4a §2), where a clerk re-files a registration sheet
  alone. Filed by 4a as an issue; the step count (2) still does not exceed N.
- **Time + cognitive load:** §5.5's tier-1 target is under 10 s. Budget: 10 s from deciding to move to seeing
  the line on the right chart, measured by slice 5, the first runnable surface.

## Tests (4a's acceptance, each written red first)

1. `cairn_statement_of`: from each member of a note, an allergy line (entry, correction, challenge, retraction
   of the entry, retraction of the challenge), a "none" with a retraction, a demographic event; empty for a
   medication event and an unheld id. A statement with one part on another chart: each half is its own
   statement, the left-behind part can be sent after its line, and the original move can be reversed.
2. The door: an allergy line moved whole succeeds; each way of leaving a member out is refused by name; an
   extra event is refused; a medication event is refused.
3. After the move: A's allergy read lists nothing of the line, B's lists it with its challenge and retraction;
   a correction and a retraction written on B against the moved entry are admitted, and the same on A refused.
   An unreadable allergy event moved to B is counted on B and not on A, read as `cairn_window`.
4. Demographics: the spike-2 cases through the real door (a displaced sex returns on A; a name and an address
   leave A); an identifier; a struck name refused (P8); both charts queued for the duplicate check, including a
   chart left with no name, and after a withdraw's undo; a John Doe callsign refused; a demographic move by the
   person who entered it still needs 1.
5. Convergence, as slice 2: a heal reprojection, a late key and a prefix rebuild leave the tables as the move
   did; move back restores the tables.
6. Tier: a line with a colleague's retraction needs 1; countersign takes effect; withdraw undoes; the grown
   check refuses a countersign after a new correction.
7. The CLI: `reattribute` on a note root, an addendum, an allergy challenge and a demographic event.
8. The two source guards (`event_chart_readers.rs`, `projection_invocation_sites.rs`) pass with their new rows.

## Left to the builder

- The SQL shape of the allergy closure (a recursive walk over `clinical_allergy.refs` and the two target
  columns), and whether `cairn_statement_of` is one function or one per stream behind it.
- How the applier queues both charts for the matcher.
- Test file layout; wording of refusals beyond the sentences fixed above.

## Decided in review (the builder check, 2026-12-01)

A reviewer read this document against the code as a builder would. Five findings, all folded in above: no human
signs a demographic entry, so every demographic move needs a countersignature (§2); a John Doe callsign must not
move (§2); the unreadable-allergy count runs with the window's rights and needs its own function (§4); a
statement already split across two charts could never be moved again, hence the one-chart scope (§1); the
matcher's queueing belongs in the re-fold, which a withdraw's undo also calls (§5).

## Calls made in writing this up (for the maintainer to check)

1. **Every demographic move needs a second person**, because the record does not say who entered a demographic
   entry (4a). An issue is filed; the tier rule is not loosened.
2. "Not known" who received a dose is refused, like "the source patient" (4b).
3. A sign-off counts again when a line is moved back to the chart it was signed on (4b).
4. A reconciled line is refused until separated; moving a group whole waits for slice 6 (4b).
5. A John Doe callsign never moves (4a).
6. A statement is scoped to the chart its named event is on, so a part left behind can be sent after its line.
   This changes what `note-reattribute` does for a note that is already split (it could do nothing before).
7. One generic CLI verb, `reattribute`; `note-reattribute` stays as an alias in effect.
8. The window floor stays 90 in 4a: an older window shows a moved allergy with nothing saying it moved, as it
   does a moved note, until slice 5.
9. A late-arriving correction to a moved allergy can under-warn on B until someone sends it after the line, and
   nothing yet tells anyone it was left behind (#1269).
