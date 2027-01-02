//! Reattribution slices 5a and 5c-2 (#1219, #1302): the move sheet's destination, its press and its
//! outcome (`move_sheet_to.js`), and that no answer about a dose is chosen for the clinician either
//! (`move_sheet.js`). `move_sheet_webview_tests.rs` holds the rest, and says why they read the
//! source.
use crate::commands::tests::fields_read_in;
use crate::frame_webview_tests::tag_at;
use crate::move_sheet_webview_tests::in_order;
use crate::source_guard::{js_const, js_fn, position};

const TO_JS: &str = include_str!("../src-ui/move_sheet_to.js");
const SHEET_JS: &str = include_str!("../src-ui/move_sheet.js");
const NOTES_JS: &str = include_str!("../src-ui/notes.js");
const STATUS_JS: &str = include_str!("../src-ui/record_status.js");
const INDEX_HTML: &str = include_str!("../src-ui/index.html");
const STYLE_CSS: &str = include_str!("../src-ui/style.css");

/// The script's code with every comment removed: whole comment lines (`//`, `/**`, ` * `, `*/`)
/// and a trailing `// …` after code.
pub(crate) fn code_of(js: &str) -> String {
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
/// destination would make a single press file entries in a chart nobody picked. That is the safety,
/// not a confirmation (principle 3).
///
/// The rule, robust to every spelling (`checked: true` in a `cell` attrs object, `.checked=true`,
/// `defaultChecked`, `setAttribute("checked"…)`): in the script's CODE, every occurrence of
/// "checked", in any case, is the selector that READS the pick, or the check's own `unchecked`.
#[test]
fn no_destination_is_preselected() {
    let code = code_of(TO_JS).to_lowercase().replace("check.unchecked", "");
    assert_eq!(code.matches("input[type=radio]:checked").count(), 1);
    assert_eq!(
        code.matches("checked").count() - code.matches("not checked against").count(),
        1,
        "move_sheet_to.js names `checked` other than to read the pick"
    );
    let radio = js_fn(TO_JS, "destinationRadio");
    assert!(
        radio.contains("type: \"radio\", name: \"move-to\""),
        "{radio}"
    );
    for no in ["confirm(", "alert(", "prompt(", "<dialog", "showModal"] {
        assert!(!TO_JS.contains(no), "move_sheet_to.js uses {no}");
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
    // `cell` sets its attrs with `setAttribute`, so a `checked` among them would preselect an
    // answer past everything above. The radio's attrs are these and no more, and nowhere in the
    // script's code is `checked` an attribute's name.
    let radio = "\n    const radio = cell(\"input\", \"\", { type: \"radio\", name, value: choice.value, class: \"move-dose\" });";
    assert!(dose.contains(radio), "{dose}");
    let code = code_of(SHEET_JS).to_lowercase();
    for attr in ["checked:", "\"checked\"", "defaultchecked"] {
        assert!(!code.contains(attr), "move_sheet.js names {attr}");
    }
    // The destination's radios are move_sheet_to.js's, whose own guard counts every `checked` in
    // it (`no_destination_is_preselected`). This script cannot reach them to pick one.
    for reach in ["move-to", "type=radio", "input[type"] {
        assert!(!code.contains(reach), "move_sheet.js reaches for {reach}");
    }
}

/// A person's text (a name, an entry's words, the floor's reasons) is only ever set as text, in an
/// element of its own, never joined into a window sentence. A reason honours no line break, or
/// `"x\nMoved 3 entries."` would draw a second line that reads as the window's own.
#[test]
fn a_person_s_text_is_drawn_in_an_element_of_its_own() {
    for markup in [
        "innerHTML",
        "outerHTML",
        "insertAdjacentHTML",
        "document.write",
        "${",
    ] {
        assert!(!TO_JS.contains(markup), "move_sheet_to.js uses {markup}");
    }
    in_order(
        STATUS_JS,
        "whyLine",
        &[
            "cell(\"span\", \"Why: \")",
            "cell(\"span\", text, { class: \"note-text\" })",
        ],
    );
    in_order(
        STATUS_JS,
        "moveIdLine",
        &[
            "cell(\"span\", \"Move: \")",
            "cell(\"span\", id, { class: \"move-id\" })",
        ],
    );
    let lines = js_fn(TO_JS, "outcomeLines");
    assert!(
        lines.contains("lines.push(wordsOf(ticked[wait.entry]), ...wait.reasons.map(whyLine))"),
        "{lines}"
    );
    assert!(js_fn(TO_JS, "checkLines").contains("said.append(cell(\"span\", name));"));
    let rule = |selector: &str| {
        let at = position(STYLE_CSS, &format!("\n{selector} {{"));
        &STYLE_CSS[at..at + position(&STYLE_CSS[at..], "\n}")]
    };
    assert!(rule(".move-why .note-text").contains("\n  white-space: normal;"));
    assert!(rule(".note-text").contains("\n  white-space: pre-wrap;"));
}

/// The press goes only once nothing is waited for and no other act holds the strip's credential.
/// It is one act in flight, sends the entries as they were drawn, each with the answer about its
/// doses, and clears the strip on both paths out.
#[test]
fn the_press_is_one_act_over_what_was_drawn() {
    in_order(
        TO_JS,
        "signAndMove",
        &[
            "\n  const destination = pickedDestination();",
            "\n  if (moveSheet === null || signInFlight() || moveWaitsFor() !== null) return;",
            "\n  const ticked = tickedEntries();",
            "\n  void chartAct(async () => {",
            "await invoke(\"move_entries\", {",
            "\n        patientId: patient,",
            "\n        to: destination.chartId,",
            "\n        reason: el(\"move-reason\").value,",
            "\n        entries: ticked.map((li) => ({ events: li.dataset.events.split(\" \"), doseReceivedBy: doseOf(li) })),",
            "\n        credential: signerCredential(),",
            "\n      clearSigner(true);",
            "} catch (failure) {",
            "\n      clearSigner();",
            "\n  }, \"outcome\");",
            "\n  syncStatusButtons();", // the button goes down at once, and back when it settles
        ],
    );
}

/// A refusal filed nothing, so the sheet stays open and names the entry it is about; one that is
/// behind the record ("The sheet has been read again.") reaches the re-read that makes it true.
/// Moved, waiting or NOT known closes the sheet, and the chart is read again. The one early way out
/// is a refusal that leaves the screen true.
#[test]
fn a_refusal_keeps_the_sheet_and_everything_else_closes_it() {
    in_order(
        TO_JS,
        "signAndMove",
        &[
            "\n      said = outcomeInShort(report);",
            "\n      behind = report.behind_the_record;",
            "\n      behind = behindTheRecord(failure);",
            "\n      about = ticked[failure && failure.entry] || null;",
            "\n    if (report === null && behind !== \"unknown\") {",
            "\n      sayInSheet(said, about);",
            "\n      if (!behind) return said;",
            "\n    } else {",
            "\n      closeMoveSheet(false);",
            "\n      showMoveOutcome(report === null ? [cell(\"p\", said)] : outcomeLines(report, ticked, destination));",
            "\n    await refresh(said, behind);",
            "\n    return said;",
        ],
    );
    let press = js_fn(TO_JS, "signAndMove");
    let act = &press[position(press, "void chartAct(")..];
    assert_eq!(act.matches("return said;").count(), 2, "{act}");
    // Said first in the sheet, and focused: Tab from it walks the sheet in order.
    in_order(
        TO_JS,
        "sayInSheet",
        &["\n  refusal.hidden = false;", "\n  refusal.focus();"],
    );
    assert!(position(INDEX_HTML, "<div id=\"move-said\"") < position(INDEX_HTML, "id=\"move-to\""));
    for focused in ["<div id=\"move-said\"", "<div id=\"move-outcome\""] {
        assert!(tag_at(INDEX_HTML, focused).contains("tabindex=\"-1\" hidden"));
    }
}

/// A chart that closes at once (a who's-here switch, the re-lock) takes the outcome's region with
/// it, and the bottom line is all that is left. So that line says that the check found something,
/// without a name or a drug; what it found is in the region.
#[test]
fn the_bottom_line_says_that_the_check_found_something() {
    assert_eq!(
        js_const(TO_JS, "CHECK_THE_OTHER_CHART"),
        "Check the medicines on the other chart against its allergies."
    );
    in_order(
        TO_JS,
        "outcomeInShort",
        &[
            "const { check } = report;",
            "\n  const words = [report.text.replace(/:$/, \".\")];",
            "\n  if (check === null) return words[0];",
            "\n  if (check.found.length + check.unchecked.length > 0) words.push(CHECK_THE_OTHER_CHART);",
            "\n  return words.concat(check.notes).join(\" \");",
        ],
    );
    let lines = js_fn(TO_JS, "outcomeLines");
    assert!(
        lines.contains("const lines = [cell(\"p\", report.text)];"),
        "{lines}"
    );
}

/// An outcome's sentence ("Not moved yet…", "Moved…" with "Open …") is true when it is said and may
/// not stay true: a countersign elsewhere moves a waiting entry. So it outlives exactly the act's
/// own re-read (the next note read sent, right after it is shown) and goes when a pane from any
/// later read is drawn; a chart change takes it down too.
#[test]
fn a_move_s_outcome_clears_on_the_next_read() {
    assert!(js_fn(TO_JS, "showMoveOutcome").contains("moveOutcomeRead = notesRevision + 1;"));
    assert!(js_fn(NOTES_JS, "renderNotes").contains(
        "\n  if (moveOutcomeRead !== null && notesRevision > moveOutcomeRead) clearMoveOutcome();"
    ));
    assert!(js_fn(TO_JS, "clearMoveOutcome").contains("moveOutcomeRead = null;"));
    assert!(js_fn(NOTES_JS, "clearNotes").contains("\n  clearMoveOutcome();"));
    // `renderNotes` draws only the newest read (`revision === notesRevision`), so at the draw
    // `notesRevision` IS the drawn read: the comparison above is about the pane on screen.
    assert!(js_fn(NOTES_JS, "readNotes").contains(
        "if (patient === displayedPatient && revision === notesRevision) {\n      renderNotes(pane);"
    ));
}

/// The "Another patient" search is the link panel's own (`link_search`, which admits its rows to
/// the list on screen the move is checked against); a result row is a person, and its value is the
/// chart opening that person would open (the first member). Only the newest search draws, and the
/// press is asked again: a pick may have gone with the last results.
#[test]
fn another_patient_is_found_by_the_link_panel_s_search() {
    in_order(
        TO_JS,
        "searchAnother",
        &[
            "\n  const revision = ++moveSearchRevision;",
            "invoke(\"link_search\", { form, charts: renderedCharts || [] })",
            "\n    if (revision !== moveSearchRevision) return;",
            "destinationRadio(person.members[0], person.label)",
            "\n  syncMoveSheet();",
        ],
    );
    // A sheet closed, or opened again, meanwhile: its own read speaks for it.
    in_order(
        TO_JS,
        "fillDestinations",
        &[
            "\n  const sheet = moveSheet;",
            "const current = () => moveSheet === sheet;",
            "\n    if (!current()) return;",
            "\n    if (current()) setMessage(",
        ],
    );
    assert!(js_fn(TO_JS, "clearDestinations").contains("\n  moveSearchRevision += 1;"));
}

/// Review finding (PR #1291): "Open …" pressed while a new note is being written says why
/// nothing opened, before the act and after the saves alike, never a silent click.
#[test]
fn open_with_a_draft_says_why_nothing_opened() {
    assert_eq!(
        js_const(TO_JS, "OPEN_WAITS_FOR_DRAFT"),
        "Sign or discard the note being written first, then open the chart."
    );
    let open = js_fn(TO_JS, "openDestination");
    assert_eq!(open.matches("return say(OPEN_WAITS_FOR_DRAFT);").count(), 2);
}

/// "Open …" replaces the chart on screen without `closeChart` (whose `close_chart` would forget
/// the list the destination was admitted from), so it is itself ONE act in flight: no Sign or
/// other press starts on this chart meanwhile (#1130), and a second click does nothing. The saves
/// land first, the open goes only if this chart is still the one on screen and no close is under
/// way (a close waits for this act while `openChart` waits for the close: both would hang), and
/// the person menu's count is read again after, as a close does. Offered only once something moved.
#[test]
fn open_after_a_move_is_one_act_in_flight() {
    assert!(js_fn(TO_JS, "outcomeLines")
        .contains("\n  if (report.moved) lines.push(openOffer(destination));"));
    assert!(js_fn(TO_JS, "openOffer").contains("openDestination(destination)"));
    in_order(
        TO_JS,
        "openDestination",
        &[
            "void chartAct(async () => {",
            "await flushMedLines();",
            "await Promise.all([notesSaved(), medListSaved()]);",
            "if (displayedPatient !== patient || noteDraft !== null || closing !== null) return;",
            "await openChart(destination.chartId, \"outcome\");",
            "void refreshMenuCount();",
        ],
    );
}

/// The sheet replaces the Move row under each note: nothing of the row is left.
#[test]
fn the_old_move_row_is_gone() {
    for (file, text) in [
        ("index.html", INDEX_HTML),
        ("style.css", STYLE_CSS),
        ("notes.js", NOTES_JS),
    ] {
        for gone in ["notes_move", "note-move-outcome", "move-row"] {
            assert!(!text.contains(gone), "{file} still has {gone}");
        }
    }
    let sheet = position(INDEX_HTML, "<script src=\"move_sheet.js\"></script>");
    let to = position(INDEX_HTML, "<script src=\"move_sheet_to.js\"></script>");
    let status = position(INDEX_HTML, "<script src=\"record_status.js\"></script>");
    assert!(sheet < to && to < status);
}

fn to_json(view: &impl serde::Serialize) -> serde_json::Value {
    serde_json::to_value(view).expect("it serializes")
}

/// The drift guard (`commands::tests::fields_read_in`): every field move_sheet_to.js reads off a
/// destination, a report or a refusal is one the Rust views send.
#[test]
fn move_sheet_to_js_reads_no_field_the_backend_does_not_send() {
    use crate::funnel::commands::BrowseView;
    use crate::funnel::rows::PersonRowView;
    use crate::funnel::view::CandidateView;
    use crate::link::judgement_view::refused;
    use crate::reattribution::after_move::{CheckView, FoundView};
    use crate::reattribution::destinations::{DestinationView, DestinationsView};
    use crate::reattribution::move_entries::{MoveRefused, SetReport, WaitView};
    let candidate = CandidateView {
        patient_id: "p".into(),
        name: "n".into(),
        age: "a".into(),
        trust: "t".into(),
    };
    let view = to_json(&DestinationsView {
        rows: vec![DestinationView {
            row: candidate.clone(),
            opened: "o".into(),
        }],
        sentence: Some("s".into()),
    });
    let answer = to_json(&BrowseView {
        revision: 1,
        people: vec![PersonRowView {
            label: Some("l".into()),
            members: vec![candidate],
        }],
        summary: "s".into(),
        incomplete_reason: None,
    });
    let report = to_json(&SetReport {
        text: "t".into(),
        moved: true,
        waits: vec![WaitView {
            entry: 0,
            reasons: vec![],
        }],
        check: Some(CheckView {
            found: vec![FoundView {
                drug: "d".into(),
                warnings: vec![],
            }],
            ..Default::default()
        }),
        behind_the_record: None,
    });
    let failure = to_json(&MoveRefused::from(refused("r")));
    let check = &report["check"];
    for (binding, sent) in [
        ("report", &report),
        ("wait", &report["waits"][0]),
        ("check", check),
        ("found", &check["found"][0]),
        ("failure", &failure),
        ("view", &view),
        ("dest", &view["rows"][0]),
        ("candidate", &view["rows"][0]["row"]),
        ("answer", &answer),
        ("person", &answer["people"][0]),
    ] {
        let available = sent.as_object().expect("an object");
        let read = fields_read_in(TO_JS, binding);
        assert!(!read.is_empty(), "move_sheet_to.js reads `{binding}`");
        for field in read {
            assert!(
                available.contains_key(&field)
                    // `found` is a list of the check too, before it is one of its items.
                    || (binding == "found" && ["length", "map"].contains(&field.as_str())),
                "move_sheet_to.js reads `{binding}.{field}`, not sent"
            );
        }
    }
}
