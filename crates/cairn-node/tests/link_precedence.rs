//! ADR-0076 decision 5 — an ATTESTED link assertion outranks an UN-ATTESTED one.
//!
//! `patient_link` used to be latest-HLC-wins, so a matcher's link (ours or a peer's) with a
//! later HLC silently displaced a reviewer's `unlink`, and an un-attested `unlink` (the
//! ADR-0030 agent writer can author one — unlinks are never veto-gated) could split a
//! reviewer's `link`. The winner order is now: attested first, then `(hlc_wall,
//! hlc_counter, origin)`, then `content_address`. Still a TOTAL order, so every node
//! converges — which is why the convergence tests here apply their events in EVERY arrival
//! order (`every_order_remote`).
//!
//! "Attested" is the one definition db/018 already used for the #190 veto check: an
//! attester key is present and `cairn_attestation_vouched` holds.
//!
//! A node that meets this order late (an upgrade, or an event type it had no code for) is
//! `link_precedence_upgrade.rs`; the order across the real sync wire is
//! `crates/cairn-sync/tests/identity_link_pull.rs`.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.
use cairn_event::SigningKey;
use cairn_node::chart_link::LinkVerb;
use cairn_node::db;
use tokio_postgres::Client;
use uuid::Uuid;

mod common;
#[path = "common/link_precedence_kit.rs"]
mod link_precedence_kit;
use common::{cs, register_pair, vetoed_pair};
use link_precedence_kit::{
    flag_count, land_local, land_remote, landing, reset_links, same_person, setup, standing,
    Landing,
};

/// Every ordering of `0..n`, as index lists. Pure; `n` is 2 or 3 here, so `n!` is tiny.
fn permutations(n: usize) -> Vec<Vec<usize>> {
    if n == 0 {
        return vec![vec![]];
    }
    // Put the newest index into every gap of every ordering of the indices before it.
    let mut out = Vec::new();
    for shorter in permutations(n - 1) {
        for gap in 0..=shorter.len() {
            let mut longer = shorter.clone();
            longer.insert(gap, n - 1);
            out.push(longer);
        }
    }
    out
}

/// Land `landings` through the remote door in EVERY arrival order, resetting the pair between
/// orders, and read the standing edge after each. All orders must agree (convergence) — the
/// value returned is that agreement.
#[allow(clippy::too_many_arguments)]
async fn every_order_remote(
    c: &Client,
    landings: &[&Landing],
    a: Uuid,
    b: Uuid,
    sk_a: &SigningKey,
    kid_a: &str,
    sk_h: &SigningKey,
    kid_h: &str,
) -> ((String, bool), bool) {
    let mut agreed = None;
    for order in permutations(landings.len()) {
        if agreed.is_some() {
            reset_links(c, sk_a, kid_a, a, b).await;
        }
        for &i in &order {
            land_remote(c, landings[i], sk_a, sk_h, kid_h).await;
        }
        let got = (standing(c, a, b).await, same_person(c, a, b).await);
        let want = agreed.get_or_insert_with(|| got.clone());
        assert_eq!(
            &got, want,
            "arrival order {order:?} must converge on the same winner as the first order"
        );
    }
    agreed.expect("at least one landing")
}

#[test]
fn permutations_lists_every_order_once() {
    // The convergence tests are only as good as this list: a missing order is an untested one.
    let mut three = permutations(3);
    three.sort();
    three.dedup();
    assert_eq!(three.len(), 6, "3! distinct orders");
    assert!(three.iter().all(|p| {
        let mut q = p.clone();
        q.sort();
        q == [0, 1, 2]
    }));
    assert_eq!(permutations(2).len(), 2);
}

#[tokio::test]
async fn a_later_machine_link_does_not_displace_a_human_unlink() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk_a, kid_a, sk_h, kid_h) = setup(&c).await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    register_pair(&c, &sk_a, &kid_a, a, b).await;

    let human_unlink = landing(&kid_h, a, b, LinkVerb::Unlink, 10, 0, "nodeH", true);
    let machine_link = landing(&kid_a, a, b, LinkVerb::Link, 20, 0, "nodeM", false);

    let ((state, attested), merged) = every_order_remote(
        &c,
        &[&human_unlink, &machine_link],
        a,
        b,
        &sk_a,
        &kid_a,
        &sk_h,
        &kid_h,
    )
    .await;
    assert_eq!(
        state, "unlink",
        "the human's judgement stands against a later machine link"
    );
    assert!(
        attested,
        "the standing row records that its winner was attested"
    );
    assert!(!merged, "the two charts stay two people");
}

