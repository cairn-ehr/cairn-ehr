//! #333: the two whole-gesture refusals BETWEEN `sign_off_medication_list`'s two reads.
//!
//! The gesture reads the list twice (once to size its HLC mint, once to decide what to sign)
//! and refuses outright when the two reads disagree about the lines to sign (ADR-0060
//! decision 5) or about the chart set (ADR-0076 decision 3). That refusal is the clinical
//! heart of the verb: the clinician vouched for the list they saw, and signing a different
//! one for them is a silent substitution. Until this file, no test drove either refusal
//! through a database, because the write has to land in a gap a few milliseconds wide.
//!
//! How the gap is held open, with no hook in production code and no timing: the gesture mints
//! its HLCs between the two reads, and `node_hlc_tick()` takes the `hlc_state` row lock
//! (db/007). A second connection holds that row lock in an OPEN transaction, with its own
//! write still uncommitted. The gesture's first read cannot see that write, and its mint then
//! waits on the lock. The test watches `pg_locks` until the gesture's backend is waiting, and
//! only then commits: the write lands and the lock is released in one step, so the second
//! read sees it.
//!
//! Neither test can pass by accident. If the gesture ever waited on a lock BEFORE its first
//! read, the write would land early, both reads would agree, and the gesture would sign and
//! return `Ok` where each test demands the refusal.
//!
//! DB-gated on $CAIRN_TEST_PG, guard-before-connect (see `medication_signoff.rs`'s header).
//! Key material is minted at runtime by `medication_setup` (house rule 6).
mod common;

use cairn_event::SigningKey;
use cairn_node::db;
use cairn_node::medication::signoff::{sign_off_medication_list, ChartsShown, SignOffOutcome};
use cairn_node::medication::{
    assert_medication, attest_thread_in_tx, AssertMedicationInput, AttestParams,
};
use cairn_node::node_key::NodeKey;
use common::{
    attestation_count, cs, medication_setup as setup, submit_link_event, submit_registration,
};
use std::future::Future;
use std::time::Duration;
use tokio_postgres::Client;
use uuid::Uuid;

/// `medication_setup`'s node key + kid, then the human's key + kid.
type Keys = (SigningKey, String, SigningKey, String);

/// What one test needs: the serial guard (held for the test's life), the gesture's own
/// connection on a clean medication database with no links, the connection string for the
/// other connections, and the keys. `None` without `CAIRN_TEST_PG`: a skip, NOT a pass.
async fn open() -> Option<(Client, Client, String, Keys)> {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return None;
    };
    let guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    c.batch_execute("TRUNCATE patient_link, person_member")
        .await
        .unwrap();
    let keys = setup(&c).await;
    Some((guard, c, base, keys))
}

/// One registered chart (#345: the birth act precedes everything recorded about it).
async fn chart(c: &Client, sk: &SigningKey, kid: &str) -> Uuid {
    let p = Uuid::now_v7();
    submit_registration(c, sk, kid, p, 0).await;
    p
}

