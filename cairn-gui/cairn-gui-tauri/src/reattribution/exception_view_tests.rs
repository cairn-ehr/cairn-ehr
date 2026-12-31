//! Tests for `exception_view.rs`: every sentence of the design's table verbatim (section 4 of
//! "Design — 5b-2"), both forms of the countersign clause, the uncounted tail present and absent,
//! a key this node cannot name, where a mark is drawn (on a note or beside the notes), and that
//! the mover's reason never reaches a sentence. Pure: a fixed zone and `today`, as
//! `marks_view_tests.rs`.
use super::*;
use cairn_node::reattribution_exception_marks::{NamingCountersign, Signed};
use chrono::{DateTime, FixedOffset, Utc};

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

/// Brisbane, as the notes tests read time.
pub(crate) fn bne() -> FixedOffset {
    FixedOffset::east_opt(10 * 3600).unwrap()
}

pub(crate) fn nov3() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, 3).unwrap()
}

/// `hh:mm` on 3 Nov 2026 in Brisbane (the day before, in UTC).
pub(crate) fn bne_at(hh_mm: &str) -> DateTime<Utc> {
    let t = chrono::NaiveTime::parse_from_str(hh_mm, "%H:%M").unwrap();
    nov3()
        .and_time(t)
        .and_local_timezone(bne())
        .unwrap()
        .to_utc()
}

const REASON: &str = "Filed in the wrong chart";

/// A mark of `kind` on move `move_id` about `events` of note types: filed by Dr Bea at 03:40; the
/// three withdrawn kinds withdrawn by Dr Eve at 04:10; `Returned` and `TakenBack` countersigned
/// (counted) by Dr Cid at 03:50, as the database always names them; the uncounted two with no
/// countersign. Each test changes what it is about.
pub(crate) fn mark(kind: ExceptionKind, move_id: u128, events: &[u128]) -> ExceptionMark {
    use ExceptionKind::*;
    ExceptionMark {
        move_id: id(move_id),
        kind,
        mover_key: "k".into(),
        mover_name: Some("Dr Bea".into()),
        recorded_at: bne_at("03:40"),
        reason: REASON.into(),
        events: events.iter().copied().map(id).collect(),
        event_types: vec![
            "clinical.note.asserted".into(),
            "clinical.note-attestation.asserted".into(),
        ],
        withdrawn: matches!(kind, Declined | Returned | TakenBack).then(|| Signed {
            name: Some("Dr Eve".into()),
            recorded_at: bne_at("04:10"),
        }),
        countersign: matches!(kind, Returned | TakenBack).then(|| counted(true)),
    }
}

/// Dr Cid's countersign at 03:50, counting or not.
fn counted(counts: bool) -> NamingCountersign {
    NamingCountersign {
        name: Some("Dr Cid".into()),
        recorded_at: bne_at("03:50"),
        counts,
    }
}

/// `m` with a countersign that does not count (signed with a key of the mover's own).
pub(crate) fn uncounted(mut m: ExceptionMark) -> ExceptionMark {
    m.countersign = Some(counted(false));
    m
}

/// The on-note view of `m` on the compound whose one part is `id(1)`.
fn on_note(m: ExceptionMark) -> CompoundExceptions {
    compound_exceptions(&[id(1)], &[m], &bne(), nov3())
}

/// The words of `m` as the one line beside the notes, with nothing shown.
fn beside(m: ExceptionMark) -> String {
    let lines = exception_lines(&[m], &[], &bne(), nov3());
    assert_eq!(lines.len(), 1);
    lines.into_iter().next().unwrap().words
}

#[test]
fn declined_on_the_note() {
    let v = on_note(mark(ExceptionKind::Declined, 90, &[1]));
    assert_eq!(
        v.move_declined.expect("declined").words,
        "Not moved to another patient's chart: the move was declined by Dr Eve (recorded here \
         04:10). Filed by Dr Bea, 03:40."
    );
}

#[test]
fn declined_beside_the_notes() {
    assert_eq!(
        beside(mark(ExceptionKind::Declined, 90, &[1])),
        "A note was not moved to another patient's chart: the move was declined by Dr Eve \
         (recorded here 04:10). Filed by Dr Bea, 03:40."
    );
}

/// `C1` counted, on the note.
#[test]
fn returned_on_the_note() {
    let v = on_note(mark(ExceptionKind::Returned, 90, &[1]));
    assert_eq!(
        v.move_returned.expect("returned").words,
        "Not moved to another patient's chart: the move was countersigned by Dr Cid (recorded \
         here 03:50) and withdrawn by Dr Eve (recorded here 04:10). A withdrawal overrides a \
         countersignature. This note may have been readable on the other chart in between. Filed \
         by Dr Bea, 03:40."
    );
}

