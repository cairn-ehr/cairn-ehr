//! This node's own doors for a reattribution's countersignature (#1219; ADR-0118/0119; db/094,
//! db/091 section 5): the tier (`cairn_reattribution_needs`), the move door's one-pending-per-note
//! refusal, and the local door for a countersign or a withdraw. One test per refusal, each
//! naming what the clinician must hear, plus the design's review focuses (each named so).
//!
//! The moves and follow-ups here are signed the way the node signs them and submitted through
//! the STRICT door (`submit_event`); the peer's path is `reattribution_countersign_apply.rs`'s.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

mod common;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;

use cairn_event::identity::{dispute_assertion_body, render_dispute_twin, DisputeAssertion};
use cairn_event::reattribution::Basis;
use cairn_event::reattribution_followup::FollowUp;
use cairn_event::SigningKey;
use cairn_node::db;
use cairn_node::reattribution::reattribution_body;
use common::{db_msg, submit_registration, submit_signed, EventSpec};
use countersign_kit::*;
use note_vouch_kit::{member, Member, ORIGIN};
use reattribution_kit::{note_move, register_synthetic, signed};
use tokio_postgres::Client;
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

// ---------------------------------------------------------------------------------------------
// Fixture
// ---------------------------------------------------------------------------------------------

/// Submit `e` through this node's own (strict) door.
async fn submit(c: &Client, e: &Wire) -> Result<(), String> {
    c.execute(
        "SELECT submit_event($1, $2, $3)",
        &[&e.signed, &e.token, &e.vk],
    )
    .await
    .map(drop)
    .map_err(|e| db_msg(&e))
}

/// [`submit`], which must be admitted.
async fn ok(c: &Client, e: &Wire, what: &str) {
    submit(c, e)
        .await
        .unwrap_or_else(|err| panic!("{what} was refused: {err}"));
}

/// The door's refusal must contain `want`.
fn refused(got: Result<(), String>, want: &str) {
    match got {
        Ok(()) => panic!("admitted; wanted a refusal containing {want:?}"),
        Err(e) => assert!(e.contains(want), "refusal {e:?} does not say {want:?}"),
    }
}

