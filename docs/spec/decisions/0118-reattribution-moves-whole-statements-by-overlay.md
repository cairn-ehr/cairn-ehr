# ADR-0118 — Reattribution moves whole statements by overlay, re-folding both charts

- **Status:** Accepted (design for [#1219](https://github.com/cairn-ehr/cairn-ehr/issues/1219)'s repair of a
  wrong synthetic mark, and the build [#1226](https://github.com/cairn-ehr/cairn-ehr/issues/1226) needs for a
  misfiled note; nothing is built by this ADR)
- **Date:** 2026-11-29
- **Spec version at acceptance:** 0.120
- **Design:** [`superpowers/specs/2026-11-29-reattribution-design.md`](../../superpowers/specs/2026-11-29-reattribution-design.md),
  whose premises were run twice: `crates/cairn-node/tests/reattribution_premises.rs` (the first mechanism, three
  premises false) and `crates/cairn-node/tests/reattribution_mechanism.rs` (the revised mechanism, below).
- **Refines:** [identity §5.5](../identity.md#55-reattribution-one-primitive-tiered-workflows) and the `reattribute`
  row of §5.7. The primitive stands; decisions 1, 3, 4 and 5 below change what §5.5's text assumes.
- **Builds on:** [ADR-0010](0010-additive-vs-suppressing-classification.md) (a suppressing event needs a
  human attestation) · [ADR-0043](0043-suppression-self-only-disagreement-is-additive.md) (the owner gate this event stays out
  of) · [ADR-0057](0057-generic-reprojection-registered-apply-dispatch.md) (reprojection) · [ADR-0115](0115-a-patient-is-marked-synthetic-at-registration.md)
  decision 6 (reattribution is the only repair for a wrong mark)

## Context

An event's chart is a field of its signed body, copied to `event_log.patient_id`, and `event_log` refuses every
UPDATE and DELETE (db/001, db/005). So a move can only be an overlay that the projections honour. Running the
first proposed mechanism against real events showed three of its premises false: projection functions are
invoked from three places, not one (the trigger dispatcher and the per-event heal runner in db/005, and
`cairn_reproject` in db/039), so a substitution in the dispatcher alone is undone by the next reprojection;
removing a moved WINNING assertion leaves the source chart with no value rather than the one it displaced; and
`patient_name` and `patient_address` carry no content address, so a moved name cannot be found by the event that
asserted it.

## Decision

The maintainer decided 1 to 6, 8 and the dropped condition in 9 on 2026-11-29; 7 and 8 are the mechanism the second spike ran.

1. **The unit that moves is a whole clinical statement**: a medication thread with all its events; a note with
   its addendum chain and their vouches; one demographic assertion. The door refuses a set that is not closed
   under this and names what is missing. A medication thread still belongs to one chart for life (db/031): a
   move takes the whole thread, never part of it.
2. **A countersignature is a separate event.** A move that needs one or two stands *pending*, moving nothing,
   until that many different enrolled humans have countersigned it, each with an event of their own. The door
   keeps its one attestation per event.
3. **The viewer cascade is not delivered, and the record says so.** Nothing records that anyone viewed a chart
   or an event, so §5.5's "notify everyone who viewed it" and the disclosure-scope query have nothing to ask.
   Recording views is a decision of its own, with privacy weight, to be opened as its own issue.
4. **A move may cross the synthetic line, and always needs two countersignatures.** One statement may cross;
   the whole record need not move together.
5. **Demographic assertions move like any statement.** The chart's registration event never moves, and neither
   do the identity-algebra events (link, unlink, dispute, pending, identify, repudiate), which are statements
   about a chart as a chart. A demographic assertion whose value is repudiated on its source chart is refused:
   moved, it would escape the repudiation keyed on that chart and read as current.
6. **Notes first.** The medication, allergy and demographic streams follow, so a wrong mark is repairable only
   when they have.
7. **One function decides the chart an event is projected under**, and every site that invokes a projection
   function calls it: the trigger dispatcher, the per-event heal runner and `cairn_reproject` (rebuild and heal
   alike). A source-level inventory test lists those sites and fails on a new one that does not call it; db/055's
   direct `patient_link_apply` is its one listed exception, for link events, which never move. No projection
   function is edited.
8. **A move re-folds both charts' affected streams, for every stream.** It records the overlay, takes the
   closure of projection tables the moved types write (each applier that writes one of them, and each table that
   applier writes, until nothing is added), deletes both charts' rows from those tables (by `patient_id`, or by
   the content address of the two charts' events where a table has no `patient_id`), and dispatches again every
   replay-eligible event that now reads under either chart. A table with neither column cannot be re-folded, so
   a statement whose stream writes one is refused until the stream is changed (today:
   `medication_group_member`, so a thread in a reconciliation group must be separated first). The same mechanism
   serves every stream: notes would converge without the re-fold, and are given it anyway.
9. **Tiers** (§5.5's 1, 2, 3 are *needs* 0, 1, 2 here): **0** when the mover signed or attested every moved
   event, within the window (24 h, a policy value), nothing moved records an executed effect (a medication
   *given*), and both charts are on the same side of the synthetic line; **1** when any of those fails; **2** when
   a dispute is open on either chart, the basis is identity theft, or the move crosses the synthetic line. The
   event states its *needs*; the local door refuses one stating fewer than it computes; a peer's is admitted as
   stated. **§5.5's tier-1 condition "destination patient in the author's active care context" is dropped**,
   because nothing records care context; a later ADR restores it when an encounter record exists.

## The event

`identity.reattribute.asserted`, identity-plane and so in the clear (ADR-0052 §2): `from`, `to`, `events` (the
closed set), `reason` (free text, required), `basis` (`misfiled | wrong-chart | wrong-mark | identity-theft |
other`), `needs` (0, 1, 2). Always attested by an enrolled human; no agent may move content. Classified
`suppressing` with `targets_other_author = FALSE`, as `identity.repudiate.asserted` is, so the door forces the
attestation (ADR-0010) and ADR-0043's owner gate, which takes one target and refuses another author's, is not
reached; the tier rules live in the event's own check. It is reversed by another reattribution, never withdrawn.
Where several overlays name one event, the latest by HLC wins, with the content address as the tiebreak (#115).

## What the second spike showed

`reattribution_mechanism.rs` installs 7 and 8 by hand and requires convergence: after a move, a heal
reprojection, a first projection through the heal runner (the path a late key takes) and a full rebuild each
leave the projection tables exactly as the move did, and moving the events back restores the tables from before
the move. It holds for a note compound (root, addendum, sign-off) onto a chart with a note of its own, for
demographics (a displaced winner, a name, an address) and for a medication thread with an allergy line. Four
mutations were each caught: no rewrite of `cairn_reproject`, of the heal runner, or no re-fold (two forms).

## Consequences

- **Not delivered:** the viewer list and disclosure-scope query (decision 3); notification (no inbox exists:
  what is delivered is a standing mark on both charts and `under-review` while pending); a finer cut than a whole
  statement; retracting a signed note that is wrong for every patient (#1226's other half).
- **An older node shows a moved statement on its signed chart** (it admits the new type as deferred, db/020).
  The window floor rises when the window draws the marks; nothing reaches a node that is not upgraded.
- **Moving a statement shows it to everyone who can read the destination.** Nothing binds a sealed body or a
  grant to a chart, so the move needs no key ceremony and gives no protection; the screen that performs it must
  say so. A moved event takes the destination's chart-wide sensitivity grades and loses the source's; its signed
  safety signal was coarsened against the source's grade and cannot change.
- **Readers of `event_log.patient_id` outside the projections** (the safety projection, the first-event rule,
  the sealed-without-custody counts, the draft doors, note rule 6a, vouch filing, the allergy-retraction door)
  must read the effective chart; an inventory test lists each with its reason, so an eighth cannot appear unseen.
- **Owed by the build, not shown by the spike:** a move serializes with every write to either chart and with a
  shred (the re-fold reads both charts and rewrites their rows, as a reprojection does; it takes the lock
  `cairn_reproject` takes against a shred, and a lock every door writing to those charts also takes, pinned by a
  two-connection race test); the cost of a re-fold on a large chart; a statement in a reconciliation group;
  and **the overlay's place in a full rebuild**: `cairn_reproject('', true)` replays types in `event_type` order,
  so `clinical.*` replays before `identity.reattribute.asserted`, and an overlay that rebuild truncates is empty
  when the moved events replay. The spike rebuilt by prefix, with an overlay no rebuild touches, so it did not
  test this.
- **We would know the bet failed** if a reprojection, rebuild or restore ever reads a moved statement under its
  signed chart, or a source chart ever reads without a value it held before a move; the convergence and
  reversal tests are kept as the product's tests, not retired with the spike.
