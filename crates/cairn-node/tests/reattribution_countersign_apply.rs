//! Reattribution slice 3: a `needs` 1 move waits for its countersignature (#1219; ADR-0118/0119;
//! design `docs/superpowers/specs/2026-11-30-reattribution-slice-3-countersign-design.md` §4).
//!
//! # What is asserted
//!
//! A move stating `needs` 1 is PENDING: it moves nothing until a countersign event arrives that
//! names it by event id AND content address and is signed by a different actor. Whether a move is
//! in effect is one predicate, `cairn_reattribution_in_effect` (db/093), read by the move's
//! applier; the countersign's applier re-runs the move's applier once the move is held. So either
//! arrival order converges, and a heal or a full rebuild gives the same tables as the incremental
//! path (ADR-0118: that disagreement is how we would know the bet failed).
//!
//! # Why through the REMOTE door
//!
//! This node's own door still refuses a `needs` 1 move and every countersign (Task 5 builds
//! them). A peer's events are admitted as stated, so the remote door is how both arrive here
//! today, and how they will always arrive from a peer. Both arrival orders are forced BY HAND:
//! a rebuild replays types in `event_type` order, which is collation-dependent, so a test that
//! relied on it would test whichever order the database happens to sort.
//!
//! A "twin" is the same events applied inside a transaction that is rolled back: the same note on
//! the same charts, so the note tables of two twins compare exactly.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

mod common;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;

use cairn_node::db;
use common::{db_msg, submit_registration};
use countersign_kit::*;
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
// The tests
// ---------------------------------------------------------------------------------------------

