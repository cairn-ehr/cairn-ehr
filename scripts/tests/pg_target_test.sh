#!/bin/bash
# Tests for scripts/pg-target.sh — the PostgreSQL target resolver and schema-floor guard.
#
# WHY THIS FILE EXISTS. The failure it guards happened, on 2026-09-07, and it cost a wrong
# diagnosis that reached a pull-request body. `scripts/run-db-sql-tests.sh` connected through
# the plain libpq defaults, which on that machine reached a LEGACY PostgreSQL 16 cluster
# rather than the PG18 rig. Nothing checked the server version, so the run failed 22
# migrations deep — first on a stale extension, then, once that was updated, on
# `max(bytea)`, an aggregate PostgreSQL only gained in 17. Neither error mentions the
# actual problem, which is that the server is below the floor `db/001_envelope.sql` states.
#
# The decision half is PURE — it is handed candidate lines and returns a verdict — so every
# case below runs with no PostgreSQL of any kind. That is deliberate: a guard whose tests
# need the very substrate it is guarding cannot be trusted to fail correctly when that
# substrate is wrong, which is exactly the situation it exists for.
#
# Run: bash scripts/tests/pg_target_test.sh
set -u

TESTS_RUN=0
TESTS_FAILED=0
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

# Source the resolver for its pure functions. The script guards its own entry point with
# `BASH_SOURCE[0] = $0`, so sourcing it defines the functions WITHOUT probing anything.
# shellcheck source=/dev/null
. "$SCRIPT_DIR/../pg-target.sh"

t_ok() {
  TESTS_RUN=$((TESTS_RUN + 1))
  echo "ok   - $1"
}

t_fail() {
  TESTS_RUN=$((TESTS_RUN + 1))
  TESTS_FAILED=$((TESTS_FAILED + 1))
  echo "FAIL - $1"
}

t_assert_eq() {
  if [ "$2" = "$3" ]; then t_ok "$1"; else t_fail "$1: expected [$2] got [$3]"; fi
}

t_assert_contains() {
  case "$3" in
    *"$2"*) t_ok "$1" ;;
    *) t_fail "$1: [$2] not found in [$3]" ;;
  esac
}

# Case-insensitive, for assertions about a WORD an operator must see rather than about the
# typography of a section heading — `UNREACHABLE` and `unreachable` both satisfy the intent,
# and pinning the casing makes the test fail on a purely cosmetic edit.
t_assert_contains_ci() {
  local hay lower
  hay="$(printf '%s' "$3" | tr '[:upper:]' '[:lower:]')"
  lower="$(printf '%s' "$2" | tr '[:upper:]' '[:lower:]')"
  case "$hay" in
    *"$lower"*) t_ok "$1" ;;
    *) t_fail "$1: [$2] not found (case-insensitively) in [$3]" ;;
  esac
}

# decide CANDIDATES... — run pg_target_decide over newline-separated `host port version`
# triples, capturing stdout, stderr and status separately. Each candidate's version is a
# `server_version_num` (160013, 180001, …) or the literal `unreachable`.
decide() {
  DECIDE_OUT=""
  DECIDE_ERR=""
  DECIDE_STATUS=0
  local errfile
  errfile="$(mktemp)"
  DECIDE_OUT="$(printf '%s\n' "$@" | pg_target_decide 2>"$errfile")" || DECIDE_STATUS=$?
  DECIDE_ERR="$(cat "$errfile")"
  rm -f "$errfile"
}

# ---------------------------------------------------------------------------
# The happy path, and the anti-vacuity floor for every refusal below.
# ---------------------------------------------------------------------------

decide "127.0.0.1 5532 180001"
t_assert_eq "one qualifying candidate is chosen" "127.0.0.1 5532" "$DECIDE_OUT"
t_assert_eq "and it exits 0" "0" "$DECIDE_STATUS"

# `>=`, not `>`. A cluster running exactly the floor major is the SUPPORTED case, and an
# off-by-one here would refuse the very version the project targets.
decide "127.0.0.1 5532 ${CAIRN_PG_FLOOR_MAJOR}0000"
t_assert_eq "exactly the floor major is accepted" "127.0.0.1 5532" "$DECIDE_OUT"

