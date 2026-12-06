//! Reattribution slice 5b-2, Task 3: a declined move, and a move countersigned and then
//! withdrawn, are marked (#1270, #1305; design
//! `docs/superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md`, "Design — 5b-2",
//! section 1(c)).
//!
//! # What is asserted
//!
//! db/098's `cairn_reattribution_exception_marks(p_charts)`, read through
//! `cairn_node::reattribution_exception_marks::exception_marks` on the window's own login:
//!   - a waiting move another person withdrew (declined) is marked `Declined` on the chart the
//!     statement stayed on, naming the decliner, and nothing on the other; the mover's own
//!     withdrawal marks nothing, unless another person's decline stands beside it;
//!   - a move a countersign names, then withdrawn, is `Returned` on `from` and `TakenBack` on `to`
//!     (in either arrival order, and when the countersign does not count); `TakenBack` names no
//!     event and no chart;
//!   - an older build's move undone by a decline is `Declined` on `from` and nothing on `to` (the
//!     design's "Not guaranteed", pinned so a change is seen);
//!   - `Declined` and `Returned` go when a newer move of the statement arrives, whatever its state;
//!     `TakenBack` goes only when the statement reads on `to` again;
//!   - of two withdrawals or two countersigns, the one this node recorded first is named;
//!   - a follow-up naming a move not held, sealed or deferred marks nothing and raises nothing;
//!   - only the window's role may call the read, and while a link is doubted it covers the opened
//!     chart alone.
//!
//! The late-link fixture (`common/uncounted_kit.rs`) records its countersign AFTER the overlay
//! rows, where a real node records it before, so no time or arrival order is asserted on it.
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
use cairn_node::chart_link::{link_charts, unlink_charts, JudgedFrom, LinkEffect};
use cairn_node::reattribution::reattribution_body;
use cairn_node::reattribution_exception_marks::ExceptionKind::{Declined, Returned, TakenBack};
use cairn_node::reattribution_exception_marks::{ExceptionKind, ExceptionMark};
use cairn_node::reattribution_marks::notes_pane_charts;
use common::{db_msg, expect_as_window, submit_registration};
use countersign_kit::{admit, case, countersign_as, defer, followup_as, peer_move, wire};
use countersign_kit::{withdraw, Case, Wire};
use exception_marks_kit::{raw, read, recorded_at, xkinds, RAW};
use note_vouch_kit::Member;
use reattribution_kit::{note_move, World};
use tokio_postgres::Client;
use uncounted_kit::{old_build_rows, uncounted_by_late_link, uncounted_by_old_build};
use uuid::Uuid;

const CID: &str = "Dr Cid Countersigner";
const DEE: &str = "Dr Dee Decliner";

/// A person the vault names `name`: a different actor from the mover.
async fn named(c: &Client, staff: &'static str, name: &str) -> Member {
    note_vouch_kit::member(c, staff, name, "senior-clinician").await
}

/// A withdraw of `m` by `who`, filed under the move's `from` (`a`), not yet admitted: a decline
/// when `who` is not the mover.
async fn withdrawal(c: &Client, m: &Wire, a: Uuid, who: &Member) -> Wire {
    followup_as(c, FollowUp::Withdraw, m, &m.address, a, &who.sk, &who.kid).await
}

/// [`withdrawal`], admitted.
async fn withdraw_by(c: &Client, m: &Wire, a: Uuid, who: &Member) -> Wire {
    let w = withdrawal(c, m, a, who).await;
    admit(c, &w).await;
    w
}

/// A countersign of `m` by `who`, filed under `a`, admitted.
async fn countersign_by(c: &Client, m: &Wire, a: Uuid, who: &Member) -> Wire {
    let cs = countersign_as(c, m, &m.address, a, &who.sk, &who.kid).await;
    admit(c, &cs).await;
    cs
}

/// The mover's own withdraw of `m`, admitted.
async fn mover_withdraws(c: &Client, k: &Case, m: &Wire) -> Wire {
    let w = withdraw(c, k, m, k.w.a).await;
    admit(c, &w).await;
    w
}

/// A fresh registered chart.
async fn chart(c: &Client, w: &World) -> Uuid {
    let id = Uuid::now_v7();
    submit_registration(c, &w.node_sk, &w.node_kid, id, 0).await;
    id
}

