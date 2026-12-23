//! #495 and #500 — ADR-0026 decision 1 promises three things about a restored node's
//! CLINICAL tier. This file holds each promise against what is actually built, so a gap is
//! loud instead of invisible.
//!
//! **When this file was written all three were FALSE.** Two have since moved. ADR-0066
//! closed the CUSTODY one (#495 — the node's unwrap key is an independent keypair that rides
//! the sealed export). The clinical-log one closed in two halves: #500 slice 2c made the
//! medium CARRY the record with its custody, and #554 slice 2d made a restore READ it back.
//! Promise 2 still has no subject at all (see below), so this file is a MIX — several tests
//! are GUARANTEES SCOPED TO ONE HALF rather than to a whole promise. Every test below says in
//! its own doc which it is, and — where it is a half — which half. Read that before changing
//! one, and before quoting one as evidence a promise holds.
//!
//! # The three promises
//!
//! ADR-0026 (`docs/spec/decisions/0026-node-durability-and-disaster-recovery.md`)
//! decision 1 states the honest guarantee for total hardware loss of a **solo** node,
//! restored from the sealed medium plus its recovery secret:
//!
//! > the **clinical event log survives** (verified on apply; RPO = last stream to the
//! > medium); … **node-default data-at-rest keys survive** (else every ordinary body is
//! > noise, and a solo node has no peer to re-supply them); **sealed-episode DEKs survive
//! > minus any erased ones**
//!
//! and decision 2 says *"Clinical events back up as a cold peer."*
//!
//! **"Solo" is load-bearing, and every claim in this file is scoped to it.** A FEDERATED
//! node that re-peers after a restore DOES recover custody: the serve arm re-wraps each
//! DEK against the puller's CURRENT unwrap cert (`cairn-sync`'s `rewrap_custody_for_peer`,
//! gated on the node-plane trust set since #231). ADR-0026 words the promise the way it
//! does for exactly that reason — the deployment with no such rescue is the solo clinic it
//! opens by naming, the one for which *"replication provides zero durability"*.
//!
//! # What is actually built
//!
//! - **FIXED, in two halves (#500 slice 2c, then #554 slice 2d).** `backup::backup_to`
//!   captures BOTH planes onto an append-only CAIRNB3 medium, the clinical one with
//!   per-record custody (2c — the record reaches the medium); and `restore` reads that plane
//!   back through `backup::clinical_plane_records` + `restore::clinical::apply_clinical_plane`
//!   (2d — the record comes home). `node_plane_events` is UNCHANGED and still returns the
//!   federation plane alone: 2d added a reader beside it rather than widening it, which is
//!   what keeps a federation record's fate independent of a clinical segment's chain.
//!
//!   **The scope that still matters when quoting this.** Rows and custody coming back is not
//!   the same claim as a body OPENING — a double-wrapped `event_dek` row is present,
//!   well-formed and the right length. `restore_reads_the_clinical_plane.rs` is the file that
//!   decrypts a real body back to its twin text, and it is the one to cite.
//! - Restore still mints a **fresh signing key** (ADR-0026 decision 4, "the private signing
//!   key is never backed up"): `restore.rs` orchestrates the apply and the supersede,
//!   `main.rs` owns the minting. What ADR-0066 CHANGED is the consequence. The X25519
//!   unwrap secret used to be HKDF-derived from that seed (ADR-0052 decision 4), so a fresh
//!   seed meant a fresh unwrap secret and every inherited `event_dek` row was noise. It is
//!   now an **independent** keypair in its own `<key>.unwrap` keystore file (decision 1)
//!   that rides the sealed export (decision 3), so identity may die with the disk while
//!   custody survives it. `cairn_event::seal::derive_unwrap_secret` survives only as
//!   ADR-0066 decision 5's one-time MIGRATION for nodes provisioned before it.
//! - `localstate::LocalState` reserves `node_default_deks` and `episode_deks`.
//!   `localstate_read::read_local_state` now fills `episode_deks` from `event_dek` (minus
//!   every target named in `erasure_shred_log` — ADR-0066 decision 7) and carries the
//!   unwrap secret itself in a third slot. `node_default_deks` stays empty, and
//!   LEGITIMATELY so: promise 2 has **no subject** — no node-default data-at-rest keystore
//!   exists anywhere in the built system for it to export. Task 11 (#500) added a FOURTH
//!   filled slot, `actor_registry`, so the export carries what `actor_current` needs to let a
//!   restored node apply the custody it just inherited — and since #554 slice 2d
//!   `apply_local_state` INSTALLS those rows through `restore_actor_registry` (db/052). That
//!   step is not optional bookkeeping: without it the apply door refuses this node's own
//!   history with *"signer … is not an enrolled, non-revoked actor"*, which is the
//!   zero-patients outcome wearing a different costume.
//!
//! # Why the (former) custody gap was honest history rather than an oversight
//!
//! `localstate.rs`'s own header declared the deferral: *"the federation-node tier has no
//! clinical surface yet, so the bundle is empty … the clinical tier fills later via
//! additive evolution."* That was **true when slice D was written**. It expired when
//! ADR-0052 made every clinical body born-sealed, and nothing re-opened it — while
//! ROADMAP went on recording slices A–D as ✓ done. The precondition is the thing that
//! rotted, not the code.
//!
//! # Why a PIN, where one is still used
//!
//! For an unfixed defect the obvious TDD move is a red test stating the promise. This
//! crate has no `#[ignore]` anywhere and a permanently-red test would block the gate for
//! every unrelated change, so an unfixed promise follows the repo's existing "pinned count"
//! idiom instead: **assert what is true today, name the inversion the fix owes, and the
//! guard failing IS the guard working.**
//!
//! # What each test is now
//!
//! - [`the_export_carries_the_unwrap_secret_and_the_surviving_dek`] — **GUARANTEE, EXPORT
//!   HALF ONLY** (#495, ADR-0066 decision 3). It replaced the pin that asserted the export
//!   carried no DEK at all. It stays green; if it reddens, custody stops reaching the export.
//!   It says nothing about the RESTORE half, which is decision 4 and is not built — see its
//!   own doc before quoting it as "the DR guarantee holds".
//! - [`export_carries_the_survivors_dek_and_never_the_shredded_ones`] — **HALF
//!   GUARANTEE, HALF PROHIBITION**, and that asymmetry is the whole point: the survivor's
//!   custody must travel, the shredded event's must never. The prohibition was written
//!   while it was still vacuous and became load-bearing on the exact commit that inverted
//!   its sibling.
//! - [`the_export_filter_drops_a_custody_row_the_shred_log_forbids`] — **DEFENCE IN DEPTH**,
//!   and the only test that can fire the producer's `erasure_shred_log` filter at all. It
//!   stages a state the production doors cannot produce, and its own doc explains why that
//!   deliberate exception to this suite's rules is the point rather than a shortcut.
//! - [`medium_carries_both_planes`] — **GUARANTEE, CAPTURE HALF ONLY** (#500 slice 2c). It
//!   replaced the pin that asserted the medium carried no clinical event at all, on the
//!   commit that made that false. It says nothing about the RESTORE half, which is slice 2d
//!   and is not built; read its own doc before quoting it as "#500 is fixed".
//! - [`nothing_yet_restores_a_clinical_event_from_a_medium`] — **PIN, the RESTORE half**,
//!   and the sibling of the one above. It is what keeps #500 open in code rather than only
//!   in prose: the record reaches the medium and nothing reads it back. Slice 2d reddens it,
//!   and that is the guard working — INVERT it then, never delete it.
//! - [`local_state_producers_are_the_two_named_constructors`] — a producer COUNT guard over
//!   the source text of EVERY crate's `src/`; it moved from 1 to 2 when the DB-reading
//!   producer landed, and reddens at 3 wherever a third appears. #511 changed WHERE the two
//!   live (both are named constructors in `localstate.rs` now; the DB reader CALLS one
//!   instead of being one) without changing the count or the property.
//! - [`a_restored_nodes_fresh_seed_cannot_open_a_pre_restore_sealed_body`] — **MECHANISM**,
//!   not a pin, and it says so in its own doc: it describes what a fresh seed does to a
//!   derived secret, which is unchanged and is now migration-only territory.
//!
//! DB-gated on `$CAIRN_TEST_PG`; the two pure tests always run. The skip is itself
//! guarded — `tests/db_gate_actually_ran.rs` derives its required-variable set from these
//! sources, so an unattended run with no `$CAIRN_TEST_PG` FAILS the crate unless
//! `CAIRN_ALLOW_DB_SKIP` is set affirmatively (#450). Key material is derived at runtime,
//! never a literal (house rule 6).

