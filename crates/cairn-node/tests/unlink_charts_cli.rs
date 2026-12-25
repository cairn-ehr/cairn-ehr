//! `cairn-node unlink-charts --from`, driven through the real binary (#712, the CLI twin of the
//! window's wiring test).
//!
//! What only this file can catch: the pure `chart_judgement` parse is pinned in `main.rs`, and
//! `unlink_charts` itself in `unlink_from_record.rs`, but nothing ran the DISPATCH between them.
//! A dispatch that dropped `--from` on its way to the node would compile and pass both. The far
//! link tells the two apart (#699 (a)): this node holds chart A only, a peer's matcher joined
//! A–B and B–C, and the operator unlinks B–C. With `--from A` the node files the judgement under
//! A; without it the node refuses, because neither B nor C is held here. So the same command is
//! run both ways, and the refusal is the control that gives the success its meaning.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.
use cairn_event::{generate_key, SigningKey};
use cairn_node::chart_link::LinkVerb;
use cairn_node::db;
use cairn_node::fsio::atomic_write;
use std::path::Path;
use std::process::{Command, Output};
use tokio_postgres::Client;
use uuid::Uuid;

mod common;
use common::{apply_remote_raw, cs, link_assertion_event};

/// Clean identity + proposal state; enrol an agent (to register charts and play the peer's
/// machine) and a human reviewer. Copied from `tests/unlink_from_record.rs` (test helpers are
/// file-local by house convention).
async fn setup(c: &Client) -> (SigningKey, String, SigningKey) {
    c.batch_execute(
        "TRUNCATE event_log, actor_event, patient_chart, patient_identifier, \
         patient_demographic, patient_link, person_member, identity_projection_flag CASCADE",
    )
    .await
    .unwrap();
    c.batch_execute(
        "DO $$ BEGIN \
           IF to_regclass('public.chart_dispute') IS NOT NULL THEN TRUNCATE chart_dispute; END IF; \
           IF to_regclass('public.chart_identity_state') IS NOT NULL THEN TRUNCATE chart_identity_state; END IF; \
           IF to_regclass('public.link_veto_flag') IS NOT NULL THEN TRUNCATE link_veto_flag; END IF; \
           TRUNCATE match_proposal; \
         END $$;",
    )
    .await
    .unwrap();
    let (sk_a, kid_a) = generate_key().unwrap();
    let (sk_h, kid_h) = generate_key().unwrap();
    c.execute(
        "SELECT enroll_actor('agent', '{\"model\":\"unlink-cli-stub\",\"version\":\"1\",\"skill_epoch\":\"e\"}', $1)",
        &[&kid_a],
    )
    .await
    .unwrap();
    c.execute(
        "SELECT enroll_actor('human', '{\"role\":\"records-officer\",\"actor\":\"UNLINK-CLI\"}', $1)",
        &[&kid_h],
    )
    .await
    .unwrap();
    (sk_a, kid_a, sk_h)
}

/// The verb reads this node's identity for its HLC origin, and other suites clear that table:
/// provision a node when none is there (`reattribution_cli_kit::provisioned`, copied).
async fn provisioned(c: &Client) {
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

/// A held; B and C never registered here; a peer's machine links A–B and B–C, both filed under
/// A (the only chart with history here). Copied from `tests/unlink_from_record.rs`.
async fn chain(c: &Client, sk: &SigningKey, kid: &str) -> (Uuid, Uuid, Uuid) {
    let (a, b, cc) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    common::submit_registration(c, sk, kid, a, 1).await;
    for (x, y, wall) in [(a, b, 50), (b, cc, 51)] {
        let mut ev =
            link_assertion_event(kid, x, y, LinkVerb::Link, wall, 0, "peer-matcher", false);
        ev.patient_id = a.to_string();
        apply_remote_raw(c, sk, ev)
            .await
            .expect("a peer's link is admitted");
    }
    (a, b, cc)
}

/// Run `unlink-charts <x> <y> [--from <from>]` as the holder of the key file at `key`.
fn unlink_charts(base: &str, x: Uuid, y: Uuid, from: Option<Uuid>, key: &Path) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_cairn-node"));
    cmd.args(["--conn", base, "unlink-charts"])
        .arg(x.to_string())
        .arg(y.to_string());
    if let Some(from) = from {
        cmd.arg("--from").arg(from.to_string());
    }
    cmd.arg("--attester-key")
        .arg(key)
        .output()
        .expect("the binary runs")
}

/// The unlink events on the node, each as the chart it is filed under.
async fn unlinks_filed_under(c: &Client) -> Vec<String> {
    c.query(
        "SELECT patient_id::text FROM event_log WHERE event_type = 'identity.unlink.asserted'",
        &[],
    )
    .await
    .unwrap()
    .iter()
    .map(|r| r.get(0))
    .collect()
}

#[tokio::test]
async fn the_from_chart_named_on_the_command_line_reaches_the_node() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (sk_a, kid_a, sk_h) = setup(&c).await;
    provisioned(&c).await;
    let (a, b, cc) = chain(&c, &sk_a, &kid_a).await;
    // The reviewer's key as a plaintext key file (the 32-byte seed), as `keystore` writes one.
    let dir = tempfile::tempdir().unwrap();
    let key = dir.path().join("reviewer.key");
    atomic_write(&key, &sk_h.to_bytes(), Some(0o600)).unwrap();

    // The control: with no `--from`, neither chart is held here, so nothing can carry the filing.
    let refused = unlink_charts(&base, b, cc, None, &key);
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert_ne!(refused.status.code(), Some(0), "refused, so not success");
    assert!(
        stderr.contains(&b.to_string()) && stderr.contains(&cc.to_string()),
        "the refusal names both charts: {stderr}"
    );
    assert!(
        unlinks_filed_under(&c).await.is_empty(),
        "nothing was signed"
    );

    // The same pair, judged from A: the flag must reach the node for this to be admitted.
    let out = unlink_charts(&base, b, cc, Some(a), &key);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout {stdout}\nstderr {stderr}"
    );
    assert!(
        stdout.contains(&format!("{b} and {cc} unlinked (not the same person)")),
        "{stdout}"
    );
    let mut record = [a, b];
    record.sort();
    assert!(
        stdout.contains(&format!(
            "chart {a} now reads as: {}, {}",
            record[0], record[1]
        )),
        "the record shown is the chart judged from: {stdout}"
    );
    assert_eq!(
        unlinks_filed_under(&c).await,
        vec![a.to_string()],
        "one unlink, filed under the chart judged from"
    );
}
