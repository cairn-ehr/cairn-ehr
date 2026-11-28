# ADR-0117 — The matcher's writes are its own role's, and a window settles a proposal only by its judgement

- **Status:** Accepted (fixes [#1227](https://github.com/cairn-ehr/cairn-ehr/issues/1227))
- **Date:** 2026-11-29
- **Spec version at acceptance:** 0.119
- **Issues:** [#1227](https://github.com/cairn-ehr/cairn-ehr/issues/1227), found by the whole-project review
  (`docs/code_reviews/2026-11-28-whole-project-review.md`, Critical); its guard half is
  [#1241](https://github.com/cairn-ehr/cairn-ehr/issues/1241) item 1.
- **Corrects:** the description of `cairn_agent` in [ADR-0084](0084-the-window-never-holds-the-owners-keys.md) §1 and
  [ADR-0108](0108-the-human-doors-are-the-windows-role.md) ("the validated submit doors and the projection reads"): it
  also held the matcher's table writes. Every decision of both stands.
- **Builds on:** [ADR-0014](0014-locale-pluggable-matcher-comparators.md) (the matcher is a pinned, recallable
  actor) · [ADR-0110](0110-the-pinned-terminal-gateway.md) (a terminal holds the window's login, and signing still
  needs a clinician) · [ADR-0111](0111-an-older-window-works-above-a-floor.md) (the window floor)

## Context

`cairn_window` inherits `cairn_agent` (db/062), and `cairn_agent` held `INSERT, UPDATE` on `match_proposal` (db/017),
`INSERT, DELETE` on `match_pending` and `INSERT, UPDATE` on `match_worker_state` (db/056), with no trigger or policy
between them and a client. Every terminal holds the window password. So a raw-SQL session on a terminal, with nobody
signed in, could insert an `auto_candidate` row for two charts under an invented `matcher_version` (or reopen a
human-rejected one as `pending`), and the owner's next `apply-auto-candidates` linked the two charts as one person,
signed by a matcher actor minted for that version. It could also delete a chart's queue notice, so
`cairn_chart_check_pending` said "checked" for a chart nobody checked. The door-surface guard listed only `EXECUTE`
and `SELECT`, so it could not see any of this.

## Decision

1. **The matcher's writes belong to `cairn_matcher`**, a `NOLOGIN` group role holding `cairn_agent` plus those writes
   (db/089). The worker's login is granted `cairn_matcher`; no window role inherits it. `cairn_agent` keeps `SELECT` on
   the three tables. db/017 and db/056 no longer grant the writes, and db/089 revokes them from a node loaded before.
2. **A window moves a proposal only through two definer doors**, never a column grant. `cairn_match_proposal_lock(low,
   high)` takes the row lock the judgement's lock order needs (row, then db/018's `CARNLK`), and
   `cairn_match_proposal_settle(judgement)` moves the pair's OPEN proposal (`pending`, `accepted`, `review`). It reads
   the pair and the direction from the judgement event itself, which must be a clear `identity.link.asserted` or
   `identity.unlink.asserted` with a vouched human attestation, written by the caller's own transaction. A link sets
   `applied` with its event id and an unlink sets `rejected`. A grant on `status` was rejected: it would still let a
   terminal reopen a rejected auto-candidate, or close a live proposal and hide a duplicate.
3. **The window floor rises to 89.** An older window updates `match_proposal` directly, so every link and "different
   people" judgement it records would be refused.
4. **The door-surface snapshot lists the window's writes** (`ins`, `del`, `trunc`, `upd <table>.<column>`), so a write
   grant that reaches the window shows in review as a diff.

## Consequences

- A window login can write none of the three tables. Its only writes left anywhere are `ui_gesture_timing`'s (ADR-0084).
- **Operators:** a matcher worker whose login holds only `cairn_agent` is refused its first write after the upgrade;
  `GRANT cairn_matcher TO <login>` (`docs/developers/running-the-duplicate-check.md`).
- No wire change and no event change. `SCHEMA_GENERATION` 89; db/017, db/019 and db/056 are edited in place.
- **Not covered:** `apply-auto-candidates` still enrols a matcher actor for any `matcher_version` it has never seen.
  Forging one now needs the matcher's own login or the owner's. An explicit epoch-enrolment ceremony is
  [#1250](https://github.com/cairn-ehr/cairn-ehr/issues/1250). A window login can hold a proposal row locked while it
  holds its transaction open, which is a denial of service by a login holder (db/062's `node_hlc_tick` residual), never
  a write. The other runtime roles' write surfaces (`cairn_agent`, `cairn_terminal_service`, `cairn_node`) are not yet
  snapshotted (#1241 item 1).
