//! Tests for `view.rs`: what each kind of item does to the light, the count and the spoken name,
//! the 7 days of an undone move, one item for every mark, what no payload may hold, who is offered
//! Withdraw, the tags, and the allergy alert. The sentences of the marks are pinned beside their
//! functions (`reattribution/marks_view_tests.rs`, `exception_view_tests.rs`). Pure: a fixed zone
//! and clock.
use super::*;
use crate::notes::compound::tests::{note, signed};
use crate::reattribution::exception_view::tests as ex;
use crate::reattribution::marks_view::tests as mv;
use cairn_node::note::view::{NoteGrade, PartWriter};

const MARK_KINDS: [MarkKind; 4] = [
    MarkKind::Arrived,
    MarkKind::Left,
    MarkKind::WaitingHere,
    MarkKind::WaitingToArrive,
];
const EXCEPTION_KINDS: [ExceptionKind; 5] = [
    ExceptionKind::Declined,
    ExceptionKind::Returned,
    ExceptionKind::TakenBack,
    ExceptionKind::ArrivedUncounted,
    ExceptionKind::LeftUncounted,
];

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

/// Event types that read as each statement kind, and the kind they must read as.
fn statements() -> [(StatementKind, Vec<String>); 6] {
    [
        (StatementKind::Note, "clinical.note.asserted"),
        (StatementKind::AllergyLine, "clinical.allergy.asserted"),
        (StatementKind::AllergyNone, "clinical.allergy-none.asserted"),
        (
            StatementKind::MedicationLine,
            "clinical.medication.asserted",
        ),
        (StatementKind::DemographicEntry, "demographic.name.asserted"),
        (StatementKind::Record, "x.unknown"),
    ]
    .map(|(kind, t)| {
        let types = vec![t.to_string()];
        assert_eq!(statement_kind(&types), kind);
        (kind, types)
    })
}

/// A record with nothing to say, read at 05:00 on 3 Nov 2026 in Brisbane.
fn nothing() -> StatusRead {
    StatusRead::nothing(ex::bne_at("05:00"))
}

fn with_marks(marks: Vec<Mark>) -> StatusRead {
    StatusRead { marks, ..nothing() }
}

fn with_exceptions(exceptions: Vec<ExceptionMark>) -> StatusRead {
    StatusRead {
        exceptions,
        ..nothing()
    }
}

/// One mark of `kind`, move 90, about `types`; events 1 and 2 where the node names any.
fn one_mark(kind: MarkKind, types: Vec<String>) -> StatusRead {
    let events: &[u128] = match kind {
        MarkKind::Arrived | MarkKind::WaitingHere => &[1, 2],
        MarkKind::Left | MarkKind::WaitingToArrive => &[],
    };
    with_marks(vec![Mark {
        event_types: types,
        ..mv::mark(kind, 90, events)
    }])
}

fn one_exception(kind: ExceptionKind) -> StatusRead {
    let events: &[u128] = if kind.names_events() { &[1, 2] } else { &[] };
    with_exceptions(vec![ex::mark(kind, 90, events)])
}

/// Notes 1 (Dr Ada, signed) and, adding to it, 2 (Nurse A) and 3 (Nurse B), both unsigned; and
/// note 4, all well.
fn a_note_in_trouble() -> StatusRead {
    let mut read = nothing();
    let mut unsigned = |n, by: &str| {
        let mut p = note(n, 7, Some(1), n as i64 * 10, NoteGrade::WentInUnsigned);
        p.writer = PartWriter::Drafted(by.into());
        read.notes.notes.push(p);
    };
    unsigned(2, "Nurse A");
    unsigned(3, "Nurse B");
    read.notes.notes.push(note(1, 7, None, 0, signed("Dr Ada")));
    read.notes.notes.push(note(4, 7, None, 5, signed("Dr Ada")));
    read
}

fn unreadable_notes(n: usize) -> StatusRead {
    let mut read = nothing();
    read.notes.unshown.unreadable = n;
    read
}

fn view(read: &StatusRead) -> RecordStatusView {
    status_view(read, &ex::bne())
}

/// The one item of `v`, whichever group it is in.
fn only(v: RecordStatusView) -> ItemView {
    let mut all: Vec<ItemView> = v.attention.into_iter().chain(v.moved).collect();
    assert_eq!(all.len(), 1, "{all:?}");
    all.remove(0)
}

