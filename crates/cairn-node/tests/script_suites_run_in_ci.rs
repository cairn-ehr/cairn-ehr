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
//! Line by line, no YAML parser. A line counts only as a COMMAND: comments are cut and the
//! `- ` / `run:` in front of it dropped, so prose and a step's `name:` are never read as one.
//! A suite must then be the WHOLE command, `bash <suite>` or `python3 <suite>` and nothing
//! else. That is strict on purpose: `echo bash <suite>` runs nothing, `bash -n <suite>` only
//! parses it, and `bash <suite> || true` runs it and throws the verdict away.
//!
//! shortcut: a step neutered by `if: false` or `continue-on-error: true` still passes, as does
//! a workflow that no longer triggers; upgrade if either ever happens.

#[path = "common/sources.rs"]
mod sources;

use sources::{read_source, repo_root, source_files};

/// The words of one workflow line read as a shell command. Empty for a comment line.
fn command(line: &str) -> Vec<&str> {
    // A ` #` starts a trailing comment; a line that is only a comment has no command.
    let line = line.split(" #").next().unwrap_or(line).trim();
    if line.starts_with('#') {
        return Vec::new();
    }
    let line = line.strip_prefix("- ").unwrap_or(line);
    line.strip_prefix("run:")
        .unwrap_or(line)
        .split_whitespace()
        .collect()
}

/// The interpreter a suite is run with, by its extension.
fn tool_for(suite: &str) -> &'static str {
    if suite.ends_with(".py") {
        "python3"
    } else {
        "bash"
    }
}

/// Is some line of `workflow` exactly `<interpreter> <suite>`?
fn runs_suite(workflow: &str, suite: &str) -> bool {
    workflow
        .lines()
        .any(|l| command(l) == [tool_for(suite), suite])
}

/// Does some `shellcheck …` line of `workflow` name `script`, with its verdict kept?
fn shellchecks(workflow: &str, script: &str) -> bool {
    workflow
        .lines()
        .map(command)
        .any(|c| c.first() == Some(&"shellcheck") && c.contains(&script) && !c.contains(&"||"))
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
        .filter(|s| !workflows.iter().any(|w| runs_suite(w, s)))
        .collect();
    assert!(
        unrun.is_empty(),
        "{unrun:?} are run by no workflow under .github/workflows, so they pass only when \
         somebody remembers to run them (#303). Add each to the pure script suites of \
         rust.yml's `test` job, on a line that is exactly `bash <suite>` or `python3 <suite>`."
    );
}

#[test]
fn the_loop_driver_and_its_suite_are_shellchecked() {
    let workflows = the_workflows();
    for script in [
        "scripts/techdebt-loop.sh",
        "scripts/tests/techdebt-loop-test.sh",
    ] {
        assert!(
            workflows.iter().any(|w| shellchecks(w, script)),
            "no workflow runs shellcheck on {script} (#303)"
        );
    }
}

// ---- the guard's own checks fail closed ---------------------------------------------------

#[test]
fn only_a_whole_real_command_runs_a_suite() {
    let suite = "scripts/tests/x_test.sh";
    for good in [
        "        run: bash scripts/tests/x_test.sh",
        "      - run: bash scripts/tests/x_test.sh",
        "          bash scripts/tests/x_test.sh   # a block-scalar line",
    ] {
        assert!(runs_suite(good, suite), "{good}");
    }
    assert!(runs_suite(
        "run: python3 scripts/tests/x_test.py",
        "scripts/tests/x_test.py"
    ));
    for bad in [
        "      # run: bash scripts/tests/x_test.sh",
        "        run: true # bash scripts/tests/x_test.sh",
        "        run: echo bash scripts/tests/x_test.sh",
        "      - name: bash scripts/tests/x_test.sh",
        "        run: bash scripts/tests/x_test.sh.bak",
        "        run: python3 scripts/tests/x_test.sh",
        "        run: bash -n scripts/tests/x_test.sh",
        "        run: bash scripts/tests/x_test.sh || true",
    ] {
        assert!(!runs_suite(bad, suite), "{bad}");
    }
}

#[test]
fn only_a_shellcheck_whose_verdict_is_kept_counts() {
    let script = "scripts/a.sh";
    assert!(shellchecks(
        "run: shellcheck scripts/a.sh scripts/b.sh",
        script
    ));
    for bad in [
        "run: shellcheck scripts/b.sh",
        "run: echo shellcheck scripts/a.sh",
        "run: shellcheck scripts/a.sh || true",
        "# run: shellcheck scripts/a.sh",
        "- name: shellcheck scripts/a.sh",
    ] {
        assert!(!shellchecks(bad, script), "{bad}");
    }
}
