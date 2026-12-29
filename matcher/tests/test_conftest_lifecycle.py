# matcher/tests/test_conftest_lifecycle.py
"""Guards the integration-test connection lifecycle (issue #84 pt1).

The bug: `seed_patient` (and its siblings) COMMIT, but the pg_conn fixture only
TRUNCATEd projection tables at *setup*; teardown was `rollback()`, which cannot undo a
commit. So the LAST integration test's committed rows persisted in the test database and
any external consumer of the same DB (e.g. the eval harness) inherited dirty state.

The fix routes the fixture through `managed_pg_conn`, a context manager that truncates the
projection tables on EXIT as well, guaranteeing a clean database no matter what the test
committed. This test drives that context manager directly and asserts the guarantee.
"""

import pytest

from tests import conftest
from tests.conftest import _PROJECTION_TABLES, cairn_test_dsn, managed_pg_conn, seed_patient


def _row_counts(dsn):
    """Row counts for every projection table, read on a fresh independent connection."""
    import psycopg

    with psycopg.connect(dsn, autocommit=True) as conn, conn.cursor() as cur:
        counts = {}
        for table in _PROJECTION_TABLES:
            cur.execute(f"SELECT count(*) FROM {table}")
            counts[table] = cur.fetchone()[0]
    return counts


def test_managed_pg_conn_truncates_committed_rows_on_exit():
    """A committed row (what a leaking test leaves behind) must not survive teardown."""
    dsn = cairn_test_dsn()
    if not dsn:
        pytest.skip("CAIRN_TEST_PG not set — skipping DB-gated integration test")

    # Commit a projection row inside the managed connection, exactly as a real
    # integration test does via seed_patient's trailing conn.commit().
    with managed_pg_conn(dsn) as conn:
        seed_patient(conn, "11111111-1111-1111-1111-111111111111", names=[("Leaky", 0)])

    # A fresh connection (not the managed one) must see zero rows in every projection
    # table: the managed connection truncated them on exit.
    assert _row_counts(dsn) == dict.fromkeys(_PROJECTION_TABLES, 0)


def test_managed_pg_conn_starts_with_no_stray_patient_chart_row():
    """#732: a `patient_chart` row another suite left on the shared `cairn_test` is gone on entry.

    The Rust DB suites share this database and seed `patient_chart` (the chart projection,
    db/002). The matcher reads it: `queue_db.ensure_version` queues EVERY chart it lists, so a
    stray row leaks into any test that counts what was queued. Entry truncation must cover it.
    """
    dsn = cairn_test_dsn()
    if not dsn:
        pytest.skip("CAIRN_TEST_PG not set — skipping DB-gated integration test")
    # Imported only past the skip: CI's pure job runs this file without psycopg installed.
    import psycopg

    with managed_pg_conn(dsn):
        pass  # applies the schema, so the table exists before the stray row is written
    # Committed on an independent connection, exactly as another suite would leave it.
    with psycopg.connect(dsn, autocommit=True) as other:
        other.execute(
            "INSERT INTO patient_chart (patient_id) VALUES (%s) ON CONFLICT DO NOTHING",
            ("22222222-2222-2222-2222-222222222222",),
        )
        # The stray row really landed, so the check below cannot pass for want of it.
        assert other.execute("SELECT count(*) FROM patient_chart").fetchone()[0] >= 1
    with managed_pg_conn(dsn) as conn, conn.cursor() as cur:
        cur.execute("SELECT count(*) FROM patient_chart")
        assert cur.fetchone()[0] == 0


class _FakeConn:
    """Minimal stand-in for a psycopg connection: records that close() ran."""

    def __init__(self):
        self.closed = False

    def close(self):
        self.closed = True


