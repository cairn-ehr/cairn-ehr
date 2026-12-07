//! Every DB-gated suite must still be INVOKED by a database-backed CI step (#656).
//!
//! # The hole this closes
//!
//! Each DB-gated suite self-skips when `CAIRN_TEST_PG` is unset and prints `ok`. Its
//! fail-closed partner (`db_gate_ran` in cairn-gui-live, `common/db_gate.rs` here,
//! `test_db_gate_actually_ran.py` in the matcher) catches a step whose `CAIRN_TEST_PG` went
//! missing — but only when that step RUNS. Two jobs deliberately run the same suites with no
//! database and `CAIRN_ALLOW_DB_SKIP=1` (`rust.yml`'s `gui` job, `matcher.yml`), so if the
//! database-backed step in `rust.yml`'s `test` job is deleted, or a crate is dropped from its
//! `-p` list:
//!
//! 1. the suites self-skip in the DB-less job and print `ok`;
//! 2. their gate is satisfied, because that run legitimately declared the skip;
//! 3. nothing runs them against a database, because the step is gone;
//! 4. CI is green with zero coverage.
//!
//! A guard only fires when it is invoked. So this test reads the workflow itself.
//!
//! # Derived from the tree, not from the YAML
//!
//! #442's lesson: a guard defined over the list it guards is not a guard. So the set of units
//! that must be reached is read from the SOURCE tree — any `cairn-gui` member whose code reads
//! `CAIRN_TEST_PG`, any root crate that does, the matcher's tests, `db/tests/*.sql` — and only
//! then looked up in `rust.yml`. A new DB-gated `cairn-gui` crate that nobody adds to the
//! `-p` list fails here on the day it lands.
//!
//! # How the workflow is read
//!
//! Plain line handling, no YAML parser: the `test` job is the block under `  test:`, its
//! steps begin at `      - `, and comment lines are dropped first so prose can never satisfy
//! a check (the comment above that step used to claim a protection it did not have).
//!
//! shortcut: a step disabled with `if: false` or moved under a job-level `CAIRN_TEST_PG`
//! is not modelled — the first still passes, the second fails loudly; upgrade if either
//! ever happens for real.
use std::fs;
use std::path::{Path, PathBuf};

/// The one variable every DB-gated suite in every tree reads first.
const GATE_VAR: &str = "CAIRN_TEST_PG";

/// The job that has PostgreSQL + cairn_pgx. Its NAME is a required status check, so the
/// key is stable.
const DB_JOB: &str = "test";

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

// ---- reading the workflow ---------------------------------------------------------------

/// The lines of `job` in a workflow, comments and blank lines removed. Empty if the job
/// is absent.
fn job_lines(workflow: &str, job: &str) -> Vec<String> {
    let header = format!("  {job}:");
    let mut out = Vec::new();
    let mut inside = false;
    for line in workflow.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 2 {
            // Every two-space key under `jobs:` starts a job; only ours is kept.
            inside = line.trim_end() == header;
            continue;
        }
        if indent < 2 {
            inside = false;
            continue;
        }
        if inside {
            out.push(line.to_string());
        }
    }
    out
}

/// A job's steps, each as its own block of (comment-free) text.
fn steps(job: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in job {
        if line.starts_with("      - ") {
            out.push(String::new());
        }
        if let Some(step) = out.last_mut() {
            step.push_str(line);
            step.push('\n');
        }
    }
    out
}

/// Does this step put `CAIRN_TEST_PG` in its environment?
fn sets_gate_var(step: &str) -> bool {
    step.lines()
        .any(|l| l.trim().starts_with(&format!("{GATE_VAR}:")))
}

/// Whitespace tokens of a step, so `-p cairn-gui-live` never matches `cairn-gui-live-x`.
fn tokens(step: &str) -> Vec<&str> {
    step.split_whitespace().collect()
}

