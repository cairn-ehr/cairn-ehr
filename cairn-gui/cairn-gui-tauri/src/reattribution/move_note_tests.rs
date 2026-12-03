//! Tests for `move_note.rs` with no database: the fixed sentences, the checks said before the
//! key (Review Focus 3), every outcome's words (Review Focus 5: an unknown commit is never "not
//! moved"), the screen rules against `AppState::mock`, and the order of steps, which no
//! behavioural test can see whole, read from the source (`source_guard`). The walks on a real
//! node are `move_note_db_tests.rs`.
use super::*;
use crate::funnel::view::Retry;
use crate::source_guard::{position, rust_fn};
use cairn_node::reattribution::Moved;

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

#[test]
fn the_sentences_are_fixed() {
    assert_eq!(
        NOT_SHOWN,
        "That chart was not in a list on screen. Pick it again."
    );
    assert_eq!(OWN_CHART, "That is this patient's own chart.");
    assert_eq!(NO_REASON, "Say why it is being moved.");
    assert_eq!(
        NOT_HERE,
        "This note is not on this chart now. The list has been read again."
    );
    assert_eq!(MOVED, "Moved.");
    assert_eq!(
        WAITS,
        "Not moved yet: it needs a second person's signature."
    );
    assert_eq!(
        WITHDRAWN,
        "The move was withdrawn. The note stays on this chart."
    );
    assert_eq!(
        NOT_WAITING,
        "That move is not waiting on this chart now. The list has been read again."
    );
    assert_eq!(
        NOT_REGISTERED,
        "That chart is not registered on this node, so nothing can be moved to it here."
    );
    assert_eq!(
        CANNOT_MOVE,
        "This note cannot be moved: part of it cannot be read on this node yet."
    );
}

/// Review Focus 3: a reason emptied, or only spaces, is refused before anything else is asked
/// (the DB walk shows it comes before the key). An unreadable destination cannot have been in a
/// list on screen.
#[test]
fn the_request_is_read_before_the_key() {
    let note = id(1).to_string();
    let to = id(2).to_string();
    for blank in ["", "   ", "\n\t "] {
        let refusal = move_request(&note, &to, blank).unwrap_err();
        assert_eq!(refusal.text, NO_REASON);
        assert_eq!(refusal.retry, Retry::Never);
    }
    assert_eq!(
        move_request("x", &to, "r").unwrap_err().text,
        "not a note id"
    );
    assert_eq!(move_request(&note, "x", "r").unwrap_err().text, NOT_SHOWN);
    assert_eq!(
        move_request(&note, &to, "Filed in the wrong chart").unwrap(),
        (id(1), id(2))
    );
}

fn moved(needs: u8, reasons: &[&str]) -> Moved {
    Moved {
        event_id: id(9),
        from: id(1),
        event_type: "clinical.note.asserted".into(),
        events: vec![id(3)],
        needs,
        reasons: reasons.iter().map(|r| r.to_string()).collect(),
    }
}

#[test]
fn a_move_that_takes_effect_and_one_that_waits() {
    let done = move_outcome(Ok(moved(0, &[]))).unwrap();
    assert_eq!(done.text, "Moved.");
    assert!(!done.waits);
    assert!(done.reasons.is_empty() && done.behind_the_record.is_none());

    let why = "a dispute is open on one of the charts";
    let waits = move_outcome(Ok(moved(1, &[why]))).unwrap();
    assert_eq!(
        waits.text,
        "Not moved yet: it needs a second person's signature."
    );
    assert!(waits.waits);
    assert_eq!(waits.reasons, [why]);
    // The report names no chart: neither the one it left nor the one it goes to.
    let json = serde_json::to_string(&waits).unwrap();
    assert!(!json.contains(&id(1).to_string()), "{json}");
}

/// Review Focus 5 (#814): the commit got no ordinary answer, so the move may have landed. Never
/// "not moved"; the pane is behind the record, so the window re-reads.
#[test]
fn a_lost_commit_is_not_known() {
    let lost = cairn_node::db_diagnosis::commit_outcome_unknown(
        id(9),
        anyhow::anyhow!("connection closed"),
    );
    let report = move_outcome(Err(lost)).unwrap();
    assert_eq!(
        report.text,
        format!(
            "Whether this note was moved is NOT known: no ordinary answer came back while saving \
             it (event {}: connection closed). The chart shows whether it moved.",
            id(9)
        )
    );
    assert_eq!(report.behind_the_record, Some(Recorded::Unknown));
    assert!(!report.waits);
    assert!(!report.text.contains("Not moved"), "{}", report.text);
}

