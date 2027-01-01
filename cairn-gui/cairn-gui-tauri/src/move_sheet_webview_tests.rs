//! Reattribution slice 5c-2 (#1302): the move sheet's entries (`move_sheet.js`) and the buttons
//! that open it. Its destination, press and outcome are `move_sheet_to_webview_tests.rs`'s.
//!
//! The window's scripts have no test rig (no npm or bundler, by design), so, like
//! `notes_discard_webview_tests.rs`, each guard reads the script's source
//! (`crate::source_guard`) and pins the ORDER or the CHOICE a property is. What can only be seen
//! (what is visible, where focus lands, a late answer) was walked headlessly in Chromium and
//! WebKit: see the slice's PR.
use crate::commands::tests::fields_read_in;
use crate::frame_webview_tests::tag_at;
use crate::source_guard::{js_const, js_fn, position};

const SHEET_JS: &str = include_str!("../src-ui/move_sheet.js");
const COMPOUND_JS: &str = include_str!("../src-ui/notes_compound.js");
const OVERLAYS_JS: &str = include_str!("../src-ui/allergy_overlays.js");
const MAIN_JS: &str = include_str!("../src-ui/main.js");
const NOTES_JS: &str = include_str!("../src-ui/notes.js");
const STATUS_JS: &str = include_str!("../src-ui/record_status.js");
const INDEX_HTML: &str = include_str!("../src-ui/index.html");

/// The sheet's markup, from its opening tag to its end.
fn sheet_html() -> &'static str {
    let at = position(INDEX_HTML, "<section id=\"move-sheet\"");
    &INDEX_HTML[at..at + position(&INDEX_HTML[at..], "</section>")]
}

/// Each of `steps` stands in function `name` of `script`, in this order.
pub(crate) fn in_order(script: &str, name: &str, steps: &[&str]) {
    let body = js_fn(script, name);
    let mut from = 0;
    for step in steps {
        from += position(&body[from..], step) + step.len();
    }
}

/// The sentences the window words itself, verbatim from the design. Every word about an entry is
/// Rust's (`sheet_view.rs`).
#[test]
fn the_window_s_own_sentences_are_fixed() {
    for sentence in [
        ">Move to the correct patient</h2>",
        ">Stays on this chart: put right here</h3>",
        "<p>Anything you changed under Identity stays too.</p>",
        ">This reason is shown on both charts. Do not name the patient.</p>",
        "<p>Everyone who can read the other chart will be able to read these.</p>",
        ">Another patient:</label>",
    ] {
        assert!(sheet_html().contains(sentence), "the sheet says {sentence}");
    }
    assert!(INDEX_HTML.contains("<button id=\"wrong-chart\" type=\"button\">Wrong chart?</button>"));
    assert_eq!(
        js_const(SHEET_JS, "MOVE_REASON"),
        "Filed in the wrong chart"
    );
}

/// Principle 3: the sheet stands in the page, above the tabs, never in a dialog: the passphrase is
/// typed in the signer strip, outside it. Nothing here asks to confirm, and nothing is drawn as
/// markup (a person's words are text).
#[test]
fn the_sheet_is_never_a_dialog() {
    let pane = position(INDEX_HTML, "<div id=\"tab-pane\">");
    let sheet = position(INDEX_HTML, "<section id=\"move-sheet\"");
    let tabs = position(INDEX_HTML, "<div id=\"tabs\" role=\"tablist\"");
    assert!(pane < sheet && sheet < tabs);
    let tag = tag_at(INDEX_HTML, "<section id=\"move-sheet\"");
    assert!(
        tag.contains("class=\"chart-only\" aria-labelledby=\"move-sheet-heading\" hidden"),
        "{tag}"
    );
    for no in [
        "showModal",
        ".inert",
        "confirm(",
        "alert(",
        "prompt(",
        "<dialog",
        "innerHTML",
        "outerHTML",
        "insertAdjacentHTML",
        "document.write",
    ] {
        assert!(!SHEET_JS.contains(no), "move_sheet.js uses {no}");
    }
}

