//! When the comparison OFFERS Link (#710), and what fixture mode puts in a column. Kept apart
//! from `view_tests.rs`, which is already over the house 500-line guideline.
//!
//! A link needs BOTH of its charts — the one open and the one picked — held on this node
//! (`cairn_node::chart_link::admit_judgement`). A comparison over a chart whose registration has
//! not arrived used to offer Link anyway, which was then certain to be refused. Now the panel
//! says why up front and offers no Link, while staying `complete` (every read succeeded), so R5a's
//! "Different people" is still armed: it judges every open proposal pair between the two records
//! on its own, and an unheld chart refuses only the pairs that touch it (`record_different_people`).
use super::*;

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn chart(n: u128, held: bool) -> ChartFacts {
    ChartFacts {
        patient_id: id(n),
        held,
        trust: if held { "confirmed" } else { "unknown" }.into(),
        ..ChartFacts::default()
    }
}

fn parts(left: Vec<ChartFacts>, right: Vec<ChartFacts>) -> ComparisonParts {
    ComparisonParts {
        left: Ok(left),
        right: Ok(right),
        findings: Ok(vec![]),
        other_medications: Ok(cairn_gui_tab_medications::view::build_view(
            &cairn_medication_view::PatientMedicationList::empty(ChartSet::single(id(2))),
        )),
    }
}

fn set(ids: &[u128]) -> ChartSet {
    ChartSet::new(ids.iter().map(|n| id(*n))).unwrap()
}

#[test]
fn a_picked_chart_not_held_here_withholds_link_and_says_why() {
    let v = comparison_view(
        parts(vec![chart(1, true)], vec![chart(2, false)]),
        &set(&[1]),
        &set(&[2]),
        (id(1), id(2)),
    );
    assert!(
        !v.can_link,
        "a link it is certain to be refused is not offered"
    );
    assert!(v.complete, "everything was read: other verdicts stay armed");
    assert_eq!(v.problems.len(), 1);
    assert!(
        v.problems[0].contains(&id(2).to_string()) && v.problems[0].contains("not held"),
        "names the chart and why: {:?}",
        v.problems
    );
}

#[test]
fn the_open_chart_not_held_here_withholds_link_too() {
    let v = comparison_view(
        parts(vec![chart(1, false)], vec![chart(2, true)]),
        &set(&[1]),
        &set(&[2]),
        (id(1), id(2)),
    );
    assert!(!v.can_link && v.complete);
    assert!(v.problems[0].contains(&id(1).to_string()));
}

/// Only the two charts the link joins must be held. A third member of either record whose
/// registration has not arrived is shown as "unknown" but does not stop the link — the node's
/// own rule does not ask for it either.
#[test]
fn an_unheld_third_chart_in_a_record_does_not_withhold_link() {
    let v = comparison_view(
        parts(vec![chart(1, true), chart(3, false)], vec![chart(2, true)]),
        &set(&[1, 3]),
        &set(&[2]),
        (id(1), id(2)),
    );
    assert!(v.can_link && v.complete && v.problems.is_empty());
}

/// A failed read is still incomplete — nothing may be armed over it.
#[test]
fn a_failed_read_is_not_complete() {
    let mut p = parts(vec![chart(1, true)], vec![chart(2, true)]);
    p.findings = Err("statement timeout".into());
    let v = comparison_view(p, &set(&[1]), &set(&[2]), (id(1), id(2)));
    assert!(!v.can_link && !v.complete);
}

/// Fixture mode (#710 item 3): an absent name stays absent — never an empty-string name — and
/// the trust is the one the caller knows, not an invented "confirmed".
#[test]
fn fixture_facts_invent_neither_a_name_nor_a_trust() {
    let f = fixture_facts(id(1), None, "unconfirmed");
    assert!(f.names.is_empty());
    assert_eq!(f.trust, "unconfirmed");
    let named = fixture_facts(id(1), Some("Ann Lee"), "under-review");
    assert_eq!(named.names[0].value, "Ann Lee");
    assert_eq!(named.trust, "under-review");
}