/// A refusal reaches the clinician in the floor's own words, led by what it means for the move.
#[test]
fn a_refusal_is_led_by_not_moved() {
    let floor = anyhow::anyhow!("reattribution: the floor's sentence");
    let refusal = move_outcome(Err(floor)).unwrap_err();
    assert_eq!(
        refusal.text,
        "Not moved: reattribution: the floor's sentence"
    );
}

#[test]
fn a_withdraw_and_its_failures() {
    assert_eq!(
        withdraw_outcome(Ok(id(9))).unwrap().text,
        "The move was withdrawn. The note stays on this chart."
    );
    let lost = cairn_node::db_diagnosis::commit_outcome_unknown(
        id(9),
        anyhow::anyhow!("connection closed"),
    );
    let unknown = withdraw_outcome(Err(lost)).unwrap();
    assert_eq!(
        unknown.text,
        format!(
            "Whether the move was withdrawn is NOT known: no ordinary answer came back while \
             saving it (event {}: connection closed). The chart shows whether it still waits.",
            id(9)
        )
    );
    assert_eq!(unknown.behind_the_record, Some(Recorded::Unknown));
    let floor = anyhow::anyhow!("reattribution withdraw: the floor's sentence");
    assert_eq!(
        withdraw_outcome(Err(floor)).unwrap_err().text,
        "Not withdrawn: reattribution withdraw: the floor's sentence"
    );
}

/// A move and a withdraw act only on the chart on screen, and fixture mode files nothing.
#[tokio::test]
async fn both_are_bound_to_the_chart_on_screen() {
    let state = AppState::mock(Some(id(1)));
    let (on_screen, other) = (id(1).to_string(), id(2).to_string());
    let note = id(3).to_string();
    let reason = "Filed in the wrong chart";
    let elsewhere = move_note_impl(&state, &other, &note, &other, reason, None)
        .await
        .unwrap_err();
    assert_eq!(elsewhere.retry, Retry::Never);
    assert!(
        !elsewhere.text.contains("fixture"),
        "the chart is checked first: {}",
        elsewhere.text
    );
    let fixture = move_note_impl(&state, &on_screen, &note, &other, reason, None)
        .await
        .unwrap_err();
    assert_eq!(
        fixture.text,
        "fixture mode: this window is showing mock data and cannot write"
    );
    let elsewhere = withdraw_note_move_impl(&state, &other, &note, None)
        .await
        .unwrap_err();
    assert!(!elsewhere.text.contains("fixture"), "{}", elsewhere.text);
    let fixture = withdraw_note_move_impl(&state, &on_screen, &note, None)
        .await
        .unwrap_err();
    assert!(fixture.text.starts_with("fixture mode"), "{}", fixture.text);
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

/// The order is the safety content: every verdict on the gesture before the key (a passphrase
/// that moves nothing is a step paper never has), and the on-this-chart read before the key too,
/// so the floor's refusal naming another chart's id is never what the clinician reads for the
/// common case. A behavioural test sees one refusal at a time, never the whole order.
#[test]
fn the_order_of_steps() {
    let src = include_str!("move_note.rs");
    in_order(
        rust_fn(src, "move_note_impl"),
        &[
            "displayed_patient(",
            "is_mock()",
            "move_request(",
            "state.shown",
            "chart_set_of(",
            "on_this_chart(",
            "signer_for_act(",
            "move_statement(",
        ],
    );
    in_order(
        rust_fn(src, "withdraw_note_move_impl"),
        &[
            "displayed_patient(",
            "is_mock()",
            "parse::<Uuid>()",
            "waiting_here(",
            "signer_for_act(",
            "withdraw_move(",
        ],
    );
}

/// The marks are read in the notes' own snapshot, after the notes: a note and its "moved here"
/// mark must not come from two moments (a move landing between two reads would show a note with
/// no mark, or a mark on a note not shown).
#[test]
fn the_marks_are_read_in_the_notes_snapshot() {
    let body = rust_fn(include_str!("../notes.rs"), "note_list_impl");
    in_order(
        body,
        &[
            "in_snapshot(",
            "list_patient_notes(",
            "reattribution_marks::marks(",
            "Ok((list, marks",
        ],
    );
}

/// A pre-check read that failed says nothing was filed, keeping its own cause and retry.
#[test]
fn a_failed_read_says_nothing_was_filed() {
    let moved = read_failed(NOT_MOVED, anyhow::anyhow!("connection reset"));
    assert_eq!(moved.text, "Not moved: connection reset");
    assert_eq!(moved.retry, Retry::Now);
    let withdrawn = read_failed(NOT_WITHDRAWN, anyhow::anyhow!("connection reset"));
    assert_eq!(withdrawn.text, "Not withdrawn: connection reset");
}
