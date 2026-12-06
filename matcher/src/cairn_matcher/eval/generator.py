"""Synthetic blocking-eval dataset generator (pure, stdlib-only).

Emits the eval dataset dict shape (see dataset.py) at volume: clean seed identities
plus one corrupted near-duplicate ("clone") per person. Ground truth is the entity
grouping, so no pair-labelling is needed. Deterministic given a seed.

This module is PURE: stdlib random/dataclasses/unicodedata only, no I/O, no psycopg.
The disk/CLI edge lives in generate.py (the dataset.py <-> loader.py split).
"""

import copy
import random
import re
import unicodedata
from collections.abc import Mapping
from dataclasses import dataclass

from cairn_matcher.placeholder_uses import PLACEHOLDER_NAME_USES


def _is_placeholder_name(n: Mapping) -> bool:
    """True iff this name record carries a placeholder `use` (a callsign), mirroring the SQL
    `use_key <> ALL(PLACEHOLDER_NAME_USES)` exclusion. Accepts either `use_key` (the db/012
    projection column) or `use` (the raw facet); a name with neither is a real name and never
    a placeholder. Compared lower-cased to match the folded `use_key`."""
    raw = n.get("use_key") or n.get("use")
    return raw is not None and str(raw).lower() in PLACEHOLDER_NAME_USES


def name_tokens(record: Mapping) -> set[str]:
    """NFC-normalised, lower-cased whitespace tokens across a record's NON-placeholder names.

    Mirrors the SQL 'name' blocking pass (lower(normalize(value, NFC) COLLATE pg_unicode_fast)
    split on whitespace) so this predicate agrees with what generate_candidate_pairs actually
    blocks on — including the NFC fold that lets NFD/NFC variants of a name co-block, and
    the §5.4 exclusion of placeholder-use (callsign) names (`use_key <> ALL(...)`). The
    placeholder set is imported from the shared `cairn_matcher.placeholder_uses` (the single
    source of truth), so this mirror can never drift from what `pipeline/blocking_sql.py` excludes.

    Today's generator emits no `use`/`use_key` field, so this is a no-op for the current
    synthetic data — but it keeps the "recoverable by blocking" guarantee honest the moment a
    dataset carries a callsign, instead of silently over-claiming recovery (issue #124).
    """
    tokens: set[str] = set()
    for n in record.get("names", ()):
        if _is_placeholder_name(n):
            continue
        # str.lower() is FULL Unicode case mapping (İ -> i + U+0307, word-final Σ -> ς), the
        # same rule pg_unicode_fast applies — so since #775 this mirror and the SQL agree
        # whatever the cluster's locale, where a libc-default lower() made them differ. They can
        # still differ on letters newer than this interpreter's Unicode tables (each side ships
        # its own tables: Python per interpreter version, Postgres per major version).
        tokens.update(unicodedata.normalize("NFC", str(n["value"])).lower().split())
    return tokens


def _first_initials(record: Mapping) -> set[str]:
    """First character of each of the record's name tokens -- the dob+first-initial mirror.

    Mirrors the SQL pass's `substring(token FROM 1 FOR 1)` over the same name_tokens (NFC,
    lower, placeholder-excluded). PostgreSQL substring is character-wise, so this takes the
    first code point of each already-NFC-lowercased token. Empty tokens are impossible
    (name_tokens drops them), so every returned initial is a real character.
    """
    return {token[0] for token in name_tokens(record)}


def _identifier_keys(record: Mapping) -> set[tuple[str, str]]:
    """(system, match_key) pairs excluding the 'unknown' sentinel — the identifier pass."""
    return {
        (i["system"], i["match_key"])
        for i in record.get("identifiers", ())
        if i["system"] != "unknown"
    }


# Mirrors of _RANGE_GROUPS_SQL's birth_window guards (pipeline/blocking_sql.py): a range value
# must be exactly '<yyyy>/<yyyy>' with min <= max; a point value contributes its FIRST
# 4-digit run. Kept as module constants so the two branches below can't drift apart.
#
# No '^'/'$' anchors here: matched with .fullmatch() below instead. Python's re '$'
# also matches immediately before a trailing '\n', but PostgreSQL's ARE '$' (as used
# in blocking_sql.py's `value ~ '^[0-9]{4}/[0-9]{4}$'`) matches only true end-of-string — so
# anchoring with '$' and using .match() would let "1980/1990\n" through here while the
# SQL excludes the row (an over-claim, the unsafe direction). .fullmatch() is the
# faithful mirror of POSIX end-of-string.
_YEAR_RANGE_RE = re.compile(r"([0-9]{4})/([0-9]{4})")
_FIRST_YEAR_RE = re.compile(r"[0-9]{4}")

