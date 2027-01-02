//! The countersigner's tray, worded without a database: the summary, the dose sentences, one
//! chart's identity line, and the list's order and failure.
use super::*;
use crate::funnel::view::tests::sample_candidate;
use cairn_node::patient::compare::FieldFact;
use cairn_patient_search::PatientKind;
use chrono::{FixedOffset, NaiveDate};

pub(crate) fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

/// A held chart's facts with the given date of birth `(value, precision)` and sex at birth.
pub(crate) fn facts(n: u128, dob: Option<(&str, Option<&str>)>, sex: Option<&str>) -> ChartFacts {
    let fact = |value: &str, precision: Option<&str>| FieldFact {
        value: value.into(),
        provenance: "patient-stated".into(),
        precision: precision.map(Into::into),
    };
    ChartFacts {
        patient_id: id(n),
        held: true,
        dob: dob.map(|(v, p)| fact(v, p)),
        sex_at_birth: sex.map(|v| fact(v, None)),
        kind: PatientKind::Real,
        ..ChartFacts::default()
    }
}

pub(crate) fn candidate(n: u128, name: &str, kind: PatientKind) -> Candidate {
    Candidate {
        patient_id: id(n),
        display_name: name.into(),
        kind,
        ..sample_candidate()
    }
}

#[test]
fn the_summary_counts_the_waiting_moves() {
    assert_eq!(
        count_view(Ok(1)).summary.as_deref(),
        Some("Moves waiting for a second signature (1)")
    );
    assert_eq!(
        count_view(Ok(2)).summary.as_deref(),
        Some("Moves waiting for a second signature (2)")
    );
}

/// Nothing waits: the tray hides (no summary), and there is no status line to show instead.
#[test]
fn none_waiting_hides_the_tray() {
    let v = count_view(Ok(0));
    assert_eq!(v.summary, None);
    assert_eq!(v.status_line, None);
}

/// A failed read is never "none waiting": the tray shows, and says it could not count.
#[test]
fn a_failed_count_is_worded_not_hidden() {
    let v = count_view(Err("connection lost".into()));
    assert_eq!(
        v.summary.as_deref(),
        Some("Moves waiting for a second signature — could not be checked: connection lost")
    );
}

#[test]
fn each_dose_statement_has_its_sentence() {
    assert_eq!(
        dose_words(Some("destination")),
        Some(
            "The mover states that the patient on the \"To\" chart received every dose recorded \
             as given."
        )
    );
    assert_eq!(
        dose_words(Some("source")),
        Some(
            "The mover states that the patient on the \"From\" chart received the dose recorded \
             as given."
        )
    );
    assert_eq!(
        dose_words(Some("unknown")),
        Some(
            "The mover states that it is not known which patient received the dose recorded as \
             given."
        )
    );
    assert_eq!(dose_words(None), None);
}

/// A value this build does not know is never echoed: it is a peer's text, and the sentence says
/// only that the window cannot read it.
#[test]
fn an_unknown_dose_statement_is_unreadable_and_not_echoed() {
    let words = dose_words(Some("<b>both</b>")).unwrap();
    assert_eq!(
        words,
        "The mover's statement of who received the dose recorded as given is not one this \
         window can read."
    );
    assert!(!words.contains("both"));
}

#[test]
fn a_precise_date_of_birth_reads_as_recorded() {
    let line = chart_line_view(
        &candidate(1, "Mary Jones", PatientKind::Real),
        &facts(1, Some(("1972-03-12", Some("day"))), Some("female")),
    );
    assert_eq!(
        line,
        ChartLineView {
            patient_id: id(1).to_string(),
            name: "Mary Jones".into(),
            born: "1972-03-12".into(),
            age: "46 y".into(),
            sex: "female".into(),
            kind: String::new(),
        }
    );
}

/// Principle 4: a year-precision date never reads as a precise day.
#[test]
fn a_year_only_date_of_birth_says_its_precision() {
    let line = chart_line_view(
        &candidate(1, "Mary Jones", PatientKind::Real),
        &facts(1, Some(("1972", Some("year"))), None),
    );
    assert_eq!(line.born, "1972 (year precision)");
}

/// Absence is named, never blank, in short words: the webview's label ("Born:", "Age:", "Sex at
/// birth:") precedes each.
#[test]
fn an_absent_date_age_and_sex_are_named_not_blank() {
    let c = Candidate {
        age: None,
        ..candidate(1, "Mary Jones", PatientKind::Real)
    };
    let line = chart_line_view(&c, &facts(1, None, None));
    assert_eq!(line.born, "not recorded");
    assert_eq!(line.age, "not recorded");
    assert_eq!(line.sex, "not recorded");
}

/// A chart whose registration has not arrived has nothing recorded HERE; that is not "not
/// recorded" (ChartFacts' own rule): the line says it is unknown, and why.
#[test]
fn a_chart_not_held_here_is_unknown_not_unrecorded() {
    let f = ChartFacts {
        held: false,
        ..facts(1, None, None)
    };
    let c = Candidate {
        age: None,
        ..candidate(1, "x", PatientKind::Unknown)
    };
    let line = chart_line_view(&c, &f);
    for absent in [&line.born, &line.age, &line.sex] {
        assert_eq!(absent, "unknown — registration not yet received here");
    }
}

