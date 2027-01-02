//! `act.rs` with no database: fixture mode, the ids a press sends, every verdict said before the
//! key (`judged`), and the order of steps, read from the source (`source_guard`). Every outcome's
//! sentence is `outcome_tests.rs`'s; the walks on a real node are `act_db_tests.rs` and
//! `act_set_db_tests.rs`.
use super::*;
use crate::countersign_tray::group_detail::{EntryDrawn, GroupDrawn};
use crate::countersign_tray::outcome::{NOT_AS_SHOWN, ONE_NOT_WAITING};
use crate::countersign_tray::view::{CHANGED, NOT_WAITING};
use crate::funnel::view::{Recorded, Retry};
use crate::source_guard::{position, rust_fn};
use cairn_node::reattribution_followup::PendingMove;
use cairn_node::reattribution_marks::StatementKind;

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

/// A drawn entry that may be countersigned unless `verdict` says not.
fn entry(n: u128, verdict: Result<(), &'static str>) -> EntryDrawn {
    EntryDrawn {
        m: PendingMove {
            move_id: id(n),
            from: id(100),
            to: id(200),
            mover_key: "k".into(),
            recorded_at: "not a time".into(),
            basis: "misfiled".into(),
            reason: "r".into(),
            events: vec![id(n + 1000)],
            tier3: false,
            dose_received_by: None,
        },
        kind: StatementKind::Note,
        parts: vec![],
        named: vec![format!("line {n}")],
        verdict,
        in_effect: false,
    }
}

fn drawn(entries: Vec<EntryDrawn>) -> GroupDrawn {
    GroupDrawn {
        care: vec!["take care".into()],
        entries,
    }
}

/// What `judged` refuses with, when the page sent what `was` would have drawn.
fn refusal(now: &GroupDrawn, of: usize, was: &GroupDrawn) -> ErrorView {
    let words: Vec<String> = was.entries.iter().map(shown).collect();
    let sent = Sent {
        shown: words.iter().map(String::as_str).collect(),
        care: &was.care,
    };
    judged(now, of, Some(&sent)).unwrap_err()
}

#[test]
fn what_was_shown_and_still_may_be_signed_passes() {
    let g = drawn(vec![entry(1, Ok(())), entry(2, Ok(()))]);
    let words: Vec<String> = g.entries.iter().map(shown).collect();
    let sent = Sent {
        shown: words.iter().map(String::as_str).collect(),
        care: &g.care,
    };
    let names = judged(&g, 2, Some(&sent)).unwrap();
    assert_eq!(names.len(), 2);
    assert_eq!(names[0].lead(), "A note, recorded here not a time: ");
}

/// Gone, then blocked, then not as shown, then care: the first that holds, and for the entries the
/// first in the order sent.
#[test]
fn the_verdicts_before_the_key_in_their_order() {
    let lead = "A note, recorded here not a time: ";
    let was = drawn(vec![entry(1, Ok(())), entry(2, Ok(()))]);
    assert_eq!(refusal(&was, 3, &was).text, ONE_NOT_WAITING);
    assert_eq!(refusal(&drawn(vec![]), 1, &was).text, NOT_WAITING);

    let mut now = drawn(vec![entry(1, Ok(())), entry(2, Err(CHANGED))]);
    now.entries[0].named.push("another".into());
    now.care.clear();
    let blocked = refusal(&now, 2, &was);
    assert_eq!(blocked.text, format!("{lead}{CHANGED}"));
    assert_eq!(blocked.retry, Retry::AfterReread(Recorded::No));

    now.entries[1] = entry(2, Ok(()));
    assert_eq!(refusal(&now, 2, &was).text, format!("{lead}{NOT_AS_SHOWN}"));
    now.entries[0] = entry(1, Ok(()));
    // Only the reasons for care differ: no entry is named.
    assert_eq!(refusal(&now, 2, &was).text, NOT_AS_SHOWN);

    let one = drawn(vec![entry(1, Ok(()))]);
    let blocked = drawn(vec![entry(1, Err(CHANGED))]);
    assert_eq!(refusal(&blocked, 1, &one).text, CHANGED);
    let differs = drawn(vec![entry(2, Ok(()))]);
    assert_eq!(refusal(&differs, 1, &one).text, NOT_AS_SHOWN);
}

