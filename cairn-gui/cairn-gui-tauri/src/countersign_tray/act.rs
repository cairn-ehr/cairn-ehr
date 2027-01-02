//! Countersign in the countersigner's tray (reattribution slices 5b-1, #1301, and 5c-3, #1302):
//! ONE signature countersigns every ticked entry of a group, or none. Also the tray's commands;
//! Decline is `decline.rs`'s and every outcome's words are `outcome.rs`'s.
//!
//! On paper the records officer, having read the misfiled sheets against both folder labels,
//! initials the refiling slips. Here each is a signed follow-up event naming its waiting move,
//! signed with the strip's credential, through `cairn_node::reattribution_followup_set`. The
//! database floor (db/094) decides who may sign; its refusal reaches the clinician in its words.
//!
//! This puts a clinician's signature on record changes, so: **every verdict the window can judge
//! is said BEFORE the key is asked for, and nothing is signed that was not shown as it was
//! shown.** The order (pinned by `act_tests.rs`'s `the_order_of_steps`):
//! 1. fixture mode cannot write;
//! 2. the ids read, none twice ([`ticked_ids`]);
//! 3. [`drawn_group`] reads every ticked entry in one snapshot, and [`judged`] refuses one that no
//!    longer waits, one that cannot be countersigned here, one that no longer draws what was
//!    shown, and reasons for care that differ. A move that joined the group since it was drawn
//!    was never sent, so it is not signed;
//! 4. the key (`signer_for_act`), once;
//! 5. `follow_up_set`, then where each statement reads now;
//! 6. the connection is let go, and the move sheet's allergy check (`check_after`) is run on To
//!    for what arrived there.
//!
//! The floor's own refusals (the mover's own move, a signer without the right, an addition still
//! open on a moved note) come at the commit, and then nothing is filed.
use super::decline::explained;
pub use super::decline::{decline_waiting_move_impl, decline_waiting_moves_impl};
use super::detail::{drawn_detail, not_waiting};
use super::group_detail::{drawn_group, shown, GroupDrawn};
use super::outcome::{
    before_the_key, countersigned, one_not_waiting, set_failed, Named, COULD_NOT_TO, NOT_AS_SHOWN,
};
use super::view::filed;
use crate::funnel::view::ErrorView;
use crate::link::judgement_view::{refused, stale};
use crate::reattribution::after_move::{check_after, CheckView};
use crate::reattribution::move_entries::FIXTURE;
use crate::signer::Credential;
use crate::state::{AppState, Now};
use crate::write_failure::{key_locked, node_cannot_write};
use cairn_event::reattribution_followup::FollowUp;
use cairn_node::chart_link::Reviewer;
use cairn_node::reattribution_followup::PendingMove;
use cairn_node::reattribution_followup_set::follow_up_set;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

/// One ticked entry as the page sends it: the move, and the `shown` of the words it drew.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ticked {
    pub move_id: String,
    pub shown: String,
}

/// What one press did: Rust's sentence, any reasons (each its own line), and what the check after
/// a countersign found on To, under the two leads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ActReport {
    pub text: String,
    pub reasons: Vec<String>,
    /// `None` when the check has nothing to say, and when it was not run: a decline, and a commit
    /// with no answer (which says so in `reasons`).
    pub check: Option<CheckView>,
    pub check_lead: &'static str,
    pub unchecked_lead: &'static str,
}

/// What the page says it showed: one `shown` per move, in the order of the ids, and the group's
/// reasons for care.
struct Sent<'a> {
    shown: Vec<&'a str>,
    care: &'a [String],
}

/// The ids a press names. An id that is no id is no waiting move; one named twice is not what any
/// group drew; none is nothing to sign. **Pure.**
pub(super) fn ticked_ids<'a>(sent: impl Iterator<Item = &'a str>) -> Result<Vec<Uuid>, ErrorView> {
    let ids = sent
        .map(|id| id.parse::<Uuid>())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| not_waiting())?;
    if ids.is_empty() {
        return Err(not_waiting());
    }
    if ids.iter().collect::<HashSet<_>>().len() != ids.len() {
        return Err(stale(NOT_AS_SHOWN));
    }
    Ok(ids)
}

/// Every verdict on the `of` moves sent, against what the group draws now (`drawn`: those that
/// still wait, in the order sent). The first that holds: one no longer waits; an entry cannot be
/// countersigned; an entry is not as shown; the reasons for care are not. Returns what each entry
/// is. **Pure** but for the zone and today.
fn judged(drawn: &GroupDrawn, of: usize, sent: Option<&Sent<'_>>) -> Result<Vec<Named>, ErrorView> {
    if drawn.entries.len() != of {
        return Err(one_not_waiting(of));
    }
    let today = chrono::Local::now().date_naive();
    let names: Vec<Named> = drawn
        .entries
        .iter()
        .map(|e| Named {
            kind: e.kind,
            when: filed(&e.m.recorded_at, &chrono::Local, today),
        })
        .collect();
    for (e, name) in drawn.entries.iter().zip(&names) {
        if let Err(reason) = e.verdict {
            return Err(before_the_key(reason, name, of));
        }
    }
    let Some(sent) = sent else { return Ok(names) };
    for ((e, name), was) in drawn.entries.iter().zip(&names).zip(&sent.shown) {
        if shown(e) != *was {
            return Err(before_the_key(NOT_AS_SHOWN, name, of));
        }
    }
    if drawn.care != sent.care {
        return Err(stale(NOT_AS_SHOWN));
    }
    Ok(names)
}