/// "Wrong chart?" stands beside the name it questions, in the head that never scrolls away.
#[test]
fn wrong_chart_stands_beside_the_name() {
    let name = position(INDEX_HTML, "<h1 id=\"patient-heading\">");
    let button = position(INDEX_HTML, "<button id=\"wrong-chart\"");
    let body = name + position(&INDEX_HTML[name..], "<div class=\"dash-body\">");
    assert!(name < button && button < body);
    assert!(SHEET_JS.contains(
        "\nel(\"wrong-chart\").addEventListener(\"click\", () => openMoveSheet(null, el(\"wrong-chart\")));"
    ));
}

/// Every kind of entry has its Move: a note no move holds, whatever the editor holds; a live or
/// de-labelled allergy line and a "none known" statement, none of them on a doubted chart (the
/// function has returned by then); and a medication line, by its thread.
#[test]
fn every_kind_of_entry_can_be_moved() {
    assert!(js_fn(COMPOUND_JS, "withButtons").contains(
        "\n  if (compound.can_move) li.append(moveButton(compound.root_event_id, compound.when));"
    ));
    let lines = js_fn(OVERLAYS_JS, "lineActions");
    let doubted = position(lines, "if (line.doubted_chart) return [];");
    assert!(doubted < position(lines, "moveButton("), "{lines}");
    assert_eq!(
        lines
            .matches("moveButton(line.event_id, line.text)")
            .count(),
        2,
        "live and de-labelled: {lines}"
    );
    in_order(
        OVERLAYS_JS,
        "noneActions",
        &[
            "if (none.doubted_chart) return [];",
            "moveButton(none.event_id, none.text)",
        ],
    );
    assert!(js_fn(MAIN_JS, "renderRow").contains("moveButton(row.threads[0], row.primary)"));
    // The accessible name says WHICH entry: a list is otherwise a list of identical buttons.
    assert!(js_fn(SHEET_JS, "moveButton")
        .contains("\"aria-label\": \"Move to the correct patient: \" + name,"));
}

/// The sheet lists what the person here entered, so who's here is asked first, and the sheet opens
/// once it is answered. Nothing opens over an act in flight.
#[test]
fn who_is_here_is_asked_first() {
    in_order(
        SHEET_JS,
        "openMoveSheet",
        &[
            "\n  if (displayedPatient === null || signInFlight()) return;",
            "\n  if (!claimAsked()) {",
            "\n    askWhosHere(() => openMoveSheet(entry, opener));",
            "\n    return;",
            "\n  closeMoveSheet(false);",
            "\n  clearMoveOutcome();",
            "\n  closeRecordStatus(false);",
            "\n  moveSheet = { entry, opener };",
            "\n  el(\"move-reason\").value = MOVE_REASON;",
            "\n  el(\"move-sheet\").hidden = false;",
            "\n  el(\"move-sheet-heading\").focus();",
            "\n  void fillDestinations();",
            "\n  void readMoveSheet();",
        ],
    );
}

/// Review Focus 5: the sheet goes with its chart, and a late answer draws nothing. A newer read, or
/// the sheet closing, outdates every read in flight; a chart leaving closes the sheet.
#[test]
fn a_late_answer_draws_nothing() {
    in_order(
        SHEET_JS,
        "readMoveSheet",
        &[
            "\n  if (moveSheet === null) return;",
            "\n  const revision = ++moveSheetRevision;",
            "\n    if (revision !== moveSheetRevision) return;",
            "await invoke(\"move_sheet\", { patientId: patient, entry });",
            "\n    if (revision === moveSheetRevision) drawMoveSheet(view);",
            "} catch (failure) {",
            "\n    if (revision !== moveSheetRevision) return;",
            "\n    drawMoveSheet({ groups: [], stays: [], notices: [failureText(failure)] });",
        ],
    );
    in_order(
        SHEET_JS,
        "closeMoveSheet",
        &["\n  moveSheet = null;", "\n  moveSheetRevision += 1;"],
    );
    assert!(js_fn(NOTES_JS, "clearNotes").contains("\n  closeMoveSheet(false);"));
}

