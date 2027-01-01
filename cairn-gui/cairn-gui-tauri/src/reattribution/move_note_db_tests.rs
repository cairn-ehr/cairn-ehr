//! DB-gated walks of `move_note.rs` on `CAIRN_TEST_PG`, under the window's own login (CI's `test`
//! job runs these, #905; locally, run them with `--nocapture` and read that no `skipped:` line
//! shows).
//!
//! The fixture is `notes_review`'s: Dr Bea has signed a one-part note on chart A, who's here names
//! Dr Sue, and both are vault members whose keys the strip releases. Each walk adds chart B, a
//! John Doe the clinician opened in this sitting, and admits it to `shown` as the move's
//! destinations list does.
//!
//! These are the refusals. The walks where a move is filed are `move_note_filed_db_tests.rs`'s,
//! which share this file's fixture and helpers.
use super::*;
use crate::funnel::commands::open_chart_impl;
use crate::funnel::view::tests::sample_candidate;
use crate::funnel::view::Retry;
use crate::notes::review::db_tests::{credential, fixture_node_key, supervised_note};
use cairn_node::node_key::NodeKey;

pub(crate) const REASON: &str = "Filed in the wrong chart";

/// A John Doe chart registered by the fixture node.
pub(crate) async fn john_doe(
    owner: &mut tokio_postgres::Client,
    state: &AppState,
    story: &str,
) -> Uuid {
    let node_sk = fixture_node_key();
    let node_kid = hex::encode(node_sk.verifying_key().to_bytes());
    cairn_node::john_doe::register_john_doe(
        owner,
        &node_sk,
        &node_kid,
        &state.node_origin,
        "ED",
        "test-site",
        "2026-12-02",
        story,
    )
    .await
    .unwrap()
    .0
}

/// `chart` in a list on screen, as the destinations list (or a search) admits it.
async fn admit(state: &AppState, chart: Uuid) {
    let row = cairn_patient_search::Candidate {
        patient_id: chart,
        ..sample_candidate()
    };
    state.shown.lock().await.insert(chart, row);
}

/// Open `chart` in the window, as the clinician would from a list.
pub(crate) async fn open(state: &AppState, chart: Uuid) {
    admit(state, chart).await;
    open_chart_impl(state, &chart.to_string()).await.unwrap();
}

/// How many events of `event_type` the node holds (read as the owner).
pub(crate) async fn count(owner: &tokio_postgres::Client, event_type: &str) -> i64 {
    owner
        .query_one(
            "SELECT count(*) FROM event_log WHERE event_type = $1",
            &[&event_type],
        )
        .await
        .unwrap()
        .get(0)
}

pub(super) async fn moves(owner: &tokio_postgres::Client) -> i64 {
    count(owner, "identity.reattribute.asserted").await
}

/// The fixture plus chart B, admitted: (guard, owner, state on A, A, Bea's note, B).
pub(crate) async fn world() -> Option<(
    tokio_postgres::Client,
    tokio_postgres::Client,
    AppState,
    Uuid,
    Uuid,
    Uuid,
)> {
    let (guard, mut owner, state, a, note) = supervised_note().await?;
    let b = john_doe(&mut owner, &state, "brought by ambulance").await;
    admit(&state, b).await;
    Some((guard, owner, state, a, note, b))
}

/// Every uuid-shaped run of 36 characters in `text`.
pub(super) fn uuids_in(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    chars
        .windows(36)
        .map(|w| w.iter().collect::<String>())
        .filter(|w| Uuid::parse_str(w).is_ok())
        .collect()
}

/// Task 3's rule, reached from the window: an addition someone is still writing keeps the note
/// where it is, and the clinician reads the floor's own words.
#[tokio::test]
async fn a_note_with_an_open_addition_is_refused_in_the_floors_words() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    cairn_node::note::draft::save_part(
        &owner,
        Uuid::now_v7(),
        a,
        "other-terminal",
        Some("sue"),
        "an addition in progress",
        None,
        Some(note),
    )
    .await
    .unwrap();
    let refusal = move_note_impl(
        &state,
        &a.to_string(),
        &note.to_string(),
        &b.to_string(),
        REASON,
        credential("bea"),
    )
    .await
    .unwrap_err();
    assert!(refusal.text.starts_with("Not moved: "), "{}", refusal.text);
    assert!(
        refusal.text.contains(
            "reattribution: someone is still adding to this note; it can be moved once that \
             addition is signed or discarded"
        ),
        "{}",
        refusal.text
    );
    assert_eq!(moves(&owner).await, 0);
}

