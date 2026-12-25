//! Guards on what the webview SAYS and MARKS once a re-read has landed (#797, #811): "read
//! again" and the change sentence over a drawn answer, the out-of-date mark over a list whose
//! re-read failed, and how long the window remembers that its list is behind the record. Split
//! out of `reread_webview_tests.rs` (#809), which keeps WHICH acts re-read and against what
//! set, to keep both under 500 lines.
//!
//! Like that file, the scripts and markup have no test rig of their own (no npm or bundler:
//! main.js's header, issue #332), so each guard reads the source (`crate::source_guard`) and
//! pins the ORDER or the CHOICE the fix is.
use crate::source_guard::{js_const, js_fn, position};

const MAIN_JS: &str = include_str!("../src-ui/main.js");
const CHART_STALE_JS: &str = include_str!("../src-ui/chart_stale.js");
const LINK_JS: &str = include_str!("../src-ui/link.js");
const UNLINK_JS: &str = include_str!("../src-ui/unlink.js");
const INDEX_HTML: &str = include_str!("../src-ui/index.html");

/// "Read again" and the change sentence are said only over an answer `mayDraw` ACCEPTED AND
/// drawn — after `render`, inside the success path, and only if the list drew (`render` catches a
/// drawing fault itself and `showUnshownList` nulls `renderedPatient`: "review it" over a list
/// that was taken down would be false). A failed read says "Could not read the chart", never
/// "read again". Not stale and no change: the outcome line is left alone.
#[test]
fn read_again_is_said_only_after_an_accepted_answer() {
    let refresh = js_fn(MAIN_JS, "readMedList");
    let rendered = position(refresh, "render(answer, patient);");
    let said = position(
        refresh,
        "if (renderedPatient === patient) sayAfterDraw(lead, revision, marked, answer);",
    );
    let caught = position(refresh, "catch (e)");
    assert!(rendered < said && said < caught, "{refresh}");
    assert!(!refresh[caught..].contains("sayAfterDraw"), "{refresh}");
    assert!(
        !refresh.contains("sayAfterReread"),
        "said only through sayAfterDraw"
    );
    assert!(
        !refresh.contains("READ_AGAIN"),
        "said only through sayAfterReread"
    );

    // A re-read that ended a stale refusal, OR names a change, says "review it before you act
    // on it" (#811's M5: a colleague's change named after the clinician's own successful act is
    // as much news as one named after a refusal). That a change may be the clinician's OWN, after
    // an interrupted Link or Unlink (#811's M4), is said by Rust in the lead
    // (`judgement_error_view`, `Charts::MayMove`), never guessed here. "Read again" is said once
    // per line: "Read this chart again" keeps the line as its lead, so a second press that names a
    // second change would otherwise say it twice (#811 review).
    let after = js_fn(CHART_STALE_JS, "sayAfterReread");
    for line in [
        "const again = lead && lead.includes(READ_AGAIN) ? null : READ_AGAIN;",
        "if (readAgain || pane.set_change) say(sentences(lead, again, pane.set_change));",
    ] {
        assert!(after.contains(line), "{line} in {after}");
    }
}

/// An OLDER read landing after a newer one already FAILED and marked the list (#797 fix review):
/// `mayDraw` lets it draw (a failure never raises the floor), `drawList` takes the mark down and
/// re-enables sign-off — yet that list was read before the stale refusal, so it is still behind.
/// Whether the list was marked is taken BEFORE `render` (which clears it); a draw that does not end
/// the stale state (`drewRead`) marks the list again and leaves the outcome line — still saying
/// the refusal and the failed read — alone.
#[test]
fn an_older_read_landing_late_keeps_a_stale_mark() {
    let refresh = js_fn(MAIN_JS, "readMedList");
    let marked = position(refresh, "const marked = listMarkedStale();");
    assert!(
        marked < position(refresh, "render(answer, patient);"),
        "{refresh}"
    );
    assert!(
        js_fn(CHART_STALE_JS, "listMarkedStale")
            .contains("return mark === LIST_OUT_OF_DATE || mark === LIST_MAY_BE_OUT_OF_DATE;"),
        "the mark is either out-of-date sentence on screen"
    );
    let draw = js_fn(CHART_STALE_JS, "sayAfterDraw");
    let owed = position(draw, "const owed = unknownLeads;");
    let ended = position(draw, "const ended = drewRead(revision);");
    let remark = position(draw, "if (marked && !ended) markListStale();");
    let say = position(
        draw,
        "else sayAfterReread(leadAtDraw(lead, revision, ended, own ? [lead, ...owed] : owed), ended, pane);",
    );
    assert!(owed < ended && ended < remark && remark < say, "{draw}");
}

