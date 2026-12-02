//! `cairn-node reattribute <event>` (slice 4a, Task 5; slice 4b, Task 5; #1219), driven through
//! the real binary: one verb moves the whole statement ANY of its events belongs to (a note from
//! an addendum, an allergy line from its challenge, a medication line from a dose change, a
//! demographic entry), a kind this build does not move is refused in the door's own words, and
//! the old `note-reattribute --note` spelling still works. A medication line holding a given dose
//! moves only when `--dose-received-by` says who received it; the tray and the countersigner are
//! shown what the mover stated.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

#[path = "common/allergy_line_kit.rs"]
mod allergy_line_kit;
mod common;
#[path = "common/demographic_kit.rs"]
mod demographic_kit;
#[path = "common/given_kit.rs"]
mod given_kit;
#[path = "common/med_restore_kit.rs"]
mod med_restore_kit;
#[path = "common/medication_kit.rs"]
mod medication_kit;
#[path = "common/medication_line_kit.rs"]
mod medication_line_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_cli_kit.rs"]
mod reattribution_cli_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;
#[allow(unused_macros)] // this suite builds its own world, not set_aside_kit's `rig!`
#[macro_use]
#[path = "common/set_aside_kit.rs"]
mod set_aside_kit;

use cairn_node::db;
use cairn_node::fsio::atomic_write;
use cairn_node::patient::demographic::DemographicFact;
use common::cs;
use reattribution_cli_kit::{provisioned, run, run_verb, text};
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

// ---------------------------------------------------------------------------------------------
// Slice 4b: a medication line
// ---------------------------------------------------------------------------------------------

/// The fixed line the tray and the countersigner print for a move that states `word`.
fn stated(word: &str) -> String {
    format!("the mover states who received a dose recorded as given: {word}")
}

#[tokio::test]
async fn reattribute_on_a_dose_change_moves_the_whole_line() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    provisioned(&c).await;
    let w = world(&c).await;
    let l = medication_line_kit::line(&mut c, &w, w.a).await;
    let dir = tempfile::tempdir().unwrap();

    let out = reattribute(&base, &w, l.dose_change, w.b, dir.path());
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
async fn a_given_dose_without_the_flag_is_refused_in_the_doors_words() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    provisioned(&c).await;
    let w = world(&c).await;
    let l = medication_line_kit::line(&mut c, &w, w.a).await;
    medication_line_kit::given(&mut c, &w, w.a, l.thread).await;
    let dir = tempfile::tempdir().unwrap();

    let out = reattribute(&base, &w, l.dose_change, w.b, dir.path());
    let (_, stderr) = text(&out);
    assert_ne!(out.status.code(), Some(0), "refused, so not success");
    assert!(
        stderr.contains("the move must state who received it"),
        "{stderr}"
    );
}

#[tokio::test]
async fn with_destination_it_waits_and_the_tray_says_what_was_stated() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    provisioned(&c).await;
    let w = world(&c).await;
    let l = medication_line_kit::line(&mut c, &w, w.a).await;
    medication_line_kit::given(&mut c, &w, w.a, l.thread).await;
    let dir = tempfile::tempdir().unwrap();

    let (event, to) = (l.dose_change.to_string(), w.b.to_string());
    let out = run_verb(
        &base,
        &w.human_sk,
        dir.path(),
        "reattribute",
        &[
            &event,
            "--to",
            &to,
            "--reason",
            REASON,
            "--dose-received-by",
            "destination",
        ],
    );
    let (stdout, stderr) = text(&out);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout {stdout}\nstderr {stderr}"
    );
    assert!(stdout.contains("pending"), "{stdout}");

    let tray = Command::new(env!("CARGO_BIN_EXE_cairn-node"))
        .args(["--conn", &base, "reattribution-pending"])
        .output()
        .unwrap();
    let (tray, stderr) = text(&tray);
    assert!(
        tray.contains(&stated("destination")),
        "tray {tray}\nstderr {stderr}"
    );

    // The countersigner reads the same line before signing.
    let rita = note_vouch_kit::member(&c, "rita", "Dr Rita", "senior-clinician").await;
    c.execute("SELECT cairn_countersigner_console_set('rita', true)", &[])
        .await
        .unwrap();
    let id: String = c
        .query_one(
            "SELECT move::text FROM cairn_reattribution_pending(NULL) LIMIT 1",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    let out = run_verb(
        &base,
        &rita.sk,
        dir.path(),
        "reattribution-countersign",
        &["--move", &id],
    );
    let (stdout, stderr) = text(&out);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout {stdout}\nstderr {stderr}"
    );
    let (said, signed) = (
        stdout.find(&stated("destination")),
        stdout.find(&format!("move {id} countersigned")),
    );
    assert!(
        said.is_some() && said < signed,
        "the statement is not shown before the countersign: {stdout}"
    );
}

