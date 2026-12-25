//! Guards on the webview's half of #797, the SENDING side: every "the screen is behind the
//! record" refusal (`retry: { after_reread }`) re-reads the WHOLE chart, flagged with its cause,
//! and every re-read measures the change from the set the clinician holds, moved on by their
//! own acts only. What a re-read SAYS once it lands, and the out-of-date mark over a list that
//! could not be re-read, are guarded in `stale_list_webview_tests.rs` (split out, #809, to keep
//! both under 500 lines).
//!
//! The fixes live in `main.js`, `chart_stale.js`, `link.js` and `unlink.js`, which have no test
//! rig of their own (no npm or bundler: main.js's header, issue #332). So, like
//! `chart_view_webview_tests.rs`, each guard reads the script's source (`crate::source_guard`) and
//! pins the ORDER or the CHOICE the fix is. The behaviour was walked headlessly (a stub `invoke`
//! in a browser) when it was written — see the PR that added this file.
use crate::source_guard::{js_fn, position};

const MAIN_JS: &str = include_str!("../src-ui/main.js");
const CHART_STALE_JS: &str = include_str!("../src-ui/chart_stale.js");
const LINK_JS: &str = include_str!("../src-ui/link.js");
const UNLINK_JS: &str = include_str!("../src-ui/unlink.js");
const HOLDS_JS: &str = include_str!("../src-ui/holds.js");
/// The note pane's two scripts as one text: notes.js, and its save queue notes_save.js.
const NOTES_JS: &str = concat!(
    include_str!("../src-ui/notes.js"),
    include_str!("../src-ui/notes_save.js")
);
const DISCARD_JS: &str = include_str!("../src-ui/notes_discard.js");

/// The arguments of every `refresh(…)` call in `body`, split at top-level commas (a lead such as
/// `el("outcome").textContent` carries its own parentheses).
fn refresh_calls(body: &str) -> Vec<Vec<String>> {
    let mut calls = Vec::new();
    for at in refresh_call_starts(body) {
        let mut args = vec![String::new()];
        let mut depth = 0;
        for c in body[at + "refresh(".len()..].chars() {
            match c {
                '(' => depth += 1,
                ')' if depth == 0 => break,
                ')' => depth -= 1,
                ',' if depth == 0 => {
                    args.push(String::new());
                    continue;
                }
                _ => {}
            }
            args.last_mut().expect("one argument at least").push(c);
        }
        calls.push(args.into_iter().map(|a| a.trim().to_string()).collect());
    }
    calls
}

/// Every re-read measures the change from the HELD set (`heldCharts`, chart_stale.js): the chart
/// the clinician holds — what the window last DREW, moved on by their own acts and by nothing else
/// (the maintainer's rule, 2026-10-17). Not a per-call argument: a baseline living in ONE call let
/// every OTHER re-read (a stale Stop's, "Read this chart again") compare against the pre-act set
/// and announce the clinician's own link back to them (fix round 1, Important 1).
#[test]
fn every_re_read_sends_the_held_set() {
    assert!(MAIN_JS.contains("async function refresh(lead, behind) {"));
    let refresh = js_fn(MAIN_JS, "readMedList");
    assert!(
        refresh.contains(
            "await invoke(\"med_list\", { patientId: patient, seenCharts: heldCharts });"
        ),
        "{refresh}"
    );
    // `renderedCharts` stays what every WRITE's set check sends; it is never the baseline.
    assert!(!refresh.contains("renderedCharts"), "{refresh}");
}

/// The held set follows what is DRAWN: `drawList` sets it beside `renderedCharts`; `clearChart`
/// (a chart change) and `showUnshownList` (nothing drawn) empty it. Only chart_stale.js assigns it.
#[test]
fn the_held_set_is_what_was_drawn() {
    let draw = js_fn(MAIN_JS, "drawList");
    assert!(
        position(draw, "renderedCharts = view.charts;")
            < position(draw, "holdCharts(view.charts);"),
        "{draw}"
    );
    for name in ["clearChart", "showUnshownList"] {
        let body = js_fn(MAIN_JS, name);
        assert!(body.contains("holdCharts(null);"), "{name}: {body}");
    }
    assert!(CHART_STALE_JS.contains("let heldCharts = null;"));
    assert!(js_fn(CHART_STALE_JS, "holdCharts").contains("heldCharts = charts;"));
    for (file, js) in [
        ("main.js", MAIN_JS),
        ("link.js", LINK_JS),
        ("unlink.js", UNLINK_JS),
    ] {
        assert!(
            !js.contains("heldCharts ="),
            "{file} assigns the held set itself"
        );
    }
}

