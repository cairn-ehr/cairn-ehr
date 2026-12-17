//! Guards on the window's frame (design `2026-12-16-window-frame-design.md`, §5 and §7): the title
//! bar, the rail, the dashboard, the note pane, the tab pane and the bottom line, in the order they
//! are read on screen, each holding the elements the design puts in it; the six tabs and the
//! stylesheet rules that show each only in its state; and the call sites that open a tab before
//! they move focus into it.
//!
//! The markup and scripts have no test rig of their own (no npm or bundler: main.js's header,
//! issue #332), so, like the other `*_webview_tests.rs` files, each guard reads the source
//! (`crate::source_guard`) and pins the ORDER or the CHOICE the frame is. The behaviour was walked
//! headlessly (a stub `invoke`, in Chromium and WebKit) when it was written — see the PR that added
//! this file.
use crate::commands::tests::fields_read_in;
use crate::source_guard::{js_const, js_fn, position};
use cairn_gui_tab_medications::build_view;
use cairn_medication_view::fixtures::sample_chart;

const MAIN_JS: &str = include_str!("../src-ui/main.js");
const INDEX_HTML: &str = include_str!("../src-ui/index.html");
const STYLE_CSS: &str = include_str!("../src-ui/style.css");
const FRAME_JS: &str = include_str!("../src-ui/frame.js");
const LINK_JS: &str = include_str!("../src-ui/link.js");
const UNLINK_JS: &str = include_str!("../src-ui/unlink.js");
const MED_LIST_DELABEL_JS: &str = include_str!("../src-ui/med_list_delabel.js");
const PERSON_MENU_JS: &str = include_str!("../src-ui/person_menu.js");
const FUNNEL_JS: &str = include_str!("../src-ui/funnel.js");
const LEAVE_CHART_JS: &str = include_str!("../src-ui/leave_chart.js");
const WHOS_HERE_JS: &str = include_str!("../src-ui/whos_here.js");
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
const ALERT_SOURCES: [&str; 13] = [
    "chart-stale",
    "chart-unshown",
    "chart-incomplete",
    "chart-withheld",
    "chart-elsewhere",
    "allergy-check-failed",
    "versions-not-read",
    "stat-not-read",
    "possible-duplicates",
    "record-links-error",
    "notes-withheld",
    "link-problems",
    "unlink-problems",
];

/// The six tabs, by `data-tab` (the manifest's `TabId` where one exists, design §5.4).
const TABS: [&str; 6] = [
    "open-chart",
    "medications",
    "past-notes",
    "allergies",
    "demographics",
    "staff",
];

/// The four tabs shown only while a chart is open.
const CHART_TABS: [&str; 4] = ["medications", "past-notes", "allergies", "demographics"];

/// Each region's opening needle, in screen order, and the ids the design puts in it, in their
/// order (design §5.1–§5.5). A region's slice runs to the next region's needle, so an element
/// that drifted into a neighbour is red here.
const REGIONS: [(&str, &[&str]); 15] = [
    (
        "<div id=\"title-bar\">",
        &["provisioning", "node-wait", "whos-here-bar", "session"],
    ),
    ("<nav id=\"rail\"", &["close-chart", "rail-staff"]),
    (
        "<section id=\"dash-patient\"",
        &[
            "kind-band",
            "patient-heading",
            "identity-born",
            "identity-trust",
            "identity-id",
            "linked-charts-label",
            "linked-charts",
            "linked-charts-error",
        ],
    ),
    (
        "<section id=\"dash-allergies\"",
        &["allergy-strip", "allergy-status", "dash-allergies-all"],
    ),
    ("<section id=\"dash-issues\"", &["dash-issues-heading"]),
    (
        "<section id=\"dash-meds\"",
        &[
            "dash-meds-heading",
            "dash-med-warnings",
            "dash-med-list",
            "dash-med-unsigned",
            "dash-med-empty",
        ],
    ),
    (
        "<section id=\"dash-alerts\"",
        &[
            "dash-alerts-heading",
            "dash-alerts-list",
            "dash-alerts-none",
            "dash-alerts-say",
        ],
    ),
    (
        "<section id=\"notes\"",
        &[
            "notes-heading",
            "notes-error",
            "note-drafts",
            "new-note",
            "note-editor",
            "note-status",
        ],
    ),
    ("<div id=\"panel-open-chart\"", &["front-door"]),
    (
        "<div id=\"panel-medications\"",
        &[
            "possible-duplicates",
            "chart-warnings",
            "allergy-check-failed",
            "versions-not-read",
            "med-chart",
            "med-table",
            "empty-message",
            "sign-off",
        ],
    ),
    (
        "<div id=\"panel-past-notes\"",
        &[
            "notes-withheld",
            "note-list",
            "note-slips",
            "note-move-exceptions",
            "note-arriving",
            "note-move-outcome",
            "note-discards",
        ],
    ),
    ("<div id=\"panel-allergies\"", &["allergy-details"]),
    (
        "<div id=\"panel-demographics\"",
        &[
            "record-links-label",
            "record-links",
            "record-links-error",
            "same-person",
            "link-panel",
            "unlink-panel",
        ],
    ),
    (
        "<div id=\"panel-staff\"",
        &[
            "enrol-staff",
            "rekey-staff",
            "superuser-panel",
            "supervision-panel",
            "my-supervisees",
            "change-passphrase",
        ],
    ),
    ("<div id=\"bottom-line\"", &["outcome", "reread"]),
];