/// The one mark `chart` shows, which must be of `kind` and move `m`.
async fn only(window: &Client, chart: Uuid, kind: ExceptionKind, m: &Wire) -> ExceptionMark {
    let all = read(window, chart).await;
    assert_eq!(xkinds(&all), vec![(kind, m.id)], "{kind:?}");
    all.into_iter().next().unwrap()
}

db_test!(
    a_decline_marks_the_chart_the_statement_stayed_on,
    |owner, window| {
        let k = case(&mut owner).await;
        let dee = named(&owner, "dee", DEE).await;
        let m = peer_move(&owner, &k, k.w.a, k.w.b, 1).await;
        admit(&owner, &m).await;
        let w = withdraw_by(&owner, &m, k.w.a, &dee).await;

        let on_a = only(&window, k.w.a, Declined, &m).await;
        assert_eq!(on_a.events, k.set, "the move's events, in its order");
        let by = on_a.withdrawn.unwrap();
        assert_eq!(by.name.as_deref(), Some(DEE));
        assert_eq!(by.recorded_at, recorded_at(&owner, w.id).await);
        assert_eq!(on_a.recorded_at, recorded_at(&owner, m.id).await);
        assert_eq!(on_a.countersign, None);
        assert!(on_a.mover_name.is_some(), "the vault names the mover");
        assert_eq!(xkinds(&read(&window, k.w.b).await), vec![], "B");
    }
);

// 5a's rule stands: the mover changed their mind, and knows.
db_test!(the_movers_own_withdrawal_marks_nothing, |owner, window| {
    let k = case(&mut owner).await;
    let m = peer_move(&owner, &k, k.w.a, k.w.b, 1).await;
    admit(&owner, &m).await;
    mover_withdraws(&owner, &k, &m).await;
    assert_eq!(xkinds(&read(&window, k.w.a).await), vec![], "A");
    assert_eq!(xkinds(&read(&window, k.w.b).await), vec![], "B");
});

// Another person declined the same move at another node at the same time: the decline is marked
// and names the decliner, whichever withdrawal this node recorded first.
db_test!(
    a_decline_beside_the_movers_own_withdrawal_is_marked,
    |owner, window| {
        for movers_first in [true, false] {
            let k = case(&mut owner).await;
            let dee = named(&owner, "dee", DEE).await;
            let m = peer_move(&owner, &k, k.w.a, k.w.b, 1).await;
            admit(&owner, &m).await;
            if movers_first {
                mover_withdraws(&owner, &k, &m).await;
                withdraw_by(&owner, &m, k.w.a, &dee).await;
            } else {
                withdraw_by(&owner, &m, k.w.a, &dee).await;
                mover_withdraws(&owner, &k, &m).await;
            }
            let on_a = only(&window, k.w.a, Declined, &m).await;
            let by = on_a.withdrawn.unwrap().name;
            assert_eq!(by.as_deref(), Some(DEE), "mover's first: {movers_first}");
            assert_eq!(xkinds(&read(&window, k.w.b).await), vec![], "B");
        }
    }
);

db_test!(
    countersigned_then_withdrawn_marks_both_charts,
    |owner, window| {
        for countersign_first in [true, false] {
            let k = case(&mut owner).await;
            let cid = named(&owner, "cid", CID).await;
            let m = peer_move(&owner, &k, k.w.a, k.w.b, 1).await;
            admit(&owner, &m).await;
            let cs = if countersign_first {
                let cs = countersign_by(&owner, &m, k.w.a, &cid).await;
                mover_withdraws(&owner, &k, &m).await;
                cs
            } else {
                mover_withdraws(&owner, &k, &m).await;
                countersign_by(&owner, &m, k.w.a, &cid).await
            };
            let cs_at = recorded_at(&owner, cs.id).await;
            let what = format!("countersign first: {countersign_first}");

            let on_a = only(&window, k.w.a, Returned, &m).await;
            assert_eq!(on_a.events, k.set, "{what}");
            let cs = on_a.countersign.expect("a countersign names it");
            assert!(cs.counts, "{what}");
            assert_eq!(cs.name.as_deref(), Some(CID), "{what}");
            assert_eq!(cs.recorded_at, cs_at, "{what}");
            let by = on_a.withdrawn.unwrap().name;
            assert_eq!(by, on_a.mover_name, "{what}: the mover withdrew it");
            assert!(by.is_some(), "{what}");

            let on_b = only(&window, k.w.b, TakenBack, &m).await;
            assert!(on_b.events.is_empty(), "{what}");
            assert_eq!(on_b.countersign.unwrap().name.as_deref(), Some(CID));

            // What the function hands B's reader: no `events`, `reason` or `basis` key (M6), and
            // no id of either chart or of the statement's events anywhere (5a's rule).
            let objects = raw(&window, &[k.w.b]).await;
            assert_eq!(objects.len(), 1, "{what}: {objects:?}");
            let v: serde_json::Value = serde_json::from_str(&objects[0]).unwrap();
            assert_eq!(v["kind"], "taken-back");
            let keys = ["events", "reason", "basis"].map(|key| v.get(key).is_some());
            assert_eq!(keys, [false; 3], "{what}: {v}");
            for id in [k.w.a, k.w.b].iter().chain(&k.set) {
                assert!(!objects[0].contains(&id.to_string()), "{what}: {id} in {v}");
            }
        }
    }
);