/// The clinician's own recorded verdict moves the held set by ITS delta, the moment the report
/// lands and before any re-read is sent — so their own change is silent in EVERY later re-read,
/// while a colleague's still differs and is named. Both recorded paths hand over the charts the
/// act touched and `report.charts_after`; no re-read carries a baseline of its own.
#[test]
fn an_own_judgement_re_reads_against_the_set_it_left() {
    let send = js_fn(LINK_JS, "sendJudgement");
    let recorded = &send[..position(send, "catch (failure)")];
    let shown = js_fn(UNLINK_JS, "showUnlinkReport");
    for (body, held) in [
        (
            recorded,
            "holdOwnAct(sent.charts.concat(sent.otherCharts), report.charts_after);",
        ),
        (shown, "holdOwnAct(sent.charts, report.charts_after);"),
    ] {
        let moved = position(body, held);
        let calls = refresh_calls(body);
        assert_eq!(calls.len(), 2, "both re-reads of a recorded verdict");
        // EVERY re-read is sent after the held set moved, so each is newer than the floor
        // `holdOwnAct` may raise (`an_own_act_outdates_every_read_sent_before_it`).
        for (at, _) in body.match_indices("await refresh(") {
            assert!(moved < at, "{body}");
        }
        // No per-call baseline: a lead, and at most the report's stale FLAG (never a chart set).
        for args in calls {
            let flag = args.get(1).map(String::as_str);
            assert!(
                args.len() <= 2 && matches!(flag, None | Some("report.behind_the_record")),
                "no per-call baseline: {args:?}"
            );
        }
    }
    let own = js_fn(CHART_STALE_JS, "holdOwnAct");
    assert!(
        own.contains("const moved = applyOwnAct(heldCharts, touched, after, displayedPatient);"),
        "{own}"
    );
}

/// A re-read SENT before the clinician's own act landed is answered by Rust against the pre-act
/// held set, so it would name their own change — and, drawn after the report, overwrite "Linked
/// —" (fix round 2). So when `holdOwnAct` MOVES the held set it also raises the draw floor
/// (`drawnRevision = ++chartReadRevision`, as `clearChart` does): no read sent before the act can
/// draw, and the act's own re-read, sent after, is newer and does. Only inside that branch: an act
/// that changed nothing must not drop a colleague's read already in flight.
#[test]
fn an_own_act_outdates_every_read_sent_before_it() {
    let own = js_fn(CHART_STALE_JS, "holdOwnAct");
    let moved_at = position(own, "if (!sameCharts(moved, heldCharts)) {");
    let branch = &own[moved_at..moved_at + position(&own[moved_at..], "\n  }")];
    assert!(branch.contains("heldCharts = moved;"), "{own}");
    assert!(
        branch.contains("drawnRevision = ++chartReadRevision;"),
        "{own}"
    );
    assert_eq!(own.matches("drawnRevision").count(), 1, "{own}");
    assert_eq!(own.matches("heldCharts = ").count(), 1, "{own}");

    let same = js_fn(CHART_STALE_JS, "sameCharts");
    assert!(
        same.contains("if (a === null || b === null) return a === b;"),
        "{same}"
    );
    assert!(
        same.contains("ordered(a).join() === ordered(b).join()"),
        "{same}"
    );
}

