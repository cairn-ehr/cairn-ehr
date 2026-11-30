# Reattribution slice 3 — one countersignature, and withdraw — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for
> tracking.

**Goal:** A note move that needs a second person waits, moving nothing, until a records officer or senior
clinician holding the **countersigner capability** countersigns it. Before that, the mover can withdraw it, or a
capability holder can decline it. Every read, heal, rebuild and peer sync agrees on whether it moved.

**Architecture:**
- **The capability.** `grant-countersigner` / `withdraw-countersigner` are a new `actor_event` op pair, granted
  through a superuser token door (for the window) and an owner-console door (for the CLI) (db/004, db/052,
  db/092).
- **Two follow-up events.** `identity.reattribute-countersign.asserted` and
  `identity.reattribute-withdraw.asserted` each name a move by id and content address. Their appliers keep two
  tables (db/093).
- **One rule.** A single SQL predicate decides whether a move is in effect, and slice 2's applier consults it.
- **The tier as a function.** `cairn_reattribution_needs` computes the tier, and the move door refuses a move
  that understates it.
- **CLI.** Four verbs. No window change: that is slice 5.

**Tech stack:** PostgreSQL 18 (db/092, db/093 new; db/004, db/005, db/052, db/091 edited in place, ADR-0080),
Rust (`cairn-event`, `cairn-node`).

**Spec:** [`specs/2026-11-30-reattribution-slice-3-countersign-design.md`](../specs/2026-11-30-reattribution-slice-3-countersign-design.md)
(approved 2026-11-30). Decisions: ADR-0118, ADR-0119. Issues: #1219, #1226.

## Global Constraints

- **`needs` is 0 or 1.** The local door refuses stated < computed and allows stated > computed.
- **The countersigner and the withdrawer.** The countersigner is a **different actor** from the mover, holds
  the capability **now**, has a current key that is not repudiated, is **not** a student, and is not under a
  standing `require-cosign`. The withdrawer is the mover, or a holder meeting the same conditions.
