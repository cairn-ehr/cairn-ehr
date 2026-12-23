//! ADR-0026 slice C — restore (apply) + new-identity supersede.
//! DB-gated: needs CAIRN_TEST_PG (local PG with cairn_pgx installed).

use cairn_event::{sign, EventBody, Hlc, SigningKey};
use cairn_node::{db, identity, keystore};

fn cs() -> Option<String> {
    std::env::var("CAIRN_TEST_PG").ok()
}

/// A live node can author a node.superseded event naming a dead node-id; it lands as an
/// op='supersede' row and node_lineage resolves the edge (new <- old).
#[tokio::test]
async fn author_supersede_records_a_lineage_edge() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let a = db::connect_and_load_schema(&base).await.unwrap();
    db::reset_node_federation_tables(&a).await.ok();

    let tmp = tempfile::tempdir().unwrap();
    let (sk, kid) = keystore::generate_plaintext(&tmp.path().join("a.key")).unwrap();
    identity::provision(&a, &sk, &kid, "A", "127.0.0.1:7920")
        .await
        .unwrap();
    let id = identity::load_local(&a).await.unwrap();

    // Author supersede naming a fabricated "old" node-id (any hex node-id works here;
    // the full restore flow supplies the real one in Task 5).
    let old_hex = "1220".to_string() + &"ab".repeat(32);
    identity::author_supersede(&a, &sk, &kid, &id.node_id_hex, &old_hex)
        .await
        .unwrap();

    let row = a
        .query_one(
            "SELECT encode(superseded_node_id,'hex') AS old, encode(new_node_id,'hex') AS new
         FROM node_lineage",
            &[],
        )
        .await
        .unwrap();
    let old: String = row.get("old");
    let new: String = row.get("new");
    assert_eq!(old, old_hex, "lineage subject == the dead node-id");
    assert_eq!(
        new, id.node_id_hex,
        "lineage author == the live (new) node-id"
    );
}

/// Mint a real signed peer.added event for an arbitrary key (no DB). Used to exercise
/// the restore door's non-enroll branch (author resolution via node_current).
fn synth_peer(sk: &SigningKey, name: &str, peer_node_id_hex: &str, peer_pubkey: &str) -> Vec<u8> {
    let kid = hex::encode(sk.verifying_key().to_bytes());
    let body = EventBody {
        event_id: uuid::Uuid::now_v7().to_string(),
        patient_id: identity::NIL_PATIENT.into(),
        event_type: "peer.added".into(),
        schema_version: "node/1".into(),
        hlc: Hlc {
            wall: 2,
            counter: 0,
            node_origin: name.into(),
        },
        t_effective: None,
        signer_key_id: kid,
        contributors: serde_json::json!([]),
        payload: serde_json::json!({
            "peer_node_id_hex": peer_node_id_hex, "peer_pubkey": peer_pubkey,
            "fingerprint": "fp", "role": "peer"
        }),
        attachments: vec![],
        plaintext_twin: None,
        clock_grade: cairn_event::ClockGrade::SelfAsserted,
        safety: None,
    };
    sign(&body, sk).unwrap().signed_bytes
}

/// Mint a real signed node.enrolled event for an arbitrary key (no DB). Mirrors how
/// identity::provision builds genesis, so its content-address == the node-id.
fn synth_enroll(sk: &SigningKey, name: &str) -> Vec<u8> {
    let kid = hex::encode(sk.verifying_key().to_bytes());
    let body = EventBody {
        event_id: uuid::Uuid::now_v7().to_string(),
        patient_id: identity::NIL_PATIENT.into(),
        event_type: "node.enrolled".into(),
        schema_version: "node/1".into(),
        hlc: Hlc {
            wall: 1,
            counter: 0,
            node_origin: name.into(),
        },
        t_effective: None,
        signer_key_id: kid,
        contributors: serde_json::json!([]),
        payload: serde_json::json!({ "display_name": name, "address": "127.0.0.1:7999" }),
        attachments: vec![],
        plaintext_twin: None,
        clock_grade: cairn_event::ClockGrade::SelfAsserted,
        safety: None,
    };
    sign(&body, sk).unwrap().signed_bytes
}

/// The restore door must be a no-op on a LIVE node: with a genesis present, it raises a
/// legible "already enrolled" error. This is the structural fence that prevents the
/// self-trusting door from ever bypassing peer-admission on a running node.
#[tokio::test]
async fn restore_door_rejects_on_a_live_node() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let a = db::connect_and_load_schema(&base).await.unwrap();
    db::reset_node_federation_tables(&a).await.ok();

    let tmp = tempfile::tempdir().unwrap();
    let (sk, kid) = keystore::generate_plaintext(&tmp.path().join("a.key")).unwrap();
    identity::provision(&a, &sk, &kid, "Live", "127.0.0.1:7921")
        .await
        .unwrap();

    let other = cairn_event::generate_key().unwrap().0;
    let ev = synth_enroll(&other, "Intruder");
    let err = a
        .execute("SELECT restore_node_event($1)", &[&ev])
        .await
        .unwrap_err();
    let db_msg = err
        .as_db_error()
        .map(|e| e.message())
        .unwrap_or("<no db message>");
    assert!(
        db_msg.contains("already enrolled"),
        "fence must reject on a live node, got: {db_msg}"
    );
}

