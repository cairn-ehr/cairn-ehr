//! *Wrong chart?* and *Move*: what the move sheet lists (reattribution slice 5c-2, #1302,
//! ADR-0127). Only a read; `move_entries.rs` files the move.
//!
//! Everything is read in ONE snapshot (the panes' own reads, then db/099's question), so a line's
//! words are the words the statement had when it was offered. Db/099 is asked last and given a
//! limit, and this machine's steady clock is read just before it: the node's "now" comes back with
//! the answer, and the two together place this sitting's openings on the node's clock
//! (`crate::openings`).
use super::move_entries::FIXTURE;
use super::sheet_view::{sheet_view, SheetRead, SheetView, Unsigned};
use crate::allergy_pane::{pane, read_list_in};
use crate::funnel::view::ErrorView;
use crate::link::judgement_view::refused;
use crate::openings::Spans;
use crate::state::{AppState, Now};
use crate::whos_here::Claim;
use crate::write_failure::{chart_read_failed, node_cannot_write};
use cairn_node::db_diagnosis::LocalDbFault;
use cairn_node::medication::draft::read_draft_lines;
use cairn_node::medication::read::list_patient_medications;
use cairn_node::medication::snapshot::in_snapshot;
use cairn_node::note::draft::NoteDraft;
use cairn_node::note::read::list_patient_notes;
use cairn_node::reattribution_marks::notes_pane_charts;
use cairn_node::reattribution_sheet::sheet;
use chrono::{DateTime, Utc};
use uuid::Uuid;

/// The parts of `drafts` this person wrote: what they have not signed here. Pure.
fn unsigned_notes(drafts: &[NoteDraft], staff: &str) -> Vec<Unsigned> {
    let parts = drafts.iter().flat_map(|d| &d.parts);
    parts
        .filter(|p| p.writer.as_deref() == Some(staff) && !p.narrative.trim().is_empty())
        .map(|p| Unsigned {
            what: "Note",
            at: p.last_keystroke,
            text: p.narrative.clone(),
        })
        .collect()
}

/// A time as the database wrote it (`timestamptz::text`, ISO `DateStyle`); `None` for one this
/// cannot read, which the caller counts as the NODE's now. Never this machine's clock: openings
/// are told on the node's (`crate::openings`), and the two may differ by hours. Pure.
fn saved(at: &str) -> Option<DateTime<Utc>> {
    let read = DateTime::parse_from_str(at, "%Y-%m-%d %H:%M:%S%.f%#z");
    read.ok().map(|t| t.with_timezone(&Utc))
}

/// The sheet for the chart on screen; `entry` is the event or the medication thread whose *Move*
/// was pressed, `None` for *Wrong chart?*. Refused in fixture mode, which cannot move anything.
pub async fn move_sheet_impl(
    state: &AppState,
    patient_id: &str,
    entry: Option<&str>,
) -> Result<SheetView, ErrorView> {
    let patient = state.displayed_patient(patient_id).await.map_err(refused)?;
    if state.is_mock() {
        return Err(refused(FIXTURE));
    }
    let entry: Option<Uuid> = entry
        .map(|e| e.parse().map_err(|_| refused("not an entry's id")))
        .transpose()?;
    let named = |claim: &Claim| match claim {
        Claim::Named {
            staff_id,
            display_name,
        } => Some((staff_id.clone(), display_name.clone())),
        Claim::NotAsked | Claim::Unknown => None,
    };
    let person = named(state.whos_here.lock().await.claim());
    let staff = person.as_ref().map(|(id, _)| id.as_str());

    let mut db = state
        .db
        .as_ref()
        .ok_or_else(|| node_cannot_write("no database connection"))?
        .lock()
        .await?;
    let (charts, read_at, mut read) = in_snapshot(&mut db, async |tx| {
        let charts = notes_pane_charts(tx, patient).await?;
        let notes = list_patient_notes(tx, patient).await?;
        let (set, allergies, groups) = read_list_in(tx, patient).await?;
        let medications = list_patient_medications(tx, patient).await?;
        let (mut unsigned, mut lines) = (vec![], vec![]);
        if let Some(staff) = staff {
            unsigned = unsigned_notes(&notes.drafts, staff);
            lines = read_draft_lines(tx, patient, Some(staff)).await?;
        }
        // The question that grows with the node's moves (db/099's shortcut note) gets a limit below
        // the watchdog's 15 s (`NodeConnection::ANSWER_WITHIN`, which times this whole hold), so
        // that alone it is refused in words. The reads before it have only the watchdog, which
        // cuts the connection.
        tx.batch_execute("SET LOCAL statement_timeout = '8s'")
            .await
            .map_err(|e| LocalDbFault::new("limiting the read of what can move", e))?;
        let read_at = Now::read();
        let mut sheet = sheet(tx, &charts, staff, &state.node_origin, entry).await?;
        // A saved time that cannot be read counts as the node's now: the line then belongs to the
        // chart's present opening, and nothing older is ticked.
        let now = sheet.now;
        unsigned.extend(lines.into_iter().map(|l| Unsigned {
            what: "Medication line",
            at: saved(&l.saved_at).unwrap_or(now),
            text: l.line_text,
        }));
        let hidden = notes.unshown.unknown_format + notes.unshown.unreadable;
        sheet.unread += hidden as i64;
        let read = SheetRead {
            person: person.as_ref().map(|(_, name)| name.clone()),
            one_entry: entry.is_some(),
            sheet,
            spans: Spans::default(),
            notes: notes.notes,
            allergies: pane(&allergies, &set, &groups),
            medications: cairn_gui_tab_medications::build_view(&medications).rows,
            unsigned,
        };
        Ok((charts, read_at, read))
    })
    .await
    .map_err(|e| chart_read_failed(db.explain(e)))?;

    // Another person may have been named meanwhile: these are then not the openings of whoever
    // wrote the entries listed, and nothing is ticked.
    let here = state.whos_here.lock().await;
    if named(here.claim()) == person {
        read.spans = here.openings().spans(&charts, read_at, read.sheet.now);
    }
    Ok(sheet_view(&read, &chrono::Local))
}

/// The sheet, for the webview (`move_sheet.js`). JS keys: `patientId, entry`.
#[tauri::command]
pub async fn move_sheet(
    state: tauri::State<'_, AppState>,
    patient_id: String,
    entry: Option<String>,
) -> Result<SheetView, ErrorView> {
    move_sheet_impl(&state, &patient_id, entry.as_deref()).await
}

#[cfg(test)]
#[path = "sheet_db_tests.rs"]
mod db_tests;