// #1267's trace: a countersign signed with another key of the mover's actor names the move but
// does not count; the withdraw undoes the move, and both charts still say what happened.
db_test!(
    a_countersign_that_does_not_count_still_marks_the_undo,
    |owner, window| {
        let k = case(&mut owner).await;
        let (m, _) = uncounted_by_late_link(&owner, &k).await;
        mover_withdraws(&owner, &k, &m).await;
        for (chart, kind) in [(k.w.a, Returned), (k.w.b, TakenBack)] {
            let mark = only(&window, chart, kind, &m).await;
            assert!(!mark.countersign.expect("named").counts, "{kind:?}");
        }
    }
);

// The design's "Not guaranteed": an older build's move (#1265) undone leaves nothing on the chart
// it was on; no countersign names it, and nothing here says it ever took effect.
db_test!(
    an_old_builds_undo_leaves_nothing_on_the_chart_it_was_on,
    |owner, window| {
        let k = case(&mut owner).await;
        let dee = named(&owner, "dee", DEE).await;
        let m = uncounted_by_old_build(&owner, &k).await;
        withdraw_by(&owner, &m, k.w.a, &dee).await;
        only(&window, k.w.a, Declined, &m).await;
        assert_eq!(xkinds(&read(&window, k.w.b).await), vec![], "B");
    }
);

// A withdrawn move whose overlay rows stand is in effect here uncounted, not a withdrawn kind. No
// door of this node reaches that state (the withdraw's applier deletes the rows as it records its
// row); db/098's handling is defensive, so the rows are put back by hand after the decline.
db_test!(
    a_withdrawn_move_whose_rows_stand_is_not_marked_withdrawn,
    |owner, window| {
        let k = case(&mut owner).await;
        let dee = named(&owner, "dee", DEE).await;
        let m = uncounted_by_old_build(&owner, &k).await;
        withdraw_by(&owner, &m, k.w.a, &dee).await;
        only(&window, k.w.a, Declined, &m).await;
        old_build_rows(&owner, &m).await;
        let withdrawn = |marks: Vec<ExceptionMark>| -> Vec<(ExceptionKind, Uuid)> {
            xkinds(&marks)
                .into_iter()
                .filter(|(kind, _)| matches!(kind, Declined | Returned | TakenBack))
                .collect()
        };
        assert_eq!(withdrawn(read(&window, k.w.a).await), vec![], "A");
        assert_eq!(withdrawn(read(&window, k.w.b).await), vec![], "B");
    }
);

// The maintainer's lifetime choice: a declined or returned mark stays while its move is the
// newest move of the statement. Any newer move replaces it, whatever that move's state.
db_test!(
    a_newer_move_replaces_declined_and_returned,
    |owner, window| {
        for returned in [false, true] {
            for newer in ["waiting", "in effect", "withdrawn by its mover"] {
                let what = format!("returned {returned}, newer {newer}");
                let k = case(&mut owner).await;
                let other = named(&owner, "dee", DEE).await;
                let m = peer_move(&owner, &k, k.w.a, k.w.b, 1).await;
                admit(&owner, &m).await;
                let kind = if returned {
                    countersign_by(&owner, &m, k.w.a, &other).await;
                    mover_withdraws(&owner, &k, &m).await;
                    Returned
                } else {
                    withdraw_by(&owner, &m, k.w.a, &other).await;
                    Declined
                };
                only(&window, k.w.a, kind, &m).await;

                let next =
                    peer_move(&owner, &k, k.w.a, k.w.b, u8::from(newer != "in effect")).await;
                admit(&owner, &next).await;
                if newer == "withdrawn by its mover" {
                    mover_withdraws(&owner, &k, &next).await;
                }
                let left: Vec<_> = read(&window, k.w.a)
                    .await
                    .into_iter()
                    .filter(|x| matches!(x.kind, Declined | Returned))
                    .collect();
                assert_eq!(xkinds(&left), vec![], "{what}");
            }
        }
    }
);

