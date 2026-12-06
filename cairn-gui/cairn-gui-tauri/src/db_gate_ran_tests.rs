//! The window's DB-gated tests cannot go silently green (#905; #442's rule, as
//! `cairn-gui-live/tests/db_gate_ran.rs` states it for that crate).
//!
//! About thirty files in this crate open their DB-gated tests with "no `CAIRN_TEST_PG`? print
//! `skipped:` and return" — enrolment, re-key, the allergy check, the stat dose, the discard, the
//! countersign tray. That is the right default on a laptop with no PostgreSQL and the wrong one
//! unattended, because a skipped test prints `ok`: the run that proved a clinician cannot enrol
//! and the run that returned on line 1 look the same in the summary a PR quotes as evidence.
//! For months CI ran these nowhere and nothing said so.
//!
//! So: with no `CAIRN_TEST_PG`, this test FAILS, unless the run declares that it knows —
//! `CAIRN_ALLOW_DB_SKIP=1`. CI's `gui` job declares it on its `cargo test` step (that job has no
//! database); CI's `test` job runs this crate WITH a database. A developer who simply forgot the
//! export does not declare it, and gets told.
//!
//! The limit, written down as the sibling guard writes it: this fires only when it runs. Deleting
//! the `test` job's `-p cairn-gui-tauri` would leave the `gui` job's declared skip green (#656).

/// The declaration that a skip is intended. The same name both trees read, so one export
/// (`CONTRIBUTING.md`) satisfies every guard.
const OPT_OUT: &str = "CAIRN_ALLOW_DB_SKIP";

/// Does this environment-variable value mean YES?
///
/// Deliberately narrow (#450): `CAIRN_ALLOW_DB_SKIP=false` or `=please` must NOT read as
/// permission to skip, or the opt-out becomes a way to turn the guard off by typo. The same rule
/// as `cairn-gui-live`'s `is_affirmative`, which lives in that crate's `tests/common` and so
/// cannot be shared from here.
fn is_affirmative(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

#[test]
fn the_db_gated_tests_in_this_crate_actually_ran() {
    if std::env::var("CAIRN_TEST_PG").is_ok() {
        return;
    }
    let declared = std::env::var(OPT_OUT)
        .ok()
        .is_some_and(|v| is_affirmative(&v));
    assert!(
        declared,
        "CAIRN_TEST_PG is unset, so every DB-gated test in cairn-gui-tauri returned on its first \
         line and printed `ok`. That is fine on a machine with no PostgreSQL — say so with \
         `export {OPT_OUT}=1`. It is not fine unnoticed: these tests are the only check that the \
         window's commands do what they say against a real node."
    );
}

/// The opt-out must not be satisfiable by accident.
#[test]
fn only_an_affirmative_value_opts_out() {
    for yes in ["1", "true", "TRUE", " yes ", "on"] {
        assert!(is_affirmative(yes), "{yes:?} must read as yes");
    }
    for no in ["", "0", "false", "no", "off", "please", "maybe"] {
        assert!(!is_affirmative(no), "{no:?} must NOT read as yes");
    }
}
