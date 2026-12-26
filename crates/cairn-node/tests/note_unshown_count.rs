//! #959 — notes this node HOLDS but cannot show are counted, never silently left out.
//!
//! `list_patient_notes` reads the `clinical_note` projection only (ruling R8), and db/064's
//! applier projects no row for a note in a newer format (`clinical.note/2`) or for a body this node
//! cannot read (no key here, or shredded: db/037's shred deletes the row). db/064 section 9's
//! `cairn_note_unshown_counts` counts them by why, so the pane can say it is incomplete.
//!
//! The unreadable case is made by deleting a projected note's row as the owner: that is exactly
//! what a shred leaves (an `event_log` row with no `clinical_note` row), without the sealing and
//! custody plumbing, which is crate-private (`prepare_sealed`).
//!
//! DB-gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard` taken BEFORE connecting.
mod common;

use cairn_event::note::{EscapedNarrative, NoteAssertion, StatedTime};
use cairn_event::{sign, Hlc};
use cairn_node::db;
use cairn_node::note::read::list_patient_notes;
use cairn_node::note::sign::note_body;
use cairn_node::note::unshown::UnshownNotes;
use common::{db_msg, enroll_human_with_role, note_setup};
use tokio_postgres::Client;
use uuid::Uuid;

/// A peer's note on `chart`, signed under `schema_version`; returns its id and signed bytes.
fn peer_note(
    sk: &cairn_event::SigningKey,
    kid: &str,
    chart: Uuid,
    wall: i64,
    schema_version: &str,
) -> (Uuid, Vec<u8>) {
    let a = NoteAssertion {
        narrative: EscapedNarrative::of_typed("chest clear"),
        stated: StatedTime::NotStated,
        recording_started: "2026-11-01T01:00:00Z",
        recording_ended: "2026-11-01T01:05:00Z",
        addendum_to: None,
    };
    let hlc = Hlc {
        wall,
        counter: 0,
        node_origin: "peer".into(),
    };
    let id = Uuid::now_v7();
    let mut body = note_body(id, chart, kid, hlc, &a);
    body.schema_version = schema_version.into();
    (id, sign(&body, sk).unwrap().signed_bytes)
}

/// Apply signed bytes through the 1-argument remote door, as the puller does for an unsealed event.
async fn apply(c: &Client, signed: &[u8]) {
    c.execute("SELECT apply_remote_event($1)", &[&signed])
        .await
        .unwrap_or_else(|e| panic!("the peer's note applies: {}", db_msg(&e)));
}

#[tokio::test]
async fn held_notes_the_pane_cannot_show_are_counted_by_why() {
    let Some(base) = common::cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (node_sk, node_kid, _, _, chart) = note_setup(&c).await;
    let (sk, kid) = enroll_human_with_role(&c, "peer-clinician").await;
    let wall = chrono::Utc::now().timestamp_millis();
    let (shown, shown_bytes) = peer_note(&sk, &kid, chart, wall, "clinical.note/1");
    let (gone, gone_bytes) = peer_note(&sk, &kid, chart, wall + 1, "clinical.note/1");
    let (newer, newer_bytes) = peer_note(&sk, &kid, chart, wall + 2, "clinical.note/2");
    for bytes in [&shown_bytes, &gone_bytes, &newer_bytes] {
        apply(&c, bytes).await;
    }

    // Before: the two /1 notes show and the /2 is counted, never listed (ruling R8).
    let before = list_patient_notes(&c, chart).await.unwrap();
    let mut ids: Vec<Uuid> = before.notes.iter().map(|n| n.event_id).collect();
    ids.sort();
    let mut want = vec![shown, gone];
    want.sort();
    assert_eq!(ids, want, "only the /1 notes are listed");
    assert!(!ids.contains(&newer));
    assert_eq!(
        before.unshown,
        UnshownNotes {
            newer_format: 1,
            unreadable: 0
        }
    );

    // A shred's effect: the event is held, its projected row is not.
    c.execute(
        "DELETE FROM clinical_note WHERE event_id = $1::text::uuid",
        &[&gone.to_string()],
    )
    .await
    .unwrap();
    let after = list_patient_notes(&c, chart).await.unwrap();
    assert_eq!(
        after.notes.iter().map(|n| n.event_id).collect::<Vec<_>>(),
        vec![shown]
    );
    assert_eq!(
        after.unshown,
        UnshownNotes {
            newer_format: 1,
            unreadable: 1
        }
    );

    // Another chart's unshown notes are never this chart's.
    let other = Uuid::now_v7();
    common::submit_registration(&c, &node_sk, &node_kid, other, 0).await;
    let (_, elsewhere) = peer_note(&sk, &kid, other, wall + 3, "clinical.note/2");
    apply(&c, &elsewhere).await;
    assert_eq!(
        list_patient_notes(&c, chart).await.unwrap().unshown,
        after.unshown
    );
}
