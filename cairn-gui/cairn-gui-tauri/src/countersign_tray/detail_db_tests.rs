//! The detail of a waiting move, DB-gated on `CAIRN_TEST_PG` under the window's own login (#905:
//! CI never runs these; run them locally with `--nocapture` and read that no `skipped:` line
//! shows).
//!
//! The fixture is 5a's (`move_note_db_tests.rs`'s `world`): Dr Bea's signed note on chart A, a
//! John Doe chart B, who's here naming Dr Sue, who supervises Bea. Sue files each move, so each
//! waits for a second signature.
use super::super::tests::sue_files;
use super::*;
use crate::allergies::{allergy_record_impl, EntryInput};
use crate::countersign_tray::countersign_tray_list_impl;
use crate::countersign_tray::view::DOSE_DESTINATION;
use crate::med_list::stat_db_tests::{give, stat_line};
use crate::notes::review::db_tests::{credential, fixture_node_key, here_as};
use crate::notes::review::note_review_cosign_impl;
use crate::reattribution::move_note::db_tests::{world, REASON};
use crate::state::Now;
use cairn_event::reattribution::{Basis, DoseReceivedBy};
use cairn_node::chart_link::Reviewer;
use cairn_node::node_key::NodeKey;
use cairn_node::reattribution::{move_statement, StatementMove};

/// The one waiting move on this node.
async fn the_waiting_move(state: &AppState) -> String {
    let list = countersign_tray_list_impl(state).await;
    assert_eq!(list.error, None);
    assert_eq!(list.rows.len(), 1, "{:?}", list.rows);
    list.rows[0].move_id.clone()
}

/// Bea signs an addition to `note` on chart `a`.
async fn bea_adds_to(owner: &mut tokio_postgres::Client, state: &AppState, a: Uuid, note: Uuid) {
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
    cairn_node::note::sign::sign_note(owner, NodeKey::Full(&node_sk), &input, &author)
        .await
        .unwrap()
        .expect("the addition signs");
}

/// Sue files a move of the statement `event` belongs to, to `to`, through the node's own path.
async fn sue_moves(
    owner: &mut tokio_postgres::Client,
    state: &AppState,
    event: Uuid,
    to: Uuid,
    dose_received_by: Option<DoseReceivedBy>,
) {
    let (sk, kid) = state
        .signer_for_act(credential("sue"), Now::read())
        .await
        .unwrap();
    let sue = Reviewer {
        human_sk: &sk,
        human_kid: &kid,
    };
    let the_move = StatementMove {
        event,
        to,
        reason: REASON,
        basis: Basis::Misfiled,
        dose_received_by,
    };
    move_statement(owner, &sue, &state.node_origin, &the_move)
        .await
        .unwrap();
}

/// A note of two parts, the root co-signed by Sue: both parts are drawn, in writing order, the
/// co-signature in the root's byline, and the move may be countersigned.
#[tokio::test]
async fn a_waiting_note_move_draws_both_parts_and_may_be_countersigned() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    bea_adds_to(&mut owner, &state, a, note).await;
    let (patient, root) = (a.to_string(), note.to_string());
    // The review covers the parts it was shown: the root and the addition.
    let shown: Vec<String> = cairn_node::note::read::list_patient_notes(&owner, a)
        .await
        .unwrap()
        .notes
        .iter()
        .map(|n| n.event_id.to_string())
        .collect();
    note_review_cosign_impl(&state, &patient, &root, &shown, credential("sue"))
        .await
        .expect("Sue co-signs Bea's note");
    sue_files(&state, a, note, b).await;

    let move_id = the_waiting_move(&state).await;
    let detail = countersign_move_detail_impl(&state, &move_id)
        .await
        .unwrap();
    assert_eq!(detail.move_id, move_id);
    assert_eq!(detail.blocked, None);
    assert!(detail.can_countersign);
    assert_eq!(detail.parts.len(), 2, "{:?}", detail.parts);
    assert!(
        detail.parts[0].byline.contains("co-signed by Dr Sue"),
        "{:?}",
        detail.parts[0]
    );
    assert_eq!(detail.parts[1].text, "and later: obs still stable");
    assert!(detail.parts.iter().all(|p| !p.when.is_empty()));
}