use cairn_event::keys::Secret32;
use cairn_event::seal::{
    derive_unwrap_secret, seal_event_payload, seal_stub_twin, unwrap_dek, unwrap_public,
};
use cairn_event::{sign, EventBody, Hlc, SigningKey};
use cairn_node::localstate::{
    actor_registry_row_from_cbor, episode_dek_from_cbor, read_local_state, ActorRegistryRow,
    EpisodeDek, LocalState,
};
use cairn_node::{backup, db, identity};
use tokio_postgres::Client;
use uuid::Uuid;

// Shared scaffolding, for `submit_registration` (since #345 the first event on a chart must
// be its registration) and for `medication_setup`, which owns the truncation list this
// suite needs — see `provisioned_clinic`.
mod common;

// The shared source walk, for the one guard that inspects code text rather than a database.
#[path = "common/sources.rs"]
mod sources;

fn cs() -> Option<String> {
    std::env::var("CAIRN_TEST_PG").ok()
}

/// Bring the database to the state a real solo clinic node is in the moment before its
/// disk dies: a provisioned node identity (so `node_event` is NON-EMPTY — see the
/// anti-vacuity note in [`medium_carries_both_planes`]),
/// an enrolled actor, and a registered unwrap key.
///
/// The truncation is delegated to `common::medication_setup` rather than copied: it is the
/// canonical list, and it also sweeps the medication PROJECTION tables, which have no FK to
/// `event_log` and so survive a `TRUNCATE … CASCADE` from it. A local copy of only the
/// core-table half (the shape this suite first shipped with) leaves a `medication_statement`
/// row behind on every run of a shared, serialized database. #340 gave the shared list one
/// source (`common::MEDICATION_PROJECTION_TABLES`), and #1423 tracks the setups that still keep
/// their own; this suite deliberately joins the shared one rather than adding another.
///
/// `medication_setup` registers the node's single X25519 unwrap key from the DEVICE key, so
/// this function provisions the node identity with that SAME key. That is not incidental
/// tidiness — the coupling between the node's signing seed and its unwrap secret is the
/// whole subject of [`a_restored_nodes_fresh_seed_cannot_open_a_pre_restore_sealed_body`],
/// and a fixture that split them would not be modelling the node under test.
async fn provisioned_clinic(c: &Client) -> (SigningKey, String) {
    db::reset_node_federation_tables(c).await.unwrap();
    let (sk, kid, _sk_human, _kid_human) = common::medication_setup(c).await;

    // The node's federation identity — this is what the backup medium DOES carry.
    identity::provision(c, &sk, &kid, "solo-clinic", "127.0.0.1:7931")
        .await
        .unwrap();

    (sk, kid)
}

/// Build a sealed `clinical.medication.asserted` body plus the DEK the strict door needs.
/// Mirrors `seal_submit.rs`'s fixture — a real born-sealed body, not a hand-built row, so
/// the `event_dek` custody these tests read is produced by the production door.
fn sealed_assert_body(node_kid: &str, patient: Uuid, hlc: Hlc) -> (EventBody, Secret32) {
    let event_id = Uuid::now_v7().to_string();
    let payload = serde_json::json!({
        "medication_id": Uuid::now_v7().to_string(),
        "substance": {"term": "amoxicillin"},
        "info_source": "patient",
    });
    let twin = format!("amoxicillin — asserted for {patient}");
    let (container, dek) = seal_event_payload(&payload, &twin, &event_id).unwrap();
    let body = EventBody {
        event_id,
        patient_id: patient.to_string(),
        event_type: "clinical.medication.asserted".into(),
        schema_version: "clinical.medication/1".into(),
        hlc,
        t_effective: None,
        signer_key_id: node_kid.into(),
        contributors: serde_json::json!([{"actor_id": node_kid, "role": "recorded"}]),
        payload: container,
        attachments: vec![],
        plaintext_twin: Some(seal_stub_twin("clinical.medication.asserted")),
        clock_grade: cairn_event::ClockGrade::SelfAsserted,
        safety: None,
    };
    (body, dek)
}

/// Submit ONE real born-sealed clinical event on a fresh chart through the strict door.
/// Returns its `event_id` and its signed bytes (the exact bytes a backup medium would have
/// to carry for the clinical log to survive).
///
/// ANTI-VACUITY, and the reason this helper does more than submit: `.execute()` discards
/// `submit_event`'s return value, and the door's `event_log` INSERT is `ON CONFLICT DO
/// NOTHING`, so "no error" is an invariant of a distant door rather than evidence visible
/// here. Every assertion in this file about what the medium and the export do NOT carry is
/// worthless unless the thing they should carry genuinely exists — so this reads the row
/// back before returning.
async fn author_sealed_clinical_event(c: &Client, sk: &SigningKey, kid: &str) -> (String, Vec<u8>) {
    let patient = Uuid::now_v7();
    common::submit_registration(c, sk, kid, patient, 0).await;

    let hlc = db::next_hlc(c, "test-node").await.unwrap();
    let (body, dek) = sealed_assert_body(kid, patient, hlc);
    let event_id = body.event_id.clone();
    let signed = sign(&body, sk).unwrap();
    c.execute(
        "SELECT submit_event($1, NULL, NULL, $2)",
        &[&signed.signed_bytes, &dek.as_bytes().as_slice()],
    )
    .await
    .expect("a sealed body with its DEK is admitted");

    let landed: Vec<u8> = c
        .query_one(
            "SELECT signed_bytes FROM event_log WHERE event_id = $1::text::uuid",
            &[&event_id],
        )
        .await
        .expect(
            "anti-vacuity: the event must genuinely BE in event_log, or its absence \
                 from the medium and the export proves nothing",
        )
        .get(0);
    assert_eq!(
        landed, signed.signed_bytes,
        "the log holds the exact bytes this test will look for"
    );

    (event_id, signed.signed_bytes)
}

/// **Promise 1's CAPTURE HALF — "the clinical event log survives" — is now TRUE (#500 slice
/// 2c Task 9).** This is the INVERSION of the pin that used to stand here, which asserted
/// that the medium carried the federation plane and no clinical event at all.
///
/// ⚠️ **Read the scope before quoting this as "#500 is fixed", because the unscoped sentence
/// is still false.** What this proves is that the record REACHES the medium — the writer's
/// half, which is all slice 2c claims. Nothing yet reads a clinical event BACK: `restore`
/// and `verify-backup` both go through `backup::node_plane_events`, which returns the
/// federation plane only, on purpose (slice 2d owns the other half). Its sibling half —
/// *"and nothing yet restores one"* — is pinned in this same file by
/// `nothing_yet_restores_a_clinical_event_from_a_medium`, which Task 13 added; the limit is
/// enforced by a test, not merely asserted by this comment. (An earlier version of this
/// paragraph said the opposite, and was left standing after the pin landed — the shape that
/// invites a later session to rebuild work that already exists.)
///
/// ANTI-VACUITY, on both sides, inherited from the pin this replaced:
/// `author_sealed_clinical_event` reads its event back out of `event_log` before returning,
/// so the bytes looked for below genuinely exist; and the FEDERATION plane is asserted to be
/// complete too, so "the clinical event is on the medium" cannot be satisfied by a writer
/// that captured the clinical plane and dropped the federation one — which would have
/// destroyed the half of disaster recovery that already worked.
///
/// The assertion is taken on the medium FILE `backup_to` actually writes, never on
/// `read_event_set`'s return value. That distinction mattered in BOTH directions: the pin
/// this replaced checked both seams because a fix might have touched only one, and now
/// `read_event_set` is no longer on the write path at all (see its doc), so an assertion
/// about it would say nothing whatever about the backup. It survives below only as the
/// reference spelling of *"the federation event set, according to the database"* — the thing
/// the medium's node plane is compared against.
#[tokio::test]
async fn medium_carries_both_planes() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk, kid) = provisioned_clinic(&c).await;
    let (_event_id, clinical_bytes) = author_sealed_clinical_event(&c, &sk, &kid).await;

    // The federation event set as the DATABASE holds it — the reference the medium's node
    // plane is checked against below. Non-empty because the node was provisioned first.
    let federation = backup::read_event_set(&c).await.unwrap();
    assert!(
        !federation.is_empty(),
        "the node was provisioned, so there must be at least a genesis event — an empty \
         federation set would make the comparison below vacuous"
    );

    let tmp = tempfile::tempdir().unwrap();
    let medium_path = tmp.path().join("cairn.medium");
    let health_path = tmp.path().join("backup-status.json");
    backup::backup_to(&c, &medium_path, &health_path, 0, Some((&sk, &kid)))
        .await
        .expect("the backup ceremony succeeds");

    let image = cairn_node::medium::parse_any(&std::fs::read(&medium_path).unwrap())
        .expect("the medium `backup_to` wrote must parse");

    // PROMISE 1, CAPTURE HALF. The clinical event is on the medium — and so is the key that
    // opens it. ADR-0052 makes every clinical body born-sealed, so ciphertext without its
    // custody would restore as noise while every surface reported success: the same
    // composite untruth #500 is about, one level down.
    let clinical = clinical_records(&image);
    let found = clinical
        .iter()
        .find(|r| r.signed_bytes == clinical_bytes)
        .expect(
            "#500 slice 2c: the medium FILE `backup_to` writes — the artifact the operator \
             carries off-site — must carry the clinical event. ADR-0026 decision 1 says the \
             clinical event log survives a restore and decision 2 says clinical events back \
             up as a cold peer.",
        );
    assert!(
        found.dek_wrapped.is_some(),
        "and its custody must travel with it, or a restored solo clinic inherits ciphertext \
         it can never open (ADR-0066)"
    );

    // ANTI-VACUITY / TRIPWIRE, the inverse of the equality that used to stand here: the
    // medium's NODE plane must still be the `node_event` set exactly. Widening the medium
    // was the point of this slice; NARROWING it — losing the federation plane while gaining
    // the clinical one — would be a silent regression of the working half of DR, and nothing
    // else in this file would notice.
    assert_eq!(
        backup::node_plane_events(&image).unwrap(),
        federation,
        "the medium's federation plane must still be the `node_event` set exactly, in order"
    );
}

