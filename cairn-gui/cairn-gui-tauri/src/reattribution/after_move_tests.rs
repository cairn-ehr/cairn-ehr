//! What the check after a move says, and about which medicines. The walks on a real node are
//! `move_set_db_tests.rs`.
use super::*;
use cairn_medication_view::fixtures::sample_chart;

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

/// The sample chart's first two current lines, checked: the first marked against allergy 7, the
/// second carrying an adverse-effect note from record 8.
fn checked() -> (Vec<MedicationRow>, HashMap<Uuid, LineCheck>) {
    let rows: Vec<MedicationRow> = sample_chart().rows.into_iter().take(2).collect();
    let marked = LineCheck {
        marks: vec!["Allergy recorded: penicillin → rash".into()],
        against: vec![id(7)],
        ..Default::default()
    };
    let noted = LineCheck {
        notes: vec!["Previous adverse effect: codeine → nausea".into()],
        adverse_against: vec![id(8)],
        unverified: true,
        ..Default::default()
    };
    let checks = [(rows[0].group_id, marked), (rows[1].group_id, noted)];
    (rows, checks.into())
}

fn names(v: &CheckView) -> Vec<&str> {
    v.found.iter().map(|f| f.drug.as_str()).collect()
}

/// A medicine that moved says everything the list says of it; one that was there, only what an
/// allergy of this move has a part in; anything else on the chart is not this move's to say.
#[test]
fn only_what_this_move_put_together_is_said() {
    let (rows, checks) = checked();
    let [first, second] = [0, 1].map(|i| rows[i].display_name().to_string());
    let thread = |i: usize| HashSet::from([rows[i].members[0].medication_id]);
    let none = HashSet::new;
    let said = |threads: HashSet<Uuid>, events: HashSet<Uuid>, allergy: bool| {
        because_of_the_move(&rows, &checks, &threads, &events, allergy)
    };

    assert_eq!(said(none(), none(), false), CheckView::default());
    let v = said(thread(0), none(), false);
    assert_eq!(names(&v), [&first]);
    assert_eq!(v.found[0].warnings, ["Allergy recorded: penicillin → rash"]);
    assert!(v.unchecked.is_empty());
    let v = said(thread(1), none(), false);
    assert_eq!(
        (names(&v), &v.unchecked),
        (vec![second.as_str()], &vec![second.clone()])
    );

    // An allergy moved: it marks the first, and the second could not be checked against it.
    let v = said(none(), HashSet::from([id(7)]), true);
    assert_eq!(
        (names(&v), &v.unchecked),
        (vec![first.as_str()], &vec![second.clone()])
    );
    let v = said(none(), HashSet::from([id(8)]), true);
    assert_eq!(names(&v), [&second]);
}

/// A worse account of an allergen is in the mark's words though another record hit.
#[test]
fn a_worse_account_that_moved_counts() {
    let (rows, mut checks) = checked();
    let check = checks.get_mut(&rows[0].group_id).unwrap();
    check.worse_accounts = vec![id(9)];
    let events = HashSet::from([id(9)]);
    let v = because_of_the_move(&rows, &checks, &HashSet::new(), &events, true);
    assert_eq!(names(&v), [rows[0].display_name()]);
}
