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
//! `-p` list fails here on the day it lands. The tree is walked with the shared, LOUD walker
//! (`common/sources.rs`, #452): here an unreadable directory that "contributed nothing" would
//! drop a crate from the must-be-tested set, which is a green failure.
//!
//! # How the workflow is read
//!
//! Plain line handling, no YAML parser: the `test` job is the block under `  test:`, its
//! steps begin at `      - `. Whole-line and trailing `#` comments are dropped first, and only
//! a step's `run:` lines are searched, each as its own command whose FIRST token must be the
//! tool — so neither prose, a step's `name:`, `true # cargo test …` nor `echo cargo test …`
//! can satisfy a check. `cargo test --no-run` (compiles, runs nothing) does not count either.
//!
//! shortcut: a step neutered by `if: false` or `continue-on-error: true` still passes, and a
//! `CAIRN_TEST_PG` moved to job-level `env:` fails loudly; upgrade if either ever happens.

#[path = "common/sources.rs"]
mod sources;

use sources::{read_source, repo_root, source_files};
use std::path::{Path, PathBuf};

/// The one variable every DB-gated suite in every tree reads first.
const GATE_VAR: &str = "CAIRN_TEST_PG";

/// The job that has PostgreSQL + cairn_pgx. Its NAME is a required status check, so the
/// key is stable.
const DB_JOB: &str = "test";

// ---- reading the workflow ---------------------------------------------------------------

/// `line` with a trailing YAML/shell comment (` #…`) cut off. Crude on purpose: rust.yml
/// has no ` #` inside a string, and a line that did would fail a check loudly, not pass it.
fn without_trailing_comment(line: &str) -> &str {
    line.split(" #").next().unwrap_or(line)
}

