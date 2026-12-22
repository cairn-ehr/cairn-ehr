//! Guards on the window frame's dashboard (design `2026-12-16-window-frame-design.md`, §5.3 and
//! §6): the alerts that mirror every warning that lives in a tab, and the medication summary,
//! which signs only through the Medications tab's own gestures. Split from
//! `frame_webview_tests.rs` (the house's 500-line cap), which keeps the frame's regions, tabs,
//! splitters and layout; like it, each guard reads the source (`crate::source_guard`) and pins the
//! ORDER or the CHOICE the frame is.
use crate::commands::tests::fields_read_in;
use crate::frame_webview_tests::tag_at;
use crate::source_guard::{js_const, js_fn, position};
use cairn_gui_tab_medications::build_view;
use cairn_medication_view::fixtures::sample_chart;

const MAIN_JS: &str = include_str!("../src-ui/main.js");
const INDEX_HTML: &str = include_str!("../src-ui/index.html");
const DASHBOARD_JS: &str = include_str!("../src-ui/dashboard.js");
/// The dashboard's medication summary, split from dashboard.js (the size cap).
const DASH_MEDS_JS: &str = include_str!("../src-ui/dash_meds.js");
/// Both of the dashboard's scripts: a rule about "the dashboard" holds in each.
const DASHBOARD_SCRIPTS: [(&str, &str); 2] = [
    ("dashboard.js", DASHBOARD_JS),
    ("dash_meds.js", DASH_MEDS_JS),
];
const MED_STAT_JS: &str = include_str!("../src-ui/med_stat.js");
const MED_LIST_SIGN_JS: &str = include_str!("../src-ui/med_list_sign.js");
const MED_LIST_JS: &str = include_str!("../src-ui/med_list.js");

/// The chart-level warnings that live in a tab and are mirrored in the dashboard's alerts
/// (design §6), by id. `role="alert"` elements inside a tab panel are mirrored too, by selector.
const ALERT_SOURCES: [&str; 14] = [
    "chart-stale",
    "chart-unshown",
    "chart-incomplete",
    "chart-withheld",
    "chart-elsewhere",
    "allergy-check-failed",
    "versions-not-read",
    "stat-not-read",
    "possible-duplicates",
    "duplicates-checks",
    "record-links-error",
    "notes-withheld",
    "link-problems",
    "unlink-problems",
];

/// The alerts mirror every chart-level warning that lives in a tab (design §6), so each source
/// must really be in a tab: one in the dashboard or the note pane would be on screen already, and
/// one outside the tab pane would never be the warning a line opens. A source made at runtime
/// names the script that makes it and where it puts it.
#[test]
fn every_alert_source_sits_in_a_tab_panel() {
    let named = js_const(DASHBOARD_JS, "ALERT_SOURCES");
    let ids: Vec<&str> = named.split(", ").collect();
    let want: Vec<String> = ALERT_SOURCES.iter().map(|id| format!("#{id}")).collect();
    assert_eq!(ids, want, "dashboard.js mirrors exactly these sources");
    assert!(MED_STAT_JS.contains("id: \"stat-not-read\""));
    assert!(MED_STAT_JS.contains("el(\"versions-not-read\").after(p)"));
    let start = position(INDEX_HTML, "<div id=\"tab-pane\"");
    let end = position(INDEX_HTML, "<div id=\"bottom-line\"");
    let tabs = &INDEX_HTML[start..end];
    for id in ALERT_SOURCES.iter().filter(|id| **id != "stat-not-read") {
        assert!(
            tabs.contains(&format!("id=\"{id}\"")),
            "#{id} is in the tab pane"
        );
    }
}

