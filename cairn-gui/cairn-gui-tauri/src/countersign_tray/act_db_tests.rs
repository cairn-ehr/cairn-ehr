//! Countersign and Decline from the tray, DB-gated on `CAIRN_TEST_PG` under the window's own login
//! (CI's `test` job runs these, #905; locally, run them with `--nocapture` and read that no
//! `skipped:` line shows).
//!
//! The fixture is 5a's (`move_entries_db_tests.rs`'s `world`): Dr Bea's signed note on chart A, a
//! John Doe chart B, and Dr Sue, who supervises Bea, files a move of it to B, which waits for a
//! second signature. Dr Zed is a clinician; a walk that needs a countersigner grants him the right
//! through the owner's console door, as a site with no window would.
use super::super::tests::sue_files;
use super::*;
use crate::countersign_tray::group_detail::countersign_group_detail_impl;
use crate::countersign_tray::view::{CHANGED, DECLINED, NOT_WAITING};
use crate::funnel::view::{Recorded, Retry};
use crate::med_list::stat_db_tests::release_mark;
use crate::notes::review::db_tests::{credential, fixture_node_key};
use crate::reattribution::move_entries::db_tests::{count, world};
use cairn_node::node_key::NodeKey;
use cairn_node::note::read::list_patient_notes;
use cairn_node::reattribution_followup::pending;

const COUNTERSIGNS: &str = "identity.reattribute-countersign.asserted";
const WITHDRAWS: &str = "identity.reattribute-withdraw.asserted";
/// The node's step a floor refusal is reported under (`LocalDbFault`, as `operator_chain` shows
/// it), before the floor's own sentence; the SQLSTATE follows that sentence.
const FLOOR: &str = "submitting the follow-up through the floor: ";

/// Sue files the move of Bea's note from A to B; its id, as the tray lists it.
async fn sue_filed(
    owner: &tokio_postgres::Client,
    state: &AppState,
    a: Uuid,
    note: Uuid,
    b: Uuid,
) -> String {
    sue_files(state, a, note, b).await;
    let waiting = pending(owner, None).await.unwrap();
    assert_eq!(waiting.len(), 1, "{waiting:?}");
    waiting[0].move_id.to_string()
}

/// What the page sends for the one move `move_id` after opening its group.
async fn drawn(state: &AppState, move_id: &str) -> Ticked {
    let ids = [move_id.to_string()];
    let view = countersign_group_detail_impl(state, &ids).await.unwrap();
    Ticked {
        move_id: move_id.into(),
        shown: view.entries[0].shown.clone(),
    }
}

/// **Countersign** on a group of one, with what was drawn before.
async fn countersign(
    state: &AppState,
    ticked: &Ticked,
    staff: &str,
) -> Result<ActReport, ErrorView> {
    let moves = std::slice::from_ref(ticked);
    countersign_waiting_moves_impl(state, moves, &[], credential(staff)).await
}

/// Zed holds the countersigner right.
async fn grant_zed(owner: &tokio_postgres::Client) {
    owner
        .execute("SELECT cairn_countersigner_console_set('zed', true)", &[])
        .await
        .unwrap();
}

/// How many notes chart `chart` lists (read as the owner).
async fn notes_on(owner: &tokio_postgres::Client, chart: Uuid) -> usize {
    list_patient_notes(owner, chart).await.unwrap().notes.len()
}

/// A countersigner countersigns: the note leaves A and lists on B, and nothing waits.
#[tokio::test]
async fn a_countersigner_countersigns_and_the_note_moves() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    grant_zed(&owner).await;
    let move_id = sue_filed(&owner, &state, a, note, b).await;
    let report = countersign(&state, &drawn(&state, &move_id).await, "zed")
        .await
        .unwrap();
    assert_eq!(
        report.text,
        "Countersigned. It now reads on the \"To\" chart."
    );
    assert!(report.reasons.is_empty());
    assert_eq!(
        (notes_on(&owner, a).await, notes_on(&owner, b).await),
        (0, 1)
    );
    assert!(pending(&owner, None).await.unwrap().is_empty());
}

