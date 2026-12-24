//! Reconciliation/separation — link or split TWO `medication_id` threads
//! declared to be the same real drug (§3.3, slice 3; never-merge-always-link).
//! Device-additive; offline-first (no local existence check on either thread).
use crate::node_key::NodeKey;
use cairn_event::medication::{
    reconciliation_body, render_reconciliation_twin, render_separation_twin, separation_body,
    ReconciliationAssertion,
};
use cairn_event::{EventBody, Hlc, SigningKey};
use uuid::Uuid;

const RECONCILIATION_SCHEMA_VERSION: &str = "clinical.medication-reconciliation/1";
const SEPARATION_SCHEMA_VERSION: &str = "clinical.medication-separation/1";

/// Clinician-supplied fields of a reconciliation/separation. `provenance` is
/// required by the floor; the CLI defaults it to "clinician-judgment".
pub struct ReconcileInput<'a> {
    pub provenance: &'a str,
    pub reason: Option<&'a str>,
}

/// Advisory Rust guard mirroring the DB floor: refuse a self-reconcile. The DB
/// floor is the real, unbypassable enforcement.
pub fn validate_distinct_subjects(a: Uuid, b: Uuid) -> anyhow::Result<()> {
    if a == b {
        anyhow::bail!("reconciliation subjects must be two DIFFERENT medication threads");
    }
    Ok(())
}

/// Shared body assembler. `event_type` and `schema_version` select the event type;
/// the payload is identical either way (mirrors identity link/unlink).
#[allow(clippy::too_many_arguments)]
fn build_reconcile_like_body(
    event_type: &str,
    schema_version: &str,
    twin: String,
    event_id: Uuid,
    patient: Uuid,
    payload: serde_json::Value,
    node_kid: &str,
    hlc: Hlc,
) -> EventBody {
    EventBody {
        event_id: event_id.to_string(),
        patient_id: patient.to_string(),
        event_type: event_type.into(),
        schema_version: schema_version.into(),
        hlc,
        t_effective: None,
        signer_key_id: node_kid.into(),
        contributors: serde_json::json!([{"actor_id": node_kid, "role": "recorded"}]),
        payload,
        attachments: vec![],
        plaintext_twin: Some(twin),
        clock_grade: cairn_event::ClockGrade::SelfAsserted,
        safety: None,
    }
}

/// Assemble the signed `clinical.medication-reconciliation.asserted` EventBody. Pure.
pub fn build_reconcile_body(
    event_id: Uuid,
    subject_a: Uuid,
    subject_b: Uuid,
    patient: Uuid,
    input: &ReconcileInput<'_>,
    node_kid: &str,
    hlc: Hlc,
) -> EventBody {
    let sa = subject_a.to_string();
    let sb = subject_b.to_string();
    let a = ReconciliationAssertion {
        subject_a: &sa,
        subject_b: &sb,
        provenance: input.provenance,
        reason: input.reason,
    };
    build_reconcile_like_body(
        "clinical.medication-reconciliation.asserted",
        RECONCILIATION_SCHEMA_VERSION,
        render_reconciliation_twin(&a),
        event_id,
        patient,
        reconciliation_body(&a),
        node_kid,
        hlc,
    )
}

/// Assemble the signed `clinical.medication-separation.asserted` EventBody. Pure.
pub fn build_separate_body(
    event_id: Uuid,
    subject_a: Uuid,
    subject_b: Uuid,
    patient: Uuid,
    input: &ReconcileInput<'_>,
    node_kid: &str,
    hlc: Hlc,
) -> EventBody {
    let sa = subject_a.to_string();
    let sb = subject_b.to_string();
    let a = ReconciliationAssertion {
        subject_a: &sa,
        subject_b: &sb,
        provenance: input.provenance,
        reason: input.reason,
    };
    build_reconcile_like_body(
        "clinical.medication-separation.asserted",
        SEPARATION_SCHEMA_VERSION,
        render_separation_twin(&a),
        event_id,
        patient,
        separation_body(&a),
        node_kid,
        hlc,
    )
}

