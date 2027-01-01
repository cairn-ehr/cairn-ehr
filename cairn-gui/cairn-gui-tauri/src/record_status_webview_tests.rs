//! Reattribution slice 5c-1 (#1302): the status light in the pinned patient head and its panel
//! (`record_status.js`).
//!
//! The window's scripts have no test rig (no npm or bundler, by design), so, like
//! `notes_move_webview_tests.rs`, each guard reads the source (`crate::source_guard`) and pins the
//! ORDER or the CHOICE a property is. What can only be seen (the panel's place, what covers what,
//! where focus lands) was walked headlessly in Chromium and WebKit: see the slice's PR.
use crate::commands::tests::fields_read_in;
use crate::frame_webview_tests::tag_at;
use crate::source_guard::{js_const, js_fn, position};

const STATUS_JS: &str = include_str!("../src-ui/record_status.js");
const NOTES_JS: &str = include_str!("../src-ui/notes.js");
const MAIN_JS: &str = include_str!("../src-ui/main.js");
const ALLERGIES_JS: &str = include_str!("../src-ui/allergies.js");
const OVERLAYS_JS: &str = include_str!("../src-ui/allergy_overlays.js");
const INDEX_HTML: &str = include_str!("../src-ui/index.html");
const STYLE_CSS: &str = include_str!("../src-ui/style.css");

/// The declarations of the first stylesheet rule that opens with `selector {`.
fn css_rule(selector: &str) -> &'static str {
    let at = position(STYLE_CSS, &format!("\n{selector} {{"));
    &STYLE_CSS[at..at + position(&STYLE_CSS[at..], "\n}")]
}

/// The light never scrolls away: it stands in the pinned patient head, before the name, with its
/// panel right after it, so the Tab key and a screen reader go from the light into what it opened.
#[test]
fn the_light_stands_in_the_pinned_head_before_the_name() {
    let patient = position(INDEX_HTML, "<section id=\"dash-patient\"");
    let head = patient + position(&INDEX_HTML[patient..], "<div class=\"dash-head\">");
    let body = patient + position(&INDEX_HTML[patient..], "<div class=\"dash-body\">");
    let light = position(INDEX_HTML, "<button id=\"record-status\"");
    let panel = position(INDEX_HTML, "<div id=\"record-status-panel\"");
    let band = position(INDEX_HTML, "<p id=\"kind-band\"");
    let name = position(INDEX_HTML, "<h1 id=\"patient-heading\"");
    assert!(head < light && light < panel && panel < band && band < name && name < body);
    assert!(
        INDEX_HTML[light..panel].trim_end().ends_with("></button>"),
        "the panel comes right after the light"
    );
    let tag = tag_at(INDEX_HTML, "<button id=\"record-status\"");
    assert!(tag.contains("aria-expanded=\"false\" aria-controls=\"record-status-panel\""));
}

/// Principle 3: the panel is a sheet laid on the page, never a dialog. The passphrase for
/// "Withdraw the move" is typed outside it, so nothing may take the rest of the page away.
#[test]
fn the_panel_is_never_a_dialog() {
    let tag = tag_at(INDEX_HTML, "<div id=\"record-status-panel\"");
    assert!(
        tag.contains("role=\"region\" aria-labelledby=\"record-status-heading\" hidden"),
        "{tag}"
    );
    for modal in ["role=\"dialog\"", "aria-modal"] {
        assert!(!INDEX_HTML.contains(modal), "index.html has {modal}");
    }
    for modal in ["showModal", ".inert", "confirm(", "alert(", "prompt("] {
        assert!(!STATUS_JS.contains(modal), "record_status.js uses {modal}");
    }
}

/// Review Focus 2: an answer for a chart the clinician has left, or one a newer read has
/// overtaken, is dropped, whether it is a status or a failure. A read that failed is said, never
/// swallowed: the last answer would stay up, green, over a record nobody read.
#[test]
fn a_late_answer_is_dropped_and_a_failure_is_shown() {
    let read = js_fn(STATUS_JS, "readRecordStatus");
    // Asked first: a read for a chart already left would outdate the read of the one on screen.
    let left = position(read, "\n  if (patient !== displayedPatient) return;");
    let revision = position(read, "\n  const revision = ++statusRevision;");
    let sent = position(
        read,
        "await invoke(\"record_status\", { patientId: patient })",
    );
    let caught = position(read, "} catch (failure) {");
    assert!(
        left < revision && revision < sent && sent < caught,
        "{read}"
    );
    let gate = "if (patient === displayedPatient && revision === statusRevision) ";
    assert!(
        read[sent..caught].contains(&format!("{gate}showRecordStatus(view);")),
        "{read}"
    );
    assert!(
        read[caught..].contains(&format!(
            "{gate}showRecordStatus({{ failed: failureText(failure) }});"
        )),
        "{read}"
    );
    assert_eq!(read.matches("showRecordStatus(").count(), 2, "{read}");
}

