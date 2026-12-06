//! R7 (#742): the node's "running" line on a record that is itself already checked. Split from
//! `view_tests.rs` (R5a's goldens), which was already over 500 lines (#789).
use super::*;
use crate::chart_set::MemberLine;
use cairn_node::duplicate_check::CheckState;
use uuid::Uuid;

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

/// #742 (R7): a duplicate registered after this chart was checked is proposed only when IT is
/// checked. Until then, "no banner" would mean "not yet known" (ED: the same unconscious patient
/// registered twice minutes apart), so a waiting change brings the node's line onto a checked
/// chart.
#[test]
fn a_checked_record_names_a_change_still_waiting_elsewhere() {
    let checks = [ChartCheck {
        chart: id(1),
        pending: Ok(false),
    }];
    let lines = check_lines(
        id(1),
        &checks,
        &[],
        Ok(CheckState::CatchingUp {
            waiting: 1,
            config_recheck: false,
            change_waiting: true,
        }),
    );
    assert_eq!(
        lines,
        vec!["Duplicate check running — 1 chart waiting.".to_string()]
    );
}

/// #742 (R7): a whole-population re-check alone was queued before this chart's own check ran, so
/// that check already saw every waiting chart. A checked record stays quiet through it: the line
/// on every chart for hours would train staff to ignore it.
#[test]
fn a_checked_record_stays_quiet_through_a_config_only_recheck() {
    let checks = [ChartCheck {
        chart: id(1),
        pending: Ok(false),
    }];
    let lines = check_lines(
        id(1),
        &checks,
        &[],
        Ok(CheckState::CatchingUp {
            waiting: 4000,
            config_recheck: true,
            change_waiting: false,
        }),
    );
    assert!(lines.is_empty(), "{lines:?}");
}

/// A pending chart of THIS record and a change waiting elsewhere both call for the node's line;
/// it is said once, after the pending line it explains — never twice.
#[test]
fn a_pending_record_with_a_change_waiting_says_the_node_line_once() {
    let checks = [ChartCheck {
        chart: id(1),
        pending: Ok(true),
    }];
    let lines = check_lines(
        id(1),
        &checks,
        &[],
        Ok(CheckState::CatchingUp {
            waiting: 3,
            config_recheck: false,
            change_waiting: true,
        }),
    );
    assert_eq!(
        lines,
        vec![
            "This chart: duplicate check not yet run since its identity details last changed."
                .to_string(),
            "Duplicate check running — 3 charts waiting.".to_string(),
        ]
    );
}

/// #739: a member not held here is checked where it is held, so its line is not a check waiting
/// on THIS node — it alone never brings the node's "running" line, which would explain nothing.
#[test]
fn an_unheld_member_alone_brings_no_node_status_line() {
    let checks = [
        ChartCheck {
            chart: id(1),
            pending: Ok(false),
        },
        ChartCheck {
            chart: id(2),
            pending: Ok(true),
        },
    ];
    let unheld = MemberLine {
        patient_id: id(2).to_string(),
        name: "(name unknown)".into(),
        born: "date of birth unknown".into(),
        held: false,
        text: String::new(),
    };
    let lines = check_lines(
        id(1),
        &checks,
        &[unheld],
        Ok(CheckState::CatchingUp {
            waiting: 4,
            config_recheck: false,
            change_waiting: false,
        }),
    );
    assert_eq!(
        lines,
        vec![format!(
            "Linked chart (name unknown) (chart {}) is not held on this node, so its duplicate check runs where it is held.",
            id(2)
        )]
    );
}
