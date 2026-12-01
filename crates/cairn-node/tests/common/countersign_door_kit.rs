//! The fixture shared by this node's own reattribution-countersign door suites (#1219;
//! ADR-0118/0119; db/094, db/091 section 5): `reattribution_countersign_tier.rs` (the tier and the
//! move door) and `reattribution_countersign_door.rs` (the follow-up door). Moved verbatim out of
//! the one suite they were, plus `pub`.
//!
//! The moves and follow-ups here are signed the way the node signs them and submitted through
//! the STRICT door (`submit_event`); the peer's path is `reattribution_countersign_apply.rs`'s.
//!
//! Include it with `#[macro_use] #[path = "common/countersign_door_kit.rs"] mod
//! countersign_door_kit;`, AFTER `mod common;` and the `countersign_kit`, `note_vouch_kit` and
//! `reattribution_kit` modules, and with `cairn_node::db` in scope (its `db_test!` names
//! `common` and `db` at the call site). Kept out of `common/mod.rs` so its helpers do not join
//! `identity_scaffolding_shared.rs`'s derived list (the reattribution_kit precedent).
#![allow(dead_code)] // each including suite uses a different subset

use crate::common::{db_msg, submit_signed, EventSpec};
use crate::countersign_kit::*;
use crate::note_vouch_kit::{member, Member, ORIGIN};
use crate::reattribution_kit::note_move;
use cairn_event::identity::{dispute_assertion_body, render_dispute_twin, DisputeAssertion};
use cairn_event::reattribution::Basis;
use cairn_event::reattribution_followup::FollowUp;
use cairn_event::SigningKey;
use cairn_node::db;
use cairn_node::reattribution::reattribution_body;
use tokio_postgres::Client;
use uuid::Uuid;

/// A `#[tokio::test]` on a fresh, schema-loaded connection `$c`, gated on `$CAIRN_TEST_PG` and
/// serialized via `db::test_serial_guard`.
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

// ---------------------------------------------------------------------------------------------
// Fixture
// ---------------------------------------------------------------------------------------------

/// Submit `e` through this node's own (strict) door.
pub async fn submit(c: &Client, e: &Wire) -> Result<(), String> {
    c.execute(
        "SELECT submit_event($1, $2, $3)",
        &[&e.signed, &e.token, &e.vk],
    )
    .await
    .map(drop)
    .map_err(|e| db_msg(&e))
}

/// [`submit`], which must be admitted.
pub async fn ok(c: &Client, e: &Wire, what: &str) {
    submit(c, e)
        .await
        .unwrap_or_else(|err| panic!("{what} was refused: {err}"));
}

/// The door's refusal must contain `want`.
pub fn refused(got: Result<(), String>, want: &str) {
    match got {
        Ok(()) => panic!("admitted; wanted a refusal containing {want:?}"),
        Err(e) => assert!(e.contains(want), "refusal {e:?} does not say {want:?}"),
    }
}

/// A vault member holding the countersigner right, granted through the owner's console door.
pub async fn holder(c: &Client, staff: &'static str, role: &str) -> Member {
    let m = member(c, staff, "Dr Holder", role).await;
    c.execute(
        "SELECT cairn_countersigner_console_set($1, true)",
        &[&staff],
    )
    .await
    .unwrap_or_else(|e| panic!("granting {staff}: {}", db_msg(&e)));
    m
}

/// The case's whole note moved from `from` to `to`, signed by `sk`/`kid`, stating `needs`.
#[allow(clippy::too_many_arguments)]
pub async fn move_as(
    c: &Client,
    k: &Case,
    from: Uuid,
    to: Uuid,
    needs: u8,
    basis: Basis,
    sk: &SigningKey,
    kid: &str,
) -> Wire {
    move_of(c, k.root, &k.set, from, to, needs, basis, sk, kid).await
}

/// The note `root`, whose whole statement is `set`, moved from `from` to `to`, signed by
/// `sk`/`kid`, stating `needs`.
#[allow(clippy::too_many_arguments)]
pub async fn move_of(
    c: &Client,
    root: Uuid,
    set: &[Uuid],
    from: Uuid,
    to: Uuid,
    needs: u8,
    basis: Basis,
    sk: &SigningKey,
    kid: &str,
) -> Wire {
    let events: Vec<String> = set.iter().map(Uuid::to_string).collect();
    let mut m = note_move(root, to);
    m.basis = basis;
    let hlc = db::next_hlc(c, ORIGIN).await.unwrap();
    let mut body = reattribution_body(Uuid::now_v7(), from, &m, &events, 0, kid, hlc).unwrap();
    body.payload["needs"] = needs.into();
    wire(&body, sk, kid)
}

