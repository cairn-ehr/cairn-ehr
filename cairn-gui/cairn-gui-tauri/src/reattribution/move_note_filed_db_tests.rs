//! DB-gated walks of `move_note.rs` where a move is FILED: it takes effect, waits for a second
//! signature (and is withdrawn), moves a note that grew, or its commit is lost. Split from
//! `move_note_db_tests.rs` (the refusals), whose fixture and helpers it shares. Same rule (CI's
//! `test` job runs these, #905; locally, run them with `--nocapture` and read that no `skipped:`
//! line shows).
use super::db_tests::{count, moves, open, uuids_in, world, REASON};
use super::*;
use crate::funnel::view::Retry;
use crate::notes::note_list_impl;
use crate::notes::review::db_tests::{credential, fixture_node_key};
use cairn_node::node_key::NodeKey;

/// Bea moves her own note: it takes effect. A no longer lists it and carries one slip; B lists
/// it, marked "moved here".
#[tokio::test]
async fn a_move_by_its_author_takes_effect() {
    let Some((_guard, _owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (a_s, note_s, b_s) = (a.to_string(), note.to_string(), b.to_string());
    let report = move_note_impl(&state, &a_s, &note_s, &b_s, REASON, credential("bea"))
        .await
        .unwrap();
    assert_eq!(report.text, "Moved.");
    assert!(!report.waits && report.behind_the_record.is_none());

    let pane = note_list_impl(&state, &a_s).await.unwrap();
    assert!(pane.notes.is_empty(), "the note left A");
    assert_eq!(pane.moves.slips.len(), 1);
    let slip = &pane.moves.slips[0];
    assert!(
        slip.words
            .starts_with("A note was moved to another patient's chart by Dr Bea, "),
        "{}",
        slip.words
    );
    assert_eq!(slip.reason, REASON);
    let json = serde_json::to_string(&pane.moves).unwrap();
    assert!(!json.contains(&b_s) && !json.contains(&note_s), "{json}");

    open(&state, b).await;
    let pane = note_list_impl(&state, &b_s).await.unwrap();
    let moved = pane.notes[0].moved_here.as_ref().expect("marked on B");
    assert!(
        moved
            .words
            .starts_with("Moved here from another patient's chart by Dr Bea, "),
        "{}",
        moved.words
    );
    assert!(pane.notes[0].can_move);
}

/// Sue moves Bea's note: it waits for a second signature. A still lists it, marked waiting and
/// without Move; B says one statement is waiting to arrive.
#[tokio::test]
async fn a_move_of_anothers_note_waits() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (a_s, b_s) = (a.to_string(), b.to_string());
    let report = move_note_impl(
        &state,
        &a_s,
        &note.to_string(),
        &b_s,
        REASON,
        credential("sue"),
    )
    .await
    .unwrap();
    assert_eq!(
        report.text,
        "Not moved yet: it needs a second person's signature."
    );
    assert!(report.waits);
    assert!(!report.reasons.is_empty());
    assert_eq!(moves(&owner).await, 1);

    let pane = note_list_impl(&state, &a_s).await.unwrap();
    let waiting = pane.notes[0].move_waiting.as_ref().expect("waiting");
    assert!(
        waiting.words.contains("Filed by Dr Sue, "),
        "{}",
        waiting.words
    );
    assert!(!pane.notes[0].can_move);

    open(&state, b).await;
    let pane = note_list_impl(&state, &b_s).await.unwrap();
    assert!(pane.notes.is_empty());
    assert_eq!(pane.moves.arriving.len(), 1);
    assert!(
        pane.moves.arriving[0].starts_with("A note is waiting to be moved here"),
        "{}",
        pane.moves.arriving[0]
    );
    assert!(uuids_in(&pane.moves.arriving[0]).is_empty());
}

/// The filer withdraws the waiting move: Move is offered again. A second press names a move that
/// no longer waits, and is refused before the key, filing nothing; so is an id from nowhere.
#[tokio::test]
async fn the_filer_withdraws_a_waiting_move() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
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

    let report = withdraw_note_move_impl(&state, &a_s, &move_id, credential("sue"))
        .await
        .unwrap();
    assert_eq!(
        report.text,
        "The move was withdrawn. The note stays on this chart."
    );
    let withdraws = "identity.reattribute-withdraw.asserted";
    assert_eq!(count(&owner, withdraws).await, 1);
    let pane = note_list_impl(&state, &a_s).await.unwrap();
    assert!(pane.notes[0].move_waiting.is_none());
    assert!(pane.notes[0].can_move);

    for gone in [move_id, Uuid::now_v7().to_string()] {
        let again = withdraw_note_move_impl(&state, &a_s, &gone, credential("sue"))
            .await
            .unwrap_err();
        assert_eq!(
            again.text,
            "That move is not waiting on this chart now. The list has been read again."
        );
        assert_eq!(again.retry, Retry::AfterReread(Recorded::No));
    }
    assert_eq!(count(&owner, withdraws).await, 1);
}

