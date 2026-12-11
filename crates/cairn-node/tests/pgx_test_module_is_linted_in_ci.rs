//! CI must COMPILE `extensions/cairn_pgx`'s test module, not just its library (#541).
//!
//! # The hole this closes
//!
//! `extensions/cairn_pgx/src/lib.rs` carries a `#[cfg(any(test, feature = "pg_test"))] mod
//! tests` that exercises the in-database floor (`cairn_unseal_body`, `cairn_wrap_dek`,
//! `cairn_attestation_ok`) through its SQL surface. For months no CI step compiled it, and it
//! drifted two `EventBody` fields behind without anything turning red:
//!
//! * `cargo pgrx install` builds only the LIBRARY — neither `test` nor `pg_test` is set, so the
//!   module is `cfg`'d out;
//! * the `test` job's `cargo clippy --workspace` lints the ROOT workspace, which `exclude`s
//!   `extensions/cairn_pgx`.
//!
//! The fix is a clippy step aimed at the extension's own manifest with `--all-targets` (or
//! `--tests`), which builds the library under `cfg(test)` and so type-checks the module. This
//! test reads `rust.yml` and fails if that step disappears or stops naming the test targets.
//!
//! # How the workflow is read
//!
//! Plain line handling, no YAML parser. Whole-line and trailing ` #` comments are dropped,
//! shell `\` continuations are joined, and a leading `- ` / `run:` is peeled off; what is left
//! must START with `cargo clippy`. So a step's `name:`, a comment, or `echo cargo clippy …`
//! cannot satisfy it.
//!
//! shortcut: any job counts, and a step neutered by `if: false` / `continue-on-error: true`
//! still passes; upgrade if either ever happens. The job it must live in is forced anyway:
//! pgrx's bindgen needs the PostgreSQL server headers only the `test` job installs.

#[path = "common/sources.rs"]
mod sources;

use sources::{is_a_test_gate_attribute, read_source, repo_root, source_files};

/// The extension's manifest, as a workflow names it relative to the repo root.
const PGX_MANIFEST: &str = "extensions/cairn_pgx/Cargo.toml";

/// `line` with a trailing comment (` #…`) cut off. Crude on purpose, like the sibling guard
/// `db_gated_ci_steps_exist.rs`: rust.yml has no ` #` inside a string.
fn without_trailing_comment(line: &str) -> &str {
    line.split(" #").next().unwrap_or(line)
}

/// Every logical command line of a workflow, as whitespace tokens: comments removed, `\`
/// continuations joined, and a leading `-` / `run:` (and the `|` of a block scalar) dropped.
/// Non-command lines (`name: …`, `env:`) come out too; they simply never start with `cargo`.
fn commands(workflow: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut pending = String::new();
    for raw in workflow.lines() {
        let line = without_trailing_comment(raw).trim();
        if line.starts_with('#') {
            continue;
        }
        match line.strip_suffix('\\') {
            Some(head) => {
                pending.push_str(head);
                pending.push(' ');
            }
            None => {
                pending.push_str(line);
                let tokens: Vec<String> = pending
                    .split_whitespace()
                    .skip_while(|t| matches!(*t, "-" | "run:" | "|" | "|-"))
                    .map(String::from)
                    .collect();
                if !tokens.is_empty() {
                    out.push(tokens);
                }
                pending.clear();
            }
        }
    }
    out
}

/// Does some command run `cargo clippy` on the extension with its test targets?
fn pgx_tests_are_linted(workflow: &str) -> bool {
    commands(workflow).iter().any(|cmd| {
        cmd.starts_with(&["cargo".to_string(), "clippy".to_string()])
            && cmd
                .windows(2)
                .any(|w| w[0] == "--manifest-path" && w[1] == PGX_MANIFEST)
            && cmd.iter().any(|t| t == "--all-targets" || t == "--tests")
    })
}

#[test]
fn the_pgx_test_module_is_compiled_in_ci() {
    // Derived from the tree first: if the extension ever drops its test module, this guard
    // has nothing left to protect and should be revisited, not silently pass.
    let root = repo_root();
    let gated = source_files(&[root.join("extensions/cairn_pgx/src")], &[], &["rs"])
        .iter()
        .any(|f| read_source(f).lines().any(is_a_test_gate_attribute));
    assert!(gated, "extensions/cairn_pgx/src has no test-gated module");

    let workflow = read_source(&root.join(".github/workflows/rust.yml"));
    assert!(
        pgx_tests_are_linted(&workflow),
        "no step of rust.yml runs `cargo clippy --manifest-path {PGX_MANIFEST} --all-targets` \
         (or `--tests`). Without it nothing compiles cairn_pgx's `cfg(test)` module, which is \
         how it drifted two EventBody fields behind unnoticed (#541)."
    );
}

// ---- the guard's own checks fail closed --------------------------------------------------

const GOOD: &str = "\
      - name: clippy (cairn_pgx extension, all targets)
        run: |
          cargo clippy --locked --manifest-path extensions/cairn_pgx/Cargo.toml \\
            --no-default-features --features \"pg${PG_MAJOR}\" --all-targets -- -D warnings
";

#[test]
fn the_good_step_passes_single_line_or_continued() {
    assert!(pgx_tests_are_linted(GOOD));
    let one_line =
        "        run: cargo clippy --manifest-path extensions/cairn_pgx/Cargo.toml --tests\n";
    assert!(pgx_tests_are_linted(one_line));
}

#[test]
fn a_lib_only_clippy_does_not_count() {
    assert!(!pgx_tests_are_linted(&GOOD.replace("--all-targets", "")));
}

#[test]
fn the_root_workspace_clippy_does_not_count() {
    // The exact step that was mistaken for coverage: no manifest path, so it never sees pgx.
    assert!(!pgx_tests_are_linted(
        "        run: cargo clippy --locked --workspace --tests -- -D warnings\n"
    ));
}

#[test]
fn a_commented_echoed_or_named_command_does_not_count() {
    let commented = GOOD.replace("          cargo clippy", "          # cargo clippy");
    assert!(!pgx_tests_are_linted(&commented));
    assert!(!pgx_tests_are_linted(
        &GOOD.replace("cargo clippy", "echo cargo clippy")
    ));
    let named_only = "      - name: cargo clippy --manifest-path extensions/cairn_pgx/Cargo.toml --all-targets\n        run: true\n";
    assert!(!pgx_tests_are_linted(named_only));
}

#[test]
fn another_manifest_does_not_count() {
    assert!(!pgx_tests_are_linted(
        &GOOD.replace(PGX_MANIFEST, "cairn-gui/Cargo.toml")
    ));
}