- **Who may hold the capability.** Never a member whose vault `role` is `superuser` or `admin`.
- **Determinism.** Every applier reads only events held and their tables, never key confirmation, capability
  state or the clock (the design's anti-goal 2).
- **"A move is in effect" is one predicate,** `cairn_reattribution_in_effect(m event_log) RETURNS boolean`.
  It is true when both hold (Ruling R6, 2026-11-30):
  - no row in `reattribution_withdrawal` names `(m.event_id, m.content_address)`;
  - `m` states `needs` 0, or a row in `reattribution_countersign` names `(m.event_id, m.content_address)` and its
    signer key does not share an actor with `m.signer_key_id` (`cairn_note_keys_share_actor`).
  The tables are the authority: their rows are written only by appliers, and an applier runs only for an event
  being applied (a rebuild truncates them and replays only eligible events), so the predicate never re-checks
  eligibility. Being dispatched IS eligibility; a deferred event promoted later (db/043 gate 4, marker still
  present) must take effect. Only a follow-up's applier, invoking `event_reattribution_apply` on a move it names,
  checks that move is replay-eligible first.
- **A withdraw always wins.**
- **Filing.** Both follow-up events are filed under the move's `from`. They are exempt from
  `cairn_lock_event_chart`, and their local doors take the MOVE lock first (`cairn_lock_reattribution(move)`,
  db/093), then both charts EXCLUSIVE, lower uuid first, before reading anything (Ruling R7: every path takes
  move locks before chart locks).
- **Payload keys are frozen:** `reattribution` (uuid text) and `reattribution_address` (the content-address multihash as `event_log.content_address` renders it: `1220` + 64 lowercase hex, 68 chars, as `note-attestation.target_address`).
- **Generation.** `SCHEMA_GENERATION` becomes 93 and `WINDOW_FLOOR_GENERATION` stays 90 (the window draws
  nothing new).
- **Test gating.** DB-gated tests run on PG 18. A green DB test is evidence only with `--nocapture` showing no
  `skipped:` line. Write each test RED first and see it fail.
- **Pinned counts** move with every new event type (memory *pinned-count guards*): `twin_registry.rs`,
  `db/tests/034`, and both `cairn_projection_apply` counts. Find each; never guess.
- **Size.** Every SQL file stays under ~500 lines, and every new `pub fn` in `tests/common/mod.rs` is also added
  to `identity_scaffolding_shared.rs`'s list.

## Review Focus

1. **A countersign for a move this node does not hold** (a peer's partial sync). It is recorded and moves
   nothing. The move is not listed as pending until it arrives, and arriving, it takes effect. Pinned in Task 3.
2. **A reverse move of a countersigned move.** Moving the note from B back to A, by someone not its author,
   computes `needs` 1. Once countersigned, it restores the tables from before the first move. Pinned in Task 5.
3. **The capability withdrawn between a move and its countersign.** The countersign is refused, because the
   capability is checked at countersign time, not at move time. Pinned in Task 5.
4. **A superuser key used to countersign** (#900: a superuser key can sign a clinical event). The door refuses
   it, because no superuser or admin holds the capability. Pinned in Task 5.
5. **A move stating `needs` 1 that computes 0.** It is pending (the mover asked for a second pair of eyes), and
   its mover can withdraw it. Pinned in Task 5.

---

### Task 1 — the countersigner capability (db/004, db/052, db/092)

**Files:**
- Modify: `db/004_actors.sql`. Add the two ops to every op list and shape rule, as `grant-assigner` was (lines
  ~8–30 header, ~96, ~113, ~138, ~160, ~425).
- Modify: `db/052_restore_doors.sql:196-200`. Add them to the restore door's list and its message.
- Create: `db/092_countersigner.sql`.
- Modify: `crates/cairn-node/src/db.rs`. Register `092_countersigner` in `SCHEMA`.
- Modify: `crates/cairn-event/src/schema_generation.rs`. `SCHEMA_GENERATION` becomes 92 here and 93 in Task 3.
- Modify: `crates/cairn-node/src/vault_admin.rs`. Add `set_countersigner` and `countersigner_list`.
- Modify: `crates/cairn-node/src/main.rs`. Add the console verbs `CountersignerSet` and `CountersignerList`.
- Test: `crates/cairn-node/tests/countersigner_grant.rs` (new),
  `crates/cairn-node/tests/restore_actor_registry_new_ops.rs` (extend).

**Interfaces (produces):**
- `cairn_countersigner_holds(p_actor bytea) RETURNS boolean`, STABLE: is the latest `grant-countersigner` /
  `withdraw-countersigner` row (by `recorded_at DESC, seq DESC`) a grant? Owner only.
- `cairn_countersigner_standing(p_signer_key text) RETURNS text`, STABLE. It returns NULL when the key may act as
  a countersigner, and otherwise the refusal phrase: `'does not hold the countersigner right'`,
  `'is a student'`, `'is under supervision (their own notes need co-signing)'`, `'has a repudiated key'`,
  `'is not an enrolled member'`. Tasks 5 and 6 call this one function.
- `cairn_vault_countersigner_address(p_staff text, p_grant boolean, p_prior bigint) RETURNS bytea`. Its domain tag
  differs from `cairn_vault_grant_address`'s.
- `cairn_vault_set_countersigner(p_staff_id text, p_grant boolean, p_superuser_staff_id text, p_token bytea)
  RETURNS void`, SECURITY DEFINER, granted to `cairn_window`.
- `cairn_countersigner_console_set(p_staff_id text, p_grant boolean) RETURNS void`, owner only, `approved_by`
  `'console'`.
- `cairn_countersigner_staff() RETURNS TABLE(staff_id text, display_name text, role text, holds boolean)`,
  owner only.
- Rust: `vault_admin::set_countersigner(client, staff_id, grant, su_staff, su_key) -> anyhow::Result<()>`,
  shaped as `set_enroller`, and `vault_admin::countersigner_list(client) -> anyhow::Result<Vec<…>>`.

- [ ] **Step 1: Write the failing tests** in `countersigner_grant.rs`. Copy the fixture style from
  `vault_enrollers.rs` (its kit is `common/vault_enroller_kit.rs`).
  - `a_superuser_grants_then_withdraws_and_holds_follows`: after the grant, `cairn_countersigner_holds` is true;
    after the withdraw, false. Two `actor_event` rows exist with `approved_by` set to the superuser's key.
  - `a_no_op_is_refused_both_ways`.
  - `a_non_superuser_approver_is_refused`.
  - `a_replayed_token_is_refused`: the same token after the state moved.
  - `an_enroller_token_never_verifies_as_a_countersigner_token`.
  - `a_superuser_or_admin_cannot_hold_it`.
  - `the_console_door_writes_approved_by_console`.
  - `standing_names_each_refusal`: holder → NULL; no grant; a student; under `require-cosign` (set via
    `cairn_supervision_console_act`); a repudiated key. Each returns its exact phrase from the Interfaces block.
  - Extend `restore_actor_registry_new_ops.rs` with a backup → restore round trip carrying a
    `grant-countersigner` row.
- [ ] **Step 2: Run** `cargo test -p cairn-node --test countersigner_grant -- --nocapture`. Expected: FAIL
  (function does not exist), with no `skipped:` line.
- [ ] **Step 3: Implement** the db/004 and db/052 lists, db/092, the db.rs registration with generation 92, and
  the Rust functions and console verbs. The `--help` text says the right is site policy (who qualifies) and that
  superusers and admins cannot hold it.
- [ ] **Step 4: Run** the new test, `restore_actor_registry_new_ops`, `vault_enrollers`, `supervision_doors`, and
  `cargo test -p cairn-node --lib` (`full_schema_list_carries_the_repo_generation`). Expected: PASS.
- [ ] **Step 5: Commit** `feat(#1219): the countersigner capability (db/092, generation 92)`.

### Task 2 — the two follow-up events in `cairn-event`

**Files:**
- Create: `crates/cairn-event/src/reattribution_followup.rs` (`reattribution.rs` is 231 lines and stays
  focused); register it in `lib.rs`.
- Modify: `crates/cairn-node/tests/twin_registry.rs` and `db/tests/034_twin_registry_test.sql` (+2 each, in Task
  3 when the types are registered; note it here).

**Interfaces (produces):**
- `pub const REATTRIBUTE_COUNTERSIGN_EVENT_TYPE: &str = "identity.reattribute-countersign.asserted";`
- `pub const REATTRIBUTE_WITHDRAW_EVENT_TYPE: &str = "identity.reattribute-withdraw.asserted";`
- `pub enum FollowUp { Countersign, Withdraw }` with `fn event_type(&self) -> &'static str`.
- `pub struct ReattributionFollowUp<'a> { pub kind: FollowUp, pub reattribution: &'a str, pub
  reattribution_address: &'a str }`.
- `pub fn reattribution_followup_body(f: &ReattributionFollowUp) -> Result<Value, FollowUpShapeError>`. It
  refuses a non-uuid id (`BadId`) and an address that is not `1220` + 64 lowercase hex characters (`BadAddress`).
- `pub fn render_followup_twin(f: &ReattributionFollowUp) -> String`. Countersign renders as *"Countersigned the
  move <id> of a note to another chart."*; Withdraw as *"Withdrew the pending move <id> of a note to another
  chart; nothing moved."*.

- [ ] **Step 1:** Write the unit tests in the module: the body's keys are exactly `{reattribution,
  reattribution_address}`; `BadId`; `BadAddress` (uppercase, short); each twin names the move id.
- [ ] **Step 2:** Run `cargo test -p cairn-event reattribution_followup`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run it. Expected: PASS.
- [ ] **Step 5:** Commit: `feat(#1219): the countersign and withdraw event bodies`.

### Task 3 — taking effect: the countersign's floor, table, applier, and the one rule (db/093, db/091, db/005)

The local door is not changed here, so a `needs` 1 move cannot yet be submitted locally. These tests drive the
**remote** path (`cairn.remote_apply = 'on'`, the pattern in `reattribution_other_streams.rs`'s peer move),
which is also how a peer's events arrive.

**Files:**
- Create: `db/093_reattribution_countersign.sql`. It carries the types in `event_type_class` (`suppressing`,
  `targets_other_author FALSE`), both twin-check registrations, the structural floor for both types, the two
  tables, `cairn_reattribution_in_effect`, and the countersign applier. Task 4 adds the withdraw applier and Task
  5 the local doors.
- Modify: `db/091_reattribution.sql` (`event_reattribution_apply`, ~line 230). It first returns when `NOT
  cairn_reattribution_in_effect(e)`.
- Modify: `db/005_submit.sql:425`. `cairn_lock_event_chart`'s exemption becomes the three reattribution types.
- Modify: `db.rs` (register `093_…`) and `SCHEMA_GENERATION` (93).
- Test: `crates/cairn-node/tests/reattribution_countersign_apply.rs` (new).

**Interfaces (produces):**
- `reattribution_countersign(event_id uuid PRIMARY KEY, reattribution uuid, reattribution_address bytea,
  signer_key_id text)`, indexed on `reattribution`. It is in the countersign applier's `projection_tables`,
  `heal_safe`.
- `reattribution_withdrawal(...)` has the same shape (used in Task 4).
- `cairn_reattribution_in_effect(m event_log) RETURNS boolean` (Global Constraints).
- `reattribution_countersign_apply(e event_log)`. It upserts its row. Then, if the named move is held, its
  address matches and it is replay-eligible, it `PERFORM event_reattribution_apply(move)`.

- [ ] **Step 1: Write the failing tests:**
  - `a_needs_one_move_moves_nothing`: after a peer's `needs` 1 move of a note A→B, both charts' projection
    tables are byte-identical to before (the snapshot helper in `reattribution_notes.rs`).
  - `move_then_countersign_equals_a_needs_zero_move`: the tables equal those of a `needs` 0 move of the same
    note on a twin fixture.
  - `countersign_then_move_converges`: the countersign is applied before the move. Force both orders by hand;
    never rely on `event_type` sort, which is collation-dependent.
  - `a_countersign_by_the_movers_own_actor_counts_for_nothing`.
  - `a_countersign_naming_another_address_counts_for_nothing`.
  - `a_countersign_for_an_unheld_move_is_recorded_and_moves_nothing` (Review Focus 1). The move arriving later
    takes effect.
  - `heal_and_full_rebuild_agree`: after the countersign, `cairn_reproject('', true)` and a heal leave the same
    tables.
  - `a_countersign_whose_key_is_later_repudiated_leaves_the_move_in_effect_and_a_rebuild_agrees`.
  - `a_deferred_move_is_not_applied_by_its_countersign`.
  - `a_stale_countersigned_move_does_not_beat_a_newer_move`: an older-HLC move countersigned after a newer move
    took effect leaves the newer one winning (the #115 rule).
  - Bump `twin_registry.rs`, `db/tests/034` and both `cairn_projection_apply` counts for both types.
- [ ] **Step 2:** Run `cargo test -p cairn-node --test reattribution_countersign_apply -- --nocapture`. Expected:
  FAIL.
- [ ] **Step 3:** Implement db/093's countersign half, the db/091 guard and the db/005 exemption.
- [ ] **Step 4:** Run the new file plus `reattribution_notes`, `reattribution_door`, `reattribution_race`,
  `reattribution_other_streams`, `twin_registry`, the db/tests SQL suite (`run-db-gated-tests.sh` with
  `PGHOST=127.0.0.1 PGPORT=5532`, #862), and `--lib`. Expected: PASS. Slice 2's tests must not change.
- [ ] **Step 5:** Commit: `feat(#1219): a needs-1 move waits for its countersign (db/093, generation 93)`.

### Task 4 — withdraw always wins, including undoing an effect at a peer

**Files:**
- Modify: `db/093_reattribution_countersign.sql`: add `reattribution_withdraw_apply`.
- Test: `crates/cairn-node/tests/reattribution_withdraw_apply.rs` (new).

**Interfaces (produces):** `reattribution_withdraw_apply(e event_log)`. It upserts its row, then, if the named
move is held:
1. it deletes `event_reattribution` rows whose `by_event` is the move;
2. for every other held move M2 naming any of those events with `cairn_reattribution_in_effect(M2)`, in HLC
   order, it runs `PERFORM event_reattribution_apply(M2)`;
3. it calls `cairn_refold_charts(charts, types)` over the move's `from`, `to` and every chart those events now
   read under. Take the chart locks EXCLUSIVE in uuid order first, as `event_reattribution_apply` does.

- [ ] **Step 1: Write the failing tests:**
  - `withdraw_before_countersign_moves_nothing_ever`;
  - `countersign_then_withdraw_equals_withdraw_only_equals_rebuild`;
  - `withdraw_then_countersign_converges`, with both orders forced;
  - `withdrawing_a_move_restores_the_older_move_it_had_displaced`: the note moved A→B (`needs` 0), then B→C
    (`needs` 1, countersigned), then the B→C move is withdrawn at a peer. The note reads on B;
  - `a_withdraw_for_an_unheld_move_is_recorded_and_the_move_never_takes_effect`.
- [ ] **Step 2:** Run. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the file plus Task 3's file. Expected: PASS.
- [ ] **Step 5:** Commit: `feat(#1219): a withdrawn move never takes effect, and a peer undoes one that had`.

### Task 5 — the local doors: the tier function, the move, the countersign, the withdraw

**Files:**
- Modify: `db/091_reattribution.sql`, sections 5 and 2. Add `cairn_reattribution_needs`;
  `cairn_check_reattribution_local` calls it and refuses only stated < computed. Add the one-pending-per-note
  refusal.
- Modify: `db/093_reattribution_countersign.sql`: `cairn_check_reattribution_followup_local(b jsonb)`, called
  from the structural check when `cairn.remote_apply` is not `'on'`. It covers both kinds.
- Modify: `crates/cairn-node/tests/reattribution_door.rs`. Slice 2's "cannot take yet" tests become "stating 0
  is refused, stating 1 is pending".
- Test: `crates/cairn-node/tests/reattribution_countersign_door.rs` (new).

**Interfaces (produces):**
- `cairn_reattribution_needs(b jsonb, p_from uuid, p_to uuid, p_ids uuid[]) RETURNS jsonb` →
  `{"needs": 0|1, "tier3": bool, "reasons": [text]}`, STABLE. Reasons use slice 2's words, minus "which this build
  cannot take yet": *"event % was not signed or vouched for by the mover"*, *"event % was recorded more than 24
  hours ago"*, *"the move crosses the line between a training chart and a real one"*, *"a dispute is open on one
  of the charts"*, *"the basis is identity theft"*. The last three set `tier3`. Granted to `cairn_window` (the CLI
  and slice 5 read it before signing).
- The move door's refusal: *"reattribution: this move needs a countersignature (needs 1), but states needs 0:
  <reasons joined by '; '>"*.
- The pending-per-note refusal: *"reattribution: event % is already in a move waiting for a countersignature
  (move %); withdraw it first"*.
- The follow-up local door, after locking both charts. Each refusal is its own named exception:
  - the move is not held;
  - the address does not match;
  - the move states needs 0;
  - already countersigned;
  - already withdrawn;
  - stale (an event no longer reads under `from`);
  - grown (`cairn_note_statement(root)` ≠ the named set, naming the new event);
  - the mover's key is repudiated or their actor revoked;
  - for a countersign: the signer is the mover, or `cairn_countersigner_standing` is not NULL (quote it);
  - for a withdraw: the signer is not the mover and `cairn_countersigner_standing` is not NULL;
  - for either: the signer must be the one responsibility-bearing contributor (slice 2's (a)).

- [ ] **Step 1: Write the failing tests,** one per refusal above, plus:
  - `stating_one_when_zero_is_computed_is_pending_and_the_mover_can_withdraw_it` (Review Focus 5);
  - `each_tier_three_condition_sets_tier3`: the training line, a dispute, identity theft;
  - `a_reverse_move_by_another_needs_one_and_once_countersigned_restores_the_tables` (Review Focus 2);
  - `the_capability_withdrawn_after_the_move_refuses_the_countersign` (Review Focus 3);
  - `a_superuser_key_cannot_countersign` (Review Focus 4);
  - `a_second_pending_move_is_refused_and_accepted_after_withdraw`;
  - `a_holder_declines_by_withdrawing`.
- [ ] **Step 2:** Run both files. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the files plus Tasks 3–4's, and `reattribution_notes`. Expected: PASS.
- [ ] **Step 5:** Commit: `feat(#1219): the local doors take a countersign and a withdraw; the tier is computed`.

### Task 6 — reading pending moves, the readers inventory, the race

**Files:**
- Modify: `db/093_reattribution_countersign.sql`: add `cairn_reattribution_pending(p_chart uuid DEFAULT NULL)`
  and its grants (owner + `cairn_window`; revoked from PUBLIC and from `cairn_agent`, #1129).
- Modify: `crates/cairn-node/tests/event_chart_readers.rs`. Classify every new `event_log.patient_id` reader in
  db/093.
- Modify: `crates/cairn-node/tests/reattribution_race.rs`.

**Interfaces (produces):** `cairn_reattribution_pending(p_chart uuid DEFAULT NULL) RETURNS TABLE(move uuid,
from_chart uuid, to_chart uuid, mover_key text, recorded_at timestamptz, basis text, reason text, events uuid[],
tier3 boolean)`. It returns held, replay-eligible moves stating `needs` 1 that are neither countersigned nor
withdrawn and that touch `p_chart` (or all, when NULL), with `tier3` first and then oldest first. `tier3` is
recomputed from the charts and the basis (the dispute and synthetic predicates and `basis = 'identity-theft'`).

- [ ] **Step 1: Write the failing tests:**
  - `pending_lists_exactly_the_waiting_moves`: one pending, one countersigned, one withdrawn, one `needs` 0. Only
    the first is listed, per chart and node-wide.
  - `tier_three_sorts_first`.
  - `a_countersign_and_a_write_to_either_chart_serialize`: a two-connection race in the #855 pattern, beside
    slice 2's.
- [ ] **Step 2:** Run. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run, plus `event_chart_readers` and every DB-free source guard (`cargo test -p cairn-node
  --tests` with `CAIRN_ALLOW_DB_SKIP=1` is NOT enough evidence for the DB files; run the DB files explicitly).
  Expected: PASS.
- [ ] **Step 5:** Commit: `feat(#1219): pending moves are listed per chart and node-wide`.

### Task 7 — the CLI

**Files:**
- Modify: `crates/cairn-node/src/reattribution.rs`.
  - `reattribution_body` takes `needs: u8`.
  - `move_note` reads `cairn_reattribution_needs` first, states it, and returns it in `Moved` (`needs: u8`,
    `reasons: Vec<String>`).
  - Add `countersign_move` and `withdraw_move`. A shared `submit_followup(tx, signer, node_origin,
    kind: FollowUp, move_id: Uuid) -> anyhow::Result<Uuid>` reads the move's `from` and address, signs and
    attests.
  - Add `pending(client, chart: Option<Uuid>)`.
  - If the file passes ~450 lines, put the follow-ups in `reattribution_followup.rs`.
- Modify: `crates/cairn-node/src/main.rs`.
  - Add the verbs `ReattributionCountersign { move_id, attester_key, attester_passphrase }`,
    `ReattributionWithdraw { … same }` and `ReattributionPending { chart: Option<Uuid> }`.
  - Update `NoteReattribute`'s `--help`: anything beyond the author's own note within 24 h now waits for a
    countersignature.
  - Fix the cross-crate callers of `reattribution_body` / `submit_move` (memory: *cross-crate call-site
    signature changes*: `cairn-sync/tests`).
- Test: `crates/cairn-node/tests/reattribution_cli.rs` (extend).

- [ ] **Step 1: Write the failing tests:**
  - `a_move_that_needs_one_prints_pending_with_its_reasons`. Its output contains `pending`, `records officer or
    senior clinician`, `reattribution-countersign --move <id>` and each reason.
  - `countersign_prints_the_move_then_signs`.
  - `withdraw_by_the_mover`.
  - `pending_lists_one_line_per_move`.
  - `a_refusal_is_the_doors_own_words`.
  - The pure unit test in `reattribution.rs` asserts `needs` is carried into the body.
- [ ] **Step 2:** Run. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the file plus `--lib`, then `cargo test --workspace --no-run` (the cross-crate arity check).
  Expected: PASS.
- [ ] **Step 5:** Commit: `feat(#1219): cairn-node reattribution-countersign, -withdraw, -pending`.

### Task 8 — docs

**Files:**
- Create: `docs/spec/decisions/0120-the-countersigner-capability-and-withdraw.md`. It records the capability
  (approach A and why not B/C), the withdraw event and "a withdraw always wins", the three countersigner
  exclusions, a later-repudiated countersign that stands, and the filing.
- Modify: `docs/spec/identity.md` §5.5's note; `docs/spec/index.md`, bumping the spec version; the ADR index.
- Modify: `docs/developers/durable-rules.md`. Add a slice-3 block: the one in-effect predicate; the appliers read
  no time-varying state; the follow-ups' lock exemption; the op pair hand-copied in db/004 and db/052 (#1127);
  the forced-order tests.
- Modify: `docs/HANDOVER.md` and `docs/ROADMAP.md`. Change ⇒ next to slice 4, and file the residuals: a peer's
  addendum crossing a pending move; a countersign by a later-repudiated key; a person with two clinical
  role-actors (#1020).

- [ ] **Step 1:** Write the docs. Fact-check every ADR sentence against the SQL (memory: *SDD evidence + ADR
  fact-check*).
- [ ] **Step 2:** Run `uv run --with-requirements docs/requirements.txt -- mkdocs build --strict`,
  `paper_parity_plan_section`, and `scripts/check_closing_keywords.py` on the commit message. Expected: PASS.
- [ ] **Step 3:** Commit: `docs(#1219): ADR-0120, durable rules, HANDOVER and ROADMAP for slice 3`.

## Paper-parity benchmark (§1.2)

- **Paper counterpart:** the misfiled sheet is pulled. The records officer, or the senior clinician on duty,
  checks it and initials the transfer slip, or hands it back. It is then filed in the right folder, and the slip
  is left behind.
- **Steps:** paper N = 4 human acts across two people (pull, check, initial, file). The architecture forces
  M = 2 signed acts (the move and the countersign; a decline is one act, the withdraw). Filing and the slip are
  derived. UI bundling target K = 2, with the countersign one press from a tray (slice 5). M does not exceed N.
- **Time + cognitive load:** the countersigner sees from, to, reason, basis, mover and events on one screen and
  decides. Budget: ≤ 15 s from the tray to a signed countersign. The measurement is owed by slice 5, the first
  runnable clinical surface. The CLI is not one.
