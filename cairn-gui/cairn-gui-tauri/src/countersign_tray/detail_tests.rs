//! [`drawable`], without a database: each refusal, the order they are checked in, and what counts
//! as drawn.
use super::*;
use crate::countersign_tray::view::{not_drawn, NOT_SHOWN};

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

/// The NOT_DRAWN sentence, verbatim from the plan, for each kind: the kind's own words
/// (`StatementKind::words`), lowercased.
#[test]
fn each_kind_has_its_not_drawn_sentence() {
    use StatementKind::*;
    for kind in [Note, AllergyLine, MedicationLine, DemographicEntry, Record] {
        let expected = "This window cannot show {kind} yet, so it cannot be countersigned here. \
             Decline it, or countersign it at the node's command line."
            .replace("{kind}", &kind.words().to_lowercase());
        assert_eq!(not_drawn(kind), expected);
    }
    assert_eq!(
        not_drawn(MedicationLine),
        "This window cannot show a medication line yet, so it cannot be countersigned here. \
         Decline it, or countersign it at the node's command line."
    );
}

/// A kind this window does not draw is refused in its own words, before anything else is asked:
/// a medication move whose statement also changed, and of which nothing was drawn, reads
/// NOT_DRAWN.
#[test]
fn a_kind_not_drawn_is_refused_first() {
    let events = [id(1), id(2)];
    for kind in [
        StatementKind::MedicationLine,
        StatementKind::DemographicEntry,
        StatementKind::Record,
    ] {
        assert_eq!(
            drawable(kind, &events, &[id(1)], &[], &[], false),
            Err(not_drawn(kind))
        );
    }
}

/// An event the node does not hold or cannot read is NOT_READABLE, even when the statement also
/// changed (the node cannot say what it does not hold changed).
#[test]
fn an_unreadable_event_is_refused_before_a_change() {
    let events = [id(1), id(2)];
    assert_eq!(
        drawable(StatementKind::Note, &events, &[id(1)], &[id(1)], &[], false),
        Err(NOT_READABLE)
    );
}

/// The statement grew (an addendum signed) or shrank since the move was filed: CHANGED, even
/// when the new part was not drawn.
#[test]
fn a_statement_that_changed_is_refused() {
    let events = [id(1), id(2)];
    let grown = [id(1), id(2), id(3)];
    assert_eq!(
        drawable(
            StatementKind::Note,
            &events,
            &grown,
            &[id(1)],
            &[id(2)],
            true
        ),
        Err(CHANGED)
    );
    assert_eq!(
        drawable(StatementKind::Note, &events, &[id(1)], &[id(1)], &[], true),
        Err(CHANGED)
    );
    // No statement now (the event reads under another chart, or not at all): changed.
    assert_eq!(
        drawable(StatementKind::AllergyLine, &events, &[], &events, &[], true),
        Err(CHANGED)
    );
}

/// An event that is held and readable, in the statement, but neither drawn nor shown through a
/// drawn row is NOT_SHOWN: the countersigner could not see it.
#[test]
fn an_event_not_drawn_is_refused() {
    let events = [id(1), id(2)];
    assert_eq!(
        drawable(StatementKind::Note, &events, &events, &[id(1)], &[], true),
        Err(NOT_SHOWN)
    );
}

/// A note part drawn with its co-signature (a vouch, shown in the part's byline): countersigned.
#[test]
fn a_note_with_a_vouch_covered_through_its_part_is_drawable() {
    let events = [id(1), id(2), id(3)];
    assert_eq!(
        drawable(
            StatementKind::Note,
            &events,
            &events,
            &[id(1), id(2)],
            &[id(3)],
            true
        ),
        Ok(())
    );
}

/// An allergy line drawn with its de-label (shown through the line it targets): countersigned.
#[test]
fn an_allergy_line_with_a_delabel_covered_through_its_target_is_drawable() {
    let events = [id(5), id(9)];
    assert_eq!(
        drawable(
            StatementKind::AllergyLine,
            &events,
            &events,
            &[id(5)],
            &[id(9)],
            true
        ),
        Ok(())
    );
}

/// The sets are compared as sets: the node sorts the statement, the move keeps its own order.
#[test]
fn sets_are_compared_regardless_of_order() {
    let events = [id(3), id(1), id(2)];
    let now = [id(1), id(2), id(3)];
    assert_eq!(
        drawable(
            StatementKind::Note,
            &events,
            &now,
            &[id(2), id(3), id(1)],
            &[],
            true
        ),
        Ok(())
    );
}