/// `C1` not counted, beside the notes: no name is joined, it is the mover's.
#[test]
fn returned_beside_the_notes_with_a_countersign_that_does_not_count() {
    assert_eq!(
        beside(uncounted(mark(ExceptionKind::Returned, 90, &[1]))),
        "A note was not moved to another patient's chart: the move was countersigned with \
         a key of the mover's own (recorded here 03:50), which does not count, and withdrawn \
         by Dr Eve (recorded here 04:10). A withdrawal overrides a countersignature. It may \
         have been readable on the other chart in between. Filed by Dr Bea, 03:40."
    );
}

/// `C1` not counted, on the note.
#[test]
fn returned_on_the_note_with_a_countersign_that_does_not_count() {
    let v = on_note(uncounted(mark(ExceptionKind::Returned, 90, &[1])));
    assert_eq!(
        v.move_returned.expect("returned").words,
        "Not moved to another patient's chart: the move was countersigned with a key of the \
         mover's own (recorded here 03:50), which does not count, and withdrawn by Dr Eve \
         (recorded here 04:10). A withdrawal overrides a countersignature. This note may have \
         been readable on the other chart in between. Filed by Dr Bea, 03:40."
    );
}

/// `C1` counted, beside the notes.
#[test]
fn returned_beside_the_notes() {
    assert_eq!(
        beside(mark(ExceptionKind::Returned, 90, &[1])),
        "A note was not moved to another patient's chart: the move was countersigned by Dr Cid \
         (recorded here 03:50) and withdrawn by Dr Eve (recorded here 04:10). A withdrawal \
         overrides a countersignature. It may have been readable on the other chart in between. \
         Filed by Dr Bea, 03:40."
    );
}

/// Both forms of `C1` on the taken-back line.
#[test]
fn taken_back() {
    assert_eq!(
        beside(mark(ExceptionKind::TakenBack, 90, &[])),
        "A note moved here from another patient's chart is not on this chart: the move was \
         countersigned by Dr Cid (recorded here 03:50) and withdrawn by Dr Eve (recorded here \
         04:10). A withdrawal overrides a countersignature. It may have been readable here in \
         between."
    );
    assert_eq!(
        beside(uncounted(mark(ExceptionKind::TakenBack, 90, &[]))),
        "A note moved here from another patient's chart is not on this chart: the move was \
         countersigned with a key of the mover's own (recorded here 03:50), which does not \
         count, and withdrawn by Dr Eve (recorded here 04:10). A withdrawal overrides a \
         countersignature. It may have been readable here in between."
    );
}

/// No countersign names the move: no `U1`. One that does not count: `U1`.
#[test]
fn arrived_uncounted_on_the_note() {
    let plain = on_note(mark(ExceptionKind::ArrivedUncounted, 90, &[1]));
    assert_eq!(
        plain.moved_here_uncounted.expect("arrived").words,
        "Moved here from another patient's chart by Dr Bea, filed 03:40. This node holds no \
         second signature that counts for this move, so it may be returned to the other chart."
    );
    let with = on_note(uncounted(mark(ExceptionKind::ArrivedUncounted, 90, &[1])));
    assert_eq!(
        with.moved_here_uncounted.expect("arrived").words,
        "Moved here from another patient's chart by Dr Bea, filed 03:40. This node holds no \
         second signature that counts for this move, so it may be returned to the other chart. \
         It was countersigned with a key of the mover's own (recorded here 03:50), which does \
         not count."
    );
}

#[test]
fn arrived_uncounted_beside_the_notes() {
    assert_eq!(
        beside(mark(ExceptionKind::ArrivedUncounted, 90, &[1])),
        "A note was moved here from another patient's chart by Dr Bea, filed 03:40. This node \
         holds no second signature that counts for this move, so it may be returned to the other \
         chart."
    );
    assert_eq!(
        beside(uncounted(mark(ExceptionKind::ArrivedUncounted, 90, &[1]))),
        "A note was moved here from another patient's chart by Dr Bea, filed 03:40. This node \
         holds no second signature that counts for this move, so it may be returned to the other \
         chart. It was countersigned with a key of the mover's own (recorded here 03:50), \
         which does not count."
    );
}

