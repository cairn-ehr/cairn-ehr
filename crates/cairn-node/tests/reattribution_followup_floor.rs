//! The structural floor of a move's follow-ups, `identity.reattribute-countersign.asserted` and
//! `identity.reattribute-withdraw.asserted` (db/093 section 2; #1219, ADR-0119): what both doors
//! refuse, and the strict door's refusal of a follow-up until this node's own door is built.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

mod common;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;

use cairn_event::reattribution_followup::{FollowUp, ReattributionFollowUp};
use cairn_node::db;
use common::db_msg;
use countersign_kit::*;
use uuid::Uuid;

macro_rules! db_test {
    ($name:ident, |$c:ident| $body:block) => {
        #[tokio::test]
        async fn $name() {
            let Some(base) = common::cs() else {
                eprintln!("skipped: set CAIRN_TEST_PG");
                return;
            };
            let _guard = db::test_serial_guard(&base).await.unwrap();
            #[allow(unused_mut)]
            let mut $c = db::connect_and_load_schema(&base).await.unwrap();
            $body
        }
    };
}

// This node cannot take a follow-up yet (its door, with its locks and who-may-sign checks, is
// a later task), so the strict door refuses both kinds by name rather than admit one unchecked.
db_test!(
    this_nodes_own_door_refuses_a_follow_up_until_its_door_is_built,
    |c| {
        let k = case(&mut c).await;
        let m = peer_move(&c, &k, k.w.a, k.w.b, 1).await;
        admit(&c, &m).await;
        let id = m.id.to_string();
        for (kind, want) in [
            (
                FollowUp::Countersign,
                "taking a countersignature on this node is not built yet",
            ),
            (
                FollowUp::Withdraw,
                "withdrawing a move on this node is not built yet",
            ),
        ] {
            let f = ReattributionFollowUp {
                kind,
                reattribution: &id,
                reattribution_address: &m.address,
            };
            let e = wire(
                &followup_body(&c, &f, k.w.a, &k.cs_kid).await,
                &k.cs_sk,
                &k.cs_kid,
            );
            let err = c
                .execute(
                    "SELECT submit_event($1, $2, $3)",
                    &[&e.signed, &e.token, &e.vk],
                )
                .await
                .expect_err("the strict door took a follow-up");
            assert!(db_msg(&err).contains(want), "{kind:?}: {}", db_msg(&err));
        }
    }
);

// A peer's malformed follow-up is a legible refusal (P0001, which the puller skips past), never
// a cast error (class 22, which would freeze the pull from that peer).
db_test!(a_peers_malformed_follow_up_is_refused_legibly, |c| {
    let k = case(&mut c).await;
    let m = peer_move(&c, &k, k.w.a, k.w.b, 1).await;
    let id = m.id.to_string();
    let f = ReattributionFollowUp {
        kind: FollowUp::Countersign,
        reattribution: &id,
        reattribution_address: &m.address,
    };
    let base = followup_body(&c, &f, k.w.a, &k.cs_kid).await;
    let set = |key: &str, v: serde_json::Value| {
        let mut b = base.clone();
        b.event_id = Uuid::now_v7().to_string();
        b.payload[key] = v;
        b
    };
    // Two contributors carrying responsibility (db/005's #195 binding already refuses one held
    // for anyone but the attester, so this is the shape that reaches the follow-up's own rule).
    let mut two_bearers = set("reattribution", id.clone().into());
    let bearer = two_bearers.contributors[0].clone();
    two_bearers.contributors = serde_json::json!([bearer.clone(), bearer]);
    for (body, want) in [
        (
            set("reattribution", "not-a-uuid".into()),
            "reattribution is not a valid UUID",
        ),
        (
            set("reattribution", id.to_uppercase().into()),
            "lowercase hyphenated uuid",
        ),
        (
            set("reattribution_address", m.address.to_uppercase().into()),
            "content address in lowercase hex",
        ),
        (
            set("reattribution_address", m.address[4..].into()),
            "content address in lowercase hex",
        ),
        (
            two_bearers,
            "exactly one contributor must carry responsibility",
        ),
    ] {
        let e = wire(&body, &k.cs_sk, &k.cs_kid);
        let err = c
            .execute(
                "SELECT apply_remote_event($1, $2, $3, NULL)",
                &[&e.signed, &e.token, &e.vk],
            )
            .await
            .expect_err("a malformed follow-up was admitted");
        let code = err.as_db_error().map(|d| d.code().code().to_string());
        assert!(
            db_msg(&err).contains(want),
            "wanted {want:?}: {}",
            db_msg(&err)
        );
        assert_eq!(code.as_deref(), Some("P0001"), "{}", db_msg(&err));
    }
});
