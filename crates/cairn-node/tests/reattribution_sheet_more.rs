//! Reattribution slice 5c-2, Task 1 (#1302), continued from `reattribution_sheet.rs`: why a
//! statement cannot move now, the doses a move must account for, the entry *Move* was pressed on,
//! and what has already left (db/099; ADR-0127).
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`; the sheet is
//! read on the window's own login.

#[path = "common/allergy_line_kit.rs"]
mod allergy_line_kit;
mod common;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[macro_use]
#[path = "common/exception_marks_kit.rs"]
mod exception_marks_kit;
#[path = "common/given_kit.rs"]
mod given_kit;
#[path = "common/med_restore_kit.rs"]
mod med_restore_kit;
#[path = "common/medication_kit.rs"]
mod medication_kit;
#[path = "common/medication_line_kit.rs"]
mod medication_line_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;
#[allow(unused_macros)]
#[macro_use]
#[path = "common/set_aside_kit.rs"]
mod set_aside_kit;
#[path = "common/sheet_kit.rs"]
mod sheet_kit;
#[path = "common/uncounted_kit.rs"]
mod uncounted_kit;

use allergy_line_kit::entry;
use cairn_node::note::draft::save_part;
use cairn_node::reattribution_sheet::Cannot;
use countersign_kit::{admit, case, peer_move, withdraw};
use medication_line_kit::{given, line, reconcile, separate, strike};
use reattribution_kit::{compound, mv, signed, world};
use sheet_kit::{
    aged, hands_of, holding, ids, read, rewritten, unreadable, ALLERGIES, MEDS, NOTES,
};
use uncounted_kit::uncounted_by_old_build;
use uuid::Uuid;

db_test!(
    a_waiting_and_an_uncounted_statement_cannot_move,
    |owner, window| {
        let k = case(&mut owner).await;
        let cannot = |s: &cairn_node::reattribution_sheet::Sheet| holding(s, k.root).cannot;
        assert_eq!(cannot(&read(&window, &[k.w.a], NOTES, None).await), None);
        let m = peer_move(&owner, &k, k.w.a, k.w.b, 1).await;
        admit(&owner, &m).await;
        let s = read(&window, &[k.w.a], NOTES, None).await;
        assert_eq!(cannot(&s), Some(Cannot::Waiting));
        let w = withdraw(&owner, &k, &m, k.w.a).await;
        admit(&owner, &w).await;
        let s = read(&window, &[k.w.a], NOTES, None).await;
        assert_eq!(cannot(&s), None, "the mover took it back");
    }
);

db_test!(an_uncounted_arrival_cannot_move, |owner, window| {
    let k = case(&mut owner).await;
    uncounted_by_old_build(&owner, &k).await;
    let s = read(&window, &[k.w.b], NOTES, None).await;
    assert_eq!(holding(&s, k.root).cannot, Some(Cannot::Uncounted));
});

db_test!(a_reconciled_line_cannot_move, |owner, window| {
    let w = world(&owner).await;
    let (x, y) = (
        line(&mut owner, &w, w.a).await,
        line(&mut owner, &w, w.a).await,
    );
    reconcile(&mut owner, &w, w.a, x.thread, y.thread).await;
    let s = read(&window, &[w.a], MEDS, None).await;
    assert_eq!(
        s.statements.len(),
        2,
        "the reconciliation is in no statement: {s:#?}"
    );
    for l in [&x, &y] {
        let st = holding(&s, l.statement);
        assert_eq!((ids(st), st.cannot), (l.all(), Some(Cannot::Reconciled)));
        assert!(st.begun_by_them());
    }
    separate(&mut owner, &w, w.a, x.thread, y.thread).await;
    let s = read(&window, &[w.a], MEDS, None).await;
    assert_eq!(holding(&s, x.statement).cannot, None);
});

db_test!(a_note_somebody_is_adding_to_cannot_move, |owner, window| {
    let w = world(&owner).await;
    hands_of(&owner, &w, "nia", "Nurse Nia").await;
    let note = signed(&mut owner, &w, w.a, None).await;
    let other = signed(&mut owner, &w, w.a, None).await;
    save_part(
        &owner,
        Uuid::now_v7(),
        w.a,
        "bed-4",
        Some("nia"),
        "half a sentence",
        None,
        Some(note),
    )
    .await
    .unwrap();
    let s = read(&window, &[w.a], NOTES, None).await;
    assert_eq!(holding(&s, note).cannot, Some(Cannot::Adding));
    assert_eq!(holding(&s, other).cannot, None, "the rest can");
});

// An addition whose first note has no row here: listed as the one event it is, never dropped.
db_test!(
    a_note_that_cannot_be_read_whole_is_listed_and_cannot_move,
    |owner, window| {
        let w = world(&owner).await;
        let root = signed(&mut owner, &w, w.a, None).await;
        let added = signed(&mut owner, &w, w.a, Some(root)).await;
        unreadable(&owner, root, &["clinical_note"]).await;
        let s = read(&window, &[w.a], NOTES, None).await;
        let st = holding(&s, added);
        assert_eq!(
            (ids(st), st.cannot),
            (vec![added], Some(Cannot::Unreadable))
        );
        assert!(!st.begun_by_them());
        assert_eq!(s.statements.len(), 2, "{s:#?}");
        assert!(!holding(&s, root).begun_by_them());
    }
);

db_test!(only_standing_doses_are_named, |owner, window| {
    let w = world(&owner).await;
    let nurse = hands_of(&owner, &w, "nia", "Nurse Nia").await;
    let l = line(&mut owner, &w, w.a).await;
    let struck = given(&mut owner, &nurse, w.a, l.thread).await;
    strike(&mut owner, &nurse, w.a, l.thread, struck).await;
    let stands = given(&mut owner, &nurse, w.a, l.thread).await;
    let s = read(&window, &[w.a], MEDS, None).await;
    let st = holding(&s, l.statement);
    assert_eq!(st.doses, vec![stands]);
    assert_eq!(
        st.cannot, None,
        "a dose asks a question, it holds nothing back"
    );
    assert!(st.begun_by_them(), "the nurse's dose does not make it hers");
    let dose = st.events.iter().find(|e| e.id == stands).unwrap();
    assert_eq!(dose.others, vec![Some("Nurse Nia".into())]);
    // Only a dose says when it was given, and an ordinary one completes no stop.
    let with_a_time: Vec<_> = st.events.iter().filter(|e| e.given.is_some()).collect();
    assert_eq!(with_a_time.len(), 2, "the struck dose and the standing one");
    assert!(st.events.iter().all(|e| e.completes.is_none()), "{st:#?}");

    // The time given is the dose's own, not when it was charted: charted two hours "earlier",
    // it was still given when it was given.
    let given_at = dose.given;
    aged(&owner, stands, 2).await;
    let s = read(&window, &[w.a], MEDS, None).await;
    let dose = holding(&s, l.statement)
        .events
        .iter()
        .find(|e| e.id == stands);
    let dose = dose.unwrap();
    assert_eq!(dose.given, given_at);
    // Two hours, give or take the moment between the clock's tick and the row's insert.
    let apart = (given_at.unwrap() - dose.at).num_seconds();
    assert!((7190..=7210).contains(&apart), "{apart} s: {dose:#?}");
});

// Pressed on the row: whoever made it, whenever. A medication row names its thread, no event.
db_test!(
    the_named_entry_is_answered_whoever_made_it,
    |owner, window| {
        let w = world(&owner).await;
        let nurse = hands_of(&owner, &w, "nia", "Nurse Nia").await;
        let theirs = signed(&mut owner, &w, w.a, None).await;
        let l = line(&mut owner, &nurse, w.a).await;
        aged(&owner, l.statement, 48).await;
        let s = read(&window, &[w.a], NOTES, Some(l.thread)).await;
        assert_eq!(s.statements.len(), 2, "{s:#?}");
        let st = holding(&s, l.statement);
        assert!(st.named && !st.begun_by_them());
        assert!(!holding(&s, theirs).named);

        // Their own entry, named: once, and named.
        let s = read(&window, &[w.a], NOTES, Some(theirs)).await;
        assert!(holding(&s, theirs).named && holding(&s, theirs).begun_by_them());
        assert_eq!(s.statements.len(), 1);

        // Any event of a statement names it; one on a chart not asked for names nothing.
        let s = read(&window, &[w.a], NOTES, Some(l.hold)).await;
        assert!(holding(&s, l.statement).named);
        let s = read(&window, &[w.b], NOTES, Some(l.thread)).await;
        assert!(s.statements.is_empty(), "{s:#?}");

        // Nobody is named at this terminal: the pressed entry alone.
        let charts = cairn_medication_view::ChartSet::single(w.a);
        let s = cairn_node::reattribution_sheet::sheet(&window, &charts, None, NOTES, Some(theirs))
            .await
            .unwrap();
        assert_eq!(s.statements.len(), 1);
        assert!(s.statements[0].named && !s.statements[0].begun_by_them());
    }
);

// Review Focus 1: what has left is remembered as a time and nothing else, so the window does not
// take an earlier, correct entry for the last one made.
db_test!(what_has_left_is_a_time_and_nothing_else, |owner, window| {
    let w = world(&owner).await;
    let stays = signed(&mut owner, &w, w.a, None).await;
    let goes = entry(&mut owner, &w, w.a, "penicillin", None).await;
    let before = read(&window, &[w.a], ALLERGIES, None).await;
    let made = holding(&before, goes).placed_at;
    mv(&mut owner, &w, goes, w.b).await.unwrap();
    let s = read(&window, &[w.a], ALLERGIES, None).await;
    assert_eq!((s.statements.len(), s.gone.clone()), (0, vec![made]));
    assert!(read(&window, &[w.a], NOTES, None).await.gone.is_empty());
    holding(&read(&window, &[w.a], NOTES, None).await, stays);

    let raw: String = window
        .query_one(
            "SELECT cairn_reattribution_sheet(ARRAY[$1::text::uuid], 'notewriter', $2, NULL)::text",
            &[&w.a.to_string(), &ALLERGIES],
        )
        .await
        .unwrap()
        .get(0);
    for id in [goes, w.b] {
        assert!(!raw.contains(&id.to_string()), "{raw}");
    }
    // Where it is now, it is theirs, and there it can be moved on.
    let there = read(&window, &[w.b], ALLERGIES, None).await;
    assert!(holding(&there, goes).begun_by_them());
});

// Every time they were at work here is remembered, or the sheet would tick an earlier, correct
// entry: when each note was started and last typed in, and when they signed one. NOT when the
// quarantine timer committed their words: they were not at work here then, and that time would
// mark an opening in which they only read the chart (or none, and then nothing would be ticked).
db_test!(
    what_left_marks_every_time_they_worked_on_it,
    |owner, window| {
        let w = world(&owner).await;
        // A note the timer committed, their signature of it, and their addendum.
        let (root, ..) = compound(&mut owner, &w, w.a).await;
        let sheet = read(&window, &[w.a], NOTES, None).await;
        let st = holding(&sheet, root);
        assert_eq!(st.events.len(), 3, "{st:#?}");
        // What the window counts as a time they worked here (`sheet_view.rs`, `last_act`).
        let pressed = |e: &cairn_node::reattribution_sheet::Held| {
            (e.signed || e.ended.is_none()).then_some(e.at)
        };
        let worked = st.events.iter().flat_map(|e| [pressed(e), e.ended]);
        let worked: Vec<_> = worked.flatten().chain([st.placed_at]).collect();
        let by_timer: Vec<_> = st.events.iter().filter(|e| pressed(e).is_none()).collect();
        assert!(
            !by_timer.is_empty(),
            "the timer committed the root: {st:#?}"
        );

        mv(&mut owner, &w, root, w.b).await.unwrap();
        let gone = read(&window, &[w.a], NOTES, None).await.gone;
        // Each of those times is remembered once the note has gone, by the same rule.
        assert!(worked.iter().all(|at| gone.contains(at)), "{gone:?}");
        for e in &by_timer {
            assert!(
                !gone.contains(&e.at),
                "the timer's commit is no work: {gone:?}"
            );
        }
    }
);

// A note belongs to when it was STARTED: begun on this chart, signed after coming back to it.
db_test!(a_note_is_placed_by_its_start, |owner, window| {
    let w = world(&owner).await;
    let started = note_vouch_kit::timer_part(&mut owner, &w.node_sk, w.a).await; // typed 181 min ago
    let s = read(&window, &[w.a], NOTES, None).await;
    let st = holding(&s, started);
    let waited = st.events[0].at - st.placed_at;
    assert_eq!(waited.num_minutes(), 181, "{st:#?}");
    // And its last keystroke is told apart from the timer's commit.
    let typed = st.events[0]
        .ended
        .expect("a note says when it was last typed in");
    assert!(typed >= st.placed_at && typed < st.events[0].at, "{st:#?}");
});

// A key they have replaced since still wrote what it wrote.
db_test!(an_earlier_key_of_theirs_is_theirs, |owner, window| {
    let w = world(&owner).await;
    let note = signed(&mut owner, &w, w.a, None).await;
    countersign_kit::rotate(&owner, &w.human_kid).await;
    let s = read(&window, &[w.a], NOTES, None).await;
    assert!(holding(&s, note).begun_by_them(), "{s:#?}");
});

// A peer's contributor set may be anything: it names nobody and raises nothing.
db_test!(
    a_badly_written_contributor_set_raises_nothing,
    |owner, window| {
        let w = world(&owner).await;
        let note = signed(&mut owner, &w, w.a, None).await;
        for bad in [
            "null",
            "{}",
            "[1, \"x\", null]",
            "[{\"role\": 3}]",
            "[{\"actor_id\": [1]}]",
        ] {
            rewritten(&owner, note, &format!("contributors = '{bad}'::jsonb")).await;
            let s = read(&window, &[w.a], NOTES, None).await;
            let st = holding(&s, note);
            assert!(!st.events[0].wrote && st.events[0].signed, "{bad}: {st:#?}");
        }
    }
);
