//! Countersign N, DB-gated on `CAIRN_TEST_PG` under the window's own login (CI's `test` job runs
//! these, #905; locally, run them with `--nocapture` and read that no `skipped:` line shows).
//!
//! The fixture is 5a's `world` (Dr Bea's signed note on chart A, John Doe chart B, Dr Sue, who
//! supervises Bea). Sue files every move, so each waits; Zed is granted the countersigner right
//! where a walk needs one.
use super::super::tests::sue_files;
use super::*;
use crate::countersign_tray::countersign_tray_list_impl;
use crate::countersign_tray::detail::db_tests::{bea_adds_to, bea_records, sue_moves};
use crate::countersign_tray::group_detail::countersign_group_detail_impl;
use crate::countersign_tray::group_detail::db_tests::a_peer_moves_it_too;
use crate::countersign_tray::outcome::{COULD_NOT_TO, NOT_AS_SHOWN, ONE_NOT_WAITING};
use crate::countersign_tray::view::{CHANGED, NOT_ONE_GROUP, NOT_WAITING, SAME_ENTRY};
use crate::funnel::view::{Recorded, Retry};
use crate::med_list::stat_db_tests::release_mark;
use crate::notes::review::db_tests::{credential, fixture_node_key, here_as};
use crate::reattribution::move_entries::db_tests::{count, john_doe, open, world};
use crate::reattribution::move_entries::set_db_tests::bea_charts;
use crate::record_status::db_tests::bea_orders;
use cairn_event::identity::{dispute_assertion_body, render_dispute_twin, DisputeAssertion};
use cairn_event::{ClockGrade, EventBody};
use cairn_node::allergy::read::list_patient_allergies;
use cairn_node::medication::read::list_patient_medications;
use cairn_node::note::read::list_patient_notes;
use tokio_postgres::Client;

const COUNTERSIGNS: &str = "identity.reattribute-countersign.asserted";
const FLOOR: &str = "submitting the follow-up through the floor: ";

/// Zed holds the countersigner right.
pub(crate) async fn grant_zed(owner: &Client) {
    owner
        .execute("SELECT cairn_countersigner_console_set('zed', true)", &[])
        .await
        .unwrap();
}

/// A note, an allergy line and a medication line of Bea's, each moved by Sue from A to B, filed in
/// that order: one group of three.
pub(crate) async fn three_waiting(
    owner: &mut Client,
    state: &AppState,
    a: Uuid,
    note: Uuid,
    b: Uuid,
) {
    owner
        .batch_execute("TRUNCATE medication_draft_line_deleted, medication_draft_from")
        .await
        .unwrap();
    let line = bea_records(owner, state, a, None).await;
    let (_, ordered) = bea_orders(owner, state, a).await;
    here_as(state, "sue", "Dr Sue").await;
    sue_files(state, a, note, b).await;
    sue_moves(owner, state, line, b, None).await;
    sue_moves(owner, state, ordered, b, None).await;
}

/// Every waiting move in the tray's order: its id and the time the list words for it.
pub(crate) async fn waiting(state: &AppState) -> Vec<(String, String)> {
    let list = countersign_tray_list_impl(state).await;
    assert_eq!(list.error, None);
    let moves = list.groups.iter().flat_map(|g| &g.moves);
    moves
        .map(|m| (m.move_id.clone(), m.filed.clone()))
        .collect()
}

pub(crate) fn ids(waiting: &[(String, String)]) -> Vec<String> {
    waiting.iter().map(|(id, _)| id.clone()).collect()
}

/// What the page would send for `ids` after opening their group: the ticked entries and the care.
async fn drawn(state: &AppState, ids: &[String]) -> (Vec<Ticked>, Vec<String>) {
    let view = countersign_group_detail_impl(state, ids).await.unwrap();
    let ticked = view.entries.into_iter().map(|e| Ticked {
        move_id: e.move_id,
        shown: e.shown,
    });
    (ticked.collect(), view.care)
}

/// How many notes, allergy entries and medication lines read on `chart`.
async fn holds(owner: &Client, chart: Uuid) -> (usize, usize, usize) {
    let notes = list_patient_notes(owner, chart).await.unwrap();
    let allergies = list_patient_allergies(owner, chart).await.unwrap();
    let list = list_patient_medications(owner, chart).await.unwrap();
    (notes.notes.len(), allergies.entries.len(), list.rows.len())
}

