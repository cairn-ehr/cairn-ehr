//! Reattribution slice 5b-2, Task 2: a countersigned move's marks name the countersigner and since
//! when it has been in effect here; a move in effect with no countersignature that counts is not
//! "waiting" (#1295, #1305; design
//! `docs/superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md`, "Design — 5b-2",
//! section 1(b)).
//!
//! # What is asserted
//!
//! db/097's `cairn_reattribution_marks(p_charts)`, read through
//! `cairn_node::reattribution_marks::marks` on the window's own login:
//!   - the `Left` and `Arrived` marks of a move that waited and was countersigned carry the
//!     countersigner's name (NULL when this node cannot name the key) and `in_effect_at`, the
//!     later of the move's and the countersign's arrival here, whichever came first;
//!   - of two counted countersigns, the one this node recorded first is named, on every read;
//!   - a move that never waited (`needs` 0) names nobody, even when a peer countersigned it;
//!   - a move in effect here with no countersignature that counts (`common/uncounted_kit.rs`: an
//!     older build's #1265, a late actor link's #1267) gives neither waiting kind: its statement
//!     is not waiting to move, it has moved. (db/098's `…-uncounted` kinds will mark it.)
//!
//! The late-link fixture records its countersign AFTER the overlay rows, where a real node records
//! it before, so no time or arrival order is asserted on that shape: only which kinds come back.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

mod common;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;
#[path = "common/uncounted_kit.rs"]
mod uncounted_kit;

use cairn_node::db;
use cairn_node::reattribution_marks::{marks, Countersigned, Mark, MarkKind};
use chrono::{DateTime, Utc};
use common::{expect_as_window, owner_and_window};
use countersign_kit::{admit, case, countersign, countersign_as, peer_move, Wire};
use tokio_postgres::Client;
use uncounted_kit::{uncounted_by_late_link, uncounted_by_old_build};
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

/// The marks `chart` shows, read on the window's login.
async fn read(window: &Client, chart: Uuid) -> Vec<Mark> {
    expect_as_window("marks", marks(window, chart).await)
}

/// Each mark's kind and move, in the read's order.
fn kinds(marks: &[Mark]) -> Vec<(MarkKind, Uuid)> {
    marks.iter().map(|m| (m.kind, m.move_id)).collect()
}

/// The countersigner part of move `m`'s `kind` mark on `chart`; the mark must be there.
async fn countersigned(
    window: &Client,
    chart: Uuid,
    kind: MarkKind,
    m: &Wire,
) -> Option<Countersigned> {
    let all = read(window, chart).await;
    all.iter()
        .find(|x| x.kind == kind && x.move_id == m.id)
        .unwrap_or_else(|| panic!("no {kind:?} mark of {} in {:?}", m.id, kinds(&all)))
        .countersigned
        .clone()
}

/// When this node recorded event `id` (`event_log.recorded_at`, its arrival here).
async fn recorded_at(c: &Client, id: Uuid) -> DateTime<Utc> {
    c.query_one(
        "SELECT recorded_at FROM event_log WHERE event_id = $1::text::uuid",
        &[&id.to_string()],
    )
    .await
    .unwrap()
    .get(0)
}

/// A countersign of `m` (filed under `from`, the move's own chart) by `who`, admitted.
async fn countersign_by(c: &Client, m: &Wire, from: Uuid, who: &note_vouch_kit::Member) -> Wire {
    let cs = countersign_as(c, m, &m.address, from, &who.sk, &who.kid).await;
    admit(c, &cs).await;
    cs
}

const CID: &str = "Dr Cid Countersigner";
const DEE: &str = "Dr Dee Seconder";

/// A countersigner the vault names `name`: a different actor from the mover and from `case`'s.
async fn named(c: &Client, staff: &'static str, name: &str) -> note_vouch_kit::Member {
    note_vouch_kit::member(c, staff, name, "senior-clinician").await
}

db_test!(
    a_countersigned_move_names_its_countersigner,
    |owner, window| {
        let k = case(&mut owner).await;
        let cid = named(&owner, "cid", CID).await;
        let m = peer_move(&owner, &k, k.w.a, k.w.b, 1).await;
        admit(&owner, &m).await;
        countersign_by(&owner, &m, k.w.a, &cid).await;
        for (chart, kind) in [(k.w.a, MarkKind::Left), (k.w.b, MarkKind::Arrived)] {
            let cs = countersigned(&window, chart, kind, &m).await;
            assert_eq!(
                cs.expect("countersigned").name.as_deref(),
                Some(CID),
                "{kind:?}"
            );
        }
    }
);

// The move took effect here when the LATER of the two was recorded: either may arrive first.
db_test!(in_effect_at_is_the_later_arrival, |owner, window| {
    let k = case(&mut owner).await;
    let (a, b) = (k.w.a, k.w.b);

    // The move, then its countersign: in effect since the countersign was recorded.
    let m = peer_move(&owner, &k, a, b, 1).await;
    admit(&owner, &m).await;
    let cs = countersign(&owner, &k, &m).await;
    admit(&owner, &cs).await;
    let want = recorded_at(&owner, cs.id).await;
    assert!(
        want > recorded_at(&owner, m.id).await,
        "the premise: the countersign came later"
    );
    for (chart, kind) in [(a, MarkKind::Left), (b, MarkKind::Arrived)] {
        let got = countersigned(&window, chart, kind, &m)
            .await
            .expect("countersigned");
        assert_eq!(got.in_effect_at, want, "move first: {kind:?}");
    }

    // A fresh note, countersign first: in effect since the move itself was recorded.
    let k = case(&mut owner).await;
    let (a, b) = (k.w.a, k.w.b);
    let m = peer_move(&owner, &k, a, b, 1).await;
    let cs = countersign(&owner, &k, &m).await;
    admit(&owner, &cs).await;
    admit(&owner, &m).await;
    let want = recorded_at(&owner, m.id).await;
    assert!(
        want > recorded_at(&owner, cs.id).await,
        "the premise: the move came later"
    );
    for (chart, kind) in [(a, MarkKind::Left), (b, MarkKind::Arrived)] {
        let got = countersigned(&window, chart, kind, &m)
            .await
            .expect("countersigned");
        assert_eq!(got.in_effect_at, want, "countersign first: {kind:?}");
    }
});

