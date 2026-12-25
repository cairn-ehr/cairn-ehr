//! The in-DB floor's refusals must stay bare `RAISE EXCEPTION` — SQLSTATE `P0001` (#633).
//!
//! # What rests on this
//!
//! Callers in four crates classify a failed database call as *a deliberate refusal* versus *an
//! accident that befell the call*, and every one decides it by asking whether the SQLSTATE is
//! `P0001`. Three crates share one rule, `cairn_node::db_diagnosis::refusal_is_deliberate`
//! (#652):
//!
//! - `cairn-node`: the restore path (`restore::clinical`) and the node pull loop (`sync`);
//! - `cairn-gui-live`: its ports, where the answer decides whether a clerk is offered a RETRY
//!   BUTTON (#648);
//! - `cairn-gui-tauri`: the superuser and supervision panels' write-failure sentences.
//!
//! The fourth crate is `cairn-sync`, whose pull loop quarantines a refused event and does not
//! retry it forever. It keeps a mirror of the rule, held equal by a test, because its
//! `cairn-node` dependency is test-only (see `RULE_HOMES` below).
//!
//! That works only because every refusal in `db/*.sql` is raised bare. PL/pgSQL assigns
//! `P0001` to a bare `RAISE EXCEPTION`; adding `USING ERRCODE = …` replaces it with something
//! else, and the refusal instantly reads as an outage everywhere.
//!
//! # Why a test and not a comment
//!
//! The rule was, until now, stated **per door in prose**: `db/001_envelope.sql` says it above
//! `cairn_decode_hex_or_raise`, `db/048_sensitivity_stream.sql` says it for the clinical apply
//! door. Neither covers the rest of the tree, and nothing enforced either. Meanwhile
//! `cairn-sync`'s own doc asserts the general fact — *"no `USING ERRCODE` appears anywhere in
//! `db/`"* — as a premise for its routing.
//!
//! So the contract held by luck and vigilance. A well-meaning `USING ERRCODE = '22023'` on any
//! of db/045's ten registration refusals would turn a clerk's verdict into a retry button,
//! with nothing red anywhere: every existing test asserts the *message*, and the message would
//! be unchanged. This test is what makes the prose true of every file at once.
//!
//! # If this test fails
//!
//! Do not add an allow-list entry reflexively. The question to answer first is *which of the
//! classifiers should now treat this new code as a verdict* — and that is
//! [#655](https://github.com/cairn-ehr/cairn-ehr/issues/655)'s subject (the `false` half of
//! `refusal_is_deliberate` is not one thing). A deliberate exception belongs in `ALLOWED`
//! below **with its reason**, next to the classifier change that understands it.
use std::fs;
use std::path::PathBuf;

#[path = "common/sources.rs"]
mod sources;
#[path = "common/sql_text.rs"]
mod sql_text;

/// `db/`, via the shared `repo_root()` so this test passes under `cargo test` from anywhere in
/// the workspace and cannot disagree with the other catalogue guards about where the tree is.
fn db_dir() -> PathBuf {
    sources::repo_root().join("db")
}

/// Deliberate exceptions, as (file name, reason).
///
/// A row here is a promise that every `refusal_is_deliberate` caller has been taught about the
/// code in question. Adding one without doing that is the defect this file exists to prevent.
const ALLOWED: &[(&str, &str)] = &[(
    "093_reattribution_countersign.sql",
    "40001 (serialization_failure) from the withdraw's applier when a move naming the same \
     events arrived while it ran (#1219, review finding I1). It is NOT a verdict: the apply \
     must be retried. Every classifier already reads it so: the rule answers `false` for any \
     non-P0001 code, and cairn-sync's apply_failure_is_local claims class 40 (freeze, retry \
     next pass), as cairn-node's restore test does for 40001. A withdraw promoted by db/043's \
     gate 4 has the 40001 recorded in event_deferred.adjudication_error and is retried on the \
     next pass. A peer's withdraw reaches it; a local one does only when a move that reads \
     pending still holds overlay rows (#1265, #1267), and the CLI does not retry.",
)];

