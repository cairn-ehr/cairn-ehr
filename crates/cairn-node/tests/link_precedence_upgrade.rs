//! ADR-0076 decision 5 on a node that meets the attested-first order LATE.
//!
//! `link_precedence.rs` pins the order for assertions applied by a node that already has
//! it. This suite is about the two ways a node can hold a link assertion the order has not
//! yet judged:
//!
//!   * an UPGRADE — the old latest-HLC-wins order already chose a winner, and db/055 must
//!     re-decide it. Two routes reach db/055, and both are driven here ([`Upgrade`]);
//!   * a DEFERRED link — the node had no code for the event type when it arrived, so the
//!     assertion is projected for the first time at promotion (db/043).
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.
use cairn_node::chart_link::LinkVerb;
use cairn_node::db;
use tokio_postgres::Client;
use uuid::Uuid;

mod common;
#[path = "common/link_precedence_kit.rs"]
mod link_precedence_kit;
use common::{cs, register_pair, trust_of, vetoed_pair};
use link_precedence_kit::{
    flag_count, forget_link_type, land_remote, landing, same_person, setup, standing,
};

/// Which loader reaches the database first after the upgrade. db/055 has to re-decide the
/// pair on both routes.
#[derive(Clone, Copy, Debug)]
enum Upgrade {
    /// cairn-node connects to a database still stamped with the old generation: it replays
    /// every migration and then runs the generation heal.
    NodeFirst,
    /// `cairn-sync init` got there first (#703). It shares this database and
    /// SCHEMA_GENERATION, runs the same heal and stamps the current generation — but it
    /// loads no identity migration, so its heal replays links through the OLD db/018
    /// applier. cairn-node then sees an equal generation and skips its own heal; the stamp
    /// names cairn-sync, so cairn-node does not trust it and replays its own files
    /// (ADR-0080 decision 3). db/055's own re-fold block is all that is left to do the work.
    SyncFirst,
}

