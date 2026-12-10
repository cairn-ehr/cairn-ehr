//! Every suite under `scripts/tests/` must be RUN by a CI workflow (#303).
//!
//! # The hole this closes
//!
//! `scripts/tests/techdebt-loop-test.sh` — the tests of the driver that works issues
//! unattended and merges them — ran only when somebody remembered to run it, so a driver edit
//! could regress with every check green. #444's lesson is that a guard checked only by hand is
//! not a control. Wiring that one suite into `rust.yml` fixes today's case; this test keeps the
//! wiring from being dropped later, and fails on the day the NEXT script suite lands unwired.
//!
//! # Derived from the tree, not from a list
//!
//! The suites are listed from `scripts/tests/` itself (#442: a guard defined over the list it
//! guards is not a guard), with the shared loud walker, and only then looked up in the
//! workflows. Every workflow counts, because the suites are spread across them
//! (`closing-keywords.yml` runs its own guard's tests).
//!
//! # How a workflow is read
//!
//! Line by line, no YAML parser. A line counts only as a COMMAND: comments are cut, an
//! optional `run:` key is dropped, and the first word must be the tool itself — so prose, a
//! step's `name:` and `echo bash scripts/tests/x.sh` never satisfy the check.
//!
//! shortcut: a step neutered by `if: false` or `continue-on-error: true` still passes, as does
//! a workflow that no longer triggers; upgrade if either ever happens.

#[path = "common/sources.rs"]
mod sources;

use sources::{read_source, repo_root, source_files};

/// Does some command line of `workflow` start with `tool` and name `target`?
fn runs(workflow: &str, tool: &str, target: &str) -> bool {
    workflow.lines().any(|raw| {
        // A ` #` starts a trailing comment; a line that is only a comment has no command.
        let line = raw.split(" #").next().unwrap_or(raw).trim();
        if line.starts_with('#') {
            return false;
        }
        let mut words = line.strip_prefix("run:").unwrap_or(line).split_whitespace();
        words.next() == Some(tool) && words.any(|w| w == target)
    })
}

/// The interpreter a suite is run with, by its extension.
fn tool_for(suite: &str) -> &'static str {
    if suite.ends_with(".py") {
        "python3"
    } else {
        "bash"
    }
}

/// Every workflow's text.
fn the_workflows() -> Vec<String> {
    source_files(&[repo_root().join(".github/workflows")], &[], &["yml"])
        .iter()
        .map(|f| read_source(f))
        .collect()
}

#[test]
fn every_script_suite_is_run_by_a_workflow() {
    let root = repo_root();
    let suites: Vec<String> = source_files(
        &[root.join("scripts/tests")],
        &["__pycache__"],
        &["sh", "py"],
    )
    .iter()
    .map(|f| {
        f.strip_prefix(&root)
            .expect("a path under the repo root")
            .to_string_lossy()
            .into_owned()
    })
    .collect();
    // The suite #303 was filed about; if the walk stops finding it, the walk is broken.
    assert!(
        suites.contains(&"scripts/tests/techdebt-loop-test.sh".to_string()),
        "derivation found no techdebt-loop-test.sh among {suites:?}"
    );

    let workflows = the_workflows();
    let unrun: Vec<&String> = suites
        .iter()
        .filter(|s| !workflows.iter().any(|w| runs(w, tool_for(s), s)))
        .collect();
    assert!(
        unrun.is_empty(),
        "{unrun:?} are run by no workflow under .github/workflows, so they pass only when \
         somebody remembers to run them (#303). Add each to the pure script suites of \
         rust.yml's `test` job, as `bash <suite>` or `python3 <suite>`."
    );
}

#[test]
fn the_loop_driver_is_shellchecked() {
    assert!(
        the_workflows()
            .iter()
            .any(|w| runs(w, "shellcheck", "scripts/techdebt-loop.sh")),
        "no workflow runs shellcheck on scripts/techdebt-loop.sh (#303)"
    );
}

// ---- the guard's own check fails closed ---------------------------------------------------

#[test]
fn only_a_real_command_counts() {
    let suite = "scripts/tests/x_test.sh";
    for (tool, good) in [
        ("bash", "        run: bash scripts/tests/x_test.sh"),
        (
            "bash",
            "          bash scripts/tests/x_test.sh   # a block-scalar line",
        ),
        (
            "shellcheck",
            "        run: shellcheck -x scripts/a.sh scripts/tests/x_test.sh",
        ),
    ] {
        assert!(runs(good, tool, suite), "{good}");
    }
    for bad in [
        "      # run: bash scripts/tests/x_test.sh",
        "        run: true # bash scripts/tests/x_test.sh",
        "        run: echo bash scripts/tests/x_test.sh",
        "      - name: bash scripts/tests/x_test.sh",
        "        run: bash scripts/tests/x_test.sh.bak",
        "        run: python3 scripts/tests/x_test.sh",
    ] {
        assert!(!runs(bad, "bash", suite), "{bad}");
    }
}