/// The duplicate banner is ambient by specification (§5.12, design §6): it takes no focus, makes
/// no sound and is never re-popped. Its mirror stays as quiet: the alerts list is not a live
/// region (only `#dash-alerts-say` speaks, and never for an ambient line), and the banner itself
/// never becomes one. The duplicate check's state, in the Identity tab since the maintainer's
/// ruling of 2026-12-18 (human pass), is ambient in the same way and is its own source: the
/// banner on the medication list is hidden when the check lines are all it would say, and a
/// hidden source is never mirrored. Only the banner is worded by `duplicatesText`; the check's
/// line is its own words.
#[test]
fn the_duplicate_banner_stays_silent() {
    assert_eq!(
        js_const(DASHBOARD_JS, "AMBIENT"),
        "#possible-duplicates, #duplicates-checks"
    );
    assert!(INDEX_HTML.contains("<ul id=\"dash-alerts-list\"></ul>"));
    for opener in [
        "<section id=\"possible-duplicates\"",
        "<section id=\"duplicate-check\"",
        "<ul id=\"duplicates-checks\"",
    ] {
        let tag = tag_at(INDEX_HTML, opener);
        assert!(!tag.contains("role="), "{tag}");
        assert!(!tag.contains("aria-live"), "{tag}");
    }
    let lines = js_fn(DASHBOARD_JS, "alertLines");
    assert!(
        lines.contains(
            "source.matches(\"#possible-duplicates\") ? duplicatesText() : alertText(source)"
        ),
        "{lines}"
    );
    assert!(!js_fn(DASHBOARD_JS, "duplicatesText").contains("duplicates-checks"));
}

/// An empty alerts section says so in words (design §6): a blank section could be read as "not
/// yet drawn" or "nothing to say", and only one of those is true.
#[test]
fn the_alerts_section_is_never_blank() {
    assert!(INDEX_HTML.contains("<p id=\"dash-alerts-none\">No warnings on this chart</p>"));
    assert!(INDEX_HTML.contains(
        "<p id=\"dash-alerts-say\" class=\"visually-hidden\" role=\"status\" aria-live=\"polite\"></p>"
    ));
    // Its heading, pinned, says how many lines are listed, and stays bare when there are none.
    assert!(INDEX_HTML.contains(
        "<h2 id=\"dash-alerts-heading\">Alerts and warnings<span id=\"dash-alerts-count\"></span></h2>"
    ));
    let drawn = js_fn(DASHBOARD_JS, "drawAlertList");
    let count = "el(\"dash-alerts-count\").textContent = lines.length > 0 ? \" (\" + lines.length + \")\" : \"\";";
    assert!(drawn.contains(count), "{drawn}");
}

/// dashboard.js only draws: it keeps nothing in browser storage (design §3, §8), opens no dialog
/// (principle 3), sets no inline style (the content policy is `style-src 'self'`) and stays under
/// the house's 500 lines.
#[test]
fn dashboard_js_keeps_no_store_and_no_dialog() {
    for banned in [
        "localStorage",
        "sessionStorage",
        "indexedDB",
        "confirm(",
        "alert(",
        "prompt(",
        "setAttribute(\"style\"",
    ] {
        for (name, js) in DASHBOARD_SCRIPTS {
            assert!(!js.contains(banned), "{name} uses {banned}");
        }
    }
    for (name, js) in DASHBOARD_SCRIPTS {
        assert!(js.lines().count() < 500, "{name}");
    }
}

/// The medication summary is drawn with the list it summarises (design §5.3): every list drawn
/// redraws it, every list taken down takes it down (`clearDrawnList` serves a closed chart and a
/// list that could not be drawn alike), and each drawn line is marked so a warning can find it.
///
/// The hand-off QUEUES the redraw, never runs it (Review Focus 4): main.js is mid-draw when it
/// calls, and a redraw then would see a warning it is about to show again (`drawList` takes
/// `#chart-unshown` down, `showUnshownList` puts it back) as gone and back, and say it again on
/// every re-read; and a throw in the dashboard would abort main.js's own drawing.
#[test]
fn the_list_draws_the_dashboard_with_it() {
    assert!(js_fn(MAIN_JS, "drawList").contains("drawDashMeds(view.rows);"));
    assert!(js_fn(MAIN_JS, "clearDrawnList").contains("drawDashMeds(null);"));
    assert!(js_fn(MAIN_JS, "renderRow").contains("tr.dataset.medGroup = row.group_id;"));
    let hand_off = js_fn(DASH_MEDS_JS, "drawDashMeds");
    assert!(hand_off.contains("queueDashRedraw();"), "{hand_off}");
    assert!(!hand_off.contains("redrawDash();"), "{hand_off}");
}

