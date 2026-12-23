//! #476 — no comment, doc or message may call the test advisory lock "cluster-wide".
//!
//! PostgreSQL advisory locks are scoped **per database**. `db::test_serial_guard` serializes
//! the DB-gated suites only because every caller takes it on the SAME database
//! (`CAIRN_TEST_PG`); a suite that took it on `cairn_test2` would not serialize against the
//! others at all. For months ~124 comments said the lock was "cluster-wide" — the practice was
//! right, the explanation wrong, and a wrong explanation is exactly what lets someone
//! "helpfully" point a guard at another database and silently lose it. The phrase spread by
//! copy: plans carried it in their code snippets, and every suite built from a plan inherited
//! it. So this guard reads plans (`docs/`) as well as code.
//!
//! # The rule
//!
//! A line containing the word is an offender unless it also carries one of [`ALLOWED`]'s
//! fragments, each a genuinely cluster-wide thing (a role, the `NOTIFY` queue) or a line that
//! names the per-database contrast or quotes the refuted wording. An allowlist rather than a
//! list of forbidden phrasings, deliberately: a denylist fails open on the next rewording, while
//! a new legitimate use costs one entry here.
//!
//! Pure source inspection: no database, no `mod common` (see `common/sources.rs`).

#[path = "common/sources.rs"]
mod sources;

use std::path::Path;

/// The word this guard watches.
const WORD: &str = "cluster-wide";

/// Fragments that make a line carrying [`WORD`] legitimate.
const ALLOWED: &[&str] = &[
    // The line states the contrast outright ("per-database, not cluster-wide").
    "per-database",
    "per database",
    "PER DATABASE",
    // Roles really are cluster-wide objects in PostgreSQL.
    "role is cluster-wide",
    "roles are cluster-wide",
    // `NOTIFY` really does take a cluster-wide lock on the notification queue.
    "notification queue",
    "`NOTIFY`",
    // db/050: the bounded effect of a peer's batch on the whole cluster, nothing to do with locks.
    "cluster-wide effect",
    // Quoting the refuted wording in order to refute it. Pinned by the full quote, not by a
    // bare opening quote mark, which would also pass `.expect("cluster-wide test lock")`.
    "the \"cluster-wide\" wording", // crates/cairn-node/src/db.rs
    "\"cluster-wide regardless of which database", // crates/cairn-sync/src/main.rs
    "\"cluster-wide\" advisory-lock comments", // the #471-#475 sweep plan
];

/// Is `line` an unexplained use of [`WORD`]? Pure, so the rule itself is tested below.
fn offends(line: &str) -> bool {
    line.contains(WORD) && !ALLOWED.iter().any(|fragment| line.contains(fragment))
}

#[test]
fn no_line_calls_the_test_advisory_lock_cluster_wide() {
    let root = sources::repo_root();
    let roots: Vec<_> = [
        "crates",
        "cairn-gui",
        "db",
        "docs",
        "extensions",
        "scripts",
        "matcher",
        ".github",
    ]
    .iter()
    .map(|d| root.join(d))
    .collect();
    let files = sources::source_files(
        &roots,
        &["target", ".venv", "node_modules", "site"],
        // `yml`: the CI workflow carried the claim too (rust.yml, #476 review).
        &["rs", "sql", "md", "sh", "py", "yml"],
    );

    // Anti-vacuity: a collapsed walk reports the same green as a clean tree.
    assert!(
        files.len() > 500,
        "the sweep found only {} files — it has collapsed, and a collapsed sweep proves nothing",
        files.len()
    );

    let this_file = Path::new(file!())
        .file_name()
        .expect("file!() names a file");
    let mut offenders = Vec::new();
    let mut allowed_seen = 0;
    for path in &files {
        // This file names the word in every fragment and comment above.
        if path.file_name() == Some(this_file) {
            continue;
        }
        let rel = path
            .strip_prefix(&root)
            .unwrap_or(path)
            .display()
            .to_string();
        for (i, line) in sources::read_source(path).lines().enumerate() {
            if offends(line) {
                offenders.push(format!("{rel}:{}: {}", i + 1, line.trim()));
            } else if line.contains(WORD) {
                allowed_seen += 1;
            }
        }
    }

    // Positive control: the tree holds several legitimate uses (roles, NOTIFY). Finding none
    // means the read broke, not that the tree is clean.
    assert!(
        allowed_seen > 0,
        "the sweep saw no allowed use of {WORD:?} — the read is broken and this guard is vacuous"
    );
    assert!(
        offenders.is_empty(),
        "these lines say {WORD:?}:\n  {}\n\n\
         PostgreSQL advisory locks are scoped PER DATABASE (#476). If the line is about \
         db::test_serial_guard, say per-database instead. If the thing really is cluster-wide \
         (a role, the NOTIFY queue), add a fragment to ALLOWED in this file.",
        offenders.join("\n  ")
    );
}

#[test]
fn the_rule_flags_the_lock_and_spares_what_really_is_cluster_wide() {
    assert!(offends(
        "//! serialized cluster-wide via db::test_serial_guard"
    ));
    assert!(offends(
        "// The guard is a Client holding a cluster-wide advisory lock"
    ));
    assert!(!offends(
        "//! serialized per-database via db::test_serial_guard"
    ));
    assert!(offends(".expect(\"cluster-wide test lock\")"));
    assert!(!offends("/// test debris; roles are cluster-wide."));
    assert!(!offends(
        "advisory locks are scoped PER DATABASE, not cluster-wide (#476)"
    ));
    assert!(!offends(
        "// serializes \"cluster-wide regardless of which database each suite touches\""
    ));
}
