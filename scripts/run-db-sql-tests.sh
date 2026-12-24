#!/usr/bin/env bash
# scripts/run-db-sql-tests.sh — run the SQL mirrors under db/tests/ (issue #212).
#
# WHY: db/tests/*.sql previously executed NOWHERE — not in CI, not via cargo test —
# so the SQL mirrors of Rust-side guards could drift silently (exactly how the
# twin-registry row-count drifted in #182, caught only by luck in #183). This script
# is the single entry point CI and a local rig share: same load, same order, same
# failure semantics (first failing file exits non-zero via ON_ERROR_STOP).
#
# The tests run against a THROWAWAY database (re-created on every run), never the
# cairn_test* databases the Rust/matcher suites share:
#   * several test files insert residue as the table owner by design;
#   * db/tests/008_surrogate_test.sql needs db/008_surrogate_projection.sql, a
#     spike-only migration the product loaders deliberately skip (issue #67) — it
#     may exist here precisely because this database is disposable.
#
# Connection: resolved by scripts/pg-target.sh, which discovers a running cluster meeting
# the schema's PostgreSQL floor and REFUSES one below it. Setting PGPORT names a cluster
# explicitly and it is used (still floor-checked); leaving it unset lets the resolver find
# one, and refuse rather than guess if several qualify. The role must be allowed to CREATE
# DATABASE and CREATE EXTENSION cairn_pgx (CI uses the cluster superuser; so does a local
# rig).
#
# ⚠️ WHY THE RESOLVER EXISTS, IN ONE SENTENCE: this script used to connect through the plain
# libpq defaults, which on a multi-cluster machine is whichever server the default socket
# happens to reach — on 2026-09-07 that was a PostgreSQL 16 instance, and the run failed 22
# migrations deep on a missing `max(bytea)` instead of saying "that server is too old".
#
# Usage:
#   scripts/run-db-sql-tests.sh [dbname]            # resolver picks the cluster
#   PGPORT=5532 scripts/run-db-sql-tests.sh [dbname] # or name one
#   dbname defaults to cairn_sqltest, and must be a plain name (letters, digits, underscores).
#   A database of that name that already exists is dropped only if it carries the marker this
#   script stamps on its own (#411); otherwise the run refuses and says how to remove a
#   leftover by hand.

set -euo pipefail

cd "$(dirname "$0")/.."   # repo root: db/ paths below are relative to it

DBNAME="${1:-cairn_sqltest}"

# A plain name only: letters, digits and underscores, at most 63 of them. The marker check
# further down is only as good as the name it is given, and two kinds of name defeat it:
#   * psql reads a `-d` value containing `=` (or a postgresql:// URI) as a CONNECTION STRING,
#     while dropdb and createdb take it as a name. `dbname=prod` would be probed and created
#     under that literal name, and then stamped and loaded into `prod`.
#   * PostgreSQL keeps 63 bytes of a name and silently shortens a longer one. The run would
#     then be about the database with that 63-byte prefix, which nobody named.
if ! [[ $DBNAME =~ ^[A-Za-z0-9_]{1,63}$ ]]; then
    echo "refusing database name '${DBNAME}': use letters, digits and underscores only, at" >&2
    echo "most 63 characters. PostgreSQL shortens a longer name, and psql reads some other" >&2
    echo "characters as a connection string, so this script could end up dropping or" >&2
    echo "writing a database other than the one named." >&2
    exit 2
fi

# The database is DROPPED and recreated below — refuse the names the Rust and
# matcher suites share (cairn_test, cairn_test2, …) so a mistyped argument cannot
# nuke a standing rig.
case "$DBNAME" in
    cairn_test*)
        echo "refusing to run against '${DBNAME}': cairn_test* databases belong to the" >&2
        echo "Rust/matcher suites and this script DROPS its target. Use the default" >&2
        echo "(cairn_sqltest) or another throwaway name." >&2
        exit 2
        ;;
esac

# Resolve and floor-check the target BEFORE anything is created. A too-old or ambiguous
# cluster must be refused here, not discovered from a confusing failure once a database
# exists on it — and `pg-target.sh` prints the diagnosis, so this only has to relay the
# exit status.
PG_TARGET="$(scripts/pg-target.sh)" || exit 1
read -r PGHOST PGPORT <<<"$PG_TARGET"
export PGHOST PGPORT
# Name the server and role too, so the log shows the target even when the run succeeds.
echo "== using PostgreSQL at ${PGHOST}:${PGPORT} ($(psql -d postgres -X -tAc \
    "select 'PostgreSQL ' || current_setting('server_version') || ', role ' || current_user"))"

