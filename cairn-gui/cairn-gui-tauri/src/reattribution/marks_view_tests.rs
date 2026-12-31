//! Tests for `marks_view.rs`: every sentence verbatim, an unenrolled mover, which compound a mark
//! sits on, the statement's kind in a slip, and that what reaches the webview for a slip or a
//! waiting line holds no uuid but the move's own.
use super::*;
use cairn_node::reattribution_marks::Countersigned;
use chrono::{DateTime, FixedOffset, Utc};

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

#[test]
fn each_sentence_is_the_windows() {
    let marks = [
        mark(MarkKind::Arrived, 90, &[1]),
        mark(MarkKind::WaitingHere, 91, &[2]),
    ];
    let here = compound_marks(&[id(1)], &marks, &bne(), nov(3));
    let moved = here.moved_here.expect("arrived");
    assert_eq!(
        moved.words,
        "Moved here from another patient's chart by Dr Bea, 03:40."
    );
    assert_eq!(moved.reason, "Filed in the wrong chart");
    assert!(here.move_waiting.is_none());

    let waiting = compound_marks(&[id(2)], &marks, &bne(), nov(3))
        .move_waiting
        .expect("waiting");
    assert_eq!(
        waiting.words,
        "Waiting for a second signature before it moves to another patient's chart. \
         Filed by Dr Bea, 03:40."
    );
    assert_eq!(waiting.move_id, id(91).to_string());

    let beside = move_marks_view(
        &[
            mark(MarkKind::Left, 92, &[]),
            mark(MarkKind::WaitingToArrive, 93, &[]),
        ],
        &bne(),
        nov(3),
    );
    assert_eq!(
        beside.slips[0].words,
        "A note was moved to another patient's chart by Dr Bea, 03:40."
    );
    assert_eq!(beside.slips[0].reason, "Filed in the wrong chart");
    assert_eq!(
        beside.arriving,
        [
            "A note is waiting to be moved here from another patient's chart. Filed by Dr Bea, \
          03:40."
        ]
    );
}

/// The time is the notes' own words: another day carries its date.
#[test]
fn another_day_carries_its_date() {
    let slips = move_marks_view(&[mark(MarkKind::Left, 92, &[])], &bne(), nov(5)).slips;
    assert_eq!(
        slips[0].words,
        "A note was moved to another patient's chart by Dr Bea, 3 Nov 03:40."
    );
}

#[test]
fn a_mover_this_node_cannot_name() {
    assert_eq!(mover_words(Some("Dr Bea")), "Dr Bea");
    assert_eq!(mover_words(None), "someone not enrolled at this node");
    let mut m = mark(MarkKind::Arrived, 90, &[1]);
    m.mover_name = None;
    let moved = compound_marks(&[id(1)], &[m], &bne(), nov(3)).moved_here;
    assert_eq!(
        moved.unwrap().words,
        "Moved here from another patient's chart by someone not enrolled at this node, 03:40."
    );
}

/// A move names every event of the statement; the compound shows the root and its addenda. A
/// mark naming only the addendum's id is still this compound's; one naming none of its parts is
/// not.
#[test]
fn a_mark_sits_on_the_compound_holding_any_of_its_events() {
    let parts = [id(1), id(2)];
    let marks = [
        mark(MarkKind::Arrived, 90, &[2]),
        mark(MarkKind::WaitingHere, 91, &[3, 2]),
    ];
    let both = compound_marks(&parts, &marks, &bne(), nov(3));
    assert!(both.moved_here.is_some());
    assert!(both.move_waiting.is_some());
    let neither = compound_marks(&[id(4)], &marks, &bne(), nov(3));
    assert!(neither.moved_here.is_none());
    assert!(neither.move_waiting.is_none());
}

/// A slip says what moved: a note, or "A record" when the types are not one kind.
#[test]
fn a_slip_names_the_kind_of_statement() {
    let mut other = mark(MarkKind::Left, 92, &[]);
    other.event_types = vec!["clinical.note.asserted".into(), "x.unknown".into()];
    let slips = move_marks_view(&[mark(MarkKind::Left, 91, &[]), other], &bne(), nov(3)).slips;
    assert!(
        slips[0].words.starts_with("A note was moved"),
        "{}",
        slips[0].words
    );
    assert!(
        slips[1].words.starts_with("A record was moved"),
        "{}",
        slips[1].words
    );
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

/// Chart A never names chart B: what is serialised for a slip and a waiting line holds no uuid
/// but the slip's own move id, even when the node's mark carried event ids.
#[test]
fn a_slip_and_an_arriving_line_carry_no_uuid_but_the_move() {
    let mut slip = mark(MarkKind::Left, 92, &[]);
    slip.events = vec![id(7)]; // the node never sends these; the view must not pass them on
    let mut arriving = mark(MarkKind::WaitingToArrive, 93, &[]);
    arriving.events = vec![id(8)];
    let view = move_marks_view(&[slip, arriving], &bne(), nov(3));
    let slips = serde_json::to_string(&view.slips).unwrap();
    assert_eq!(uuids_in(&slips), [id(92).to_string()]);
    let lines = serde_json::to_string(&view.arriving).unwrap();
    assert!(uuids_in(&lines).is_empty(), "{lines}");
}

/// The marks the compound does not hold stay beside it; the ones it holds are not repeated
/// beside it.
#[test]
fn the_marks_on_a_note_are_not_repeated_beside_the_notes() {
    let view = move_marks_view(
        &[
            mark(MarkKind::Arrived, 90, &[1]),
            mark(MarkKind::WaitingHere, 91, &[1]),
        ],
        &bne(),
        nov(3),
    );
    assert!(view.slips.is_empty());
    assert!(view.arriving.is_empty());
}

/// A countersigned move (slice 5b-2, #1295): the arrived mark and the slip name the countersigner,
/// and say since when the statement has been on, or gone from, this chart (`in_effect_at`: the
/// time this node can vouch for), never when anyone signed. A countersigner this node cannot name
/// reads as one not enrolled here. `countersigned == None` is unchanged
/// (`each_sentence_is_the_windows`).
#[test]
fn a_countersigned_move_names_its_countersigner_and_since_when() {
    let countersigned = |kind, name: Option<&str>| Mark {
        countersigned: Some(Countersigned {
            name: name.map(str::to_string),
            in_effect_at: "2026-11-02T17:50:00Z".parse().unwrap(),
        }),
        ..mark(kind, 90, &[1])
    };
    let here = compound_marks(
        &[id(1)],
        &[countersigned(MarkKind::Arrived, Some("Dr Cid"))],
        &bne(),
        nov(3),
    );
    assert_eq!(
        here.moved_here.expect("arrived").words,
        "Moved here from another patient's chart by Dr Bea, filed 03:40; countersigned by Dr Cid. \
         On this chart since 03:50."
    );
    let slips = move_marks_view(&[countersigned(MarkKind::Left, None)], &bne(), nov(3)).slips;
    assert_eq!(
        slips[0].words,
        "A note was moved to another patient's chart by Dr Bea, filed 03:40; countersigned by \
         someone not enrolled at this node. Gone from this chart since 03:50."
    );
}

/// `m` about one allergy line instead of a note.
fn of_an_allergy(m: Mark) -> Mark {
    Mark {
        event_types: vec!["clinical.allergy.asserted".into()],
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
