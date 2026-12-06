//! Reattribution slice 5b-2, Task 6 (#1305): the webview draws the new move marks
//! (`notes_move.js`): three on a note (`move_declined`, `move_returned`, `moved_here_uncounted`)
//! and one list beside the notes (`pane.moves.exceptions`, container `note-move-exceptions`).
//!
//! Source-text pins, as `notes_move_webview_tests.rs` (which is at its 500-line cap). Nothing here
//! is an act: no mark draws a button. The behaviour was walked headlessly with a stub `invoke`:
//! see the slice's PR.
use crate::commands::tests::fields_read_in;
use crate::reattribution::exception_view::{ExceptionLineView, ExceptionOnNoteView};
use crate::source_guard::js_fn;

const MOVE_JS: &str = include_str!("../src-ui/notes_move.js");
const INDEX_HTML: &str = include_str!("../src-ui/index.html");

/// The three note-level marks and the list are each read from the Rust view, inside the function
/// that draws them, and that function is called: a pin on the whole file would pass with the
/// call deleted.
#[test]
fn every_new_mark_is_read() {
    let controls = js_fn(MOVE_JS, "moveControls");
    assert!(
        controls.contains("noteMoveMarks(compound)"),
        "the note's controls draw its marks"
    );
    let on_note = js_fn(MOVE_JS, "noteMoveMarks");
    for field in [
        "compound.move_declined",
        "compound.move_returned",
        "compound.moved_here_uncounted",
        "whyLine(mark.reason)",
    ] {
        assert!(on_note.contains(field), "noteMoveMarks reads {field}");
    }
    assert!(
        js_fn(MOVE_JS, "renderMoveMarks").contains("pane.moves.exceptions"),
        "renderMoveMarks draws the list"
    );
}

/// A peer's reason is only ever set through `whyLine` (textContent, own element), never joined
/// into a string; the new drawing code builds no template string at all.
#[test]
fn a_reason_is_set_as_text_in_an_element_of_its_own() {
    for name in ["noteMoveMarks", "exceptionItem"] {
        let body = js_fn(MOVE_JS, name);
        assert!(!body.contains('`'), "{name} builds no template string");
        assert!(!body.contains("innerHTML"), "{name} parses no markup");
    }
    let item = js_fn(MOVE_JS, "exceptionItem");
    assert!(
        item.contains("whyLine(line.reason)"),
        "the reason goes through whyLine"
    );
    assert!(
        item.contains("moveIdLine(line.move_id)"),
        "the id goes through moveIdLine"
    );
    assert!(!item.contains("+ line.reason") && !item.contains("line.reason +"));
}

/// Absent parts are not drawn: a taken-back line has neither a reason nor a move id.
#[test]
fn an_absent_reason_or_id_draws_nothing() {
    let item = js_fn(MOVE_JS, "exceptionItem");
    assert!(item.contains("line.reason !== null"));
    assert!(item.contains("line.move_id !== null"));
}

/// The list sits beside the slips, is drawn from the pane, and goes with the chart.
#[test]
fn the_list_is_drawn_and_cleared() {
    assert!(INDEX_HTML.contains("id=\"note-move-exceptions\""));
    assert!(js_fn(MOVE_JS, "renderMoveMarks").contains("note-move-exceptions"));
    assert!(js_fn(MOVE_JS, "clearMoveMarks").contains("note-move-exceptions"));
}

/// Nothing here is an act: the on-note marks and the list draw no button.
#[test]
fn no_new_mark_draws_a_button() {
    for name in ["noteMoveMarks", "exceptionItem"] {
        assert!(
            !js_fn(MOVE_JS, name).contains("button"),
            "{name} draws no button"
        );
    }
}

/// The webview reads no field of the two new views that Rust does not send. The guard in
/// `notes_move_webview_tests.rs` checks `mark` against `MovedHereView` and has no `line`
/// binding, so a field renamed here alone would pass it: `mark.words` would draw an empty
/// paragraph, and a renamed `reason` or `move_id` would pass `!== null` as `undefined` and draw
/// a stray "Why:" or "Move:".
#[test]
fn the_webview_reads_no_field_the_new_views_do_not_send() {
    let line = serde_json::to_value(ExceptionLineView {
        words: "w".into(),
        reason: None,
        move_id: None,
    })
    .unwrap();
    let mark = serde_json::to_value(ExceptionOnNoteView {
        words: "w".into(),
        reason: "r".into(),
    })
    .unwrap();
    for (binding, function, sent) in [
        ("line", "exceptionItem", &line),
        ("mark", "noteMoveMarks", &mark),
    ] {
        let available = sent.as_object().expect("an object");
        let read = fields_read_in(js_fn(MOVE_JS, function), binding);
        assert!(!read.is_empty(), "{function} reads `{binding}`");
        for field in read {
            assert!(
                available.contains_key(&field),
                "{function} reads `{binding}.{field}`, not sent"
            );
        }
    }
}
