//! Reattribution slice 5c-3 (#1302): the light's "Show it at the front door" button and where it
//! leads (`record_status.js`'s item, `countersign_tray.js`'s `showMoveAtFrontDoor`). Beside
//! `record_status_webview_tests.rs`, which is full.
use crate::source_guard::{in_order, js_fn, position};

const STATUS_JS: &str = include_str!("../src-ui/record_status.js");
const TRAY_JS: &str = include_str!("../src-ui/countersign_tray.js");

/// Offered when Rust says a second person can settle the item, with the item's move id alone.
#[test]
fn the_button_is_offered_where_rust_says() {
    let item = js_fn(STATUS_JS, "statusItem");
    assert!(
        item.contains("\n  if (item.show_at_front_door) {\n    li.append(itemButton(item, \"front-door\", \"Show it at the front door\", () => void showMoveAtFrontDoor(item.move_id)));"),
        "{item}"
    );
}

/// Leave the chart, stop if it did not leave, wait for the tray's own re-read (it clears an open
/// list), open the tray and wait for its newest read, then the group, focused on its summary.
#[test]
fn the_steps_are_in_order() {
    let show = js_fn(TRAY_JS, "showMoveAtFrontDoor");
    in_order(
        show,
        &[
            "if (!(await findAnotherPatient())) return;",
            // An earlier press's words must not stand above the group about to be shown.
            "setMessage(el(\"countersign-tray-outcome\"), \"\");",
            "await refreshCountersignTray();",
            "await openCountersignTray();",
            "groupHolding(moveId)",
            "group.open = true;",
            ".focus();",
        ],
    );
    let open = js_fn(TRAY_JS, "openCountersignTray");
    in_order(
        open,
        &[
            "tray.addEventListener(\"toggle\"",
            "tray.open = true;",
            "await toggled;",
            "await newestCountersignList();",
        ],
    );
}

/// Review Focus 5: no group holds it (settled elsewhere), so the node's own refusal is said.
#[test]
fn a_move_no_group_holds_is_asked_for_and_its_refusal_said() {
    let show = js_fn(TRAY_JS, "showMoveAtFrontDoor");
    let ask = position(
        show,
        "invoke(\"countersign_group_detail\", { moveIds: [moveId] })",
    );
    assert!(position(show, "group.open = true;") < ask);
    assert!(
        ask < position(show, "setMessage(el(\"countersign-tray-outcome\"), said);"),
        "{show}"
    );
}
