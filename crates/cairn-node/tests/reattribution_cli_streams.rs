//! `cairn-node reattribute <event>` (slice 4a, Task 5; #1219), driven through the real binary:
//! one verb moves the whole statement ANY of its events belongs to (a note from an addendum, an
//! allergy line from its challenge, a demographic entry), a kind this build does not move is
//! refused in the door's own words, and the old `note-reattribute --note` spelling still works.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

#[path = "common/allergy_line_kit.rs"]
mod allergy_line_kit;
mod common;
#[path = "common/demographic_kit.rs"]
mod demographic_kit;
#[path = "common/medication_kit.rs"]
mod medication_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_cli_kit.rs"]
mod reattribution_cli_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;

use cairn_node::db;
use cairn_node::fsio::atomic_write;
use cairn_node::patient::demographic::DemographicFact;
use common::cs;
use reattribution_cli_kit::{provisioned, run, text};
use reattribution_kit::*;
use std::process::{Command, Output};
use uuid::Uuid;

/// Run `cairn-node reattribute <event> --to .. --reason ..` as the fixture's human, whose key is
/// written to a plaintext key file (the 32-byte seed).
fn reattribute(base: &str, w: &World, event: Uuid, to: Uuid, dir: &std::path::Path) -> Output {
    let key = dir.join("author.key");
    atomic_write(&key, &w.human_sk.to_bytes(), Some(0o600)).unwrap();
    Command::new(env!("CARGO_BIN_EXE_cairn-node"))
        .args(["--conn", base, "reattribute"])
        .arg(event.to_string())
        .arg("--to")
        .arg(to.to_string())
        .args(["--reason", REASON, "--attester-key"])
        .arg(&key)
        .output()
        .expect("the binary runs")
}

#[tokio::test]
async fn reattribute_on_a_note_root_and_on_an_addendum_moves_the_same_note() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    provisioned(&c).await;
    let w = world(&c).await;
    let (root, vouch, addendum) = compound(&mut c, &w, w.a).await;
    let dir = tempfile::tempdir().unwrap();

    // From the ADDENDUM (not the root): the whole note still moves, and it is named a note.
    let out = reattribute(&base, &w, addendum, w.b, dir.path());
    let (stdout, stderr) = text(&out);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout {stdout}\nstderr {stderr}"
    );
    assert!(
        stdout.contains(&format!(
            "moved note {addendum} from chart {} to chart {}",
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
async fn reattribute_on_an_allergy_challenge_moves_the_whole_line() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    provisioned(&c).await;
    let w = world(&c).await;
    let l = allergy_line_kit::line(&mut c, &w, w.a).await;
    let dir = tempfile::tempdir().unwrap();

    let out = reattribute(&base, &w, l.challenge, w.b, dir.path());
    let (stdout, stderr) = text(&out);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout {stdout}\nstderr {stderr}"
    );
    assert!(stdout.contains("5 events"), "{stdout}");
    for id in l.all() {
        assert!(
            stdout.contains(&format!("  {id}")),
            "{id} not listed: {stdout}"
        );
    }
}

#[tokio::test]
async fn reattribute_on_a_demographic_event_prints_pending() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    provisioned(&c).await;
    let w = world(&c).await;
    let ids = demographic_kit::fact(
        &mut c,
        &w.node_sk,
        &w.node_kid,
        w.a,
        DemographicFact::AdministrativeSex {
            value: "female".into(),
        },
    )
    .await;
    let dir = tempfile::tempdir().unwrap();

    let out = reattribute(&base, &w, ids[0], w.b, dir.path());
    let (stdout, stderr) = text(&out);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout {stdout}\nstderr {stderr}"
    );
    assert!(stdout.contains("pending"), "{stdout}");
    assert!(
        stdout.contains("reattribution-countersign --move"),
        "{stdout}"
    );
}

#[tokio::test]
async fn reattribute_on_a_reconciliation_event_is_refused_in_the_doors_words() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    provisioned(&c).await;
    let w = world(&c).await;
    // A reconciliation names two medication lines, so it belongs to no statement (slice 4b).
    let med = medication_kit::reconciliation_event(&mut c, &w.node_sk, &w.node_kid, w.a).await;
    let dir = tempfile::tempdir().unwrap();

    let out = reattribute(&base, &w, med, w.b, dir.path());
    let (_, stderr) = text(&out);
    assert_ne!(out.status.code(), Some(0), "refused, so not success");
    assert!(
        stderr.contains(&format!(
            "event {med} cannot be moved in this build, or it or the statement it belongs to cannot be read on this node"
        )),
        "{stderr}"
    );
}

#[tokio::test]
async fn note_reattribute_still_works() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    provisioned(&c).await;
    let w = world(&c).await;
    let (root, _, _) = compound(&mut c, &w, w.a).await;
    let dir = tempfile::tempdir().unwrap();

    let out = run(&base, &w, root, w.b, dir.path());
    let (stdout, stderr) = text(&out);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout {stdout}\nstderr {stderr}"
    );
    assert!(stdout.contains(&format!("moved note {root}")), "{stdout}");

    // The old spelling names what it moved by what the event is, not by how it was typed.
    let allergy = allergy_line_kit::entry(&mut c, &w, w.a, "latex", None).await;
    let (stdout, stderr) = text(&run(&base, &w, allergy, w.b, dir.path()));
    let want = format!("moved the statement of event {allergy} from chart");
    assert!(stdout.contains(&want), "stdout {stdout}\nstderr {stderr}");
}
