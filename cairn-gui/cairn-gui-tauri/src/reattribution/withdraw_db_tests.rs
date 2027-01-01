//! DB-gated walks of `withdraw.rs` on `CAIRN_TEST_PG`, under the window's own login (CI's `test`
//! job runs these, #905; locally, run them with `--nocapture` and read that no `skipped:` line
//! shows).
//!
//! The fixture is `move_note_db_tests.rs`'s `world`: Dr Bea's signed note on chart A, and chart B.
//! Dr Sue moves Bea's entries, so each move waits for a second signature, or is made to have
//! arrived without one (`uncounted_arrival`).
//!
//! "Before the key" is shown by `refused_there`: no key is held and no credential is passed, so a
//! check made after the key would have asked for a passphrase instead.
use super::*;
use crate::commands::{cease_impl, med_list_impl};
use crate::countersign_tray::act::decline_waiting_move_impl;
use crate::countersign_tray::detail::db_tests::{bea_adds_to, bea_records, sue_moves};
use crate::funnel::view::{Recorded, Retry};
use crate::med_list::stat_db_tests::give;
use crate::notes::review::db_tests::credential;
use crate::reattribution::move_note::db_tests::{bea_note, count, john_doe, open, world, REASON};
use crate::reattribution::move_note::move_note_impl;
use crate::record_status::db_tests::{bea_orders, uncounted_arrival};
use cairn_node::allergy::read::list_patient_allergies;
use cairn_node::medication::stat_read::read_stat_orders;
use cairn_node::note::read::list_patient_notes;
use tokio_postgres::Client;

pub(super) async fn withdraws(owner: &Client) -> i64 {
    count(owner, "identity.reattribute-withdraw.asserted").await
}

/// Opens `chart` and withdraws `the_move` there with Sue's key: what the clinician reads.
pub(super) async fn sue_withdraws(state: &AppState, chart: Uuid, the_move: Uuid) -> String {
    open(state, chart).await;
    let (chart, the_move) = (chart.to_string(), the_move.to_string());
    withdraw_impl(state, &chart, &the_move, credential("sue"))
        .await
        .unwrap()
        .text
}

/// Opens `chart` and presses Withdraw on `the_move` there with no key: the refusal. The key a walk
/// signed with before is forgotten first, or it would be used here.
pub(super) async fn refused_there(state: &AppState, chart: Uuid, the_move: Uuid) -> ErrorView {
    open(state, chart).await;
    state.forget_held_key().await;
    withdraw_impl(state, &chart.to_string(), &the_move.to_string(), None)
        .await
        .unwrap_err()
}

pub(super) async fn notes_on(owner: &Client, chart: Uuid) -> usize {
    list_patient_notes(owner, chart).await.unwrap().notes.len()
}

async fn allergies_on(owner: &Client, chart: Uuid) -> usize {
    let list = list_patient_allergies(owner, chart).await.unwrap();
    list.entries.len()
}

/// #1293: not notes only. A second press names a move that no longer waits: the list is read
/// again, and nothing more is filed.
#[tokio::test]
async fn a_waiting_allergy_lines_move_is_withdrawn_and_the_line_stays() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let line = bea_records(&owner, &state, a, None).await;
    let moved = sue_moves(&mut owner, &state, line, b, None).await.event_id;
    assert_eq!(
        sue_withdraws(&state, a, moved).await,
        "The move was withdrawn. An allergy line stays on this chart."
    );
    assert_eq!(withdraws(&owner).await, 1);
    assert_eq!(allergies_on(&owner, a).await, 1);
    let again = refused_there(&state, a, moved).await;
    assert_eq!(again.text, NOT_WAITING);
    assert_eq!(again.retry, Retry::AfterReread(Recorded::No));
    assert_eq!(withdraws(&owner).await, 1);
}

#[tokio::test]
async fn a_waiting_medication_lines_move_is_withdrawn() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (_, order) = bea_orders(&owner, &state, a).await;
    let moved = sue_moves(&mut owner, &state, order, b, None).await.event_id;
    assert_eq!(
        sue_withdraws(&state, a, moved).await,
        "The move was withdrawn. A medication line stays on this chart."
    );
    assert_eq!(withdraws(&owner).await, 1);
    assert_eq!(read_stat_orders(&owner, &[a]).await.unwrap().len(), 1);
}

/// A note of two parts and a stat order nobody has given: each goes back whole. The other events
/// the move named are not "added since".
#[tokio::test]
async fn an_uncounted_arrival_goes_back_and_says_so() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    bea_adds_to(&mut owner, &state, a, note).await;
    let (_, order) = bea_orders(&owner, &state, a).await;
    let note_move = uncounted_arrival(&mut owner, &state, note, b).await;
    let order_move = uncounted_arrival(&mut owner, &state, order, b).await;
    assert_eq!(
        (notes_on(&owner, a).await, notes_on(&owner, b).await),
        (0, 2)
    );

    assert_eq!(
        sue_withdraws(&state, b, note_move).await,
        "The move was withdrawn. A note has gone back to the other chart."
    );
    assert_eq!(
        (notes_on(&owner, a).await, notes_on(&owner, b).await),
        (2, 0)
    );
    assert_eq!(
        sue_withdraws(&state, b, order_move).await,
        "The move was withdrawn. A medication line has gone back to the other chart."
    );
    assert_eq!(read_stat_orders(&owner, &[a]).await.unwrap().len(), 1);
    assert!(read_stat_orders(&owner, &[b]).await.unwrap().is_empty());
    assert_eq!(withdraws(&owner).await, 2);
}