/// Into a FRESH (un-enrolled) DB, the door applies a validly-signed enroll without any
/// peer-trust — exactly what a node rehydrating its own history needs.
#[tokio::test]
async fn restore_door_accepts_into_an_empty_db() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let a = db::connect_and_load_schema(&base).await.unwrap();
    db::reset_node_federation_tables(&a).await.ok();

    let other = cairn_event::generate_key().unwrap().0;
    let ev = synth_enroll(&other, "Restored");
    a.execute("SELECT restore_node_event($1)", &[&ev])
        .await
        .expect("door applies into an empty DB without peer-trust");
    let n: i64 = a
        .query_one("SELECT count(*) FROM node_event WHERE op='enroll'", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(n, 1, "the restored enroll is present");
    // The door must NOT set local_node (only a real new genesis does).
    let ln: i64 = a
        .query_one("SELECT count(*) FROM local_node", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(ln, 0, "restore_node_event must never write local_node");
}

/// A tampered/bit-rotted medium event fails the door's signature check — the same
/// invariant slice B proves catches a hostile peer.
#[tokio::test]
async fn restore_door_rejects_a_tampered_event() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let a = db::connect_and_load_schema(&base).await.unwrap();
    db::reset_node_federation_tables(&a).await.ok();

    let other = cairn_event::generate_key().unwrap().0;
    let mut ev = synth_enroll(&other, "Tampered");
    let mid = ev.len() / 2;
    ev[mid] ^= 0x01; // break the signature
    let err = a
        .execute("SELECT restore_node_event($1)", &[&ev])
        .await
        .unwrap_err();
    let db_msg = err
        .as_db_error()
        .map(|e| e.message())
        .unwrap_or("<no db message>");
    assert!(
        db_msg.contains("verification failed"),
        "tampered event must fail the signature check, got: {db_msg}"
    );
}

/// #502: `restore` prints `restored N event(s)`, and that N is the operator's only evidence
/// the restore did anything. It used to be the slice length, so a medium carrying the same
/// frame twice reported two events while the node held one (the door's ON CONFLICT DO
/// NOTHING absorbed the second). The count must be what the node now HOLDS.
#[tokio::test]
async fn apply_medium_counts_distinct_events_not_frames_presented() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let a = db::connect_and_load_schema(&base).await.unwrap();
    db::reset_node_federation_tables(&a).await.ok();

    let tmp = tempfile::tempdir().unwrap();
    let (sk_a, kid_a) = keystore::generate_plaintext(&tmp.path().join("a.key")).unwrap();
    identity::provision(&a, &sk_a, &kid_a, "Clinic-A", "127.0.0.1:7930")
        .await
        .unwrap();
    let medium: Vec<Vec<u8>> = cairn_node::backup::read_event_set(&a).await.unwrap();
    assert_eq!(medium.len(), 1, "solo node A has just its genesis");
    db::reset_node_federation_tables(&a).await.ok();

    // The same genesis frame twice — what a hand-merged or re-captured legacy medium carries.
    let doubled = vec![medium[0].clone(), medium[0].clone()];
    let applied = cairn_node::restore::apply_medium(&a, &doubled)
        .await
        .unwrap();
    let held: i64 = a
        .query_one("SELECT count(*) FROM node_event", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(held, 1, "the door absorbed the duplicate");
    assert_eq!(
        applied, 1,
        "the reported count must match what the node holds, not the frames offered"
    );
}

