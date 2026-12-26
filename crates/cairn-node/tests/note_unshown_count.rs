//! #959 — notes this node HOLDS but cannot show are counted, never silently left out.
//!
//! `list_patient_notes` reads the `clinical_note` projection only (ruling R8), and db/064's
//! applier projects no row for a note in a format it does not check (`clinical.note/2`) or for a
//! body this node cannot read (no key here, or shredded: db/037's shred deletes the row). db/064
//! section 9's `cairn_note_unshown_counts` counts them by why, so the pane can say it is
//! incomplete.
//!
//! The unreadable case is made by deleting a projected note's row as the owner: that is exactly
//! what a shred leaves (an `event_log` row with no `clinical_note` row), without the sealing and
//! custody plumbing, which is crate-private (`prepare_sealed`).
//!
//! DB-gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard` taken BEFORE connecting.
mod common;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;

use cairn_event::note::{EscapedNarrative, NoteAssertion, StatedTime};
use cairn_event::{sign, Hlc};
use cairn_node::db;
use cairn_node::note::read::{list_patient_notes, PatientNoteList};
use cairn_node::note::sign::note_body;
use cairn_node::note::unshown::UnshownNotes;
use common::{db_msg, enroll_human_with_role, note_setup};
use reattribution_kit::{mv, signed, world};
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

/// What a shred leaves of note `id`: the event held, its projected row gone.
async fn lose_row(c: &Client, id: Uuid) {
    c.execute(
        "DELETE FROM clinical_note WHERE event_id = $1::text::uuid",
        &[&id.to_string()],
    )
    .await
    .unwrap();
}

/// `UnshownNotes` from its two counts, in the struct's field order.
fn counts(unknown_format: usize, unreadable: usize) -> UnshownNotes {
    UnshownNotes {
        unknown_format,
        unreadable,
    }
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
    assert_eq!(before.unshown, counts(1, 0));

    lose_row(&c, gone).await;
    let after = list_patient_notes(&c, chart).await.unwrap();
    assert_eq!(
        after.notes.iter().map(|n| n.event_id).collect::<Vec<_>>(),
        vec![shown]
    );
    assert_eq!(after.unshown, counts(1, 1));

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

/// A linked chart's unreadable note is counted on the opened chart, and still counted once the
/// link is doubted: `withheld_on_linked` counts only notes with a row, so under doubt this count is
/// the only place it is said (#959 review).
#[tokio::test]
async fn a_linked_charts_unreadable_note_is_counted_doubted_or_not() {
    let Some(base) = common::cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (node_sk, node_kid, _, _, a) = note_setup(&c).await;
    let x = Uuid::now_v7();
    common::submit_registration(&c, &node_sk, &node_kid, x, 0).await;
    let (sk, kid) = enroll_human_with_role(&c, "peer-clinician").await;
    let wall = chrono::Utc::now().timestamp_millis();
    let (on_x, bytes) = peer_note(&sk, &kid, x, wall, "clinical.note/1");
    apply(&c, &bytes).await;
    lose_row(&c, on_x).await;
    common::submit_link_event(&c, &node_sk, &node_kid, a, x, 10, true).await;

    let linked = list_patient_notes(&c, a).await.unwrap();
    assert_eq!(linked.unshown, counts(0, 1), "the set reads as one");

    // Flag the standing link as db/018 would (note_read.rs's `flag_link`).
    let (lo, hi) = (a.min(x), a.max(x));
    c.execute(
        "INSERT INTO link_veto_flag (low, high, content_address) \
         SELECT low, high, content_address FROM patient_link \
         WHERE low = $1::text::uuid AND high = $2::text::uuid",
        &[&lo.to_string(), &hi.to_string()],
    )
    .await
    .unwrap();
    let doubted = list_patient_notes(&c, a).await.unwrap();
    assert_eq!(doubted.withheld_on_linked, 0, "no row, so not withheld");
    assert_eq!(doubted.unshown, counts(0, 1), "still said");
}

/// A note moved from A to B that this node cannot read is counted where it reads now (B), not
/// where it was signed (A), read as the window's own role so its grant is proven too.
#[tokio::test]
async fn a_moved_unreadable_note_is_counted_where_it_is_now() {
    let Some(base) = common::cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let note = signed(&mut c, &w, w.a, None).await;
    mv(&mut c, &w, note, w.b)
        .await
        .unwrap_or_else(|e| panic!("the note moves: {e}"));
    lose_row(&c, note).await;

    // Its own statement, never batched with anything (SET; BEGIN in one batch is a trap).
    c.batch_execute("SET ROLE cairn_window").await.unwrap();
    let role: String = c
        .query_one("SELECT current_user::text", &[])
        .await
        .unwrap()
        .get(0);
    let on_b: anyhow::Result<PatientNoteList> = list_patient_notes(&c, w.b).await;
    let on_a = list_patient_notes(&c, w.a).await;
    c.batch_execute("RESET ROLE").await.unwrap();
    assert_eq!(role, "cairn_window");
    let on_b = on_b.unwrap_or_else(|e| panic!("B's notes as cairn_window: {e:#}"));
    let on_a = on_a.unwrap_or_else(|e| panic!("A's notes as cairn_window: {e:#}"));
    assert_eq!(
        on_b.unshown,
        counts(0, 1),
        "counted on the chart it is on now"
    );
    assert_eq!(on_a.unshown, counts(0, 0), "not on the chart it left");
}
