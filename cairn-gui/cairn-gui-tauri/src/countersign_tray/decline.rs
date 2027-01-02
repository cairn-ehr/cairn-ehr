//! Decline in the countersigner's tray (reattribution slice 5c-3, #1302): one signature withdraws
//! every ticked move or none, and a single entry has a Decline of its own.
//!
//! On paper the records officer hands the refiling slips back. Here each is a signed withdraw
//! naming its waiting move; who may sign it is the floor's (db/094).
//!
//! **A move that only waits** is asked only whether it still waits: neither its words nor the
//! panes are read, so nothing the tray cannot draw can hold a decline hostage (ADR-0124
//! decision 7).
//!
//! **A move already in effect** ([`in_effect`]) has moved, and declining sends the entry back. It
//! is declined on its own (a set that holds one is refused), and only after the two checks of the
//! light's Withdraw on the To chart (`withdraw.rs`: [`grown`], [`being_written`]), said for the
//! front door. Their KNOWN GAPS hold here too.
//!
//! Each press is strictly ordered (pinned by `decline_tests.rs`'s `the_order_of_steps`): every
//! verdict is said before the key is asked for.
use super::act::{ticked_ids, ActReport};
use super::detail::not_waiting;
use super::event_types;
use super::group::same_group;
use super::outcome::{
    before_the_key, decline_outcome, declined, one_not_waiting, set_failed, Named, IN_EFFECT_ALONE,
};
use super::view::{filed, NOT_ONE_GROUP};
use crate::funnel::view::ErrorView;
use crate::link::judgement_view::{refused, stale};
use crate::reattribution::move_entries::FIXTURE;
use crate::reattribution::withdraw::{being_written, grown, Since};
use crate::signer::Credential;
use crate::state::{AppState, Now};
use crate::write_failure::{chart_read_failed, key_locked, node_cannot_write};
use cairn_event::reattribution_followup::FollowUp;
use cairn_node::chart_link::Reviewer;
use cairn_node::medication::snapshot::in_snapshot;
use cairn_node::reattribution_exception_marks::{exception_marks_of, ExceptionKind};
use cairn_node::reattribution_followup::{pending, withdraw_move};
use cairn_node::reattribution_followup_set::{follow_up_set, FollowUpSetFailure};
use cairn_node::reattribution_marks::statement_kind;
use std::collections::HashMap;
use tokio_postgres::GenericClient;
use uuid::Uuid;

/// The moves onto `to` that are in effect here without a countersignature that counts (an older
/// build applied them at once): move id → the events that read on `to` because of it.
///
/// `to` is asked ALONE, whatever other groups wait: db/098 marks a move only when exactly one of
/// its two charts is among those asked for, so asking `from` with it would hide the move.
pub(super) async fn in_effect(
    tx: &(impl GenericClient + Sync),
    to: Uuid,
) -> anyhow::Result<HashMap<Uuid, Vec<Uuid>>> {
    Ok(exception_marks_of(tx, &[to])
        .await?
        .into_iter()
        .filter(|m| m.kind == ExceptionKind::ArrivedUncounted)
        .map(|m| (m.move_id, m.events))
        .collect())
}

/// Why a move in effect cannot be declined, for a countersigner at the front door, where neither
/// chart is "this" one. **Pure.**
fn front_door_words(why: Since) -> &'static str {
    match why {
        Since::Dose => {
            "A dose was recorded on the \"To\" chart since. Declining would leave it behind. Ask \
             whoever runs the node."
        }
        Since::Added => {
            "Something was added to it on the \"To\" chart since. Declining would leave it \
             behind. Ask whoever runs the node."
        }
        Since::BeingAddedTo => {
            "Someone is still writing an addition to it, on the \"To\" chart or one linked to it. \
             Declining would leave that behind. Ask them to discard it: once it is signed, the \
             move cannot be declined here."
        }
        Since::LineRefers => {
            "Someone is still writing a medication line that refers to it, on the \"To\" chart or \
             one linked to it. Declining would leave that behind. Ask them to remove it: once it \
             is signed, the move cannot be declined here."
        }
        Since::CannotTell => {
            "Whether anything was added to it since cannot be read here, so the move was not \
             declined. Ask whoever runs the node."
        }
    }
}

/// What a snapshot before a set's key found wrong.
enum Stop {
    NotWaiting,
    TwoGroups,
    InEffect(Named),
}

