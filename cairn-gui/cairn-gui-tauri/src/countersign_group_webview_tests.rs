//! Reattribution slice 5c-3 (#1302): an opened group of the countersigner's tray and its presses
//! (`countersign_group.js`). As `countersign_tray_webview_tests.rs`, each guard reads the script's
//! source and pins the ORDER or the CHOICE a property is; the order of steps inside the Rust
//! commands is pinned by `countersign_tray/act_tests.rs`.
use crate::source_guard::{in_order, js_fn, position};

const GROUP_JS: &str = include_str!("../src-ui/countersign_group.js");
const INDEX_HTML: &str = include_str!("../src-ui/index.html");
const TRAY_JS: &str = include_str!("../src-ui/countersign_tray.js");

/// Loaded before countersign_tray.js, which calls into it.
#[test]
fn the_script_loads_before_the_tray() {
    in_order(
        INDEX_HTML,
        &[
            "<script src=\"countersign_group.js\"></script>",
            "<script src=\"countersign_tray.js\"></script>",
        ],
    );
}

/// A group is a `<details>` whose summary is Rust's, with Rust's care mark; it carries the ids of
/// its moves (how a press and the light's button find it) and reads only when opened.
#[test]
fn a_group_is_a_details_that_reads_when_opened() {
    let item = js_fn(GROUP_JS, "groupItem");
    for line in [
        "cell(\"summary\", group.summary)",
        "if (group.care_mark) summary.append(cell(\"strong\", \" · \" + group.care_mark));",
        "summary.id = groupSummaryId(group.key);",
        "details.dataset.moves = group.moves.map((move) => move.move_id).join(\" \");",
        "chartLine(\"From:\", group.from), chartLine(\"To:\", group.to)",
        "labelled(\"Basis:\", group.basis)",
        "if (group.reason !== null) details.append(labelled(\"Why:\", group.reason));",
        "if (details.open) void loadGroup(group, details, box);",
    ] {
        assert!(item.contains(line), "{line} in {item}");
    }
    // The floor's reasons for care come with the opened read, each in an element of its own.
    let drawn = js_fn(GROUP_JS, "drawnGroup");
    assert!(drawn.contains("detail.care.map((reason) => cell(\"li\", reason))"));
    assert!(
        drawn.contains("\"Needs particular care because:\""),
        "{drawn}"
    );
    assert!(!GROUP_JS.contains("Tier 3"), "the script words a tier");
}

/// #752: the box's counter is bumped and the box emptied before the read; a stale answer, or one
/// for a group no longer on the page, is dropped before anything is drawn or said.
#[test]
fn the_group_read_is_ordered_and_a_stale_answer_is_dropped() {
    let load = js_fn(GROUP_JS, "loadGroup");
    in_order(
        load,
        &[
            "box.dataset.revision = String(revision);",
            "box.replaceChildren();",
            "await invoke(\"countersign_group_detail\", { moveIds",
            "if (String(revision) !== box.dataset.revision || !box.isConnected) return;",
            "setMessage(el(\"countersign-tray-outcome\"), failureText(failed));",
            "drawnGroup(group, detail)",
        ],
    );
}

/// A `stale` refusal of the read is said on the outcome line, then the tray is read again.
#[test]
fn a_stale_refusal_of_the_read_is_said_then_the_tray_reread() {
    let load = js_fn(GROUP_JS, "loadGroup");
    let stale = &load[position(
        load,
        "if (failed && failed.retry && failed.retry.after_reread) {",
    )..];
    in_order(
        stale,
        &[
            "setMessage(el(\"countersign-tray-outcome\"), failureText(failed));",
            "await refreshCountersignTray();",
            "return;",
        ],
    );
}

/// A group whose read failed (or cannot be drawn) shows Rust's words as they come, then each move
/// from the LIST with a Decline of its own: no tick box, no Countersign.
#[test]
fn an_unread_group_keeps_a_decline_per_entry() {
    let load = js_fn(GROUP_JS, "loadGroup");
    assert!(
        load.contains("unreadGroup(group, failureText(failed))"),
        "{load}"
    );
    assert!(load.contains("console.error(failure)"), "{load}");
    let unread = js_fn(GROUP_JS, "unreadGroup");
    for line in [
        "cell(\"p\", text)",
        "cell(\"p\", entryWords(move))",
        "...moveWords(move)",
        "ownDecline(group, move)",
    ] {
        assert!(unread.contains(line), "{line} in {unread}");
    }
    assert!(!unread.contains("checkbox") && !unread.contains("Countersign"));
}

