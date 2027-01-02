//! The detail of a waiting move, DB-gated on `CAIRN_TEST_PG` under the window's own login (CI's
//! `test` job runs these, #905; locally, run them with `--nocapture` and read that no `skipped:`
//! line shows).
//!
//! The fixture is 5a's (`move_entries_db_tests.rs`'s `world`): Dr Bea's signed note on chart A, a
//! John Doe chart B, who's here naming Dr Sue, who supervises Bea. Sue files each move, so each
//! waits for a second signature.
use super::super::tests::sue_files;
use super::*;
use crate::allergies::{allergy_none_impl, allergy_record_impl, EntryInput};
use crate::allergy_overlays::{allergy_challenge_impl, allergy_retract_impl};
use crate::countersign_tray::countersign_tray_list_impl;
use crate::countersign_tray::view::DOSE_DESTINATION;
use crate::med_list::stat_db_tests::{give, stat_line};
use crate::notes::review::db_tests::{credential, fixture_node_key, here_as};
use crate::notes::review::note_review_cosign_impl;
use crate::reattribution::move_entries::db_tests::{world, REASON};
use crate::state::Now;
use cairn_event::reattribution::{Basis, DoseReceivedBy};
use cairn_node::chart_link::Reviewer;
use cairn_node::node_key::NodeKey;
use cairn_node::reattribution::{move_statement, Moved, StatementMove};

/// The one waiting move on this node.
async fn the_waiting_move(state: &AppState) -> String {
    let list = countersign_tray_list_impl(state).await;
    assert_eq!(list.error, None);
    assert_eq!(list.groups.len(), 1, "{:?}", list.groups);
    list.groups[0].moves[0].move_id.clone()
}

/// Bea signs an addition to `note` on chart `a`.
pub(crate) async fn bea_adds_to(
    owner: &mut tokio_postgres::Client,
    state: &AppState,
    a: Uuid,
    note: Uuid,
) {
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
pub(crate) async fn sue_moves(
    owner: &mut tokio_postgres::Client,
    state: &AppState,
    event: Uuid,
    to: Uuid,
    dose_received_by: Option<DoseReceivedBy>,
) -> Moved {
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
        .unwrap()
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

/// A peer's move takes the statement away while Sue's still waits: Bea's own move of her note to
/// B, signed on another node and needing no second signature, arrives through the remote door and
/// takes effect. (This node's own door refuses a second move of an event already waiting.) The
/// note is still held and readable, on B now, so the detail says the statement CHANGED, never
/// that it "cannot be read".
#[tokio::test]
async fn a_statement_a_peer_moved_away_meanwhile_is_changed_not_unreadable() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    sue_files(&state, a, note, b).await;
    let move_id = the_waiting_move(&state).await;

    let (sk, kid) = state
        .signer_for_act(credential("bea"), Now::read())
        .await
        .unwrap();
    let peer_move = StatementMove {
        event: note,
        to: b,
        reason: REASON,
        basis: Basis::Misfiled,
        dose_received_by: None,
    };
    let hlc = cairn_node::db::next_hlc(&owner, "peer").await.unwrap();
    let events = [note.to_string()];
    let body = cairn_node::reattribution::reattribution_body(
        Uuid::now_v7(),
        a,
        &peer_move,
        &events,
        0,
        &kid,
        hlc,
    )
    .unwrap();
    let signed = cairn_event::sign(&body, &sk).unwrap();
    let token =
        cairn_event::sign_attestation(&signed.content_address, &kid, "attested", &sk).unwrap();
    let vk = sk.verifying_key().to_bytes().to_vec();
    owner
        .execute(
            "SELECT apply_remote_event($1, $2, $3, NULL)",
            &[&signed.signed_bytes, &token, &vk],
        )
        .await
        .unwrap();

    let detail = countersign_move_detail_impl(&state, &move_id)
        .await
        .unwrap();
    assert_eq!(detail.blocked.as_deref(), Some(CHANGED));
    assert!(!detail.can_countersign);
}

/// Bea records a drug allergy to penicillin on `a` (correcting `corrects` when given, with a
/// reaction then): the new entry's id.
pub(crate) async fn bea_records(
    owner: &tokio_postgres::Client,
    state: &AppState,
    a: Uuid,
    corrects: Option<Uuid>,
) -> Uuid {
    let entries = async || {
        cairn_node::allergy::read::list_patient_allergies(owner, a)
            .await
            .unwrap()
            .entries
            .iter()
            .map(|e| e.event_id)
            .collect::<Vec<_>>()
    };
    let before = entries().await;
    let patient = a.to_string();
    let entry = EntryInput {
        allergen_kind: Some("drug".into()),
        term: "penicillin".into(),
        kind: Some("allergy".into()),
        category: Some("anaphylaxis".into()),
        reaction_text: corrects.map(|_| "hives".into()),
        onset: None,
        source: Some("patient-stated".into()),
        corrects: corrects.map(|c| c.to_string()),
    };
    allergy_record_impl(
        state,
        &patient,
        vec![patient.clone()],
        entry,
        None,
        credential("bea"),
    )
    .await
    .unwrap();
    let after = entries().await;
    *after.iter().find(|e| !before.contains(e)).unwrap()
}

/// Sue moves the allergy statement `line` belongs to, from `a` to `b`: the detail of the one
/// waiting move.
async fn moved_allergy(
    owner: &mut tokio_postgres::Client,
    state: &AppState,
    line: Uuid,
    b: Uuid,
) -> MoveDetailView {
    sue_moves(owner, state, line, b, None).await;
    let move_id = the_waiting_move(state).await;
    countersign_move_detail_impl(state, &move_id).await.unwrap()
}

/// A drug allergy Bea recorded, moved by Sue: its line is drawn as the allergy pane draws it,
/// when and by whom in words.
#[tokio::test]
async fn a_waiting_allergy_line_move_draws_its_line() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let line = bea_records(&owner, &state, a, None).await;
    let detail = moved_allergy(&mut owner, &state, line, b).await;
    assert_eq!(detail.blocked, None);
    assert!(detail.can_countersign);
    assert_eq!(detail.parts.len(), 1, "{:?}", detail.parts);
    let part = &detail.parts[0];
    assert!(part.text.contains("penicillin"), "{part:?}");
    assert!(part.earlier.is_empty(), "{part:?}");
    assert_eq!(part.byline, "signed by Dr Bea");
    assert!(part.when.starts_with("recorded "), "{part:?}");
    assert_eq!(part.when.len(), "recorded 2026-12-05".len(), "{part:?}");
}

