# ADR-0119 — Reattribution's Tier 3 is the two-person rule: one countersignature

- **Status:** Accepted
- **Date:** 2026-11-30
- **Spec version at acceptance:** 0.121
- **Amends:** [ADR-0118](0118-reattribution-moves-whole-statements-by-overlay.md) decisions 4 and 9, in the
  count of countersignatures only. Every other part of ADR-0118 stands.
- **Restores:** [identity §5.5](../identity.md#55-reattribution-one-primitive-tiered-workflows)'s Tier 3 as
  written: the two-person rule.

## Context

ADR-0118 decided that Tier 3 (an open dispute on either chart, identity theft as the basis, or a move across the
synthetic line) takes **two** countersignatures, so three people in all, the mover and two others. That is
stricter than §5.5's two-person rule, and ADR-0118 asked the maintainer to confirm it.

The maintainer ruled against it on 2026-11-30, for a practical reason. In many remote locations it will be hard
enough to find a second person to countersign, and a rule needing a third would mean that misfiled content
on a disputed or training chart could not be moved there at all. Content that cannot be moved is not safer.
It stays on the wrong chart, which is the harm reattribution exists to repair.

Nothing has signed a reattribution yet. Slice 2 (PR #1261) is unmerged and builds `needs` = 0 only. So the
change reaches no stored event, and it is made in the same PR.

## Decision

1. **A reattribution needs at most one countersignature.** Its `needs` is 0 or 1. Tier 1 (§5.5's
   self-correction) is `needs` 0. Tiers 2 and 3 are both `needs` 1: the mover and one other enrolled human.
2. **Tier 3 is still Tier 3.** It differs from Tier 2 in its workflow, not in its count. §5.5 gives it an
   adjudication queue, and the affected events render *under-review* on both charts until resolved. Its
   conditions are those ADR-0118 decision 9 lists (a dispute open on either chart, the basis `identity-theft`, a
   move across the synthetic line). The local door computes them from the charts and the basis, so the event need
   not state its tier.
3. **The body's `needs` range narrows from 0–2 to 0–1, at both doors.** No event with `needs` 2 exists, so
   narrowing refuses nothing that was ever signed.
4. **The countersigner, in Tier 2 and in Tier 3, is a records officer or a senior clinician** (maintainer,
   2026-11-30). §5.5 already says this of Tier 2, and Tier 3 now matches it. The countersigner is a different
   person from the mover.

## Consequences

- **What the two-person rule guarantees, and what it does not.** One misfiled statement on a disputed chart, or
  one crossing the training line, can be moved by two people acting together. Two colluding staff, or one
  person holding a colleague's key, could therefore move content in Tier 3. A three-person rule would have
  closed that, at the cost of moves that could not be made at all. The move and its countersignature are signed
  events that name both people, and the move is filed under the chart it leaves. (The marks a clinician sees on
  both charts are slice 5's.)
- **Slice 3 (countersignatures) builds one countersign event, never two**, and must give the node a way to know
  that the countersigner is a records officer or a senior clinician. Nothing does today. A vault member's `role`
  is free text (db/061), and only `superuser` and `admin` mean anything to the floor. Matching its words would
  make a typo a silent safety switch (#1203's lesson), so the mechanism is a design question for slice 3, not a
  string compare.
- **The training line.** A move across it now needs two people, where ADR-0118 required three. ADR-0115
  decision 6 still makes reattribution the only repair for a wrong mark.