# ---------------------------------------------------------------------------
# The defect this guard was written for: a below-floor server must be REFUSED, and the
# refusal must name the version rather than letting a migration fail obscurely later.
# ---------------------------------------------------------------------------

decide "127.0.0.1 5432 160013"
t_assert_eq "a below-floor server is refused" "1" "$DECIDE_STATUS"
t_assert_contains "the refusal names the version found" "16" "$DECIDE_ERR"
t_assert_contains "and the floor it fell short of" "$CAIRN_PG_FLOOR_MAJOR" "$DECIDE_ERR"
t_assert_contains "and the port, so the operator knows WHICH cluster" "5432" "$DECIDE_ERR"
t_assert_eq "and prints no connection on stdout" "" "$DECIDE_OUT"

# ---------------------------------------------------------------------------
# Ambiguity is a refusal, never a silent pick. Two qualifying clusters is a question only
# the operator can answer, and guessing is how this script would drop a database on the
# wrong one — the same instinct as the rest of this codebase: never auto-resolve a clash.
# ---------------------------------------------------------------------------

decide "127.0.0.1 5532 180001" "127.0.0.1 5544 180004"
t_assert_eq "two qualifying candidates refuse rather than guess" "1" "$DECIDE_STATUS"
t_assert_contains "naming the first" "5532" "$DECIDE_ERR"
t_assert_contains "and the second" "5544" "$DECIDE_ERR"
t_assert_contains "and the way to decide it" "PGPORT" "$DECIDE_ERR"

# ---------------------------------------------------------------------------
# Unreachable is NOT the same verdict as too-old, and this project treats a wrong remedy
# to an operator as a defect in its own right. "Start your server" and "your server is too
# old" are opposite instructions.
# ---------------------------------------------------------------------------

decide "127.0.0.1 5432 unreachable"
t_assert_eq "an unreachable candidate refuses" "1" "$DECIDE_STATUS"
t_assert_contains_ci "and says so in those terms" "unreachable" "$DECIDE_ERR"

# A too-old server alongside an unreachable one must still report BOTH, so the operator is
# not sent to fix the wrong one first.
decide "127.0.0.1 5432 160013" "127.0.0.1 5599 unreachable"
t_assert_contains "a mixed rejection names the too-old one" "5432" "$DECIDE_ERR"
t_assert_contains "and the unreachable one" "5599" "$DECIDE_ERR"

# ---------------------------------------------------------------------------
# No candidates at all — the empty-input case, which must not read as success.
# ---------------------------------------------------------------------------

DECIDE_STATUS=0
DECIDE_OUT="$(printf '' | pg_target_decide 2>/dev/null)" || DECIDE_STATUS=$?
t_assert_eq "no candidates refuses" "1" "$DECIDE_STATUS"
t_assert_eq "and prints nothing" "" "$DECIDE_OUT"

# ---------------------------------------------------------------------------
# A qualifying candidate beside a rejected one is still chosen — the rejection list must
# not poison an otherwise-unambiguous answer.
# ---------------------------------------------------------------------------

decide "127.0.0.1 5432 160013" "127.0.0.1 5532 180001"
t_assert_eq "one qualifying beside one too-old is chosen" "127.0.0.1 5532" "$DECIDE_OUT"
t_assert_eq "and exits 0" "0" "$DECIDE_STATUS"

# ---------------------------------------------------------------------------
# LINE SELECTION — which `ps` lines are postmasters at all. Pure, and tested against the
# real shapes because the first version got it wrong in a way no parser test could catch:
# it required a space before `-D`, which is absent whenever `-D` is the FIRST argument —
# exactly how Postgres.app launches. The result was that discovery matched nothing, fell
# through to its libpq default, and probed the WRONG cluster while looking like it had
# searched. A guard that silently searches nothing is worse than no guard.
# ---------------------------------------------------------------------------

PS_SAMPLE="$(cat <<'PSEOF'
/Applications/Postgres.app/Contents/MacOS/Postgres
/Applications/Postgres.app/Contents/MacOS/PostgresMenuHelper.app/Contents/MacOS/PostgresMenuHelper
/Applications/Postgres 2.app/Contents/Versions/18/bin/postgres -D /Users/h/Library/Application Support/Postgres/var-18 -p 5532 -c shared_preload_libraries=x
/Applications/Postgres.app/Contents/Versions/16/bin/postgres -D /Users/h/Library/Application Support/Postgres/var-16 -p 5432 -c shared_preload_libraries=x
/usr/lib/postgresql/18/bin/postgres -D /var/lib/postgresql/18/main -c config_file=/etc/postgresql/18/main/postgresql.conf
postgres: io worker 0
postgres: checkpointer
postgres: background writer
grep -E postgres -D something
PSEOF
)"

