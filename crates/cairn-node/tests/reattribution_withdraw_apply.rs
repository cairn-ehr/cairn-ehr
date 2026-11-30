//! Reattribution slice 3: a withdrawn move never takes effect, and a peer that had already applied
//! it undoes it (#1219; ADR-0118/0119; design
//! `docs/superpowers/specs/2026-11-30-reattribution-slice-3-countersign-design.md` §7).
//!
//! # What is asserted
//!
//! "A withdraw always wins." A withdraw event names a move by event id AND content address and is
//! filed under the move's `from`. Its applier (db/093's `reattribution_withdraw_apply`) records a
//! row, which `cairn_reattribution_in_effect` reads, so the move's own applier never writes an
//! overlay for it again. Across a partition a countersign and a withdraw can both be signed, and a
//! node may already have applied the countersign when the withdraw arrives: the applier then deletes
//! the move's overlay rows, re-runs every other move in effect that names those events (an older
//! move the withdrawn one had displaced wins again), and re-folds the charts. The tables after
//! "countersign, then withdraw" equal those after "withdraw only" and those after a full rebuild.
//!
//! # Why through the REMOTE door, and why orders are forced by hand
//!
//! As in `reattribution_countersign_apply.rs`: this node's door does not take a follow-up yet
//! (Task 5), and a rebuild replays types in `event_type` order, which is collation-dependent, so
//! each arrival order is applied explicitly. A "twin" is the same events applied inside a
//! transaction that is rolled back, so two twins' note tables compare exactly.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

mod common;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;

use cairn_event::reattribution_followup::FollowUp;
use cairn_node::db;
use common::submit_registration;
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

db_test!(withdraw_before_countersign_moves_nothing_ever, |c| {
    let k = case(&mut c).await;
    let before = settle(&c).await;
    let m = peer_move(&c, &k, k.w.a, k.w.b, 1).await;
    let w = withdraw(&c, &k, &m, k.w.a).await;
    let cs = countersign(&c, &k, &m).await;
    admit(&c, &m).await;
    admit(&c, &w).await;
    admit(&c, &cs).await;
    assert_eq!(
        withdrawal_rows(&c, m.id).await,
        1,
        "the withdraw is recorded"
    );
    assert_same(
        &snapshot(&c).await,
        &before,
        "withdrawn, then countersigned",
    );
    assert_eq!(listed(&c, k.w.a).await, k.parts, "A lost a withdrawn note");
    assert_eq!(
        overlay_rows(&c, m.id).await,
        0,
        "a withdrawn move wrote overlay"
    );
    assert_converged(&c, &k, "withdraw before countersign").await;
    assert_same(&snapshot(&c).await, &before, "after every rebuild");
});

db_test!(
    countersign_then_withdraw_equals_withdraw_only_equals_rebuild,
    |c| {
        let k = case(&mut c).await;
        let before = settle(&c).await;
        let m = peer_move(&c, &k, k.w.a, k.w.b, 1).await;
        let cs = countersign(&c, &k, &m).await;
        let w = withdraw(&c, &k, &m, k.w.a).await;
        let (only, _) = twin(&c, &k, &[&m, &w]).await;
        assert_same(&only, &before, "withdraw only");
        let (undone, undone_b) = twin(&c, &k, &[&m, &cs, &w]).await;
        assert_same(&undone, &only, "countersign then withdraw");
        assert!(undone_b.is_empty(), "B still lists the withdrawn note");
        // For real: the move takes effect, then the withdraw arrives and undoes it.
        admit(&c, &m).await;
        admit(&c, &cs).await;
        assert_eq!(listed(&c, k.w.b).await, k.parts, "the premise: it moved");
        admit(&c, &w).await;
        assert_eq!(
            listed(&c, k.w.a).await,
            k.parts,
            "the withdraw undid nothing"
        );
        assert!(listed(&c, k.w.b).await.is_empty(), "B still lists it");
        assert_eq!(overlay_rows(&c, m.id).await, 0, "the overlay rows remain");
        assert_converged(&c, &k, "countersign then withdraw").await;
        assert_same(&snapshot(&c).await, &before, "after every rebuild");
    }
);

db_test!(withdraw_then_countersign_converges, |c| {
    let k = case(&mut c).await;
    let before = settle(&c).await;
    let m = peer_move(&c, &k, k.w.a, k.w.b, 1).await;
    let cs = countersign(&c, &k, &m).await;
    let w = withdraw(&c, &k, &m, k.w.a).await;
    // Every arrival order of the three, forced by hand: each leaves the note where it was.
    for order in [
        [&m, &w, &cs],
        [&m, &cs, &w],
        [&w, &cs, &m],
        [&cs, &w, &m],
        [&w, &m, &cs],
        [&cs, &m, &w],
    ] {
        let ids: Vec<Uuid> = order.iter().map(|e| e.id).collect();
        let (got, got_b) = twin(&c, &k, &order).await;
        assert_same(&got, &before, &format!("order {ids:?}"));
        assert!(got_b.is_empty(), "order {ids:?}: B lists the note");
    }
    admit(&c, &w).await;
    admit(&c, &cs).await;
    admit(&c, &m).await;
    assert_eq!(listed(&c, k.w.a).await, k.parts);
    assert_converged(&c, &k, "withdraw then countersign").await;
    assert_same(&snapshot(&c).await, &before, "after every rebuild");
});

