//! Reattribution slice 5c-2, Task 1 (#1302): the move sheet's read answers what a person ENTERED
//! on a record, whole statement by whole statement, and nothing that was there before them
//! (db/099; ADR-0127; design
//! `docs/superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md`, "5c-2").
//!
//! What a sheet gets wrong by taking too much is a patient's own medicine leaving with the
//! mistake, so most of these are about what is NOT the person's: a medicine they only stopped,
//! words they only signed, an entry from another day or another node. Why a statement cannot move,
//! its doses and the entry pressed by name are `reattribution_sheet_more.rs`.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`; the sheet is
//! read on the window's own login.

#[path = "common/allergy_line_kit.rs"]
mod allergy_line_kit;
mod common;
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

use allergy_line_kit::entry;
use cairn_event::note_attestation::{VouchAct, VouchRole};
use medication_line_kit::{authored, line, restored};
use note_vouch_kit::{address_hex, submit_vouch, timer_part, timer_part_by, Vouch};
use reattribution_kit::{compound, signed, world};
use sheet_kit::{aged, hands_of, holding, ids, made_at, read, unreadable, ALLERGIES, MEDS, NOTES};
use uuid::Uuid;

fn sorted(v: &[Uuid]) -> Vec<Uuid> {
    let mut v = v.to_vec();
    v.sort();
    v
}

db_test!(
    a_note_an_allergy_and_a_medication_line_each_come_back_whole_and_once,
    |owner, window| {
        let w = world(&owner).await;
        let (root, vouch, addendum) = compound(&mut owner, &w, w.a).await;
        let note = read(&window, &[w.a], NOTES, None).await;
        assert_eq!(note.statements.len(), 1, "{note:#?}");
        let s = holding(&note, root);
        assert_eq!(ids(s), sorted(&[root, vouch, addendum]));
        assert!(s.begun_by_them() && !s.named && s.cannot.is_none());
        assert_eq!(s.chart, w.a);
        // Oldest first, and only the root begins it.
        let begins: Vec<_> = s.events.iter().map(|e| (e.id, e.begins, e.adds)).collect();
        assert_eq!(
            begins,
            vec![
                (root, true, false),
                (vouch, false, false),
                (addendum, false, true)
            ]
        );

        let first = entry(&mut owner, &w, w.a, "penicillin", None).await;
        let fixed = entry(&mut owner, &w, w.a, "penicillin", Some(first)).await;
        let allergy = read(&window, &[w.a], ALLERGIES, None).await;
        assert_eq!(allergy.statements.len(), 1, "{allergy:#?}");
        let s = holding(&allergy, fixed);
        assert_eq!(ids(s), sorted(&[first, fixed]));
        assert!(s.begun_by_them() && s.threads.is_empty());

        let l = line(&mut owner, &w, w.a).await;
        let med = read(&window, &[w.a], MEDS, None).await;
        assert_eq!(med.statements.len(), 1, "{med:#?}");
        let s = holding(&med, l.statement);
        assert_eq!(ids(s), l.all());
        assert!(s.begun_by_them());
        assert_eq!(s.threads, vec![l.thread]);
        for e in &s.events {
            let wrote = e.id != l.sign_off; // the sign-off is a signature, not words
            assert_eq!((e.wrote, e.signed), (wrote, true), "{e:#?}");
            assert!(e.fresh && e.others.is_empty(), "{e:#?}");
        }
        assert_eq!((med.unread, med.gone.len()), (0, 0));
    }
);

// A line with a version set aside, checked and restored is still one line of theirs; the restore
// begins nothing, so a line that is ONLY a restore would not be.
db_test!(a_restored_line_has_one_beginning, |owner, window| {
    let w = world(&owner).await;
    let r = restored(&mut owner, &w, w.a).await;
    let s = read(&window, &[w.a], MEDS, None).await;
    let st = holding(&s, r.restore_event);
    assert_eq!(ids(st), r.all());
    assert!(st.begun_by_them(), "{st:#?}");
    let begins: Vec<_> = st
        .events
        .iter()
        .filter(|e| e.begins)
        .map(|e| e.id)
        .collect();
    assert_eq!(begins, vec![r.original.statement]);
});

// The anti-goal: this patient's own medicine must never leave with the mistake. The clinician
// stopped it on the wrong chart; somebody else began it.
db_test!(
    a_medicine_they_only_stopped_is_not_theirs,
    |owner, window| {
        let w = world(&owner).await;
        let nurse = hands_of(&owner, &w, "nia", "Nurse Nia").await;
        let l = line(&mut owner, &nurse, w.a).await;
        let stop = med_restore_kit::stop_body(&owner, &w.node_kid, w.a, l.thread).await;
        let stop = authored(&mut owner, &w, vec![stop]).await[0];

        let s = read(&window, &[w.a], MEDS, None).await;
        let st = holding(&s, stop);
        assert!(!st.begun_by_them(), "begun by the nurse: {st:#?}");
        let own = st.events.iter().find(|e| e.id == stop).unwrap();
        assert!(own.wrote && own.others.is_empty());
        let began = st.events.iter().find(|e| e.id == l.statement).unwrap();
        assert!(!began.wrote && !began.signed);
        assert_eq!(began.others, vec![Some("Nurse Nia".into())]);

        // Its beginning cannot be read here: the first event left is the clinician's own stop.
        unreadable(&owner, l.statement, &["medication_statement"]).await;
        let s = read(&window, &[w.a], MEDS, None).await;
        let st = holding(&s, stop);
        assert!(!st.begun_by_them(), "{st:#?}");
        assert_eq!(s.unread, 1);
    }
);

