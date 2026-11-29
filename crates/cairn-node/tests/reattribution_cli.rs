//! `cairn-node note-reattribute` (slice 2, Task 8), driven through the real binary: a move the
//! floor admits prints what moved; a move it refuses reaches the clinician in the floor's own
//! words; a basis outside the five is refused before anything is signed.
//!
//! Real Postgres for the first two, gated on `$CAIRN_TEST_PG`, serialized via
//! `db::test_serial_guard`.

mod common;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;

use cairn_node::db;
use cairn_node::fsio::atomic_write;
use common::cs;
use reattribution_kit::*;
use std::process::{Command, Output};
use uuid::Uuid;

/// Run `note-reattribute` as the fixture's note author, whose in-memory key is written to a
/// plaintext key file (the 32-byte seed, as `keystore::generate_plaintext` writes one).
fn run(base: &str, w: &World, note: Uuid, to: Uuid, dir: &std::path::Path) -> Output {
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

#[tokio::test]
async fn a_note_moved_by_the_cli_names_what_moved() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let (root, vouch, addendum) = compound(&mut c, &w, w.a).await;
    let dir = tempfile::tempdir().unwrap();

    let out = run(&base, &w, root, w.b, dir.path());
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout {stdout}\nstderr {stderr}"
    );
    assert!(
        stdout.contains(&format!(
            "moved note {root} from chart {} to chart {}",
            w.a, w.b
        )),
        "{stdout}"
    );
    for id in [root, vouch, addendum] {
        assert!(
            stdout.contains(&format!("  {id}")),
            "{id} not listed: {stdout}"
        );
    }
    let on_b = cairn_node::note::read::list_patient_notes(&c, w.b)
        .await
        .unwrap();
    assert!(
        on_b.notes.iter().any(|n| n.event_id == root),
        "the note reads on B"
    );
}

#[tokio::test]
async fn a_refused_move_reaches_the_clinician_in_the_floors_words() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let (root, _, _) = compound(&mut c, &w, w.a).await;
    let nobody = Uuid::now_v7();
    let dir = tempfile::tempdir().unwrap();

    let out = run(&base, &w, root, nobody, dir.path());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_ne!(out.status.code(), Some(0), "refused, so not success");
    assert!(
        stderr.contains(&format!("chart {nobody} is not registered on this node")),
        "{stderr}"
    );
    let on_a = cairn_node::note::read::list_patient_notes(&c, w.a)
        .await
        .unwrap();
    assert!(
        on_a.notes.iter().any(|n| n.event_id == root),
        "nothing moved"
    );
}

/// Refused by the argument parser: no key is read and no database is touched.
#[test]
fn a_basis_outside_the_five_is_refused_naming_them() {
    let out = Command::new(env!("CARGO_BIN_EXE_cairn-node"))
        .args(["--conn", "host=invalid", "note-reattribute", "--note"])
        .arg(Uuid::now_v7().to_string())
        .arg("--to")
        .arg(Uuid::now_v7().to_string())
        .args([
            "--reason",
            "x",
            "--attester-key",
            "/nonexistent",
            "--basis",
            "mistake",
        ])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{stderr}");
    assert!(
        stderr.contains("misfiled, wrong-chart, wrong-mark, identity-theft, other"),
        "{stderr}"
    );
}