/// What counts as a warning on a medication line is said in ONE place, `lineWarnings`, so a later
/// kind (an interaction, a dosing warning) is marked in the summary and listed in the alerts by a
/// change to that function alone. No rule anywhere else may key on a flag or an allergy mark.
#[test]
fn a_line_warning_is_general() {
    let general = js_fn(DASHBOARD_JS, "lineWarnings");
    for field in ["row.flags", "row.allergy_marks"] {
        assert!(general.contains(field), "lineWarnings lacks {field}");
        let read: usize = DASHBOARD_SCRIPTS
            .iter()
            .map(|(_, js)| js.matches(field).count())
            .sum();
        assert_eq!(
            read,
            general.matches(field).count(),
            "the dashboard reads {field} outside lineWarnings"
        );
    }
}

/// The summary names the drugs (design §5.3): what is current is the typed fact `row.current`,
/// never the reworded label, and the words are the name cell's own (the name, its source chart on
/// a combined record, its allergy tag). A dose is read only on a line the sign-off will sign (the
/// maintainer's ruling, 2026-12-17: the line is read whole before it is signed, there and then):
/// `row.dose_cell` is read in ONE function, and every call of it sits under a `row.will_be_signed`
/// test. Any other dose read off the dashboard, away from its line, its status and its signature,
/// is the hazard: `row.dose` and `row.sig` are read nowhere.
#[test]
fn only_a_line_to_be_signed_shows_its_dose() {
    assert!(js_fn(DASH_MEDS_JS, "drawDashMeds").contains("queueDashRedraw();"));
    assert!(js_fn(DASHBOARD_JS, "queueDashRedraw").contains("redrawDash();"));
    assert!(js_fn(DASHBOARD_JS, "redrawDash").contains("drawDashMedList();"));
    let drawn = js_fn(DASH_MEDS_JS, "drawDashMedList");
    assert!(drawn.contains("row.current"), "{drawn}");
    assert!(drawn.contains("nameCell(row).textContent"), "{drawn}");
    let both = format!("{DASHBOARD_JS}\n{DASH_MEDS_JS}");
    assert!(js_fn(DASH_MEDS_JS, "doseToSign").contains("row.dose_cell"));
    assert_eq!(
        both.matches("row.dose_cell").count(),
        1,
        "row.dose_cell outside doseToSign"
    );
    let calls: Vec<&str> = both
        .lines()
        .filter(|line| line.contains("doseToSign(") && !line.contains("function doseToSign("))
        .collect();
    assert!(!calls.is_empty(), "doseToSign is called");
    for line in calls {
        let test = line.find("row.will_be_signed ?");
        assert!(
            test.is_some_and(|at| at < position(line, "doseToSign(")),
            "a dose drawn without the will_be_signed test: {line}"
        );
    }
    let read = fields_read_in(&both, "row");
    for field in ["dose", "sig"] {
        assert!(!read.contains(field), "the dashboard reads row.{field}");
    }
}