/// Every record a parsed medium carries on the CLINICAL plane, in file order.
///
/// One spelling for the two tests here that ask what the clinical plane holds. It panics on
/// a legacy image rather than returning an empty list, and that choice is the point: both
/// callers back up through `backup_to`, so a CAIRNB2 container here would mean the WRITER
/// regressed — and an empty `Vec` would let "no clinical record on the medium" pass as an
/// ordinary result instead of the loud failure it is.
fn clinical_records(image: &cairn_node::medium::MediumImage) -> Vec<&cairn_medium::MediumRecord> {
    match image {
        cairn_node::medium::MediumImage::V3(m) => m
            .segments
            .iter()
            .filter(|s| s.plane == cairn_node::medium::Plane::Clinical)
            .flat_map(|s| s.records.iter())
            .collect(),
        cairn_node::medium::MediumImage::Legacy(_) => {
            panic!("a capture must leave a CAIRNB3 medium, never a legacy container")
        }
    }
}

/// **Promise 1's RESTORE HALF — the sibling of [`medium_carries_both_planes`], and now a
/// GUARANTEE.** This is the INVERSION of the pin that stood here between slices 2c and 2d,
/// which asserted that a node restored from a medium demonstrably carrying the clinical
/// record came up with zero clinical events and zero custody rows. #554 slice 2d made that
/// false; the pin went red, which is what a pin going red means, and it was inverted rather
/// than deleted — exactly as `medium_carries_both_planes` inverted the pin before it.
///
/// **What it now guarantees:** the clinical record and its custody come BACK. It reddens if
/// the read half regresses — a reader narrowed back to the federation plane, an apply that
/// stops inserting custody, a ceremony reordered so the door has no key to wrap to.
///
/// **The scope, because the unscoped sentence is still wrong.** What this proves is that
/// records and custody rows land. It does NOT prove a restored body OPENS — a double-wrapped
/// `event_dek` row is present, well-formed and exactly the right length, so every count here
/// would agree while every chart in the clinic was permanently unreadable. That assertion
/// lives in `restore_reads_the_clinical_plane.rs`, which decrypts a real body back to its
/// twin text, and it is the one to quote when someone asks whether disaster recovery works.
///
/// It is still taken at BOTH seams, because either alone can be satisfied for the wrong
/// reason:
///
/// 1. **The reader's selection, UNCHANGED.** `backup::node_plane_events` still returns the
///    federation plane exactly, and this equality still stands — slice 2d added
///    `clinical_plane_records` beside it rather than widening it (design §5.1). Asserted as
///    an EQUALITY rather than as "the clinical bytes are absent", so a reader that returned
///    nothing at all could not pass. **This leg did not invert and must not be made to.**
/// 2. **The end-to-end outcome, INVERTED.** The clinical tier is wiped — a fresh
///    disaster-recovery machine holds no clinical row — the export's custody key and actor
///    registry are restored, and then the medium's clinical plane is applied. The rows and
///    their custody come back.
///
/// ANTI-VACUITY, in this order and for this reason: the medium is proven to carry the
/// clinical record and its custody FIRST; the federation set is proven non-empty; and the
/// federation restore is proven to have really run BEFORE the clinical tier is examined.
#[tokio::test]
async fn a_clinical_event_restores_from_a_medium() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk, kid) = provisioned_clinic(&c).await;
    let (_event_id, clinical_bytes) = author_sealed_clinical_event(&c, &sk, &kid).await;

    let federation = backup::read_event_set(&c).await.unwrap();
    assert!(
        !federation.is_empty(),
        "the node was provisioned, so the federation set holds at least a genesis — an \
         empty one would make both legs below vacuous"
    );

    let tmp = tempfile::tempdir().unwrap();
    let medium_path = tmp.path().join("cairn.medium");
    let health_path = tmp.path().join("backup-status.json");
    backup::backup_to(&c, &medium_path, &health_path, 0, Some((&sk, &kid)))
        .await
        .expect("the backup ceremony succeeds");
    let image = cairn_node::medium::parse_any(&std::fs::read(&medium_path).unwrap())
        .expect("the medium `backup_to` wrote must parse");

    // ANTI-VACUITY. The record and its key really ARE on this medium, so everything below is
    // a statement about the RESTORE path rather than about a medium with nothing to restore.
    let carried = clinical_records(&image)
        .into_iter()
        .find(|r| r.signed_bytes == clinical_bytes)
        .expect("the medium must carry the clinical event — slice 2c's own guarantee");
    assert!(
        carried.dek_wrapped.is_some(),
        "and its custody, so a restore that DID read it would have something openable"
    );

    // LEG 1 — the reader's selection, and it did NOT change in slice 2d. Equality, not mere
    // absence: a `node_plane_events` that returned an empty list would satisfy "the clinical
    // bytes are not in here" while having destroyed the half of disaster recovery that
    // already works. 2d added `clinical_plane_records` BESIDE this function rather than
    // widening it (design §5.1), so this equality stands exactly as the pin left it.
    let restored_stream = backup::node_plane_events(&image).unwrap();
    assert_eq!(
        restored_stream, federation,
        "the stream `restore` reads for the FEDERATION plane is that plane exactly. Slice \
         2d reads the clinical plane through a separate function; if this equality ever \
         breaks, the two readers have been merged and a federation record's fate now \
         depends on a clinical segment's chain."
    );

    // The dead node's export, read while the node is still alive — its custody key and its
    // ACTOR REGISTRY, both of which the clinical apply below cannot proceed without.
    let unwrap_secret = derive_unwrap_secret(&Secret32::from_bytes(sk.to_bytes()));
    let bundle = read_local_state(&c, Some(&unwrap_secret))
        .await
        .expect("a live node's export is readable");
    let clinical_plane =
        backup::clinical_plane_records(&image).expect("the clinical reader (slice 2d)");
    assert!(
        !clinical_plane.is_empty(),
        "anti-vacuity: the reader must return something, or the guarantee below is a \
         statement about an empty set"
    );

    // LEG 2 — the end-to-end outcome. Wipe the clinical tier: a disaster-recovery machine
    // has a fresh database, and without this the counts below would merely re-observe the
    // rows this test's own fixture wrote. The list mirrors `common::medication_setup`'s
    // clinical half (that function owns the canonical list; this is the subset a restore
    // could plausibly repopulate).
    c.batch_execute(
        "TRUNCATE event_log, event_dek, event_clear, erasure_shred_log, patient_chart CASCADE",
    )
    .await
    .expect("wiping the clinical tier, as a fresh DR machine would have it");
    // And un-enrol it: the self-trusting restore door fails closed once a genesis exists.
    db::reset_node_federation_tables(&c).await.unwrap();
    // …and clear the actor registry, which a fresh DR machine also has none of. `actor_event`
    // is append-only (db/004 refuses DELETE by trigger), so the trigger comes off for the
    // duration — a test-fixture act, never something a node does. The door's own set-shaped
    // fence is what protects a real registry, and it is pinned in db/tests/052.
    c.batch_execute(
        "ALTER TABLE actor_event DISABLE TRIGGER actor_event_no_update;
         DELETE FROM actor_event;
         ALTER TABLE actor_event ENABLE TRIGGER actor_event_no_update;
         DELETE FROM sync_quarantine;",
    )
    .await
    .expect("clearing the registry, as a fresh DR machine would have it");

    let applied = cairn_node::restore::apply_medium(&c, &restored_stream)
        .await
        .expect("the restore door applies the medium's federation plane");
    assert_eq!(
        applied,
        federation.len(),
        "anti-vacuity: the restore really processed the whole federation stream"
    );
    let node_events: i64 = c
        .query_one("SELECT count(*) FROM node_event", &[])
        .await
        .unwrap()
        .get(0);
    assert!(
        node_events > 0,
        "anti-vacuity: the restore genuinely landed rows — the federation tier came back, \
         so the empty clinical tier below is a fact about the clinical plane and not about \
         a restore that silently did nothing"
    );

    // The rest of the ceremony, in design §3's order. Custody and the actor registry precede
    // the clinical apply for two different reasons, and BOTH are load-bearing: the door wraps
    // each DEK to the REGISTERED public half (so custody first), and every apply door
    // resolves its author through `actor_current` (so the registry first). `finalize_identity`
    // would run after this, last, so a failure here leaves a database that is still
    // restorable from the same medium.
    let keydir = tempfile::tempdir().unwrap();
    cairn_node::localstate::apply_local_state(
        &c,
        &bundle,
        &cairn_node::localstate::CustodyKeyDestination::Plaintext {
            path: &keydir.path().join("restored.key.unwrap"),
        },
    )
    .await
    .expect("the dead node's custody key and actor registry re-enter");

    let clinical = cairn_node::restore::clinical::apply_clinical_plane(
        &c,
        &clinical_plane,
        Some(&unwrap_secret),
    )
    .await
    .expect("the clinical plane applies");
    assert_eq!(
        clinical.penned(),
        0,
        "nothing on this medium should be refused: {:?}",
        clinical.refusals
    );

    // THE GUARANTEE, inverted from the pin that stood here. A node restored from a medium
    // that provably HOLDS the clinical record comes up holding it too.
    let clinical_rows: i64 = c
        .query_one("SELECT count(*) FROM event_log", &[])
        .await
        .unwrap()
        .get(0);
    assert!(
        clinical_rows > 0,
        "GUARANTEES #554: a clinical event RESTORES from a medium. This assertion was the \
         pin `nothing_yet_restores_a_clinical_event_from_a_medium`, inverted — never \
         deleted — when slice 2d turned it red. If it goes red again the read half has \
         regressed and a solo clinic is back to restoring zero patients."
    );
    let custody_rows: i64 = c
        .query_one("SELECT count(*) FROM event_dek", &[])
        .await
        .unwrap()
        .get(0);
    assert!(
        custody_rows > 0,
        "GUARANTEES #554: and its custody comes back with it. Rows without custody would be \
         ciphertext in a node that `finalize_identity` then fences, with no peer to \
         re-serve the keys — which is the zero-patients outcome wearing a different costume. \
         That these rows OPEN is asserted in `restore_reads_the_clinical_plane.rs`; this \
         count cannot tell a correct key from a double-wrapped one."
    );
}