fn keys(items: &[ItemView]) -> Vec<&str> {
    items.iter().map(|i| i.key.as_str()).collect()
}

#[test]
fn each_kind_colours_the_light_as_the_design_says() {
    let mut table = vec![
        ("nothing", nothing(), "green", 0),
        ("a note in trouble", a_note_in_trouble(), "amber", 1),
        ("a note unread", unreadable_notes(1), "amber", 1),
    ];
    for (kind, types) in statements() {
        let arriving = match kind {
            StatementKind::AllergyLine | StatementKind::Record => "red",
            _ => "amber",
        };
        for (mark, state, count) in [
            (MarkKind::WaitingHere, "red", 1),
            (MarkKind::WaitingToArrive, arriving, 1),
            (MarkKind::Arrived, "green", 0),
            (MarkKind::Left, "green", 0),
        ] {
            table.push((kind.words(), one_mark(mark, types.clone()), state, count));
        }
    }
    for (name, kind, state) in [
        ("declined", ExceptionKind::Declined, "amber"),
        ("returned", ExceptionKind::Returned, "amber"),
        ("taken back", ExceptionKind::TakenBack, "amber"),
        ("arrived uncounted", ExceptionKind::ArrivedUncounted, "red"),
        ("left uncounted", ExceptionKind::LeftUncounted, "red"),
    ] {
        table.push((name, one_exception(kind), state, 1));
    }
    for (name, read, state, count) in table {
        let v = view(&read);
        let what = format!("{name}: {:?}", read.marks);
        assert_eq!((v.state, v.count), (state, count), "{what}");
        assert_eq!(v.attention.len(), count, "{what}");
        assert!(v.attention.iter().all(|i| i.tone == state), "{what}");
        assert!(v.moved.iter().all(|i| i.tone == "history"), "{what}");
        assert_eq!(v.doubt, None, "{what}");
        let spoken = match count {
            0 => "Record status: nothing outstanding",
            _ => "Record status: 1 thing needs attention",
        };
        assert_eq!(v.spoken, spoken, "{what}");
    }
}

/// Red first, then amber, newest first within each; the history apart, newest first.
#[test]
fn the_worst_state_wins_and_the_count_is_red_and_amber_together() {
    let at = |m: Mark, hh_mm| Mark {
        recorded_at: ex::bne_at(hh_mm),
        ..m
    };
    let mut read = a_note_in_trouble(); // recorded last year: the oldest of the amber ones
    read.notes.unshown.unreadable = 1; // no time of its own: last
    read.marks = vec![
        at(mv::mark(MarkKind::WaitingHere, 80, &[1]), "03:00"),
        at(mv::mark(MarkKind::WaitingHere, 81, &[2]), "03:10"),
        at(mv::mark(MarkKind::WaitingToArrive, 82, &[]), "03:45"),
        at(mv::mark(MarkKind::Left, 83, &[]), "03:00"),
        at(mv::mark(MarkKind::Arrived, 84, &[3]), "03:10"),
    ];
    // Filed 03:40, declined 04:10: placed by when it was undone, so before the 03:45 one.
    read.exceptions = vec![ex::mark(ExceptionKind::Declined, 85, &[3])];
    let v = view(&read);
    assert_eq!((v.state, v.count), ("red", 6));
    assert_eq!(v.spoken, "Record status: 6 things need attention");
    let of = |n: u128, word: &str| format!("{}:{word}", id(n));
    assert_eq!(
        keys(&v.attention),
        [
            of(81, "waiting-here"),
            of(80, "waiting-here"),
            of(85, "declined"),
            of(82, "waiting-to-arrive"),
            format!("note:{}", id(1)),
            "notes-unshown".to_string(),
        ]
    );
    assert_eq!(keys(&v.moved), [of(84, "arrived"), of(83, "left")]);
}