// An allergy entry that corrects one this node cannot read is not a beginning either.
db_test!(
    a_correction_of_an_unreadable_entry_is_not_theirs,
    |owner, window| {
        let w = world(&owner).await;
        let first = entry(&mut owner, &w, w.a, "penicillin", None).await;
        let fixed = entry(&mut owner, &w, w.a, "penicillin", Some(first)).await;
        assert!(holding(&read(&window, &[w.a], ALLERGIES, None).await, fixed).begun_by_them());
        unreadable(&owner, first, &["clinical_allergy"]).await;
        let s = read(&window, &[w.a], ALLERGIES, None).await;
        let st = holding(&s, fixed);
        assert!(!st.begun_by_them(), "{st:#?}");
    }
);

// Signing for a nurse's words does not make them the doctor's entry; the doctor's own words are
// theirs though the timer, not the doctor, committed them.
db_test!(
    what_they_wrote_is_theirs_and_what_they_signed_is_not,
    |owner, window| {
        let w = world(&owner).await;
        hands_of(&owner, &w, "nia", "Nurse Nia").await;
        let nurses = timer_part_by(&mut owner, &w.node_sk, w.a, "nia", None).await;
        let vouch = submit_vouch(
            &owner,
            &Vouch {
                patient: w.a,
                target: nurses,
                address: address_hex(&owner, nurses).await,
                act: VouchAct::SignOff,
                role: VouchRole::Attested,
                sk: &w.human_sk,
                kid: &w.human_kid,
            },
        )
        .await
        .unwrap();
        let own = timer_part(&mut owner, &w.node_sk, w.a).await;

        let s = read(&window, &[w.a], NOTES, None).await;
        let st = holding(&s, nurses);
        assert!(!st.begun_by_them(), "{st:#?}");
        let sig = st.events.iter().find(|e| e.id == vouch).unwrap();
        assert!(sig.signed && !sig.wrote, "{sig:#?}");
        let st = holding(&s, own);
        assert!(st.begun_by_them(), "{st:#?}");
    }
);

// Only the last 24 h, and only what was made at this node: a peer's entry that arrives while the
// chart is open was recorded here today and is not something anybody just entered.
db_test!(
    an_old_entry_and_another_nodes_are_not_listed,
    |owner, window| {
        let w = world(&owner).await;
        let old = signed(&mut owner, &w, w.a, None).await;
        aged(&owner, old, 25).await;
        let new = signed(&mut owner, &w, w.a, None).await;
        let s = read(&window, &[w.a], NOTES, None).await;
        assert_eq!(s.statements.len(), 1, "{s:#?}");
        assert!(holding(&s, new).begun_by_them());
        assert!(read(&window, &[w.a], "another-node", None)
            .await
            .statements
            .is_empty());

        // Just inside the window: 23 h ago is still theirs to take. (Without this a window of one
        // hour would pass everything above.)
        let recent = signed(&mut owner, &w, w.a, None).await;
        aged(&owner, recent, 23).await;
        let s = read(&window, &[w.a], NOTES, None).await;
        assert!(holding(&s, recent).begun_by_them(), "{s:#?}");

        // Something of theirs from today on an entry of theirs from yesterday: listed, and not
        // theirs to take.
        let today = signed(&mut owner, &w, w.a, Some(old)).await;
        let s = read(&window, &[w.a], NOTES, None).await;
        let st = holding(&s, today);
        assert_eq!(ids(st), sorted(&[old, today]));
        assert!(!st.begun_by_them(), "{st:#?}");

        // And theirs from today, but made at another node: the same.
        let away = signed(&mut owner, &w, w.a, None).await;
        let here = signed(&mut owner, &w, w.a, Some(away)).await;
        made_at(&owner, away, "another-node").await;
        let s = read(&window, &[w.a], NOTES, None).await;
        assert!(!holding(&s, here).begun_by_them(), "{s:#?}");
    }
);

// Nothing of a chart nobody asked about, and nobody but the window may ask.
db_test!(only_the_charts_asked_for_are_answered, |owner, window| {
    let w = world(&owner).await;
    let here = signed(&mut owner, &w, w.a, None).await;
    let there = signed(&mut owner, &w, w.b, None).await;
    let s = read(&window, &[w.a], NOTES, None).await;
    assert_eq!(s.statements.len(), 1);
    holding(&s, here);
    let both = read(&window, &[w.a, w.b], NOTES, None).await;
    assert_eq!(holding(&both, there).chart, w.b);
    assert_eq!(holding(&both, here).chart, w.a);

    for (role, may) in [("cairn_window", true), ("cairn_agent", false)] {
        let got: bool = owner
            .query_one(
                "SELECT has_function_privilege($1, \
                 'cairn_reattribution_sheet(uuid[], text, text, uuid)', 'EXECUTE')",
                &[&role],
            )
            .await
            .unwrap()
            .get(0);
        assert_eq!(got, may, "{role}");
    }
});