#[tokio::test]
async fn a_later_machine_unlink_does_not_split_a_human_link() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk_a, kid_a, sk_h, kid_h) = setup(&c).await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    register_pair(&c, &sk_a, &kid_a, a, b).await;

    let human_link = landing(&kid_h, a, b, LinkVerb::Link, 10, 0, "nodeH", true);
    let machine_unlink = landing(&kid_a, a, b, LinkVerb::Unlink, 20, 0, "nodeM", false);

    let ((state, _), merged) = every_order_remote(
        &c,
        &[&human_link, &machine_unlink],
        a,
        b,
        &sk_a,
        &kid_a,
        &sk_h,
        &kid_h,
    )
    .await;
    assert_eq!(
        state, "link",
        "an un-attested unlink never splits a human's link"
    );
    assert!(merged);
}

#[tokio::test]
async fn between_two_human_judgements_the_later_wins() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk_a, kid_a, sk_h, kid_h) = setup(&c).await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    register_pair(&c, &sk_a, &kid_a, a, b).await;

    let link = landing(&kid_h, a, b, LinkVerb::Link, 10, 0, "nodeH", true);
    let unlink = landing(&kid_h, a, b, LinkVerb::Unlink, 20, 0, "nodeH", true);

    let ((state, attested), merged) =
        every_order_remote(&c, &[&link, &unlink], a, b, &sk_a, &kid_a, &sk_h, &kid_h).await;
    assert_eq!(
        state, "unlink",
        "a later human judgement reverses an earlier one"
    );
    assert!(attested);
    assert!(!merged);
}

/// The order is TRANSITIVE over three assertions, not just pairwise (#706). An older human
/// link, a newer human unlink and a machine link newer than both: the newer human judgement
/// wins in all six arrival orders. Pairs cannot show this: with three, an arriving assertion
/// meets a stored winner that has itself displaced another, so the stored row has to carry
/// everything the comparator ranks on.
#[tokio::test]
async fn three_assertions_converge_in_all_six_arrival_orders() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk_a, kid_a, sk_h, kid_h) = setup(&c).await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    register_pair(&c, &sk_a, &kid_a, a, b).await;

    let human_old = landing(&kid_h, a, b, LinkVerb::Link, 10, 0, "nodeH", true);
    let human_new = landing(&kid_h, a, b, LinkVerb::Unlink, 20, 0, "nodeH", true);
    let machine_newest = landing(&kid_a, a, b, LinkVerb::Link, 30, 0, "nodeM", false);

    let ((state, attested), merged) = every_order_remote(
        &c,
        &[&human_old, &human_new, &machine_newest],
        a,
        b,
        &sk_a,
        &kid_a,
        &sk_h,
        &kid_h,
    )
    .await;
    assert_eq!(
        state, "unlink",
        "the newer human judgement wins over the older one and over the newest machine link"
    );
    assert!(attested);
    assert!(!merged);
}

#[tokio::test]
async fn an_attested_assertion_wins_even_an_hlc_triple_collision() {
    // Identical (wall, counter, origin) — the old order fell through to the
    // content address; the attested assertion must win whichever address sorts higher.
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk_a, kid_a, sk_h, kid_h) = setup(&c).await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    register_pair(&c, &sk_a, &kid_a, a, b).await;

    let human_unlink = landing(&kid_h, a, b, LinkVerb::Unlink, 30, 4, "same", true);
    let machine_link = landing(&kid_a, a, b, LinkVerb::Link, 30, 4, "same", false);

    let ((state, _), _) = every_order_remote(
        &c,
        &[&human_unlink, &machine_link],
        a,
        b,
        &sk_a,
        &kid_a,
        &sk_h,
        &kid_h,
    )
    .await;
    assert_eq!(state, "unlink");

    // The end-to-end part above cannot by itself prove the rank beats the address: the two
    // content addresses are uncontrolled, so against the OLD comparator it would pass
    // whenever the human's address happened to sort higher — a coin flip. Pin it directly
    // on the comparator with the addresses chosen AGAINST the attested side ('\x01' < '\xff'):
    // the attested new edge wins over an un-attested one with the higher address…
    let attested_new_wins: bool = c
        .query_one(
            "SELECT cairn_link_overlay_wins(TRUE, 30, 4, 'o', '\\x01'::bytea, \
                                            FALSE, 30, 4, 'o', '\\xff'::bytea)",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert!(
        attested_new_wins,
        "attested beats un-attested even with the lower content address"
    );
    // …and the reverse comparison loses (antisymmetry: the two cannot both win).
    let unattested_new_wins: bool = c
        .query_one(
            "SELECT cairn_link_overlay_wins(FALSE, 30, 4, 'o', '\\xff'::bytea, \
                                            TRUE, 30, 4, 'o', '\\x01'::bytea)",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert!(
        !unattested_new_wins,
        "un-attested never displaces attested, whatever its address"
    );
}

#[tokio::test]
async fn the_local_door_ranks_the_same_way() {
    // Both doors reach the ONE applier; pin that the local door (submit_event) does not
    // take a different path. Non-vetoed pair, so the local door admits the agent's link.
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk_a, kid_a, sk_h, kid_h) = setup(&c).await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    register_pair(&c, &sk_a, &kid_a, a, b).await;

    let human_unlink = landing(&kid_h, a, b, LinkVerb::Unlink, 10, 0, "nodeH", true);
    let machine_link = landing(&kid_a, a, b, LinkVerb::Link, 20, 0, "nodeM", false);
    land_local(&c, &human_unlink, &sk_a, &sk_h, &kid_h).await;
    land_local(&c, &machine_link, &sk_a, &sk_h, &kid_h).await;

    assert_eq!(standing(&c, a, b).await, ("unlink".to_string(), true));
    assert!(!same_person(&c, a, b).await);
}