#[test]
fn a_doubted_link_an_unreadable_note_and_an_unknown_kind_are_never_green() {
    let unknown = one_mark(MarkKind::WaitingToArrive, vec!["x.unknown".into()]);
    assert_eq!(view(&unknown).state, "red");
    assert_eq!(view(&unreadable_notes(2)).state, "amber");
    // Whatever else was read, and the items are still listed.
    for (read, count) in [
        (nothing(), 0),
        (a_note_in_trouble(), 1),
        (one_exception(ExceptionKind::ArrivedUncounted), 1),
    ] {
        let v = view(&StatusRead {
            in_doubt: true,
            ..read
        });
        assert_eq!((v.state, v.count), ("unknown", count));
        assert_eq!(v.attention.len(), count);
        assert_eq!(v.spoken, "Record status: could not be read");
        assert_eq!(
            v.doubt,
            Some(
                "A link of this record is in doubt, so the linked charts' entries were not looked \
                 at."
            )
        );
    }
}

#[test]
fn an_undone_move_is_amber_for_seven_days_by_the_nodes_clock() {
    for kind in [
        ExceptionKind::Declined,
        ExceptionKind::Returned,
        ExceptionKind::TakenBack,
    ] {
        let mut read = one_exception(kind);
        // Counted from the withdrawal (04:10), not from when the move was filed (03:40).
        read.now = ex::bne_at("04:10") + TimeDelta::days(7);
        let v = view(&read);
        assert_eq!((v.state, v.count), ("amber", 1), "{kind:?}");
        read.now += TimeDelta::seconds(1);
        let v = view(&read);
        assert_eq!((v.state, v.count), ("green", 0), "{kind:?}");
        assert_eq!(v.moved.len(), 1, "{kind:?}: history, never dropped");
    }
}

#[test]
fn every_mark_of_every_statement_kind_gives_exactly_one_item() {
    let mut seen = HashSet::new();
    for (statement, types) in statements() {
        let marks = MARK_KINDS.map(|k| one_mark(k, types.clone()));
        let exceptions = EXCEPTION_KINDS.map(|k| {
            let mut read = one_exception(k);
            read.exceptions[0].event_types = types.clone();
            read
        });
        for read in marks.into_iter().chain(exceptions) {
            let item = only(view(&read));
            assert!(
                item.words
                    .to_lowercase()
                    .contains(&statement.words().to_lowercase()),
                "{}",
                item.words
            );
            assert_eq!(item.move_id, Some(id(90).to_string()));
            // No reason on a chart the entry is not on yet, or no longer: it may name the allergen.
            let withheld = read
                .marks
                .iter()
                .any(|m| m.kind == MarkKind::WaitingToArrive)
                || read
                    .exceptions
                    .iter()
                    .any(|m| m.kind == ExceptionKind::TakenBack);
            assert_eq!(item.reason.is_none(), withheld, "{}", item.words);
            seen.insert(item.key);
        }
    }
    assert_eq!(seen.len(), 9, "each kind has its own key: {seen:?}");
}

/// Chart A never names chart B: no uuid in the JSON but the move's own, even when the node's mark
/// carried event ids (it never sends them for these kinds).
#[test]
fn what_left_or_waits_to_arrive_carries_no_event_id() {
    let reads = [
        with_marks(vec![mv::mark(MarkKind::Left, 90, &[7])]),
        with_marks(vec![mv::mark(MarkKind::WaitingToArrive, 90, &[7])]),
        with_exceptions(vec![ex::mark(ExceptionKind::TakenBack, 90, &[7])]),
        with_exceptions(vec![ex::mark(ExceptionKind::LeftUncounted, 90, &[7])]),
    ];
    for read in reads {
        let json = serde_json::to_string(&view(&read)).unwrap();
        let ids: HashSet<String> = mv::uuids_in(&json).into_iter().collect();
        assert_eq!(ids, HashSet::from([id(90).to_string()]), "{json}");
    }
}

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

