//! Tests for `move_entries.rs` with no database: the fixed sentences, the checks said before the
//! key (Review Focus 3), every outcome's words (Review Focus 5: an unknown commit is never "not
//! moved"), the screen rules against `AppState::mock`, and the order of steps, which no
//! behavioural test can see whole, read from the source (`source_guard`). The walks on a real
//! node are `move_entries_db_tests.rs`.
use super::*;
use crate::funnel::view::Retry;
use crate::source_guard::{position, rust_fn};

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
        CHANGED,
        "Not moved: this entry has changed, or is not on this chart now. The sheet has been read \
         again."
    );
    assert_eq!(NOTHING_TICKED, "Tick what is to be moved.");
    assert_eq!(
        NOT_REGISTERED,
        "That chart is not registered on this node, so nothing can be moved to it here."
    );
}

fn entry(events: &[u128], dose: Option<&str>) -> EntryArg {
    EntryArg {
        events: events.iter().map(|n| id(*n).to_string()).collect(),
        dose_received_by: dose.map(str::to_string),
    }
}

/// Review Focus 3: a reason emptied, or only spaces, is refused before anything else is asked
/// (the DB walk shows it comes before the key). An unreadable destination cannot have been in a
/// list on screen; an id or an answer that cannot be read is not the sheet's.
#[test]
fn the_request_is_read_before_the_key() {
    let to = id(2).to_string();
    let two = [entry(&[1, 3], None), entry(&[4], Some("source"))];
    let text = |entries: &[EntryArg], to: &str, reason: &str| {
        let refusal = move_request(entries, to, reason).unwrap_err();
        assert_eq!(refusal.retry, Retry::Never);
        refusal.text
    };
    for blank in ["", "   ", "\n\t "] {
        assert_eq!(text(&two, &to, blank), NO_REASON);
    }
    assert_eq!(text(&[], &to, "r"), NOTHING_TICKED);
    assert_eq!(text(&two, "x", "r"), NOT_SHOWN);
    let bad = EntryArg {
        events: vec!["x".into()],
        dose_received_by: None,
    };
    assert_eq!(text(&[bad], &to, "r"), "not an entry of the sheet");
    let unheard = [entry(&[1], Some("nobody"))];
    assert_eq!(text(&unheard, &to, "r"), "not an entry of the sheet");

    let (set, dest) = move_request(&two, &to, "Filed in the wrong chart").unwrap();
    assert_eq!(dest, id(2));
    assert_eq!(set[0].events, [id(1), id(3)]);
    assert_eq!(set[0].dose_received_by, None);
    assert_eq!(set[1].dose_received_by, Some(DoseReceivedBy::Source));
}

fn moved(needs: u8, reasons: &[&str]) -> SetMoved {
    SetMoved {
        move_id: id(9),
        needs,
        reasons: reasons.iter().map(|r| r.to_string()).collect(),
    }
}

#[test]
fn what_moved_and_what_waits_is_counted() {
    for (moved, waits, words) in [
        (1, 0, "Moved 1 entry."),
        (3, 0, "Moved 3 entries."),
        (
            2,
            1,
            "Moved 2 entries. 1 waits for a second person's signature:",
        ),
        (
            1,
            2,
            "Moved 1 entry. 2 wait for a second person's signature:",
        ),
        (
            0,
            1,
            "Not moved yet: 1 entry waits for a second person's signature:",
        ),
        (
            0,
            2,
            "Not moved yet: 2 entries wait for a second person's signature:",
        ),
    ] {
        assert_eq!(moved_words(moved, waits), words);
    }
}

#[test]
fn an_entry_that_waits_is_named_with_why() {
    let why = "a dispute is open on one of the charts";
    let set = vec![moved(0, &[]), moved(1, &[why]), moved(0, &[])];
    let report = set_outcome(Ok(set), 3).unwrap();
    assert!(report.moved && report.behind_the_record.is_none());
    let waits = WaitView {
        entry: 1,
        reasons: vec![why.into()],
    };
    assert_eq!(report.waits, [waits]);
    let none = set_outcome(Ok(vec![moved(1, &[why])]), 1).unwrap();
    assert!(!none.moved);
}