#[tokio::test]
async fn an_older_human_unlink_clears_a_standing_vetoed_machine_link() {
    // A vetoed machine link lands first (remote door admits it, flags it,
    // both charts read under-review). A human unlink with an EARLIER HLC then arrives —
    // under the old order it lost; now it wins, the flag clears and the charts split.
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk_a, kid_a, sk_h, kid_h) = setup(&c).await;
    let (a, b) = vetoed_pair(&c, &sk_a, &kid_a).await;

    let machine_link = landing(&kid_a, a, b, LinkVerb::Link, 20, 0, "nodeM", false);
    land_remote(&c, &machine_link, &sk_a, &sk_h, &kid_h).await;
    assert_eq!(
        flag_count(&c).await,
        1,
        "precondition: the vetoed machine link is flagged"
    );

    let human_unlink = landing(&kid_h, a, b, LinkVerb::Unlink, 10, 0, "nodeH", true);
    land_remote(&c, &human_unlink, &sk_a, &sk_h, &kid_h).await;

    assert_eq!(standing(&c, a, b).await, ("unlink".to_string(), true));
    assert_eq!(
        flag_count(&c).await,
        0,
        "the human decision clears the veto worklist row"
    );
    assert!(!same_person(&c, a, b).await);
}

#[tokio::test]
async fn a_vetoed_machine_link_after_a_human_unlink_raises_no_flag() {
    // The mirror: the human unlink is standing; a LATER vetoed machine link arrives. It loses,
    // so the flag lifecycle (derived from the standing winner) must not raise a phantom row.
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk_a, kid_a, sk_h, kid_h) = setup(&c).await;
    let (a, b) = vetoed_pair(&c, &sk_a, &kid_a).await;

    let human_unlink = landing(&kid_h, a, b, LinkVerb::Unlink, 10, 0, "nodeH", true);
    let machine_link = landing(&kid_a, a, b, LinkVerb::Link, 20, 0, "nodeM", false);
    land_remote(&c, &human_unlink, &sk_a, &sk_h, &kid_h).await;
    land_remote(&c, &machine_link, &sk_a, &sk_h, &kid_h).await;

    assert_eq!(standing(&c, a, b).await.0, "unlink");
    assert_eq!(flag_count(&c).await, 0);
    assert!(!same_person(&c, a, b).await);
}

#[tokio::test]
async fn every_standing_row_records_its_winners_attestation_truthfully() {
    // The column must never disagree with the one definition, evaluated on the winning
    // event. Three pairs, ONE event each (attested, un-attested, attested), so this checks
    // the INSERT path of db/018's upsert; the UPDATE path's value (a later winner
    // displacing an earlier one) is pinned by the `standing()` reads in the tests above.
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk_a, kid_a, sk_h, kid_h) = setup(&c).await;
    for (i, attested) in [(0, true), (1, false), (2, true)] {
        let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
        register_pair(&c, &sk_a, &kid_a, a, b).await;
        let kid = if attested { &kid_h } else { &kid_a };
        let l = landing(kid, a, b, LinkVerb::Link, 10 + i, 0, "n", attested);
        land_remote(&c, &l, &sk_a, &sk_h, &kid_h).await;
    }
    let disagreeing: i64 = c
        .query_one(
            "SELECT count(*) FROM patient_link pl JOIN event_log el ON el.content_address = pl.content_address
              WHERE pl.attested IS DISTINCT FROM
                    (el.attester_key IS NOT NULL AND cairn_attestation_vouched(el.event_id))",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(disagreeing, 0);
    let rows: i64 = c
        .query_one("SELECT count(*) FROM patient_link", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        rows, 3,
        "positive control: the check above ran over three rows"
    );
}
