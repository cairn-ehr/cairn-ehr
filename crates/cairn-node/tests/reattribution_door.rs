//! The local door's rules for a reattribution (db/091 section 5; ADR-0118 decisions 1 and 9;
//! ADR-0119). One test per refusal, each naming what the clinician must hear. A condition that
//! makes the move need a countersignature is computed (`cairn_reattribution_needs`, db/094): a
//! move stating `needs` 0 is refused naming the reason, and one stating 1 is admitted and waits,
//! moving nothing (slice 3). The structural refusals are slice 2's, except that the set is now
//! any one whole statement (slice 4a, db/095's cairn_statement_of; its own suite is
//! `reattribution_streams_door.rs`).
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

mod common;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;

use cairn_event::identity::{dispute_assertion_body, render_dispute_twin, DisputeAssertion};
use cairn_event::note_attestation::{VouchAct, VouchRole};
use cairn_event::reattribution::Basis;
use cairn_event::{event_address, sign, sign_attestation};
use cairn_node::db;
use cairn_node::node_key::NodeKey;
use cairn_node::note::discard::{discard_draft, DiscardOutcome};
use cairn_node::note::sign::SignNoteInput;
use cairn_node::reattribution::reattribution_body;
use common::{cs, submit_signed, EventSpec};
use note_vouch_kit::{address_hex, member, submit_vouch, Vouch, ORIGIN};
use reattribution_kit::*;
use tokio_postgres::Client;
use uuid::Uuid;

/// The floor's refusal must contain `want`.
fn refused(got: Result<impl std::fmt::Debug, String>, want: &str) {
    match got {
        Ok(v) => panic!("admitted ({v:?}); wanted a refusal containing {want:?}"),
        Err(e) => assert!(e.contains(want), "refusal {e:?} does not say {want:?}"),
    }
}

/// (The CLI now states what the database computes, so a move needing one WAITS instead of being
/// refused; these tests state `needs` 0 by hand to reach the floor's refusal.)
/// The move door's refusal of a move stating `needs` 0 where 1 is computed, naming `reason`.
fn needs_one(reason: &str) -> String {
    format!("this move needs a countersignature (needs 1), but states needs 0: {reason}")
}

