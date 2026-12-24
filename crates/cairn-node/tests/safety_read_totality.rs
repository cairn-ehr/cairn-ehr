//! §5.9 part B (ADR-0063) — the read model is TOTAL over any stored shape.
//!
//! An unrecognised or missing rung reads as `existence`; a `class` beside a coarser rung is
//! never surfaced; an event with no signal yields no row; and a severity this reader may not
//! see ranks MAX (a withheld severity is SQL NULL, which lands on the same `ELSE` as an
//! unrecognised one).
//!
//! # Why totality is the point of this file
//!
//! db/020 (the remote door) deliberately ADMITS a malformed or self-contradictory safety
//! signal rather than refusing it, because refusing would drop the clinical event the
//! signal rides on (ADR-0060 — a defect in a de-identified advisory field must never
//! cancel a clinical order). That leniency is only safe because the READER refuses to ACT
//! on a contradiction. The first three tests below each pin one arm of that refusal, so the
//! pair (`safety_doors.rs` admits, this file declines to act) is what makes the design sound
//! rather than merely lenient. The last two pin totality where nothing is malformed: no
//! signal at all, and a well-formed signal whose severity is withheld.
//!
//! This is one of three suites that pin the read model's three properties. The other two
//! are `safety_read_recoarsening.rs` (re-coarsens by the CURRENT grade) and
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
use cairn_event::sensitivity::SubjectKind;
use common::{cs, setup};
use safety_read_kit::{assert_grade, note_with_safety, OVERLAY_TABLES};
use uuid::Uuid;

#[tokio::test]
async fn a_self_contradictory_signal_never_surfaces_its_class() {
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

    // The shape db/005 refuses and db/020 admits. Totality here is what makes that
    // leniency safe rather than merely lenient.
    let id = note_with_safety(
        &c,
        &sk,
        &kid,
        patient,
        12,
        serde_json::json!({"rung": "existence", "class": "rh-sensitizing"}),
    )
    .await;

    let row = c
        .query_one(
            "SELECT rung, class FROM cairn_event_safety($1::text::uuid)",
            &[&id.to_string()],
        )
        .await
        .expect("read model");
    assert_eq!(row.get::<_, String>(0), "existence");
    assert!(
        row.get::<_, Option<String>>(1).is_none(),
        "a class is surfaced ONLY at rung 'precise', whatever the row holds"
    );
}

#[tokio::test]
async fn an_unrecognised_rung_reads_as_the_coarsest() {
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

    let id = note_with_safety(
        &c,
        &sk,
        &kid,
        patient,
        13,
        serde_json::json!({"rung": "rung:from-a-future-peer", "severity": "critical"}),
    )
    .await;

    let row = c
        .query_one(
            "SELECT rung, severity FROM cairn_event_safety($1::text::uuid)",
            &[&id.to_string()],
        )
        .await
        .expect("read model");
    assert_eq!(
        row.get::<_, String>(0),
        "existence",
        "unknown ⇒ disclose nothing — and NORMALISED to a rung every reader knows, never \
         echoed back as a value this node could not interpret"
    );
    assert!(row.get::<_, Option<String>>(1).is_none());
}

#[tokio::test]
async fn a_missing_rung_reads_as_the_coarsest() {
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

    // MISSING, not merely unrecognised — a distinct arm of the same totality rule, and the
    // one a SQL `CASE` on the raw string is most likely to let through as NULL. db/005
    // refuses a rung-less signal outright, so only the sync door can produce this row.
    let id = note_with_safety(
        &c,
        &sk,
        &kid,
        patient,
        14,
        serde_json::json!({"severity": "critical"}),
    )
    .await;

    let row = c
        .query_one(
            "SELECT rung, class, severity FROM cairn_event_safety($1::text::uuid)",
            &[&id.to_string()],
        )
        .await
        .expect("a signal with no rung still reads — TOTAL means no shape returns no answer");
    assert_eq!(
        row.get::<_, String>(0),
        "existence",
        "absent rung ⇒ disclose nothing"
    );
    assert!(row.get::<_, Option<String>>(1).is_none());
    assert!(row.get::<_, Option<String>>(2).is_none());
}

