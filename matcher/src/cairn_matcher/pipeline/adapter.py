"""Pure mappers from a node's patient_* projection rows into B1 CandidateRecords.

No I/O, no psycopg. Callers (pipeline.db) hand these functions plain dict rows; these
functions shape them into the value types B1 scores over. Every field degrades safely
on absence or malformed input (principle 4: absence is never disagreement); a
structurally wrong row raises MatcherTypeError elsewhere in this module (house rule #5).
"""

import unicodedata
from collections.abc import Mapping, Sequence

from cairn_matcher.records import CandidateRecord, DateValue, FieldValue, MatcherTypeError, Name

# The ISO field counts we can extract per declared precision. precision -> how many of
# (year, month, day) the value must supply. We never parse a locale date string; we only
# read the dash-separated ISO fields the cairn-event writer already emits.
_PRECISION_PARTS = {"year": 1, "month": 2, "day": 3}

# Uncertainty sentinels that are legitimate recorded VALUES (principle 4: `unknown` is
# first-class), but must NOT be compared as ordinary strings: "unknown" == "unknown"
# would fabricate EXACT agreement, and "unknown" vs "male" a DISAGREE penalty — both
# from acknowledged ignorance. Treated as field ABSENCE for matching.
#
# PUBLIC because pipeline/blocking_sql.py binds VALUE_SENTINELS_PARAM into its blocking_sex CTE
# (`btrim(lower(value)) <> ALL(%s)`) — the same one-source-of-truth pattern as
# placeholder_uses.PLACEHOLDER_USES_PARAM, so the SQL exclusion can never drift from
# this set. Members must be lowercase ASCII: the SQL side normalizes with
# btrim(lower(...)), the Python side with strip().casefold(), and the two only agree
# on ASCII values.
VALUE_SENTINELS = frozenset({"unknown"})

# The parameter form psycopg binds to a Postgres `text[]`. Sorted so the bound array is
# deterministic; order is irrelevant to ALL().
VALUE_SENTINELS_PARAM = sorted(VALUE_SENTINELS)


def _normalize_token(token: str) -> str:
    """Culture-neutral canonicalisation for a name token: NFC then casefold.

    Different upstream systems disagree on Unicode normalisation form (NFC precomposed
    vs NFD decomposed) for the SAME name — "Jón" can arrive either way. Without this,
    the two forms are different code points end to end: they grade DISAGREE and produce
    different blocking tokens, so a true duplicate is never even generated. NFC + casefold
    is culture-NEUTRAL (not the anglo transliteration ADR-0014 forbids).

    The SQL blocking tokenizer (pipeline/blocking_sql.py `_NAME_TOKENS_CTE`) applies the SAME NFC
    fold but `lower()`, NOT `casefold()` — PostgreSQL 18 has `casefold()`, but the SQL side does
    not use it yet (#780; it would move signed search tokens and every blocking key). The two
    AGREE on the ASCII and accented-Latin names this pool carries, but DIVERGE where casefold
    expands a code point that lower() leaves alone: "Weiß".casefold() == "weiss" (matches
    "WEISS") while "Weiß".lower() == "weiß"; ligatures ("ﬀ" -> "ff") behave the same way. So
    such a pair scores EXACT in this scorer yet never shares a blocking token, and the true pair
    is never generated (issue #211 gap 3). This is recall loss ONLY — never a false match — and it
    is the *designed* limit of a deliberately-simple SQL tokenizer (blocking_sql.py), whose declared
    backstop is the §5.13 hub duplicate sweep. Do NOT "align" the two by folding this to
    lower(): that would drop the correct "Weiß"/"WEISS" EXACT match the scorer should make.
    """
    return unicodedata.normalize("NFC", token).casefold()


