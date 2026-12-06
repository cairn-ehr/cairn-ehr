//! Reattribution slice 5a: the marks a move leaves on both charts, read by the window (#1219;
//! design `docs/superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md`, 5a; plan
//! `docs/superpowers/plans/2026-12-02-reattribution-slice-5a-window-notes.md`, Task 2).
//!
//! # What is asserted
//!
//! db/097's `cairn_reattribution_marks(p_charts)`, read through
//! `cairn_node::reattribution_marks::marks` on the window's own login:
//!   - a moved note leaves a slip (`Left`) on the chart it left and is marked `Arrived` on the
//!     chart it reached;
//!   - for each event the mark is the LATEST move in effect that crossed the edge of the charts
//!     read, not necessarily the overlay's winning move: A→B→A leaves nothing on A and one slip
//!     on B; A→B→A→C leaves one slip on A; a later move inside one linked record keeps the first
//!     mark;
//!   - a move inside one linked record marks nothing;
//!   - a later move that is not in effect (waiting, or withdrawn) never takes over a slip;
//!   - a move waiting for a countersignature marks both charts (`WaitingHere`, `WaitingToArrive`)
//!     and moves nothing; countersigned it becomes `Left` and `Arrived`; withdrawn it is nothing;
//!   - a slip and a "waiting to arrive" line carry no event id and no chart id at all;
//!   - a sealed or deferred move is not a move: it neither raises nor marks;
//!   - a mover this node cannot name has no name;
//!   - only the window's role may call the read (#1129).
//!   - while a link in the record is doubted the read covers the opened chart alone
//!     (`notes_pane_charts`), so a note moved off a linked chart marks nothing on it.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

mod common;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;

use cairn_node::chart_link::{link_charts, unlink_charts, JudgedFrom, LinkEffect};
use cairn_node::db;
use cairn_node::reattribution::reattribution_body;
use cairn_node::reattribution_marks::{marks, notes_pane_charts, Mark, MarkKind};
use common::{db_msg, expect_as_window, owner_and_window, submit_link_event, submit_registration};
use countersign_kit::{admit, case, countersign, defer, peer_move, wire, withdraw, Case, Wire};
use reattribution_kit::{compound, mv, note_move, world, World, REASON};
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

const RAW: &str = "SELECT m::text FROM cairn_reattribution_marks($1::text[]::uuid[]) m";

/// The marks `chart` shows, read on the window's login.
async fn read(window: &Client, chart: Uuid) -> Vec<Mark> {
    expect_as_window("marks", marks(window, chart).await)
}

/// Each mark's kind and move, in the read's order.
fn kinds(marks: &[Mark]) -> Vec<(MarkKind, Uuid)> {
    marks.iter().map(|m| (m.kind, m.move_id)).collect()
}

/// A fresh registered chart.
async fn chart(c: &Client, w: &World) -> Uuid {
    let id = Uuid::now_v7();
    submit_registration(c, &w.node_sk, &w.node_kid, id, 0).await;
    id
}

/// A fresh chart linked to `a`: one person's record of two charts.
async fn linked(c: &Client, w: &World, a: Uuid) -> Uuid {
    let a2 = chart(c, w).await;
    submit_link_event(c, &w.node_sk, &w.node_kid, a, a2, 10, true).await;
    a2
}

/// The local door's move of the note `root` to `to`, which must take effect at once.
async fn moved(c: &mut Client, w: &World, root: Uuid, to: Uuid) -> Uuid {
    let m = mv(c, w, root, to).await.expect("the move is admitted");
    assert_eq!(m.needs, 0, "the author's own note moves at once");
    m.event_id
}

/// A peer's move of the whole note, signed by `sk`/`kid` and stating `needs`, built from
/// `payload` edits (a peer's body is admitted as stated).
async fn peer_move_signed(
    c: &Client,
    k: &Case,
    (from, to): (Uuid, Uuid),
    signer: (&cairn_event::SigningKey, &str),
    edit: impl FnOnce(&mut serde_json::Value),
) -> Wire {
    let events: Vec<String> = k.set.iter().map(Uuid::to_string).collect();
    let mut body = reattribution_body(
        Uuid::now_v7(),
        from,
        &note_move(k.root, to),
        &events,
        0,
        signer.1,
        db::next_hlc(c, "peer").await.unwrap(),
    )
    .unwrap();
    edit(&mut body.payload);
    let m = wire(&body, signer.0, signer.1);
    admit(c, &m).await;
    m
}

