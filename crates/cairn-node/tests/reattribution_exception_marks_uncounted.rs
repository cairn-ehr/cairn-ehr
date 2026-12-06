//! Reattribution slice 5b-2, Task 4: a move in effect on this node with no countersignature that
//! counts is marked on both charts (#1305, #1265, #1267; design
//! `docs/superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md`, "Design — 5b-2",
//! section 1(c), the maintainer's choice 3).
//!
//! # What is asserted
//!
//! db/098's `cairn_reattribution_exception_marks(p_charts)`, read through
//! `cairn_node::reattribution_exception_marks::exception_marks` on the window's own login, for
//! the two shapes `common/uncounted_kit.rs` builds (an older build's move, #1265; a countersign a
//! late actor link stopped counting, #1267):
//!   - the chart the statement now reads on (`to`) is marked `ArrivedUncounted`, naming the moved
//!     events; the chart it left (`from`) is marked `LeftUncounted`, naming no event and no chart;
//!     neither carries a withdrawal, and the countersign that names the move (late link only) is
//!     shown as one that does not count;
//!   - a withdrawn move whose overlay rows still stand (a state no door of this node reaches; the
//!     fixture builds it by hand) is `…-uncounted`, not a withdrawn kind
//!     (`reattribution_exception_marks.rs` asserts the other half: no withdrawn kind);
//!   - the marks last exactly as long as db/093's predicate: a countersign that counts, a
//!     withdraw, a rebuild and a newer peer's move that takes every event each end them, and
//!     after the last two the move reads as waiting again (db/097's waiting kinds); a newer
//!     move that takes only SOME events leaves the rest marked;
//!   - the countersigned mark's "since" is when this node recorded the countersign, though the
//!     statement read on B before it (ADR-0125, Not guaranteed);
//!   - a move between two charts of one person's record marks nothing.
//!
//! The late-link fixture records its countersign AFTER the overlay rows, where a real node records
//! it before, so no time or arrival order is asserted on a move it builds.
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

use cairn_event::reattribution_followup::FollowUp;
use cairn_node::reattribution_exception_marks::ExceptionKind::{ArrivedUncounted, LeftUncounted};
use cairn_node::reattribution_exception_marks::{ExceptionKind, ExceptionMark};
use cairn_node::reattribution_marks::{marks, MarkKind};
use common::{expect_as_window, submit_link_event};
use countersign_kit::reproject;
use countersign_kit::{admit, case, countersign, followup_as, listed, overlay_rows, peer_move};
use countersign_kit::{peer_move_of, withdraw, Case, Wire};
use exception_marks_kit::{raw, read, recorded_at, xkinds};
use tokio_postgres::Client;
use uncounted_kit::{old_build_rows, uncounted_by_late_link, uncounted_by_old_build};
use uuid::Uuid;

/// The two shapes of an uncounted move, by name, so a loop can build each in turn.
const SHAPES: [&str; 2] = ["old build", "late link"];

/// Build the uncounted move of `shape` on the case's note, A to B.
async fn uncounted_move(c: &Client, k: &Case, shape: &str) -> Wire {
    if shape == "old build" {
        uncounted_by_old_build(c, k).await
    } else {
        uncounted_by_late_link(c, k).await.0
    }
}

/// The one mark `chart` shows, which must be of `kind` and move `m`.
async fn only(window: &Client, chart: Uuid, kind: ExceptionKind, m: &Wire) -> ExceptionMark {
    let all = read(window, chart).await;
    assert_eq!(xkinds(&all), vec![(kind, m.id)], "{kind:?}");
    all.into_iter().next().unwrap()
}

/// The kinds db/097's ordinary marks give move `m` on `chart`.
async fn ordinary(window: &Client, chart: Uuid, m: &Wire) -> Vec<MarkKind> {
    let all = expect_as_window("marks", marks(window, chart).await);
    all.iter()
        .filter(|x| x.move_id == m.id)
        .map(|x| x.kind)
        .collect()
}

/// The `…-uncounted` marks `chart` shows (the other kinds filtered out).
async fn uncounted_marks(window: &Client, chart: Uuid) -> Vec<(ExceptionKind, Uuid)> {
    xkinds(&read(window, chart).await)
        .into_iter()
        .filter(|(kind, _)| matches!(kind, ArrivedUncounted | LeftUncounted))
        .collect()
}