/// `applyOwnAct` is pure and anchored on the chart on screen: no held set or no recorded set
/// leaves it as it is; if the anchor ended in the act's result, the touched charts are replaced
/// by that result; if it ended on the OTHER side of the act (an unlink, answered elsewhere), by
/// what the act left there; if the act never touched it, the held set is unchanged — a foreign
/// change is never silenced.
#[test]
fn an_own_act_moves_the_held_set_by_its_own_delta_only() {
    let apply = js_fn(CHART_STALE_JS, "applyOwnAct");
    let empty = position(apply, "if (held === null || !after) return held;");
    let untouched = position(apply, "const untouched = without(held, touched);");
    let joined = position(
        apply,
        "if (after.includes(anchor)) return ordered(untouched.concat(after));",
    );
    let other = position(
        apply,
        "if (touched.includes(anchor)) return ordered(untouched.concat(without(touched, after)));",
    );
    let unchanged = position(apply, "\n  return held;");
    assert!(empty < untouched && untouched < joined && joined < other && other < unchanged);
    for impure in ["heldCharts", "displayedPatient", "el(", "say("] {
        assert!(!apply.contains(impure), "applyOwnAct reads {impure}");
    }
    // The two helpers it is built from, whose one-character slips no branch guard above would see
    // (#797 review): a dropped `!` in `without` keeps every touched chart, so an own Unlink stays
    // held and is announced back as "No longer part of it"; an `ordered` that stops sorting makes
    // `sameCharts` call an unmoved set moved, raising the draw floor over a colleague's read.
    assert!(
        js_fn(CHART_STALE_JS, "without").contains("return ids.filter((id) => !gone.includes(id));"),
        "without"
    );
    assert!(
        js_fn(CHART_STALE_JS, "ordered").contains("return [...new Set(ids)].sort();"),
        "ordered"
    );
    assert!(
        js_fn(CHART_STALE_JS, "sameCharts")
            .contains("return ordered(a).join() === ordered(b).join();"),
        "sameCharts"
    );
}

/// Every handler a stale refusal reaches re-reads the WHOLE chart, flagged stale (so a failed
/// re-read marks the list): Compare, the review panel's Compare, a link-panel judgement, a
/// review-panel verdict, sign-off, cease, withhold and release (#832), and a note's Sign and Discard. The flag is
/// `behindTheRecord(failure)` — directly or through `reread` — and only that helper reads
/// `after_reread`.
#[test]
fn every_after_reread_handler_re_reads_the_whole_chart_stale() {
    let behind = js_fn(CHART_STALE_JS, "behindTheRecord");
    assert!(
        behind.contains("return (retry && retry.after_reread) || null;"),
        "{behind}"
    );
    assert_eq!(
        [
            CHART_STALE_JS,
            LINK_JS,
            UNLINK_JS,
            MAIN_JS,
            HOLDS_JS,
            NOTES_JS,
            DISCARD_JS
        ]
        .iter()
        .map(|js| js.matches(".after_reread").count())
        .sum::<usize>(),
        1,
        "only behindTheRecord reads the cause off a failure"
    );
    // #811 review: the retry is an OBJECT now (`{ after_reread: "no" | "unknown" }`). Code
    // written from a comment that still calls it the string `"after_reread"` would compare
    // `failure.retry === "after_reread"` — always false, so no re-read and a live button over a
    // commit that may have landed — and the property count above would not see it. So the string
    // appears in no script, comment or code. Every script in src-ui, so a new one is covered.
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src-ui");
    for entry in std::fs::read_dir(&dir).expect("src-ui is readable") {
        let path = entry.expect("a directory entry").path();
        if path.extension().is_some_and(|e| e == "js") {
            let js = std::fs::read_to_string(&path).expect("a readable script");
            for spelt in ["\"after_reread\"", "'after_reread'"] {
                assert!(!js.contains(spelt), "{spelt} in {}", path.display());
            }
        }
    }
    for (file, js, name) in [
        ("link.js", LINK_JS, "compare"),
        ("link.js", LINK_JS, "sendJudgement"),
        ("unlink.js", UNLINK_JS, "compareLinked"),
        ("unlink.js", UNLINK_JS, "showUnlinkFailure"),
        ("main.js", MAIN_JS, "signOff"),
        ("main.js", MAIN_JS, "cease"),
        ("holds.js", HOLDS_JS, "withhold"),
        ("holds.js", HOLDS_JS, "release"),
        ("notes.js", NOTES_JS, "signNote"),
        ("notes_discard.js", DISCARD_JS, "discardNote"),
    ] {
        let body = js_fn(js, name);
        // The catch block alone, to its closing `  }` (signOff's and cease's success re-read
        // follows it); showUnlinkFailure IS the catch.
        let caught = match body.find("catch (failure)") {
            Some(at) => {
                let rest = &body[at..];
                &rest[..rest.find("\n  }").unwrap_or(rest.len())]
            }
            None => body,
        };
        let calls = refresh_calls(caught);
        assert!(!calls.is_empty(), "{file} {name} re-reads nothing: {body}");
        let gates = refresh_gates(caught);
        // One gate per call, or the zip below would silently skip a call (#797 fix review).
        assert_eq!(calls.len(), gates.len(), "{file} {name}");
        for (args, gate) in calls.iter().zip(gates) {
            let flag = args.get(1).map(String::as_str);
            // The flag, AND the condition the call sits under (#797 review): `if (!reread && …)`
            // would pass the right flag yet re-read on every OTHER failure and never on a stale one.
            let derived = match flag {
                // Unconditional: the act re-reads whatever failed, flagged by what it was.
                Some("behindTheRecord(failure)") => gate.is_none(),
                Some("reread") => {
                    body.contains("const reread = behindTheRecord(failure);")
                        && gate.is_some_and(|g| g.starts_with("reread && "))
                }
                _ => false,
            };
            assert!(derived, "{file} {name}: refresh{args:?} under {gate:?}");
        }
    }
}

