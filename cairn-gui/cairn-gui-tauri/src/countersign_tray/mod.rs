//! The front door's countersigner's tray (reattribution slice 5b-1, #1301): its count and its
//! list. Every sentence is in `view.rs`; who may countersign is the floor's (db/094), decided when
//! someone does.
//!
//! A move of another clinician's statement waits for a second signature (ADR-0118). Until now it
//! could be countersigned only at the node's command line. The tray lists every waiting move on
//! this node, with both patients identified (name, date of birth, age, sex at birth, kind) so the
//! countersigner can check they are countersigning what they think they are.
//!
//! The reads, all under ONE hold of `state.db` (shaped as the duplicate tray's, `worklist/`):
//! 1. `reattribution_followup::pending(None)`: every waiting move, tier 3 first (the node's order,
//!    kept);
//! 2. the types of the events the moves name (`kind_words`), one statement;
//! 3. the movers' names (`cairn_note_signer_name`), one statement;
//! 4. why each tier-3 move needs particular care (`cairn_reattribution_tier3_reasons`, the
//!    floor's own words), one statement;
//! 5. ONE `candidates_by_id` over both charts of every move: the name and age as the search shows
//!    them (so a synthetic chart is marked as on every list);
//! 6. ONE `chart_facts` over the same charts: the date of birth (with its precision) and sex at
//!    birth from `patient_demographic` — never `patient_chart.dob`/`sex`, which registration never
//!    fills.
//!
//! They are separate statements, not one snapshot: `pending`'s rows and an event's type never
//! change once written, and the names and facts are read as they stand now, as any list's are.
//! Then, with the lock released and only once every row was built, every row's two charts are
//! admitted to `AppState::shown`, so **Open** works through the ordinary `open_chart`.
pub mod act;
pub mod detail;
pub mod view;

use crate::state::AppState;
use crate::worklist::admit;
use crate::worklist::view::TrayCountView;
use cairn_medication_view::ChartSet;
use cairn_node::db_diagnosis::operator_chain;
use cairn_node::patient::candidate_read::candidates_by_id;
use cairn_node::patient::compare::chart_facts;
use cairn_node::reattribution_followup::{pending, PendingMove};
use std::collections::HashMap;
use tokio_postgres::GenericClient;
use uuid::Uuid;
use view::{count_view, list_view, CountersignListView, TrayRead};

/// The tray's `<summary>`: how many moves wait. `--mock` has no moves, so the tray hides (a
/// controller ruling: the fixture walk shows the tray through stubbed payloads instead).
pub async fn countersign_tray_count_impl(state: &AppState) -> TrayCountView {
    let Some(db) = state.db.as_ref() else {
        return count_view(Ok(0));
    };
    let db = match db.lock().await {
        Ok(db) => db,
        Err(lost) => return count_view(Err(lost.to_string())),
    };
    let count = pending(&*db, None)
        .await
        .map(|moves| moves.len())
        .map_err(|e| operator_chain(&db.explain(e)));
    count_view(count)
}

/// The tray's open list: every waiting move, both patients named. A failed read is the list's
/// error line; `--mock` lists nothing.
pub async fn countersign_tray_list_impl(state: &AppState) -> CountersignListView {
    let Some(db) = state.db.as_ref() else {
        return list_view(Ok(TrayRead::default()), &chrono::Local, today());
    };
    let db = match db.lock().await {
        Ok(db) => db,
        Err(lost) => return list_view(Err(lost.to_string()), &chrono::Local, today()),
    };
    let read = read_tray(&db)
        .await
        .map_err(|e| operator_chain(&db.explain(e)));
    drop(db);
    let shown: Vec<_> = read
        .as_ref()
        .map(|r| r.candidates.values().cloned().collect())
        .unwrap_or_default();
    // The window supplies the zone, as the notes pane does (ruling R10).
    let view = list_view(read, &chrono::Local, today());
    // A list that failed shows no row, so no chart of it is put on screen.
    if view.error.is_none() {
        admit(state, shown.iter()).await;
    }
    view
}