# Check the cluster carries cairn_pgx at the version these migrations need, BEFORE anything
# is dropped (#373). Without this, a cluster lacking it failed at CREATE EXTENSION with an
# error about the extension rather than about which server was reached. Sourcing
# pg-target.sh only defines its functions; it probes nothing.
# shellcheck source=pg-target.sh
. scripts/pg-target.sh
PGX_AVAILABLE="$(psql -d postgres -X -tAc \
    "select default_version from pg_available_extensions where name = 'cairn_pgx'")"
pg_target_pgx_verdict "$PGX_AVAILABLE" \
    "$(pg_target_pgx_required extensions/cairn_pgx/cairn_pgx.control)" \
    "${PGHOST}:${PGPORT}" || exit 1

# Drop only a database this script may destroy (#411): one that is absent, or one carrying the
# #169 marker it stamps below. The `cairn_test*` refusal above is a deny-list of names; without
# this, any OTHER database that happened to be called "$DBNAME" on the cluster reached was
# dropped unasked. If either probe fails the answer stays empty, and the verdict refuses.
#
# The name reaches SQL as a psql variable, so it is quoted by psql rather than pasted in. That
# needs stdin: psql does not substitute variables in a `-c` command.
DB_EXISTS="$(psql -d postgres -X -tA -v dbname="$DBNAME" \
    <<<"select count(*) from pg_database where datname = :'dbname'")" || DB_EXISTS=""
DB_MARKED=""
if [ "$DB_EXISTS" = "1" ]; then
    DB_MARKED="$(psql -d "$DBNAME" -X -tAc \
        "select to_regclass('public.cairn_scratch_database') is not null")" || DB_MARKED=""
fi
pg_target_drop_verdict "$DB_EXISTS" "$DB_MARKED" "$DBNAME" "${PGHOST}:${PGPORT}" || exit 1

echo "== recreating throwaway database ${DBNAME}"
dropdb --if-exists "$DBNAME"
createdb "$DBNAME"

# Mark the database disposable. Every mirror opens with db/tests/_scratch_database_guard.sql,
# which refuses to run unless this marker exists (issue #169) — an allow-list, so a mirror
# pointed at a shared rig database or, far worse, at a real node refuses by default rather than
# committing its fixtures there. The marker is the ONLY thing that makes a database eligible, and
# stamping it is trustworthy HERE because the two lines above just dropped and recreated this exact
# database — the marker states a fact this script itself made true, rather than one a caller
# asserted. (The database is recreated at the START of each run, so one is left standing in between;
# the mirrors' residue is why it is never reused without that recreate.)
#
# Stamped FIRST, before the extension or any migration: the next run drops this database only if
# it finds the marker (#411), so a run that fails later must not leave it unmarked.
psql -d "$DBNAME" -v ON_ERROR_STOP=1 -q \
    -c "CREATE TABLE IF NOT EXISTS cairn_scratch_database ();" \
    -c "COMMENT ON TABLE cairn_scratch_database IS 'db/tests mirrors may run here; see db/tests/_scratch_database_guard.sql';"

psql -d "$DBNAME" -v ON_ERROR_STOP=1 -q -c "CREATE EXTENSION cairn_pgx;"

# Load EVERY migration in numeric order — including the spike-only 008 (see header).
# The db/*.sql prefixes are zero-padded, so lexicographic glob order IS numeric order.
echo "== loading db/*.sql"
for f in db/[0-9]*.sql; do
    psql -d "$DBNAME" -v ON_ERROR_STOP=1 -q -f "$f"
done

# Run the mirrors in numeric order. ON_ERROR_STOP makes psql exit non-zero on the
# first failed statement, and set -e stops the loop there — first failure is THE
# failure, with psql's error naming the file and line.
status=0
for t in db/tests/[0-9]*.sql; do
    echo "== ${t}"
    if ! psql -d "$DBNAME" -v ON_ERROR_STOP=1 -q -f "$t"; then
        echo "FAILED: ${t}" >&2
        status=1
        break
    fi
done

if [ "$status" -eq 0 ]; then
    echo "== all db/tests/*.sql passed"
fi
exit "$status"