/// Fewer moves still wait than the list named: Rust's sentence for it is said on the outcome line,
/// the tray is read again, and the group is opened again, so that the sentence's "has been read
/// again" is true.
#[test]
fn a_vanished_move_is_said_then_reread_then_reopened() {
    let load = js_fn(GROUP_JS, "loadGroup");
    let gone = &load[position(load, "if (detail.gone) {")..];
    in_order(
        gone,
        &[
            "setMessage(el(\"countersign-tray-outcome\"), detail.gone);",
            "await refreshCountersignTray();",
            "if (!afterGone) await reopenGroup(moveIds, true);",
            "return;",
        ],
    );
    assert!(
        position(load, "if (detail.gone) {") < position(load, "drawnGroup(group, detail)"),
        "{load}"
    );
}

/// At most once: the reopened group is marked before it opens, and its read takes the mark off
/// before asking, so a second disagreement is said and read but opens nothing.
#[test]
fn a_vanished_move_reopens_the_group_at_most_once() {
    in_order(
        js_fn(GROUP_JS, "loadGroup"),
        &[
            "const afterGone = details.dataset.afterGone === \"true\";",
            "delete details.dataset.afterGone;",
            "await invoke(\"countersign_group_detail\"",
        ],
    );
    in_order(
        js_fn(GROUP_JS, "reopenGroup"),
        &[
            "if (afterGone) details.dataset.afterGone = \"true\";",
            "details.open = true;",
        ],
    );
    assert_eq!(GROUP_JS.matches("reopenGroup(moveIds, true)").count(), 1);
}

/// A chart that has left empties the charts `open_chart` will open, so the "To" line's Open under
/// the outcome goes with it (it would be refused, unseen with the tray closed); the words stay.
#[test]
fn a_left_chart_takes_the_outcomes_open_button() {
    const LEAVE_JS: &str = include_str!("../src-ui/leave_chart.js");
    in_order(
        js_fn(LEAVE_JS, "leaveChart"),
        &[
            "invoke(\"close_chart\")",
            "return false;",
            "el(\"countersign-tray-outcome\").querySelectorAll(\"button\")) button.remove();",
            "return true;",
        ],
    );
}

/// Tick boxes only in a group of more than one, on entries that may be countersigned, ticked
/// unless this page's user unticked it; an entry that may not has its reason and its own Decline.
#[test]
fn an_entry_has_a_tick_box_or_a_reason_and_its_own_decline() {
    let item = js_fn(GROUP_JS, "entryItem");
    for line in [
        "if (!group.single && entry.can_countersign)",
        "box.type = \"checkbox\";",
        "box.checked = !countersignUnticked.has(move.move_id);",
        "box.value = move.move_id;",
        "document.createElement(\"label\")",
        "if (!entry.can_countersign) li.append(cell(\"p\", entry.blocked), ownDecline(group, move));",
        "entry.parts.map(drawnPart)",
    ] {
        assert!(item.contains(line), "{line} in {item}");
    }
    // A medication line: its parts, then the named lead and lines, then the dose statement.
    in_order(
        item,
        &[
            "entry.parts.map(drawnPart)",
            "entry.named_lead",
            "entry.named.map((line) => cell(\"li\", line))",
            "move.dose",
        ],
    );
    // The time is when THIS node recorded the move: "recorded here", never "filed" (#1311).
    assert!(js_fn(GROUP_JS, "entryWords").contains("\" · recorded here \" + move.filed"));
    assert!(!GROUP_JS.contains(" · filed "));
    let part = js_fn(GROUP_JS, "drawnPart");
    for field in [
        "for (const value of [part.when, part.byline]) if (value) li.append(cell(\"p\", value));",
        "cell(\"p\", part.text, { class: \"note-text\" })",
        "part.earlier.map((earlier) => cell(\"p\", earlier))",
    ] {
        assert!(part.contains(field), "{part}");
    }
}

