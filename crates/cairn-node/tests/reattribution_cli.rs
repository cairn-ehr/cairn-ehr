//! `cairn-node note-reattribute` (slice 2, Task 8), driven through the real binary: a move the
//! floor admits prints what moved; a move it refuses reaches the clinician in the floor's own
//! words; a basis outside the five is refused before anything is signed.
//!
//! Real Postgres for the first two, gated on `$CAIRN_TEST_PG`, serialized via
//! `db::test_serial_guard`.

mod common;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_cli_kit.rs"]
mod reattribution_cli_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;
#[path = "common/uncounted_kit.rs"]
mod uncounted_kit;

use cairn_node::db;
use common::cs;
use countersign_kit::case;
use note_vouch_kit::member;
use reattribution_cli_kit::{provisioned, run, run_verb, text};
use reattribution_kit::*;
use std::process::Command;
use uuid::Uuid;

#[tokio::test]
async fn a_note_moved_by_the_cli_names_what_moved() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    provisioned(&c).await;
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
    provisioned(&c).await;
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

/// As for `--basis`: a fourth word never reaches the door.
#[test]
fn a_dose_received_by_outside_the_three_is_refused_naming_them() {
    let out = Command::new(env!("CARGO_BIN_EXE_cairn-node"))
        .args(["--conn", "host=invalid", "reattribute"])
        .arg(Uuid::now_v7().to_string())
        .arg("--to")
        .arg(Uuid::now_v7().to_string())
        .args([
            "--reason",
            "x",
            "--attester-key",
            "/nonexistent",
            "--dose-received-by",
            "maybe",
        ])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("destination, source, unknown"), "{stderr}");
}

// ---------------------------------------------------------------------------------------------
// Slice 3 (#1219): a move that needs a countersignature waits; countersign, withdraw, pending.
// ---------------------------------------------------------------------------------------------

/// A registrar (who signed none of the note) moves the case's note A to B through the CLI. It
/// waits. Returns the move's id, read from the pending list.
async fn zed_moves_it(
    base: &str,
    c: &tokio_postgres::Client,
    k: &countersign_kit::Case,
    zed: &note_vouch_kit::Member,
    dir: &std::path::Path,
) -> (Uuid, String) {
    let (root, to) = (k.root.to_string(), k.w.b.to_string());
    let out = run_verb(
        base,
        &zed.sk,
        dir,
        "note-reattribute",
        &["--note", &root, "--to", &to, "--reason", REASON],
    );
    let (stdout, stderr) = text(&out);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout {stdout}\nstderr {stderr}"
    );
    let id: Uuid = c
        .query_one(
            "SELECT move::text FROM cairn_reattribution_pending(NULL) LIMIT 1",
            &[],
        )
        .await
        .unwrap()
        .get::<_, String>(0)
        .parse()
        .unwrap();
    (id, stdout)
}

#[tokio::test]
async fn a_move_that_needs_one_prints_pending_with_its_reasons() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    provisioned(&c).await;
    let k = case(&mut c).await;
    let zed = member(&c, "zed", "Dr Zed", "registrar").await;
    let dir = tempfile::tempdir().unwrap();

    let (id, stdout) = zed_moves_it(&base, &c, &k, &zed, dir.path()).await;
    for want in [
        "pending",
        "records officer or senior clinician",
        &format!("reattribution-countersign --move {id}"),
        &format!(
            "event {} was not signed or vouched for by the mover",
            k.set[0]
        ),
    ] {
        assert!(stdout.contains(want), "{want:?} missing from {stdout}");
    }
    let on_a = cairn_node::note::read::list_patient_notes(&c, k.w.a)
        .await
        .unwrap();
    assert!(
        on_a.notes.iter().any(|n| n.event_id == k.root),
        "nothing moved"
    );
}

#[tokio::test]
async fn countersign_prints_the_move_then_signs() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    provisioned(&c).await;
    let k = case(&mut c).await;
    let zed = member(&c, "zed", "Dr Zed", "registrar").await;
    let rita = member(&c, "rita", "Dr Rita", "senior-clinician").await;
    c.execute("SELECT cairn_countersigner_console_set('rita', true)", &[])
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (id, _) = zed_moves_it(&base, &c, &k, &zed, dir.path()).await;

    let out = run_verb(
        &base,
        &rita.sk,
        dir.path(),
        "reattribution-countersign",
        &["--move", &id.to_string()],
    );
    let (stdout, stderr) = text(&out);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout {stdout}\nstderr {stderr}"
    );
    for want in [
        format!("chart {} to chart {}", k.w.a, k.w.b),
        REASON.to_string(),
        format!("  {}", k.root),
        format!("move {id} countersigned"),
    ] {
        assert!(stdout.contains(&want), "{want:?} missing from {stdout}");
    }
    let on_b = cairn_node::note::read::list_patient_notes(&c, k.w.b)
        .await
        .unwrap();
    assert!(on_b.notes.iter().any(|n| n.event_id == k.root), "now on B");
}

