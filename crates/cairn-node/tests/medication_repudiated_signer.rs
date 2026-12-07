//! #1230: a medication sign-off by a since-repudiated key no longer reads as signed.
//!
//! ADR-0093 made a repudiated key's signature count as unsigned on notes and allergies; the
//! medication list's standing vouch (`medication_thread_attestation.stale`, db/034) never asked.
//! A stolen key that signed off a ward list kept every line "signed", and no sign-off offered
//! the lines again. These tests pin the three halves of the fix: the view counts the vouch as
//! stale, the read names WHY (`VouchState::Repudiated`, so the words are not "out of date"),
//! and the next sign-off re-vouches the line. A colleague's sign-off clears it: a list sign-off
//! says "I reviewed this list", which anyone can say afresh, unlike a note's authorship.
//!
//! DB-gated on `$CAIRN_TEST_PG` (a skipped run prints `skipped:`), serialized via
//! `db::test_serial_guard` taken BEFORE connecting. Key material is generated at runtime (house
//! rule 6).
mod common;

use cairn_event::generate_key;
use cairn_medication_view::VouchState;
use cairn_node::db;
use cairn_node::medication::read::list_patient_medications;
use cairn_node::medication::signoff::{sign_off_medication_list, ChartsShown};
use cairn_node::medication::{assert_medication, AssertMedicationInput, AttestParams};
use cairn_node::node_key::NodeKey;
use common::{cs, medication_setup as setup};
use tokio_postgres::Client;
use uuid::Uuid;

/// Strike out `kid` as a superuser would after a theft: rotate its actor onto a fresh key, then
/// repudiate the old one (the order `note_repudiated_signer.rs` and `allergy_overlays.rs` use).
async fn repudiate(c: &Client, kid: &str) {
    const ACTOR: &str =
        "(SELECT actor_id FROM actor_event WHERE signing_key_id = $1 AND op = 'enroll')";
    let (_sk, fresh) = generate_key().unwrap();
    c.execute(
        &format!("SELECT cairn_actor_append({ACTOR}, 'rotate-key', $2, NULL, NULL)"),
        &[&kid, &fresh],
    )
    .await
    .unwrap();
    c.execute(
        &format!("SELECT cairn_actor_append({ACTOR}, 'repudiate', $1, 'console', NULL)"),
        &[&kid],
    )
    .await
    .unwrap();
}

/// The single line's single member's vouch, as the list read hands it to every surface.
async fn vouch_of(c: &Client, patient: Uuid) -> VouchState {
    let list = list_patient_medications(c, patient).await.unwrap();
    assert_eq!(list.rows.len(), 1, "one line on the chart");
    list.rows[0].members[0].vouch.clone()
}

/// The view's own verdict, read directly: the safety answer lives in db/034, not in Rust.
async fn view_stale(c: &Client, med: Uuid) -> bool {
    c.query_one(
        "SELECT stale FROM medication_thread_attestation WHERE medication_id = $1::text::uuid",
        &[&med.to_string()],
    )
    .await
    .unwrap()
    .get(0)
}

#[tokio::test]
async fn a_repudiated_keys_sign_off_counts_as_unsigned_until_someone_signs_again() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk, kid, hsk, hkid) = setup(&c).await;
    let patient = Uuid::now_v7();
    common::submit_registration(&c, &sk, &kid, patient, 0).await;
    let med = assert_medication(
        &mut c,
        &sk,
        &kid,
        "origin-a",
        patient,
        &AssertMedicationInput {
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
        },
        None,
        None,
    )
    .await
    .unwrap();

    // The impostor, holding the clinician's key, signs the list off.
    let impostor = AttestParams {
        human_sk: &hsk,
        human_kid: &hkid,
        basis: None,
        note: None,
    };
    sign_off_medication_list(
        &mut c,
        NodeKey::Full(&sk),
        "origin-a",
        &impostor,
        patient,
        ChartsShown::NoListShown,
    )
    .await
    .unwrap();
    assert_eq!(
        vouch_of(&c, patient).await,
        VouchState::Fresh { by: hkid.clone() }
    );

    repudiate(&c, &hkid).await;
    assert!(
        view_stale(&c, med).await,
        "the view no longer counts the vouch"
    );
    let after = vouch_of(&c, patient).await;
    assert_eq!(after, VouchState::Repudiated { by: hkid.clone() });
    assert!(after.needs_signature(), "sign-off offers the line again");

    // A colleague's review clears it: the newest vouch is theirs, under a standing key.
    let (other_sk, other_kid) = generate_key().unwrap();
    c.execute(
        "SELECT enroll_actor('human', '{\"role\":\"clinician\",\"handle\":\"dr-b\"}', $1)",
        &[&other_kid],
    )
    .await
    .unwrap();
    let colleague = AttestParams {
        human_sk: &other_sk,
        human_kid: &other_kid,
        basis: None,
        note: None,
    };
    let out = sign_off_medication_list(
        &mut c,
        NodeKey::Full(&sk),
        "origin-a",
        &colleague,
        patient,
        ChartsShown::NoListShown,
    )
    .await
    .unwrap();
    assert_eq!(
        out.attested,
        vec![med],
        "the repudiated line is signed again"
    );
    assert!(!view_stale(&c, med).await);
    assert_eq!(
        vouch_of(&c, patient).await,
        VouchState::Fresh { by: other_kid }
    );
}
