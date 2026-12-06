//! Tests for `link/view.rs` (the comparison's sentences), kept in a sibling file so the
//! implementation stays under the house 500-line guideline (fix round 1, task 4 review). The
//! outcome and failure wording's tests moved to `judgement_view_tests.rs` with that code (#781).
use super::*;
use cairn_node::patient::compare::{FieldFact, NameFact};

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn held(n: u128) -> ChartFacts {
    ChartFacts {
        patient_id: id(n),
        held: true,
        trust: "confirmed".into(),
        names: vec![NameFact {
            value: "N".into(),
            use_: Some("legal".into()),
            provenance: "patient-stated".into(),
        }],
        // `precision: Some("day")` renders identically to the pre-controller-ruling
        // fixture: day precision is the case that must NOT grow the "(N precision, …)"
        // suffix (only a coarser facet does — see `a_coarse_dob_names_its_precision`).
        dob: Some(FieldFact {
            value: "1950-07-01".into(),
            provenance: "document-verified".into(),
            precision: Some("day".into()),
        }),
        ..ChartFacts::default()
    }
}

fn meds() -> MedListView {
    cairn_gui_tab_medications::view::build_view(&cairn_medication_view::fixtures::sample_chart())
}

fn parts() -> ComparisonParts {
    ComparisonParts {
        left: Ok(vec![held(1)]),
        right: Ok(vec![held(2)]),
        findings: Ok(vec![]),
        other_medications: Ok(meds()),
    }
}

#[test]
fn a_full_comparison_is_linkable_and_names_the_other_record() {
    let v = comparison_view(
        parts(),
        &ChartSet::single(id(1)),
        &ChartSet::single(id(2)),
        (id(1), id(2)),
    );
    assert!(v.can_link && v.problems.is_empty());
    assert_eq!(v.left_count, 1);
    // PR #707 review: ORDER, not just count — the webview heads the first `left_count`
    // columns "This record", so a swapped chain would put that label over the other chart.
    let order: Vec<&str> = v.columns.iter().map(|c| c.patient_id.as_str()).collect();
    assert_eq!(order, vec![id(1).to_string(), id(2).to_string()]);
    assert_eq!(
        v.other_charts,
        vec![id(2).to_string()],
        "sent back with the link"
    );
    assert_eq!(
        v.left_charts,
        vec![id(1).to_string()],
        "the compared left set, sent back with the link too"
    );
    assert!(
        v.rows.iter().all(|r| r.cells.len() == 2),
        "every row has a cell per chart"
    );
}

/// Review Focus 4: a comparison read only in part shows what it has, names what it lacks,
/// and offers NO link — a judgement needs the whole picture.
#[test]
fn a_partial_comparison_names_what_is_missing_and_cannot_link() {
    let mut p = parts();
    p.other_medications = Err("connection reset".into());
    let v = comparison_view(
        p,
        &ChartSet::single(id(1)),
        &ChartSet::single(id(2)),
        (id(1), id(2)),
    );
    assert!(!v.can_link);
    assert_eq!(v.problems.len(), 1);
    assert!(
        v.problems[0].contains("medications"),
        "names the part that is missing"
    );
    assert_eq!(
        v.columns.len(),
        2,
        "the facts that WERE read are still shown"
    );
}

#[test]
fn unreadable_facts_leave_no_columns_and_cannot_link() {
    let mut p = parts();
    p.right = Err("boom".into());
    let v = comparison_view(
        p,
        &ChartSet::single(id(1)),
        &ChartSet::single(id(2)),
        (id(1), id(2)),
    );
    assert!(!v.can_link);
    assert_eq!(v.left_count, 1);
    assert_eq!(
        v.columns.len(),
        1,
        "no invented column for a record that was not read"
    );
}

