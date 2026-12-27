#!/usr/bin/env bash
# scripts/cargo-test-no-db.sh [cargo test arguments] — a quick `cargo test` with no database.
#
# WHY IT EXISTS: without a database, `cargo test` fails unless CAIRN_ALLOW_DB_SKIP=1 is set
# (#450). A headless techdebt-loop worker cannot set it: allowlist rules match the start of a
# command, so `CAIRN_ALLOW_DB_SKIP=1 cargo test …` is denied (it cost a cycle on #961). Run it
# from the repo root; name the window's separate workspace with --manifest-path:
#
#     scripts/cargo-test-no-db.sh --manifest-path cairn-gui/Cargo.toml -p cairn-gui-tauri NAME
#
# NOT A GATE. Every DB-gated test skips here and still prints `ok`. The gate is
# scripts/run-db-gated-tests.sh.
set -euo pipefail

echo "== no database: DB-gated tests SKIP and still print ok, so this run is not the gate" >&2

# The connection strings are dropped so an exported one cannot send this run to a database
# another gate is using.
exec env -u CAIRN_TEST_PG -u CAIRN_TEST_PG2 -u CAIRN_TEST_PG3 CAIRN_ALLOW_DB_SKIP=1 \
    cargo test "$@"
