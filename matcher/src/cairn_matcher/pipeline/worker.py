# matcher/src/cairn_matcher/pipeline/worker.py
"""The commit-time duplicate check (repair path R4, #679, ADR-0076 decision 7).

db/056 appends a notice whenever a chart's identity evidence changes. This worker drains them:
for each chart it finds the candidate pairs (targeted.py), drops pairs already judged
(judged.py), assesses each (runner.assess) and writes the outcomes plus the delete of the
chart's notices in ONE short transaction. It writes match_proposal and nothing else that
matters: it NEVER links — a hit is a proposal a human resolves (R2's panel, R5's worklist).

Imports without psycopg (tests/test_pure_modules_import_without_psycopg.py); `watch` hands it
open connections.
"""

import logging
import time
import uuid
from dataclasses import dataclass, field

from cairn_matcher.orchestrator import DEFAULT_CONFIG, ComparatorConfig
from cairn_matcher.pipeline import judged, queue_db, runner, targeted
from cairn_matcher.pipeline.banding import DEFAULT_THRESHOLDS, Thresholds
from cairn_matcher.pipeline.sweep import SweepResult, describe_failure, sweep
from cairn_matcher.pipeline.worker_plan import (
    Mode,
    RetryBook,
    SweepGate,
    Throttle,
    sweep_completed_work,
)
from cairn_matcher.scoring import DEFAULT_WEIGHTS, Weights

log = logging.getLogger("cairn_matcher.worker")

# How often a sweep stamps progress (at most). The node calls the check "behind" after five quiet
# minutes (crates/cairn-node/src/duplicate_check.rs STALLED_AFTER_SECS); stamping about every 30 s
# while pairs are being scored keeps a healthy sweep far inside that, at the cost of one tiny
# UPDATE + commit per 30 s, not one per pair. Only a SUCCESSFULLY scored pair stamps (ruling R15,
# review N3): a pair whose propose() raised is not progress.
PROGRESS_EVERY_S = 30.0


@dataclass(frozen=True)
class Settings:
    """The worker's knobs; the design page's "R4 — as built" and "#725 — as fixed" notes explain
    the defaults."""

    # The per-chart check keeps blocks up to DEFAULT_TARGETED_CAP (1000) members; a bulk sweep
    # keeps only up to sweep_block_size (100). Skipped blocks are logged, never silently dropped.
    max_block_size: int = targeted.DEFAULT_TARGETED_CAP
    sweep_block_size: int = 100        # the sweep's own all-pairs cap, unchanged
    # Charts waiting above which one sweep beats checking each (ruling R11). Re-measured
    # 2026-10-05 after #725 fixed the per-chart range blocking (Apple M3 Max 128 GB,
    # PostgreSQL 18.1, eval/measure_check.py): break-even ~330 charts at 2 000 records (sweep
    # 42.7 s / per-chart p50 129 ms) and ~202 at 10 000 (sweep 153.5 s / p50 761 ms). 250 sits near
    # the geometric mean of the two, so the worst wrong choice stays near 1.3x either way: at
    # 2 000 records 251 charts are swept (42.7 s) where checking each would take ~32 s; at 10 000,
    # 250 charts are checked singly (~190 s) where one sweep takes ~154 s. Before #725 the
    # break-even was ~15-83 and this was 30. The break-even still falls as the population grows:
    # the per-chart check grew ~6x for a 5x population, the sweep only ~3.6x (its cap keeps pair
    # growth sublinear). Two caveats: break-even divides by the p50, while N checks cost N x the
    # MEAN, and the distribution is right-skewed (p95 ~2x p50), so the true break-even is somewhat
    # lower; and the sweep's wall time varies run to run (it measured 14-18 % slower than R4's run,
    # in assessment -- its blocking SQL is ~5x faster since #725, 7.65 -> 1.43 s at 10 000).
    # Re-measure on the Pi (#728). Operators override with `cairn-matcher watch --bulk-threshold`.
    bulk_threshold: int = 250
    # Charts fetched per queue read. 1 = re-read the queue after EVERY chart, so a change that
    # arrives while a chart is being checked is checked next, ahead of older waiting changes.
    # A larger batch would make it wait behind the whole batch (~0.8 s a chart at 10 000
    # records on the development machine since #725; it was ~9 s). The re-read is cheap (one
    # indexed GROUP BY over the waiting notices) next to a check that takes most of a second; a
    # backlog big enough to make it costly is swept first.
    batch: int = 1
    retry_after_s: float = 300.0
    poll_s: float = 60.0
    pace_ms: int = 0
    thresholds: Thresholds = DEFAULT_THRESHOLDS
    weights: Weights = DEFAULT_WEIGHTS
    config: ComparatorConfig = DEFAULT_CONFIG