/// Review Focus 5 (#814): the commit got no ordinary answer, so the set may have landed, whole.
/// Never "not moved"; the panes are behind the record, so the window re-reads.
#[test]
fn a_lost_commit_is_not_known() {
    let lost = || {
        let cause = anyhow::anyhow!("connection closed");
        let marked = cairn_node::db_diagnosis::commit_outcome_unknown(id(9), cause);
        Err(SetFailure::Failed(marked))
    };
    let report = set_outcome(lost(), 3).unwrap();
    assert_eq!(
        report.text,
        format!(
            "Whether these 3 entries were moved is NOT known: no ordinary answer came back while \
             saving it (event {}: connection closed). The chart shows whether the moves were \
             filed, all of them or none: each entry has then left this chart, or waits for a \
             second signature. {UNCHECKED_IF_MOVED}",
            id(9)
        )
    );
    assert_eq!(report.behind_the_record, Some(Recorded::Unknown));
    assert!(report.waits.is_empty() && !report.moved);
    let one = set_outcome(lost(), 1).unwrap().text;
    assert!(one.starts_with("Whether this entry was moved is NOT known"));
    let after = "The chart shows whether the move was filed: the entry has then left this chart, \
                 or waits for a second signature.";
    // The check of the right chart was not made, and the outcome says so.
    assert!(
        one.ends_with(&format!("{after} {UNCHECKED_IF_MOVED}")),
        "{one}"
    );
}

/// A refusal reaches the clinician in the floor's own words, led by what it means for the move,
/// and says which entry it is about.
#[test]
fn a_refusal_is_led_by_not_moved_and_names_its_entry() {
    let floor = || anyhow::anyhow!("reattribution: the floor's sentence");
    let refusal = set_outcome(Err(SetFailure::Refused(2, floor())), 3).unwrap_err();
    assert_eq!(refusal.entry, Some(2));
    assert_eq!(
        refusal.error.text,
        "Not moved: reattribution: the floor's sentence"
    );
    let refusal = set_outcome(Err(SetFailure::Failed(floor())), 3).unwrap_err();
    assert_eq!(refusal.entry, None);
    let refusal = set_outcome(Err(SetFailure::Changed(1)), 3).unwrap_err();
    assert_eq!((refusal.entry, refusal.error), (Some(1), stale(CHANGED)));
    // The webview reads a refusal as it reads any other, with the entry beside it.
    let json = serde_json::to_value(changed(1)).unwrap();
    assert_eq!(json["text"], CHANGED);
    assert_eq!(json["entry"], 1);
}

/// A move acts only on the chart on screen, and fixture mode files nothing.
#[tokio::test]
async fn it_is_bound_to_the_chart_on_screen() {
    let state = AppState::mock(Some(id(1)));
    let (on_screen, other) = (id(1).to_string(), id(2).to_string());
    let reason = "Filed in the wrong chart";
    let set = [entry(&[3], None)];
    let elsewhere = move_entries_impl(&state, &other, &other, reason, &set, None)
        .await
        .unwrap_err()
        .error;
    assert_eq!(elsewhere.retry, Retry::Never);
    assert!(
        !elsewhere.text.contains("fixture"),
        "the chart is checked first: {}",
        elsewhere.text
    );
    let fixture = move_entries_impl(&state, &on_screen, &other, reason, &set, None)
        .await
        .unwrap_err()
        .error;
    assert_eq!(
        fixture.text,
        "fixture mode: this window is showing mock data and cannot write"
    );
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
    let src = include_str!("move_entries.rs");
    in_order(
        rust_fn(src, "move_entries_impl"),
        &[
            "displayed_patient(",
            "is_mock()",
            "move_request(",
            "state.shown",
            "chart_set_of(",
            "charts_now(",
            "signer_for_act(",
            "move_set(",
            "check_after(",
        ],
    );
}

/// What moves hold is read in the notes' own snapshot, so Move is offered on a note as it was read
/// (a move landing between two reads would leave Move on a note it holds). And it is read LAST: a
/// refused statement ends the transaction, so anything read after it would fail the whole pane
/// (`exception_db_tests.rs` walks the refusal; this pins what a later edit could slip behind it).
#[test]
fn what_moves_hold_is_read_last_in_the_notes_snapshot() {
    let body = rust_fn(include_str!("../notes.rs"), "note_list_impl");
    in_order(
        body,
        &[
            "in_snapshot(",
            "list_patient_notes(",
            "SELECT now()",
            "SELECT cairn_note_staff_actor(",
            "held_events(tx, patient)",
            "Ok((list, ",
        ],
    );
    let after = &body[position(body, "held_events(tx, patient)")..];
    let after = &after["held_events(tx, patient)".len()..position(after, "Ok((list, ")];
    assert!(!after.contains("tx"), "nothing is read after it: {after}");
}

/// A pre-check read that failed says nothing was filed, keeping its own cause and retry.
#[test]
fn a_failed_read_says_nothing_was_filed() {
    let moved = read_failed(NOT_MOVED, anyhow::anyhow!("connection reset"));
    assert_eq!(moved.text, "Not moved: connection reset");
    assert_eq!(moved.retry, Retry::Now);
}
