//! Issue #706 — ADR-0076 decision 5 across the REAL sync wire.
//!
//! An ATTESTED link assertion outranks an UN-ATTESTED one, whatever their HLCs. Every
//! convergence test of that order (`cairn-node`'s `link_precedence.rs`) calls
//! `apply_remote_event` itself and hands it the human's token. Nothing proved the token
//! reaches a peer's door when the shipped binary carries the event: `clinical_pull.rs` pins
//! the wire's parallel attestation arrays for medication events only.
//!
//! So this drives `cairn-sync serve` and `pull` between two nodes that disagree. A records
//! officer on A unlinks two charts; the matcher on B links the same pair LATER. Each node then
//! pulls from the other. Both must end on the human's unlink — on B it arrives second and has
//! to displace a standing winner with a later HLC, which only its attestation can do.
//!
//! Skips unless BOTH `CAIRN_TEST_PG` (node A) and `CAIRN_TEST_PG2` (node B) are set.
//! Serialized via cairn-node's `db::test_serial_guard` on `CAIRN_TEST_PG`, like every suite
//! that TRUNCATEs these tables.

#[path = "common/dead_node.rs"]
mod dead_node;
use dead_node::{cs, register_chart, reset, write_key_file, REG_WALL};

#[path = "common/serve.rs"]
mod serve_harness;
use serve_harness::serve;

use cairn_event::identity::{
    link_assertion_body, render_link_twin, render_unlink_twin, unlink_assertion_body, LinkAssertion,
};
use cairn_event::{event_address, generate_key, sign, sign_attestation, EventBody, Hlc};
use cairn_node::chart_link::LinkVerb;
use cairn_node::db;
use std::process::Command;
use tempfile::TempDir;
use tokio_postgres::Client;
use uuid::Uuid;

/// The two serve ports. Below every kernel's ephemeral floor (#263, see `clinical_pull.rs`),
/// and used by no other test.
const LISTEN_A: &str = "127.0.0.1:25731";
const LISTEN_B: &str = "127.0.0.1:25732";

/// HLC wall of the human's unlink: after the charts' registrations, and well in the past (the
/// apply door's drift ceiling bounds FUTURE walls only).
const UNLINK_WALL: i64 = REG_WALL + 10_000;
/// The matcher's link is LATER, so the old latest-HLC-wins order would have chosen it.
const LINK_WALL: i64 = REG_WALL + 20_000;

/// A link or unlink of `(p, q)`. `responsible` gives the body the responsibility-bearing
/// contributor a human vouch carries — both doors then DEMAND a verified token for it — and
/// without it the body is a plain `recorded` one, as a matcher writes. (cairn-node's
/// `tests/common::link_assertion_event`, written out here because that module belongs to the
/// other crate's test target.)
fn link_event(
    kid: &str,
    p: Uuid,
    q: Uuid,
    verb: LinkVerb,
    wall: i64,
    origin: &str,
    responsible: bool,
) -> EventBody {
    let (p_s, q_s) = (p.to_string(), q.to_string());
    let la = LinkAssertion {
        subject_a: &p_s,
        subject_b: &q_s,
        provenance: "test:wire",
        confidence: None,
    };
    let (payload, twin) = match verb {
        LinkVerb::Link => (link_assertion_body(&la), render_link_twin(&la)),
        LinkVerb::Unlink => (unlink_assertion_body(&la), render_unlink_twin(&la)),
    };
    let contributors = if responsible {
        serde_json::json!([{"actor_id": kid, "role": "attested", "responsibility": {"held_by": kid}}])
    } else {
        serde_json::json!([{"actor_id": kid, "role": "recorded"}])
    };
    EventBody {
        event_id: Uuid::now_v7().to_string(),
        patient_id: p_s.clone(),
        event_type: verb.event_type().into(),
        schema_version: verb.schema_version().into(),
        hlc: Hlc {
            wall,
            counter: 0,
            node_origin: origin.into(),
        },
        t_effective: None,
        signer_key_id: kid.into(),
        contributors,
        payload,
        attachments: vec![],
        plaintext_twin: Some(twin),
        clock_grade: cairn_event::ClockGrade::SelfAsserted,
        safety: None,
    }
}

/// Empty one node: the clinical and sync tables (`dead_node::reset`), the linkage projections
/// this suite reads (no foreign key ties them to `event_log`, so its CASCADE does not reach
/// them), and the node plane.
async fn reset_node(c: &Client) {
    reset(c).await;
    c.batch_execute(
        "TRUNCATE patient_link, person_member, link_veto_flag, identity_projection_flag",
    )
    .await
    .expect("truncate the linkage projections");
    db::reset_node_federation_tables(c)
        .await
        .expect("reset the node-federation tables");
}