@dataclass(frozen=True)
class ChartResult:
    patient: str
    proposed: int
    retracted: int
    skipped_blocks: list = field(default_factory=list)


def check_chart(conn, patient: str, settings: Settings) -> ChartResult:
    """Check one chart and clear exactly the notices it read; COMMITS.

    1. Capture the chart's notice ids FIRST (queue_db.notice_ids): a bigserial is assigned at
       INSERT, not commit, so a slow transaction's lower-id notice can commit mid-check; deleting
       `id <= max` would remove a change this check never saw. Only the captured ids are deleted.
    2. Read (pairs, skip rule, stale pending proposals, aliases/trust), then assess each pair.
       The read transaction is ENDED (rollback) after the prep and after every assess call, so
       no ACCESS SHARE lock or xmin pin is held across the (slow) assessments: the node's loader
       re-runs `ALTER TABLE ... ADD COLUMN IF NOT EXISTS` on every connect, which takes ACCESS
       EXCLUSIVE and would otherwise queue behind this worker, and every clinical write behind it.
    3. In one short final transaction: persist every outcome, delete the captured notices,
       stamp the drain time, commit. If anything raises, the caller rolls back: no proposal
       lands and the notices stay (a crash loses nothing).
    """
    from cairn_matcher.pipeline import db

    # ONE canonical id (lowercase, hyphenated) used for every step below: the pair helpers compare
    # ids as text, and a braced or unhyphenated id would make the chart miss its own side.
    me = str(uuid.UUID(str(patient)))
    ids = queue_db.notice_ids(conn, me)
    pairs, skipped = targeted.candidate_pairs_for(
        conn, me, max_block_size=settings.max_block_size)
    partners = judged.judged_partners(conn, me)
    pairs = judged.drop_judged(pairs, me, partners)
    # #210 per chart: a proposal still awaiting a human (AWAITING_HUMAN: 'pending' or auto_apply's
    # 'review' kick) involving this chart that blocking no longer produces
    # (a Doe identified since) is re-assessed, so a stale row is retracted rather than left.
    # Judged/linked pairs are skipped here too, or a since-linked pair would be re-upserted.
    generated = set(pairs)
    stale = judged.drop_judged(
        [p for p in queue_db.awaiting_pairs_involving(conn, me) if p not in generated],
        me, partners)
    todo = pairs + stale
    everyone = {pid for pair in todo for pid in pair}
    aliases = db.load_aliases_for(conn, everyone)
    trust = db.load_trust_for(conn, everyone)
    conn.rollback()
    verdicts = []
    for low, high in todo:
        verdicts.append(runner.assess(conn, low, high, thresholds=settings.thresholds,
                                      weights=settings.weights, config=settings.config,
                                      aliases=aliases, trust=trust))
        conn.rollback()
    proposed = retracted = 0
    for v in verdicts:
        wrote = runner.persist(conn, v)
        if v.band is not None:
            proposed += 1
        elif wrote:
            retracted += 1
    queue_db.clear_notices(conn, ids)
    queue_db.stamp_drained(conn)
    conn.commit()
    return ChartResult(me, proposed, retracted, skipped)


@dataclass(frozen=True)
class DrainReport:
    checked: int      # charts whose per-chart check committed
    failed: int       # charts whose check raised (held by the RetryBook, notices kept)
    swept: bool       # True when a bulk sweep ran first and completed
    sweep_failed: bool = False  # True when a bulk sweep raised; the round went per-chart (#727)