/// The lines of `job` in a workflow, comments and blank lines removed. Empty if the job
/// is absent.
fn job_lines(workflow: &str, job: &str) -> Vec<String> {
    let header = format!("  {job}:");
    let mut out = Vec::new();
    let mut inside = false;
    for raw in workflow.lines() {
        let line = without_trailing_comment(raw).trim_end();
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - trimmed.len();
        if indent <= 2 {
            // Every two-space key under `jobs:` starts a job; only ours is kept.
            inside = line == header;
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

/// Is this step run from `matcher/`?
fn runs_in_matcher(step: &str) -> bool {
    step.lines()
        .any(|l| l.trim() == "working-directory: matcher")
}

/// A step's commands, one per line, each as whitespace tokens (so `-p cairn-gui-live` never
/// matches `cairn-gui-live-x`). `run: cmd` is one command; `run: |` makes every following
/// line of the step one. Every `run:` in rust.yml is its step's last key, so nothing else
/// trails it. A step's `name:` is never searched: it reads like a command.
fn run_commands(step: &str) -> Vec<Vec<&str>> {
    let mut lines = step.lines().map(str::trim);
    let Some(first) = lines.find_map(|l| l.strip_prefix("run:")) else {
        return Vec::new();
    };
    let first = first.trim();
    // `|`, `|-`, `>`, `>-`: a block scalar, one command per following line.
    let block: Vec<&str> = if first.starts_with('|') || first.starts_with('>') {
        lines.collect()
    } else {
        vec![first]
    };
    block
        .into_iter()
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .filter(|t| !t.is_empty())
        .collect()
}

/// `flag value` appears as two adjacent tokens.
fn has_pair(tokens: &[&str], flag: &str, value: &str) -> bool {
    tokens.windows(2).any(|w| w[0] == flag && w[1] == value)
}

/// A command that is `cargo test …` and actually runs the tests.
fn is_cargo_test(cmd: &[&str]) -> bool {
    cmd.starts_with(&["cargo", "test"]) && !cmd.contains(&"--no-run")
}

/// Every command of the DB job's steps that set `CAIRN_TEST_PG` — the only ones that can
/// run a suite for real. Owned, because the steps are built here and dropped on return.
fn db_commands(workflow: &str) -> Vec<(String, Vec<String>)> {
    steps(&job_lines(workflow, DB_JOB))
        .into_iter()
        .filter(|s| sets_gate_var(s))
        .flat_map(|s| {
            run_commands(&s)
                .into_iter()
                .map(|c| (s.clone(), c.into_iter().map(String::from).collect()))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Run `check` over each DB-backed command (with its step's text alongside).
fn any_db_command(workflow: &str, check: impl Fn(&str, &[&str]) -> bool) -> bool {
    db_commands(workflow).iter().any(|(step, cmd)| {
        let cmd: Vec<&str> = cmd.iter().map(String::as_str).collect();
        check(step, &cmd)
    })
}

/// A cargo-test command against the `cairn-gui` tree names `package` with `-p`.
fn gui_package_is_tested(workflow: &str, package: &str) -> bool {
    any_db_command(workflow, |_, cmd| {
        is_cargo_test(cmd)
            && has_pair(cmd, "--manifest-path", "cairn-gui/Cargo.toml")
            && has_pair(cmd, "-p", package)
    })
}

/// Does `cmd` leave `package` out with `--exclude package` or `--exclude=package`?
fn excludes(cmd: &[&str], package: &str) -> bool {
    has_pair(cmd, "--exclude", package) || cmd.contains(&format!("--exclude={package}").as_str())
}

/// The root workspace is cargo-tested (no `--manifest-path` pointing elsewhere) without
/// `--exclude`-ing `package` — so one step can satisfy every root crate, but not by
/// quietly dropping one of them.
fn root_package_is_tested(workflow: &str, package: &str) -> bool {
    any_db_command(workflow, |_, cmd| {
        is_cargo_test(cmd)
            && cmd.contains(&"--workspace")
            && !cmd.contains(&"--manifest-path")
            && !excludes(cmd, package)
    })
}

/// The matcher's pytest suite runs from `matcher/` (`uv run … pytest` or a bare `pytest`).
fn matcher_is_tested(workflow: &str) -> bool {
    any_db_command(workflow, |step, cmd| {
        runs_in_matcher(step)
            && (cmd.starts_with(&["uv", "run"]) || cmd.starts_with(&["pytest"]))
            && cmd.contains(&"pytest")
    })
}

/// The SQL mirrors run. The script reads PGHOST/PGUSER, not `CAIRN_TEST_PG`, so this one
/// looks at every step of the DB job.
fn sql_mirrors_are_run(workflow: &str) -> bool {
    steps(&job_lines(workflow, DB_JOB)).iter().any(|s| {
        run_commands(s)
            .iter()
            .any(|cmd| cmd.first() == Some(&"scripts/run-db-sql-tests.sh"))
    })
}

// ---- reading the source tree ------------------------------------------------------------

/// Is `path` this very file? It names the gate variable, so it must not count as a reader.
fn is_this_file(path: &Path) -> bool {
    path.ends_with("tests/db_gated_ci_steps_exist.rs")
}

/// Does any `.rs`/`.py` file under `dir/src` or `dir/tests` mention the gate variable?
/// A crate may lack either directory; one it HAS that cannot be read panics (shared walker).
fn reads_gate_var(dir: &Path) -> bool {
    let roots: Vec<PathBuf> = ["src", "tests"]
        .iter()
        .map(|d| dir.join(d))
        .filter(|d| d.is_dir())
        .collect();
    source_files(&roots, &["target", ".venv", "__pycache__"], &["rs", "py"])
        .iter()
        .filter(|f| !is_this_file(f))
        .any(|f| read_source(f).contains(GATE_VAR))
}

/// The quoted strings of the `members = [ … ]` array in a workspace manifest. `#` comments
/// are dropped first: left in, `"a", # note` would glue the note onto the next member, which
/// would then name no directory and silently leave the set. A glob is refused for the same
/// reason — it names no single directory.
fn workspace_members(manifest: &str) -> Vec<String> {
    let uncommented: String = manifest
        .lines()
        .map(|l| l.split('#').next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    let body = uncommented
        // At a line start, so a `default-members = [` line can never be read instead.
        .split("\nmembers = [")
        .nth(1)
        .and_then(|rest| rest.split(']').next())
        .expect("a `members = [` array");
    let members: Vec<String> = body
        .split(',')
        .map(|m| m.trim().trim_matches('"').to_string())
        .filter(|m| !m.is_empty())
        .collect();
    for m in &members {
        assert!(
            !m.contains('*'),
            "workspace member {m:?} is a glob; this guard needs one directory per member"
        );
    }
    members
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

/// The cairn-gui workspace's DB-gated packages, by package name. Each member's manifest is
/// read BEFORE the filter, so a member path that names no crate panics instead of vanishing.
fn gui_db_packages() -> Vec<String> {
    let gui = repo_root().join("cairn-gui");
    workspace_members(&read_source(&gui.join("Cargo.toml")))
        .into_iter()
        .map(|m| {
            let dir = gui.join(m);
            let name = package_name(&read_source(&dir.join("Cargo.toml")));
            (dir, name)
        })
        .filter(|(dir, _)| reads_gate_var(dir))
        .map(|(_, name)| name)
        .collect()
}

fn the_workflow() -> String {
    read_source(&repo_root().join(".github/workflows/rust.yml"))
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
fn every_db_gated_root_crate_is_tested_against_a_database() {
    let root = repo_root();
    // Listed from crates/ rather than from `members`, so a gated crate nobody added to the
    // root workspace is caught too: `--workspace` would never reach it.
    let gated: Vec<String> = std::fs::read_dir(root.join("crates"))
        .expect("crates/ is readable")
        .map(|e| e.expect("a readable crates/ entry").path())
        .filter(|p| p.join("Cargo.toml").is_file() && reads_gate_var(p))
        .map(|p| format!("crates/{}", p.file_name().unwrap().to_string_lossy()))
        .collect();
    assert!(!gated.is_empty(), "derivation found no DB-gated root crate");

    let members = workspace_members(&read_source(&root.join("Cargo.toml")));
    let workflow = the_workflow();
    for dir in &gated {
        assert!(
            members.contains(dir),
            "{dir} reads {GATE_VAR} but is not a root workspace member, so \
             `cargo test --workspace` never runs it (#656)"
        );
        let package = package_name(&read_source(&root.join(dir).join("Cargo.toml")));
        assert!(
            root_package_is_tested(&workflow, &package),
            "{package} reads {GATE_VAR}, but no step of rust.yml's `{DB_JOB}` job that sets \
             {GATE_VAR} runs `cargo test --workspace` on the root tree without excluding it \
             (#656)"
        );
    }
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
    let mirrors = source_files(&[repo_root().join("db/tests")], &[], &["sql"]);
    assert!(!mirrors.is_empty(), "derivation found no db/tests/*.sql");
    assert!(
        sql_mirrors_are_run(&the_workflow()),
        "no step of rust.yml's `{DB_JOB}` job runs scripts/run-db-sql-tests.sh (#656, #212)"
    );
}

#[test]
fn this_file_is_not_its_own_evidence() {
    // It names GATE_VAR; were it counted, `cairn-node` would read as gated even if every
    // real reader were gone, and the root check's derivation could never come up empty.
    let here = repo_root().join("crates/cairn-node/tests/db_gated_ci_steps_exist.rs");
    assert!(read_source(&here).contains(GATE_VAR));
    assert!(is_this_file(&here));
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
        run: |
          set -euo pipefail
          scripts/run-db-sql-tests.sh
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
    assert!(root_package_is_tested(&w, "cairn-sync"));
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
    assert!(!root_package_is_tested(&w, "cairn-sync"));
    assert!(!matcher_is_tested(&w));
    assert!(!sql_mirrors_are_run(&w));
}

#[test]
fn deleted_steps_are_caught() {
    let w = fixture()
        .replace("run: cargo test --locked --workspace", "run: echo")
        .replace("          scripts/run-db-sql-tests.sh\n", "")
        .replace("run: uv run --extra pipeline pytest -q", "run: echo");
    assert!(!root_package_is_tested(&w, "cairn-sync"));
    assert!(!sql_mirrors_are_run(&w));
    assert!(!matcher_is_tested(&w));
}

#[test]
fn a_neutered_command_does_not_count() {
    // `true # …` is a trailing comment; `echo …` prints the command instead of running it.
    let w = fixture()
        .replace(
            "run: cargo test --locked --manifest-path",
            "run: true # cargo test --manifest-path",
        )
        .replace(
            "run: cargo test --locked --workspace",
            "run: echo cargo test --workspace",
        )
        .replace(
            "          scripts/run-db-sql-tests.sh",
            "          echo scripts/run-db-sql-tests.sh",
        )
        .replace("run: uv run --extra pipeline pytest -q", "run: echo pytest");
    assert!(!gui_package_is_tested(&w, "cairn-gui-live"));
    assert!(!root_package_is_tested(&w, "cairn-sync"));
    assert!(!sql_mirrors_are_run(&w));
    assert!(!matcher_is_tested(&w));
}

#[test]
fn a_crate_hidden_behind_a_trailing_comment_is_caught() {
    // Without the comment stripping, `#`, `-p`, `cairn-gui-tauri` would be tokens of the
    // command and the pair would match.
    let w = fixture().replace(" -p cairn-gui-tauri", " # -p cairn-gui-tauri");
    assert!(gui_package_is_tested(&w, "cairn-gui-live"));
    assert!(!gui_package_is_tested(&w, "cairn-gui-tauri"));
}

#[test]
fn an_excluded_root_crate_is_caught() {
    for flag in ["--exclude cairn-sync", "--exclude=cairn-sync"] {
        let w = fixture().replace(
            "--locked --workspace",
            &format!("--locked --workspace {flag}"),
        );
        assert!(!root_package_is_tested(&w, "cairn-sync"), "{flag}");
        assert!(root_package_is_tested(&w, "cairn-node"), "{flag}");
    }
}

#[test]
fn a_compile_only_cargo_test_does_not_count() {
    let w = fixture()
        .replace("--locked --workspace", "--locked --workspace --no-run")
        .replace("-p cairn-gui-tauri", "-p cairn-gui-tauri --no-run");
    assert!(!root_package_is_tested(&w, "cairn-sync"));
    assert!(!gui_package_is_tested(&w, "cairn-gui-live"));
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
    assert!(!root_package_is_tested(&w, "cairn-sync"));
}

#[test]
fn members_and_names_are_read() {
    let ws = "[workspace]\ndefault-members = [\"z\"]\nmembers = [\n    \"a\", # the a crate\n    \"b/c\",\n]\n";
    assert_eq!(workspace_members(ws), ["a", "b/c"]);
    let pkg = "[package]\nname = \"cairn-gui-live\"\nversion.workspace = true\n";
    assert_eq!(package_name(pkg), "cairn-gui-live");
}

#[test]
#[should_panic(expected = "is a glob")]
fn a_glob_member_is_refused() {
    workspace_members("[workspace]\nmembers = [\"tabs/*\"]\n");
}