/// **Promise 3's EXPORT HALF — "sealed-episode DEKs survive" — is now true (#495,
/// ADR-0066 decision 3).** This is the guarantee test that replaced the pin asserting the
/// export carried nothing.
///
/// ⚠️ **Scoped deliberately, because the unscoped sentence would still be false.** What this
/// test proves is that the custody and the key to open it REACH the export — the half
/// ADR-0066 decision 3 owns. Decision 4 (a restored node ADOPTS the exported unwrap key) has
/// since landed too, and is pinned in `restore_inherits_custody.rs` — so the KEY now survives
/// a restore end-to-end. The wrapped `event_dek` ROWS still do not: they are carried across
/// and counted, but not inserted, because nothing yet RESTORES a clinical event for them to be
/// custody of (**#500** — the medium carries them since slice 2c; the restore door does not
/// read them, which is slice 2d). Writing "promise 3 is now TRUE" here would be a
/// freshly-minted version of the expired-precondition claim this whole suite exists to catch.
///
/// The sealed local-state export (ADR-0026 slice D) is the only artifact that can carry key
/// material off a dying node. ADR-0066 decision 3 rides the node's INDEPENDENT unwrap
/// secret in it beside the `event_dek` custody rows, so a restored solo clinic inherits both
/// halves of the pair it needs: the wrapped DEKs, and the one secret that opens them.
///
/// ANTI-VACUITY, inherited from the pin this replaced and then strengthened:
///
/// 1. The node is provisioned and the sealed event is authored through the **production
///    door** (`submit_event` with its DEK), so `event_dek` genuinely holds an openable
///    wrapped DEK before the export is built — the test never writes one itself.
/// 2. The happy path is asserted **first** (the secret is carried, and it is this node's
///    byte for byte), so a later failure cannot pass for the wrong reason.
/// 3. The carried secret is checked to actually **open** the carried DEK. Anything less —
///    a presence check, a length check — would prove transport, not recovery, and a
///    well-shaped meaningless blob would sail through it.
#[tokio::test]
async fn the_export_carries_the_unwrap_secret_and_the_surviving_dek() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk, kid) = provisioned_clinic(&c).await;
    let (event_id, _bytes) = author_sealed_clinical_event(&c, &sk, &kid).await;

    // `provisioned_clinic` registers this node's unwrap key by DERIVING it from the signing
    // seed — the ADR-0066 decision 5 migration shape, which is what the shared medication
    // fixture models. So the secret a real operator would load from `<key>.unwrap` is, for
    // this node, exactly the derived one; deriving it here is how the test gets hold of the
    // same secret the production door wrapped every DEK to.
    let node_secret = derive_unwrap_secret(&Secret32::from_bytes(sk.to_bytes()));
    // Passed as `&Secret32` directly since #511. (Two earlier comments here argued about how
    // to spell a `Zeroizing<[u8; 32]>` deref so it read as the `&[u8; 32]` the signature
    // wanted; there is no wrapper to reach through any more, and no coercion to explain.)
    let exported = read_local_state(&c, Some(&node_secret))
        .await
        .expect("export must succeed");

    let carried = exported
        .unwrap_secret()
        .expect("ADR-0066: the export must carry the node's unwrap secret");
    assert_eq!(
        carried, &node_secret,
        "the carried secret must be this node's, byte for byte"
    );

    let deks: Vec<EpisodeDek> = exported
        .episode_deks()
        .iter()
        .map(|b| episode_dek_from_cbor(b).unwrap())
        .collect();
    let mine = deks
        .iter()
        .find(|d| d.event_id == event_id)
        .expect("the sealed event's custody must be in the export");

    // The whole point: the carried secret opens the carried DEK. Anything less proves
    // transport, not recovery.
    unwrap_dek(&mine.dek_wrapped, carried)
        .expect("the exported secret must open the exported custody row");

    // Promise 2 is UNPINNABLE from the export side, and the reason IS the finding: there
    // is no node-default data-at-rest keystore anywhere in the built system (the only
    // `node_default` in the tree is the empty slot itself). So an assertion that the slot
    // is empty could never redden — not even after a complete fix — and asserting it would
    // be exactly the vacuous guard this file exists to avoid. What IS observable is the
    // absence of the store, so that is what is asserted.
    let node_default_store: i64 = c
        .query_one(
            "SELECT count(*) FROM information_schema.tables \
             WHERE table_schema = 'public' AND table_name LIKE '%node_default%'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        node_default_store, 0,
        "PINS #495: promise 2 (\"node-default data-at-rest keys survive\") has no subject — \
         no node-default keystore exists to be exported. When one is built, this assertion \
         must be INVERTED and `exported.node_default_deks` pinned the way episode_deks is \
         above."
    );
}

