//! Unit tests of [`super`]: the kinds, the words and the strict parser of
//! `cairn_reattribution_marks`. No database.
use super::{statement_kind, StatementKind};

fn kind(types: &[&str]) -> StatementKind {
    statement_kind(&types.iter().map(|t| t.to_string()).collect::<Vec<_>>())
}

#[test]
fn each_stream_reads_as_its_own_kind() {
    assert_eq!(
        kind(&[
            "clinical.note.asserted",
            "clinical.note-attestation.asserted"
        ]),
        StatementKind::Note
    );
    assert_eq!(
        kind(&["clinical.allergy.asserted"]),
        StatementKind::AllergyLine
    );
    assert_eq!(
        kind(&[
            "clinical.medication.asserted",
            "clinical.medication-stop.asserted"
        ]),
        StatementKind::MedicationLine
    );
    assert_eq!(
        kind(&["demographic.name.asserted"]),
        StatementKind::DemographicEntry
    );
    assert_eq!(kind(&["identity.link.asserted"]), StatementKind::Record);
}

#[test]
fn a_none_known_statement_is_not_an_allergy_line() {
    let none = "clinical.allergy-none.asserted";
    let struck = "clinical.allergy-retraction.asserted";
    assert_eq!(kind(&[none]), StatementKind::AllergyNone);
    assert_eq!(kind(&[none, struck]), StatementKind::AllergyNone);
    // An allergy anywhere in it is the warning that matters.
    assert_eq!(
        kind(&[none, "clinical.allergy.asserted"]),
        StatementKind::AllergyLine
    );
    // A strike alone does not say what it struck: the warning kind.
    assert_eq!(kind(&[struck]), StatementKind::AllergyLine);
    assert_eq!(
        kind(&[none, "clinical.note.asserted"]),
        StatementKind::Record
    );
    assert_eq!(
        StatementKind::AllergyNone.words(),
        "A \"none known\" allergy statement"
    );
}

#[test]
fn a_mixed_or_empty_set_is_a_record() {
    assert_eq!(
        kind(&["clinical.note.asserted", "clinical.allergy.asserted"]),
        StatementKind::Record
    );
    assert_eq!(kind(&[]), StatementKind::Record);
}

/// db/097's four kinds are final (a new kind would be a new function), so an unknown kind is a
/// defect and an error, never a mark dropped unseen; a slip has no `events` key and reads as
/// none.
#[test]
fn an_unknown_kind_is_an_error_and_a_slip_names_no_event() {
    let obj = |kind: &str| {
        serde_json::json!({
            "move": "01938a6e-0000-7000-8000-000000000001", "kind": kind,
            "mover_key": "k", "mover_name": null,
            "recorded_at": "2026-12-03T04:43:47.089322+08:00",
            "basis": "misfiled", "reason": "r", "event_types": ["clinical.note.asserted"]
        })
    };
    assert!(super::parse_mark(&obj("undone")).is_err());
    let slip = super::parse_mark(&obj("left")).unwrap();
    assert_eq!(slip.kind, super::MarkKind::Left);
    assert!(slip.events.is_empty());
    assert_eq!(slip.mover_name, None);
    assert_eq!(
        slip.recorded_at.to_rfc3339(),
        "2026-12-02T20:43:47.089322+00:00"
    );
}

/// A whole object of `kind` as db/097 writes one, `events` included whatever the kind.
fn whole(kind: &str) -> serde_json::Value {
    serde_json::json!({
        "move": "01938a6e-0000-7000-8000-000000000001", "kind": kind,
        "mover_key": "k", "mover_name": "Dr Bea",
        "recorded_at": "2026-12-03T04:43:47.089322+08:00",
        "basis": "misfiled", "reason": "r",
        "events": ["01938a6e-0000-7000-8000-000000000002"],
        "event_types": ["clinical.note.asserted"]
    })
}

fn without(kind: &str, key: &str) -> serde_json::Value {
    let mut v = whole(kind);
    v.as_object_mut().unwrap().remove(key);
    v
}

fn with(kind: &str, key: &str, value: serde_json::Value) -> serde_json::Value {
    let mut v = whole(kind);
    v[key] = value;
    v
}

const KINDS: [&str; 4] = ["arrived", "left", "waiting-here", "waiting-to-arrive"];

#[test]
fn every_kind_must_say_its_event_types() {
    for kind in KINDS {
        assert!(
            super::parse_mark(&without(kind, "event_types")).is_err(),
            "{kind}"
        );
    }
}

#[test]
fn an_arrival_or_a_waiting_move_must_name_its_events() {
    for kind in ["arrived", "waiting-here"] {
        assert!(
            super::parse_mark(&without(kind, "events")).is_err(),
            "{kind}"
        );
    }
}

/// A slip and a line waiting to arrive name no event: an `events` key on one is never read.
#[test]
fn a_slip_or_a_line_waiting_to_arrive_reads_no_events() {
    for kind in ["left", "waiting-to-arrive"] {
        let mark = super::parse_mark(&whole(kind)).unwrap();
        assert!(mark.events.is_empty(), "{kind}");
    }
}

