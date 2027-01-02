//! The countersigner's medication line on made-up reads: design 5c-3, test group 5.
use super::*;
use crate::countersign_tray::view::{CHANGED, NOT_READABLE, NOT_SHOWN};
use crate::reattribution::marks_view::mover_words;
use crate::reattribution::sheet_words::{cannot_words, known, medication_words, what};
use cairn_gui_tab_medications::view::MedListRowView;
use cairn_node::reattribution_sheet::{Cannot, Held, Statement};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use uuid::Uuid;

/// Minutes after 14:00 UTC on the day the tray is read.
fn at(minutes: i64) -> DateTime<Utc> {
    let two = "2027-01-02T14:00:00Z".parse::<DateTime<Utc>>().unwrap();
    two + Duration::minutes(minutes)
}

fn today() -> NaiveDate {
    at(0).date_naive()
}

/// An event by Dr A; `begins` for the line's first.
fn held(event_type: &str, minutes: i64, begins: bool) -> Held {
    Held {
        id: Uuid::now_v7(),
        event_type: format!("clinical.{event_type}.asserted"),
        at: at(minutes),
        ended: None,
        given: None,
        completes: None,
        fresh: true,
        begins,
        adds: false,
        wrote: false,
        signed: false,
        others: vec![Some("Dr A".into())],
    }
}

fn line(events: Vec<Held>) -> Statement {
    Statement {
        chart: Uuid::now_v7(),
        named: false,
        placed_at: events[0].at,
        threads: vec![Uuid::now_v7()],
        doses: vec![],
        cannot: None,
        events,
    }
}

fn simple() -> Statement {
    line(vec![held("medication", 5, true)])
}

/// A row of the medication list standing for `threads`.
fn row(threads: &[Uuid], status: &str) -> MedListRowView {
    MedListRowView {
        group_id: Uuid::now_v7().to_string(),
        threads: threads.iter().map(Uuid::to_string).collect(),
        primary: "Amoxicillin".into(),
        dose: "500 mg".into(),
        dose_cell: "500 mg — tds".into(),
        formulation: String::new(),
        sig: "tds".into(),
        started: String::new(),
        status_label: status.into(),
        current: status == "current",
        vouch_label: String::new(),
        will_be_signed: false,
        can_cease: false,
        can_move: true,
        flags: vec![],
        source: None,
        holds: vec![],
        can_withhold: false,
        can_release: false,
        cessation_detail: None,
        allergy_marks: vec![],
        allergy_notes: vec![],
        allergy_unverified: false,
        versions: vec![],
        replaced: vec![],
        stat: None,
    }
}

fn ids(st: &Statement) -> Vec<Uuid> {
    st.events.iter().map(|e| e.id).collect()
}

/// The verdict on `st` as it stands: the move names it all, and all of it opens.
fn verdict(st: &Statement, rows: &[MedListRowView]) -> Result<(), &'static str> {
    medication_verdict(&ids(st), &ids(st), Some(st), rows, true)
}

fn named(st: &Statement) -> Vec<String> {
    medication_drawing(st, &[row(&st.threads, "current")], &Utc, today()).1
}

#[test]
fn a_healthy_line_can_be_countersigned_in_any_order_of_events() {
    let st = line(vec![
        held("medication", 5, true),
        held("medication-cessation", 6, false),
    ]);
    let rows = [row(&st.threads, "ceased")];
    assert_eq!(verdict(&st, &rows), Ok(()));
    let mut reversed = ids(&st);
    reversed.reverse();
    let v = medication_verdict(&reversed, &ids(&st), Some(&st), &rows, true);
    assert_eq!(v, Ok(()));
}

#[test]
fn its_words_are_the_move_sheets() {
    let st = simple();
    let rows = [
        row(&st.threads, "current"),
        row(&[Uuid::now_v7()], "current"), // another line's row
        row(&st.threads, "ceased"),
    ];
    let words = [
        "Amoxicillin, 500 mg — tds",
        "Amoxicillin, 500 mg — tds (ceased)",
    ];
    assert_eq!(medication_words(&st.threads, &rows), words);
    let (parts, _) = medication_drawing(&st, &rows, &Utc, today());
    let bare = |text: &str| DrawnPart {
        when: String::new(),
        byline: String::new(),
        text: text.into(),
        earlier: vec![],
    };
    assert_eq!(parts, words.map(bare));
}

