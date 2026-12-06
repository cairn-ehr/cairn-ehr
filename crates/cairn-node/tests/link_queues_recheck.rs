//! #755: a change to the standing identity edge (db/018's `patient_link`) queues a duplicate
//! re-check for BOTH charts in db/056's `match_pending`.
//!
//! WHY: ADR-0078 makes an UN-attested unlink something that sends a pair TO a human rather than
//! settling it — the matcher proposes the pair again, or reopens its `auto_applied` proposal.
//! Both happen only when the pair is re-scored. Without this hook an agent's unlink (written here
//! or arriving by sync) queued neither chart, so the two charts sat as separate records, on
//! neither the banner nor the worklist, until an unrelated demographic edit or the next sweep.
//!
//! DB-gated on $CAIRN_TEST_PG, serialized via `db::test_serial_guard`.
mod common;
use cairn_node::chart_link::LinkVerb;
use cairn_node::db;
use common::{apply_remote_raw, cs, link_assertion_event, register_pair, setup};
use tokio_postgres::Client;
use uuid::Uuid;

/// A loaded schema with an empty notice log. The guard is the advisory-lock-holding connection
/// `test_serial_guard` returns; keep it alive. (A file-local copy of `match_pending.rs`'s helper:
/// a shared `pub fn` in `tests/common` would also need registering in
/// `identity_scaffolding_shared.rs`.)
async fn fresh_db() -> Option<(Client, Client)> {
    let base = cs()?;
    let guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    c.batch_execute("TRUNCATE match_pending, match_worker_state")
        .await
        .unwrap();
    Some((c, guard))
}

async fn notices(c: &Client, p: Uuid) -> i64 {
    c.query_one(
        "SELECT count(*) FROM match_pending WHERE patient_id = $1::text::uuid",
        &[&p.to_string()],
    )
    .await
    .unwrap()
    .get(0)
}

/// Two registered charts with an un-attested link standing between them (the matcher's
/// auto-link), and an empty notice log — as the worker leaves the pair once it has re-scored it.
async fn linked_pair(c: &Client) -> (cairn_event::SigningKey, String, Uuid, Uuid) {
    let (sk, kid) = setup(c, &["patient_link", "person_member", "match_pending"]).await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    let (low, high) = (a.min(b), a.max(b));
    register_pair(c, &sk, &kid, low, high).await;
    let link = link_assertion_event(&kid, low, high, LinkVerb::Link, 500, 0, "peer", false);
    apply_remote_raw(c, &sk, link)
        .await
        .expect("the link lands");
    c.batch_execute("TRUNCATE match_pending").await.unwrap();
    (sk, kid, low, high)
}

/// The issue's failure scenario: an agent's un-attested unlink, later than the standing link,
/// arrives by sync and wins the overlay. Both charts must be queued for a re-check, so the
/// matcher re-scores the pair and sends it to a human (ADR-0078).
#[tokio::test]
async fn an_unlink_that_wins_the_overlay_queues_both_charts() {
    let Some((c, _g)) = fresh_db().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (sk, kid, low, high) = linked_pair(&c).await;
    let unlink = link_assertion_event(&kid, low, high, LinkVerb::Unlink, 600, 0, "agent", false);
    apply_remote_raw(&c, &sk, unlink)
        .await
        .expect("the agent's unlink lands");
    let state: String = c
        .query_one(
            "SELECT state FROM patient_link WHERE low = $1::text::uuid AND high = $2::text::uuid",
            &[&low.to_string(), &high.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        state, "unlink",
        "precondition: the unlink is the standing winner"
    );
    assert_eq!(notices(&c, low).await, 1, "the low chart is queued");
    assert_eq!(notices(&c, high).await, 1, "the high chart is queued");
}

/// db/018's upsert is conditional on the overlay winner, so an assertion that LOSES (here an
/// older unlink) changes no row and fires no trigger: nothing the matcher reads has changed.
#[tokio::test]
async fn an_assertion_that_loses_the_overlay_queues_nothing() {
    let Some((c, _g)) = fresh_db().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (sk, kid, low, high) = linked_pair(&c).await;
    let stale = link_assertion_event(&kid, low, high, LinkVerb::Unlink, 100, 0, "agent", false);
    apply_remote_raw(&c, &sk, stale)
        .await
        .expect("the stale unlink is admitted");
    assert_eq!(notices(&c, low).await, 0);
    assert_eq!(notices(&c, high).await, 0);
}
