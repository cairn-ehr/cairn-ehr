"""Tests for LearnedModel JSON serialization (eval/model_io.py)."""

import pytest

import cairn_matcher
from cairn_matcher.agreement import AgreementLevel
from cairn_matcher.eval.learner import learn_model
from cairn_matcher.eval.loader import load_bundled_gold
from cairn_matcher.eval.model_io import (
    ModelIOError,
    model_from_json,
    model_to_json,
    read_model,
    write_model,
)
from cairn_matcher.eval.scorer_eval import evaluate_scorer


def _model_json(weights=None, thresholds=None, **metadata) -> dict:
    """A well-formed model JSON; each test overrides only the part it is about.

    The default is stamped as fitted by 0.2.0, the oldest version model_io accepts, so a test
    of some OTHER refusal cannot pass by tripping the version check instead (each such test
    also pins its own message with `match=`).
    """
    meta = {
        "alpha": 0.5, "recall_target": 0.99, "margin": 0.5,
        "train_pairs": 1, "train_matches": 1, "train_repaired_pairs": 0,
        "review_auto_collided": False, "matcher_version": "0.2.0",
    }
    meta.update(metadata)
    return {
        "weights": {"dob": {"EXACT": 1.0}} if weights is None else weights,
        "thresholds": {"review": 1.0, "auto": 2.0} if thresholds is None else thresholds,
        "metadata": meta,
    }


def test_round_trip_reconstructs_a_model_that_scores_identically():
    ds = load_bundled_gold()
    model = learn_model(ds)
    restored = model_from_json(model_to_json(model))
    before = evaluate_scorer(ds, weights=model.weights, thresholds=model.thresholds)
    after = evaluate_scorer(ds, weights=restored.weights, thresholds=restored.thresholds)
    assert before == after
    assert restored.metadata == model.metadata


def test_file_round_trip(tmp_path):
    model = learn_model(load_bundled_gold())
    path = tmp_path / "model.json"
    write_model(model, path)
    restored = read_model(path)
    assert restored.thresholds == model.thresholds
    assert restored.metadata == model.metadata


def test_round_trip_preserves_train_repaired_pairs():
    # learn_model on gold gives train_repaired_pairs == 0; force a non-zero via a dict edit to
    # prove the field survives to_json/from_json, not just the 0 default.
    model = learn_model(load_bundled_gold())
    obj = model_to_json(model)
    obj["metadata"]["train_repaired_pairs"] = 3
    restored = model_from_json(obj)
    assert restored.metadata.train_repaired_pairs == 3


def test_unknown_agreement_level_rejected():
    bad = _model_json(weights={"dob": {"NOT_A_LEVEL": 1.0}})
    with pytest.raises(ModelIOError, match="unknown agreement level"):
        model_from_json(bad)


def test_missing_top_level_key_rejected():
    with pytest.raises(ModelIOError):
        model_from_json({"weights": {}})


def test_non_numeric_weight_value_rejected():
    bad = _model_json(weights={"dob": {"EXACT": "nope"}})
    with pytest.raises(ModelIOError, match="non-numeric weight"):
        model_from_json(bad)


def test_non_mapping_weights_rejected():
    bad = _model_json(weights="garbage")
    with pytest.raises(ModelIOError, match="must be a mapping"):
        model_from_json(bad)


def test_non_numeric_threshold_value_rejected():
    # A non-numeric threshold must raise ModelIOError like the weights path does — not leak a
    # bare float() ValueError with an opaque "could not convert string to float" message.
    bad = _model_json(thresholds={"review": "nope", "auto": 2.0})
    with pytest.raises(ModelIOError, match="malformed thresholds/metadata"):
        model_from_json(bad)


def test_inverted_thresholds_rejected():
    # review must never exceed auto (the band() invariant). A hand-edited/corrupted file that
    # inverts them collapses the REVIEW band, so reject it loudly rather than reconstruct it.
    bad = _model_json(thresholds={"review": 9.0, "auto": 2.0})
    with pytest.raises(ModelIOError, match="malformed thresholds/metadata"):
        model_from_json(bad)


