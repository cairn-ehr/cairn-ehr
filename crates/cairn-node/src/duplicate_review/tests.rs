//! Pure tests of the banner's grouping (`group_by_other_record`), orientation and record
//! checks. Kept beside `mod.rs` rather than inside it so that file stays under its line budget.
use super::*;

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}
fn set(v: &[u128]) -> ChartSet {
    ChartSet::new(v.iter().map(|n| id(*n))).unwrap()
}
fn prop(here: u128, other: u128, vetoed: bool, created_ms: i64) -> OpenProposal {
    OpenProposal {
        here: id(here),
        other: id(other),
        flags: PairFlag {
            vetoed,
            disputed: false,
        },
        created_ms,
        accepted: false,
    }
}

#[test]
fn a_pair_is_oriented_by_which_side_the_record_holds() {
    let record = set(&[1, 2]);
    assert_eq!(orient(id(1), id(9), &record), Some((id(1), id(9))));
    assert_eq!(orient(id(2), id(9), &record), Some((id(2), id(9))));
    assert_eq!(orient(id(0), id(1), &record), Some((id(1), id(0))));
    // Both inside or both outside: not a banner pair.
    assert_eq!(orient(id(1), id(2), &record), None);
    assert_eq!(orient(id(8), id(9), &record), None);
}

/// Two of my charts proposed against two charts of ONE other record are one
/// entry, standing for both pairs; Review compares against the NEWEST proposal's chart.
#[test]
fn proposals_against_one_other_record_are_one_entry() {
    let other = set(&[8, 9]);
    let got = group_by_other_record(vec![
        (prop(1, 8, false, 100), Ok(other.clone())),
        (prop(2, 9, true, 200), Ok(other.clone())),
    ]);
    assert_eq!(got.len(), 1);
    let e = &got[0];
    assert_eq!(e.other_record, Ok(other));
    assert_eq!(e.review_chart, id(9), "the newest proposal's other chart");
    assert_eq!(e.pairs, vec![(id(1), id(8)), (id(2), id(9))]);
    assert!(e.flags.vetoed, "any vetoed pair marks the entry");
    assert_eq!(e.newest_ms, 200);
}

/// Two proposals with the same `created_ms`: Review's chart must not depend on input order.
#[test]
fn a_created_time_tie_picks_the_same_review_chart_in_either_order() {
    let other = set(&[8, 9]);
    let (p1, p2) = (prop(1, 8, false, 100), prop(2, 9, false, 100));
    let fwd = group_by_other_record(vec![
        (p1.clone(), Ok(other.clone())),
        (p2.clone(), Ok(other.clone())),
    ]);
    let rev = group_by_other_record(vec![(p2, Ok(other.clone())), (p1, Ok(other))]);
    assert_eq!(
        fwd[0].review_chart,
        id(8),
        "the smaller other chart wins the tie"
    );
    assert_eq!(fwd[0].review_chart, rev[0].review_chart);
    assert_eq!(fwd, rev);
}

#[test]
fn entries_are_newest_first_and_records_stay_apart() {
    let got = group_by_other_record(vec![
        (prop(1, 7, false, 100), Ok(set(&[7]))),
        (prop(1, 9, false, 300), Ok(set(&[9]))),
    ]);
    let order: Vec<Uuid> = got.iter().map(|e| e.review_chart).collect();
    assert_eq!(order, vec![id(9), id(7)]);
}

/// Type review: the proposal read and each other side's `person_charts` are separate
/// statements, so a link landing in between can put the displayed chart inside the "other"
/// record. That record reads as one with this one — the view's own meaning of "not open" —
/// so it is not another person's entry.
#[test]
fn a_record_holding_a_displayed_chart_is_not_another_record() {
    let mine = set(&[1, 2]);
    assert!(is_another_record(&set(&[8, 9]), &mine));
    assert!(!is_another_record(&set(&[2, 9]), &mine));
    assert!(!is_another_record(&set(&[1]), &mine));
}

#[test]
fn nothing_found_is_no_entries() {
    assert!(group_by_other_record(vec![]).is_empty());
}

/// An entry's `accepted` and `disputed` are ANY of its pairs' — the first proposal accepted,
/// the second disputed, and the entry carries both. An `=` in place of `|=` keeps only the last
/// proposal's flags and fails this.
#[test]
fn accepted_and_disputed_are_ored_across_one_records_proposals() {
    let other = set(&[8, 9]);
    let mut first = prop(1, 8, false, 100);
    first.accepted = true;
    let mut second = prop(2, 9, false, 200);
    second.flags.disputed = true;
    let got = group_by_other_record(vec![(first, Ok(other.clone())), (second, Ok(other))]);
    assert_eq!(got.len(), 1);
    assert!(
        got[0].accepted,
        "the first proposal's acceptance survives the second"
    );
    assert!(got[0].flags.disputed);
}

/// #757: an other record that could not be read is that entry's failure alone — the entry stands
/// (keyed by its own chart, since its record is unknown), carrying the error, and the readable
/// entry beside it stands too. Two unread charts stay two entries: nothing says they are one.
#[test]
fn an_unread_other_record_is_its_own_entry_carrying_its_error() {
    let failed = |c: u128| Err(format!("reading the record of chart {}", id(c)));
    let got = group_by_other_record(vec![
        (prop(1, 7, false, 100), failed(7)),
        (prop(1, 8, true, 200), Ok(set(&[8]))),
        (prop(2, 9, false, 300), failed(9)),
    ]);
    assert_eq!(got.len(), 3, "one entry per other chart; none hidden");
    let of = |c: u128| got.iter().find(|e| e.review_chart == id(c)).unwrap();
    assert_eq!(of(7).other_record, failed(7));
    assert_eq!(of(7).pairs, vec![(id(1), id(7))]);
    assert_eq!(of(8).other_record, Ok(set(&[8])));
    assert!(of(8).flags.vetoed && !of(7).flags.vetoed);
    assert_eq!(of(9).other_record, failed(9));
}

/// #757: only a READ record holding a displayed chart drops its entry (a link landed between the
/// reads); a record that could not be read is never grounds to hide it — as the worklist's
/// `item_of` keeps an unread side.
#[test]
fn only_a_read_record_holding_a_displayed_chart_leaves_the_banner() {
    let mine = set(&[1, 2]);
    assert!(stays_on_banner(&Ok(set(&[8, 9])), &mine));
    assert!(!stays_on_banner(&Ok(set(&[2, 9])), &mine));
    assert!(stays_on_banner(
        &Err("reading the record of chart …".into()),
        &mine
    ));
}