/// The whole note `root` moved from `from` to `to`, signed by the mover, stating `needs` on
/// `basis` (the CLI states what the database computes; this states what the test asks).
async fn mv_stating(
    c: &Client,
    w: &World,
    root: Uuid,
    from: Uuid,
    to: Uuid,
    needs: u64,
    basis: Basis,
) -> Result<Uuid, String> {
    let ids: Vec<String> = c
        .query_one(
            "SELECT array(SELECT x::text FROM unnest(cairn_note_statement($1::text::uuid)) x)",
            &[&root.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    let mut m = note_move(root, to);
    m.basis = basis;
    let id = Uuid::now_v7();
    let hlc = db::next_hlc(c, ORIGIN).await.unwrap();
    let mut body = reattribution_body(id, from, &m, &ids, 0, &w.human_kid, hlc).unwrap();
    body.payload["needs"] = needs.into();
    let signed = sign(&body, &w.human_sk).unwrap();
    let token = sign_attestation(
        &event_address(&signed.signed_bytes),
        &w.human_kid,
        "attested",
        &w.human_sk,
    )
    .unwrap();
    let vk = w.human_sk.verifying_key().to_bytes().to_vec();
    c.execute(
        "SELECT submit_event($1,$2,$3)",
        &[&signed.signed_bytes, &token, &vk],
    )
    .await
    .map(|_| id)
    .map_err(|e| common::db_msg(&e))
}

/// A `needs` 1 move was admitted and waits: it holds no overlay row and `to` lists no note.
async fn assert_pending(c: &Client, id: Uuid, to: Uuid) {
    let n: i64 = c
        .query_one(
            "SELECT (SELECT count(*) FROM event_reattribution WHERE by_event = $1::text::uuid) \
                  + (SELECT count(*) FROM clinical_note WHERE patient_id = $2::text::uuid)",
            &[&id.to_string(), &to.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(n, 0, "a pending move moved something");
}

#[tokio::test]
async fn a_part_left_out_is_refused_naming_it() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let (root, vouch, addendum) = compound(&mut c, &w, w.a).await;
    refused(
        mv_set(&mut c, &w, w.a, w.b, &[root, addendum]).await,
        &format!(
            "the move leaves out event {vouch}, which belongs to the same statement; a statement moves whole"
        ),
    );
}

#[tokio::test]
async fn an_addendum_without_its_note_is_refused() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let (root, vouch, addendum) = compound(&mut c, &w, w.a).await;
    // The addendum's statement is its whole note (db/095 walks up to the root), so the door
    // names the lowest-sorted part the move leaves out.
    let first_left_out = root.min(vouch);
    refused(
        mv_set(&mut c, &w, w.a, w.b, &[addendum]).await,
        &format!(
            "the move leaves out event {first_left_out}, which belongs to the same statement; a statement moves whole"
        ),
    );
}

#[tokio::test]
async fn a_part_of_another_note_is_refused_naming_it() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let (root, vouch, addendum) = compound(&mut c, &w, w.a).await;
    let other = signed(&mut c, &w, w.a, None).await;
    let others_addendum = signed(&mut c, &w, w.a, Some(other)).await;
    refused(
        mv_set(
            &mut c,
            &w,
            w.a,
            w.b,
            &[root, vouch, addendum, others_addendum],
        )
        .await,
        &format!(
            "event {others_addendum} is not part of the statement event {root} belongs to (or cannot be read on this node)"
        ),
    );
}

/// Tier 1: a colleague's sign-off is on the note, so the mover alone cannot move it.
#[tokio::test]
async fn a_colleagues_signature_in_the_set_needs_a_countersignature() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let (root, _vouch, _addendum) = compound(&mut c, &w, w.a).await;
    let zed = member(&c, "zed", "Dr Zed", "registrar").await;
    let zeds = submit_vouch(
        &c,
        &Vouch {
            patient: w.a,
            target: root,
            address: address_hex(&c, root).await,
            act: VouchAct::SignOff,
            role: VouchRole::Attested,
            sk: &zed.sk,
            kid: &zed.kid,
        },
    )
    .await
    .unwrap();
    refused(
        mv_stating(&c, &w, root, w.a, w.b, 0, Basis::Misfiled).await,
        &needs_one(&format!(
            "event {zeds} was not signed or vouched for by the mover"
        )),
    );
    let id = mv_stating(&c, &w, root, w.a, w.b, 1, Basis::Misfiled)
        .await
        .expect("stating needs 1 is admitted");
    assert_pending(&c, id, w.b).await;
}

/// Tier 1: a part older than the window. The window is shortened to zero for this one test (a
/// fresh connection, so no cached plan holds the old value), and the schema replayed after.
#[tokio::test]
async fn a_part_older_than_the_window_needs_a_countersignature() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let (root, _vouch, _addendum) = compound(&mut c, &w, w.a).await;
    c.batch_execute(
        "CREATE OR REPLACE FUNCTION cairn_reattribution_window_ms() \
         RETURNS bigint LANGUAGE sql IMMUTABLE AS $$ SELECT 0::bigint $$",
    )
    .await
    .unwrap();
    let fresh = db::connect(&base).await.unwrap();
    let got = mv_stating(&fresh, &w, root, w.a, w.b, 0, Basis::Misfiled).await;
    let pending = mv_stating(&fresh, &w, root, w.a, w.b, 1, Basis::Misfiled).await;
    db::force_schema_replay(&c).await.unwrap();
    drop(db::connect_and_load_schema(&base).await.unwrap());
    refused(
        got,
        &needs_one(&format!("event {root} was recorded more than 0 hours ago")),
    );
    assert_pending(&c, pending.expect("stating needs 1 is admitted"), w.b).await;
}

#[tokio::test]
async fn crossing_the_synthetic_line_needs_a_countersignature() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let training = register_synthetic(&c, &w).await;
    let (root, _, _) = compound(&mut c, &w, w.a).await;
    refused(
        mv_stating(&c, &w, root, w.a, training, 0, Basis::Misfiled).await,
        &needs_one("the move crosses the line between a training chart and a real one"),
    );
    let id = mv_stating(&c, &w, root, w.a, training, 1, Basis::Misfiled)
        .await
        .expect("stating needs 1 is admitted");
    assert_pending(&c, id, training).await;
}