/// May `ids` be declined together? Each waits, all are one group, none is in effect; all read in
/// ONE snapshot. Returns what each is, in the order of `ids`, for a refusal by the floor to name.
async fn may_decline_set(state: &AppState, ids: &[Uuid]) -> Result<Vec<Named>, ErrorView> {
    let Some(db) = state.db.as_ref() else {
        return Err(not_waiting());
    };
    let mut db = db.lock().await?;
    let today = chrono::Local::now().date_naive();
    let read = in_snapshot(&mut db, async |tx| {
        let all = pending(tx, None).await?;
        let asked: Vec<_> = ids
            .iter()
            .filter_map(|id| all.iter().find(|m| m.move_id == *id))
            .collect();
        if asked.len() != ids.len() {
            return Ok(Err(Stop::NotWaiting));
        }
        if !same_group(&asked) {
            return Ok(Err(Stop::TwoGroups));
        }
        let events: Vec<Uuid> = asked.iter().flat_map(|m| m.events.clone()).collect();
        let types = event_types(tx, &events).await?;
        let names: Vec<Named> = asked
            .iter()
            .map(|m| {
                let types: Vec<String> = m
                    .events
                    .iter()
                    .filter_map(|e| types.get(e).cloned())
                    .collect();
                Named {
                    kind: statement_kind(&types),
                    when: filed(&m.recorded_at, &chrono::Local, today),
                }
            })
            .collect();
        let uncounted = in_effect(tx, asked[0].to).await?;
        Ok(match ids.iter().position(|id| uncounted.contains_key(id)) {
            Some(i) => Err(Stop::InEffect(names[i].clone())),
            None => Ok(names),
        })
    })
    .await
    .map_err(|e| chart_read_failed(db.explain(e)))?;
    read.map_err(|stop| match stop {
        Stop::NotWaiting => one_not_waiting(ids.len()),
        Stop::TwoGroups => stale(NOT_ONE_GROUP),
        Stop::InEffect(entry) => before_the_key(IN_EFFECT_ALONE, &entry, ids.len()),
    })
}

/// May the one move `id` be declined? It waits; and if it is already in effect, nothing was added
/// to it on To since and nothing unsigned refers to it there. One snapshot.
async fn may_decline_one(state: &AppState, id: Uuid) -> Result<(), ErrorView> {
    let Some(db) = state.db.as_ref() else {
        return Err(not_waiting());
    };
    let mut db = db.lock().await?;
    let read = in_snapshot(&mut db, async |tx| {
        let all = pending(tx, None).await?;
        let Some(m) = all.iter().find(|m| m.move_id == id) else {
            return Ok(Err(not_waiting()));
        };
        let uncounted = in_effect(tx, m.to).await?;
        let Some(events) = uncounted.get(&id) else {
            return Ok(Ok(()));
        };
        // What was added is asked first: no signature or discard mends that.
        let why = match grown(tx, events).await? {
            Some(why) => Some(why),
            None => being_written(tx, m.to, events).await?,
        };
        Ok(match why {
            Some(why) => Err(refused(front_door_words(why))),
            None => Ok(()),
        })
    })
    .await
    .map_err(|e| chart_read_failed(db.explain(e)))?;
    read
}

/// **Decline N**: withdraw every move of `move_ids` with one signature, or none. See the module
/// doc for the order of steps.
pub async fn decline_waiting_moves_impl(
    state: &AppState,
    move_ids: &[String],
    credential: Option<Credential>,
) -> Result<ActReport, ErrorView> {
    if state.is_mock() {
        return Err(refused(FIXTURE));
    }
    let ids = ticked_ids(move_ids.iter().map(String::as_str))?;
    let names = may_decline_set(state, &ids).await?;
    let (human_sk, human_kid) = state
        .signer_for_act(credential, Now::read())
        .await
        .map_err(|r| key_locked(&r))?;
    let mut db = state
        .db
        .as_ref()
        .ok_or_else(|| node_cannot_write("no database connection"))?
        .lock()
        .await?;
    let signer = Reviewer {
        human_sk: &human_sk,
        human_kid: &human_kid,
    };
    let origin = &state.node_origin;
    match follow_up_set(&mut db, &signer, origin, FollowUp::Withdraw, &ids).await {
        Ok(_) => Ok(declined(ids.len())),
        Err(failure) => set_failed(
            FollowUp::Withdraw,
            &names,
            explained(failure, |e| db.explain(e)),
        ),
    }
}

/// `failure` with the connection's own account of its error (a cut hold) on top.
pub(super) fn explained(
    failure: FollowUpSetFailure,
    explain: impl Fn(anyhow::Error) -> anyhow::Error,
) -> FollowUpSetFailure {
    match failure {
        FollowUpSetFailure::Refused(i, e) => FollowUpSetFailure::Refused(i, explain(e)),
        FollowUpSetFailure::Failed(e) => FollowUpSetFailure::Failed(explain(e)),
    }
}

/// Decline (withdraw) the one move `move_id`, signed with the strip's key. See the module doc.
pub async fn decline_waiting_move_impl(
    state: &AppState,
    move_id: &str,
    credential: Option<Credential>,
) -> Result<ActReport, ErrorView> {
    if state.is_mock() {
        return Err(refused(FIXTURE));
    }
    let id = move_id.parse::<Uuid>().map_err(|_| not_waiting())?;
    may_decline_one(state, id).await?;
    let (human_sk, human_kid) = state
        .signer_for_act(credential, Now::read())
        .await
        .map_err(|r| key_locked(&r))?;
    let mut db = state
        .db
        .as_ref()
        .ok_or_else(|| node_cannot_write("no database connection"))?
        .lock()
        .await?;
    let signer = Reviewer {
        human_sk: &human_sk,
        human_kid: &human_kid,
    };
    let result = withdraw_move(&mut db, &signer, &state.node_origin, id).await;
    decline_outcome(result.map_err(|e| db.explain(e)))
}

#[cfg(test)]
#[path = "decline_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "decline_db_tests.rs"]
mod db_tests;
