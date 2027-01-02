//! The move sheet suites' helpers (reattribution slice 5c-2, #1302): the sheet read on the
//! window's own login, one statement of it, a second person's hand, and an entry made old.
//!
//! Include it with `#[path = "common/sheet_kit.rs"] mod sheet_kit;`. The including binary must
//! ALSO declare `mod common;` and the `note_vouch_kit` and `reattribution_kit` modules. Kept out
//! of `common/mod.rs` for the same reason as reattribution_kit.
#![allow(dead_code)] // each including suite uses a different subset

use crate::common::{db_msg, expect_as_window};
use crate::note_vouch_kit::member;
use crate::reattribution_kit::World;
use cairn_medication_view::ChartSet;
use cairn_node::reattribution_sheet::{sheet, Sheet, Statement};
use tokio_postgres::Client;
use uuid::Uuid;

/// The node each kit stamps its events with: medications, notes, allergies.
pub const MEDS: &str = "test-node";
pub const NOTES: &str = crate::note_vouch_kit::ORIGIN;
pub const ALLERGIES: &str = "n";

/// The sheet of `charts` for the world's mover (`notewriter`), at the node `node`.
pub async fn read(window: &Client, charts: &[Uuid], node: &str, named: Option<Uuid>) -> Sheet {
    let charts = ChartSet::new(charts.iter().copied()).unwrap();
    expect_as_window(
        "the sheet",
        sheet(window, &charts, Some("notewriter"), node, named).await,
    )
}

/// The ids of a statement's events, sorted.
pub fn ids(s: &Statement) -> Vec<Uuid> {
    let mut v: Vec<Uuid> = s.events.iter().map(|e| e.id).collect();
    v.sort();
    v
}

/// The one statement of the sheet that holds `event`.
pub fn holding(s: &Sheet, event: Uuid) -> &Statement {
    let mut all = s
        .statements
        .iter()
        .filter(|st| st.events.iter().any(|e| e.id == event));
    let one = all
        .next()
        .unwrap_or_else(|| panic!("{event} not in {s:#?}"));
    assert!(all.next().is_none(), "{event} is listed once");
    one
}

/// The same node and charts in another person's hands: the kits then sign as them.
pub async fn hands_of(c: &Client, w: &World, staff: &'static str, name: &str) -> World {
    let m = member(c, staff, name, "nurse").await;
    World {
        node_sk: w.node_sk.clone(),
        node_kid: w.node_kid.clone(),
        human_sk: m.sk,
        human_kid: m.kid,
        a: w.a,
        b: w.b,
    }
}

/// `event` recorded `hours` earlier than it was.
pub async fn aged(owner: &Client, event: Uuid, hours: i32) {
    rewritten(
        owner,
        event,
        &format!("recorded_at = recorded_at - interval '{hours} hours'"),
    )
    .await;
}

/// `event` as made at the node `node`.
pub async fn made_at(owner: &Client, event: Uuid, node: &str) {
    rewritten(owner, event, &format!("node_origin = '{node}'")).await;
}

/// Rewrite a held row, as the owner with the log's triggers off (it is refused to everybody).
pub async fn rewritten(owner: &Client, event: Uuid, set: &str) {
    owner
        .batch_execute(&format!(
            "BEGIN; SET LOCAL session_replication_role = replica; \
             UPDATE event_log SET {set} WHERE event_id = '{event}'; COMMIT"
        ))
        .await
        .unwrap_or_else(|e| panic!("rewriting {event}: {}", db_msg(&e)));
}

/// Take away this node's custody of `event`: it is held and cannot be read, and its projections
/// are rebuilt without it.
pub async fn unreadable(owner: &Client, event: Uuid, tables: &[&str]) {
    let gone = owner
        .execute(
            "DELETE FROM event_clear WHERE event_id = $1::text::uuid",
            &[&event.to_string()],
        )
        .await
        .unwrap();
    assert_eq!(gone, 1, "{event} was sealed and readable");
    for t in tables {
        owner
            .execute(
                &format!(
                    "DELETE FROM {t} WHERE content_address = \
                     (SELECT content_address FROM event_log WHERE event_id = $1::text::uuid)"
                ),
                &[&event.to_string()],
            )
            .await
            .unwrap();
    }
}
