//! What a press of the countersigner's tray answers (reattribution slice 5c-3, #1302): every
//! sentence for what a set of follow-ups did, as pure functions.
//!
//! On paper the records officer is told which slips went through and, when the pile is handed
//! back, which slip stopped it. A set of ONE keeps the single row's words (`view.rs`) and an
//! unprefixed refusal; the words here are for two or more.
use super::act::ActReport;
use super::detail::not_waiting;
use super::view::{
    COUNTERSIGNED, COUNTERSIGNED_UNPLACED, COUNTERSIGNED_WAITS, DECLINED, NOT_HELD_NOW,
    NOT_KNOWN_CS, NOT_KNOWN_DECLINE, ON_ANOTHER_CHART, STILL_ON_FROM,
};
use crate::funnel::view::ErrorView;
use crate::link::judgement_view::stale;
use crate::reattribution::move_entries::led;
use cairn_event::reattribution_followup::FollowUp;
use cairn_node::db_diagnosis::{commit_outcome_unknown_event, operator_chain};
use cairn_node::reattribution_followup_set::FollowUpSetFailure;
use cairn_node::reattribution_marks::StatementKind;
use uuid::Uuid;

/// The entry no longer draws what the countersigner was shown, or the group's reasons differ.
pub(super) const NOT_AS_SHOWN: &str =
    "This is not what was shown when the group was opened. It has been read again.";
/// A set's Decline met a move already in effect, which has checks of its own.
pub(super) const IN_EFFECT_ALONE: &str =
    "This move is already in effect here, so it is declined on its own. The group has been read \
     again.";
/// Of several ticked moves, one no longer waits.
pub(super) const ONE_NOT_WAITING: &str =
    "One of these moves no longer waits for a second signature. The group has been read again.";
const NOT_KNOWN_CS_SET: &str =
    "Whether these were countersigned is NOT known: the node did not answer. The list has been \
     read again.";
const NOT_KNOWN_DECLINE_SET: &str =
    "Whether these were declined is NOT known: the node did not answer. The list has been read \
     again.";
/// Above the medicines the check after a countersign marked.
pub(super) const CHECK_LEAD: &str = "Check these medicines on the \"To\" chart:";
/// Above the medicines it could not check.
pub(super) const UNCHECKED_LEAD: &str = "Not checked against the allergies on the \"To\" chart:";
/// The check after a countersign could not be made.
pub(super) const COULD_NOT_TO: &str =
    "What arrived could not be checked against the allergies and medicines on the \"To\" chart. \
     Look at both there.";

/// A countersignature with no answer may have moved something that no check then looked at.
const UNCHECKED_IF_MOVED_TO: &str =
    "If anything moved, it was NOT checked against the allergies and medicines on the \"To\" \
     chart: look at both there.";

/// One entry as a sentence names it: what it is and when its move was recorded here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Named {
    pub kind: StatementKind,
    /// `view::filed`, the words the list shows.
    pub when: String,
}

impl Named {
    /// "A note, recorded here 14:12: ", at the start of a sentence. Pure.
    pub fn lead(&self) -> String {
        format!("{}, recorded here {}: ", self.kind.words(), self.when)
    }

    /// The same inside a sentence: "a note, recorded here 14:12: ". Pure.
    pub fn mid_lead(&self) -> String {
        let lead = self.lead();
        let mut rest = lead.chars();
        let first = rest.next().map(|c| c.to_ascii_lowercase());
        first.into_iter().chain(rest).collect()
    }
}

/// A verdict said before the key, about `entry`, one of `of` ticked. The page reads again. Pure.
pub(super) fn before_the_key(reason: &str, entry: &Named, of: usize) -> ErrorView {
    if of == 1 {
        stale(reason)
    } else {
        stale(format!("{}{reason}", entry.lead()))
    }
}

/// One of the `of` ticked moves no longer waits. Pure.
pub(super) fn one_not_waiting(of: usize) -> ErrorView {
    if of == 1 {
        not_waiting()
    } else {
        stale(ONE_NOT_WAITING)
    }
}

/// An answer with no check to report.
fn report(text: impl Into<String>, reasons: Vec<String>) -> ActReport {
    ActReport {
        text: text.into(),
        reasons,
        check: None,
        check_lead: CHECK_LEAD,
        unchecked_lead: UNCHECKED_LEAD,
    }
}