/// Every `*.sql` directly under `db/`, as (file name, CODE with every SQL comment stripped).
///
/// Comment-stripping is load-bearing, not tidy: `db/001` and `db/048` both *discuss* `USING
/// ERRCODE` at length in order to forbid it, so a scan that read prose would fail on the very
/// files that state the rule — the guard would be unable to pass and would be deleted.
///
/// `sql_text::without_sql_comments` rather than a local line filter, which is what #633 asked
/// for and what the house already learned: *"a stripper written twice is the drift #608 was made
/// of."* It also handles what a line filter cannot — `/* ... */` blocks, which nest in Postgres,
/// and a trailing `--` after real code on the same line.
///
/// `read_dir` is deliberately non-recursive: `db/tests/` holds SQL mirrors that legitimately
/// inject faults with an explicit errcode — that is how they simulate an outage — and they are
/// not the floor.
fn migrations() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for entry in fs::read_dir(db_dir()).expect("read db/") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("sql") {
            continue;
        }
        let sql = fs::read_to_string(&path).expect("read sql");
        out.push((
            path.file_name().unwrap().to_string_lossy().into_owned(),
            sql_text::without_sql_comments(&sql),
        ));
    }
    out.sort();
    out
}

/// No migration may set an explicit SQLSTATE on a raise. **Pure**, given the files.
#[test]
fn no_migration_overrides_the_refusal_sqlstate() {
    let mut offenders: Vec<String> = Vec::new();

    for (name, code) in migrations() {
        if ALLOWED.iter().any(|(allowed, _)| *allowed == name) {
            continue;
        }
        // Case-insensitive, and tolerant of the whitespace PL/pgSQL allows between the
        // keywords, so `using errcode=` and `USING   ERRCODE  =` are both caught. Matching the
        // two keywords rather than the whole `RAISE … USING ERRCODE` statement is deliberate:
        // the statement can span lines, and there is no legitimate other use of the pair.
        // Whitespace is squashed across the WHOLE file rather than per line, because `RAISE …
        // USING ERRCODE` may be split over two lines and a per-line scan would miss exactly the
        // formatting a reviewer is least likely to notice. The cost is that a line number cannot
        // be reported — `without_sql_comments` collapses comments to a single space, so offsets
        // no longer map to the source — so the file name is named and the reader greps.
        let squashed: String = code
            .to_ascii_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if squashed.contains("using errcode") {
            offenders.push(name);
        }
    }

    assert!(
        offenders.is_empty(),
        "these db/*.sql files set an explicit SQLSTATE on a raise: {offenders:?}\n\n\
         Every refusal in the floor must be a BARE `RAISE EXCEPTION` (P0001). Every \
         classifier routes on that — both pull loops, cairn-node's restore path, two window \
         panels, and cairn-gui-live's funnel ports, where it decides whether a clerk is shown a \
         retry button for a verdict they can never retry past (#648). An explicit errcode here \
         makes \
         that refusal read as an OUTAGE everywhere, silently, with its message unchanged.\n\n\
         If the override is intended, teach every classifier about the new code first (#655), \
         then add the file to `ALLOWED` with the reason."
    );
}