/// Assert two medication threads are the same real drug. Device-additive when
/// `attest` is `None` (unchanged 1-arg submit door); offline-first (no local
/// existence check on either thread). Returns the event id. When `attest` is `Some`,
/// the reconciliation AND a human responsibility attestation for BOTH subject threads
/// run in ONE transaction (two attestation HLCs, minted up front, one per thread) — a
/// rejected attestation on either thread rolls the WHOLE reconciliation back. `author`
/// is ADR-0053's separable human-authorship overlay (`None` ⇒ device-additive, the
/// node signs and is the sole `recorded` contributor); it is independent of `attest`
/// (who vouches) — see `AuthorParams`.
#[allow(clippy::too_many_arguments)] // signer + node context + patient/2 subjects/input/author/attest, mirrors dose orchestrators
pub async fn reconcile_medications(
    client: &mut tokio_postgres::Client,
    node_sk: &SigningKey,
    node_kid: &str,
    node_origin: &str,
    patient: Uuid,
    subject_a: Uuid,
    subject_b: Uuid,
    input: &ReconcileInput<'_>,
    author: Option<&crate::medication::AuthorParams<'_>>,
    attest: Option<&crate::medication::AttestParams<'_>>,
) -> anyhow::Result<Uuid> {
    validate_distinct_subjects(subject_a, subject_b)?;
    let verb_hlc = crate::db::next_hlc(client, node_origin).await?;
    let event_id = Uuid::now_v7();
    let body = build_reconcile_body(
        event_id, subject_a, subject_b, patient, input, node_kid, verb_hlc,
    );
    submit_reconcile_like(
        client,
        node_sk,
        node_origin,
        body,
        patient,
        subject_a,
        subject_b,
        author,
        attest,
    )
    .await?;
    Ok(event_id)
}

/// Reverse a reconciliation ("actually two different drugs"). Device-additive when
/// `attest` is `None` (unchanged 1-arg submit door); offline-first. Returns the event
/// id. When `attest` is `Some`, the separation AND a human responsibility attestation
/// for BOTH subject threads run in ONE transaction (same shape as
/// `reconcile_medications`) — a rejected attestation on either thread rolls the WHOLE
/// separation back. `author` is ADR-0053's separable human-authorship overlay (`None`
/// ⇒ device-additive, the node signs and is the sole `recorded` contributor); it is
/// independent of `attest` (who vouches) — see `AuthorParams`.
#[allow(clippy::too_many_arguments)]
pub async fn separate_medications(
    client: &mut tokio_postgres::Client,
    node_sk: &SigningKey,
    node_kid: &str,
    node_origin: &str,
    patient: Uuid,
    subject_a: Uuid,
    subject_b: Uuid,
    input: &ReconcileInput<'_>,
    author: Option<&crate::medication::AuthorParams<'_>>,
    attest: Option<&crate::medication::AttestParams<'_>>,
) -> anyhow::Result<Uuid> {
    validate_distinct_subjects(subject_a, subject_b)?;
    let verb_hlc = crate::db::next_hlc(client, node_origin).await?;
    let event_id = Uuid::now_v7();
    let body = build_separate_body(
        event_id, subject_a, subject_b, patient, input, node_kid, verb_hlc,
    );
    submit_reconcile_like(
        client,
        node_sk,
        node_origin,
        body,
        patient,
        subject_a,
        subject_b,
        author,
        attest,
    )
    .await?;
    Ok(event_id)
}

