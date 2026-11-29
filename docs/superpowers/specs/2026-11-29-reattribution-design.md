# Reattribution (§5.5) — design draft

**Status: the six decisions are the maintainer's, given 2026-11-29. Nothing is built, and the premises
have not been run.** Next: run the premises, then the ADR and the slice plan.
Drafted 2026-11-29 for #1219, where ADR-0115 decision 6 names reattribution as the only repair for a
wrong synthetic mark. Six questions in [Decisions for the maintainer](#decisions-for-the-maintainer)
were answered before this becomes an ADR and a slice plan. **All six are answered.** Five went as
recommended; decision 5 went the other way (demographics MOVE), and the design below is revised for it.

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
draft keeps the primitive. It proposes to change four things the spec text assumes, each because of a
fact in the tree, listed next.

## What the tree says (checked 2026-11-29)

Every row was read in SQL or Rust that runs, not in a comment, unless it says otherwise. **None has yet
been run as a test of this design**; the ones that carry weight are listed under
[Premises to run first](#premises-to-run-first). ADR-0114 was accepted on a premise read and never
run, and was withdrawn the same day.

| # | Fact | Where |
|---|---|---|
| F1 | An event's chart is a field of its **signed** body, copied to `event_log.patient_id`. `event_log` refuses every UPDATE and DELETE. So a move can only be an overlay. | db/005 (`b ->> 'patient_id'`), db/001 `event_log_no_update` |
| F2 | One trigger dispatches every event to its projection functions, and each takes the `event_log` **row** and reads `e.patient_id`. | db/005 `cairn_projection_dispatch` |
| F3 | Projections are not the only readers of an event's chart. The safety projection, the "first event must be a registration" rule, the sealed-without-custody counts, the draft doors, note rule 6a, vouch filing and the allergy-retraction door all read `event_log.patient_id` directly. | db/049, db/001, db/048, db/065–066, db/064, db/071, db/075 |
| F4 | `cairn_reproject` heals by replaying and **never removes a row**; rebuild works only by event-type prefix. | db/039 |
| F5 | The erasure shred already removes one event's rows from every clinical projection by `content_address` and re-folds the overlay winners. | db/037 `cairn_execute_shred` |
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
| F16 | The synthetic line stops **links** only (db/018), and cuts the linked-chart read (db/088). Nothing at event level would stop a move across it. | db/018, db/088 |

## Where this draft departs from the spec text

1. **The unit that moves is a whole clinical statement, not any single event** (F6, F7; decided,
   see decision 1). A medication
   thread moves entire, with its doses, holds, attestations and given records. A note moves as its
   compound: the root part, its addendum chain and their vouches. The door refuses a set that is not
   closed under these, and names what is missing. §5.5 says "event-granular (a single note,
   observation set, or order can move)"; its own examples are whole statements, and the tree makes any
   finer cut wrong: half a thread on each chart is the state the medication floor already flags as a
   defect.
2. **"All projections respect it" is not enough** (F3). Seven places read an event's chart without
   going through a projection. Each must read the *effective* chart, and a source-level inventory test
   must fail when an eighth is added, or the overlay will be contradicted somewhere nobody looked.
3. **The second sign-off is a second event** (F8). Tier 2 and tier 3 cannot be "one event with two
   signatures". They are a reattribution that stands *pending* until one or two other people
   countersign it, each with an event of their own. This is the shape a note co-signature already has.
4. **The contamination cascade's "everyone who viewed it" cannot be built yet** (F10). There is no
   record of viewing to ask. This draft delivers what the record supports (who signed, attested or
   built on the moved content, and a standing mark on both charts) and says plainly that the viewer
   list and the disclosure-scope query are **not delivered**. Recording who viewed what is a decision
   of its own, with privacy weight, and should not arrive as a side effect of this one.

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
would otherwise refuse tiers 2 and 3 outright and accept only one target (F9). The tier rules below
live in the event's own check function.

### How it takes effect

- A standing table, `event_reattribution`, holds for each moved event the chart it now reads under and
  the overlay that says so. Where several overlays name one event, the latest by HLC wins, with the
  content address as the tiebreak (the #115 rule). A *pending* overlay (countersignatures outstanding)
  moves nothing.
- **The dispatcher substitutes the effective chart** (F2). `cairn_projection_dispatch` hands each
  projection function the event row with `patient_id` replaced by the effective chart. One change, in
  the one place every projection is reached, so no projection function is edited and a new stream is
  covered without knowing it.
- **When an overlay takes effect on an event already held**, its rows are removed from every
  projection by `content_address` and the event is dispatched again, now under B (F5 is the template;
  F4 is why a replay alone would not do).
- **Order of arrival does not matter.** Overlay first, event later: the dispatcher already finds the
  standing row. Event first: the overlay's own applier does the remove-and-redispatch. The same holds
  under `cairn_reproject`, which goes through the same dispatcher.
- **The seven direct readers** (F3) read through one view, `event_log_effective`, and an inventory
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

| Needs | When | Paper counterpart |
|---|---|---|
| **0** | Every moved event was signed or attested by the person moving it; within the window (24 h by default, a policy value); nothing in the set records an executed effect; both charts on the same side of the synthetic line | Pulling your own sheet from the wrong folder and filing it in the right one |
| **1** | Any tier-0 condition unmet | The same, countersigned by the records officer or a senior clinician |
| **2** | A dispute is open on either chart; the basis is `identity-theft`; **or the move crosses the synthetic line** | Two-person rule |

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
- Grades resolve through the effective chart, so a moved statement takes B's chart-wide grades and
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
demographic projection functions key on the event's envelope chart (`e.patient_id`, db/010, db/011,
db/012, db/014), so the dispatcher's substitution covers them with no special case.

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
  where the repudiation that explains it also stays. P8 below runs this.
- **The matcher sees B anew.** Moved identifiers and names change what B matches, so B is queued for
  its duplicate check when a move lands, as any chart is when its demographics change.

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
   offered and not taken, so a single statement may cross, under the two-person rule.
5. **Demographics are MOVED, not re-entered.** **DECIDED: move.** The recommendation was to re-enter
   them at the corrected registration; the maintainer decided against re-entering. See
   [Demographics move](#demographics-move) for what this changes and the one hazard it brings.
6. **First stream: notes.** **DECIDED: notes first** (as recommended). A wrong mark is therefore not
   repairable until the medication, allergy and demographic streams follow.

## Slices, if the above stands

Each is a PR of its own, tests first.

1. **Premises** (below), run and reported before anything is built.
2. **The floor for notes, tier 0.** The event, the standing table, the dispatcher's substitution, the
   remove-and-redispatch, `event_log_effective` and the inventory test; a CLI verb. A generation; a
   door-surface row.
3. **Pending and countersign** (needs 1 and 2); `under-review` on both charts.
4. **Medication threads, allergy lines and demographic assertions**, including a thread in a
   reconciliation group (refused until separated, or moved with its group), the executed-effect rule,
   and the refusal to move a repudiated name.
5. **The window:** *Move to the correct patient*, with the picker pre-filled from the author's open
   charts; the marks on both charts. A window-floor raise.
6. **Across the line and the emptied chart:** the wrong-mark repair, end to end, on a synthetic cohort.

## Premises to run first

Read, not run. Each becomes a test in slice 1, and the design is revised if one fails.

| # | Premise | How it will be run |
|---|---|---|
| P1 | A projection function handed an event row with a substituted `patient_id` writes exactly the rows it would have written had the event been signed under that chart | For each of note, medication statement and allergy: apply under A; apply a copy under B through the function; compare with an event really signed under B |
| P2 | Removing an event's rows by `content_address` and dispatching it again leaves the same projection state as never having applied it under A | Round trip on a chart with other events present; compare table contents with a control database |
| P3 | That holds in either arrival order, and under `cairn_reproject` in heal and rebuild modes | Overlay then event, event then overlay, then reproject both ways |
| P4 | The readers of `event_log.patient_id` are the seven in F3 and no others | The inventory test, written first, against the tree as it is |
| P5 | A node on the previous build admits the new type as deferred and is otherwise undisturbed | The existing unknown-type test, with this type |
| P6 | A note compound moved whole keeps its sign-off on B: the vouches count | Move root, chain and vouches; read B's note with its vouch state |
| P7 | A medication thread moved whole raises none of the wrong-chart flags on either chart | Move a thread with a dose change and a hold; read both lists; assert `patient_conflict` and `elsewhere` are empty |
| P8 | A demographic assertion moved to B projects on B by the ordinary per-field rule, and a name repudiated on A does not become current on B | Move a name, a date of birth and an identifier; read B's current demographics; then the same with one name repudiated on A |

## Paper-parity benchmark (§1.2)

- **Paper counterpart:** a sheet filed in the wrong folder is taken out, filed in the right one, and a
  slip is left where it was: *removed to another chart*, date, initials.
- **Steps:** paper N = 3 (pull the sheet, file it, leave the slip) → architecture M = 1 at tier 0 (one
  attested event; the slip and the destination mark are derived) → window K = 1 act, *Move to the
  correct patient*, with the destination picked from the author's open charts. At needs = 1 paper has
  the same extra act (a countersignature), so M does not exceed N.
- **Time + cognitive load:** §5.5's own target for tier 0 is under 10 s, or it loses to copy-paste and
  to not fixing it. Budget: 10 s from deciding to move to seeing the note on the right chart, measured
  by a RUNBOOK section owed by slice 5, the first with a runnable surface.

## Found on the way

Two comments that disagree with the code beside them, checked, not yet filed:

- db/048 says `event_clear` is "deliberately not readable by the runtime role". db/005 grants it
  `SELECT` to `cairn_agent`. One of the two is wrong, and it matters to F12.
- db/025 says the owner gate "only fires when the payload carries `target_event_id`". Since #191 it
  fires for every `targets_other_author` type.