/// Review Focus 1: a chart linked to the open one, or the open chart itself found by a search, is
/// this patient's own; a chart no list showed is not taken. Nothing is filed.
#[tokio::test]
async fn the_open_records_own_chart_is_refused() {
    let Some((_guard, mut owner, state, a, note, _b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let linked = john_doe(&mut owner, &state, "found wandering").await;
    let (sue_sk, sue_kid) = state
        .signer_for_act(credential("sue"), Now::read())
        .await
        .unwrap();
    let reviewer = Reviewer {
        human_sk: &sue_sk,
        human_kid: &sue_kid,
    };
    cairn_node::chart_link::link_charts(&mut owner, a, linked, &reviewer, &state.node_origin)
        .await
        .unwrap();
    let (a_s, note_s) = (a.to_string(), note.to_string());
    for own in [linked, a] {
        admit(&state, own).await;
        let refusal = move_note_impl(&state, &a_s, &note_s, &own.to_string(), REASON, None)
            .await
            .unwrap_err();
        assert_eq!(refusal.text, "That is this patient's own chart.");
    }
    let unlisted = john_doe(&mut owner, &state, "brought by police").await;
    let refusal = move_note_impl(&state, &a_s, &note_s, &unlisted.to_string(), REASON, None)
        .await
        .unwrap_err();
    assert_eq!(
        refusal.text,
        "That chart was not in a list on screen. Pick it again."
    );
    assert_eq!(moves(&owner).await, 0);
}

/// A destination this node holds no registration for (a list showed it `[unregistered here]`) is
/// refused before the key in a sentence naming no chart: the floor would refuse it anyway (db/091
/// check (b)), in words carrying the chart's id.
#[tokio::test]
async fn a_chart_not_registered_here_is_refused_before_the_key() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let row = cairn_patient_search::Candidate {
        patient_id: b,
        kind: cairn_patient_search::PatientKind::Unknown,
        ..sample_candidate()
    };
    state.shown.lock().await.insert(b, row);
    let refusal = move_note_impl(
        &state,
        &a.to_string(),
        &note.to_string(),
        &b.to_string(),
        REASON,
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(refusal.text, NOT_REGISTERED);
    assert_eq!(refusal.retry, Retry::Never);
    assert!(uuids_in(&refusal.text).is_empty());
    assert_eq!(moves(&owner).await, 0);
}

/// Review Focus 2: the note was moved at another terminal after the row was drawn. The clinician
/// reads a sentence naming no chart, the window re-reads, and nothing more is filed. A note this
/// node does not hold reads the same.
#[tokio::test]
async fn a_note_moved_at_another_terminal_is_not_on_this_chart() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let c = john_doe(&mut owner, &state, "brought by police").await;
    let (bea_sk, bea_kid) = state
        .signer_for_act(credential("bea"), Now::read())
        .await
        .unwrap();
    let bea = Reviewer {
        human_sk: &bea_sk,
        human_kid: &bea_kid,
    };
    let elsewhere = StatementMove {
        event: note,
        to: c,
        reason: REASON,
        basis: Basis::Misfiled,
        dose_received_by: None,
    };
    move_statement(&mut owner, &bea, &state.node_origin, &elsewhere)
        .await
        .unwrap();
    let a_s = a.to_string();
    for gone in [note, Uuid::now_v7()] {
        let refusal = move_note_impl(
            &state,
            &a_s,
            &gone.to_string(),
            &b.to_string(),
            REASON,
            credential("bea"),
        )
        .await
        .unwrap_err();
        assert_eq!(
            refusal.text,
            "This note is not on this chart now. The list has been read again."
        );
        assert_eq!(refusal.retry, Retry::AfterReread(Recorded::No));
        assert!(uuids_in(&refusal.text).is_empty());
    }
    assert_eq!(moves(&owner).await, 1);
}

/// Review Focus 3: a blank reason is refused before the key is asked for — no key is held and
/// none is typed, so a later check would have asked for it — and nothing is filed.
#[tokio::test]
async fn a_blank_reason_is_refused_before_the_key() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    for blank in ["", "   "] {
        let refusal = move_note_impl(
            &state,
            &a.to_string(),
            &note.to_string(),
            &b.to_string(),
            blank,
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(refusal.text, "Say why it is being moved.");
    }
    assert_eq!(moves(&owner).await, 0);
}

/// Bea signs a note on `chart` with her own key (owner's client, the fixture node's key).
pub(crate) async fn bea_note(
    owner: &mut tokio_postgres::Client,
    state: &AppState,
    chart: Uuid,
) -> Uuid {
    let (bea_sk, bea_kid) = state
        .signer_for_act(credential("bea"), Now::read())
        .await
        .unwrap();
    let input = cairn_node::note::sign::SignNoteInput {
        draft: Uuid::now_v7(),
        patient: chart,
        terminal: "fixture-terminal",
        writer: Some("bea"),
        narrative: "seen on the linked chart",
        stated: None,
        node_origin: &state.node_origin,
        addendum_to: None,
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
        .expect("the note signs")
        .event_id
}

/// The backend does not trust the webview about the kind: an allergy statement's id on the open
/// chart is not a note on this chart, and nothing moves.
#[tokio::test]
async fn an_allergy_entry_is_not_a_note_on_this_chart() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (bea_sk, bea_kid) = state
        .signer_for_act(credential("bea"), Now::read())
        .await
        .unwrap();
    let author = cairn_node::medication::AuthorParams {
        human_sk: &bea_sk,
        human_kid: &bea_kid,
    };
    let node_sk = fixture_node_key();
    let node_kid = hex::encode(node_sk.verifying_key().to_bytes());
    let none = cairn_node::allergy::sign::sign_allergy_none(
        &mut owner,
        NodeKey::Full(&node_sk),
        &node_kid,
        &state.node_origin,
        a,
        cairn_event::allergy::NoneScope::All,
        &author,
    )
    .await
    .unwrap();
    let refusal = move_note_impl(
        &state,
        &a.to_string(),
        &none.to_string(),
        &b.to_string(),
        REASON,
        credential("bea"),
    )
    .await
    .unwrap_err();
    assert_eq!(
        refusal.text,
        "This note is not on this chart now. The list has been read again."
    );
    assert_eq!(moves(&owner).await, 0);
    let allergies = cairn_node::allergy::read::list_patient_allergies(&owner, a)
        .await
        .unwrap();
    assert_eq!(allergies.none.len(), 1, "the statement still reads under A");
}

/// The pane shows only the open chart while a link in its set is doubted; a linked chart's note
/// drawn before the doubt is not on this chart now, and nothing moves.
#[tokio::test]
async fn a_note_on_a_chart_joined_by_a_doubted_link_is_not_on_this_chart() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let c = john_doe(&mut owner, &state, "found wandering").await;
    let d = john_doe(&mut owner, &state, "brought by police").await;
    let c_note = bea_note(&mut owner, &state, c).await;
    let (sue_sk, sue_kid) = state
        .signer_for_act(credential("sue"), Now::read())
        .await
        .unwrap();
    let sue = Reviewer {
        human_sk: &sue_sk,
        human_kid: &sue_kid,
    };
    let origin = state.node_origin.clone();
    for (x, y) in [(a, c), (a, d), (d, c)] {
        cairn_node::chart_link::link_charts(&mut owner, x, y, &sue, &origin)
            .await
            .unwrap();
    }
    // An attested unlink of A and C while D still joins them: a doubted link in the set.
    cairn_node::chart_link::unlink_charts(
        &mut owner,
        a,
        c,
        Some(cairn_node::chart_link::JudgedFrom(a)),
        &sue,
        &origin,
    )
    .await
    .unwrap();
    let refusal = move_note_impl(
        &state,
        &a.to_string(),
        &c_note.to_string(),
        &b.to_string(),
        REASON,
        credential("bea"),
    )
    .await
    .unwrap_err();
    assert_eq!(
        refusal.text,
        "This note is not on this chart now. The list has been read again."
    );
    assert_eq!(moves(&owner).await, 0);
}

/// A note this node cannot read as a statement (its projection row is gone here) is on this
/// chart, so "not on this chart now" would be false: the window says it cannot move it, offers no
/// retry, and files nothing.
#[tokio::test]
async fn a_note_with_an_unreadable_part_cannot_be_moved() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    owner
        .execute(
            "DELETE FROM clinical_note WHERE event_id = $1::text::uuid",
            &[&note.to_string()],
        )
        .await
        .unwrap();
    let refusal = move_note_impl(
        &state,
        &a.to_string(),
        &note.to_string(),
        &b.to_string(),
        REASON,
        credential("bea"),
    )
    .await
    .unwrap_err();
    assert_eq!(
        refusal.text,
        "This note cannot be moved: part of it cannot be read on this node yet."
    );
    assert_eq!(refusal.retry, Retry::Never);
    assert_eq!(moves(&owner).await, 0);
}