/// The opening tag that starts at `needle` in `text`: up to its closing `>`.
fn tag_at<'a>(text: &'a str, needle: &str) -> &'a str {
    let at = position(text, needle);
    &text[at..at + position(&text[at..], ">")]
}

/// The markup's order is the order on screen (design §5.7, §3: "DOM order is clinical"). A screen
/// reader and the Tab key move through the document linearly, so the note pane, leftmost on screen,
/// must come before the tabs it is read beside, and the bottom line after both.
#[test]
fn the_regions_sit_in_reading_order() {
    let needles = [
        "<div id=\"title-bar\">",
        "<nav id=\"rail\"",
        "<div id=\"workspace\">",
        "<section id=\"chart-view\" hidden>",
        "<header id=\"identity\"",
        "<section id=\"notes\"",
        "<div id=\"tab-pane\"",
        "id=\"panel-open-chart\"",
        "<section id=\"front-door\"",
        "id=\"panel-medications\"",
        "id=\"panel-past-notes\"",
        "id=\"panel-allergies\"",
        "id=\"panel-demographics\"",
        "id=\"panel-staff\"",
        "<div id=\"bottom-line\"",
        "id=\"outcome\"",
        "id=\"reread\"",
        "</main>",
    ];
    for pair in needles.windows(2) {
        assert!(
            position(INDEX_HTML, pair[0]) < position(INDEX_HTML, pair[1]),
            "`{}` comes before `{}`",
            pair[0],
            pair[1]
        );
    }
}

/// Every element the design names sits in its region, in the design's order: the scripts keep
/// their ids (none is renamed), so a block that moved whole keeps working, and one left behind in
/// the wrong region would be read in the wrong place.
#[test]
fn every_element_sits_in_its_region() {
    for (i, (opener, ids)) in REGIONS.iter().enumerate() {
        let start = position(INDEX_HTML, opener);
        let end = match REGIONS.get(i + 1) {
            Some((next, _)) => position(INDEX_HTML, next),
            None => position(INDEX_HTML, "</main>"),
        };
        assert!(start < end, "`{opener}` comes before the next region");
        let region = &INDEX_HTML[start..end];
        let mut from = 0;
        for id in ids.iter() {
            let needle = format!("id=\"{id}\"");
            let at = region[from..]
                .find(&needle)
                .unwrap_or_else(|| panic!("#{id} is in `{opener}`, after the ids before it"));
            from += at + needle.len();
        }
    }
}

