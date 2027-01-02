//! The tray's grouping and each group's words, without a database.
use super::*;
use crate::countersign_tray::view::list_view;
use crate::countersign_tray::view::tests::{day, id, two_moves, utc, waiting};

/// Three moves by one mover from chart 1 to chart 2 on one basis (so: one group), recorded at
/// the same time, with the charts and names `two_moves` reads.
fn three() -> TrayRead {
    let mut read = two_moves();
    read.moves = (10..13)
        .map(|n| waiting(n, 1, 2, "kid-sue", false))
        .collect();
    read
}

fn only_group(read: TrayRead) -> GroupView {
    let mut list = list_view(Ok(read), &utc(), day(5));
    assert_eq!(list.error, None);
    assert_eq!(list.groups.len(), 1, "{:?}", list.groups);
    list.groups.remove(0)
}

/// The move ids of each group, in the order `grouped` gives them.
fn ids(moves: &[PendingMove]) -> Vec<Vec<Uuid>> {
    grouped(moves)
        .iter()
        .map(|g| g.iter().map(|m| m.move_id).collect())
        .collect()
}

/// Another mover, From chart, To chart or basis each stands alone; a group stands where its first
/// move stood (so tier 3 stays first), and its moves keep the node's order.
#[test]
fn moves_group_by_mover_both_charts_and_basis_in_the_nodes_order() {
    let mut other_basis = waiting(15, 1, 2, "a", false);
    other_basis.basis = "other".into();
    let moves = vec![
        waiting(10, 1, 2, "a", true),
        waiting(11, 1, 2, "b", false),
        waiting(12, 1, 3, "a", false),
        waiting(13, 3, 2, "a", false),
        waiting(14, 1, 2, "a", false),
        other_basis,
    ];
    assert_eq!(
        ids(&moves),
        vec![
            vec![id(10), id(14)],
            vec![id(11)],
            vec![id(12)],
            vec![id(13)],
            vec![id(15)],
        ]
    );
}

#[test]
fn same_group_needs_one_key_and_at_least_one_move() {
    let (a, b, c) = (
        waiting(10, 1, 2, "a", false),
        waiting(11, 1, 2, "a", false),
        waiting(12, 1, 2, "b", false),
    );
    assert!(same_group(&[&a, &b]));
    assert!(!same_group(&[&a, &b, &c]));
    assert!(!same_group(&[]));
}

#[test]
fn an_entry_named_by_another_waiting_move_is_shared_whoever_filed_it() {
    let a = waiting(10, 1, 2, "a", false);
    let mut b = waiting(11, 2, 3, "b", false);
    let alone = [a.clone(), b.clone()];
    assert!(!shares_an_entry(&a, &alone));
    b.events.push(a.events[0]);
    let both = [a.clone(), b.clone()];
    assert!(shares_an_entry(&a, &both) && shares_an_entry(&b, &both));
}

#[test]
fn a_group_of_one_keeps_the_rows_summary() {
    let mut read = three();
    read.moves.truncate(1);
    let group = only_group(read);
    assert!(group.single);
    assert_eq!(group.key, id(10).to_string());
    assert_eq!(
        group.summary,
        "A note \u{b7} moved by Dr Sue \u{b7} recorded here 3 Dec 14:02"
    );
}

#[test]
fn a_group_of_three_counts_its_entries() {
    let group = only_group(three());
    assert!(!group.single);
    assert_eq!(group.moves.len(), 3);
    assert_eq!(
        group.summary,
        "3 entries \u{b7} moved by Dr Sue \u{b7} recorded here 3 Dec 14:02"
    );
}

/// "from" the EARLIEST time, which need not be the first move's (the node's order is not time's).
#[test]
fn different_times_read_from_the_earliest() {
    let mut read = three();
    read.moves[2].recorded_at = "2026-12-02 08:00:00+00".into();
    assert_eq!(
        only_group(read).summary,
        "3 entries \u{b7} moved by Dr Sue \u{b7} recorded here from 2 Dec 08:00"
    );
}

/// With a time that does not parse, "earliest" is not known: the first move's words stand.
#[test]
fn an_unparsable_time_falls_back_to_the_first_moves() {
    let mut read = three();
    read.moves[1].recorded_at = "2026-12-02 08:00:00+00".into();
    read.moves[2].recorded_at = "not a time".into();
    assert_eq!(
        only_group(read).summary,
        "3 entries \u{b7} moved by Dr Sue \u{b7} recorded here from 3 Dec 14:02"
    );
}

#[test]
fn a_reason_all_give_is_said_once() {
    let group = only_group(three());
    assert_eq!(group.reason.as_deref(), Some("Filed in the wrong chart"));
    assert!(group.moves.iter().all(|m| m.reason.is_none()));
}

#[test]
fn reasons_that_differ_are_said_per_entry() {
    let mut read = three();
    read.moves[1].reason = "Another".into();
    let group = only_group(read);
    assert_eq!(group.reason, None);
    let each: Vec<_> = group.moves.iter().map(|m| m.reason.as_deref()).collect();
    assert_eq!(
        each,
        [
            Some("Filed in the wrong chart"),
            Some("Another"),
            Some("Filed in the wrong chart")
        ]
    );
}

/// A move whose events this node does not hold is still counted, and worded as a record.
#[test]
fn a_move_with_unheld_events_is_counted_as_a_record() {
    let mut read = three();
    read.event_types
        .insert(id(110), "clinical.note.asserted".into());
    read.event_types.remove(&id(112));
    let group = only_group(read);
    assert!(group.summary.starts_with("3 entries "), "{}", group.summary);
    assert_eq!(group.moves[0].kind_words, "A note");
    assert_eq!(group.moves[2].kind_words, "A record");
}