/// The tokens of a step's command: everything after its `run:` key. A step's `name:`
/// reads like a command (`cargo test (cairn-gui-live …)`) and must not satisfy a check.
/// Every `run:` in rust.yml is the step's last key, so nothing else trails it.
fn run_tokens(step: &str) -> Vec<&str> {
    let t = tokens(step);
    match t.iter().position(|&x| x == "run:") {
        Some(i) => t[i + 1..].to_vec(),
        None => Vec::new(),
    }
}

/// `flag value` appears as two adjacent tokens.
fn has_pair(tokens: &[&str], flag: &str, value: &str) -> bool {
    tokens.windows(2).any(|w| w[0] == flag && w[1] == value)
}

/// The DB-backed steps of the DB job: the only ones that can run a suite for real.
fn db_steps(workflow: &str) -> Vec<String> {
    steps(&job_lines(workflow, DB_JOB))
        .into_iter()
        .filter(|s| sets_gate_var(s))
        .collect()
}

/// A cargo-test step against the `cairn-gui` tree names `package` with `-p`.
fn gui_package_is_tested(workflow: &str, package: &str) -> bool {
    db_steps(workflow).iter().any(|s| {
        let t = run_tokens(s);
        t.windows(2).any(|w| w == ["cargo", "test"])
            && has_pair(&t, "--manifest-path", "cairn-gui/Cargo.toml")
            && has_pair(&t, "-p", package)
    })
}

/// The root workspace is cargo-tested whole (no `--manifest-path` pointing elsewhere).
fn root_workspace_is_tested(workflow: &str) -> bool {
    db_steps(workflow).iter().any(|s| {
        let t = run_tokens(s);
        t.windows(2).any(|w| w == ["cargo", "test"])
            && t.contains(&"--workspace")
            && !t.contains(&"--manifest-path")
    })
}

/// The matcher's pytest suite runs from `matcher/`.
fn matcher_is_tested(workflow: &str) -> bool {
    db_steps(workflow).iter().any(|s| {
        has_pair(&tokens(s), "working-directory:", "matcher") && run_tokens(s).contains(&"pytest")
    })
}

/// The SQL mirrors run. The script reads PGHOST/PGUSER, not `CAIRN_TEST_PG`, so this one
/// looks at every step of the DB job.
fn sql_mirrors_are_run(workflow: &str) -> bool {
    steps(&job_lines(workflow, DB_JOB))
        .iter()
        .any(|s| run_tokens(s).contains(&"scripts/run-db-sql-tests.sh"))
}

// ---- reading the source tree ------------------------------------------------------------

/// Every `.rs` / `.py` file under `dir`, recursively; missing dirs yield nothing.
fn source_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            source_files(&path, out);
        } else if matches!(path.extension().and_then(|e| e.to_str()), Some("rs" | "py")) {
            out.push(path);
        }
    }
}

/// Does any source file under `dir/src` or `dir/tests` mention the gate variable?
fn reads_gate_var(dir: &Path) -> bool {
    let mut files = Vec::new();
    source_files(&dir.join("src"), &mut files);
    source_files(&dir.join("tests"), &mut files);
    files.iter().any(|f| read(f).contains(GATE_VAR))
}

/// The quoted strings of the `members = [ … ]` array in a workspace manifest.
fn workspace_members(manifest: &str) -> Vec<String> {
    let body = manifest
        .split("members = [")
        .nth(1)
        .and_then(|rest| rest.split(']').next())
        .expect("a `members = [` array");
    body.split(',')
        .map(|m| m.trim().trim_matches('"').to_string())
        .filter(|m| !m.is_empty())
        .collect()
}

/// The `name = "…"` of a crate's `[package]`.
fn package_name(manifest: &str) -> String {
    manifest
        .split("[package]")
        .nth(1)
        .and_then(|pkg| {
            pkg.lines().find_map(|l| {
                l.trim()
                    .strip_prefix("name = ")
                    .map(|v| v.trim_matches('"'))
            })
        })
        .expect("a [package] name")
        .to_string()
}