db_test!(an_uncounted_move_marks_both_charts, |owner, window| {
    for shape in SHAPES {
        let k = case(&mut owner).await;
        let m = uncounted_move(&owner, &k, shape).await;

        let on_b = only(&window, k.w.b, ArrivedUncounted, &m).await;
        assert_eq!(
            on_b.events, k.set,
            "{shape}: the moved events, in its order"
        );
        assert_eq!(on_b.withdrawn, None, "{shape}");
        assert!(
            on_b.mover_name.is_some(),
            "{shape}: the vault names the mover"
        );
        let on_a = only(&window, k.w.a, LeftUncounted, &m).await;
        assert!(on_a.events.is_empty(), "{shape}");
        assert_eq!(on_a.withdrawn, None, "{shape}");

        for mark in [&on_a, &on_b] {
            if shape == "old build" {
                assert_eq!(mark.countersign, None, "no countersign names it");
                assert_eq!(mark.recorded_at, recorded_at(&owner, m.id).await);
            } else {
                let cs = mark.countersign.as_ref().expect("the countersign is named");
                assert!(!cs.counts, "another key of the mover's: it does not count");
            }
        }

        // What the function hands A's reader: no `events` key, no withdrawal's keys, and no id of
        // either chart or of the statement's events anywhere (5a's rule).
        let objects = raw(&window, &[k.w.a]).await;
        assert_eq!(objects.len(), 1, "{shape}: {objects:?}");
        let v: serde_json::Value = serde_json::from_str(&objects[0]).unwrap();
        assert_eq!(v["kind"], "left-uncounted");
        for key in [
            "events",
            "withdrawn_by_key",
            "withdrawn_by_name",
            "withdrawn_at",
        ] {
            assert!(v.get(key).is_none(), "{shape}: {key} in {v}");
        }
        for id in [k.w.a, k.w.b].iter().chain(&k.set) {
            assert!(
                !objects[0].contains(&id.to_string()),
                "{shape}: {id} in {v}"
            );
        }
        let on_b: serde_json::Value =
            serde_json::from_str(&raw(&window, &[k.w.b]).await[0]).unwrap();
        assert!(on_b.get("withdrawn_by_key").is_none(), "{shape}: {on_b}");
    }
});

// The other half of `reattribution_exception_marks.rs`'s
// `a_withdrawn_move_whose_rows_stand_is_not_marked_withdrawn`: the rule says 'withdrawn', yet the
// move's overlay rows stand, so its statement reads on B. No door of this node reaches that state:
// the withdraw's applier deletes the rows in the transaction that records its row, so the fixture
// puts them back by hand. db/098's handling of it is defensive, and pinned here.
db_test!(
    a_withdrawn_move_whose_rows_stand_is_uncounted,
    |owner, window| {
        let k = case(&mut owner).await;
        let dee = note_vouch_kit::member(&owner, "dee", "Dr Dee", "senior-clinician").await;
        let m = uncounted_by_old_build(&owner, &k).await;
        let decline = followup_as(
            &owner,
            FollowUp::Withdraw,
            &m,
            &m.address,
            k.w.a,
            &dee.sk,
            &dee.kid,
        );
        admit(&owner, &decline.await).await;
        old_build_rows(&owner, &m).await;
        assert_eq!(
            only(&window, k.w.a, LeftUncounted, &m).await.withdrawn,
            None
        );
        assert_eq!(
            only(&window, k.w.b, ArrivedUncounted, &m).await.withdrawn,
            None
        );
    }
);

// A countersign that counts makes the move in effect by the rule: the uncounted marks go, and
// db/097's ordinary marks take their place. Their "since" (`in_effect_at`) is when this node
// recorded the countersign, NOT when the statement first read on B: the old build's rows put it
// there earlier, and the node holds nothing that says when (ADR-0125, Not guaranteed). Pinned so
// a change to that time is seen.
db_test!(a_countersign_that_counts_ends_it, |owner, window| {
    let k = case(&mut owner).await;
    let m = uncounted_by_old_build(&owner, &k).await;
    only(&window, k.w.b, ArrivedUncounted, &m).await;
    let cs = countersign(&owner, &k, &m).await;
    admit(&owner, &cs).await;
    for (chart, kind) in [(k.w.a, MarkKind::Left), (k.w.b, MarkKind::Arrived)] {
        assert_eq!(xkinds(&read(&window, chart).await), vec![], "{kind:?}");
        let ordinary = expect_as_window("marks", marks(&window, chart).await);
        let got: Vec<_> = ordinary.iter().map(|x| (x.kind, x.move_id)).collect();
        assert_eq!(got, vec![(kind, m.id)]);
        let since = ordinary[0].countersigned.as_ref().expect("countersigned");
        assert_eq!(since.in_effect_at, recorded_at(&owner, cs.id).await);
    }
});

// The mover's withdraw undoes the move (db/093 section 6b): the statement lists on A again, and
// no uncounted mark remains on either chart.
db_test!(a_withdraw_ends_it, |owner, window| {
    for shape in SHAPES {
        let k = case(&mut owner).await;
        let m = uncounted_move(&owner, &k, shape).await;
        only(&window, k.w.b, ArrivedUncounted, &m).await;
        admit(&owner, &withdraw(&owner, &k, &m, k.w.a).await).await;
        assert_eq!(listed(&owner, k.w.a).await, k.parts, "{shape}: on A again");
        assert_eq!(overlay_rows(&owner, m.id).await, 0, "{shape}");
        for chart in [k.w.a, k.w.b] {
            assert_eq!(uncounted_marks(&window, chart).await, vec![], "{shape}");
        }
    }
});

