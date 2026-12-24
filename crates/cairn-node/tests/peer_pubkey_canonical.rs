//! #392 — a peer's public key is stored in ONE spelling, so the trust set's exact readers match it.
//!
//! ## The defect
//!
//! `trust_peer.peer_pubkey` was stored verbatim from the `peer.added` payload, and every reader of
//! the trust set compares it EXACTLY: `sync.rs::refresh_trust_set` (the mTLS pin's snapshot),
//! `cairn-sync`'s `look_up_peer_trust` (the #231 custody pin), and db/007's own genesis arm
//! (`peer_pubkey = v_signer`). The presented value is always lowercase hex (`hex::encode`). So a
//! `peer.added` carrying UPPERCASE hex made a row an operator could see in psql that never matched
//! anything — and the refusal then told them the peer was "not among this node's admitted peers",
//! the backwards diagnosis the issue was filed about.
//!
//! The CLI cannot produce one (`verify_pairing_bundle` refuses a non-canonical bundle), so this is
//! the in-DB floor's job (principle 12): a caller holding the node key can reach `submit_node_event`
//! without the CLI.
//!
//! ## What this suite pins
//!
//! * the pairing door stores the CANONICAL (lowercase) form, and that is what makes the peer's
//!   genesis admissible — the end-to-end consequence, not just the column's spelling;
//! * a key that is not 32 bytes of hex is refused there LEGIBLY (P0001, naming the door and field)
//!   rather than stored as a row that can never match;
//! * the restore door FOLDS the case but refuses nothing new: it aborts the whole restore on any
//!   raise, so narrowing it would brick a medium the old door accepted.
//!
//! The readers deliberately stay exact; folding at a reader alone would make custody admit a peer
//! the mTLS pin still rejects. DB-backed: needs `$CAIRN_TEST_PG`, takes `db::test_serial_guard`.

#[path = "common/node_plane_kit.rs"]
mod node_plane_kit;

use cairn_event::{generate_key, Hlc, PairingBundle};
use cairn_node::{db, identity};
use node_plane_kit::{
    call, cs, fresh_node, genesis_event, key_hex, node_event, node_id_hex, node_id_of, refusal,
};
use tokio_postgres::Client;
use uuid::Uuid;

/// A `peer.added` naming `subject_hex` and carrying `pubkey` verbatim, signed by `sk` — the shape
/// `identity::author_peer` writes, built by hand so the key can be anything at all.
fn peer_added_with_key(sk: &cairn_event::SigningKey, subject_hex: &str, pubkey: &str) -> Vec<u8> {
    node_event(
        sk,
        "peer.added",
        Uuid::now_v7(),
        2,
        serde_json::json!({
            "peer_node_id_hex": subject_hex,
            "peer_pubkey": pubkey,
            "role": "peer",
        }),
    )
}

/// What `trust_peer` holds as the key of the peer whose node id is `subject_hex`.
async fn stored_key(c: &Client, subject_hex: &str) -> Option<String> {
    c.query_opt(
        "SELECT peer_pubkey FROM trust_peer WHERE peer_node_id = decode($1, 'hex')",
        &[&subject_hex],
    )
    .await
    .unwrap()
    .and_then(|r| r.get(0))
}

/// The issue's own scenario, end to end. A pairing whose key is written in uppercase — through
/// the real `identity::author_peer`, with a bundle the CLI would never build — must still yield a
/// peer whose genesis THIS node admits. Before #392 the row read `ABCD…`, the genesis arm compared
/// it to the lowercase `signer_key_id`, and the peer was refused as "un-trusted or mismatched".
#[tokio::test]
async fn an_uppercase_peer_key_is_stored_canonical_and_its_genesis_is_admitted() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let a = fresh_node(&base).await;

    let (b_sk, _) = generate_key().unwrap();
    let b_genesis = genesis_event(&b_sk, Uuid::now_v7(), "B");
    let b_key = key_hex(&b_sk);
    let bundle = PairingBundle {
        node_id_hex: node_id_of(&b_genesis),
        fingerprint: cairn_event::short_fingerprint(&b_key).unwrap(),
        pubkey_hex: b_key.to_uppercase(),
        address: "127.0.0.1:7998".into(),
        // Runtime-derived and inert (house rule 6; #530): nothing reads it back.
        nonce: format!("fixture-{}", Uuid::now_v7()),
        hlc: Hlc {
            wall: 0,
            counter: 0,
            node_origin: a.node_id.clone(),
        },
    };
    identity::author_peer(
        &a.db,
        &a.sk,
        &key_hex(&a.sk),
        &a.node_id,
        &bundle,
        Some("peer"),
    )
    .await
    .expect("a well-formed key in uppercase is a valid key, so the pairing must be authored");

    assert_eq!(
        stored_key(&a.db, &bundle.node_id_hex).await.as_deref(),
        Some(b_key.as_str()),
        "the trust set must hold the canonical lowercase key — the spelling every exact reader \
         (mTLS pin, custody pin, genesis arm) is handed"
    );
    call(&a.db, "apply_remote_node_event", &b_genesis)
        .await
        .expect("the peer was paired, so its genesis must be admitted — the row must MATCH");
}