/// A recorded countersignature, worded from where each entry reads now (`None`: not held here;
/// `Err`: not read). `from` and `to` are the group's charts. An entry not KNOWN to read on To has
/// its line. Only "reads on To" stands alone; every other sentence ends on a colon and carries its
/// reasons. Pure.
pub(super) fn countersigned(
    from: Uuid,
    to: Uuid,
    read: Vec<(Named, anyhow::Result<Option<Uuid>>)>,
) -> ActReport {
    let n = read.len();
    // A single entry not re-read keeps the single row's words: never "has not moved".
    if let [(_, Err(e))] = &read[..] {
        return report(COUNTERSIGNED_UNPLACED, vec![operator_chain(e)]);
    }
    let waits: Vec<String> = read
        .iter()
        .filter_map(|(entry, now)| {
            let why = match now {
                Ok(Some(chart)) if *chart == to => return None,
                Ok(Some(chart)) if *chart == from => STILL_ON_FROM.to_string(),
                Ok(Some(_)) => ON_ANOTHER_CHART.to_string(),
                Ok(None) => NOT_HELD_NOW.to_string(),
                Err(e) => format!(
                    "where it reads now could not be read: {}",
                    operator_chain(e)
                ),
            };
            Some(if n == 1 {
                why
            } else {
                format!("{}{why}", entry.lead())
            })
        })
        .collect();
    let unread = read.iter().any(|(_, now)| now.is_err());
    let text = match (n, waits.is_empty()) {
        (1, true) => COUNTERSIGNED.to_string(),
        (1, false) => COUNTERSIGNED_WAITS.to_string(),
        (_, true) => format!("Countersigned {n} entries. They now read on the \"To\" chart."),
        (_, false) => {
            let known = if unread { "are known to " } else { "" };
            format!(
                "Countersigned {n} entries. Not all of them {known}read on the \"To\" chart on \
                 this node:"
            )
        }
    };
    report(text, waits)
}

/// A recorded decline of `of` moves. Pure.
pub(super) fn declined(of: usize) -> ActReport {
    if of == 1 {
        report(DECLINED, vec![])
    } else {
        report(
            format!("Declined {of} entries. The moves were withdrawn."),
            vec![],
        )
    }
}

/// The single Decline's answer. A failure is a set of one's. Pure.
pub(super) fn decline_outcome(result: anyhow::Result<Uuid>) -> Result<ActReport, ErrorView> {
    match result {
        Ok(_) => Ok(declined(1)),
        Err(e) => failed(FollowUp::Withdraw, 1, e),
    }
}

/// Nothing was filed, or (no answer to the commit) nobody knows. `names` are the entries in the
/// order their moves were given, which is what a floor refusal's index counts in; its words are
/// the node's own, led by where it was raised. Pure.
pub(super) fn set_failed(
    kind: FollowUp,
    names: &[Named],
    failure: FollowUpSetFailure,
) -> Result<ActReport, ErrorView> {
    match failure {
        FollowUpSetFailure::Refused(i, e) => Err(match names.get(i) {
            Some(entry) if names.len() > 1 => {
                let lead = format!("{}The node refused {}", nothing_was(kind), entry.mid_lead());
                led(&lead, &e)
            }
            _ => led("", &e),
        }),
        FollowUpSetFailure::Failed(e) => failed(kind, names.len(), e),
    }
}

fn nothing_was(kind: FollowUp) -> &'static str {
    match kind {
        FollowUp::Countersign => "Nothing was countersigned. ",
        FollowUp::Withdraw => "Nothing was declined. ",
    }
}

/// A failure that names no entry. With no ordinary answer to the commit (#814) it may have landed:
/// NOT known, its first reason the event to look for and the cause, as the move door's own
/// not-known sentence names them; a countersignature also says that no check was run.
fn failed(kind: FollowUp, of: usize, e: anyhow::Error) -> Result<ActReport, ErrorView> {
    let Some(event) = commit_outcome_unknown_event(&e) else {
        return Err(led(if of == 1 { "" } else { nothing_was(kind) }, &e));
    };
    let not_known = match (kind, of) {
        (FollowUp::Countersign, 1) => NOT_KNOWN_CS,
        (FollowUp::Countersign, _) => NOT_KNOWN_CS_SET,
        (FollowUp::Withdraw, 1) => NOT_KNOWN_DECLINE,
        (FollowUp::Withdraw, _) => NOT_KNOWN_DECLINE_SET,
    };
    let mut reasons = vec![format!("event {event}: {}", cairn_gui_live::cause_of(&e))];
    if kind == FollowUp::Countersign {
        reasons.push(UNCHECKED_IF_MOVED_TO.into());
    }
    Ok(report(not_known, reasons))
}

#[cfg(test)]
#[path = "outcome_tests.rs"]
mod tests;