SELECTED="$(printf '%s\n' "$PS_SAMPLE" | pg_target_postmaster_lines)"

t_assert_eq "three real postmasters are selected" "3" "$(printf '%s\n' "$SELECTED" | grep -c . )"
t_assert_contains "the macOS PG18 postmaster, whose -D is its FIRST argument" "var-18" "$SELECTED"
t_assert_contains "the macOS PG16 postmaster" "var-16" "$SELECTED"
t_assert_contains "the Debian-style postmaster" "/var/lib/postgresql/18/main" "$SELECTED"

# The noise must be excluded, and each of these is a shape actually present on the rig.
for noise in "MenuHelper" "io worker" "checkpointer" "background writer"; do
  case "$SELECTED" in
    *"$noise"*) t_fail "worker/GUI noise must not be taken for a postmaster: $noise" ;;
    *) t_ok "excluded: $noise" ;;
  esac
done

# End to end through the parsers, since selection feeding the wrong line into a correct
# parser is still a wrong answer.
PORTS="$(printf '%s\n' "$SELECTED" | while IFS= read -r l; do pg_target_port_from_args "$l"; done | sort -u | tr '\n' ' ')"
t_assert_eq "the selected lines yield exactly the ports they carry" "5432 5532 " "$PORTS"

# ---------------------------------------------------------------------------
# COMMAND-LINE PARSING, and the bug that made it a separate function. Discovery reads the
# process table; on the maintainer's Mac the postmasters run out of
# `/Users/…/Library/Application Support/Postgres/var-18` — a path WITH SPACES — and the
# first version of this took `-D` up to the first space, produced
# `/Users/hherb/Library/Application`, found no `postmaster.pid` there and silently dropped
# the only cluster that qualified. Silently: the PG18 rig was running the whole time and the
# resolver reported that no PG18 cluster existed, which is precisely the class of wrong
# answer this whole script was written to stop giving.
# ---------------------------------------------------------------------------

PGA="/Applications/Postgres 2.app/Contents/Versions/18/bin/postgres -D /Users/h/Library/Application Support/Postgres/var-18 -p 5532 -c shared_preload_libraries=x"
t_assert_eq "an explicit -p is read straight off the command line" \
    "5532" "$(pg_target_port_from_args "$PGA")"

# The -p form is preferred because it needs no filesystem access at all, but it is not
# universal (Debian/Ubuntu packaging puts the port in a config file), so the datadir path
# stays available for the postmaster.pid fallback — WITH its spaces intact.
t_assert_eq "the datadir survives spaces in the path" \
    "/Users/h/Library/Application Support/Postgres/var-18" \
    "$(pg_target_datadir_from_args "$PGA")"

NOPORT="/usr/lib/postgresql/18/bin/postgres -D /var/lib/postgresql/18/main -c config_file=/etc/postgresql/18/main/postgresql.conf"
t_assert_eq "no -p yields no port, rather than a wrong one" "" "$(pg_target_port_from_args "$NOPORT")"
t_assert_eq "and the datadir is still recovered for the pid-file fallback" \
    "/var/lib/postgresql/18/main" "$(pg_target_datadir_from_args "$NOPORT")"

# A datadir at the very end of the line, with no trailing flags to stop at.
TRAILING="/usr/lib/postgresql/18/bin/postgres -D /var/lib/postgresql/18/main"
t_assert_eq "a trailing datadir is not truncated" \
    "/var/lib/postgresql/18/main" "$(pg_target_datadir_from_args "$TRAILING")"

# `-p` must not match a longer flag that merely starts with p — a real hazard given
# postmasters carry `-c` settings whose values contain almost anything.
CONFUSABLE="/usr/lib/postgresql/18/bin/postgres -D /var/lib/pg -c port_hint=9999 -p 5544"
t_assert_eq "a -c value that looks like a port is not mistaken for one" \
    "5544" "$(pg_target_port_from_args "$CONFUSABLE")"