/// **The actor registry's own behavioural guard — the one `episode_deks` already had
/// (`the_export_filter_drops_a_custody_row_the_shred_log_forbids`) and the registry, until
/// this fix round, did not (Task 11 / #500 review finding I1).**
///
/// Before this test, NOTHING with real DB behaviour touched `LocalState::actor_registry`:
/// `localstate_wire_pins.rs` never opens a connection, and this file's own producer-count
/// guard only counts constructions and greps for a call NAME — it would stay green if
/// `localstate_read.rs` built the query and then threw the result away. Replacing
/// `registry_rows` with `Vec::new()` at the read site passed every test this crate had
/// until now; that is the gap this test closes.
///
/// `medication_setup` (via `common::mod.rs`) TRUNCATEs `actor_event` itself before enrolling
/// exactly two actors — a device and a human — so this test needs no extra reset and can
/// assert the WHOLE registry rather than merely "at least one row showed up".
#[tokio::test]
async fn the_export_carries_the_enrolled_actor_registry() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (_sk_device, kid_device, _sk_human, kid_human) = common::medication_setup(&c).await;

    let exported = read_local_state(&c, None)
        .await
        .expect("export must succeed");
    let rows: Vec<ActorRegistryRow> = exported
        .actor_registry()
        .iter()
        .map(|b| {
            actor_registry_row_from_cbor(b)
                .expect("every export element is a valid ActorRegistryRow")
        })
        .collect();

    // Anti-vacuity: the count is exact, not "at least", so a filter that accidentally
    // multiplies or drops a row cannot pass by chance.
    assert_eq!(
        rows.len(),
        2,
        "medication_setup enrolls exactly two actors (device, human); the export must carry \
         both and nothing else. Carried: {rows:?}"
    );
    assert!(
        rows.iter().any(|r| r.op == "enroll"
            && r.kind.as_deref() == Some("device")
            && r.signing_key_id.as_deref() == Some(kid_device.as_str())),
        "the device actor's enrollment must be in the export, content intact. Carried: {rows:?}"
    );
    assert!(
        rows.iter().any(|r| r.op == "enroll"
            && r.kind.as_deref() == Some("human")
            && r.signing_key_id.as_deref() == Some(kid_human.as_str())),
        "the human actor's enrollment must be in the export, content intact. Carried: {rows:?}"
    );
    // The audit fact Minor 4's fix carries: a real `recorded_at`, not an empty default —
    // proof the column actually crossed the wire rather than merely existing on the type.
    assert!(
        rows.iter().all(|r| !r.recorded_at.is_empty()),
        "every row must carry its real enrollment timestamp. Carried: {rows:?}"
    );
}

/// **The erasure half of promise 3 — "minus any erased ones" — and it is the half whose
/// failure is worst.** ADR-0066 decision 7 states the asymmetry this test exists for: the
/// survivor's DEK **must** be present, the shredded event's **must never** be.
///
/// ADR-0026 point 6 requires a restore to replay the shred log so an erased body is not
/// resurrected. A #495 fix that routed `event_dek` rows into the export WITHOUT consulting
/// `erasure_shred_log` would carry a crypto-shredded body's key across the restore boundary
/// and undo an erasure the node already executed — the worst outcome in this whole area,
/// and the rest of this suite would stay green through it. This test is the tripwire.
///
/// Anti-vacuity: two sealed events are authored and only one is shredded, and BOTH custody
/// rows are checked afterwards — the shredded one gone, the survivor's still openable. So
/// the shred is proven to have really executed, and the export cannot satisfy this test by
/// simply carrying nothing for either.
///
/// **The asymmetry, as it now stands:** the first assertion was INVERTED on the commit that
/// closed #495 — the survivor's DEK must travel. The prohibition below survived that commit
/// unchanged, exactly as it was written to. It was authored while it was still vacuous (an
/// empty export had nothing to scan) precisely so that it would already be sitting here,
/// under a reviewer's eyes, on the commit that made it load-bearing.
#[tokio::test]
/// (RENAMED in the #495 review: it was `export_carries_no_dek_for_the_survivor_and_none_for
/// _the_shredded`, which after the inversion asserted the exact opposite of its own first
/// clause. This file's stated rule is that a test name is a claim, and it renamed two other
/// tests on the same commit for that reason; leaving this one behind would have re-taught the
/// expired framing to everyone who greps the test list without opening the doc.)
async fn export_carries_the_survivors_dek_and_never_the_shredded_ones() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk, kid) = provisioned_clinic(&c).await;

    let (survivor_id, _) = author_sealed_clinical_event(&c, &sk, &kid).await;
    let (shredded_id, _) = author_sealed_clinical_event(&c, &sk, &kid).await;
    shred(&c, &sk, &kid, &shredded_id).await;

    // Anti-vacuity: the shred really executed (its custody is gone) and the survivor's
    // custody really remains, so "the export carries neither" is a statement about the
    // export rather than about an empty database.
    let shredded_custody: i64 = c
        .query_one(
            "SELECT count(*) FROM event_dek WHERE event_id = $1::text::uuid",
            &[&shredded_id],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        shredded_custody, 0,
        "the shred executed: cairn_execute_shred destroyed the target's DEK"
    );
    let survivor_custody: i64 = c
        .query_one(
            "SELECT count(*) FROM event_dek WHERE event_id = $1::text::uuid",
            &[&survivor_id],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        survivor_custody, 1,
        "the shred was provenance-precise: the unshredded event keeps its custody"
    );

    let node_secret = derive_unwrap_secret(&Secret32::from_bytes(sk.to_bytes()));
    let exported = read_local_state(&c, Some(&node_secret))
        .await
        .expect("export must succeed");

    // INVERTED on the #495 fix, as this test's doc said it must be: the survivor's custody
    // travels. Decoded and matched by event id rather than merely counted, so "non-empty"
    // cannot stand in for "carries THIS event".
    let decoded: Vec<EpisodeDek> = exported
        .episode_deks()
        .iter()
        .map(|b| episode_dek_from_cbor(b).expect("every export element is a valid EpisodeDek"))
        .collect();
    assert!(
        decoded.iter().any(|d| d.event_id == survivor_id),
        "ADR-0066 decision 7, first half: the export MUST carry the surviving sealed body's \
         DEK — the node holds its custody and a restore needs it. Carried: {decoded:?}"
    );

    // The prohibition, in the strongest form the slot's shape allows. The leaf type is now
    // KNOWN (`EpisodeDek`), so decoding and comparing ids observes the property directly
    // instead of hoping an identifier's bytes happen to appear.
    assert!(
        !decoded.iter().any(|d| d.event_id == shredded_id),
        "ADR-0066 decision 7 / ADR-0026 point 6: no trace of the SHREDDED event's custody \
         may ever reach the export. An export that names a crypto-shredded event \
         resurrects an executed erasure on restore. Carried: {decoded:?}"
    );
    // KEPT EXACTLY AS FIRST WRITTEN, and now joined by the decoded check above. This scans
    // the opaque slot bytes for the event UUID's raw 16-byte form — the shape-independent
    // question "is this event referenced in there at all?". The element shape that landed
    // with #495 stores the id as TEXT, so this scan alone would NOT observe the property;
    // that is why the decoded assertion above exists and is the live guard. This one is kept
    // because it costs nothing, needs no knowledge of the leaf type, and would still fire on
    // a future shape that stored ids as bytes. Over a key that must never travel, two
    // independent looks are worth the lines.
    //
    // Its original note declared itself VACUOUS — "the assertion above pins `episode_deks`
    // empty, so this scan has nothing to scan" — and that self-labelling is why the gap was
    // caught here rather than shipped: on the commit that filled the slot, the label forced
    // the question "is it load-bearing NOW?", and the honest answer was no, because the
    // chosen leaf shape stores text. An unlabelled vacuous guard reads as coverage, which is
    // the failure this whole suite exists to name.
    let shredded_marker = shredded_uuid_bytes(&shredded_id);
    assert!(
        !exported
            .episode_deks()
            .iter()
            .any(|d| d.windows(16).any(|w| w == shredded_marker.as_slice())),
        "PINS #495 / ADR-0026 point 6: no trace of the SHREDDED event's custody may ever \
         reach the export. This assertion must SURVIVE the fix unchanged — a fix that \
         exports event_dek without consulting erasure_shred_log resurrects an executed \
         erasure on restore."
    );

    // And the same prohibition over the OTHER slot #495 filled. An unwrap secret is read
    // access to every body it was wrapped for, so a shredded event leaking through the
    // secret slot would be the same defect wearing a different hat. It carries a bare
    // 32-byte X25519 secret, so this is a cheap standing check that it stays that.
    assert!(
        !exported.unwrap_secret().as_ref().is_some_and(|s| s
            .as_bytes()
            .windows(16)
            .any(|w| w == shredded_marker.as_slice())),
        "the secret slot carries a 32-byte X25519 secret and nothing else — certainly no \
         reference to an erased event"
    );
}