/// Assert one uncoded active medication on `patient`; returns its thread id.
async fn assert_one(c: &mut Client, sk: &SigningKey, kid: &str, patient: Uuid, term: &str) -> Uuid {
    assert_medication(
        c,
        sk,
        kid,
        "origin-a",
        patient,
        &AssertMedicationInput {
            term,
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
    .unwrap()
}

/// The human vouch every write here is made with: no basis, no note.
fn params<'a>(hsk: &'a SigningKey, hkid: &'a str) -> AttestParams<'a> {
    AttestParams {
        human_sk: hsk,
        human_kid: hkid,
        basis: None,
        note: None,
    }
}

/// Return once backend `pid` is waiting for a lock it has not been granted.
///
/// Read from `pg_locks`, which is live; `pg_stat_activity` is a snapshot a transaction may
/// cache. Polling is not a timing assumption: the loop ends on the observed state, and the
/// bound (about ten seconds) only turns a gesture that never reaches its mint into a failure
/// instead of a hang.
async fn until_waiting_on_a_lock(look: &Client, pid: i32) {
    for _ in 0..1000 {
        let waiting: bool = look
            .query_one(
                "SELECT EXISTS (SELECT 1 FROM pg_locks WHERE pid = $1 AND NOT granted)",
                &[&pid],
            )
            .await
            .unwrap()
            .get(0);
        if waiting {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the sign-off never waited at its HLC mint");
}

/// Run the CLI-form sign-off of `patient`'s list on `c`, and run `land` (the other
/// connection's COMMIT) once the gesture is stuck at its HLC mint, between its two reads.
///
/// The caller must already hold the `hlc_state` row lock on another connection, in the same
/// open transaction as the write `land` commits. `NoListShown` skips the on-screen compare,
/// so a refusal here can only come from the between-reads compares this file is about.
async fn sign_off_with_a_write_landing_between_reads(
    c: &mut Client,
    look: &Client,
    keys: &Keys,
    patient: Uuid,
    land: impl Future<Output = ()>,
) -> anyhow::Result<SignOffOutcome> {
    let pid: i32 = c
        .query_one("SELECT pg_backend_pid()", &[])
        .await
        .unwrap()
        .get(0);
    let (sk, _kid, hsk, hkid) = keys;
    let params = params(hsk, hkid);
    let gesture = sign_off_medication_list(
        c,
        NodeKey::Full(sk),
        "origin-a",
        &params,
        patient,
        ChartsShown::NoListShown,
    );
    tokio::pin!(gesture);
    tokio::select! {
        // A gesture that ends before its mint never reached the gap: say what it returned,
        // instead of polling to the bound and hiding the real error behind a timeout.
        early = &mut gesture => panic!("the sign-off ended before its HLC mint: {early:?}"),
        () = until_waiting_on_a_lock(look, pid) => {}
    }
    land.await;
    gesture.await
}

/// The target-set refusal (ADR-0060 decision 5). Two unsigned lines; between the gesture's
/// two reads someone signs metformin from another terminal. The gesture would now sign a
/// shorter list than the one it sized itself for, so it signs nothing: amlodipine stays
/// unsigned, and metformin carries only the other terminal's signature.
#[tokio::test]
async fn a_line_signed_elsewhere_between_the_two_reads_refuses_the_gesture() {
    let Some((_guard, mut c, base, keys)) = open().await else {
        return;
    };
    let (sk, kid, hsk, hkid) = &keys;
    let patient = chart(&c, sk, kid).await;
    let met = assert_one(&mut c, sk, kid, patient, "metformin").await;
    let aml = assert_one(&mut c, sk, kid, patient, "amlodipine").await;

    let mut other = db::connect(&base).await.unwrap();
    let look = db::connect(&base).await.unwrap();
    let tx = other.transaction().await.unwrap();
    // Minting INSIDE the open transaction is what holds the gesture: the tick's row lock on
    // `hlc_state` is kept until this transaction ends.
    let hlc = db::next_hlc(&tx, "origin-a").await.unwrap();
    attest_thread_in_tx(&tx, &params(hsk, hkid), patient, met, hlc)
        .await
        .unwrap();

    let err = sign_off_with_a_write_landing_between_reads(&mut c, &look, &keys, patient, async {
        tx.commit().await.unwrap()
    })
    .await
    .unwrap_err();

    let said = format!("{err:#}");
    assert!(
        said.contains("the medication list changed while it was being signed"),
        "{said}"
    );
    assert!(
        said.contains(&format!("added: none; removed: {met}")),
        "the refusal names the line that left the list: {said}"
    );
    assert!(said.contains("nothing was signed"), "{said}");
    assert_eq!(
        attestation_count(&c, aml).await,
        0,
        "the refused gesture signed nothing"
    );
    assert_eq!(
        attestation_count(&c, met).await,
        1,
        "metformin carries the other terminal's signature only"
    );
}

/// The chart-set refusal (ADR-0076 decision 3). The list is opened on chart A alone; between
/// the gesture's two reads a link to chart B lands, which would put B's amlodipine on a list
/// nobody reviewed. The gesture signs nothing on either chart, and says the linked charts
/// changed (the more specific diagnosis, checked before the target compare).
#[tokio::test]
async fn a_link_landing_between_the_two_reads_refuses_the_gesture() {
    let Some((_guard, mut c, base, keys)) = open().await else {
        return;
    };
    let (sk, kid, _hsk, _hkid) = &keys;
    let a = chart(&c, sk, kid).await;
    let b = chart(&c, sk, kid).await;
    let met = assert_one(&mut c, sk, kid, a, "metformin").await;
    let aml = assert_one(&mut c, sk, kid, b, "amlodipine").await;

    let other = db::connect(&base).await.unwrap();
    let look = db::connect(&base).await.unwrap();
    // A plain BEGIN, not `Client::transaction`: `submit_link_event` takes a `&Client`. The
    // link event carries its own HLC, so the `hlc_state` row is locked by hand.
    other.batch_execute("BEGIN").await.unwrap();
    other
        .execute("SELECT 1 FROM hlc_state WHERE id FOR UPDATE", &[])
        .await
        .unwrap();
    submit_link_event(&other, sk, kid, a, b, 10, true).await;

    let err = sign_off_with_a_write_landing_between_reads(&mut c, &look, &keys, a, async {
        other.batch_execute("COMMIT").await.unwrap()
    })
    .await
    .unwrap_err();

    let said = format!("{err:#}");
    // This compare's own wording, so the test proves WHICH compare refused.
    assert!(
        said.contains("the linked charts changed while it was being signed"),
        "{said}"
    );
    assert!(said.contains("nothing was signed"), "{said}");
    assert_eq!(attestation_count(&c, met).await, 0, "nothing was signed");
    assert_eq!(
        attestation_count(&c, aml).await,
        0,
        "the joining chart's line, never reviewed, is not signed either"
    );
}