// A `needs` 0 move never waited, so no countersign put it in effect: a peer's countersign naming
// it is recorded and counts for nothing (db/093), and the marks name nobody.
db_test!(a_move_that_never_waited_names_nobody, |owner, window| {
    let k = case(&mut owner).await;
    let cid = named(&owner, "cid", CID).await;
    let m = peer_move(&owner, &k, k.w.a, k.w.b, 0).await;
    admit(&owner, &m).await;
    countersign_by(&owner, &m, k.w.a, &cid).await;
    for (chart, kind) in [(k.w.a, MarkKind::Left), (k.w.b, MarkKind::Arrived)] {
        assert_eq!(
            countersigned(&window, chart, kind, &m).await,
            None,
            "{kind:?}"
        );
    }
});

// Two counted countersigns (a peer's door may admit a second): the one this node recorded first
// made the move take effect, so it is named. Dee's is SIGNED first (the lower event id), Cid's is
// recorded first, so ordering by event id alone would name the wrong one.
db_test!(two_countersigns_name_the_first_recorded, |owner, window| {
    let k = case(&mut owner).await;
    let cid = named(&owner, "cid", CID).await;
    let dee = named(&owner, "dee", DEE).await;
    let m = peer_move(&owner, &k, k.w.a, k.w.b, 1).await;
    admit(&owner, &m).await;
    let second = countersign_as(&owner, &m, &m.address, k.w.a, &dee.sk, &dee.kid).await;
    let first = countersign_by(&owner, &m, k.w.a, &cid).await;
    admit(&owner, &second).await;
    assert!(
        second.id < first.id,
        "the premise: the second recorded has the lower id"
    );
    for read_no in 1..=2 {
        for (chart, kind) in [(k.w.a, MarkKind::Left), (k.w.b, MarkKind::Arrived)] {
            let cs = countersigned(&window, chart, kind, &m)
                .await
                .expect("countersigned");
            assert_eq!(cs.name.as_deref(), Some(CID), "read {read_no}: {kind:?}");
        }
    }
});

// `case`'s countersigner is an enrolled actor with no vault row: this node cannot say who the
// person is (cairn_note_signer_name), yet the move is countersigned and says since when.
db_test!(
    a_countersigner_not_enrolled_here_has_no_name,
    |owner, window| {
        let k = case(&mut owner).await;
        let m = peer_move(&owner, &k, k.w.a, k.w.b, 1).await;
        admit(&owner, &m).await;
        admit(&owner, &countersign(&owner, &k, &m).await).await;
        for (chart, kind) in [(k.w.a, MarkKind::Left), (k.w.b, MarkKind::Arrived)] {
            let cs = countersigned(&window, chart, kind, &m).await;
            assert!(
                matches!(cs, Some(Countersigned { name: None, .. })),
                "{kind:?}: {cs:?}"
            );
        }
    }
);

// U10: the move holds overlay rows, so its statement reads on B, while the rule says `pending`.
// It is not waiting to move: neither chart shows a waiting line for it (nor, the rule not calling
// it in effect, an arrival or a slip; db/098 marks it).
db_test!(an_uncounted_move_is_not_waiting, |owner, window| {
    // The kinds move `m` leaves on A and on B together, so a failure shows both charts.
    async fn marks_of(window: &Client, charts: [Uuid; 2], m: &Wire) -> Vec<MarkKind> {
        let mut out = Vec::new();
        for chart in charts {
            let all = read(window, chart).await;
            out.extend(all.iter().filter(|x| x.move_id == m.id).map(|x| x.kind));
        }
        out
    }

    let k = case(&mut owner).await;
    let old_build = uncounted_by_old_build(&owner, &k).await;
    let got = marks_of(&window, [k.w.a, k.w.b], &old_build).await;
    assert_eq!(got, vec![], "the old build's move");

    let k = case(&mut owner).await;
    let (late_link, _) = uncounted_by_late_link(&owner, &k).await;
    let got = marks_of(&window, [k.w.a, k.w.b], &late_link).await;
    assert_eq!(got, vec![], "the late-linked move");
});

// db/097 names only a countersign that COUNTS: a late-link move (its one countersign no longer
// counts, #1267) then countersigned by another person names that person, not the first
// countersign this node recorded. No time or order is asserted on the late-link fixture.
db_test!(only_a_counting_countersign_is_named, |owner, window| {
    let k = case(&mut owner).await;
    let cid = named(&owner, "cid", CID).await;
    let (m, _) = uncounted_by_late_link(&owner, &k).await;
    countersign_by(&owner, &m, k.w.a, &cid).await;
    for (chart, kind) in [(k.w.a, MarkKind::Left), (k.w.b, MarkKind::Arrived)] {
        let cs = countersigned(&window, chart, kind, &m).await;
        assert_eq!(
            cs.expect("countersigned").name.as_deref(),
            Some(CID),
            "{kind:?}"
        );
    }
});
