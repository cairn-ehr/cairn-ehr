//! Reattribution slice 5a, Task 6 (#1219): the webview's "Move to the correct patient" row,
//! "Withdraw the move", and the marks a move leaves on both charts (`notes_move.js`).
//!
//! The window's scripts have no test rig (no npm or bundler, by design), so, like
//! `notes_discard_webview_tests.rs`, each guard reads the script's source
//! (`crate::source_guard`) and pins the ORDER or the CHOICE a property is. The behaviour was
//! walked headlessly (a stub `invoke` in a browser) when it was written: see the slice's PR.
use crate::source_guard::{js_fn, position};

const MOVE_JS: &str = include_str!("../src-ui/notes_move.js");
const COMPOUND_JS: &str = include_str!("../src-ui/notes_compound.js");
const NOTES_JS: &str = include_str!("../src-ui/notes.js");
const INDEX_HTML: &str = include_str!("../src-ui/index.html");

/// The sentences this script words itself, copied verbatim from the slice's design. Every other
/// word on the row and the marks is Rust's.
const FIXED: &[&str] = &[
    "Move to the correct patient",
    "Withdraw the move",
    "Filed in the wrong chart",
    "Everyone who can read the other chart will be able to read this note.",
    "This reason is shown on both charts. Do not name the patient.",
    "Another patient:",
    "\"Why: \"",
    "\"To:\"",
    "\"Open \" + ",
];

#[test]
fn the_window_s_own_sentences_are_fixed() {
    for sentence in FIXED {
        assert!(MOVE_JS.contains(sentence), "notes_move.js says {sentence}");
    }
}

/// A peer's text (the mover's reason, the floor's reasons, a person's name) is only ever set as
/// text: no script here parses markup.
#[test]
fn nothing_is_drawn_as_markup() {
    for markup in [
        "innerHTML",
        "outerHTML",
        "insertAdjacentHTML",
        "document.write",
    ] {
        assert!(!MOVE_JS.contains(markup), "notes_move.js uses {markup}");
    }
}

/// Principle 3: a confirmation dialog is not a safety mechanism. The safety is that no
/// destination is preselected and Move does nothing until one is.
#[test]
fn the_move_never_asks_to_confirm() {
    for dialog in ["confirm(", "alert(", "prompt(", "<dialog"] {
        assert!(!MOVE_JS.contains(dialog), "notes_move.js uses {dialog}");
    }
}

/// No radio is ever created checked, so no chart is chosen for the clinician: a preselected
/// destination would make a single press of Move file a note in a chart nobody picked.
#[test]
fn no_destination_is_preselected() {
    for preselect in [
        ".checked = true",
        "checked: \"",
        "\"checked\"",
        "defaultChecked",
    ] {
        assert!(
            !MOVE_JS.contains(preselect),
            "notes_move.js uses {preselect}"
        );
    }
    let radio = js_fn(MOVE_JS, "destinationRadio");
    assert!(radio.contains("type: \"radio\""), "{radio}");
}

/// Move does nothing until a destination is checked, and nothing while another act holds the
/// strip's credential: both tests come before the move is sent.
#[test]
fn move_does_nothing_until_a_destination_is_checked() {
    let press = js_fn(MOVE_JS, "pressMove");
    let sent = position(press, "sendMove(");
    let picked = position(
        press,
        "const picked = row.querySelector(\"input[type=radio]:checked\");",
    );
    let gate = position(
        press,
        "if (picked === null || noteDraft !== null || signInFlight()) return;",
    );
    assert!(picked < gate && gate < sent, "{press}");
    assert!(
        press.contains("to: picked.value,"),
        "the destination sent is the one checked: {press}"
    );
}

/// The strip's credential goes with each act and is cleared on both paths out (a typed
/// passphrase never stays on screen for the next person).
#[test]
fn the_strip_is_cleared_on_both_paths() {
    for (name, call) in [
        ("pressMove", "sendMove("),
        ("withdrawMove", "sendWithdraw("),
    ] {
        let body = js_fn(MOVE_JS, name);
        assert!(body.contains("credential: signerCredential(),"), "{body}");
        let sent = position(body, call);
        let caught = position(body, "} catch (failure) {");
        let signed = position(body, "clearSigner(true);");
        assert!(sent < signed && signed < caught, "{body}");
        assert!(body[caught..].contains("clearSigner();"), "{body}");
    }
}

/// A peer's text is never joined into a window sentence: the mover's reason (and each of the
/// floor's reasons) goes into an element of its own, as text, after a label the window wrote.
#[test]
fn a_reason_is_drawn_in_an_element_of_its_own() {
    let why = js_fn(MOVE_JS, "whyLine");
    let label = position(why, "cell(\"span\", \"Why: \")");
    let text = position(why, "cell(\"span\", text, { class: \"note-text\" })");
    assert!(label < text, "{why}");
    for joined in [
        "+ mark.reason",
        "+ slip.reason",
        "+ waiting.reason",
        "+ reason",
        "reason +",
        "+ report.reasons",
        "reasons.join",
    ] {
        assert!(!MOVE_JS.contains(joined), "notes_move.js joins {joined}");
    }
    for drawn in [
        "whyLine(slip.reason)",
        "whyLine(mark.reason)",
        "whyLine(waiting.reason)",
        "report.reasons.map(whyLine)",
    ] {
        assert!(MOVE_JS.contains(drawn), "notes_move.js draws {drawn}");
    }
}

