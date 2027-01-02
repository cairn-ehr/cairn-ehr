//! DB-gated walks of the exception marks through the window's own reads, the notes pane's
//! (`note_list_impl`) and the record status's (`record_status_impl`), on `CAIRN_TEST_PG`, under
//! the window's own login (CI's `test` job runs these, #905; locally, run them with `--nocapture`
//! and read that no `skipped:` line shows).
//!
//! The fixture is `move_entries_db_tests.rs`'s `world`: Dr Bea's signed note on chart A, who's here
//! naming Dr Sue, and chart B admitted as the move's destination. A declined move is made with the
//! ordinary doors: Sue files a move of Bea's note (it waits for a second signature), and Dr Zed,
//! given the countersigner right, declines it from the tray (another person than the mover).
use crate::allergy_check::db_tests::{drop_minus, window_without};
use crate::countersign_tray::act::decline_waiting_move_impl;
use crate::countersign_tray::countersign_tray_list_impl;
use crate::notes::note_list_impl;
use crate::notes::review::db_tests::credential;
use crate::reattribution::move_entries::db_tests::{move_one, open, world, REASON};
use crate::record_status::db_tests::uncounted_arrival;
use crate::record_status::record_status_impl;

/// A declined move: the note stayed, the record's status says who declined it, who filed it and
/// why in a field of its own, and the notes pane offers Move again (the decline settled it).
#[tokio::test]
async fn a_declined_move_is_said_by_the_status_and_move_is_offered_again() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    owner
        .execute("SELECT cairn_countersigner_console_set('zed', true)", &[])
        .await
        .unwrap();
    let a_s = a.to_string();
    move_one(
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
    assert!(!pane.notes[0].can_move, "while the move waits");
    let status = record_status_impl(&state, &a_s).await.unwrap();
    let move_id = status.attention[0].move_id.clone().unwrap();
    decline_waiting_move_impl(&state, &move_id, credential("zed"))
        .await
        .unwrap();

    let pane = note_list_impl(&state, &a_s).await.unwrap();
    assert_eq!(pane.notes.len(), 1, "the note stayed on A");
    assert!(pane.notes[0].can_move);
    let status = record_status_impl(&state, &a_s).await.unwrap();
    assert_eq!(status.attention.len(), 1);
    let declined = &status.attention[0];
    assert!(
        declined.words.starts_with(
            "A note was not moved to another patient's chart: the move was declined by Dr Zed \
             (recorded here "
        ),
        "{}",
        declined.words
    );
    assert!(
        declined.words.contains(". Filed by Dr Sue, recorded here "),
        "{}",
        declined.words
    );
    assert_eq!(declined.reason.as_deref(), Some(REASON));
}

/// A move in effect with no countersignature that counts. db/097 returns NOTHING for such a move,
/// so the exception read is the only thing that tells chart B's reader the note came from another
/// chart. Chart B's status says so, and the pane offers no Move (this node's door would refuse it,
/// db/091 check (e)); chart A's status has the move's id; and the tray's Decline, which the window
/// words as the remedy (ADR-0125), returns the note to chart A, where the decline is then said.
#[tokio::test]
async fn an_uncounted_move_is_said_offers_no_move_and_a_decline_returns_it() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    owner
        .execute("SELECT cairn_countersigner_console_set('zed', true)", &[])
        .await
        .unwrap();
    let (a_s, b_s) = (a.to_string(), b.to_string());
    let move_id = uncounted_arrival(&mut owner, &state, note, b)
        .await
        .to_string();

    let on_a = note_list_impl(&state, &a_s).await.unwrap();
    assert!(on_a.notes.is_empty(), "the note left A");
    let status = record_status_impl(&state, &a_s).await.unwrap();
    assert_eq!(status.attention.len(), 1);
    let left = &status.attention[0];
    assert!(
        left.words
            .starts_with("A note was moved to another patient's chart by Dr Sue, recorded here "),
        "{}",
        left.words
    );
    assert_eq!(left.move_id.as_deref(), Some(move_id.as_str()));

    open(&state, b).await;
    let on_b = note_list_impl(&state, &b_s).await.unwrap();
    assert_eq!(on_b.notes.len(), 1, "the note reads on B");
    assert!(
        !on_b.notes[0].can_move,
        "no Move on a note that arrived uncounted"
    );
    let status = record_status_impl(&state, &b_s).await.unwrap();
    assert_eq!(status.attention.len(), 1);
    let arrived = &status.attention[0];
    assert!(
        arrived.words.starts_with(
            "A note was moved here from another patient's chart by Dr Sue, recorded here "
        ),
        "{}",
        arrived.words
    );
    assert!(
        arrived
            .words
            .contains("This node holds no second signature that counts for this move"),
        "{}",
        arrived.words
    );
    assert_eq!(arrived.reason.as_deref(), Some(REASON));

    let tray = countersign_tray_list_impl(&state).await;
    assert!(
        tray.groups
            .iter()
            .flat_map(|g| &g.moves)
            .any(|m| m.move_id == move_id),
        "the front door lists it, as the item says: {tray:?}"
    );
    decline_waiting_move_impl(&state, &move_id, credential("zed"))
        .await
        .unwrap();
    let on_b = note_list_impl(&state, &b_s).await.unwrap();
    assert!(on_b.notes.is_empty(), "the decline took the note off B");
    open(&state, a).await;
    let on_a = note_list_impl(&state, &a_s).await.unwrap();
    assert_eq!(on_a.notes.len(), 1, "the note is on A again");
    assert!(on_a.notes[0].can_move);
    let status = record_status_impl(&state, &a_s).await.unwrap();
    let said: Vec<&str> = status.attention.iter().map(|i| i.words.as_str()).collect();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].starts_with("A note was not moved to another patient's chart"),
        "{said:?}"
    );
}

/// Slice 5c-1 (the plan's call 4): a node that cannot tell what a move holds still shows the notes,
/// and offers Move on none of them; the status light says the marks could not be read. The seam
/// (`allergy_check_db_tests.rs`'s): the window's connection swapped for a role holding every grant
/// the window holds but one.
#[tokio::test]
async fn notes_whose_marks_cannot_be_read_are_drawn_and_offer_no_move() {
    let Some((_guard, owner, mut state, a, note, _b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let a_s = a.to_string();
    let control = note_list_impl(&state, &a_s).await.unwrap();
    assert!(control.notes[0].can_move, "control: Move is offered");

    for refused in [
        "cairn_reattribution_marks",
        "cairn_reattribution_exception_marks",
    ] {
        window_without(&owner, &mut state, refused).await;
        let pane = note_list_impl(&state, &a_s).await;
        let status = record_status_impl(&state, &a_s).await;
        drop_minus(&owner).await;
        let why = status.expect_err("control: that read is refused").text;
        assert!(why.contains(refused), "only that grant is missing: {why}");
        let pane = pane.unwrap_or_else(|e| panic!("without {refused}: {}", e.text));
        assert_eq!(pane.notes.len(), 1, "without {refused}");
        assert_eq!(pane.notes[0].shown_parts, [note.to_string()]);
        assert!(!pane.notes[0].can_move, "without {refused}");
    }
}