/// The WAI-ARIA tabs pattern (design §7): each tab names the panel it controls and each panel the
/// tab that labels it. The four chart tabs and their panels are marked chart-only and the front
/// door's door-only, so one stylesheet rule hides each in the state it does not belong to
/// (design §5.7); Staff carries neither, as it is shown in both. `CHART_TABS` in frame.js is the
/// same four.
#[test]
fn each_tab_names_its_panel() {
    for t in TABS {
        let tab_needle = format!("id=\"tab-{t}\" data-tab=\"{t}\" aria-controls=\"panel-{t}\"");
        let panel_needle =
            format!("<div id=\"panel-{t}\" role=\"tabpanel\" aria-labelledby=\"tab-{t}\"");
        let tab = tag_at(INDEX_HTML, &format!("<button role=\"tab\" {tab_needle}"));
        let panel = tag_at(INDEX_HTML, &panel_needle);
        let class = if CHART_TABS.contains(&t) {
            Some("class=\"chart-only\"")
        } else if t == "open-chart" {
            Some("class=\"door-only\"")
        } else {
            None
        };
        match class {
            Some(class) => {
                assert!(tab.contains(class), "{tab}");
                assert!(panel.contains(class), "{panel}");
            }
            None => {
                assert!(!tab.contains("class="), "{tab}");
                assert!(!panel.contains("class="), "{panel}");
            }
        }
    }
    assert_eq!(
        js_const(FRAME_JS, "CHART_TABS"),
        CHART_TABS.concat(),
        "frame.js names the same four chart tabs"
    );
}

/// No script has to remember to hide a chart tab when the chart closes: the stylesheet does it
/// from `#chart-view`'s own `hidden` (design §5.7). `#chart-view` holds only the dashboard and the
/// note pane, and is laid out as if its children were the workspace's own.
#[test]
fn each_tab_shows_only_in_its_state() {
    for rule in [
        "#chart-view[hidden] ~ #tab-pane .chart-only,\n#chart-view[hidden] ~ .chart-only {\n  display: none !important;\n}",
        "#chart-view:not([hidden]) ~ #tab-pane .door-only {\n  display: none !important;\n}",
    ] {
        assert!(STYLE_CSS.contains(rule), "style.css lacks:\n{rule}");
    }
    let at = position(STYLE_CSS, "\n#chart-view {");
    let rule = &STYLE_CSS[at..at + position(&STYLE_CSS[at..], "}")];
    assert!(rule.contains("display: contents"), "{rule}");
    assert!(INDEX_HTML.contains("<div id=\"bottom-line\" class=\"chart-only\">"));
}

/// The window's content policy is `style-src 'self'` (tauri.conf.json): an inline style would be
/// refused. And the frame adds no dialog (principle 3).
#[test]
fn no_inline_style_and_no_dialog() {
    assert!(!INDEX_HTML.contains("style=\""));
    assert!(!INDEX_HTML.contains("<dialog"));
    for banned in ["setAttribute(\"style\"", "confirm(", "alert(", "prompt("] {
        assert!(!FRAME_JS.contains(banned), "frame.js uses {banned}");
    }
}

/// Find another patient is the existing `#close-chart`, moved into the rail (design §5.2) and
/// hidden until a chart opens: with none open, the "Open chart for patient…" tab already shows.
#[test]
fn find_another_patient_is_in_the_rail() {
    let rail = position(INDEX_HTML, "<nav id=\"rail\"");
    let closes = rail + position(&INDEX_HTML[rail..], "</nav>");
    let button = position(
        INDEX_HTML,
        "<button id=\"close-chart\" type=\"button\" hidden>",
    );
    assert!(rail < button && button < closes);
}

/// An act that opens or focuses something in another tab opens that tab first (design §7): focus
/// moved into a hidden panel lands nowhere. One function does it, `revealInTab`, and each known
/// caller goes through it. The allergy list is no longer a `<details>` to open: it is a tab.
#[test]
fn a_focus_into_a_tab_opens_the_tab_first() {
    for (script, name, call) in [
        (LINK_JS, "link.js", "revealInTab(el(\"link-heading\")).focus();"),
        (LINK_JS, "link.js", "revealInTab(own || el(\"same-person\")).focus();"),
        (UNLINK_JS, "unlink.js", "revealInTab(el(\"unlink-heading\")).focus();"),
        (UNLINK_JS, "unlink.js", "if (target) revealInTab(target).focus();"),
        (
            MED_LIST_DELABEL_JS,
            "med_list_delabel.js",
            "revealInTab(li).scrollIntoView({ block: \"nearest\" });",
        ),
        (PERSON_MENU_JS, "person_menu.js", "revealInTab(pane).scrollIntoView();"),
        (PERSON_MENU_JS, "person_menu.js", "revealInTab(target).scrollIntoView();"),
        (FUNNEL_JS, "funnel.js", "revealInTab(el(\"browse-name\")).focus();"),
        (LEAVE_CHART_JS, "leave_chart.js", "revealInTab(el(\"browse-name\")).focus();"),
        // Closing the picker is not a move into a tab: focus goes to the search only where its
        // tab already shows (with Staff open and no chart, the tab stays as it was).
        (
            WHOS_HERE_JS,
            "whos_here.js",
            "el(displayedPatient === null && !el(\"panel-open-chart\").hidden ? \"browse-name\" : \"whos-here-switch\").focus();",
        ),
        (WHOS_HERE_JS, "whos_here.js", "revealInTab(b).focus();"),
    ] {
        assert!(script.contains(call), "{name} lacks `{call}`");
    }
    // Every script, read from disk, so a new one cannot bring the `<details>` back unguarded.
    for (name, script) in crate::leave_chart_webview_tests::scripts() {
        assert!(
            !script.contains("el(\"allergy-details\").open"),
            "{name} still opens the allergy list as a <details>"
        );
    }
}

