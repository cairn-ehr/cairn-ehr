#!/usr/bin/env bash
# scripts/run-db-gated-tests.sh — the DB-substrate slice of the local gate,
# with the connection environment BAKED IN.
#
# WHY THIS EXISTS (2026-07-31, first techdebt-loop run): headless worker
# sessions run under a permission allowlist whose rules are PREFIX matches on
# the command string. A leading env-var assignment defeats every rule —
# `PGHOST=… bash scripts/run-db-sql-tests.sh` and `CAIRN_TEST_PG=… cargo test`
# both start with `VAR=value`, match nothing, and stop the whole run with a
# permission denial. Baking the env into a script gives the gate a single
# allowlistable shape: `scripts/run-db-gated-tests.sh`.
#
# WHAT IT RUNS, in order (first failure exits non-zero):
#   1. the SQL mirrors under db/tests/ via scripts/run-db-sql-tests.sh
#      (throwaway database; see that script's header), then
#   2. the FULL workspace `cargo test` with CAIRN_TEST_PG/PG2/PG3 exported so
#      the DB-gated suites actually run — they self-skip when the env is
#      unset, so a plain `cargo test` is a strict SUBSET of this run, then
#   3. `cargo test -p cairn-gui-live -p cairn-gui-tauri` in the cairn-gui tree,
#      which the root workspace `exclude`s and step 2 therefore never reaches.
#      See the block above that step for why only those two crates.
#
# Since #450 that subset is no longer SILENT: a `cargo test` without the three
# variables fails `db_gate_actually_ran`, naming what is missing, rather than
# skipping and printing `ok`. Running it without a database is still fine — it
# just has to be declared, with CAIRN_ALLOW_DB_SKIP=1. This script never sets
# that: it exists precisely to run the tier the opt-out waives.
#
# The CLUSTER is resolved by scripts/pg-target.sh rather than assumed. This script used to
# default to `PGPORT:-5532`, which is true of exactly one machine in the world and silently
# wrong everywhere else; the resolver discovers a running cluster meeting the schema's
# PostgreSQL floor, refuses one below it, and refuses to guess when several qualify. Name a
# cluster with PGPORT to skip discovery, or set the full CAIRN_TEST_PG* strings yourself and
# they are honored untouched: the SQL mirrors then run on the cluster CAIRN_TEST_PG names, and
# a PGHOST/PGPORT that contradicts it is refused (#862). The role defaults to the current
# user; databases cairn_test/2/3 — docs/HANDOVER.md "Test env".
set -euo pipefail

cd "$(dirname "$0")/.."   # repo root, same convention as the sibling scripts

# Closed surface: no arguments. The allowlist rule ends in a wildcard, so an
# argument passthrough here would silently widen what a worker can run.
if [ "$#" -ne 0 ]; then
    echo "run-db-gated-tests.sh takes no arguments (env is baked in; override via PGHOST/PGPORT/PGUSER or CAIRN_TEST_PG*)" >&2
    exit 2
fi

# Every run is logged in full. A caller that is not a terminal (a headless techdebt-loop
# worker, whose tool output is truncated) sees only the lines that locate a failure, plus
# the log's path to read the rest from: a worker whose failing line was cut off tried to
# redirect the run into a log itself, was denied, and the loop stopped (2026-12-12, #538).
LOG="target/run-db-gated-tests.log"
mkdir -p target
if [ -t 1 ]; then
    exec > >(tee "$LOG") 2>&1
else
    exec > >(tee "$LOG" | grep --line-buffered -E \
        '^== |test result:|panicked at|^error|^failures:|^---- |FAILED') 2>&1
fi
LOGGER=$!
# Close our end and wait for tee/grep to drain, or the last lines (the failure) can be lost.
trap 'echo "== full log: $PWD/$LOG"; exec >&- 2>&-; wait "$LOGGER"' EXIT

# Only discover when the caller has not named a cluster in CAIRN_TEST_PG: if they have, that
# string is the target for the SQL mirrors too, so both halves of the gate test one cluster
# (#862), including a rig discovery cannot see (a remote cluster, a tunnel).
if [ -n "${CAIRN_TEST_PG:-}" ]; then
    # shellcheck source=scripts/pg-target.sh
    . scripts/pg-target.sh
    PG_TARGET="$(pg_target_from_conninfo "$CAIRN_TEST_PG" "${PGHOST:-}" "${PGPORT:-}")" || exit 1
else
    PG_TARGET="$(scripts/pg-target.sh)" || exit 1
fi
read -r PGHOST PGPORT <<<"$PG_TARGET"
export PGHOST PGPORT
PG_ROLE="${PGUSER:-${USER:-$(id -un)}}"
export CAIRN_TEST_PG="${CAIRN_TEST_PG:-host=$PGHOST port=$PGPORT user=$PG_ROLE dbname=cairn_test}"
export CAIRN_TEST_PG2="${CAIRN_TEST_PG2:-host=$PGHOST port=$PGPORT user=$PG_ROLE dbname=cairn_test2}"
export CAIRN_TEST_PG3="${CAIRN_TEST_PG3:-host=$PGHOST port=$PGPORT user=$PG_ROLE dbname=cairn_test3}"

# Exporting PGHOST/PGPORT above means the child takes the explicit-wins branch and probes
# only the cluster already chosen here, rather than repeating discovery — and it prints the
# target itself, so this script does not echo the same line twice.
scripts/run-db-sql-tests.sh

echo "== cargo test --workspace against ${CAIRN_TEST_PG}"
cargo test --workspace

# The cairn-gui tree is a SEPARATE cargo workspace (the root one `exclude`s it, so wry/tao
# never enter cairn-node's dependency tree — ADR-0021 / §9.5), so the run above has never
# covered a line of it. Two crates there are not pure: `cairn-gui-live` drives the funnel's
# §5.3/§5.8 ports against this same database, and `cairn-gui-tauri` walks the window's
# commands against it (#905 — those ran nowhere until this step and CI's `test` job named
# them). Running them here keeps the local sanctioned gate asking what CI's `test` job asks.
#
# Those two crates rather than the whole GUI workspace on purpose — the rest of that tree
# needs no database, and the `gui` CI job covers it. Each crate's `db_gate_ran` fails closed
# if CAIRN_TEST_PG went missing, so a silent skip is not available.
echo "== cargo test -p cairn-gui-live -p cairn-gui-tauri against ${CAIRN_TEST_PG}"
cargo test --manifest-path cairn-gui/Cargo.toml -p cairn-gui-live -p cairn-gui-tauri