/// A vault member holding the countersigner right, granted through the owner's console door.
async fn holder(c: &Client, staff: &'static str, role: &str) -> Member {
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
async fn move_as(
    c: &Client,
    k: &Case,
    from: Uuid,
    to: Uuid,
    needs: u8,
    basis: Basis,
    sk: &SigningKey,
    kid: &str,
) -> Wire {
    let events: Vec<String> = k.set.iter().map(Uuid::to_string).collect();
    let mut m = note_move(k.root, to);
    m.basis = basis;
    let hlc = db::next_hlc(c, ORIGIN).await.unwrap();
    let mut body = reattribution_body(Uuid::now_v7(), from, &m, &events, 0, kid, hlc).unwrap();
    body.payload["needs"] = needs.into();
    wire(&body, sk, kid)
}

/// The note's author moves it from A to B, stating `needs` (the rules compute 0 for them).
async fn by_mover(c: &Client, k: &Case, needs: u8) -> Wire {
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
async fn follow(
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
async fn by(c: &Client, kind: FollowUp, m: &Wire, k: &Case, who: &Member) -> Wire {
    follow(c, kind, m, k, &who.sk, &who.kid).await
}

/// The mover's own follow-up of `kind` to `m`.
async fn by_the_mover(c: &Client, kind: FollowUp, m: &Wire, k: &Case) -> Wire {
    follow(c, kind, m, k, &k.w.human_sk, &k.w.human_kid).await
}

/// `m` was admitted and waits: it holds no overlay row, and the note still reads under A.
async fn assert_pending(c: &Client, k: &Case, m: &Wire) {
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
async fn needs_of(c: &Client, k: &Case, from: Uuid, to: Uuid, basis: &str) -> serde_json::Value {
    let ids: Vec<String> = k.set.iter().map(Uuid::to_string).collect();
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
async fn dispute(c: &Client, k: &Case, chart: Uuid) {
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
async fn actor_of(c: &Client, kid: &str) -> Vec<u8> {
    c.query_one(
        "SELECT actor_id FROM actor_event WHERE signing_key_id = $1 AND op = 'enroll'",
        &[&kid],
    )
    .await
    .unwrap()
    .get(0)
}

// ---------------------------------------------------------------------------------------------
// The tier and the move door
// ---------------------------------------------------------------------------------------------

// Review focus 5: a mover may ask for a countersignature the rules would not demand. The move
// waits, moving nothing, and the mover can take it back.
db_test!(
    stating_one_when_zero_is_computed_is_pending_and_the_mover_can_withdraw_it,
    |c| {
        let k = case(&mut c).await;
        let before = settle(&c).await;
        assert_eq!(
            needs_of(&c, &k, k.w.a, k.w.b, "misfiled").await,
            serde_json::json!({"needs": 0, "tier3": false, "reasons": []})
        );
        let m = by_mover(&c, &k, 1).await;
        ok(&c, &m, "a move stating 1 where 0 is computed").await;
        assert_pending(&c, &k, &m).await;
        assert_same(&snapshot(&c).await, &before, "pending");
        ok(
            &c,
            &by_the_mover(&c, FollowUp::Withdraw, &m, &k).await,
            "the mover's withdraw",
        )
        .await;
        assert_eq!(withdrawal_rows(&c, m.id).await, 1);
        assert_same(&snapshot(&c).await, &before, "withdrawn");
        // Nothing waits any more: a move of the note is taken again.
        ok(&c, &by_mover(&c, &k, 0).await, "a fresh move").await;
        assert_eq!(listed(&c, k.w.b).await, k.parts);
    }
);

db_test!(each_tier_three_condition_sets_tier3, |c| {
    let k = case(&mut c).await;
    let training = register_synthetic(&c, &k.w).await;
    let n = needs_of(&c, &k, k.w.a, training, "misfiled").await;
    assert_eq!(
        n,
        serde_json::json!({"needs": 1, "tier3": true,
            "reasons": ["the move crosses the line between a training chart and a real one"]})
    );
    let n = needs_of(&c, &k, k.w.a, k.w.b, "identity-theft").await;
    assert_eq!(
        n,
        serde_json::json!({"needs": 1, "tier3": true, "reasons": ["the basis is identity theft"]})
    );
    dispute(&c, &k, k.w.b).await;
    let n = needs_of(&c, &k, k.w.a, k.w.b, "misfiled").await;
    assert_eq!(
        n,
        serde_json::json!({"needs": 1, "tier3": true,
            "reasons": ["a dispute is open on one of the charts"]})
    );
    // The same test, asked on its own (the pending read asks it).
    let t: bool = c
        .query_one(
            "SELECT cairn_reattribution_tier3($1::text::uuid, $2::text::uuid, 'misfiled')",
            &[&k.w.a.to_string(), &k.w.b.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert!(t, "a dispute on B makes a move to B Tier 3");
});

// The window reads the tier before signing; the advisory-actor role reads neither (#1129).
db_test!(the_window_reads_the_tier_and_the_agent_cannot, |c| {
    let k = case(&mut c).await;
    let (a, b) = (k.w.a.to_string(), k.w.b.to_string());
    let ids: Vec<String> = k.set.iter().map(Uuid::to_string).collect();
    let call = "SELECT cairn_reattribution_needs( \
                    jsonb_build_object('signer_key_id', $1::text, 'payload', \
                                       jsonb_build_object('basis', 'misfiled')), \
                    $2::text::uuid, $3::text::uuid, $4::text[]::uuid[]) ->> 'needs', \
                cairn_reattribution_tier3($2::text::uuid, $3::text::uuid, 'misfiled')";
    c.batch_execute("SET ROLE cairn_window").await.unwrap();
    let got = c.query_one(call, &[&k.w.human_kid, &a, &b, &ids]).await;
    c.batch_execute("RESET ROLE").await.unwrap();
    let row = got.unwrap_or_else(|e| panic!("as cairn_window: {}", db_msg(&e)));
    assert_eq!(row.get::<_, String>(0), "0");
    assert!(!row.get::<_, bool>(1));
    c.batch_execute("SET ROLE cairn_agent").await.unwrap();
    let got = c.query_one(call, &[&k.w.human_kid, &a, &b, &ids]).await;
    c.batch_execute("RESET ROLE").await.unwrap();
    let err = got.expect_err("cairn_agent read the tier");
    assert!(
        db_msg(&err).contains("permission denied"),
        "{}",
        db_msg(&err)
    );
});

db_test!(
    a_second_pending_move_is_refused_and_accepted_after_withdraw,
    |c| {
        let k = case(&mut c).await;
        let c_chart = Uuid::now_v7();
        submit_registration(&c, &k.w.node_sk, &k.w.node_kid, c_chart, 0).await;
        let first = by_mover(&c, &k, 1).await;
        ok(&c, &first, "the first pending move").await;
        let want = format!(
            "is already in a move waiting for a countersignature (move {}); withdraw it first",
            first.id
        );
        let elsewhere = |needs| {
            move_as(
                &c,
                &k,
                k.w.a,
                c_chart,
                needs,
                Basis::Misfiled,
                &k.w.human_sk,
                &k.w.human_kid,
            )
        };
        let second = elsewhere(1).await;
        refused(submit(&c, &second).await, &want);
        // A move that would take effect at once is refused too: the note's move is waiting.
        refused(submit(&c, &elsewhere(0).await).await, &want);
        ok(
            &c,
            &by_the_mover(&c, FollowUp::Withdraw, &first, &k).await,
            "the withdraw",
        )
        .await;
        ok(&c, &second, "the second move, once the first is withdrawn").await;
        assert_pending(&c, &k, &second).await;
    }
);

// Review focus 2: moving a note back is a move like any other. Someone who signed none of it
// needs a countersignature, and once given the tables are as before the first move.
db_test!(
    a_reverse_move_by_another_needs_one_and_once_countersigned_restores_the_tables,
    |c| {
        let k = case(&mut c).await;
        let before = settle(&c).await;
        ok(&c, &by_mover(&c, &k, 0).await, "the first move").await;
        assert_eq!(listed(&c, k.w.b).await, k.parts);
        let zed = member(&c, "zed", "Dr Zed", "registrar").await;
        let back = |needs| {
            move_as(
                &c,
                &k,
                k.w.b,
                k.w.a,
                needs,
                Basis::WrongChart,
                &zed.sk,
                &zed.kid,
            )
        };
        refused(
            submit(&c, &back(0).await).await,
            &format!(
                "this move needs a countersignature (needs 1), but states needs 0: event {} was not signed or vouched for by the mover",
                k.set[0]
            ),
        );
        let m = back(1).await;
        ok(&c, &m, "the reverse move stating 1").await;
        assert_eq!(listed(&c, k.w.b).await, k.parts, "pending: still on B");
        let rita = holder(&c, "rita", "senior-clinician").await;
        let cs = followup_as(
            &c,
            FollowUp::Countersign,
            &m,
            &m.address,
            k.w.b,
            &rita.sk,
            &rita.kid,
        )
        .await;
        ok(&c, &cs, "the countersign").await;
        assert_eq!(listed(&c, k.w.a).await, k.parts);
        assert!(listed(&c, k.w.b).await.is_empty());
        assert_same(&snapshot(&c).await, &before, "moved back");
        assert_converged(&c, &k, "moved back").await;
    }
);

// ---------------------------------------------------------------------------------------------
// The follow-up door: what it takes
// ---------------------------------------------------------------------------------------------

// A countersign by a holder takes effect: the tables are those of a `needs` 0 move of the note.
db_test!(
    a_holders_countersign_moves_the_note_as_a_needs_zero_move_would,
    |c| {
        let k = case(&mut c).await;
        settle(&c).await;
        c.batch_execute("BEGIN").await.unwrap();
        ok(&c, &by_mover(&c, &k, 0).await, "a needs 0 move").await;
        let want = notes_of(&converged_state(&c).await);
        c.batch_execute("ROLLBACK").await.unwrap();
        let m = by_mover(&c, &k, 1).await;
        ok(&c, &m, "the pending move").await;
        let rita = holder(&c, "rita", "senior-clinician").await;
        ok(
            &c,
            &by(&c, FollowUp::Countersign, &m, &k, &rita).await,
            "the countersign",
        )
        .await;
        assert_eq!(countersign_rows(&c, m.id).await, 1);
        assert_eq!(listed(&c, k.w.b).await, k.parts);
        assert_same(
            &notes_of(&converged_state(&c).await),
            &want,
            "countersigned",
        );
        assert_converged(&c, &k, "countersigned").await;
    }
);

db_test!(a_holder_declines_by_withdrawing, |c| {
    let k = case(&mut c).await;
    let m = by_mover(&c, &k, 1).await;
    ok(&c, &m, "the pending move").await;
    let rita = holder(&c, "rita", "senior-clinician").await;
    ok(
        &c,
        &by(&c, FollowUp::Withdraw, &m, &k, &rita).await,
        "the holder's withdraw",
    )
    .await;
    assert_eq!(withdrawal_rows(&c, m.id).await, 1);
    assert_pending(&c, &k, &m).await;
    refused(
        submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &rita).await).await,
        &format!(
            "reattribution countersign: move {} has already been withdrawn",
            m.id
        ),
    );
});

// ---------------------------------------------------------------------------------------------
// The follow-up door: each refusal
// ---------------------------------------------------------------------------------------------

db_test!(a_follow_up_naming_a_move_not_held_is_refused, |c| {
    let k = case(&mut c).await;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let never = by_mover(&c, &k, 1).await; // signed, never submitted
    for (kind, label) in [
        (FollowUp::Countersign, "reattribution countersign"),
        (FollowUp::Withdraw, "reattribution withdraw"),
    ] {
        refused(
            submit(&c, &by(&c, kind, &never, &k, &rita).await).await,
            &format!("{label}: move {} is not held on this node", never.id),
        );
    }
});

db_test!(a_follow_up_naming_another_address_is_refused, |c| {
    let k = case(&mut c).await;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let m = by_mover(&c, &k, 1).await;
    ok(&c, &m, "the pending move").await;
    let other = by_mover(&c, &k, 1).await; // another version's address
    for (kind, label) in [
        (FollowUp::Countersign, "reattribution countersign"),
        (FollowUp::Withdraw, "reattribution withdraw"),
    ] {
        let f = followup_as(&c, kind, &m, &other.address, k.w.a, &rita.sk, &rita.kid).await;
        refused(
            submit(&c, &f).await,
            &format!("{label}: the address does not match move {}", m.id),
        );
    }
});

db_test!(a_follow_up_filed_under_another_chart_is_refused, |c| {
    let k = case(&mut c).await;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let m = by_mover(&c, &k, 1).await;
    ok(&c, &m, "the pending move").await;
    let f = followup_as(
        &c,
        FollowUp::Countersign,
        &m,
        &m.address,
        k.w.b,
        &rita.sk,
        &rita.kid,
    )
    .await;
    refused(
        submit(&c, &f).await,
        &format!(
            "it must be filed under chart {}, where move {} is filed",
            k.w.a, m.id
        ),
    );
});

// db/093's structural floor runs before the local door: the signer is the one contributor
// carrying responsibility.
db_test!(
    a_follow_up_with_two_responsibility_bearers_is_refused,
    |c| {
        let k = case(&mut c).await;
        let rita = holder(&c, "rita", "senior-clinician").await;
        let m = by_mover(&c, &k, 1).await;
        ok(&c, &m, "the pending move").await;
        let id = m.id.to_string();
        let f = cairn_event::reattribution_followup::ReattributionFollowUp {
            kind: FollowUp::Countersign,
            reattribution: &id,
            reattribution_address: &m.address,
        };
        let mut body = followup_body(&c, &f, k.w.a, &rita.kid).await;
        let bearer = body.contributors[0].clone();
        body.contributors = serde_json::json!([bearer.clone(), bearer]);
        refused(
            submit(&c, &wire(&body, &rita.sk, &rita.kid)).await,
            "exactly one contributor must carry responsibility",
        );
    }
);

db_test!(a_needs_zero_move_takes_no_follow_up, |c| {
    let k = case(&mut c).await;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let m = by_mover(&c, &k, 0).await;
    ok(&c, &m, "the needs 0 move").await;
    refused(
        submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &rita).await).await,
        &format!(
            "reattribution countersign: move {} does not wait for a countersignature (needs 0)",
            m.id
        ),
    );
    refused(
        submit(&c, &by_the_mover(&c, FollowUp::Withdraw, &m, &k).await).await,
        "a move in effect is reversed by another move, never withdrawn",
    );
});

db_test!(an_already_countersigned_move_takes_no_follow_up, |c| {
    let k = case(&mut c).await;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let sam = holder(&c, "sam", "senior-clinician").await;
    let m = by_mover(&c, &k, 1).await;
    ok(&c, &m, "the pending move").await;
    ok(
        &c,
        &by(&c, FollowUp::Countersign, &m, &k, &rita).await,
        "the countersign",
    )
    .await;
    refused(
        submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &sam).await).await,
        &format!(
            "reattribution countersign: move {} has already been countersigned",
            m.id
        ),
    );
    refused(
        submit(&c, &by_the_mover(&c, FollowUp::Withdraw, &m, &k).await).await,
        &format!(
            "reattribution withdraw: move {} has already been countersigned",
            m.id
        ),
    );
});

db_test!(an_already_withdrawn_move_takes_no_follow_up, |c| {
    let k = case(&mut c).await;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let m = by_mover(&c, &k, 1).await;
    ok(&c, &m, "the pending move").await;
    ok(
        &c,
        &by_the_mover(&c, FollowUp::Withdraw, &m, &k).await,
        "the withdraw",
    )
    .await;
    refused(
        submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &rita).await).await,
        &format!(
            "reattribution countersign: move {} has already been withdrawn",
            m.id
        ),
    );
    refused(
        submit(&c, &by(&c, FollowUp::Withdraw, &m, &k, &rita).await).await,
        &format!(
            "reattribution withdraw: move {} has already been withdrawn",
            m.id
        ),
    );
});