/// Review Focus 3: the mover cannot countersign their own move, in the floor's own words with
/// nothing prefixed; nothing is recorded and the move still waits. Sue may decline it.
#[tokio::test]
async fn the_mover_cannot_countersign_but_may_decline() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let move_id = sue_filed(&owner, &state, a, note, b).await;
    let refusal = countersign(&state, &drawn(&state, &move_id).await, "sue")
        .await
        .unwrap_err();
    // Exactly what the countersigner reads: the node's step, then the floor's own sentence.
    assert_eq!(
        refusal.text,
        format!(
            "{FLOOR}reattribution countersign: the mover cannot countersign their own move; a \
             second person must agree [P0001]"
        )
    );
    assert_eq!(refusal.retry, Retry::Never);
    assert_eq!(count(&owner, COUNTERSIGNS).await, 0);
    assert_eq!(pending(&owner, None).await.unwrap().len(), 1);

    let report = decline_waiting_move_impl(&state, &move_id, credential("sue"))
        .await
        .unwrap();
    assert_eq!(report.text, "Declined. The move was withdrawn.");
    assert_eq!(count(&owner, WITHDRAWS).await, 1);
    assert_eq!(
        (notes_on(&owner, a).await, notes_on(&owner, b).await),
        (1, 0)
    );
    assert!(pending(&owner, None).await.unwrap().is_empty());
}

/// A countersigner declines: withdrawn, and the note stays on A.
#[tokio::test]
async fn a_countersigner_declines() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    grant_zed(&owner).await;
    let move_id = sue_filed(&owner, &state, a, note, b).await;
    let report = decline_waiting_move_impl(&state, &move_id, credential("zed"))
        .await
        .unwrap();
    assert_eq!(report.text, "Declined. The move was withdrawn.");
    assert_eq!(count(&owner, WITHDRAWS).await, 1);
    assert_eq!(notes_on(&owner, a).await, 1);
}

/// A member without the right is refused in the floor's standing sentence, either act.
#[tokio::test]
async fn a_member_without_the_right_is_refused_in_the_floors_words() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let move_id = sue_filed(&owner, &state, a, note, b).await;
    let refusal = countersign(&state, &drawn(&state, &move_id).await, "zed")
        .await
        .unwrap_err();
    assert_eq!(
        refusal.text,
        format!(
            "{FLOOR}reattribution countersign: the countersigner does not hold the countersigner \
             right [P0001]"
        )
    );
    let refusal = decline_waiting_move_impl(&state, &move_id, credential("zed"))
        .await
        .unwrap_err();
    assert_eq!(
        refusal.text,
        format!(
            "{FLOOR}reattribution withdraw: only the mover or a countersigner may withdraw move \
             {move_id}, and the signer does not hold the countersigner right [P0001]"
        )
    );
    assert_eq!(
        count(&owner, COUNTERSIGNS).await + count(&owner, WITHDRAWS).await,
        0
    );
}

/// Review Focus 1: the mover withdrew the move at another terminal after the row was drawn. Both
/// acts answer NOT_WAITING before the key (the list is read again); nothing is signed.
#[tokio::test]
async fn a_move_withdrawn_elsewhere_no_longer_waits() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    grant_zed(&owner).await;
    let move_id = sue_filed(&owner, &state, a, note, b).await;
    let ticked = drawn(&state, &move_id).await;
    let no_move = Ticked {
        move_id: "not a move".into(),
        shown: ticked.shown.clone(),
    };
    decline_waiting_move_impl(&state, &move_id, credential("sue"))
        .await
        .unwrap();
    let before = release_mark(&owner).await;
    for refusal in [
        countersign(&state, &ticked, "zed").await,
        decline_waiting_move_impl(&state, &move_id, credential("zed")).await,
        countersign(&state, &no_move, "zed").await,
    ] {
        let refusal = refusal.unwrap_err();
        assert_eq!(refusal.text, NOT_WAITING);
        assert_eq!(refusal.retry, Retry::AfterReread(Recorded::No));
    }
    assert_eq!(
        release_mark(&owner).await,
        before,
        "the key was not released"
    );
    assert_eq!(count(&owner, COUNTERSIGNS).await, 0);
    assert_eq!(count(&owner, WITHDRAWS).await, 1);
}