/// Full round-trip: back up node A's event set, restore it into a FRESH db under a NEW
/// identity, and assert the ADR-0026 point-1/4 guarantees hold.
#[tokio::test]
async fn restore_round_trip_rehydrates_under_a_new_identity() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let mut a = db::connect_and_load_schema(&base).await.unwrap();
    db::reset_node_federation_tables(&a).await.ok();

    // --- original node A ---
    let tmp = tempfile::tempdir().unwrap();
    let (sk_a, kid_a) = keystore::generate_plaintext(&tmp.path().join("a.key")).unwrap();
    identity::provision(&a, &sk_a, &kid_a, "Clinic-A", "127.0.0.1:7930")
        .await
        .unwrap();
    let old = identity::load_local(&a).await.unwrap();

    // Read A's event set the way `backup` does (signed_bytes in seq order).
    let medium: Vec<Vec<u8>> = cairn_node::backup::read_event_set(&a).await.unwrap();
    assert_eq!(medium.len(), 1, "solo node A has just its genesis");

    // --- simulate disk death: a fresh, un-enrolled DB ---
    db::reset_node_federation_tables(&a).await.ok();

    // Wrap the medium in a SIGNED-self-marker container, as `backup` does on a live node.
    let att = cairn_node::medium::build_self_attestation(&sk_a, &kid_a, &old.node_id_hex, &medium);
    let container = cairn_node::medium::Container {
        self_marker: Some(cairn_node::medium::SelfMarker::Signed(att)),
        events: medium,
    };

    // --- restore under a NEW key ---
    let (sk_new, kid_new) = keystore::generate_plaintext(&tmp.path().join("new.key")).unwrap();
    let dead = cairn_node::restore::resolve_dead_node(&container, None).unwrap();
    assert_eq!(
        dead.node_id_hex, old.node_id_hex,
        "signed marker resolves dead node == A"
    );
    assert_eq!(dead.provenance, cairn_node::restore::Provenance::Signed);
    let (name, addr) =
        cairn_node::restore::old_genesis_meta(&container.events, &dead.node_id_hex).unwrap();

    let applied = cairn_node::restore::apply_medium(&a, &container.events)
        .await
        .unwrap();
    assert_eq!(applied, 1);
    let outcome = cairn_node::restore::finalize_identity(
        &mut a,
        &sk_new,
        &kid_new,
        &name,
        &addr,
        &dead.node_id_hex,
    )
    .await
    .unwrap();

    // (a) old events present:
    let n_enroll: i64 = a
        .query_one("SELECT count(*) FROM node_event WHERE op='enroll'", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(n_enroll, 2, "old genesis (restored) + new genesis");
    // (b) local_node == the new id:
    let local = identity::load_local(&a).await.unwrap();
    assert_eq!(local.node_id_hex, outcome.new_node_id_hex);
    assert_ne!(
        local.node_id_hex, old.node_id_hex,
        "new physical trust boundary"
    );
    // (c) supersede recorded with subject == old id:
    let edge = a
        .query_one(
            "SELECT encode(superseded_node_id,'hex') AS old, encode(new_node_id,'hex') AS new
         FROM node_lineage",
            &[],
        )
        .await
        .unwrap();
    assert_eq!(edge.get::<_, String>("old"), old.node_id_hex);
    assert_eq!(edge.get::<_, String>("new"), local.node_id_hex);
    // (d) trust_peer empty -> must re-peer:
    let peers: i64 = a
        .query_one("SELECT count(*) FROM trust_peer", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        peers, 0,
        "a restored node re-peers from empty (ADR-0026 point 4)"
    );
    // (e) the restore door is now fenced closed:
    let other = cairn_event::generate_key().unwrap().0;
    let ev = synth_enroll(&other, "Late");
    let err = a
        .execute("SELECT restore_node_event($1)", &[&ev])
        .await
        .unwrap_err();
    // Use as_db_error().message() — err.to_string() for a DB error returns "db error",
    // not the RAISE EXCEPTION text (tokio-postgres Display for Kind::Db is a fixed string).
    let db_msg = err
        .as_db_error()
        .map(|e| e.message())
        .unwrap_or("<no db message>");
    assert!(
        db_msg.contains("already enrolled"),
        "door closes after genesis, got: {db_msg}"
    );
}

/// The restore door's non-enroll branch: after the genesis is applied, a subsequent
/// peer.added event resolves its author via node_current and lands successfully.
#[tokio::test]
async fn restore_door_applies_a_non_enroll_event_after_genesis() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let a = db::connect_and_load_schema(&base).await.unwrap();
    db::reset_node_federation_tables(&a).await.ok();

    let a_sk = cairn_event::generate_key().unwrap().0;
    let enroll = synth_enroll(&a_sk, "A");
    let a_id = hex::encode(cairn_event::event_address(&enroll));

    // Apply the genesis through the restore door (no local_node written).
    a.execute("SELECT restore_node_event($1)", &[&enroll])
        .await
        .expect("enroll applies into empty DB");

    // Build a peer.added event authored by the same key as the enroll.
    let peer = synth_peer(
        &a_sk,
        "A",
        &("1220".to_string() + &"ee".repeat(32)),
        &"ff".repeat(32),
    );
    // Must succeed: author resolves via node_current to the restored enroll.
    a.execute("SELECT restore_node_event($1)", &[&peer])
        .await
        .expect("peer.added applies after its author's genesis");

    // Assert the stored peer row's author resolved to A.
    let row = a
        .query_one(
            "SELECT encode(author_node_id,'hex') AS author FROM node_event WHERE op='peer'",
            &[],
        )
        .await
        .unwrap();
    let author: String = row.get("author");
    assert_eq!(
        author, a_id,
        "peer event's author resolved to node A's genesis content-address"
    );
}

