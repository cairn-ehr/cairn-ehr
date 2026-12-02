//! "Move to the correct patient" and "Withdraw the move" (reattribution slice 5a, #1219): the
//! window's two commands over `cairn_node::reattribution`.
//!
//! On paper: a sheet filed in the wrong folder is taken out and filed in the right one, with a
//! slip left behind; when a second person must agree, it waits, clipped to a "to be moved" slip,
//! until they initial it or the first person tears the slip up. Here the move is ONE signed event
//! (`move_statement`, the CLI's own path), and the database decides whether it takes effect at
//! once (`needs == 0`) or waits for a countersignature (`needs == 1`). The window never judges
//! that; it says what happened in fixed sentences.
//!
//! `move_note_impl` is a thin, strictly ordered wrapper (pinned by `move_note_tests.rs`'s
//! `the_order_of_steps`), so every verdict on the gesture is said before the key is asked for (a
//! passphrase that moves nothing is a step paper never has):
//!
//! 1. the chart on screen (`displayed_patient`), then fixture mode (it cannot write);
//! 2. the request: readable ids, and a reason that is not blank ([`move_request`]);
//! 3. the destination was in a list on screen (`AppState::shown`: the move's destinations, a
//!    search), and is not one of the open record's own charts (a linked chart is the same
//!    record, never a destination);
//! 4. the note is on this record now ([`on_this_chart`]): moved, or grown, at another terminal
//!    since the row was drawn, it is not, and the clinician reads a sentence naming no chart. The
//!    floor's own refusal would name the other chart's id; asking first keeps that off screen in
//!    every case but a move landing between this read and the door (the floor's sentence then
//!    shows, as it stands: #855's rule, stated in ADR-0123, never parsed);
//! 5. the key (`signer_for_act`), then `move_statement` with `Basis::Misfiled`.
//!
//! `withdraw_note_move_impl` has the same shape: the move id comes from the webview, so before
//! the key it must be one of the moves WAITING on this chart now ([`waiting_here`]); no command
//! acts on, or resolves, a move that is not on the open chart.
//!
//! No gesture-timing row: db/044's `gesture_kind` CHECK admits neither act, and the runbook's
//! stopwatch measures this gesture (§1.2).
use crate::funnel::view::{ErrorView, Recorded};
use crate::link::chart_set_of;
use crate::link::judgement_view::{refused, stale};
use crate::notes::NoteSignReport;
use crate::signer::Credential;
use crate::state::{AppState, Now};
use crate::write_failure::{chart_read_failed, key_locked, node_cannot_write, retry_for};
use cairn_event::reattribution::Basis;
use cairn_medication_view::ChartSet;
use cairn_node::chart_link::Reviewer;
use cairn_node::db_diagnosis::{commit_outcome_unknown_event, operator_chain, LocalDbFault};
use cairn_node::reattribution::{move_statement, Moved, StatementMove};
use cairn_node::reattribution_followup::withdraw_move;
use cairn_node::reattribution_marks::{marks, MarkKind};
use uuid::Uuid;

/// The destination was in no list on screen (or the webview sent an unreadable id).
pub const NOT_SHOWN: &str = "That chart was not in a list on screen. Pick it again.";
/// The destination is one of the open record's charts: the note is already this patient's.
pub const OWN_CHART: &str = "That is this patient's own chart.";
/// The reason is blank: a move with no stated reason is not filed.
pub const NO_REASON: &str = "Say why it is being moved.";
/// The note no longer reads under this record (moved, or not held): the script reads it again.
pub const NOT_HERE: &str = "This note is not on this chart now. The list has been read again.";
/// The move took effect.
pub const MOVED: &str = "Moved.";
/// The move was filed and waits for a countersignature: nothing has moved.
pub const WAITS: &str = "Not moved yet: it needs a second person's signature.";
/// The waiting move was withdrawn.
pub const WITHDRAWN: &str = "The move was withdrawn. The note stays on this chart.";
/// The move id the webview sent is not a move waiting on this chart now.
pub const NOT_WAITING: &str =
    "That move is not waiting on this chart now. The list has been read again.";