#[tokio::test]
async fn an_event_with_no_signal_yields_no_row() {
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

    let body = cairn_event::EventBody {
        event_id: Uuid::now_v7().to_string(),
        patient_id: patient.to_string(),
        event_type: "note.added".into(),
        schema_version: "note/1".into(),
        hlc: cairn_event::Hlc {
            wall: 15,
            counter: 0,
            node_origin: "n1".into(),
        },
        t_effective: None,
        signer_key_id: kid.clone(),
        contributors: serde_json::json!([{"actor_id": kid, "role": "recorded"}]),
        payload: serde_json::json!({"text": "a note"}),
        attachments: vec![],
        plaintext_twin: Some("a note".into()),
        clock_grade: cairn_event::ClockGrade::SelfAsserted,
        safety: None,
    };
    let id: Uuid = body.event_id.parse().expect("uuid");
    let signed = cairn_event::sign(&body, &sk).expect("signs");
    c.execute("SELECT apply_remote_event($1)", &[&signed.signed_bytes])
        .await
        .expect("ok");

    let n: i64 = c
        .query_one(
            "SELECT count(*) FROM cairn_event_safety($1::text::uuid)",
            &[&id.to_string()],
        )
        .await
        .expect("read model")
        .get(0);
    assert_eq!(
        n, 0,
        "no signal means no row — an existence marker on every uncoded event would \
         manufacture a warning from nothing (ADR-0059 decision 4's honest floor)"
    );
}

#[tokio::test]
async fn a_withheld_severity_sorts_above_a_known_critical() {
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

    // THE `ELSE` IS THE DECISION, AND THIS IS ITS PIN (db/049 section 1's own discipline,
    // applied to the one ELSE in this file that reaches an ORDER BY).
    //
    // cairn_safety_severity_rank ranks an unrecognised severity MAX, and a coarsened row's
    // severity is SQL NULL — which lands on that same ELSE. So a signal whose severity this
    // reader is not cleared to see sorts ABOVE a known 'critical'. Burying unknowns instead
    // would hide exactly the warnings whose content is unknown BECAUSE they were protected,
    // and it is a one-token change (`NULLS LAST`, a COALESCE to -1) that nothing else here
    // would catch.
    //
    // The fixture is built so the assertion cannot be satisfied by accident:
    //   * `visible` is authored FIRST, so its UUIDv7 sorts BEFORE `withheld` — a plain
    //     `ORDER BY event_id` would put them the other way round;
    //   * `visible` carries 'critical' and `withheld` carries the LOWEST severity, 'low',
    //     so a rank comparison on the RAW stored severity would also invert the order.
    // Only ranking the COARSENED severity, with unknown ranking MAX, produces this order.
    let visible = note_with_safety(
        &c,
        &sk,
        &kid,
        patient,
        40,
        serde_json::json!({"rung": "precise", "class": "statin-interaction", "severity": "critical"}),
    )
    .await;
    let withheld = note_with_safety(
        &c,
        &sk,
        &kid,
        patient,
        41,
        serde_json::json!({"rung": "precise", "class": "rh-sensitizing", "severity": "low"}),
    )
    .await;
    assert!(
        visible < withheld,
        "fixture precondition: the visible signal must sort FIRST by event_id, so the \
         assertion below cannot pass on the tiebreaker alone"
    );

    // EVENT-scoped, so it coarsens `withheld` ALONE and leaves `visible` readable. A
    // chart-wide grade would coarsen both and the ordering would prove nothing.
    assert_grade(
        &c,
        &sk,
        &kid,
        patient,
        42,
        SubjectKind::Event,
        withheld,
        "sequestered",
    )
    .await;

    let rows = c
        .query(
            // `event_id::text`, never a bound/read `Uuid`: this crate does not enable
            // tokio-postgres's `with-uuid-1` feature, so `Uuid` implements neither ToSql
            // nor FromSql here. Same reason every parameter above is `$1::text::uuid`.
            "SELECT event_id::text, rung, severity FROM cairn_patient_safety($1::text::uuid)",
            &[&patient.to_string()],
        )
        .await
        .expect("chart report");
    assert_eq!(rows.len(), 2, "two signals on this chart");

    assert_eq!(
        rows[0].get::<_, String>(0),
        withheld.to_string(),
        "the signal whose severity is WITHHELD sorts first — a reader must not have the \
         one warning it cannot read pushed below the ones it can"
    );
    assert_eq!(rows[0].get::<_, String>(1), "existence");
    assert!(
        rows[0].get::<_, Option<String>>(2).is_none(),
        "and it is withheld because the row is coarsened, not because it had no severity"
    );

    assert_eq!(rows[1].get::<_, String>(0), visible.to_string());
    assert_eq!(rows[1].get::<_, String>(1), "precise");
    assert_eq!(
        rows[1].get::<_, Option<String>>(2).as_deref(),
        Some("critical"),
        "the known-critical signal is the one that got sorted BELOW it"
    );
}
