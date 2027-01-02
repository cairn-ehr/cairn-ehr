//! Reattribution slices 5b-1 (#1301) and 5c-3 (#1302): the countersigner's tray at the front door,
//! its list and its opening and re-reading (`countersign_tray.js`). An opened group and its presses
//! are `countersign_group.js`'s, guarded by `countersign_group_webview_tests.rs`.
//!
//! The window's scripts have no test rig (no npm or bundler, by design), so, like
//! `move_sheet_webview_tests.rs`, each guard reads the script's source (`crate::source_guard`)
//! and pins the ORDER or the CHOICE a property is.
use crate::source_guard::{js_fn, position};

const TRAY_JS: &str = include_str!("../src-ui/countersign_tray.js");
const WORKLIST_JS: &str = include_str!("../src-ui/worklist.js");
const INDEX_HTML: &str = include_str!("../src-ui/index.html");
const GROUP_JS: &str = include_str!("../src-ui/countersign_group.js");

/// A peer's text (a patient's name, a recorded value, the mover's reason) is only ever set as
/// text: neither script parses markup.
#[test]
fn nothing_is_drawn_as_markup() {
    for markup in [
        "innerHTML",
        "outerHTML",
        "insertAdjacentHTML",
        "document.write",
    ] {
        for (name, js) in [
            ("countersign_tray.js", TRAY_JS),
            ("countersign_group.js", GROUP_JS),
        ] {
            assert!(!js.contains(markup), "{name} uses {markup}");
        }
    }
}

/// After worklist.js, whose `refreshTray` calls into this script, and before funnel.js, whose
/// `boot()` calls `refreshTray` (load order, never a typeof guard).
#[test]
fn the_script_loads_after_the_worklist_and_before_the_funnel() {
    let at = |name: &str| position(INDEX_HTML, &format!("<script src=\"{name}\"></script>"));
    let tray = at("countersign_tray.js");
    assert!(at("worklist.js") < tray && tray < at("funnel.js"));
}

/// The tray sits below the duplicate tray, with the ids the script draws into.
#[test]
fn the_markup_is_below_the_duplicate_tray() {
    let below = position(INDEX_HTML, "id=\"duplicate-tray-more\"");
    for id in [
        "countersign-tray-status",
        "countersign-tray",
        "countersign-tray-summary",
        "countersign-tray-error",
        "countersign-tray-list",
        "countersign-tray-outcome",
    ] {
        assert!(
            position(INDEX_HTML, &format!("id=\"{id}\"")) > below,
            "{id}"
        );
    }
}

/// Every return to the front door re-reads this tray too.
#[test]
fn the_front_door_refresh_reads_this_tray() {
    assert!(js_fn(WORKLIST_JS, "refreshTray").contains("refreshCountersignTray();"));
}

/// #752, as worklist.js: each read bumps its counter BEFORE its await and drops a stale answer
/// AFTER it, before drawing; the list is emptied when a read starts; an open tray's list is made
/// stale and emptied before the count's await, so an older list answer cannot redraw it.
#[test]
fn the_reads_are_ordered_and_a_stale_list_never_returns() {
    let refresh = js_fn(TRAY_JS, "refreshCountersignTray");
    let count = position(refresh, "await invoke(\"countersign_tray_count\")");
    assert!(position(refresh, "++countersignCountRevision") < count);
    let open = &refresh[..count];
    let open = &open[position(open, "if (el(\"countersign-tray\").open)")..];
    assert!(
        position(open, "countersignListRevision += 1;") < position(open, "clearCountersignList();"),
        "{refresh}"
    );
    assert!(
        position(
            refresh,
            "if (revision !== countersignCountRevision) return;"
        ) > count
    );

    let load = js_fn(TRAY_JS, "readCountersignList");
    let read = position(load, "await invoke(\"countersign_tray_list\")");
    assert!(position(load, "++countersignListRevision") < read, "{load}");
    assert!(position(load, "clearCountersignList();") < read, "{load}");
    let dropped = position(load, "if (revision !== countersignListRevision) return;");
    assert!(
        dropped > read && dropped < position(load, ".map(groupItem)"),
        "{load}"
    );
    assert!(load.contains("console.error(failure)"), "{load}");
}

/// The newest list read is remembered, so the light's button can wait for the one that counts:
/// a read overtaken by a newer one draws nothing.
#[test]
fn the_newest_list_read_can_be_awaited() {
    let load = js_fn(TRAY_JS, "loadCountersignTray");
    assert!(
        load.contains("countersignListRead = readCountersignList();"),
        "{load}"
    );
    let newest = js_fn(TRAY_JS, "newestCountersignList");
    assert!(
        newest.contains("while (read !== countersignListRead);"),
        "{newest}"
    );
}

/// Opening the tray reads its list.
#[test]
fn opening_the_tray_reads_the_list() {
    let toggle = &TRAY_JS[position(
        TRAY_JS,
        "el(\"countersign-tray\").addEventListener(\"toggle\"",
    )..];
    assert!(toggle.contains("void loadCountersignTray();"));
}

/// A peer's reason follows the window's own label in an element of its own.
#[test]
fn the_reason_is_its_own_element_after_a_label() {
    assert!(js_fn(GROUP_JS, "groupItem").contains("labelled(\"Why:\", group.reason)"));
    assert!(js_fn(GROUP_JS, "moveWords").contains("labelled(\"Why:\", move.reason)"));
    let labelled = js_fn(TRAY_JS, "labelled");
    assert!(
        labelled.contains("p.append(cell(\"span\", label + \" \"), cell(\"span\", value));"),
        "{labelled}"
    );
}

/// The outcome line is NOT inside the tray's <details>: settling the last move hides the tray,
/// and the sentence saying what happened must survive that (as the duplicate tray's status line).
#[test]
fn the_outcome_survives_the_tray_hiding() {
    let open = position(INDEX_HTML, "<details id=\"countersign-tray\"");
    let close = open + position(&INDEX_HTML[open..], "</details>");
    let outcome = position(INDEX_HTML, "id=\"countersign-tray-outcome\"");
    assert!(
        outcome < open || outcome > close,
        "the outcome is inside the tray"
    );
}

/// Each patient's line opens that chart through funnel.js's `openChart` (the list admitted it),
/// disabled while a registration saves, as the duplicate tray's Review is.
#[test]
fn each_chart_line_opens_its_chart() {
    let line = js_fn(TRAY_JS, "chartLine");
    assert!(line.contains("openButton(chart.patient_id)"), "{line}");
    let open = js_fn(TRAY_JS, "openButton");
    assert!(
        open.contains("await openChart(patientId, \"countersign-tray-error\");"),
        "{open}"
    );
    assert!(
        open.contains("open.dataset.candidate = \"true\";"),
        "{open}"
    );
    assert!(open.contains("open.disabled = registering;"), "{open}");
}