// A peer moved the note elsewhere while this move waited: it is stale. It can still be
// withdrawn, or it would wait for good and block every new move of the note.
db_test!(a_move_whose_note_moved_since_is_stale, |c| {
    let k = case(&mut c).await;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let c_chart = Uuid::now_v7();
    submit_registration(&c, &k.w.node_sk, &k.w.node_kid, c_chart, 0).await;
    let m = by_mover(&c, &k, 1).await;
    ok(&c, &m, "the pending move").await;
    admit(&c, &peer_move(&c, &k, k.w.a, c_chart, 0).await).await;
    assert_eq!(
        listed(&c, c_chart).await,
        k.parts,
        "the peer's move took the note to C"
    );
    refused(
        submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &rita).await).await,
        &format!(
            "reattribution countersign: move {} is stale: event {} now reads under chart {c_chart}, not {}",
            m.id, k.set[0], k.w.a
        ),
    );
    ok(
        &c,
        &by_the_mover(&c, FollowUp::Withdraw, &m, &k).await,
        "withdrawing a stale move",
    )
    .await;
});

// An addendum signed while the move waited would be left behind on A: the countersign is
// refused naming it. The addendum door stays open, and the move can be withdrawn.
db_test!(
    a_note_grown_since_the_move_is_refused_naming_the_new_part,
    |c| {
        let k = case(&mut c).await;
        let rita = holder(&c, "rita", "senior-clinician").await;
        let m = by_mover(&c, &k, 1).await;
        ok(&c, &m, "the pending move").await;
        let late = signed(&mut c, &k.w, k.w.a, Some(k.root)).await;
        refused(
        submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &rita).await).await,
        &format!(
            "reattribution countersign: note {} has grown since move {}: event {late} was added to it",
            k.root, m.id
        ),
    );
        ok(
            &c,
            &by_the_mover(&c, FollowUp::Withdraw, &m, &k).await,
            "withdrawing a grown move",
        )
        .await;
    }
);