/// ADR-0052 seal-at-write for the TWO-thread verbs (reconcile / separate). The single-
/// thread `sealed_submit::seal_sign_submit` can't express "vouch for both subjects", so
/// the paired shape lives here — shared by both verbs so the seal-then-sign discipline
/// and the atomic two-attestation txn are written once (house rule 4).
///
/// `attest = None`  → device-additive: seal + sign + one 4-arg strict-door submit
///                     (auto-commit).
/// `attest = Some`  → the reconcile/separate event AND a human responsibility
///                     attestation for BOTH subject threads run in ONE transaction (two
///                     HLCs minted up front); a rejected attestation on either thread
///                     rolls the WHOLE operation back.
///
/// `author` (ADR-0053) is applied in BOTH arms: `None` ⇒ device-additive (the node
/// signs, `recorded`-only); `Some` ⇒ the human authors the content event too — the
/// body is rewritten to an `authored`+`recorded` contributor pair and SIGNED by the
/// human key — while custody stays the NODE's regardless (custody is the node's own
/// PROVISIONED unwrap key, never the author's, and `ensure_unwrap_key` verifies it is
/// registered; born-sealed erasability, ADR-0052 / ADR-0066 decision 6).
///
/// `pub` as the two-thread sibling of `seal_sign_submit`: the door for a body the caller
/// has already built. `reconcile_medications` / `separate_medications` are what a verb
/// calls; a test that must hand-build a body (#394's injected safety claim) calls this.
/// It runs no advisory Rust guard of its own (`validate_distinct_subjects` is the verbs'):
/// the floor refuses a self-reconcile whoever built the body (`db/033`). `patient` is used
/// only as the chart a vouch is filed on when this node does not know a subject's thread;
/// the event's own chart is `body.patient_id`.
#[allow(clippy::too_many_arguments)] // signer + node context + body + patient/2 subjects/author/attest
pub async fn submit_reconcile_like(
    client: &mut tokio_postgres::Client,
    node_sk: &SigningKey,
    node_origin: &str,
    body: EventBody,
    patient: Uuid,
    subject_a: Uuid,
    subject_b: Uuid,
    author: Option<&crate::medication::AuthorParams<'_>>,
    attest: Option<&crate::medication::AttestParams<'_>>,
) -> anyhow::Result<()> {
    match attest {
        None => {
            crate::medication::sealed_submit::seal_sign_submit(
                client,
                NodeKey::Full(node_sk),
                body,
                author,
                None,
            )
            .await?;
        }
        Some(params) => {
            // Two attestation HLCs (one per subject thread), minted up front.
            let hlc_a = crate::db::next_hlc(client, node_origin).await?;
            let hlc_b = crate::db::next_hlc(client, node_origin).await?;
            // The SAME prefix the single-thread door runs (`prepare_sealed`), so the two can
            // never drift (#394): the human authors the content event when `author` is
            // present (ADR-0053), the clear §5.9 rung is chosen (ADR-0063), the body is
            // sealed then signed, and the NODE's unwrap key is verified registered — ahead
            // of the txn, so an unprovisioned node is refused before anything is written
            // (ADR-0066 decision 6). No reconcile/separate body carries a drug claim today,
            // so the rung step attaches nothing; a two-thread verb that comes to carry one
            // is coarsened here without having to remember to ask. `event_id` is what the
            // outcome-unknown marker names if the commit below is lost mid-flight (#814).
            let crate::medication::sealed_submit::Prepared {
                event_id,
                signed_bytes,
                dek,
            } = crate::medication::sealed_submit::prepare_sealed(
                &*client,
                NodeKey::Full(node_sk),
                body,
                author,
            )
            .await?;
            let tx = client.transaction().await?;
            tx.execute(
                "SELECT submit_event($1, NULL, NULL, $2)",
                &[&signed_bytes, &dek.as_bytes().as_slice()],
            )
            .await?;
            // Each vouch is filed on the chart ITS thread lives on, not on `patient` (#689).
            // The two usually coincide, but a separation exists to repair a group whose
            // threads sit on DIFFERENT charts; filing both under `patient` would make the
            // strict door refuse the second vouch and roll the whole repair back. Read
            // inside the transaction, after the verb, so it sees the same state the door
            // will judge. Same rule as the medication-list sign-off (signoff.rs).
            let chart_a = thread_chart_in_tx(&tx, subject_a, patient).await?;
            let chart_b = thread_chart_in_tx(&tx, subject_b, patient).await?;
            crate::medication::attest_thread_in_tx(&tx, params, chart_a, subject_a, hlc_a).await?;
            crate::medication::attest_thread_in_tx(&tx, params, chart_b, subject_b, hlc_b).await?;
            tx.commit()
                .await
                .map_err(|e| crate::db_diagnosis::commit_failure(event_id, e.into()))?;
        }
    }
    Ok(())
}

