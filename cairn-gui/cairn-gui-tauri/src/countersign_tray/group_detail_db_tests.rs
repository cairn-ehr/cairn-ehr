//! A group opened for real, on `CAIRN_TEST_PG` under the window's own login (CI's `test` job runs
//! these, #905; locally, run them with `--nocapture` and read that no `skipped:` line shows).
//!
//! The fixture is 5a's `world` (Dr Bea's signed note on chart A, John Doe chart B, who's here
//! naming Dr Sue, who supervises Bea). Sue files every move, so each waits for a second signature.
use super::super::tests::sue_files;
use super::*;
use crate::countersign_tray::countersign_tray_list_impl;
use crate::countersign_tray::detail::db_tests::{bea_records, sue_moves};
use crate::countersign_tray::outcome::ONE_NOT_WAITING;
use crate::countersign_tray::view::{DOSE_DESTINATION, NOT_READABLE, NOT_WAITING};
use crate::funnel::view::{Recorded, Retry};
use crate::med_list::db_tests::{done, pick, save, sign};
use crate::med_list::stat_db_tests::{give, stat_line};
use crate::notes::review::db_tests::{credential, fixture_node_key, here_as};
use crate::reattribution::move_entries::db_tests::{john_doe, world, REASON};
use crate::reattribution::sheet_words::cannot_words;
use crate::record_status::db_tests::{bea_orders, uncounted_arrival};
use crate::state::Now;
use cairn_event::reattribution::{Basis, DoseReceivedBy};
use cairn_node::chart_link::Reviewer;
use cairn_node::reattribution::{move_statement, StatementMove};
use cairn_node::reattribution_sheet::Cannot;

/// Every waiting move's id, in the tray's order, and how many groups hold them.
async fn waiting(state: &AppState) -> (usize, Vec<Uuid>) {
    let list = countersign_tray_list_impl(state).await;
    assert_eq!(list.error, None);
    let ids = list.groups.iter().flat_map(|g| &g.moves);
    let ids = ids.map(|m| m.move_id.parse().unwrap()).collect();
    (list.groups.len(), ids)
}

/// A chart registered by this node, beside `world`'s two.
async fn a_third_chart(owner: &mut tokio_postgres::Client, state: &AppState) -> Uuid {
    john_doe(owner, state, "found at the bus stop").await
}

/// A note, an allergy line and a medication line of one mover are one group, all three
/// countersignable; the medication line in the move sheet's words with every event named.
#[tokio::test]
async fn a_group_of_three_is_drawn_and_countersignable() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    owner
        .batch_execute("TRUNCATE medication_draft_line_deleted, medication_draft_from")
        .await
        .unwrap();
    let line = bea_records(&owner, &state, a, None).await;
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
    here_as(&state, "sue", "Dr Sue").await;
    sue_files(&state, a, note, b).await;
    sue_moves(&mut owner, &state, line, b, None).await;
    let dose = Some(DoseReceivedBy::Destination);
    sue_moves(&mut owner, &state, given, b, dose).await;

    let (groups, ids) = waiting(&state).await;
    assert_eq!((groups, ids.len()), (1, 3));
    let v = countersign_group_detail_impl(&state, &strings(&ids))
        .await
        .unwrap();
    assert!(v.care.is_empty(), "{:?}", v.care);
    let asked: Vec<&str> = v.entries.iter().map(|e| e.move_id.as_str()).collect();
    assert_eq!(asked, strings(&ids), "in the order asked");
    for e in &v.entries {
        assert_eq!(e.blocked, None, "{e:?}");
        assert!(e.can_countersign && !e.parts.is_empty() && !e.shown.is_empty());
    }
    let named: Vec<_> = v.entries.iter().filter(|e| !e.named.is_empty()).collect();
    let [drug] = &named[..] else {
        panic!("one medication line: {v:?}")
    };
    assert_eq!(drug.named_lead, Some(NAMED_LEAD));
    assert!(drug.parts[0].text.starts_with("ceftriaxone"), "{drug:?}");
    let all = drug.named.join("\n");
    // The beginning, its signature or not, and the dose; each with who the node names on it.
    assert!(all.starts_with("the entry itself, recorded here "), "{all}");
    assert!(all.contains("a dose recorded as given "), "{all}");
    assert!(all.contains("Dr Bea"), "{all}");
    assert!(drug.shown.contains(&DOSE_DESTINATION[..40]), "{drug:?}");
    // One line per event of the move, less the stop the dose completes (named through its dose).
    let read = drawn_group(&state, &ids).await.unwrap();
    let mut entries = read.entries.iter();
    let line = entries.find(|e| e.m.move_id.to_string() == drug.move_id);
    let events = line.expect("the medication move").m.events.len();
    assert_eq!(drug.named.len(), events - 1, "{all}");
    // The same read again gives the same fingerprints.
    let again = countersign_group_detail_impl(&state, &strings(&ids))
        .await
        .unwrap();
    assert_eq!(again, v);
}