# ---------------------------------------------------------------------------
# THE FLOOR HAS TWO HOMES AND THIS BINDS THEM. `db/001_envelope.sql` is the source of
# truth for the schema's PostgreSQL floor; this script repeats the number because a shell
# script cannot read a SQL comment reliably. A repeated constant that nothing checks is
# how the twin-registry counts drifted (#182), so it is checked.
# ---------------------------------------------------------------------------

ENVELOPE_FLOOR="$(grep -oE 'PostgreSQL >= [0-9]+' "$REPO_ROOT/db/001_envelope.sql" | head -1 | grep -oE '[0-9]+$')"
t_assert_eq "db/001 states a floor this test could read" "1" "$([ -n "$ENVELOPE_FLOOR" ] && echo 1 || echo 0)"
t_assert_eq "and pg-target.sh agrees with it" "$ENVELOPE_FLOOR" "$CAIRN_PG_FLOOR_MAJOR"

# ---------------------------------------------------------------------------
# Candidate parsing: duplicates collapse. Discovery can legitimately find the same cluster
# twice (a running postmaster AND the libpq default pointing at it), and reporting that as
# "ambiguous" would refuse a perfectly unambiguous rig.
# ---------------------------------------------------------------------------

decide "127.0.0.1 5532 180001" "127.0.0.1 5532 180001"
t_assert_eq "the same cluster found twice is not ambiguous" "127.0.0.1 5532" "$DECIDE_OUT"
t_assert_eq "and exits 0" "0" "$DECIDE_STATUS"

# ---------------------------------------------------------------------------
# THE EXTENSION CHECK (#373). A PG18 cluster is necessary, not sufficient: the mirrors also
# need `cairn_pgx` at the version the migrations are written against. Without this check a
# cluster carrying no build, or a stale one, failed at `CREATE EXTENSION` (or many
# migrations later, on a missing function) with an error about the EXTENSION — and the
# operator went to debug the extension when the real cause was which server they reached.
# ---------------------------------------------------------------------------

# pgx AVAILABLE REQUIRED — run pg_target_pgx_verdict, capturing stderr and status.
pgx() {
  PGX_ERR=""
  PGX_STATUS=0
  local errfile
  errfile="$(mktemp)"
  pg_target_pgx_verdict "$1" "$2" "127.0.0.1:5532" 2>"$errfile" || PGX_STATUS=$?
  PGX_ERR="$(cat "$errfile")"
  rm -f "$errfile"
}

pgx "0.4.0" "0.4.0"
t_assert_eq "the exact required cairn_pgx is accepted" "0" "$PGX_STATUS"
t_assert_eq "and says nothing" "" "$PGX_ERR"

# A newer build (another branch's) still carries everything the migrations call.
pgx "0.5.0" "0.4.0"
t_assert_eq "a newer cairn_pgx is accepted" "0" "$PGX_STATUS"

# Components compare as NUMBERS: a string compare would call 0.10.0 older than 0.9.0.
pgx "0.10.0" "0.9.0"
t_assert_eq "0.10.0 is newer than 0.9.0, not older" "0" "$PGX_STATUS"
pgx "0.9.0" "0.10.0"
t_assert_eq "and 0.9.0 is below 0.10.0" "1" "$PGX_STATUS"

pgx "0.3.0" "0.4.0"
t_assert_eq "a stale cairn_pgx is refused" "1" "$PGX_STATUS"
t_assert_contains "naming the version found" "0.3.0" "$PGX_ERR"
t_assert_contains "and the version required" "0.4.0" "$PGX_ERR"
t_assert_contains "and WHICH cluster carries it" "127.0.0.1:5532" "$PGX_ERR"
t_assert_contains "and pointing at the probable cause, the target" "PGPORT" "$PGX_ERR"

pgx "" "0.4.0"
t_assert_eq "a cluster with no cairn_pgx at all is refused" "1" "$PGX_STATUS"
t_assert_contains_ci "and says it is not installed" "not installed" "$PGX_ERR"
t_assert_contains "naming the cluster" "127.0.0.1:5532" "$PGX_ERR"