/// The guard must be able to SEE a violation. A scan that silently matched nothing — a wrong
/// `db/` path, an extension filter that excluded everything, comment-stripping that ate the
/// code — would pass the test above forever while enforcing nothing.
///
/// This is the lesson of 2026-08-19 applied in miniature: a guard defined over the list it
/// guards is not a guard. So: assert the corpus is non-trivial, and assert the predicate fires
/// on a line that genuinely contains the thing.
#[test]
fn the_scan_actually_reads_the_migrations_and_can_detect_a_violation() {
    let files = migrations();
    assert!(
        files.len() > 30,
        "only {} db/*.sql files found — the scan is looking in the wrong place, and the guard \
         above is passing vacuously",
        files.len()
    );
    assert!(
        files.iter().any(|(n, _)| n == "001_envelope.sql"),
        "db/001_envelope.sql must be in the corpus; got {:?}",
        files.iter().map(|(n, _)| n).collect::<Vec<_>>()
    );

    // Every migration must still have CODE after comment-stripping, or the strip is too greedy.
    for (name, code) in &files {
        assert!(
            !code.trim().is_empty(),
            "{name} has no code left after comment-stripping — the filter is eating real lines"
        );
    }

    // And the predicate itself, on the exact shapes PL/pgSQL accepts.
    for probe in [
        "RAISE EXCEPTION 'x' USING ERRCODE = '22023';",
        "raise exception 'x' using errcode='22023';",
        "  RAISE EXCEPTION 'x'  USING   ERRCODE  = '22023';",
    ] {
        let squashed: String = probe
            .to_ascii_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            squashed.contains("using errcode"),
            "the predicate must catch {probe:?}"
        );
    }

    // A bare raise — the shape the whole floor uses — must NOT match.
    let bare: String = "RAISE EXCEPTION 'a legible refusal';"
        .to_ascii_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        !bare.contains("using errcode"),
        "a bare RAISE EXCEPTION is the CORRECT shape and must not be flagged"
    );
}

/// The rule that reads this contract has ONE home, plus one mirror a test holds equal (#652).
///
/// It used to be written out three times (`cairn-sync`, the restore path, `cairn-gui-live`) and
/// compared inline a fourth time in the node pull loop, each copy asking the others to "keep
/// the two identical". The rule drives a decision, so a copy that drifted would have cost a
/// wrong verdict: a frozen peer link, a pen full of events nobody refused, or a retry button on
/// a registration that can never succeed (#648).
///
/// This fails when a definition of either function appears in a file [`rule_search_files`]
/// walks and [`RULE_HOMES`] does not list. Import
/// `cairn_node::db_diagnosis::{refusal_is_deliberate, sqlstate_of}` instead.
///
/// **What it does not catch**, so nobody reads more into a green run than it proves:
/// - a copy under another name, or an inline `== Some("P0001")` (it matches the two NAMES);
/// - a definition with something between the name and the parenthesis (`fn sqlstate_of<'a>(`);
/// - a helper in a `tests/` or `benches/` directory, which the walk skips. A test-local copy
///   cannot change a shipped verdict, but it can drift from the rule it imitates
///   (`tests/db_diagnosis.rs` carried one until #652).
#[test]
fn the_refusal_rule_is_defined_only_where_listed() {
    let root = sources::repo_root();
    let files = rule_search_files();
    for (definition, allowed) in RULE_HOMES {
        let homes: Vec<String> = files
            .iter()
            .filter(|path| sources::read_source(path).contains(definition))
            .map(|path| relative_to(&root, path))
            .collect();
        assert_eq!(
            homes, *allowed,
            "`{definition}…` is defined somewhere this guard does not list (#652). Import \
             cairn_node::db_diagnosis's instead: a second copy can drift, and this rule decides \
             whether a failure is a verdict or an accident."
        );
    }
}

/// Every `.rs` file under the three trees that ship (`crates/`, `cairn-gui/`, `extensions/`),
/// at ANY depth, outside `target/`, `tests/` and `benches/` directories.
///
/// The recursive `source_files` walk and not `production_rust_files`, on purpose: that one looks
/// only one level down for `<crate>/src`, so it misses the nested `cairn-gui/cairn-gui-tabs/*`
/// crates. A copy of the rule is as wrong there as anywhere.
fn rule_search_files() -> Vec<PathBuf> {
    let root = sources::repo_root();
    let trees: Vec<PathBuf> = ["crates", "cairn-gui", "extensions"]
        .iter()
        .map(|tree| root.join(tree))
        .collect();
    sources::source_files(&trees, &["target", "tests", "benches"], &["rs"])
}

/// `path` as the guard reports and compares it: relative to the repo root.
fn relative_to(root: &std::path::Path, path: &std::path::Path) -> String {
    path.strip_prefix(root)
        .expect("the walk starts at the repo root")
        .display()
        .to_string()
}

