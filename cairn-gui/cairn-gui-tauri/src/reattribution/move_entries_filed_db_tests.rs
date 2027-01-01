//! DB-gated walks of `move_entries.rs` where a move is FILED: it takes effect, waits for a second
//! signature (and is withdrawn), moves a note that grew, or its commit is lost. Split from
//! `move_entries_db_tests.rs` (the refusals), whose fixture and helpers it shares. Same rule (CI's
//! `test` job runs these, #905; locally, run them with `--nocapture` and read that no `skipped:`
//! line shows).
use super::db_tests::{count, move_one, moves, open, uuids_in, world, REASON};
use super::*;
use crate::funnel::view::Retry;
use crate::notes::note_list_impl;
use crate::notes::review::db_tests::{credential, fixture_node_key};
use crate::reattribution::withdraw::withdraw_impl;
use crate::record_status::record_status_impl;
use cairn_node::node_key::NodeKey;

/// Bea moves her own note: it takes effect. A no longer lists it and B does; each chart's status
/// says so, and A's names neither B nor the note.
#[tokio::test]
async fn a_move_by_its_author_takes_effect() {
    let Some((_guard, _owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (a_s, note_s, b_s) = (a.to_string(), note.to_string(), b.to_string());
    let report = move_one(&state, &a_s, &note_s, &b_s, REASON, credential("bea"))
        .await
        .unwrap();
    assert_eq!(report.text, "Moved 1 entry.");
    assert!(report.moved && report.waits.is_empty() && report.behind_the_record.is_none());
    assert_eq!(report.check, None, "a note warns of nothing");

    let pane = note_list_impl(&state, &a_s).await.unwrap();
    assert!(pane.notes.is_empty(), "the note left A");
    let status = record_status_impl(&state, &a_s).await.unwrap();
    assert_eq!(status.moved.len(), 1);
    let slip = &status.moved[0];
    assert!(
        slip.words
            .starts_with("A note was moved to another patient's chart by Dr Bea, "),
        "{}",
        slip.words
    );
    assert_eq!(slip.reason.as_deref(), Some(REASON));
    let json = serde_json::to_string(&status).unwrap();
    assert!(!json.contains(&b_s) && !json.contains(&note_s), "{json}");

    open(&state, b).await;
    let pane = note_list_impl(&state, &b_s).await.unwrap();
    assert!(pane.notes[0].can_move, "the move is done, not holding it");
    let status = record_status_impl(&state, &b_s).await.unwrap();
    assert!(
        status.moved[0]
            .words
            .starts_with("A note was moved here from another patient's chart by Dr Bea, "),
        "{}",
        status.moved[0].words
    );
}

/// Sue moves Bea's note: it waits for a second signature. A still lists it, without Move, and its
/// status says it waits; B's status says one statement is waiting to arrive.
#[tokio::test]
async fn a_move_of_anothers_note_waits() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (a_s, b_s) = (a.to_string(), b.to_string());
    let report = move_one(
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
        "Not moved yet: 1 entry waits for a second person's signature:"
    );
    assert!(!report.moved);
    assert_eq!(report.waits.len(), 1);
    assert!(!report.waits[0].reasons.is_empty());
    assert_eq!(moves(&owner).await, 1);

    let pane = note_list_impl(&state, &a_s).await.unwrap();
    assert!(!pane.notes[0].can_move);
    let status = record_status_impl(&state, &a_s).await.unwrap();
    let waiting = &status.attention[0].words;
    assert!(waiting.contains("Filed by Dr Sue, "), "{waiting}");

    open(&state, b).await;
    let pane = note_list_impl(&state, &b_s).await.unwrap();
    assert!(pane.notes.is_empty());
    let status = record_status_impl(&state, &b_s).await.unwrap();
    assert_eq!(status.attention.len(), 1);
    let arriving = &status.attention[0].words;
    assert!(
        arriving.starts_with("A note is waiting to be moved here"),
        "{arriving}"
    );
    assert!(uuids_in(arriving).is_empty());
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
    let status = record_status_impl(&state, &a_s).await.unwrap();
    let move_id = status.attention[0].move_id.clone().unwrap();

    let report = withdraw_impl(&state, &a_s, &move_id, credential("sue"))
        .await
        .unwrap();
    assert_eq!(
        report.text,
        "The move was withdrawn. A note stays on this chart."
    );
    let withdraws = "identity.reattribute-withdraw.asserted";
    assert_eq!(count(&owner, withdraws).await, 1);
    let pane = note_list_impl(&state, &a_s).await.unwrap();
    assert!(pane.notes[0].can_move);
    let status = record_status_impl(&state, &a_s).await.unwrap();
    assert!(
        status.attention.iter().all(|i| !i.can_withdraw),
        "nothing waits any more: {:?}",
        status.attention
    );

    for gone in [move_id, Uuid::now_v7().to_string()] {
        let again = withdraw_impl(&state, &a_s, &gone, credential("sue"))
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
    let report = move_one(
        &state,
        &a.to_string(),
        &note.to_string(),
        &b.to_string(),
        REASON,
        credential("bea"),
    )
    .await
    .unwrap();
    assert_eq!(report.text, "Moved 1 entry.");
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
    let report = move_one(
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
            .starts_with("Whether this entry was moved is NOT known: no ordinary answer came back"),
        "{}",
        report.text
    );
    assert!(report
        .text
        .contains("whether the move was filed: the entry has then left this chart, or waits"));
    assert_eq!(report.behind_the_record, Some(Recorded::Unknown));
    assert!(!report.text.contains("Not moved"));
}