/// The cairn-gui workspace's DB-gated packages, by package name.
fn gui_db_packages() -> Vec<String> {
    let gui = repo_root().join("cairn-gui");
    workspace_members(&read(&gui.join("Cargo.toml")))
        .into_iter()
        .map(|m| gui.join(m))
        .filter(|dir| reads_gate_var(dir))
        .map(|dir| package_name(&read(&dir.join("Cargo.toml"))))
        .collect()
}

fn the_workflow() -> String {
    read(&repo_root().join(".github/workflows/rust.yml"))
}

// ---- the guard ---------------------------------------------------------------------------

#[test]
fn every_db_gated_gui_crate_is_tested_against_a_database() {
    let packages = gui_db_packages();
    // cairn-gui-live is the crate #656 was filed about; if the derivation stops finding it
    // the derivation is broken, not the workflow fixed.
    assert!(
        packages.iter().any(|p| p == "cairn-gui-live"),
        "derivation found no cairn-gui-live among {packages:?}"
    );
    let workflow = the_workflow();
    let missing: Vec<&String> = packages
        .iter()
        .filter(|p| !gui_package_is_tested(&workflow, p))
        .collect();
    assert!(
        missing.is_empty(),
        "{missing:?} read {GATE_VAR}, but no step of rust.yml's `{DB_JOB}` job that sets \
         {GATE_VAR} runs `cargo test --manifest-path cairn-gui/Cargo.toml -p <crate>` for \
         them. The `gui` job runs them with CAIRN_ALLOW_DB_SKIP=1, so they would skip green \
         there and run against a database nowhere (#656). Add them to the `-p` list."
    );
}

#[test]
fn the_root_workspace_is_tested_against_a_database() {
    let crates = repo_root().join("crates");
    let any_gated = fs::read_dir(&crates)
        .unwrap()
        .flatten()
        .any(|e| reads_gate_var(&e.path()));
    assert!(any_gated, "derivation found no DB-gated root crate");
    assert!(
        root_workspace_is_tested(&the_workflow()),
        "no step of rust.yml's `{DB_JOB}` job that sets {GATE_VAR} runs \
         `cargo test --workspace` on the root tree (#656)"
    );
}

#[test]
fn the_matcher_db_suite_is_tested_against_a_database() {
    assert!(
        reads_gate_var(&repo_root().join("matcher")),
        "derivation found no {GATE_VAR} read in matcher/"
    );
    assert!(
        matcher_is_tested(&the_workflow()),
        "no step of rust.yml's `{DB_JOB}` job that sets {GATE_VAR} runs pytest in matcher/. \
         matcher.yml skips the DB tier by declaration, so it would run nowhere (#656)."
    );
}

#[test]
fn the_sql_mirrors_are_run() {
    let mut mirrors = fs::read_dir(repo_root().join("db/tests"))
        .unwrap()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "sql"));
    assert!(
        mirrors.next().is_some(),
        "derivation found no db/tests/*.sql"
    );
    assert!(
        sql_mirrors_are_run(&the_workflow()),
        "no step of rust.yml's `{DB_JOB}` job runs scripts/run-db-sql-tests.sh (#656, #212)"
    );
}

// ---- the guard's own checks fail closed --------------------------------------------------

/// A minimal workflow shaped like rust.yml: a DB-less `gui` job and the DB-backed `test` job.
fn fixture() -> String {
    "\
jobs:
  gui:
    steps:
      - name: cargo test (gui)
        env:
          CAIRN_ALLOW_DB_SKIP: \"1\"
        run: cargo test --manifest-path cairn-gui/Cargo.toml --workspace
  test:
    name: clippy + cargo test (cairn_pgx floor)
    steps:
      - uses: actions/checkout@v6
      - name: cargo test (workspace)
        env:
          CAIRN_TEST_PG: host=x
        run: cargo test --locked --workspace
      # -p cairn-gui-ghost would be satisfied by a comment if comments were read
      - name: cargo test (gui live)
        env:
          CAIRN_TEST_PG: host=x
        run: cargo test --locked --manifest-path cairn-gui/Cargo.toml -p cairn-gui-live -p cairn-gui-tauri
      - name: db/tests SQL mirrors
        run: scripts/run-db-sql-tests.sh
      - name: pytest
        working-directory: matcher
        env:
          CAIRN_TEST_PG: host=x
        run: uv run --extra pipeline pytest -q
"
    .to_string()
}

