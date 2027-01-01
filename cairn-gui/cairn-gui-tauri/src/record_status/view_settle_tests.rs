//! Tests for `view.rs`, split from `view_tests.rs` for its size: who may settle an item, by which
//! button or where, and which items lead to an entry on this chart. Its helpers are that file's.
use super::*;

#[test]
fn only_the_mover_is_offered_withdraw_on_an_uncounted_arrival() {
    let mut read = one_exception(ExceptionKind::ArrivedUncounted);
    read.claims_moves.insert(id(91)); // the mover of some other move
    let other = only(view(&read));
    assert!(!other.can_withdraw);
    assert_eq!(
        other.settle.as_deref(),
        Some(
            "It can be withdrawn by Dr Bea, when named under \"Who's here?\", or by somebody who \
             may countersign, at the front door under \"Moves waiting for a second signature\"."
        )
    );
    read.exceptions[0].mover_name = None;
    assert_eq!(
        only(view(&read)).settle.as_deref(),
        Some(
            "It can be withdrawn by someone not enrolled at this node, or by somebody who may \
             countersign, at the front door under \"Moves waiting for a second signature\"."
        )
    );
    read.claims_moves.insert(id(90));
    let mover = only(view(&read));
    assert!(mover.can_withdraw);
    assert_eq!(mover.settle, None);
    assert_eq!(mover.go_to, [id(1).to_string(), id(2).to_string()]);
}

#[test]
fn a_waiting_move_from_here_can_always_be_withdrawn() {
    let item = only(view(&one_mark(
        MarkKind::WaitingHere,
        vec!["clinical.medication.asserted".into()],
    )));
    assert!(item.can_withdraw);
    assert_eq!(item.settle, None);
    assert_eq!(item.reason.as_deref(), Some("Filed in the wrong chart"));
    assert_eq!(item.go_to, [id(1).to_string(), id(2).to_string()]);
    assert_eq!(item.go_to_label, "Go to the entry");
}

/// History and undone moves have no act, but the entry is on this chart, so each leads to it.
#[test]
fn every_item_about_an_entry_here_leads_to_it() {
    for read in [
        one_mark(MarkKind::Arrived, vec!["clinical.note.asserted".into()]),
        one_exception(ExceptionKind::Declined),
        one_exception(ExceptionKind::Returned),
    ] {
        let item = only(view(&read));
        assert_eq!(
            item.go_to,
            [id(1).to_string(), id(2).to_string()],
            "{}",
            item.key
        );
    }
}

/// No other move has a button; the two that something outside this chart settles say who and where.
#[test]
fn what_no_button_settles_says_who_does() {
    let types = vec!["clinical.note.asserted".to_string()];
    const ARRIVES: &str = "Someone who may countersign finds it at the front door, under \"Moves \
                           waiting for a second signature\".";
    const LEFT: &str = "Somebody who may countersign can settle it at the front door, under \
                        \"Moves waiting for a second signature\".";
    for (read, settle) in [
        (
            one_mark(MarkKind::WaitingToArrive, types.clone()),
            Some(ARRIVES),
        ),
        (one_exception(ExceptionKind::LeftUncounted), Some(LEFT)),
        (one_mark(MarkKind::Arrived, types.clone()), None),
        (one_mark(MarkKind::Left, types), None),
        (one_exception(ExceptionKind::Declined), None),
        (one_exception(ExceptionKind::Returned), None),
        (one_exception(ExceptionKind::TakenBack), None),
    ] {
        let item = only(view(&read));
        assert!(!item.can_withdraw, "{}", item.words);
        assert_eq!(item.settle.as_deref(), settle, "{}", item.words);
    }
}
