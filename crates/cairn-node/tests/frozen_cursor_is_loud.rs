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
// Three of the four freeze paths print their reason from code other tests already reach
// (`pen_or_freeze`, the substitution lookup). The fourth — a transient or unexpected
// LOCAL fault while applying — printed it from an inline `eprintln!` that no test saw:
// `node_pull_deterministic_refusal.rs::a_local_fault_still_freezes_the_cursor` asserts the
// freeze, the pen and the cursor, not stderr. Deleting that line left `FROZEN … the cause
// above this line` pointing at nothing, with the whole tree green — and it is the only
// thing that separates `40001` (retries fine) from `53100` (disk full) from a dropped
// connection. So the sentence is now a pure function pinned here, and a source guard
// pins that the pull loop actually prints it.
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

/// The source guard. A pure function proves the sentence; it does not prove anything prints
/// it. Deleting the call in `pull_into`'s local-fault arm — the regression #629 describes —
/// must turn this red, so the guard pins that the loop prints the line, exactly once, and
/// that the same arm then records the freeze (the FROZEN line points UP at it).
#[test]
fn the_pull_loop_prints_the_local_fault_line_before_it_freezes() {
    let src = include_str!("../src/sync.rs");
    let call = "eprintln!(\"{}\", local_fault_freeze_line(seq,";
    assert_eq!(
        src.matches(call).count(),
        1,
        "the local-fault arm of `pull_into` must print `local_fault_freeze_line` — without it \
         the FROZEN line's \"cause above this line\" points at nothing"
    );
    let printed_at = src.find(call).unwrap();
    let freeze_after = src[printed_at..]
        .find("stats.frozen = Some(seq);")
        .expect("the local-fault arm records its freeze after printing why");
    assert!(
        !src[printed_at..printed_at + freeze_after].contains("break;"),
        "the reason must be printed in the same arm that freezes, before it breaks out"
    );
}