/// The chart medication thread `thread` lives on here (db/031's
/// `cairn_medication_thread_patient`), or `fallback` when this node does not know the thread
/// yet. An unknown thread is allowed to be vouched for (offline-first: the attestation may
/// arrive before the thread), and the floor lets it through, so the caller's chart is as
/// good an answer as any — there is nothing to contradict it.
async fn thread_chart_in_tx(
    tx: &tokio_postgres::Transaction<'_>,
    thread: Uuid,
    fallback: Uuid,
) -> anyhow::Result<Uuid> {
    let known: Option<String> = tx
        .query_one(
            "SELECT cairn_medication_thread_patient($1::text::uuid)::text",
            &[&thread.to_string()],
        )
        .await
        .map_err(|e| {
            crate::db_diagnosis::LocalDbFault::new(
                "reading which chart a medication thread lives on",
                e,
            )
        })?
        .get(0);
    match known {
        Some(s) => Ok(s.parse()?),
        None => Ok(fallback),
    }
}

#[cfg(test)]
mod reconciliation_build_tests {
    use super::*;
    use cairn_event::Hlc;

    fn hlc() -> Hlc {
        Hlc {
            wall: 1_700_000_000_000,
            counter: 0,
            node_origin: "test-node".into(),
        }
    }

    #[test]
    fn build_reconcile_sets_type_schema_twin() {
        let a = Uuid::now_v7();
        let b = Uuid::now_v7();
        let input = ReconcileInput {
            provenance: "clinician-judgment",
            reason: Some("brand vs generic"),
        };
        let body = build_reconcile_body(Uuid::now_v7(), a, b, Uuid::now_v7(), &input, "kid", hlc());
        assert_eq!(
            body.event_type,
            "clinical.medication-reconciliation.asserted"
        );
        assert_eq!(body.schema_version, "clinical.medication-reconciliation/1");
        assert_eq!(body.payload["subject_a"], a.to_string());
        assert_eq!(body.payload["subject_b"], b.to_string());
        assert_eq!(body.payload["provenance"], "clinician-judgment");
        assert_eq!(body.contributors[0]["role"], "recorded");
        assert!(body.t_effective.is_none());
        assert!(body
            .plaintext_twin
            .as_deref()
            .unwrap()
            .contains("Reconciled"));
    }

    #[test]
    fn build_separate_sets_type_schema_twin() {
        let a = Uuid::now_v7();
        let b = Uuid::now_v7();
        let input = ReconcileInput {
            provenance: "clinician-judgment",
            reason: None,
        };
        let body = build_separate_body(Uuid::now_v7(), a, b, Uuid::now_v7(), &input, "kid", hlc());
        assert_eq!(body.event_type, "clinical.medication-separation.asserted");
        assert_eq!(body.schema_version, "clinical.medication-separation/1");
        assert!(body
            .plaintext_twin
            .as_deref()
            .unwrap()
            .contains("Separated"));
    }

    #[test]
    fn distinct_subjects_guard() {
        let a = Uuid::now_v7();
        assert!(validate_distinct_subjects(a, Uuid::now_v7()).is_ok());
        assert!(validate_distinct_subjects(a, a).is_err());
    }
}
