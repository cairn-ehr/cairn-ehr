# matcher/src/cairn_matcher/pipeline/sweep.py
"""Batch driver (piece B2b): generate candidate pairs, score each via propose().

This is the front end B2 lacked — it decides WHICH pairs to score (db.generate_candidate_pairs,
the blocking passes) and feeds each through the existing pairwise propose(). Pure
orchestration over the db + runner seam; no scoring/banding logic lives here.

Two phases. Phase 1 generates the candidates, then closes the read snapshot BEFORE the
write loop so a long sweep does not pin the xmin horizon (the hazard runner.propose
already guards on its own sub-threshold path). Phase 2 loops propose() per pair: each is
its own transaction and idempotent (human status preserved on re-run), so the sweep is
resumable, and a failing pair is recorded and skipped (house rule #5) rather than aborting
the batch.

Requires the optional `pipeline` extra (psycopg) at CALL time, because it drives db/runner.
"""

import logging
from collections.abc import Callable
from dataclasses import dataclass, field

from cairn_matcher.orchestrator import DEFAULT_CONFIG, ComparatorConfig
from cairn_matcher.pipeline.banding import DEFAULT_THRESHOLDS, Band, Thresholds
from cairn_matcher.pipeline.runner import propose
from cairn_matcher.pipeline.synthetic_line import both_synthetic
from cairn_matcher.scoring import DEFAULT_WEIGHTS, Weights

# The worker's logger name (worker.py, watch.py): the worker is the sweep's only caller, and
# one name is one thing for an operator to filter on.
log = logging.getLogger("cairn_matcher.worker")


@dataclass(frozen=True)
class SkippedBlock:
    """A blocking-value group excluded from pair generation for exceeding the cap."""

    pass_name: str   # 'identifier' | 'dob' | 'name' | 'name+year' | 'dob-range' | 'dob-range+sex'
    key: str         # the human-readable blocking value (system:match_key, dob, token, token|year,
                      # or -- for the two anchored range passes -- the anchor patient's uuid)
    size: int        # number of patients sharing it (the whole block, INCLUDING the anchor for
                      # the two anchored passes); a symmetric block of size k drops C(k,2) pairs,
                      # an anchored block of size k drops k-1 (anchor x each withheld member)


@dataclass(frozen=True)
class SweepError:
    """One candidate pair whose propose() raised — recorded, never silently dropped."""

    pair: tuple[str, str]
    message: str


@dataclass(frozen=True)
class SweepResult:
    """Summary of one sweep: the observability surface and the 'log what was dropped' record."""

    generated: int                                   # candidate pairs attempted (scored + errored)
    auto_candidate: int                              # proposals written in the AUTO_CANDIDATE band
    review: int                                      # proposals written in the REVIEW band
    below_threshold: int                             # pairs that persisted nothing
    reconciled: int = 0                              # orphaned pending pairs re-scored (issue #210)
    reconciled_retracted: int = 0                    # of those, the subset re-scored below the
                                                     # review floor -> withdrawn (the pass's health
                                                     # signal: stale rows actually cleared, #210)
    skipped_blocks: list[SkippedBlock] = field(default_factory=list)
    errors: list[SweepError] = field(default_factory=list)
    # ADR-0115 decision 8. The three counts below are the part of `generated`,
    # `auto_candidate` and `review` that is between two SYNTHETIC charts (a loaded training or
    # test cohort). They are subsets, not additions. The sweep's yield is the matcher's
    # miss-rate measure (ADR-0014), and a cohort built to contain duplicates would otherwise
    # be read as duplicates among real patients. A pair with a chart of UNKNOWN kind is not
    # counted here: it is not known to be synthetic.
    synthetic_generated: int = 0
    synthetic_auto_candidate: int = 0
    synthetic_review: int = 0

    def real_yield(self) -> int:
        """Proposals written this sweep, leaving out those between two synthetic charts."""
        return (self.auto_candidate + self.review
                - self.synthetic_auto_candidate - self.synthetic_review)


