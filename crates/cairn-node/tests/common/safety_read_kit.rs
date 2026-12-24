//! Shared fixtures for the three §5.9 part B (ADR-0063) read-model suites:
//! `safety_read_totality.rs`, `safety_read_recoarsening.rs` and `safety_read_survival.rs`.
//!
//! # Why this file exists
//!
//! Those three suites were one file, `safety_read.rs`, until #402 split it along the three
//! properties it pinned. They still share one way of putting a safety signal and a
//! sensitivity grade ON DISK, and that way is load-bearing: both fixtures author through
//! `apply_remote_event` (the sync door), never the local door. Keeping them here once means a
//! suite cannot quietly drift to the local door and stop testing the shapes the read model
//! exists for.
//!
//! Include it with `#[path = "common/safety_read_kit.rs"] mod safety_read_kit;`. It needs
//! nothing from `common`; each suite still declares `mod common;` for `cs` and `setup`.
#![allow(dead_code)] // each including suite uses a different subset

use cairn_event::sensitivity::{SubjectKind, SENSITIVITY_EVENT_TYPE, SENSITIVITY_SCHEMA_VERSION};
use uuid::Uuid;

/// Submit a `note.added` carrying a verbatim safety signal, returning its event id.
/// `note.added` is unsealed, so these tests exercise the read model without the seal path.
///
/// Authored through `apply_remote_event` on purpose: the LOCAL door (db/005) refuses a
/// self-contradictory signal, so a test that needs such a shape ON DISK can only get it
/// through the sync door — which is exactly the situation the read model exists for. As a
/// side effect these fixtures need no registration event: `apply_remote_event` never runs
/// db/005 step 8b's precedence rule (issue #345), by design.
pub async fn note_with_safety(
    c: &tokio_postgres::Client,
    sk: &cairn_event::SigningKey,
    kid: &str,
    patient: Uuid,
    wall: i64,
    safety: serde_json::Value,
) -> Uuid {
    let body = cairn_event::EventBody {
        event_id: Uuid::now_v7().to_string(),
        patient_id: patient.to_string(),
        event_type: "note.added".into(),
        schema_version: "note/1".into(),
        hlc: cairn_event::Hlc {
            wall,
            counter: 0,
            node_origin: "n1".into(),
        },
        t_effective: None,
        signer_key_id: kid.into(),
        contributors: serde_json::json!([{"actor_id": kid, "role": "recorded"}]),
        payload: serde_json::json!({"text": "a note"}),
        attachments: vec![],
        plaintext_twin: Some("a note".into()),
        clock_grade: cairn_event::ClockGrade::SelfAsserted,
        safety: Some(safety),
    };
    let id: Uuid = body.event_id.parse().expect("uuid");
    let signed = cairn_event::sign(&body, sk).expect("signs");
    // apply_remote_event, so a test may put a shape on the wire that the local door refuses.
    c.execute("SELECT apply_remote_event($1)", &[&signed.signed_bytes])
        .await
        .expect("admitted");
    id
}

/// Assert one standing sensitivity grade through the real db/048 path.
///
/// Generalised over subject kind/id (rather than being chart-only) because the
/// prospective-vs-effective pins in `safety_read_survival.rs` need an EVENT-scoped assertion
/// as well as a chart-scoped one. Applied through the remote door for the same reason as
/// `note_with_safety`: db/048 section 12's authoring ceremony is a LOCAL-door rule, and
/// these fixtures are about what the READ model does with what is already on disk.
#[allow(clippy::too_many_arguments)] // mirrors sensitivity_ladder.rs's assert_grade
pub async fn assert_grade(
    c: &tokio_postgres::Client,
    sk: &cairn_event::SigningKey,
    kid: &str,
    patient: Uuid,
    wall: i64,
    subject_kind: SubjectKind,
    subject_id: Uuid,
    grade: &str,
) {
    let a = cairn_event::sensitivity::SensitivityAssertion {
        subject_kind,
        subject_id,
        grade,
        source: cairn_event::sensitivity::Provenance::Human,
        rationale: Some("test fixture"),
    };
    let body = cairn_event::EventBody {
        event_id: Uuid::now_v7().to_string(),
        patient_id: patient.to_string(),
        event_type: SENSITIVITY_EVENT_TYPE.into(),
        schema_version: SENSITIVITY_SCHEMA_VERSION.into(),
        hlc: cairn_event::Hlc {
            wall,
            counter: 0,
            node_origin: "n1".into(),
        },
        t_effective: None,
        signer_key_id: kid.into(),
        contributors: serde_json::json!([{"actor_id": kid, "role": "recorded"}]),
        payload: cairn_event::sensitivity::sensitivity_assertion_body(&a),
        attachments: vec![],
        plaintext_twin: Some(cairn_event::sensitivity::render_sensitivity_twin(&a)),
        clock_grade: cairn_event::ClockGrade::SelfAsserted,
        safety: None,
    };
    let signed = cairn_event::sign(&body, sk).expect("signs");
    c.execute("SELECT apply_remote_event($1)", &[&signed.signed_bytes])
        .await
        .expect("grade applied");
}

/// The common case: one chart-wide grade on `patient`.
pub async fn grade_chart(
    c: &tokio_postgres::Client,
    sk: &cairn_event::SigningKey,
    kid: &str,
    patient: Uuid,
    wall: i64,
    grade: &str,
) {
    assert_grade(
        c,
        sk,
        kid,
        patient,
        wall,
        SubjectKind::Patient,
        patient,
        grade,
    )
    .await;
}

/// The overlay + custody tables these suites write to. None is reached by `setup`'s
/// `TRUNCATE event_log ... CASCADE`, so each is named explicitly.
///
/// * the two sensitivity tables, because db/048 deliberately declares no foreign key to
///   `event_log` (a withdrawal may arrive before the assertion it withdraws) — without
///   naming them, standing assertions leak between tests;
/// * the three custody tables, because `safety_read_survival.rs`'s
///   `the_signal_survives_a_crypto_shred` registers a node unwrap key, and
///   `cairn_register_unwrap_key` RAISES rather than rotating if a DIFFERENT key is already
///   registered (db/037 section 1) — a leftover row from another suite would fail the
///   fixture, not the assertion.
pub const OVERLAY_TABLES: &[&str] = &[
    "sensitivity_assertion",
    "sensitivity_withdrawal",
    "node_unwrap_key",
    "event_dek",
    "event_clear",
];
