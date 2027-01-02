//! Reattribution slice 5c-1 (#1302): what the status answer draws from its lists, as source guards
//! (`record_status_webview_tests.rs` holds the rest, and says why they read the source): both lists
//! of the panel, the one tag an entry keeps in the panes, and the two lines said among the
//! dashboard's alerts without a press.
//!
//! Every line a clinician's warning depends on is matched with its newline and indent, so the same
//! line commented out does not satisfy its guard.
use crate::source_guard::{js_const, js_fn, position};

const STATUS_JS: &str = include_str!("../src-ui/record_status.js");
const NOTES_JS: &str = include_str!("../src-ui/notes.js");
const DASHBOARD_JS: &str = include_str!("../src-ui/dashboard.js");
const ALLERGIES_JS: &str = include_str!("../src-ui/allergies.js");
const OVERLAYS_JS: &str = include_str!("../src-ui/allergy_overlays.js");
const MAIN_JS: &str = include_str!("../src-ui/main.js");
const MED_SIGN_JS: &str = include_str!("../src-ui/med_list_sign.js");

/// Where a tag goes on its row: a table row holds only cells.
const PUT_ON: &str = "\n    (row.cells ? row.cells[0] : row).prepend(button);";

/// An answer is held, then the light, the panel with BOTH its lists, and the tags are drawn from
/// it. The second list is the only place a slip, a counted arrival or an older undone move is said:
/// it never lights the light, so nothing else would show that it was lost.
#[test]
fn an_answer_draws_the_light_and_both_lists() {
    let show = js_fn(STATUS_JS, "showRecordStatus");
    for line in [
        "\n  recordStatus = answer;",
        "\n  drawLight();",
        "\n  drawPanel();",
    ] {
        assert!(show.contains(line), "{line} in {show}");
    }
    let panel = js_fn(STATUS_JS, "drawPanel");
    for line in [
        "\n  setMessage(el(\"record-status-doubt\"), view ? view.doubt : unread);",
        "\n  drawItems(\"attention\", view ? view.attention : []);",
        "\n  drawItems(\"moved\", view ? view.moved : []);",
    ] {
        assert!(panel.contains(line), "{line} in {panel}");
    }
    let items = js_fn(STATUS_JS, "drawItems");
    for line in [
        "\n  el(\"record-status-\" + group).replaceChildren(...items.map(statusItem));",
        "\n  el(\"record-status-\" + group + \"-heading\").hidden = items.length === 0;",
    ] {
        assert!(items.contains(line), "{line} in {items}");
    }
}

