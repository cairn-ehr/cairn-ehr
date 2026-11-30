//! ADR-0118 decision 7, pinned: every site that invokes a projection function passes the event
//! through `cairn_event_as_projected` (db/005), so a reattributed event is never projected under
//! its signed chart. DB-free; reads `db/[0-9]*.sql`.
//!
//! # What counts as a site
//!
//! - every dynamic dispatch, a `%I(` inside a `format(` (db/039's is on the line AFTER its
//!   `EXECUTE format(`, so the line is what is matched, not the `EXECUTE`);
//! - every direct call of a registered applier, by name.
//!
//! A new site fails [`every_dispatch_site_is_known`] or [`every_direct_applier_call_is_known`]
//! until it is added below, either routed (its line must name `cairn_event_as_projected(`) or as
//! an exception with its reason. Spike 2 found three sites where the design assumed one; this is
//! what keeps a fourth from being missed.

#[path = "common/sources.rs"]
mod sources;
#[path = "common/sql_text.rs"]
mod sql_text;

/// Known dispatch lines: (file, a substring identifying the line, Some(reason) for an exception
/// that is not routed, None for a site that must route).
const DISPATCH_SITES: &[(&str, &str, Option<&str>)] = &[
    (
        "db/005_submit.sql",
        "USING cairn_event_as_projected(NEW)",
        None,
    ),
    (
        "db/005_submit.sql",
        "USING cairn_event_as_projected(e)",
        None,
    ),
    (
        "db/005_submit.sql",
        "'SELECT %I($1, $2)', v_fn) USING p_type, b",
        Some("the twin-check registry dispatches a CHECK over a body, not a projection"),
    ),
    (
        "db/039_projection_registry.sql",
        "(SELECT %I(cairn_event_as_projected(el)) FROM event_log el",
        None,
    ),
    (
        "db/091_reattribution.sql",
        "USING cairn_event_as_projected(e)",
        None,
    ),
];

/// Known direct applier calls: (file, the call, reason it need not route).
const DIRECT_CALLS: &[(&str, &str, &str)] = &[
    (
        "db/055_link_precedence_refold.sql",
        "patient_link_apply(r.el)",
        "a link event never moves (ADR-0118 decision 5), so its signed chart is its chart",
    ),
    (
        "db/093_reattribution_countersign.sql",
        "event_reattribution_apply(v_held)",
        "a move is identity-plane, which no overlay moves (cairn_event_type_movable), so its \
         signed chart is its chart",
    ),
    (
        "db/093_reattribution_countersign.sql",
        "event_reattribution_apply(v_other)",
        "the withdraw's re-run of another move: identity-plane, so its signed chart is its chart",
    ),
];

/// Every migration, with its SQL comments removed (a commented-out dispatch is not a site).
fn migrations() -> Vec<(String, String)> {
    let root = sources::repo_root();
    let mut out: Vec<(String, String)> = std::fs::read_dir(root.join("db"))
        .expect("db/ is readable")
        .map(|e| e.expect("a db/ entry").path())
        .filter(|p| {
            p.extension().is_some_and(|x| x == "sql")
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()))
        })
        .map(|p| {
            let rel = format!("db/{}", p.file_name().unwrap().to_string_lossy());
            (
                rel,
                sql_text::without_sql_comments(&sources::read_source(&p)),
            )
        })
        .collect();
    out.sort();
    assert!(
        out.len() > 80,
        "the migration sweep collapsed: {}",
        out.len()
    );
    out
}

#[test]
fn every_dispatch_site_is_known() {
    let mut unknown = Vec::new();
    let mut seen = vec![false; DISPATCH_SITES.len()];
    for (file, sql) in migrations() {
        for line in sql.lines().filter(|l| l.contains("%I(")) {
            match DISPATCH_SITES
                .iter()
                .position(|(f, anchor, _)| *f == file && line.contains(anchor))
            {
                Some(i) => {
                    seen[i] = true;
                    if DISPATCH_SITES[i].2.is_none() {
                        assert!(
                            line.contains("cairn_event_as_projected("),
                            "{file}: a projection dispatch does not route through \
                             cairn_event_as_projected: {line}"
                        );
                    }
                }
                None => unknown.push(format!("{file}: {}", line.trim())),
            }
        }
    }
    assert!(
        unknown.is_empty(),
        "dispatch sites this guard does not know. A projection dispatch must pass its row \
         through cairn_event_as_projected (ADR-0118 decision 7); add it to DISPATCH_SITES, \
         routed or as an exception with its reason: {unknown:#?}"
    );
    for ((file, anchor, _), seen) in DISPATCH_SITES.iter().zip(seen) {
        assert!(
            seen,
            "{file} no longer has the listed site `{anchor}`: update the list"
        );
    }
}

/// Every registered applier: the function named in a `cairn_projection_apply` registration row,
/// `('<type>', '<fn>', ARRAY[...]`. Read from the registrations, not from a naming convention:
/// not every applier ends in `_apply` (`medication_dose_seed_initial`).
fn appliers(migrations: &[(String, String)]) -> Vec<String> {
    let mut names = Vec::new();
    for (_, sql) in migrations {
        // Rows break across lines (`'fn',\n     ARRAY[...]`): match on whitespace-collapsed text.
        let flat = sql.split_whitespace().collect::<Vec<_>>().join(" ");
        for (i, _) in flat.match_indices("', ARRAY[") {
            let before = &flat[..i];
            if let Some(open) = before.rfind('\'') {
                names.push(before[open + 1..].to_string());
            }
        }
    }
    names.sort();
    names.dedup();
    assert!(names.len() > 30, "the applier sweep collapsed: {names:?}");
    assert!(
        names.iter().any(|n| n == "medication_dose_seed_initial"),
        "{names:?}"
    );
    names
}

#[test]
fn every_direct_applier_call_is_known() {
    let m = migrations();
    let names = appliers(&m);
    let mut unknown = Vec::new();
    for (file, sql) in &m {
        let tokens: Vec<&str> = sql.split_whitespace().collect();
        for w in tokens.windows(2) {
            if !(w[0].eq_ignore_ascii_case("PERFORM") || w[0].eq_ignore_ascii_case("SELECT")) {
                continue;
            }
            let Some((called, _)) = w[1].split_once('(') else {
                continue;
            };
            if names.iter().any(|n| n == called)
                && !DIRECT_CALLS
                    .iter()
                    .any(|(f, call, _)| f == file && w[1].starts_with(call))
            {
                unknown.push(format!("{file}: {} {}", w[0], w[1]));
            }
        }
    }
    assert!(
        unknown.is_empty(),
        "direct calls of a projection applier this guard does not know. Dispatch through the \
         registry, or pass the row through cairn_event_as_projected and list it: {unknown:#?}"
    );
}
