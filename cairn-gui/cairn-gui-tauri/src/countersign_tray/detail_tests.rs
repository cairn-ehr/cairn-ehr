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
    for kind in [
        Note,
        AllergyLine,
        AllergyNone,
        MedicationLine,
        DemographicEntry,
        Record,
    ] {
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

/// A "none known" statement is drawn by the allergy pane's read, so it is judged as a line is.
#[test]
fn a_none_known_statement_is_judged_as_an_allergy_line_is() {
    let ev = [id(5), id(9)];
    type Case<'a> = (&'a [Uuid], &'a [Uuid], &'a [Uuid], bool);
    let cases: [Case; 4] = [
        (&ev, &ev[..1], &ev[1..], true),
        (&ev, &ev[..1], &[], true),
        (&ev[..1], &ev, &[], true),
        (&ev, &ev, &[], false),
    ];
    for (now, drawn, covered, readable) in cases {
        let judged = |kind| drawable(kind, &ev, now, drawn, covered, readable);
        assert_eq!(
            judged(StatementKind::AllergyNone),
            judged(StatementKind::AllergyLine)
        );
    }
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

/// Over-coverage, the false-positive direction: the pane's own fold over hand-built rows, through
/// [`allergy_drawing`] and [`pane`]. A row the pane does not word must leave the move NOT_SHOWN.
mod allergy_coverage {
    use super::*;
    use crate::allergy_pane::pane;
    use cairn_medication_view::ChartSet;
    use cairn_node::allergy::read::{
        AllergyRow, ChallengeRow, KeyState, PatientAllergies, RetractionRow,
    };
    use std::collections::HashMap;

    const CHART: u128 = 1;

    fn at() -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::from_timestamp(1_762_600_000, 0).unwrap()
    }

    /// Entry `n`, correcting `corrects` when given; its HLC counter is `n`, so a larger id is later.
    fn entry(n: u128, corrects: Option<u128>) -> AllergyRow {
        AllergyRow {
            event_id: id(n),
            chart: id(CHART),
            allergen_kind: "drug".into(),
            term: "penicillin".into(),
            kind: "allergy".into(),
            category: "rash".into(),
            reaction_text: corrects.map(|_| "hives".into()),
            onset_precision: "not-known".into(),
            onset_value: None,
            source: "patient-stated".into(),
            recorded_at: at(),
            hlc: (at().timestamp_millis(), n as i32),
            signer: Some("Dr Bea".into()),
            corrects: corrects.map(id),
            key: KeyState::Standing,
            coding: None,
        }
    }

    /// De-label `n` of entry `target`.
    fn delabel(n: u128, target: u128) -> ChallengeRow {
        ChallengeRow {
            event_id: id(n),
            chart: id(CHART),
            target: id(target),
            tolerated: "penicillin".into(),
            date_precision: "not-known".into(),
            date_value: None,
            text: None,
            recorded_at: at(),
            hlc: (at().timestamp_millis(), n as i32),
            signer: Some("Dr Bea".into()),
            key: KeyState::Standing,
        }
    }

    /// Withdrawal `n` of `target`.
    fn withdrawal(n: u128, target: u128) -> RetractionRow {
        RetractionRow {
            event_id: id(n),
            chart: id(CHART),
            target: id(target),
            text: Some("wrong patient".into()),
            recorded_at: at(),
            hlc: (at().timestamp_millis(), n as i32),
            signer: Some("Dr Bea".into()),
            key: KeyState::Standing,
        }
    }

    /// The verdict on a move of `events`, every one readable and the statement unchanged, as the
    /// pane over `a` draws it.
    fn verdict(a: &PatientAllergies, events: &[Uuid]) -> Result<(), &'static str> {
        let view = pane(a, &ChartSet::single(id(CHART)), &HashMap::new());
        let d = allergy_drawing(&view, events);
        drawable(
            StatementKind::AllergyLine,
            events,
            events,
            &d.drawn,
            &d.covered,
            true,
        )
    }

    fn allergies(
        entries: Vec<AllergyRow>,
        challenges: Vec<ChallengeRow>,
        retractions: Vec<RetractionRow>,
    ) -> PatientAllergies {
        PatientAllergies {
            entries,
            none: vec![],
            challenges,
            retractions,
            doubted_charts: vec![],
            unreadable: 0,
        }
    }

    /// The control: one de-label of a line is worded on its historical line, so it is shown.
    #[test]
    fn a_line_and_its_one_delabel_are_shown() {
        let a = allergies(vec![entry(10, None)], vec![delabel(30, 10)], vec![]);
        assert_eq!(verdict(&a, &[id(10), id(30)]), Ok(()));
    }

    /// (i) Two standing de-labels of one line: the pane words only the newer, so the older is not
    /// shown and the move cannot be countersigned here.
    #[test]
    fn an_older_delabel_a_newer_one_replaced_is_not_shown() {
        let a = allergies(
            vec![entry(10, None)],
            vec![delabel(30, 10), delabel(31, 10)],
            vec![],
        );
        assert_eq!(verdict(&a, &[id(10), id(30), id(31)]), Err(NOT_SHOWN));
    }

    /// (ii) An older version both withdrawn and de-labelled: its "Earlier:" line words only the
    /// withdrawal, so the de-label is not shown.
    #[test]
    fn a_delabel_the_earlier_line_does_not_word_is_not_shown() {
        let a = allergies(
            vec![entry(10, None), entry(11, Some(10))],
            vec![delabel(30, 10)],
            vec![withdrawal(40, 10)],
        );
        let view = pane(&a, &ChartSet::single(id(CHART)), &HashMap::new());
        let earlier = &view.drug_allergies[0].earlier;
        assert!(
            earlier[0].contains("entered in error") && !earlier[0].contains("de-labelled"),
            "{earlier:?}"
        );
        assert_eq!(
            verdict(&a, &[id(10), id(11), id(30), id(40)]),
            Err(NOT_SHOWN)
        );
    }
}
