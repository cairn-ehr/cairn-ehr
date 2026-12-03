//! DB-gated walks of `move_note.rs` on `CAIRN_TEST_PG`, under the window's own login (#905: CI
//! never runs these; run them locally with `--nocapture` and read that no `skipped:` line shows).
//!
//! The fixture is `notes_review`'s: Dr Bea has signed a one-part note on chart A, who's here names
//! Dr Sue, and both are vault members whose keys the strip releases. Each walk adds chart B, a
//! John Doe the clinician opened in this sitting, and admits it to `shown` as the move's
//! destinations list does.
use super::*;
use crate::funnel::commands::open_chart_impl;
use crate::funnel::view::tests::sample_candidate;
use crate::funnel::view::Retry;
use crate::notes::note_list_impl;
use crate::notes::review::db_tests::{credential, fixture_node_key, supervised_note};
use cairn_node::node_key::NodeKey;

const REASON: &str = "Filed in the wrong chart";

/// A John Doe chart registered by the fixture node.
async fn john_doe(owner: &mut tokio_postgres::Client, state: &AppState, story: &str) -> Uuid {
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
async fn open(state: &AppState, chart: Uuid) {
    admit(state, chart).await;
    open_chart_impl(state, &chart.to_string()).await.unwrap();
}

/// How many events of `event_type` the node holds (read as the owner).
async fn count(owner: &tokio_postgres::Client, event_type: &str) -> i64 {
    owner
        .query_one(
            "SELECT count(*) FROM event_log WHERE event_type = $1",
            &[&event_type],
        )
        .await
        .unwrap()
        .get(0)
}

async fn moves(owner: &tokio_postgres::Client) -> i64 {
    count(owner, "identity.reattribute.asserted").await
}

/// The fixture plus chart B, admitted: (guard, owner, state on A, A, Bea's note, B).
async fn world() -> Option<(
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
fn uuids_in(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    chars
        .windows(36)
        .map(|w| w.iter().collect::<String>())
        .filter(|w| Uuid::parse_str(w).is_ok())
        .collect()
}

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

/// Bea signs a note on `chart` with her own key (owner's client, the fixture node's key).
async fn bea_note(owner: &mut tokio_postgres::Client, state: &AppState, chart: Uuid) -> Uuid {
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
    cairn_node::chart_link::unlink_charts(&mut owner, a, c, Some(a), &sue, &origin)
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
async fn a_note_with_no_statement_cannot_be_moved_from_this_window() {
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
    assert_eq!(refusal.text, "This note cannot be moved from this window.");
    assert_eq!(refusal.retry, Retry::Never);
    assert_eq!(moves(&owner).await, 0);
}
