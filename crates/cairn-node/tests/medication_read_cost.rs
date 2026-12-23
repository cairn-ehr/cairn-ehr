//! #336 — what opening one chart's medication list costs the rest of the node.
//!
//! `medication_thread_attestation.stale` (db/034) calls two definer functions per row, and each
//! reads `event_log`. The list used to reach that view through a JOIN condition, which Postgres
//! cannot push below the view's `DISTINCT ON`, so one chart open computed `stale` for every
//! attestation on the node. `medication::read` now binds the view to the chart's own threads.
//!
//! **Asserted: how often the function ran, never a query plan.** At test scale Postgres rightly
//! picks a sequential scan whatever indexes exist (`thread_resolution_cost.rs` gives the full
//! argument), so a plan assertion would pin nothing. A call count is the fact that matters and
//! it does not depend on the planner's cost choices.
//!
//! DB-gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`. Key material is minted
//! at runtime (house rule 6).
mod common;

use cairn_medication_view::VouchState;
use cairn_node::db;
use cairn_node::medication::read::list_patient_medications;
use cairn_node::medication::{
    assert_medication, attest_medication_thread, AssertMedicationInput, AttestParams,
};
use common::{cs, medication_setup as setup};
use uuid::Uuid;

/// One chart read computes a set commitment only for the attested threads ON THAT CHART.
///
/// Three other charts each hold an attested thread. Before #336 the read called
/// `cairn_medication_thread_commitment` four times here (once per attestation on the node);
/// it must be once, for the opened chart's own thread.
///
/// `track_functions` needs a superuser, which the test role is locally and in CI. The count is
/// asserted to be exactly one, not "at most one": a zero would mean the counter is not counting.
#[tokio::test]
async fn a_chart_read_computes_commitments_for_its_own_threads_only() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk, kid, hsk, hkid) = setup(&c).await;

    // Four charts, one attested thread each. The first is the chart we open.
    let mut charts = Vec::new();
    for _ in 0..4 {
        let patient = Uuid::now_v7();
        // #345: a chart must be registered before anything is recorded about it.
        common::submit_registration(&c, &sk, &kid, patient, 0).await;
        let input = AssertMedicationInput {
            term: "metformin",
            coding: None,
            formulation: None,
            dose_amount: Some("500"),
            dose_unit: Some("mg"),
            sig: None,
            info_source: "patient",
            started: None,
            started_precision: None,
            source_note: None,
        };
        let thread = assert_medication(&mut c, &sk, &kid, "origin-a", patient, &input, None, None)
            .await
            .unwrap();
        let params = AttestParams {
            human_sk: &hsk,
            human_kid: &hkid,
            basis: None,
            note: None,
        };
        attest_medication_thread(&mut c, &sk, "origin-a", &params, patient, thread)
            .await
            .unwrap();
        charts.push(patient);
    }

    // `pg_stat_xact_user_functions` counts calls made in the CURRENT transaction, so the read
    // and the count share one. SET LOCAL ends with it.
    let tx = c.transaction().await.unwrap();
    tx.batch_execute("SET LOCAL track_functions = 'all'")
        .await
        .unwrap();
    let rows = list_patient_medications(&tx, charts[0]).await.unwrap().rows;
    let calls: i64 = tx
        .query_one(
            "SELECT COALESCE(sum(calls), 0)::bigint FROM pg_stat_xact_user_functions \
             WHERE funcname = 'cairn_medication_thread_commitment'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    tx.rollback().await.unwrap();

    // The vouch was really read: without this, "one call" could be a read that found nothing.
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].members[0].vouch, VouchState::Fresh { by: hkid });
    assert_eq!(
        calls, 1,
        "opening one chart must compute the set commitment for its own attested thread only; \
         the node holds four attested threads, and a count of four means the chart filter is \
         not reaching medication_thread_attestation (#336)"
    );
}

/// Every per-group read of `medication_group_member` filters on `group_id`; the table's primary
/// key is `medication_id`, so without this index each of them scans every reconciled thread on
/// the node. Checked against `pg_index` (valid, leading column, the `public` table) for the
/// reasons `thread_resolution_cost.rs` spells out.
#[tokio::test]
async fn group_members_are_indexed_by_group() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();

    let indexed: bool = c
        .query_one(
            "SELECT EXISTS (
                 SELECT 1 FROM pg_index i
                   JOIN pg_attribute a
                     ON a.attrelid = i.indrelid AND a.attnum = i.indkey[0]
                  WHERE i.indrelid = to_regclass('public.medication_group_member')
                    AND a.attname = 'group_id'
                    AND i.indisvalid)",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert!(
        indexed,
        "medication_group_member has no index leading on group_id, so every chart open scans \
         every reconciled thread on the node (#336)"
    );
}