// The mover is no longer good: their key repudiated (the impostor case), or their enrolment
// revoked. Each case in its own rolled-back transaction.
db_test!(a_repudiated_or_revoked_mover_cannot_be_countersigned, |c| {
    let k = case(&mut c).await;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let m = by_mover(&c, &k, 1).await;
    ok(&c, &m, "the pending move").await;
    let aid = actor_of(&c, &k.w.human_kid).await;
    let cs = by(&c, FollowUp::Countersign, &m, &k, &rita).await;
    let decline = by(&c, FollowUp::Withdraw, &m, &k, &rita).await;
    let want = "the mover's key has been repudiated or their enrolment revoked since move";
    // Repudiated: re-keyed first, as db/004 orders it. The impostor's move can still be declined
    // by a holder (Ruling R8): only a countersign is refused for a mover no longer good.
    c.batch_execute("BEGIN").await.unwrap();
    rotate(&c, &k.w.human_kid).await;
    c.execute(
        "SELECT cairn_actor_append($1, 'repudiate', $2, 'console', NULL)",
        &[&aid, &k.w.human_kid],
    )
    .await
    .unwrap();
    c.batch_execute("SAVEPOINT countersign").await.unwrap();
    let got = submit(&c, &cs).await;
    c.batch_execute("ROLLBACK TO SAVEPOINT countersign")
        .await
        .unwrap();
    let declined = submit(&c, &decline).await;
    c.batch_execute("ROLLBACK").await.unwrap();
    refused(got, want);
    declined.unwrap_or_else(|e| panic!("a holder's withdraw of an impostor's move: {e}"));
    // Revoked.
    c.batch_execute("BEGIN").await.unwrap();
    c.execute(
        "INSERT INTO actor_event (actor_id, op) VALUES ($1, 'revoke')",
        &[&aid],
    )
    .await
    .unwrap();
    let got = submit(&c, &cs).await;
    c.batch_execute("ROLLBACK").await.unwrap();
    refused(got, want);
    // Neither: the same countersign is taken.
    ok(&c, &cs, "the countersign of a good mover").await;
});