/// An addition signed after the move was filed: the statement is no longer the one the move
/// named, so the detail says CHANGED and offers no Countersign (the new part is drawn too, so the
/// countersigner sees what changed).
#[tokio::test]
async fn a_note_that_grew_after_filing_is_changed() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    sue_files(&state, a, note, b).await;
    bea_adds_to(&mut owner, &state, a, note).await;

    let move_id = the_waiting_move(&state).await;
    let detail = countersign_move_detail_impl(&state, &move_id)
        .await
        .unwrap();
    assert_eq!(detail.blocked.as_deref(), Some(CHANGED));
    assert!(!detail.can_countersign);
}

/// A drug allergy Bea recorded, moved by Sue: its line is drawn as the allergy pane draws it.
#[tokio::test]
async fn a_waiting_allergy_line_move_draws_its_line() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let patient = a.to_string();
    let entry = EntryInput {
        allergen_kind: Some("drug".into()),
        term: "penicillin".into(),
        kind: Some("allergy".into()),
        category: Some("anaphylaxis".into()),
        reaction_text: None,
        onset: None,
        source: Some("patient-stated".into()),
        corrects: None,
    };
    allergy_record_impl(
        &state,
        &patient,
        vec![patient.clone()],
        entry,
        None,
        credential("bea"),
    )
    .await
    .unwrap();
    let line = cairn_node::allergy::read::list_patient_allergies(&owner, a)
        .await
        .unwrap()
        .entries[0]
        .event_id;
    sue_moves(&mut owner, &state, line, b, None).await;

    let move_id = the_waiting_move(&state).await;
    let detail = countersign_move_detail_impl(&state, &move_id)
        .await
        .unwrap();
    assert_eq!(detail.blocked, None);
    assert!(detail.can_countersign);
    assert_eq!(detail.parts.len(), 1, "{:?}", detail.parts);
    let part = &detail.parts[0];
    assert!(part.text.contains("penicillin"), "{part:?}");
    assert_eq!(part.byline, "Dr Bea");
    assert_eq!(part.when.len(), "2026-12-05".len(), "{part:?}");
}

/// A medication line whose stat dose was given, moved by Sue stating the "To" patient received
/// it: this window does not draw a medication line yet, so it says so and offers no Countersign;
/// the row says the mover's dose statement.
#[tokio::test]
async fn a_waiting_medication_line_move_is_not_drawn() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    owner
        .batch_execute("TRUNCATE medication_draft_line_deleted, medication_draft_from")
        .await
        .unwrap();
    here_as(&state, "bea", "Dr Bea").await;
    let order = stat_line(&state, &owner, a).await;
    give(&state, a, &[a], order.medication_id, None)
        .await
        .unwrap();
    let given = cairn_node::medication::stat_read::read_stat_orders(&owner, &[a])
        .await
        .unwrap()[0]
        .gives[0]
        .event_id;
    sue_moves(
        &mut owner,
        &state,
        given,
        b,
        Some(DoseReceivedBy::Destination),
    )
    .await;

    let list = countersign_tray_list_impl(&state).await;
    assert_eq!(list.rows.len(), 1, "{:?}", list.error);
    assert_eq!(list.rows[0].dose.as_deref(), Some(DOSE_DESTINATION));
    let move_id = list.rows[0].move_id.clone();
    let detail = countersign_move_detail_impl(&state, &move_id)
        .await
        .unwrap();
    assert_eq!(
        detail.blocked.as_deref(),
        Some(
            "This window cannot show a medication line yet, so it cannot be countersigned \
             here. Decline it, or countersign it at the node's command line."
        )
    );
    assert!(!detail.can_countersign);
    assert!(detail.parts.is_empty());
}

/// A move that does not wait (none by that id, or not an id at all): NOT_WAITING, and the window
/// reads the list again.
#[tokio::test]
async fn a_move_that_does_not_wait_is_not_waiting() {
    let Some((_guard, _owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    sue_files(&state, a, note, b).await;
    for gone in [Uuid::now_v7().to_string(), "not-a-move".into()] {
        let err = countersign_move_detail_impl(&state, &gone)
            .await
            .unwrap_err();
        assert_eq!(err.text, NOT_WAITING);
        assert_eq!(err.retry, Retry::AfterReread(Recorded::No));
    }
}

/// Fixture mode has no waiting moves.
#[tokio::test]
async fn fixture_mode_has_no_detail() {
    let state = AppState::mock(Some(
        cairn_gui_data::mock::fixtures::FIXTURE_UUID
            .parse()
            .unwrap(),
    ));
    let err = countersign_move_detail_impl(&state, &Uuid::now_v7().to_string())
        .await
        .unwrap_err();
    assert_eq!(err.text, NOT_WAITING);
}
