//! A frozen cursor must not produce a line that reads like a healthy cycle.
//! (PR #478 review, finding 6.)
//!
//! `pull_into` has four freeze paths — the quarantine pen at quota, a pen WRITE that
//! failed, a transient database fault while applying, and (since #619) a failed lookup of
//! what `node_event` holds under a refused event's id. All four `break` out of the
//! loop and then return `Ok(stats)`, which is correct: freezing is the deliberate,
//! availability-preserving choice (never advance past an unresolved refusal), and the
//! cycle itself did not fail.
//!
//! But `run`'s `Ok` arm printed an ordinary summary for them. A `53100` disk-full during
//! apply produced:
//!
//! ```text
//! run: pull 10.0.0.3:9443: full_sweep=false received=5 admitted=4 rejected=0 quarantined=0 pending=0
//! ```
//!
//! — indistinguishable from success, with `pending=0`, while the cursor sat frozen. The
//! new `LOCAL FAULT` / `PARTITION` classification cannot see any of it, because the cycle
//! returned `Ok`: a monitor keyed on those two tokens would watch a stuck node forever and
//! never fire. The only trace was a one-row arithmetic gap nothing stated.
//!
//! The line is composed by a **pure** function so the sentence an operator reads is pinned
//! here, with no database and no peer — the same reason #475 extracted `load_migration`
//! and #471 extracted `requeue_interrupted_message`.

use cairn_node::sync::{frozen_cursor_line, local_fault_freeze_line, PullStats};

/// The freeze must name the seq it stopped at: that is the number an operator carries to
/// `cairn-node quarantine`, and the one that says whether the next cycle made progress.
#[test]
fn a_frozen_cursor_names_the_peer_and_the_seq() {
    let line = frozen_cursor_line("10.0.0.3:9443", 42);

    assert!(line.contains("10.0.0.3:9443"), "which peer: {line}");
    assert!(line.contains("42"), "…and where it stopped: {line}");
}

/// The word a monitor greps for. A frozen cursor is a stuck node, and the line has to say
/// so in a token that is not also produced by a healthy cycle.
#[test]
fn a_frozen_cursor_says_frozen() {
    let line = frozen_cursor_line("10.0.0.3:9443", 42);
    assert!(
        line.contains("FROZEN"),
        "a monitor needs one greppable token, as `LOCAL FAULT` and `PARTITION` are: {line}"
    );
}

/// The line must point at the reason, which was already printed by the freeze site itself
/// — the operator needs to know to look up, not to re-derive the cause from a seq number.
#[test]
fn a_frozen_cursor_points_at_the_reason_above_it() {
    let line = frozen_cursor_line("10.0.0.3:9443", 42);
    assert!(
        line.to_lowercase().contains("above"),
        "the cause is on the preceding line; say so rather than leaving it to be guessed: {line}"
    );
}

/// A healthy cycle carries no freeze, and `Default` is how every `PullStats` in this crate
/// is built — so the quiet case must be the default one.
#[test]
fn a_healthy_cycle_reports_no_freeze() {
    assert!(
        PullStats::default().frozen.is_none(),
        "silence is the default; a freeze is the exception that has to be set"
    );
}

// ---------------------------------------------------------------------------
// The reason line the FROZEN line points at, for the local-fault arm (#629).
//
// Every freeze path prints its reason just before the FROZEN line, but no test captures
// `pull_into`'s stderr, so none of those reason lines is observed by a test. This section
// closes the gap for the most consequential of them: a transient or unexpected LOCAL fault
// while applying. `node_pull_deterministic_refusal.rs::a_local_fault_still_freezes_the_cursor`
// asserts the freeze, the pen and the cursor, not stderr, so deleting the line left
// `FROZEN … the cause above this line` pointing at nothing with the whole tree green. That
// line is the only thing that separates `40001` (retries fine) from `53100` (disk full) from
// a dropped connection. So the sentence is now a pure function pinned here, and a source
// guard pins that the local-fault arm actually prints it. The other three paths' reason
// lines (pen at quota, pen write failed, substitution lookup failed) are #1353.
// ---------------------------------------------------------------------------