/// Review Focus 2: Bea signs an addition after the row was opened. Countersign is refused with
/// CHANGED before the key is asked for (no release), and nothing is signed. Decline still works.
#[tokio::test]
async fn an_addition_signed_after_the_row_was_drawn_is_changed_before_the_key() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    grant_zed(&owner).await;
    let move_id = sue_filed(&owner, &state, a, note, b).await;
    let ticked = drawn(&state, &move_id).await;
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
    cairn_node::note::sign::sign_note(
        &mut owner,
        NodeKey::Full(&fixture_node_key()),
        &input,
        &author,
    )
    .await
    .unwrap()
    .expect("the addition signs");

    let before = release_mark(&owner).await;
    let refusal = countersign(&state, &ticked, "zed").await.unwrap_err();
    // Drawn as countersignable, blocked now: refused before the key, and the group read again.
    assert_eq!(refusal.text, CHANGED);
    assert_eq!(refusal.retry, Retry::AfterReread(Recorded::No));
    assert_eq!(
        release_mark(&owner).await,
        before,
        "the key was not released"
    );
    assert_eq!(count(&owner, COUNTERSIGNS).await, 0);

    let report = decline_waiting_move_impl(&state, &move_id, credential("zed"))
        .await
        .unwrap();
    assert!(report.text.starts_with("Declined."), "{}", report.text);
}

/// Review Focus 5 (#814): the countersign's COMMIT is lost (5a's test-only deferred trigger ends
/// the backend at commit, inert for any other event type). It is NOT known, never "not
/// countersigned".
#[tokio::test]
async fn a_lost_commit_is_not_known() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    grant_zed(&owner).await;
    let move_id = sue_filed(&owner, &state, a, note, b).await;
    let drop = "DROP TRIGGER IF EXISTS cairn_test_kill_at_commit ON event_log; \
                DROP FUNCTION IF EXISTS cairn_test_kill_at_commit() CASCADE;";
    owner.batch_execute(drop).await.unwrap();
    owner
        .batch_execute(
            "CREATE FUNCTION cairn_test_kill_at_commit() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN
                 IF NEW.event_type = 'identity.reattribute-countersign.asserted' THEN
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
    let report = countersign(&state, &drawn(&state, &move_id).await, "zed").await;
    owner.batch_execute(drop).await.unwrap();
    let report = report.unwrap();
    assert_eq!(
        report.text,
        "Whether this was countersigned is NOT known: the node did not answer. The list has been read again."
    );
    // One line naming the event to look for, then its cause; then that no check was run.
    assert_eq!(report.reasons.len(), 2, "{:?}", report.reasons);
    assert_eq!(
        report.reasons[1],
        "If anything moved, it was NOT checked against the allergies and medicines on the \"To\" \
         chart: look at both there."
    );
    assert!(
        report.reasons[0].starts_with("event "),
        "{:?}",
        report.reasons
    );
    eprintln!("not-known reason: {}", report.reasons[0]);
}

/// Final review M1: Decline asks only whether the move still waits, never the pane read, so a
/// countersigner may decline what the tray cannot draw even when drawing it FAILS. The seam: the
/// owner holds the notes pane's drafts table (`note_draft_part`, read by `list_patient_notes` and
/// by nothing on the decline path) locked, and the window's own connection waits at most 200 ms
/// for a lock, so the pane read fails with 55P03. The group read fails, proving the seam bites;
/// Decline still signs. (Grant subtraction cannot reach here: a `SET ROLE` connection is refused
/// at the key as over-powered, before the withdraw.)
#[tokio::test]
async fn decline_does_not_wait_on_the_pane_read() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    grant_zed(&owner).await;
    let move_id = sue_filed(&owner, &state, a, note, b).await;
    let window = state.db.as_ref().unwrap();
    let set = |t: &'static str| async move {
        window.lock().await.unwrap().batch_execute(t).await.unwrap()
    };
    set("SET lock_timeout = '200ms'").await;
    owner
        .batch_execute("BEGIN; LOCK TABLE note_draft_part IN ACCESS EXCLUSIVE MODE")
        .await
        .unwrap();
    let ids = [move_id.clone()];
    let opened = countersign_group_detail_impl(&state, &ids).await;
    let report = decline_waiting_move_impl(&state, &move_id, credential("zed")).await;
    owner.batch_execute("ROLLBACK").await.unwrap();
    set("RESET lock_timeout").await;
    let why = opened.expect_err("the seam fails the pane read").text;
    assert!(why.contains("lock"), "{why}");
    let report = report.expect("Decline does not read the pane");
    assert_eq!(report.text, DECLINED);
    assert_eq!(count(&owner, WITHDRAWS).await, 1);
}