/// Design test 1: one signature countersigns the three kinds, and each reads on To.
#[tokio::test]
async fn one_signature_countersigns_the_three() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    three_waiting(&mut owner, &state, a, note, b).await;
    grant_zed(&owner).await;
    let (ticked, care) = drawn(&state, &ids(&waiting(&state).await)).await;
    let report = countersign_waiting_moves_impl(&state, &ticked, &care, credential("zed"))
        .await
        .unwrap();
    assert_eq!(
        report.text,
        "Countersigned 3 entries. They now read on the \"To\" chart."
    );
    assert!(report.reasons.is_empty(), "{:?}", report.reasons);
    assert_eq!(holds(&owner, a).await, (0, 0, 0));
    assert_eq!(holds(&owner, b).await, (1, 1, 1));
    assert_eq!(count(&owner, COUNTERSIGNS).await, 3);
    assert!(waiting(&state).await.is_empty());
}

/// Design test 2, the window's half: no countersigner right is the floor's sentence under the
/// lead, naming where it was raised (the move with the smallest id: the note), and nothing is
/// filed. A Decline N the same.
#[tokio::test]
async fn the_floors_refusal_of_a_set_files_nothing() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    three_waiting(&mut owner, &state, a, note, b).await;
    let waits = waiting(&state).await;
    let (ticked, care) = drawn(&state, &ids(&waits)).await;
    let refusal = countersign_waiting_moves_impl(&state, &ticked, &care, credential("zed"))
        .await
        .unwrap_err();
    assert_eq!(
        refusal.text,
        format!(
            "Nothing was countersigned. The node refused a note, recorded here {}: {FLOOR}\
             reattribution countersign: the countersigner does not hold the countersigner right \
             [P0001]",
            waits[0].1
        )
    );
    assert_eq!(refusal.retry, Retry::Never);
    let refusal = decline_waiting_moves_impl(&state, &ids(&waits), credential("zed"))
        .await
        .unwrap_err();
    let lead = format!(
        "Nothing was declined. The node refused a note, recorded here {}: {FLOOR}",
        waits[0].1
    );
    assert!(refusal.text.starts_with(&lead), "{}", refusal.text);
    assert_eq!(count(&owner, COUNTERSIGNS).await, 0);
    assert_eq!(waiting(&state).await.len(), 3);
}

/// A Countersign refused before the key: nothing released, the page told to read again. Marked
/// around the one press, because a walk's own signing releases keys too.
async fn refused_unsigned(
    owner: &Client,
    state: &AppState,
    ticked: &[Ticked],
    care: &[String],
) -> String {
    let before = release_mark(owner).await;
    let refusal = countersign_waiting_moves_impl(state, ticked, care, credential("zed"))
        .await
        .unwrap_err();
    assert_eq!(refusal.retry, Retry::AfterReread(Recorded::No));
    assert_eq!(release_mark(owner).await, before, "no key was released");
    refusal.text
}

/// Design test 3: words that differ from what was shown, reasons for care that differ, and an
/// entry changed since the group was drawn are each refused before the key, with nothing signed.
/// The differing words and reasons are SIMULATED here (what is sent is altered, not the record);
/// a dispute really opened is the next walk.
#[tokio::test]
async fn what_is_not_as_shown_is_refused_before_the_key() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    three_waiting(&mut owner, &state, a, note, b).await;
    grant_zed(&owner).await;
    let waits = waiting(&state).await;
    let (mut ticked, care) = drawn(&state, &ids(&waits)).await;
    // The allergy line (second) was drawn with other words.
    let was = ticked[1].shown.clone();
    ticked[1].shown.push(' ');
    assert_eq!(
        refused_unsigned(&owner, &state, &ticked, &care).await,
        format!(
            "An allergy line, recorded here {}: {NOT_AS_SHOWN}",
            waits[1].1
        )
    );
    ticked[1].shown = was;
    let opened = ["a dispute was open".to_string()];
    assert_eq!(
        refused_unsigned(&owner, &state, &ticked, &opened).await,
        NOT_AS_SHOWN
    );
    bea_adds_to(&mut owner, &state, a, note).await;
    assert_eq!(
        refused_unsigned(&owner, &state, &ticked, &care).await,
        format!("A note, recorded here {}: {CHANGED}", waits[0].1)
    );

    assert_eq!(count(&owner, COUNTERSIGNS).await, 0);
}

/// A dispute on `chart`, signed by the node and filed through the local door.
async fn open_dispute(owner: &Client, state: &AppState, chart: Uuid) {
    let (dispute, subject) = (Uuid::now_v7().to_string(), chart.to_string());
    let dispute = DisputeAssertion {
        dispute_id: &dispute,
        subject: &subject,
        reason: "patient states never attended",
    };
    let node_sk = fixture_node_key();
    let kid = hex::encode(node_sk.verifying_key().to_bytes());
    let body = EventBody {
        event_id: Uuid::now_v7().to_string(),
        patient_id: subject.clone(),
        event_type: "identity.dispute.asserted".into(),
        schema_version: "identity.dispute.asserted/1".into(),
        hlc: cairn_node::db::next_hlc(owner, &state.node_origin)
            .await
            .unwrap(),
        t_effective: None,
        signer_key_id: kid.clone(),
        contributors: serde_json::json!([{"actor_id": kid, "role": "recorded"}]),
        payload: dispute_assertion_body(&dispute),
        attachments: vec![],
        plaintext_twin: Some(render_dispute_twin(&dispute)),
        clock_grade: ClockGrade::SelfAsserted,
        safety: None,
    };
    let signed = cairn_event::sign(&body, &node_sk).unwrap();
    owner
        .execute("SELECT submit_event($1)", &[&signed.signed_bytes])
        .await
        .unwrap();
}

