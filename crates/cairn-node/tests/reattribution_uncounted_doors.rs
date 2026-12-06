//! Reattribution slice 5b-2 (#1305): THIS NODE'S OWN doors against a move in effect here with no
//! countersignature that counts (`common/uncounted_kit.rs`: an older build's #1265, a late actor
//! link's #1267).
//!
//! The window withholds Move from a note that arrived uncounted and words the tray's Decline as
//! the remedy (ADR-0125), and the design's "Not guaranteed" says what each door does. The marks'
//! suites end such a move through the REMOTE door only (`admit`); these drive the strict door
//! (`submit_event`), which the window's tray and the CLI's `reattribution-withdraw` use.
//!
//! # What is asserted
//!
//!   - a withdraw by the mover, or by a holder of the countersigner right (the tray's Decline),
//!     is admitted, removes the move's overlay rows and returns the statement to the chart it
//!     left;
//!   - a countersign is refused as stale: the move's events read under its `to` already;
//!   - a move of the statement that arrived is refused: the rule calls the uncounted move
//!     pending, and db/091's one-pending rule (check (e)) refuses a second move of its events.
//!
//! The mover's own two acts are driven on the old-build shape only. The late-link fixture links
//! the countersigner's key to the mover's actor by a `rotate-key`, which retires the key the
//! mover signed with, and the strict door admits nothing signed by a retired key.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

mod common;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;
#[macro_use]
#[path = "common/countersign_door_kit.rs"]
mod countersign_door_kit;
#[path = "common/uncounted_kit.rs"]
mod uncounted_kit;

use cairn_event::reattribution::Basis;
use cairn_event::reattribution_followup::FollowUp;
use cairn_node::db;
use countersign_door_kit::{by, by_the_mover, holder, move_as, ok, refused, submit};
use countersign_kit::{case, listed, overlay_rows, Case, Wire};
use tokio_postgres::Client;
use uncounted_kit::{uncounted_by_late_link, uncounted_by_old_build};

/// The two shapes of an uncounted move, by name, so a loop can build each in turn.
const SHAPES: [&str; 2] = ["old build", "late link"];

/// Build the uncounted move of `shape` on the case's note, A to B; the note reads on B.
async fn uncounted_move(c: &Client, k: &Case, shape: &str) -> Wire {
    let m = if shape == "old build" {
        uncounted_by_old_build(c, k).await
    } else {
        uncounted_by_late_link(c, k).await.0
    };
    assert_eq!(listed(c, k.w.b).await, k.parts, "{shape}: premise, on B");
    m
}

/// The statement is back on A and the move holds no overlay row.
async fn assert_returned(c: &Client, k: &Case, m: &Wire, what: &str) {
    assert_eq!(overlay_rows(c, m.id).await, 0, "{what}");
    assert_eq!(listed(c, k.w.a).await, k.parts, "{what}: on A again");
    assert!(listed(c, k.w.b).await.is_empty(), "{what}: B lists it");
}

// The tray's Decline: a holder of the countersigner right, another person than the mover.
db_test!(a_holders_withdraw_returns_the_statement, |c| {
    for shape in SHAPES {
        let k = case(&mut c).await;
        let m = uncounted_move(&c, &k, shape).await;
        let rita = holder(&c, "rita", "senior-clinician").await;
        ok(&c, &by(&c, FollowUp::Withdraw, &m, &k, &rita).await, shape).await;
        assert_returned(&c, &k, &m, shape).await;
    }
});

// The CLI's `reattribution-withdraw`, signed by the mover.
db_test!(the_movers_withdraw_returns_the_statement, |c| {
    let k = case(&mut c).await;
    let m = uncounted_move(&c, &k, "old build").await;
    let w = by_the_mover(&c, FollowUp::Withdraw, &m, &k).await;
    ok(&c, &w, "the mover's withdraw").await;
    assert_returned(&c, &k, &m, "the mover's withdraw").await;
});

// The tray's Countersign: the statement has moved already, so there is nothing left to agree to.
db_test!(a_countersign_is_refused_as_stale, |c| {
    for shape in SHAPES {
        let k = case(&mut c).await;
        let m = uncounted_move(&c, &k, shape).await;
        let rita = holder(&c, "rita", "senior-clinician").await;
        refused(
            submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &rita).await).await,
            &format!("reattribution countersign: move {} is stale: event ", m.id),
        );
        assert_eq!(listed(&c, k.w.b).await, k.parts, "{shape}: still on B");
    }
});

// Why the window offers no Move on a note that arrived uncounted: this node's door refuses it.
db_test!(a_move_of_the_arrived_statement_is_refused, |c| {
    let k = case(&mut c).await;
    let m = uncounted_move(&c, &k, "old build").await;
    let (sk, kid) = (&k.w.human_sk, &k.w.human_kid);
    let back = move_as(&c, &k, k.w.b, k.w.a, 0, Basis::Misfiled, sk, kid).await;
    refused(
        submit(&c, &back).await,
        &format!(
            "is already in a move waiting for a countersignature (move {})",
            m.id
        ),
    );
    assert_eq!(listed(&c, k.w.b).await, k.parts, "still on B");
});