/// The lead of a failure that filed nothing.
const NOT_MOVED: &str = "Not moved: ";
/// … of a withdraw that filed nothing.
const NOT_WITHDRAWN: &str = "Not withdrawn: ";
/// Fixture mode's refusal, worded as every other write's.
const FIXTURE: &str = "fixture mode: this window is showing mock data and cannot write";

/// What one Move did.
#[derive(Debug, serde::Serialize)]
pub struct MoveReport {
    /// [`MOVED`], [`WAITS`], or that the outcome is NOT known.
    pub text: String,
    /// The move waits for a second signature: nothing moved, so no "Open" offer follows.
    pub waits: bool,
    /// Why it waits, in the database's words (empty unless `waits`).
    pub reasons: Vec<String>,
    /// `Unknown` when the commit got no ordinary answer (#814): the pane may be behind.
    pub behind_the_record: Option<Recorded>,
}

/// The note and the destination read from what the webview sent, and the reason checked. An
/// unreadable destination cannot have been in a list on screen. Pure.
pub(crate) fn move_request(
    event_id: &str,
    to: &str,
    reason: &str,
) -> Result<(Uuid, Uuid), ErrorView> {
    let event = event_id.parse().map_err(|_| refused("not a note id"))?;
    let to = to.parse().map_err(|_| refused(NOT_SHOWN))?;
    if reason.trim().is_empty() {
        return Err(refused(NO_REASON));
    }
    Ok((event, to))
}

/// A failure that filed nothing, led by what it means (`lead`), in the node's words: the floor's
/// own sentence for a refusal, never rewritten. The retry is the failure's class
/// (`write_failure::retry_for`): a lost connection may be pressed again, a refusal may not.
fn led(lead: &str, e: &anyhow::Error) -> ErrorView {
    ErrorView {
        text: format!("{lead}{}", operator_chain(e)),
        retry: retry_for(&cairn_gui_live::error::data_error_from(e)),
    }
}

/// What a commit with no ordinary answer means (#814): `what` may have been recorded, so it is
/// never reported as not done. Pure.
fn not_known(what: &str, after: &str, e: &anyhow::Error, event: Uuid) -> String {
    format!(
        "Whether {what} is NOT known: no ordinary answer came back while saving it (event \
         {event}: {}). The chart shows whether {after}.",
        cairn_gui_live::cause_of(e)
    )
}

/// The move's outcome in the clinician's words. Pure.
pub(crate) fn move_outcome(result: anyhow::Result<Moved>) -> Result<MoveReport, ErrorView> {
    match result {
        Ok(m) if m.needs == 0 => Ok(MoveReport {
            text: MOVED.into(),
            waits: false,
            reasons: vec![],
            behind_the_record: None,
        }),
        Ok(m) => Ok(MoveReport {
            text: WAITS.into(),
            waits: true,
            reasons: m.reasons,
            behind_the_record: None,
        }),
        Err(e) => match commit_outcome_unknown_event(&e) {
            Some(event) => Ok(MoveReport {
                text: not_known("this note was moved", "it moved", &e, event),
                waits: false,
                reasons: vec![],
                behind_the_record: Some(Recorded::Unknown),
            }),
            None => Err(led(NOT_MOVED, &e)),
        },
    }
}

/// The withdraw's outcome in the clinician's words. Pure.
pub(crate) fn withdraw_outcome(result: anyhow::Result<Uuid>) -> Result<NoteSignReport, ErrorView> {
    match result {
        Ok(_) => Ok(NoteSignReport {
            text: WITHDRAWN.into(),
            behind_the_record: None,
        }),
        Err(e) => match commit_outcome_unknown_event(&e) {
            Some(event) => Ok(NoteSignReport {
                text: not_known("the move was withdrawn", "it still waits", &e, event),
                behind_the_record: Some(Recorded::Unknown),
            }),
            None => Err(led(NOT_WITHDRAWN, &e)),
        },
    }
}