#[tokio::test]
async fn withdraw_by_the_mover() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    provisioned(&c).await;
    let k = case(&mut c).await;
    let zed = member(&c, "zed", "Dr Zed", "registrar").await;
    let dir = tempfile::tempdir().unwrap();
    let (id, _) = zed_moves_it(&base, &c, &k, &zed, dir.path()).await;

    let out = run_verb(
        &base,
        &zed.sk,
        dir.path(),
        "reattribution-withdraw",
        &["--move", &id.to_string()],
    );
    let (stdout, stderr) = text(&out);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout {stdout}\nstderr {stderr}"
    );
    assert!(stdout.contains(&format!("move {id} withdrawn")), "{stdout}");
    let left: i64 = c
        .query_one(
            "SELECT count(*) FROM cairn_reattribution_pending(NULL)",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(left, 0, "nothing waits any more");
}

#[tokio::test]
async fn pending_lists_one_line_per_move() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    provisioned(&c).await;
    let k = case(&mut c).await;
    let zed = member(&c, "zed", "Dr Zed", "registrar").await;
    let dir = tempfile::tempdir().unwrap();
    let (id, _) = zed_moves_it(&base, &c, &k, &zed, dir.path()).await;

    let list = |args: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_cairn-node"))
            .args(["--conn", &base, "reattribution-pending"])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(0), "{}", text(&o).1);
        text(&o).0
    };
    let all = list(&[]);
    assert_eq!(all.lines().count(), 1, "{all}");
    assert!(all.starts_with(&id.to_string()), "{all}");
    assert!(all.contains(REASON), "{all}");
    assert_eq!(list(&["--chart", &k.w.b.to_string()]).lines().count(), 1);
    let elsewhere = list(&["--chart", &Uuid::now_v7().to_string()]);
    assert!(elsewhere.contains("no move is waiting"), "{elsewhere}");
}

#[tokio::test]
async fn a_refusal_is_the_doors_own_words() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    provisioned(&c).await;
    let k = case(&mut c).await;
    let zed = member(&c, "zed", "Dr Zed", "registrar").await;
    let dir = tempfile::tempdir().unwrap();
    let (id, _) = zed_moves_it(&base, &c, &k, &zed, dir.path()).await;

    // zed moved it, and the mover cannot countersign their own move: the door refuses, and the
    // verb adds nothing.
    let out = run_verb(
        &base,
        &zed.sk,
        dir.path(),
        "reattribution-countersign",
        &["--move", &id.to_string()],
    );
    let (stdout, stderr) = text(&out);
    assert_ne!(out.status.code(), Some(0), "refused, so not success");
    assert!(
        stdout.contains(REASON),
        "the move was shown first: {stdout}"
    );
    assert!(
        stderr.contains("reattribution countersign:"),
        "the door's words: {stderr}"
    );
    let left: i64 = c
        .query_one(
            "SELECT count(*) FROM cairn_reattribution_pending(NULL)",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(left, 1, "still waiting");
}

/// `reattribution-pending`'s stdout, run as the database's owner.
fn pending_stdout(base: &str) -> String {
    let o = Command::new(env!("CARGO_BIN_EXE_cairn-node"))
        .args(["--conn", base, "reattribution-pending"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", text(&o).1);
    text(&o).0
}

// Slice 5b-2 (#1305, the maintainer's choice 3): a move the rule calls waiting, that is in effect
// on this node all the same (#1265's old build, #1267's late link), is flagged under its row; an
// ordinary waiting move is not. The late link's move also says why its countersign does not count.
#[tokio::test]
async fn reattribution_pending_flags_an_uncounted_move() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    const FLAG: &str = "  IN EFFECT ON THIS NODE with no countersignature that counts";
    const WHY: &str = " (countersigned with another key of the mover's)";

    // The ordinary waiting move first: the old build's rows, newer, then hold the note.
    let k = case(&mut c).await;
    let waiting = countersign_kit::peer_move(&c, &k, k.w.a, k.w.b, 1).await;
    countersign_kit::admit(&c, &waiting).await;
    let old = uncounted_kit::uncounted_by_old_build(&c, &k).await;
    let out = pending_stdout(&base);
    let lines: Vec<&str> = out.lines().collect();
    let below = |id: Uuid| {
        let at = lines.iter().position(|l| l.starts_with(&id.to_string()));
        lines
            .get(at.unwrap_or_else(|| panic!("{id} not listed: {out}")) + 1)
            .copied()
    };
    assert_eq!(below(old.id), Some(FLAG), "{out}");
    assert!(
        !below(waiting.id).is_some_and(|l| l.starts_with(FLAG)),
        "{out}"
    );
    assert_eq!(out.matches(FLAG).count(), 1, "{out}");

    let k = case(&mut c).await;
    let (late, _) = uncounted_kit::uncounted_by_late_link(&c, &k).await;
    let out = pending_stdout(&base);
    assert!(out.contains(&format!("{FLAG}{WHY}\n")), "{out}");
    assert!(out.starts_with(&late.id.to_string()), "{out}");
}
