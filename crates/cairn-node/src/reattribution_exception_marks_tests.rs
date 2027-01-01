//! Unit tests of [`super`]: the kinds, the words and the strict parser of
//! `cairn_reattribution_exception_marks`. No database.
use super::{parse_exception_mark, ExceptionKind};
use serde_json::{json, Value};

const WORDS: [(&str, ExceptionKind); 5] = [
    ("declined", ExceptionKind::Declined),
    ("returned", ExceptionKind::Returned),
    ("taken-back", ExceptionKind::TakenBack),
    ("arrived-uncounted", ExceptionKind::ArrivedUncounted),
    ("left-uncounted", ExceptionKind::LeftUncounted),
];

/// A whole object of `kind`, `events` and the withdrawal's keys included whatever the kind;
/// as db/098 sends one, `returned` and `taken-back` carry a countersign (one that does not
/// count) and `taken-back` no `basis` or `reason`.
fn whole(kind: &str) -> Value {
    let v = json!({
        "move": "01938a6e-0000-7000-8000-000000000001", "kind": kind,
        "mover_key": "k", "mover_name": "Dr Bea",
        "recorded_at": "2026-12-03T04:43:47.089322+08:00",
        "basis": "misfiled", "reason": "r",
        "events": ["01938a6e-0000-7000-8000-000000000002"],
        "event_types": ["clinical.note.asserted"],
        "withdrawn_by_key": "k3", "withdrawn_by_name": "Dr Eve",
        "withdrawn_at": "2026-12-03T05:00:00+08:00"
    });
    match kind {
        "returned" => countersigned(v),
        "taken-back" => without(without(countersigned(v), "basis"), "reason"),
        _ => v,
    }
}

fn without(v: Value, key: &str) -> Value {
    let mut v = v;
    v.as_object_mut().unwrap().remove(key);
    v
}

fn with(v: Value, key: &str, value: Value) -> Value {
    let mut v = v;
    v[key] = value;
    v
}

/// `v` with the four countersign keys.
fn countersigned(v: Value) -> Value {
    let v = with(v, "countersigner_key", json!("k2"));
    let v = with(v, "countersigner_name", json!("Dr Cid"));
    let v = with(v, "countersigned_at", json!("2026-12-03T04:50:00+08:00"));
    with(v, "countersign_counts", json!(false))
}

/// All five words parse, and an unknown word is an error, never a mark dropped unseen.
#[test]
fn every_kind_word_parses_and_an_unknown_one_is_an_error() {
    for (word, kind) in WORDS {
        assert_eq!(
            parse_exception_mark(&whole(word)).unwrap().kind,
            kind,
            "{word}"
        );
    }
    assert!(parse_exception_mark(&whole("undone")).is_err());
    assert!(parse_exception_mark(&without(whole("declined"), "kind")).is_err());
}

/// `withdrawn` is `Some` for the three withdrawn kinds and `None` for the two uncounted ones,
/// whose withdrawal keys are never read.
#[test]
fn the_withdrawn_group_names_its_withdrawal() {
    for (word, kind) in WORDS {
        let mark = parse_exception_mark(&whole(word)).unwrap();
        match kind {
            ExceptionKind::Declined | ExceptionKind::Returned | ExceptionKind::TakenBack => {
                let w = mark.withdrawn.expect(word);
                assert_eq!(w.name.as_deref(), Some("Dr Eve"), "{word}");
                assert_eq!(w.recorded_at.to_rfc3339(), "2026-12-02T21:00:00+00:00");
            }
            ExceptionKind::ArrivedUncounted | ExceptionKind::LeftUncounted => {
                assert_eq!(mark.withdrawn, None, "{word}");
                let bare = ["withdrawn_by_key", "withdrawn_by_name", "withdrawn_at"]
                    .iter()
                    .fold(whole(word), |v, k| without(v, k));
                assert!(parse_exception_mark(&bare).is_ok(), "{word}");
            }
        }
    }
}

/// A withdrawn kind without one of its withdrawal keys is an error; a withdrawer this node
/// cannot name is JSON null, never missing.
#[test]
fn a_withdrawn_kind_without_its_withdrawal_is_an_error() {
    for word in ["declined", "returned", "taken-back"] {
        for key in ["withdrawn_by_key", "withdrawn_by_name", "withdrawn_at"] {
            let v = without(whole(word), key);
            assert!(parse_exception_mark(&v).is_err(), "{word} without {key}");
        }
        let v = with(whole(word), "withdrawn_by_name", Value::Null);
        let w = parse_exception_mark(&v).unwrap().withdrawn.unwrap();
        assert_eq!(w.name, None, "{word}");
        let v = with(whole(word), "withdrawn_at", json!("yesterday"));
        assert!(parse_exception_mark(&v).is_err(), "{word}: not a time");
    }
}