/// The summary's sentences and words, as the clinician reads them.
#[test]
fn the_dashboard_sentences() {
    for (name, words) in [
        ("DASH_MEDS_NONE", "No current medications."),
        ("DASH_MEDS_NOT_SHOWN", "No medication list is shown."),
        ("DASH_WARNING", "warning"),
        ("DASH_UNSIGNED", "unsigned"),
        ("DASH_SIGN", "Sign"),
        ("DASH_OPEN", "Open in list…"),
        ("DASH_NEEDS_SIGNING", "needs signing"),
        (
            "DASH_JUST_CHANGED",
            "The medication summary has just changed. Read the line, then press Sign again.",
        ),
    ] {
        assert_eq!(js_const(DASH_MEDS_JS, name), words, "{name}");
    }
}

/// The dashboard signs (the maintainer's ruling, 2026-12-17), but only through the Medications
/// tab's own two gestures: the list's Sign press (`pressMedListSign`, for one line) and the
/// sign-off's own button (`el("sign-off").click()`). It calls no command and never reaches past
/// the press into `signMedList` or `signOff`, so the in-flight guard, the passphrase and the
/// outcome are the tab's, once.
#[test]
fn the_dashboard_signs_only_through_the_tabs_gestures() {
    for (name, js) in DASHBOARD_SCRIPTS {
        for banned in ["invoke(", "signMedList(", "signOff("] {
            assert!(!js.contains(banned), "{name} uses {banned}");
        }
    }
    assert!(DASH_MEDS_JS.contains("pressMedListSign("));
    assert!(DASH_MEDS_JS.contains("el(\"sign-off\").click()"));
}

/// The list's Sign is ONE press, whoever presses it: the tab's button and a dashboard entry run
/// the same `pressMedListSign`, which holds the in-flight check, the flags other scripts wait on
/// (notes.js's `signsSettled`/`signInFlight`) and the fault sentence. The tab's listener holds
/// none of it itself.
#[test]
fn one_press_for_the_list_sign() {
    let press = js_fn(MED_LIST_SIGN_JS, "pressMedListSign");
    for held in [
        "signInFlight()",
        "medListSignInFlight = true",
        "signMedList(only)",
        "MED_LIST_SIGN_FAULT",
    ] {
        assert!(
            press.contains(held),
            "pressMedListSign lacks {held}: {press}"
        );
    }
    let at = position(
        MED_LIST_SIGN_JS,
        "el(\"med-list-sign\").addEventListener(\"click\"",
    );
    let listener = &MED_LIST_SIGN_JS[at..at + position(&MED_LIST_SIGN_JS[at..], ";\n")];
    assert!(listener.contains("pressMedListSign()"), "{listener}");
    for held in [
        "signInFlight()",
        "medListSignInFlight",
        "signMedList(",
        "MED_LIST_SIGN_FAULT",
    ] {
        assert!(
            !listener.contains(held),
            "the listener holds {held}: {listener}"
        );
    }
}

/// A Sign given one line sends that line alone: the node signs exactly the ids it is sent
/// (`med_list_sign.rs`'s `ticked_lines`), so another line ticked in the tab stays ticked and
/// unsigned. With none, every line drawn ticked at the press, as the tab's Sign always has.
#[test]
fn a_sign_with_one_line_sends_one_line() {
    let sign = js_fn(MED_LIST_SIGN_JS, "signMedList");
    assert!(sign.starts_with("function signMedList(only) {"), "{sign}");
    assert!(
        sign.contains(
            "const ticked = only ? [only] : medLines.filter(drawnTicked).map((line) => line.id);"
        ),
        "{sign}"
    );
}