db_test!(a_needs_one_move_moves_nothing, |c| {
    let k = case(&mut c).await;
    let before = settle(&c).await;
    let m = peer_move(&c, &k, k.w.a, k.w.b, 1).await;
    admit(&c, &m).await;
    assert_same(&snapshot(&c).await, &before, "a pending move");
    assert_eq!(listed(&c, k.w.a).await, k.parts, "A lost a pending note");
    let overlay: i64 = c
        .query_one("SELECT count(*) FROM event_reattribution", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(overlay, 0, "a pending move wrote an overlay row");
    reproject(&c, "", true).await;
    assert_same(&snapshot(&c).await, &before, "a pending move, full rebuild");
});

db_test!(move_then_countersign_equals_a_needs_zero_move, |c| {
    let k = case(&mut c).await;
    let before = settle(&c).await;
    let m1 = peer_move(&c, &k, k.w.a, k.w.b, 1).await;
    let m0 = peer_move(&c, &k, k.w.a, k.w.b, 0).await;
    let cs = countersign(&c, &k, &m1).await;
    let (want, want_b) = twin(&c, &k, &[&m0]).await;
    assert_eq!(want_b, k.parts, "the needs-0 twin moved the note");
    let (pending, _) = twin(&c, &k, &[&m1]).await;
    assert_same(&pending, &before, "the move alone");
    let (got, got_b) = twin(&c, &k, &[&m1, &cs]).await;
    assert_same(&got, &want, "move then countersign");
    assert_eq!(got_b, k.parts);
});

db_test!(countersign_then_move_converges, |c| {
    let k = case(&mut c).await;
    let before = settle(&c).await;
    let m1 = peer_move(&c, &k, k.w.a, k.w.b, 1).await;
    let m0 = peer_move(&c, &k, k.w.a, k.w.b, 0).await;
    let cs = countersign(&c, &k, &m1).await;
    let (want, _) = twin(&c, &k, &[&m0]).await;
    let (waiting, _) = twin(&c, &k, &[&cs]).await;
    assert_same(&waiting, &before, "the countersign alone");
    let (first, _) = twin(&c, &k, &[&m1, &cs]).await;
    let (second, second_b) = twin(&c, &k, &[&cs, &m1]).await;
    assert_same(&second, &want, "countersign then move");
    assert_same(&second, &first, "the two arrival orders");
    assert_eq!(second_b, k.parts);
    admit(&c, &cs).await;
    admit(&c, &m1).await;
    assert_eq!(listed(&c, k.w.b).await, k.parts);
    assert_converged(&c, &k, "countersign then move").await;
});

db_test!(
    a_countersign_by_the_movers_own_actor_counts_for_nothing,
    |c| {
        let k = case(&mut c).await;
        let before = settle(&c).await;
        let m = peer_move(&c, &k, k.w.a, k.w.b, 1).await;
        admit(&c, &m).await;
        // A different KEY of the mover's own actor: the two-person rule is about people, not keys.
        let (sk, kid) = rotate(&c, &k.w.human_kid).await;
        let own = countersign_as(&c, &m, &m.address, k.w.a, &sk, &kid).await;
        admit(&c, &own).await;
        assert_eq!(
            countersign_rows(&c, m.id).await,
            1,
            "the countersign is recorded"
        );
        assert_same(
            &snapshot(&c).await,
            &before,
            "the mover countersigned their own move",
        );
        reproject(&c, "", true).await;
        assert_same(
            &snapshot(&c).await,
            &before,
            "the mover's own, full rebuild",
        );
    }
);

db_test!(
    a_countersign_naming_another_address_counts_for_nothing,
    |c| {
        let k = case(&mut c).await;
        let before = settle(&c).await;
        let m = peer_move(&c, &k, k.w.a, k.w.b, 1).await;
        admit(&c, &m).await;
        // A well-formed address that is not the move's: another version of "the move".
        let other = note_vouch_kit::address_hex(&c, k.root).await;
        let wrong = countersign_as(&c, &m, &other, k.w.a, &k.cs_sk, &k.cs_kid).await;
        admit(&c, &wrong).await;
        assert_eq!(
            countersign_rows(&c, m.id).await,
            1,
            "the countersign is recorded"
        );
        assert_same(
            &snapshot(&c).await,
            &before,
            "a countersign of another version",
        );
        reproject(&c, "", true).await;
        assert_same(
            &snapshot(&c).await,
            &before,
            "another address, full rebuild",
        );
    }
);

db_test!(
    a_countersign_for_an_unheld_move_is_recorded_and_moves_nothing,
    |c| {
        let k = case(&mut c).await;
        let before = settle(&c).await;
        let m = peer_move(&c, &k, k.w.a, k.w.b, 1).await;
        let cs = countersign(&c, &k, &m).await;
        admit(&c, &cs).await;
        assert_eq!(
            countersign_rows(&c, m.id).await,
            1,
            "the countersign is recorded"
        );
        assert_same(
            &snapshot(&c).await,
            &before,
            "a countersign whose move is not here",
        );
        admit(&c, &m).await;
        assert_eq!(
            listed(&c, k.w.b).await,
            k.parts,
            "the move arrived and took effect"
        );
        assert!(
            listed(&c, k.w.a).await.is_empty(),
            "A still lists a moved part"
        );
    }
);

db_test!(heal_and_full_rebuild_agree, |c| {
    let k = case(&mut c).await;
    settle(&c).await;
    let m = peer_move(&c, &k, k.w.a, k.w.b, 1).await;
    admit(&c, &m).await;
    assert_eq!(
        listed(&c, k.w.a).await,
        k.parts,
        "pending until countersigned"
    );
    admit(&c, &countersign(&c, &k, &m).await).await;
    assert_eq!(listed(&c, k.w.b).await, k.parts);
    assert_converged(&c, &k, "move then countersign").await;
    assert_eq!(listed(&c, k.w.b).await, k.parts, "B after every rebuild");
});

db_test!(
    a_countersign_whose_key_is_later_repudiated_leaves_the_move_in_effect_and_a_rebuild_agrees,
    |c| {
        let k = case(&mut c).await;
        settle(&c).await;
        let m = peer_move(&c, &k, k.w.a, k.w.b, 1).await;
        admit(&c, &m).await;
        assert_eq!(
            listed(&c, k.w.a).await,
            k.parts,
            "pending until countersigned"
        );
        admit(&c, &countersign(&c, &k, &m).await).await;
        assert_eq!(listed(&c, k.w.b).await, k.parts);
        // The countersigner's key is stolen and repudiated AFTER (re-key first, as db/004 orders
        // it): the appliers read no state that changes with time, so the move stays in effect.
        rotate(&c, &k.cs_kid).await;
        let aid: Vec<u8> = c
            .query_one(
                "SELECT actor_id FROM actor_event WHERE signing_key_id = $1 AND op = 'enroll'",
                &[&k.cs_kid],
            )
            .await
            .unwrap()
            .get(0);
        c.execute(
            "SELECT cairn_actor_append($1, 'repudiate', $2, 'console', NULL)",
            &[&aid, &k.cs_kid],
        )
        .await
        .unwrap();
        let state: String = c
            .query_one("SELECT cairn_key_confirmation($1)", &[&k.cs_kid])
            .await
            .unwrap()
            .get(0);
        assert_eq!(state, "repudiated", "the fixture's premise");
        assert_eq!(listed(&c, k.w.b).await, k.parts, "the move was undone");
        assert_converged(&c, &k, "a repudiated countersigner").await;
        assert_eq!(listed(&c, k.w.b).await, k.parts, "a rebuild undid the move");
    }
);

db_test!(a_deferred_move_is_not_applied_by_its_countersign, |c| {
    let k = case(&mut c).await;
    let before = settle(&c).await;
    let m = peer_move(&c, &k, k.w.a, k.w.b, 1).await;
    admit(&c, &m).await;
    // A move admitted uninterpreted (db/020) carries this marker until it is adjudicated; a
    // rebuild skips it (cairn_replay_eligible), so the incremental path must too.
    c.execute(
        "INSERT INTO event_deferred (event_id, event_type) \
         VALUES ($1::text::uuid, 'identity.reattribute.asserted')",
        &[&m.id.to_string()],
    )
    .await
    .unwrap();
    admit(&c, &countersign(&c, &k, &m).await).await;
    assert_same(&snapshot(&c).await, &before, "a deferred move took effect");
    reproject(&c, "", true).await;
    assert_same(
        &snapshot(&c).await,
        &before,
        "a deferred move, full rebuild",
    );
    // Not left for the next suite's connect to promote.
    c.execute(
        "DELETE FROM event_deferred WHERE event_id = $1::text::uuid",
        &[&m.id.to_string()],
    )
    .await
    .unwrap();
});

db_test!(a_stale_countersigned_move_does_not_beat_a_newer_move, |c| {
    let k = case(&mut c).await;
    settle(&c).await;
    let chart_c = Uuid::now_v7();
    submit_registration(&c, &k.w.node_sk, &k.w.node_kid, chart_c, 0).await;
    // m1 (to B, pending) is older by HLC than m2 (to C, in effect at once).
    let m1 = peer_move(&c, &k, k.w.a, k.w.b, 1).await;
    let m2 = peer_move(&c, &k, k.w.a, chart_c, 0).await;
    admit(&c, &m1).await;
    assert_eq!(
        listed(&c, k.w.a).await,
        k.parts,
        "the older move is pending"
    );
    admit(&c, &m2).await;
    assert_eq!(
        listed(&c, chart_c).await,
        k.parts,
        "the newer move took effect"
    );
    admit(&c, &countersign(&c, &k, &m1).await).await;
    assert_eq!(
        listed(&c, chart_c).await,
        k.parts,
        "the stale move won (#115)"
    );
    assert!(listed(&c, k.w.b).await.is_empty(), "B lists the note");
    let after = snapshot(&c).await;
    reproject(&c, "", true).await;
    assert_same(&snapshot(&c).await, &after, "the stale move, full rebuild");
    assert_eq!(listed(&c, chart_c).await, k.parts);
});

// ---------------------------------------------------------------------------------------------
// Ruling R6: a deferred event promoted later takes effect, with no heal run
// ---------------------------------------------------------------------------------------------

/// Mark `id` as admitted uninterpreted (db/020's marker) and rebuild, so the tables hold what a
/// node that deferred it would hold: nothing from it.
async fn defer(c: &Client, id: Uuid, event_type: &str) {
    c.execute(
        "INSERT INTO event_deferred (event_id, event_type) VALUES ($1::text::uuid, $2)",
        &[&id.to_string(), &event_type],
    )
    .await
    .unwrap();
    reproject(c, "", true).await;
}

/// Promote every deferred event through db/043 (gate 4 runs its heal-safe appliers while its
/// marker is still present), as cairn-sync's pass does: no heal follows.
async fn promote(c: &Client) {
    let n = c
        .query("SELECT * FROM cairn_readjudicate_deferred()", &[])
        .await
        .unwrap_or_else(|e| panic!("re-adjudication: {}", db_msg(&e)))
        .len();
    assert_eq!(n, 1, "one type promoted");
}

db_test!(
    a_deferred_needs_zero_move_promoted_later_takes_effect,
    |c| {
        let k = case(&mut c).await;
        settle(&c).await;
        let m = peer_move(&c, &k, k.w.a, k.w.b, 0).await;
        admit(&c, &m).await;
        defer(&c, m.id, "identity.reattribute.asserted").await;
        assert_eq!(
            listed(&c, k.w.a).await,
            k.parts,
            "the deferred move took effect"
        );
        promote(&c).await;
        assert_eq!(
            listed(&c, k.w.b).await,
            k.parts,
            "the promoted move did nothing"
        );
        let after = snapshot(&c).await;
        reproject(&c, "", true).await;
        assert_same(&snapshot(&c).await, &after, "a promoted move, full rebuild");
    }
);

db_test!(
    a_deferred_countersign_promoted_later_makes_its_move_take_effect,
    |c| {
        let k = case(&mut c).await;
        settle(&c).await;
        let m = peer_move(&c, &k, k.w.a, k.w.b, 1).await;
        admit(&c, &m).await;
        let cs = countersign(&c, &k, &m).await;
        admit(&c, &cs).await;
        defer(&c, cs.id, "identity.reattribute-countersign.asserted").await;
        assert_eq!(
            listed(&c, k.w.a).await,
            k.parts,
            "a deferred countersign counted"
        );
        promote(&c).await;
        assert_eq!(
            listed(&c, k.w.b).await,
            k.parts,
            "the promoted countersign did nothing"
        );
        let after = snapshot(&c).await;
        reproject(&c, "", true).await;
        assert_same(
            &snapshot(&c).await,
            &after,
            "a promoted countersign, full rebuild",
        );
    }
);

// ---------------------------------------------------------------------------------------------
// Review round 1: filing (M2) and the same key (M3)
// ---------------------------------------------------------------------------------------------

db_test!(
    a_countersign_filed_under_another_chart_counts_for_nothing,
    |c| {
        let k = case(&mut c).await;
        let before = settle(&c).await;
        let m = peer_move(&c, &k, k.w.a, k.w.b, 1).await;
        admit(&c, &m).await;
        // Filed under the destination, not the move's `from`.
        let stray = countersign_as(&c, &m, &m.address, k.w.b, &k.cs_sk, &k.cs_kid).await;
        admit(&c, &stray).await;
        assert_eq!(
            countersign_rows(&c, m.id).await,
            1,
            "the countersign is recorded"
        );
        assert_same(
            &snapshot(&c).await,
            &before,
            "a countersign filed elsewhere",
        );
        reproject(&c, "", true).await;
        assert_same(
            &snapshot(&c).await,
            &before,
            "filed elsewhere, full rebuild",
        );
    }
);

// The rule itself, for a key the actor registry does not hold (so cairn_note_keys_share_actor
// cannot say it is the mover's): the move's own key still cannot countersign it.
db_test!(
    the_movers_own_key_cannot_countersign_even_unregistered,
    |c| {
        let k = case(&mut c).await;
        let m = peer_move(&c, &k, k.w.a, k.w.b, 1).await;
        admit(&c, &m).await;
        let ghost = "ghost-key-not-in-the-registry";
        c.execute(
            "INSERT INTO reattribution_countersign \
           (event_id, reattribution, reattribution_address, signer_key_id, filed_under) \
         VALUES (gen_random_uuid(), $1::text::uuid, decode($2, 'hex'), $3, $4::text::uuid)",
            &[&m.id.to_string(), &m.address, &ghost, &k.w.a.to_string()],
        )
        .await
        .unwrap_or_else(|e| panic!("seeding the row: {}", db_msg(&e)));
        let in_effect: bool = c
            .query_one(
                "SELECT cairn_reattribution_in_effect( \
                      jsonb_populate_record(el, jsonb_build_object('signer_key_id', $2::text))) \
               FROM event_log el WHERE el.event_id = $1::text::uuid",
                &[&m.id.to_string(), &ghost],
            )
            .await
            .unwrap_or_else(|e| panic!("asking the rule: {}", db_msg(&e)))
            .get(0);
        assert!(!in_effect, "the mover's own key countersigned their move");
    }
);
