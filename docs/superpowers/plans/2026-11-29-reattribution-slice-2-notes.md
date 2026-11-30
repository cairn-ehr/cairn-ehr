# Reattribution slice 2 — a misfiled note moved by its author (needs 0) — Implementation Plan

**Goal:** A clinician who signed a note into the wrong chart moves it, whole, to the right one, within 24 h, by
one attested event. The note then reads on the right chart only, through every read, reprojection, rebuild and
restore, and moving it back restores exactly what was there before.

**Decision:** [ADR-0118](../../spec/decisions/0118-reattribution-moves-whole-statements-by-overlay.md)
(maintainer, 2026-11-29). Design and both spikes:
[`specs/2026-11-29-reattribution-design.md`](../specs/2026-11-29-reattribution-design.md). Issues: #1219 (the
wrong-mark repair this starts), #1226 (Critical: wrong-chart entry has no repair; this slice is its note half).

**Architecture:** one new identity-plane event, `identity.reattribute.asserted` (suppressing, human-attested),
whose applier keeps a standing overlay `event_reattribution` and re-folds both charts' affected streams. One
SQL function, `cairn_event_as_projected(event_log)`, is called by all three projection invocation sites. Readers
of an event's chart outside the projections read `event_log_effective`. A CLI verb; no window change (slice 5).

**Tech stack:** PostgreSQL 18 (db/091 new; db/005 and db/039 in place, ADR-0080), Rust (`cairn-event`,
`cairn-node`).

**Out of this slice** (each a later slice, per the design): countersignatures and `needs` 1/2 (slice 3), which
also carries crossing the synthetic line; medication, allergy and demographic statements (slice 4); the window
and the marks on both charts (slice 5); the wrong-mark repair end to end (slice 6). The local door REFUSES each
of these by name in this slice, never silently.

## As built (2026-11-30, PR #1261): where the build departs from this plan

- The overlay table and `cairn_event_as_projected` are in **db/005**, not db/091: cairn-sync's loader carries db/005's
  dispatcher and not db/091. Readers outside the projections call **`cairn_effective_chart(el)`** (db/005), not an
  `event_log_effective` view.
- **Premise 5 is TRUE**: the overlay is an ordinary, truncatable projection, and its applier re-folds on every
  application, after the `clinical.*` types have replayed.
- The 24-hour window reads **`recorded_at`** against `clock_timestamp()`, not the part's HLC (which may run ahead).
- A sensitivity grade that names a moved event **follows the event** (`cairn_event_charts`, db/005); only chart-wide
  grades follow the chart. A `clinical.note-discard.asserted` is refused by name (it names no part).
- Task 5's race tests found that local writers already queue behind a move on the `hlc_state` row; the sign-off race
  mints its HLC first so it pins the chart lock itself.
- Task 7's restore-rig test is not written (#1262); restore enters through `apply_remote_event`, the path the
  peer-move tests exercise. The spikes retired: the premises file deleted, the mechanism file ported to
  `reattribution_other_streams.rs`.

- **Amended by ADR-0119 (maintainer, 2026-11-30):** a move needs at most one countersignature, so `needs` is 0 or 1
  (slice 3 builds `needs` 1), not the "1/2" this plan names below.

## Premises, and how each was established

| # | Premise | How known |
|---|---|---|
| 1 | Projection functions are invoked from exactly three places plus db/055's `patient_link_apply` | **READ** (grep of `%I(` inside a `format(`, which db/039's split format string needs, and direct `_apply(` calls, 2026-11-29). Task 1 turns it into a guard before anything relies on it |
| 2 | Routing all three through one function makes heal, a first heal-runner projection and a prefix rebuild converge with the move, and a move back restores the prior state | **RUN**: `tests/reattribution_mechanism.rs` (spike 2), with four mutations each caught |
| 3 | A note compound moved with its vouches keeps its sign-off; a part moved alone loses it | **RUN**: `tests/reattribution_premises.rs::a_note_keeps_its_sign_off_only_when_its_vouch_moves_with_it` |
| 4 | An event arriving after its move projects on the destination through the strict door | **RUN**: `reattribution_premises.rs::an_event_that_arrives_after_its_move_projects_on_the_destination` |
| 5 | **A full rebuild (`cairn_reproject('', true)`) keeps a moved note on B** | **NOT RUN, and suspect.** Types replay in `event_type` order, so `clinical.note…` replays BEFORE `identity.reattribute…`; if the overlay is a truncated projection it is empty when the notes replay. The spike rebuilt by prefix, with a temporary overlay no rebuild touches. Task 3's first test |
| 6 | An older node admits `identity.reattribute.asserted` as deferred and keeps the note on A | **READ** for this type; the general rule is pinned by `deferred_admission.rs::unknown_type_is_admitted_and_marked_deferred` |
| 7 | No lock that every door writing to a chart takes exists today | **READ**: the lock functions are `cairn_lock_custody`, `cairn_lock_erasure_heal`, `cairn_lock_shred_refold`, `cairn_lock_medication_stop`; the other advisory locks (db/018, db/033, db/043, db/059, db/066, and db/078's `med_draft:` per chart and writer) each guard one door. Task 5 adds one |
| 8 | The direct readers of `event_log.patient_id` that a note move reaches include rule 6a, vouch filing, `cairn_effective_sensitivity` (db/048) and the shred's tombstone filing (`shred.rs`); the note draft doors read `event_log` only to check a chart exists, which a move cannot change, and the addendum draft door reads the `clinical_note` projection | **READ** (design F3, F7, and the PR #1260 fact-check, which found more than F3 lists). Task 1's inventory is the proof |

## Tasks

Each task: the failing test first, run and seen RED, then the code. DB-gated tests run against PG 18
(`CAIRN_TEST_PG`); a green DB test is evidence only with `--nocapture` showing no `skipped:` line.

### Task 1 — the two inventories (guards first)

- **Invocation sites.** A DB-free source guard (`tests/projection_invocation_sites.rs`) reads every `db/*.sql`,
  finds each `%I(` inside a `format(` (db/039's format string starts on the line after its `EXECUTE format(`, and
  begins `'SELECT count(*) FROM (SELECT %I(el)`, so a match on `EXECUTE format('SELECT %I` misses it) and each
  direct call of a registered `_apply` function, and requires each projection site to pass its row through
  `cairn_event_as_projected`. Listed exceptions, each with its reason: db/055's `patient_link_apply` (link events
  never move) and db/005's check-registry dispatch (`'SELECT %I($1, $2)'`, a check, not a projection). RED
  today: the function does not exist.
