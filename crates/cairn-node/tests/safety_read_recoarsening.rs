//! §5.9 part B (ADR-0063) — the read model RE-COARSENS by the CURRENT grade.
//!
//! The effective rung is the coarser of what was emitted and what this node's current grade
//! licenses. A peer legitimately emits a finer rung, because the grade is node-relative:
//! emission cannot control a peer's bytes, so the read is the local defence.
//!
//! This is one of three suites that pin the read model's three properties. The other two
//! are `safety_read_totality.rs` (TOTAL over any stored shape) and
//! `safety_read_survival.rs` (survives a crypto-shred, and the prospective/effective
//! anti-drift pins). They were one file until #402; the fixtures they share live in
//! `common/safety_read_kit.rs`.
//!
//! Every test here self-skips without `$CAIRN_TEST_PG` (`cs()` returns `None`): it returns
//! early and cargo still prints `ok`, so a local `cargo test` without the variable proves
//! nothing here. `scripts/run-db-gated-tests.sh` bakes the variable in.
mod common;
#[path = "common/safety_read_kit.rs"]
mod safety_read_kit;
use common::{cs, setup};
use safety_read_kit::{grade_chart, note_with_safety, OVERLAY_TABLES};
use uuid::Uuid;

#[tokio::test]
async fn a_peers_finer_rung_is_coarsened_by_this_nodes_grade() {
    let Some(base) = cs() else { return };
    // The guard is a Client holding a per-database advisory lock: it must stay BOUND for
    // the whole test, and it is taken BEFORE connect_and_load_schema (every existing suite
    // does this in execution order).
    let _guard = cairn_node::db::test_serial_guard(&base).await.unwrap();
    let c = cairn_node::db::connect_and_load_schema(&base)
        .await
        .unwrap();
    let (sk, kid) = setup(&c, OVERLAY_TABLES).await;
    let patient = Uuid::now_v7();

    // A peer emits `precise` — legitimately, because on ITS node the chart is routine.
    let id = note_with_safety(
        &c,
        &sk,
        &kid,
        patient,
        10,
        serde_json::json!({"rung": "precise", "class": "rh-sensitizing", "severity": "high"}),
    )
    .await;
    grade_chart(&c, &sk, &kid, patient, 11, "sequestered").await;

    let row = c
        .query_one(
            "SELECT rung, class, severity FROM cairn_event_safety($1::text::uuid)",
            &[&id.to_string()],
        )
        .await
        .expect("read model");
    assert_eq!(
        row.get::<_, String>(0),
        "existence",
        "the grade this node holds must coarsen a peer's finer rung — emission cannot \
         control a peer's bytes, so read is the local defence"
    );
    assert!(
        row.get::<_, Option<String>>(1).is_none(),
        "no class survives"
    );
    assert!(
        row.get::<_, Option<String>>(2).is_none(),
        "no severity survives"
    );
}

#[tokio::test]
async fn the_middle_rung_keeps_the_severity_and_still_drops_the_class() {
    let Some(base) = cs() else { return };
    // The guard is a Client holding a per-database advisory lock: it must stay BOUND for
    // the whole test, and it is taken BEFORE connect_and_load_schema (every existing suite
    // does this in execution order).
    let _guard = cairn_node::db::test_serial_guard(&base).await.unwrap();
    let c = cairn_node::db::connect_and_load_schema(&base)
        .await
        .unwrap();
    let (sk, kid) = setup(&c, OVERLAY_TABLES).await;
    let patient = Uuid::now_v7();

    // THE POINT OF THIS TEST (2026-08-14 review finding C1). Every OTHER read-model test
    // that asserts "no class survives" does so at rung `existence`, where BOTH columns
    // gate off together. That left db/049 section 7's class gate — the one place the two
    // columns are gated DIFFERENTLY —
    //
    //     CASE WHEN g.eff_rung = 'precise'          THEN g.safety ->> 'class'    END
    //     CASE WHEN g.eff_rung IN ('precise','kind') THEN g.safety ->> 'severity' END
    //
    // pinned by nothing at the only rung that can tell the two apart. Widening the first
    // line to `IN ('precise','kind')` — the obvious "make it match the line below"
    // tidy-up — published a withheld drug class with the ENTIRE suite still green
    // (verified by mutation). This test is the one that fails.
    //
    // `sensitive` is the grade that lands on `kind` (db/049 section 3: rank <= 10), so it
    // is the ONLY grade at which this distinction is observable at all.
    let id = note_with_safety(
        &c,
        &sk,
        &kid,
        patient,
        13,
        serde_json::json!({"rung": "precise", "class": "rh-sensitizing", "severity": "high"}),
    )
    .await;
    grade_chart(&c, &sk, &kid, patient, 14, "sensitive").await;

    let row = c
        .query_one(
            "SELECT rung, class, severity FROM cairn_event_safety($1::text::uuid)",
            &[&id.to_string()],
        )
        .await
        .expect("read model");
    assert_eq!(
        row.get::<_, String>(0),
        "kind",
        "a `sensitive` chart licenses the middle rung"
    );
    assert!(
        row.get::<_, Option<String>>(1).is_none(),
        "THE ASSERTION THIS TEST EXISTS FOR: the class must NOT survive at rung `kind`. \
         The severity below does. If this fails, db/049's class gate has been widened and \
         a withheld drug class is being published in the clear."
    );
    assert_eq!(
        row.get::<_, Option<String>>(2),
        Some("high".to_string()),
        "the severity DOES survive the middle rung — otherwise this test would pass for \
         the wrong reason (both columns gated off, i.e. the `existence` shape already \
         covered elsewhere)"
    );
}

#[tokio::test]
async fn the_chart_report_names_the_winning_subject() {
    let Some(base) = cs() else { return };
    // The guard is a Client holding a per-database advisory lock: it must stay BOUND for
    // the whole test, and it is taken BEFORE connect_and_load_schema (every existing suite
    // does this in execution order).
    let _guard = cairn_node::db::test_serial_guard(&base).await.unwrap();
    let c = cairn_node::db::connect_and_load_schema(&base)
        .await
        .unwrap();
    let (sk, kid) = setup(&c, OVERLAY_TABLES).await;
    let patient = Uuid::now_v7();

    let _ = note_with_safety(
        &c, &sk, &kid, patient, 30,
        serde_json::json!({"rung": "precise", "class": "statin-interaction", "severity": "moderate"}),
    ).await;
    grade_chart(&c, &sk, &kid, patient, 31, "sensitive").await;

    let rows = c
        .query(
            "SELECT rung, severity, grade, subject_kind FROM cairn_patient_safety($1::text::uuid)",
            &[&patient.to_string()],
        )
        .await
        .expect("chart report");
    assert_eq!(rows.len(), 1, "one signal on this chart");
    assert_eq!(
        rows[0].get::<_, String>(0),
        "kind",
        "'sensitive' coarsens to kind"
    );
    assert_eq!(
        rows[0].get::<_, Option<String>>(1).as_deref(),
        Some("moderate")
    );
    assert_eq!(rows[0].get::<_, String>(2), "sensitive");
    // ADR-0062 decision 8 control 3: never just the grade — a grade with no named source
    // cannot be fixed.
    assert_eq!(rows[0].get::<_, String>(3), "patient");
}
