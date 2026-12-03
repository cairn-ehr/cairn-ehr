//! An addendum draft begun while its note is being moved (#1219; slice 5a, W15; db/070).
//!
//! `reattribution_open_addition.rs` pins the rule: this node's doors refuse to move a note while
//! an open draft adds to it. This is its race. Two connections: the first holds a move open,
//! uncommitted; the second begins an addendum draft to the same note on the source chart and
//! must WAIT on the chart lock (db/005's `cairn_lock_chart`), then judge against the committed
//! move. Split from `reattribution_race.rs`, whose other races it shares the shape of.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

mod common;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;

use cairn_node::db;
use cairn_node::reattribution::submit_move;
use common::cs;
use note_vouch_kit::ORIGIN;
use reattribution_kit::{compound, note_move, world};
use std::time::Duration;
use tokio_postgres::Client;
use uuid::Uuid;

/// The backend pid of `c`'s session, read before that session is given a statement that blocks.
async fn backend_pid(c: &Client) -> i32 {
    c.query_one("SELECT pg_backend_pid()", &[])
        .await
        .unwrap()
        .get(0)
}

/// `reattribution_race.rs`'s `until_a_writer_waits`, narrowed to ONE lock: the session `waiter`
/// is waiting on the chart lock of `chart` (db/005's `cairn_lock_chart`), not on any other
/// advisory lock it might meet.
///
/// The chart lock is `pg_advisory_xact_lock(_shared)` on the bigint key
/// `hashtextextended('cairn.chart:' || chart, 0)`. `pg_locks` shows a one-bigint advisory key split
/// in two: `classid` is its high 32 bits, `objid` its low 32 bits, and `objsubid` is 1 (2 would be
/// the two-int4 form). So the key is rebuilt from the two halves and compared with the chart's.
async fn until_waiting_on_chart(watch: &Client, waiter: i32, chart: Uuid) -> bool {
    for _ in 0..100 {
        let n: i64 = watch
            .query_one(
                "SELECT count(*) FROM pg_locks l \
                  WHERE NOT l.granted AND l.pid = $1 AND l.locktype = 'advisory' \
                    AND l.objsubid = 1 \
                    AND ((l.classid::bigint << 32) | l.objid::bigint) \
                        = hashtextextended('cairn.chart:' || $2::text, 0)",
                &[&waiter, &chart.to_string()],
            )
            .await
            .unwrap()
            .get(0);
        if n > 0 {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

/// The note's whole statement, as the move would name it.
async fn statement(c: &Client, root: Uuid) -> Vec<String> {
    c.query_one(
        "SELECT array(SELECT x::text FROM unnest(cairn_note_statement($1::text::uuid)) x)",
        &[&root.to_string()],
    )
    .await
    .unwrap()
    .get(0)
}

/// An addendum DRAFT begun while its note is being moved (slice 5a, W15). db/070's door makes the
/// draft's header only under the chart lock (SHARED), so it waits for the move and then answers
/// `no-such-note`: the note is no longer on A. Without the wait it reads the note still on A and
/// makes a header the move's own check (db/070's open-addition rule) never saw: a draft on A
/// adding to a note on B, which can never be signed. The watch names the lock: chart A's.
#[tokio::test]
async fn an_addendum_draft_begun_while_its_note_moves_waits_and_finds_no_note() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c1 = db::connect_and_load_schema(&base).await.unwrap();
    let c2 = db::connect(&base).await.unwrap();
    let waiter = backend_pid(&c2).await;
    let watch = db::connect(&base).await.unwrap();
    let w = world(&c1).await;
    let (root, _, _) = compound(&mut c1, &w, w.a).await;
    let set = statement(&c1, root).await;
    let draft = Uuid::now_v7();

    let tx = c1.transaction().await.unwrap();
    submit_move(
        &tx,
        &w.mover(),
        ORIGIN,
        w.a,
        w.b,
        &note_move(root, w.b),
        &set,
    )
    .await
    .expect("the move is admitted");
    let writer = cairn_node::note::draft::save_part(
        &c2,
        draft,
        w.a,
        "ward-3-pc",
        Some("notewriter"),
        "and the family has been told",
        None,
        Some(root),
    );
    let mover = async {
        let waited = until_waiting_on_chart(&watch, waiter, w.a).await;
        tx.commit().await.unwrap();
        waited
    };
    let (late, waited) = tokio::join!(writer, mover);

    assert!(waited, "the addendum draft did not wait on chart A's lock");
    assert_eq!(
        late.unwrap(),
        cairn_node::note::draft::SaveOutcome::NoSuchNote,
        "a draft on A adding to a note that moved to B"
    );
    let header: i64 = watch
        .query_one(
            "SELECT count(*) FROM note_draft WHERE draft_id = $1::text::uuid",
            &[&draft.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(header, 0, "a draft header was made for a note that left A");
}