db_test!(
    withdrawing_a_move_restores_the_older_move_it_had_displaced,
    |c| {
        let k = case(&mut c).await;
        settle(&c).await;
        let chart_c = Uuid::now_v7();
        submit_registration(&c, &k.w.node_sk, &k.w.node_kid, chart_c, 0).await;
        // A→B in effect at once; then B→C, pending, countersigned at this node.
        let older = peer_move(&c, &k, k.w.a, k.w.b, 0).await;
        admit(&c, &older).await;
        assert_eq!(listed(&c, k.w.b).await, k.parts, "the premise: on B");
        let newer = peer_move(&c, &k, k.w.b, chart_c, 1).await;
        admit(&c, &newer).await;
        let cs = countersign_as(&c, &newer, &newer.address, k.w.b, &k.cs_sk, &k.cs_kid).await;
        admit(&c, &cs).await;
        assert_eq!(listed(&c, chart_c).await, k.parts, "the premise: on C");
        // The withdraw signed elsewhere, before that node saw the countersign, arrives here.
        let w = withdraw(&c, &k, &newer, k.w.b).await;
        admit(&c, &w).await;
        assert_eq!(
            listed(&c, k.w.b).await,
            k.parts,
            "the older move was not restored"
        );
        assert!(
            listed(&c, chart_c).await.is_empty(),
            "C still lists the note"
        );
        assert!(listed(&c, k.w.a).await.is_empty(), "A lists the note");
        assert_eq!(overlay_rows(&c, older.id).await as usize, k.set.len());
        assert_converged(&c, &k, "the older move restored").await;
        assert_eq!(listed(&c, k.w.b).await, k.parts, "B after every rebuild");
    }
);

db_test!(
    a_withdraw_for_an_unheld_move_is_recorded_and_the_move_never_takes_effect,
    |c| {
        let k = case(&mut c).await;
        let before = settle(&c).await;
        let m = peer_move(&c, &k, k.w.a, k.w.b, 1).await;
        let cs = countersign(&c, &k, &m).await;
        let w = withdraw(&c, &k, &m, k.w.a).await;
        admit(&c, &w).await;
        assert_eq!(
            withdrawal_rows(&c, m.id).await,
            1,
            "the withdraw is recorded"
        );
        assert_same(
            &snapshot(&c).await,
            &before,
            "a withdraw whose move is not here",
        );
        admit(&c, &m).await;
        admit(&c, &cs).await;
        assert_same(
            &snapshot(&c).await,
            &before,
            "the move arrived and took effect",
        );
        assert_eq!(listed(&c, k.w.a).await, k.parts);
        assert_converged(&c, &k, "a withdraw ahead of its move").await;
        assert_same(&snapshot(&c).await, &before, "after every rebuild");
    }
);

db_test!(
    a_withdraw_filed_under_another_chart_counts_for_nothing,
    |c| {
        let k = case(&mut c).await;
        settle(&c).await;
        let m = peer_move(&c, &k, k.w.a, k.w.b, 1).await;
        let cs = countersign(&c, &k, &m).await;
        // Filed under the destination, not the move's `from`.
        let stray = followup_as(
            &c,
            FollowUp::Withdraw,
            &m,
            &m.address,
            k.w.b,
            &k.w.human_sk,
            &k.w.human_kid,
        )
        .await;
        // Ahead of the move (the rule must ignore its row) and after it (the undo must ignore it).
        let (_, ahead_b) = twin(&c, &k, &[&stray, &m, &cs]).await;
        assert_eq!(
            ahead_b, k.parts,
            "a stray withdraw ahead of the move held it"
        );
        admit(&c, &m).await;
        admit(&c, &cs).await;
        assert_eq!(listed(&c, k.w.b).await, k.parts, "the premise: on B");
        admit(&c, &stray).await;
        assert_eq!(
            withdrawal_rows(&c, m.id).await,
            1,
            "the withdraw is recorded"
        );
        assert_eq!(
            listed(&c, k.w.b).await,
            k.parts,
            "a stray withdraw undid it"
        );
        assert_converged(&c, &k, "a withdraw filed elsewhere").await;
        assert_eq!(listed(&c, k.w.b).await, k.parts, "B after every rebuild");
    }
);