/// Principle 4: absence is worded — and differently for a chart this node does not hold.
#[test]
fn an_absent_fact_says_not_recorded_or_unknown() {
    let mut unheld = ChartFacts {
        patient_id: id(2),
        held: false,
        trust: "unknown".into(),
        ..ChartFacts::default()
    };
    unheld.names.clear();
    let mut p = parts();
    p.right = Ok(vec![unheld]);
    let v = comparison_view(
        p,
        &ChartSet::single(id(1)),
        &ChartSet::single(id(2)),
        (id(1), id(2)),
    );
    let dob = v.rows.iter().find(|r| r.label == "Date of birth").unwrap();
    assert_eq!(dob.cells[0], "1950-07-01 (document-verified)");
    assert_eq!(dob.cells[1], "unknown — registration not yet received here");
    // Fix round 1, Important 1: an alias pool "none" is a fact only a HELD chart can state.
    // A chart this node does not hold gets the same "unknown" wording as every other absent
    // fact on it — "none" would claim knowledge this node does not have.
    let aliases = v
        .rows
        .iter()
        .find(|r| r.label == "Names struck as false")
        .unwrap();
    assert_eq!(
        aliases.cells[1],
        "unknown — registration not yet received here"
    );
    let mut p = parts();
    p.right = Ok(vec![ChartFacts {
        patient_id: id(2),
        held: true,
        trust: "confirmed".into(),
        ..ChartFacts::default()
    }]);
    let v = comparison_view(
        p,
        &ChartSet::single(id(1)),
        &ChartSet::single(id(2)),
        (id(1), id(2)),
    );
    let dob = v.rows.iter().find(|r| r.label == "Date of birth").unwrap();
    assert_eq!(dob.cells[1], "not recorded");
}

/// Controller ruling (principle 4): a coarse date must never read as a precise day. Day
/// precision renders as before; anything coarser says so, so "1950" is never mistaken for a
/// verified "1950-01-01".
#[test]
fn a_coarse_dob_names_its_precision() {
    let coarse = ChartFacts {
        patient_id: id(2),
        held: true,
        trust: "confirmed".into(),
        dob: Some(FieldFact {
            value: "1950".into(),
            provenance: "patient-stated".into(),
            precision: Some("year".into()),
        }),
        ..ChartFacts::default()
    };
    let mut p = parts();
    p.right = Ok(vec![coarse]);
    let v = comparison_view(
        p,
        &ChartSet::single(id(1)),
        &ChartSet::single(id(2)),
        (id(1), id(2)),
    );
    let dob = v.rows.iter().find(|r| r.label == "Date of birth").unwrap();
    assert_eq!(dob.cells[1], "1950 (year precision, patient-stated)");
}

/// Fix round 1, Important 7: an address with no `use` facet still carries provenance —
/// every other fact row does — so its cell must not go bare.
#[test]
fn an_address_carries_provenance_with_or_without_a_use_facet() {
    use cairn_node::patient::compare::AddressFact;

    let f = ChartFacts {
        patient_id: id(1),
        held: true,
        trust: "confirmed".into(),
        addresses: vec![
            AddressFact {
                use_: Some("home".into()),
                display: "1 Main St".into(),
                provenance: "patient-stated".into(),
            },
            AddressFact {
                use_: None,
                display: "2 Other St".into(),
                provenance: "document-verified".into(),
            },
        ],
        ..ChartFacts::default()
    };
    let rows = fact_rows(&[f]);
    let addresses = rows.iter().find(|r| r.label == "Addresses").unwrap();
    assert_eq!(
        addresses.cells[0],
        "1 Main St (home, patient-stated); 2 Other St (document-verified)"
    );
}

#[test]
fn a_finding_is_a_plain_fact_naming_both_charts() {
    let f = VetoFinding {
        left: id(1),
        right: id(2),
        kind: "dob".into(),
        severity: VetoSeverity::HardVeto,
        subject: "dob".into(),
        detail: "verified dob clash (precision day): 'x' vs 'y'".into(),
    };
    let line = finding_line(&f);
    // Fix round 1, Important 2: the message must not echo `line` (patient ids + veto detail
    // are identity-built text) — a static label pins the same fact without the echo.
    assert!(
        line.starts_with("Verified facts differ"),
        "a hard veto is labelled as verified"
    );
    assert!(line.contains(&id(1).to_string()) && line.contains(&id(2).to_string()));
    assert!(
        line.contains("verified dob clash"),
        "db/016's own words, verbatim"
    );
    let hold = finding_line(&VetoFinding {
        severity: VetoSeverity::DegradeHold,
        ..f
    });
    assert!(
        hold.starts_with("Facts differ, not verified"),
        "a degrade-hold is labelled as not verified"
    );
}