- **Direct readers.** A DB-free source guard (`tests/event_chart_readers.rs`) lists every query that reads
  `patient_id` from `event_log` outside an applier's `e` row, each with its file, a one-line reason, and whether it
  must read the effective chart (`event_log_effective`) or the signed one (the first-event rule, for one, is about
  the signed chart). A new reader fails the guard until classified. Mutation-check it: delete one listed reader's
  query and the guard must name it.

### Task 2 — the event in `cairn-event`

`crates/cairn-event/src/reattribution.rs` (not `identity.rs`, which is 427 lines): `ReattributionAssertion {
from, to, events, reason, basis, needs }`, `Basis` (`misfiled`, `wrong-chart`, `wrong-mark`, `identity-theft`,
`other`), `reattribution_assertion_body`, `render_reattribution_twin`. Pure unit tests: the body's keys, an empty
`events` and an empty `reason` refused, `needs` outside 0..=2 refused, the twin names both charts and the count.
Registered as a new event type: **+1 in BOTH `twin_registry.rs` AND `db/tests/034`, and both
`cairn_projection_apply` counts** (memory: the four pinned counts disagree in total; find each, do not guess).

### Task 3 — the overlay, the function, the routing (db/091, db/005, db/039)

- `event_reattribution (event_id, to_patient, by_event, by_hlc_wall, by_hlc_counter, by_address)`: one row per
  moved event, the winner by HLC with the content address as tiebreak (#115). **Premise 5 decides its home:**
  write the full-rebuild test first (`cairn_reproject('', true)` after a move: the note must read on B). If it is
  RED with the overlay registered as the applier's projection table, the overlay is either not truncatable by a
  generic rebuild (not listed in `projection_tables`, rebuilt by its own applier, which a heal re-applies
  idempotently) or rebuilt FIRST; choose by which one the test and the restore test (Task 7) both pass, and record
  the reason in the file's header.
- `cairn_event_as_projected(e event_log) RETURNS event_log`, defined in db/005 beside the dispatcher (db/005
  loads before db/039, so the helper exists before all three sites on a fresh database); the dispatcher, `cairn_projection_dispatch_heal_safe`
  and `cairn_reproject` (db/039, its set-based `SELECT %I(el)`) call it. Task 1's first guard goes GREEN.
- `event_log_effective`: `event_log` with `patient_id` replaced the same way. A view the window does not read, so
  the "a view the window reads cannot gain a column" lesson (2026-11-29, #1230) does not bind; check that before
  relying on it.
- `SCHEMA_GENERATION` 91, `db/091` in `db.rs`'s `SCHEMA` list (the #1227 lesson: run `--lib` early;
  `full_schema_list_carries_the_repo_generation` is the only test that sees a missing registration).

### Task 4 — the applier and the re-fold

`identity.reattribute.asserted` in `event_type_class` as `suppressing`, `targets_other_author = FALSE` (db/025's
precedent); its twin check; its applier upserts the overlay rows and calls `cairn_refold_charts(charts uuid[],
types text[])`: the closure of projection tables, both charts' rows deleted (by `patient_id`, or by the two
charts' events' content addresses), then every replay-eligible event of a type that writes the closure and now
reads under either chart dispatched again, in HLC order, through ONLY the appliers that write the closure (the
note applier also bumps `patient_chart.note_count` and is heal-unsafe for it, db/005; re-running it would count
notes twice). A table with neither column in the closure is an EXCEPTION (none exists for notes; the guard keeps
it so), with a test that drives `cairn_refold_charts` over a closure containing one (`medication_group_member`)
and sees the exception name it: spike 2 never ran that branch. Port spike 2's note test as the product's
convergence test (`tests/reattribution_notes.rs`): heal, a first heal-runner projection, prefix rebuild, full
rebuild, and the move back. Spike 2's four mutations were run by hand: re-run each against the product code and
record which step goes red (a heal over content-address-keyed tables may be a no-op for an applier that ignores a
row it holds, so the rebuild may be the only step that discriminates); keep as a test any that can be expressed
as one. Then retire both spike files (their
headers say so): delete them, or keep only what still describes the product.

