//! Two medication readers that judged by the chart an event was SIGNED under now judge by the
//! chart it is on (#1219; ADR-0118; slice 4b, Task 4):
//!
//! - the sign-off (`medication_thread_attestation.stale`, db/034): a sign-off that moved with its
//!   line was given while its signer looked at another patient's chart, so on the new chart it is
//!   out of date until someone signs there; moved back, it counts again;
//! - the count of a chart's sealed medication events this node cannot open
//!   (`cairn_patient_sealed_medication_without_custody`, db/048): an unreadable event a peer moved
//!   is counted on the chart it is on now, so the operator report says the list there is
//!   incomplete.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG` (a skipped run prints `skipped:`), serialized via
//! `db::test_serial_guard`.

#[path = "common/allergy_line_kit.rs"]
mod allergy_line_kit;
mod common;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/given_kit.rs"]
mod given_kit;
#[path = "common/med_restore_kit.rs"]
mod med_restore_kit;
#[path = "common/medication_kit.rs"]
mod medication_kit;
#[path = "common/medication_line_kit.rs"]
mod medication_line_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;
#[allow(unused_macros)] // this suite builds its own world, not set_aside_kit's `rig!`
#[macro_use]
#[path = "common/set_aside_kit.rs"]
mod set_aside_kit;
#[macro_use]
#[path = "common/countersign_door_kit.rs"]
mod countersign_door_kit;

use allergy_line_kit::statement_of;
use cairn_node::db;
use cairn_node::medication::{attest_medication_thread, AttestParams};
use countersign_kit::{admit, case, peer_move_of};
use medication_line_kit::line;
use reattribution_kit::{mv_set, world, World};
use tokio_postgres::Client;
use uuid::Uuid;

const ORIGIN: &str = "test-node";

/// The standing sign-off of `thread` reads stale (the window's own view, db/034).
async fn stale(c: &Client, thread: Uuid) -> bool {
    c.query_one(
        "SELECT stale FROM medication_thread_attestation WHERE medication_id = $1::text::uuid",
        &[&thread.to_string()],
    )
    .await
    .unwrap_or_else(|e| panic!("the sign-off of {thread}: {}", common::db_msg(&e)))
    .get(0)
}

/// The world's human signs `thread` off on `chart`, as the list's "sign" gesture does.
async fn sign_off(c: &mut Client, w: &World, chart: Uuid, thread: Uuid) {
    let attest = AttestParams {
        human_sk: &w.human_sk,
        human_kid: &w.human_kid,
        basis: None,
        note: None,
    };
    attest_medication_thread(c, &w.node_sk, ORIGIN, &attest, chart, thread)
        .await
        .expect("the sign-off is signed");
}

db_test!(a_sign_off_given_on_another_chart_is_stale, |c| {
    let w = world(&c).await;
    let l = line(&mut c, &w, w.a).await;
    assert!(!stale(&c, l.thread).await, "signed off where it was given");
    mv_set(&mut c, &w, w.a, w.b, &l.all())
        .await
        .expect("the line moves");
    assert!(
        stale(&c, l.thread).await,
        "a sign-off given on A does not sign the line on B"
    );
    sign_off(&mut c, &w, w.b, l.thread).await;
    assert!(!stale(&c, l.thread).await, "signed again on B");
    // The set to move back holds the new sign-off too (it is part of the line on B now).
    let back = statement_of(&c, l.statement).await;
    assert_eq!(
        back.len(),
        l.all().len() + 1,
        "the line on B, with B's sign-off"
    );
    mv_set(&mut c, &w, w.b, w.a, &back)
        .await
        .unwrap_or_else(|e| panic!("the line moves back: {e}"));
    assert!(
        stale(&c, l.thread).await,
        "the newest sign-off was given on B, so it does not sign the line on A"
    );

    // A second line, never signed again: moved back, its own sign-off counts again.
    let m = line(&mut c, &w, w.a).await;
    mv_set(&mut c, &w, w.a, w.b, &m.all())
        .await
        .expect("the second line moves");
    assert!(stale(&c, m.thread).await, "stale on B");
    mv_set(&mut c, &w, w.b, w.a, &m.all())
        .await
        .unwrap_or_else(|e| panic!("the second line moves back: {e}"));
    assert!(
        !stale(&c, m.thread).await,
        "back where it was given: signed"
    );
});

db_test!(
    a_moved_sealed_event_without_custody_is_counted_where_it_is,
    |c| {
        let k = case(&mut c).await;
        let w = &k.w;
        let l = line(&mut c, w, w.a).await;
        admit(&c, &peer_move_of(&c, &k, w.a, w.b, 0, &l.all()).await).await;
        // This node "cannot open" the dose change: no clear shadow (born sealed, no custody).
        c.execute(
            "DELETE FROM event_clear WHERE event_id = $1::text::uuid",
            &[&l.dose_change.to_string()],
        )
        .await
        .unwrap();
        // Its own statement, never batched with anything (SET; BEGIN in one batch is a trap).
        c.batch_execute("SET ROLE cairn_agent").await.unwrap();
        let role: String = c
            .query_one("SELECT current_user::text", &[])
            .await
            .unwrap()
            .get(0);
        let count = "SELECT cairn_patient_sealed_medication_without_custody($1::text::uuid)";
        let on_b = c.query_one(count, &[&w.b.to_string()]).await;
        let on_a = c.query_one(count, &[&w.a.to_string()]).await;
        c.batch_execute("RESET ROLE").await.unwrap();
        assert_eq!(role, "cairn_agent");
        let on_b: i64 = on_b
            .unwrap_or_else(|e| panic!("B's count as cairn_agent: {}", common::db_msg(&e)))
            .get(0);
        let on_a: i64 = on_a
            .unwrap_or_else(|e| panic!("A's count as cairn_agent: {}", common::db_msg(&e)))
            .get(0);
        assert_eq!(on_b, 1, "counted on the chart it is on now");
        assert_eq!(on_a, 0, "not on the chart it left");
    }
);