#[tokio::test]
async fn the_flag_on_a_line_with_no_given_dose_is_refused_in_the_doors_words() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    provisioned(&c).await;
    let w = world(&c).await;
    let l = medication_line_kit::line(&mut c, &w, w.a).await;
    let dir = tempfile::tempdir().unwrap();

    let (event, to) = (l.dose_change.to_string(), w.b.to_string());
    let out = run_verb(
        &base,
        &w.human_sk,
        dir.path(),
        "reattribute",
        &[
            &event,
            "--to",
            &to,
            "--reason",
            REASON,
            "--dose-received-by",
            "destination",
        ],
    );
    let (_, stderr) = text(&out);
    assert_ne!(out.status.code(), Some(0), "refused, so not success");
    assert!(
        stderr.contains(
            "the move states who received a dose (dose_received_by), but none of its events records a dose as given that still stands (a dose struck as entered in error is not one)"
        ),
        "{stderr}"
    );
}

// A peer's pending move may carry a word this build does not know (the remote door does not look
// at the key, ADR-0056). The tray prints it as it is, and so does the countersigner before this
// node's door refuses it; the tray itself does not fail.
#[tokio::test]
async fn the_tray_prints_a_peers_unknown_word_as_it_is() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    provisioned(&c).await;
    let w = world(&c).await;
    let l = medication_line_kit::line(&mut c, &w, w.a).await;
    let dir = tempfile::tempdir().unwrap();

    // The peer's move: the mover's whole line, waiting for a countersignature, stating "maybe".
    let events: Vec<String> = l.all().iter().map(Uuid::to_string).collect();
    let hlc = db::next_hlc(&c, "peer").await.unwrap();
    let id = Uuid::now_v7();
    let mut body = cairn_node::reattribution::reattribution_body(
        id,
        w.a,
        &note_move(l.statement, w.b),
        &events,
        0,
        &w.human_kid,
        hlc,
    )
    .unwrap();
    body.payload["needs"] = 1.into();
    body.payload["dose_received_by"] = "maybe".into();
    let s = cairn_event::sign(&body, &w.human_sk).unwrap();
    let token =
        cairn_event::sign_attestation(&s.content_address, &w.human_kid, "attested", &w.human_sk)
            .unwrap();
    let vk = w.human_sk.verifying_key().to_bytes().to_vec();
    c.execute(
        "SELECT apply_remote_event($1, $2, $3, NULL)",
        &[&s.signed_bytes, &token, &vk],
    )
    .await
    .unwrap_or_else(|e| panic!("the peer's move is admitted: {}", common::db_msg(&e)));

    let tray = Command::new(env!("CARGO_BIN_EXE_cairn-node"))
        .args(["--conn", &base, "reattribution-pending"])
        .output()
        .unwrap();
    let (stdout, stderr) = text(&tray);
    assert_eq!(
        tray.status.code(),
        Some(0),
        "stdout {stdout}\nstderr {stderr}"
    );
    assert!(stdout.contains(&stated("maybe")), "{stdout}");

    let rita = note_vouch_kit::member(&c, "rita", "Dr Rita", "senior-clinician").await;
    c.execute("SELECT cairn_countersigner_console_set('rita', true)", &[])
        .await
        .unwrap();
    let out = run_verb(
        &base,
        &rita.sk,
        dir.path(),
        "reattribution-countersign",
        &["--move", &id.to_string()],
    );
    let (stdout, stderr) = text(&out);
    assert_ne!(out.status.code(), Some(0), "refused, so not success");
    assert!(stdout.contains(&stated("maybe")), "{stdout}");
    assert!(
        stderr.contains(
            "reattribution countersign: dose_received_by must be destination, source or unknown; it cannot be countersigned here as it stands"
        ),
        "{stderr}"
    );
}