/// frame.js uses main.js's `el`, so it loads after it; and the boot (funnel.js) can open a chart,
/// whose open/close rule frame.js runs, so it loads before that.
#[test]
fn frame_js_loads_before_the_boot() {
    let tag = position(INDEX_HTML, "<script src=\"frame.js\"></script>");
    assert!(position(INDEX_HTML, "<script src=\"main.js\"></script>") < tag);
    assert!(tag < position(INDEX_HTML, "<script src=\"funnel.js\"></script>"));
}

/// The two splitters (design §7, the WAI-ARIA window-splitter pattern): focusable separators that
/// say which way they move and what they size. The dashboard's sits under the dashboard, inside
/// `#chart-view` (it goes with the chart); the note/tabs divide sits between the note pane and the
/// tab pane, so the markup's order is still the order on screen (design §5.7).
#[test]
fn the_splitters_are_separators() {
    for (id, attributes) in [
        (
            "dash-splitter",
            [
                "aria-orientation=\"horizontal\"",
                "aria-label=\"Dashboard height\"",
                "aria-controls=\"identity\"",
            ],
        ),
        (
            "pane-splitter",
            [
                "aria-orientation=\"vertical\"",
                "aria-label=\"Note and tabs divide\"",
                "aria-controls=\"notes\"",
            ],
        ),
    ] {
        let tag = tag_at(
            INDEX_HTML,
            &format!("<div id=\"{id}\" role=\"separator\" tabindex=\"0\""),
        );
        for attribute in attributes {
            assert!(tag.contains(attribute), "{tag} lacks {attribute}");
        }
        assert!(
            INDEX_HTML.contains(&format!("{tag}></div>")),
            "{tag} is empty"
        );
    }
    let dash = position(INDEX_HTML, "<div id=\"dash-splitter\"");
    assert!(position(INDEX_HTML, "</header>") < dash);
    assert!(dash < position(INDEX_HTML, "<section id=\"notes\""));
    // `#chart-view` closes at the first `</section>` after the note pane's own.
    let notes = position(INDEX_HTML, "<section id=\"notes\"");
    let notes_end = notes + position(&INDEX_HTML[notes..], "</section>") + 1;
    let chart_view_end = notes_end + position(&INDEX_HTML[notes_end..], "</section>");
    let pane = position(INDEX_HTML, "<div id=\"pane-splitter\"");
    assert!(chart_view_end < pane);
    assert!(pane < position(INDEX_HTML, "<div id=\"tab-pane\""));
}

/// One layout per terminal (design §8), in browser storage that is never encrypted: it holds the
/// three sizes and nothing that names a person. A layout per person would write every user's staff
/// ID to this terminal's disk in the clear (design §3); it waits for the node (approach C). So
/// frame.js reads and writes one key, with exactly the three values, and no other script touches
/// browser storage at all.
#[test]
fn the_layout_holds_no_identity() {
    assert_eq!(FRAME_JS.matches("localStorage").count(), 2);
    assert!(FRAME_JS.contains("localStorage.getItem(LAYOUT_KEY)"));
    assert!(FRAME_JS.contains(
        "localStorage.setItem(LAYOUT_KEY, JSON.stringify({ dash: layout.dash, split: layout.split, tab: layout.tab }))"
    ));
    assert_eq!(js_const(FRAME_JS, "LAYOUT_KEY"), "cairn.frame.layout");
    for (name, script) in crate::leave_chart_webview_tests::scripts() {
        for store in ["sessionStorage", "indexedDB"] {
            assert!(!script.contains(store), "{name} uses {store}");
        }
        if name != "frame.js" {
            assert!(!script.contains("localStorage"), "{name} uses localStorage");
        }
    }
}