def describe_failure(exc: BaseException, seen: set[str]) -> tuple[str, bool]:
    """("ErrorType: message", is it new?) for an exception, remembering it in `seen`.

    The rule the worker logs tracebacks by (#765): one per DISTINCT failure, not one per failed
    pair or chart. A systematic failure — a missing grant, a schema mismatch — fails thousands
    of them with the same text, and a traceback each would bury every other line; a failure
    with different text has a different cause and is worth its own. `seen` is the caller's set
    (one per sweep, one per drain round) and is added to in place.

    The limit: text that names the pair or chart is different every time, so such a failure
    still gets a traceback each.

    Never raises. It runs inside the handlers that keep one bad pair or chart from stopping the
    batch, so an exception whose own __str__ raises must not get out through here.
    """
    try:
        text = str(exc)
    except Exception:  # noqa: BLE001 — describing a failure must not become a second one
        text = "<its text could not be built>"
    message = f"{type(exc).__name__}: {text}"
    new = message not in seen
    seen.add(message)
    return message, new


def record_failure(
    errors: list[SweepError], seen: set[str], pair: tuple[str, str], exc: Exception
) -> None:
    """Record a pair whose propose() raised; log it with its traceback if the failure is new.

    Every failed pair goes into `errors` (the caller's list, appended in place), so none is
    dropped silently. Only the first pair to fail in each distinct way is logged (see
    describe_failure); the worker reports how many failed in all (worker.drain).
    """
    message, new = describe_failure(exc, seen)
    if new:
        log.warning("propose() failed for the pair %s / %s: %s (later pairs failing with the "
                    "same error in this sweep are counted, not logged)", *pair, message,
                    exc_info=exc)
    errors.append(SweepError(pair, message))


