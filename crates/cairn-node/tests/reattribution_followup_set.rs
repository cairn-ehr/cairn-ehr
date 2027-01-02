//! Reattribution slice 5c-3, Task 1 (#1302): several waiting moves are countersigned or withdrawn
//! with one signature, all or none (`cairn_node::reattribution_followup_set`), and the exception
//! marks can be asked of exactly the charts given (`exception_marks_of`).
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`; the set is
//! signed and the marks are read on the window's own login.

mod common;
#[macro_use]
#[path = "common/exception_marks_kit.rs"]
mod exception_marks_kit;
#[allow(unused_macros)] // its one-connection `db_test!` is not the one used here
#[path = "common/countersign_door_kit.rs"]
mod countersign_door_kit;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;
#[path = "common/uncounted_kit.rs"]
mod uncounted_kit;

use cairn_event::reattribution_followup::FollowUp;
use cairn_node::chart_link::Reviewer;
use cairn_node::reattribution_exception_marks::{exception_marks_of, ExceptionKind};
use cairn_node::reattribution_followup_set::{follow_up_set, FollowUpSetFailure};
use common::expect_as_window;
use countersign_door_kit::holder;
use countersign_kit::{
    admit, case, countersign_rows, listed, peer_move_of, withdrawal_rows, Case, Wire,
};
use exception_marks_kit::xkinds;
use note_vouch_kit::Member;
use reattribution_kit::signed;
use tokio_postgres::Client;
use uncounted_kit::uncounted_by_old_build;
use uuid::Uuid;

/// Three notes on A, each under its own waiting move to B (a peer's move stating `needs` 1),
/// in ascending order of move id.
async fn three_waiting(c: &mut Client, k: &Case) -> (Vec<Uuid>, Vec<Wire>) {
    let (mut notes, mut moves) = (vec![], vec![]);
    for _ in 0..3 {
        let note = signed(c, &k.w, k.w.a, None).await;
        let m = peer_move_of(c, k, k.w.a, k.w.b, 1, &[note]).await;
        admit(c, &m).await;
        notes.push(note);
        moves.push(m);
    }
    (notes, moves)
}

/// The case, and a second person who may countersign (an enrolled member holding the right).
async fn setup(c: &mut Client) -> (Case, Member) {
    let k = case(c).await;
    let rita = holder(c, "rita", "senior-clinician").await;
    (k, rita)
}

/// One set signed on the window's login, by the second person (countersign) or the mover
/// (withdraw).
async fn go(
    window: &mut Client,
    (k, rita): &(Case, Member),
    kind: FollowUp,
    moves: &[Uuid],
) -> Result<Vec<Uuid>, FollowUpSetFailure> {
    let signer = match kind {
        FollowUp::Countersign => Reviewer {
            human_sk: &rita.sk,
            human_kid: &rita.kid,
        },
        FollowUp::Withdraw => k.w.mover(),
    };
    follow_up_set(window, &signer, "set-node", kind, moves).await
}

/// How many (countersign, withdrawal) rows the moves hold between them.
async fn followed(c: &Client, moves: &[Wire]) -> (i64, i64) {
    let mut n = (0, 0);
    for m in moves {
        n.0 += countersign_rows(c, m.id).await;
        n.1 += withdrawal_rows(c, m.id).await;
    }
    n
}

/// The move each follow-up event names.
async fn named(c: &Client, follow_ups: &[Uuid]) -> Vec<Uuid> {
    let mut out = vec![];
    for f in follow_ups {
        let m: String = c
            .query_one(
                "SELECT body ->> 'reattribution' FROM event_log WHERE event_id = $1::text::uuid",
                &[&f.to_string()],
            )
            .await
            .unwrap()
            .get(0);
        out.push(m.parse().unwrap());
    }
    out
}

db_test!(one_signature_countersigns_three, |owner, window| {
    let s = setup(&mut owner).await;
    let k = &s.0;
    let (notes, moves) = three_waiting(&mut owner, k).await;
    // Given out of id order: the results are in the order given.
    let ids = [moves[2].id, moves[0].id, moves[1].id];
    let done = go(&mut window, &s, FollowUp::Countersign, &ids)
        .await
        .unwrap();
    assert_eq!(named(&owner, &done).await, ids);
    let on_b = listed(&owner, k.w.b).await;
    assert!(notes.iter().all(|n| on_b.contains(n)), "{on_b:?}");
    assert_eq!(followed(&owner, &moves).await, (3, 0));
});

// All or none: the last move's statement grew, and it is the last submitted.
db_test!(one_refused_countersigns_none, |owner, window| {
    let s = setup(&mut owner).await;
    let k = &s.0;
    let (notes, moves) = three_waiting(&mut owner, k).await;
    signed(&mut owner, &k.w, k.w.a, Some(notes[2])).await;
    let ids = [moves[2].id, moves[0].id, moves[1].id];
    match go(&mut window, &s, FollowUp::Countersign, &ids).await {
        Err(FollowUpSetFailure::Refused(0, e)) => {
            assert!(format!("{e:#}").contains("leaves out event"), "{e:#}")
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(followed(&owner, &moves).await, (0, 0));
    let on_a = listed(&owner, k.w.a).await;
    assert!(notes.iter().all(|n| on_a.contains(n)), "{on_a:?}");
});

// A countersigned move cannot be withdrawn here, so it refuses the whole set.
db_test!(three_withdraws_all_or_none, |owner, window| {
    let s = setup(&mut owner).await;
    let k = &s.0;
    let (_, moves) = three_waiting(&mut owner, k).await;
    let ids: Vec<Uuid> = moves.iter().map(|m| m.id).collect();
    go(&mut window, &s, FollowUp::Countersign, &ids[2..])
        .await
        .unwrap();
    let got = go(&mut window, &s, FollowUp::Withdraw, &ids).await;
    assert!(
        matches!(got, Err(FollowUpSetFailure::Refused(2, _))),
        "{got:?}"
    );
    assert_eq!(followed(&owner, &moves).await, (1, 0));

    let (_, moves) = three_waiting(&mut owner, k).await;
    let ids: Vec<Uuid> = moves.iter().map(|m| m.id).collect();
    let done = go(&mut window, &s, FollowUp::Withdraw, &ids).await.unwrap();
    assert_eq!(named(&owner, &done).await, ids);
    assert_eq!(followed(&owner, &moves).await, (0, 3));
});

db_test!(a_repeated_or_empty_list_files_nothing, |owner, window| {
    let s = setup(&mut owner).await;
    let k = &s.0;
    let (_, moves) = three_waiting(&mut owner, k).await;
    let twice = [moves[0].id, moves[1].id, moves[0].id];
    for ids in [&twice[..], &[]] {
        let got = go(&mut window, &s, FollowUp::Countersign, ids).await;
        assert!(matches!(got, Err(FollowUpSetFailure::Failed(_))), "{got:?}");
    }
    assert_eq!(followed(&owner, &moves).await, (0, 0));
});

// M8: asked of the chart a move arrived on alone, it is marked; asked of both its charts at once
// it is a move inside what is shown, and is not.
db_test!(marks_of_exact_charts, |owner, window| {
    let k = case(&mut owner).await;
    let m = uncounted_by_old_build(&owner, &k).await;
    let on_to = exception_marks_of(&window, &[k.w.b]).await;
    assert_eq!(
        xkinds(&expect_as_window("marks of `to`", on_to)),
        vec![(ExceptionKind::ArrivedUncounted, m.id)]
    );
    let on_both = exception_marks_of(&window, &[k.w.a, k.w.b]).await;
    assert_eq!(xkinds(&expect_as_window("marks of both", on_both)), vec![]);
});
