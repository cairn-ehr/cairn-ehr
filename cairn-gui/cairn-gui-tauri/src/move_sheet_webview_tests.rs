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
use crate::move_sheet_to_webview_tests::code_of;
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
    assert_eq!(
        js_const(SHEET_JS, "ACT_IN_FLIGHT"),
        "Something on this chart is still being signed or saved. Press again when that is done."
    );
    assert_eq!(
        js_const(SHEET_JS, "NEW_HERE"),
        "New on this sheet since you opened it, and not ticked: "
    );
    // Rust's own refusal of a blank reason, so the page and the press say one thing.
    assert_eq!(
        js_const(SHEET_JS, "NO_REASON"),
        crate::reattribution::move_entries::NO_REASON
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
    assert!(js_fn(MAIN_JS, "renderRow")
        .contains("\n  if (row.can_move) action.append(moveButton(row.threads[0], row.primary));"));
    // The accessible name says WHICH entry: a list is otherwise a list of identical buttons.
    assert!(js_fn(SHEET_JS, "moveButton")
        .contains("\"aria-label\": \"Move to the correct patient: \" + name,"));
}

/// The sheet lists what the person here entered, so who's here is asked first, and the sheet opens
/// once it is answered. Nothing opens over an act in flight, and the press says so: ADDED to the
/// bottom line, never in its place, because that act may have said its report there already (a
/// partial sign-off's must never be replaced, #808), and taken down once the act is done.
#[test]
fn who_is_here_is_asked_first() {
    in_order(
        SHEET_JS,
        "sayActInFlight",
        &[
            "\n  const line = el(\"outcome\").textContent;",
            "\n  if (!line.endsWith(ACT_IN_FLIGHT)) say(sentences(line, ACT_IN_FLIGHT));",
            "\n  void signsSettled().then(() => {",
            "if (now.endsWith(ACT_IN_FLIGHT)) say(now.slice(0, -ACT_IN_FLIGHT.length).trimEnd());",
        ],
    );
    assert!(!code_of(SHEET_JS).contains("say(ACT_IN_FLIGHT)"));
    in_order(
        SHEET_JS,
        "openMoveSheet",
        &[
            "\n  if (displayedPatient === null) return;",
            "\n  if (signInFlight()) return sayActInFlight();",
            "\n  if (!claimAsked()) {",
            "\n    askWhosHere(() => openMoveSheet(entry, opener));",
            "\n    return;",
            "\n  closeMoveSheet(false);",
            "\n  clearMoveOutcome();",
            "\n  closeRecordStatus(false);",
            "\n  moveSheet = { entry, opener, seen: null };",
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
            "\n    if (revision !== moveSheetRevision) return;",
            "\n    drawMoveSheet(view);",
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

/// A sheet read again never ticks anything for the clinician. The server's ticks stand for the
/// first drawing only; after it an entry keeps what the clinician last had, though it grew or a
/// failed read took it down meanwhile, and one that was not there before comes unticked. An answer
/// about doses holds for the very same events only: one dose more is a new question.
/// What came unticked is named beside the press until it is ticked: the sheet itself asks for a
/// note to be signed first, and it must not then stay behind without a word.
#[test]
fn a_reread_ticks_nothing_for_the_clinician() {
    in_order(
        SHEET_JS,
        "drawMoveSheet",
        &[
            "\n  rememberTicks();",
            "\n  el(\"move-groups\").replaceChildren(",
            "\n  el(\"move-stays\").replaceChildren(",
        ],
    );
    // Only a sheet that was read and drawn starts the memory: the "Reading…" and a failed read,
    // both drawn with no entry, do not.
    in_order(
        SHEET_JS,
        "readMoveSheet",
        &[
            "\n    drawMoveSheet(view);",
            "\n    moveSheet.seen = moveSheet.seen || new Map();",
            "} catch (failure) {",
        ],
    );
    assert_eq!(SHEET_JS.matches("new Map(").count(), 1);
    in_order(
        SHEET_JS,
        "rememberTicks",
        &[
            "\n  if (moveSheet.seen === null) return;",
            "\n      events: li.dataset.events,",
            "\n      ticked: tickOf(li).checked,",
            "\n      dose: doseOf(li),",
            "\n      arrived: li.dataset.arrived === \"true\",",
            "for (const id of li.dataset.events.split(\" \")) moveSheet.seen.set(id, was);",
        ],
    );
    in_order(
        SHEET_JS,
        "standingChoice",
        &[
            "\n  if (moveSheet.seen === null) return { ticked: entry.ticked, dose: null, arrived: false };",
            "entry.events.map((id) => moveSheet.seen.get(id)).filter(Boolean);",
            "\n  const same = was.find((one) => one.events === entry.events.join(\" \"));",
            "ticked: was.length > 0 && was.every((one) => one.ticked),",
            "dose: same ? same.dose : null,",
            "arrived: was.every((one) => one.arrived),",
        ],
    );
    let item = js_fn(SHEET_JS, "entryItem");
    for line in [
        "\n  const standing = standingChoice(entry);",
        "\n  li.dataset.events = entry.events.join(\" \");",
        "\n  li.dataset.arrived = String(standing.arrived);",
        "\n  tick.checked = standing.ticked;",
        "doseQuestion(entry.doses, tick, standing.dose, label)",
    ] {
        assert!(item.contains(line), "{line} in {item}");
    }
    // And nothing ELSE does: the server's tick is read in one place, and what the clinician last
    // had is started once and never emptied. A second read of `entry.ticked`, or the memory set
    // back to null after a failed read, would bring the server's ticks back.
    let code = code_of(SHEET_JS);
    for (once, what) in [
        ("entry.ticked", "the server's tick"),
        ("moveSheet.seen = ", "the memory"),
        ("seen: null", "a sheet not yet read"),
    ] {
        assert_eq!(code.matches(once).count(), 1, "{what} ({once})");
    }
}

/// The press waits, in the sheet's order, for a destination, a tick, every ticked line's dose and
/// a reason (Rust refuses a blank one, but by then the passphrase has been typed for nothing);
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
            "\n  if (ticked.some((li) => asked(li) && doseOf(li) === null)) return DOSE_UNANSWERED;",
            "\n  return el(\"move-reason\").value.trim() === \"\" ? NO_REASON : null;",
        ],
    );
    let sync = js_fn(SHEET_JS, "syncMoveSheet");
    for line in [
        "\n  press.disabled = waits !== null || signInFlight();",
        "\n  setMessage(el(\"move-waits\"), waits);",
        "\n  const left = sheetEntries().filter((li) => li.dataset.arrived === \"true\" && !tickOf(li).checked);",
        "\n  setMessage(el(\"move-new\"), left.length === 0 ? \"\" : NEW_HERE + left.map(headOf).join(\"; \") + \".\");",
        // WebKit drops a click whose target's text is replaced between mouse down and mouse up,
        // and leaving the reason's field runs this in between.
        "\n  if (press.textContent !== words) press.textContent = words;",
    ] {
        assert!(sync.contains(line), "{line} in {sync}");
    }
    let button = tag_at(INDEX_HTML, "<button id=\"move-sign\"");
    assert!(
        button.contains("aria-describedby=\"move-new move-waits\" disabled"),
        "{button}"
    );
    // A button that is down takes no focus, so its description is never read out. The lines that
    // say why, and the sheet's own notices, are live regions: a screen reader hears each change.
    for id in ["move-notices", "move-new", "move-waits"] {
        let tag = tag_at(INDEX_HTML, &format!("id=\"{id}\""));
        assert!(tag.contains("role=\"status\""), "#{id}: {tag}");
    }
    // The question about doses is described by its entry's own words: two lines with a dose given
    // in the same minute ask in the same words, and the answers must say which medicine.
    in_order(
        SHEET_JS,
        "doseQuestion",
        &[
            "\n  words.id = name + \"-of\";",
            "\n  set.setAttribute(\"aria-describedby\", words.id);",
        ],
    );
    assert!(SHEET_JS.contains("\nel(\"move-reason\").addEventListener(\"input\", syncMoveSheet);"));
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
