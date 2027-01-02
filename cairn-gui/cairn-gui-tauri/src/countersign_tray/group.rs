//! The tray's groups (reattribution slice 5c-3, #1302): the waiting moves with the same mover's
//! key, From chart, To chart and basis are one piece of paper to the countersigner ("these entries,
//! from that folder to this one, for this reason"), so the tray lists them as one row. Pure: the
//! reads are `mod.rs`'s, the words shared with the rest of the tray are `view.rs`'s.
use super::view::{
    basis_words, chart_line_view, dose_words, filed, recorded_time, ChartLineView, TrayRead,
    CARE_MARK,
};
use crate::reattribution::marks_view::mover_words;
use cairn_node::reattribution_followup::PendingMove;
use cairn_node::reattribution_marks::statement_kind;
use chrono::{NaiveDate, TimeZone};
use serde::Serialize;
use uuid::Uuid;

/// One entry of a group: what differs from move to move.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GroupMoveView {
    pub move_id: String,
    /// "A note", "An allergy line", …: what kind of statement would move.
    pub kind_words: String,
    /// When this node recorded it, in the notes' own words (`instant`).
    pub filed: String,
    /// The mover's reason as signed (a peer's text, drawn in an element of its own), only when
    /// the group's moves do not all give the same one.
    pub reason: Option<String>,
    /// The mover's statement of who received a given dose (#1284), when the move carries one.
    pub dose: Option<String>,
}

/// One row of the tray before it is opened: what its moves share, then each of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GroupView {
    /// The first move's id: what the webview names the group by.
    pub key: String,
    /// The row's summary: what, who moved it, and when this node recorded it.
    pub summary: String,
    /// The group holds exactly one move.
    pub single: bool,
    /// [`CARE_MARK`] on a tier-3 group, so the webview words nothing. The node ranks by the
    /// charts and the basis, which a group shares, so it is tier 3 whole or not at all.
    pub care_mark: Option<&'static str>,
    /// The mover's basis, in the window's words ([`basis_words`]).
    pub basis: String,
    pub from: ChartLineView,
    pub to: ChartLineView,
    /// The mover's reason, said once when every move gives the same one.
    pub reason: Option<String>,
    pub moves: Vec<GroupMoveView>,
}

/// The moves in their groups. **Pure.** A group stands where its first move stood in the node's
/// order (tier 3 first), and its moves keep that order; no group is empty.
pub fn grouped(moves: &[PendingMove]) -> Vec<Vec<&PendingMove>> {
    let mut groups: Vec<Vec<&PendingMove>> = vec![];
    for m in moves {
        match groups.iter_mut().find(|g| same_group(&[g[0], m])) {
            Some(group) => group.push(m),
            None => groups.push(vec![m]),
        }
    }
    groups
}

/// Whether the moves are all of one group: same mover's key, From chart, To chart and basis.
/// **Pure.** No moves are no group.
pub fn same_group(moves: &[&PendingMove]) -> bool {
    let key = |m: &PendingMove| (m.mover_key.clone(), m.from, m.to, m.basis.clone());
    moves
        .split_first()
        .is_some_and(|(first, rest)| rest.iter().all(|m| key(m) == key(first)))
}

/// Whether another waiting move, by anyone, names one of `m`'s events. **Pure.**
#[allow(dead_code)] // used by the group's detail (5c-3 Task 4)
pub fn shares_an_entry(m: &PendingMove, all: &[PendingMove]) -> bool {
    all.iter()
        .filter(|other| other.move_id != m.move_id)
        .any(|other| other.events.iter().any(|e| m.events.contains(e)))
}

/// The summary's words. **Pure.** A group of one reads as its move; a larger one counts its
/// entries, and says "from" the earliest time when the times read differently. Should a recorded
/// time not parse, which is earliest is not known, and the first move's words stand.
fn summary_words(group: &[&PendingMove], moves: &[GroupMoveView], mover: &str) -> String {
    let first = &moves[0];
    if moves.len() == 1 {
        return format!(
            "{} · moved by {mover} · recorded here {}",
            first.kind_words, first.filed
        );
    }
    let n = moves.len();
    if moves.iter().all(|m| m.filed == first.filed) {
        return format!(
            "{n} entries · moved by {mover} · recorded here {}",
            first.filed
        );
    }
    let times: Option<Vec<_>> = group
        .iter()
        .map(|m| recorded_time(&m.recorded_at))
        .collect();
    let earliest = times
        .and_then(|times| (0..n).min_by_key(|&i| times[i]))
        .unwrap_or(0);
    format!(
        "{n} entries · moved by {mover} · recorded here from {}",
        moves[earliest].filed
    )
}

/// One group's row, or which chart the reads did not return (a bug in a read, never a blank
/// patient). `group` is one of [`grouped`]'s, so never empty.
pub(super) fn group_view<Tz: TimeZone>(
    group: &[&PendingMove],
    read: &TrayRead,
    tz: &Tz,
    today: NaiveDate,
) -> Result<GroupView, String>
where
    Tz::Offset: std::fmt::Display,
{
    let first = group[0];
    let line = |chart: Uuid| match (read.candidates.get(&chart), read.charts.get(&chart)) {
        (Some(c), Some(f)) => Ok(chart_line_view(c, f)),
        _ => Err(format!("chart {chart} was not read")),
    };
    let reason = group
        .iter()
        .all(|m| m.reason == first.reason)
        .then(|| first.reason.clone());
    let moves: Vec<GroupMoveView> = group
        .iter()
        .map(|m| {
            // The types of the named events this node holds; one it does not hold has none, and
            // the detail (`detail::drawable`) says it cannot be read.
            let types: Vec<String> = m
                .events
                .iter()
                .filter_map(|e| read.event_types.get(e).cloned())
                .collect();
            GroupMoveView {
                move_id: m.move_id.to_string(),
                kind_words: statement_kind(&types).words().into(),
                filed: filed(&m.recorded_at, tz, today),
                reason: reason.is_none().then(|| m.reason.clone()),
                dose: dose_words(m.dose_received_by.as_deref()).map(Into::into),
            }
        })
        .collect();
    let mover = mover_words(read.mover_names.get(&first.mover_key).map(String::as_str));
    Ok(GroupView {
        key: first.move_id.to_string(),
        summary: summary_words(group, &moves, &mover),
        single: group.len() == 1,
        care_mark: first.tier3.then_some(CARE_MARK),
        basis: basis_words(&first.basis).into(),
        from: line(first.from)?,
        to: line(first.to)?,
        reason,
        moves,
    })
}

#[cfg(test)]
#[path = "group_tests.rs"]
mod tests;