/// Steps 3 to 6 of the module doc, for `ids`. `sent` is `None` only for the old single command,
/// whose page sends nothing it was shown.
async fn countersign_set(
    state: &AppState,
    ids: &[Uuid],
    sent: Option<Sent<'_>>,
    credential: Option<Credential>,
) -> Result<ActReport, ErrorView> {
    // "This move no longer waits" is false of a set none of which waits; the rest passes through.
    let drawn = drawn_group(state, ids)
        .await
        .map_err(|e| match e == not_waiting() {
            true => one_not_waiting(ids.len()),
            false => e,
        })?;
    let names = judged(&drawn, ids.len(), sent.as_ref())?;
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
    let kind = FollowUp::Countersign;
    if let Err(failure) = follow_up_set(&mut db, &signer, &state.node_origin, kind, ids).await {
        return set_failed(kind, &names, explained(failure, |e| db.explain(e)));
    }
    // `judged` saw one entry per id, and a group's moves share both charts.
    let (from, to) = (drawn.entries[0].m.from, drawn.entries[0].m.to);
    let (mut read, mut arrived) = (vec![], vec![]);
    for (e, name) in drawn.entries.iter().zip(names) {
        let now = chart_now(&db, &e.m).await.map_err(|err| db.explain(err));
        if may_have_arrived(&now, to) {
            arrived.extend_from_slice(&e.m.events);
        }
        read.push((name, now));
    }
    // The check takes the connection itself, in a hold of its own.
    drop(db);
    let check = check_after(state, to, &arrived, &[], COULD_NOT_TO).await;
    Ok(ActReport {
        check,
        ..countersigned(from, to, read)
    })
}

/// The chart the move's statement reads on now (db/097, the window's read; `None` when it is not
/// held). The move's own `from`, `to` and events never change, so they come from the pre-check.
async fn chart_now(db: &tokio_postgres::Client, m: &PendingMove) -> anyhow::Result<Option<Uuid>> {
    let Some(first) = m.events.first() else {
        return Ok(None);
    };
    let row = db
        .query_opt(
            "SELECT chart::text FROM cairn_reattribution_statement($1::text::uuid)",
            &[&first.to_string()],
        )
        .await?;
    // A chart id that does not parse is an error (COUNTERSIGNED_UNPLACED), never "not held".
    Ok(row
        .and_then(|r| r.get::<_, Option<String>>(0))
        .map(|c| c.parse())
        .transpose()?)
}

/// Whether the check on To must look at an entry that reads on `now`. **Pure.**
fn may_have_arrived(now: &anyhow::Result<Option<Uuid>>, to: Uuid) -> bool {
    // Not re-read counts: a check skipped in silence reads as a clean one, over-warning is safe.
    now.is_err() || matches!(now, Ok(Some(chart)) if *chart == to)
}

/// **Countersign N**: every move of `moves` with one signature, or none. See the module doc.
pub async fn countersign_waiting_moves_impl(
    state: &AppState,
    moves: &[Ticked],
    care: &[String],
    credential: Option<Credential>,
) -> Result<ActReport, ErrorView> {
    if state.is_mock() {
        return Err(refused(FIXTURE));
    }
    let ids = ticked_ids(moves.iter().map(|m| m.move_id.as_str()))?;
    let sent = Sent {
        shown: moves.iter().map(|m| m.shown.as_str()).collect(),
        care,
    };
    countersign_set(state, &ids, Some(sent), credential).await
}

/// The old single Countersign, until Task 7 removes it with its page: a set of one. A medication
/// line is refused first (`drawn_detail`: that page cannot show its named events).
pub async fn countersign_waiting_move_impl(
    state: &AppState,
    move_id: &str,
    credential: Option<Credential>,
) -> Result<ActReport, ErrorView> {
    if state.is_mock() {
        return Err(refused(FIXTURE));
    }
    let id = move_id.parse::<Uuid>().map_err(|_| not_waiting())?;
    let (_, _, verdict) = drawn_detail(state, id).await?;
    verdict.map_err(refused)?;
    countersign_set(state, &[id], None, credential).await
}

/// **Countersign** on an opened row, for the webview (`countersign_tray.js`). JS keys: `moveId,
/// credential`.
#[tauri::command]
pub async fn countersign_waiting_move(
    state: tauri::State<'_, AppState>,
    move_id: String,
    credential: Option<Credential>,
) -> Result<ActReport, ErrorView> {
    countersign_waiting_move_impl(&state, &move_id, credential).await
}

/// **Decline** on an opened row, for the webview (`countersign_tray.js`). JS keys: `moveId,
/// credential`.
#[tauri::command]
pub async fn decline_waiting_move(
    state: tauri::State<'_, AppState>,
    move_id: String,
    credential: Option<Credential>,
) -> Result<ActReport, ErrorView> {
    decline_waiting_move_impl(&state, &move_id, credential).await
}

/// **Countersign N**, for the webview. JS keys: `moves` (`moveId`, `shown`), `care`,
/// `credential`.
#[allow(dead_code)] // registered with the page in Task 7
#[tauri::command]
pub async fn countersign_waiting_moves(
    state: tauri::State<'_, AppState>,
    moves: Vec<Ticked>,
    care: Vec<String>,
    credential: Option<Credential>,
) -> Result<ActReport, ErrorView> {
    countersign_waiting_moves_impl(&state, &moves, &care, credential).await
}

/// **Decline N**, for the webview. JS keys: `moveIds, credential`.
#[allow(dead_code)] // registered with the page in Task 7
#[tauri::command]
pub async fn decline_waiting_moves(
    state: tauri::State<'_, AppState>,
    move_ids: Vec<String>,
    credential: Option<Credential>,
) -> Result<ActReport, ErrorView> {
    decline_waiting_moves_impl(&state, &move_ids, credential).await
}

#[cfg(test)]
#[path = "act_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "act_db_tests.rs"]
mod db_tests;

#[cfg(test)]
#[path = "act_set_db_tests.rs"]
pub(crate) mod set_db_tests;