# The §5.4 estimated-age precision label. ONE Python home for both the mirror sites
# (_birth_window's range branch, shares_blocking_key's exact-branch exclusion) and the
# emission site (corrupt_dob_estimate): a rename applied to the mirror but missed on the
# emission side would make the generator silently emit a precision the range pass
# ignores — degrading eval coverage without failing loudly.
_YEAR_RANGE_PRECISION = "year-range"


def _first_year(value: str) -> int | None:
    """FIRST 4-digit run of a dob value as an int, or None if there is no run.

    The Python home of the SQL's substring(value FROM '[0-9]{4}') extraction, shared by
    _birth_window's point branch (the recoverability side) and corrupt_dob_estimate's
    window emission (the corruption side) so the extraction rule can never drift between
    them — the drift canary pins the SQL text, not agreement among Python call sites.

    A run of 0000 is "year unknown", not a year: the SQL keys no year on it (#766), so None.
    """
    m = _FIRST_YEAR_RE.search(value)
    return None if m is None or m.group(0) == "0000" else int(m.group(0))


def _year_is_unknown(value: object) -> bool:
    """True when a dob value's first 4-digit run is 0000 ("year unknown") — the exact-dob
    arm's `substring(value FROM '[0-9]{4}') IS DISTINCT FROM '0000'` guard (#766)."""
    m = _FIRST_YEAR_RE.search(value) if isinstance(value, str) else None
    return m is not None and m.group(0) == "0000"


def _birth_window(record: Mapping) -> tuple[int, int, bool] | None:
    """(y_min, y_max, is_range) for one record's dob, or None — the birth_window CTE.

    Mirrors _RANGE_GROUPS_SQL exactly, in the safe direction: a malformed or inverted
    year-range value yields NO window (the SQL excludes the row), never a guess; a
    point value needs a 4-digit run (the SQL's `value ~ '[0-9]{4}'`) and contributes
    its first run as a degenerate [y, y] window. A year-range row can never enter the
    point branch (the SQL's IS DISTINCT FROM guard), so a range can't double-enter as
    a false point [min, min].
    """
    dob = record.get("dob")
    if not dob or not isinstance(dob.get("value"), str):
        return None
    value = dob["value"]
    if dob.get("precision") == _YEAR_RANGE_PRECISION:
        m = _YEAR_RANGE_RE.fullmatch(value)
        if not m:
            return None
        lo, hi = int(m.group(1)), int(m.group(2))
        if lo > hi:
            return None
        return (lo, hi, True)
    year = _first_year(value)
    if year is None:
        return None
    return (year, year, False)


def shares_blocking_key(a: Mapping, b: Mapping) -> bool:
    """True iff records a and b would co-occur in >=1 blocking pass.

    The symmetric keys (pipeline/blocking_sql.py _GROUPS_SQL): shared non-unknown identifier,
    equal exact-DOB value (excluding year-range rows, mirroring the SQL's
    IS DISTINCT FROM 'year-range' — two identical range strings must NOT fake an
    exact key the SQL never groups), or a shared name token. The 'name+year' and
    'name+monthday' passes are subsumed by the name-token check (each requires a shared
    token); like 'name+sex' below, they only rescue pairs the block-size cap would drop.

    The ANCHORED range passes (_RANGE_GROUPS_SQL): windows overlap AND at least one
    side is a real year-range (window_overlap requires a.is_range — two point DOBs
    merely sharing a year are never a range key). 'dob-range+sex' is a subset of
    'dob-range''s pair set (same overlap join, intersected with a shared sex), so
    recoverability needs only the plain overlap branch; like every branch here, the
    block-size cap is deliberately not modelled (evaluate_blocking reports skips).

    The 'dob+first-initial' pass (Task 3's SQL addition): a shared first initial AND a
    shared POINT birth-year, even with no shared full name token. 'name+sex' needs NO
    clause here — it is a subset of the shared-name-token check below in the uncapped
    model this mirror represents (exactly as 'name+year' is already subsumed above);
    its capped-only rescue is tested directly against the DB.
    """
    if _identifier_keys(a) & _identifier_keys(b):
        return True
    da, db_ = a.get("dob"), b.get("dob")
    if (
        da
        and db_
        and da.get("precision") != _YEAR_RANGE_PRECISION
        and db_.get("precision") != _YEAR_RANGE_PRECISION
        and da.get("value") is not None
        and da.get("value") == db_.get("value")
        and not _year_is_unknown(da["value"])
    ):
        return True
    wa, wb = _birth_window(a), _birth_window(b)
    if wa and wb and (wa[2] or wb[2]) and wb[0] <= wa[1] and wa[0] <= wb[1]:
        return True
    # dob+first-initial: a shared first initial AND a shared POINT birth-year, even with no
    # shared full name token. Reuses wa/wb (_birth_window, computed above); the point branch
    # is is_range False with y_min == y_max, so `not wa[2]` selects a point year and wa[0]
    # is that year. A year-range dob — which has no point year — thus never satisfies this,
    # faithful to the SQL's birth_year CTE (year-range excluded). name+sex needs NO clause
    # here: it is a subset of the shared-name-token check below in the uncapped model this
    # mirror represents (exactly as name+year is subsumed), and its capped-only rescue is
    # tested directly against the DB.
    if (
        wa and wb and not wa[2] and not wb[2] and wa[0] == wb[0]
        and (_first_initials(a) & _first_initials(b))
    ):
        return True
    return bool(name_tokens(a) & name_tokens(b))