/// `declined`, `returned` and `arrived-uncounted` must name their events; `taken-back` and
/// `left-uncounted` never do, and an `events` key on one is never read.
#[test]
fn only_the_kinds_that_name_events_read_them() {
    for (word, kind) in WORDS {
        let mark = parse_exception_mark(&whole(word)).unwrap();
        let names = !matches!(
            kind,
            ExceptionKind::TakenBack | ExceptionKind::LeftUncounted
        );
        assert_eq!(mark.events.is_empty(), !names, "{word}");
        let missing = parse_exception_mark(&without(whole(word), "events"));
        assert_eq!(missing.is_err(), names, "{word} without events");
        if names {
            let bad = with(whole(word), "events", json!(["not-a-uuid"]));
            assert!(parse_exception_mark(&bad).is_err(), "{word}");
        }
    }
}

/// Every kind must say its event types and its mover (null or text).
#[test]
fn every_kind_needs_its_common_keys() {
    for (word, _) in WORDS {
        assert_eq!(
            parse_exception_mark(&whole(word)).unwrap().mover_key,
            "k",
            "{word}"
        );
        for key in [
            "move",
            "mover_key",
            "mover_name",
            "recorded_at",
            "event_types",
        ] {
            let v = without(whole(word), key);
            assert!(parse_exception_mark(&v).is_err(), "{word} without {key}");
        }
        let v = with(whole(word), "mover_name", Value::Null);
        assert_eq!(parse_exception_mark(&v).unwrap().mover_name, None, "{word}");
        let v = with(
            whole(word),
            "event_types",
            json!(["clinical.note.asserted", 1]),
        );
        assert!(parse_exception_mark(&v).is_err(), "{word}");
    }
}

/// Every kind but `taken-back` must carry its `basis` and `reason`. `taken-back` has neither
/// (db/098 sends none: the statement is not on that chart); a `reason` sent is dropped.
#[test]
fn every_kind_but_taken_back_needs_its_basis_and_reason() {
    for (word, kind) in WORDS {
        let taken_back = kind == ExceptionKind::TakenBack;
        for key in ["basis", "reason"] {
            let missing = parse_exception_mark(&without(whole(word), key));
            assert_eq!(missing.is_err(), !taken_back, "{word} without {key}");
        }
        let sent = with(whole(word), "reason", "r".into()); // #1310
        let reason = parse_exception_mark(&sent).unwrap().reason;
        assert_eq!(reason, if taken_back { "" } else { "r" }, "{word}");
    }
}

/// No countersign keys is no countersign, and an error on `returned` and `taken-back`, which
/// say one names the move; all four is one, and an error on `declined`, which says none does;
/// any one missing is an error.
#[test]
fn a_countersign_is_all_four_keys_or_none() {
    for (word, kind) in WORDS {
        let bare = ["countersigner_key", "countersigner_name"]
            .into_iter()
            .chain(["countersigned_at", "countersign_counts"])
            .fold(whole(word), without);
        let says_one = matches!(kind, ExceptionKind::Returned | ExceptionKind::TakenBack);
        match parse_exception_mark(&bare) {
            Ok(mark) => assert!(!says_one && mark.countersign.is_none(), "{word}"),
            Err(_) => assert!(says_one, "{word}: no countersign is an error"),
        }
        let both = parse_exception_mark(&countersigned(whole(word)));
        if kind == ExceptionKind::Declined {
            assert!(both.is_err(), "declined says no countersign names it");
            continue;
        }
        let cs = both.unwrap().countersign.expect(word);
        assert_eq!(cs.name.as_deref(), Some("Dr Cid"), "{word}");
        assert!(!cs.counts, "{word}");
        assert_eq!(cs.recorded_at.to_rfc3339(), "2026-12-02T20:50:00+00:00");
        for key in [
            "countersigner_key",
            "countersigner_name",
            "countersigned_at",
            "countersign_counts",
        ] {
            let v = without(countersigned(whole(word)), key);
            assert!(parse_exception_mark(&v).is_err(), "{word} without {key}");
        }
        let v = with(
            countersigned(whole(word)),
            "countersign_counts",
            json!("yes"),
        );
        assert!(
            parse_exception_mark(&v).is_err(),
            "{word}: counts not a boolean"
        );
    }
}

/// Every parse failure names the read it came from (db_errors_stay_legible's rule for the
/// database call, applied to the parse).
#[test]
fn a_bad_value_names_the_read() {
    for (key, value) in [
        ("move", json!("not-a-uuid")),
        ("recorded_at", json!("yesterday")),
        ("events", json!(["not-a-uuid"])),
        ("kind", json!("undone")),
    ] {
        let err = parse_exception_mark(&with(whole("declined"), key, value)).unwrap_err();
        assert!(
            format!("{err:#}").contains("cairn_reattribution_exception_marks"),
            "{key}: {err:#}"
        );
    }
}