# A version this check cannot read is a refusal, never a silent pass.
pgx "0.4.0-dev" "0.4.0"
t_assert_eq "an unparseable version is refused, not passed" "1" "$PGX_STATUS"

# The required version comes from the repo's own control file, so it cannot drift from the
# build. Bound here to the REAL file: a reader that silently returned nothing would make
# every check above meaningless.
REQUIRED_PGX="$(pg_target_pgx_required "$REPO_ROOT/extensions/cairn_pgx/cairn_pgx.control")"
CONTROL_PGX="$(grep -E '^default_version' "$REPO_ROOT/extensions/cairn_pgx/cairn_pgx.control" | grep -oE '[0-9]+(\.[0-9]+)*')"
t_assert_eq "the control file states a version this test could read" "1" "$([ -n "$CONTROL_PGX" ] && echo 1 || echo 0)"
t_assert_eq "and pg_target_pgx_required reads the same one" "$CONTROL_PGX" "$REQUIRED_PGX"

# ---------------------------------------------------------------------------
# THE DROP CHECK (#411). `run-db-sql-tests.sh` DROPS its target database. The #169 marker
# was checked only by the mirrors, which run after the drop, so a database that merely had
# the target's name on the cluster the run reached was destroyed without being asked about.
# The runner now drops only a database that is absent or carries the marker.
# ---------------------------------------------------------------------------

# drop_verdict EXISTS MARKED — run pg_target_drop_verdict, capturing stderr and status.
# EXISTS is the count of databases with the target's name; MARKED is `t` when it carries
# the marker. Either is empty when its probe could not answer.
drop_verdict() {
  DROP_ERR=""
  DROP_STATUS=0
  local errfile
  errfile="$(mktemp)"
  pg_target_drop_verdict "$1" "$2" "cairn_sqltest" "127.0.0.1:5532" 2>"$errfile" || DROP_STATUS=$?
  DROP_ERR="$(cat "$errfile")"
  rm -f "$errfile"
}

# The two allowed cases, and the anti-vacuity floor for the refusals below.
drop_verdict "0" ""
t_assert_eq "no database of that name: nothing to drop, go ahead" "0" "$DROP_STATUS"
t_assert_eq "and says nothing" "" "$DROP_ERR"

drop_verdict "1" "t"
t_assert_eq "a marked database may be dropped" "0" "$DROP_STATUS"
t_assert_eq "and says nothing" "" "$DROP_ERR"

# The defect: an existing database without the marker.
drop_verdict "1" "f"
t_assert_eq "an unmarked database is refused" "1" "$DROP_STATUS"
t_assert_contains "naming the database" "cairn_sqltest" "$DROP_ERR"
t_assert_contains "and WHICH cluster it is on" "127.0.0.1:5532" "$DROP_ERR"
t_assert_contains "and the marker it lacks" "cairn_scratch_database" "$DROP_ERR"
t_assert_contains "and how to remove a leftover by hand" "dropdb" "$DROP_ERR"

# A probe that could not answer is a refusal, never a pass: this is an allow-list.
drop_verdict "1" ""
t_assert_eq "an unanswered marker probe is refused" "1" "$DROP_STATUS"
drop_verdict "" ""
t_assert_eq "an unanswered existence probe is refused" "1" "$DROP_STATUS"

# The verdict protects nothing unless the runner asks it BEFORE its drop, stops on a refusal,
# and has no second dropdb. Read from the runner itself, so moving either line fails here.
RUNNER="$REPO_ROOT/scripts/run-db-sql-tests.sh"
VERDICT_AT="$(grep -nE '^pg_target_drop_verdict .*\|\| exit 1$' "$RUNNER" | head -1 | cut -d: -f1)"
DROP_AT="$(grep -nE '^[[:space:]]*dropdb ' "$RUNNER" | head -1 | cut -d: -f1)"
t_assert_eq "the runner has exactly one dropdb" "1" "$(grep -cE '^[[:space:]]*dropdb ' "$RUNNER")"
t_assert_eq "and it calls the drop verdict, exiting on a refusal" "1" "$([ -n "$VERDICT_AT" ] && echo 1 || echo 0)"
t_assert_eq "above that dropdb" "1" \
    "$([ -n "$VERDICT_AT" ] && [ -n "$DROP_AT" ] && [ "$VERDICT_AT" -lt "$DROP_AT" ] && echo 1 || echo 0)"

