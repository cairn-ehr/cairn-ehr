//! Reattribution slice 5b-2, Task 1: one definition of "counts", and the uncounted predicate
//! (#1305; design `docs/superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md`,
//! "Design — 5b-2", section 1(a)).
//!
//! # What is asserted
//!
//! The rule (`cairn_reattribution_pending_state`, db/093 section 4) used to test "a withdrawal
//! counts" and "a countersign counts" inline, so nothing else could ask WHICH row counted. Those
//! tests now live in two set-returning functions the rule asks (with the different-actor test
//! both share, `cairn_reattribution_by_other_actor`), and one predicate names a move in effect
//! here with no countersignature that counts:
//!   - the rule gives the same four answers as before, for a move in each state (the refactor
//!     moved nothing);
//!   - `cairn_reattribution_naming_countersigns` returns a countersign by the mover's own actor
//!     with `counts = false`, and another actor's with `counts = true`;
//!   - neither function returns a follow-up naming another address, or filed under another chart;
//!   - `cairn_reattribution_in_effect_uncounted` is true exactly when a `needs` 1 move holds
//!     overlay rows the rule does not account for: #1265's old build and #1267's late link
//!     (`common/uncounted_kit.rs`), and false for a waiting, a `needs` 0 or a countersigned move;
//!   - none of the four is window-facing (`42501` on the window's login; the test keeps the
//!     name it had when there were three).
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

mod common;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;
#[path = "common/uncounted_kit.rs"]
mod uncounted_kit;

use cairn_event::reattribution_followup::FollowUp;
use cairn_node::db;
use common::{db_msg, owner_and_window};
use countersign_kit::*;
use tokio_postgres::Client;
use uncounted_kit::{uncounted_by_late_link, uncounted_by_old_build};
use uuid::Uuid;

/// A test on two connections to one database: the owner (schema loaded, fixtures built there)
/// and the window's own login.
macro_rules! db_test {
    ($name:ident, |$owner:ident, $window:ident| $body:block) => {
        #[tokio::test]
        async fn $name() {
            let Some(base) = common::cs() else {
                eprintln!("skipped: set CAIRN_TEST_PG");
                return;
            };
            let _guard = db::test_serial_guard(&base).await.unwrap();
            #[allow(unused_mut, unused_variables)]
            let (mut $owner, mut $window) = owner_and_window(&base).await;
            $body
        }
    };
}

/// The rule's answer for move `m`, as held.
async fn state(c: &Client, m: &Wire) -> String {
    c.query_one(
        "SELECT cairn_reattribution_pending_state(el) FROM event_log el \
          WHERE el.event_id = $1::text::uuid",
        &[&m.id.to_string()],
    )
    .await
    .unwrap_or_else(|e| panic!("asking the rule: {}", db_msg(&e)))
    .get(0)
}

/// The countersigns naming `m`: (event id, signer key, counts), by event id.
async fn naming(c: &Client, m: &Wire) -> Vec<(Uuid, String, bool)> {
    c.query(
        "SELECT s.event_id::text, s.signer_key_id, s.counts \
           FROM event_log el, cairn_reattribution_naming_countersigns(el) s \
          WHERE el.event_id = $1::text::uuid ORDER BY s.event_id",
        &[&m.id.to_string()],
    )
    .await
    .unwrap_or_else(|e| panic!("naming countersigns: {}", db_msg(&e)))
    .iter()
    .map(|r| (r.get::<_, String>(0).parse().unwrap(), r.get(1), r.get(2)))
    .collect()
}

/// The withdrawals that count against `m`: their event ids.
async fn withdrawals(c: &Client, m: &Wire) -> Vec<Uuid> {
    c.query(
        "SELECT w.event_id::text \
           FROM event_log el, cairn_reattribution_counted_withdrawals(el) w \
          WHERE el.event_id = $1::text::uuid ORDER BY w.event_id",
        &[&m.id.to_string()],
    )
    .await
    .unwrap_or_else(|e| panic!("counted withdrawals: {}", db_msg(&e)))
    .iter()
    .map(|r| r.get::<_, String>(0).parse().unwrap())
    .collect()
}