db_test!(the_mover_cannot_countersign_their_own_move, |c| {
    let k = case(&mut c).await;
    let m = by_mover(&c, &k, 1).await;
    ok(&c, &m, "the pending move").await;
    let want = "reattribution countersign: the mover cannot countersign their own move";
    refused(
        submit(&c, &by_the_mover(&c, FollowUp::Countersign, &m, &k).await).await,
        want,
    );
    // Nor with another key of theirs (the same actor, re-keyed).
    let (sk, kid) = rotate(&c, &k.w.human_kid).await;
    refused(
        submit(
            &c,
            &follow(&c, FollowUp::Countersign, &m, &k, &sk, &kid).await,
        )
        .await,
        want,
    );
});

// The countersigner's standing (db/092), quoted: not a member, a student, under supervision.
db_test!(
    a_countersigner_without_standing_is_refused_quoting_it,
    |c| {
        let k = case(&mut c).await;
        let m = by_mover(&c, &k, 1).await;
        ok(&c, &m, "the pending move").await;
        let cs = follow(&c, FollowUp::Countersign, &m, &k, &k.cs_sk, &k.cs_kid).await;
        refused(
            submit(&c, &cs).await,
            "reattribution countersign: the countersigner is not an enrolled member",
        );
        let stu = holder(&c, "stu", "student").await;
        refused(
            submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &stu).await).await,
            "reattribution countersign: the countersigner is a student",
        );
        let nurse = holder(&c, "anurse", "nurse").await;
        c.execute(
            "SELECT cairn_supervision_console_act('require-cosign', 'anurse', NULL)",
            &[],
        )
        .await
        .unwrap();
        refused(
        submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &nurse).await).await,
        "reattribution countersign: the countersigner is under supervision (their own notes need co-signing)",
    );
    }
);