// The taken-back line follows the slip's own rule: it goes only when the statement reads on this
// chart again. A later move to a third chart keeps it: B's readers may have read it here.
db_test!(
    taken_back_goes_only_when_the_statement_reads_here_again,
    |owner, window| {
        for (to_b, what) in [(false, "A to C"), (true, "A to B")] {
            let k = case(&mut owner).await;
            let cid = named(&owner, "cid", CID).await;
            let m = peer_move(&owner, &k, k.w.a, k.w.b, 1).await;
            admit(&owner, &m).await;
            countersign_by(&owner, &m, k.w.a, &cid).await;
            mover_withdraws(&owner, &k, &m).await;
            only(&window, k.w.b, TakenBack, &m).await;

            let to = if to_b {
                k.w.b
            } else {
                chart(&owner, &k.w).await
            };
            admit(&owner, &peer_move(&owner, &k, k.w.a, to, 0).await).await;
            let got = xkinds(&read(&window, k.w.b).await);
            if to_b {
                assert_eq!(got, vec![], "{what}: it reads on B again");
            } else {
                assert_eq!(got, vec![(TakenBack, m.id)], "{what}");
            }
        }
    }
);

// Review Focus 2: two withdrawals, or two countersigns, give ONE mark naming the row this node
// recorded first, on every read. Each first-recorded row has the HIGHER event id, so ordering by
// event id alone would name the wrong person; a countersign that does not count, recorded first,
// still gives way to one that counts.
db_test!(
    two_withdrawals_or_two_countersigns_name_the_first_recorded,
    |owner, window| {
        // Two declines: Dee's signed first (the lower id), Cid's recorded first.
        let k = case(&mut owner).await;
        let cid = named(&owner, "cid", CID).await;
        let dee = named(&owner, "dee", DEE).await;
        let m = peer_move(&owner, &k, k.w.a, k.w.b, 1).await;
        admit(&owner, &m).await;
        let second = withdrawal(&owner, &m, k.w.a, &dee).await;
        let first = withdraw_by(&owner, &m, k.w.a, &cid).await;
        admit(&owner, &second).await;
        assert!(second.id < first.id, "premise: the lower id");
        for read_no in 1..=2 {
            let mark = only(&window, k.w.a, Declined, &m).await;
            let by = mark.withdrawn.unwrap().name;
            assert_eq!(by.as_deref(), Some(CID), "declines, read {read_no}");
        }

        // Two countersigns, then a withdraw: the mover's own countersign (it does not count) is
        // recorded first, Dee's signed before Cid's, Cid's recorded before Dee's.
        let k = case(&mut owner).await;
        let cid = named(&owner, "cid", CID).await;
        let dee = named(&owner, "dee", DEE).await;
        let m = peer_move(&owner, &k, k.w.a, k.w.b, 1).await;
        admit(&owner, &m).await;
        let own =
            countersign_as(&owner, &m, &m.address, k.w.a, &k.w.human_sk, &k.w.human_kid).await;
        admit(&owner, &own).await;
        let second = countersign_as(&owner, &m, &m.address, k.w.a, &dee.sk, &dee.kid).await;
        let first = countersign_by(&owner, &m, k.w.a, &cid).await;
        admit(&owner, &second).await;
        assert!(second.id < first.id, "premise: the lower id");
        mover_withdraws(&owner, &k, &m).await;
        for read_no in 1..=2 {
            for (chart, kind) in [(k.w.a, Returned), (k.w.b, TakenBack)] {
                let cs = only(&window, chart, kind, &m).await.countersign.unwrap();
                assert_eq!(cs.name.as_deref(), Some(CID), "{kind:?}, read {read_no}");
                assert!(cs.counts, "{kind:?}, read {read_no}");
            }
        }
    }
);

/// A peer's move of the whole note, signed by the mover, built from `payload` edits (a peer's
/// body is admitted as stated), admitted.
async fn edited_move(
    c: &Client,
    k: &Case,
    to: Uuid,
    edit: impl FnOnce(&mut serde_json::Value),
) -> Wire {
    let events: Vec<String> = k.set.iter().map(Uuid::to_string).collect();
    let mut body = reattribution_body(
        Uuid::now_v7(),
        k.w.a,
        &note_move(k.root, to),
        &events,
        0,
        &k.w.human_kid,
        cairn_node::db::next_hlc(c, "peer").await.unwrap(),
    )
    .unwrap();
    body.payload["needs"] = 1.into();
    edit(&mut body.payload);
    let m = wire(&body, &k.w.human_sk, &k.w.human_kid);
    admit(c, &m).await;
    m
}

