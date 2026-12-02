//! Reattribution slice 5a: the window's login moves a misfiled note (#1219; ADR-0111 decision 2;
//! plan `docs/superpowers/plans/2026-12-02-reattribution-slice-5a-window-notes.md`).
//!
//! # What is asserted
//!
//! `move_statement` is ONE path for the CLI and the window. Its first read, the event's chart
//! now, its whole statement and its type, used to call `cairn_effective_chart` and
//! `cairn_statement_of` directly, which the window's role (`cairn_window`) may not execute. It
//! now reads db/097's `cairn_reattribution_statement`, a SECURITY DEFINER the window may call.
//! So these tests check that:
//!   - the window's own login moves a note, end to end;
//!   - the read answers exactly as the door does: its `events` is `cairn_statement_of` of the
//!     same event, and its `chart` is the chart the event reads under now (before and after a
//!     move), from every member of a compound note;
//!   - an event not held gives no row, and an event that belongs to no statement gives an empty
//!     set (the caller's "cannot be moved" sentence depends on telling the two apart);
//!   - only the window may call it (the advisory-actor role may not, #1129).
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

mod common;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;

use cairn_node::db;
use cairn_node::note::read::list_patient_notes;
use cairn_node::reattribution::move_statement;
use common::{db_msg, expect_as_window, owner_and_window, submit_registration};
use note_vouch_kit::ORIGIN;
use reattribution_kit::{compound, mv, note_move, signed, world};
use tokio_postgres::Client;
use uuid::Uuid;

/// A test on two connections to one database: the owner (schema loaded, fixtures built there)
/// and the window's own login.
macro_rules! db_test {
    ($name:ident, |$owner:ident, $window:ident| $body:block) => {
        #[tokio::test]
        async fn $name() {
            let Some(base) = common::cs() else {
                eprintln!("skipped: set CAIRN_TEST_PG");
                return;
            };
            let _guard = db::test_serial_guard(&base).await.unwrap();
            #[allow(unused_mut)]
            let (mut $owner, mut $window) = owner_and_window(&base).await;
            $body
        }
    };
}

const READ: &str = "SELECT chart::text, array(SELECT x::text FROM unnest(events) x), event_type \
                      FROM cairn_reattribution_statement($1::text::uuid)";

/// The read's row for `event` on `c`: (chart, events sorted, event type), or `None`.
async fn statement(c: &Client, event: Uuid) -> Option<(Uuid, Vec<Uuid>, String)> {
    let rows = c
        .query(READ, &[&event.to_string()])
        .await
        .unwrap_or_else(|e| panic!("cairn_reattribution_statement: {}", db_msg(&e)));
    assert!(rows.len() <= 1, "more than one row for {event}");
    rows.first().map(|r| {
        let mut events: Vec<Uuid> = r
            .get::<_, Vec<String>>(1)
            .iter()
            .map(|s| s.parse().unwrap())
            .collect();
        events.sort();
        (r.get::<_, String>(0).parse().unwrap(), events, r.get(2))
    })
}

/// db/095's `cairn_statement_of(event)`, read as the owner, sorted: what the door checks against.
async fn statement_of(owner: &Client, event: Uuid) -> Vec<Uuid> {
    let mut v: Vec<Uuid> = owner
        .query_one(
            "SELECT array(SELECT x::text FROM unnest(cairn_statement_of($1::text::uuid)) x)",
            &[&event.to_string()],
        )
        .await
        .unwrap()
        .get::<_, Vec<String>>(0)
        .iter()
        .map(|s| s.parse().unwrap())
        .collect();
    v.sort();
    v
}

/// Ids of the notes `chart` lists, as the clinician sees them.
async fn listed(c: &Client, chart: Uuid) -> Vec<Uuid> {
    list_patient_notes(c, chart)
        .await
        .unwrap()
        .notes
        .iter()
        .map(|n| n.event_id)
        .collect()
}

// The whole point of the slice's first task: the move the CLI makes, made on the window's login.
db_test!(the_window_login_moves_a_note, |owner, window| {
    let w = world(&owner).await;
    let root = signed(&mut owner, &w, w.a, None).await;
    let moved = expect_as_window(
        "move_statement",
        move_statement(&mut window, &w.mover(), ORIGIN, &note_move(root, w.b)).await,
    );
    assert_eq!(moved.needs, 0, "the author's own note moves at once");
    assert_eq!(moved.from, w.a);
    assert_eq!(moved.events, vec![root]);
    assert!(
        listed(&owner, w.b).await.contains(&root),
        "B does not list the moved note"
    );
    assert!(
        !listed(&owner, w.a).await.contains(&root),
        "A still lists the moved note"
    );
});

// Asked from any member of a compound, the read gives the door's own statement and the chart the
// event reads under now, which follows the move.
db_test!(
    the_statement_read_answers_as_the_door_does,
    |owner, window| {
        let w = world(&owner).await;
        let (root, vouch, addendum) = compound(&mut owner, &w, w.a).await;
        let members = [root, vouch, addendum];
        for m in members {
            let (chart, events, event_type) = statement(&window, m).await.expect("a held event");
            assert_eq!(events, statement_of(&owner, m).await, "from {m}");
            assert_eq!(events.len(), 3, "from {m}: the whole compound");
            assert_eq!(chart, w.a, "from {m}");
            let signed_type: String = owner
                .query_one(
                    "SELECT event_type FROM event_log WHERE event_id = $1::text::uuid",
                    &[&m.to_string()],
                )
                .await
                .unwrap()
                .get(0);
            assert_eq!(event_type, signed_type, "from {m}");
        }
        mv(&mut owner, &w, root, w.b)
            .await
            .expect("the move is admitted");
        for m in members {
            let (chart, events, _) = statement(&window, m).await.expect("a held event");
            assert_eq!(chart, w.b, "from {m}, after the move");
            assert_eq!(
                events,
                statement_of(&owner, m).await,
                "from {m}, after the move"
            );
        }
    }
);

db_test!(an_event_not_held_gives_no_row, |owner, window| {
    let _w = world(&owner).await;
    assert_eq!(statement(&window, Uuid::now_v7()).await, None);
});

// A registration is held but belongs to no movable statement: a row, with an empty set, so the
// caller can say "cannot be moved" rather than "not held".
db_test!(
    an_event_with_no_statement_gives_an_empty_set,
    |owner, window| {
        let w = world(&owner).await;
        let chart = Uuid::now_v7();
        let reg = submit_registration(&owner, &w.node_sk, &w.node_kid, chart, 0).await;
        let (on, events, _) = statement(&window, reg)
            .await
            .expect("the registration is held");
        assert_eq!(on, chart);
        assert!(
            events.is_empty(),
            "a registration has no statement: {events:?}"
        );
    }
);

// The window's read, not the advisory actor's (#1129).
db_test!(only_the_window_role_may_call_it, |owner, window| {
    let w = world(&owner).await;
    let root = signed(&mut owner, &w, w.a, None).await;
    assert!(
        statement(&window, root).await.is_some(),
        "the window's login reads it"
    );
    owner.batch_execute("SET ROLE cairn_agent").await.unwrap();
    let got = owner.query(READ, &[&root.to_string()]).await;
    owner.batch_execute("RESET ROLE").await.unwrap();
    let err = got.expect_err("cairn_agent called the statement read");
    assert_eq!(
        err.code().map(|c| c.code()),
        Some("42501"),
        "{}",
        db_msg(&err)
    );
});
