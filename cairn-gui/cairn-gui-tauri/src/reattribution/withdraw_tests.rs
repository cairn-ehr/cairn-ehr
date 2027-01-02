//! Tests for `withdraw.rs` with no database: the fixed sentences, every outcome's words for a
//! waiting move and an uncounted arrival of every kind, the screen rules against
//! `AppState::mock`, and the order of steps, read from the source (`source_guard`). The walks on a
//! real node are `withdraw_db_tests.rs`.
use super::*;
use crate::funnel::view::Recorded;
use crate::source_guard::{position, rust_fn};

/// Every kind, with the words its sentence starts with.
const KINDS: [(StatementKind, &str); 6] = [
    (StatementKind::Note, "A note"),
    (StatementKind::AllergyLine, "An allergy line"),
    (
        StatementKind::AllergyNone,
        "A \"none known\" allergy statement",
    ),
    (StatementKind::MedicationLine, "A medication line"),
    (StatementKind::DemographicEntry, "A demographic entry"),
    (StatementKind::Record, "A record"),
];

#[test]
fn the_refusals_are_fixed() {
    assert_eq!(
        NOT_WAITING,
        "That move is not waiting on this chart now. The list has been read again."
    );
    assert_eq!(
        DOSE_SINCE,
        "A dose was recorded on this chart since. Withdrawing would leave it behind. Ask whoever \
         runs the node."
    );
    assert_eq!(
        ADDED_SINCE,
        "Something was added to it on this chart since. Withdrawing would leave it behind. Ask \
         whoever runs the node."
    );
    assert_eq!(
        BEING_ADDED_TO,
        "Someone is still writing an addition to it, on this chart or one linked to it. Withdrawing would leave that \
         behind. Ask them to discard it: once it is signed, the move cannot be withdrawn here."
    );
    assert_eq!(
        LINE_REFERS,
        "Someone is still writing a medication line that refers to it, on this chart or one linked to it. Withdrawing \
         would leave that behind. Ask them to remove it: once it is signed, the move cannot be \
         withdrawn here."
    );
    assert_eq!(
        CANNOT_TELL,
        "Whether anything was added to it since cannot be read here, so the move was not \
         withdrawn. Ask whoever runs the node."
    );
}

/// A waiting move's statement never left; an uncounted arrival's went back.
#[test]
fn the_outcome_says_where_the_statement_is_now() {
    for (kind, words) in KINDS {
        for (uncounted, now) in [
            (false, "stays on this chart."),
            (true, "has gone back to the other chart."),
        ] {
            let done = outcome(Ok(Uuid::from_u128(9)), Found { kind, uncounted }).unwrap();
            assert_eq!(done.text, format!("The move was withdrawn. {words} {now}"));
            assert_eq!(done.behind_the_record, None);
        }
    }
}

/// #814: the commit got no ordinary answer, so the withdraw may have landed. Never "not
/// withdrawn"; and an uncounted arrival is never said to wait. Any other failure filed nothing.
#[test]
fn a_lost_commit_is_not_known_and_a_refusal_is_led_by_not_withdrawn() {
    let event = Uuid::from_u128(9);
    for (uncounted, after) in [(false, "it still waits"), (true, "the entry is still here")] {
        let found = Found {
            kind: StatementKind::AllergyLine,
            uncounted,
        };
        let lost = cairn_node::db_diagnosis::commit_outcome_unknown(
            event,
            anyhow::anyhow!("connection closed"),
        );
        let unknown = outcome(Err(lost), found).unwrap();
        assert_eq!(
            unknown.text,
            format!(
                "Whether the move was withdrawn is NOT known: no ordinary answer came back while \
                 saving it (event {event}: connection closed). The chart shows whether {after}."
            )
        );
        assert_eq!(unknown.behind_the_record, Some(Recorded::Unknown));
        let unread = read_failed(NOT_WITHDRAWN, anyhow::anyhow!("connection reset"));
        assert_eq!(unread.text, "Not withdrawn: connection reset");
        let floor = anyhow::anyhow!("reattribution withdraw: the floor's sentence");
        assert_eq!(
            outcome(Err(floor), found).unwrap_err().text,
            "Not withdrawn: reattribution withdraw: the floor's sentence"
        );
    }
}

/// Bound to the chart on screen; fixture mode files nothing.
#[tokio::test]
async fn it_is_bound_to_the_chart_on_screen() {
    let state = AppState::mock(Some(Uuid::from_u128(1)));
    let [on_screen, other, a_move] = [1, 2, 3].map(|n| Uuid::from_u128(n).to_string());
    let elsewhere = withdraw_impl(&state, &other, &a_move, None)
        .await
        .unwrap_err();
    assert!(!elsewhere.text.contains("fixture"), "{}", elsewhere.text);
    let fixture = withdraw_impl(&state, &on_screen, &a_move, None)
        .await
        .unwrap_err();
    assert!(fixture.text.starts_with("fixture mode"), "{}", fixture.text);
}

/// Every verdict before the key: a passphrase that withdraws nothing is a step paper never has.
#[test]
fn the_order_of_steps() {
    let body = rust_fn(include_str!("withdraw.rs"), "withdraw_impl");
    let steps = [
        "displayed_patient(",
        "is_mock()",
        "parse::<Uuid>()",
        "withdrawable(",
        "signer_for_act(",
        "withdraw_move(",
    ];
    for pair in steps.windows(2) {
        assert!(
            position(body, pair[0]) < position(body, pair[1]),
            "`{}` must come before `{}`",
            pair[0],
            pair[1]
        );
    }
}

/// What the checks find is said for this chart in the sentences above (`decline_tests.rs` has the
/// front door's words for the same findings).
#[test]
fn each_finding_is_said_for_this_chart() {
    for (why, sentence) in [
        (Since::Dose, DOSE_SINCE),
        (Since::Added, ADDED_SINCE),
        (Since::BeingAddedTo, BEING_ADDED_TO),
        (Since::LineRefers, LINE_REFERS),
        (Since::CannotTell, CANNOT_TELL),
    ] {
        assert_eq!(why.on_this_chart(), sentence);
    }
}