/// The old single command sends nothing it was shown; a blocked entry is still refused.
#[test]
fn with_nothing_sent_only_the_verdict_and_the_waiting_are_judged() {
    let g = drawn(vec![entry(1, Ok(()))]);
    assert!(judged(&g, 1, None).is_ok());
    let blocked = drawn(vec![entry(1, Err(CHANGED))]);
    assert_eq!(judged(&blocked, 1, None).unwrap_err().text, CHANGED);
}

#[test]
fn the_ids_a_press_sends() {
    let (a, b) = (id(1).to_string(), id(2).to_string());
    let read = |ids: &[&str]| ticked_ids(ids.iter().copied());
    assert_eq!(read(&[&b, &a]).unwrap(), [id(2), id(1)]);
    for (ids, text) in [
        (vec![], NOT_WAITING),
        (vec![a.as_str(), "not a move"], NOT_WAITING),
        (vec![a.as_str(), b.as_str(), a.as_str()], NOT_AS_SHOWN),
    ] {
        let refusal = read(&ids).unwrap_err();
        assert_eq!(refusal.text, text, "{ids:?}");
        assert_eq!(refusal.retry, Retry::AfterReread(Recorded::No));
    }
}

/// What the allergy check after a countersign looks at: what reads on To, and what could not be
/// re-read (a check skipped in silence would read as a clean one).
#[test]
fn an_entry_not_re_read_counts_as_arrived_for_the_check() {
    let (from, to) = (id(1), id(2));
    assert!(may_have_arrived(&Ok(Some(to)), to));
    assert!(may_have_arrived(&Err(anyhow::anyhow!("reset")), to));
    assert!(!may_have_arrived(&Ok(Some(from)), to));
    assert!(!may_have_arrived(&Ok(None), to));
}

/// Fixture mode signs nothing, before anything else is asked.
#[tokio::test]
async fn fixture_mode_cannot_act() {
    let state = AppState::mock(None);
    let move_id = id(3).to_string();
    for refusal in [
        countersign_waiting_move_impl(&state, &move_id, None)
            .await
            .unwrap_err(),
        decline_waiting_move_impl(&state, &move_id, None)
            .await
            .unwrap_err(),
        countersign_waiting_moves_impl(&state, &[], &[], None)
            .await
            .unwrap_err(),
        decline_waiting_moves_impl(&state, &[], None)
            .await
            .unwrap_err(),
    ] {
        assert_eq!(refusal.text, FIXTURE);
        assert_eq!(refusal.retry, Retry::Never);
    }
}
/// `needles` appear in `body` in this order.
fn in_order(body: &str, needles: &[&str]) {
    for pair in needles.windows(2) {
        assert!(
            position(body, pair[0]) < position(body, pair[1]),
            "`{}` must come before `{}`",
            pair[0],
            pair[1]
        );
    }
}

/// The order is the safety content: every verdict the window can judge is said before the key, so
/// nothing is signed that was not shown, and the check after runs with the connection let go. A
/// behavioural test sees one refusal at a time. The declines' order is `decline_tests.rs`'s.
#[test]
fn the_order_of_steps() {
    let src = include_str!("act.rs");
    in_order(
        rust_fn(src, "countersign_waiting_moves_impl"),
        &["is_mock()", "ticked_ids(", "countersign_set("],
    );
    in_order(
        rust_fn(src, "countersign_waiting_move_impl"),
        &[
            "is_mock()",
            "drawn_detail(",
            "verdict.map_err(",
            "countersign_set(",
        ],
    );
    in_order(
        rust_fn(src, "countersign_set"),
        &[
            "drawn_group(",
            "judged(",
            "signer_for_act(",
            "follow_up_set(",
            "chart_now(",
            "drop(db)",
            "check_after(",
            "countersigned(",
        ],
    );
    in_order(
        rust_fn(src, "judged"),
        &["entries.len()", ".verdict", "shown(", ".care"],
    );
}