/// Issue #53: a REAL federated medium (built through the live doors) carries the node's own
/// genesis AND a peer's, indistinguishable from the events alone (set-union convergence). The
/// medium's SIGNED self-marker resolves self unambiguously, and naming the peer's node-id is
/// rejected fail-closed before any DB write.
#[tokio::test]
async fn federated_medium_resolves_self_and_rejects_a_peer() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let a = db::connect_and_load_schema(&base).await.unwrap();
    db::reset_node_federation_tables(&a).await.ok();

    // Node A is "self".
    let tmp = tempfile::tempdir().unwrap();
    let (sk_a, kid_a) = keystore::generate_plaintext(&tmp.path().join("a.key")).unwrap();
    identity::provision(&a, &sk_a, &kid_a, "Self-A", "127.0.0.1:7950")
        .await
        .unwrap();
    let self_id = identity::load_local(&a).await.unwrap().node_id_hex;

    // Peer B: author B's real genesis, pair A->B (records the peer.added), then admit B's
    // genesis into A's log through the real admission gate.
    let (sk_b, kid_b) = cairn_event::generate_key().unwrap();
    let body_b = EventBody {
        event_id: uuid::Uuid::now_v7().to_string(),
        patient_id: identity::NIL_PATIENT.into(),
        event_type: "node.enrolled".into(),
        schema_version: "node/1".into(),
        hlc: Hlc {
            wall: 1,
            counter: 0,
            node_origin: "Peer-B".into(),
        },
        t_effective: None,
        signer_key_id: kid_b.clone(),
        contributors: serde_json::json!([{"actor_id": kid_b, "role": "device"}]),
        payload: serde_json::json!({"display_name": "Peer-B", "address": "127.0.0.1:7951"}),
        attachments: vec![],
        plaintext_twin: None,
        clock_grade: cairn_event::ClockGrade::SelfAsserted,
        safety: None,
    };
    let signed_b = sign(&body_b, &sk_b).unwrap();
    let peer_id = hex::encode(cairn_event::event_address(&signed_b.signed_bytes));
    let bundle = cairn_event::PairingBundle {
        node_id_hex: peer_id.clone(),
        pubkey_hex: kid_b.clone(),
        address: "127.0.0.1:7951".into(),
        fingerprint: cairn_event::short_fingerprint(&kid_b).unwrap(),
        nonce: "n".into(),
        hlc: Hlc {
            wall: 1,
            counter: 0,
            node_origin: peer_id.clone(),
        },
    };
    identity::author_peer(&a, &sk_a, &kid_a, "Self-A", &bundle, Some("peer"))
        .await
        .unwrap();
    let bytes_b = signed_b.signed_bytes.clone();
    a.execute("SELECT apply_remote_node_event($1)", &[&bytes_b])
        .await
        .unwrap();

    // The medium as `backup` reads it: A.genesis + peer.added(B) + B.genesis (seq order),
    // i.e. a genuine federated medium carrying TWO enrolls. Wrapped with the SIGNED self-marker
    // `backup` writes on a live node (self = A, signed by A's key).
    let events = cairn_node::backup::read_event_set(&a).await.unwrap();
    assert_eq!(
        events.len(),
        3,
        "federated medium: A genesis + peer.added(B) + B genesis"
    );
    let att = cairn_node::medium::build_self_attestation(&sk_a, &kid_a, &self_id, &events);
    let container = cairn_node::medium::Container {
        self_marker: Some(cairn_node::medium::SelfMarker::Signed(att)),
        events,
    };

    // Omitting --superseded-node resolves to SELF via the signed marker (the events alone
    // cannot — A and B are symmetric on the medium). A multi-enroll/federated medium is reported
    // as SignedFederated (resolves self, but confirm-on-restore for the residual splice risk).
    let dead = cairn_node::restore::resolve_dead_node(&container, None).unwrap();
    assert_eq!(
        dead.node_id_hex, self_id,
        "signed marker resolves this node's own genesis"
    );
    assert_eq!(
        dead.provenance,
        cairn_node::restore::Provenance::SignedFederated
    );

    // Naming the PEER's real node-id is rejected fail-closed (the issue #53 footgun).
    let err = cairn_node::restore::resolve_dead_node(&container, Some(&peer_id)).unwrap_err();
    assert!(
        matches!(err, cairn_node::restore::RestoreError::NotSelf { .. }),
        "naming a peer's node-id must fail closed as NotSelf, got: {err:?}"
    );
}