/// #811 review: an interrupted act's sentence ("whether the link was recorded is NOT known … a
/// change the re-read names may be your own link") is its re-read's lead — but that read can be
/// overtaken ("Read this chart again", an own act's raised floor) and is then never drawn. So the
/// sentence is WINDOW state, like `behindAfter`: remembered with the act (`knowListBehind`), read
/// before `drewRead` forgets it, and said by whichever read ends the state, after its own lead
/// and only if that lead does not already say it — so the act's own read never says it twice.
/// Otherwise a change the clinician's own link made would be named as another source's.
///
/// "Never twice" also holds inside the owed list (#808): the act's own re-read, when OVERTAKEN,
/// speaks after the line as it stands and is owed its sentence on two counts (as the interrupted
/// act's, and as its own lead: `sayAfterDraw`). The `Set` says it once. An empty entry is skipped.
#[test]
fn an_interrupted_act_s_sentence_survives_an_overtaken_re_read() {
    let owed = js_fn(CHART_STALE_JS, "withOwed");
    for line in [
        "const line = lead || \"\";",
        "return sentences(line, ...new Set(owed.filter((s) => s && !line.includes(s))));",
    ] {
        assert!(owed.contains(line), "{line} in {owed}");
    }
    // The ONLY places it moves: remembered with an unknown, forgotten with the state.
    assert_eq!(CHART_STALE_JS.matches("unknownLeads.push(").count(), 1);
    assert_eq!(
        CHART_STALE_JS.matches("unknownLeads = ").count(),
        2,
        "its declaration and forgetBehind"
    );
}

/// The outcome line is a run of sentences from different places — Rust's refusals end without a
/// full stop ("… — nothing was done"), and the node's reach the CLI, so they are not edited. The
/// JOINER closes each part that lacks terminal punctuation and capitalises the line, so it never
/// reads "…nothing was done The chart has been read again…" (fix round 1, Minor 2). The failed
/// re-read's line joins through it too.
#[test]
fn the_outcome_line_joins_whole_sentences() {
    let join = js_fn(CHART_STALE_JS, "sentences");
    assert!(
        join.contains("/[.!?]$/.test(part) ? part : part + \".\""),
        "{join}"
    );
    assert!(
        join.contains("line.charAt(0).toUpperCase() + line.slice(1)"),
        "{join}"
    );
    let refresh = js_fn(MAIN_JS, "readMedList");
    let caught = &refresh[position(refresh, "catch (e)")..];
    assert!(caught.contains("sayReadFailed(lead, e);"), "{caught}");
    assert!(
        js_fn(CHART_STALE_JS, "sayReadFailed")
            .contains("sentences(lead, \"Could not read the chart: \" + error)"),
        "the failed read's line joins through `sentences` too"
    );
}

