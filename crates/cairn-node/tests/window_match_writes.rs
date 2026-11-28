//! #1227 — a window login cannot write the matcher's tables, and settles a proposal only
//! through the door that checks the judgement behind it (db/089).
//!
//! WHY. `cairn_window` inherits `cairn_agent` (db/062), and until db/089 `cairn_agent` held the
//! matcher's table writes. Every terminal holds the window password, so a raw-SQL session on it
//! could insert an `auto_candidate` row for two charts and have the owner's next
//! `apply-auto-candidates` link them, or delete a `match_pending` notice so a chart nobody
//! checked read as "checked". The matcher's writes now belong to `cairn_matcher`, which the
//! window does not inherit, and the window's ONE legitimate write (moving an open proposal after
//! a human judged the pair) goes through `cairn_match_proposal_settle`, which reads the pair and
//! the direction from an attested judgement written in the caller's own transaction.
//!
//! The legitimate path (lock, judge, settle under the window's login) is walked by
//! `window_role_grants.rs::the_windows_link_judgements_run_under_its_own_login`; this file pins
//! the refusals. DB-gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.
mod common;

use cairn_medication_view::ChartSet;
use cairn_node::chart_link::{link_charts_as_shown, LinkVerb, RecordsShown, Reviewer};
use cairn_node::db;
use common::{cs, enroll_human, owner_and_window, seed_proposal, setup};
use tokio_postgres::Client;
use uuid::Uuid;

const TABLES: [&str; 7] = [
    "patient_name",
    "patient_link",
    "person_member",
    "identity_projection_flag",
    "link_veto_flag",
    "chart_identity_state",
    "match_proposal",
];

/// The SQLSTATE of a refused statement, or `None` if it ran.
async fn refusal(c: &Client, sql: &str) -> Option<String> {
    c.batch_execute(sql)
        .await
        .err()
        .and_then(|e| e.code().map(|s| s.code().to_string()))
}

/// The message of a refused door call (the window's error text, as the caller would see it).
async fn door_refusal(c: &Client, judgement: Uuid) -> String {
    let e = c
        .query_one(
            "SELECT cairn_match_proposal_settle($1::text::uuid)",
            &[&judgement.to_string()],
        )
        .await
        .expect_err("the door must refuse this judgement");
    e.as_db_error()
        .map(|d| d.message().to_string())
        .unwrap_or_default()
}

#[tokio::test]
async fn a_window_login_cannot_write_the_matchers_tables() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let (owner, window) = owner_and_window(&base).await;
    setup(&owner, &TABLES).await;
    owner
        .batch_execute("TRUNCATE match_pending, match_worker_state")
        .await
        .unwrap();
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    seed_proposal(&owner, a, b, "rejected").await;
    owner
        .batch_execute(
            "INSERT INTO match_pending (patient_id, reason) VALUES (gen_random_uuid(), 'config'); \
             INSERT INTO match_worker_state (matcher_version) VALUES ('cfg@test')",
        )
        .await
        .unwrap();

    let forged_row = "INSERT INTO match_proposal (patient_low, patient_high, score_total, band, \
         veto_findings, evidence, matcher_version) VALUES (gen_random_uuid(), gen_random_uuid(), \
         0.99, 'auto_candidate', '[]', '[]', 'invented@1')";
    for (what, sql) in [
        ("forge an auto_candidate row", forged_row),
        (
            "reopen a rejected proposal",
            "UPDATE match_proposal SET status = 'pending'",
        ),
        (
            "lock a proposal row directly",
            "SELECT 1 FROM match_proposal FOR UPDATE",
        ),
        (
            "say a chart was checked by deleting its notice",
            "DELETE FROM match_pending",
        ),
        (
            "queue a notice",
            "INSERT INTO match_pending (patient_id, reason) VALUES (gen_random_uuid(), 'config')",
        ),
        (
            "re-queue every chart",
            "UPDATE match_worker_state SET matcher_version = 'other'",
        ),
    ] {
        assert_eq!(
            refusal(&window, sql).await.as_deref(),
            Some("42501"),
            "a window login must not {what}"
        );
    }
    // Reading stays: the banner and the worklist read these tables.
    window
        .query("SELECT status FROM match_proposal", &[])
        .await
        .expect("the window still reads proposals");
}