/// The terminal's today, which dates the filed times.
fn today() -> chrono::NaiveDate {
    chrono::Local::now().date_naive()
}

/// The reads the module header lists, in that order.
async fn read_tray(db: &tokio_postgres::Client) -> anyhow::Result<TrayRead> {
    let moves = pending(db, None).await?;
    // No moves, no charts (`ChartSet::new` refuses an empty set), and nothing more to read.
    let Some(charts) = ChartSet::new(moves.iter().flat_map(|m| [m.from, m.to])) else {
        return Ok(TrayRead::default());
    };
    let events: Vec<Uuid> = moves.iter().flat_map(|m| m.events.clone()).collect();
    let event_types = event_types(db, &events).await?;
    let keys: Vec<&str> = moves.iter().map(|m| m.mover_key.as_str()).collect();
    // A key this node cannot name gives NULL, and is left out: the row then says so.
    let mover_names = db
        .query(
            "SELECT k, n FROM unnest($1::text[]) k, cairn_note_signer_name(k) n \
              WHERE n IS NOT NULL",
            &[&keys],
        )
        .await?
        .iter()
        .map(|r| (r.get(0), r.get(1)))
        .collect();
    // Tier-3 moves only: a move the node did not rank first has no reasons to show.
    let tier3: Vec<_> = moves.iter().filter(|m| m.tier3).collect();
    let column = |f: fn(&PendingMove) -> String| tier3.iter().map(|m| f(m)).collect::<Vec<_>>();
    let care = db
        .query(
            "SELECT m::text, cairn_reattribution_tier3_reasons(f, t, b) \
               FROM unnest($1::text[]::uuid[], $2::text[]::uuid[], $3::text[]::uuid[], \
                           $4::text[]) AS x(m, f, t, b)",
            &[
                &column(|m| m.move_id.to_string()),
                &column(|m| m.from.to_string()),
                &column(|m| m.to.to_string()),
                &column(|m| m.basis.clone()),
            ],
        )
        .await?
        .iter()
        .map(|r| Ok((r.get::<_, String>(0).parse()?, r.get(1))))
        .collect::<anyhow::Result<_>>()?;
    let today: String = db.query_one("SELECT current_date::text", &[]).await?.get(0);
    let candidates = candidates_by_id(db, charts.members(), &today)
        .await?
        .into_iter()
        .map(|c| (c.patient_id, c))
        .collect();
    let charts = chart_facts(db, &charts)
        .await?
        .into_iter()
        .map(|f| (f.patient_id, f))
        .collect();
    Ok(TrayRead {
        moves,
        event_types,
        mover_names,
        care,
        candidates,
        charts,
    })
}

/// The types of the named `events` this node holds (event id → type), in one statement: what a
/// row's kind is worded from (`statement_kind`), here and in the detail. An event not held has
/// no entry. Types only, never `patient_id`.
pub(crate) async fn event_types(
    db: &(impl GenericClient + Sync),
    events: &[Uuid],
) -> anyhow::Result<HashMap<Uuid, String>> {
    let events: Vec<String> = events.iter().map(Uuid::to_string).collect();
    db.query(
        "SELECT event_id::text, event_type FROM event_log \
          WHERE event_id = ANY($1::text[]::uuid[])",
        &[&events],
    )
    .await?
    .iter()
    .map(|r| Ok((r.get::<_, String>(0).parse()?, r.get(1))))
    .collect()
}

/// Tauri forwarder for [`countersign_tray_count_impl`]; never `Err` — a failure is worded.
#[tauri::command]
pub async fn countersign_tray_count(
    state: tauri::State<'_, AppState>,
) -> Result<TrayCountView, ()> {
    Ok(countersign_tray_count_impl(&state).await)
}

/// Tauri forwarder for [`countersign_tray_list_impl`]; never `Err` — a failure is worded.
#[tauri::command]
pub async fn countersign_tray_list(
    state: tauri::State<'_, AppState>,
) -> Result<CountersignListView, ()> {
    Ok(countersign_tray_list_impl(&state).await)
}

#[cfg(test)]
mod tests;