// Review Focus 4: a decline naming a move this node does not hold yet, a sealed "move" (its body
// may hold anything, a `from` that is not a chart among it), and a deferred move: no mark, and
// the read raises nothing.
db_test!(
    a_follow_up_for_a_move_not_held_sealed_or_deferred_marks_nothing_and_raises_nothing,
    |owner, window| {
        let k = case(&mut owner).await;
        let dee = named(&owner, "dee", DEE).await;
        let (a, b) = (k.w.a, k.w.b);

        // Not held: the decline arrives before its move.
        let not_yet = peer_move(&owner, &k, a, b, 1).await;
        withdraw_by(&owner, &not_yet, a, &dee).await;

        // Sealed: a well-formed body, and one whose `from`, `to` and `events` are junk.
        let sealed = edited_move(&owner, &k, b, |p| p["sealed"] = true.into()).await;
        withdraw_by(&owner, &sealed, a, &dee).await;
        let junk = edited_move(&owner, &k, b, |p| {
            p["sealed"] = true.into();
            p["from"] = "not a chart".into();
            p["to"] = 7.into();
            p["events"] = serde_json::json!({"not": "a list"});
        })
        .await;
        withdraw_by(&owner, &junk, a, &dee).await;

        // Deferred: declined, then marked as admitted uninterpreted (and the tables rebuilt).
        let deferred = peer_move(&owner, &k, a, b, 1).await;
        admit(&owner, &deferred).await;
        withdraw_by(&owner, &deferred, a, &dee).await;
        only(&window, a, Declined, &deferred).await;
        defer(&owner, deferred.id, "identity.reattribute.asserted").await;

        for chart in [a, b] {
            assert_eq!(xkinds(&read(&window, chart).await), vec![], "{chart}");
        }
        // The function itself, over both charts at once, raises nothing either.
        assert_eq!(raw(&window, &[a, b]).await, Vec::<String>::new());
    }
);

// The window's read, not the advisory actor's (#1129).
db_test!(only_the_window_role_may_call_it, |owner, window| {
    let k = case(&mut owner).await;
    raw(&window, &[k.w.a]).await;
    let charts = vec![k.w.a.to_string()];
    owner.batch_execute("SET ROLE cairn_agent").await.unwrap();
    let got = owner.query(RAW, &[&charts]).await;
    owner.batch_execute("RESET ROLE").await.unwrap();
    let err = got.expect_err("cairn_agent called the exception marks read");
    assert_eq!(
        err.code().map(|c| c.code()),
        Some("42501"),
        "{}",
        db_msg(&err)
    );
});

// The notes pane shows the opened chart alone while a link in its record is doubted (an attested
// unlink of A and C that D still bridges), so this read covers that chart alone too: a decline of
// a move off A, which marked C's pane while A and C read as one record, marks nothing after.
db_test!(
    while_a_link_is_doubted_the_read_covers_the_opened_chart_alone,
    |owner, window| {
        let k = case(&mut owner).await;
        let dee = named(&owner, "dee", DEE).await;
        let (a, c, d) = (k.w.a, chart(&owner, &k.w).await, chart(&owner, &k.w).await);
        for (x, y) in [(a, c), (a, d), (d, c)] {
            link_charts(&mut owner, x, y, &k.w.mover(), note_vouch_kit::ORIGIN)
                .await
                .unwrap();
        }
        let m = peer_move(&owner, &k, a, k.w.b, 1).await;
        admit(&owner, &m).await;
        withdraw_by(&owner, &m, a, &dee).await;
        only(&window, c, Declined, &m).await;

        let out = unlink_charts(
            &mut owner,
            a,
            c,
            Some(JudgedFrom(c)),
            &k.w.mover(),
            note_vouch_kit::ORIGIN,
        )
        .await
        .unwrap();
        assert_eq!(out.effect, LinkEffect::StillJoined, "premise");
        let pane = expect_as_window("pane", notes_pane_charts(&window, c).await);
        assert_eq!(pane.members(), [c].as_slice(), "doubted: C alone");
        assert_eq!(xkinds(&read(&window, c).await), vec![], "doubted");
    }
);
