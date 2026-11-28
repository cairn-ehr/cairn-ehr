//! #1224 / ADR-0116 — ethnicity, the `self-identified` demographic field.
//!
//! One assertion is the patient's whole answer (several ethnicities inside it, with open
//! `{system, code, display}` codings). The projection (db/013) ranks a patient-stated answer
//! above every other provenance, document-verified included, and takes the newest within a
//! tier: so a later import saying "Not stated" can never displace what the patient said,
//! while the patient's own later decline does. The floor (db/014) checks only the shape of
//! the codings, never a value against a list.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

use cairn_event::demographics::{ethnicity_assertion_body, render_ethnicity_twin, Coding};
use cairn_event::{generate_key, sign, EventBody, Hlc, SigningKey};
use cairn_node::db;
use tokio_postgres::Client;
use uuid::Uuid;

// Shared scaffolding, for `submit_registration`: since #345 the first event on a chart must
// be its registration (#120/#327 — one copy).
mod common;

fn cs() -> Option<String> {
    std::env::var("CAIRN_TEST_PG").ok()
}

/// Truncate the clinical tables and enroll one agent signer. Returns (sk, kid).
async fn setup(c: &Client) -> (SigningKey, String) {
    c.batch_execute(
        "TRUNCATE event_log, actor_event, patient_chart, patient_identifier, patient_demographic CASCADE")
        .await.unwrap();
    let (sk, kid) = generate_key().unwrap();
    c.execute(
        "SELECT enroll_actor('agent', '{\"model\":\"reg-stub\",\"version\":\"1\",\"skill_epoch\":\"e\"}', $1)",
        &[&kid],
    ).await.unwrap();
    (sk, kid)
}

/// A fresh registered chart (#345: nothing is recorded on an unregistered one).
async fn chart(c: &Client, sk: &SigningKey, kid: &str) -> Uuid {
    let p = Uuid::now_v7();
    common::submit_registration(c, sk, kid, p, 0).await;
    p
}

/// Sign and submit one `demographic.field.asserted` payload at HLC wall `wall`.
async fn submit_payload(
    c: &Client,
    sk: &SigningKey,
    kid: &str,
    patient: Uuid,
    wall: i64,
    payload: serde_json::Value,
) -> Result<u64, tokio_postgres::Error> {
    // The twin a writer would carry: the answer in plain words.
    let twin = render_ethnicity_twin(
        payload["value"].as_str().unwrap_or(""),
        payload["provenance"].as_str().unwrap_or(""),
    );
    let body = EventBody {
        event_id: Uuid::now_v7().to_string(),
        patient_id: patient.to_string(),
        event_type: "demographic.field.asserted".into(),
        schema_version: "demographic.field/1".into(),
        hlc: Hlc {
            wall,
            counter: 0,
            node_origin: "n".into(),
        },
        t_effective: None,
        signer_key_id: kid.into(),
        contributors: serde_json::json!([{"actor_id": kid, "role": "recorded"}]),
        payload,
        attachments: vec![],
        plaintext_twin: Some(twin),
        clock_grade: cairn_event::ClockGrade::SelfAsserted,
        safety: None,
    };
    let signed = sign(&body, sk).unwrap();
    c.execute("SELECT submit_event($1)", &[&signed.signed_bytes])
        .await
}

/// Record one ethnicity answer (no codings) with `provenance` at wall `wall`.
async fn answer(
    c: &Client,
    sk: &SigningKey,
    kid: &str,
    p: Uuid,
    wall: i64,
    value: &str,
    provenance: &str,
) {
    let payload = ethnicity_assertion_body(value, &[], provenance);
    submit_payload(c, sk, kid, p, wall, payload).await.unwrap();
}

async fn winner(c: &Client, p: Uuid) -> String {
    c.query_one(
        "SELECT value FROM patient_demographic WHERE patient_id = $1::text::uuid AND field = 'ethnicity'",
        &[&p.to_string()],
    )
    .await
    .unwrap()
    .get(0)
}

#[tokio::test]
async fn patient_stated_beats_a_later_import() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk, kid) = setup(&c).await;
    let p = chart(&c, &sk, &kid).await;
    answer(&c, &sk, &kid, p, 1, "Aboriginal", "patient-stated").await;
    answer(&c, &sk, &kid, p, 2, "Not stated", "imported").await;
    assert_eq!(
        winner(&c, p).await,
        "Aboriginal",
        "a later import never displaces the patient's answer"
    );
}

#[tokio::test]
async fn patient_stated_beats_a_later_document() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk, kid) = setup(&c).await;
    let p = chart(&c, &sk, &kid).await;
    answer(
        &c,
        &sk,
        &kid,
        p,
        1,
        "Torres Strait Islander",
        "patient-stated",
    )
    .await;
    answer(&c, &sk, &kid, p, 2, "Neither", "document-verified").await;
    assert_eq!(
        winner(&c, p).await,
        "Torres Strait Islander",
        "no document outranks self-identification"
    );
}

