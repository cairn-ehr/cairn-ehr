//! Decline N and the Decline of a move already in effect, DB-gated on `CAIRN_TEST_PG` under the
//! window's own login (CI's `test` job runs these, #905; locally, run them with `--nocapture` and
//! read that no `skipped:` line shows). The fixture is `act_set_db_tests.rs`'s.
use super::super::act::set_db_tests::{grant_zed, ids, three_waiting, waiting};
use super::super::tests::sue_files;
use super::*;
use crate::countersign_tray::detail::db_tests::{bea_adds_to, bea_records, sue_moves};
use crate::funnel::view::{Recorded, Retry};
use crate::med_list::stat_db_tests::{give, release_mark};
use crate::notes::review::db_tests::{credential, here_as};
use crate::notes::terminal_of;
use crate::reattribution::move_entries::db_tests::{count, john_doe, open, world};
use crate::record_status::db_tests::{bea_orders, uncounted_arrival};
use cairn_node::note::draft::{save_part, SaveOutcome};
use cairn_node::note::read::list_patient_notes;
use tokio_postgres::Client;

const WITHDRAWS: &str = "identity.reattribute-withdraw.asserted";

async fn notes_on(owner: &Client, chart: Uuid) -> usize {
    list_patient_notes(owner, chart).await.unwrap().notes.len()
}

/// Bea types an addition to the note `to` on `chart` and does not sign it.
async fn bea_begins_adding(owner: &Client, state: &AppState, chart: Uuid, to: Uuid) {
    let terminal = terminal_of(state).unwrap();
    let saved = save_part(
        owner,
        Uuid::now_v7(),
        chart,
        terminal,
        Some("bea"),
        "and the nurse is still typing this",
        None,
        Some(to),
    )
    .await
    .unwrap();
    assert_eq!(saved, SaveOutcome::Saved);
}

/// Design test 6: Decline N withdraws the moves sent and no other. The seam of the old
/// `decline_does_not_wait_on_the_pane_read`: the notes pane cannot be read, and Decline N still
/// signs.
#[tokio::test]
async fn one_signature_declines_the_ticked_moves_without_reading_a_pane() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    three_waiting(&mut owner, &state, a, note, b).await;
    grant_zed(&owner).await;
    let all = ids(&waiting(&state).await);
    let window = state.db.as_ref().unwrap();
    let set = |t: &'static str| async move {
        window.lock().await.unwrap().batch_execute(t).await.unwrap()
    };
    set("SET lock_timeout = '200ms'").await;
    owner
        .batch_execute("BEGIN; LOCK TABLE note_draft_part IN ACCESS EXCLUSIVE MODE")
        .await
        .unwrap();
    let report = decline_waiting_moves_impl(&state, &all[..2], credential("zed")).await;
    owner.batch_execute("ROLLBACK").await.unwrap();
    set("RESET lock_timeout").await;
    let report = report.unwrap();
    assert_eq!(report.text, "Declined 2 entries. The moves were withdrawn.");
    assert!(report.check.is_none());
    assert_eq!(count(&owner, WITHDRAWS).await, 2);
    assert_eq!(ids(&waiting(&state).await), all[2..]);
}

/// Design test 7: a set that holds a move already in effect is refused before the key, naming it;
/// nothing is filed.
#[tokio::test]
async fn a_set_holding_a_move_in_effect_is_refused() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let line = bea_records(&owner, &state, a, None).await;
    here_as(&state, "sue", "Dr Sue").await;
    uncounted_arrival(&mut owner, &state, note, b).await;
    sue_moves(&mut owner, &state, line, b, None).await;
    state.forget_held_key().await;
    let waits = waiting(&state).await;
    assert_eq!(waits.len(), 2);
    let refusal = decline_waiting_moves_impl(&state, &ids(&waits), None)
        .await
        .unwrap_err();
    assert_eq!(
        refusal.text,
        format!("A note, recorded here {}: {IN_EFFECT_ALONE}", waits[0].1)
    );
    assert_eq!(refusal.retry, Retry::AfterReread(Recorded::No));
    assert_eq!(count(&owner, WITHDRAWS).await, 0);
}

