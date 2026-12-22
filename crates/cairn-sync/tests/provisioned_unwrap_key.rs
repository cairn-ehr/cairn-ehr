//! Issue #517 — `cairn-sync pull` started from a PROVISIONED custody file, end to end.
//!
//! # The gap this file closes
//!
//! ADR-0066 made a node's X25519 unwrap key INDEPENDENT of its signing key: `cairn-node` mints it,
//! seals it into a `<key>.unwrap` file and registers its public half in `node_unwrap_key`, and
//! `cairn-sync` LOADS it at startup (`src/unwrap_key.rs`, #503). The decision table behind that
//! load is unit-tested there. The headline behaviour was not: every two-node scenario in
//! `clinical_pull.rs` registers a key DERIVED from the signing seed and writes no `.unwrap` file,
//! so every one of them takes the pre-ADR-0066 fallback arm. Nothing ever started the real binary
//! from a genuinely provisioned custody file, and nothing passed `--unwrap-key`.
//!
//! # Why a generated key makes every phase here airtight
//!
//! Node B's custody key is GENERATED (`generate_unwrap_sealed`, exactly what provisioning does),
//! never derived. So the derived fallback can never match what B registered — on this node it can
//! only REFUSE. That turns every success below into proof of the `FileOutcome::Loaded` arm: a pull
//! that obtains custody at all can only have obtained it by reading and unsealing the file. If the
//! file were silently ignored, the daemon would refuse to start and the test would go red.
//!
//! # The five pulls, in order
//!
//! 1. **A divergent key file refuses.** `--unwrap-key` names a well-formed sealed key that is not
//!    the one B registered. The daemon must not start, and B's log must not change — the refusal
//!    comes before any network IO. Then the same flag naming a path with NO file behind it (a typo,
//!    or #515's wrong directory) must refuse too, never quietly fall back to a derived key.
//! 2. **The sibling default loads.** The sealed file sits at `<cairn-sync --key>.unwrap`. That is
//!    placed DELIBERATELY: `cairn-sync --key` is a hex seed file while `cairn-node --key` is raw or
//!    sealed (#515), so a real deployment's `.unwrap` sits beside cairn-node's key, and cairn-sync
//!    finds it by default only when an operator puts it beside the hex key. Custody crosses the
//!    wire and B's own stored DEK opens with the generated secret.
//! 3. **With the file moved away, the default refuses.** The anti-vacuity step for 4: it proves
//!    the sibling is genuinely gone, so 4 cannot be passing on the default.
//! 4. **`--unwrap-key` at a non-sibling path loads.** B's clinical tier is wiped, and a `--full`
//!    pull naming the moved file brings custody back.
//!
//! # What this file does NOT cover
//!
//! Node A, the SERVING side, still runs on the derived fallback, exactly as `clinical_pull.rs`
//! does: its `serve` harness takes no environment, and the serve arm calls the same
//! `resolve_at_startup` as `pull`. `requeue` and `run` are likewise not driven from a file here.
//!
//! Skips unless BOTH `CAIRN_TEST_PG` (node A) and `CAIRN_TEST_PG2` (node B) are set. Serialized via
//! cairn-node's `db::test_serial_guard` on `CAIRN_TEST_PG`, like every suite that TRUNCATEs these
//! tables.

#[path = "common/dead_node.rs"]
mod dead_node;
use dead_node::*;

#[path = "common/serve.rs"]
mod serve_harness;
use serve_harness::serve;

use cairn_event::SigningKey;
use cairn_node::{db, identity};
use std::path::Path;
use std::process::{Command, Output};
use tempfile::TempDir;
use tokio_postgres::Client;

/// A's serve port. Below every kernel's ephemeral floor (#263, see `clinical_pull.rs`), and used by
/// no other test.
const LISTEN: &str = "127.0.0.1:25730";

/// An operator passphrase built at RUNTIME (house rule 6: it feeds Argon2id, a crypto context, so a
/// literal would trip CodeQL's hard-coded-cryptographic-value query). Same shape as the fixture in
/// `src/unwrap_key.rs`'s unit tests.
fn passphrase_fixture(tag: u8) -> String {
    (0..24u8)
        .map(|i| char::from(b'a' + ((tag ^ i) % 26)))
        .collect()
}

/// Mint a sealed custody key file at `path`, the way `cairn-node` provisions one, and return the
/// public half to register.
fn provision_sealed_unwrap(path: &Path, passphrase: &str) -> cairn_event::keys::PublicKey32 {
    let code = cairn_keystore::seal::generate_recovery_code();
    cairn_keystore::keystore::generate_unwrap_sealed(path, passphrase, &code)
        .expect("mint a sealed unwrap key file")
}