#[tokio::test]
async fn the_settle_door_refuses_anything_but_this_transactions_attested_judgement() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let (mut owner, window) = owner_and_window(&base).await;
    let (sk, kid) = setup(&owner, &TABLES).await;
    let (sk_h, kid_h) = enroll_human(&owner).await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    for (chart, wall) in [(a, 1), (b, 2)] {
        common::submit_registration(&owner, &sk, &kid, chart, wall).await;
    }

    // Not an event at all.
    let msg = door_refusal(&window, Uuid::now_v7()).await;
    assert!(msg.contains("no link or unlink judgement"), "{msg}");

    // An event, but not a judgement (A's registration).
    let registration: String = owner
        .query_one(
            "SELECT event_id::text FROM event_log WHERE patient_id = $1::text::uuid",
            &[&a.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    let msg = door_refusal(&window, registration.parse().unwrap()).await;
    assert!(msg.contains("no link or unlink judgement"), "{msg}");

    // A genuine attested judgement, committed by an EARLIER transaction: a replay of it must
    // not close a proposal opened since (a stale judgement would hide a live duplicate).
    let who = Reviewer {
        human_sk: &sk_h,
        human_kid: &kid_h,
    };
    let (left, right) = (ChartSet::single(a), ChartSet::single(b));
    let shown = RecordsShown {
        this: &left,
        other: &right,
        pair: None,
    };
    link_charts_as_shown(&mut owner, a, b, shown, &who, "window-match-writes")
        .await
        .expect("the human's link is recorded");
    let judged: String = owner
        .query_one(
            "SELECT event_id::text FROM event_log WHERE event_type = 'identity.link.asserted'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    seed_proposal(&owner, a, b, "pending").await;
    let msg = door_refusal(&window, judged.parse().unwrap()).await;
    assert!(msg.contains("this transaction"), "{msg}");
    let status: String = owner
        .query_one("SELECT status FROM match_proposal", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(status, "pending", "a refused settle moves nothing");

    // In this transaction, but a MACHINE's link (no human attestation): not a judgement.
    owner.batch_execute("BEGIN").await.unwrap();
    let ev = common::link_assertion_event(&kid, a, b, LinkVerb::Link, 90, 0, "peer", false);
    common::apply_remote_raw(&owner, &sk, ev).await.unwrap();
    let machine: String = owner
        .query_one(
            "SELECT event_id::text FROM event_log \
              WHERE event_type = 'identity.link.asserted' AND attester_key IS NULL",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    let msg = door_refusal(&owner, machine.parse().unwrap()).await;
    owner.batch_execute("ROLLBACK").await.unwrap();
    assert!(msg.contains("attested"), "{msg}");
}

/// A node loaded before db/089 holds the writes on `cairn_agent` (db/017 and db/056 granted
/// them). Replaying db/089 over such a node must take them back; a REVOKE of a grant never made
/// does nothing, so the refusal test above passes without it.
#[tokio::test]
async fn a_replay_takes_an_older_nodes_match_writes_back_from_the_advisory_role() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    c.batch_execute(
        "GRANT INSERT, UPDATE ON match_proposal TO cairn_agent; \
         GRANT INSERT, DELETE ON match_pending TO cairn_agent; \
         GRANT INSERT, UPDATE ON match_worker_state TO cairn_agent",
    )
    .await
    .unwrap();
    db::load_migration(
        &c,
        "089_matcher_role.sql",
        include_str!("../../../db/089_matcher_role.sql"),
    )
    .await
    .unwrap();
    let held: bool = c
        .query_one(
            "SELECT bool_or(has_table_privilege('cairn_agent', t, p)) \
               FROM unnest(ARRAY['match_proposal','match_pending','match_worker_state']) t, \
                    unnest(ARRAY['INSERT','UPDATE','DELETE']) p",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert!(
        !held,
        "replaying db/089 left a match-table write on cairn_agent"
    );
}