#[test]
fn the_fixture_passes_every_check() {
    let w = fixture();
    assert!(gui_package_is_tested(&w, "cairn-gui-live"));
    assert!(gui_package_is_tested(&w, "cairn-gui-tauri"));
    assert!(root_workspace_is_tested(&w));
    assert!(matcher_is_tested(&w));
    assert!(sql_mirrors_are_run(&w));
}

#[test]
fn a_crate_dropped_from_the_p_list_is_caught() {
    let w = fixture().replace(" -p cairn-gui-tauri", "");
    assert!(gui_package_is_tested(&w, "cairn-gui-live"));
    assert!(!gui_package_is_tested(&w, "cairn-gui-tauri"));
}

#[test]
fn a_prefix_of_a_crate_name_does_not_count() {
    assert!(!gui_package_is_tested(&fixture(), "cairn-gui"));
}

#[test]
fn a_mention_in_a_comment_does_not_count() {
    assert!(!gui_package_is_tested(&fixture(), "cairn-gui-ghost"));
}

#[test]
fn a_step_without_the_gate_var_does_not_count() {
    let w = fixture().replace(
        "          CAIRN_TEST_PG: host=x\n        run: cargo test --locked --manifest-path",
        "        run: cargo test --locked --manifest-path",
    );
    assert!(!gui_package_is_tested(&w, "cairn-gui-live"));
}

#[test]
fn the_same_invocations_in_another_job_do_not_count() {
    // Rename the DB job: every invocation still exists, but in a job that is not the one
    // with PostgreSQL, so none of it counts.
    let w = fixture().replace("  test:\n", "  elsewhere:\n");
    assert!(!gui_package_is_tested(&w, "cairn-gui-live"));
    assert!(!root_workspace_is_tested(&w));
    assert!(!matcher_is_tested(&w));
    assert!(!sql_mirrors_are_run(&w));
}

#[test]
fn deleted_steps_are_caught() {
    let w = fixture()
        .replace("run: cargo test --locked --workspace", "run: echo")
        .replace("run: scripts/run-db-sql-tests.sh", "run: echo")
        .replace("run: uv run --extra pipeline pytest -q", "run: echo");
    assert!(!root_workspace_is_tested(&w));
    assert!(!sql_mirrors_are_run(&w));
    assert!(!matcher_is_tested(&w));
}

#[test]
fn a_step_name_that_reads_like_the_command_does_not_count() {
    let w = fixture()
        .replace(
            "- name: cargo test (gui live)",
            "- name: cargo test --manifest-path cairn-gui/Cargo.toml -p cairn-gui-live",
        )
        .replace(
            "run: cargo test --locked --manifest-path cairn-gui/Cargo.toml -p cairn-gui-live -p cairn-gui-tauri",
            "run: echo",
        );
    assert!(!gui_package_is_tested(&w, "cairn-gui-live"));
}

#[test]
fn a_gui_tree_workspace_run_is_not_the_root_workspace() {
    let w = fixture().replace(
        "run: cargo test --locked --workspace",
        "run: cargo test --locked --manifest-path cairn-gui/Cargo.toml --workspace",
    );
    assert!(!root_workspace_is_tested(&w));
}

#[test]
fn members_and_names_are_read() {
    let ws = "[workspace]\nmembers = [\n    \"a\",\n    \"b/c\",\n]\n";
    assert_eq!(workspace_members(ws), ["a", "b/c"]);
    let pkg = "[package]\nname = \"cairn-gui-live\"\nversion.workspace = true\n";
    assert_eq!(package_name(pkg), "cairn-gui-live");
}