/// Never "no conflicts": an empty finding list renders nothing at all.
#[test]
fn no_findings_means_no_lines_and_no_clearance_sentence() {
    let v = comparison_view(
        parts(),
        &ChartSet::single(id(1)),
        &ChartSet::single(id(2)),
        (id(1), id(2)),
    );
    assert!(v.findings.is_empty());
}

#[test]
fn only_current_medications_are_listed_and_warnings_carry_over() {
    let (lines, notes) = medication_lines(&meds());
    // Counted from the TYPED source list, not from any display label (PR #707 review): a
    // reworded status label must never empty this list into a false "no current medications".
    let source = cairn_medication_view::fixtures::sample_chart();
    let active = source
        .rows
        .iter()
        .filter(|r| r.status == cairn_medication_view::MedicationStatus::Active)
        .count();
    assert!(
        active > 0 && active < source.rows.len(),
        "the fixture carries both current and ceased drugs"
    );
    assert_eq!(
        lines.len(),
        active,
        "ceased drugs are not current medications"
    );
    // Fix round 1, Minor 5/6: the fixture chart carries a withheld, a missing and (#848) an
    // elsewhere message (cross-patient row, invisible group, a drug on another chart's line);
    // all must survive, each prefixed so they read as about the OTHER record, not "this chart".
    assert!(
        notes.iter().all(|n| n.starts_with("On the other record: ")),
        "every carried-over note is prefixed: {notes:?}"
    );
    assert_eq!(
        notes.len(),
        3,
        "the withheld, missing and elsewhere notes carry over: {notes:?}"
    );
}

/// Fix round 1, Minor 4: a note is already present (the list is known incomplete), so no
/// "no current medications" absence claim is added — that would contradict the note.
#[test]
fn a_note_already_present_is_not_joined_by_a_false_absence_claim() {
    let list = MedListView {
        charts: vec![id(2).to_string()],
        rows: vec![],
        sign_off_count: 0,
        sign_off_enabled: false,
        empty_message: None,
        withheld_message: Some("1 line(s) withheld.".into()),
        missing_message: None,
        // #848: a drug of theirs on another chart's line is a note too, never an absence.
        elsewhere_message: Some("1 line(s) elsewhere.".into()),
        next_hold_change: None,
    };
    let (lines, notes) = medication_lines(&list);
    assert!(lines.is_empty());
    assert_eq!(
        notes,
        vec![
            "On the other record: 1 line(s) withheld.".to_string(),
            "On the other record: 1 line(s) elsewhere.".to_string()
        ]
    );
    assert!(
        !notes.iter().any(|n| n.contains("No current medications")),
        "a note already says the list is incomplete: {notes:?}"
    );
}

#[test]
fn an_empty_list_says_so() {
    let empty = cairn_gui_tab_medications::view::build_view(
        &cairn_medication_view::PatientMedicationList::empty(ChartSet::single(id(2))),
    );
    let (lines, notes) = medication_lines(&empty);
    assert!(lines.is_empty());
    assert!(
        notes.iter().any(|n| n.contains("No current medications")),
        "absence is named"
    );
}

/// PR #707 review: the veto check is the most safety-relevant read. If it fails, the panel
/// shows no finding lines — and by design never says "no conflicts" — so the ONLY thing
/// standing between the clinician and a link over a hidden hard veto is that Link is withheld.
#[test]
fn a_failed_veto_check_withholds_the_link() {
    let mut p = parts();
    p.findings = Err("statement timeout".into());
    let v = comparison_view(
        p,
        &ChartSet::single(id(1)),
        &ChartSet::single(id(2)),
        (id(1), id(2)),
    );
    assert!(!v.can_link, "no link over a check that did not run");
    assert!(v.findings.is_empty());
    assert_eq!(v.problems.len(), 1);
    assert!(
        v.problems[0].contains("check for disagreeing facts could not be run"),
        "the problem names the check that failed"
    );
}