/// The window's content policy is `style-src 'self'`: a `style` attribute would be refused, but a
/// property set through the style object is not. So the splitters move through it.
#[test]
fn positions_go_through_the_style_object() {
    assert!(FRAME_JS.contains(".style.setProperty(\"--dash\""));
    assert!(FRAME_JS.contains(".style.setProperty(\"--split\""));
    assert!(!FRAME_JS.contains("setAttribute(\"style\""));
}

/// F6 moves between the regions (design §7), but never out from under the who's-here picker or
/// the terminal lock: while they are up, `<main>` is inert and focus belongs to them.
#[test]
fn f6_stays_out_from_under_the_picker() {
    let cycle = js_fn(FRAME_JS, "cycleRegion");
    assert!(
        position(cycle, ".inert") < position(cycle, ".focus("),
        "{cycle}"
    );
}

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
/// never becomes one.
#[test]
fn the_duplicate_banner_stays_silent() {
    assert_eq!(js_const(DASHBOARD_JS, "AMBIENT"), "#possible-duplicates");
    assert!(INDEX_HTML.contains("<ul id=\"dash-alerts-list\"></ul>"));
    let banner = tag_at(INDEX_HTML, "<section id=\"possible-duplicates\"");
    assert!(!banner.contains("role=\"alert\""), "{banner}");
}

/// An empty alerts section says so in words (design §6): a blank section could be read as "not
/// yet drawn" or "nothing to say", and only one of those is true.
#[test]
fn the_alerts_section_is_never_blank() {
    assert!(INDEX_HTML.contains("<p id=\"dash-alerts-none\">No warnings on this chart</p>"));
    assert!(INDEX_HTML.contains(
        "<p id=\"dash-alerts-say\" class=\"visually-hidden\" role=\"status\" aria-live=\"polite\"></p>"
    ));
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

/// The medication summary is drawn with the list it summarises (design §6): every list drawn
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

/// The summary names the drugs (design §6): what is current is the typed fact `row.current`, never
/// the reworded label, and the words are the name cell's own (the name, its source chart on a
/// combined record, its allergy tag). A dose is read only on a line the sign-off will sign (the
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
    let said = position(press, "say(said.words);");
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
    assert!(
        press.contains("if (now === before || !now.includes(said.words)) say(said.words);"),
        "{press}"
    );
    let focus = js_fn(DASH_MEDS_JS, "showItems");
    assert!(
        focus.contains("candidate.textContent !== DASH_SIGN"),
        "{focus}"
    );
    assert!(focus.contains("entry.focus();"), "{focus}");
    let off = js_fn(DASH_MEDS_JS, "pressDashSignOff");
    let differs = position(
        off,
        "if (tab.disabled || tab.textContent !== here.textContent) {",
    );
    let redraw = position(off, "redrawDash();");
    let click = position(off, "el(\"sign-off\").click();");
    assert!(differs < redraw && redraw < click, "{off}");
    assert!(DASH_MEDS_JS.contains("addEventListener(\"click\", pressDashSignOff)"));
    assert!(js_fn(DASH_MEDS_JS, "drawDashSignOff").contains("el(\"dash-meds-heading\")"));
}

/// `#dash-sign-off` is the tab's sign-off, there and then: it sits with the summary, under its
/// heading, and has no words of its own (it mirrors `#sign-off`'s, and is hidden until it does).
/// It is redrawn with the summary, and the observer watches `disabled` as well as `hidden`, so a
/// sign-off taken away in the tab (a stale chart) is taken away here in the same redraw. Every
/// line it signs is listed: a line the sign-off will sign is listed whatever its status.
#[test]
fn the_dashboard_sign_off_mirrors_the_tabs() {
    let tag = "<button id=\"dash-sign-off\" type=\"button\" hidden></button>";
    let meds = position(INDEX_HTML, "<section id=\"dash-meds\"");
    let warnings = meds + position(&INDEX_HTML[meds..], "<ul id=\"dash-med-warnings\"");
    let at = position(INDEX_HTML, tag);
    let head_ends = warnings + position(&INDEX_HTML[warnings..], "</div>");
    assert!(
        warnings < at && at < head_ends,
        "#dash-sign-off sits in the summary's head"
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
