//! The review panel's Unlink, walked from the window's commands to a real node (#712 item 2), on
//! `CAIRN_TEST_PG` under the window's own login. Run it with `--nocapture` and read that no
//! `skipped:` line shows.
//!
//! Why it exists: every other test of `unlink.rs` runs in fixture mode, where nothing reaches
//! the node. So the one thing only this file can catch is the WIRING — which chart the node is
//! told the unlink is judged from, and which pair it is told to unlink. The case that tells
//! them apart is the far link (#699 (a)): this node holds chart A only; a peer's matcher joined
//! A–B and B–C, so A's record reads {A, B, C} though B and C were never registered here. The
//! clinician, reading A, unlinks B–C. The node files that under A — the chart judged FROM —
//! and refuses it if told any other chart, because neither B nor C has history here. A window
//! that passed the wrong chart, or swapped the pair, would keep every fixture test green.
//!
//! The fixture is `notes_review`'s: chart A, a John Doe, with Dr Sue named in who's here.
use super::*;
use crate::notes::review::db_tests::{credential, supervised_note};
use cairn_event::identity::{link_assertion_body, render_link_twin, LinkAssertion};
use cairn_event::{generate_key, sign, ClockGrade, EventBody, Hlc};
use cairn_node::chart_link::{canonical_pair, LinkVerb};

/// A peer's matcher, enrolled here so its events pass the sync door: `(its key, its key id)`.
async fn peer_matcher(owner: &tokio_postgres::Client) -> (cairn_event::SigningKey, String) {
    let (sk, kid) = generate_key().unwrap();
    owner
        .execute(
            "SELECT enroll_actor('agent', \
             '{\"model\":\"unlink-window-stub\",\"version\":\"1\",\"skill_epoch\":\"e\"}', $1)",
            &[&kid],
        )
        .await
        .unwrap();
    (sk, kid)
}

/// The peer matcher's UN-attested link of `x` and `y`, filed under `filed` (the one chart the
/// peer and this node both hold) and admitted through the sync door — the only way a link
/// between two charts this node does not hold can arrive. `wall` orders the links.
async fn peer_link(
    owner: &tokio_postgres::Client,
    (sk, kid): &(cairn_event::SigningKey, String),
    x: Uuid,
    y: Uuid,
    filed: Uuid,
    wall: i64,
) {
    let (low, high) = canonical_pair(x, y);
    let (low, high) = (low.to_string(), high.to_string());
    let assertion = LinkAssertion {
        subject_a: &low,
        subject_b: &high,
        provenance: "test:peer-matcher",
        confidence: None,
    };
    let body = EventBody {
        event_id: Uuid::now_v7().to_string(),
        patient_id: filed.to_string(),
        event_type: LinkVerb::Link.event_type().into(),
        schema_version: LinkVerb::Link.schema_version().into(),
        hlc: Hlc {
            wall,
            counter: 0,
            node_origin: "peer-matcher".into(),
        },
        t_effective: None,
        signer_key_id: kid.clone(),
        contributors: serde_json::json!([{"actor_id": kid, "role": "recorded"}]),
        payload: link_assertion_body(&assertion),
        attachments: vec![],
        plaintext_twin: Some(render_link_twin(&assertion)),
        clock_grade: ClockGrade::SelfAsserted,
        safety: None,
    };
    let signed = sign(&body, sk).unwrap();
    owner
        .execute("SELECT apply_remote_event($1)", &[&signed.signed_bytes])
        .await
        .expect("a peer's link is admitted");
}

/// The far link of A–B–C, unlinked from A on a node that holds only A: the panel reads the
/// pair, the Unlink sends back exactly what the panel handed it, and the node records the
/// judgement under A. The chart that left is named in the outcome line.
#[tokio::test]
async fn the_far_link_of_the_open_charts_record_unlinks_through_the_window() {
    let Some((_guard, owner, state, a, _note)) = supervised_note().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let matcher = peer_matcher(&owner).await;
    let (b, c) = (Uuid::now_v7(), Uuid::now_v7());
    peer_link(&owner, &matcher, a, b, a, 50).await;
    peer_link(&owner, &matcher, b, c, a, 51).await;
    let open = a.to_string();
    let record: Vec<String> = [a, b, c].iter().map(Uuid::to_string).collect();

    // "Review this link…" on the B–C line, as the list drew it: a link no clinician confirmed.
    let panel = compare_linked_impl(
        &state,
        &open,
        record,
        &b.to_string(),
        &c.to_string(),
        "link",
        false,
    )
    .await
    .expect("the panel opens on the far link");
    assert!(panel.can_unlink, "{:?}", panel.problems);

    // "Unlink — not the same person", with what the panel handed the webview, untouched.
    let report = unlink_impl(
        &state,
        &open,
        panel.charts,
        &panel.low,
        &panel.high,
        panel.standing,
        credential("sue"),
    )
    .await
    .expect("the far link unlinks when judged from the open chart");

    // C was never registered here, so its name is unknown — said, with its id beside it.
    assert_eq!(
        report.sentence,
        format!("Unlinked — chart(s) (name unknown) ({c}) are no longer part of this record.")
    );
    assert!(report.reload);
    assert_eq!(
        report.charts_after,
        ChartSet::new([a, b]),
        "the open chart's record is now A and B"
    );

    // One unlink, filed under the chart judged from, naming the pair the panel showed.
    let rows = owner
        .query(
            "SELECT patient_id::text, body->>'subject_a', body->>'subject_b' FROM event_log \
              WHERE event_type = 'identity.unlink.asserted'",
            &[],
        )
        .await
        .unwrap();
    assert_eq!(rows.len(), 1, "exactly one unlink was signed");
    let (filed, low, high): (String, String, String) =
        (rows[0].get(0), rows[0].get(1), rows[0].get(2));
    assert_eq!(filed, open, "filed under the chart judged from");
    let pair = canonical_pair(b, c);
    assert_eq!((low, high), (pair.0.to_string(), pair.1.to_string()));
}
