//! The local door's rules for a reattribution (slice 2, `needs` = 0; db/091 section 5; ADR-0118
//! decisions 1 and 9). One test per refusal, each naming what the clinician must hear. A
//! condition that would make the move need countersignatures is refused with that reason, never
//! downgraded, because countersigning is slice 3.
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
use uuid::Uuid;

/// The floor's refusal must contain `want`.
fn refused(got: Result<impl std::fmt::Debug, String>, want: &str) {
    match got {
        Ok(v) => panic!("admitted ({v:?}); wanted a refusal containing {want:?}"),
        Err(e) => assert!(e.contains(want), "refusal {e:?} does not say {want:?}"),
    }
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
        &format!("leaves out event {vouch}, which belongs to note {root}"),
    );
}

#[tokio::test]
async fn an_addendum_without_its_note_is_refused() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let (_root, _vouch, addendum) = compound(&mut c, &w, w.a).await;
    refused(
        mv_set(&mut c, &w, w.a, w.b, &[addendum]).await,
        "exactly one part that is not an addendum, found 0",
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
        &format!("event {others_addendum} is not part of note {root}"),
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
        mv(&mut c, &w, root, w.b).await,
        &format!("event {zeds} was not signed or vouched for by the mover, so the move needs a countersignature"),
    );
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
    let mut fresh = db::connect(&base).await.unwrap();
    let got = mv(&mut fresh, &w, root, w.b).await;
    db::force_schema_replay(&c).await.unwrap();
    drop(db::connect_and_load_schema(&base).await.unwrap());
    refused(got, "hours ago, so the move needs a countersignature");
}

#[tokio::test]
async fn crossing_the_synthetic_line_is_refused() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let training = register_synthetic(&c, &w).await;
    let (root, _, _) = compound(&mut c, &w, w.a).await;
    refused(
        mv(&mut c, &w, root, training).await,
        "crosses the line between a training chart and a real one",
    );
}

#[tokio::test]
async fn an_open_dispute_on_the_destination_is_refused() {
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
        mv(&mut c, &w, root, w.b).await,
        "a dispute is open on one of the charts",
    );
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
        "only a note can be moved in this build",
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

/// The event states what it needs; this build takes no countersignature, so `needs` 1 is refused
/// even where the move would qualify for 0, identity theft always needs one, and `needs` 2 is not a
/// value at all (ADR-0119: the two-person rule).
#[tokio::test]
async fn a_move_stating_countersignatures_or_identity_theft_is_refused() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let (root, vouch, addendum) = compound(&mut c, &w, w.a).await;
    let ids: Vec<String> = [root, vouch, addendum]
        .iter()
        .map(Uuid::to_string)
        .collect();
    let submit = |needs: u64, basis: Basis, hlc: cairn_event::Hlc| {
        let mut m = note_move(root, w.b);
        m.basis = basis;
        let mut body =
            reattribution_body(Uuid::now_v7(), w.a, &m, &ids, &w.human_kid, hlc).unwrap();
        body.payload["needs"] = needs.into();
        let signed = sign(&body, &w.human_sk).unwrap();
        let token = sign_attestation(
            &event_address(&signed.signed_bytes),
            &w.human_kid,
            "attested",
            &w.human_sk,
        )
        .unwrap();
        (signed.signed_bytes, token)
    };
    let vk = w.human_sk.verifying_key().to_bytes().to_vec();
    for (needs, basis, want) in [
        (
            1,
            Basis::Misfiled,
            "a move that waits for countersignatures is not built yet (needs 1)",
        ),
        // ADR-0119: at most one countersignature; 2 is refused by the structural floor (both doors).
        (2, Basis::Misfiled, "needs must be 0 or 1"),
        (
            0,
            Basis::IdentityTheft,
            "a move for identity theft needs a countersignature",
        ),
    ] {
        let hlc = db::next_hlc(&c, ORIGIN).await.unwrap();
        let (bytes, token) = submit(needs, basis, hlc);
        let got = c
            .execute("SELECT submit_event($1,$2,$3)", &[&bytes, &token, &vk])
            .await
            .map_err(|e| common::db_msg(&e));
        refused(got, want);
    }
}