#[tokio::test]
async fn an_open_dispute_on_the_destination_needs_a_countersignature() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let (root, _, _) = compound(&mut c, &w, w.a).await;
    let (d, s) = (Uuid::now_v7().to_string(), w.b.to_string());
    let dispute = DisputeAssertion {
        dispute_id: &d,
        subject: &s,
        reason: "patient states never attended",
    };
    submit_signed(
        &c,
        &w.node_sk,
        &w.node_kid,
        EventSpec {
            patient: w.b,
            event_type: "identity.dispute.asserted",
            schema_version: "identity.dispute.asserted/1",
            payload: dispute_assertion_body(&dispute),
            plaintext_twin: Some(render_dispute_twin(&dispute)),
            wall: 1,
        },
    )
    .await
    .unwrap();
    refused(
        mv_stating(&c, &w, root, w.a, w.b, 0, Basis::Misfiled).await,
        &needs_one("a dispute is open on one of the charts"),
    );
    let id = mv_stating(&c, &w, root, w.a, w.b, 1, Basis::Misfiled)
        .await
        .expect("stating needs 1 is admitted");
    assert_pending(&c, id, w.b).await;
}

#[tokio::test]
async fn an_event_on_another_chart_is_refused() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let on_b = signed(&mut c, &w, w.b, None).await;
    let elsewhere = Uuid::now_v7();
    common::submit_registration(&c, &w.node_sk, &w.node_kid, elsewhere, 0).await;
    refused(
        mv_set(&mut c, &w, w.a, elsewhere, &[on_b]).await,
        &format!("event {on_b} reads under chart {}, not {}", w.b, w.a),
    );
}

#[tokio::test]
async fn a_non_note_event_and_an_unheld_event_are_refused() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let registration: Uuid = c
        .query_one(
            "SELECT event_id::text FROM event_log WHERE patient_id = $1::text::uuid \
               AND event_type = 'identity.registration.asserted'",
            &[&w.a.to_string()],
        )
        .await
        .unwrap()
        .get::<_, String>(0)
        .parse()
        .unwrap();
    refused(
        mv_set(&mut c, &w, w.a, w.b, &[registration]).await,
        &format!(
            "event {registration} (type identity.registration.asserted) cannot be moved in this build, or it or the statement it belongs to cannot be read on this node"
        ),
    );
    let nowhere = Uuid::now_v7();
    refused(
        mv_set(&mut c, &w, w.a, w.b, &[nowhere]).await,
        &format!("event {nowhere} is not held on this node"),
    );
}

#[tokio::test]
async fn a_discard_record_is_refused_by_name() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let draft = Uuid::now_v7();
    let input = SignNoteInput {
        draft,
        patient: w.a,
        terminal: "ward-3-pc",
        writer: Some("notewriter"),
        narrative: "wrong bed",
        stated: None,
        node_origin: ORIGIN,
        addendum_to: None,
        also_vouches: &[],
    };
    let discard = match discard_draft(&mut c, NodeKey::Full(&w.node_sk), &input, &w.author())
        .await
        .unwrap()
        .unwrap()
    {
        DiscardOutcome::Recorded(done) => done.event_id,
        other => panic!("the discard is recorded: {other:?}"),
    };
    refused(
        mv_set(&mut c, &w, w.a, w.b, &[discard]).await,
        "records a discarded draft, which is not part of any note",
    );
}

#[tokio::test]
async fn an_unregistered_destination_is_refused() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let (root, _, _) = compound(&mut c, &w, w.a).await;
    let nobody = Uuid::now_v7();
    refused(
        mv(&mut c, &w, root, nobody).await,
        &format!("chart {nobody} is not registered on this node"),
    );
}

/// The event states what it needs (ADR-0119: at most one countersignature, so `needs` 2 is not a
/// value, refused by the structural floor at both doors). Identity theft always needs one:
/// stating 0 is refused naming it, and stating 1 is admitted and waits.
#[tokio::test]
async fn a_move_states_what_it_needs_and_two_is_not_a_value() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let (root, _vouch, _addendum) = compound(&mut c, &w, w.a).await;
    refused(
        mv_stating(&c, &w, root, w.a, w.b, 2, Basis::Misfiled).await,
        "needs must be 0 or 1",
    );
    refused(
        mv_stating(&c, &w, root, w.a, w.b, 0, Basis::IdentityTheft).await,
        &needs_one("the basis is identity theft"),
    );
    let id = mv_stating(&c, &w, root, w.a, w.b, 1, Basis::IdentityTheft)
        .await
        .expect("stating needs 1 is admitted");
    assert_pending(&c, id, w.b).await;
}