def test_exit_truncation_error_does_not_mask_the_test_failure(monkeypatch):
    """A cleanup error on exit must NEVER replace the body's own exception (issue #84 pt1).

    A generator context manager re-raises whatever its finally block raises, so an
    un-swallowed exit truncation error (e.g. the test crashed the connection) would surface
    INSTEAD of the real assertion failure. This drives that exact race — DB-independent, so
    it also guards the contract in the pure `uv run pytest` run — and asserts the body's
    sentinel propagates while the connection is still closed.
    """
    fake = _FakeConn()

    # Stub the DB touchpoints so no real cluster (and no psycopg install) is needed: a fake
    # `psycopg` module whose connect() yields the fake connection, schema application a
    # no-op, and truncation that succeeds on entry but blows up on exit. Injecting psycopg
    # via sys.modules (rather than monkeypatching the real one) keeps this test runnable in
    # the pure `uv run pytest` suite, where psycopg is not installed (pipeline extra only).
    import sys
    import types

    monkeypatch.setitem(
        sys.modules, "psycopg", types.SimpleNamespace(connect=lambda *a, **k: fake)
    )
    monkeypatch.setattr(conftest, "_apply_schema", lambda conn: None)
    calls = {"n": 0}

    def _flaky_truncate(conn):
        calls["n"] += 1
        if calls["n"] >= 2:  # entry succeeds; the exit (teardown) call raises
            raise RuntimeError("cleanup blew up")

    monkeypatch.setattr(conftest, "_truncate_projections", _flaky_truncate)

    class _Sentinel(Exception):
        pass

    # The body raises _Sentinel; the exit truncation raises RuntimeError. The caller must
    # see _Sentinel (the real failure), not the swallowed cleanup RuntimeError.
    try:
        with pytest.raises(_Sentinel):
            with managed_pg_conn("dummy-dsn"):
                raise _Sentinel
    finally:
        assert fake.closed, "the connection must still be closed even when exit truncation fails"


def test_apply_schema_commits_after_every_file():
    """#1074 — one schema file is one transaction, as in the product loader.

    A table GRANT rewrites that table's `pg_class` row without locking the table. If a later
    statement IN THE SAME TRANSACTION then locks the table, the replay can deadlock with
    autovacuum (`40P01`). `replay_grants_come_last.rs` checks that order file by file, which is
    only sound while no transaction spans two files — and 17 files carry no `COMMIT;` of their
    own. So this loader commits after each one.

    DB-independent: a fake connection records the calls.
    """
    calls = []

    class _Cursor:
        def __enter__(self):
            return self

        def __exit__(self, *exc):
            return False

        def execute(self, sql):
            calls.append("file")

    class _Conn:
        def cursor(self):
            return _Cursor()

        def commit(self):
            calls.append("commit")

    conftest._apply_schema(_Conn())

    assert len(conftest._SCHEMA_FILES) > 90, "the schema files were not found"
    assert calls == ["file", "commit"] * len(conftest._SCHEMA_FILES)


def test_dsn_is_read_per_call_not_at_import(monkeypatch):
    """#79 — the DSN must be read from the environment on every call, not once at import.

    The old shape was a module-level `CAIRN_TEST_PG = os.environ.get(...)`, evaluated once
    when pytest first imported conftest. That is invisible to any IN-PROCESS change to the
    environment, which is what monkeypatch does here — and what a test or a pytest hook that
    wants to steer the gating would do. Externally-set env (a CI step, a wrapper script's
    export) was never affected either way; see `cairn_test_dsn`'s docstring for why.

    DB-independent: it never opens a connection.
    """
    monkeypatch.setenv("CAIRN_TEST_PG", "host=example-set-after-import")
    assert conftest.cairn_test_dsn() == "host=example-set-after-import"

    # And the unset case still reads as "no database" rather than an empty string, since
    # the fixture's skip decision is a truthiness test on this value.
    monkeypatch.delenv("CAIRN_TEST_PG", raising=False)
    assert conftest.cairn_test_dsn() is None


def test_schema_file_list_tracks_the_db_directory():
    """#212 — the schema list is DERIVED from db/*.sql, never a hand copy.

    The previous hand-written list silently stalled at 025 while the loader grew to
    038. Pin the derivation's intent: it is non-empty, sorted, includes the NEWEST
    migration on disk (the same "tracks disk" property the #188 fs-derived guards pin
    on the Rust side), and still excludes the spike-only surrogate projection.
    """
    from tests import conftest

    on_disk = sorted(
        p.stem for p in conftest._DB_DIR.glob("[0-9][0-9][0-9]_*.sql")
    )
    assert on_disk, "db/*.sql not found — _DB_DIR is wrong"
    newest = on_disk[-1]
    assert newest in conftest._SCHEMA_FILES, (
        f"the newest migration {newest} must be loaded; the list has gone stale"
    )
    assert conftest._SCHEMA_FILES == sorted(conftest._SCHEMA_FILES)
    assert "008_surrogate_projection" not in conftest._SCHEMA_FILES, (
        "spike-only file must stay excluded (db.rs does not load it either)"
    )