def test_a_learned_model_is_stamped_with_the_version_that_fitted_it():
    # The stamp is what lets the loader tell a pre-0.2.0 table from a current one (#765).
    model = learn_model(load_bundled_gold())
    assert model.metadata.matcher_version == cairn_matcher.__version__
    assert model_to_json(model)["metadata"]["matcher_version"] == cairn_matcher.__version__


def test_a_model_with_no_version_stamp_is_rejected():
    # #765 item 1: a file written before the stamp existed cannot be shown to postdate 0.2.0,
    # when a DOB one keying error off was still graded (and fitted as) DISAGREE.
    legacy = _model_json(weights={"dob": {"EXACT": 6.0, "PARTIAL": 1.5, "DISAGREE": -4.0}})
    del legacy["metadata"]["matcher_version"]
    with pytest.raises(ModelIOError, match="no metadata.matcher_version"):
        model_from_json(legacy)


@pytest.mark.parametrize("version", ["0.1.0", "0.1.99"])
def test_a_model_fitted_before_near_existed_is_rejected(version):
    with pytest.raises(ModelIOError, match="before 0.2.0"):
        model_from_json(_model_json(matcher_version=version))


@pytest.mark.parametrize("version", ["", "latest", "0.2", "0.2.0rc1", "1.2.3.4", 2, None])
def test_a_version_stamp_that_is_not_a_version_is_rejected(version):
    # None is the JSON `null`: present but empty, refused like an absent stamp. A pre-release
    # ("0.2.0rc1") is refused rather than read as 0.2.0, which it comes before.
    with pytest.raises(ModelIOError, match="matcher_version"):
        model_from_json(_model_json(matcher_version=version))


@pytest.mark.parametrize("version", ["0.2.0", "0.2.2", "0.10.0", "1.0.0"])
def test_a_model_fitted_by_0_2_0_or_later_loads(version):
    # "0.10.0" guards the comparison: as strings it would sort before "0.2.0".
    assert model_from_json(_model_json(matcher_version=version)).metadata.matcher_version == version


@pytest.mark.parametrize("near", [-0.01, -4.0, float("nan")])
def test_a_dob_near_priced_below_zero_is_rejected(near):
    # #765 item 4 / ADR-0079 decision 3: a negative NEAR hides one-keying-error pairs again.
    # NaN is refused with it: it is not a price at all.
    bad = _model_json(weights={"dob": {"EXACT": 6.0, "NEAR": near, "DISAGREE": -4.0}})
    with pytest.raises(ModelIOError, match="prices NEAR"):
        model_from_json(bad)


@pytest.mark.parametrize("near", [0.0, 2.0])
def test_a_dob_near_priced_at_zero_or_above_loads(near):
    ok = _model_json(weights={"dob": {"EXACT": 6.0, "NEAR": near, "DISAGREE": -4.0}})
    assert model_from_json(ok).weights.per_field["dob"].weights[AgreementLevel.NEAR] == near


def test_a_current_dob_table_with_no_near_key_loads():
    # A current learner that saw no near miss in training leaves NEAR out; score() prices it
    # 0.0, "no learned evidence" (ADR-0079 decision 3 allows it). The bundled gold set is such
    # a dataset, so refusing on the missing key would refuse every model `learn` writes from it.
    ok = _model_json(weights={"dob": {"EXACT": 6.0, "DISAGREE": -4.0}})
    assert AgreementLevel.NEAR not in model_from_json(ok).weights.per_field["dob"].weights


def test_a_model_with_no_dob_table_at_all_loads():
    # The NEAR check is about a dob table that mis-prices it, not about which fields a model has.
    ok = _model_json(weights={"sex": {"EXACT": 1.0}})
    assert "dob" not in model_from_json(ok).weights.per_field