// Review focus 3: the capability is read NOW, at the countersign, not when the move was made.
db_test!(
    the_capability_withdrawn_after_the_move_refuses_the_countersign,
    |c| {
        let k = case(&mut c).await;
        let rita = holder(&c, "rita", "senior-clinician").await;
        let m = by_mover(&c, &k, 1).await;
        ok(&c, &m, "the pending move").await;
        c.execute("SELECT cairn_countersigner_console_set('rita', false)", &[])
            .await
            .unwrap();
        refused(
            submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &rita).await).await,
            "reattribution countersign: the countersigner does not hold the countersigner right",
        );
    }
);

// Review focus 4: a superuser never countersigns, even one who held the right before becoming
// one.
db_test!(a_superuser_key_cannot_countersign, |c| {
    let k = case(&mut c).await;
    let boss = holder(&c, "boss", "senior-clinician").await;
    c.execute(
        "UPDATE vault_member SET role = 'superuser' WHERE staff_id = 'boss'",
        &[],
    )
    .await
    .unwrap();
    let m = by_mover(&c, &k, 1).await;
    ok(&c, &m, "the pending move").await;
    refused(
        submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &boss).await).await,
        "reattribution countersign: the countersigner does not hold the countersigner right",
    );
});

// A withdraw is the mover's, or a holder's in good standing (the decline).
db_test!(
    a_withdraw_by_a_stranger_or_a_supervised_holder_is_refused,
    |c| {
        let k = case(&mut c).await;
        let m = by_mover(&c, &k, 1).await;
        ok(&c, &m, "the pending move").await;
        let want = format!("reattribution withdraw: only the mover or a countersigner may withdraw move {}, and the signer", m.id);
        let stranger = follow(&c, FollowUp::Withdraw, &m, &k, &k.cs_sk, &k.cs_kid).await;
        refused(
            submit(&c, &stranger).await,
            &format!("{want} is not an enrolled member"),
        );
        let nurse = holder(&c, "anurse", "nurse").await;
        c.execute(
            "SELECT cairn_supervision_console_act('require-cosign', 'anurse', NULL)",
            &[],
        )
        .await
        .unwrap();
        refused(
            submit(&c, &by(&c, FollowUp::Withdraw, &m, &k, &nurse).await).await,
            &format!("{want} is under supervision"),
        );
        assert_pending(&c, &k, &m).await;
    }
);