/// Never colour alone: each state has a shape, a count or a mark, and a spoken name. The name is
/// Rust's; the two states Rust cannot word (no answer yet, no answer at all) are this script's.
#[test]
fn the_light_says_its_state_without_colour() {
    let light = js_fn(STATUS_JS, "drawLight");
    assert!(light.contains("\"aria-label\", "), "{light}");
    assert!(light.contains("view.spoken"), "{light}");
    assert_eq!(
        js_const(STATUS_JS, "BEING_READ"),
        "Record status: being read"
    );
    assert_eq!(
        js_const(STATUS_JS, "NOT_READ"),
        "Record status: could not be read"
    );
    assert!(light.contains("name: BEING_READ") && light.contains("name: NOT_READ"));
    let shapes = STATUS_JS[position(STATUS_JS, "const LIGHT_SHAPES = ")..]
        .lines()
        .next()
        .unwrap();
    assert_eq!(
        shapes,
        "const LIGHT_SHAPES = { red: \"■\", unknown: \"■\", amber: \"▲\", green: \"○\", reading: \"◌\" };"
    );
    assert_eq!(light.matches("\"aria-hidden\": \"true\"").count(), 2);
    for colour in ["style", "color", "tone"] {
        assert!(!light.contains(colour), "drawLight reads {colour}: {light}");
    }
    for state in ["red", "unknown", "amber", "green"] {
        assert!(
            STYLE_CSS.contains(&format!("\n#record-status[data-state=\"{state}\"]")),
            "style.css draws {state}"
        );
    }
    // A second id in the selector of the plain colour would outrank every state's (found walking).
    assert!(css_rule("#record-status").contains("color: var(--muted);"));
}

/// What was not read, or not read whole, is a question mark: a count there would pass a partial
/// answer off as all of it (principle 4). And "Nothing outstanding" is said for green alone.
#[test]
fn what_was_not_read_is_never_counted_nor_called_clear() {
    let light = js_fn(STATUS_JS, "drawLight");
    assert!(
        light.contains("view.state === \"unknown\" ? \"?\""),
        "{light}"
    );
    let panel = js_fn(STATUS_JS, "drawPanel");
    assert!(
        panel.contains("el(\"record-status-none\").hidden = !(view && view.state === \"green\");"),
        "{panel}"
    );
    assert!(INDEX_HTML.contains("<p id=\"record-status-none\" hidden>Nothing outstanding</p>"));
}

/// A peer's text is never joined into a window sentence nor parsed: a reason goes through
/// `whyLine` and a move's id through `moveIdLine` (notes_move.js), each an element of its own.
#[test]
fn a_reason_and_an_id_are_drawn_as_text() {
    let item = js_fn(STATUS_JS, "statusItem");
    let words = position(item, "cell(\"p\", item.words)");
    let settle = position(item, "cell(\"p\", item.settle)");
    let why = position(item, "if (item.reason !== null) li.append(whyLine(");
    let id = position(item, "if (item.move_id !== null) li.append(moveIdLine(");
    assert!(words < settle && settle < why && why < id, "{item}");
    assert_eq!(STATUS_JS.matches("item.reason").count(), 2, "{item}");
    for markup in [
        "innerHTML",
        "outerHTML",
        "insertAdjacentHTML",
        "document.write",
        "${",
    ] {
        assert!(
            !STATUS_JS.contains(markup),
            "record_status.js uses {markup}"
        );
    }
}

/// Each button says WHICH item: a list of items is otherwise a list of identical buttons. "Go to"
/// is offered only while a row on screen holds the entry, asked again as the lists are redrawn.
#[test]
fn each_button_names_its_item_and_leads_somewhere() {
    let item = js_fn(STATUS_JS, "statusItem");
    assert!(item.contains("if (item.can_withdraw)"), "{item}");
    assert!(
        js_fn(STATUS_JS, "itemButton").contains("\"aria-label\": text + \": \" + item.words"),
        "a button's name carries the item's words"
    );
    assert!(item.contains("\"Withdraw the move\"") && item.contains("item.go_to_label"));
    let sync = js_fn(STATUS_JS, "syncStatusButtons");
    assert!(
        sync.contains("rowHolding(") && sync.contains(".hidden = "),
        "{sync}"
    );
    for list in ["note-list", "allergy-details"] {
        assert!(
            STATUS_JS.contains(&format!("goToRows.observe(el(\"{list}\")")),
            "#{list} redrawn asks again"
        );
    }
}