/// **The producer's `erasure_shred_log` filter, and the ONLY test that can fire it.**
///
/// Why it needs its own test, stated plainly because the answer is uncomfortable: on a
/// healthy node that filter selects nothing extra. `cairn_execute_shred` (db/037) already
/// DELETES the custody row when a shred executes, and `apply_remote_event` (db/020) already
/// refuses to create one for a target already in `erasure_shred_log`. So its sibling test
/// [`export_carries_the_survivors_dek_and_never_the_shredded_ones`] would stay green
/// with the filter DELETED — it proves the outcome, not the mechanism. A filter no test can
/// fire is a filter a refactor can remove with nothing going red, and the failure it guards
/// against (an erased body's key resurrected on a restored node) is irreversible.
///
/// So this test STAGES A STATE THE PRODUCTION DOORS CANNOT PRODUCE: a live `event_dek` row
/// sitting beside a live `erasure_shred_log` entry for the same event. That is a deliberate
/// exception to this suite's "never write through the test" rule, and the exception is the
/// point — the filter exists precisely for a world where an upstream defence has failed
/// (a future apply path, a hand-repaired database, a peer re-supply), and only a test
/// willing to simulate that failure can observe it. It is defence in depth, tested in depth.
///
/// Anti-vacuity, in this order: the shred is proven to have really executed (its custody is
/// gone) BEFORE the row is staged back; the staging is proven to have taken; the SURVIVOR is
/// proven to still travel, so the filter is precise rather than a blanket refusal; and only
/// then is the forbidden row's absence asserted.
///
/// Key material is never fabricated here (house rule 6) — the re-inserted DEK is the exact
/// wrapped blob the production door minted, read out before the shred destroyed it.
#[tokio::test]
async fn the_export_filter_drops_a_custody_row_the_shred_log_forbids() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk, kid) = provisioned_clinic(&c).await;

    let (survivor_id, _) = author_sealed_clinical_event(&c, &sk, &kid).await;
    let (shredded_id, _) = author_sealed_clinical_event(&c, &sk, &kid).await;

    // Capture the real wrapped DEK before the shred destroys it — the bytes that must not
    // travel are then genuinely the bytes the door wrapped, not a fabricated stand-in.
    let doomed_dek: Vec<u8> = c
        .query_one(
            "SELECT dek_wrapped FROM event_dek WHERE event_id = $1::text::uuid",
            &[&shredded_id],
        )
        .await
        .unwrap()
        .get(0);

    shred(&c, &sk, &kid, &shredded_id).await;
    let after_shred: i64 = c
        .query_one(
            "SELECT count(*) FROM event_dek WHERE event_id = $1::text::uuid",
            &[&shredded_id],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        after_shred, 0,
        "the shred executed: cairn_execute_shred destroyed the target's custody. The row \
         staged below therefore genuinely could not arise through a production door."
    );

    // THE STAGING. Superuser INSERT, bypassing every door — see this test's doc.
    c.execute(
        "INSERT INTO event_dek (event_id, dek_wrapped) VALUES ($1::text::uuid, $2)",
        &[&shredded_id, &doomed_dek],
    )
    .await
    .expect("staging the impossible state: custody beside a live shred-log entry");

    let staged: i64 = c
        .query_one(
            "SELECT count(*) FROM event_dek d JOIN erasure_shred_log s \
             ON s.target_event_id = d.event_id WHERE d.event_id = $1::text::uuid",
            &[&shredded_id],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        staged, 1,
        "anti-vacuity: the forbidden state really exists now — one custody row for an event \
         the shred log names. Without this the assertions below prove nothing."
    );

    let node_secret = derive_unwrap_secret(&Secret32::from_bytes(sk.to_bytes()));
    let exported = read_local_state(&c, Some(&node_secret))
        .await
        .expect("export must succeed");
    let decoded: Vec<EpisodeDek> = exported
        .episode_deks()
        .iter()
        .map(|b| episode_dek_from_cbor(b).expect("every export element is a valid EpisodeDek"))
        .collect();

    // Precision first: the filter must drop the forbidden row WITHOUT dropping everything.
    // Asserted before the refusal so the refusal cannot pass by exporting nothing at all.
    assert!(
        decoded.iter().any(|d| d.event_id == survivor_id),
        "the filter is provenance-precise: an unshredded event's custody still travels. \
         Carried: {decoded:?}"
    );
    assert!(
        !decoded.iter().any(|d| d.event_id == shredded_id),
        "ADR-0066 decision 7: `read_local_state` must consult erasure_shred_log and refuse \
         to export custody for a shredded event, EVEN when a custody row exists. Deleting \
         that WHERE NOT EXISTS clause must redden this test — it is the only test that can \
         see it. Carried: {decoded:?}"
    );
}

/// The raw 16 bytes of an event UUID, for scanning an export slot without decoding it.
///
/// The slot's leaf type is `Vec<u8>` at the container level, so this is the shape-independent
/// way to ask "is this event referenced in there at all?" — no knowledge of the element's
/// internal schema required. Since #495 that schema IS known (`localstate::EpisodeDek`) and
/// stores the id as TEXT, so a caller must not rely on this scan alone; see the two-check
/// arrangement in [`export_carries_the_survivors_dek_and_never_the_shredded_ones`].
fn shredded_uuid_bytes(event_id: &str) -> [u8; 16] {
    *Uuid::parse_str(event_id).unwrap().as_bytes()
}

/// Submit an `erasure.shred.asserted` tombstone against `target` through the strict door.
/// Plaintext by design (the tombstone must outlive every key) — mirrors `seal_apply.rs`.
async fn shred(c: &Client, sk: &SigningKey, kid: &str, target: &str) {
    // `::text` on the read: this crate does not enable tokio-postgres's `uuid` feature, so a
    // UUID column cannot be decoded directly — cast it in SQL and carry it as a String, which
    // is what `EventBody::patient_id` wants anyway (the repo-wide read idiom).
    let patient: String = c
        .query_one(
            "SELECT patient_id::text FROM event_log WHERE event_id = $1::text::uuid",
            &[&target],
        )
        .await
        .unwrap()
        .get(0);
    let hlc = db::next_hlc(c, "test-node").await.unwrap();
    let body = EventBody {
        event_id: Uuid::now_v7().to_string(),
        patient_id: patient,
        event_type: "erasure.shred.asserted".into(),
        schema_version: "erasure.shred/1".into(),
        hlc,
        t_effective: None,
        signer_key_id: kid.into(),
        contributors: serde_json::json!([{"actor_id": kid, "role": "recorded"}]),
        payload: serde_json::json!({
            "target_event_id": target,
            "basis": "retention ceiling",
        }),
        attachments: vec![],
        plaintext_twin: Some(format!(
            "shredded medication assertion {target} — basis: retention ceiling"
        )),
        clock_grade: cairn_event::ClockGrade::SelfAsserted,
        safety: None,
    };
    let signed = sign(&body, sk).unwrap();
    c.execute(
        "SELECT submit_event($1, NULL, NULL, NULL)",
        &[&signed.signed_bytes],
    )
    .await
    .expect("a plaintext erasure tombstone is admitted");
}

/// **The mechanism, and it is now MIGRATION-ONLY territory — do not read it as a
/// description of the live path.** Pure: no database, always runs.
///
/// ⚠️ **Scope first, because this test's shape is unchanged while its meaning is not.**
/// ADR-0066 decision 1 made the node's unwrap key an INDEPENDENT X25519 keypair, so the
/// live path no longer derives an unwrap secret from a signing seed at all, and a restored
/// node adopts the exported secret instead of deriving one (decision 4). What is tested
/// below is the DERIVATION's mechanics — which are unchanged, and which still matter for
/// exactly one population: nodes provisioned before ADR-0066, whose custody is wrapped to a
/// derived key and which adopt that derived secret once as their first independent key
/// (decision 5). This test says what would happen to such a node if that adoption were
/// skipped and a fresh seed minted instead. It is the reason the adoption exists.
///
/// Restore mints a fresh signing key by design (ADR-0026 decision 4), and the pre-ADR-0066
/// derivation (ADR-0052 decision 4) took the X25519 unwrap secret from that seed. So such a
/// node's restored unwrap secret is a *different* secret, and every `event_dek` row it
/// inherits — from a disk image, a `pg_dump`, or a peer that re-supplied the rows verbatim
/// — is noise to it.
///
/// A SECOND SCOPE NOTE, stated precisely because the obvious over-claim is wrong: this does
/// NOT mean a database-level restore yields unreadable bodies. `event_clear` is an ordinary
/// logged table holding the CLEAR payload and clear twin for every sealed body this node has
/// custody of, so a `pg_dump` or disk image carries readable content without needing any DEK
/// at all. The narrower true statement is that the inherited DEKs are noise. (This sentence
/// used to continue *"and the backup MEDIUM still carries neither the DEKs nor
/// `event_clear`"*. Half of that expired with slice 2c, which puts the wrapped DEKs ON the
/// medium — see [`medium_carries_both_planes`]. Only `event_clear` is still absent from it,
/// and nothing reads either back yet, #500.) The sealed EXPORT no
/// longer belongs in that list — since #495 it carries the custody rows and the secret that
/// opens them, which is precisely what stopped the ADR-0026 restore path from arriving with
/// nothing.
///
/// The happy-path leg is asserted FIRST and deliberately: without it a broken `wrap`/
/// `unwrap` pair would make the refusal below pass for entirely the wrong reason.
///
/// **#495 is fixed, and this test stayed true** — it describes the mechanism, not the gap.
/// The fix routed the *secret* across the restore boundary (never the seed: a seed would be
/// a signing identity, which ADR-0026 point 4 forbids the export to carry).
#[test]
fn a_restored_nodes_fresh_seed_cannot_open_a_pre_restore_sealed_body() {
    // House rule 6: key material is DERIVED at runtime, never a literal — a byte-array
    // literal in a crypto context is a recurring CodeQL critical false positive (#146).
    let dead_seed: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_mul(7).wrapping_add(11));
    let restored_seed: [u8; 32] =
        std::array::from_fn(|i| (i as u8).wrapping_mul(13).wrapping_add(29));
    assert_ne!(
        dead_seed, restored_seed,
        "the two seeds must genuinely differ, or the refusal below proves nothing"
    );

    let dead_secret = derive_unwrap_secret(&Secret32::from_bytes(dead_seed));
    let restored_secret = derive_unwrap_secret(&Secret32::from_bytes(restored_seed));
    assert_ne!(
        dead_secret, restored_secret,
        "a fresh signing seed derives a fresh unwrap secret (ADR-0052 decision 4)"
    );

    // A per-event DEK, as the seal path mints one, wrapped to the DEAD node's public half.
    let dek = Secret32::from_bytes(std::array::from_fn(|i| {
        (i as u8).wrapping_mul(3).wrapping_add(5)
    }));
    let wrapped = cairn_event::seal::wrap_dek_for(&dek, &unwrap_public(&dead_secret)).unwrap();

    // The node that authored it can open it — so the refusal below is about the KEY, not
    // about a broken wrap.
    let opened = unwrap_dek(&wrapped, &dead_secret).expect("the authoring node opens its own DEK");
    assert_eq!(opened, dek);

    // The restored node cannot. Its inherited custody is noise.
    assert!(
        unwrap_dek(&wrapped, &restored_secret).is_err(),
        "MECHANISM, not a pin: a node restored under a fresh identity cannot unwrap custody \
         derived-wrapped before the loss. This is why ADR-0066 decision 5 makes a pre-ADR node \
         ADOPT its derived secret rather than mint a new one — and why decision 1 stopped \
         deriving at all. It must stay green"
    );
}