/// A group of one says Countersign and Decline (the single decline); a larger one carries the
/// number ticked on both buttons, and both are down at none.
#[test]
fn the_group_buttons_follow_the_ticks() {
    let acts = js_fn(GROUP_JS, "groupActs");
    for line in [
        "if (!detail.entries.some((entry) => entry.can_countersign)) return [];",
        "actButton(\"Countersign\", group.key,",
        "actButton(\"Decline\", group.key,",
        "invoke(\"countersign_waiting_moves\", { moves, care: detail.care, credential })",
        "invoke(\"decline_waiting_move\", { moveId: group.key, credential })",
        "invoke(\"decline_waiting_moves\", { moveIds: ids, credential })",
        "countersign.textContent = \"Countersign \" + n;",
        "decline.textContent = \"Decline \" + n;",
        "countersign.dataset.none = decline.dataset.none = String(n === 0);",
    ] {
        assert!(acts.contains(line), "{line} in {acts}");
    }
}

/// ONLY the ticked entries are signed or declined: the selection takes the checked boxes alone,
/// both presses send exactly that selection, and a changed box is recorded, then recounted.
#[test]
fn only_the_ticked_entries_are_pressed() {
    let acts = js_fn(GROUP_JS, "groupActs");
    for line in [
        "const boxes = [...entries.querySelectorAll(\"input[type=checkbox]\")];",
        "const ticked = () => (group.single ? [group.key] : boxes.filter((box) => box.checked).map((box) => box.value));",
        "pressGroupAct(ids, (credential) => invoke(\"countersign_waiting_moves\", { moves, care: detail.care, credential }), group.to);",
        ": (credential) => invoke(\"decline_waiting_moves\", { moveIds: ids, credential });",
        "pressGroupAct(ids, send);",
    ] {
        assert!(acts.contains(line), "{line} in {acts}");
    }
    assert_eq!(acts.matches("const ids = ticked();").count(), 2, "{acts}");
    let change = &acts[position(acts, "box.addEventListener(\"change\", () => {")..];
    let change = &change[..position(change, "\n    });")];
    in_order(
        change,
        &[
            "if (box.checked) countersignUnticked.delete(box.value);",
            "else countersignUnticked.add(box.value);",
            "count();",
        ],
    );
}

/// Unticks live in one set for as long as the tray is open, whatever is redrawn, and go with it.
#[test]
fn unticks_live_as_long_as_the_tray_is_open() {
    assert!(GROUP_JS.contains("const countersignUnticked = new Set();"));
    assert!(!GROUP_JS.contains("dataset.unticked"));
    let toggle = &TRAY_JS[position(
        TRAY_JS,
        "el(\"countersign-tray\").addEventListener(\"toggle\", () => {",
    )..];
    assert!(
        toggle.contains("else countersignUnticked.clear();"),
        "{toggle}"
    );
    assert_eq!(TRAY_JS.matches("countersignUnticked.clear()").count(), 1);
}

/// While a press is in flight every act button and tick box, drawn before it or during it, is
/// down; they come back when the press has settled, however it ended.
#[test]
fn a_press_in_flight_holds_every_group_down() {
    let down = js_fn(GROUP_JS, "setDown");
    assert!(
        down.contains(
            "control.disabled = countersignPressInFlight || control.dataset.none === \"true\";"
        ),
        "{down}"
    );
    let sync = js_fn(GROUP_JS, "syncCountersignActs");
    assert!(
        sync.contains("el(\"countersign-tray-list\").querySelectorAll(\".countersign-act, input[type=checkbox]\")) setDown(control);"),
        "{sync}"
    );
    assert!(js_fn(GROUP_JS, "entryItem").contains("setDown(box);"));
    assert!(js_fn(GROUP_JS, "actButton").contains("setDown(button);"));
    assert!(js_fn(GROUP_JS, "groupActs").contains("setDown(countersign);\n    setDown(decline);"));
    in_order(
        js_fn(GROUP_JS, "pressGroupAct"),
        &[
            "countersignPressInFlight = true;",
            "syncCountersignActs();",
            "try {",
            "await reopenGroup(ticked);",
            "} finally {",
            "countersignPressInFlight = false;\n      syncCountersignActs();",
        ],
    );
}