def parse_dob(value: str | None, precision: str | None) -> DateValue | None:
    """Extract a DateValue from a dob value at the projection's declared precision.

    A 'year-range' precision (§5.4 clinician-observed estimated age) parses '<yyyy>/<yyyy>'
    into an inclusive birth-year interval. All other precisions are point dates parsed from
    an ISO value. Returns None (a safe, gradeable absence) for anything unreadable.
    """
    if not value:
        return None
    if precision == "year-range":
        return _parse_year_range(value)
    if precision not in _PRECISION_PARTS:
        return None
    parts = _fold_decimal_digits(value.strip(ASCII_WHITESPACE)).split("-")
    needed = _PRECISION_PARTS[precision]
    if len(parts) < needed:
        return None  # value is coarser than the precision it claims
    # Nothing is finer than a day, so a day value with more parts ("1980-07-15-x") is junk,
    # not a finer date. (A coarser precision may still carry a finer value; it reads a prefix.)
    if precision == "day" and len(parts) != needed:
        return None
    # The year field must be a full 4-digit run, mirroring the SQL blocking discipline
    # (blocking_sql.py requires `[0-9]{4}`). A 2-digit legacy year ("80") would otherwise parse to
    # DateValue(year=80) and fabricate a DISAGREE clash against the same person's 1980
    # record — a wrong DateValue from a formatting artefact, which principle 4 forbids.
    # Month and day are 1-2 digits. Every field is ASCII digits only, read AFTER another
    # script's decimal digits are folded to ASCII (_fold_decimal_digits): str.isdigit() alone
    # would also accept a superscript "²", and int() inner spaces. On ASCII input the
    # name+monthday blocking key (blocking_sql.py) reads exactly this grammar, so a pair the
    # scorer can grade is generated; see _fold_decimal_digits for the one place they differ.
    fields = zip(parts[:needed], _ISO_WIDTHS[:needed], strict=True)
    if not all(_is_ascii_digits(part, lo, hi) for part, (lo, hi) in fields):
        return None
    nums = [int(p) for p in parts[:needed]]
    year = nums[0]
    # No one was born in year 0: a legacy import writes 0000 for "year unknown". Read as a
    # year it would grade DISAGREE against the same person's real DOB — an unknown scored as
    # a contradiction (#766). The month and day alone are not kept: compare_dob has no
    # year-less date. The blocking SQL keys no DOB pass on a 0000 year either.
    if year == 0:
        return None
    month = nums[1] if needed >= 2 else None
    day = nums[2] if needed >= 3 else None
    # Numeric but out-of-range fields (e.g. month 13, day 45) are not a real date; degrade
    # rather than emit a wrong DateValue. We range-check only — calendar validity per month
    # (e.g. 30 Feb) is a B3/locale-pack concern, not this precision-gated field extractor's.
    if month is not None and not 1 <= month <= 12:
        return None
    if day is not None and not 1 <= day <= 31:
        return None
    return DateValue(year=year, month=month, day=day)


# The whitespace parse_dob strips from around a DOB: ASCII only, and exactly the class
# blocking_sql's name+monthday regex strips. str.strip() with no argument would also remove a
# no-break space or the \x1c-\x1f separators, and Postgres's \s matches a locale-dependent
# set, so either would let one side read a value the other cannot key.
ASCII_WHITESPACE = " \t\n\r\f\v"


def _fold_decimal_digits(value: str) -> str:
    """Rewrite every decimal digit of any script as its ASCII digit ("١٩٨٠" -> "1980").

    A DOB is a number whatever script its digits are in (ADR-0014: no cultural capture), and
    rejecting it would drop the pair's strongest field on a chart the name pass still pairs —
    a real duplicate sunk below review with nothing to say why. Only true decimal digits fold
    (unicodedata.decimal), so a superscript "²" stays itself and fails the ASCII check.

    The SQL blocking key does NOT fold — Postgres has no such function — so a non-ASCII DOB
    gets no name+monthday key. That is recall loss in one pass only, never a false match: the
    name and identifier passes still pair such charts, and the same one-way gap is the designed
    limit of the name tokenizer (_normalize_token).
    """
    return "".join(
        c if c.isascii() or unicodedata.decimal(c, None) is None
        else str(unicodedata.decimal(c))
        for c in value
    )


# (min, max) digit count of each ISO field in order: year exactly 4, month and day 1-2.
_ISO_WIDTHS = ((4, 4), (1, 2), (1, 2))


def _is_ascii_digits(part: str, min_width: int, max_width: int) -> bool:
    """True when `part` is between min_width and max_width ASCII digits, nothing else."""
    return part.isascii() and part.isdigit() and min_width <= len(part) <= max_width


