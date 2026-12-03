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
const STYLE_CSS: &str = include_str!("../src-ui/style.css");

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

/// The script's code with every comment removed: whole comment lines (`//`, `/**`, ` * `, `*/`)
/// and a trailing `// …` after code.
fn code_of(js: &str) -> String {
    js.lines()
        .filter(|line| {
            let t = line.trim_start();
            !(t.starts_with("//") || t.starts_with("/*") || t.starts_with('*'))
        })
        .map(|line| line.split(" // ").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

/// No radio is ever created checked, so no chart is chosen for the clinician: a preselected
/// destination would make a single press of Move file a note in a chart nobody picked.
///
/// The rule, robust to every spelling (`checked: true` in a `cell` attrs object, `.checked=true`,
/// `.checked = !0`, `defaultChecked`, `setAttribute("checked"…)`): in the script's CODE, every
/// occurrence of "checked", in any case, is the selector `input[type=radio]:checked` that READS
/// the pick. Nothing else in this file may name the property at all.
#[test]
fn no_destination_is_preselected() {
    let code = code_of(MOVE_JS).to_lowercase();
    let reads = code.matches("input[type=radio]:checked").count();
    assert!(reads >= 1, "the pick is read");
    assert_eq!(
        code.matches("checked").count(),
        reads,
        "notes_move.js names `checked` other than to read the pick"
    );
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

/// A peer's reason (the mover's, the floor's) honours no line break: `"x\nA note is waiting to be
/// moved here"` would otherwise draw a second line that reads as the window's own. Note bodies keep
/// theirs (`.note-text` alone stays `pre-wrap`).
#[test]
fn a_reason_draws_no_line_of_its_own() {
    let at = position(STYLE_CSS, "\n.move-why .note-text {");
    let rule = &STYLE_CSS[at..at + STYLE_CSS[at..].find("\n}").unwrap()];
    assert!(rule.contains("\n  white-space: normal;"), "{rule}");
    let at = position(STYLE_CSS, "\n.note-text {");
    let rule = &STYLE_CSS[at..at + STYLE_CSS[at..].find("\n}").unwrap()];
    assert!(rule.contains("\n  white-space: pre-wrap;"), "{rule}");
}

/// A slip names its move (how a clerk finds it at the CLI), after the reason, as text in an
/// element of its own after a label the window wrote. It is the move's id, never a chart's or a
/// moved event's (`marks_view.rs`).
#[test]
fn a_slip_draws_its_move_id() {
    let line = js_fn(MOVE_JS, "moveIdLine");
    let label = position(line, "cell(\"span\", \"Move: \")");
    let id = position(line, "cell(\"span\", id, { class: \"move-id\" })");
    assert!(label < id, "{line}");
    let slip = js_fn(MOVE_JS, "slipItem");
    let why = position(slip, "whyLine(slip.reason)");
    let id = position(slip, "moveIdLine(slip.move_id)");
    assert!(why < id, "{slip}");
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
///
/// The move's ONE early return is a refusal that keeps the row: no report AND not behind the
/// record (neither a stale refusal nor an unknown commit). It is the only `return;` in the act,
/// and every other path reaches `showMoveOutcome` then `await refresh`. The withdraw has no
/// early return in its act at all.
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
        assert!(
            position(body, "showMoveOutcome(") < position(body, "await refresh(said, behind);"),
            "{body}"
        );
    }
    let press = js_fn(MOVE_JS, "pressMove");
    let act = &press[position(press, "void chartAct(async () => {")..];
    let kept = position(act, "if (report === null && !behind) {");
    assert_eq!(act.matches("return;").count(), 1, "{act}");
    let early = position(act, "return;");
    assert!(
        kept < early && early < position(act, "showMoveOutcome("),
        "{act}"
    );
    let withdraw = js_fn(MOVE_JS, "withdrawMove");
    let act = &withdraw[position(withdraw, "void chartAct(async () => {")..];
    assert!(!act.contains("return"), "{act}");
}

/// An outcome's sentence ("Not moved yet…", "Moved." with "Open …") is true when it is said and
/// may not stay true: a countersign elsewhere moves a waiting note. So it outlives exactly the
/// act's own re-read (the next note read sent, right after it is shown) and goes when a pane from
/// any later read is drawn; a chart change takes it down too.
#[test]
fn a_move_s_outcome_clears_on_the_next_read() {
    let show = js_fn(MOVE_JS, "showMoveOutcome");
    assert!(
        show.contains("moveOutcomeRead = notesRevision + 1;"),
        "{show}"
    );
    let render = js_fn(MOVE_JS, "renderMoveMarks");
    assert!(
        render.contains(
            "if (moveOutcomeRead !== null && notesRevision > moveOutcomeRead) clearMoveOutcome();"
        ),
        "{render}"
    );
    assert!(js_fn(MOVE_JS, "clearMoveOutcome").contains("moveOutcomeRead = null;"));
    assert!(js_fn(MOVE_JS, "clearMoveMarks").contains("clearMoveOutcome();"));
    // `renderNotes` draws only the newest read (`revision === notesRevision`), so at the draw
    // `notesRevision` IS the drawn read: the comparison above is about the pane on screen.
    assert!(
        js_fn(NOTES_JS, "readNotes")
            .contains("if (patient === displayedPatient && revision === notesRevision) {\n      renderNotes(pane);")
    );
}

/// Review finding (PR #1291): two Move rows can be open at once, so each keeps its own search
/// revision. One shared counter dropped row 1's answer, unseen, when row 2 searched meanwhile.
#[test]
fn each_move_row_keeps_its_own_search_revision() {
    assert!(!MOVE_JS.contains("moveSearchRevision"));
    let search = js_fn(MOVE_JS, "searchAnother");
    assert!(search.contains("row.dataset.searchRevision = String(revision);"));
    assert_eq!(
        search
            .matches("String(revision) !== row.dataset.searchRevision) return;")
            .count(),
        2,
        "both the answer and the failure check the row's own revision"
    );
}

/// Review finding (PR #1291): "Open …" pressed while a new note is being written says why
/// nothing opened, before the act and after the saves alike, never a silent click.
#[test]
fn open_with_a_draft_says_why_nothing_opened() {
    assert!(MOVE_JS.contains(
        "const OPEN_WAITS_FOR_DRAFT = \"Sign or discard the note being written first, then open the chart.\";"
    ));
    let open = js_fn(MOVE_JS, "openDestination");
    assert_eq!(
        open.matches("return noteStatus(OPEN_WAITS_FOR_DRAFT);")
            .count(),
        2
    );
}

/// "Open …" replaces the chart on screen without `closeChart` (whose `close_chart` would forget
/// the list the destination was admitted from), so it is itself ONE act in flight: no Sign or
/// other press starts on this chart meanwhile (#1130), and a second click does nothing. The saves
/// land first, the open goes only if this chart is still the one on screen and no close is under
/// way (a close waits for this act while `openChart` waits for the close: both would hang), and
/// the person menu's count is read again after, as a close does.
#[test]
fn open_after_a_move_is_one_act_in_flight() {
    assert!(js_fn(MOVE_JS, "openOffer").contains("openDestination(destination)"));
    let open = js_fn(MOVE_JS, "openDestination");
    let act = position(open, "void chartAct(async () => {");
    let saved = position(open, "await Promise.all([notesSaved(), medListSaved()]);");
    let still = position(
        open,
        "if (displayedPatient !== patient || noteDraft !== null || closing !== null) return;",
    );
    let opened = position(
        open,
        "await openChart(destination.chartId, \"note-status\");",
    );
    let menu = position(open, "void refreshMenuCount();");
    assert!(
        act < position(open, "await flushMedLines();")
            && saved < still
            && still < opened
            && opened < menu,
        "{open}"
    );
}

/// A refusal that keeps the row is focused, so it is drawn FIRST in the row: Tab from it walks the
/// destinations, the search, the reason and Move in order (drawn last, Tab left the row).
#[test]
fn a_refusal_is_said_first_in_the_row() {
    let row = js_fn(MOVE_JS, "moveRow");
    let appended = &row[position(row, "row.append(")..];
    assert!(
        position(appended, "class: \"move-said\"") < position(appended, "    to,"),
        "{row}"
    );
    let press = js_fn(MOVE_JS, "pressMove");
    assert!(
        position(press, "refusal.tabIndex = -1;") < position(press, "refusal.focus();"),
        "{press}"
    );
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
    use crate::funnel::commands::BrowseView;
    use crate::funnel::rows::PersonRowView;
    use crate::funnel::view::CandidateView;
    use crate::notes::compound::CompoundView;
    use crate::reattribution::destinations::{DestinationView, DestinationsView};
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
    let candidate = CandidateView {
        patient_id: "p".into(),
        name: "n".into(),
        age: "a".into(),
        trust: "t".into(),
    };
    let view = serde_json::to_value(DestinationsView {
        rows: vec![DestinationView {
            row: candidate.clone(),
            opened: "o".into(),
        }],
        sentence: Some("s".into()),
    })
    .unwrap();
    let answer = serde_json::to_value(BrowseView {
        revision: 1,
        people: vec![PersonRowView {
            label: Some("l".into()),
            members: vec![candidate],
        }],
        summary: "s".into(),
        incomplete_reason: None,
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
        ("view", &view),
        ("dest", &view["rows"][0]),
        ("candidate", &view["rows"][0]["row"]),
        ("answer", &answer),
        ("person", &answer["people"][0]),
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