/// #1490: the order would go back alone and read as still to be given, and the patient could be
/// given the dose twice.
#[tokio::test]
async fn a_dose_given_since_it_arrived_refuses_before_the_key() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (order, event) = bea_orders(&owner, &state, a).await;
    let moved = uncounted_arrival(&mut owner, &state, event, b).await;
    open(&state, b).await;
    give(&state, b, &[b], order.medication_id, None)
        .await
        .unwrap();

    let refusal = refused_there(&state, b, moved).await;
    assert_eq!(refusal.text, DOSE_SINCE);
    assert_eq!(refusal.retry, Retry::Never);
    assert_eq!(withdraws(&owner).await, 0);
    let on_b = read_stat_orders(&owner, &[b]).await.unwrap();
    assert_eq!(on_b.len(), 1);
    assert_eq!(on_b[0].medication_id, order.medication_id);
    assert_eq!(on_b[0].gives.len(), 1, "the dose reads under its order");
    assert!(read_stat_orders(&owner, &[a]).await.unwrap().is_empty());
}

/// A correction of an allergy line and an addition to a note, both signed on chart B since.
#[tokio::test]
async fn an_addition_since_it_arrived_refuses_before_the_key() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let line = bea_records(&owner, &state, a, None).await;
    let line_move = uncounted_arrival(&mut owner, &state, line, b).await;
    let note_move = uncounted_arrival(&mut owner, &state, note, b).await;
    open(&state, b).await;
    bea_records(&owner, &state, b, Some(line)).await;
    bea_adds_to(&mut owner, &state, b, note).await;

    for moved in [line_move, note_move] {
        let refusal = refused_there(&state, b, moved).await;
        assert_eq!(refusal.text, ADDED_SINCE);
        assert_eq!(refusal.retry, Retry::Never);
    }
    assert_eq!(withdraws(&owner).await, 0);
    assert_eq!(notes_on(&owner, b).await, 2, "the note and its addition");
}

/// A stop is an addition to a medication line, and not a dose: the sentence must not say one was
/// given.
#[tokio::test]
async fn a_stop_since_it_arrived_is_an_addition_and_not_a_dose() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (_, order) = bea_orders(&owner, &state, a).await;
    let moved = uncounted_arrival(&mut owner, &state, order, b).await;
    open(&state, b).await;
    let patient = b.to_string();
    let pane = med_list_impl(&state, &patient, None).await.unwrap();
    let group = pane.list.rows[0].group_id.clone();
    let charts = vec![patient.clone()];
    let why = "no longer indicated";
    cease_impl(&state, &patient, charts, &group, why, credential("bea"))
        .await
        .unwrap();

    let refusal = refused_there(&state, b, moved).await;
    assert_eq!(refusal.text, ADDED_SINCE);
    assert_eq!(refusal.retry, Retry::Never);
    assert_eq!(withdraws(&owner).await, 0);
    let on_b = read_stat_orders(&owner, &[b]).await.unwrap();
    assert_eq!(on_b.len(), 1, "the order is still here");
}

/// The note's projection row is gone here, as when a part cannot be opened: what belongs to it
/// cannot be told, and that is never read as "nothing was added".
#[tokio::test]
async fn an_arrival_this_node_cannot_read_whole_is_not_withdrawn() {
    let Some((_guard, mut owner, state, _a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let moved = uncounted_arrival(&mut owner, &state, note, b).await;
    owner
        .execute(
            "DELETE FROM clinical_note WHERE event_id = $1::text::uuid",
            &[&note.to_string()],
        )
        .await
        .unwrap();
    let refusal = refused_there(&state, b, moved).await;
    assert_eq!(refusal.text, CANNOT_TELL);
    assert_eq!(refusal.retry, Retry::Never);
    assert_eq!(withdraws(&owner).await, 0);
}

/// Only what waits on this chart, or arrived on it uncounted. Not a move on its way here, nor one
/// that arrived and counts, nor one of two other charts, nor one whose statement left this chart uncounted, nor one declined.
#[tokio::test]
async fn a_declined_an_arriving_and_another_charts_move_are_refused_before_the_key() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    owner
        .execute("SELECT cairn_countersigner_console_set('zed', true)", &[])
        .await
        .unwrap();
    let c = john_doe(&mut owner, &state, "brought by police").await;
    // Bea's own note, moved by Bea: it needs no second signature, and is on B.
    let own_note = bea_note(&mut owner, &state, a).await;
    let (a_s, b_s, own) = (a.to_string(), b.to_string(), own_note.to_string());
    move_note_impl(&state, &a_s, &own, &b_s, REASON, credential("bea"))
        .await
        .unwrap();
    let counted = marks(&owner, b).await.unwrap().remove(0);
    assert_eq!(counted.kind, MarkKind::Arrived, "control");
    let other_note = bea_note(&mut owner, &state, a).await;
    let left = uncounted_arrival(&mut owner, &state, other_note, b).await;
    let moved = sue_moves(&mut owner, &state, note, b, None).await.event_id;
    for (case, chart, the_move) in [
        ("arriving", b, moved),
        ("arrived, and counts", b, counted.move_id),
        ("another chart's", c, moved),
        ("left uncounted", a, left),
        ("no such move", a, Uuid::now_v7()),
    ] {
        let refusal = refused_there(&state, chart, the_move).await;
        assert_eq!(refusal.text, NOT_WAITING, "{case}");
        assert_eq!(refusal.retry, Retry::AfterReread(Recorded::No), "{case}");
    }
    assert_eq!(withdraws(&owner).await, 0);

    decline_waiting_move_impl(&state, &moved.to_string(), credential("zed"))
        .await
        .unwrap();
    let refusal = refused_there(&state, a, moved).await;
    assert_eq!(refusal.text, NOT_WAITING, "declined");
    assert_eq!(withdraws(&owner).await, 1, "the decline's own, no other");
}
