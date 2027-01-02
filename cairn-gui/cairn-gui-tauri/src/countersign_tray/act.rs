//! Countersign and Decline on an opened row of the countersigner's tray (reattribution slice 5b-1,
//! #1301).
//!
//! On paper the records officer, having read the misfiled sheet against both folder labels,
//! initials the refiling slip (countersign) or hands it back (decline). Here each is ONE signed
//! follow-up event naming the waiting move, signed with the strip's credential, through
//! `cairn_node::reattribution_followup` (the CLI's own path). The database floor (db/094) decides
//! who may sign either; its refusal reaches the clinician in its own words, prefixed by nothing.
//!
//! `countersign_waiting_move_impl` is strictly ordered (pinned by `act_tests.rs`'s
//! `the_order_of_steps`), so every verdict the window can judge is said BEFORE the key is asked for
//! (a passphrase that signs nothing is a step paper never has). The floor's own refusals (the
//! mover's own move, a signer without the right, an addition still open on a moved note) come
//! after it, at the commit:
//! 1. fixture mode cannot write;
//! 2. ONE call to [`drawn_detail`] answers steps 2 and 3 in one snapshot: whether the move still
//!    waits (`NOT_WAITING` otherwise);
//! 3. whether the whole statement was drawn and is unchanged (its sentence otherwise: `CHANGED`,
//!    `NOT_SHOWN`, …). Nobody countersigns what the tray could not draw, or what grew since the
//!    row was opened;
//! 4. the key (`signer_for_act`);
//! 5. `countersign_move`, then where the statement reads now, which words the outcome.
//!
//! `decline_waiting_move_impl` asks only `still_waiting` before the key, never the pane read: a
//! countersigner may decline what the tray cannot draw (a medication line, a demographic entry),
//! or cannot draw right now (a peer's note the notes read trips on).
use super::detail::{drawn_detail, not_waiting};
use super::view::{
    COUNTERSIGNED, COUNTERSIGNED_UNPLACED, COUNTERSIGNED_WAITS, DECLINED, NOT_HELD_NOW,
    NOT_KNOWN_CS, NOT_KNOWN_DECLINE, ON_ANOTHER_CHART, STILL_ON_FROM,
};
use crate::funnel::view::ErrorView;
use crate::link::judgement_view::refused;
use crate::reattribution::move_entries::{led, FIXTURE};
use crate::signer::Credential;
use crate::state::{AppState, Now};
use crate::write_failure::{chart_read_failed, key_locked, node_cannot_write};
use cairn_node::chart_link::Reviewer;
use cairn_node::db_diagnosis::{commit_outcome_unknown_event, operator_chain};
use cairn_node::reattribution_followup::{countersign_move, pending, withdraw_move, PendingMove};
use serde::Serialize;
use uuid::Uuid;

/// What one Countersign or Decline did: Rust's sentence, then any reasons, each its own line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ActReport {
    pub text: String,
    pub reasons: Vec<String>,
}

/// The countersign's outcome. **Pure.** `result` is the act; `now` is the chart the statement
/// reads on after it (read only when the act committed); `from` and `to` are the move's charts.
/// - a refusal: the floor's own words, nothing prefixed, with its retry class;
/// - a commit with no ordinary answer (#814): `NOT_KNOWN_CS`, never "not countersigned";
/// - the statement reads on `to`: `COUNTERSIGNED`;
/// - on `from`, another chart, or not held: `COUNTERSIGNED_WAITS` with the one line saying which;
/// - where it reads could not be read: `COUNTERSIGNED_UNPLACED`, the read's error as its line.
///
/// Every sentence ending on a colon carries a reason, so none is left dangling.
pub(crate) fn countersign_outcome(
    result: anyhow::Result<Uuid>,
    from: Uuid,
    to: Uuid,
    now: anyhow::Result<Option<Uuid>>,
) -> Result<ActReport, ErrorView> {
    if let Err(e) = result {
        return unknown_or_refused(e, NOT_KNOWN_CS);
    }
    let waits = |why: &str| report(COUNTERSIGNED_WAITS, vec![why.into()]);
    Ok(match now {
        Ok(Some(chart)) if chart == to => report(COUNTERSIGNED, vec![]),
        Ok(Some(chart)) if chart == from => waits(STILL_ON_FROM),
        Ok(Some(_)) => waits(ON_ANOTHER_CHART),
        Ok(None) => waits(NOT_HELD_NOW),
        // Recorded, but where it reads is not known: never "has not moved".
        Err(e) => report(COUNTERSIGNED_UNPLACED, vec![operator_chain(&e)]),
    })
}