def _parse_year_range(value: str) -> DateValue | None:
    """Parse '<yyyy>/<yyyy>' -> a birth-year interval DateValue, else None (safe degrade).

    Both sides must be full 4-digit years (mirroring the point-date 4-digit discipline) and
    min <= max. A malformed range is simply absent — never a guessed or reversed interval.
    """
    parts = value.split("/")
    if len(parts) != 2:
        return None
    lo, hi = parts
    if len(lo) != 4 or not lo.isdigit() or len(hi) != 4 or not hi.isdigit():
        return None
    lo_i, hi_i = int(lo), int(hi)
    if lo_i > hi_i:
        return None
    return DateValue(year_min=lo_i, year_max=hi_i)


def _name_bag(display: object) -> Name:
    """Turn one opaque display string into an untagged token-bag Name.

    patient_name projects only the authored display string — no given/family roles — so
    we put all whitespace-split, lower-cased tokens under a single 'unspecified' role.
    compare_name_set compares bags per role, so a shared single role reduces to a
    whole-string token-bag comparison (culture-neutral; no schema change). A non-string
    value is a structural bug, not mere absence -> raise (house rule #5).
    """
    if not isinstance(display, str):
        raise MatcherTypeError(f"name value must be str, got {type(display).__name__}")
    tokens = tuple(sorted(_normalize_token(t) for t in display.split()))
    return Name(tokens={"unspecified": tokens})


def build_names(rows: Sequence[Mapping]) -> FieldValue | None:
    """Collect every asserted name into a frozenset[Name]; provenance = max over rows.

    The name FIELD's provenance is the strongest evidence behind any of the patient's
    retained names; the orchestrator separately reduces cross-record comparisons to the
    weaker side. Empty set -> None (absence -> INSUFFICIENT_DATA downstream).
    """
    if not rows:
        return None
    names = frozenset(_name_bag(r["value"]) for r in rows)
    rank = max(int(r["provenance_rank"]) for r in rows)
    return FieldValue(value=names, provenance_rank=rank)


def build_identifiers(rows: Sequence[Mapping]) -> dict[str, frozenset[str]]:
    """Group identifier match_keys by system, skipping the 'unknown' sentinel.

    match_key == coalesce(normalized, value) — the same key the db/016 veto floor uses,
    so the advisory positive-evidence comparison and the hard veto align on identity.
    """
    out: dict[str, set[str]] = {}
    for r in rows:
        system = r["system"]
        if system == "unknown":
            continue
        out.setdefault(system, set()).add(r["match_key"])
    return {system: frozenset(keys) for system, keys in out.items()}


def single_field(row: Mapping | None) -> FieldValue | None:
    """Map one patient_demographic winner row to a FieldValue, or None when absent.

    A recorded uncertainty sentinel (`unknown`) is a legitimate value but ZERO matching
    evidence (principle 4): it maps to None so it neither fabricates EXACT agreement with
    another `unknown` nor a DISAGREE penalty against a real value.
    """
    if row is None:
        return None
    value = row["value"]
    if isinstance(value, str) and value.strip().casefold() in VALUE_SENTINELS:
        return None
    return FieldValue(value=value, provenance_rank=int(row["provenance_rank"]))


def candidate_from_rows(
    *,
    dob_row: Mapping | None,
    sex_row: Mapping | None,
    name_rows: Sequence[Mapping],
    identifier_rows: Sequence[Mapping],
    admin_sex_row: Mapping | None = None,
) -> CandidateRecord:
    """Assemble a CandidateRecord from one patient's projection rows.

    dob is special: its value is parsed via parse_dob at the row's declared precision; an
    unparseable value drops the whole dob field to None (safe degrade), never a guess.
    sex_at_birth and administrative_sex ride the same single_field discipline: uncertainty
    sentinels (`unknown`) degrade to None (principle 4; acknowledged uncertainty is never
    matching evidence).
    """
    dob = None
    if dob_row is not None:
        precision = (dob_row.get("facets") or {}).get("precision")
        parsed = parse_dob(dob_row["value"], precision)
        if parsed is not None:
            dob = FieldValue(value=parsed, provenance_rank=int(dob_row["provenance_rank"]))
    return CandidateRecord(
        dob=dob,
        sex_at_birth=single_field(sex_row),
        administrative_sex=single_field(admin_sex_row),
        names=build_names(name_rows),
        identifiers=build_identifiers(identifier_rows),
    )