def run_bulk(conn, settings: Settings, clock=time.monotonic) -> SweepResult:
    """A backlog too big for per-chart checks: ONE sweep, then clear the notices read; COMMITS.

    The notice ids are captured BEFORE the sweep (and before judged_pairs), and exactly those
    ids are deleted afterwards. A notice committed while the sweep runs is not in the set, so it
    survives and gets a per-chart check (never `id <= watermark`: a bigserial is assigned at
    INSERT, not commit, so a lower id can commit late). Charts in a pair the sweep failed to
    score keep their notices (`keep`), so they still read "not yet checked". The sweep keeps its
    own all-pairs cap: a block it skips is reported in the result, as it always has been.

    Progress (rulings R13, R15, R17, review N3): the node reads the check as "behind" when a
    change has waited five minutes and the worker completed no work in that time (quiet time runs
    from the oldest waiting notice or the last completed work, whichever is later), and a sweep can
    run longer than that. So the worker stamps `last_drained_at` and commits when a pair has been
    SUCCESSFULLY scored and PROGRESS_EVERY_S has passed since the last stamp (a Throttle on
    `clock`; the first successful pair always stamps), and once more at the end unless every
    attempted pair failed (worker_plan.sweep_completed_work; a sweep with nothing to score is
    completed work). Only completed work is progress -- never the start of a sweep, its blocking
    phase, or a failed pair. Otherwise a sweep that fails every time (its blocking raises: the R8
    crash-loop; or every propose() raises: a missing grant, a schema mismatch) would refresh the
    stamp on each retry and the node would read "running" forever while nothing is checked. A
    long blocking phase therefore honestly reads "behind" once quiet time passes five minutes.
    sweep() calls back only after propose() has committed its own transaction, so the stamp's
    commit never holds a lock across a pair's work, and never commits anything of the sweep's
    own.
    """
    ids = queue_db.notice_ids(conn)
    skip = judged.judged_pairs(conn)
    conn.rollback()          # no read transaction (lock, xmin pin) held across the sweep
    throttle = Throttle(PROGRESS_EVERY_S)

    def progress() -> None:
        if throttle.due(clock()):
            queue_db.stamp_drained(conn)
            conn.commit()

    result = sweep(conn, max_block_size=settings.sweep_block_size,
                   thresholds=settings.thresholds, weights=settings.weights,
                   config=settings.config, skip_pairs=skip, on_progress=progress)
    keep = sorted({pid for e in result.errors for pid in e.pair})
    queue_db.clear_notices(conn, ids, keep)
    scored = (result.auto_candidate + result.review + result.below_threshold
              + result.reconciled)
    if sweep_completed_work(scored, len(result.errors)):
        queue_db.stamp_drained(conn)
    conn.commit()
    return result


def describe_skipped(blocks) -> str:
    """One log-ready phrase for a chart's oversized blocks (pure): "<pass> <value> size <n>; ...".

    Each block is (pass_name, blocking value, member count) as targeted.candidate_pairs_for
    returns it. The value is a non-discriminating one by definition (hundreds of charts share
    it), or, for the anchored age-window passes, the anchor chart's id.
    """
    return "; ".join(f"{pass_name} {value!r} size {size}" for pass_name, value, size in blocks)