/// A stale refusal's re-read that FAILS leaves the old list up (an honest near-truth, principle
/// 4) but marks it out of date. Only by the newest read (after `isLatestRead`), only over a drawn
/// list, and BEFORE the banner's own read is awaited: after that await a newer read may have drawn
/// a fresh list, which must not be marked.
#[test]
fn a_failed_stale_re_read_marks_the_list_out_of_date() {
    let refresh = js_fn(MAIN_JS, "readMedList");
    let caught = &refresh[position(refresh, "catch (e)")..];
    let marked = position(
        caught,
        "if (listKnownBehind() && renderedPatient !== null) markListStale();",
    );
    assert!(
        position(caught, "if (!isLatestRead(patient, revision)) return;") < marked,
        "{refresh}"
    );
    assert!(
        marked < position(caught, "await redrawBannerAlone(patient);"),
        "{refresh}"
    );
}

/// "The list is behind the record" is WINDOW state, not one read's flag (#797 review). The re-read
/// a stale refusal sends can be overtaken — by "Read this chart again", or by the draw floor an own
/// act raises (`holdOwnAct`) — and an overtaken read's failure is never said (`isLatestRead`). So
/// the refusal is remembered BEFORE its read takes a revision, and whichever read fails last marks
/// the list. Only a list drawn from a read sent AFTER the refusal ends it (an older read landing
/// late is the record as it was); taking the list down (`holdCharts(null)`) ends it too.
#[test]
fn a_known_stale_list_outlives_the_read_that_learnt_it() {
    let refresh = js_fn(MAIN_JS, "readMedList");
    let known = position(refresh, "if (behind) knowListBehind(behind, lead);");
    assert!(
        position(refresh, "if (patient === null) return;") < known
            && known < position(refresh, "const revision = ++chartReadRevision;"),
        "{refresh}"
    );
    let know = js_fn(CHART_STALE_JS, "knowListBehind");
    assert!(
        know.contains("behindAfter = chartReadRevision;"),
        "the newest revision sent BEFORE the refusal"
    );
    // A stale refusal is its own mark (#811 review): a later "unknown" never overwrites it, and
    // it lasts only until a list read AFTER it draws (below), even while an unknown is still open.
    assert!(
        know.contains("if (recorded === \"no\") staleAfter = chartReadRevision;"),
        "{know}"
    );
    assert!(
        know.contains("else if (lead) unknownLeads.push(lead);"),
        "{know}"
    );
    assert!(
        js_fn(CHART_STALE_JS, "listKnownBehind").contains("return behindAfter !== null;"),
        "known behind until a later read draws"
    );
    let drew = js_fn(CHART_STALE_JS, "drewRead");
    let settled = position(
        drew,
        "if (staleAfter !== null && revision > staleAfter) staleAfter = null;",
    );
    let ended = position(
        drew,
        "const ended = behindAfter !== null && revision > behindAfter;",
    );
    assert!(
        settled < ended,
        "only a read sent after the refusal ends it: {drew}"
    );
    assert!(drew.contains("if (ended) forgetBehind();"), "{drew}");
    assert!(
        js_fn(CHART_STALE_JS, "holdCharts").contains("if (charts === null) forgetBehind();"),
        "no list on screen, nothing to be behind"
    );
    let forget = js_fn(CHART_STALE_JS, "forgetBehind");
    for line in [
        "behindAfter = null;",
        "staleAfter = null;",
        "unknownLeads = [];",
    ] {
        assert!(forget.contains(line), "{line} in {forget}");
    }
    // The declarations and those moves, nothing else: an own act (`holdOwnAct`) leaves the list
    // on screen as old as it was.
    assert_eq!(CHART_STALE_JS.matches("behindAfter = ").count(), 3);
    assert_eq!(
        CHART_STALE_JS.matches("staleAfter = ").count(),
        4,
        "declaration, knowListBehind, drewRead, forgetBehind"
    );
    // ...and `forgetBehind` is called from those two places only (#811 review): one more call,
    // in `holdOwnAct` say, would end the stale state on an own act with every count above intact.
    assert_eq!(
        CHART_STALE_JS.matches("forgetBehind(").count(),
        3,
        "its definition, drewRead, holdCharts"
    );
    for js in [MAIN_JS, LINK_JS, UNLINK_JS] {
        assert!(!js.contains("forgetBehind("));
    }
}