#[test]
fn left_uncounted() {
    assert_eq!(
        beside(mark(ExceptionKind::LeftUncounted, 90, &[])),
        "A note was moved to another patient's chart by Dr Bea, filed 03:40. This node holds no \
         second signature that counts for this move, so it may be returned to this chart."
    );
    assert_eq!(
        beside(uncounted(mark(ExceptionKind::LeftUncounted, 90, &[]))),
        "A note was moved to another patient's chart by Dr Bea, filed 03:40. This node holds no \
         second signature that counts for this move, so it may be returned to this chart. It was \
         countersigned with a key of the mover's own (recorded here 03:50), which does not \
         count."
    );
}

/// Controller ruling 1: `U1` says the countersign does not count, so a countersign that DOES
/// count on an uncounted mark (a counted countersign, then a withdrawal, with the overlay rows
/// still standing: a state no door of this node reaches, which db/098 handles defensively) adds
/// no clause at all, rather than a false one.
#[test]
fn a_counting_countersign_on_an_uncounted_mark_adds_no_clause() {
    let mut arrived = mark(ExceptionKind::ArrivedUncounted, 90, &[1]);
    arrived.countersign = Some(counted(true));
    let words = on_note(arrived).moved_here_uncounted.unwrap().words;
    assert!(words.ends_with("returned to the other chart."), "{words}");
    let mut left = mark(ExceptionKind::LeftUncounted, 91, &[]);
    left.countersign = Some(counted(true));
    let words = beside(left);
    assert!(words.ends_with("returned to this chart."), "{words}");
}

/// Review Focus 1: the mover (A), the countersigner (B) and the withdrawer (C), each in turn,
/// read as "someone not enrolled at this node" when this node cannot name the key.
#[test]
fn a_key_this_node_cannot_name_reads_as_not_enrolled() {
    const NOBODY: &str = "someone not enrolled at this node";
    let mut a = mark(ExceptionKind::Declined, 90, &[1]);
    a.mover_name = None;
    let words = beside(a);
    assert!(
        words.ends_with(&format!("Filed by {NOBODY}, 03:40.")),
        "{words}"
    );
    let mut b = mark(ExceptionKind::Returned, 90, &[1]);
    b.countersign.as_mut().unwrap().name = None;
    let words = beside(b);
    assert!(
        words.contains(&format!("countersigned by {NOBODY} (recorded here 03:50)")),
        "{words}"
    );
    let mut c = mark(ExceptionKind::TakenBack, 90, &[]);
    c.withdrawn.as_mut().unwrap().name = None;
    let words = beside(c);
    assert!(
        words.contains(&format!("withdrawn by {NOBODY} (recorded here 04:10)")),
        "{words}"
    );
}

/// Review Focus 3: a mark no shown note holds becomes one line, worded by its statement kind; one
/// whose event a shown note holds sits on that compound and gives no line; one whose events two
/// compounds hold sits on both and gives no line.
#[test]
fn a_mark_no_shown_note_holds_becomes_one_line() {
    let mut allergy = mark(ExceptionKind::Declined, 90, &[1, 2]);
    allergy.event_types = vec!["clinical.allergy.asserted".into()];
    let lines = exception_lines(std::slice::from_ref(&allergy), &[], &bne(), nov3());
    assert_eq!(lines.len(), 1);
    assert!(
        lines[0].words.starts_with("An allergy line was not moved"),
        "{}",
        lines[0].words
    );

    let one_shown = [vec![id(2)]];
    let marks = std::slice::from_ref(&allergy);
    assert!(exception_lines(marks, &one_shown, &bne(), nov3()).is_empty());
    let on = compound_exceptions(&[id(2)], marks, &bne(), nov3());
    assert!(on.move_declined.is_some());
    assert!(compound_exceptions(&[id(3)], marks, &bne(), nov3())
        .move_declined
        .is_none());

    let both_shown = [vec![id(1), id(2)]];
    assert!(exception_lines(marks, &both_shown, &bne(), nov3()).is_empty());
    for part in [id(1), id(2)] {
        let on = compound_exceptions(&[part], marks, &bne(), nov3());
        assert!(on.move_declined.is_some(), "{part}");
    }
}

/// More than one mark of a kind can name a compound: the newest, by when the move was recorded
/// here, is the one the note draws. (Two naming the SAME event, as here, is a state db/098 does
/// not send: its lifetime rule keeps only the newer move's mark.)
#[test]
fn the_newest_of_a_kind_wins_on_a_note() {
    let older = mark(ExceptionKind::Declined, 90, &[1]);
    let mut newer = mark(ExceptionKind::Declined, 91, &[1]);
    newer.mover_name = Some("Dr Sue".into());
    newer.recorded_at = bne_at("03:45");
    for marks in [[older.clone(), newer.clone()], [newer, older]] {
        let words = compound_exceptions(&[id(1)], &marks, &bne(), nov3())
            .move_declined
            .unwrap()
            .words;
        assert!(words.ends_with("Filed by Dr Sue, 03:45."), "{words}");
    }
}