/// Design test 3, the reasons for care for real: a dispute opened on To after the group was read,
/// pressed with exactly what was read.
#[tokio::test]
async fn a_dispute_opened_since_the_group_was_read_is_refused_before_the_key() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    three_waiting(&mut owner, &state, a, note, b).await;
    grant_zed(&owner).await;
    let (ticked, care) = drawn(&state, &ids(&waiting(&state).await)).await;
    assert!(care.is_empty(), "{care:?}");
    open_dispute(&owner, &state, b).await;
    assert_eq!(
        refused_unsigned(&owner, &state, &ticked, &care).await,
        NOT_AS_SHOWN
    );
    assert_eq!(waiting(&state).await.len(), 3);
    assert_eq!(count(&owner, COUNTERSIGNS).await, 0);
}

/// Design test 3's last part: a move the page did not send (it joined after the group was drawn)
/// is not signed, and still waits.
#[tokio::test]
async fn a_move_that_was_not_sent_is_not_signed() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    three_waiting(&mut owner, &state, a, note, b).await;
    grant_zed(&owner).await;
    let all = ids(&waiting(&state).await);
    let (ticked, care) = drawn(&state, &all[..2]).await;
    let report = countersign_waiting_moves_impl(&state, &ticked, &care, credential("zed"))
        .await
        .unwrap();
    assert_eq!(
        report.text,
        "Countersigned 2 entries. They now read on the \"To\" chart."
    );
    assert_eq!(ids(&waiting(&state).await), all[2..]);
}

/// Moves that no longer wait when a set is pressed: one of them, or all of them, is said of the
/// set ("this move" is false of one); a set of one keeps today's sentence. Nothing is signed.
#[tokio::test]
async fn a_set_with_a_move_that_no_longer_waits_says_so_of_the_set() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    three_waiting(&mut owner, &state, a, note, b).await;
    grant_zed(&owner).await;
    let all = ids(&waiting(&state).await);
    let (ticked, care) = drawn(&state, &all).await;
    let press = async |ticked: &[Ticked]| {
        countersign_waiting_moves_impl(&state, ticked, &care, credential("zed"))
            .await
            .unwrap_err()
    };
    decline_waiting_move_impl(&state, &all[0], credential("sue"))
        .await
        .unwrap();
    assert_eq!(press(&ticked).await.text, ONE_NOT_WAITING);
    decline_waiting_moves_impl(&state, &all[1..], credential("sue"))
        .await
        .unwrap();
    let none = press(&ticked).await;
    assert_eq!(none.text, ONE_NOT_WAITING);
    assert_eq!(none.retry, Retry::AfterReread(Recorded::No));
    assert_eq!(press(&ticked[..1]).await.text, NOT_WAITING);
    assert_eq!(count(&owner, COUNTERSIGNS).await, 0);
}

/// Moves of two groups, and a move named twice, are refused before a passphrase is looked at: the
/// one passed here cannot unlock, and the refusal is not the key's.
#[tokio::test]
async fn two_groups_and_a_repeat_are_refused_before_a_wrong_passphrase() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let line = bea_records(&owner, &state, a, None).await;
    let c = john_doe(&mut owner, &state, "found at the bus stop").await;
    here_as(&state, "sue", "Dr Sue").await;
    sue_files(&state, a, note, b).await;
    sue_moves(&mut owner, &state, line, c, None).await;
    state.forget_held_key().await;
    let wrong = || {
        let mut credential = credential("zed").unwrap();
        credential.passphrase.push('x');
        Some(credential)
    };
    let both = ids(&waiting(&state).await);
    let twice = [both[0].clone(), both[0].clone()];
    let tick = |ids: &[String]| -> Vec<Ticked> {
        let ticked = ids.iter().map(|id| Ticked {
            move_id: id.clone(),
            shown: String::new(),
        });
        ticked.collect()
    };
    for (ids, why) in [(&both[..], NOT_ONE_GROUP), (&twice[..], NOT_AS_SHOWN)] {
        let refusal = countersign_waiting_moves_impl(&state, &tick(ids), &[], wrong())
            .await
            .unwrap_err();
        assert_eq!(refusal.text, why);
        let refusal = decline_waiting_moves_impl(&state, ids, wrong())
            .await
            .unwrap_err();
        assert_eq!(refusal.text, why);
    }
    // Control: on a set that passes every verdict, that passphrase is what is refused.
    let refusal = decline_waiting_moves_impl(&state, &both[..1], wrong())
        .await
        .unwrap_err();
    assert!(refusal.text.contains("passphrase"), "{}", refusal.text);
}