/// Refused unless `event` reads under one of `own` (the open record's charts) now. No row (not
/// held here) is the same answer. Only the yes/no reaches the clinician: never the chart read.
async fn on_this_chart(state: &AppState, event: Uuid, own: &ChartSet) -> Result<(), ErrorView> {
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| node_cannot_write("no database connection"))?
        .lock()
        .await?;
    let row = db
        .query_opt(
            "SELECT chart::text FROM cairn_reattribution_statement($1::text::uuid)",
            &[&event.to_string()],
        )
        .await
        .map_err(|e| {
            let fault = LocalDbFault::new("reading which chart the note is on", e);
            chart_read_failed(db.explain(fault.into()))
        })?;
    let chart = row.and_then(|r| r.get::<_, Option<String>>(0));
    match chart.and_then(|c| c.parse::<Uuid>().ok()) {
        Some(c) if own.contains(&c) => Ok(()),
        _ => Err(stale(NOT_HERE)),
    }
}

/// Refused unless `move_id` is a move from this record waiting for a second signature now.
async fn waiting_here(state: &AppState, patient: Uuid, move_id: Uuid) -> Result<(), ErrorView> {
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| node_cannot_write("no database connection"))?
        .lock()
        .await?;
    let marks = marks(&*db, patient)
        .await
        .map_err(|e| chart_read_failed(db.explain(e)))?;
    if marks
        .iter()
        .any(|m| m.kind == MarkKind::WaitingHere && m.move_id == move_id)
    {
        Ok(())
    } else {
        Err(stale(NOT_WAITING))
    }
}

/// Move the note `event_id` (any part of it names it) from the chart on screen to `to`, for
/// `reason`, signed with the strip's key. See the module doc for the order of steps.
pub async fn move_note_impl(
    state: &AppState,
    patient_id: &str,
    event_id: &str,
    to: &str,
    reason: &str,
    credential: Option<Credential>,
) -> Result<MoveReport, ErrorView> {
    let patient = state.displayed_patient(patient_id).await.map_err(refused)?;
    if state.is_mock() {
        return Err(refused(FIXTURE));
    }
    let (event, to) = move_request(event_id, to, reason)?;
    if !state.shown.lock().await.contains_key(&to) {
        return Err(refused(NOT_SHOWN));
    }
    let own = chart_set_of(state, patient).await?;
    if own.contains(&to) {
        return Err(refused(OWN_CHART));
    }
    on_this_chart(state, event, &own).await?;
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
    let mover = Reviewer {
        human_sk: &human_sk,
        human_kid: &human_kid,
    };
    let m = StatementMove {
        event,
        to,
        reason,
        basis: Basis::Misfiled,
        dose_received_by: None,
    };
    let result = move_statement(&mut db, &mover, &state.node_origin, &m).await;
    move_outcome(result.map_err(|e| db.explain(e)))
}

/// Withdraw the move `move_id`, waiting on the chart on screen, signed with the strip's key.
pub async fn withdraw_note_move_impl(
    state: &AppState,
    patient_id: &str,
    move_id: &str,
    credential: Option<Credential>,
) -> Result<NoteSignReport, ErrorView> {
    let patient = state.displayed_patient(patient_id).await.map_err(refused)?;
    if state.is_mock() {
        return Err(refused(FIXTURE));
    }
    let move_id = move_id
        .parse::<Uuid>()
        .map_err(|_| refused("not a move id"))?;
    waiting_here(state, patient, move_id).await?;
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
    let result = withdraw_move(&mut db, &signer, &state.node_origin, move_id).await;
    withdraw_outcome(result.map_err(|e| db.explain(e)))
}

/// "Move" on the row, for the webview (`notes_move.js`'s `sendMove`). JS keys: `patientId,
/// eventId, to, reason, credential`.
#[tauri::command]
pub async fn move_note(
    state: tauri::State<'_, AppState>,
    patient_id: String,
    event_id: String,
    to: String,
    reason: String,
    credential: Option<Credential>,
) -> Result<MoveReport, ErrorView> {
    move_note_impl(&state, &patient_id, &event_id, &to, &reason, credential).await
}

/// "Withdraw the move", for the webview (`notes_move.js`'s `sendWithdraw`). JS keys:
/// `patientId, moveId, credential`.
#[tauri::command]
pub async fn withdraw_note_move(
    state: tauri::State<'_, AppState>,
    patient_id: String,
    move_id: String,
    credential: Option<Credential>,
) -> Result<NoteSignReport, ErrorView> {
    withdraw_note_move_impl(&state, &patient_id, &move_id, credential).await
}

#[cfg(test)]
#[path = "move_note_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "move_note_db_tests.rs"]
mod db_tests;