/// `cairn_reattribution_in_effect_uncounted` for `m`, as held.
async fn uncounted(c: &Client, m: &Wire) -> bool {
    c.query_one(
        "SELECT cairn_reattribution_in_effect_uncounted(el) FROM event_log el \
          WHERE el.event_id = $1::text::uuid",
        &[&m.id.to_string()],
    )
    .await
    .unwrap_or_else(|e| panic!("asking the predicate: {}", db_msg(&e)))
    .get(0)
}

/// A peer's move of the whole note from A to B stating `needs`, admitted.
async fn admitted(c: &Client, k: &Case, needs: u8) -> Wire {
    let m = peer_move(c, k, k.w.a, k.w.b, needs).await;
    admit(c, &m).await;
    m
}

db_test!(the_rule_answers_as_before, |c, window| {
    let k = case(&mut c).await;

    let none = admitted(&c, &k, 0).await;
    assert_eq!(state(&c, &none).await, "needs none");

    let pending = admitted(&c, &k, 1).await;
    assert_eq!(state(&c, &pending).await, "pending");

    let other = admitted(&c, &k, 1).await;
    admit(&c, &countersign(&c, &k, &other).await).await;
    assert_eq!(state(&c, &other).await, "countersigned");

    // A second key of the mover's own actor: the two-person rule is about people, not keys.
    let own = admitted(&c, &k, 1).await;
    let (sk, kid) = rotate(&c, &k.w.human_kid).await;
    admit(
        &c,
        &countersign_as(&c, &own, &own.address, k.w.a, &sk, &kid).await,
    )
    .await;
    assert_eq!(state(&c, &own).await, "pending");

    let gone = admitted(&c, &k, 1).await;
    admit(&c, &withdraw(&c, &k, &gone, k.w.a).await).await;
    assert_eq!(state(&c, &gone).await, "withdrawn");

    // Over a countersign, a withdraw always wins.
    let both = admitted(&c, &k, 1).await;
    admit(&c, &countersign(&c, &k, &both).await).await;
    admit(&c, &withdraw(&c, &k, &both, k.w.a).await).await;
    assert_eq!(state(&c, &both).await, "withdrawn");
});

db_test!(
    a_countersign_by_the_movers_own_actor_names_but_does_not_count,
    |c, window| {
        let k = case(&mut c).await;
        let m = admitted(&c, &k, 1).await;
        let (sk, kid) = rotate(&c, &k.w.human_kid).await;
        let own = countersign_as(&c, &m, &m.address, k.w.a, &sk, &kid).await;
        admit(&c, &own).await;
        assert_eq!(naming(&c, &m).await, vec![(own.id, kid, false)]);

        let m2 = admitted(&c, &k, 1).await;
        let theirs = countersign(&c, &k, &m2).await;
        admit(&c, &theirs).await;
        assert_eq!(
            naming(&c, &m2).await,
            vec![(theirs.id, k.cs_kid.clone(), true)]
        );
    }
);