/// #500 slice 2c review, Important 2 (round 2: calls the REAL function, not a
/// replica). A CAIRNB3 medium has no container-level self-marker (that concept is
/// CAIRNB2-only), so `main.rs`'s restore arm derives an equivalent one via
/// `backup::self_marker_source`. **This test covers the ATTESTED derivation**, which is
/// preferred whenever the medium carries one and is the only unforgeable answer; the
/// untrusted plaintext `Segment::self_node_id_hex` is a documented FALLBACK for a medium
/// with no attestation at all (#550), pinned separately in
/// `an_unsigned_v3_medium_resolves_self_and_still_rejects_a_named_peer`. The assertion on
/// `MarkerSource::V3Attested` below is what keeps the two apart.
/// A prior version of this test replicated that construction inline
/// (`chain_report`+`self_id_from_chain`+`.map(...)`), which could not have caught a
/// regression of `self_marker_for` (or of `main.rs` calling something else) back to
/// `self_marker: None` — exactly the defect this test exists to prevent. It now calls
/// `backup::self_marker_for` directly, with no database and no CLI process, to prove the
/// cross-check a legacy medium's marker gives for free — rejecting an explicit
/// `--superseded-node` that names a PEER (issue #53's footgun) — survives on a V3 medium
/// too. Without it, `self_marker: None` would fall to `resolve_without_marker`, which
/// accepts ANY id present on the medium: a restored node could silently adopt a peer's
/// name and address and record an immutable wrong supersede edge.
#[test]
fn v3_medium_self_marker_still_rejects_a_named_peer() {
    use cairn_node::medium::{
        build_segment_attestation, parse_any, serialize_v3, MediumRecord, Plane, Segment,
    };

    let sk_self = cairn_event::generate_key().unwrap().0;
    let sk_peer = cairn_event::generate_key().unwrap().0;
    let kid_self = hex::encode(sk_self.verifying_key().to_bytes());

    // Two real, validly-signed genesis events on one Node-plane segment — mirrors a
    // converged/federated medium, where the events alone cannot say which is "self"
    // (set-union convergence; issue #53).
    let enroll_self = synth_enroll(&sk_self, "Self");
    let enroll_peer = synth_enroll(&sk_peer, "Peer");
    let self_id = hex::encode(cairn_event::event_address(&enroll_self));
    let peer_id = hex::encode(cairn_event::event_address(&enroll_peer));

    let records = vec![
        MediumRecord {
            signed_bytes: enroll_self,
            attestation: None,
            attester_key: None,
            dek_wrapped: None,
            source_seq: 0,
        },
        MediumRecord {
            signed_bytes: enroll_peer,
            attestation: None,
            attester_key: None,
            dek_wrapped: None,
            source_seq: 1,
        },
    ];
    let attestation =
        build_segment_attestation(&sk_self, &kid_self, &self_id, Plane::Node, 0, "", &records);
    let segment = Segment {
        plane: Plane::Node,
        index: 0,
        prev_commitment: String::new(),
        self_node_id_hex: self_id.clone(),
        attestation: Some(attestation),
        records,
    };

    let bytes = serialize_v3(&[segment]).unwrap();
    let image = parse_any(&bytes).unwrap();

    // The REAL function `main.rs`'s restore arm calls — not a replica of its logic.
    let (self_marker, source) =
        cairn_node::backup::self_marker_source(&image).expect("an attested medium yields one");
    assert_eq!(
        self_marker,
        cairn_node::medium::SelfMarker::Unsigned(self_id.clone()),
        "the fixture's attestation must bind to its own genesis, or this test proves \
         nothing about the cross-check it exists to pin"
    );
    assert_eq!(
        source,
        cairn_node::backup::MarkerSource::V3Attested,
        "the id must come from the ATTESTATION, not from the plaintext fallback — the two \
         arrive in the same `SelfMarker::Unsigned` variant, and only this distinguishes a \
         tamper-evident medium from a forgeable one when the CLI describes it to an operator"
    );
    let self_marker = Some(self_marker);

    let events = cairn_node::backup::node_plane_events(&image).unwrap();
    let container = cairn_node::medium::Container {
        self_marker,
        events,
    };

    let dead = cairn_node::restore::resolve_dead_node(&container, None).unwrap();
    assert_eq!(
        dead.node_id_hex, self_id,
        "resolves to the medium's own genesis, derived from the chain, not the plaintext"
    );
    assert_eq!(dead.provenance, cairn_node::restore::Provenance::Unsigned);

    // The cross-check: naming the PEER's real node-id must still fail closed, exactly as
    // it would for a legacy medium's marker.
    let err = cairn_node::restore::resolve_dead_node(&container, Some(&peer_id)).unwrap_err();
    assert!(
        matches!(err, cairn_node::restore::RestoreError::NotSelf { .. }),
        "a V3-derived marker must still reject a named peer, got: {err:?}"
    );
}