/// Rewrite the pair's stored state to what a pre-R2a (generation-54) node holds after the OLD
/// order ran, with `old_winner` — the UN-attested assertion in every case here — as the
/// stored winner: the table without its `attested` column, both components recomputed from
/// that winner, and the #190 flag as the old applier left it (raised for an un-attested link
/// that trips the hard veto). Then stamp the database as `upgrade` finds it.
///
/// The log must hold exactly one assertion of `old_winner`'s verb for the pair.
async fn forge_old_order(c: &Client, a: Uuid, b: Uuid, old_winner: LinkVerb, upgrade: Upgrade) {
    let (lo, hi) = if a < b { (a, b) } else { (b, a) };
    let stamp = match upgrade {
        Upgrade::NodeFirst => "UPDATE node_schema SET version = 54".to_string(),
        Upgrade::SyncFirst => format!(
            "UPDATE node_schema SET version = {}, loader_build = 'cairn-sync 0.0.0'",
            cairn_event::schema_generation::SCHEMA_GENERATION
        ),
    };
    c.batch_execute(&format!(
        "UPDATE patient_link pl SET state = '{state}', hlc_wall = el.hlc_wall,
                hlc_counter = el.hlc_counter, origin = el.node_origin,
                content_address = el.content_address
           FROM event_log el
          WHERE el.event_type = '{etype}'
            AND LEAST((el.body ->> 'subject_a')::uuid, (el.body ->> 'subject_b')::uuid) = pl.low
            AND GREATEST((el.body ->> 'subject_a')::uuid, (el.body ->> 'subject_b')::uuid) = pl.high
            AND pl.low = '{lo}'::uuid AND pl.high = '{hi}'::uuid;
         ALTER TABLE patient_link DROP COLUMN attested CASCADE;
         INSERT INTO link_veto_flag (low, high, content_address)
              SELECT pl.low, pl.high, pl.content_address FROM patient_link pl
               WHERE pl.low = '{lo}'::uuid AND pl.high = '{hi}'::uuid
                 AND pl.state = 'link' AND cairn_has_hard_veto(pl.low, pl.high)
         ON CONFLICT (low, high) DO NOTHING;
         SELECT cairn_recompute_component('{lo}'::uuid, NULL);
         SELECT cairn_recompute_component('{hi}'::uuid, NULL);
         {stamp};",
        state = old_winner.state(),
        etype = old_winner.event_type(),
    ))
    .await
    .unwrap();
    // The forgery took: the stored winner is the one asked for. (`standing` cannot be used
    // here — it reads the column this function has just dropped.)
    let state: String = c
        .query_one(
            "SELECT state FROM patient_link WHERE low = $1::text::uuid AND high = $2::text::uuid",
            &[&lo.to_string(), &hi.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(state, old_winner.state(), "precondition: the forged winner");
}

/// The upgrade: reconnect. Every migration replays — because of the stamp `forge_old_order`
/// wrote, or the caller's own `db::force_schema_replay` — and after a `NodeFirst` forgery
/// the generation heal runs too.
async fn reconnect(c: Client, base: &str) -> Client {
    drop(c);
    db::connect_and_load_schema(base).await.unwrap()
}

/// A human unlink (HLC 10) the old order let a later machine link (HLC 20) displace: the
/// machine link is the stored winner and the charts are merged. The upgrade must leave the
/// human's unlink standing and the charts apart. Filling the new column alone would not: it
/// would mark the machine link "not attested" and keep it as the winner.
async fn a_displaced_human_unlink_is_restored(upgrade: Upgrade) {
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
    land_remote(&c, &human_unlink, &sk_a, &sk_h, &kid_h).await;
    land_remote(&c, &machine_link, &sk_a, &sk_h, &kid_h).await;

    forge_old_order(&c, a, b, LinkVerb::Link, upgrade).await;
    assert!(
        same_person(&c, a, b).await,
        "precondition: the forged old state is merged"
    );

    let c = reconnect(c, &base).await;
    assert_eq!(
        standing(&c, a, b).await,
        ("unlink".to_string(), true),
        "{upgrade:?}: the human's unlink is re-decided as the winner"
    );
    assert!(
        !same_person(&c, a, b).await,
        "{upgrade:?}: and the charts are two people again"
    );
    let recorded: i32 = c
        .query_one("SELECT version FROM node_schema", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(recorded, cairn_event::schema_generation::SCHEMA_GENERATION);
}

#[tokio::test]
async fn an_upgraded_node_refolds_a_winner_the_old_order_chose() {
    a_displaced_human_unlink_is_restored(Upgrade::NodeFirst).await;
}

#[tokio::test]
async fn the_refold_happens_even_when_cairn_sync_stamped_the_generation_first() {
    a_displaced_human_unlink_is_restored(Upgrade::SyncFirst).await;
}

/// The same displacement on a HARD-VETOED pair (#706). The old order's winner was a machine
/// link the §5.2 veto forbids, so the pair also stood on the #190 worklist and both charts
/// read under-review. Re-deciding the winner has to take all of that down with it: a human
/// already decided this pair, so nothing is left to review.
async fn a_flagged_vetoed_machine_link_is_displaced_and_unflagged(upgrade: Upgrade) {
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

    forge_old_order(&c, a, b, LinkVerb::Link, upgrade).await;
    assert!(
        same_person(&c, a, b).await,
        "precondition: the forged old state is merged"
    );
    assert_eq!(flag_count(&c).await, 1, "precondition: and flagged");
    for chart in [a, b] {
        assert_eq!(
            trust_of(&c, chart).await.as_deref(),
            Some("under-review"),
            "precondition: so both charts read under-review"
        );
    }

    let c = reconnect(c, &base).await;
    assert_eq!(
        standing(&c, a, b).await,
        ("unlink".to_string(), true),
        "{upgrade:?}: the human's unlink is re-decided as the winner"
    );
    assert_eq!(
        flag_count(&c).await,
        0,
        "{upgrade:?}: the veto worklist row goes with the link it flagged"
    );
    for chart in [a, b] {
        assert_eq!(
            trust_of(&c, chart).await,
            None,
            "{upgrade:?}: both charts read confirmed again"
        );
    }
    assert!(!same_person(&c, a, b).await, "{upgrade:?}: charts apart");
}

#[tokio::test]
async fn an_upgraded_node_unflags_a_vetoed_machine_link_a_human_unlink_outranks() {
    a_flagged_vetoed_machine_link_is_displaced_and_unflagged(Upgrade::NodeFirst).await;
}

#[tokio::test]
async fn the_refold_unflags_a_vetoed_machine_link_when_cairn_sync_stamped_first() {
    a_flagged_vetoed_machine_link_is_displaced_and_unflagged(Upgrade::SyncFirst).await;
}

/// The mirror (#706): a human LINK (HLC 10) the old order let a later un-attested unlink
/// (HLC 20) split. The stored winner is the unlink and the charts are apart; the upgrade
/// must re-merge them. An ADR-0030 agent writer can author that unlink — unlinks are never
/// veto-gated — so this is the direction a hostile enrolled writer would use.
async fn a_split_human_link_is_remerged(upgrade: Upgrade) {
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
    land_remote(&c, &human_link, &sk_a, &sk_h, &kid_h).await;
    land_remote(&c, &machine_unlink, &sk_a, &sk_h, &kid_h).await;
    assert!(
        same_person(&c, a, b).await,
        "precondition: the new order keeps the human's link, so the forgery below has \
         something to undo"
    );

    forge_old_order(&c, a, b, LinkVerb::Unlink, upgrade).await;
    assert!(
        !same_person(&c, a, b).await,
        "precondition: the forged old state is split"
    );

    let c = reconnect(c, &base).await;
    assert_eq!(
        standing(&c, a, b).await,
        ("link".to_string(), true),
        "{upgrade:?}: the human's link is re-decided as the winner"
    );
    assert!(
        same_person(&c, a, b).await,
        "{upgrade:?}: and the charts are one person again"
    );
}

#[tokio::test]
async fn an_upgraded_node_remerges_a_human_link_an_unattested_unlink_split() {
    a_split_human_link_is_remerged(Upgrade::NodeFirst).await;
}

#[tokio::test]
async fn the_refold_remerges_a_split_human_link_when_cairn_sync_stamped_first() {
    a_split_human_link_is_remerged(Upgrade::SyncFirst).await;
}

#[tokio::test]
async fn the_backfill_never_marks_an_unvouched_token_attested() {
    // db/055's backfill writes `attested = TRUE` only through the ONE definition. An
    // unvouched token (a deferred event's carried, never-verified token — PR #302 F2) must
    // stay FALSE: a spurious TRUE is STICKY — replaying the same event (FALSE) loses to it,
    // and it would then outrank every real human judgement on the pair.
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk_a, kid_a, sk_h, kid_h) = setup(&c).await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    register_pair(&c, &sk_a, &kid_a, a, b).await;
    // The positive control (#706): a second pair whose human link stays vouched. Without it
    // this test cannot tell "db/055 left the unvouched row alone" from "db/055 never ran" —
    // and since #726 a reconnect over an unchanged schema replays nothing.
    let (p, q) = (Uuid::now_v7(), Uuid::now_v7());
    register_pair(&c, &sk_a, &kid_a, p, q).await;

    // A human-token link lands on each pair. The first one's vouch is then withdrawn the way
    // db/020 marks a deferred event's token (the marker row), and BOTH stored columns are
    // forced back to FALSE — the state a winner projected before the vouch was known would
    // have.
    let link = landing(&kid_h, a, b, LinkVerb::Link, 20, 0, "nodeH", true);
    land_remote(&c, &link, &sk_a, &sk_h, &kid_h).await;
    let vouched_link = landing(&kid_h, p, q, LinkVerb::Link, 20, 0, "nodeH", true);
    land_remote(&c, &vouched_link, &sk_a, &sk_h, &kid_h).await;
    c.execute(
        "INSERT INTO event_attestation_unvouched (event_id) VALUES ($1::text::uuid)",
        &[&link.body.event_id],
    )
    .await
    .unwrap();
    c.batch_execute("UPDATE patient_link SET attested = FALSE")
        .await
        .unwrap();
    // The node gains db/055 (an upgrade, i.e. a different schema hash): make the reconnect
    // replay the way a changed schema does (#726, ADR-0080).
    db::force_schema_replay(&c).await.unwrap();

    let c = reconnect(c, &base).await;
    assert_eq!(
        standing(&c, p, q).await,
        ("link".to_string(), true),
        "positive control: db/055 ran (its backfill or its re-fold restored the vouched \
         winner's column)"
    );
    assert_eq!(
        standing(&c, a, b).await,
        ("link".to_string(), false),
        "an unvouched token is not a vouch — the backfill leaves it un-attested"
    );
    // And an EARLIER real human unlink therefore still outranks it.
    let unlink = landing(&kid_h, a, b, LinkVerb::Unlink, 10, 0, "nodeH", true);
    land_remote(&c, &unlink, &sk_a, &sk_h, &kid_h).await;
    assert_eq!(standing(&c, a, b).await, ("unlink".to_string(), true));
}

/// A human's link that arrives before the node has code for it, and is projected only at
/// promotion (#706) — the vouched twin of
/// `link_veto_floor.rs::an_unvouched_token_is_not_a_link_attestation`.
///
/// db/018 evaluates "attested" ONCE, when the winner is first projected, and stores it. For a
/// deferred event that first projection is db/043's gate 4, and the argument that the stored
/// value is right is an ORDERING one: gate 1 verifies the carried token and clears the
/// unvouched marker BEFORE gate 4 projects. Were the two the other way round, a genuine human
/// link would be stored un-attested until some later replay of db/055 or a heal corrected it
/// — outranked meanwhile by any machine assertion, and, on the hard-vetoed pair used here,
/// flagged for a review the human has already done.
#[tokio::test]
async fn a_deferred_then_promoted_vouched_link_projects_attested() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk_a, kid_a, sk_h, kid_h) = setup(&c).await;
    let (a, b) = vetoed_pair(&c, &sk_a, &kid_a).await;

    forget_link_type(&c).await;
    let human_link = landing(&kid_h, a, b, LinkVerb::Link, 10, 0, "nodeH", true);
    land_remote(&c, &human_link, &sk_a, &sk_h, &kid_h).await;
    assert_eq!(
        count(&c, "event_deferred").await,
        1,
        "precondition: the link was admitted uninterpreted"
    );
    assert_eq!(
        count(&c, "event_attestation_unvouched").await,
        1,
        "precondition: its token is carried, not yet vouched"
    );
    assert_eq!(
        count(&c, "patient_link").await,
        0,
        "precondition: and nothing has projected it"
    );

    // The node gains the code (an upgrade, i.e. a different schema hash): the reconnect
    // replays the migrations, re-adjudicates, and projects what it promoted.
    db::force_schema_replay(&c).await.unwrap();
    let c = reconnect(c, &base).await;

    assert_eq!(
        count(&c, "event_deferred").await,
        0,
        "the reconnect promoted the link"
    );
    assert_eq!(
        standing(&c, a, b).await,
        ("link".to_string(), true),
        "the promoted link is stored with the vouch gate 1 verified"
    );
    assert!(same_person(&c, a, b).await, "and it merged the charts");
    assert_eq!(
        flag_count(&c).await,
        0,
        "a human decided this vetoed pair — nothing is left to review"
    );
    for chart in [a, b] {
        assert_eq!(
            trust_of(&c, chart).await,
            None,
            "both charts read confirmed"
        );
    }
}

/// Row count of one table, named by a literal in this file.
async fn count(c: &Client, table: &str) -> i64 {
    c.query_one(&format!("SELECT count(*) FROM {table}"), &[])
        .await
        .unwrap()
        .get(0)
}
