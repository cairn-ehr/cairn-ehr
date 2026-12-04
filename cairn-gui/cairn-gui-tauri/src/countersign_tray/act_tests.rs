//! Tests for `act.rs` with no database: each outcome's sentence (an unknown commit is never "not
//! countersigned"; a refusal is the floor's words with nothing prefixed), fixture mode, and the
//! order of steps, read from the source (`source_guard`) as 5a pins `move_note`'s. The walks on
//! a real node are `act_db_tests.rs`.
use super::*;
use crate::funnel::view::{Recorded, Retry};
use crate::source_guard::{position, rust_fn};

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

/// A commit that got no ordinary answer, as `cairn-node` marks it (#814).
fn lost() -> anyhow::Error {
    cairn_node::db_diagnosis::commit_outcome_unknown(id(9), anyhow::anyhow!("connection closed"))
}

#[test]
fn the_sentences_are_fixed() {
    assert_eq!(
        COUNTERSIGNED,
        "Countersigned. It now reads on the \"To\" chart."
    );
    assert_eq!(
        COUNTERSIGNED_WAITS,
        "Countersigned, but it has not moved on this node:"
    );
    assert_eq!(
        DECLINED,
        "Declined. The move was withdrawn; it stays on the \"From\" chart."
    );
    assert_eq!(
        NOT_KNOWN_CS,
        "Whether this was countersigned is NOT known: the node did not answer. The list has been read again."
    );
    assert_eq!(
        NOT_KNOWN_DECLINE,
        "Whether this was declined is NOT known: the node did not answer. The list has been read again."
    );
}

/// The statement reads on the move's `to` chart: countersigned, and it moved.
#[test]
fn a_countersign_that_moved_the_statement() {
    let report = countersign_outcome(Ok(id(9)), id(2), Ok(Some(id(2)))).unwrap();
    assert_eq!(report.text, COUNTERSIGNED);
    assert!(report.reasons.is_empty());
}

/// Recorded, but the statement does not read on `to` here (still on `from`, or not held): it
/// has not moved, whatever the countersign did. Where it reads could not be asked: that is said.
#[test]
fn a_countersign_that_did_not_move_the_statement() {
    for now in [Some(id(1)), None] {
        let report = countersign_outcome(Ok(id(9)), id(2), Ok(now)).unwrap();
        assert_eq!(report.text, COUNTERSIGNED_WAITS);
        assert!(report.reasons.is_empty(), "{:?}", report.reasons);
    }
    let unread = anyhow::anyhow!("reading where it reads: connection reset");
    let report = countersign_outcome(Ok(id(9)), id(2), Err(unread)).unwrap();
    assert_eq!(report.text, COUNTERSIGNED_WAITS);
    assert_eq!(report.reasons, ["reading where it reads: connection reset"]);
}

/// Review Focus 5 (#814): the commit may have landed, so it is NOT known, never "not
/// countersigned" or "not declined", and nothing else is claimed.
#[test]
fn a_lost_commit_is_not_known() {
    let report = countersign_outcome(Err(lost()), id(2), Ok(None)).unwrap();
    assert_eq!(report.text, NOT_KNOWN_CS);
    assert!(report.reasons.is_empty());
    let report = decline_outcome(Err(lost())).unwrap();
    assert_eq!(report.text, NOT_KNOWN_DECLINE);
    assert!(!report.text.contains("not declined"));
}

/// A refusal is the floor's own sentence, nothing prefixed, with the retry its class earns (a
/// refusal may not be pressed again).
#[test]
fn a_refusal_is_the_floors_words_alone() {
    let floor = anyhow::anyhow!("reattribution countersign: the floor's sentence");
    let refusal = countersign_outcome(Err(floor), id(2), Ok(None)).unwrap_err();
    assert_eq!(
        refusal.text,
        "reattribution countersign: the floor's sentence"
    );
    let floor = anyhow::anyhow!("reattribution withdraw: the floor's sentence");
    let refusal = decline_outcome(Err(floor)).unwrap_err();
    assert_eq!(refusal.text, "reattribution withdraw: the floor's sentence");
    assert_ne!(refusal.retry, Retry::AfterReread(Recorded::Unknown));
}

#[test]
fn a_recorded_decline() {
    let report = decline_outcome(Ok(id(9))).unwrap();
    assert_eq!(report.text, DECLINED);
    assert!(report.reasons.is_empty());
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

/// The order is the safety content: the waiting check and the drawn verdict (one snapshot)
/// before the key, so a stale or grown statement is refused without a passphrase, and nothing is
/// signed that the tray could not draw. A behavioural test sees one refusal at a time.
#[test]
fn the_order_of_steps() {
    let src = include_str!("act.rs");
    let countersign = rust_fn(src, "countersign_waiting_move_impl");
    in_order(
        countersign,
        &[
            "is_mock()",
            "drawn_detail(",
            "verdict.map_err(",
            "signer_for_act(",
            "countersign_move(",
            "chart_now(",
            "countersign_outcome(",
        ],
    );
    let decline = rust_fn(src, "decline_waiting_move_impl");
    in_order(
        decline,
        &[
            "is_mock()",
            "drawn_detail(",
            "signer_for_act(",
            "withdraw_move(",
            "decline_outcome(",
        ],
    );
    // Decline never asks the drawn verdict: what the tray cannot draw may still be declined.
    assert!(!decline.contains("verdict.map_err("), "{decline}");
}