/// PR #707 review: with THIS record unread, no column belongs to it — `left_count` is 0 and
/// the only columns are the other record's (the webview must then draw no "This record" head).
#[test]
fn unreadable_left_facts_leave_only_the_other_records_columns() {
    let mut p = parts();
    p.left = Err("boom".into());
    let v = comparison_view(
        p,
        &ChartSet::single(id(1)),
        &ChartSet::single(id(2)),
        (id(1), id(2)),
    );
    assert!(!v.can_link);
    assert_eq!(v.left_count, 0);
    let order: Vec<&str> = v.columns.iter().map(|c| c.patient_id.as_str()).collect();
    assert_eq!(order, vec![id(2).to_string()]);
}

/// Principle 4: a name recorded without a `use` facet is not "legal", and not blank.
#[test]
fn a_name_with_no_use_facet_says_so() {
    let f = ChartFacts {
        names: vec![NameFact {
            value: "Jo Smith".into(),
            use_: None,
            provenance: "patient-stated".into(),
        }],
        ..held(1)
    };
    let rows = fact_rows(&[f]);
    let names = rows.iter().find(|r| r.label == "Names").unwrap();
    assert_eq!(
        names.cells[0],
        "Jo Smith (use not recorded, patient-stated)"
    );
}

/// PR #707 review (principle 4): an identifier finding's severity says whether both values
/// passed a format profile (db/016 `cairn_identifier_veto`), NOT whether either was verified —
/// two patient-stated numbers can raise a hard veto. So an identifier line never says
/// "verified", while a dob / sex-at-birth hard veto (both winners provenance-rank ≥ 60) does.
#[test]
fn an_identifier_finding_is_never_called_verified() {
    let f = VetoFinding {
        left: id(1),
        right: id(2),
        kind: "identifier".into(),
        severity: VetoSeverity::HardVeto,
        subject: "medicare-au".into(),
        detail: "same system 'medicare-au', no shared normalized identifier".into(),
    };
    let hard = finding_line(&f);
    assert!(
        hard.starts_with("Identifiers differ (both in a checked format)"),
        "an identifier hard veto is labelled by what it checked"
    );
    let hold = finding_line(&VetoFinding {
        severity: VetoSeverity::DegradeHold,
        ..f
    });
    assert!(
        hold.starts_with("Identifiers differ (format not checked)"),
        "an identifier degrade-hold is labelled by what it could not check"
    );
    assert!(
        !hard.to_lowercase().contains("verified") && !hold.to_lowercase().contains("verified"),
        "no identifier line claims verification"
    );
}

/// PR #707 review: a failed medication read must not leave its section heading over two empty
/// lists — that reads as "no medications". The section itself says the read failed.
#[test]
fn a_failed_medication_read_says_so_in_its_own_section() {
    let mut p = parts();
    p.other_medications = Err("connection reset".into());
    let v = comparison_view(
        p,
        &ChartSet::single(id(1)),
        &ChartSet::single(id(2)),
        (id(1), id(2)),
    );
    assert!(v.other_medications.is_empty());
    assert_eq!(
        v.other_medication_notes,
        vec!["The other record's medications could not be read — none are shown.".to_string()]
    );
}

/// PR #707 review: a peer's repudiation can arrive before the registration (the sync door), so
/// a chart NOT held here may already carry struck names. They are shown — only their ABSENCE
/// on an unheld chart is "unknown".
#[test]
fn struck_names_on_a_chart_not_held_here_are_still_shown() {
    let f = ChartFacts {
        patient_id: id(2),
        held: false,
        trust: "unknown".into(),
        aliases: vec!["Jon Smyth".into()],
        ..ChartFacts::default()
    };
    let rows = fact_rows(&[f]);
    let struck = rows
        .iter()
        .find(|r| r.label == "Names struck as false")
        .unwrap();
    assert_eq!(struck.cells[0], "Jon Smyth");
}

