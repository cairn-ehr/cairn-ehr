//! DB-gated walks of the exception marks through the notes pane's own read (`note_list_impl`) on
//! `CAIRN_TEST_PG`, under the window's own login (#905: CI never runs these; run them locally with
//! `--nocapture` and read that no `skipped:` line shows).
//!
//! The fixture is `move_note_db_tests.rs`'s `world`: Dr Bea's signed note on chart A, who's here
//! naming Dr Sue, and chart B admitted as the move's destination. A declined move is made with the
//! ordinary doors: Sue files a move of Bea's note (it waits for a second signature), and Dr Zed,
//! given the countersigner right, declines it from the tray (another person than the mover).
use crate::allergy_check::db_tests::{drop_minus, window_without};
use crate::countersign_tray::act::decline_waiting_move_impl;
use crate::notes::note_list_impl;
use crate::notes::review::db_tests::credential;
use crate::reattribution::move_note::db_tests::{world, REASON};
use crate::reattribution::move_note::move_note_impl;

/// Slice 5b-2: the pane reads the notes, their marks and their exception marks in ONE snapshot,
/// so the declined move sits on the very note the pane draws, with the decliner, the mover and
/// the mover's reason in its own field.
#[tokio::test]
async fn the_pane_reads_notes_marks_and_exceptions_in_one_snapshot() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    owner
        .execute("SELECT cairn_countersigner_console_set('zed', true)", &[])
        .await
        .unwrap();
    let a_s = a.to_string();
    move_note_impl(
        &state,
        &a_s,
        &note.to_string(),
        &b.to_string(),
        REASON,
        credential("sue"),
    )
    .await
    .unwrap();
    let pane = note_list_impl(&state, &a_s).await.unwrap();
    let move_id = pane.notes[0].move_waiting.as_ref().unwrap().move_id.clone();
    decline_waiting_move_impl(&state, &move_id, credential("zed"))
        .await
        .unwrap();

    let pane = note_list_impl(&state, &a_s).await.unwrap();
    assert_eq!(pane.notes.len(), 1, "the note stayed on A");
    let declined = pane.notes[0]
        .move_declined
        .as_ref()
        .expect("the decline sits on the note");
    assert!(
        declined.words.starts_with(
            "Not moved to another patient's chart: the move was declined by Dr Zed (recorded \
             here "
        ),
        "{}",
        declined.words
    );
    assert!(
        declined.words.contains(". Filed by Dr Sue, "),
        "{}",
        declined.words
    );
    assert_eq!(declined.reason, REASON);
    assert!(pane.notes[0].move_waiting.is_none() && pane.notes[0].can_move);
    assert!(
        pane.moves.exceptions.is_empty(),
        "drawn on the note, not beside it"
    );
}

/// The exception read fails the pane exactly as a failed marks read does: an error, never the
/// notes drawn without their marks. The seam (`allergy_check_db_tests.rs`'s): the window's
/// connection swapped for a role holding every grant the window holds but the one on
/// `cairn_reattribution_exception_marks`.
#[tokio::test]
async fn an_exception_read_that_fails_fails_the_pane() {
    let Some((_guard, owner, mut state, a, _note, _b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let a_s = a.to_string();
    let control = note_list_impl(&state, &a_s).await.unwrap();
    assert_eq!(control.notes.len(), 1, "control: the pane reads");

    window_without(&owner, &mut state, "cairn_reattribution_exception_marks").await;
    let pane = note_list_impl(&state, &a_s).await;
    drop_minus(&owner).await;
    let why = pane.expect_err("no pane without its exception marks").text;
    eprintln!("the pane's refusal: {why}");
    assert!(
        why.contains("cairn_reattribution_exception_marks"),
        "only that grant is missing: {why}"
    );
}