db_test!(
    a_follow_up_with_another_address_or_chart_is_not_returned,
    |c, window| {
        let k = case(&mut c).await;
        let m = admitted(&c, &k, 1).await;
        // A well-formed address that is not the move's: another version of "the move".
        let other = note_vouch_kit::address_hex(&c, k.root).await;
        let (cs, w) = (FollowUp::Countersign, FollowUp::Withdraw);
        let (hk, hsk) = (&k.w.human_kid, &k.w.human_sk);
        for f in [
            followup_as(&c, cs, &m, &other, k.w.a, &k.cs_sk, &k.cs_kid).await,
            followup_as(&c, cs, &m, &m.address, k.w.b, &k.cs_sk, &k.cs_kid).await,
            followup_as(&c, w, &m, &other, k.w.a, hsk, hk).await,
            followup_as(&c, w, &m, &m.address, k.w.b, hsk, hk).await,
        ] {
            admit(&c, &f).await;
        }
        assert!(naming(&c, &m).await.is_empty(), "a stray countersign");
        assert!(withdrawals(&c, &m).await.is_empty(), "a stray withdrawal");

        // The well-aimed ones ARE returned, so the two empty answers above are the filter's.
        let named = countersign(&c, &k, &m).await;
        admit(&c, &named).await;
        let gone = withdraw(&c, &k, &m, k.w.a).await;
        admit(&c, &gone).await;
        assert_eq!(
            naming(&c, &m).await,
            vec![(named.id, k.cs_kid.clone(), true)]
        );
        assert_eq!(withdrawals(&c, &m).await, vec![gone.id]);
    }
);

db_test!(uncounted_is_overlay_rows_without_effect, |c, window| {
    let k = case(&mut c).await;
    // Each case in a transaction of its own, rolled back: two moves of one note would otherwise
    // take each other's overlay rows (the newer wins), and the answer read would be the fight's.
    c.batch_execute("BEGIN").await.unwrap();
    let pending = admitted(&c, &k, 1).await;
    assert_eq!(overlay_rows(&c, pending.id).await, 0);
    assert!(!uncounted(&c, &pending).await, "a waiting move");
    c.batch_execute("ROLLBACK").await.unwrap();

    c.batch_execute("BEGIN").await.unwrap();
    let none = admitted(&c, &k, 0).await;
    assert!(overlay_rows(&c, none.id).await > 0);
    assert!(!uncounted(&c, &none).await, "a needs-0 move");
    c.batch_execute("ROLLBACK").await.unwrap();

    c.batch_execute("BEGIN").await.unwrap();
    let signed = admitted(&c, &k, 1).await;
    admit(&c, &countersign(&c, &k, &signed).await).await;
    assert!(overlay_rows(&c, signed.id).await > 0);
    assert!(!uncounted(&c, &signed).await, "a countersigned move");
    c.batch_execute("ROLLBACK").await.unwrap();

    c.batch_execute("BEGIN").await.unwrap();
    let old = uncounted_by_old_build(&c, &k).await;
    assert_eq!(state(&c, &old).await, "pending");
    assert!(uncounted(&c, &old).await, "#1265's old build");
    c.batch_execute("ROLLBACK").await.unwrap();

    c.batch_execute("BEGIN").await.unwrap();
    let (late, cs) = uncounted_by_late_link(&c, &k).await;
    assert_eq!(state(&c, &late).await, "pending");
    assert_eq!(naming(&c, &late).await.len(), 1, "the countersign is held");
    assert!(!naming(&c, &late).await[0].2, "it no longer counts");
    assert_eq!(naming(&c, &late).await[0].0, cs.id);
    assert!(uncounted(&c, &late).await, "#1267's late link");
    c.batch_execute("ROLLBACK").await.unwrap();
});

db_test!(none_of_the_three_is_window_facing, |owner, window| {
    for sql in [
        "SELECT * FROM cairn_reattribution_counted_withdrawals(NULL::event_log)",
        "SELECT * FROM cairn_reattribution_naming_countersigns(NULL::event_log)",
        "SELECT cairn_reattribution_in_effect_uncounted(NULL::event_log)",
        "SELECT cairn_reattribution_by_other_actor(NULL, NULL)", // the fix wave's helper (U4)
    ] {
        owner
            .query(sql, &[])
            .await
            .unwrap_or_else(|e| panic!("the owner calls {sql}: {}", db_msg(&e)));
        let err = window
            .query(sql, &[])
            .await
            .expect_err("the window's login called a floor function");
        assert_eq!(
            err.code().map(|c| c.code()),
            Some("42501"),
            "{sql}: {}",
            db_msg(&err)
        );
    }
});