/// A corrected line: the version it replaced is drawn in the line's part, as the pane's
/// "Earlier: …" line, so it counts as shown and the move may be countersigned.
#[tokio::test]
async fn a_corrected_line_draws_its_earlier_version() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let first = bea_records(&owner, &state, a, None).await;
    let head = bea_records(&owner, &state, a, Some(first)).await;
    let detail = moved_allergy(&mut owner, &state, head, b).await;
    assert_eq!(detail.blocked, None);
    assert!(detail.can_countersign);
    assert_eq!(detail.parts.len(), 1, "{:?}", detail.parts);
    let part = &detail.parts[0];
    assert!(part.text.contains("hives"), "{part:?}");
    assert_eq!(part.earlier.len(), 1, "{part:?}");
    assert!(part.earlier[0].starts_with("Earlier: "), "{part:?}");
}

/// A withdrawn line: the pane still draws it ("Entered in error: …", with who withdrew it), so the
/// entry and its withdrawal are shown and the move may be countersigned.
#[tokio::test]
async fn a_withdrawn_line_draws_as_entered_in_error() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let line = bea_records(&owner, &state, a, None).await;
    let here = a.to_string();
    let target = line.to_string();
    let charts = vec![here.clone()];
    let why = Some("wrong patient");
    allergy_retract_impl(&state, &here, charts, &target, why, credential("bea"))
        .await
        .unwrap();
    let detail = moved_allergy(&mut owner, &state, line, b).await;
    assert_eq!(detail.blocked, None);
    assert!(detail.can_countersign);
    assert_eq!(detail.parts.len(), 1, "{:?}", detail.parts);
    let text = &detail.parts[0].text;
    assert!(text.starts_with("Entered in error: "), "{text}");
    assert!(text.contains("wrong patient"), "{text}");
}

/// A de-labelled line: the pane draws it as historical, its de-label in its words, so the
/// challenge is shown and the move may be countersigned.
#[tokio::test]
async fn a_delabelled_line_draws_its_challenge() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let line = bea_records(&owner, &state, a, None).await;
    let here = a.to_string();
    let target = line.to_string();
    let charts = vec![here.clone()];
    let tolerated = "penicillin";
    let bea = credential("bea");
    allergy_challenge_impl(
        &state, &here, charts, &target, tolerated, None, None, None, bea,
    )
    .await
    .unwrap();
    let detail = moved_allergy(&mut owner, &state, line, b).await;
    assert_eq!(detail.blocked, None);
    assert!(detail.can_countersign);
    assert_eq!(detail.parts.len(), 1, "{:?}", detail.parts);
    let text = &detail.parts[0].text;
    assert!(text.starts_with("Historically reported: "), "{text}");
    assert!(text.contains("Challenged: tolerated penicillin"), "{text}");
}

/// A "none known" statement, moved by Sue: its row and its line say what it is, and it may be
/// countersigned.
#[tokio::test]
async fn a_waiting_none_known_move_draws_its_statement() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let patient = a.to_string();
    let charts = vec![patient.clone()];
    allergy_none_impl(&state, &patient, charts, "all", credential("bea"))
        .await
        .unwrap();
    let none = cairn_node::allergy::read::list_patient_allergies(&owner, a)
        .await
        .unwrap()
        .none[0]
        .event_id;
    let detail = moved_allergy(&mut owner, &state, none, b).await;
    let list = countersign_tray_list_impl(&state).await;
    assert_eq!(
        list.groups[0].moves[0].kind_words,
        "A \"none known\" allergy statement"
    );
    assert_eq!(detail.blocked, None);
    assert!(detail.can_countersign);
    assert_eq!(detail.parts.len(), 1, "{:?}", detail.parts);
    let text = &detail.parts[0].text;
    assert!(
        text.starts_with("No known allergies") && text.contains("Dr Bea"),
        "what it says, and who asked: {text}"
    );
}

/// A medication line whose stat dose was given, moved by Sue stating the "To" patient received
/// it: the old single-move command cannot show the line's named events, so it says it cannot show
/// a medication line and offers no Countersign; the row says the mover's dose statement.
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
    assert_eq!(list.groups.len(), 1, "{:?}", list.error);
    assert_eq!(
        list.groups[0].moves[0].dose.as_deref(),
        Some(DOSE_DESTINATION)
    );
    let move_id = list.groups[0].moves[0].move_id.clone();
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
