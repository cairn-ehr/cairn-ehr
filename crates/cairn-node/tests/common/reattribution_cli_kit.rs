//! The `cairn-node` binary, driven by the reattribution CLI suites (#1219): provision a node
//! identity when none is there, run `note-reattribute` as the fixture's human, and read what the
//! binary printed. Moved verbatim out of `reattribution_cli.rs` (plus `pub`), so
//! `reattribution_cli_streams.rs` shares one copy.
//!
//! Include it with `#[path = "common/reattribution_cli_kit.rs"] mod reattribution_cli_kit;`,
//! in a suite that also declares `mod common;` and the `reattribution_kit` module (with
//! `note_vouch_kit`, which that one needs). Kept out of `common/mod.rs` so its helpers do not join
//! `identity_scaffolding_shared.rs`'s derived list (the reattribution_kit precedent).
#![allow(dead_code)] // each including suite uses a different subset

use crate::reattribution_kit::{World, REASON};
use cairn_node::db;
use cairn_node::fsio::atomic_write;
use std::process::{Command, Output};
use uuid::Uuid;

/// The verbs read this node's identity (`local_node`) for the HLC origin, and other suites clear
/// that table. Provision a node when none is there, so this suite does not lean on whichever
/// suite ran before it (it failed with "node not provisioned" when run on its own).
pub async fn provisioned(c: &tokio_postgres::Client) {
    if cairn_node::identity::load_local_opt(c)
        .await
        .unwrap()
        .is_some()
    {
        return;
    }
    db::reset_node_federation_tables(c).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (sk, kid) = cairn_node::keystore::generate_plaintext(&dir.path().join("node.key")).unwrap();
    cairn_node::identity::provision(c, &sk, &kid, "cli", "127.0.0.1:7999")
        .await
        .unwrap();
}

/// Run `note-reattribute` as the fixture's note author, whose in-memory key is written to a
/// plaintext key file (the 32-byte seed, as `keystore::generate_plaintext` writes one).
pub fn run(base: &str, w: &World, note: Uuid, to: Uuid, dir: &std::path::Path) -> Output {
    let key = dir.join("author.key");
    atomic_write(&key, &w.human_sk.to_bytes(), Some(0o600)).unwrap();
    Command::new(env!("CARGO_BIN_EXE_cairn-node"))
        .args(["--conn", base, "note-reattribute", "--note"])
        .arg(note.to_string())
        .arg("--to")
        .arg(to.to_string())
        .args(["--reason", REASON, "--attester-key"])
        .arg(&key)
        .output()
        .expect("the binary runs")
}

/// Run `verb` with `args` as the holder of `sk` (the 32-byte seed in a key file, as `run` writes
/// one).
pub fn run_verb(
    base: &str,
    sk: &cairn_event::SigningKey,
    dir: &std::path::Path,
    verb: &str,
    args: &[&str],
) -> Output {
    let key = dir.join(format!("{verb}.key"));
    atomic_write(&key, &sk.to_bytes(), Some(0o600)).unwrap();
    Command::new(env!("CARGO_BIN_EXE_cairn-node"))
        .args(["--conn", base, verb])
        .args(args)
        .arg("--attester-key")
        .arg(&key)
        .output()
        .expect("the binary runs")
}

pub fn text(o: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}