/// The decline's outcome. **Pure.** As [`countersign_outcome`]'s first two arms; a recorded
/// withdraw is `DECLINED`.
pub(crate) fn decline_outcome(result: anyhow::Result<Uuid>) -> Result<ActReport, ErrorView> {
    if let Err(e) = result {
        return unknown_or_refused(e, NOT_KNOWN_DECLINE);
    }
    Ok(report(DECLINED, vec![]))
}

fn report(text: &str, reasons: Vec<String>) -> ActReport {
    ActReport {
        text: text.into(),
        reasons,
    }
}

/// A failed act: `Ok(not_known)`'s report when its commit got no ordinary answer (#814: it may
/// have landed), its one reason the event to look for and the cause (as the move door's own
/// not-known sentence names them); else the refusal in the node's words with nothing prefixed
/// (5a's `led` with an empty lead).
fn unknown_or_refused(e: anyhow::Error, not_known: &str) -> Result<ActReport, ErrorView> {
    match commit_outcome_unknown_event(&e) {
        Some(event) => Ok(report(
            not_known,
            vec![format!("event {event}: {}", cairn_gui_live::cause_of(&e))],
        )),
        None => Err(led("", &e)),
    }
}

/// Countersign the waiting move `move_id`, signed with the strip's key. See the module doc for
/// the order of steps.
pub async fn countersign_waiting_move_impl(
    state: &AppState,
    move_id: &str,
    credential: Option<Credential>,
) -> Result<ActReport, ErrorView> {
    if state.is_mock() {
        return Err(refused(FIXTURE));
    }
    let id = move_id.parse::<Uuid>().map_err(|_| not_waiting())?;
    // Steps 2 and 3 in one snapshot: still waiting, and drawn whole and unchanged.
    let (m, _, verdict) = drawn_detail(state, id).await?;
    verdict.map_err(refused)?;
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
    let result = countersign_move(&mut db, &signer, &state.node_origin, m.move_id).await;
    // Where the statement reads now words the outcome; asked only of a recorded countersign.
    let now = match &result {
        Ok(_) => chart_now(&db, &m).await,
        Err(_) => Ok(None),
    };
    countersign_outcome(
        result.map_err(|e| db.explain(e)),
        m.from,
        m.to,
        now.map_err(|e| db.explain(e)),
    )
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

/// Is move `id` still in the node's waiting list? `NOT_WAITING` when it is not; a failed read is
/// the chart-read failure. Decline's only question before the key: the parts and the drawn verdict
/// are not read, so nothing the tray fails to draw can hold a decline hostage.
async fn still_waiting(state: &AppState, id: Uuid) -> Result<(), ErrorView> {
    let Some(db) = state.db.as_ref() else {
        return Err(not_waiting());
    };
    let db = db.lock().await?;
    let waiting = pending(&*db, None)
        .await
        .map_err(|e| chart_read_failed(db.explain(e)))?;
    if waiting.iter().any(|m| m.move_id == id) {
        Ok(())
    } else {
        Err(not_waiting())
    }
}

/// Decline (withdraw) the waiting move `move_id`, signed with the strip's key. See the module doc.
pub async fn decline_waiting_move_impl(
    state: &AppState,
    move_id: &str,
    credential: Option<Credential>,
) -> Result<ActReport, ErrorView> {
    if state.is_mock() {
        return Err(refused(FIXTURE));
    }
    let id = move_id.parse::<Uuid>().map_err(|_| not_waiting())?;
    still_waiting(state, id).await?;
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

#[cfg(test)]
#[path = "act_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "act_db_tests.rs"]
mod db_tests;
