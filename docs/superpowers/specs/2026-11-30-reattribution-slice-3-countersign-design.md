# Reattribution slice 3: one countersignature — design

- **Date:** 2026-11-30
- **Issues:** #1219 (reattribution), #1226 (wrong-chart entry, the whole-project review's critical finding)
- **Builds:** [ADR-0118](../../spec/decisions/0118-reattribution-moves-whole-statements-by-overlay.md) decisions 2
  and 9, as amended by [ADR-0119](../../spec/decisions/0119-reattribution-tier-3-is-the-two-person-rule.md) (one
  countersignature, `needs` 0 or 1; the countersigner is a records officer or a senior clinician).
- **Follows:** slice 2 (PR #1261, `db/091`): a note moved whole by its author, `needs` 0 only.
- **Maintainer's choice (2026-11-30):** the countersigner's standing is a **granted capability** on the actor
  registry, not a word in the vault's free-text `role` and not a fixed role list (approach A below).

## Intent

Slice 2 lets an author move their own misfiled note within 24 h. Everything else is refused today with "needs a
countersignature, which this build cannot take yet". The refused cases include a note filed by someone else, a
note older than 24 h, a move with a dispute open on either chart, a move for identity theft and a move across the
training line. That refusal leaves the content on the wrong chart, which is the harm #1226 names. This slice
makes those moves possible with the paper safeguard: a second person, a records officer or a senior clinician,
countersigns, and until they do the move is pending and moves nothing.

**Why the countersigner's standing needs a mechanism.** A vault member's `role` is free text (db/061). Only
`superuser`, `admin` and `student` mean anything to the floor (db/061, db/072). If the floor matched words such as
"records officer", a typo or a local synonym would silently remove the safeguard. That is #1203's lesson, where
free-text identifier systems silently disabled the hard veto.

## Goals

1. A reattribution may state `needs` 1. The local door computes the least `needs` and refuses an event stating
   fewer (ADR-0118 decision 9). Stating more is allowed: a mover may ask for a second pair of eyes.
2. A `needs` 1 move stands **pending** and moves nothing until one countersignature arrives. It then takes effect
   exactly as a `needs` 0 move does (slice 2's overlay and re-fold, unchanged).
3. A countersignature is **its own signed event** (ADR-0118 decision 2), by an enrolled human who is a different
   actor from the mover and holds the **countersigner capability**.
4. The **countersigner capability** is granted and withdrawn by a superuser, as `grant-enroller` is. It is an
   append-only `actor_event` row: signed, auditable, backed up and readable "as of".
5. Pending moves can be **listed**: per chart (for the *under-review* state slice 5 draws) and node-wide (the
   countersigner's tray and §5.5's Tier-3 adjudication queue).
6. Tier-3 notes move: across the training line, with a dispute open, or for identity theft, each with one
   countersignature.
7. A pending move can be **withdrawn**, by its mover or by a capability holder declining it (§7). A withdrawn
   move never takes effect anywhere.

## Non-goals (this slice)

- **The window.** The window gets no gesture, no tray and no *under-review* marks. They all belong to slice 5. This
  slice is the floor, the CLI and the read functions slice 5 will draw from.
- **Other streams.** Medication, allergy and demographics are slice 4, and the wrong-mark repair is slice 6.
  Notes only, as in slice 2.
- **Notification.** No inbox exists (ADR-0118 decision 3). A countersigner finds pending moves by listing them.
- **Re-judging at the remote door.** A peer's reattribution and countersignature are admitted as stated
  (ADR-0118 decision 9). The capability is checked only by the local door of the node where the countersigner
  signs.

## Anti-goals (a failure even if it "works")

- **A string compare on `role`.** It is excluded by the maintainer's choice.
- **An applier that consults time-varying state** (a key's repudiation, a capability's current state). Whether a
  move has taken effect must be a pure function of the events held, or an incremental apply and a full rebuild
  could disagree. ADR-0118 names exactly that disagreement as how we would know the bet failed.
- **A pending move that moves anything,** even partly: a pending note stays wholly on its source chart.
- **A countersign that could be replayed against a different move.** It names the move by event id **and**
  content address.

## Approaches considered (for the countersigner's standing)

| | Approach | Trade-off | |
|---|---|---|---|
| **A** | A granted capability, `grant-countersigner` / `withdraw-countersigner`, an `actor_event` op pair a superuser approves | Two new ops, hand-copied into db/004, db/052 and the restore lists (#1127's burden). No words are matched, and which staff qualify stays site policy (principle 9). This is the same pattern as `grant-enroller` and `grant-assigner` | **Chosen** |
| B | A closed role vocabulary: `role` gets a CHECK list (records-officer, senior-clinician, …) | `role` is pinned on the wire at enrolment (the `{role, handle}` pinned set), existing rows are free text, a role change means re-enrolment, and "senior" is a matter of standing, not a job title | Rejected |
| C | The floor checks only "a different, unsupervised enrolled human" | Cheapest, but ADR-0119 decision 4 would then not be enforced | Rejected |

## Design

### 1. The capability: `grant-countersigner` / `withdraw-countersigner`

- **Shape.** Two new `actor_event` ops, keyless with `approved_by`, `related_actor` NULL, exactly like
  `grant-enroller`. They are added wherever the op list is hand-kept: db/004's CHECK lists and shape rules, and
  db/052's restore door and its message. A source guard (or #1127's single list, if it lands first) pins every
  copy.
- **Door.** `cairn_vault_set_countersigner(p_staff_id, p_grant, p_superuser_staff_id, p_token)` mirrors
  `cairn_vault_set_enroller` (db/063). It is superuser only, signed over an address that binds the staff ID, the
  direction and the family's prior row (`seq`), so a token is good for one change of one state. It locks the
  member row, refuses a no-op, and refuses a superuser or an admin as holder. Those roles never sign clinical acts
  (the vault's purpose map), so a grant to one would hold a right nobody can use. The address function gets its
  own domain tag, so an enroller token can never verify as a countersigner token.
- **Reads.** `cairn_countersigner_holds(actor_id)` returns whether the latest grant or withdraw row is a grant. It
  is the one predicate the countersign door calls. A list function feeds the CLI.
- **Two doors, as supervision has.** The token door above is for the window (`cairn_window`; its superuser-panel
  toggle waits for slice 5, as do the other window gestures). An **owner-console door**,
  `cairn_countersigner_console_set(staff, grant)` (`approved_by` `'console'`, owner only, as
  `cairn_supervision_console_act` is), backs the CLI: `cairn-node countersigner-set --staff-id … --grant|--withdraw`
  and `cairn-node countersigner-list`. `set_enroller` has no CLI verb, so the console door is how a site
  without the window grants the right.
- **Who should hold it** is site policy. A records officer and the senior clinicians are the intent (ADR-0119
  decision 4). The floor neither knows nor cares what their titles are.

### 2. The move: `needs` 1

- **Tier computation becomes a function.** Slice 2's `cairn_check_reattribution_local` raises at the first
  condition that would need a countersignature. It splits in two:
  - `cairn_reattribution_needs(b, from, to, ids)` (pure read, STABLE) returns `needs` (0 or 1) and the list of
    **reasons** in clinician words. The reasons come from slice 2's wording, minus "which this build cannot take
    yet": not signed or vouched for by the mover, recorded more than 24 h ago, crosses the training line, a
    dispute open on either chart, the basis is identity theft. It also returns whether the move is **Tier 3** (any
    of the last three). The CLI calls it before signing, so the event states the right `needs` and the mover is
    told why.
  - The door keeps every structural refusal (whole note, held, on `from` now, both charts registered, the mover is
    the signer and the one responsibility-bearing contributor) and replaces the countersignature refusals with
    one: **stated `needs` < computed `needs`** is refused, naming every reason.
- **Executed effects** (a *given* medication) never reach a note, so they stay with slice 4.

### 3. The countersignature event: `identity.reattribute-countersign.asserted`

- **Payload** (frozen keys, in `cairn_event::reattribution`): `reattribution` (the move's event id) and
  `reattribution_address` (its content address: `event_log.content_address` in lowercase hex, the sha2-256 multihash
  `1220` followed by 64 hex digits). There is no reason field (the floor checks only the two keys; the Rust payload
  carries no other). The countersigner's assent is the act, and a reason the countersigner wants recorded belongs in
  a note.
- **Plane and class.** It is on the identity plane and in the clear (ADR-0052 §2), so a node acts on it without
  holding the note's key. It is classified `suppressing` with `targets_other_author = FALSE`, as the move is, so
  the door forces an enrolled human's attestation (ADR-0010) and ADR-0043's owner gate is not reached.
- **Structural floor (both doors).** Both keys must be present, the id must be a uuid and the address well-formed.
  Exactly one contributor carries responsibility, and it is the signer.
- **Local door (this node signs it).** Each check is its own refusal, in words a clinician can act on:
  1. The move's own lock is taken first (`cairn_lock_reattribution`, Ruling R7: move locks before chart locks), then
     both charts, EXCLUSIVE, lower uuid first: the same `cairn_lock_chart` order the move takes.
  2. The move is held, its content address matches, and it states `needs` 1.
  3. It is still **pending**: no countersign by a different actor is held for it.
  4. The countersigner is a **different actor** from the mover (`cairn_note_keys_share_actor` false) and their key
     is current and not repudiated. An actor is a ROLE-ACTOR (`vault_member` has one row per role-actor): a person
     enrolled under two clinical role-actors, holding the capability on one, passes as a second person when
     countersigning their own move. Superusers and admins are already refused by the standing. Not guaranteed until
     #168 makes the person first-class (the residual db/072 names for supervision).
  5. The countersigner **holds the capability** now (`cairn_countersigner_holds`, on this node's actor registry).
  6. **Nothing has moved since.** Every named event still reads under the move's `from`. If another move took the
     note elsewhere, or the source chart changed, the countersign is refused as stale, and the mover files a new
     move.
  7. **Nothing has grown since** (builder check 1). The note's whole statement now (`cairn_note_statement(root)`)
     still equals the named set. An addendum or vouch that landed on the source while the move was pending would
     otherwise be left behind on A, pointing at a note on B: the split the chart lock exists to prevent. Such a
     countersign is refused as stale, naming the new part. The addendum and vouch doors are **not** changed, so a
     clinician can still add to a note while its move waits. At the remote door the move applies as named, which
     is the slice-2 behaviour for a peer's addendum that crosses a move in flight, and it stays a residual.
  8. **The mover is still good** (builder check 4). The move's signer key is not repudiated and its actor is not
     revoked. The countersigner endorses the mover's act, and a repudiated key is the impostor case.
  9. **The countersigner is not under supervision** (builder check 5, my call): no standing `require-cosign` on
     their actor (db/072), and not a student. Someone whose own notes need a co-signature is not the senior
     clinician ADR-0119 means, whatever a grant says. This fails safe, and it costs one read of a predicate that
     already exists.
- **Filing and locks** (builder check 3, my call). The countersign is filed under the move's `from` (`patient_id`),
  as the move is: the chart the note leaves keeps the record of who moved it and who agreed. Like the move, it is
  exempt from `cairn_lock_event_chart`'s SHARED lock (db/005), because it takes the move's lock and then both charts
  EXCLUSIVE itself. The SHARED-then-EXCLUSIVE upgrade deadlocks two concurrent actors, as db/005's comment explains.
  `from` is registered (the door checks it), so the #345 first-event rule holds.
- **Remote door.** It runs the structural floor only and admits the event as stated.

### 4. Taking effect: one deterministic rule

- **A new table, `reattribution_countersign`**, has one row per countersign event: the move's id and address, the
  countersign's event id, its signer key id, and the chart it was filed under. It is written by the countersign's
  applier, `heal_safe`.
- **The move's applier (`event_reattribution_apply`) gains one guard.** When the move states `needs` 1 and no row in
  `reattribution_countersign` names it with a matching address, filed under the move's `from`, **and** with a signer
  key that does not share an actor with the move's signer, the applier returns. It writes no overlay and re-folds
  nothing: the move is pending.
- **The countersign's applier** records its row and then, if the move is held **and replay-eligible** (not in
  `event_deferred`; builder check 6: a rebuild skips a deferred move, so the incremental path must too), calls
  `event_reattribution_apply` on it. Either arrival order converges:
  - Move first, countersign later: the countersign's applier takes the move from pending to effective.
  - Countersign first (a peer delivers them out of order): the countersign's applier records the row and does
    nothing more. When the move arrives, its own applier finds the row.
  - **Full rebuild:** types replay in `event_type` order. `identity.reattribute-countersign.asserted` sorts before
    `identity.reattribute.asserted` (`-` is below `.`), so the countersigns are rows by the time the moves replay.
    Either order would converge. The sort is collation-dependent, so the test **forces** each order (it applies
    the two events by hand in both sequences) rather than relying on what a rebuild happens to do.
- **Sensitivity while pending** (builder check 7, my call, accepted as over-protection). `cairn_event_charts`
  (db/005) counts every non-deferred move's `to` as a chart the event has read under, pending or not. So while a
  move is pending, the note already carries `to`'s chart-wide grades as well as `from`'s. That only ever adds
  protection, and the alternative would make db/005 read the countersign table, which cairn-sync loads without
  db/092. It is left as it is and stated.
- **The guard reads only events held.** It does not consult whether a key has been repudiated, or whether the
  countersigner still holds the capability, because both of those change with time. An incremental apply would
  then see one answer and a later rebuild another (anti-goal 2). So a countersign whose key is **later**
  repudiated leaves the move in effect. That is stated, not solved: the remedy is a reverse move, and the
  residual is filed. (ADR-0093 makes a repudiated signature count as unsigned for *display*. Display is slice 5's,
  and it can mark such a move.)
- **The overlay's HLC is the move's**, not the countersign's. A countersigned move competes with other moves of
  the same events by its own HLC (the #115 rule, unchanged). So a stale pending move countersigned late cannot
  overturn a newer move. The local door already refuses that case (check 6). At the remote door it is the overlay
  rule that keeps it from winning.

### 5. Reading pending moves

- `cairn_reattribution_pending(p_chart uuid)` returns the pending moves touching a chart as `from` or `to`: move
  id, mover, recorded time, basis, reason, the named events, and `tier3` (recomputed on read, with the same
  conditions as §2). Slice 5 draws *under-review* from it on both charts (§5.5: "pending reattribution").
- `cairn_reattribution_pending()` with no chart returns the node-wide list, which is the countersigner's tray and
  §5.5's Tier-3 adjudication queue (`tier3` first). A pending move names its charts by uuid only. The list is a
  floor read for `cairn_window` with the same grants as the other pending reads.
- **CLI:** `cairn-node reattribution-pending [--chart <uuid>]` and
  `cairn-node reattribution-countersign --move <event id> --attester-key … --attester-passphrase …`. The
  countersign verb prints the move, with its from, to, reason, basis, mover and events, before signing.
- `note-reattribute` calls `cairn_reattribution_needs` first, states the computed `needs`, and for `needs` 1
  prints: *pending: a records officer or senior clinician must countersign it (`reattribution-countersign --move
  <id>`); nothing moves until then*, with the reasons.

### 6. What the charts show (data only in this slice; drawing is slice 5)

- While pending, the note stays on its source chart, wholly. Both charts are *under-review* for that move.
- Once countersigned, the note behaves exactly as a slice-2 move.
- Once withdrawn, nothing ever moved. Both charts leave *under-review* for that move, and the history keeps the
  move and its withdrawal.

### 7. Withdrawing a pending move: `identity.reattribute-withdraw.asserted`

- **Payload and plane:** these are the countersign's: `reattribution` and `reattribution_address`, on the
  identity plane, in the clear, `suppressing` with `targets_other_author = FALSE`, filed under the move's `from`
  and exempt from the SHARED lock. Its own table is `reattribution_withdrawal`, written by its applier
  (`heal_safe`).
- **Who may withdraw.** The **mover** may withdraw their own move. **Any countersigner-capability holder** may also
  withdraw it: that is the decline, and its signer records who refused. A holder must pass the countersigner's own
  standing (§3: holds the capability, not under supervision, key current). A withdraw is **not** refused as stale,
  grown or for a repudiated mover (Ruling R8): those are reasons a move must not take effect, and the remedy for
  each is to withdraw it, so refusing the withdraw would leave the move pending for good.
- **Local door.** The move's lock, then both charts EXCLUSIVE, are taken first (Ruling R7). The move must be held,
  its address must match, it must state `needs` 1, and it must still be **pending**: neither countersigned nor
  already withdrawn. Withdrawing a move that has taken effect is refused, and its remedy is a reverse move
  (ADR-0118: a move is reversed by another move, never withdrawn).
- **The move door gains one refusal.** It refuses a move naming any event that a pending, unwithdrawn move
  already names. To fix a wrong destination, the mover withdraws the first move and files again. So at one node
  there is at most one pending move per note, and the countersigner's tray cannot offer two competing ones.
- **The countersign door gains one refusal:** the move has been withdrawn.
- **The one deterministic rule (§4), complete.** A move is in effect if and only if it is not withdrawn (no
  withdrawal row names it with a matching address, filed under its `from`), and either it states `needs` 0 or a
  countersign row by a different actor names it with a matching address, filed under its `from`. As built, the rule
  reads only the tables and never asks whether an event is replay-eligible (Ruling R6): the rows are written only by
  appliers, no applier runs for a deferred event except when db/043's gate 4 promotes it, and a rebuild replays
  eligible events only, so being dispatched is being eligible. The follow-ups' appliers check the eligibility of the
  move they re-run. **A withdraw always wins.** Across a partition, a countersign on one node and a withdraw on
  another can both be signed. Every node that holds both treats the move as withdrawn, so the note stays where it
  was and the mover can file again. Both signed events stay in the record, naming both people. As built, a late
  withdraw can therefore undo a move a peer already applied, silently, and the mover alone can sign it; slice 5
  marks it ([#1270](https://github.com/cairn-ehr/cairn-ehr/issues/1270), ADR-0120 "Not guaranteed").
- **Undoing an effect at a peer.** The local door never withdraws a move in effect, but a peer that has already
  applied the countersign may later receive the withdraw. The withdraw's applier then makes the move as if it had
  never applied, in four steps:
  1. Delete the overlay rows whose `by_event` is the move.
  2. Re-run `event_reattribution_apply` for every other move in effect that names those events. Its HLC-guarded
     upsert restores whichever overlay now wins.
  3. Re-fold the affected charts.
  4. Pin this with a test: the tables after "countersign, then withdraw" equal those after "withdraw only" and
     those after a full rebuild.
- **Rebuild order.** `identity.reattribute-withdraw.asserted` also sorts before the move. The test forces both
  orders, as for the countersign.
- **Reading.** `cairn_reattribution_pending` excludes withdrawn moves. The CLI verb is
  `cairn-node reattribution-withdraw --move <event id> --attester-key …`. A withdrawn move's history row is for
  slice 5 to draw.

## Constraints

- **The wire.** The new event type and the new ops are additive. An older node admits the countersign and the
  withdraw as deferred (db/020) and has no applier for either. A slice-2 node (generation 91) already admits a
  `needs` 1 move and **applies it at once**, because its applier has no pending state: the note moves there before
  anyone countersigns, and stays moved if the move is withdrawn. After that node upgrades, re-running the applier
  writes and deletes nothing, so the overlay stays until a withdraw is promoted or a full rebuild runs (#1265). The
  generation, the newest file's number, went from 91 to 94 (db/092–db/094). The floor rises only when the window
  draws the marks (slice 5).
- **The pinned counts** move: twin registry, db/tests/034 and both `cairn_projection_apply` counts (the memory
  "pinned-count guards"), plus the event-chart reader inventory (`event_chart_readers.rs`) for the new reads.
  The new type's twin goes in `twin_registry.rs`.
- **#1127.** The ops are hand-copied into db/004, db/072's neighbourhood and db/052. If #1127's single list has
  not landed, this slice adds to every copy, and its guard must fail when one is missed.
- **The source guards** that sweep every new SQL function (`REVOKE … FROM PUBLIC`, the hex-decode list, the
  `LocalDbFault` wrapping count) apply.
- **The house rules:** TDD; doors in SQL (the safety-critical surface); `db/092_reattribution_countersign.sql`
  stays under ~500 lines; one test file per concern.

## Paper-parity benchmark (§1.2)

- **Paper counterpart:** the clerk or author pulls the misfiled sheet. The records officer (or the senior
  clinician on duty) checks it and initials the transfer slip, then it is filed in the right folder with the slip
  left behind.
- **Steps:** paper N = 4 human acts across two people (pull, check, initial, file). The architecture forces M = 2
  (the mover's move, the countersigner's countersign, each one signed act). Filing and the slip are derived. The UI
  target is K = 2, with the countersign one press from the tray (slice 5). M ≤ N.
- **Time + cognitive load:** the countersigner reads the move's from, to, reason and events on one screen and
  decides. Budget: ≤ 15 s from the tray to a signed countersign, measured by slice 5, the first runnable surface.
  The CLI is not a clinical surface.

## Tests (the build's acceptance, each written red first)

1. A superuser grants and withdraws the capability, and a no-op, a non-superuser approver, a replayed token, an
   enroller token and a superuser or admin holder are each refused.
2. A move stating `needs` 0 where 1 is computed is refused, naming each reason. Stating 1 where 0 is computed is
   allowed.
3. Every slice-2 "cannot take yet" refusal now becomes a `needs` 1 move that is pending. This covers another's
   note, older than 24 h, the training line, a dispute and identity theft. A pending move leaves both charts'
   projections byte-identical to before.
4. Each countersign refusal: the mover themselves, no capability, a withdrawn capability, a wrong address, a
   `needs` 0 move, already countersigned, stale (moved since), stale (an addendum or vouch added since), a
   repudiated countersigner key, a repudiated or revoked mover, a countersigner under `require-cosign` or a
   student.
5. A countersign takes effect. The projections equal those of a `needs` 0 move of the same note.
6. Convergence: move-then-countersign, countersign-then-move (a peer's, out of order), a heal reprojection, and a
   full rebuild all leave the same tables.
7. A countersign by a later-repudiated key leaves the move in effect, and a rebuild agrees.
8. A stale pending move countersigned at the remote door does not beat a newer move (#115 rule).
9. `cairn_reattribution_pending` lists exactly the pending moves, per chart and node-wide, with `tier3` correct.
10. A two-connection race: a countersign and a write to either chart serialize.
11. Restore carries the new ops (`restore_actor_registry_new_ops.rs`'s pattern).
12. Withdraw: by the mover; by a capability holder (decline); each refusal (a stranger, a holder under
    supervision, already countersigned, already withdrawn, a wrong address, a `needs` 0 move). A second pending
    move of the same note is refused, and is accepted after the first is withdrawn. A countersign of a withdrawn
    move is refused.
13. A withdraw always wins: at a peer, countersign then withdraw equals withdraw only equals a rebuild. An older
    move that the withdrawn one had displaced is restored as the winner.

## Left to the builder

- The exact SQL names, the domain tag string, the CLI flag spelling, and the plan's task split.
- Whether `cairn_reattribution_needs` returns a composite or `jsonb`. Take whichever the CLI reads more plainly.

## Decided in review

- **A pending move nobody countersigns** (maintainer, 2026-11-30: option (b)). Two cases made this matter. A
  records officer may disagree with a move. And a mover who picked the wrong destination could otherwise only file
  a second pending move, which a countersigner might then sign first. The answer is **one withdraw event** (§7).
  The alternatives were rejected: (a) nothing, which leaves a move *under-review* forever and keeps that trap;
  (c) separate decline and withdraw events, which says no more than (b), because the withdraw's signer already
  records who said no.

## Calls made in writing this up (for the maintainer to check)

- The countersign is filed under the move's `from` and takes both charts EXCLUSIVE, exempt from the SHARED lock
  (§3).
- The countersign door refuses as stale a note that has **grown** since the move (an addendum or vouch added),
  as well as one that has moved. The addendum and vouch doors stay open while a move is pending (§3, check 7).
- A countersigner under `require-cosign`, or a student, is refused whatever their grant says (§3, check 9).
- A countersign whose key is **later** repudiated leaves the move in effect. The appliers read no state that
  changes with time (§4).
- A pending move's `to` already adds its sensitivity grades to the note: over-protection, left in place (§4).
- An admin, as well as a superuser, is refused as a capability holder (§1).
