//! Reattribution slice 5b-2's read harness for db/098's `cairn_reattribution_exception_marks`
//! (#1305): one home for the two-connection `db_test!` macro and the window-side reads, so the
//! withdrawn-group suite (Task 3) and the uncounted-group suite (Task 4) do not each carry a copy.
//!
//! Include it FIRST, with `#[macro_use]`, so the macro is in scope for the whole suite:
//!
//! ```ignore
//! mod common;
//! #[macro_use]
//! #[path = "common/exception_marks_kit.rs"]
//! mod exception_marks_kit;
//! ```
//!
//! The including binary must ALSO declare `mod common;`. Kept out of `common/mod.rs` so its
//! helpers do not join `identity_scaffolding_shared.rs`'s derived list (the countersign_kit
//! precedent).
#![allow(dead_code)] // each including suite uses a different subset

use crate::common::{db_msg, expect_as_window};
use cairn_node::reattribution_exception_marks::{exception_marks, ExceptionKind, ExceptionMark};
use chrono::{DateTime, Utc};
use tokio_postgres::Client;
use uuid::Uuid;

/// A test on two connections to one database: the owner (schema loaded, fixtures built there)
/// and the window's own login (`common::owner_and_window`). Skipped, saying so, when
/// `$CAIRN_TEST_PG` is not set; serialized through `db::test_serial_guard`.
macro_rules! db_test {
    ($name:ident, |$owner:ident, $window:ident| $body:block) => {
        #[tokio::test]
        async fn $name() {
            let Some(base) = $crate::common::cs() else {
                eprintln!("skipped: set CAIRN_TEST_PG");
                return;
            };
            let _guard = cairn_node::db::test_serial_guard(&base).await.unwrap();
            #[allow(unused_mut)]
            let (mut $owner, mut $window) = $crate::common::owner_and_window(&base).await;
            $body
        }
    };
}

/// The function itself, for a raw read (one charts array, as `exception_marks` passes it).
pub const RAW: &str =
    "SELECT m::text FROM cairn_reattribution_exception_marks($1::text[]::uuid[]) m";

/// The exception marks the notes pane of `chart` shows, read on the window's login.
pub async fn read(window: &Client, chart: Uuid) -> Vec<ExceptionMark> {
    expect_as_window("exception marks", exception_marks(window, chart).await)
}

/// Each mark's kind and move, in the read's order.
pub fn xkinds(marks: &[ExceptionMark]) -> Vec<(ExceptionKind, Uuid)> {
    marks.iter().map(|m| (m.kind, m.move_id)).collect()
}

/// The function's objects for exactly `charts`, as the text the database hands over (so a test
/// can look for a key, or an id, that the Rust reader would never surface).
pub async fn raw(c: &Client, charts: &[Uuid]) -> Vec<String> {
    let charts: Vec<String> = charts.iter().map(Uuid::to_string).collect();
    c.query(RAW, &[&charts])
        .await
        .unwrap_or_else(|e| panic!("cairn_reattribution_exception_marks: {}", db_msg(&e)))
        .iter()
        .map(|r| r.get(0))
        .collect()
}

/// When this node recorded event `id` (`event_log.recorded_at`, its arrival here): the time every
/// `…_at` of a mark must be.
pub async fn recorded_at(c: &Client, id: Uuid) -> DateTime<Utc> {
    c.query_one(
        "SELECT recorded_at FROM event_log WHERE event_id = $1::text::uuid",
        &[&id.to_string()],
    )
    .await
    .unwrap_or_else(|e| panic!("reading event_log: {}", db_msg(&e)))
    .get(0)
}