/// **#550 — an UNSIGNED CAIRNB3 capture must be no weaker than the CAIRNB2 medium it
/// replaced.** This is the regression `backup_to`'s switch to CAIRNB3 would otherwise have
/// shipped, and it bites the case that cannot avoid it: an unattended cron backup has no
/// passphrase, therefore no signing key, therefore writes UNSIGNED segments — which §1.2
/// requires never to block a backup.
///
/// With no fallback, `self_marker_source` returned `None` for such a medium and
/// `resolve_dead_node` took its marker-less path. Two failures at once, in OPPOSITE
/// directions, both pinned below:
///
///   1. **too permissive** — `confirm_explicit` never runs, so ANY `--superseded-node` naming
///      an enroll on the medium is accepted UNCHECKED. That is issue #53's original footgun:
///      an operator typo becomes an immutable supersede edge against a peer.
///   2. **too strict** — with NO `--superseded-node`, a multi-enroll medium is
///      `RestoreError::Ambiguous`, so a restore that worked on a CAIRNB2 medium now REFUSES.
///
/// The fixture is the fully-federated worst case: two real genesis events, no attestation
/// anywhere, and the plaintext `self_node_id_hex` naming self. That plaintext field is
/// UNTRUSTED and so was a CAIRNB2 unsigned marker — the parity is exact, not an upgrade, and
/// `resolve_dead_node`'s `Unsigned` arm re-checks either one against the medium's own enrolls
/// before honouring it. `MarkerSource::V3Plaintext` is what the CLI uses to keep saying so.
#[test]
fn an_unsigned_v3_medium_resolves_self_and_still_rejects_a_named_peer() {
    use cairn_node::medium::{parse_any, serialize_v3, MediumRecord, Plane, Segment};

    let sk_self = cairn_event::generate_key().unwrap().0;
    let sk_peer = cairn_event::generate_key().unwrap().0;
    let enroll_self = synth_enroll(&sk_self, "Self");
    let enroll_peer = synth_enroll(&sk_peer, "Peer");
    let self_id = hex::encode(cairn_event::event_address(&enroll_self));
    let peer_id = hex::encode(cairn_event::event_address(&enroll_peer));

    let records = vec![
        MediumRecord {
            signed_bytes: enroll_self,
            attestation: None,
            attester_key: None,
            dek_wrapped: None,
            source_seq: 0,
        },
        MediumRecord {
            signed_bytes: enroll_peer,
            attestation: None,
            attester_key: None,
            dek_wrapped: None,
            source_seq: 1,
        },
    ];
    // `attestation: None` — the whole point. This is what a passphrase-less cron capture
    // leaves behind.
    let segment = Segment {
        plane: Plane::Node,
        index: 0,
        prev_commitment: String::new(),
        self_node_id_hex: self_id.clone(),
        attestation: None,
        records,
    };
    let bytes = serialize_v3(&[segment]).unwrap();
    let image = parse_any(&bytes).unwrap();

    let (marker, source) = cairn_node::backup::self_marker_source(&image)
        .expect("#550: an unsigned capture must still yield a marker, as CAIRNB2 did");
    assert_eq!(
        marker,
        cairn_node::medium::SelfMarker::Unsigned(self_id.clone()),
        "the fallback must be the segment's own plaintext id"
    );
    assert_eq!(
        source,
        cairn_node::backup::MarkerSource::V3Plaintext,
        "and the caller must be told it is the UNTRUSTED derivation, so the CLI never \
         describes this medium as tamper-evident"
    );

    let container = cairn_node::medium::Container {
        self_marker: Some(marker),
        events: cairn_node::backup::node_plane_events(&image).unwrap(),
    };

    // FAILURE 2: on a multi-enroll medium this used to be `Ambiguous` — a refusal.
    let dead = cairn_node::restore::resolve_dead_node(&container, None).expect(
        "#550: a multi-enroll unsigned medium must resolve self, not refuse as Ambiguous — \
         that is a restore CAIRNB2 could do and this one could not",
    );
    assert_eq!(dead.node_id_hex, self_id);
    assert_eq!(
        dead.provenance,
        cairn_node::restore::Provenance::Unsigned,
        "and it must be reported as UNSIGNED — the id is forgeable plaintext, so the operator \
         is told to confirm it"
    );

    // FAILURE 1: naming the peer must fail CLOSED, which is what a marker buys and what
    // `resolve_without_marker` would have accepted silently.
    let err = cairn_node::restore::resolve_dead_node(&container, Some(&peer_id)).unwrap_err();
    assert!(
        matches!(err, cairn_node::restore::RestoreError::NotSelf { .. }),
        "#550/#53: an unsigned V3 medium must still reject a named peer, got: {err:?}"
    );

    // And the boundary the fallback must NOT cross: a capture from before enrolment names
    // itself with the empty string, which is an absence, not a claim. Inventing a marker
    // there would hand `resolve_dead_node` an id that verifies against nothing.
    let anonymous = Segment {
        self_node_id_hex: String::new(),
        ..match parse_any(&bytes).unwrap() {
            cairn_node::medium::MediumImage::V3(m) => m.segments[0].clone(),
            cairn_node::medium::MediumImage::Legacy(_) => unreachable!(),
        }
    };
    let anon_image = parse_any(&serialize_v3(&[anonymous]).unwrap()).unwrap();
    assert_eq!(
        cairn_node::backup::self_marker_source(&anon_image),
        None,
        "a medium with no attestation and no plaintext id names nobody — `None` is the \
         honest answer, and resolve_dead_node's marker-less path is then correct"
    );
}