/// Two waiting moves of one entry: neither can be countersigned; one declined, the other can.
#[tokio::test]
async fn after_one_of_two_moves_of_an_entry_is_declined_the_other_countersigns() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    a_peer_moves_it_too(&owner, &state, a, note, b).await;
    grant_zed(&owner).await;
    let waits = waiting(&state).await;
    let (ticked, care) = drawn(&state, &ids(&waits)).await;
    let refusal = countersign_waiting_moves_impl(&state, &ticked, &care, credential("zed"))
        .await
        .unwrap_err();
    assert_eq!(
        refusal.text,
        format!("A note, recorded here {}: {SAME_ENTRY}", waits[0].1)
    );
    decline_waiting_move_impl(&state, &waits[1].0, credential("zed"))
        .await
        .unwrap();
    let (ticked, care) = drawn(&state, &ids(&waits[..1])).await;
    let report = countersign_waiting_moves_impl(&state, &ticked, &care, credential("zed"))
        .await
        .unwrap();
    assert_eq!(
        report.text,
        "Countersigned. It now reads on the \"To\" chart."
    );
}

/// Countersigns every waiting move with Zed's key; what the check after it found.
async fn countersign_all(state: &AppState) -> Option<CheckView> {
    let (ticked, care) = drawn(state, &ids(&waiting(state).await)).await;
    let report = countersign_waiting_moves_impl(state, &ticked, &care, credential("zed"))
        .await
        .unwrap();
    assert_eq!(
        report.text,
        "Countersigned. It now reads on the \"To\" chart."
    );
    report.check
}

fn drugs(check: &CheckView) -> Vec<&str> {
    check.found.iter().map(|f| f.drug.as_str()).collect()
}

/// Design test 8: a moved allergy that marks a medicine already on To (and one it cannot tell);
/// and when the medicines there cannot be read in time, that is said, and the countersignature
/// stands. The seam is a lock on a table only the medication list reads: drawing an allergy line
/// does not, so the press gets as far as the check.
#[tokio::test]
async fn the_check_names_a_medicine_on_to_or_says_it_could_not() {
    for readable in [true, false] {
        let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
            eprintln!("skipped: set CAIRN_TEST_PG");
            return;
        };
        owner
            .batch_execute("TRUNCATE medication_draft_line_deleted, medication_draft_from")
            .await
            .unwrap();
        open(&state, b).await;
        bea_charts(&owner, &state, b, "penicillin").await;
        bea_charts(&owner, &state, b, "metformin").await;
        open(&state, a).await;
        let allergy = bea_records(&owner, &state, a, None).await;
        here_as(&state, "sue", "Dr Sue").await;
        sue_moves(&mut owner, &state, allergy, b, None).await;
        grant_zed(&owner).await;
        if !readable {
            owner
                .batch_execute("BEGIN; LOCK TABLE medication_withhold IN ACCESS EXCLUSIVE MODE")
                .await
                .unwrap();
        }
        let check = countersign_all(&state).await.expect("something to say");
        if readable {
            assert_eq!(drugs(&check), ["penicillin"]);
            assert_eq!(check.unchecked, ["metformin"]);
            assert!(check.notes.is_empty(), "{:?}", check.notes);
        } else {
            owner.batch_execute("ROLLBACK").await.unwrap();
            assert_eq!(check.notes, [COULD_NOT_TO]);
        }
    }
}

/// Design test 8, the other way round: a moved medicine that an allergy on To marks.
#[tokio::test]
async fn the_check_names_a_moved_medicine_that_an_allergy_on_to_marks() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    owner
        .batch_execute("TRUNCATE medication_draft_line_deleted, medication_draft_from")
        .await
        .unwrap();
    open(&state, b).await;
    bea_records(&owner, &state, b, None).await;
    open(&state, a).await;
    let line = bea_charts(&owner, &state, a, "penicillin").await;
    here_as(&state, "sue", "Dr Sue").await;
    sue_moves(&mut owner, &state, line.parse().unwrap(), b, None).await;
    grant_zed(&owner).await;
    let check = countersign_all(&state).await.expect("something to say");
    assert_eq!(drugs(&check), ["penicillin"]);
    assert!(check.notes.is_empty(), "{:?}", check.notes);
}