/// `markListStale` warns in the chart's warnings — ABOVE the table, never on the outcome line —
/// and disables sign-off with a worded reason. It leaves the rows: every write over a stale list
/// is refused by the backend's set check anyway. A list that draws takes the warning down.
#[test]
fn mark_list_stale_disables_sign_off_and_warns_above_the_table() {
    let mark = js_fn(CHART_STALE_JS, "markListStale");
    // Only a stale refusal still open PROVES the list out of date (#811); anything else — an
    // interrupted commit, or a value this window does not know — words the weaker "may be".
    for line in [
        "const proven = staleAfter !== null;",
        "setMessage(el(\"chart-stale\"), proven ? LIST_OUT_OF_DATE : LIST_MAY_BE_OUT_OF_DATE);",
    ] {
        assert!(mark.contains(line), "{line} in {mark}");
    }
    assert!(
        mark.contains("el(\"chart-warnings\").hidden = false;"),
        "{mark}"
    );
    assert!(mark.contains("button.disabled = true;"), "{mark}");
    // The button says what the notice says: never "is" beside "may be" (#811 review).
    for text in [
        "\"Nothing to sign off — this list is out of date\"",
        "\"Nothing to sign off — this list may be out of date\"",
    ] {
        assert!(mark.contains(text), "{text} in {mark}");
    }
    for absent in ["say(", "med-rows", "clearDrawnList", "renderedPatient ="] {
        assert!(!mark.contains(absent), "{absent} in {mark}");
    }
    assert!(
        js_fn(MAIN_JS, "drawList").contains("setMessage(el(\"chart-stale\"), \"\");"),
        "a list that draws takes the out-of-date warning down"
    );

    let warnings = position(INDEX_HTML, "<section id=\"chart-warnings\"");
    let stale = position(INDEX_HTML, "<p id=\"chart-stale\" hidden></p>");
    let unshown = position(INDEX_HTML, "<p id=\"chart-unshown\"");
    let table = position(INDEX_HTML, "<table id=\"med-table\">");
    assert!(warnings < stale && stale < unshown && unshown < table);
}

/// The two sentences this slice words itself, verbatim. The out-of-date one names the control
/// that is the way out — "Read this chart again" — rather than "reload", which this window has
/// no control for. Not an order to press it NOW (#885): beside a reconnect the server refused,
/// the failed read's own line says pressing again fails until an operator acts.
#[test]
fn the_list_out_of_date_sentence_names_the_control() {
    assert_eq!(
        js_const(CHART_STALE_JS, "READ_AGAIN"),
        "The chart has been read again — review it before you act on it."
    );
    // Single-quoted in the script (it quotes the control's name), so `js_const`, which reads
    // double-quoted pieces, cannot read it: the pieces between single quotes are joined here.
    let start = position(CHART_STALE_JS, "const LIST_OUT_OF_DATE =");
    let declaration = &CHART_STALE_JS[start..start + position(&CHART_STALE_JS[start..], ";\n")];
    let stale: String = declaration.split('\'').skip(1).step_by(2).collect();
    assert_eq!(
        stale,
        "This list is out of date: the record changed while it was on screen, and reading it \
         again failed. \"Read this chart again\" brings it up to date once the node can be read."
    );
    // #811: after an interrupted commit, neither "the record changed" nor a colleague is known.
    let start = position(CHART_STALE_JS, "const LIST_MAY_BE_OUT_OF_DATE =");
    let declaration = &CHART_STALE_JS[start..start + position(&CHART_STALE_JS[start..], ";\n")];
    let maybe: String = declaration.split('\'').skip(1).step_by(2).collect();
    assert_eq!(
        maybe,
        "This list may be out of date: whether your last act was recorded is not known, and \
         reading it again failed. \"Read this chart again\" brings it up to date once the node \
         can be read."
    );
    assert!(
        !CHART_STALE_JS.contains("your own"),
        "Rust words that, per act"
    );
}