/// A line reconciled with another line since the move was filed: the floor's own reason, before
/// the key.
#[tokio::test]
async fn a_line_reconciled_with_another_cannot_be_countersigned() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (order, ordered) = bea_orders(&owner, &state, a).await;
    // A second line on the same chart (`stat_line` allows only one stat order).
    let drug = ("amoxicillin", "500 mg tds");
    let draft = save(&state, a, drug, pick("amoxicillin", 0xA001), true).await;
    let signed = sign(&state, a, &[draft.to_string()], credential("bea")).await;
    let (outcome, charted, ..) = done(signed.unwrap());
    assert_eq!(charted, 1, "{outcome}");
    let lines = cairn_node::medication::read::list_patient_medications(&owner, a)
        .await
        .unwrap();
    let threads = cairn_gui_tab_medications::build_view(&lines).rows;
    let threads = threads.iter().flat_map(|r| &r.threads);
    let other: Vec<Uuid> = threads
        .map(|t| t.parse().unwrap())
        .filter(|t| *t != order.medication_id)
        .collect();
    let [other] = other[..] else {
        panic!("one other line: {other:?}")
    };
    here_as(&state, "sue", "Dr Sue").await;
    sue_moves(&mut owner, &state, ordered, b, None).await;
    let (sk, kid) = state
        .signer_for_act(credential("bea"), Now::read())
        .await
        .unwrap();
    let node_sk = fixture_node_key();
    let node_kid = hex::encode(node_sk.verifying_key().to_bytes());
    let author = cairn_node::medication::AuthorParams {
        human_sk: &sk,
        human_kid: &kid,
    };
    let why = cairn_node::medication::ReconcileInput {
        provenance: "clinician-judgment",
        reason: None,
    };
    cairn_node::medication::reconcile_medications(
        &mut owner,
        &node_sk,
        &node_kid,
        &state.node_origin,
        a,
        order.medication_id,
        other,
        &why,
        Some(&author),
        None,
    )
    .await
    .unwrap();

    let (_, ids) = waiting(&state).await;
    let g = drawn_group(&state, &ids).await.unwrap();
    assert_eq!(g.entries.len(), 1);
    assert_eq!(g.entries[0].verdict, Err(cannot_words(Cannot::Reconciled)));
}

/// One event of the line cannot be opened here: nobody signs for what cannot be read.
#[tokio::test]
async fn a_line_with_an_event_that_cannot_be_opened_is_not_readable() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (_, ordered) = bea_orders(&owner, &state, a).await;
    here_as(&state, "sue", "Dr Sue").await;
    sue_moves(&mut owner, &state, ordered, b, None).await;
    let (_, ids) = waiting(&state).await;
    let gone = owner
        .execute(
            "DELETE FROM event_clear WHERE event_id = $1::text::uuid",
            &[&ordered.to_string()],
        )
        .await
        .unwrap();
    assert_eq!(gone, 1);
    let g = drawn_group(&state, &ids).await.unwrap();
    assert_eq!(g.entries[0].verdict, Err(NOT_READABLE));
}

