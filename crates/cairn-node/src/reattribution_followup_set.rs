//! Countersign or withdraw several waiting moves with one signature: all of them, or none (§5.5
//! reattribution, slice 5c-3; #1302).
//!
//! On paper: a second person initials one line that covers several "to be moved" slips, or the
//! mover tears them all up at once. Here each follow-up is still its own signed event
//! ([`submit_followup`], the door that exists), and all of them are submitted in ONE transaction,
//! so a refusal of one leaves every move as it was. The several-moves sibling of
//! `reattribution_followup`'s `countersign_move` / `withdraw_move`, and built like
//! `reattribution_set`.

use crate::chart_link::Reviewer;
use crate::db_diagnosis::{commit_failure, floor_refusal_message, LocalDbFault};
use crate::reattribution_followup::submit_followup;
use cairn_event::reattribution_followup::FollowUp;
use uuid::Uuid;

/// Why no follow-up of the set was filed.
#[derive(Debug)]
pub enum FollowUpSetFailure {
    /// The floor refused the move at this index of `moves` (its own sentence, SQLSTATE `P0001`):
    /// that move is the reason, and the set can be signed again without it.
    Refused(usize, anyhow::Error),
    /// The failure names no move: a lost connection, a deadlock or a time limit is about the set.
    /// Carries the unknown-commit marker when the commit got no ordinary answer (#814): the set
    /// may then have been filed, whole.
    Failed(anyhow::Error),
}

/// What a failure of the follow-up to move `i` is: that move's own only when the floor refused
/// it. Pure.
fn failure_at(i: usize, e: anyhow::Error) -> FollowUpSetFailure {
    match floor_refusal_message(&e) {
        Some(_) => FollowUpSetFailure::Refused(i, e),
        None => FollowUpSetFailure::Failed(e),
    }
}

/// The indices of `moves` in ascending order of move id, the order they are submitted in; `None`
/// for a list that is empty or names a move twice. Pure.
fn submit_order(moves: &[Uuid]) -> Option<Vec<usize>> {
    let mut order: Vec<usize> = (0..moves.len()).collect();
    order.sort_by_key(|&i| moves[i]);
    let repeated = order.windows(2).any(|w| moves[w[0]] == moves[w[1]]);
    (!moves.is_empty() && !repeated).then_some(order)
}

/// Sign and file one follow-up of `kind` per move, in one transaction. Returns the follow-up
/// events' ids in the order of `moves`, which is also what `Refused`'s index counts in.
///
/// Locks: db/094's door takes each move's lock and then its two charts, and holds them to the
/// commit. Two sets never stop each other: each follow-up ticks the node's clock first
/// (`db::next_hlc`), so a second set waits there before it holds any lock.
/// shortcut: a set can deadlock with a PEER's follow-up being applied (db/093's DEADLOCKS
/// note), and the database stops either side (40P01); take every move's lock, in id order,
/// before the first follow-up (#1503) if that is ever seen.
pub async fn follow_up_set(
    client: &mut tokio_postgres::Client,
    signer: &Reviewer<'_>,
    node_origin: &str,
    kind: FollowUp,
    moves: &[Uuid],
) -> Result<Vec<Uuid>, FollowUpSetFailure> {
    let Some(order) = submit_order(moves) else {
        return Err(FollowUpSetFailure::Failed(anyhow::anyhow!(
            "no move, or one move twice, was given to follow up"
        )));
    };
    let tx = client.transaction().await.map_err(|e| {
        FollowUpSetFailure::Failed(LocalDbFault::new("opening the follow-ups", e).into())
    })?;
    let mut done = vec![Uuid::nil(); moves.len()];
    for &i in &order {
        done[i] = submit_followup(&tx, signer, node_origin, kind, moves[i])
            .await
            .map_err(|e| failure_at(i, e))?;
    }
    // A commit with no answer may have filed the whole set: marked, naming one of its events.
    tx.commit().await.map_err(|e| {
        let fault = anyhow::Error::new(LocalDbFault::new("committing the follow-ups", e));
        FollowUpSetFailure::Failed(commit_failure(done[0], fault))
    })?;
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fault that is not the floor's verdict names no move. (A floor refusal naming its move
    /// needs a database: `tests/reattribution_followup_set.rs`, `one_refused_countersigns_none`.)
    #[test]
    fn a_fault_that_is_not_a_refusal_names_no_move() {
        let lost = anyhow::anyhow!("connection closed").context("submitting the follow-up");
        assert!(matches!(failure_at(2, lost), FollowUpSetFailure::Failed(_)));
    }

    #[test]
    fn the_submit_order_is_every_index_once_ascending_by_move_id() {
        let id = Uuid::from_u128;
        let moves = [id(3), id(1), id(4), id(2)];
        assert_eq!(submit_order(&moves), Some(vec![1, 3, 0, 2]));
    }
}
