//! A record's status (reattribution slice 5c-1, #1302): one small light per chart saying whether
//! anything administrative is outstanding, and the list behind it. On paper: the ward clerk's
//! coloured flag on the spine of the folder, with the slips and unsigned sheets behind it.
//!
//! This file reads the record; `view.rs` grades and words what the read gave, and is pure.
use crate::funnel::view::ErrorView;
use crate::link::judgement_view::refused;
use crate::reattribution::after_move::threads_of;
use crate::state::AppState;
use crate::whos_here::Claim;
use crate::write_failure::chart_read_failed;
use cairn_node::db_diagnosis::LocalDbFault;
use cairn_node::medication::snapshot::in_snapshot;
use cairn_node::note::read::list_patient_notes;
use cairn_node::patient::edges::record_is_doubted;
use cairn_node::patient::person::person_charts;
use cairn_node::reattribution_exception_marks::{exception_marks, ExceptionKind, ExceptionMark};
use cairn_node::reattribution_marks::marks;
use chrono::Utc;
use std::collections::HashSet;
use tokio_postgres::Transaction;
use uuid::Uuid;
use view::{held_by_moves, status_view, RecordStatusView, StatusRead};
pub mod view;

/// The status of the chart on screen: the light, and what its panel lists.
#[tauri::command]
pub async fn record_status(
    state: tauri::State<'_, AppState>,
    patient_id: String,
) -> Result<RecordStatusView, ErrorView> {
    record_status_impl(&state, &patient_id).await
}

/// Reads chart `patient_id`, which must be the one on screen, and grades what it read.
///
/// Everything is read in ONE snapshot: a move declined between two reads could otherwise be missing
/// from both (not yet among the exception marks, no longer among the waiting ones), and the light
/// would say green. The node's clock is read in it too, because the node recorded the times the 7
/// days are counted from. A read that fails is an error, which the window says; it is never a
/// status.
pub async fn record_status_impl(
    state: &AppState,
    patient_id: &str,
) -> Result<RecordStatusView, ErrorView> {
    let patient = state.displayed_patient(patient_id).await.map_err(refused)?;
    let claim = state.whos_here.lock().await.claim().clone();
    let Some(db) = state.db.as_ref() else {
        let read = StatusRead::nothing(Utc::now());
        return Ok(status_view(&read, &chrono::Local));
    };
    let mut db = db.lock().await?;
    let read = in_snapshot(&mut db, async |tx| {
        let marks = marks(tx, patient).await?;
        let exceptions = exception_marks(tx, patient).await?;
        let held = marks.iter().map(|m| &m.events);
        let held = held.chain(exceptions.iter().map(|m| &m.events));
        let held: Vec<Uuid> = held.flatten().copied().collect();
        let claims_moves = match &claim {
            Claim::Named { staff_id, .. } => moves_made_by(tx, staff_id, &exceptions).await?,
            Claim::NotAsked | Claim::Unknown => HashSet::new(),
        };
        Ok(StatusRead {
            threads: threads_of(tx, &held).await?,
            marks,
            exceptions,
            notes: list_patient_notes(tx, patient).await?,
            in_doubt: record_is_doubted(tx, &person_charts(tx, patient).await?).await?,
            claims_moves,
            now: tx
                .query_one("SELECT now()", &[])
                .await
                .map_err(|e| LocalDbFault::new("reading the node's clock", e))?
                .get(0),
        })
    })
    .await
    .map_err(|e| chart_read_failed(db.explain(e)))?;
    Ok(status_view(&read, &chrono::Local))
}

/// The events a move holds on `patient`'s record ([`held_by_moves`]), read in the caller's
/// snapshot: what the notes pane offers Move by, decided where the tags are.
///
/// The LAST read of its transaction, which it gives a limit: a slow read then ends like a refused
/// one, and the caller keeps what it read before. Without the limit the window's watchdog
/// (`NodeConnection::ANSWER_WITHIN`, 15 s) would cut the connection, and the notes would be lost.
/// There are two reads, so two limits must fit in it.
pub(crate) async fn held_events(
    tx: &Transaction<'_>,
    patient: Uuid,
) -> anyhow::Result<HashSet<Uuid>> {
    tx.batch_execute("SET LOCAL statement_timeout = '4s'")
        .await
        .map_err(|e| LocalDbFault::new("limiting the read of what a move holds", e))?;
    Ok(held_by_moves(
        &marks(tx, patient).await?,
        &exception_marks(tx, patient).await?,
    ))
}

/// Of the uncounted arrivals in `exceptions`, the moves the staff member `staff_id` made: only
/// their mover is offered Withdraw here (#1311 ruling 3). Asked per person, not per key, so a
/// mover who has a new key since is still the mover. A key or a staff id this node cannot place
/// answers NULL, which is no.
async fn moves_made_by(
    tx: &Transaction<'_>,
    staff_id: &str,
    exceptions: &[ExceptionMark],
) -> anyhow::Result<HashSet<Uuid>> {
    let mut made = HashSet::new();
    for m in exceptions {
        if m.kind != ExceptionKind::ArrivedUncounted {
            continue;
        }
        let same: Option<bool> = tx
            .query_one(
                "SELECT cairn_note_key_actor($1) = cairn_note_staff_actor($2)",
                &[&m.mover_key, &staff_id],
            )
            .await
            .map_err(|e| LocalDbFault::new("reading who made a move", e))?
            .get(0);
        if same == Some(true) {
            made.insert(m.move_id);
        }
    }
    Ok(made)
}

#[cfg(test)]
pub(crate) mod db_tests;