/// Only what may be another patient's is tagged: each named event, with the item that says why.
#[test]
fn two_moves_naming_two_parts_of_one_note_give_two_items_and_a_tag_each() {
    let mut read = a_note_in_trouble();
    read.marks = vec![
        mv::mark(MarkKind::WaitingHere, 80, &[1]),
        mv::mark(MarkKind::Arrived, 81, &[4]),
    ];
    read.exceptions = vec![
        ex::mark(ExceptionKind::ArrivedUncounted, 82, &[2]),
        ex::mark(ExceptionKind::Declined, 83, &[4]),
    ];
    let v = view(&read);
    let waiting = format!("{}:waiting-here", id(80));
    let uncounted = format!("{}:arrived-uncounted", id(82));
    let tags: Vec<(&str, &str)> = v
        .tags
        .iter()
        .map(|t| (t.event_id.as_str(), t.item.as_str()))
        .collect();
    let (one, two) = (id(1).to_string(), id(2).to_string());
    assert_eq!(tags, [(&*one, &*waiting), (&*two, &*uncounted)]);
    let red: Vec<&str> = v
        .attention
        .iter()
        .filter(|i| i.tone == "red")
        .map(|i| i.key.as_str())
        .collect();
    assert_eq!(red, [waiting, uncounted]);
    assert_eq!(
        held_by_moves(&read.marks, &read.exceptions),
        HashSet::from([id(1), id(2)])
    );
}

/// One item, however many of its parts are in trouble, named by the note's first line as a screen
/// reader hears it, and leading to any of its parts. A note that is all well gives none.
#[test]
fn a_note_in_trouble_is_one_item_named_as_it_is_heard() {
    let item = only(view(&a_note_in_trouble()));
    assert_eq!(item.key, format!("note:{}", id(1)));
    assert_eq!(
        item.words,
        "A note's signatures are not all well: Dr Ada, 03:00 3 Nov 2025 (stated)."
    );
    assert_eq!(item.go_to, [1, 2, 3].map(|n| id(n).to_string()));
    assert_eq!(item.go_to_label, "Go to the note");
    assert_eq!((item.settle, item.move_id), (None, None));
    // The note's chart (7) may be a linked one, and no view names a chart.
    let json = serde_json::to_string(&view(&a_note_in_trouble())).unwrap();
    assert!(!json.contains(&id(7).to_string()), "{json}");

    let mut read = a_note_in_trouble();
    read.notes.notes.truncate(1); // the addendum by Nurse A alone
    assert_eq!(
        only(view(&read)).words,
        "A note's signatures are not all well: Adds to a note not shown here · unverified Nurse \
         A, 03:20 3 Nov 2025 (stated)."
    );
}

#[test]
fn notes_that_cannot_be_read_say_how_many() {
    let item = only(view(&unreadable_notes(3)));
    assert_eq!(item.key, "notes-unshown");
    assert_eq!(
        item.words,
        "3 notes cannot be read on this terminal, so they are not shown."
    );
    assert!(item.go_to.is_empty());
}

#[test]
fn an_allergy_line_waiting_to_arrive_raises_the_alert_and_a_none_known_does_not() {
    for mark in MARK_KINDS {
        for (statement, types) in statements() {
            let raised =
                mark == MarkKind::WaitingToArrive && statement == StatementKind::AllergyLine;
            let expected = AlertView {
                text: "An allergy line is waiting to be moved here from another patient's chart.",
                item: format!("{}:waiting-to-arrive", id(90)),
            };
            assert_eq!(
                view(&one_mark(mark, types)).allergy_alert,
                raised.then_some(expected),
                "{mark:?} {statement:?}"
            );
        }
    }
}

/// Of several, the alert opens the newest: the first of them in the panel, whatever stands above
/// it there.
#[test]
fn the_allergy_alert_opens_the_first_waiting_allergy_in_the_panel() {
    let [_, (_, allergy), _, _, _, (_, unknown)] = statements();
    let mark = |n, types: &Vec<String>, hh_mm| Mark {
        recorded_at: ex::bne_at(hh_mm),
        event_types: types.clone(),
        ..mv::mark(MarkKind::WaitingToArrive, n, &[])
    };
    let v = view(&with_marks(vec![
        mark(80, &allergy, "03:00"),
        mark(81, &allergy, "03:30"),
        mark(82, &unknown, "03:40"),
        mark(83, &allergy, "03:10"),
    ]));
    let first = |i: &&ItemView| i.words.starts_with("An allergy line");
    let first = &v.attention.iter().find(first).unwrap().key;
    assert_eq!(*first, format!("{}:waiting-to-arrive", id(81)));
    assert_eq!(v.allergy_alert.unwrap().item, *first);
    assert!(v.attention[0].key.starts_with(&id(82).to_string()));
}