/// Exactly two pieces of code build a `LocalState` **by struct literal**, and this guard
/// knows both by name. Pure: no database.
///
/// The qualifier is not pedantry: `from_cbor`'s DERIVED `Deserialize` also builds one, and it
/// is the producer on the restore path. It is out of scope here because it cannot get the
/// erasure filter wrong — it reproduces whatever bundle was written, and the filtering
/// decision was already made by the producer that wrote it. Scope stated rather than an
/// absolute "exactly two", because an absolute sentence is how a guard's doc starts lying.
///
/// **RENAMED on the #495 fix** (it was `the_only_local_state_producer_is_the_empty_
/// constructor`). A test name is a claim, and that one asserted a state of affairs ADR-0066
/// deliberately ended — leaving it would have re-taught the expired framing to every reader,
/// which is the exact failure mode this suite was written about. Its sibling in
/// `tests/localstate.rs` was renamed once already for the same reason.
///
/// **Why this guard still earns its place after the fix.** Before, it showed there was no
/// producer that could read custody; now it fixes the producer surface at a known, small
/// number so a THIRD one cannot appear unnoticed. That matters because the two are not
/// interchangeable: `empty()` is the legitimate zero value (a bundle with nothing to carry),
/// while `localstate_read::read_local_state` is the one that must consult
/// `erasure_shred_log`. A third producer that skipped that filter would resurrect an erased
/// body's key on restore, and every other test here would stay green.
///
/// **Why the whole production tree is swept, not the two files.** The producer moved OUT of
/// `localstate.rs` (already past the 500-line file-size GUIDELINE — a guideline, not a cap;
/// see `tests/patient_register_demographics.rs` for the correction to the "house limit"
/// phrasing — and the format and the DB read are different jobs). A scan of only the two
/// KNOWN files has exactly the hole this guard claims to close: a third producer in a NEW
/// file (`localstate_export.rs`, say) leaves a two-file scan green at 2. Sweeping every
/// crate's `src/` with `sources::production_rust_files` — the same walk
/// `unwrap_secret_is_not_derived.rs` uses — reddens at 3 wherever it appears.
///
/// This is a SOURCE-DERIVED guard, the repo's idiom for a claim about code shape
/// (`event_log_row_by_name.rs`, `no_drugref_dependency.rs`). Asserting instead that
/// `LocalState::empty()` returns something empty would be a tautology over a constructor's
/// own name — it could not observe the property this test is named for, which is exactly
/// the failure mode this file exists to avoid.
#[test]
fn local_state_producers_are_the_two_named_constructors() {
    let root = sources::repo_root();
    // EVERY crate's shipped `src/` tree, not the two files we happen to know about. A new
    // file is the likeliest home for a third producer, and it is the one place a
    // named-files scan cannot see.
    let files: Vec<std::path::PathBuf> = sources::production_rust_files(&root).collect();

    // Anti-vacuity: the walk really swept a production tree. Without this, a walk that
    // returned nothing (a moved root, a changed layout) would report ZERO producers and the
    // count assertion would simply say "expected 2, got 0" — technically red, but for a
    // reason that hides the real one. `unwrap_secret_is_not_derived.rs` guards its own sweep
    // the same way and against the same number.
    assert!(
        files.len() > 50,
        "the production sweep found only {} files — the walk is broken, so nothing below \
         proves anything about producers",
        files.len()
    );

    // (relative path, 1-based line, trimmed text) for every struct-literal construction.
    let producers: Vec<(String, usize, String)> = files
        .iter()
        .flat_map(|f| {
            let rel = f
                .strip_prefix(&root)
                .unwrap_or(f)
                .to_string_lossy()
                .replace('\\', "/");
            producer_lines(&sources::read_source(f))
                .into_iter()
                .map(|(line, text)| (rel.clone(), line, text))
                .collect::<Vec<_>>()
        })
        .collect();

    assert_eq!(
        producers.len(),
        2,
        "`LocalState` is built by struct literal in exactly TWO places, BOTH in \
         `localstate.rs` — `LocalState::empty()` (the legitimate zero value) and \
         `LocalState::from_custody_and_registry()` (the custody-bearing producer, renamed from \
         `from_custody` in Task 11/#500 when it gained the actor-registry parameter, which \
         `localstate_read::read_local_state` calls AFTER filtering on erasure_shred_log). \
         A third producer anywhere in any crate's src/ is a place an erased body's key could \
         travel from, and it reddens this. Found: {producers:?}"
    );

    // WHERE the two live, because a count alone cannot notice a swap.
    //
    // ⚠️ THIS HALF CHANGED IN #511, AND THE CHANGE IS THE POINT — read it before "restoring"
    // the old expectation. It used to require one producer in `localstate.rs` and one in
    // `localstate_read.rs`, because the DB reader WAS a struct literal. It no longer is: the
    // fields are `pub(crate)` and the reader calls `LocalState::from_custody_and_registry`
    // (named `from_custody` before Task 11/#500 widened it), so both literals are named
    // constructors in `localstate.rs` and the reader holds ZERO.
    //
    // That is strictly stronger, not a weakening. Before, ANY file could construct a
    // `LocalState` and only the count would object; now the type system forbids it outside
    // this crate entirely, and inside it the two constructors are the only doors. The
    // property this guard exists for — that nothing builds a bundle while skipping the
    // `erasure_shred_log` filter — is unchanged, and its behavioural half is
    // `the_export_filter_drops_a_custody_row_the_shred_log_forbids` below.
    assert_eq!(
        producers
            .iter()
            .filter(|(rel, _, _)| rel == "crates/cairn-node/src/localstate.rs")
            .count(),
        2,
        "both producers are named constructors in localstate.rs (`empty` and \
         `from_custody_and_registry`). Found: {producers:?}"
    );
    assert_eq!(
        producers
            .iter()
            .filter(|(rel, _, _)| rel == "crates/cairn-node/src/localstate_read.rs")
            .count(),
        0,
        "the DB reader must CALL `from_custody_and_registry`, never build a literal of its \
         own — that is what keeps the filtering producer the only way to fill the custody \
         slot. Found: {producers:?}"
    );

    // …and it really does call it. Without this, deleting the call and returning
    // `LocalState::empty()` would satisfy every assertion above while exporting no custody at
    // all — a silent, total loss of the thing this file is named for.
    let reader = sources::read_source(&root.join("crates/cairn-node/src/localstate_read.rs"));
    assert!(
        reader.contains("LocalState::from_custody_and_registry("),
        "localstate_read.rs must call `LocalState::from_custody_and_registry` — with no \
         literal of its own and no call, the export would silently carry nothing"
    );

    // Also confirm `empty()` really is the ZERO-value producer and `from_custody_and_registry`
    // really is the CUSTODY-bearing one — a count cannot notice the two being swapped.
    let ls = LocalState::empty();
    assert!(
        ls.is_empty(),
        "`empty()` is the zero-value producer, and it produces an empty bundle"
    );
}