/// ADR-0115: each column of the comparison says what kind of chart it is, so a clinician sees
/// that two charts stand on opposite sides before pressing a Link the floor would refuse.
#[test]
fn a_columns_heading_leads_with_the_charts_kind() {
    use cairn_node::patient::compare::{ChartFacts, NameFact};
    use cairn_patient_search::PatientKind;
    let facts = |kind| ChartFacts {
        patient_id: uuid::Uuid::from_u128(3),
        held: true,
        kind,
        names: vec![NameFact {
            value: "Tess Training".into(),
            use_: Some("legal".into()),
            provenance: "verbal".into(),
        }],
        ..ChartFacts::default()
    };
    let id = uuid::Uuid::from_u128(3);
    assert_eq!(
        heading(&facts(PatientKind::Synthetic)),
        format!("[SYNTHETIC] Tess Training · chart {id}")
    );
    assert_eq!(
        heading(&facts(PatientKind::Unknown)),
        format!("[unregistered here] Tess Training · chart {id}")
    );
    assert_eq!(
        heading(&facts(PatientKind::Real)),
        format!("Tess Training · chart {id}")
    );
}

/// THE COMPARISON PANEL'S DRIFT GUARD (#715) — the guard `unlink_view_tests.rs` keeps for
/// `unlink.js`; `search.rs` already guards `link.js`'s search answer (`found`). `link.js` is
/// untyped, so a Rust rename renders `undefined` instead of breaking the build, and three of
/// these are not cosmetic: `report.reload` undefined sends every link down the Outranked path
/// (panel left open, chart never re-read), `failure.retry` undefined leaves Link live on a
/// verdict, and `view.can_link` undefined hides the Link button (fails safe, but still wrong).
#[test]
fn link_js_comparison_reads_no_field_the_backend_does_not_send() {
    use crate::commands::tests::fields_read_in;
    use crate::funnel::view::tests::sample_candidate;
    use crate::funnel::view::{candidate_view, ErrorView, Retry};
    use crate::link::judgement_view::LinkReportView;
    use std::collections::BTreeSet;
    let js = include_str!("../../src-ui/link.js");
    let view = comparison_view(
        parts(),
        &ChartSet::single(id(1)),
        &ChartSet::single(id(2)),
        (id(1), id(2)),
    );
    let keys = |v: serde_json::Value| -> BTreeSet<String> {
        v.as_object()
            .expect("payload must serialize to an object")
            .keys()
            .cloned()
            .collect()
    };
    let payloads = [
        ("view", serde_json::to_value(&view).unwrap()),
        ("col", serde_json::to_value(&view.columns[0]).unwrap()),
        ("row", serde_json::to_value(&view.rows[0]).unwrap()),
        // Each member of a search row, drawn as a Compare button (`compareItem`).
        (
            "cand",
            serde_json::to_value(candidate_view(&sample_candidate())).unwrap(),
        ),
        (
            "report",
            serde_json::to_value(LinkReportView {
                sentence: String::new(),
                reload: true,
                charts_after: None,
                behind_the_record: None,
            })
            .unwrap(),
        ),
        (
            "failure",
            serde_json::to_value(ErrorView {
                text: String::new(),
                retry: Retry::Never,
            })
            .unwrap(),
        ),
    ];
    for (binding, payload) in payloads {
        let available = keys(payload);
        let read = fields_read_in(js, binding);
        assert!(
            !read.is_empty(),
            "link.js no longer reads `{binding}` at all — rename the binding in this guard, \
             don't delete it"
        );
        for field in read {
            assert!(
                available.contains(&field),
                "link.js reads `{binding}.{field}`, which the backend does not send. \
                 Available: {available:?}"
            );
        }
    }
    // The other direction, for the fields whose SILENCE is the dangerous failure.
    assert!(fields_read_in(js, "report").contains("reload"));
    assert!(fields_read_in(js, "failure").contains("retry"));
    let view_reads = fields_read_in(js, "view");
    for field in [
        "can_link",
        "complete",
        "left_charts",
        "other_charts",
        "problems",
    ] {
        assert!(
            view_reads.contains(field),
            "link.js no longer reads `view.{field}`"
        );
    }
}