/// A training patient is marked in the name, as every list row is, and its kind says so in the
/// band's words.
#[test]
fn a_synthetic_chart_is_marked() {
    let line = chart_line_view(
        &candidate(1, "Test Patient", PatientKind::Synthetic),
        &facts(1, None, None),
    );
    assert_eq!(line.name, "[SYNTHETIC] Test Patient");
    assert_eq!(line.kind, "SYNTHETIC PATIENT — not a real person");
}

/// A waiting move from chart `from` to chart `to`, filed by `key`.
pub(crate) fn waiting(n: u128, from: u128, to: u128, key: &str, tier3: bool) -> PendingMove {
    PendingMove {
        move_id: id(n),
        from: id(from),
        to: id(to),
        mover_key: key.into(),
        recorded_at: "2026-12-03 14:02:05.123456+00".into(),
        basis: "misfiled".into(),
        reason: "Filed in the wrong chart".into(),
        events: vec![id(100 + n)],
        tier3,
        dose_received_by: None,
    }
}

/// The read behind two waiting moves between charts 1 and 2: a tier-3 move by an enrolled mover
/// (as `pending` gives it, first), then an ordinary one by a key no member holds.
pub(crate) fn two_moves() -> TrayRead {
    let mut read = TrayRead {
        moves: vec![
            waiting(10, 1, 2, "kid-sue", true),
            waiting(11, 2, 1, "kid-gone", false),
        ],
        ..TrayRead::default()
    };
    read.event_types
        .insert(id(110), "clinical.note.asserted".into());
    read.event_types
        .insert(id(111), "clinical.medication.asserted".into());
    read.mover_names.insert("kid-sue".into(), "Dr Sue".into());
    for (n, name) in [(1, "Mary Jones"), (2, "Marie Jones")] {
        read.candidates
            .insert(id(n), candidate(n, name, PatientKind::Real));
        read.charts.insert(id(n), facts(n, None, None));
    }
    read
}

pub(crate) fn utc() -> FixedOffset {
    FixedOffset::east_opt(0).unwrap()
}

pub(crate) fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
}

/// The groups keep `pending`'s order (tier 3 first): the tray never re-sorts what the node
/// ranked.
#[test]
fn the_groups_keep_the_nodes_order() {
    let mut read = two_moves();
    read.moves[1].dose_received_by = Some("destination".into());
    let list = list_view(Ok(read), &utc(), day(5));
    assert_eq!(list.error, None);
    let keys: Vec<&str> = list.groups.iter().map(|g| g.key.as_str()).collect();
    assert_eq!(keys, vec![id(10).to_string(), id(11).to_string()]);
    let (first, second) = (&list.groups[0], &list.groups[1]);
    assert_eq!(first.care_mark, Some("needs particular care"));
    assert_eq!(second.care_mark, None);
    assert_eq!(first.basis, "Filed in the wrong chart");
    assert_eq!(first.moves[0].move_id, id(10).to_string());
    assert_eq!(first.moves[0].kind_words, "A note");
    assert_eq!(second.moves[0].kind_words, "A medication line");
    assert!(
        first.summary.contains("moved by Dr Sue"),
        "{}",
        first.summary
    );
    assert!(
        second
            .summary
            .contains("moved by someone not enrolled at this node"),
        "{}",
        second.summary
    );
    assert_eq!(first.moves[0].filed, "3 Dec 14:02");
    assert_eq!(first.from.name, "Mary Jones");
    assert_eq!(first.to.name, "Marie Jones");
    assert_eq!(second.from.name, "Marie Jones");
    assert_eq!(first.reason.as_deref(), Some("Filed in the wrong chart"));
    assert_eq!(first.moves[0].dose, None);
    assert_eq!(second.moves[0].dose.as_deref(), Some(DOSE_DESTINATION));
}

/// The filed time is the notes' own wording: today's reads as the time alone, and a time the
/// node gave without fractional seconds still parses.
#[test]
fn the_filed_time_reads_as_the_notes_do() {
    let mut read = two_moves();
    read.moves[0].recorded_at = "2026-12-05 09:30:00+00".into();
    let list = list_view(Ok(read), &utc(), day(5));
    assert_eq!(list.groups[0].moves[0].filed, "09:30");
}

/// A chart the reads did not return makes the list an error, never a group with a blank patient.
#[test]
fn a_chart_left_unread_is_the_lists_error() {
    let mut read = two_moves();
    read.charts.remove(&id(2));
    let list = list_view(Ok(read), &utc(), day(5));
    assert!(list.groups.is_empty());
    assert!(list
        .error
        .unwrap()
        .starts_with("Could not read the moves waiting for a second signature: "));
}

#[test]
fn a_failed_read_is_the_lists_error() {
    let list = list_view(Err("connection lost".into()), &utc(), day(5));
    assert!(list.groups.is_empty());
    assert_eq!(
        list.error.as_deref(),
        Some("Could not read the moves waiting for a second signature: connection lost")
    );
}

/// Every wire basis has its words (spellings read through `Basis::from_wire`), and a word this
/// build does not know is never echoed.
#[test]
fn each_basis_has_its_words() {
    for (wire, words) in [
        ("misfiled", "Filed in the wrong chart"),
        ("wrong-chart", "Written on the wrong chart"),
        (
            "wrong-mark",
            "The chart is marked wrongly as a training or a real patient",
        ),
        ("identity-theft", "Identity theft"),
        ("other", "Another reason"),
        ("<b>stolen</b>", "A reason this window does not know"),
    ] {
        assert_eq!(basis_words(wire), words, "{wire}");
    }
}