db_test!(
    a_moved_note_leaves_a_slip_and_arrives_marked,
    |owner, window| {
        let w = world(&owner).await;
        let (root, vouch, addendum) = compound(&mut owner, &w, w.a).await;
        let m = moved(&mut owner, &w, root, w.b).await;

        let on_a = read(&window, w.a).await;
        assert_eq!(kinds(&on_a), vec![(MarkKind::Left, m)], "A: one slip");
        let slip = &on_a[0];
        assert!(slip.events.is_empty(), "a slip names no event");
        assert!(!slip.event_types.is_empty());
        assert!(
            slip.event_types
                .iter()
                .all(|t| t.starts_with("clinical.note")),
            "{:?}",
            slip.event_types
        );
        assert_eq!(slip.reason, REASON);
        assert!(
            slip.mover_name.is_some(),
            "the vault names the note's author"
        );

        let on_b = read(&window, w.b).await;
        assert_eq!(kinds(&on_b), vec![(MarkKind::Arrived, m)], "B: one mark");
        let mut events = on_b[0].events.clone();
        events.sort();
        let mut want = vec![root, vouch, addendum];
        want.sort();
        assert_eq!(events, want, "the compound's three");
    }
);

db_test!(
    moved_back_marks_only_the_chart_it_passed_through,
    |owner, window| {
        let w = world(&owner).await;
        let (root, _, _) = compound(&mut owner, &w, w.a).await;
        moved(&mut owner, &w, root, w.b).await;
        let back = moved(&mut owner, &w, root, w.a).await;
        assert_eq!(kinds(&read(&window, w.a).await), vec![], "A: home again");
        assert_eq!(
            kinds(&read(&window, w.b).await),
            vec![(MarkKind::Left, back)],
            "B: the note passed through"
        );
    }
);

db_test!(out_back_and_out_again_leaves_one_slip, |owner, window| {
    let w = world(&owner).await;
    let c3 = chart(&owner, &w).await;
    let (root, _, _) = compound(&mut owner, &w, w.a).await;
    moved(&mut owner, &w, root, w.b).await;
    moved(&mut owner, &w, root, w.a).await;
    let third = moved(&mut owner, &w, root, c3).await;
    assert_eq!(
        kinds(&read(&window, w.a).await),
        vec![(MarkKind::Left, third)],
        "A: one slip, naming the move that took it out last"
    );
});

// The overlay's winning move here is the second (A→A′), which never crossed the record's edge.
db_test!(
    a_later_move_inside_the_record_keeps_the_first_mark,
    |owner, window| {
        let w = world(&owner).await;
        let (root, _, _) = compound(&mut owner, &w, w.b).await;
        let first = moved(&mut owner, &w, root, w.a).await;
        let a2 = linked(&owner, &w, w.a).await;
        moved(&mut owner, &w, root, a2).await;
        assert_eq!(
            kinds(&read(&window, w.a).await),
            vec![(MarkKind::Arrived, first)],
            "the record's mark names the move that brought the note in"
        );
    }
);

db_test!(a_move_inside_one_record_marks_nothing, |owner, window| {
    let w = world(&owner).await;
    let a2 = linked(&owner, &w, w.a).await;
    let (root, _, _) = compound(&mut owner, &w, w.a).await;
    moved(&mut owner, &w, root, a2).await;
    assert_eq!(kinds(&read(&window, w.a).await), vec![]);
    assert_eq!(kinds(&read(&window, a2).await), vec![]);
});

db_test!(
    a_waiting_move_marks_both_charts_and_moves_nothing,
    |owner, window| {
        let k = case(&mut owner).await;
        let (a, b) = (k.w.a, k.w.b);

        let first = peer_move(&owner, &k, a, b, 1).await;
        admit(&owner, &first).await;
        let on_a = read(&window, a).await;
        assert_eq!(kinds(&on_a), vec![(MarkKind::WaitingHere, first.id)]);
        assert_eq!(on_a[0].events, k.set, "the source lists what would move");
        let on_b = read(&window, b).await;
        assert_eq!(kinds(&on_b), vec![(MarkKind::WaitingToArrive, first.id)]);
        assert!(on_b[0].events.is_empty());

        admit(&owner, &withdraw(&owner, &k, &first, a).await).await;
        assert_eq!(kinds(&read(&window, a).await), vec![], "withdrawn: A");
        assert_eq!(kinds(&read(&window, b).await), vec![], "withdrawn: B");

        let second = peer_move(&owner, &k, a, b, 1).await;
        admit(&owner, &second).await;
        assert_eq!(
            kinds(&read(&window, a).await),
            vec![(MarkKind::WaitingHere, second.id)]
        );
        admit(&owner, &countersign(&owner, &k, &second).await).await;
        assert_eq!(
            kinds(&read(&window, a).await),
            vec![(MarkKind::Left, second.id)],
            "countersigned: A"
        );
        assert_eq!(
            kinds(&read(&window, b).await),
            vec![(MarkKind::Arrived, second.id)],
            "countersigned: B"
        );
    }
);

