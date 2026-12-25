"""#765 item 3: a worker failure is logged where an operator will see it, with its traceback.

Pure: the queue reads are substituted and the connection is a stand-in, so these run without a
database. They matter most right after a matcher version bump, which re-queues every chart and
puts most nodes on the bulk path — exactly when one systematic exception fails every pair.
"""

import logging

from cairn_matcher.pipeline import queue_db, sweep, worker
from cairn_matcher.pipeline.sweep import SweepError, SweepResult
from cairn_matcher.pipeline.worker import Settings, drain
from cairn_matcher.pipeline.worker_plan import RetryBook

LOGGER = "cairn_matcher.worker"


class _Conn:
    """Stands in for a psycopg connection: the drain itself only ends transactions on it."""

    def rollback(self):
        pass

    def commit(self):
        pass


def _queue(monkeypatch, charts, waiting):
    """Substitute the queue reads: `charts` wait (minus held ones); the backlog reads `waiting`."""
    monkeypatch.setattr(queue_db, "charts_waiting", lambda conn: waiting)
    monkeypatch.setattr(queue_db, "next_charts",
                        lambda conn, limit, held: [c for c in charts if c not in held][:limit])


def _drain(settings=None):
    return drain(_Conn(), settings or Settings(), RetryBook(300.0), clock=lambda: 0.0,
                 sleep=lambda s: None)


def _raised(message):
    """A RuntimeError that has really been raised, so it carries a traceback to log."""
    try:
        raise RuntimeError(message)
    except RuntimeError as exc:
        return exc


def test_a_failed_chart_check_is_logged_with_its_traceback(monkeypatch, caplog):
    _queue(monkeypatch, ["chart-a"], waiting=1)

    def poison(conn, patient, settings):
        raise RuntimeError("poison")

    monkeypatch.setattr(worker, "check_chart", poison)
    with caplog.at_level(logging.WARNING, logger=LOGGER):
        report = _drain()
    assert (report.checked, report.failed) == (0, 1)
    [record] = [r for r in caplog.records if "duplicate check failed" in r.getMessage()]
    assert "chart-a" in record.getMessage() and "RuntimeError: poison" in record.getMessage()
    assert record.exc_info and record.exc_info[0] is RuntimeError, "logged WITH its traceback"


def test_a_sweep_that_lost_pairs_says_so_at_warning_not_only_as_a_count_at_info(monkeypatch,
                                                                                caplog):
    _queue(monkeypatch, [], waiting=10)
    errors = [SweepError(("chart-a", "chart-b"), "RuntimeError: permission denied"),
              SweepError(("chart-a", "chart-c"), "RuntimeError: permission denied")]
    monkeypatch.setattr(worker, "run_bulk", lambda conn, settings, clock: SweepResult(
        generated=3, auto_candidate=0, review=1, below_threshold=0, errors=errors))
    with caplog.at_level(logging.INFO, logger=LOGGER):
        report = _drain(Settings(bulk_threshold=3))
    assert report.swept
    [warning] = [r for r in caplog.records if r.levelno == logging.WARNING]
    text = warning.getMessage()
    assert "2 of 3" in text, text                                   # how many, out of how many
    assert "chart-a" in text and "chart-b" in text, text            # the first failing pair ...
    assert "RuntimeError: permission denied" in text, text          # ... and why


def test_a_clean_sweep_logs_no_warning(monkeypatch, caplog):
    _queue(monkeypatch, [], waiting=10)
    monkeypatch.setattr(worker, "run_bulk", lambda conn, settings, clock: SweepResult(
        generated=3, auto_candidate=0, review=1, below_threshold=2))
    with caplog.at_level(logging.INFO, logger=LOGGER):
        _drain(Settings(bulk_threshold=3))
    assert [r for r in caplog.records if r.levelno >= logging.WARNING] == []


def test_a_sweep_logs_its_first_failed_pair_with_a_traceback_and_only_counts_the_rest(caplog):
    # One traceback per sweep, not one per pair: a missing grant fails every pair the same way,
    # and thousands of identical tracebacks would bury the line that says so.
    errors = []
    with caplog.at_level(logging.WARNING, logger=LOGGER):
        sweep.record_failure(errors, ("chart-a", "chart-b"), _raised("boom"))
        sweep.record_failure(errors, ("chart-a", "chart-c"), _raised("boom again"))
    assert errors == [SweepError(("chart-a", "chart-b"), "RuntimeError: boom"),
                      SweepError(("chart-a", "chart-c"), "RuntimeError: boom again")]
    [record] = caplog.records
    assert "chart-a" in record.getMessage() and "chart-b" in record.getMessage()
    assert record.exc_info and record.exc_info[0] is RuntimeError
    assert record.exc_info[2] is not None, "the traceback itself, not just the exception"