# The marker must be stamped before the extension is created. A run that fails at the extension
# (a stale build does) would otherwise leave an unmarked database, and every later run would
# refuse it until someone dropped it by hand.
STAMP_AT="$(grep -n -- '-c "CREATE TABLE IF NOT EXISTS cairn_scratch_database' "$RUNNER" | head -1 | cut -d: -f1)"
EXTENSION_AT="$(grep -nE '^psql .*CREATE EXTENSION cairn_pgx' "$RUNNER" | head -1 | cut -d: -f1)"
t_assert_eq "the runner stamps the marker before it creates the extension" "1" \
    "$([ -n "$STAMP_AT" ] && [ -n "$EXTENSION_AT" ] && [ "$STAMP_AT" -lt "$EXTENSION_AT" ] && echo 1 || echo 0)"

# The probes are only as good as the NAME they are given. psql reads a `-d` value containing
# `=` as a connection string while dropdb and createdb take it as a name, so `dbname=prod`
# would probe one database and stamp the marker on another. And PostgreSQL silently shortens
# a name over 63 bytes, so the run would be about the database with that prefix, which nobody
# named. The runner refuses both before it reaches any server.
#
# runner_refuses NAME — run the real runner with NAME. PGPORT names a port nothing listens
# on, so if the refusal were missing the run would stop at the resolver (exit 1) and could
# not reach a real cluster from this test.
runner_refuses() {
  RUNNER_STATUS=0
  RUNNER_ERR="$(PGHOST=127.0.0.1 PGPORT=1 CAIRN_PG_PROBE_TIMEOUT=2 bash "$RUNNER" "$1" 2>&1 >/dev/null)" \
    || RUNNER_STATUS=$?
}

runner_refuses "dbname=prod"
t_assert_eq "a name psql would read as a connection string is refused" "2" "$RUNNER_STATUS"
t_assert_contains "naming it" "dbname=prod" "$RUNNER_ERR"

LONG_NAME="$(printf 'a%.0s' $(seq 1 64))"
runner_refuses "$LONG_NAME"
t_assert_eq "a name longer than PostgreSQL keeps is refused" "2" "$RUNNER_STATUS"

runner_refuses "postgresql://127.0.0.1/prod"
t_assert_eq "a connection URI is refused" "2" "$RUNNER_STATUS"

# Anti-vacuity: an ordinary name gets PAST the name check, and fails later at the resolver.
runner_refuses "cairn_sqltest"
t_assert_eq "an ordinary name is not refused by the name check" "1" "$RUNNER_STATUS"

# ---------------------------------------------------------------------------
# ONE GATE, ONE CLUSTER (#862). `run-db-gated-tests.sh` honors caller-supplied CAIRN_TEST_PG*
# strings for its Rust half, but its SQL half goes wherever PGHOST/PGPORT point. It used to
# default those to :5432 without looking at the strings. With PostgreSQL 16 on :5432 and the
# strings naming the PG18 rig on :5532, the gate stopped at "TOO OLD" before any test ran;
# with a PG18 on :5432 as well, the two halves would have tested two clusters and said `ok`.
# The SQL half's target now comes from CAIRN_TEST_PG itself.
# ---------------------------------------------------------------------------

# conninfo STRING [ENV_HOST [ENV_PORT]] — run pg_target_from_conninfo, capturing stdout,
# stderr and status. ENV_HOST/ENV_PORT are the caller's own PGHOST/PGPORT, empty when unset.
conninfo() {
  CONNINFO_OUT=""
  CONNINFO_ERR=""
  CONNINFO_STATUS=0
  local errfile
  errfile="$(mktemp)"
  CONNINFO_OUT="$(pg_target_from_conninfo "$1" "${2:-}" "${3:-}" 2>"$errfile")" || CONNINFO_STATUS=$?
  CONNINFO_ERR="$(cat "$errfile")"
  rm -f "$errfile"
}

# The issue's scenario: the strings name :5532 and PGPORT is unset.
conninfo "host=127.0.0.1 port=5532 user=u dbname=cairn_test"
t_assert_eq "the SQL half's target is read from the connection string" "127.0.0.1 5532" "$CONNINFO_OUT"
t_assert_eq "and it exits 0" "0" "$CONNINFO_STATUS"