// Review finding (PR #1291): only a move IN EFFECT makes a slip. A peer that had not seen m1
// (A→B, in effect) files m2 (A→C, waiting) with a LATER clock: were the read's in-effect filter
// gone, A's slip would name m2, a move that never happened, and keep naming it once withdrawn.
db_test!(
    a_later_waiting_move_never_takes_over_the_slip,
    |owner, window| {
        let k = case(&mut owner).await;
        let (a, b) = (k.w.a, k.w.b);
        let c3 = chart(&owner, &k.w).await;
        let m1 = peer_move(&owner, &k, a, b, 0).await;
        admit(&owner, &m1).await;
        let m2 = peer_move(&owner, &k, a, c3, 1).await;
        admit(&owner, &m2).await;

        let slips = |marks: Vec<Mark>| -> Vec<Uuid> {
            marks
                .iter()
                .filter(|m| m.kind == MarkKind::Left)
                .map(|m| m.move_id)
                .collect()
        };
        assert_eq!(slips(read(&window, a).await), vec![m1.id], "A: m1's slip");
        assert_eq!(
            kinds(&read(&window, b).await),
            vec![(MarkKind::Arrived, m1.id)],
            "B: m1 brought it"
        );

        admit(&owner, &withdraw(&owner, &k, &m2, a).await).await;
        assert_eq!(
            kinds(&read(&window, a).await),
            vec![(MarkKind::Left, m1.id)],
            "m2 withdrawn: A keeps m1's slip and nothing else"
        );
        assert_eq!(
            kinds(&read(&window, c3).await),
            vec![],
            "C: nothing arrived"
        );
    }
);

// Chart A never names chart B, and B never A: what the function hands over for a slip or a
// "waiting to arrive" line holds no chart id and no id of the statement's events.
db_test!(a_slip_carries_no_event_and_no_chart, |owner, window| {
    let k = case(&mut owner).await;
    let (a, b) = (k.w.a, k.w.b);
    let c3 = chart(&owner, &k.w).await;
    let gone = peer_move(&owner, &k, a, b, 0).await;
    admit(&owner, &gone).await;
    let waiting = peer_move(&owner, &k, b, c3, 1).await;
    admit(&owner, &waiting).await;

    for (on, kind, charts) in [(a, "left", [a, b]), (c3, "waiting-to-arrive", [b, c3])] {
        let rows = window
            .query(RAW, &[&vec![on.to_string()]])
            .await
            .unwrap_or_else(|e| panic!("cairn_reattribution_marks: {}", db_msg(&e)));
        assert_eq!(rows.len(), 1, "one {kind} object");
        let text: String = rows[0].get(0);
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["kind"], kind, "{text}");
        assert!(v.get("events").is_none(), "a {kind} names events: {text}");
        for id in charts.iter().chain(&k.set) {
            assert!(
                !text.contains(&id.to_string()),
                "{kind} carries {id}: {text}"
            );
        }
    }
});