/// Run the shipped binary's `pull` from B against A, with the passphrase in the environment the
/// way an operator supplies it. Always set explicitly, so an outer `CAIRN_KEY_PASSPHRASE` can never
/// leak into the child.
fn pull(conn_b: &str, key_b: &str, unwrap_key: Option<&str>, full: bool, pass: &str) -> Output {
    let mut args = vec![
        "pull",
        "--conn",
        conn_b,
        "--peer",
        LISTEN,
        "--peer-name",
        "node-a",
        "--key",
        key_b,
    ];
    if let Some(p) = unwrap_key {
        args.extend(["--unwrap-key", p]);
    }
    if full {
        args.push("--full");
    }
    Command::new(env!("CARGO_BIN_EXE_cairn-sync"))
        .args(&args)
        .env("CAIRN_KEY_PASSPHRASE", pass)
        .output()
        .expect("run the cairn-sync binary")
}

fn streams(out: &Output) -> String {
    format!(
        "status: {}\nstdout: {}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// The #231 peering ceremony: A re-wraps a DEK only for a puller in its trust set. Both node planes
/// are genuinely provisioned and A authors a real `peer.added`, as `cairn-node pair` does (the
/// fuller, commented version is `clinical_pull.rs`'s `admit_puller_to_trust_set`).
async fn admit_b_to_a(
    a: &Client,
    sk_a: &SigningKey,
    kid_a: &str,
    b: &Client,
    sk_b: &SigningKey,
    kid_b: &str,
) {
    identity::provision(a, sk_a, kid_a, "node-a", "127.0.0.1:7900")
        .await
        .expect("provision A's node plane");
    identity::provision(b, sk_b, kid_b, "node-b", "127.0.0.1:7901")
        .await
        .expect("provision B's node plane");
    let id_a = identity::load_local(a).await.expect("A's identity");
    let id_b = identity::load_local(b).await.expect("B's identity");
    let bundle = cairn_event::PairingBundle {
        node_id_hex: id_b.node_id_hex.clone(),
        pubkey_hex: kid_b.into(),
        address: "127.0.0.1:7901".into(),
        fingerprint: cairn_event::short_fingerprint(kid_b).unwrap(),
        nonce: "n".into(),
        hlc: cairn_event::Hlc {
            wall: 0,
            counter: 0,
            node_origin: id_b.node_id_hex.clone(),
        },
    };
    identity::author_peer(a, sk_a, kid_a, &id_a.node_id_hex, &bundle, Some("peer"))
        .await
        .expect("A authors peer.added for B");
}

async fn event_log_rows(c: &Client) -> i64 {
    c.query_one("SELECT count(*) FROM event_log", &[])
        .await
        .expect("count the log")
        .get(0)
}

/// Assert B holds the record's clear view AND that the DEK B stored opens with `secret` — the
/// generated key from the file. The twin is the property (the chart is readable); the DEK opening
/// under the FILE's key, which the derived key could never do, is what pins the `Loaded` arm.
async fn assert_custody_is_the_files(
    b: &Client,
    record: &DeadNodeRecord,
    secret: &cairn_event::keys::Secret32,
    phase: &str,
    out: &Output,
) {
    assert_eq!(
        twin_after_release(b, record).await.as_deref(),
        Some(record.twin.as_str()),
        "{phase}: B must be able to read the sealed body it pulled\n{}",
        streams(out)
    );
    let stored: Vec<u8> = b
        .query_one(
            "SELECT d.dek_wrapped FROM event_dek d \
               JOIN event_log e ON e.event_id = d.event_id \
              WHERE e.content_address = $1",
            &[&record.digest],
        )
        .await
        .expect("B holds custody of the pulled event")
        .get(0);
    cairn_event::seal::unwrap_dek(&stored, secret).unwrap_or_else(|e| {
        panic!("{phase}: B's stored DEK must open with the provisioned file's key: {e:?}")
    });
}

#[tokio::test]
async fn pull_runs_from_a_provisioned_unwrap_key_file_and_refuses_a_divergent_one() {
    let (Some(base_a), Some(base_b)) = (cs(), std::env::var("CAIRN_TEST_PG2").ok()) else {
        eprintln!("skipped: set CAIRN_TEST_PG and CAIRN_TEST_PG2");
        return;
    };
    let _guard = db::test_serial_guard(&base_a).await.unwrap();

    // --- node A: one born-sealed medication, custody on the (derived) registered key ---
    let mut a = db::connect_and_load_schema(&base_a).await.unwrap();
    reset(&a).await;
    db::reset_node_federation_tables(&a).await.unwrap();
    let (sk_a, kid_a) = cairn_event::generate_key().unwrap();
    a.execute(
        "SELECT enroll_actor('device', '{\"role\":\"ward-terminal\"}', $1)",
        &[&kid_a],
    )
    .await
    .unwrap();
    register_unwrap_key(&a, &sk_a).await;
    let record = author_sealed_record(&mut a, &sk_a, &kid_a).await;

    // --- node B: a GENERATED, sealed custody key beside its hex --key file ---
    let b = db::connect_and_load_schema(&base_b).await.unwrap();
    reset(&b).await;
    db::reset_node_federation_tables(&b).await.unwrap();
    b.execute(
        "SELECT enroll_actor('device', '{\"role\":\"ward-terminal\"}', $1)",
        &[&kid_a],
    )
    .await
    .unwrap();
    let (sk_b, kid_b) = cairn_event::generate_key().unwrap();
    let keydir = TempDir::new().unwrap();
    let key_a = write_key_file(keydir.path(), "node-a.key", &sk_a);
    let key_b = write_key_file(keydir.path(), "node-b.key", &sk_b);
    // The sibling path is computed by the SAME rule the daemon uses, never spelled by hand.
    let sibling = cairn_keystore::keystore::unwrap_key_path_for(Path::new(&key_b));
    let pass = passphrase_fixture(0x51);
    let registered = provision_sealed_unwrap(&sibling, &pass);
    b.execute(
        "SELECT cairn_register_unwrap_key($1)",
        &[&registered.as_bytes().as_slice()],
    )
    .await
    .expect("register B's provisioned custody key");
    let b_secret = cairn_keystore::keystore::load_unwrap_secret(&sibling, Some(&pass))
        .expect("the provisioned file opens under its passphrase");

    admit_b_to_a(&a, &sk_a, &kid_a, &b, &sk_b, &kid_b).await;
    let _serve = serve(env!("CARGO_BIN_EXE_cairn-sync"), &base_a, LISTEN, &key_a);

    // --- 1. a well-formed key file that is not the one B registered: refuse to start ---
    let otherdir = TempDir::new().unwrap();
    let stranger = otherdir.path().join("stranger.unwrap");
    provision_sealed_unwrap(&stranger, &pass);
    let log_before = event_log_rows(&b).await;
    let out = pull(&base_b, &key_b, stranger.to_str(), false, &pass);
    assert!(
        !out.status.success(),
        "a divergent custody key must stop the daemon\n{}",
        streams(&out)
    );
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("is not the one this database registered"),
        "the refusal must say WHY — the key file diverges from the registration\n{}",
        streams(&out)
    );
    assert_eq!(
        event_log_rows(&b).await,
        log_before,
        "the refusal comes before any network IO: nothing may have been pulled"
    );

    // An explicitly named path with nothing there: the operator meant THAT file, so its absence
    // must refuse rather than read as "nothing was provisioned".
    let typo = otherdir.path().join("typo.unwrap");
    let out = pull(&base_b, &key_b, typo.to_str(), false, &pass);
    assert!(
        !out.status.success()
            && String::from_utf8_lossy(&out.stderr).contains("explicitly-named --unwrap-key path"),
        "a missing --unwrap-key file must refuse, naming the flag\n{}",
        streams(&out)
    );
    assert_eq!(event_log_rows(&b).await, log_before);

    // --- 2. the sealed sibling default: the Loaded arm, custody across the wire ---
    let out = pull(&base_b, &key_b, None, false, &pass);
    assert!(out.status.success(), "pull failed\n{}", streams(&out));
    assert_custody_is_the_files(&b, &record, &b_secret, "sibling default", &out).await;

    // --- 3. move the file away: the default is now absent, and the derived key must refuse ---
    let moved = otherdir.path().join("custody.unwrap");
    std::fs::rename(&sibling, &moved).expect("move the custody file off the sibling path");
    wipe_clinical_tier(&b).await;
    let out = pull(&base_b, &key_b, None, true, &pass);
    assert!(
        !out.status.success(),
        "ANTI-VACUITY for step 4: with no sibling file, the derived key cannot match B's generated \
         registration, so the default must refuse\n{}",
        streams(&out)
    );
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("no unwrap-key file at"),
        "and it must refuse for the ABSENT file, not some other reason\n{}",
        streams(&out)
    );

    // --- 4. --unwrap-key at a non-sibling path: custody lands again ---
    let out = pull(&base_b, &key_b, moved.to_str(), true, &pass);
    assert!(
        out.status.success(),
        "pull --unwrap-key failed\n{}",
        streams(&out)
    );
    assert_custody_is_the_files(&b, &record, &b_secret, "--unwrap-key", &out).await;
}
