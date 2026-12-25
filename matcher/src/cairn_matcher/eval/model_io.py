"""JSON serialization for a LearnedModel (pure value transforms + a thin file edge).

Lets a learned model be written to disk and reloaded into the exact production types
(scoring.Weights, banding.Thresholds) so a future deployment could adopt it. No pipeline
code reads these files yet — this is an advisory desk artifact. Malformed input raises
ModelIOError loudly rather than silently defaulting (house rule #5).
"""

import json
import re
from collections.abc import Mapping

from cairn_matcher.agreement import AgreementLevel
from cairn_matcher.eval.learner import LearnedModel, LearnMetadata
from cairn_matcher.pipeline.banding import Thresholds
from cairn_matcher.scoring import FieldWeights, Weights

_META_FIELDS = (
    "alpha", "recall_target", "margin", "train_pairs", "train_matches",
    "train_repaired_pairs", "review_auto_collided", "matcher_version",
)

# The first matcher version whose comparator grades a DOB one keying error off as NEAR rather
# than DISAGREE (ADR-0079). A model fitted by an older one is refused: see
# _require_fitted_since_near.
_NEAR_SINCE = (0, 2, 0)


class ModelIOError(ValueError):
    """The model JSON cannot be loaded: it is structurally invalid (bad shape, unknown level,
    missing key), was fitted by a matcher too old, or prices a DOB near miss below zero."""


def _weights_to_json(weights: Weights) -> dict:
    """{field: {LEVEL_NAME: weight}} — agreement levels keyed by their stable enum NAME."""
    return {
        field: {level.name: w for level, w in fw.weights.items()}
        for field, fw in weights.per_field.items()
    }


def _weights_from_json(weights_obj: Mapping) -> Weights:
    """Inverse of _weights_to_json; rejects any malformed shape or unknown agreement-level name."""
    if not isinstance(weights_obj, Mapping):
        raise ModelIOError(f"weights must be a mapping, got {type(weights_obj).__name__}")
    per_field: dict[str, FieldWeights] = {}
    for field, levels in weights_obj.items():
        if not isinstance(levels, Mapping):
            raise ModelIOError(
                f"weights[{field!r}] must be a mapping, got {type(levels).__name__}"
            )
        table: dict[AgreementLevel, float] = {}
        for name, w in levels.items():
            try:
                level = AgreementLevel[name]
            except KeyError as exc:
                raise ModelIOError(
                    f"unknown agreement level {name!r} for field {field!r}"
                ) from exc
            try:
                table[level] = float(w)
            except (TypeError, ValueError) as exc:
                raise ModelIOError(
                    f"non-numeric weight {w!r} for field {field!r}, level {name!r}"
                ) from exc
        per_field[field] = FieldWeights(table)
    return Weights(per_field=per_field)


def _require_fitted_since_near(meta: object) -> None:
    """Refuse a model fitted by a matcher older than 0.2.0, the first to grade a DOB NEAR.

    Before 0.2.0 a DOB one keying error off was graded DISAGREE (ADR-0079). A table fitted then
    has its DISAGREE weight estimated from the wrong pairs and no NEAR weight at all, and
    score() would not object: FieldWeights.weight_for prices a missing level at 0.0.

    The check is on the version that FITTED the model (metadata.matcher_version, stamped by
    learner.learn_model), not on whether the dob table has a NEAR key. A missing key cannot tell
    the two cases apart: a current learner trained on data with no near miss leaves it out too,
    and that table is honest ("no learned evidence", priced 0.0 — ADR-0079 decision 3 allows
    it). A file with no stamp is refused as well. That also turns away a model fitted by
    0.2.0-0.2.2 before the stamp existed (it arrived with #765, without a version bump); it is
    the safe side, and cheap: no pipeline code loads these files yet, and re-running `learn`
    writes a stamped one.

    A `meta` that is not a mapping is left for model_from_json's own shape check to report.
    """
    if not isinstance(meta, Mapping):
        return
    version = meta.get("matcher_version")
    if version is None:
        raise ModelIOError(
            "model JSON has no metadata.matcher_version: it cannot be shown to have been fitted "
            "by matcher 0.2.0 or later (the first to grade a DOB NEAR, ADR-0079); re-learn it"
        )
    # fullmatch: a pre-release such as "0.2.0rc1" comes BEFORE 0.2.0 and must not read as it.
    parts = re.fullmatch(r"(\d+)\.(\d+)\.(\d+)", version) if isinstance(version, str) else None
    if parts is None:
        raise ModelIOError(
            f"metadata.matcher_version {version!r} is not a MAJOR.MINOR.PATCH version"
        )
    if tuple(int(p) for p in parts.groups()) < _NEAR_SINCE:
        raise ModelIOError(
            f"model was fitted by matcher {version}, before 0.2.0: its dob table counted a DOB "
            f"one keying error off as DISAGREE (ADR-0079); re-learn it"
        )


