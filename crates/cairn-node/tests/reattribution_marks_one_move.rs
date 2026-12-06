//! Reattribution slice 5b-2's review residuals (#1310, #1311): which move marks a statement when
//! an uncounted move (in effect here with no countersignature that counts, db/093 section 4b)
//! sits on top of other moves or other rows.
//!
//! # What is asserted
//!
//!   - after a round trip (A to B, then back to A, both in effect) and a third move to B that is
//!     in effect uncounted, db/097 marks nothing for the first move: the latest move in effect
//!     across each chart is the one that brought the statement BACK, so no counted move took it
//!     the way it reads now. Only db/098's uncounted marks stand (#1310);
//!   - an overlay row for an event held as a type that cannot move is a row no reader honours
//!     (`cairn_chart_of`, db/005), so it does not make its move "in effect": db/093's predicate
//!     says no, db/098 marks nothing, and db/097 still shows the move as waiting (#1311).
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

mod common;
#[macro_use]
#[path = "common/exception_marks_kit.rs"]
mod exception_marks_kit;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;
#[path = "common/uncounted_kit.rs"]
mod uncounted_kit;

use cairn_node::reattribution_exception_marks::ExceptionKind::{ArrivedUncounted, LeftUncounted};
use cairn_node::reattribution_marks::{marks, MarkKind};
use common::expect_as_window;
use countersign_kit::{admit, case, listed, overlay_rows, peer_move, peer_move_of};
use exception_marks_kit::{read, xkinds};
use tokio_postgres::Client;
use uncounted_kit::{old_build_rows, uncounted_by_old_build};
use uuid::Uuid;

/// Every mark db/097 gives `chart`, as (kind, move).
async fn ordinary(window: &Client, chart: Uuid) -> Vec<(MarkKind, Uuid)> {
    expect_as_window("marks", marks(window, chart).await)
        .iter()
        .map(|m| (m.kind, m.move_id))
        .collect()
}

db_test!(
    a_round_trip_under_an_uncounted_move_shows_no_counted_arrival,
    |owner, window| {
        let k = case(&mut owner).await;
        let there = peer_move(&owner, &k, k.w.a, k.w.b, 0).await;
        admit(&owner, &there).await;
        admit(&owner, &peer_move(&owner, &k, k.w.b, k.w.a, 0).await).await;
        assert_eq!(listed(&owner, k.w.a).await, k.parts, "premise: back on A");
        let third = uncounted_by_old_build(&owner, &k).await;
        assert_eq!(listed(&owner, k.w.b).await, k.parts, "premise: on B again");

        for (chart, kind) in [(k.w.b, ArrivedUncounted), (k.w.a, LeftUncounted)] {
            assert_eq!(
                ordinary(&window, chart).await,
                vec![],
                "no counted move took it the way it reads now ({kind:?}'s chart)"
            );
            assert_eq!(xkinds(&read(&window, chart).await), vec![(kind, third.id)]);
        }
    }
);

db_test!(
    a_row_for_an_event_that_cannot_move_is_not_a_move_in_effect,
    |owner, window| {
        let k = case(&mut owner).await;
        // An event of chart A that no move can take: not `clinical.*`, not `demographic.*`.
        let fixed: Uuid = owner
            .query_one(
                "SELECT event_id::text FROM event_log \
                  WHERE patient_id = $1::text::uuid \
                    AND NOT cairn_event_type_movable(event_type) LIMIT 1",
                &[&k.w.a.to_string()],
            )
            .await
            .expect("premise: chart A holds an event that cannot move")
            .get::<_, String>(0)
            .parse()
            .unwrap();
        // A peer's waiting move naming only that event, and the overlay row db/091 writes for a
        // named event it does not hold yet (here by hand: the event is held already).
        let m = peer_move_of(&owner, &k, k.w.a, k.w.b, 1, &[fixed]).await;
        admit(&owner, &m).await;
        old_build_rows(&owner, &m).await;
        assert_eq!(overlay_rows(&owner, m.id).await, 1, "premise: the row");

        let uncounted: bool = owner
            .query_one(
                "SELECT cairn_reattribution_in_effect_uncounted(e) FROM event_log e \
                  WHERE e.event_id = $1::text::uuid",
                &[&m.id.to_string()],
            )
            .await
            .unwrap()
            .get(0);
        assert!(!uncounted, "a row no reader honours moved nothing");
        for (chart, kind) in [
            (k.w.a, MarkKind::WaitingHere),
            (k.w.b, MarkKind::WaitingToArrive),
        ] {
            assert_eq!(xkinds(&read(&window, chart).await), vec![], "{kind:?}");
            assert_eq!(ordinary(&window, chart).await, vec![(kind, m.id)]);
        }
    }
);
