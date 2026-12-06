//! DB-gated tests for `read_in_one_snapshot` (#710 item 5), on `CAIRN_TEST_PG` (run locally —
//! #905: CI never runs these). They reuse `supervised_note`'s fixture, which holds one John Doe
//! chart on the window's own login.
use super::*;
use crate::notes::review::db_tests::supervised_note;

/// The three reads come back from one snapshot, each part its own answer: the held chart's
/// facts, an unknown chart read honestly as not held, and no findings between them.
#[tokio::test]
async fn the_comparison_is_read_in_one_snapshot() {
    let Some((_guard, _owner, state, chart, _part)) = supervised_note().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let stranger = Uuid::now_v7();
    let db = state.db.as_ref().expect("a live window");
    let (left, right, findings) =
        read_in_one_snapshot(db, &ChartSet::single(chart), &ChartSet::single(stranger))
            .await
            .unwrap();
    let left = left.expect("this record's facts are read");
    assert_eq!((left[0].patient_id, left[0].held), (chart, true));
    let right = right.expect("the other record's facts are read");
    assert_eq!((right[0].patient_id, right[0].held), (stranger, false));
    assert_eq!(findings, Ok(vec![]));
    // The snapshot is over: the connection takes the next command outside any transaction.
    let guard = db.lock().await.unwrap();
    let open: bool = guard
        .query_one("SELECT now() <> statement_timestamp()", &[])
        .await
        .unwrap()
        .get(0);
    assert!(
        !open,
        "no transaction is left open on the window's connection"
    );
}

/// A failed first read aborts the snapshot. The parts after it say they were not read, never
/// Postgres's "current transaction is aborted" — which would hide which read actually failed.
///
/// The seam is session-local: the window's own connection is pointed at `pg_catalog` only, so
/// `chart_facts`'s first table is not found. Nothing shared with other tests is touched.
#[tokio::test]
async fn after_a_failed_read_the_rest_say_they_were_not_read() {
    let Some((_guard, _owner, state, chart, _part)) = supervised_note().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let db = state.db.as_ref().expect("a live window");
    db.lock()
        .await
        .unwrap()
        .batch_execute("SET search_path TO pg_catalog")
        .await
        .unwrap();
    let (left, right, findings) = read_in_one_snapshot(
        db,
        &ChartSet::single(chart),
        &ChartSet::single(Uuid::now_v7()),
    )
    .await
    .unwrap();
    let left = left.expect_err("the seam makes the first read fail");
    assert!(
        !left.contains(NOT_READ),
        "the real failure is named: {left}"
    );
    assert_eq!(right, Err(NOT_READ.to_string()));
    assert_eq!(findings, Err(NOT_READ.to_string()));
}