/// A peer's text is never joined into a window sentence nor parsed: a reason goes through
/// `whyLine` and a move's id through `moveIdLine`, each an element of its own.
#[test]
fn a_reason_and_an_id_are_drawn_as_text() {
    let item = js_fn(STATUS_JS, "statusItem");
    let words = position(item, "\n  li.append(cell(\"p\", item.words));");
    let settle = position(
        item,
        "\n  if (item.settle !== null) li.append(cell(\"p\", item.settle));",
    );
    let why = position(item, "\n  if (item.reason !== null) li.append(whyLine(");
    let id = position(item, "\n  if (item.move_id !== null) li.append(moveIdLine(");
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

/// The one tag an entry keeps in the panes: on the row of anything the status names, in the notes,
/// the allergies and the medications, at most one on a row, the last one's gone first; and none
/// while the status was not read. A table row takes it inside its first cell. Its press opens the
/// panel at the item that says why.
#[test]
fn a_row_that_holds_a_tagged_event_carries_one_tag_which_opens_its_item() {
    let words = js_const(STATUS_JS, "MAYBE_ANOTHERS");
    assert_eq!(words, "may be another patient's");
    let rows = "\n  const rows = \"#note-list > li[data-parts], #allergy-details li[data-shown], #med-rows > tr[data-threads]\";";
    let ids =
        "\n  return (row.dataset.parts || row.dataset.shown || row.dataset.threads).split(\" \");";
    let back = "\n  const back = li && li.querySelector(\"button:not(.move-tag)\");";
    // The one line that gives a medication row its threads: without it `entryRows` finds no such
    // row, and no medication carries the tag or a "Go to it", with nothing else failing.
    let threads = "\n  tr.dataset.threads = row.threads.join(\" \");";
    for (script, name, needle) in [
        (STATUS_JS, "entryRows", rows),
        (STATUS_JS, "idsOf", ids),
        (MAIN_JS, "renderRow", threads),
        // Cancel gives focus back to the line's own first button, never to the tag before it.
        (OVERLAYS_JS, "closeOverlayRow", back),
    ] {
        assert!(js_fn(script, name).contains(needle), "{name}: {needle}");
    }
    let tags = js_fn(STATUS_JS, "tagRows");
    let steps = [
        "\n  for (const old of document.querySelectorAll(\".move-tag\")) old.remove();",
        "\n  const view = statusRead();",
        "\n  if (view === null) return;",
        "\n  for (const row of entryRows()) {",
        "\n    const tag = view.tags.find((other) => ids.includes(other.id));",
        "\n    if (!tag) continue;",
        "\n    const button = cell(\"button\", MAYBE_ANOTHERS, {",
        "\n      \"aria-label\": \"May be another patient's: see the record status\",",
        "\n    button.addEventListener(\"click\", () => openRecordStatus(tag.item));",
        PUT_ON,
    ];
    for pair in steps.windows(2) {
        assert!(
            position(tags, pair[0]) < position(tags, pair[1]),
            "`{}` must come before `{}`",
            pair[0],
            pair[1]
        );
    }
    assert_eq!(tags.matches("prepend(").count(), 1, "{tags}");
    let open = js_fn(STATUS_JS, "openRecordStatus");
    for line in [
        "\n  el(\"record-status-panel\").hidden = false;",
        "\n  else focusItem(itemKey);",
    ] {
        assert!(open.contains(line), "{line} in {open}");
    }
}

/// An answer re-makes every tag, and most come without the rows being drawn again: a tag that had
/// keyboard focus hands it to the new one on its row, without scrolling the page to it.
#[test]
fn a_tag_with_focus_hands_it_to_the_new_tag_on_its_row() {
    let tags = js_fn(STATUS_JS, "tagRows");
    let held = position(
        tags,
        "\n  const focusedRow = active && active.classList.contains(\"move-tag\") ? active.closest(\"li, tr\") : null;",
    );
    let gone = position(tags, "old.remove();");
    let drawn = position(tags, PUT_ON);
    let given = position(
        tags,
        "\n    if (row === focusedRow) button.focus({ preventScroll: true });",
    );
    assert!(held < gone && drawn < given, "{tags}");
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

/// Each of `steps` stands in function `name` of `script`, in this order.
fn in_order(script: &str, name: &str, steps: &[&str]) {
    let body = js_fn(script, name);
    let mut from = 0;
    for step in steps {
        from += position(&body[from..], step) + step.len();
    }
}

/// What affects treatment is seen without a press (the design's "What stays on the page"): an
/// allergy line waiting to arrive, in Rust's words, and a status that could not be read. Nothing
/// has failed before the first answer, nor when Rust answered "unknown" (a doubted link, which has
/// its own warning on the page): only a failed read raises the second line.
#[test]
fn a_waiting_allergy_and_an_unread_status_are_in_the_alerts() {
    assert_eq!(
        js_const(STATUS_JS, "NOT_READ_ALERT"),
        "Whether an entry here may be another patient's could not be read."
    );
    in_order(
        STATUS_JS,
        "recordAlertLines",
        &[
            "\n  if (recordStatus === null) return [];",
            "\n  const source = el(\"record-status\");",
            "\n  const view = statusRead();",
            "\n  if (view === null) {",
            "\n    const open = () => openRecordStatus(null);",
            "\n    return [{ key: \"record-status:not-read\", text: NOT_READ_ALERT, source, ambient: false, open }];",
            "\n  const waiting = view.allergy_alert;",
            "\n  if (waiting === null) return [];",
            "\n  const open = () => openRecordStatus(waiting.item);",
            "\n  return [{ key: \"record-status:\" + waiting.item, text: waiting.text, source, ambient: false, open }];",
        ],
    );
    in_order(
        DASHBOARD_JS,
        "alertLines",
        &[
            "\n  const lines = [];",
            "\n  lines.push(...recordAlertLines());",
            "\n  return lines;",
        ],
    );
}

/// The alerts follow the status: every answer, and the chart being left (`showRecordStatus(null)`),
/// draws them again. Asked for before anything is drawn from the answer, so an answer nobody could
/// draw still takes the last one's alerts down. Queued, never run: the tags are drawn after it.
#[test]
fn every_status_answer_redraws_the_alerts() {
    in_order(
        STATUS_JS,
        "showRecordStatus",
        &[
            "\n  recordStatus = answer;",
            "\n  queueDashRedraw();",
            "\n  drawLight();",
        ],
    );
    assert!(!STATUS_JS.contains("redrawDash("));
}

/// Pressed, a line that is not in a tab opens what it says to open, as it stands now: the line is
/// looked up again by its key, so the press never acts on an answer that has been replaced.
#[test]
fn an_alert_outside_the_tabs_opens_the_panel() {
    in_order(
        DASHBOARD_JS,
        "alertItem",
        &[
            "\n  button.addEventListener(\"click\", () => {",
            "\n    const now = alertLines().find((other) => other.key === line.key);",
            "\n    if (now && now.open) now.open();",
            "\n    else if (now) focusInTab(now.source);",
        ],
    );
}

/// A warning in no tab panel is never on screen in its tab, so it is said, once: `closest` finds no
/// panel for it, and reading `.hidden` of none would stop the whole dashboard's redraw.
#[test]
fn an_alert_outside_the_tabs_is_said() {
    in_order(
        DASHBOARD_JS,
        "inShowingTab",
        &[
            "\n  const panel = source.closest('[role=\"tabpanel\"]');",
            "\n  return panel !== null && !panel.hidden;",
        ],
    );
    let say = js_fn(DASHBOARD_JS, "announceAlerts");
    assert!(
        say.contains(
            "\n    (line) => !before.has(line.key) && !line.ambient && !inShowingTab(line.source),"
        ),
        "{say}"
    );
    // A second allergy on its way has the first one's words. Chromium changes nothing when a node's
    // text is set to what it already is, so nothing would be spoken: each is a new element.
    let fresh =
        "\n    say.replaceChildren(cell(\"span\", fresh.map((line) => line.text).join(\" \")));";
    assert!(say.contains(fresh), "{say}");
}

/// A medication act that signed reads the status again, and the open move sheet with it
/// (`an_open_sheet_is_read_again_with_the_chart`). Every one of them (Sign, a stat dose given or
/// struck, a version settled) draws its table through this one function. Skipped, the sheet goes on
/// saying "Not signed yet" of a line that can now move, and the line stays on the wrong chart
/// without a word.
#[test]
fn a_signed_medication_line_reads_the_status_again() {
    let signed = js_fn(MED_SIGN_JS, "drawSignedTable");
    let first = signed.lines().nth(1).expect("a first statement");
    assert_eq!(first, "  void readRecordStatus(patient);", "{signed}");
}