/// After a countersign answer the outcome names the "To" chart, with Open, by the helper the group
/// draws it with: the check's words point at it, and the re-read takes the group away. A decline
/// and a refusal carry none.
#[test]
fn a_countersigns_outcome_names_the_to_chart() {
    let press = js_fn(GROUP_JS, "pressGroupAct");
    in_order(
        press,
        &[
            "arrivedCheck(report)",
            "...(report && to ? [chartLine(\"To:\", to)] : []),",
        ],
    );
    assert_eq!(GROUP_JS.matches("group.to);").count(), 1);
    let own = js_fn(GROUP_JS, "ownDecline");
    assert!(own.contains("pressGroupAct([move.move_id], send)"), "{own}");
}

/// Each ticked move goes with exactly the `shown` its entry carried; the page builds neither.
#[test]
fn a_press_sends_what_rust_sent() {
    let acts = js_fn(GROUP_JS, "groupActs");
    assert!(
        acts.contains(
            "const moves = ids.map((moveId) => ({ moveId, shown: shownOf.get(moveId) }));"
        ),
        "{acts}"
    );
    assert!(
        acts.contains("detail.entries.map((entry) => [entry.move_id, entry.shown])"),
        "{acts}"
    );
}

/// An entry's own Decline is the single decline.
#[test]
fn an_own_decline_is_the_single_decline() {
    let own = js_fn(GROUP_JS, "ownDecline");
    assert!(
        own.contains("invoke(\"decline_waiting_move\", { moveId: move.move_id, credential })"),
        "{own}"
    );
}

/// Every act button is a real button described by its group's summary (an entry's own Decline
/// also by its entry's words, or three "Decline"s would sound alike).
#[test]
fn each_act_button_is_described_by_its_groups_summary() {
    let button = js_fn(GROUP_JS, "actButton");
    assert!(button
        .contains("cell(\"button\", label, { type: \"button\", class: \"countersign-act\" })"));
    assert!(button.contains("button.setAttribute(\"aria-describedby\", described);"));
    assert!(button.contains("const described = [groupSummaryId(key), ...alsoBy].join(\" \");"));
}

/// A press is ONE act in flight with the strip's credential, cleared both ways out; the group's
/// buttons and tick boxes are down while it runs. Rust's sentence, reasons and check go on the
/// outcome line, then the tray is read again, then after a refusal the group is opened again.
#[test]
fn a_press_is_one_act_in_flight_and_rereads_after_saying() {
    let press = js_fn(GROUP_JS, "pressGroupAct");
    assert!(press.contains("void chartAct(async () => {"), "{press}");
    assert!(
        press.contains("}, \"countersign-tray-outcome\");"),
        "{press}"
    );
    in_order(
        press,
        &[
            "await send(signerCredential());",
            "clearSigner(true);",
            "} catch (failure) {",
            "clearSigner();",
            "outcome.replaceChildren(",
            "await refreshCountersignTray();",
            "if (!report) await reopenGroup(ticked);",
            "return [said, ...reasons].join(\" \");",
        ],
    );
    assert!(press.contains("arrivedCheck(report)"), "{press}");
}

/// The check after a countersign: each lead only over a list that is not empty, each medicine,
/// warning and note in an element of its own.
#[test]
fn the_check_is_drawn_under_rusts_leads() {
    let check = js_fn(GROUP_JS, "arrivedCheck");
    for line in [
        "if (!check) return [];",
        "if (check.found.length > 0)",
        "report.check_lead",
        "cell(\"span\", found.drug,",
        "found.warnings.map((warning) => cell(\"span\", warning,",
        "if (check.unchecked.length > 0)",
        "report.unchecked_lead",
        "check.notes.map((note) => cell(\"p\", note))",
    ] {
        assert!(check.contains(line), "{line} in {check}");
    }
}

/// After a refusal the group that held what was sent is opened again, once the list has landed.
#[test]
fn a_refused_press_opens_the_group_again() {
    let reopen = js_fn(GROUP_JS, "reopenGroup");
    in_order(
        reopen,
        &[
            "await newestCountersignList();",
            "moveIds.map(groupHolding).find(Boolean)",
            "details.open = true;",
        ],
    );
}