/// The one tag an entry keeps in the panes: on the row of any event the status names, in the notes
/// and the allergies, at most one on a row, the last one's gone first; and none while the status
/// was not read. Its press opens the panel at the item that says why.
#[test]
fn a_row_that_holds_a_tagged_event_carries_one_tag_which_opens_its_item() {
    let words = js_const(STATUS_JS, "MAYBE_ANOTHERS");
    assert_eq!(words, "may be another patient's");
    let rows = "#note-list > li[data-parts], #allergy-details li[data-shown]";
    for (script, name, needle) in [
        (STATUS_JS, "entryRows", rows),
        (STATUS_JS, "idsOf", "row.dataset.parts || row.dataset.shown"),
        // Cancel gives focus back to the line's own first button, never to the tag before it.
        (OVERLAYS_JS, "closeOverlayRow", "\"button:not(.move-tag)\""),
    ] {
        assert!(js_fn(script, name).contains(needle), "{name}: {needle}");
    }
    let tags = js_fn(STATUS_JS, "tagRows");
    let old_gone = position(tags, "querySelectorAll(\".move-tag\")) old.remove();");
    let unread = position(tags, "\n  if (view === null) return;");
    let each = position(tags, "\n  for (const row of entryRows()) {");
    let one = position(tags, "view.tags.find((other) => ");
    let none = position(tags, "if (!tag) continue;");
    let drawn = position(tags, "cell(\"button\", MAYBE_ANOTHERS, {");
    assert!(old_gone < unread && unread < each && each < one, "{tags}");
    assert!(one < none && none < drawn, "{tags}");
    assert_eq!(tags.matches("row.prepend(").count(), 1, "{tags}");
    for needle in [
        "const view = statusRead();",
        "\"aria-label\": \"May be another patient's: see the record status\"",
        "addEventListener(\"click\", () => openRecordStatus(tag.item));",
    ] {
        assert!(tags.contains(needle), "{tags}");
    }
}

/// The tags are put on again after whatever makes rows or brings an answer, as its last step: a
/// write of some other allergy re-makes every row, and must not take a tag away.
#[test]
fn the_tags_are_drawn_last_after_every_redraw() {
    for (script, name) in [
        (NOTES_JS, "renderNotes"),
        (ALLERGIES_JS, "renderAllergies"),
        (STATUS_JS, "showRecordStatus"),
    ] {
        let last = js_fn(script, name).lines().last().expect("a last line");
        assert!(last.starts_with("  tagRows();"), "{name} ends in {last}");
    }
    for (name, line) in [
        ("lineItem", "line"),
        ("noneItem", "none"),
        ("withdrawnItem", "withdrawn"),
    ] {
        let item = js_fn(ALLERGIES_JS, name);
        let shown = format!("\n  li.dataset.shown = {line}.shown_ids.join(\" \");");
        assert!(item.contains(&shown), "{item}");
    }
}

/// Withdraw has the shape every act of this window has: nothing while a draft is open or an act is
/// in flight; the strip's credential, cleared on both ways out; what happened said in the panel;
/// and in the bottom line (`refresh` says its lead only when it has something to add to it); then
/// the chart read again on every path, an outcome NOT known (#814) included.
#[test]
fn a_withdraw_is_one_act_and_reads_the_chart_again() {
    let press = js_fn(STATUS_JS, "withdrawMoveOf");
    let gate = position(press, "if (noteDraft !== null || signInFlight()) return;");
    let act = position(press, "void chartAct(async () => {");
    let sent = position(press, "await invoke(\"withdraw_reattribution\", {");
    let signed = position(press, "clearSigner(true);");
    let caught = position(press, "} catch (failure) {");
    let said = position(press, "sayInPanel(said);");
    let line = position(press, "say(said);");
    let reread = position(press, "await refresh(said, behind);");
    assert!(gate < act && act < sent && sent < signed && signed < caught);
    assert!(caught < said && said < line && line < reread, "{press}");
    assert!(press.contains("}, \"record-status-said\");"), "{press}");
    for sent in [
        "patientId: patient,",
        "moveId: item.move_id,",
        "credential: signerCredential(),",
        "behind = report.behind_the_record;",
    ] {
        assert!(press.contains(sent), "{press}");
    }
    assert!(press[caught..].contains("clearSigner();"), "{press}");
    assert!(
        press[caught..].contains("behind = behindTheRecord(failure);"),
        "{press}"
    );
    assert_eq!(press[act..reread].matches("return").count(), 0, "{press}");
}