/// What is typed and not saved yet is sent before the sheet is read, so that it is listed as staying
/// behind: the node cannot name unsigned work it has never seen.
#[test]
fn unsaved_typing_is_sent_before_the_sheet_is_read() {
    in_order(
        SHEET_JS,
        "readMoveSheet",
        &[
            "\n    await Promise.all([noteUnsaved ? saveNoteNow() : notesSaved(), flushMedLines()]);",
            "\n    await medListSaved();",
            "await invoke(\"move_sheet\"",
        ],
    );
}

/// Whatever asks for the status light again may have changed what can move: the open sheet is read
/// with it. The chart it is for is checked first, as the light's own read is.
#[test]
fn an_open_sheet_is_read_again_with_the_chart() {
    in_order(
        STATUS_JS,
        "readRecordStatus",
        &[
            "\n  if (patient !== displayedPatient) return;",
            "\n  void readMoveSheet();",
        ],
    );
}

/// A sheet read again keeps the clinician's tick and answer on an entry that holds the same events,
/// and takes the sheet's own for one that changed.
#[test]
fn a_reread_keeps_the_ticks_of_unchanged_entries() {
    in_order(
        SHEET_JS,
        "drawMoveSheet",
        &[
            "\n  const kept = new Map(sheetEntries().map((li) => [li.dataset.events, { ticked: tickOf(li).checked, dose: doseOf(li) }]));",
            "\n  el(\"move-groups\").replaceChildren(",
            "\n  el(\"move-stays\").replaceChildren(",
        ],
    );
    let item = js_fn(SHEET_JS, "entryItem");
    for line in [
        "\n  li.dataset.events = entry.events.join(\" \");",
        "\n  tick.checked = was ? was.ticked : entry.ticked;",
        "doseQuestion(entry.doses, tick, was ? was.dose : null)",
    ] {
        assert!(item.contains(line), "{line} in {item}");
    }
}

/// ADR-0122: nobody but the clinician knows who received a dose, so no answer is chosen for them.
/// A radio is checked in one place only, for the answer they gave before. Any answer but the
/// patient on the other chart takes the line off the move, and says why.
#[test]
fn no_answer_to_a_dose_is_given_for_the_clinician() {
    let dose = js_fn(SHEET_JS, "doseQuestion");
    assert_eq!(SHEET_JS.matches("radio.checked = ").count(), 1);
    in_order(
        SHEET_JS,
        "doseQuestion",
        &[
            "\n    tick.disabled = choice.stays !== null;",
            "\n    setMessage(why, choice.stays);",
            "radio.addEventListener(\"change\", () => {",
            "\n      show(choice);",
            "\n      tick.checked = !tick.disabled;",
            "\n    if (choice.value === answered) {",
            "\n      radio.checked = true;",
        ],
    );
    assert!(!dose.contains("defaultChecked") && !dose.contains("setAttribute(\"checked\""));
}

/// The press waits, in the sheet's order, for a destination, a tick and every ticked line's dose;
/// and for a draft adding to a note, which the node may not know of yet. What it waits for is said
/// beside it: a button that is down without a word is a dead end.
#[test]
fn the_press_says_what_it_waits_for() {
    in_order(
        SHEET_JS,
        "moveWaitsFor",
        &[
            "\n  if (noteDraft !== null && noteDraft.addendumTo !== null) return ADDING_TO_A_NOTE;",
            "\n  if (pickedDestination() === null) return NO_DESTINATION;",
            "\n  if (ticked.length === 0) return NOTHING_TICKED;",
            "\n  return ticked.some((li) => asked(li) && doseOf(li) === null) ? DOSE_UNANSWERED : null;",
        ],
    );
    let sync = js_fn(SHEET_JS, "syncMoveSheet");
    for line in [
        "\n  press.disabled = waits !== null || signInFlight();",
        "\n  setMessage(el(\"move-waits\"), waits);",
        // WebKit drops a click whose target's text is replaced between mouse down and mouse up,
        // and leaving the reason's field runs this in between.
        "\n  if (press.textContent !== words) press.textContent = words;",
    ] {
        assert!(sync.contains(line), "{line} in {sync}");
    }
    let button = tag_at(INDEX_HTML, "<button id=\"move-sign\"");
    assert!(
        button.contains("aria-describedby=\"move-waits\" disabled"),
        "{button}"
    );
    // Asked after every tick, answer and pick, and with the status light's own buttons: when the
    // editor opens or closes, the lists are drawn, or an act settles.
    assert!(SHEET_JS.contains("\nel(\"move-sheet\").addEventListener(\"change\", syncMoveSheet);"));
    in_order(
        STATUS_JS,
        "syncStatusButtons",
        &[
            "\"#record-status-panel [data-act], #move-sheet [data-act]\"",
            "\n  syncMoveSheet();",
            "\n  if (signInFlight()) void signsSettled().then(syncStatusButtons);",
        ],
    );
}