def _clone(record):
    """A deep copy so an operator can never mutate its input (pure discipline)."""
    return copy.deepcopy(dict(record))


def corrupt_dob_format(record, rng):
    """Re-express the same birth-year in a different exact form: day-first restring
    ("1990-05-12" -> "12/05/1990") or precision downgrade to year-only ("1990").

    Exact-DOB blocking then MISSES the pair while name+year still CATCHES it. No-op if
    the record has no ISO 'YYYY-MM-DD' dob value (safe degrade).
    """
    out = _clone(record)
    dob = out.get("dob")
    if not dob or not isinstance(dob.get("value"), str):
        return out
    parts = dob["value"].split("-")
    if len(parts) != 3:
        return out  # not full ISO -> leave it
    y, m, d = parts
    if rng.random() < 0.5:
        dob["value"] = f"{d}/{m}/{y}"          # day-first re-import; year still present
    else:
        dob["value"] = y                        # precision downgrade
        dob["precision"] = "year"
    return out


def _perturb_digit(text, rng):
    """Transpose two adjacent digits, or bump one digit by 1 (mod 10). Pure given rng."""
    positions = [i for i, c in enumerate(text) if c.isdigit()]
    if not positions:
        return text
    chars = list(text)
    adj = [i for i in positions if i + 1 in positions]
    if adj and rng.random() < 0.5:
        i = rng.choice(adj)
        chars[i], chars[i + 1] = chars[i + 1], chars[i]
    else:
        i = rng.choice(positions)
        chars[i] = str((int(chars[i]) + 1) % 10)
    return "".join(chars)


def corrupt_dob_typo(record, rng):
    """Fat-finger the DOB: transpose or bump a digit. May change the birth-year (then the
    pair honestly degrades off name+year; another key must carry it). No-op if no dob."""
    out = _clone(record)
    dob = out.get("dob")
    if not dob or not isinstance(dob.get("value"), str):
        return out
    dob["value"] = _perturb_digit(dob["value"], rng)
    return out


def _strip_diacritics(text):
    """NFD-decompose and drop combining marks: 'Jón' -> 'Jon'. Culture-neutral."""
    return "".join(c for c in unicodedata.normalize("NFD", text)
                   if not unicodedata.combining(c))


def corrupt_name(record, rng):
    """Corrupt ONE of the record's names: strip diacritics, transpose two letters, or drop
    a token (when the name has >1 token). Breaks the exact shared-name-token block for the
    affected token. No-op if the record has no names."""
    out = _clone(record)
    names = out.get("names", [])
    if not names:
        return out
    idx = rng.randrange(len(names))
    value = str(names[idx]["value"])
    mode = rng.choice(("diacritic", "transpose", "drop"))
    if mode == "diacritic":
        value = _strip_diacritics(value)
    elif mode == "transpose" and len(value) >= 2:
        i = rng.randrange(len(value) - 1)
        chars = list(value)
        chars[i], chars[i + 1] = chars[i + 1], chars[i]
        value = "".join(chars)
    else:
        # drop a token when the name has >1 token; a single-token (mononym) name is
        # left unchanged this round
        tokens = value.split()
        if len(tokens) > 1:
            del tokens[rng.randrange(len(tokens))]
            value = " ".join(tokens)
    names[idx] = {**names[idx], "value": value}
    return out