/// After a restore, `status` reports the supersede lineage (this node supersedes the dead one).
#[tokio::test]
async fn status_reports_supersede_lineage() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let a = db::connect_and_load_schema(&base).await.unwrap();
    db::reset_node_federation_tables(&a).await.ok();

    let tmp = tempfile::tempdir().unwrap();
    let (sk, kid) = keystore::generate_plaintext(&tmp.path().join("a.key")).unwrap();
    identity::provision(&a, &sk, &kid, "A", "127.0.0.1:7940")
        .await
        .unwrap();
    let id = identity::load_local(&a).await.unwrap();
    let old_hex = "1220".to_string() + &"cd".repeat(32);
    identity::author_supersede(&a, &sk, &kid, &id.node_id_hex, &old_hex)
        .await
        .unwrap();

    let st = identity::status(&a, &tmp.path().join("a.key"))
        .await
        .unwrap();
    assert_eq!(
        st.supersedes.as_deref(),
        Some(old_hex.as_str()),
        "status must surface the supersede lineage"
    );
}

/// The restore door's fail-closed behaviour: a non-enroll event applied before its
/// author's genesis must be rejected with a legible error.
#[tokio::test]
async fn restore_door_rejects_non_enroll_before_its_genesis() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let a = db::connect_and_load_schema(&base).await.unwrap();
    db::reset_node_federation_tables(&a).await.ok();

    let a_sk = cairn_event::generate_key().unwrap().0;

    // Build a peer.added event from key A but DO NOT apply A's enroll first.
    let peer = synth_peer(
        &a_sk,
        "A",
        &("1220".to_string() + &"ee".repeat(32)),
        &"ff".repeat(32),
    );
    let err = a
        .execute("SELECT restore_node_event($1)", &[&peer])
        .await
        .unwrap_err();
    let db_msg = err
        .as_db_error()
        .map(|e| e.message())
        .unwrap_or("<no db message>");
    assert!(
        db_msg.contains("maps to no restored enroll"),
        "non-enroll before genesis must be rejected, got: {db_msg}"
    );
}

// ---------------------------------------------------------------------------
// Issue #193 (finding A5) — the clock-drift ceiling at the restore door.
//
// restore_node_event is deliberately self-trusting (any *signed* enroll applies —
// a fresh node has no trust set yet), and it merges hlc_state forward with GREATEST,
// unconditionally. So an attacker with access to the sneakernet restore medium could
// append ONE self-signed node.enrolled event carrying hlc_wall ≈ 2^62: restore admits
// it, the merge ratchets the fresh node's clock into the far future, and every event
// the node subsequently authors is rejected by every peer's node-door drift ceiling
// (db/007) — the node is wedged out of the federation with no self-healing path. The
// 24h ceiling's "own authored events are exempt" argument does not cover restore: the
// medium can contain other signers' events and is attacker-appendable. Same ceiling,
// same rejection, third door.
// ---------------------------------------------------------------------------

fn synth_enroll_at_wall(sk: &SigningKey, name: &str, wall: i64) -> Vec<u8> {
    let kid = hex::encode(sk.verifying_key().to_bytes());
    let body = EventBody {
        event_id: uuid::Uuid::now_v7().to_string(),
        patient_id: identity::NIL_PATIENT.into(),
        event_type: "node.enrolled".into(),
        schema_version: "node/1".into(),
        hlc: Hlc {
            wall,
            counter: 0,
            node_origin: name.into(),
        },
        t_effective: None,
        signer_key_id: kid,
        contributors: serde_json::json!([]),
        payload: serde_json::json!({ "display_name": name, "address": "127.0.0.1:7999" }),
        attachments: vec![],
        plaintext_twin: None,
        clock_grade: cairn_event::ClockGrade::SelfAsserted,
        safety: None,
    };
    sign(&body, sk).unwrap().signed_bytes
}

fn wall_now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