def _require_dob_near_not_negative(weights: Weights) -> None:
    """Refuse a `dob` table that prices NEAR below zero (ADR-0079 decision 3).

    A negative NEAR scores a DOB one keying error off as if the dates contradicted each other,
    which hides the very pairs ADR-0079 was written to surface. Zero or above is fine: banding
    keeps any NEAR from auto-linking whatever its price (decision 4). So is a table with no NEAR
    key, or a model with no dob table — see _require_fitted_since_near for why a missing key is
    not the test. `not near >= 0` rather than `near < 0` so that NaN, which compares false to
    everything, is refused too.
    """
    dob = weights.per_field.get("dob")
    near = None if dob is None else dob.weights.get(AgreementLevel.NEAR)
    if near is not None and not near >= 0:
        raise ModelIOError(
            f"the dob table prices NEAR at {near}: a NEAR weight below zero hides a DOB one "
            f"keying error off, as DISAGREE did (ADR-0079 decision 3)"
        )


def model_to_json(model: LearnedModel) -> dict:
    """Serialize a LearnedModel to a plain JSON-ready dict (weights/thresholds/metadata)."""
    return {
        "weights": _weights_to_json(model.weights),
        "thresholds": {"review": model.thresholds.review, "auto": model.thresholds.auto},
        "metadata": {f: getattr(model.metadata, f) for f in _META_FIELDS},
    }


def model_from_json(obj: Mapping) -> LearnedModel:
    """Reconstruct a LearnedModel from a decoded JSON mapping; raise on any missing key.

    Also refuses a model that would mis-price a DOB one keying error off (#765, ADR-0079): one
    fitted before matcher 0.2.0, and one whose dob table prices NEAR below zero. A model FILE
    has no other way in (read_model calls this), so a later loader need not repeat the checks.
    """
    for key in ("weights", "thresholds", "metadata"):
        if key not in obj:
            raise ModelIOError(f"model JSON missing top-level key {key!r}")
    thr = obj["thresholds"]
    meta = obj["metadata"]
    _require_fitted_since_near(meta)
    # ValueError is caught so two malformed-file cases surface as ModelIOError rather than leak
    # raw: a non-numeric threshold (float("nope")), AND — since Thresholds.__post_init__ now
    # enforces the band() invariant at construction (issue #211 gap 2) — an INVERTED review > auto
    # pair (a hand-edited/corrupted file that would collapse the REVIEW band). Both are rejected
    # loudly here instead of reconstructing a model that silently mis-bands; the dedicated
    # review>auto guard that once lived below is now redundant with that construction-time check.
    try:
        thresholds = Thresholds(review=float(thr["review"]), auto=float(thr["auto"]))
        metadata = LearnMetadata(**{f: meta[f] for f in _META_FIELDS})
    except (KeyError, TypeError, ValueError) as exc:
        raise ModelIOError(f"malformed thresholds/metadata: {exc}") from exc
    weights = _weights_from_json(obj["weights"])
    _require_dob_near_not_negative(weights)
    return LearnedModel(
        weights=weights,
        thresholds=thresholds,
        metadata=metadata,
    )


def write_model(model: LearnedModel, path) -> None:
    """Write a LearnedModel to `path` as UTF-8 JSON (sorted keys, deterministic)."""
    with open(path, "w", encoding="utf-8") as fh:
        json.dump(model_to_json(model), fh, ensure_ascii=False, indent=2, sort_keys=True)


def read_model(path) -> LearnedModel:
    """Read and reconstruct a LearnedModel from a JSON file at `path`."""
    with open(path, encoding="utf-8") as fh:
        return model_from_json(json.load(fh))