# A string without port= reaches 5432 in the Rust driver, so the SQL half must go there too.
conninfo "host=db.example user=u dbname=cairn_test"
t_assert_eq "no port= means the driver's default, 5432" "db.example 5432" "$CONNINFO_OUT"

# Keys are matched whole: `sslhost=` and `application_name=host=…` are not the host.
conninfo "sslhost=wrong application_name=host=wrong host=127.0.0.1 port=5532"
t_assert_eq "a key that merely contains 'host=' is not the host" "127.0.0.1 5532" "$CONNINFO_OUT"

# A caller who names the cluster both ways, consistently, is not refused.
conninfo "host=127.0.0.1 port=5532 dbname=cairn_test" "127.0.0.1" "5532"
t_assert_eq "PGHOST/PGPORT that agree with the string are accepted" "127.0.0.1 5532" "$CONNINFO_OUT"
conninfo "host=127.0.0.1 port=5532 dbname=cairn_test" "" "5532"
t_assert_eq "and so is PGPORT alone" "127.0.0.1 5532" "$CONNINFO_OUT"

# Two explicit targets that disagree are a refusal, never a pick: whichever won, one half of
# the gate would run somewhere the caller did not expect.
conninfo "host=127.0.0.1 port=5532 dbname=cairn_test" "" "5432"
t_assert_eq "a PGPORT that contradicts the string is refused" "1" "$CONNINFO_STATUS"
t_assert_eq "and prints no target" "" "$CONNINFO_OUT"
t_assert_contains "naming the string's port" "5532" "$CONNINFO_ERR"
t_assert_contains "and the environment's" "5432" "$CONNINFO_ERR"
t_assert_contains "and the variable to fix" "PGPORT" "$CONNINFO_ERR"

conninfo "host=127.0.0.1 port=5532 dbname=cairn_test" "10.0.0.3" ""
t_assert_eq "a PGHOST that contradicts the string is refused" "1" "$CONNINFO_STATUS"
t_assert_contains "naming the variable to fix" "PGHOST" "$CONNINFO_ERR"

# A string this cannot read is a refusal, never a fall-back to a default cluster: that
# fall-back is the defect. The first five are forms libpq accepts. The last three are ones
# where the Rust driver would not connect to the single `host=` this would have printed:
# `hostaddr=` overrides it, and a repeated or comma-separated host is a list of several.
for unreadable in \
    "postgresql://u@127.0.0.1:5532/cairn_test" \
    "host='127.0.0.1' port=5532 dbname=cairn_test" \
    "host = 127.0.0.1 port = 5532" \
    "host=127.0.0.1 port='5532'" \
    "port=5532 dbname=cairn_test" \
    "host=127.0.0.1 hostaddr=10.0.0.3 port=5532" \
    "host=127.0.0.1 host=10.0.0.3 port=5532" \
    "host=127.0.0.1,10.0.0.3 port=5532"; do
  conninfo "$unreadable"
  t_assert_eq "unreadable is refused: $unreadable" "1" "$CONNINFO_STATUS"
  t_assert_eq "and prints no target" "" "$CONNINFO_OUT"
  t_assert_contains "and names the form it can read" "host=" "$CONNINFO_ERR"
done

# The function protects nothing unless the gate asks it and stops on a refusal, and has no
# default port left to fall back to. Read from the gate script itself, as the drop check is.
# Comment lines are left out of the second count: the header quotes the old default.
GATE="$REPO_ROOT/scripts/run-db-gated-tests.sh"
# shellcheck disable=SC2016 # the pattern is the gate's literal text, not an expansion
t_assert_eq "the gate takes its target from CAIRN_TEST_PG, exiting on a refusal" "1" \
    "$(grep -cE 'pg_target_from_conninfo "\$CAIRN_TEST_PG" .*\|\| exit 1$' "$GATE")"
t_assert_eq "and has no default port of its own" "0" \
    "$(grep -vE '^[[:space:]]*#' "$GATE" | grep -cE 'PG(HOST|PORT):-[0-9]')"

echo
echo "ran $TESTS_RUN, failed $TESTS_FAILED"
[ "$TESTS_FAILED" -eq 0 ]