/// Where each `refresh(` CALL in `body` starts — every occurrence but the declaration. The one
/// source of positions for both [`refresh_calls`] and [`refresh_gates`], so the two always describe
/// the same calls, whatever keyword is in front of them (`await`, `void`, `return`).
fn refresh_call_starts(body: &str) -> Vec<usize> {
    body.match_indices("refresh(")
        .map(|(at, _)| at)
        // `function refresh(` is the declaration, not a call.
        .filter(|&at| !body[..at].ends_with("function "))
        .collect()
}

/// For each `refresh(` call in `body` ([`refresh_call_starts`]), in order: the condition of the
/// `if` it sits directly under (`if (c) await refresh(…)`, or `if (c) {` with the call as the
/// block's first statement), or `None` when the call is a statement of its own. A leading `await`,
/// `void` or `return` is stepped over. Pure; the condition is what follows `if (` up to the end of
/// the line.
fn refresh_gates(body: &str) -> Vec<Option<&str>> {
    refresh_call_starts(body)
        .into_iter()
        .map(|at| {
            let before = body[..at].trim_end();
            let before = ["await", "void", "return"]
                .iter()
                .find_map(|kw| before.strip_suffix(kw))
                .map_or(before, str::trim_end);
            // `if (c) {` on the line above: step back over the block's opening brace.
            let before = before.strip_suffix('{').map_or(before, str::trim_end);
            let line_start = before.rfind('\n').map_or(0, |n| n + 1);
            let line = before[line_start..].trim_start();
            let cond = line
                .strip_prefix("} else if (")
                .or_else(|| line.strip_prefix("else if ("))
                .or_else(|| line.strip_prefix("if ("))?;
            Some(cond)
        })
        .collect()
}

/// A partly-recorded "Different people" is a success report that may still be behind the record
/// (`LinkReportView::behind_the_record`, #797 review): both success re-reads in `sendJudgement`
/// pass that flag, so a failed re-read after it marks the list as a stale refusal's would.
#[test]
fn a_recorded_judgement_re_reads_flagged_with_its_report() {
    let send = js_fn(LINK_JS, "sendJudgement");
    let tried = &send[..position(send, "catch (failure)")];
    let calls = refresh_calls(tried);
    assert_eq!(calls.len(), 2, "{tried}");
    for args in calls {
        assert_eq!(
            args.get(1).map(String::as_str),
            Some("report.behind_the_record"),
            "{args:?}"
        );
    }
}
