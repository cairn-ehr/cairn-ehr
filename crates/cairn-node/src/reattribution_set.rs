//! Move several misfiled statements with one signature: all of them, or none (§5.5 reattribution,
//! slice 5c-2; #1302, ADR-0127).
//!
//! On paper: a clinician takes their sheets out of the wrong folder together, files them in the
//! right one and signs one line for the lot. Here each statement is still its own signed event
//! (`reattribution::submit_move`, the door that exists), and all of them are submitted in ONE
//! transaction, so a refusal of one leaves every sheet where it was. What can move at once does;
//! a move that needs a second person's signature waits alone.
//!
//! The caller says what each statement held when it was drawn. A statement that has changed since
//! ([`charts_now`]) is not moved: the person would be signing for something they did not see.

use crate::chart_link::Reviewer;
use crate::db_diagnosis::{commit_failure, floor_refusal_message, LocalDbFault};
use crate::reattribution::{submit_move, StatementMove};
use cairn_event::reattribution::{Basis, DoseReceivedBy};
use cairn_medication_view::ChartSet;
use tokio_postgres::GenericClient;
use uuid::Uuid;

/// One statement as it was drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetEntry {
    /// Every event it held, in any order; never empty.
    pub events: Vec<Uuid>,
    /// Who received its standing given doses; `None` when it has none.
    pub dose_received_by: Option<DoseReceivedBy>,
}

/// One statement's move, as the floor admitted it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetMoved {
    /// The reattribution event.
    pub move_id: Uuid,
    /// 1 when it waits for a countersignature (nothing has moved), else 0.
    pub needs: u8,
    /// Why it waits, in the database's words.
    pub reasons: Vec<String>,
}

/// Why no move of the set was filed.
#[derive(Debug)]
pub enum SetFailure {
    /// The entry at this index is not what was drawn: it grew, left the record, or cannot be read.
    Changed(usize),
    /// The floor refused the entry at this index (its own sentence, SQLSTATE `P0001`): that entry
    /// is the reason, and the set can be pressed again without it.
    Refused(usize, anyhow::Error),
    /// The failure names no entry: a lost connection, a deadlock or a time limit is about the set,
    /// whichever entry it struck, and naming that one would have a sound entry unticked and left on
    /// the wrong chart. Carries the unknown-commit marker when the commit got no ordinary answer
    /// (#814): the set may then have been filed, whole.
    Failed(anyhow::Error),
}

/// What a failure of the move of entry `i` is: the entry's own only when the floor refused it
/// (`SetFailure`'s variants say why). Pure.
fn failure_at(i: usize, e: anyhow::Error) -> SetFailure {
    match floor_refusal_message(&e) {
        Some(_) => SetFailure::Refused(i, e),
        None => SetFailure::Failed(e),
    }
}

/// The chart each entry reads on now, in the entries' order; or the index of the first entry that
/// is not what was drawn: its first event is not held, it reads on none of `charts`, or its
/// statement does not hold exactly the events given.
pub async fn charts_now(
    client: &(impl GenericClient + Sync),
    charts: &ChartSet,
    entries: &[SetEntry],
) -> anyhow::Result<Result<Vec<Uuid>, usize>> {
    let sorted = |ids: &[Uuid]| {
        let mut v = ids.to_vec();
        v.sort();
        v
    };
    let mut from = Vec::with_capacity(entries.len());
    for (i, entry) in entries.iter().enumerate() {
        let Some(first) = entry.events.first() else {
            return Ok(Err(i));
        };
        let row = client
            .query_opt(
                "SELECT chart::text, array(SELECT x::text FROM unnest(events) x) \
                   FROM cairn_reattribution_statement($1::text::uuid)",
                &[&first.to_string()],
            )
            .await
            .map_err(|e| LocalDbFault::new("reading a statement to move", e))?;
        let Some(row) = row else { return Ok(Err(i)) };
        let chart: Uuid = row.get::<_, String>(0).parse()?;
        let now: Vec<Uuid> = row
            .get::<_, Vec<String>>(1)
            .iter()
            .map(|s| s.parse())
            .collect::<Result<_, _>>()?;
        if !charts.contains(&chart) || sorted(&now) != sorted(&entry.events) {
            return Ok(Err(i));
        }
        from.push(chart);
    }
    Ok(Ok(from))
}

/// Sign and file one `misfiled` move to `to` per entry, for the one `reason`, in one transaction.
/// The results are in the entries' order.
///
/// The moves are submitted in the order of the chart they leave: one order for whatever else takes
/// several charts' locks.
///
/// Two such sets never meet head on. Each move ticks the node's clock first (`db::next_hlc`), which
/// holds the one `hlc_state` row to the commit, so a second set waits there before it holds any
/// chart's lock.
/// shortcut: a set can still deadlock with a PEER's event. The sync door takes a chart's lock
/// first and merges into `hlc_state` last (db/020), so it can hold the lock of a chart this set
/// wants next while waiting for the row this set holds. The database then stops one side (40P01),
/// which files nothing and says so, naming no entry. Take every chart's lock before the first tick
/// if that is ever seen (db/005's note on callers that put several events in one transaction).
pub async fn move_set(
    client: &mut tokio_postgres::Client,
    mover: &Reviewer<'_>,
    node_origin: &str,
    charts: &ChartSet,
    to: Uuid,
    reason: &str,
    entries: &[SetEntry],
) -> Result<Vec<SetMoved>, SetFailure> {
    let tx = client
        .transaction()
        .await
        .map_err(|e| SetFailure::Failed(LocalDbFault::new("opening the move", e).into()))?;
    let from = charts_now(&tx, charts, entries)
        .await
        .map_err(SetFailure::Failed)?
        .map_err(SetFailure::Changed)?;
    let mut order: Vec<usize> = (0..entries.len()).collect();
    order.sort_by_key(|&i| from[i]);
    let mut moved: Vec<Option<SetMoved>> = vec![None; entries.len()];
    for &i in &order {
        let entry = &entries[i];
        let events: Vec<String> = entry.events.iter().map(Uuid::to_string).collect();
        let m = StatementMove {
            event: entry.events[0],
            to,
            reason,
            basis: Basis::Misfiled,
            dose_received_by: entry.dose_received_by,
        };
        let (move_id, needs) = submit_move(&tx, mover, node_origin, from[i], to, &m, &events)
            .await
            .map_err(|e| failure_at(i, e))?;
        moved[i] = Some(SetMoved {
            move_id,
            needs: needs.needs,
            reasons: needs.reasons,
        });
    }
    let moved: Vec<SetMoved> = moved.into_iter().flatten().collect();
    let Some(one) = moved.first().map(|m| m.move_id) else {
        return Err(SetFailure::Failed(anyhow::anyhow!(
            "nothing was given to move"
        )));
    };
    // A commit with no answer may have filed the whole set: marked, naming one of its events.
    tx.commit().await.map_err(|e| {
        let fault = anyhow::Error::new(LocalDbFault::new("committing the move", e));
        SetFailure::Failed(commit_failure(one, fault))
    })?;
    Ok(moved)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fault that is not the floor's verdict names no entry: the clinician must not untick a
    /// sound one for it. (A floor refusal naming its entry needs a database:
    /// `tests/reattribution_set.rs`, `one_refused_leaves_all_where_they_were`.)
    #[test]
    fn a_fault_that_is_not_a_refusal_names_no_entry() {
        let lost = anyhow::anyhow!("connection closed").context("submitting the move");
        assert!(matches!(failure_at(2, lost), SetFailure::Failed(_)));
    }
}