def drain(conn, settings: Settings, book: RetryBook, clock=time.monotonic,
          sleep=time.sleep) -> DrainReport:
    """Drain the queue until nothing is left but held charts.

    Before EVERY step the backlog is re-counted and a SweepGate decides whether that step is a
    sweep (#729): one sweep when the backlog is over the threshold -- at the start of the round
    or because a bulk enqueue landed mid-round -- and otherwise per-chart checks, newest change
    first, skipping charts the RetryBook holds. The re-count is one indexed GROUP BY over the
    waiting notices, cheap beside a check that takes most of a second. A chart whose check
    raises is rolled back, logged and held; its notices stay. `clock`/`sleep` are injectable for
    tests. `check_chart` and `run_bulk` are looked up as module globals on purpose, so tests can
    substitute them.

    A SWEEP that raises is isolated the same way (#727). Per-pair errors are already contained
    inside the sweep; what escapes it is a failure of the blocking phase itself (the
    whole-population candidate SQL, the judged-pairs read), which is data-triggered and recurs on
    every attempt. Letting it propagate crash-looped the worker: `watch` reconnected (or the
    supervisor restarted it), the backlog was still over the threshold, and the same sweep failed
    the same way for ever while no chart was checked. So it is rolled back, logged WITH its
    traceback (the operator needs to know which statement and why), and the sweep is held for the
    backoff -- this round and the next ones drain chart by chart, where a poison chart is held on
    its own. If the rollback itself raises, the connection is gone: that propagates to `watch`'s
    reconnect WITHOUT holding the sweep, because a lost connection says nothing about the data.
    """
    swept = sweep_failed = False
    gate = SweepGate()
    first_waiting = None
    checked = failed = 0
    seen_failures: set[str] = set()        # per-chart failures already logged with a traceback
    while True:
        waiting = queue_db.charts_waiting(conn)
        conn.rollback()
        if first_waiting is None:
            first_waiting = waiting
        mode = gate.decide(waiting, settings.bulk_threshold, book.sweep_held(clock()))
        if mode is Mode.SWEEP:
            try:
                result = run_bulk(conn, settings, clock)
            except Exception as exc:  # noqa: BLE001 — a failed sweep must not stop the drain
                conn.rollback()
                book.sweep_failed(clock())
                sweep_failed = True
                log.warning("bulk sweep of %d waiting charts failed (sweep held %.0fs; checking "
                            "chart by chart instead): %s: %s", waiting, settings.retry_after_s,
                            type(exc).__name__, exc, exc_info=True)
            else:
                swept = True
                # The proposals are reported with and without those between two synthetic
                # charts (ADR-0115 decision 8): a loaded training cohort is built to contain
                # duplicates, and must not be read as duplicates among real patients.
                log.info("swept a backlog of %d charts: %d pairs, %d proposals (%d of them "
                         "between synthetic patients), %d errors, %d blocks skipped",
                         waiting, result.generated, result.auto_candidate + result.review,
                         result.synthetic_auto_candidate + result.synthetic_review,
                         len(result.errors), len(result.skipped_blocks))
                if result.errors:
                    # The count above is at INFO, among the routine lines (#765). Failed pairs
                    # are not routine: after a version bump re-queues every chart, one
                    # systematic error can fail them all. No "of N" here: `errors` also holds
                    # pairs from the sweep's reconciliation pass, which `generated` leaves out.
                    # run_bulk kept the notices of these pairs' charts, so a chart that was
                    # waiting is checked again; one that was not waits for its next change or
                    # the next sweep. The tracebacks are the sweep's (sweep.record_failure).
                    first = result.errors[0]
                    log.warning("%d pairs failed in the sweep (a chart of theirs that was "
                                "waiting keeps its notice); the first was %s / %s: %s",
                                len(result.errors), *first.pair, first.message)
        batch = queue_db.next_charts(conn, settings.batch, book.held(clock()))
        conn.rollback()
        if not batch:
            break
        for patient in batch:
            try:
                result = check_chart(conn, patient, settings)
                book.succeeded(patient)
                checked += 1
                if result.skipped_blocks:
                    # Checked, but not against the members of these blocks: say so.
                    log.warning("duplicate check for %s skipped %d block(s) over %d charts: %s",
                                patient, len(result.skipped_blocks), settings.max_block_size,
                                describe_skipped(result.skipped_blocks))
            except Exception as exc:  # noqa: BLE001 — one bad chart must not stop the drain
                conn.rollback()
                book.failed(patient, clock())
                failed += 1
                # Every failed chart gets its line; the traceback goes with the first chart to
                # fail in each distinct way this round (#765, sweep.describe_failure). The
                # message alone does not say which statement failed, but after a failed sweep
                # this loop walks the whole backlog, and one stack per chart would flood.
                message, new = describe_failure(exc, seen_failures)
                log.warning("duplicate check failed for %s (held %.0fs): %s",
                            patient, settings.retry_after_s, message, exc_info=new)
            if settings.pace_ms:
                sleep(settings.pace_ms / 1000)
    if first_waiting == 0:
        queue_db.stamp_drained(conn)       # an empty round still says "last ran HH:MM"
        conn.commit()
    return DrainReport(checked, failed, swept, sweep_failed)