/// Every accessible name says WHICH note: a list of notes is otherwise a list of identical
/// buttons.
#[test]
fn each_button_names_its_note() {
    for label in [
        "\"aria-label\": \"Move to the correct patient: \" + compound.when",
        "\"aria-label\": \"Withdraw the move: \" + compound.when",
    ] {
        assert!(MOVE_JS.contains(label), "notes_move.js labels {label}");
    }
}

/// `Retry::AfterReread` and an outcome NOT known: the move's and the withdraw's refusals say
/// "The list has been read again.", true only if the chart is then read again; an unknown
/// outcome is read again too, never said as "not moved".
#[test]
fn a_reread_refusal_or_an_unknown_outcome_reads_the_chart_again() {
    for name in ["pressMove", "withdrawMove"] {
        let body = js_fn(MOVE_JS, name);
        let caught = &body[position(body, "} catch (failure) {")..];
        assert!(
            caught.contains("behind = behindTheRecord(failure);"),
            "{body}"
        );
        assert!(
            body.contains("behind = report.behind_the_record;"),
            "{body}"
        );
        assert!(body.contains("await refresh(said, behind);"), "{body}");
    }
}

/// Each press runs as one act in flight on the chart on screen (`chartAct`), so a close, a
/// switch or another press waits for it, and its words land in the notes' live region.
#[test]
fn each_press_runs_as_an_act_in_flight() {
    for name in ["pressMove", "withdrawMove"] {
        let body = js_fn(MOVE_JS, name);
        assert!(body.contains("void chartAct(async () => {"), "{body}");
        assert!(body.contains("}, \"note-status\");"), "{body}");
        assert!(body.contains("noteStatus(said);"), "{body}");
    }
}

/// The "Another patient" search is the link panel's own (`link_search`, which admits its rows to
/// the list on screen the move is checked against); a result row is a person, and its value is
/// the chart opening that person would open (the first member).
#[test]
fn another_patient_is_found_by_the_link_panel_s_search() {
    let search = js_fn(MOVE_JS, "searchAnother");
    assert!(
        search.contains("invoke(\"link_search\", { form, charts: renderedCharts || [] })"),
        "{search}"
    );
    assert!(search.contains("person.members[0]"), "{search}");
}

/// Wiring: every compound note gets its controls; the pane draws the marks beside the notes.
#[test]
fn the_controls_and_the_marks_are_wired() {
    let buttons = js_fn(COMPOUND_JS, "withButtons");
    assert!(
        buttons.contains("li.append(...moveControls(compound));"),
        "{buttons}"
    );
    let render = js_fn(NOTES_JS, "renderNotes");
    assert!(
        position(render, "el(\"note-list\").replaceChildren(")
            < position(render, "renderMoveMarks(pane);"),
        "{render}"
    );
    assert!(js_fn(NOTES_JS, "clearNotes").contains("clearMoveMarks();"));
    let script = position(INDEX_HTML, "<script src=\"notes_move.js\"></script>");
    assert!(position(INDEX_HTML, "<script src=\"notes_compound.js\"></script>") < script);
    for region in [
        "<ul id=\"note-slips\" aria-label=\"Moved to another patient's chart\"></ul>",
        "<div id=\"note-arriving\"></div>",
        "<div id=\"note-move-outcome\" hidden></div>",
    ] {
        assert!(INDEX_HTML.contains(region), "index.html has {region}");
    }
}

/// The drift guard (`commands::tests::fields_read_in`): every field notes_move.js reads off a
/// compound, a mark, a slip or a report is one the Rust views send. A renamed `can_move` would
/// otherwise read `undefined`, and no note could ever be moved.
#[test]
fn notes_move_js_reads_no_field_the_backend_does_not_send() {
    use crate::commands::tests::fields_read_in;
    use crate::notes::compound::CompoundView;
    use crate::reattribution::marks_view::{MovedHereView, SlipView, WaitingView};
    use crate::reattribution::move_note::MoveReport;
    let compound = serde_json::to_value(CompoundView {
        moved_here: Some(MovedHereView {
            words: "w".into(),
            reason: "r".into(),
        }),
        move_waiting: Some(WaitingView {
            words: "w".into(),
            reason: "r".into(),
            move_id: "m".into(),
        }),
        ..Default::default()
    })
    .unwrap();
    let slip = serde_json::to_value(SlipView {
        words: "w".into(),
        reason: "r".into(),
        move_id: "m".into(),
    })
    .unwrap();
    let report = serde_json::to_value(MoveReport {
        text: "t".into(),
        waits: false,
        reasons: vec![],
        behind_the_record: None,
    })
    .unwrap();
    for (binding, sent) in [
        ("compound", &compound),
        ("mark", &compound["moved_here"]),
        ("waiting", &compound["move_waiting"]),
        ("slip", &slip),
        ("report", &report),
    ] {
        let available = sent.as_object().expect("an object");
        let read = fields_read_in(MOVE_JS, binding);
        assert!(!read.is_empty(), "notes_move.js reads `{binding}`");
        for field in read {
            assert!(
                available.contains_key(&field),
                "notes_move.js reads `{binding}.{field}`, not sent"
            );
        }
    }
}
