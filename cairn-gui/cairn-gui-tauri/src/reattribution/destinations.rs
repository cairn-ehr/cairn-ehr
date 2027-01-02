//! Where misfiled entries may be moved to: the charts opened at this terminal in this sitting
//! (reattribution slices 5a, 5c-2; #1219, #1302).
//!
//! # Why the sitting, and why a person row
//!
//! In the commonest misfile both charts were opened here minutes apart: the entries went into the
//! one still open. So the list is `crate::whos_here::Here::sitting` (newest first, at most five),
//! without the open record's own charts (a linked chart is the same record, never a destination).
//! Each row is drawn as the front door draws a person: `candidate_view` (name with its kind, age,
//! identity trust), read afresh from the node, plus when it was opened here. Nothing more: chart
//! A's screen names chart B only because the clinician opened B here and is now asking where to
//! move what was entered.
//!
//! # Why the rows go into `AppState::shown`
//!
//! Opening the record emptied `shown`, and `open_chart` and the move refuse a chart no list on
//! screen showed. These rows ARE a list on screen, so each is admitted, as the search and the
//! person menu admit theirs.
//!
//! The split is `notes.rs`'s: the command forwards to [`move_destinations_impl`], tested against
//! `AppState::mock`, and the words come from pure functions.
use crate::funnel::view::{candidate_view, CandidateView, ErrorView};
use crate::link::chart_set_of;
use crate::link::judgement_view::refused;
use crate::state::AppState;
use crate::write_failure::chart_read_failed;
use cairn_patient_search::{Candidate, PatientKind};
use chrono::{DateTime, TimeZone, Utc};
use uuid::Uuid;

/// What an empty list says: there is nothing to pick, and where to go instead.
pub const NO_DESTINATION: &str =
    "No other chart was opened at this terminal in this sitting. Search for the patient.";

/// One destination: the person row, and when the chart was opened here ("opened here 13:55").
#[derive(Debug, serde::Serialize)]
pub struct DestinationView {
    pub row: CandidateView,
    pub opened: String,
}

/// The list, newest first, or the sentence when it is empty.
#[derive(Debug, serde::Serialize)]
pub struct DestinationsView {
    pub rows: Vec<DestinationView>,
    pub sentence: Option<String>,
}

/// "opened here HH:MM", on the terminal's wall clock (`tz`) as the notes read theirs. Pure.
pub(crate) fn opened_words<Tz: TimeZone>(at: DateTime<Utc>, tz: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    format!("opened here {}", at.with_timezone(tz).format("%H:%M"))
}

/// The view of `sitting` (newest first) with each chart's fresh row from `found`. A chart with no
/// row is left out (fixture mode cannot name a chart it did not start with), and so is one this
/// node holds no registration for (`PatientKind::Unknown`): the floor refuses every move to it
/// (db/091 check (b)). Pure.
fn destinations_view<Tz: TimeZone>(
    sitting: &[(Uuid, DateTime<Utc>)],
    found: &[Candidate],
    tz: &Tz,
) -> DestinationsView
where
    Tz::Offset: std::fmt::Display,
{
    let rows: Vec<DestinationView> = sitting
        .iter()
        .filter_map(|(chart, at)| {
            let c = found
                .iter()
                .find(|c| c.patient_id == *chart && c.kind != PatientKind::Unknown)?;
            Some(DestinationView {
                row: candidate_view(c),
                opened: opened_words(*at, tz),
            })
        })
        .collect();
    let sentence = rows.is_empty().then(|| NO_DESTINATION.to_string());
    DestinationsView { rows, sentence }
}

/// Each chart in `charts` as a search would show it now. Fixture mode looks them up in the
/// fixture population; a live window reads them from the node.
async fn read_rows(state: &AppState, charts: &[Uuid]) -> Result<Vec<Candidate>, ErrorView> {
    let Some(db) = state.db.as_ref() else {
        // shortcut: in a `--mock` window a chart opened by registering it is not in the fixture
        // population, so it is not listed; read the mock funnel backend once it can be read.
        let population = cairn_gui_data::mock::fixtures::starting_population();
        return Ok(population
            .into_iter()
            .filter(|p| charts.contains(&p.uuid))
            .map(|p| Candidate {
                kind: p.kind,
                patient_id: p.uuid,
                display_name: p.display_name,
                age: None,
                trust: p.trust,
                last_activity: None,
                locale: None,
                photo_ref: None,
            })
            .collect());
    };
    let today = Utc::now()
        .with_timezone(&chrono::Local)
        .date_naive()
        .to_string();
    let db = db.lock().await?;
    cairn_node::patient::candidate_read::candidates_by_id(&*db, charts, &today)
        .await
        .map_err(|e| chart_read_failed(db.explain(e)))
}

/// The move's destinations for the record on screen (`patient_id`).
///
/// Flow: the chart must be the one on screen; its record's charts (`chart_set_of`, live) are
/// dropped from the sitting; the rest are read afresh, admitted to `shown`, and drawn.
pub async fn move_destinations_impl(
    state: &AppState,
    patient_id: &str,
) -> Result<DestinationsView, ErrorView> {
    let open = state.displayed_patient(patient_id).await.map_err(refused)?;
    let own = chart_set_of(state, open).await?;
    let sitting: Vec<(Uuid, DateTime<Utc>)> = {
        let here = state.whos_here.lock().await;
        let others = here.sitting().iter().filter(|(c, _)| !own.contains(c));
        others.copied().collect()
    };
    let charts: Vec<Uuid> = sitting.iter().map(|(c, _)| *c).collect();
    let found = read_rows(state, &charts).await?;
    state
        .shown
        .lock()
        .await
        .extend(found.iter().map(|c| (c.patient_id, c.clone())));
    Ok(destinations_view(&sitting, &found, &chrono::Local))
}

/// The move's destinations, for the webview (`move_sheet_to.js`): forwards to
/// [`move_destinations_impl`].
#[tauri::command]
pub async fn move_destinations(
    state: tauri::State<'_, AppState>,
    patient_id: String,
) -> Result<DestinationsView, ErrorView> {
    move_destinations_impl(&state, &patient_id).await
}

#[cfg(test)]
#[path = "destinations_tests.rs"]
mod tests;