/// Two moves can each name a different part of one compound note (a peer's move names any
/// subset of a statement). The note draws the newest of a kind; the other is not dropped, it
/// becomes a line beside the notes (#1311): a dropped mark hides a move.
#[test]
fn a_second_mark_on_another_part_of_a_note_becomes_a_line() {
    let root = mark(ExceptionKind::Declined, 90, &[1]);
    let mut addendum = mark(ExceptionKind::Declined, 91, &[2]);
    addendum.recorded_at = bne_at("03:45");
    let marks = [root, addendum];
    let note = vec![id(1), id(2)];
    let on = compound_exceptions(&note, &marks, &bne(), nov3());
    let drawn = on.move_declined.expect("the newest is on the note").words;
    assert!(drawn.ends_with("Filed by Dr Bea, 03:45."), "{drawn}");
    let lines = exception_lines(&marks, &[note], &bne(), nov3());
    assert_eq!(lines.len(), 1, "the older mark is beside the notes");
    assert!(
        lines[0].words.ends_with("Filed by Dr Bea, 03:40."),
        "{}",
        lines[0].words
    );
}

/// The taken-back line shows no reason and no move id: the reason was written about the other
/// chart's patient, and nothing on this chart can act on the move.
#[test]
fn a_taken_back_line_has_no_reason_and_no_move_id() {
    let lines = exception_lines(
        &[mark(ExceptionKind::TakenBack, 90, &[])],
        &[],
        &bne(),
        nov3(),
    );
    assert_eq!(lines[0].reason, None);
    assert_eq!(lines[0].move_id, None);
    // Always beside the notes, even holding an event a shown note holds (the node never sends
    // one): a dropped line would hide the move.
    for kind in [ExceptionKind::TakenBack, ExceptionKind::LeftUncounted] {
        let shown = [vec![id(1)]];
        let lines = exception_lines(&[mark(kind, 90, &[1])], &shown, &bne(), nov3());
        assert_eq!(lines.len(), 1, "{kind:?}");
    }
}

/// A left-uncounted line is the slip's place: it carries the reason and the move's id, as a slip
/// does. The other lines carry the reason and no move id (nothing on the chart acts on them).
#[test]
fn a_left_uncounted_line_has_both() {
    let lines = exception_lines(
        &[mark(ExceptionKind::LeftUncounted, 90, &[])],
        &[],
        &bne(),
        nov3(),
    );
    assert_eq!(lines[0].reason.as_deref(), Some(REASON));
    assert_eq!(lines[0].move_id, Some(id(90).to_string()));
    for kind in [
        ExceptionKind::Declined,
        ExceptionKind::Returned,
        ExceptionKind::ArrivedUncounted,
    ] {
        let lines = exception_lines(&[mark(kind, 91, &[1])], &[], &bne(), nov3());
        assert_eq!(lines[0].reason.as_deref(), Some(REASON), "{kind:?}");
        assert_eq!(lines[0].move_id, None, "{kind:?}");
    }
}

/// A peer's text is never joined into a window sentence: a reason holding a distinctive token is
/// absent from every `words`, on a note and beside the notes, for every kind.
#[test]
fn the_reason_is_never_in_the_words() {
    const TOKEN: &str = "QZXV-reason-token";
    let marks: Vec<ExceptionMark> = [
        ExceptionKind::Declined,
        ExceptionKind::Returned,
        ExceptionKind::TakenBack,
        ExceptionKind::ArrivedUncounted,
        ExceptionKind::LeftUncounted,
    ]
    .into_iter()
    .map(|kind| ExceptionMark {
        reason: TOKEN.into(),
        ..uncounted(mark(kind, 90, &[1]))
    })
    .collect();
    let on = compound_exceptions(&[id(1)], &marks, &bne(), nov3());
    let mut words: Vec<String> = [on.move_declined, on.move_returned, on.moved_here_uncounted]
        .into_iter()
        .map(|v| v.expect("each on-note kind").words)
        .collect();
    let lines = exception_lines(&marks, &[], &bne(), nov3());
    assert_eq!(lines.len(), 5);
    words.extend(lines.into_iter().map(|l| l.words));
    for w in words {
        assert!(!w.contains(TOKEN), "{w}");
    }
}