#[test]
fn an_element_that_is_not_a_string_is_an_error() {
    for kind in KINDS {
        let bad = with(
            kind,
            "event_types",
            serde_json::json!(["clinical.note.asserted", 1]),
        );
        assert!(super::parse_mark(&bad).is_err(), "{kind}");
        let bad = with(
            kind,
            "event_types",
            serde_json::json!("clinical.note.asserted"),
        );
        assert!(super::parse_mark(&bad).is_err(), "{kind}: not an array");
    }
    for kind in ["arrived", "waiting-here"] {
        let bad = with(kind, "events", serde_json::json!([null]));
        assert!(super::parse_mark(&bad).is_err(), "{kind}");
    }
}

/// `mover_name` is NULL when this node cannot name the key; a missing key or a non-string is
/// an error, never "someone not enrolled at this node".
#[test]
fn a_mover_name_is_null_or_a_string_and_never_missing() {
    for kind in KINDS {
        let named = super::parse_mark(&whole(kind)).unwrap();
        assert_eq!(named.mover_name.as_deref(), Some("Dr Bea"), "{kind}");
        let null = super::parse_mark(&with(kind, "mover_name", serde_json::Value::Null));
        assert_eq!(null.unwrap().mover_name, None, "{kind}");
        assert!(
            super::parse_mark(&without(kind, "mover_name")).is_err(),
            "{kind}: missing"
        );
        let number = with(kind, "mover_name", serde_json::json!(1));
        assert!(super::parse_mark(&number).is_err(), "{kind}: not a string");
    }
}

/// The mover's key is what "only the mover" is asked with: missing is an error.
#[test]
fn a_mark_carries_the_movers_key_and_needs_it() {
    for kind in KINDS {
        let mark = super::parse_mark(&whole(kind)).unwrap();
        assert_eq!(mark.mover_key, "k", "{kind}");
        assert!(
            super::parse_mark(&without(kind, "mover_key")).is_err(),
            "{kind}: missing"
        );
    }
}

/// Every parse failure says it came from the marks read, so the pane's "Could not read the
/// notes" names the read that failed (db_errors_stay_legible's rule for the DB call).
#[test]
fn a_bad_value_names_the_marks_read() {
    for (key, value) in [
        ("move", serde_json::json!("not-a-uuid")),
        ("recorded_at", serde_json::json!("yesterday")),
        ("events", serde_json::json!(["not-a-uuid"])),
    ] {
        let err = super::parse_mark(&with("arrived", key, value)).unwrap_err();
        assert!(
            format!("{err:#}").contains("cairn_reattribution_marks"),
            "{key}: {err:#}"
        );
    }
}

/// A countersigner without the time the move took effect is an error, never a mark drawn
/// with a guessed time; all three keys absent is no countersigner. The name is text or JSON
/// null (this node cannot name the key), never missing; a lone `in_effect_at` is an error.
#[test]
fn a_key_without_its_time_is_an_error() {
    let signed = |mut v: serde_json::Value| {
        v["countersigner_key"] = "k2".into();
        v["countersigner_name"] = "Dr Cid".into();
        v["in_effect_at"] = "2026-12-03T04:50:00+08:00".into();
        v
    };
    for kind in ["arrived", "left"] {
        assert_eq!(super::parse_mark(&whole(kind)).unwrap().countersigned, None);
        let cs = super::parse_mark(&signed(whole(kind)))
            .unwrap()
            .countersigned;
        let cs = cs.unwrap();
        assert_eq!(cs.name.as_deref(), Some("Dr Cid"), "{kind}");
        assert_eq!(cs.in_effect_at.to_rfc3339(), "2026-12-02T20:50:00+00:00");
        let mut null = signed(whole(kind));
        null["countersigner_name"] = serde_json::Value::Null;
        let cs = super::parse_mark(&null).unwrap().countersigned.unwrap();
        assert_eq!(cs.name, None, "{kind}: a key this node cannot name");
        for key in ["in_effect_at", "countersigner_name"] {
            let mut v = signed(whole(kind));
            v.as_object_mut().unwrap().remove(key);
            assert!(super::parse_mark(&v).is_err(), "{kind} without {key}");
        }
        let mut lone = whole(kind);
        lone["in_effect_at"] = "2026-12-03T04:50:00+08:00".into();
        assert!(
            super::parse_mark(&lone).is_err(),
            "{kind}: a lone in_effect_at"
        );
    }
}

#[test]
fn an_event_that_is_not_a_uuid_is_an_error() {
    for kind in ["arrived", "waiting-here"] {
        let bad = with(kind, "events", serde_json::json!(["not-a-uuid"]));
        assert!(super::parse_mark(&bad).is_err(), "{kind}");
    }
}

#[test]
fn the_words_are_the_windows() {
    let words: Vec<&str> = [
        StatementKind::Note,
        StatementKind::AllergyLine,
        StatementKind::AllergyNone,
        StatementKind::MedicationLine,
        StatementKind::DemographicEntry,
        StatementKind::Record,
    ]
    .map(StatementKind::words)
    .to_vec();
    assert_eq!(
        words,
        [
            "A note",
            "An allergy line",
            "A \"none known\" allergy statement",
            "A medication line",
            "A demographic entry",
            "A record"
        ]
    );
}
