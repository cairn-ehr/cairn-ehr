"""Cross-language drift guard for the §5.4 placeholder name-use set (issue #124).

The matcher excludes placeholder (callsign) names from its feature space using
`cairn_matcher.placeholder_uses.PLACEHOLDER_NAME_USES`. That set is the Python MIRROR of the
Rust emitter `cairn-event::john_doe::CALLSIGN_USE`, and the two are coupled only by hand.

The drift is SAFETY-RELEVANT and asymmetric:
  - a use the Rust side EMITS that is MISSING from the Python set UNDER-excludes — those
    callsign names re-enter the feature space and two same-site/same-day John Does can
    block+score+auto-band into a FALSE MERGE (§5.2's "false merge >> false split"); whereas
  - an EXTRA member on the Python side only over-excludes (reduced recall — safe).

So the load-bearing invariant is: *every placeholder use Rust emits must be in the Python
set.* This test reads the Rust constant from source and asserts exactly that, so a rename or
addition on the Rust side that is not mirrored here fails CI instead of silently shipping a
false-merge hazard. The patient search's SQL mirror of the set (db/046, and the Rust ranker that
reads it) is pinned the same way at the foot of this file (issue #640). These are pure tests
(they read source files, no DB, no psycopg); each self-skips only when the source it reads is
absent (a standalone/vendored matcher checkout).
"""

import re
from pathlib import Path

import pytest

from cairn_matcher.placeholder_uses import (
    CALLSIGN_USE,
    PLACEHOLDER_NAME_USES,
    PLACEHOLDER_USES_PARAM,
)

# tests/ -> matcher/ -> repo root; the Rust emitter lives in the cairn-event crate.
_RUST_JOHN_DOE = (
    Path(__file__).resolve().parents[2] / "crates" / "cairn-event" / "src" / "john_doe.rs"
)
_CALLSIGN_USE_RE = re.compile(r'pub const CALLSIGN_USE:\s*&str\s*=\s*"([^"]*)"')


def _rust_callsign_use() -> str:
    """Extract the string literal of Rust's `pub const CALLSIGN_USE` from source."""
    if not _RUST_JOHN_DOE.is_file():
        pytest.skip(f"Rust source absent ({_RUST_JOHN_DOE}) — standalone matcher checkout")
    m = _CALLSIGN_USE_RE.search(_RUST_JOHN_DOE.read_text(encoding="utf-8"))
    assert m is not None, (
        f"could not find `pub const CALLSIGN_USE: &str = \"...\"` in {_RUST_JOHN_DOE}; "
        f"the constant was renamed or reshaped — update this guard and PLACEHOLDER_NAME_USES."
    )
    return m.group(1)


def test_rust_callsign_use_is_mirrored_in_the_python_placeholder_set():
    rust_value = _rust_callsign_use()
    assert rust_value in PLACEHOLDER_NAME_USES, (
        f"Rust emits CALLSIGN_USE={rust_value!r} but it is NOT in the Python "
        f"PLACEHOLDER_NAME_USES={set(PLACEHOLDER_NAME_USES)!r}. This UNDER-excludes callsigns "
        f"and risks a FALSE MERGE of two John Does — add {rust_value!r} to "
        f"cairn_matcher.placeholder_uses.PLACEHOLDER_NAME_USES."
    )


def test_python_callsign_use_constant_matches_the_rust_literal():
    # Pin the exact literal on both sides so a rename on EITHER side trips CI.
    assert CALLSIGN_USE == _rust_callsign_use()


def test_placeholder_uses_param_is_the_sorted_set():
    # The bound-array form psycopg passes to `use_key <> ALL(%s)` must stay derived from the set.
    assert PLACEHOLDER_USES_PARAM == sorted(PLACEHOLDER_NAME_USES)


# --- The SQL side: db/046's patient-search guards (issue #640) ------------------------------
#
# `cairn_search_candidates` excludes placeholder names from its PARTS source and its PREFIX arm,
# so one typed word ("unknown") cannot surface every John Doe chart on the node. Those guards
# read `cairn_placeholder_name_uses()`, the SQL mirror of this same set. A use added here but
# not there lets names carrying it fragment and prefix-match again — the hazard the guards
# exist to close, through the one door nothing else watched. So pin the SQL set to this one.

_DB_046 = Path(__file__).resolve().parents[2] / "db" / "046_patient_search.sql"
_SQL_USES_RE = re.compile(
    r"FUNCTION cairn_placeholder_name_uses\(\).*?ARRAY\[([^\]]*)\]", re.DOTALL
)
_SQL_GUARD = "use_key <> ALL (cairn_placeholder_name_uses())"
_RUST_SEARCH_RANK = (
    _DB_046.parents[1] / "crates" / "cairn-node" / "src" / "patient" / "search_rank.rs"
)


def _db_046_code() -> str:
    """db/046 with `--` comments stripped, so prose quoting the old literal cannot match."""
    if not _DB_046.is_file():
        pytest.skip(f"SQL source absent ({_DB_046}) — standalone matcher checkout")
    text = _DB_046.read_text(encoding="utf-8")
    return "\n".join(line.split("--", 1)[0] for line in text.splitlines())


def test_sql_placeholder_set_matches_the_python_set():
    m = _SQL_USES_RE.search(_db_046_code())
    assert m is not None, (
        f"could not find `cairn_placeholder_name_uses()` returning an ARRAY[...] in {_DB_046}; "
        f"it was renamed or reshaped — update this guard."
    )
    sql_uses = set(re.findall(r"'([^']*)'", m.group(1)))
    assert sql_uses == set(PLACEHOLDER_NAME_USES), (
        f"db/046 cairn_placeholder_name_uses()={sql_uses!r} has drifted from "
        f"PLACEHOLDER_NAME_USES={set(PLACEHOLDER_NAME_USES)!r} — mirror the change into the SQL."
    )


def test_db_046_guards_read_the_set_not_a_literal():
    code = _db_046_code()
    # A guard written as `use_key <> 'x'` would bypass the set pinned above.
    assert not re.search(r"use_key\s*<>\s*'", code), (
        f"db/046 compares use_key to a bare literal; write the guard as `{_SQL_GUARD}`."
    )
    # Both guards (parts source + prefix arm) read the set.
    assert code.count(_SQL_GUARD) == 2


def test_the_search_ranker_reads_the_set_not_a_literal():
    # The ranker sorts each candidate's names into "callsign" (matched only whole) and ordinary
    # (split into parts and prefixes), mirroring db/046's two guards. A literal there is a third
    # hand copy: a new placeholder use would be excluded by db/046 and still counted by the rank.
    if not _RUST_SEARCH_RANK.is_file():
        pytest.skip(f"Rust source absent ({_RUST_SEARCH_RANK}) — standalone matcher checkout")
    assert "use_key = ANY (cairn_placeholder_name_uses())" in _RUST_SEARCH_RANK.read_text(
        encoding="utf-8"
    ), f"{_RUST_SEARCH_RANK} no longer reads cairn_placeholder_name_uses() for `is_callsign`."
