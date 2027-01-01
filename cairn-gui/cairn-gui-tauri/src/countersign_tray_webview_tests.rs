//! Reattribution slice 5b-1 (#1301): the countersigner's tray at the front door
//! (`countersign_tray.js`): the list, an opened row's detail, and its acts (Countersign and
//! Decline; the order of steps inside their Rust commands is pinned by `countersign_tray/act_tests.rs`).
//!
//! The window's scripts have no test rig (no npm or bundler, by design), so, like
//! `notes_move_webview_tests.rs`, each guard reads the script's source (`crate::source_guard`)
//! and pins the ORDER or the CHOICE a property is.
use crate::source_guard::{js_fn, position};

const TRAY_JS: &str = include_str!("../src-ui/countersign_tray.js");
const WORKLIST_JS: &str = include_str!("../src-ui/worklist.js");
const INDEX_HTML: &str = include_str!("../src-ui/index.html");

/// A peer's text (a patient's name, a recorded value, the mover's reason) is only ever set as
/// text: the script parses no markup.
#[test]
fn nothing_is_drawn_as_markup() {
    for markup in [
        "innerHTML",
        "outerHTML",
        "insertAdjacentHTML",
        "document.write",
    ] {
        assert!(
            !TRAY_JS.contains(markup),
            "countersign_tray.js uses {markup}"
        );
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

    let load = js_fn(TRAY_JS, "loadCountersignTray");
    let read = position(load, "await invoke(\"countersign_tray_list\")");
    assert!(position(load, "++countersignListRevision") < read, "{load}");
    assert!(position(load, "clearCountersignList();") < read, "{load}");
    let dropped = position(load, "if (revision !== countersignListRevision) return;");
    assert!(
        dropped > read && dropped < position(load, ".map(waitingMoveItem)"),
        "{load}"
    );
    assert!(load.contains("console.error(failure)"), "{load}");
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

/// The reason follows the window's own "Why:" label in an element of its own.
#[test]
fn the_reason_is_its_own_element_after_a_label() {
    assert!(js_fn(TRAY_JS, "waitingMoveItem").contains("labelled(\"Why:\", row.reason)"));
    let labelled = js_fn(TRAY_JS, "labelled");
    assert!(labelled.contains("cell(\"span\", value)"), "{labelled}");
}

/// The care mark is Rust's, read from the view: the script words no tier of its own. Each of the
/// floor's reasons is its own element after the window's label, and the basis follows its label.
#[test]
fn the_care_mark_and_reasons_are_drawn_from_the_view() {
    let item = js_fn(TRAY_JS, "waitingMoveItem");
    assert!(item.contains("if (row.care_mark)"), "{item}");
    assert!(
        item.contains("row.care.map((reason) => cell(\"li\", reason))"),
        "{item}"
    );
    assert!(
        item.contains("\"Needs particular care because:\""),
        "{item}"
    );
    assert!(item.contains("labelled(\"Basis:\", row.basis)"), "{item}");
    assert!(!TRAY_JS.contains("Tier 3"), "the script words a tier");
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

/// An opened row reads what moves then, never before: the read is the node's, now.
#[test]
fn an_opened_row_reads_its_detail() {
    let item = js_fn(TRAY_JS, "waitingMoveItem");
    assert!(
        item.contains("if (details.open) void loadMoveDetail(row.move_id, box);"),
        "{item}"
    );
}

/// #752 for the detail: the box's own counter is bumped and the box emptied BEFORE the read's
/// await, and a stale answer is dropped AFTER it, before anything is drawn.
#[test]
fn the_detail_read_is_ordered_and_a_stale_answer_is_dropped() {
    let load = js_fn(TRAY_JS, "loadMoveDetail");
    let read = position(
        load,
        "await invoke(\"countersign_move_detail\", { moveId })",
    );
    let bumped = position(load, "box.dataset.revision = String(revision);");
    assert!(bumped < position(load, "box.replaceChildren();") && bumped < read);
    assert!(position(load, "box.replaceChildren();") < read, "{load}");
    let dropped = position(
        load,
        "if (String(revision) !== box.dataset.revision) return;",
    );
    assert!(
        dropped > read && dropped < position(load, "detail.parts.map(drawnPart)"),
        "{load}"
    );
}

/// A detail whose parts cannot be drawn (a payload this script does not know) says so in the row,
/// with Decline alone, as the list's own guard does: never an opened row with no parts, no reason
/// and no acts.
#[test]
fn a_detail_that_cannot_be_drawn_says_so_and_offers_decline() {
    let load = js_fn(TRAY_JS, "loadMoveDetail");
    let guarded = &load[position(load, "try {\n    parts.append(")..];
    let caught = &guarded[position(guarded, "} catch (failure) {")..];
    for step in [
        "console.error(failure);",
        "cell(\"p\", \"What this move names could not be shown: \" + String(failure))",
        "moveActs(moveId, false)",
        "return;",
    ] {
        assert!(caught.contains(step), "{load}");
    }
    assert!(
        position(caught, "return;") < position(caught, "box.replaceChildren(parts);"),
        "{load}"
    );
}

/// Each part's when, byline and text is its own element of text, an empty when or byline left
/// out (the text keeps its line breaks); then Countersign ONLY on Rust's `can_countersign ===
/// true`, otherwise the blocked sentence and Decline alone.
#[test]
fn each_part_is_drawn_as_text_then_why_or_the_acts_slot() {
    let part = js_fn(TRAY_JS, "drawnPart");
    for field in [
        "for (const value of [part.when, part.byline]) if (value) li.append(cell(\"p\", value));",
        "cell(\"p\", part.text, { class: \"note-text\" })",
        "part.earlier.map((earlier) => cell(\"p\", earlier))",
    ] {
        assert!(part.contains(field), "{part}");
    }
    let load = js_fn(TRAY_JS, "loadMoveDetail");
    assert!(
        load.contains(
            "if (detail.can_countersign === true) box.append(moveActs(moveId, true));\n  \
             else box.append(cell(\"p\", detail.blocked), moveActs(moveId, false));"
        ),
        "{load}"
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

/// The detail answers NOT_WAITING (`retry: { after_reread }`): the move was settled at another
/// terminal, so its row is stale. The sentence goes on the outcome line, which a list re-read
/// cannot wipe, and only THEN are the count and the list read again; a stale answer does neither.
#[test]
fn a_move_settled_elsewhere_rereads_the_tray() {
    let load = js_fn(TRAY_JS, "loadMoveDetail");
    assert!(
        load.contains("settled = Boolean(failure && failure.retry && failure.retry.after_reread);"),
        "{load}"
    );
    let dropped = position(
        load,
        "if (String(revision) !== box.dataset.revision) return;",
    );
    let said = position(
        load,
        "setMessage(el(\"countersign-tray-outcome\"), detail.blocked);",
    );
    let reread = position(load, "await refreshCountersignTray();");
    assert!(dropped < said && said < reread, "{load}");
    assert!(
        reread < position(load, "detail.parts.map(drawnPart)"),
        "{load}"
    );
}

/// Countersign is built only when the detail said yes; Decline on every opened row. Each button
/// sends its own command, and both commands are the ones `main.rs` registers.
#[test]
fn countersign_only_on_a_drawn_row_and_decline_on_every_row() {
    let acts = js_fn(TRAY_JS, "moveActs");
    for line in [
        "(credential) => invoke(\"countersign_waiting_move\", { moveId, credential });",
        "(credential) => invoke(\"decline_waiting_move\", { moveId, credential });",
        "if (canCountersign) acts.append(actButton(\"Countersign\", countersign, moveId));",
        "acts.append(actButton(\"Decline\", decline, moveId));",
    ] {
        assert!(acts.contains(line), "{acts}");
    }
    assert!(!acts.contains("if (!canCountersign)"), "{acts}");
}

/// A press is ONE act in flight (#1002), signed with the strip's credential, the strip cleared
/// both ways out (remembered only when signed). Then Rust's sentence and each reason go on the
/// outcome line as text, each its own element, and only THEN are the count and list re-read. The
/// run resolves its words, the sentence and reasons space-joined (final review M6): `chartAct`
/// otherwise falls back to the outcome line's `textContent`, which runs the `<p>`s together, and
/// a who's-here switch repeats those words in its picker.
#[test]
fn a_press_is_one_act_in_flight_with_the_strip_and_rereads_after_saying() {
    let press = js_fn(TRAY_JS, "pressAct");
    assert!(press.contains("void chartAct(async () => {"), "{press}");
    assert!(
        press.contains("}, \"countersign-tray-outcome\");"),
        "{press}"
    );
    let sent = position(press, "await send(signerCredential());");
    assert!(sent < position(press, "clearSigner(true);"), "{press}");
    let failed = position(press, "} catch (failure) {");
    assert!(failed < position(press, "clearSigner();"), "{press}");
    let said = position(
        press,
        "outcome.replaceChildren(cell(\"p\", said), ...reasons.map((reason) => cell(\"p\", reason)));",
    );
    assert!(failed < said, "{press}");
    let reread = position(press, "await refreshCountersignTray();");
    assert!(said < reread, "{press}");
    assert!(
        reread < position(press, "return [said, ...reasons].join(\" \");"),
        "{press}"
    );
}

/// Each act button says which move it acts on: the row's `<summary>` carries an id made from the
/// move id alone (`moveSummaryId`), and each Countersign or Decline points `aria-describedby` at
/// it. The label stays the window's word; no peer text is joined into it.
#[test]
fn each_act_button_is_described_by_its_rows_summary() {
    let id = js_fn(TRAY_JS, "moveSummaryId");
    assert!(
        id.contains("return \"countersign-move-\" + moveId;"),
        "{id}"
    );
    let item = js_fn(TRAY_JS, "waitingMoveItem");
    assert!(
        item.contains("summary.id = moveSummaryId(row.move_id);"),
        "{item}"
    );
    let acts = js_fn(TRAY_JS, "moveActs");
    for button in [
        "actButton(\"Countersign\", countersign, moveId)",
        "actButton(\"Decline\", decline, moveId)",
    ] {
        assert!(acts.contains(button), "{acts}");
    }
    let button = js_fn(TRAY_JS, "actButton");
    assert!(
        button.contains(
            "cell(\"button\", label, { type: \"button\", \"aria-describedby\": moveSummaryId(moveId) })"
        ),
        "{button}"
    );
}

/// The time on a row is when THIS node recorded the move, which a node that was away may have done
/// days after it was signed: it says "recorded here", never "filed" (#1311, ruling 1).
#[test]
fn a_row_says_when_the_move_was_recorded_here() {
    let item = js_fn(TRAY_JS, "waitingMoveItem");
    let summary = "\n  const summary = cell(\"summary\", row.kind_words + \" · moved by \" + row.mover + \" · recorded here \" + row.filed);";
    assert!(item.contains(summary), "{item}");
    assert!(
        !TRAY_JS.contains(" · filed "),
        "countersign_tray.js still says \" · filed \" somewhere"
    );
}
