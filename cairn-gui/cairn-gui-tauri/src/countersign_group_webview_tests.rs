//! Reattribution slice 5c-3 (#1302): an opened group of the countersigner's tray and its presses
//! (`countersign_group.js`). As `countersign_tray_webview_tests.rs`, each guard reads the script's
//! source and pins the ORDER or the CHOICE a property is; the order of steps inside the Rust
//! commands is pinned by `countersign_tray/act_tests.rs`.
use crate::source_guard::{in_order, js_fn, position};

const GROUP_JS: &str = include_str!("../src-ui/countersign_group.js");
const INDEX_HTML: &str = include_str!("../src-ui/index.html");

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
            "drawnGroup(group, detail, details)",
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
        load.contains("unreadGroup(group, details, failureText(failed))"),
        "{load}"
    );
    assert!(load.contains("console.error(failure)"), "{load}");
    let unread = js_fn(GROUP_JS, "unreadGroup");
    for line in [
        "cell(\"p\", text)",
        "cell(\"p\", entryWords(move))",
        "...moveWords(move)",
        "ownDecline(details, group, move)",
    ] {
        assert!(unread.contains(line), "{line} in {unread}");
    }
    assert!(!unread.contains("checkbox") && !unread.contains("Countersign"));
}

/// An entry the list names that the read did not return no longer waits: the tray is read again,
/// after the group is drawn, and nothing reopens the group.
#[test]
fn an_entry_the_read_did_not_return_rereads_once() {
    let load = js_fn(GROUP_JS, "loadGroup");
    let missing = position(
        load,
        "group.moves.some((move) => !detail.entries.some((entry) => entry.move_id === move.move_id))",
    );
    assert!(position(load, "drawnGroup(group, detail, details)") < missing);
    let after = &load[missing..];
    assert!(after.contains("await refreshCountersignTray();") && !after.contains("reopenGroup"));
}

/// Tick boxes only in a group of more than one, on entries that may be countersigned, ticked
/// unless this page's user unticked it; an entry that may not has its reason and its own Decline.
#[test]
fn an_entry_has_a_tick_box_or_a_reason_and_its_own_decline() {
    let item = js_fn(GROUP_JS, "entryItem");
    for line in [
        "if (!group.single && entry.can_countersign)",
        "box.type = \"checkbox\";",
        "box.checked = !unticked.includes(move.move_id);",
        "box.value = move.move_id;",
        "document.createElement(\"label\")",
        "if (!entry.can_countersign) li.append(cell(\"p\", entry.blocked), ownDecline(details, group, move));",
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
        "countersign.disabled = decline.disabled = n === 0;",
        "details.dataset.unticked = ",
    ] {
        assert!(acts.contains(line), "{line} in {acts}");
    }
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
            "querySelectorAll(\".countersign-act, input[type=checkbox]\")) control.disabled = true;",
            "await send(signerCredential());",
            "clearSigner(true);",
            "} catch (failure) {",
            "clearSigner();",
            "outcome.replaceChildren(",
            "await refreshCountersignTray();",
            "if (!report) await reopenGroup(ticked, unticked);",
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

/// A reopened group keeps what its reader had unticked: never ticked again behind their back.
#[test]
fn a_reopened_group_keeps_the_unticks() {
    let reopen = js_fn(GROUP_JS, "reopenGroup");
    in_order(
        reopen,
        &[
            "await newestCountersignList();",
            "moveIds.map(groupHolding).find(Boolean)",
            "details.dataset.unticked = unticked",
            "details.open = true;",
        ],
    );
}
