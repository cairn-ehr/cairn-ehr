//! Tests for `marks_view.rs`: every sentence verbatim, for a note and for an allergy line; a mover
//! or countersigner this node cannot name; a time on another day. That no sentence holds the
//! mover's reason is pinned for both mark types in `exception_view_tests.rs`, and what reaches the
//! webview beside a sentence in `record_status/view_tests.rs`.
use super::*;
use cairn_node::reattribution_marks::Countersigned;
use chrono::FixedOffset;
use uuid::Uuid;

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

/// Brisbane, as the notes tests read time.
pub(crate) fn bne() -> FixedOffset {
    FixedOffset::east_opt(10 * 3600).unwrap()
}

fn nov(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, d).unwrap()
}

/// 3 Nov 2026 03:40 in Brisbane.
fn at() -> DateTime<Utc> {
    "2026-11-02T17:40:00Z".parse().unwrap()
}

/// A mark of `kind` by Dr Bea, recorded `at()`, about `events` of note types (none for the two
/// kinds the node hands over without events).
pub(crate) fn mark(kind: MarkKind, move_id: u128, events: &[u128]) -> Mark {
    Mark {
        move_id: id(move_id),
        kind,
        mover_key: "k".into(),
        mover_name: Some("Dr Bea".into()),
        recorded_at: at(),
        reason: "Filed in the wrong chart".into(),
        events: events.iter().copied().map(id).collect(),
        event_types: vec![
            "clinical.note.asserted".into(),
            "clinical.note-attestation.asserted".into(),
        ],
        countersigned: None,
    }
}

/// Every uuid-shaped run of 36 characters in `text`.
pub(crate) fn uuids_in(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    chars
        .windows(36)
        .map(|w| w.iter().collect::<String>())
        .filter(|w| Uuid::parse_str(w).is_ok())
        .collect()
}

/// The event types of one allergy line, for a mark that is not about a note.
pub(crate) fn allergy_types() -> Vec<String> {
    vec!["clinical.allergy.asserted".into()]
}

/// `m` about one allergy line instead of a note.
fn of_an_allergy(m: Mark) -> Mark {
    Mark {
        event_types: allergy_types(),
        ..m
    }
}

/// `m` countersigned by `name`, in effect here since 03:50.
pub(crate) fn countersigned_by(m: Mark, name: Option<&str>) -> Mark {
    Mark {
        countersigned: Some(Countersigned {
            name: name.map(str::to_string),
            in_effect_at: "2026-11-02T17:50:00Z".parse().unwrap(),
        }),
        ..m
    }
}

/// The record status's sentence of each kind (slice 5c-1's table), for a note and for an allergy
/// line: always led by the statement's kind.
#[test]
fn each_mark_has_its_sentence_led_by_its_kind() {
    for (kind, note, allergy) in [
        (
            MarkKind::Arrived,
            "A note was moved here from another patient's chart by Dr Bea, recorded here 03:40.",
            "An allergy line was moved here from another patient's chart by Dr Bea, recorded here \
             03:40.",
        ),
        (
            MarkKind::Left,
            "A note was moved to another patient's chart by Dr Bea, recorded here 03:40.",
            "An allergy line was moved to another patient's chart by Dr Bea, recorded here 03:40.",
        ),
        (
            MarkKind::WaitingHere,
            "A note is waiting for a second signature before it moves to another patient's chart. \
             Filed by Dr Bea, recorded here 03:40.",
            "An allergy line is waiting for a second signature before it moves to another \
             patient's chart. Filed by Dr Bea, recorded here 03:40.",
        ),
        (
            MarkKind::WaitingToArrive,
            "A note is waiting to be moved here from another patient's chart. Filed by Dr Bea, \
             recorded here 03:40.",
            "An allergy line is waiting to be moved here from another patient's chart. Filed by \
             Dr Bea, recorded here 03:40.",
        ),
    ] {
        let m = mark(kind, 90, &[]);
        assert_eq!(mark_words(&m, &bne(), nov(3)), note);
        assert_eq!(mark_words(&of_an_allergy(m), &bne(), nov(3)), allergy);
    }
}

/// Both countersigned forms: the second time is when this node held BOTH signatures, the only
/// thing it can vouch for, never when anyone signed.
#[test]
fn a_countersigned_move_says_when_both_signatures_were_recorded() {
    let arrived = countersigned_by(mark(MarkKind::Arrived, 90, &[1]), Some("Dr Cid"));
    assert_eq!(
        mark_words(&arrived, &bne(), nov(3)),
        "A note was moved here from another patient's chart by Dr Bea, recorded here 03:40; \
         countersigned by Dr Cid. Both signatures were recorded here by 03:50."
    );
    let left = of_an_allergy(countersigned_by(mark(MarkKind::Left, 90, &[]), None));
    assert_eq!(
        mark_words(&left, &bne(), nov(3)),
        "An allergy line was moved to another patient's chart by Dr Bea, recorded here 03:40; \
         countersigned by someone not enrolled at this node. Both signatures were recorded here \
         by 03:50."
    );
}

/// A mover this node cannot name, and a time on another day.
#[test]
fn an_unnamed_mover_and_another_day_still_read_as_a_sentence() {
    let mut m = mark(MarkKind::WaitingToArrive, 90, &[]);
    m.mover_name = None;
    assert_eq!(
        mark_words(&m, &bne(), nov(5)),
        "A note is waiting to be moved here from another patient's chart. Filed by someone not \
         enrolled at this node, recorded here 3 Nov 03:40."
    );
}