/// An unsigned entry's "Sign" signs that line alone, and only a line whose words and warnings the
/// entry shows. It is offered only where the tab's own tick box could be ticked now (one rule,
/// med_list.js's `tickDisabled`, which `drawLine` draws the box from), never on the line open in
/// the editor (whose warnings are drawn in the editor, not on the entry), and never while a line
/// is set aside (a Sign also records a version beside a charted line, which no entry shows). The
/// press ticks the line first (the vouch a hand tick makes, for the warnings shown), then runs
/// the tab's Sign for it, and says what it settled with in the bottom line.
#[test]
fn an_unsigned_line_signs_alone() {
    assert!(js_fn(MED_LIST_JS, "drawLine").contains("r.tick.disabled = tickDisabled(line);"));
    let here = js_fn(DASH_MEDS_JS, "signableHere");
    for rule in [
        "!tickDisabled(line)",
        "renderedPatient !== null",
        "medEditingLine !== line",
        "!medLines.some(isSetAside)",
    ] {
        assert!(here.contains(rule), "signableHere lacks {rule}: {here}");
    }
    let press = js_fn(DASH_MEDS_JS, "signLine");
    let tick = position(press, "if (!drawnTicked(line)) tickMedLine(line, true);");
    let sign = position(press, "await pressMedListSign(line.id);");
    let said = position(
        press,
        "say(kept && said.words !== \"\" ? now : said.words);",
    );
    assert!(tick < sign && sign < said, "{press}");
    let button = js_fn(DASH_MEDS_JS, "unsignedButton");
    assert!(button.contains("signableHere(line)"), "{button}");
    assert!(button.contains("DASH_SIGN"), "{button}");
    assert!(button.contains("DASH_OPEN"), "{button}");
}

/// A dashboard press acts only on what the dashboard shows NOW, is never silent, and is never
/// taken by a moved focus (Task 6 review, Important 1–3; rulings A and B).
///
/// - The entry is redrawn a queued task after the tab: a press in between would vouch for words
///   the entry does not show yet. `signLine` is given the words the entry was drawn with, and when
///   they are not the line's words now it redraws and signs nothing. `#dash-sign-off` likewise
///   presses `#sign-off` only while their words agree and it is enabled.
/// - The words a Sign settles with are said unless the bottom line CHANGED during the press and
///   already says them: words left there by an earlier act (the same refusal twice, a sign-off's
///   "Sign-off failed: …") never silence a press.
/// - A focus restored after a redraw never lands on a "Sign" the clinician was not already on:
///   the entry itself takes it. A sign-off that hides its own focused button hands focus to the
///   section's heading, not the page.
#[test]
fn a_dashboard_press_is_never_stale_silent_or_moved() {
    let unsigned = js_fn(DASH_MEDS_JS, "drawDashUnsigned");
    assert!(
        unsigned.contains("const shown = entryWords(line);"),
        "{unsigned}"
    );
    assert!(unsigned.contains("cell(\"li\", shown)"), "{unsigned}");
    assert!(
        unsigned.contains("unsignedButton(line, shown)"),
        "{unsigned}"
    );
    assert!(js_fn(DASH_MEDS_JS, "unsignedButton").contains("signLine(line, shown)"));
    let press = js_fn(DASH_MEDS_JS, "signLine");
    let stale = position(press, "if (entryWords(line) !== shown) {");
    let tick = position(press, "tickMedLine(line, true);");
    assert!(
        stale < tick && press[stale..tick].contains("redrawDash();"),
        "{press}"
    );
    let before = position(press, "const before = el(\"outcome\").textContent;");
    assert!(
        before < position(press, "await pressMedListSign(line.id);"),
        "{press}"
    );
    // Rust's refusal is lower-case and chart_stale.js's `sentences` capitalises it: compared as
    // `sentences` writes it, and added to a line a re-read wrote, never put in its place.
    let kept = position(press, "now.includes(sentences(said.words))");
    let added = position(press, "if (!kept) say(sentences(now, said.words));");
    assert!(kept < added, "{press}");
    // The read guard (as funnel.js's PROMPT_READ_GUARD_MS): a press that lands within 0.8 s of the
    // summary's scroller changing ticks and signs nothing. Its sentence is ADDED to the bottom line
    // (a re-read may just have said what changed), never doubled. Any list in the scroller redrawn
    // with a change arms it (a chart warning added above moves every Sign), as does the sign-off.
    assert!(DASH_MEDS_JS.contains("const DASH_READ_GUARD_MS = 800;"));
    let guard = position(press, "< DASH_READ_GUARD_MS");
    assert!(stale < guard && guard < tick, "{press}");
    let adds = "say(out.endsWith(DASH_JUST_CHANGED) ? out : sentences(out, DASH_JUST_CHANGED));";
    assert!(press[guard..tick].contains(adds), "{press}");
    let drawn = js_fn(DASH_MEDS_JS, "showItems");
    let stamp = position(drawn, "dashMedsChangedAt = Date.now();");
    assert!(position(drawn, "if (dashDrawn.get(list.id) === drawn) return;") < stamp);
    assert!(js_fn(DASH_MEDS_JS, "drawDashSignOff").contains("dashMedsChangedAt = Date.now();"));
    assert!(!DASH_MEDS_JS.contains("dashUnsignedChangedAt"));
    let focus = js_fn(DASH_MEDS_JS, "showItems");
    assert!(
        focus.contains("candidate.textContent !== DASH_SIGN"),
        "{focus}"
    );
    assert!(focus.contains("entry.focus();"), "{focus}");
    // An entry or a line gone from under the focus: the section's heading, never the page.
    assert!(focus.contains("focusHeading(\"dash-meds-heading\")"));
    assert!(js_fn(DASHBOARD_JS, "drawAlertList").contains("focusHeading(\"dash-alerts-heading\")"));
    let off = js_fn(DASH_MEDS_JS, "pressDashSignOff");
    let differs = position(
        off,
        "if (tab.disabled || tab.textContent !== here.textContent) {",
    );
    let redraw = position(off, "redrawDash();");
    let click = position(off, "el(\"sign-off\").click();");
    assert!(differs < redraw && redraw < click, "{off}");
    assert!(DASH_MEDS_JS.contains("addEventListener(\"click\", pressDashSignOff)"));
    assert!(js_fn(DASH_MEDS_JS, "drawDashSignOff").contains("focusHeading(\"dash-meds-heading\")"));
    // A set-aside line's tick box is hidden, not disabled: it cannot take focus either.
    assert!(js_fn(DASH_MEDS_JS, "openUnsigned")
        .contains("if (tick.disabled || tick.hidden) focusInTab(li);"));
}