// A sealed row of the move's type is admitted unread (db/020), so its body may say anything,
// even a well-formed later move; a deferred move is not acted on. Neither is a move to mark, and
// a malformed one must not raise inside the read.
db_test!(
    a_sealed_or_deferred_move_raises_nothing_and_marks_nothing,
    |owner, window| {
        let k = case(&mut owner).await;
        let (a, b) = (k.w.a, k.w.b);
        let c3 = chart(&owner, &k.w).await;
        let real = peer_move(&owner, &k, a, b, 0).await;
        admit(&owner, &real).await;
        let signer = (&k.w.human_sk, k.w.human_kid.as_str());
        // A later "move" A→C in a sealed row: read as a move, it would be the latest slip on A.
        let sealed = peer_move_signed(&owner, &k, (a, c3), signer, |p| {
            p["sealed"] = true.into();
        })
        .await;
        // A sealed row holding junk where the move's fields are: a cast would raise.
        peer_move_signed(&owner, &k, (a, c3), signer, |p| {
            p["sealed"] = true.into();
            p["from"] = "not a chart".into();
            p["to"] = 7.into();
            p["events"] = serde_json::json!({"not": "a list"});
        })
        .await;
        let is_sealed: bool = owner
            .query_one(
                "SELECT sealed FROM event_log WHERE event_id = $1::text::uuid",
                &[&sealed.id.to_string()],
            )
            .await
            .unwrap()
            .get(0);
        assert!(is_sealed, "the premise: the row is held, sealed");
        // A pending move B→C, then deferred: it would wait on B.
        let deferred = peer_move(&owner, &k, b, c3, 1).await;
        admit(&owner, &deferred).await;
        defer(&owner, deferred.id, "identity.reattribute.asserted").await;

        assert_eq!(
            kinds(&read(&window, a).await),
            vec![(MarkKind::Left, real.id)],
            "A"
        );
        assert_eq!(
            kinds(&read(&window, b).await),
            vec![(MarkKind::Arrived, real.id)],
            "B"
        );
        assert_eq!(kinds(&read(&window, c3).await), vec![], "C");
    }
);

// The remote door admits only an enrolled signer, so "not enrolled here" is a key no vault
// member holds: this node cannot say who the person is (cairn_note_signer_name).
db_test!(a_mover_not_enrolled_here_has_no_name, |owner, window| {
    let k = case(&mut owner).await;
    let m = peer_move_signed(
        &owner,
        &k,
        (k.w.a, k.w.b),
        (&k.cs_sk, k.cs_kid.as_str()),
        |_| {},
    )
    .await;
    let on_a = read(&window, k.w.a).await;
    assert_eq!(kinds(&on_a), vec![(MarkKind::Left, m.id)]);
    assert_eq!(on_a[0].mover_name, None);
});

// The window's read, not the advisory actor's (#1129).
db_test!(only_the_window_role_may_call_it, |owner, window| {
    let w = world(&owner).await;
    let charts = vec![w.a.to_string()];
    window
        .query(RAW, &[&charts])
        .await
        .unwrap_or_else(|e| panic!("the window's login: {}", db_msg(&e)));
    owner.batch_execute("SET ROLE cairn_agent").await.unwrap();
    let got = owner.query(RAW, &[&charts]).await;
    owner.batch_execute("RESET ROLE").await.unwrap();
    let err = got.expect_err("cairn_agent called the marks read");
    assert_eq!(
        err.code().map(|c| c.code()),
        Some("42501"),
        "{}",
        db_msg(&err)
    );
});

// The notes pane shows the opened chart alone while a link in its record is doubted (here an
// attested unlink of A and C that D still bridges), so the marks read covers A alone too: a note
// moved off C, which marked A's record before the doubt, marks nothing on A's pane after it.
db_test!(
    a_doubted_link_narrows_the_marks_to_the_opened_chart,
    |owner, window| {
        let w = world(&owner).await;
        let (a, c, d) = (w.a, chart(&owner, &w).await, chart(&owner, &w).await);
        for (x, y) in [(a, c), (a, d), (d, c)] {
            link_charts(&mut owner, x, y, &w.mover(), note_vouch_kit::ORIGIN)
                .await
                .unwrap();
        }
        let (root, _, _) = compound(&mut owner, &w, c).await;
        let m = moved(&mut owner, &w, root, w.b).await;
        let mut record = vec![a, c, d];
        record.sort();
        let pane = expect_as_window("pane", notes_pane_charts(&window, a).await);
        assert_eq!(pane.members(), record.as_slice(), "no doubt: the record");
        assert_eq!(kinds(&read(&window, a).await), vec![(MarkKind::Left, m)]);

        let out = unlink_charts(
            &mut owner,
            a,
            c,
            Some(JudgedFrom(a)),
            &w.mover(),
            note_vouch_kit::ORIGIN,
        )
        .await
        .unwrap();
        assert_eq!(
            out.effect,
            LinkEffect::StillJoined,
            "the premise: D still joins them"
        );
        let pane = expect_as_window("pane", notes_pane_charts(&window, a).await);
        assert_eq!(pane.members(), [a].as_slice(), "doubted: A alone");
        assert_eq!(
            kinds(&read(&window, a).await),
            vec![],
            "doubted: nothing on A"
        );
    }
);