/// A move in effect that nothing was added to is declined on its own, and its entry goes back,
/// with another group waiting.
#[tokio::test]
async fn a_move_in_effect_with_nothing_added_is_declined() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let line = bea_records(&owner, &state, a, None).await;
    let c = john_doe(&mut owner, &state, "found at the bus stop").await;
    here_as(&state, "sue", "Dr Sue").await;
    let arrived = uncounted_arrival(&mut owner, &state, note, b).await;
    sue_moves(&mut owner, &state, line, c, None).await;
    grant_zed(&owner).await;
    assert_eq!(notes_on(&owner, a).await, 0);
    let report = decline_waiting_move_impl(&state, &arrived.to_string(), credential("zed"))
        .await
        .unwrap();
    assert_eq!(report.text, "Declined. The move was withdrawn.");
    assert_eq!(
        (notes_on(&owner, a).await, notes_on(&owner, b).await),
        (1, 0)
    );
}

/// The refusal of a single Decline with no key held and none passed, so a check made after the key
/// would have asked for a passphrase instead.
async fn refused_before_the_key(state: &AppState, the_move: Uuid) -> String {
    state.forget_held_key().await;
    let refusal = decline_waiting_move_impl(state, &the_move.to_string(), None)
        .await
        .unwrap_err();
    assert_eq!(refusal.retry, Retry::Never);
    refusal.text
}

/// Design test 7 (#1490): a dose given on To since the order arrived refuses the Decline, in the
/// front door's words, before the key.
#[tokio::test]
async fn a_dose_given_on_to_since_refuses_the_decline() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (order, event) = bea_orders(&owner, &state, a).await;
    here_as(&state, "sue", "Dr Sue").await;
    let arrived = uncounted_arrival(&mut owner, &state, event, b).await;
    open(&state, b).await;
    give(&state, b, &[b], order.medication_id, None)
        .await
        .unwrap();
    let before = release_mark(&owner).await;
    assert_eq!(
        refused_before_the_key(&state, arrived).await,
        front_door_words(Since::Dose)
    );
    assert_eq!(release_mark(&owner).await, before, "no key was released");
    assert_eq!(count(&owner, WITHDRAWS).await, 0);
}

/// An addition to an arrived note: refused while it is being written, and once it is signed.
#[tokio::test]
async fn an_addition_on_to_refuses_the_decline() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    // Another group waits ONTO A, the arrived move's From: a read that asked every waiting
    // group's To at once would ask both of that move's charts, find no mark, and decline it.
    let c = john_doe(&mut owner, &state, "found at the bus stop").await;
    open(&state, c).await;
    let line = bea_records(&owner, &state, c, None).await;
    here_as(&state, "sue", "Dr Sue").await;
    sue_moves(&mut owner, &state, line, a, None).await;
    let arrived = uncounted_arrival(&mut owner, &state, note, b).await;
    open(&state, b).await;
    bea_begins_adding(&owner, &state, b, note).await;
    assert_eq!(
        refused_before_the_key(&state, arrived).await,
        front_door_words(Since::BeingAddedTo)
    );
    bea_adds_to(&mut owner, &state, b, note).await;
    assert_eq!(
        refused_before_the_key(&state, arrived).await,
        front_door_words(Since::Added)
    );
    assert_eq!(count(&owner, WITHDRAWS).await, 0);
}

/// A move that only waits has moved nothing, so it is never refused for what was added since:
/// here Bea's addition on From, which the check of a move in effect would count.
#[tokio::test]
async fn a_waiting_move_is_not_refused_for_what_was_added_since() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    sue_files(&state, a, note, b).await;
    let waits = waiting(&state).await;
    bea_adds_to(&mut owner, &state, a, note).await;
    grant_zed(&owner).await;
    let report = decline_waiting_move_impl(&state, &waits[0].0, credential("zed"))
        .await
        .unwrap();
    assert_eq!(report.text, "Declined. The move was withdrawn.");
}
