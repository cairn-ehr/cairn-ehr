# Reattribution (§5.5) — design draft

**Status: ACCEPTED as
[ADR-0118](../../spec/decisions/0118-reattribution-moves-whole-statements-by-overlay.md) (2026-11-29).
Nothing is built.** The six decisions are the maintainer's. The premises were run twice: the first run
found three FALSE ([Premises: what running them showed](#premises-what-running-them-showed)); the revised
mechanism was then run as spike 2 and holds ([Spike 2](#spike-2-the-revised-mechanism-run)). Two further rulings
the same day: §5.5's tier-1 care-context condition is dropped until an encounter record exists, and the re-fold
serves every stream, notes included. Next: slice 2, planned in
[`plans/2026-11-29-reattribution-slice-2-notes.md`](../plans/2026-11-29-reattribution-slice-2-notes.md).
Drafted 2026-11-29 for #1219, where ADR-0115 decision 6 names reattribution as the only repair for a wrong
synthetic mark. Five decisions went as recommended; decision 5 went the other way (demographics MOVE), and the
design below is revised for it.

## Intent

A clinical event filed under the wrong chart can be put right: it stops reading as part of chart A and
reads as part of chart B. The original stays where it was signed, nothing is erased, and the move is
itself a signed, attributable event that can be reversed by another one.

Two different errors need this, and they are not the same size:

- **A misfiled note** (the frequent one: a clinician with two charts open saves into the wrong one).
  One note, moved by its author, minutes later.
- **A chart with the wrong synthetic mark** (the one #1219 is waiting on). Everything on the chart
  except its registration, moved by someone who is probably not the author, across a line the floor
  otherwise never lets anything cross.

The spec ([identity §5.5](../../spec/identity.md#55-reattribution-one-primitive-tiered-workflows)) gives
one primitive for both: *"event set E belongs to UUID-B, not UUID-A"*, with three workflow tiers. This
draft keeps the primitive. It proposes to change five things the spec text assumes, the first four
because of a fact in the tree, listed next.

## What the tree says (checked 2026-11-29)

Every row was read in SQL or Rust that runs, not in a comment, unless it says otherwise. The ones that
carry weight were then run as tests: see
[Premises: what running them showed](#premises-what-running-them-showed). ADR-0114 was accepted on a
premise read and never run, and was withdrawn the same day.

| # | Fact | Where |
|---|---|---|
| F1 | An event's chart is a field of its **signed** body, copied to `event_log.patient_id`. `event_log` refuses every UPDATE and DELETE. So a move can only be an overlay. | db/005 (`b ->> 'patient_id'`), db/001 `event_log_no_update` |
| F2 | One trigger dispatches every event to its projection functions, and each takes the `event_log` **row**. The clinical and demographic ones read `e.patient_id`; the identity-algebra ones read their subject from the payload (see [Demographics move](#demographics-move)). | db/005 `cairn_projection_dispatch` |
| F3 | Projections are not the only readers of an event's chart. The safety projection, the "first event must be a registration" rule, the sealed-without-custody counts, the draft doors, note rule 6a, vouch filing and the allergy-retraction door all read `event_log.patient_id` directly. **Not a closed list:** the PR #1260 fact-check found more, among them `cairn_effective_sensitivity` (db/048), the allergy correction check (db/074), the medication given/stop check (db/082), the medication-draft doors (db/078), and in Rust the shred's tombstone filing (`shred.rs`). | db/049, db/001, db/048, db/065–066, db/064, db/071, db/075 |
| F4 | `cairn_reproject` heals by replaying and **never removes a row**; rebuild works only by event-type prefix. | db/039 |
| F5 | The erasure shred already removes one event's rows from the clinical projections (by `content_address`, and the initial-dose row by its event id) and re-folds what is left, but only for the medication threads the event names. | db/037 `cairn_execute_shred`, `cairn_refold_after_shred` |
| F6 | **A medication thread belongs to one chart for life.** The door refuses an event on a thread under another chart. Today's only remedy for a stray is "stop this line and record the drug again; the stray stays". The code says in so many words that no verb re-files it. | db/031 `cairn_guard_medication_patient`; `cairn-medication-view/src/chart.rs` |
| F7 | A note is one event per part. Its vouches, its addendum chain and rule 6a all key on the original chart. Move only the root and its sign-off stops counting on B and its addenda are orphaned on A. | db/064, db/071, `note/vouch_read.rs` |
| F8 | The door takes **one** attestation and **one** attester per event. There is no slot for a second person. | db/005 step 4 |
| F9 | A `suppressing` event that targets another author's event is refused outright (ADR-0043's owner gate), and takes exactly one target id. | db/005 step 5 |
| F10 | **Nothing records that anyone viewed a chart or an event.** No audit, view-log or inbox table exists. What exists is who *signed or attested* what. | whole of db/ |
| F11 | Trust is per chart (`chart_trust`), with a slot left for "pending reattribution". There is no per-event trust state. | db/024 |
| F12 | A sealed body is sealed under a per-event key bound to the event id only. Nothing binds it, or any grant, to a chart. Sequester is not built. | `cairn-event/src/seal.rs`, db/037, db/048 |
| F13 | Chart-wide sensitivity grades are resolved through the event's **envelope** chart, and the safety signal is a signed field coarsened at write time against that chart's grade. | db/048 `cairn_effective_sensitivity`, db/049 |
| F14 | Linked charts already read as one for medication, notes and allergies. Reattribution matters only between charts that are **not** one person. | db/054, db/088, the three read modules |
| F15 | A node on an older build admits an unknown event type as *deferred*: no projection, no effect. | db/020 |
| F16 | The synthetic line stops identity acts only: links (db/018), match proposals and the matcher's hard veto (db/088). It also cuts the linked-chart read (db/088). Nothing at event level would stop a move across it. | db/018, db/088 |

## Where this draft departs from the spec text

1. **The unit that moves is a whole clinical statement, not any single event** (F6, F7; decided,
   see decision 1). A medication
   thread moves entire, with its doses, holds, attestations and given records. A note moves as its
   compound: the root part, its addendum chain and their vouches. The door refuses a set that is not
   closed under these, and names what is missing. §5.5 says "event-granular (a single note,
   observation set, or order can move)"; its own examples are whole statements, and the tree makes any
   finer cut wrong: half a thread on each chart is the state the medication floor already flags as a
   defect.
2. **"All projections respect it" is not enough** (F3). At least seven places read an event's chart
   without going through a projection (a later fact-check found more; see F3's note). Each must read the
   *effective* chart or say why not, and a source-level inventory test must fail when an unlisted one is
   added, or the overlay will be contradicted somewhere nobody looked.
3. **The second sign-off is a second event** (F8). §5.5's tiers 2 and 3 (*needs 1* and *needs 2*
   below) cannot be "one event with two signatures". They are a reattribution that stands *pending*
   until one or two other people countersign it, each with an event of their own. This is the shape a
   note co-signature already has.
4. **The contamination cascade's "everyone who viewed it" cannot be built yet** (F10). There is no
   record of viewing to ask. This draft delivers what the record supports (who signed, attested or
   built on the moved content, and a standing mark on both charts) and says plainly that the viewer
   list and the disclosure-scope query are **not delivered**. Recording who viewed what is a decision
   of its own, with privacy weight, and should not arrive as a side effect of this one.
5. **The tier conditions differ from §5.5's table.** *Needs 0* (§5.5's tier 1) drops its "destination
   patient in author's active care context" condition, which nothing in the tree records. *Needs 2*
   adds the synthetic line (decision 4). The first was **ruled 2026-11-29: dropped** until an encounter
   record exists (ADR-0118 decision 9).

## Proposed design

### The event

`identity.reattribute.asserted`, identity-plane and therefore in the clear (ADR-0052 §2), so a node can
act on it without custody of the bodies it names.

```
from:      chart A
to:        chart B
events:    [event ids]          the closed set that moves
reason:    free text, required  ("saved into the wrong open chart")
basis:     misfiled | wrong-chart | wrong-mark | identity-theft | other
needs:     0 | 1 | 2            countersignatures required (the tier, stated)
```

Always attested by an enrolled human. No agent may move content between charts; an advisory actor can
at most propose. It is **reversed by another reattribution** (B back to A), never withdrawn.

Classified `suppressing` with `targets_other_author = FALSE`, as `identity.repudiate.asserted` is. That
forces the human attestation at the door (ADR-0010) and keeps it out of ADR-0043's owner gate, which
would otherwise refuse *needs 1* and *needs 2* outright and accept only one target (F9). The tier rules
below live in the event's own check function.

### How it takes effect

> [!WARNING]
> Three bullets below were written before the premises were run and are **wrong as stated**. They
> are kept, struck through in effect by the notes beside them, so the record shows what was
> believed and what was found. The corrected mechanism is in
> [Premises: what running them showed](#premises-what-running-them-showed).

- A standing table, `event_reattribution`, holds for each moved event the chart it now reads under and
  the overlay that says so. Where several overlays name one event, the latest by HLC wins, with the
  content address as the tiebreak (the #115 rule). A *pending* overlay (countersignatures outstanding)
  moves nothing.
- **The dispatcher substitutes the effective chart** (F2). `cairn_projection_dispatch` hands each
  projection function the event row with `patient_id` replaced by the effective chart. ~~One change, in
  the one place every projection is reached~~ **FALSE: there are three places** (finding 1 below). No
  projection function is edited; that part held.
- **When an overlay takes effect on an event already held**, its rows are removed from every
  projection by `content_address` and the event is dispatched again, now under B (F5 is the template;
  F4 is why a replay alone would not do). **INSUFFICIENT: this loses the source chart's own standing
  value, and cannot find a name or an address at all** (findings 2 and 3 below).
- **Order of arrival does not matter.** Overlay first, event later: the dispatcher already finds the
  standing row (**run, holds**). Event first: the overlay's own applier does the remove-and-redispatch.
  ~~The same holds under `cairn_reproject`, which goes through the same dispatcher.~~ **FALSE:
  reprojection does not go through the dispatcher, and puts a moved row back** (finding 1 below).
- **The direct readers** (F3; not only the seven first listed) read through one view, `event_log_effective`, and an inventory
  test lists every reader of `event_log.patient_id` with its reason.

### What the two charts show

- **Chart A:** the moved statement leaves the working views. A's history shows a struck entry: *moved
  to another patient's chart, by whom, when, why*. It does not name B's patient: A's readers have no
  claim to know who B is. It gives the reattribution's event id, which someone entitled to open B can
  follow.
- **Chart B:** the statement appears in place, by its own clinical time, marked *moved here from
  another chart, by whom, when*. Its original signature still verifies, over bytes that name A; the
  mark is what explains that.
- **While pending:** both charts read `under-review` (the slot F11 left), and the statement stays on A,
  marked *move pending a second sign-off*.

### Tiers

The door computes the least number of countersignatures the move needs and refuses an event that
states fewer. A peer's event is admitted as stated: the node that authored it made the check, and the
remote door never refuses on a verdict another node could reach differently.

*Needs* 0, 1 and 2 are §5.5's tiers 1, 2 and 3.

| Needs | When | Paper counterpart |
|---|---|---|
| **0** | Every moved event was signed or attested by the person moving it; within the window (24 h by default, a policy value); nothing in the set records an executed effect; both charts on the same side of the synthetic line. (§5.5's care-context condition is not here; departure 5) | Pulling your own sheet from the wrong folder and filing it in the right one |
| **1** | Any *needs 0* condition unmet | The same, countersigned by the records officer or a senior clinician |
| **2** | A dispute is open on either chart; the basis is `identity-theft`; **or the move crosses the synthetic line** | Two countersignatures: three people with the mover, stricter than §5.5's two-person rule |

- **Executed effects:** a medication thread that carries a *given* record never qualifies for 0 (§5.5's
  auto-escalation). The move then says so on both charts: reattribution corrects the record, it does
  not close the incident.
- **Who may countersign:** the floor requires a *different* enrolled human. Which roles qualify is
  policy (principle 9); the supervision record (db/072) is the natural place to express it later.

### Confidentiality

- Nothing stops a reader of B opening a moved body today, because nothing is keyed to a chart (F12).
  So the move needs no key ceremony, and equally gives no protection: **moving a note onto B shows it
  to everyone who can read B.** That is the intent of the act, and it must be said on the screen that
  performs it.
- Grades resolve through the effective chart (once `cairn_effective_sensitivity` reads it; F3), so a moved statement takes B's chart-wide grades and
  loses A's; a grade asserted on the event itself travels with it (F13).
- The signed safety signal was coarsened against A's grade when the event was written and cannot be
  changed (F13). On B it may be coarser or finer than B's grade would have made it. Stated, not solved.

### Crossing the synthetic line, and the wrong mark

A move across the line is the repair ADR-0115 decision 6 names, and it is also the one act that can put
invented data into a real person's record. So it is allowed, always needs two countersignatures, and
both charts say what happened.

Repairing a wrong mark is then: register the patient correctly as chart B (an ordinary registration,
with its own search); move A's clinical statements to B in one reattribution; A keeps its registration,
its mark, and a history of what left.

- **Demographics move with the record** (decision 5). B is registered first, because a chart's first
  event must be its registration; A's demographic assertions are then moved to B like any other
  statement. See [Demographics move](#demographics-move).
- **A emptied this way says so.** A chart whose every clinical statement has been moved away reads
  *emptied: its record was moved to another chart* in search and on its header. This is derived from
  the overlays; no event flips A's state.
- **An event that reaches A afterwards** (a terminal that was offline still holds A open) lands on A
  and raises a flag for a further move. The move covers an enumerated set, never "everything, from now
  on": a standing redirect would be a link across the line under another name.

### Demographics move

Decision 5. A demographic assertion (a name, a date of birth, a sex, an address, an identifier, an
ethnicity) is a statement like any other and moves the same way. The first draft of this document said
demographic events take their subject from the payload. **That was wrong, and checked since:** the four
demographic projection functions key on the event's envelope chart (`e.patient_id`, db/010, db/012,
db/013, db/014; db/013's `patient_demographic_apply` replaces db/011's), so the dispatcher's
substitution reaches them. **Running it showed that is not enough for names and addresses**
(finding 3).

- **The unit** is one assertion event. Demographic assertions do not form threads.
- **B's own registration stands beside what arrives.** B was registered with a name and perhaps a date
  of birth; A's assertions then arrive too. Both are assertions on B and the per-field projection
  picks the standing value by its ordinary rule (provenance, then recency). Nothing is merged or
  overwritten.
- **A's registration event does not move.** It is the act that created chart A and carries A's mark
  and its search attestation. Moving it would leave A with no registration and give B two.
- **Identity-algebra events do not move** in this design: link, unlink, dispute, pending, identify and
  repudiate name their subject chart **in the payload** (db/018, db/023, db/024, db/025), so the
  substitution does not reach them, and they are statements about chart A as a chart.
- **The hazard this brings: a struck name can come back to life.** A name repudiated on A (a known
  false name, §5.5(a)) is hidden by a rule keyed on *(chart A, that value)*. Moved to B, the same name
  assertion is no longer covered by it and would show on B as a current name. So the door **refuses to
  move a demographic assertion whose value is repudiated on its source chart**: it stays on A, struck,
  where the repudiation that explains it also stays. P8 below is the test for it, not yet run.
- **The matcher sees both charts anew.** Moved identifiers and names change what B matches, so B is
  queued for its duplicate check when a move lands, as any chart is when its demographics change: the
  queue triggers fire on INSERT and UPDATE (db/056). Deleting A's rows queues nothing, so A is queued
  by the source re-fold's re-inserts (finding 2), or explicitly when nothing is left to re-insert.

## Not delivered by this design

- **The viewer list and the disclosure-scope query** (F10). Needs a record of viewing, which is its own
  decision.
- **Notification to anyone.** No inbox exists. What is delivered is the standing mark on both charts
  and the `under-review` state while pending.
- **An older node shows the statement on A** (F15), and a window older than the slice that draws the
  marks shows a moved note with nothing to say it moved. The window floor can be raised for the window;
  nothing can be done for a node that has not been upgraded. The same limit ADR-0115 carries.
- **Retracting a signed note** (#1226). A note that is wrong for *every* patient is not misfiled, and
  moving it is the wrong tool.
- **A finer cut than a whole statement** (one dose of a thread; one part of a note).

## Decisions for the maintainer

All six were decided by the maintainer on 2026-11-29. Each records what was recommended and what was
decided.

1. **The unit is a whole statement, not a single event.** **DECIDED by the maintainer, 2026-11-29:
   yes.** A medication thread moves entire and a note moves as its compound; "a medication thread
   belongs to one chart for life" (F6) stands unrelaxed. The alternative, relaxing it, is rejected.
2. **A second sign-off is a separate countersign event; the move stands pending until it arrives.**
   **DECIDED: yes** (as recommended). Rejected: a door with slots for several attesters.
3. **The viewer cascade is left out and said so.** **DECIDED: yes** (as recommended). A view-audit
   decision is to be opened as an issue of its own. Rejected: designing view recording here.
4. **A move across the synthetic line is allowed, with two countersignatures.** **DECIDED: yes** (as
   recommended). The stricter alternative (synthetic to real only when the whole record moves) was
   offered and not taken, so a single statement may cross, with the mover and two countersigners.
5. **Demographics are MOVED, not re-entered.** **DECIDED: move.** The recommendation was to re-enter
   them at the corrected registration; the maintainer decided against re-entering. See
   [Demographics move](#demographics-move) for what this changes and the one hazard it brings.
6. **First stream: notes.** **DECIDED: notes first** (as recommended). A wrong mark is therefore not
   repairable until the medication, allergy and demographic streams follow.

## Slices, if the above stands

Each is a PR of its own, tests first.

1. **Premises** (below), run and reported before anything is built: the first run is this draft's
   spike; the revised mechanism is spiked again before slice 2 starts.
2. **The floor for notes, needs 0.** The event, the standing table, the dispatcher's substitution, the
   remove-and-redispatch, `event_log_effective` and the inventory test; a CLI verb. A generation; a
   door-surface row.
3. **Pending and countersign** (needs 1 and 2); `under-review` on both charts.
4. **Medication threads, allergy lines and demographic assertions**, including a thread in a
   reconciliation group (refused until separated, or moved with its group), the executed-effect rule,
   and the refusal to move a repudiated name.
5. **The window:** *Move to the correct patient*, with the picker pre-filled from the author's open
   charts; the marks on both charts. A window-floor raise.
6. **Across the line and the emptied chart:** the wrong-mark repair, end to end, on a synthetic cohort.

## Premises: what running them showed

Run 2026-11-29 in `crates/cairn-node/tests/reattribution_premises.rs`, a spike: it installs the
proposed mechanism in the test database by hand and looks at what the real projections and the real
reads do with real signed events. Six tests, all passing; where a premise is false the test asserts
the false result and says so, so the file records what is true of the tree. The spike runs its own
dispatcher, never the product's, so it retires when slice 2 lands (the file says how).

P1 to P8 were the premises of the first draft (git history, commit 3b866033): P1 medication and
allergy moves, P2 every projection row follows, P3 order of arrival, P4 the direct readers, P5 an
older node, P6 a note's compound, P7 no wrong-chart signal, P8 demographics.

| # | Premise | Result |
|---|---|---|
| P1, P2, P7 | A medication thread moved whole reads on the destination only, with no wrong-chart signal on either chart | **HOLDS.** A statement and a hold moved from A to B: every row follows, A lists nothing, B lists the line withheld, `medication_patient_conflict_flag` and `medication_thread_stray_chart` are empty, no `elsewhere`, no missing group. It ran in the ordinary posture: the medication guard did not need the remote-apply posture |
| P3 | An event that arrives after its move projects straight onto the destination | **HOLDS**, through the strict door: signed under A, admitted under A, projected on B, and `event_log` still says A |
| P3 | The same holds under reprojection | **FALSE.** Finding 1 |
| P2 (winners) | Remove-by-content-address then re-dispatch restores the source chart | **FALSE** for any projection that keeps only the winning assertion. Finding 2 |
| P8 | A demographic assertion moves with no special case | **FALSE** for names and addresses. Finding 3 |
| P6 | A note moved with its sign-off keeps it; moved alone it loses it | **HOLDS, both ways.** This is decision 1 shown: the part moved alone reads on B with no sign-off, because its vouch is still filed under A |
| P4 | The direct readers of an event's chart are the seven listed | **NOT RUN, and FALSE as written**: a later read found more (F3).  A grep is not a proof; the inventory test is slice 2's first test |
| P5 | An older node admits the new type as deferred | **NOT RUN for this type.** The general rule is pinned by `deferred_admission.rs::unknown_type_is_admitted_and_marked_deferred` |
| P8 | A name repudiated on A does not become current on B | **NOT RUN.** It needs the rule built first, and finding 3 changes how names move |

**Narrower than the premises as first written.** P1 moved no allergy line. P7 moved a statement and a
hold, not a dose change. P6 moved a timer-committed part and its sign-off, with no addendum chain. P8
moved a name only: addresses are covered by the column check alone, and no date of birth or
identifier was moved. Slice 2's spike covers what these leave out.

### Finding 1 — projection functions are invoked from three places, not one

The dispatcher trigger (db/005) is one. `cairn_reproject` (db/039) calls the functions in a loop of its
own, and so does the per-event heal runner (db/005, used when a deferred event is promoted, when a key
arrives late, and by the shred re-fold in db/037). With the substitution made only in the dispatcher, a
heal-mode reprojection left the moved row on B **and re-created it on A** (a duplicate); a rebuild put
it back on A alone. Both are asserted. Only `cairn_reproject` was run; the heal runner was read.

**Revision:** the substitution lives in ONE function, "this event as it is to be projected", called by
all three. A source-level inventory test lists every site that invokes a projection function and fails
when a new one appears without it. The list starts with one exception: db/055 calls
`patient_link_apply` directly, for link events, which do not move.

### Finding 2 — moving a winning assertion leaves a hole, not the value it displaced

`patient_demographic` keeps one row per field: the winner. A's administrative sex was asserted "male",
then "female". Moving the second to B removed A's row and re-applied nothing, so A read **no sex at
all**, where it should read "male" again. Re-dispatching A's remaining assertion restored it. That was
narrower than the revision: the test picked the event by hand. The real re-fold must select A's events
and **exclude the moved ones**, because `event_log` still files them under A, their signed chart.

**Revision:** a move re-folds the SOURCE chart for the affected streams: after the moved events' rows
are removed, the source chart's remaining events of those types are dispatched again. The erasure
shred re-folds for the same reason (#863), but only for the medication threads it names, so a re-fold
by chart is new code, not a reuse. The cost is the number of that chart's events in that stream, paid
once per move.

### Finding 3 — a name or an address cannot be found by the event that asserted it

`patient_name` and `patient_address` carry no `content_address` (asked of the database, and then
tested): a moved name arrived on B and **stayed on A**. Two events asserting the same name with the
same use fold into one row there, so even adding the column would not say which rows are whose.

**Revision:** finding 2's re-fold covers it, if for these two tables the source chart's rows are
removed by chart and rebuilt from its remaining events. So decision 5 stands, and "no special case" does
not: names and addresses move by re-fold, never by content address.

### What this does to the plan

- Nothing a decision rested on has moved. Decisions 1 to 6 stand.
- The mechanism is "substitute in one function used by three callers; on a move, remove and re-fold
  the source chart's stream, then dispatch the moved events on the destination". That is a larger
  first slice than "one line in the dispatcher".
- The revised mechanism was run as spike 2, next.

### Spike 2: the revised mechanism, run

`crates/cairn-node/tests/reattribution_mechanism.rs`, 2026-11-29. It rewrites all three invocation sites to call
one function, "this event as it is to be projected", and makes a move re-fold BOTH charts' affected streams: the
closure of projection tables the moved types write, both charts' rows deleted (by `patient_id`, or by the two
charts' events' content addresses where a table has none), then every replay-eligible event now reading under
either chart dispatched again. The requirement is convergence: a heal reprojection, a first projection through
the heal runner (a late key's path) and a rebuild of each moved stream's prefix leave the tables exactly as the
move did, and moving back restores the tables from before the move. A full `cairn_reproject('', true)` was not
run (ADR-0118 owes it to the build). Three tests, all passing:

- a note compound (unsigned root, an addendum to it, a sign-off of the root) onto a chart with a note of its own:
  A lists nothing, B keeps its own note, the root keeps its sign-off, the addendum still names its root;
- demographics: A's later "female" moves and A reads "male" again (finding 2 answered), displacing B's own older
  "male", which returns on the move back; a name and an address leave A (finding 3 answered); B holds both names;
- a medication thread (statement + hold) and an allergy line together.

**Each part of the mechanism is load-bearing:** four mutations were run by hand (not kept in the file) and each
went red: not routing `cairn_reproject` (all three tests), not routing the heal runner (all three), a re-fold that
deletes both charts' rows but re-dispatches only the moved events (demographics; notes, where B lost its own
note), and no re-fold at all, removing only the moved events' rows by content address (demographics alone). So
without the re-fold, notes and the medication case still converged: no note table keeps only a winner. The re-fold is kept for every stream anyway (ruling, 2026-11-29): one mechanism.

**Also found:** `medication_group_member` has neither `patient_id` nor `content_address`, so a thread in a
reconciliation group cannot be re-folded, which agrees with refusing it until separated (slice 4). Fixtures
truncate `event_log` but not every projection table, so a test database holds projection rows whose events are
gone; a rebuild drops them, and the spike rebuilds before taking its baseline.

**Not run:** concurrency (a move against a write to either chart, or a shred), the cost on a large chart, P4
(the direct readers; slice 2's first test), P5, P8 (the repudiated-name refusal; slice 4).

## Paper-parity benchmark (§1.2)

- **Paper counterpart:** a sheet filed in the wrong folder is taken out, filed in the right one, and a
  slip is left where it was: *removed to another chart*, date, initials.
- **Steps:** paper N = 3 (pull the sheet, file it, leave the slip) → architecture M = 1 at needs 0
  (one attested event; the slip and the destination mark are derived) → window K = 1 act, *Move to
  the correct patient*, with the destination picked from the author's open charts. At needs = 1 paper
  has the same extra act (a countersignature), so M does not exceed N.
- **Time + cognitive load:** §5.5's own target for tier 1 (needs 0) is under 10 s, or it loses to
  copy-paste and to not fixing it. Budget: 10 s from deciding to move to seeing the note on the right
  chart, measured by a RUNBOOK section owed by slice 5, the first with a runnable surface.

## Found on the way

Two comments that disagree with the code beside them, checked, and filed as #1258:

- db/048 says `event_clear` is "deliberately not readable by the runtime role". db/005 grants it
  `SELECT` to `cairn_agent`. One of the two is wrong, and it matters to F12.
- db/025 says "the step-5 target-existence gate (which only fires when the payload carries
  target_event_id)". Since #191 it fires for every `targets_other_author` type. Its conclusion still
  holds, because repudiation is `targets_other_author = FALSE`.