/// Cancel and Escape close the sheet, moving nothing, and give the focus back; neither while the
/// press is in flight, which they would not stop.
#[test]
fn cancel_and_escape_give_the_focus_back() {
    assert!(SHEET_JS.contains(
        "\nel(\"move-cancel\").addEventListener(\"click\", () => {\n  if (!signInFlight()) closeMoveSheet(true);\n});"
    ));
    assert!(SHEET_JS.contains(
        "\n  if (event.key !== \"Escape\" || event.defaultPrevented || signInFlight()) return;\n  event.preventDefault();\n  closeMoveSheet(true);"
    ));
    in_order(
        SHEET_JS,
        "closeMoveSheet",
        &[
            "\n  if (!focusBack) return;",
            "\n  opener.focus();",
            "\n  if (document.activeElement !== opener) el(\"wrong-chart\").focus();",
        ],
    );
}

/// What stays is never silent: each thing with its words and its reason, and a way to it that is
/// offered only while a row on screen holds it.
#[test]
fn what_stays_is_said_with_its_reason() {
    in_order(
        SHEET_JS,
        "stayItem",
        &[
            "cell(\"p\", stay.head, { class: \"move-head\" })",
            "stay.lines.map((line) => cell(\"p\", line, { class: \"move-line\" }))",
            "cell(\"p\", stay.why)",
            "\n  if (stay.go_to.length > 0) {",
            "\n    go.dataset.act = \"go-to\";",
            "\n    go.dataset.ids = stay.go_to.join(\" \");",
            "\n      if (row !== null) focusInTab(row);",
        ],
    );
}

/// The drift guard (`commands::tests::fields_read_in`): every field move_sheet.js reads off the
/// sheet is one the Rust view sends. A renamed `go_to` would otherwise read `undefined`, and the
/// sheet would fail to draw.
#[test]
fn move_sheet_js_reads_no_field_the_backend_does_not_send() {
    use crate::reattribution::sheet_view::{
        AnswerView, DoseView, EntryView, GroupView, SheetView, StayView,
    };
    let answer = || AnswerView {
        value: "v",
        label: "l",
        stays: None,
    };
    let view = serde_json::to_value(SheetView {
        groups: vec![GroupView {
            heading: "h".into(),
            tick_these: true,
            entries: vec![EntryView {
                events: vec![],
                head: "h".into(),
                lines: vec![],
                also: vec![],
                doses: Some(DoseView {
                    question: "q".into(),
                    answers: [answer(), answer(), answer()],
                }),
                ticked: true,
            }],
        }],
        stays: vec![StayView {
            head: "h".into(),
            lines: vec![],
            why: "w".into(),
            go_to: vec![],
        }],
        notices: vec![],
    })
    .unwrap();
    let group = &view["groups"][0];
    let entry = &group["entries"][0];
    for (binding, sent) in [
        ("view", &view),
        ("group", group),
        ("entry", entry),
        ("doses", &entry["doses"]),
        ("choice", &entry["doses"]["answers"][0]),
        ("stay", &view["stays"][0]),
    ] {
        let sent: std::collections::BTreeSet<String> = sent
            .as_object()
            .expect("an object")
            .keys()
            .cloned()
            .collect();
        // Read AND sent: a field nobody draws is a word the clinician never sees.
        assert_eq!(fields_read_in(SHEET_JS, binding), sent, "`{binding}`");
    }
}