/// Sue files a move of Bea's note, and a peer's second move of the same note arrives: this node's
/// door refuses a second move of a waiting event, so only a peer's makes two.
pub(crate) async fn a_peer_moves_it_too(
    owner: &tokio_postgres::Client,
    state: &AppState,
    a: Uuid,
    note: Uuid,
    b: Uuid,
) {
    sue_files(state, a, note, b).await;
    let (sk, kid) = state
        .signer_for_act(credential("sue"), Now::read())
        .await
        .unwrap();
    let peer_move = StatementMove {
        event: note,
        to: b,
        reason: REASON,
        basis: Basis::Misfiled,
        dose_received_by: None,
    };
    let hlc = cairn_node::db::next_hlc(owner, "peer").await.unwrap();
    let body = cairn_node::reattribution::reattribution_body(
        Uuid::now_v7(),
        a,
        &peer_move,
        &[note.to_string()],
        1,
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
}

/// This node's door refuses a second move of a waiting event, so the second arrives from a peer:
/// neither of the two can be countersigned, and both are still drawn.
#[tokio::test]
async fn two_waiting_moves_of_one_entry_are_neither_countersignable() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    a_peer_moves_it_too(&owner, &state, a, note, b).await;

    let (_, ids) = waiting(&state).await;
    assert_eq!(ids.len(), 2);
    let g = drawn_group(&state, &ids).await.unwrap();
    for e in &g.entries {
        assert_eq!(e.verdict, Err(SAME_ENTRY));
        assert!(!e.parts.is_empty(), "still drawn: {:?}", e.parts);
    }
    // One of them alone still knows of the other: the whole waiting list is asked.
    let one = drawn_group(&state, &ids[..1]).await.unwrap();
    assert_eq!(one.entries[0].verdict, Err(SAME_ENTRY));
}

/// A move in effect uncounted is found when its To chart alone is asked, while another group
/// between other charts waits (db/098 marks a move only when exactly one of its charts is asked).
/// It is drawn as its sentence alone. The two are not one group; a move that no longer waits is
/// absent.
#[tokio::test]
async fn a_move_in_effect_is_said_as_that_alone() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let line = bea_records(&owner, &state, a, None).await;
    let c = a_third_chart(&mut owner, &state).await;
    here_as(&state, "sue", "Dr Sue").await;
    let arrived = uncounted_arrival(&mut owner, &state, note, b).await;
    let other = sue_moves(&mut owner, &state, line, c, None).await.event_id;

    let g = drawn_group(&state, &[arrived]).await.unwrap();
    let e = &g.entries[0];
    assert_eq!((e.verdict, e.in_effect), (Err(IN_EFFECT), true));
    assert!(e.parts.is_empty() && e.named.is_empty(), "{:?}", e.parts);
    let g = drawn_group(&state, &[other]).await.unwrap();
    assert_eq!(
        (g.entries[0].verdict, g.entries[0].in_effect),
        (Ok(()), false)
    );

    let mixed = drawn_group(&state, &[arrived, other]).await.err().unwrap();
    assert_eq!(mixed.text, NOT_ONE_GROUP);
    assert_eq!(mixed.retry, Retry::AfterReread(Recorded::No));

    let twice = drawn_group(&state, &[other, other]).await.unwrap();
    assert_eq!(twice.entries.len(), 1, "an id asked twice is one entry");

    let g = drawn_group(&state, &[Uuid::now_v7(), other]).await.unwrap();
    assert_eq!(g.entries.len(), 1);
    assert_eq!(g.entries[0].m.move_id, other);
    let view = countersign_group_detail_impl(&state, &strings(&[Uuid::now_v7(), other]))
        .await
        .unwrap();
    assert_eq!(
        view.gone,
        Some(ONE_NOT_WAITING),
        "one asked no longer waits"
    );
    let view = countersign_group_detail_impl(&state, &strings(&[other]))
        .await
        .unwrap();
    assert_eq!(view.gone, None);
    let none = drawn_group(&state, &[Uuid::now_v7()]).await.err().unwrap();
    assert_eq!(none.text, NOT_WAITING);
    let none = countersign_group_detail_impl(&state, &["not-a-move".into()])
        .await
        .unwrap_err();
    assert_eq!(none.text, NOT_WAITING);
}

