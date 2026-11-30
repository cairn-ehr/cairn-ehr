# ADR-0120 — The countersigner is a granted capability, and a withdraw always wins

- **Status:** Accepted
- **Date:** 2026-12-01
- **Spec version at acceptance:** 0.122
- **Amends:** nothing. It builds [ADR-0118](0118-reattribution-moves-whole-statements-by-overlay.md) decisions 2, 4
  and 9, the last two as amended by [ADR-0119](0119-reattribution-tier-3-is-the-two-person-rule.md).
- **Design:** [`superpowers/specs/2026-11-30-reattribution-slice-3-countersign-design.md`](../../superpowers/specs/2026-11-30-reattribution-slice-3-countersign-design.md)
  (maintainer-approved 2026-11-30). Built in PR #1264: `db/092_countersigner.sql`,
  `db/093_reattribution_countersign.sql`, `db/094_reattribution_doors.sql`, `SCHEMA_GENERATION` 94, window floor
  unchanged at 90.
- **Issues:** [#1219](https://github.com/cairn-ehr/cairn-ehr/issues/1219),
  [#1226](https://github.com/cairn-ehr/cairn-ehr/issues/1226).

## Context

Slice 2 (PR #1261, `db/091`) moves a note its author misfiled within 24 h, `needs` 0. Every other move was refused
with "needs a countersignature, which this build cannot take yet". That covered another clinician's note, a note
older than the window, and the Tier-3 cases (a dispute open on either chart, identity theft as the basis, a move
across the training line). The refusal leaves content on the wrong chart, which is the harm #1226 names.

ADR-0119 settled that such a move needs one countersignature, from a records officer or a senior clinician. It left
open how the node knows who that is. A vault member's `role` is free text (db/061), and only `superuser`, `admin`
and `student` mean anything to the floor (db/061, db/072). Matching words such as "records officer" would make a
typo a silent safety switch, which is #1203's lesson.

## Decision

1. **The countersigner's standing is a granted capability** (approach A; maintainer, 2026-11-30). Two new
   `actor_event` ops, `grant-countersigner` and `withdraw-countersigner`, keyless with `approved_by`, in the shape
   of `grant-enroller`. A superuser grants or withdraws the right through a token door
   (`cairn_vault_set_countersigner`, for the window). The token is signed over an address that binds the staff ID,
   the direction and the family's prior row, under its own domain tag, so an enroller token never verifies there.
   The node's owner can do the same through a console door (`cairn_countersigner_console_set`, `approved_by`
   `'console'`), which backs `cairn-node countersigner-set`; `countersigner-list` reads
   `cairn_countersigner_staff()`. Both doors run one body, which refuses a no-op and refuses a superuser or an admin
   as holder. Who should hold the right is site policy.
   - **Rejected, B: a closed role vocabulary** (a CHECK list on `role`). `role` is pinned on the wire at
     enrolment, the stored rows are free text, a change of role would mean re-enrolment, and "senior" is a matter
     of standing, not a job title.
   - **Rejected, C: "any different, unsupervised enrolled human".** It is the cheapest, but ADR-0119 decision 4
     would not be enforced.
2. **A move states `needs` 0 or 1, and the local door computes the least.** `cairn_reattribution_needs` returns the
   count, whether the move is Tier 3, and the reasons in a clinician's words: an event not signed or vouched for by
   the mover by a key not since repudiated (ADR-0093), an event recorded more than 24 h ago, and the Tier-3
   conditions. The move door refuses a move stating fewer than it computes, naming every reason. Stating more is
   allowed. A `needs` 1 move is **pending**: it moves nothing. A peer's move is admitted as stated.
   - **A vouch counts only when it is `attested` and the part carries no other human's signature** (Rulings R11 and R12).
     A colleague's sign-off of a part someone else signed is a second signature. Counting it would let one person
     co-sign a misfiled note, then move it alone. `attested` alone is not enough: db/071 admits an `attested`
     sign-off of a part another human signed from a raw client (ADR-0092, not guaranteed (g)). This function is the
     one definition: the move door and the CLI both read it.
3. **A countersignature is its own signed event**, `identity.reattribute-countersign.asserted`. Its payload is the
   move's event id and its content address: `event_log.content_address` in lowercase hex, the sha2-256 multihash
   `1220` followed by 64 hex digits. It has no reason field: the countersigner's assent is the act. It is on the
   identity plane, in the clear, classified `suppressing` with `targets_other_author = FALSE`, as the move is.
4. **A pending move can be withdrawn,** by `identity.reattribute-withdraw.asserted`, with the same payload, plane
   and class. The mover may withdraw their own move. A capability holder may withdraw it too: that is the decline,
   and the withdraw's signer records who refused. The local door refuses a withdraw of a `needs` 0 move, of one
   already countersigned (a move in effect is reversed by another move, never withdrawn), of one already withdrawn,
   and any follow-up to a move this node holds only as deferred. To keep one choice in the countersigner's tray, the
   move door refuses a new move naming an event that a pending move already names; the mover withdraws the first and
   files again.
5. **The in-effect rule reads only the tables** (Ruling R6), and the actor registry through its different-actor test
   (decision 10). `cairn_reattribution_pending_state` is the one definition, and it tests in this order. A move is
   `needs none` when it states `needs` 0. Otherwise it is `withdrawn` when a withdrawal row names it by id and
   address, filed under the move's own chart; `countersigned` when a countersign row names it by id and address,
   filed under its chart, signed by a key that is neither the mover's nor another key of the mover's actor;
   otherwise `pending`. A move is in effect when it is `needs none` or `countersigned`. A `needs` 0 move never
   waited, so a withdrawal naming one counts for nothing: this node's door refuses to sign it, and a peer's is
   recorded and changes nothing, whoever signed it. The floor admits only 0 or 1 for `needs`. The rule does not ask
   whether an event is replay-eligible. The rows are written only by the follow-ups' appliers, and no applier runs
   for a deferred event except when db/043's gate 4 promotes it, so being dispatched is being eligible. Asking again
   broke promotion: gate 4 runs the appliers while the deferral marker is still present.
6. **Over a countersign, a withdraw always wins.** The rule checks withdrawal before the countersign. Across a
   partition a countersign on one node and a withdraw on another can both be signed, and every node holding both
   treats the move as withdrawn. When a peer's withdraw reaches a node that had already applied the countersign, the
   withdraw's applier undoes the move: it deletes the overlay rows the move holds, re-runs every other held,
   replay-eligible move in effect that names those events, in HLC order, so an older move it had displaced wins
   again, and re-folds every chart involved. The result equals "withdraw only" and a full rebuild. The other moves
   are read before the chart locks, so once the locks are held the set is read again; if it grew, the apply raises
   `40001` (`serialization_failure`) and is retried, rather than leaving an older move's events on their signed
   chart. This is the first `USING ERRCODE` in `db/`.
7. **Who may countersign.** The local door requires a signer who is a different actor from the mover and whose
   standing (`cairn_countersigner_standing`) is clear: a vault member's current key, not repudiated, not a student,
   not under a standing `require-cosign`, and holding the right. A superuser or an admin never holds it, whatever
   the registry says. The door also refuses a countersign when the move is **stale** (a named event no longer reads
   under `from`, is not held, or has since been moved by a later move, whose overlay row this move's older clock
   could not replace), when the note has **grown** (its whole statement now has a part the move does not name), and
   when the **mover is no longer good** (their key repudiated or their enrolment revoked).
8. **Who may withdraw** (Ruling R8). At the local door: the mover, or a signer whose standing is clear, and only a
   pending move. A peer's withdraw is admitted as stated: the rule counts any withdrawal of a `needs` 1 move filed
   under the move's chart, whoever signed it. A withdraw is **not** refused as stale, grown or for a repudiated
   mover. Those are reasons a move must not take effect, and the remedy for each is to withdraw it. Refusing the
   withdraw would leave the move pending for good, and the one-pending refusal would then block every new move of
   that note. Declining an impostor's move is wanted.
9. **Filing and locks.** A follow-up is filed under the move's `from`, where the move is filed, so the chart the
   note leaves keeps the record of who moved it and who agreed or declined. The local door refuses one filed
   elsewhere, and the rule and both appliers count it for nothing. The follow-ups are exempt from db/005's SHARED
   chart lock (`cairn_lock_event_chart`), as the move is. Each door and each applier takes its **move lock(s) before
   its chart locks** (Ruling R7): `cairn_lock_reattribution` on the move's id (an advisory transaction lock) first,
   then the charts EXCLUSIVE in uuid order. A follow-up cannot do otherwise, because it learns `to` only by reading
   the move. The order holds per event, not per transaction: db/043's gate 4 promotes several deferred events in one
   transaction, so it can hold one event's chart locks when it takes the next event's move lock.
10. **The appliers read no time-varying state:** no key confirmation, no capability, no clock. Whether a move is in
    effect is a function of the events held and their tables (with one exception, the actor registry the
    different-actor test reads, #1267), so an incremental apply and a rebuild agree. A countersign whose key is
    repudiated **later** therefore leaves its move in effect. The remedy is a reverse move, and slice 5's window can
    mark such a move (ADR-0093 counts a since-repudiated signature as unsigned wherever the chart asks whether a
    part is signed). The doors do read time-varying state: they judge an act being made, once, on this node.
11. **Pending moves are listed** by `cairn_reattribution_pending`, per chart (as `from` or `to`) or node-wide, Tier
    3 first, then oldest first. Being Tier 3 is recomputed on read, so a dispute opened while a move waits raises it
    in the queue. A peer's pending move of a note already pending here is listed too. The CLI verbs are
    `reattribution-pending`, `reattribution-countersign` and `reattribution-withdraw`; the window's gesture, tray
    and *under-review* marks are slice 5's.

## Paper parity (§1.2)

The paper counterpart is the misfiled sheet pulled, checked by the records officer or the senior clinician on duty,
initialled on a transfer slip or handed back, and filed in the right folder. Paper takes 4 acts across two people;
the architecture forces 2 signed acts (the move and the countersign, or the move and the withdraw). The budget, at
most 15 s from the tray to a signed countersign, is measured by slice 5, the first runnable clinical surface.

## Consequences

- **Built:** the capability, both follow-up events, the rule, the doors and the pending read (`db/092`–`db/094`,
  generation 94). The window floor stays 90: the window draws nothing from them yet.
- **Not guaranteed:**
  - **An older node applies a peer's `needs` 1 move at once.** A generation-91 node (slice 2) admits `needs` 1 but
    its applier has no pending state, and it holds the follow-ups as deferred. After it upgrades, re-running the
    applier writes and deletes nothing, so the post-upgrade heal cannot remove the overlay the old build wrote for a
    move still pending; a withdraw, once promoted, or a full rebuild does
    ([#1265](https://github.com/cairn-ehr/cairn-ehr/issues/1265)). Generations 92 and 93 existed only on the
    slice's branch.
  - **One person with two clinical role-actors can countersign their own move.** "A different actor" means a
    different role-actor, and `vault_member` has one row per role-actor. Superusers and admins are refused by the
    standing. It is closed when [#168](https://github.com/cairn-ehr/cairn-ehr/issues/168) makes the person
    first-class, the same residual db/072 names for supervision.
  - **Deadlocks are detected, never silent.** The known cycles each abort one side with `40P01`: two withdraws of
    moves naming overlapping events, each still holding overlay rows; a withdraw against a peer's move being
    applied; a local follow-up against a peer's follow-up of the same move, through the `hlc_state` row a local
    writer ticks first and the remote door merges last; a local countersign against a peer's move of the same note
    being applied, because the move's applier writes its overlay rows before it takes the chart locks; and gate 4
    promoting several events in one transaction (decision 9). The list is not claimed complete. The pull loops retry
    on their next cycle; the local door does not retry
    ([#1268](https://github.com/cairn-ehr/cairn-ehr/issues/1268)).
  - **db/043's gate 4 records a class-40 error as the event's refusal** (the withdraw's `40001`, or a `40P01`) and
    retries it on its next pass ([#1194](https://github.com/cairn-ehr/cairn-ehr/issues/1194)).
  - **The capability's latest row is chosen by `recorded_at`,** like the enroller grant's. `cairn_actor_append`
    refuses a row while the clock reads earlier than the actor's latest row, so a clock stepped backward cannot let
    an older grant silently beat a newer withdraw; it blocks the withdraw, loudly, until the clock is set
    ([#1266](https://github.com/cairn-ehr/cairn-ehr/issues/1266)).
  - **A late actor link** can make `cairn_note_keys_share_actor`, which reads the growing `actor_event` registry,
    answer differently at an incremental apply and at a later rebuild, so the two can disagree about whether a
    different actor countersigned ([#1267](https://github.com/cairn-ehr/cairn-ehr/issues/1267)).
  - **A peer's addendum crossing a pending move** is left behind on `from` when the move is countersigned: the
    grown check sees only what this node holds, and a peer's move applies as named
    ([#1269](https://github.com/cairn-ehr/cairn-ehr/issues/1269); slice 2's race is
    [#1263](https://github.com/cairn-ehr/cairn-ehr/issues/1263) item 1).
  - **A late withdraw silently undoes a countersigned move.** Node X applies a countersign, and the note reads on
    `to`. The mover, on node Y, which has not seen the countersign, withdraws: Y's door sees `pending` and admits
    it. On sync, X's withdraw applier deletes the overlay, and the note returns to `from`. That is decision 6
    working as designed, and one person can trigger it. Nothing yet tells the clinicians on X; slice 5 is to mark it
    on both charts ([#1270](https://github.com/cairn-ehr/cairn-ehr/issues/1270)). A local withdraw reaches the undo
    too, when a move that reads `pending` still holds overlay rows (#1265, #1267); the CLI does not retry the
    `40001` it can then meet.
  - **A follow-up that counts for nothing is recorded without a flag.** A peer's countersign or withdraw naming
    another address, filed under another chart, signed by the mover's own actor, or withdrawing a `needs` 0 move is
    kept in the log and changes nothing. Its twin still reads "Countersigned" or "Withdrew", and nothing tells its
    signer ([#1274](https://github.com/cairn-ehr/cairn-ehr/issues/1274)).
  - **A colleague's sign-off of an unsigned part counts as theirs.** A non-author can attest a part that went in
    unsigned: db/071 asks who drafted a part only for an `addendum`, never for a `sign-off`, and "Sign off this
    note" plans `attested` for a part with no human signer it can place (ADR-0092 decision 11). So a colleague who
    signs off a timer-committed note may then move it alone, `needs` 0, when no other reason applies. Whether that
    should count is the maintainer's question ([#1271](https://github.com/cairn-ehr/cairn-ehr/issues/1271)); a
    test pins today's behaviour.
  - **No test round-trips a backup holding a move, a countersign and a withdraw.** It should hold by replay, since
    the appliers read only the events held, their tables and the actor registry, but nothing pins it
    ([#1272](https://github.com/cairn-ehr/cairn-ehr/issues/1272)). Other arrival orders and refusals no test reaches
    are listed in [#1273](https://github.com/cairn-ehr/cairn-ehr/issues/1273).
- **Held by hand:** the two new ops are copied into db/004's lists and db/052's restore door. Until
  [#1127](https://github.com/cairn-ehr/cairn-ehr/issues/1127)'s single list lands, `actor_op_lists_agree.rs` holds
  every complete copy equal to db/004's op CHECK.
- **Next:** slice 4 (medication, allergy and demographics), slice 5 (the window), slice 6 (the wrong-mark repair).

## Rulings made during the build

These were settled while the slice was built. Each one the code or the docs cite by number is defined here, so no
label points outside this record.

- **R3.** Every hand-kept copy of the actor-event op list is held equal to db/004's op CHECK by a test
  (`actor_op_lists_agree.rs`).
- **R6.** The in-effect rule reads only its tables (and the actor registry, decision 10) and never re-checks
  eligibility. Rows are written only by appliers, which run only for an event being applied, so being dispatched is
  being eligible. Only a follow-up's applier checks that the move it re-runs is replay-eligible.
- **R7.** Each door and each applier takes its move lock(s) before its chart locks.
- **R8.** A withdraw is not refused as stale, grown or for a repudiated mover; only a countersign is. A pending move
  must always be clearable, and withdrawing an impostor's move is wanted.
- **R9.** A local follow-up filed under a chart other than the move's `from` is refused.
- **R10.** A test that needs a larger stack sets it in the test. A repo-root `.cargo/config.toml` would change the
  environment of all three Cargo trees and of CI.
- **R11.** A vouch counts toward "the mover signed or vouched for it" only when its role is `attested`.
- **R12.** A vouch also does not count when the part was signed by another human. db/071 admits an `attested`
  sign-off of another human's signed part (ADR-0092 (g)), so R11 alone left the bypass.