#[tokio::test]
async fn newest_patient_stated_answer_wins_including_a_decline() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk, kid) = setup(&c).await;
    let p = chart(&c, &sk, &kid).await;
    answer(&c, &sk, &kid, p, 1, "Aboriginal", "patient-stated").await;
    answer(&c, &sk, &kid, p, 2, "Declined to say", "patient-stated").await;
    assert_eq!(
        winner(&c, p).await,
        "Declined to say",
        "the patient's latest word stands"
    );
}

#[tokio::test]
async fn without_a_patient_stated_answer_the_newest_wins() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk, kid) = setup(&c).await;
    let p = chart(&c, &sk, &kid).await;
    // third-party-stated outranks imported on the §4.1 ladder; self-identified ignores that.
    answer(&c, &sk, &kid, p, 1, "Greek", "third-party-stated").await;
    answer(&c, &sk, &kid, p, 2, "Italian", "imported").await;
    assert_eq!(
        winner(&c, p).await,
        "Italian",
        "among non-patient answers, recency wins"
    );
}

#[tokio::test]
async fn self_identified_converges_regardless_of_apply_order() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk, kid) = setup(&c).await;
    // The same two assertions, applied in opposite orders on two charts.
    let forward = chart(&c, &sk, &kid).await;
    answer(&c, &sk, &kid, forward, 1, "Aboriginal", "patient-stated").await;
    answer(&c, &sk, &kid, forward, 5, "Not stated", "imported").await;
    let backward = chart(&c, &sk, &kid).await;
    answer(&c, &sk, &kid, backward, 5, "Not stated", "imported").await;
    answer(&c, &sk, &kid, backward, 1, "Aboriginal", "patient-stated").await;
    assert_eq!(winner(&c, forward).await, "Aboriginal");
    assert_eq!(
        winner(&c, backward).await,
        "Aboriginal",
        "apply order does not change the winner"
    );
}

#[tokio::test]
async fn codings_project_with_the_answer() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk, kid) = setup(&c).await;
    let p = chart(&c, &sk, &kid).await;
    let codings = [Coding {
        system: "example-system".into(),
        code: "e1".into(),
        display: "Aboriginal".into(),
    }];
    submit_payload(
        &c,
        &sk,
        &kid,
        p,
        1,
        ethnicity_assertion_body("Aboriginal", &codings, "patient-stated"),
    )
    .await
    .unwrap();
    let row = c
        .query_one(
            "SELECT facets -> 'codings' -> 0 ->> 'system', facets -> 'codings' -> 0 ->> 'code', provenance \
             FROM patient_demographic WHERE patient_id = $1::text::uuid AND field = 'ethnicity'",
            &[&p.to_string()],
        )
        .await
        .unwrap();
    assert_eq!(row.get::<_, String>(0), "example-system");
    assert_eq!(row.get::<_, String>(1), "e1");
    assert_eq!(
        row.get::<_, String>(2),
        "patient-stated",
        "a reader sees where the answer came from"
    );
}

#[tokio::test]
async fn malformed_codings_are_refused_with_a_legible_message() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk, kid) = setup(&c).await;
    let p = chart(&c, &sk, &kid).await;
    let not_array = "ethnicity facets.codings must be an array when present";
    let no_display = "ethnicity coding must be an object with a non-empty display";
    let empty_part = "ethnicity coding system and code must be non-empty text when present";
    let cases = [
        (serde_json::json!("x"), not_array),
        (
            serde_json::json!([{"system": "s", "code": "c"}]),
            no_display,
        ),
        (serde_json::json!(["x"]), no_display),
        (
            serde_json::json!([{"display": "d", "system": ""}]),
            empty_part,
        ),
    ];
    for (i, (codings, message)) in cases.into_iter().enumerate() {
        let mut payload = ethnicity_assertion_body("Aboriginal", &[], "patient-stated");
        payload["facets"] = serde_json::json!({ "codings": codings });
        let err = submit_payload(&c, &sk, &kid, p, 10 + i as i64, payload)
            .await
            .expect_err("a malformed coding is refused");
        let text = cairn_node::db_diagnosis::legible_db_error(&err);
        assert!(text.contains(message), "case {i}: {text}");
    }
    let mut payload = ethnicity_assertion_body("Aboriginal", &[], "patient-stated");
    payload["facets"] = serde_json::json!({ "codings": null });
    submit_payload(&c, &sk, &kid, p, 20, payload)
        .await
        .expect("codings: null is the same as no codings");
}