// A rebuild replays the move under the rule, which writes nothing for it: the statement lists on
// A again, the move reads as waiting on both charts (db/097), and nothing says it ever took effect
// (the design's "Not guaranteed", #1309). Both shapes (#1310): after a late link the rebuild
// replays the countersign too, and the registry it reads still says the mover's own actor signed.
db_test!(a_rebuild_ends_it, |owner, window| {
    for shape in SHAPES {
        let k = case(&mut owner).await;
        let m = uncounted_move(&owner, &k, shape).await;
        only(&window, k.w.b, ArrivedUncounted, &m).await;
        reproject(&owner, "", true).await;
        assert_eq!(overlay_rows(&owner, m.id).await, 0, "{shape}");
        assert_eq!(listed(&owner, k.w.a).await, k.parts, "{shape}: on A again");
        for (chart, kind) in [
            (k.w.a, MarkKind::WaitingHere),
            (k.w.b, MarkKind::WaitingToArrive),
        ] {
            assert_eq!(uncounted_marks(&window, chart).await, vec![], "{shape}");
            assert_eq!(ordinary(&window, chart, &m).await, vec![kind], "{shape}");
        }
    }
});

// A newer move of every event (here a peer's, B back to A, needing no countersign) takes over the
// overlay rows: the uncounted marks end, and the old move, holding no rows now, reads as waiting on
// both charts. It must be a peer's: this node's own door refuses a move naming an event a pending
// move names (db/091 check (e)), and the rule calls an uncounted move pending.
db_test!(a_newer_peer_move_of_every_event_ends_it, |owner, window| {
    for shape in SHAPES {
        let k = case(&mut owner).await;
        let m = uncounted_move(&owner, &k, shape).await;
        only(&window, k.w.b, ArrivedUncounted, &m).await;
        admit(&owner, &peer_move(&owner, &k, k.w.b, k.w.a, 0).await).await;
        assert_eq!(overlay_rows(&owner, m.id).await, 0, "{shape}");
        assert_eq!(listed(&owner, k.w.a).await, k.parts, "{shape}: on A again");
        for (chart, kind) in [
            (k.w.a, MarkKind::WaitingHere),
            (k.w.b, MarkKind::WaitingToArrive),
        ] {
            assert_eq!(uncounted_marks(&window, chart).await, vec![], "{shape}");
            assert_eq!(ordinary(&window, chart, &m).await, vec![kind], "{shape}");
        }
    }
});

// A newer peer's move of only SOME events (the addendum, back to A) takes over that event's
// overlay row alone: the move still holds the others, so it stays marked on both charts, and B's
// mark names exactly the events still there. Once a peer's move takes the rest, the marks end.
db_test!(
    a_newer_peer_move_of_some_events_leaves_the_rest_marked,
    |owner, window| {
        let k = case(&mut owner).await;
        let m = uncounted_by_old_build(&owner, &k).await;
        let addendum = *k.parts.iter().find(|p| **p != k.root).unwrap();
        let rest: Vec<Uuid> = k.set.iter().copied().filter(|e| *e != addendum).collect();
        admit(
            &owner,
            &peer_move_of(&owner, &k, k.w.b, k.w.a, 0, &[addendum]).await,
        )
        .await;
        let on_b = only(&window, k.w.b, ArrivedUncounted, &m).await;
        assert_eq!(on_b.events, rest, "the events it still holds on B");
        only(&window, k.w.a, LeftUncounted, &m).await;
        admit(
            &owner,
            &peer_move_of(&owner, &k, k.w.b, k.w.a, 0, &rest).await,
        )
        .await;
        for chart in [k.w.a, k.w.b] {
            assert_eq!(uncounted_marks(&window, chart).await, vec![], "{chart}");
        }
    }
);

// A and B linked: one person's record, so the move crosses nothing the notes pane shows.
db_test!(a_move_inside_one_record_marks_nothing, |owner, window| {
    let k = case(&mut owner).await;
    submit_link_event(&owner, &k.w.node_sk, &k.w.node_kid, k.w.a, k.w.b, 10, true).await;
    let m = uncounted_by_old_build(&owner, &k).await;
    assert!(
        overlay_rows(&owner, m.id).await > 0,
        "premise: it holds rows"
    );
    for chart in [k.w.a, k.w.b] {
        assert_eq!(xkinds(&read(&window, chart).await), vec![], "{chart}");
    }
});