/// The operator carries the seq to `cairn-node quarantine`, and it must match the seq the
/// FROZEN line names on the line below.
#[test]
fn a_local_fault_names_the_seq_it_froze_at() {
    let line = local_fault_freeze_line(42, "40001 serialization_failure: could not serialize");
    assert!(line.contains("seq 42"), "where it stopped: {line}");
}

/// The cause is the whole point of the line: it is what tells a retry-and-it-heals fault
/// from a full disk from a missing grant. It must arrive verbatim, not summarised.
#[test]
fn a_local_fault_carries_its_cause_verbatim() {
    let cause = "53100 disk_full: could not extend file";
    let line = local_fault_freeze_line(7, cause);
    assert!(line.contains(cause), "the cause, unedited: {line}");
}

/// It must say the cursor STOPPED, not that the event was skipped — skipping past a valid
/// event is exactly what this arm exists to refuse (the #111 review's A1).
#[test]
fn a_local_fault_says_it_is_freezing_not_skipping() {
    let line = local_fault_freeze_line(7, "connection closed");
    assert!(line.contains("freezing"), "what happened: {line}");
    assert!(
        line.contains("not skipped past"),
        "…and what did not: {line}"
    );
}

/// Source text as CODE only: comments dropped (whole-line and trailing `// …`) and every
/// whitespace character removed. So a commented-out call cannot stand in for a live one,
/// and rustfmt reflowing the call across lines cannot break the guard below. The same idea
/// as `db_errors_stay_legible.rs`'s `flattened_code`.
fn code_without_whitespace(text: &str) -> String {
    text.lines()
        .map(|line| line.split("//").next().unwrap_or(line))
        .flat_map(str::split_whitespace)
        .collect()
}

/// The arm of `pull_into` that freezes on a LOCAL fault, as flattened code: from its
/// `Ok(_)=>{` — the first one after the deterministic-refusal arm, the only other `Ok(_)`
/// arm on that `match` — up to the `break;` that ends it.
fn local_fault_arm(code: &str) -> &str {
    let deterministic = code
        .find("Ok(_)ifdeterministic_apply_failure(")
        .expect("the deterministic-refusal arm that precedes the local-fault arm");
    let start = deterministic
        + code[deterministic..]
            .find("Ok(_)=>{")
            .expect("the local-fault `Ok(_) => {` arm after it");
    let end = start + code[start..].find("break;").expect("the arm's `break;`");
    &code[start..end]
}

/// The source guard. A pure function proves the sentence; it does not prove anything prints
/// it. Deleting the call in `pull_into`'s local-fault arm — the regression #629 describes —
/// must turn this red, and so must moving it to another arm or commenting it out. So the
/// guard reads THAT arm and pins that it prints the line and then records the freeze (the
/// FROZEN line, printed later by `run`, points UP at it).
#[test]
fn the_local_fault_arm_prints_its_reason_before_it_freezes() {
    let code = code_without_whitespace(include_str!("../src/sync.rs"));
    let arm = local_fault_arm(&code);
    let printed = arm.find("eprintln!(\"{}\",local_fault_freeze_line(seq,");
    let frozen = arm.find("stats.frozen=Some(seq);");
    assert!(
        printed.is_some(),
        "the local-fault arm of `pull_into` must print `local_fault_freeze_line` — without it \
         the FROZEN line's \"cause above this line\" points at nothing. The arm: {arm}"
    );
    assert!(
        frozen > printed,
        "…and print it before it records the freeze. The arm: {arm}"
    );
}

/// [`code_without_whitespace`] keeps code, drops comments, and survives reflow — the two
/// bypasses the guard above depends on it closing.
#[test]
fn a_commented_out_call_cannot_satisfy_the_guard() {
    let call = "eprintln!(\"{}\",local_fault_freeze_line(seq,";
    let commented = "    // eprintln!(\"{}\", local_fault_freeze_line(seq, &cause));";
    assert!(!code_without_whitespace(commented).contains(call));
    let reflowed =
        "    eprintln!(\n        \"{}\",\n        local_fault_freeze_line(seq, &cause)\n    );";
    assert!(code_without_whitespace(reflowed).contains(call));
}