### Task 5 — the locks, and the race tests

- The re-fold reads both charts and rewrites their rows, as a reprojection does, so it takes
  `cairn_lock_erasure_heal` in the mode `cairn_reproject` takes (a shred must not run beside it; db/005 has both
  interleavings).
- A new per-chart lock: the move takes it exclusively on both charts, and every door that projects onto a chart
  takes it shared on the event's EFFECTIVE chart before dispatch. Skipped under `cairn.reprojecting` (one lock per
  chart would exhaust `max_locks_per_transaction`, db/082's note), because the reprojection holds the erasure-heal
  lock exclusively anyway.
- Two-connection race tests (the #855 pattern): a note part committed on A while its sibling is being moved off A;
  a vouch arriving for a part while the part moves. Each must end converged (the Task 4 assertion), never with a
  row on the wrong chart.

### Task 6 — the local door's check (needs 0 only)

`cairn_check_reattribution_assertion`: `from` and `to` registered here and different; every event in `events` is
held, reads under `from` NOW (its effective chart), and is a note-stream event (`clinical.note.asserted`,
`clinical.note-attestation.asserted`; `clinical.note-discard.asserted`, db/068, is a note-stream event too, and
this task decides, test first, whether it moves with the part it names or is refused by name); the set is CLOSED (every addendum of a member, transitively, and every
vouch naming a member is in it; the refusal names the first one missing); the attester signed or attested every
moved part; every moved part was recorded within the window (24 h; a constant with a `shortcut:` comment until a
policy row exists); both charts on the same side of the synthetic line (`cairn_chart_synthetic`, db/088); `needs`
= 0. Each failing condition is its own named refusal, and each one that slice 3 will lift says so ("needs a
countersignature: not built yet"). A peer's event is admitted as stated (remote door; ADR-0061 decision 3's
strict-submit / lenient-apply). One test per refusal, each RED first.

### Task 7 — the direct readers

Route the readers Task 1 marked "effective" through `event_log_effective`: rule 6a (an addendum's target on the
same chart), vouch filing, `cairn_effective_sensitivity` (db/048: a moved note must take B's chart-wide grade,
ADR-0118), and the shred's tombstone filing (`shred.rs`), plus any other the inventory marks. The addendum draft
door needs no change: it reads `clinical_note`, which the re-fold already moves. Tests: after a move, an addendum
to the moved root can be written on B and is refused on A; a vouch of a moved part is filed under B; a moved note
reads under B's chart-wide grade, not A's. Then the restore path: a
scripted restore (`restore_cli_surface.rs`'s rig) of a node holding a move reads the note on B.

### Task 8 — the CLI verb

`cairn-node note-reattribute --note <root> --to <chart> --reason <text> [--basis misfiled]`, signed and attested
by an enrolled human (`identify.rs`'s human path); it computes the closed set from the root (the door re-checks
it), prints what moved, and refuses with the door's own words. A CLI test per outcome. `--help` says what is not
built (countersignatures, other streams, the window's marks).

### Task 9 — docs

ADR-0118 is the decision; this slice adds a durable-rules block (the three invocation sites and the one function;
the direct-reader inventory; the overlay's place in a full rebuild; the per-chart lock), RUNBOOK nothing (no
runnable window surface), HANDOVER/ROADMAP, and a fact-check of every new sentence against the SQL.

## Paper-parity benchmark (§1.2)

- **Paper counterpart:** a sheet filed in the wrong folder is taken out, filed in the right one, and a slip left
  where it was: *removed to another chart*, date, initials.
- **Steps:** paper N = 3 (pull the sheet, file it, leave the slip) → architecture M = 1 (one attested event; the
  slip on A and the arrival on B are derived from it) → UI bundling K = 1 (*Move to the correct patient*, slice 5).
  M does not exceed N.
- **Time + cognitive load:** §5.5's budget for a self-correction is under 10 s from deciding to move to seeing the
  note on the right chart, or it loses to copy-paste and to not fixing it. This slice exposes a CLI only, so the
  measurement is owed by slice 5, the first with a runnable clinical surface. The CLI's one cognitive demand that
  paper lacks is naming the destination chart by id; slice 5's picker, pre-filled from the author's open charts,
  removes it.