/// Run the shipped binary's incremental `pull` into `conn` from the peer serving on `peer`.
fn pull(conn: &str, peer: &str, peer_name: &str, key: &str) {
    let out = Command::new(env!("CARGO_BIN_EXE_cairn-sync"))
        .args([
            "pull",
            "--conn",
            conn,
            "--peer",
            peer,
            "--peer-name",
            peer_name,
            "--key",
            key,
        ])
        .output()
        .expect("run the cairn-sync binary");
    assert!(
        out.status.success(),
        "pull from {peer_name} failed\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The standing `(state, attested)` for the pair, and whether the two charts are one person.
async fn standing(c: &Client, p: Uuid, q: Uuid) -> ((String, bool), bool) {
    let (lo, hi) = if p < q { (p, q) } else { (q, p) };
    let row = c
        .query_one(
            "SELECT state, attested, \
                    coalesce((SELECT person_id FROM person_member WHERE patient_id = low) \
                           = (SELECT person_id FROM person_member WHERE patient_id = high), false) \
               FROM patient_link WHERE low = $1::text::uuid AND high = $2::text::uuid",
            &[&lo.to_string(), &hi.to_string()],
        )
        .await
        .expect("the pair has a standing row");
    ((row.get(0), row.get(1)), row.get(2))
}

/// The node's event set, as sorted `event id / has an attester key` lines.
async fn event_set(c: &Client) -> Vec<String> {
    c.query(
        "SELECT event_id::text || ' attested=' || (attester_key IS NOT NULL)::text \
           FROM event_log ORDER BY 1",
        &[],
    )
    .await
    .expect("read the log")
    .iter()
    .map(|r| r.get(0))
    .collect()
}

#[tokio::test]
async fn a_human_unlink_outranks_a_later_machine_link_on_both_nodes_after_sync() {
    let (Some(base_a), Some(base_b)) = (cs(), std::env::var("CAIRN_TEST_PG2").ok()) else {
        eprintln!("skipped: set CAIRN_TEST_PG and CAIRN_TEST_PG2");
        return;
    };
    let _guard = db::test_serial_guard(&base_a).await.unwrap();
    let a = db::connect_and_load_schema(&base_a).await.unwrap();
    reset_node(&a).await;
    let b = db::connect_and_load_schema(&base_b).await.unwrap();
    reset_node(&b).await;

    // The matcher (an agent) and the records officer (a human), known to BOTH nodes: actor
    // enrollment does not travel the clinical plane (#205), so each site enrolls them itself.
    let (sk_m, kid_m) = generate_key().unwrap();
    let (sk_h, kid_h) = generate_key().unwrap();
    for node in [&a, &b] {
        node.execute(
            "SELECT enroll_actor('agent', '{\"model\":\"wire-stub\",\"version\":\"1\",\"skill_epoch\":\"e\"}', $1)",
            &[&kid_m],
        )
        .await
        .unwrap();
        node.execute(
            "SELECT enroll_actor('human', '{\"role\":\"records-officer\"}', $1)",
            &[&kid_h],
        )
        .await
        .unwrap();
    }

    // Distinct per-node serve/pull keys, as two real sites have. These events are unsealed, so
    // no custody travels and no unwrap key is registered.
    let keydir = TempDir::new().unwrap();
    let key_a = write_key_file(keydir.path(), "node-a.key", &generate_key().unwrap().0);
    let key_b = write_key_file(keydir.path(), "node-b.key", &generate_key().unwrap().0);
    let bin = env!("CARGO_BIN_EXE_cairn-sync");

    // Two charts, registered on A and replicated to B — B's strict door lets its matcher link
    // only charts B holds.
    let (p, q) = (Uuid::now_v7(), Uuid::now_v7());
    register_chart(&a, &sk_m, &kid_m, p).await;
    register_chart(&a, &sk_m, &kid_m, q).await;
    let _serve_a = serve(bin, &base_a, LISTEN_A, &key_a);
    pull(&base_b, LISTEN_A, "node-a", &key_b);

    // A: the records officer decides these are two people, through the local door, vouched.
    let unlink = link_event(&kid_h, p, q, LinkVerb::Unlink, UNLINK_WALL, "node-a", true);
    let signed = sign(&unlink, &sk_h).unwrap();
    let token = sign_attestation(
        &event_address(&signed.signed_bytes),
        &kid_h,
        "attested",
        &sk_h,
    )
    .unwrap();
    let vk_h = sk_h.verifying_key().to_bytes().to_vec();
    a.execute(
        "SELECT submit_event($1,$2,$3)",
        &[&signed.signed_bytes, &token, &vk_h],
    )
    .await
    .expect("A admits the human's unlink");

    // B: the matcher, knowing nothing of that, links the same pair LATER.
    let link = link_event(&kid_m, p, q, LinkVerb::Link, LINK_WALL, "node-b", false);
    let signed = sign(&link, &sk_m).unwrap();
    b.execute("SELECT submit_event($1)", &[&signed.signed_bytes])
        .await
        .expect("B admits the matcher's link");

    // The nodes disagree, which is what makes the sync below worth watching.
    assert_eq!(
        standing(&a, p, q).await,
        (("unlink".to_string(), true), false),
        "precondition: A stands on the human's unlink"
    );
    assert_eq!(
        standing(&b, p, q).await,
        (("link".to_string(), false), true),
        "precondition: B stands on the matcher's link, charts merged"
    );

    // Sync both ways over the wire.
    pull(&base_b, LISTEN_A, "node-a", &key_b);
    let _serve_b = serve(bin, &base_b, LISTEN_B, &key_b);
    pull(&base_a, LISTEN_B, "node-b", &key_a);

    // The same four events on both nodes, and exactly one of them carries an attester key —
    // the unlink, whose token crossed the wire to B.
    let events_a = event_set(&a).await;
    assert_eq!(events_a, event_set(&b).await, "one event set");
    assert_eq!(
        events_a.len(),
        4,
        "two registrations, the unlink and the link"
    );
    assert!(
        events_a.contains(&format!("{} attested=true", unlink.event_id)),
        "the unlink is held WITH its attester key on both nodes: {events_a:?}"
    );
    assert!(
        events_a.contains(&format!("{} attested=false", link.event_id)),
        "the matcher's link is held un-attested on both nodes: {events_a:?}"
    );

    // And one winner: the human's unlink, though the link is later. On A the link arrived
    // second and lost; on B the unlink arrived second and displaced a standing later winner.
    for (name, node) in [("A", &a), ("B", &b)] {
        assert_eq!(
            standing(node, p, q).await,
            (("unlink".to_string(), true), false),
            "node {name} ends on the human's unlink, the charts two people"
        );
    }
}