/// A key that is not 32 bytes of hex can never match a presented key, so storing it builds the
/// silent never-matching row. It is refused at the pairing door instead — with the skip-and-advance
/// code every node door uses (#621) and a message naming the door and the field.
#[tokio::test]
async fn a_malformed_peer_key_is_refused_legibly_at_the_pairing_door() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let a = fresh_node(&base).await;
    let good = key_hex(&generate_key().unwrap().0);

    let cases: [(&str, String); 5] = [
        ("whitespace-padded", format!(" {good} ")),
        ("a non-hex digit", format!("{}zz", &good[..62])),
        ("an odd number of digits", good[..63].to_string()),
        ("31 bytes, not an Ed25519 key", good[..62].to_string()),
        ("empty", String::new()),
    ];
    for (lineage, (what, key)) in (20u8..).zip(cases) {
        let subject = node_id_hex(lineage);
        let r = refusal(
            &a.db,
            "submit_node_event",
            &peer_added_with_key(&a.sk, &subject, &key),
        )
        .await;
        assert_eq!(r.sqlstate, "P0001", "{what}: {}", r.message);
        assert!(
            r.message.contains("submit_node_event") && r.message.contains("peer_pubkey"),
            "{what}: the refusal must name its door and the field; got: {}",
            r.message
        );
        assert_eq!(
            stored_key(&a.db, &subject).await,
            None,
            "{what}: a refused pairing must leave no row behind"
        );
    }
}

/// The restore door folds the case and refuses nothing it used to accept. It aborts the WHOLE
/// restore on any raise, mid-disaster, on an operator's only copy — so a key the old submit door
/// let through must still restore. Folding the case still cures the issue's row on the way in.
#[tokio::test]
async fn the_restore_door_folds_the_case_but_narrows_nothing() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    db::reset_node_federation_tables(&c)
        .await
        .expect("a leftover local_node fences the restore door closed (#296)");
    let (sk, _) = generate_key().unwrap();
    call(
        &c,
        "restore_node_event",
        &genesis_event(&sk, Uuid::now_v7(), "Restored"),
    )
    .await
    .expect("the medium's own genesis restores first, so its key resolves");

    let peer_key = key_hex(&generate_key().unwrap().0);
    let upper = node_id_hex(40);
    call(
        &c,
        "restore_node_event",
        &peer_added_with_key(&sk, &upper, &peer_key.to_uppercase()),
    )
    .await
    .expect("an uppercase key restores");

    let short = node_id_hex(41);
    call(
        &c,
        "restore_node_event",
        &peer_added_with_key(&sk, &short, &peer_key[..62]),
    )
    .await
    .expect("restore must not refuse a key the pre-#392 submit door could have stored");

    // `trust_peer` reads local_node, which restore does not write, so ask node_event directly.
    let held: Vec<(String, String)> = c
        .query(
            "SELECT encode(subject_node_id, 'hex'), peer_pubkey FROM node_event
              WHERE op = 'peer' ORDER BY subject_node_id",
            &[],
        )
        .await
        .unwrap()
        .iter()
        .map(|r| (r.get(0), r.get(1)))
        .collect();
    let mut want = vec![
        (upper, peer_key.clone()),
        (short, peer_key[..62].to_string()),
    ];
    want.sort();
    assert_eq!(held, want, "uppercase folded, the short key kept as it was");
}