#[test]
fn every_event_is_named_the_beginning_included() {
    let st = line(vec![
        held("medication", 5, true),
        held("medication-cessation", 6, false),
    ]);
    assert_eq!(
        named(&st),
        [
            "the entry itself, recorded here 14:05, Dr A",
            "a stop, recorded here 14:06, Dr A",
        ]
    );
}

#[test]
fn a_given_dose_is_named_by_when_it_was_given() {
    let dose = Held {
        given: Some(at(10)),
        others: vec![Some("Nurse B".into())],
        ..held("medication-given", 50, false)
    };
    assert_eq!(
        named(&line(vec![dose])),
        ["a dose recorded as given 14:10, Nurse B"]
    );
}

#[test]
fn the_stop_a_given_dose_signed_has_no_line_of_its_own() {
    let stop = held("medication-cessation", 10, false);
    let dose = Held {
        given: Some(at(10)),
        completes: Some(stop.id),
        ..held("medication-given", 10, false)
    };
    let st = line(vec![stop, dose]);
    assert_eq!(named(&st), ["a dose recorded as given 14:10, Dr A"]);
    // It still counts as named: the line is tickable.
    assert_eq!(verdict(&st, &[row(&st.threads, "ceased")]), Ok(()));
}

#[test]
fn an_event_nobody_is_named_on_says_so() {
    let nobody = Held {
        others: vec![],
        ..held("medication", 5, true)
    };
    assert_eq!(
        named(&line(vec![nobody])),
        [format!(
            "the entry itself, recorded here 14:05, {NOBODY_NAMED}"
        )]
    );
}

#[test]
fn an_unnameable_contributor_among_named_ones_is_said() {
    let both = Held {
        others: vec![Some("Dr A".into()), None],
        ..held("medication", 5, true)
    };
    assert_eq!(
        named(&line(vec![both])),
        [format!(
            "the entry itself, recorded here 14:05, Dr A and {}",
            mover_words(None)
        )]
    );
}

#[test]
fn not_tickable_an_event_type_this_build_cannot_name() {
    let st = line(vec![
        held("medication", 5, true),
        held("medication-teleport", 6, false),
    ]);
    assert_eq!(verdict(&st, &[row(&st.threads, "current")]), Err(NOT_SHOWN));
}

#[test]
fn not_tickable_a_line_no_row_stands_for() {
    let st = simple();
    assert_eq!(
        verdict(&st, &[row(&[Uuid::now_v7()], "current")]),
        Err(NOT_SHOWN)
    );
    assert_eq!(verdict(&st, &[]), Err(NOT_SHOWN));
}

#[test]
fn not_tickable_no_statement_read() {
    let e = [Uuid::now_v7()];
    assert_eq!(medication_verdict(&e, &e, None, &[], true), Err(NOT_SHOWN));
}

#[test]
fn not_tickable_an_event_that_cannot_be_opened_said_before_a_change() {
    let st = simple();
    let rows = [row(&st.threads, "current")];
    let v = medication_verdict(&ids(&st), &[], Some(&st), &rows, false);
    assert_eq!(v, Err(NOT_READABLE));
}

#[test]
fn not_tickable_a_line_reconciled_with_another() {
    let st = simple();
    let rows = [row(&[st.threads[0], Uuid::now_v7()], "current")];
    assert_eq!(verdict(&st, &rows), Err(cannot_words(Cannot::Reconciled)));
    // Changed as well as reconciled: the change is said.
    let v = medication_verdict(&ids(&st), &[Uuid::now_v7()], Some(&st), &rows, true);
    assert_eq!(v, Err(CHANGED));
}

/// `known` and `what` say the same of a type, both ways.
#[test]
fn known_is_false_exactly_for_another_entry() {
    let cases = [
        ("medication", true, true),
        ("medication", false, true),
        ("medication-cessation", false, true),
        ("medication-teleport", false, false),
        ("medication-teleport", true, true),
    ];
    for (event_type, begins, expected) in cases {
        let e = held(event_type, 5, begins);
        assert_eq!(known(&e), expected, "{event_type} {begins}");
        assert_eq!(
            what(&e) != "another entry",
            expected,
            "{event_type} {begins}"
        );
    }
}
