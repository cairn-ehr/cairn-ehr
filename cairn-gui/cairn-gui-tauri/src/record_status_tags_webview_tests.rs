//! Reattribution slice 5c-1 (#1302): what the status answer draws from its lists, as source guards
//! (`record_status_webview_tests.rs` holds the rest, and says why they read the source): both lists
//! of the panel, and the one tag an entry keeps in the panes.
//!
//! Every line a clinician's warning depends on is matched with its newline and indent, so the same
//! line commented out does not satisfy its guard.
use crate::source_guard::{js_const, js_fn, position};

const STATUS_JS: &str = include_str!("../src-ui/record_status.js");
const NOTES_JS: &str = include_str!("../src-ui/notes.js");
const ALLERGIES_JS: &str = include_str!("../src-ui/allergies.js");
const OVERLAYS_JS: &str = include_str!("../src-ui/allergy_overlays.js");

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

/// The one tag an entry keeps in the panes: on the row of any event the status names, in the notes
/// and the allergies, at most one on a row, the last one's gone first; and none while the status
/// was not read. Its press opens the panel at the item that says why.
#[test]
fn a_row_that_holds_a_tagged_event_carries_one_tag_which_opens_its_item() {
    let words = js_const(STATUS_JS, "MAYBE_ANOTHERS");
    assert_eq!(words, "may be another patient's");
    let rows = "\n  return [...document.querySelectorAll(\"#note-list > li[data-parts], #allergy-details li[data-shown]\")];";
    let ids = "\n  return (row.dataset.parts || row.dataset.shown).split(\" \");";
    let back = "\n  const back = li && li.querySelector(\"button:not(.move-tag)\");";
    for (script, name, needle) in [
        (STATUS_JS, "entryRows", rows),
        (STATUS_JS, "idsOf", ids),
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
        "\n    const tag = view.tags.find((other) => ids.includes(other.event_id));",
        "\n    if (!tag) continue;",
        "\n    const button = cell(\"button\", MAYBE_ANOTHERS, {",
        "\n      \"aria-label\": \"May be another patient's: see the record status\",",
        "\n    button.addEventListener(\"click\", () => openRecordStatus(tag.item));",
        "\n    row.prepend(button);",
    ];
    for pair in steps.windows(2) {
        assert!(
            position(tags, pair[0]) < position(tags, pair[1]),
            "`{}` must come before `{}`",
            pair[0],
            pair[1]
        );
    }
    assert_eq!(tags.matches("row.prepend(").count(), 1, "{tags}");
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
        "\n  const focusedRow = active && active.classList.contains(\"move-tag\") ? active.parentElement : null;",
    );
    let gone = position(tags, "old.remove();");
    let drawn = position(tags, "\n    row.prepend(button);");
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
