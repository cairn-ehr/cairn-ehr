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


def test_charts_failing_the_same_way_share_one_traceback_and_a_new_cause_gets_its_own(
        monkeypatch, caplog):
    # After a failed sweep the drain goes chart by chart over the whole backlog. A missing grant
    # then fails every chart with the same message: each still gets its own WARNING line, but a
    # traceback per chart would be thousands of copies of one stack.
    _queue(monkeypatch, ["chart-a", "chart-b", "chart-c"], waiting=3)

    def check(conn, patient, settings):
        if patient == "chart-c":
            raise KeyError("a different failure")
        raise RuntimeError("permission denied for table match_proposal")

    monkeypatch.setattr(worker, "check_chart", check)
    with caplog.at_level(logging.WARNING, logger=LOGGER):
        report = _drain()
    assert report.failed == 3
    records = [r for r in caplog.records if "duplicate check failed" in r.getMessage()]
    assert [r.getMessage().split()[4] for r in records] == ["chart-a", "chart-b", "chart-c"]
    assert [bool(r.exc_info) for r in records] == [True, False, True]


class _Unprintable(Exception):
    """An exception whose own text cannot be built (a broken __str__ in some library)."""

    def __str__(self):
        raise ValueError("no text for you")


def test_an_error_whose_text_cannot_be_built_is_still_one_held_chart_not_a_dead_drain(
        monkeypatch, caplog):
    # "One bad chart must not stop the drain" has to hold even when describing the failure
    # fails: building the text raises here, and that must not escape the handler.
    waiting = ["chart-a", "chart-b"]
    _queue(monkeypatch, waiting, waiting=2)

    def check(conn, patient, settings):
        if patient == "chart-a":
            raise _Unprintable()
        waiting.remove(patient)             # a checked chart's notice is cleared: it leaves
        return worker.ChartResult(patient, proposed=0, retracted=0)

    monkeypatch.setattr(worker, "check_chart", check)
    with caplog.at_level(logging.WARNING, logger=LOGGER):
        report = _drain()
    assert (report.checked, report.failed) == (1, 1)                # chart-b was still checked
    [record] = [r for r in caplog.records if "duplicate check failed" in r.getMessage()]
    assert "chart-a" in record.getMessage() and "_Unprintable" in record.getMessage()


def test_a_sweep_that_lost_pairs_says_so_at_warning_not_only_as_a_count_at_info(monkeypatch,
                                                                                caplog):
    _queue(monkeypatch, [], waiting=10)
    errors = [SweepError(("chart-a", "chart-b"), "RuntimeError: permission denied"),
              SweepError(("chart-a", "chart-c"), "RuntimeError: permission denied")]
    # generated=0 on purpose: a pair that fails in the sweep's reconciliation pass is in `errors`
    # but not in `generated`, so the line must not read "2 of 0".
    monkeypatch.setattr(worker, "run_bulk", lambda conn, settings, clock: SweepResult(
        generated=0, auto_candidate=0, review=0, below_threshold=0, errors=errors))
    with caplog.at_level(logging.INFO, logger=LOGGER):
        report = _drain(Settings(bulk_threshold=3))
    assert report.swept
    [warning] = [r for r in caplog.records if r.levelno == logging.WARNING]
    text = warning.getMessage()
    assert text.startswith("2 pairs failed in the sweep"), text     # how many, with no false total
    assert "chart-a" in text and "chart-b" in text, text            # the first failing pair ...
    assert "RuntimeError: permission denied" in text, text          # ... and why


def test_a_clean_sweep_logs_no_warning(monkeypatch, caplog):
    _queue(monkeypatch, [], waiting=10)
    monkeypatch.setattr(worker, "run_bulk", lambda conn, settings, clock: SweepResult(
        generated=3, auto_candidate=0, review=1, below_threshold=2))
    with caplog.at_level(logging.INFO, logger=LOGGER):
        _drain(Settings(bulk_threshold=3))
    assert [r for r in caplog.records if r.levelno >= logging.WARNING] == []


def test_a_sweep_logs_each_distinct_failure_once_with_a_traceback_and_records_every_pair(caplog):
    # One traceback per distinct failure, not one per pair: a missing grant fails every pair the
    # same way, and thousands of identical tracebacks would bury the line that says so. A
    # DIFFERENT failure in the same sweep is logged too — it is not hidden behind the first.
    errors, seen = [], set()
    with caplog.at_level(logging.WARNING, logger=LOGGER):
        sweep.record_failure(errors, seen, ("chart-a", "chart-b"), _raised("boom"))
        sweep.record_failure(errors, seen, ("chart-a", "chart-c"), _raised("boom"))
        sweep.record_failure(errors, seen, ("chart-a", "chart-d"), _raised("something else"))
    assert errors == [SweepError(("chart-a", "chart-b"), "RuntimeError: boom"),
                      SweepError(("chart-a", "chart-c"), "RuntimeError: boom"),
                      SweepError(("chart-a", "chart-d"), "RuntimeError: something else")]
    first, other = caplog.records                                   # two lines, not three
    assert "chart-a" in first.getMessage() and "chart-b" in first.getMessage()
    assert "RuntimeError: boom" in first.getMessage()
    assert "chart-d" in other.getMessage() and "something else" in other.getMessage()
    for record in (first, other):
        assert record.exc_info and record.exc_info[0] is RuntimeError
        assert record.exc_info[2] is not None, "the traceback itself, not just the exception"


def test_describe_failure_names_the_error_and_says_whether_it_is_new():
    seen = set()
    assert sweep.describe_failure(_raised("boom"), seen) == ("RuntimeError: boom", True)
    assert sweep.describe_failure(_raised("boom"), seen) == ("RuntimeError: boom", False)
    # Same words from a different exception type are a different failure.
    assert sweep.describe_failure(ValueError("boom"), seen) == ("ValueError: boom", True)