/// A move in effect is drawn as its sentence alone, so nothing of From is read for it: a read
/// that would fail cannot hide the sentence. The seam is a lock on a table only the medication
/// list reads, with the window's own connection waiting at most 200 ms for one.
#[tokio::test]
async fn an_entry_in_effect_needs_no_read_of_from() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (_, ordered) = bea_orders(&owner, &state, a).await;
    here_as(&state, "sue", "Dr Sue").await;
    let arrived = uncounted_arrival(&mut owner, &state, ordered, b).await;
    let window = state.db.as_ref().unwrap();
    let set = |t: &'static str| async move {
        window.lock().await.unwrap().batch_execute(t).await.unwrap()
    };
    set("SET lock_timeout = '200ms'").await;
    owner
        .batch_execute("BEGIN; LOCK TABLE medication_withhold IN ACCESS EXCLUSIVE MODE")
        .await
        .unwrap();
    let read = drawn_group(&state, &[arrived]).await;
    owner.batch_execute("ROLLBACK").await.unwrap();
    set("RESET lock_timeout").await;
    assert_eq!(read.unwrap().entries[0].verdict, Err(IN_EFFECT));
}

/// A group the node ranks for particular care says why, in the floor's words.
#[tokio::test]
async fn a_tier_3_group_says_why() {
    let Some((_guard, mut owner, state, _a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (sk, kid) = state
        .signer_for_act(credential("sue"), Now::read())
        .await
        .unwrap();
    let sue = Reviewer {
        human_sk: &sk,
        human_kid: &kid,
    };
    let the_move = StatementMove {
        event: note,
        to: b,
        reason: REASON,
        basis: Basis::IdentityTheft,
        dose_received_by: None,
    };
    move_statement(&mut owner, &sue, &state.node_origin, &the_move)
        .await
        .unwrap();
    let (_, ids) = waiting(&state).await;
    let g = drawn_group(&state, &ids).await.unwrap();
    assert!(!g.care.is_empty());
}

/// Review Focus 2: the move sheet's read is slow (a lock on a table only it reads here). It is
/// given up at the sheet's limit, in words, and the connection survives for the next read.
#[tokio::test]
async fn a_slow_read_is_an_error_and_the_connection_survives() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (_, ordered) = bea_orders(&owner, &state, a).await;
    here_as(&state, "sue", "Dr Sue").await;
    sue_moves(&mut owner, &state, ordered, b, None).await;
    let (_, ids) = waiting(&state).await;
    let lock = owner.transaction().await.unwrap();
    lock.batch_execute("LOCK TABLE clinical_allergy IN ACCESS EXCLUSIVE MODE")
        .await
        .unwrap();
    // The outer limit only keeps a wrong seam (a lock an earlier read waits on) from hanging.
    let limit = std::time::Duration::from_secs(20);
    let why = tokio::time::timeout(limit, drawn_group(&state, &ids))
        .await
        .expect("given up at the sheet's own limit")
        .err()
        .unwrap();
    lock.rollback().await.unwrap();
    assert!(why.text.starts_with(GROUP_UNREAD), "{}", why.text);
    assert!(why.text.contains("statement timeout"), "{}", why.text);
    let g = drawn_group(&state, &ids).await.unwrap();
    assert_eq!(g.entries[0].verdict, Ok(()));
}

fn strings(ids: &[Uuid]) -> Vec<String> {
    ids.iter().map(Uuid::to_string).collect()
}