/// `#dash-sign-off` is the tab's sign-off, there and then: it sits in the summary's body straight
/// after the lines it signs (as `#sign-off` follows the table), so it scrolls with them and is
/// never read apart from them, and has no words of its own (it mirrors `#sign-off`'s, and is
/// hidden until it does). It is redrawn with the summary, and the observer watches `disabled` as
/// well as `hidden`, so a sign-off taken away in the tab (a stale chart) is taken away here in the
/// same redraw. Every line it signs is listed: a line the sign-off will sign is listed whatever its
/// status.
#[test]
fn the_dashboard_sign_off_mirrors_the_tabs() {
    let tag = "<button id=\"dash-sign-off\" type=\"button\" hidden></button>";
    let meds = position(INDEX_HTML, "<section id=\"dash-meds\"");
    let body = meds + position(&INDEX_HTML[meds..], "<div class=\"dash-body\">");
    let list = position(INDEX_HTML, "<ul id=\"dash-med-list\"></ul>");
    let unsigned = position(INDEX_HTML, "<ul id=\"dash-med-unsigned\"");
    let between: Vec<&str> = INDEX_HTML[list..unsigned].split_whitespace().collect();
    assert!(body < list, "#dash-med-list sits in the summary's body");
    assert_eq!(
        between.join(" "),
        format!("<ul id=\"dash-med-list\"></ul> {tag}"),
        "#dash-sign-off sits straight after the lines it signs"
    );
    let mirror = js_fn(DASH_MEDS_JS, "drawDashSignOff");
    for held in [
        "el(\"sign-off\")",
        ".textContent",
        ".disabled",
        "dashMedRows === null",
    ] {
        assert!(
            mirror.contains(held),
            "drawDashSignOff lacks {held}: {mirror}"
        );
    }
    assert!(js_fn(DASHBOARD_JS, "redrawDash").contains("drawDashSignOff();"));
    assert!(DASHBOARD_JS.contains("attributeFilter: [\"hidden\", \"disabled\"],"));
    assert!(js_fn(DASH_MEDS_JS, "drawDashMedList").contains("row.current || row.will_be_signed ||"));
}