/// Review Focus 2, a note that grew: the window reads the statement when Move is pressed, so an
/// addition signed after the row was drawn moves with its note, whole.
#[tokio::test]
async fn a_note_that_grew_moves_whole() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (bea_sk, bea_kid) = state
        .signer_for_act(credential("bea"), Now::read())
        .await
        .unwrap();
    let input = cairn_node::note::sign::SignNoteInput {
        draft: Uuid::now_v7(),
        patient: a,
        terminal: "fixture-terminal",
        writer: Some("bea"),
        narrative: "and later: obs still stable",
        stated: None,
        node_origin: &state.node_origin,
        addendum_to: Some(note),
        also_vouches: &[],
    };
    let author = cairn_node::medication::AuthorParams {
        human_sk: &bea_sk,
        human_kid: &bea_kid,
    };
    let node_sk = fixture_node_key();
    cairn_node::note::sign::sign_note(&mut owner, NodeKey::Full(&node_sk), &input, &author)
        .await
        .unwrap()
        .expect("the addition signs");
    let report = move_note_impl(
        &state,
        &a.to_string(),
        &note.to_string(),
        &b.to_string(),
        REASON,
        credential("bea"),
    )
    .await
    .unwrap();
    assert_eq!(report.text, "Moved.");
    let pane = note_list_impl(&state, &a.to_string()).await.unwrap();
    assert!(pane.notes.is_empty(), "the note and its addition both left");
    open(&state, b).await;
    let pane = note_list_impl(&state, &b.to_string()).await.unwrap();
    assert_eq!(pane.notes.len(), 1, "one compound on B");
    assert_eq!(pane.notes[0].shown_parts.len(), 2, "holding both parts");
}

/// Review Focus 5 (#814): the move's COMMIT is lost (a test-only deferred trigger ends the
/// backend at commit, the `med_list_review_db_tests` technique, inert for any other event). The
/// clinician reads that it is NOT known, never "not moved", and the pane is behind the record.
#[tokio::test]
async fn a_lost_commit_is_not_known() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let drop = "DROP TRIGGER IF EXISTS cairn_test_kill_at_commit ON event_log; \
                DROP FUNCTION IF EXISTS cairn_test_kill_at_commit() CASCADE;";
    owner.batch_execute(drop).await.unwrap();
    owner
        .batch_execute(
            "CREATE FUNCTION cairn_test_kill_at_commit() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN
                 IF NEW.event_type = 'identity.reattribute.asserted' THEN
                     PERFORM pg_terminate_backend(pg_backend_pid());
                 END IF;
                 RETURN NULL;
             END $$;
             CREATE CONSTRAINT TRIGGER cairn_test_kill_at_commit
                 AFTER INSERT ON event_log
                 DEFERRABLE INITIALLY DEFERRED
                 FOR EACH ROW EXECUTE FUNCTION cairn_test_kill_at_commit();",
        )
        .await
        .unwrap();
    let report = move_note_impl(
        &state,
        &a.to_string(),
        &note.to_string(),
        &b.to_string(),
        REASON,
        credential("bea"),
    )
    .await;
    owner.batch_execute(drop).await.unwrap();
    let report = report.unwrap();
    assert!(
        report
            .text
            .starts_with("Whether this note was moved is NOT known: no ordinary answer came back"),
        "{}",
        report.text
    );
    assert!(report.text.ends_with("The chart shows whether it moved."));
    assert_eq!(report.behind_the_record, Some(Recorded::Unknown));
    assert!(!report.text.contains("Not moved"));
}
