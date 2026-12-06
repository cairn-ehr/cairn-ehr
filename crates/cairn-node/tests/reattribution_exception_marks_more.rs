//! Reattribution slice 5b-2 (#1305): three branches of db/098's withdrawn group that
//! `reattribution_exception_marks.rs` (at its size guideline) leaves untested. Each test names
//! the line of `cairn_reattribution_exception_marks` that it turns red without.
//!
//! # What is asserted
//!
//!   - the lifetime rule removes a `declined` mark only for a NEWER move of the statement: a note
//!     declined, filed again and declined again shows the second decline, and the older move
//!     does not remove it (`cairn_hlc_overlay_wins` in the lifetime test);
//!   - the mark's `mover_name` is the MOVER's name, not the decliner's;
//!   - a peer's decline naming a move that never waited (`needs` 0) marks nothing: the rule says
//!     'needs none', not 'withdrawn', the move stays in effect, and db/097's marks stand.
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

use cairn_event::reattribution_followup::FollowUp;
use cairn_node::reattribution_exception_marks::ExceptionKind::Declined;
use cairn_node::reattribution_marks::{marks, MarkKind};
use common::expect_as_window;
use countersign_kit::{admit, case, followup_as, peer_move, withdrawal_rows, Case, Wire};
use exception_marks_kit::{read, xkinds};
use note_vouch_kit::Member;
use tokio_postgres::Client;

const DEE: &str = "Dr Dee Decliner";

/// A peer's move of the case's note from A to B stating `needs`, admitted.
async fn admitted_move(c: &Client, k: &Case, needs: u8) -> Wire {
    let m = peer_move(c, k, k.w.a, k.w.b, needs).await;
    admit(c, &m).await;
    m
}

/// `who` (another person than the mover) withdraws `m`: a decline. Admitted.
async fn decline(c: &Client, k: &Case, m: &Wire, who: &Member) {
    let w = followup_as(
        c,
        FollowUp::Withdraw,
        m,
        &m.address,
        k.w.a,
        &who.sk,
        &who.kid,
    );
    admit(c, &w.await).await;
}

// "Declined, filed again and declined again": the chart shows the SECOND decline. The first
// move is older, so it must not remove the second's mark; the second, newer, removes the first's.
db_test!(
    an_older_move_does_not_remove_a_declined_mark,
    |owner, window| {
        let k = case(&mut owner).await;
        let dee = note_vouch_kit::member(&owner, "dee", DEE, "senior-clinician").await;
        let first = admitted_move(&owner, &k, 1).await;
        decline(&owner, &k, &first, &dee).await;
        let second = admitted_move(&owner, &k, 1).await;
        decline(&owner, &k, &second, &dee).await;

        let on_a = read(&window, k.w.a).await;
        assert_eq!(xkinds(&on_a), vec![(Declined, second.id)]);

        // Who moved it is the mover, whom this node's vault names; not who declined it.
        let mover: Option<String> = owner
            .query_one("SELECT cairn_note_signer_name($1)", &[&k.w.human_kid])
            .await
            .unwrap()
            .get(0);
        assert!(mover.is_some() && mover.as_deref() != Some(DEE), "premise");
        assert_eq!(on_a[0].mover_name, mover, "the mover, not the decliner");
    }
);

// A withdrawal row can name a move that never waited (a peer's is admitted as stated). The rule
// answers 'needs none' for it before it looks at withdrawals, so the move stays in effect and is
// no "declined" move: without the rule's answer, A would read "not moved … declined by Dr Dee"
// beside the slip saying the note was moved.
db_test!(
    a_decline_naming_a_move_that_never_waited_marks_nothing,
    |owner, window| {
        let k = case(&mut owner).await;
        let dee = note_vouch_kit::member(&owner, "dee", DEE, "senior-clinician").await;
        let m = admitted_move(&owner, &k, 0).await;
        decline(&owner, &k, &m, &dee).await;
        assert_eq!(withdrawal_rows(&owner, m.id).await, 1, "premise: a row");

        for (chart, kind) in [(k.w.a, MarkKind::Left), (k.w.b, MarkKind::Arrived)] {
            assert_eq!(xkinds(&read(&window, chart).await), vec![], "{kind:?}");
            let ordinary = expect_as_window("marks", marks(&window, chart).await);
            let got: Vec<_> = ordinary.iter().map(|x| (x.kind, x.move_id)).collect();
            assert_eq!(got, vec![(kind, m.id)], "the move is still in effect");
        }
    }
);