/// The mover's move of exactly `set` (any statement) from `from` to `to`, stating `needs`, built
/// for the strict door.
pub async fn stating(c: &Client, k: &Case, from: Uuid, to: Uuid, set: &[Uuid], needs: u8) -> Wire {
    let w = &k.w;
    move_of(
        c,
        set[0],
        set,
        from,
        to,
        needs,
        Basis::Misfiled,
        &w.human_sk,
        &w.human_kid,
    )
    .await
}

/// The note's author moves it from A to B, stating `needs` (the rules compute 0 for them).
pub async fn by_mover(c: &Client, k: &Case, needs: u8) -> Wire {
    move_as(
        c,
        k,
        k.w.a,
        k.w.b,
        needs,
        Basis::Misfiled,
        &k.w.human_sk,
        &k.w.human_kid,
    )
    .await
}

/// A follow-up of `kind` to `m`, naming it correctly, filed under A, signed by `sk`/`kid`.
pub async fn follow(
    c: &Client,
    kind: FollowUp,
    m: &Wire,
    k: &Case,
    sk: &SigningKey,
    kid: &str,
) -> Wire {
    followup_as(c, kind, m, &m.address, k.w.a, sk, kid).await
}

/// `member`'s follow-up of `kind` to `m`.
pub async fn by(c: &Client, kind: FollowUp, m: &Wire, k: &Case, who: &Member) -> Wire {
    follow(c, kind, m, k, &who.sk, &who.kid).await
}

/// The mover's own follow-up of `kind` to `m`.
pub async fn by_the_mover(c: &Client, kind: FollowUp, m: &Wire, k: &Case) -> Wire {
    follow(c, kind, m, k, &k.w.human_sk, &k.w.human_kid).await
}

/// `m` was admitted and waits: it holds no overlay row, and the note still reads under A.
pub async fn assert_pending(c: &Client, k: &Case, m: &Wire) {
    assert_eq!(
        overlay_rows(c, m.id).await,
        0,
        "a pending move moved something"
    );
    assert_eq!(listed(c, k.w.a).await, k.parts, "the note left A");
    assert!(listed(c, k.w.b).await.is_empty(), "B lists the note");
}

/// What `cairn_reattribution_needs` says of moving the case's note from `from` to `to` as the
/// mover on `basis`.
pub async fn needs_of(
    c: &Client,
    k: &Case,
    from: Uuid,
    to: Uuid,
    basis: &str,
) -> serde_json::Value {
    needs_of_set(c, k, from, to, basis, &k.set).await
}

/// [`needs_of`] for moving exactly `set` (any statement, not the case's note).
pub async fn needs_of_set(
    c: &Client,
    k: &Case,
    from: Uuid,
    to: Uuid,
    basis: &str,
    set: &[Uuid],
) -> serde_json::Value {
    let ids: Vec<String> = set.iter().map(Uuid::to_string).collect();
    c.query_one(
        "SELECT cairn_reattribution_needs( \
             jsonb_build_object('signer_key_id', $1::text, 'payload', \
                                jsonb_build_object('basis', $2::text)), \
             $3::text::uuid, $4::text::uuid, $5::text[]::uuid[])::text",
        &[
            &k.w.human_kid,
            &basis,
            &from.to_string(),
            &to.to_string(),
            &ids,
        ],
    )
    .await
    .map(|r| serde_json::from_str(r.get(0)).unwrap())
    .unwrap_or_else(|e| panic!("cairn_reattribution_needs: {}", db_msg(&e)))
}

/// Open a dispute on `chart` (signed by the node, as an identity flag is).
pub async fn dispute(c: &Client, k: &Case, chart: Uuid) {
    let (d, s) = (Uuid::now_v7().to_string(), chart.to_string());
    let a = DisputeAssertion {
        dispute_id: &d,
        subject: &s,
        reason: "patient states never attended",
    };
    submit_signed(
        c,
        &k.w.node_sk,
        &k.w.node_kid,
        EventSpec {
            patient: chart,
            event_type: "identity.dispute.asserted",
            schema_version: "identity.dispute.asserted/1",
            payload: dispute_assertion_body(&a),
            plaintext_twin: Some(render_dispute_twin(&a)),
            wall: 1,
        },
    )
    .await
    .unwrap();
}

/// The actor `kid` was enrolled as.
pub async fn actor_of(c: &Client, kid: &str) -> Vec<u8> {
    c.query_one(
        "SELECT actor_id FROM actor_event WHERE signing_key_id = $1 AND op = 'enroll'",
        &[&kid],
    )
    .await
    .unwrap()
    .get(0)
}