def sweep(
    conn,
    *,
    max_block_size: int = 100,
    thresholds: Thresholds = DEFAULT_THRESHOLDS,
    weights: Weights = DEFAULT_WEIGHTS,
    config: ComparatorConfig = DEFAULT_CONFIG,
    skip_pairs: frozenset[tuple[str, str]] | None = None,
    on_progress: Callable[[], None] | None = None,
) -> SweepResult:
    """Score every blocking candidate pair and return a SweepResult summary.

    Generates candidates (closing the read snapshot before writing), then proposes on each
    surviving pair. A pair whose propose() raises is recorded in `errors` and skipped; the
    connection is rolled back so it stays usable for the next pair.

    `skip_pairs` is opt-in (repair path R4's bulk mode): candidate pairs in this set -- already
    judged by the identity algebra -- are neither scored nor reconciled. None (the default)
    keeps the sweep's historical behaviour.

    `on_progress` is opt-in too (R4, rulings R13/R15 and review N3): called after each pair whose
    propose() SUCCEEDED -- main loop and reconciliation -- so a long sweep can show it is doing
    real work. A pair whose propose() raised is recorded in `errors` and is NOT progress: if every
    pair fails for a systematic reason (a missing grant, a schema mismatch), reporting progress
    would hide a sweep that checks nothing. It runs after propose() has ended its own
    transaction, so a callback that writes and commits never holds a lock across a pair's work.
    None (the default) changes nothing.

    `config` (the per-field comparator wiring) is threaded into EVERY propose() call —
    main loop and reconciliation alike — so each persisted proposal's matcher_version pins
    the configuration this sweep actually ran (issue #100).
    """
    # Imported lazily so this module is importable without the optional `pipeline` extra;
    # only an actual sweep() call needs psycopg (mirrors runner.propose's lazy db import).
    from cairn_matcher.pipeline import db

    pairs, skipped_raw = db.generate_candidate_pairs(conn, max_block_size=max_block_size)
    if skip_pairs:
        # R4 bulk mode: a pair already judged (one record, or an ATTESTED patient_link row --
        # judged.judged_pairs, ADR-0078) is never scored again. An un-attested unlink is not a
        # judgement, so its pair is still scored and proposed.
        pairs = [p for p in pairs if p not in skip_pairs]
    # Pre-load the §5.5(a) known-aliases for the whole candidate-patient set in ONE query,
    # still inside the generate read snapshot. This replaces two per-pair alias SELECTs in
    # propose() (which would re-fetch a chart's aliases once per pair it appears in, and be
    # two empty SELECTs per pair in the common no-repudiation case) with a single scoped,
    # PK-indexed read; propose() then reads aliases from this map, not the DB.
    candidate_patients = {pid for pair in pairs for pid in pair}
    aliases = db.load_aliases_for(conn, candidate_patients)
    # Pre-load the §5.4 trust states for the candidate set in the same ONE-query style;
    # propose() then reads trust from this map, not the DB (see the aliases preload above).
    trust = db.load_trust_for(conn, candidate_patients)
    # Which candidates are of synthetic patients (ADR-0115), for the yield counts only: pair
    # generation has already left out every pair across the line.
    kinds = db.load_kinds_for(conn, candidate_patients)
    # Snapshot the proposal pairs still awaiting a human (AWAITING_HUMAN: pending or review;
    # issue #210) in the same read transaction, for the reconciliation pass after the main
    # loop. Such a row whose pair the blocking
    # passes no longer generate is never revisited by the loop below and would otherwise
    # linger forever.
    awaiting = db.awaiting_proposal_pairs(conn)
    if skip_pairs:
        # A judged pair with a stale pending proposal must not be re-scored by reconciliation
        # either (R4 ruling R5: a judged pair is never proposed by either mode).
        awaiting = [p for p in awaiting if p not in skip_pairs]
    # Close the read transaction the SELECTs opened before the per-pair write loop.
    conn.rollback()

    skipped_blocks = [SkippedBlock(*s) for s in skipped_raw]
    auto = review = below = 0
    synthetic_auto = synthetic_review = 0
    errors: list[SweepError] = []
    seen_failures: set[str] = set()      # one traceback per distinct failure: record_failure

    def progressed() -> None:
        if on_progress is not None:
            on_progress()

    for low, high in pairs:
        try:
            result = propose(
                conn, low, high, thresholds=thresholds, weights=weights, config=config,
                aliases=aliases, trust=trust,
            )
        except Exception as exc:  # noqa: BLE001 — batch must survive one bad pair (house rule #5)
            # Clear the aborted transaction so the connection is usable for the next pair.
            conn.rollback()
            record_failure(errors, seen_failures, (low, high), exc)
            continue
        progressed()
        training_pair = both_synthetic(low, high, kinds)
        if result is Band.AUTO_CANDIDATE:
            auto += 1
            synthetic_auto += training_pair
        elif result is Band.REVIEW:
            review += 1
            synthetic_review += training_pair
        else:
            below += 1

    # Reconciliation pass (issue #210). A John Doe identified since the last sweep — its
    # year-range DOB replaced by a point date — no longer shares a blocking key with the
    # candidates that forced it to REVIEW, so the pair is absent from `pairs` and the loop
    # above never revisits its stale pending row. Re-score each such orphan through the SAME
    # propose() path: a pair that is genuinely no longer a match hits propose()'s existing
    # band-None retract path (pending -> retracted); one still warranting a proposal is
    # re-persisted unchanged (a human disposition is preserved by upsert_proposal either way).
    # Re-scoring rather than blindly deleting means a pair withheld only by a block-size cap
    # this run is never wrongly withdrawn — propose() recomputes the verdict. propose() owns
    # its own per-pair transaction boundary, and aliases/trust load on demand because an
    # orphan's patients need not be in this sweep's candidate set.
    generated = set(pairs)
    reconciled = 0
    reconciled_retracted = 0
    for low, high in awaiting:
        if (low, high) in generated:
            # The main loop above owns every generated pair (it re-scored it, or recorded its
            # propose() error and will retry next sweep) — reconciliation is only for orphans
            # the loop never saw, so a generated pair is never double-processed here.
            continue
        try:
            outcome = propose(
                conn, low, high, thresholds=thresholds, weights=weights, config=config,
            )
        except Exception as exc:  # noqa: BLE001 — one bad pair must not abort reconciliation
            conn.rollback()
            record_failure(errors, seen_failures, (low, high), exc)
            continue
        progressed()
        reconciled += 1
        # propose() returns None when the re-scored pair no longer bands (it took the band-None
        # retract path — the orphan withdrawn); a Band means it still warrants a proposal and was
        # re-persisted. Counting the None outcomes gives the "stale rows cleared this sweep"
        # health signal directly, instead of conflating it with the re-affirmed pairs (#210).
        if outcome is None:
            reconciled_retracted += 1

    return SweepResult(
        generated=len(pairs),
        auto_candidate=auto,
        review=review,
        below_threshold=below,
        reconciled=reconciled,
        reconciled_retracted=reconciled_retracted,
        skipped_blocks=skipped_blocks,
        errors=errors,
        synthetic_generated=sum(both_synthetic(low, high, kinds) for low, high in pairs),
        synthetic_auto_candidate=synthetic_auto,
        synthetic_review=synthetic_review,
    )
