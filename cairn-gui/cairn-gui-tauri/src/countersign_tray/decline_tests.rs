//! The front door's words for why a move already in effect cannot be declined (design "A move
//! already in effect", its table), and the order of steps of both declines, read from the source.
//! The walks on a real node are `decline_db_tests.rs`.
use super::*;
use crate::source_guard::{position, rust_fn};

#[test]
fn the_five_front_door_sentences() {
    for (why, sentence) in [
        (
            Since::Dose,
            "A dose was recorded on the \"To\" chart since. Declining would leave it behind. Ask \
             whoever runs the node.",
        ),
        (
            Since::Added,
            "Something was added to it on the \"To\" chart since. Declining would leave it behind. \
             Ask whoever runs the node.",
        ),
        (
            Since::BeingAddedTo,
            "Someone is still writing an addition to it, on the \"To\" chart or one linked to it. \
             Declining would leave that behind. Ask them to discard it: once it is signed, the move \
             cannot be declined here.",
        ),
        (
            Since::LineRefers,
            "Someone is still writing a medication line that refers to it, on the \"To\" chart or \
             one linked to it. Declining would leave that behind. Ask them to remove it: once it is \
             signed, the move cannot be declined here.",
        ),
        (
            Since::CannotTell,
            "Whether anything was added to it since cannot be read here, so the move was not \
             declined. Ask whoever runs the node.",
        ),
    ] {
        assert_eq!(front_door_words(why), sentence);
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

/// Every verdict before the key; a move that only waits is asked nothing about To (the two checks
/// sit under `in_effect`); and neither decline ever reads words or panes.
#[test]
fn the_order_of_steps() {
    let src = include_str!("decline.rs");
    in_order(
        rust_fn(src, "decline_waiting_moves_impl"),
        &[
            "is_mock()",
            "ticked_ids(",
            "may_decline_set(",
            "signer_for_act(",
            "follow_up_set(",
            "declined(",
        ],
    );
    in_order(
        rust_fn(src, "may_decline_set"),
        &["pending(", "same_group(", "in_effect("],
    );
    in_order(
        rust_fn(src, "decline_waiting_move_impl"),
        &[
            "is_mock()",
            "may_decline_one(",
            "signer_for_act(",
            "withdraw_move(",
            "decline_outcome(",
        ],
    );
    in_order(
        rust_fn(src, "may_decline_one"),
        &["pending(", "in_effect(", "grown(", "being_written("],
    );
    for pane_read in ["drawn_group(", "drawn_detail("] {
        assert!(!src.contains(pane_read), "Decline never calls {pane_read}");
    }
}