/// An unsigned line is greyed, and says "unsigned" in words too: grey alone is invisible to a
/// screen reader and to a clinician who cannot tell the shades apart. Its list sits under the
/// signed one, as the unsigned lines sit under the table on paper.
#[test]
fn an_unsigned_line_says_so_in_words() {
    let drawn = js_fn(DASH_MEDS_JS, "entryWords");
    assert!(drawn.contains("DASH_UNSIGNED"), "{drawn}");
    // Silence never reads as checked: the tab's own "not checked" word, until the node has
    // checked the line against the allergies.
    assert!(drawn.contains("NOT_CHECKED_TAG"), "{drawn}");
    // The row's "not ticked: Sign leaves it unsigned" is true of the tab's Sign and false of the
    // entry's own, which ticks the line: every other state word is copied.
    assert!(js_fn(DASH_MEDS_JS, "wholeLine").contains("entryState(r)"));
    let state = js_fn(DASH_MEDS_JS, "entryState");
    assert!(state.contains("(words) => words !== MED_LIST_UNTICKED"));
    // Its button is made in one place: "Sign" or "Open in list…", never both.
    assert!(js_fn(DASH_MEDS_JS, "drawDashUnsigned").contains("unsignedButton(line, shown)"));
    let unsigned = position(
        INDEX_HTML,
        "<ul id=\"dash-med-unsigned\" aria-label=\"Unsigned medication lines\">",
    );
    assert!(position(INDEX_HTML, "<ul id=\"dash-med-list\">") < unsigned);
}

/// Every field dashboard.js reads off a row is one Rust sends (the drift guard, as
/// `med_stat_webview_tests.rs` does it): a field renamed in Rust would otherwise read as
/// `undefined`, and a summary missing its warnings looks exactly like one with none.
#[test]
fn dashboard_js_reads_only_fields_the_row_has() {
    let shown = build_view(&sample_chart()).rows;
    let row = serde_json::to_value(&shown[0]).unwrap();
    let read = fields_read_in(&format!("{DASHBOARD_JS}\n{DASH_MEDS_JS}"), "row");
    assert!(read.contains("current"), "the scan found {read:?}");
    for field in read {
        assert!(row.get(&field).is_some(), "row.{field} is not sent: {row}");
    }
}

/// A line of the chart's list that a sign-off will sign is not signed yet, and the summary never
/// lets it read as signed: it says "needs signing", whole (its dose, then each warning in words),
/// and carries no Sign of its own: the node's sign-off signs every such line in one gesture and
/// cannot sign one (`#dash-sign-off`). The words are the dashboard's own, never
/// `row.vouch_label`, which is long and carries key ids.
#[test]
fn a_line_awaiting_signature_says_so() {
    let drawn = js_fn(DASH_MEDS_JS, "drawDashMedList");
    assert!(drawn.contains("row.will_be_signed"), "{drawn}");
    assert!(drawn.contains("DASH_NEEDS_SIGNING"), "{drawn}");
    assert!(drawn.contains("lineWarnings(row).map("), "{drawn}");
    for button in ["DASH_SIGN", "unsignedButton(", "pressMedListSign("] {
        assert!(
            !drawn.contains(button),
            "a charted line carries {button}: {drawn}"
        );
    }
    for (name, js) in DASHBOARD_SCRIPTS {
        assert!(!js.contains("row.vouch_label"), "{name}");
    }
}