/// An attacker-appended far-future event on the medium is refused, and the fresh
/// node's clock is NOT ratcheted (the statement rolls back whole).
#[tokio::test]
async fn restore_door_rejects_insane_future_wall_and_does_not_ratchet() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let a = db::connect_and_load_schema(&base).await.unwrap();
    db::reset_node_federation_tables(&a).await.ok();
    a.batch_execute("UPDATE hlc_state SET hlc_wall = 0, hlc_counter = 0")
        .await
        .ok();

    let insane = wall_now_ms() + 10 * 365 * 24 * 3_600_000; // ~10 years ahead
    let other = cairn_event::generate_key().unwrap().0;
    let ev = synth_enroll_at_wall(&other, "Poison", insane);
    let err = a
        .execute("SELECT restore_node_event($1)", &[&ev])
        .await
        .expect_err("a far-future wall on the restore medium must be refused");
    let msg = err
        .as_db_error()
        .map(|e| e.message().to_string())
        .unwrap_or_default();
    assert!(
        msg.contains("clock-drift ceiling"),
        "the refusal must name the drift ceiling, got: {msg}"
    );

    let (wall, admitted): (i64, i64) = {
        let r = a
            .query_one(
                "SELECT (SELECT hlc_wall FROM hlc_state WHERE id), \
                        (SELECT count(*) FROM node_event WHERE op='enroll')",
                &[],
            )
            .await
            .unwrap();
        (r.get(0), r.get(1))
    };
    assert_eq!(
        wall, 0,
        "a drift-refused restore must not ratchet hlc_state"
    );
    assert_eq!(admitted, 0, "the poison event must never be stored");
}

/// A modestly-future wall (honest skew on the backed-up node) still restores — the
/// ceiling must not over-reject a genuine medium.
#[tokio::test]
async fn restore_door_admits_within_ceiling_future_wall() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let a = db::connect_and_load_schema(&base).await.unwrap();
    db::reset_node_federation_tables(&a).await.ok();
    a.batch_execute("UPDATE hlc_state SET hlc_wall = 0, hlc_counter = 0")
        .await
        .ok();

    let sane_future = wall_now_ms() + 3_600_000; // 1h ahead, inside the 24h ceiling
    let other = cairn_event::generate_key().unwrap().0;
    let ev = synth_enroll_at_wall(&other, "Skewed", sane_future);
    a.execute("SELECT restore_node_event($1)", &[&ev])
        .await
        .expect("a within-ceiling future wall must restore (honest skew)");
}

/// #616 — `finalize_identity` is ATOMIC: a failure between its two statements leaves NO
/// identity behind.
///
/// It authors two events: the new genesis (`provision`, which writes `local_node` and so fences
/// the restore door closed for good) and then `node.superseded`. They used to be two separate
/// autocommit statements, so a fault between them (a dropped connection, a lock timeout, a full
/// disk) left a database that was enrolled but never superseded — which `restore` then refused
/// forever, while the error escaped before the summary that names the penned records could
/// print. The operator's only move was a fresh database, discarding the pen.
///
/// The fault is made deterministic by handing the second statement a dead-node id that is not
/// hex: the federation door refuses it (`cairn_decode_hex_or_raise`, P0001), AFTER `provision`
/// has already run. If the two are one transaction, nothing of the first survives.
#[tokio::test]
async fn a_failure_between_genesis_and_supersede_leaves_no_identity() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let mut a = db::connect_and_load_schema(&base).await.unwrap();
    db::reset_node_federation_tables(&a).await.ok();

    let tmp = tempfile::tempdir().unwrap();
    let (sk, kid) = keystore::generate_plaintext(&tmp.path().join("a.key")).unwrap();
    let err = cairn_node::restore::finalize_identity(
        &mut a,
        &sk,
        &kid,
        "restored",
        "127.0.0.1:7921",
        "not-a-hex-node-id",
    )
    .await
    .expect_err("premise: the supersede is refused, after the genesis was authored");
    assert!(
        format!("{err:#}").contains("superseded_node_id_hex"),
        "premise: it is the SECOND statement that failed: {err:#}"
    );

    assert!(
        identity::load_local_opt(&a).await.unwrap().is_none(),
        "A HALF-FINALIZED RESTORE MUST NOT EXIST: the genesis committed without its supersede, \
         so local_node is written and `restore` will refuse this database forever (#616)"
    );
    let enrolled: i64 = a
        .query_one("SELECT count(*) FROM node_event WHERE op = 'enroll'", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        enrolled, 0,
        "and no genesis event survives in the log either"
    );

    // And the same database can still be finalized — the retry the operator needs.
    let old_hex = "1220".to_string() + &"cd".repeat(32);
    cairn_node::restore::finalize_identity(
        &mut a,
        &sk,
        &kid,
        "restored",
        "127.0.0.1:7921",
        &old_hex,
    )
    .await
    .expect("a clean retry into the same database succeeds");
    assert!(identity::load_local_opt(&a).await.unwrap().is_some());
}