/// Each definition the guard counts, up to the opening parenthesis, with the files that may
/// hold it, relative to the repo root and SORTED, because the walk returns sorted paths.
///
/// `crates/cairn-node/src/db_diagnosis/refusal.rs` is the home. `cairn-sync` is the one mirror:
/// it is a binary-only crate whose `cairn-node` dependency is a DEV-dependency on purpose (the
/// crates stay separable, #878; the same wall `EXIT_INCOMPLETE` meets, #594), so its production
/// code cannot import the home. Its test `refusal_is_deliberate_agrees_with_cairn_nodes`
/// compares the two over a table of codes instead. `sqlstate_of` has no mirror: `cairn-sync`
/// never holds an `anyhow::Error`.
const RULE_HOMES: [(&str, &[&str]); 2] = [
    (
        "fn refusal_is_deliberate(",
        &[
            "crates/cairn-node/src/db_diagnosis/refusal.rs",
            "crates/cairn-sync/src/main.rs",
        ],
    ),
    (
        "fn sqlstate_of(",
        &["crates/cairn-node/src/db_diagnosis/refusal.rs"],
    ),
];

/// The guard above passes vacuously if its patterns stop matching what a definition looks
/// like, or if its walk stops reaching the places a copy has lived. So: each pattern must match
/// the shape the copies were written in and must not match a mere call or a mention in a doc,
/// and the walk must reach the file the third copy lived in and the nested tab crates.
#[test]
fn the_guard_can_see_a_second_home() {
    let a_copy = "fn refusal_is_deliberate(sqlstate: Option<&str>) -> bool {\n\
                  pub fn sqlstate_of(e: &anyhow::Error) -> Option<&str> {";
    let a_use = "if refusal_is_deliberate(sqlstate_of(&e)) { /* see `sqlstate_of` */ }";
    for (definition, _) in RULE_HOMES {
        assert!(
            a_copy.contains(definition),
            "{definition} must match a copy"
        );
        assert!(!a_use.contains(definition), "{definition} matched a call");
    }

    let root = sources::repo_root();
    let walked: Vec<String> = rule_search_files()
        .iter()
        .map(|path| relative_to(&root, path))
        .collect();
    for must_reach in [
        // Where the third copy lived until #652.
        "cairn-gui/cairn-gui-live/src/error.rs",
        // A nested crate, two levels under its tree: the depth a one-level scan misses.
        "cairn-gui/cairn-gui-tabs/cairn-gui-tab-note/src/lib.rs",
    ] {
        assert!(
            walked.iter().any(|path| path == must_reach),
            "the guard's walk no longer reaches {must_reach}, so a copy of the rule there \
             would pass unseen"
        );
    }
}

/// The mirror's equality test must still exist. `the_refusal_rule_is_defined_only_where_listed`
/// allows `cairn-sync` a second definition only because that test holds it equal; deleting the
/// test would leave an unpinned copy that this file still lists as allowed. (It checks that the
/// test is there by name, not what its body asserts.)
#[test]
fn the_cairn_sync_mirror_is_still_held_equal_by_its_test() {
    let sync_main =
        sources::read_source(&sources::repo_root().join("crates/cairn-sync/src/main.rs"));
    assert!(
        sync_main.contains("fn refusal_is_deliberate_agrees_with_cairn_nodes()"),
        "cairn-sync's copy of the P0001 rule is allowed only while a test compares it with \
         cairn_node::db_diagnosis::refusal_is_deliberate (#652). Restore that test, or retire \
         the copy and remove it from RULE_HOMES."
    );
}

/// The prose this test generalises must still be there.
///
/// If somebody deletes db/001's statement of the contract, the reason for this test disappears
/// from the place a reader of the SQL would look for it. Pinning the prose keeps the *why*
/// next to the code, which is the house rule; pinning it HERE rather than in db/001 is what
/// makes deleting it fail.
#[test]
fn the_per_door_prose_that_states_the_contract_is_still_present() {
    let envelope = fs::read_to_string(db_dir().join("001_envelope.sql")).expect("db/001");
    assert!(
        envelope.contains("USING ERRCODE"),
        "db/001_envelope.sql no longer discusses the USING ERRCODE contract — four crates \
         route on it (see this file's module doc), so the rule needs to stay stated where the \
         floor's own readers will find it"
    );
}