def corrupt_identifier(record, rng):
    """Drop the shared identifier, or mistype its match_key/value. Identifier blocking then
    misses; the pair must fall through to DOB/name. No-op if the record has no identifiers."""
    out = _clone(record)
    ids = out.get("identifiers", [])
    if not ids:
        return out
    idx = rng.randrange(len(ids))
    if rng.random() < 0.5:
        del ids[idx]                            # drop it entirely
    else:
        mistyped = _perturb_digit(str(ids[idx]["match_key"]), rng)
        ids[idx] = {**ids[idx], "match_key": mistyped, "value": mistyped}
    return out


def corrupt_dob_estimate(record, rng):
    """Rewrite the clone as a §5.4 estimated-age registration of the same person.

    The dob becomes an inclusive birth-year window CONTAINING the current value's
    first 4-digit run (an honest interval, never a false-precise midpoint —
    principle 4; tol 2..5 gives the 5–11-year widths slice B's evidence produces),
    at provenance 30 (clinician-observed). Sex moves to the OBSERVED facet: a
    clinician observes apparent sex but cannot know the birth fact (slice B), so
    sex_at_birth is dropped and administrative_sex carries the seed's value when
    present (a correct observation) or a random draw when the seed recorded none.
    Runs LAST in _OPERATORS: an estimated-age record supersedes format/typo dob
    corruption wholesale; a typo'd year windows around the typo (honest corruption —
    the window may or may not still overlap the seed's). No-op without a 4-digit
    run, or when the window would leave the '<yyyy>/<yyyy>' shape at either 4-digit
    boundary (safe degrade, like every operator — never a malformed range).
    """
    out = _clone(record)
    dob = out.get("dob")
    if not dob or not isinstance(dob.get("value"), str):
        return out
    year = _first_year(dob["value"])
    if year is None:
        return out
    tol = rng.randint(2, 5)
    if year - tol < 0 or year + tol > 9999:
        return out  # window not expressible as '<yyyy>/<yyyy>' — no-op, not "-004/0006"
    out["dob"] = {
        "value": f"{year - tol:04d}/{year + tol:04d}",
        "precision": _YEAR_RANGE_PRECISION,
        "provenance_rank": 30,
    }
    sab = out.pop("sex_at_birth", None)
    observed = sab["value"] if sab else rng.choice(_SEX_VALUES)
    out["administrative_sex"] = {"value": observed, "provenance_rank": 30}
    return out


# Curated, culture-plural pools. Deliberately small and hand-written (no faker: a dep
# and Western bias would both violate the mission). Blocking keys on tokens/years, not
# name rarity, so a small pool is sufficient and makes tokens recur (realistic collisions).
_MONONYMS = ("Suharto", "Sukarno", "Madonna", "Ronaldinho", "Teresa")
_GIVEN = ("Alex", "Sam", "Mira", "Jon", "Ana", "Wei", "Omar", "Fatima", "Ivan", "Lena")
_FAMILY = ("Nguyen", "Einarsson", "Garcia", "Okafor", "Kowalski", "Haddad", "Silva", "Ali")
_PATRONYMIC = (("Jón", "Einarsson"), ("Ólafur", "Bjarnason"), ("Freyr", "Þórsson"))
_ID_SYSTEMS = ("medicare-au", "national-id", "kennitala-is", "mrn-local")
# Shared by synth_seed's sex_at_birth draw AND corrupt_dob_estimate's observed-sex
# fallback: widening the seed pool (e.g. an intersex/unknown value, principle 4) must
# widen the clones' distribution with it, never leave the fallback drawing a stale pair.
_SEX_VALUES = ("male", "female")


def _synth_name(rng):
    """Draw one display name across three culture shapes: mononym, patronymic+diacritic,
    or multi-token given+family. Returns the display string."""
    shape = rng.choice(("mono", "patronymic", "given_family"))
    if shape == "mono":
        return rng.choice(_MONONYMS)
    if shape == "patronymic":
        g, p = rng.choice(_PATRONYMIC)
        return f"{g} {p}"
    return f"{rng.choice(_GIVEN)} {rng.choice(_FAMILY)}"


def _synth_dob(rng):
    """A plausible ISO 'YYYY-MM-DD' at day precision."""
    year = rng.randint(1935, 2015)
    month = rng.randint(1, 12)
    day = rng.randint(1, 28)   # 28 avoids month-length edge cases (not needed for blocking)
    return {"value": f"{year:04d}-{month:02d}-{day:02d}", "precision": "day",
            "provenance_rank": rng.choice((20, 30, 40))}