/// Withdraw is down while a draft is open or an act is in flight, and comes back when either ends:
/// the act's own re-read is drawn while that act is still in flight, so without the wait the
/// button it drew down would stay down.
#[test]
fn withdraw_is_down_while_it_could_do_nothing() {
    let sync = js_fn(STATUS_JS, "syncStatusButtons");
    assert!(
        sync.contains("button.disabled = noteDraft !== null || signInFlight();"),
        "{sync}"
    );
    assert!(
        sync.contains("if (signInFlight()) void signsSettled().then(syncStatusButtons);"),
        "{sync}"
    );
    for (script, caller) in [(STATUS_JS, "drawPanel"), (NOTES_JS, "showEditor")] {
        assert!(
            js_fn(script, caller).contains("\n  syncStatusButtons();"),
            "{caller} asks again"
        );
    }
}

/// The chart changed: nothing of the last one's status is on screen, or can still arrive.
#[test]
fn a_chart_change_takes_the_status_down() {
    assert!(js_fn(MAIN_JS, "clearChart").contains("\n  clearRecordStatus();"));
    let clear = js_fn(STATUS_JS, "clearRecordStatus");
    for step in [
        "\n  statusRevision += 1;",
        "\n  closeRecordStatus(false);",
        "\n  showRecordStatus(null);",
    ] {
        assert!(clear.contains(step), "{clear}");
    }
    let close = js_fn(STATUS_JS, "closeRecordStatus");
    assert!(
        close.contains("\n  el(\"record-status-panel\").hidden = true;"),
        "{close}"
    );
    assert!(
        close.contains("\n  setMessage(el(\"record-status-said\"), \"\");"),
        "an outcome goes with the panel: {close}"
    );
}

/// Every chart read and every note act reads the status (`refresh` calls `readNotes`), and so does
/// an allergy act that signed, or that failed in this window and may have: those re-read only their
/// own list. The last answer stays while it is read.
#[test]
fn the_status_is_read_with_the_chart_and_after_every_act() {
    let notes = js_fn(NOTES_JS, "readNotes");
    let first = notes.lines().nth(1).expect("a first statement");
    assert!(
        first.trim().starts_with("void readRecordStatus(patient);"),
        "{notes}"
    );
    for (caller, indent) in [("afterSigned", "\n  "), ("pressOnce", "\n    ")] {
        let act = js_fn(ALLERGIES_JS, caller);
        let gate = format!("{indent}if (patient !== displayedPatient) return;");
        let read = format!("{indent}void readRecordStatus(patient);");
        assert!(position(act, &gate) < position(act, &read), "{act}");
    }
    let read = js_fn(STATUS_JS, "readRecordStatus");
    assert!(!read.contains("recordStatus = null"), "{read}");
}

/// Review Focus 5: a redraw keeps focus on the same button of the same item, else that item, else
/// the heading, and touches focus only when it was on an item. Escape closes only from inside.
#[test]
fn focus_is_never_lost_to_the_page() {
    let draw = js_fn(STATUS_JS, "drawPanel");
    let held = position(draw, "panel.contains(active)");
    let drawn = position(draw, "drawItems(\"attention\"");
    let kept = position(draw, "if (from !== null) focusItem(");
    assert!(held < drawn && drawn < kept, "{draw}");
    let focus = js_fn(STATUS_JS, "focusItem");
    assert!(
        focus.contains("[button, li, el(\"record-status-heading\")]"),
        "{focus}"
    );
    let escape = js_fn(STATUS_JS, "onStatusKey");
    assert!(
        escape.contains("event.key !== \"Escape\" || event.defaultPrevented"),
        "{escape}"
    );
    assert!(escape.contains("closeRecordStatus(true);"), "{escape}");
    assert!(!STATUS_JS.contains("document.addEventListener(\"keydown\""));
}