/// The matcher, on synthetic input, before it is trusted against the tree.
///
/// This guard shipped without one, and round-1 review of #511 found it blind to `Self { … }` —
/// the very shape its sibling `unwrap_secret_is_not_derived.rs` has two synthetic-input tests to
/// protect against for its own matcher. A guard whose matcher is untested is a number, not a net;
/// this file's own doc already notes that an earlier bug here was "found by mutation-testing the
/// widened guard, not by reasoning about it".
#[test]
fn the_producer_matcher_sees_both_construction_shapes_and_no_false_ones() {
    // The two real shapes, one per impl form.
    let both_shapes = concat!(
        "impl LocalState {\n",
        "    pub fn empty() -> Self {\n",
        "        LocalState { version: 1 }\n",
        "    }\n",
        "    pub fn sneaky() -> Self {\n",
        "        Self { version: 1 }\n",
        "    }\n",
        "}\n",
    );
    let found = producer_lines(both_shapes);
    assert_eq!(
        found.len(),
        2,
        "both `LocalState {{ … }}` and `Self {{ … }}` inside `impl LocalState` are producers; \
         found: {found:?}"
    );

    // `-> Self {` opens a function BODY, not a literal. Without this rule every constructor
    // signature in the impl would count and the guard would be permanently red for the wrong
    // reason — which is how a maintainer learns to stop believing it.
    let signatures_only = concat!(
        "impl LocalState {\n",
        "    pub fn empty() -> Self {\n",
        "        Default::default()\n",
        "    }\n",
        "}\n",
    );
    assert!(
        producer_lines(signatures_only).is_empty(),
        "a `-> Self {{` signature is not a construction"
    );

    // `Self { … }` in a DIFFERENT type's impl builds that type, not this one.
    let other_impl = concat!(
        "impl SealedLocalState {\n",
        "    pub fn new() -> Self {\n",
        "        Self { payload_ct: Vec::new() }\n",
        "    }\n",
        "}\n",
    );
    assert!(
        producer_lines(other_impl).is_empty(),
        "`Self` in `impl SealedLocalState` is not a `LocalState`"
    );

    // A trait impl's `Self` cannot be a producer either — and `SealedLocalState { … }` must not
    // be miscounted as `LocalState { … }` on the substring.
    let trait_impl_and_substring = concat!(
        "impl Drop for LocalState {\n",
        "    fn drop(&mut self) {\n",
        "        let _ = SealedLocalState { payload_ct: Vec::new() };\n",
        "    }\n",
        "}\n",
    );
    assert!(
        producer_lines(trait_impl_and_substring).is_empty(),
        "neither a trait impl's `Self` nor `SealedLocalState {{` is a `LocalState` producer"
    );

    // The impl block must CLOSE: a `Self { … }` after it belongs to whatever follows.
    let after_the_block = concat!(
        "impl LocalState {\n",
        "    pub fn empty() -> Self { Default::default() }\n",
        "}\n",
        "impl Other {\n",
        "    pub fn new() -> Self { Self { x: 1 } }\n",
        "}\n",
    );
    assert!(
        producer_lines(after_the_block).is_empty(),
        "a column-0 `}}` closes the impl, so a later `Self {{` is a different type"
    );
}

/// True iff `line` constructs a `LocalState` struct literal.
///
/// Pure, and deliberately fussy about the word boundary: `SealedLocalState { … }` contains
/// `LocalState {` as a substring, and counting it would silently inflate the producer count
/// — a guard that reports the wrong number is worse than no guard. Declaration lines
/// (`pub struct LocalState {`, `impl LocalState {`) are not constructions and are excluded
/// too, as are comments.
///
/// RETURN-TYPE POSITIONS are excluded as well, and that exclusion was added when the caller
/// widened from two named files to the whole production tree. `fn f() -> LocalState {` opens
/// a function BODY, not a struct literal, and over two known files no such signature existed;
/// over every crate's `src/` one eventually will, and it would redden the guard for a reason
/// that has nothing to do with an erased body's key. Found by mutation-testing the widened
/// guard, not by reasoning about it.
///
/// Every occurrence on the line is examined, not just the first, so a hypothetical
/// `fn f() -> LocalState { LocalState { … } }` still counts (the first hit is a return type,
/// the second a construction). rustfmt would split that line, but a matcher that stops at the
/// first hit is one rewrite away from silently under-counting, and under-counting is the
/// direction that hides a producer.
fn constructs_local_state(line: &str) -> bool {
    constructs_literal_of(line, "LocalState {")
}

/// True iff `line` constructs `Self { … }`.
///
/// Only meaningful INSIDE an inherent `impl LocalState` block — [`producer_lines`] supplies that
/// context, because a line alone cannot know what `Self` is. Round-1 review of #511 found the
/// guard blind to this form: `Self { version: 1, … }` is how a future author would idiomatically
/// write a third producer sitting directly beside the two that exist, and it left the count at 2.
fn constructs_self(line: &str) -> bool {
    constructs_literal_of(line, "Self {")
}

/// The shared body of the two matchers above: the same word-boundary and return-position rules
/// apply to `LocalState {` and `Self {` alike, so they are written once
/// ([`is_construction_at`] holds them) rather than duplicated and left to drift.
fn constructs_literal_of(line: &str, needle: &str) -> bool {
    if line.starts_with("//") || line.starts_with("pub struct") || line.starts_with("struct") {
        return false;
    }
    if line.starts_with("impl") {
        return false;
    }
    line.match_indices(needle)
        .any(|(i, _)| is_construction_at(line, i))
}

/// Every line of `text` that constructs a `LocalState`, as (1-based line number, trimmed text).
///
/// **Why this needs file context and not just a per-line predicate.** Two shapes construct one:
/// `LocalState { … }` anywhere, and `Self { … }` inside an inherent `impl LocalState`. The second
/// is invisible to any line-scoped matcher, and it is the shape a third producer would most
/// naturally take — which is exactly the "third producer skipping the `erasure_shred_log` filter"
/// this guard is named for. Found by round-1 review of #511, not by the guard itself.
///
/// The enclosing block is tracked by COLUMN-0 `impl` lines opening it and a COLUMN-0 `}` closing
/// it, which is how rustfmt lays out every file in this tree. A nested or indented `impl` would
/// not be seen. That fails in the QUIET direction, so it is stated here rather than left to be
/// discovered — the same disclosure `no_drugref_dependency.rs`'s `strip_rust_cfg_test_tail` makes
/// about mid-file test modules.
fn producer_lines(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut inside_local_state_impl = false;
    for (i, line) in text.lines().enumerate() {
        if let Some(rest) = line.strip_prefix("impl ") {
            // `impl LocalState {` opens the block where `Self` means `LocalState`. A TRAIT impl
            // (`impl Drop for LocalState {`) does not: its methods return `()`, so a `Self { … }`
            // there could not be a producer. Comparing the whole remainder — rather than merely
            // looking for the name — is what tells the two apart.
            inside_local_state_impl = rest.trim_end().trim_end_matches('{').trim() == "LocalState";
        }
        let trimmed = line.trim();
        if constructs_local_state(trimmed) || (inside_local_state_impl && constructs_self(trimmed))
        {
            out.push((i + 1, trimmed.to_string()));
        }
        // A column-0 `}` closes the impl block. Checked AFTER the line itself, so the closing
        // brace of a construction that ends the block is still attributed to it.
        if line.starts_with('}') {
            inside_local_state_impl = false;
        }
    }
    out
}

/// True iff the `LocalState {` occurrence starting at byte offset `i` in `line` is a struct
/// literal rather than a different type or a type position. Pure; split out so each rule reads
/// as one line and can be reasoned about on its own.
fn is_construction_at(line: &str, i: usize) -> bool {
    let before = &line[..i];
    // `SealedLocalState` / `MyLocalState` are different types, not this one: the character
    // before the needle must not be part of an identifier.
    if matches!(before.chars().next_back(), Some(c) if c.is_alphanumeric() || c == '_') {
        return false;
    }
    // A return arrow immediately before it is a signature (`fn f() -> LocalState {`), so the
    // brace opens a function body. `rsplit`-free on purpose: only the text since the LAST
    // arrow matters, and it must be whitespace for this to be the return position.
    if let Some(rest) = before.rsplit_once("->") {
        if rest.1.trim().is_empty() {
            return false;
        }
    }
    true
}