def synth_seed(rng, index):
    """Build one clean seed record for entity `index`. Always has a name and an ISO dob;
    ~70% carry an identifier, ~50% a sex_at_birth (both inert for blocking but realistic)."""
    rec = {
        "record_id": f"e{index}-seed",
        "dob": _synth_dob(rng),
        "names": [{"value": _synth_name(rng), "provenance_rank": rng.choice((20, 30))}],
    }
    if rng.random() < 0.7:
        key = f"{rng.randint(10000, 99999)}"
        rec["identifiers"] = [{"system": rng.choice(_ID_SYSTEMS),
                               "match_key": key, "value": key}]
    if rng.random() < 0.5:
        rec["sex_at_birth"] = {"value": rng.choice(_SEX_VALUES),
                               "provenance_rank": 40}
    return rec


@dataclass(frozen=True)
class GenSpec:
    """Knobs for one synthetic dataset. Deterministic: (seed, fields) reproduce byte-for-byte.

    Cluster size is fixed at 2 (seed + one clone) this slice, so each entity yields exactly
    one seed<->clone true pair and the recoverability invariant is exactly the all-pairs one.

    Adding an operator changes RNG consumption, so a given seed's output differs
    across versions of this module: "deterministic given a seed" is a
    reproducibility contract within one version, not a cross-version stability one.
    """
    seed: int = 0
    n_entities: int = 100
    p_dob_format: float = 0.45
    p_dob_typo: float = 0.2
    p_name: float = 0.5
    p_identifier: float = 0.5
    p_dob_estimate: float = 0.15


_OPERATORS = (
    ("p_dob_format", corrupt_dob_format),
    ("p_dob_typo", corrupt_dob_typo),
    ("p_name", corrupt_name),
    ("p_identifier", corrupt_identifier),
    ("p_dob_estimate", corrupt_dob_estimate),
)


def _repair(seed, clone):
    """Guarantee the seed<->clone pair stays blockable: if corruptions destroyed every
    blocking key (symmetric AND anchored-range alike), append the seed's primary name
    (verbatim) to the clone's retained names, restoring a shared name token. Every seed
    has >=1 name, so this always succeeds. Pure (returns new).

    The repaired clone is MARKED `repaired: True` (issue #211 gap 4). The injected name is a
    VERBATIM copy of the seed's, so it grades EXACT and lands on exactly the hardest pairs —
    the ones every other blocking key already failed to recover. Left invisible, that inflates
    the learner's name m-probabilities and makes held-out lift optimistic. The marker lets an
    eval consumer count (or exclude) these synthetically-easy pairs via
    `dataset.repaired_record_ids`. An already-blockable clone is returned UNTOUCHED (no marker),
    so a consumer never over-counts and the identity-unchanged no-op contract is preserved."""
    if shares_blocking_key(seed, clone):
        return clone
    out = _clone(clone)
    out.setdefault("names", [])
    out["names"].append(dict(seed["names"][0]))
    out["repaired"] = True
    return out


def _make_clone(seed, spec, rng, index):
    """One corrupted near-duplicate of `seed`: apply each enabled operator with its
    probability, then repair to satisfy the recoverability invariant."""
    clone = _clone(seed)
    clone["record_id"] = f"e{index}-dup"
    for prob_field, op in _OPERATORS:
        if rng.random() < getattr(spec, prob_field):
            clone = op(clone, rng)
    return _repair(seed, clone)


def generate_dataset(spec):
    """Build the full dataset dict: n_entities clusters, each a seed + one corrupted clone.

    Returns a JSON-shaped mapping that round-trips through eval.dataset.load_dataset. Ground
    truth is the entity grouping; truth_pairs derives the one true pair per cluster for free.
    """
    rng = random.Random(spec.seed)
    entities = []
    for i in range(spec.n_entities):
        seed = synth_seed(rng, i)
        clone = _make_clone(seed, spec, rng, i)
        entities.append({"entity_id": f"e{i}", "records": [seed, clone]})
    return {
        "name": f"synthetic_s{spec.seed}_n{spec.n_entities}",
        "description": (
            "Synthetic blocking-eval set: seed + one corrupted clone per entity. "
            "Every true pair is recoverable by >=1 blocking key (by construction — "
            "estimated-age pairs may need the anchored dob-range passes); "
            "a regression/tuning instrument, not a statistical accuracy claim."
        ),
        "entities": entities,
    }