/// A button that had focus and can keep it no longer (Withdraw down while its act runs, a "Go to"
/// whose entry left the screen) hands it to its item: Escape must still close the panel from there.
#[test]
fn a_button_that_goes_down_hands_its_focus_to_its_item() {
    let sync = js_fn(STATUS_JS, "syncStatusButtons");
    let had = position(
        sync,
        "\n    const focused = document.activeElement === button;",
    );
    let down = position(sync, "button.disabled = ");
    let hidden = position(sync, "button.hidden = ");
    let rescued = position(
        sync,
        "\n    if (focused && (button.disabled || button.hidden)) button.closest(\"li\").focus();",
    );
    assert!(had < down && down < hidden && hidden < rescued, "{sync}");
}

/// The light says aloud whether its panel is open.
#[test]
fn the_light_says_whether_its_panel_is_open() {
    for (name, open) in [("openRecordStatus", "true"), ("closeRecordStatus", "false")] {
        let says =
            format!("\n  el(\"record-status\").setAttribute(\"aria-expanded\", \"{open}\");");
        assert!(js_fn(STATUS_JS, name).contains(&says), "{name}");
    }
}

/// "Go to the entry": the row is looked up at the press (every read re-makes the rows), then the
/// panel closes, because it lies over the lists, and only then does the entry's tab open on it.
#[test]
fn go_to_looks_up_closes_and_then_opens_the_tab() {
    let go = js_fn(STATUS_JS, "goToEntry");
    let row = position(go, "\n  const row = rowHolding(item.go_to);");
    let none = position(go, "\n  if (row === null) return;");
    let close = position(go, "\n  closeRecordStatus(false);");
    let open = position(go, "\n  focusInTab(row);");
    assert!(row < none && none < close && close < open, "{go}");
}

/// The dashboard clips what overflows it, and its lowest height is measured from the heads
/// (`dashMinPercent`): the panel is out of the flow, over the page, and scrolls on its own. Its
/// place goes through the style object (the content policy refuses a `style` attribute).
#[test]
fn the_panel_lies_over_the_page() {
    let rule = css_rule("#record-status-panel");
    for needs in [
        "position: fixed;",
        "overflow: auto;",
        "overflow-wrap: anywhere;",
        "box-sizing: border-box;",
    ] {
        assert!(rule.contains(needs), "{rule}");
    }
    let place = js_fn(STATUS_JS, "placePanel");
    for set in ["style.top = ", "style.left = ", "style.maxHeight = "] {
        assert!(place.contains(set), "{place}");
    }
    assert!(!STATUS_JS.contains("setAttribute(\"style\""));
    // Below the whole head: the name is the wrong-chart affordance, in sight while a button of the
    // panel is pressed. And the light floats: a column of its own broke names mid-word.
    assert!(place.contains("light.closest(\".dash-head\").getBoundingClientRect().bottom"));
    assert!(css_rule("#record-status").contains("float: right;"));
}

/// The drift guard (`commands::tests::fields_read_in`): every field record_status.js reads is one
/// Rust sends. A renamed `doubt` would read `undefined`, and a doubted record would say nothing.
#[test]
fn record_status_js_reads_no_field_the_backend_does_not_send() {
    use crate::notes::NoteSignReport;
    use crate::record_status::view::{ItemView, RecordStatusView, TagView};
    let view = serde_json::to_value(RecordStatusView {
        state: "red",
        count: 1,
        spoken: "s".into(),
        doubt: None,
        attention: vec![ItemView {
            key: "k".into(),
            tone: "red",
            words: "w".into(),
            settle: None,
            reason: None,
            move_id: None,
            can_withdraw: false,
            go_to: vec![],
            go_to_label: "l",
        }],
        moved: vec![],
        tags: vec![TagView {
            event_id: "e".into(),
            item: "k".into(),
        }],
        allergy_alert: None,
    })
    .unwrap();
    let report = serde_json::to_value(NoteSignReport {
        text: "t".into(),
        behind_the_record: None,
    })
    .unwrap();
    for (binding, sent) in [
        ("view", &view),
        ("item", &view["attention"][0]),
        ("report", &report),
        ("tag", &view["tags"][0]),
    ] {
        let available = sent.as_object().expect("an object");
        let read = fields_read_in(STATUS_JS, binding);
        assert!(!read.is_empty(), "record_status.js reads `{binding}`");
        for field in read {
            assert!(
                available.contains_key(&field),
                "record_status.js reads `{binding}.{field}`, not sent"
            );
        }
    }
}
