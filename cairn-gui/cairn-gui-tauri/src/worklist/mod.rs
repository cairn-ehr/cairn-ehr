//! The front door's possible-duplicate tray (repair path R5b, #680): its two commands. Every
//! sentence is in `view.rs`; every DB rule in `cairn_node::duplicate_review::worklist` (DB-tested
//! there). This module orders the reads, builds each side's person row through
//! `candidate_read::candidates_by_id` — the same display read (`read_display_facts`) and the same
//! rendering (`DisplayFacts::candidate`) the search uses — and admits every shown chart to
//! `AppState::shown` — the worklist IS a list on screen, so the funnel's "only a chart a list
//! showed can be opened" rule holds unchanged. Review is the existing `open_chart`.
//!
//! LOCKING: one hold of `state.db` per command; nothing here calls `read_chart_of` /
//! `chart_set_of` (which take the lock themselves). `state.db` is the connection the funnel's
//! search shares, and the list is re-read on every return to the front door while the tray is
//! open, so its statement count is bounded by the number of SHOWN entries, never the backlog:
//! the node's list read and flags read (one statement each), two record reads per shown entry
//! (at most `2 × MAX_SHOWN`), then ONE candidate read (`read_display_facts`, a fixed handful of
//! statements) for every chart of every shown entry (`charts_of`), split per side afterwards
//! (`entry_of_item`, pure) — never a candidate read per side. The one per-side read is db/054's
//! doubt boolean (`doubted_sides`), asked only of a LINKED side (also at most `2 × MAX_SHOWN`):
//! a side whose links are in doubt never reads "One person" (#723, PR #777 review).
pub mod view;

use crate::duplicates::view::EntryFlags;
use crate::funnel::rows::person_row_view;
use crate::state::AppState;
use cairn_medication_view::ChartSet;
use cairn_node::db_diagnosis::operator_chain;
use cairn_node::duplicate_check::{classify, read_snapshot, CheckState, STALLED_AFTER_SECS};
use cairn_node::duplicate_review::worklist::{worklist, worklist_count, WorklistItem};
use cairn_node::patient::candidate_read::candidates_by_id;
use cairn_patient_search::{Candidate, PersonRow};
use std::collections::HashMap;
use uuid::Uuid;
use view::{
    entry_view, flags_unread_note, tray_count_view, worklist_view, TrayCountView,
    WorklistEntryView, WorklistView, MAX_SHOWN,
};

/// The ONE candidate read's result, by chart id — or why it failed (worded, operator chain).
type Found = Result<HashMap<Uuid, Candidate>, String>;

/// Whether db/054 doubts a link among each LINKED side's charts, keyed by that side's member
/// charts (sorted, as `ChartSet` holds them) — or why it could not be read. A single-chart side
/// has no entry: it holds no link.
type Doubted = HashMap<Vec<Uuid>, Result<bool, String>>;

/// The tray's `<summary>` count and the duplicate check's status line, in one hold of `state.db`.
/// `--mock` (no database) counts the fixture's one entry and says the check never ran, so the
/// tray is visible in a fixture walk. Every failed read is worded by `tray_count_view`.
pub async fn tray_count_impl(state: &AppState) -> TrayCountView {
    let Some(db) = state.db.as_ref() else {
        return tray_count_view(Ok(1), Ok(CheckState::NeverRun { waiting: 0 }));
    };
    let db = match db.lock().await {
        Ok(db) => db,
        Err(lost) => return tray_count_view(Err(lost.to_string()), Err(lost.to_string())),
    };
    // Status BEFORE count (PR #788 review; pinned by duplicates/read_order_tests.rs): the worker,
    // from its own process, never deletes a notice before the proposals it caused are committed.
    // Counted first, a pair can fall between the reads — a count of none, then "nothing waiting".
    let status = read_snapshot(&db)
        .await
        .map(|s| classify(&s, STALLED_AFTER_SECS))
        .map_err(|e| operator_chain(&db.explain(e)));
    let count = worklist_count(&*db)
        .await
        .map_err(|e| operator_chain(&db.explain(e)));
    tray_count_view(count, status)
}

/// The tray's open list: the newest `MAX_SHOWN` entries, each side as the search would show it.
///
/// Flow: under ONE hold of `state.db`, the node's worklist read and ONE `candidates_by_id` for all
/// shown charts; then, with the lock released, each entry is built (`entry_of_item`, pure) and
/// its charts admitted to `AppState::shown` so Review can open them. A failed LIST read is the
/// list's error line; a failed RECORD or candidate read is a side's worded error.
pub async fn worklist_impl(state: &AppState) -> WorklistView {
    let Some(db) = state.db.as_ref() else {
        let (newer, older) = fixture_pair();
        admit(state, newer.iter().chain(older.iter())).await;
        let entry = entry_view(
            EntryFlags::default(),
            "review",
            Ok(PersonRow::new(newer.clone()).map(|r| person_row_view(&r))),
            Ok(PersonRow::new(older.clone()).map(|r| person_row_view(&r))),
            (newer[0].patient_id, older[0].patient_id),
            Some(newer[0].patient_id.to_string()),
        );
        return worklist_view(Ok((vec![entry], 1)));
    };
    let db = match db.lock().await {
        Ok(db) => db,
        Err(lost) => return worklist_view(Err(lost.to_string())),
    };
    // Says a read the window cut off was cut off (#893). Every use is before `drop(db)`: the cut
    // flag is the client's, so after the drop a later hold's cut could set it (`CutWatch`).
    let cut = db.cut_watch();
    let read = async {
        let today: String = db.query_one("SELECT current_date::text", &[]).await?.get(0);
        let list = worklist(&*db, MAX_SHOWN).await?;
        let doubted = doubted_sides(&*db, &list.items, &cut).await;
        let found: Found = candidates_by_id(&*db, &charts_of(&list.items), &today)
            .await
            .map(|cands| cands.into_iter().map(|c| (c.patient_id, c)).collect())
            .map_err(|e| names_read_error(cut.explain(e)));
        Ok::<_, anyhow::Error>((list, found, doubted))
    }
    .await
    .map(|(mut list, found, doubted)| {
        name_cut_in_sides(&mut list.items, cut.cut_off());
        (list, found, doubted)
    })
    .map_err(|e| cut.explain(e));
    drop(db);
    match read {
        Err(e) => worklist_view(Err(operator_chain(&e))),
        Ok((list, found, doubted)) => {
            let mut entries = vec![];
            let mut admitted: Vec<Candidate> = vec![];
            for item in &list.items {
                let (entry, cands) = entry_of_item(item, &found, &doubted);
                entries.push(entry);
                admitted.extend(cands);
            }
            admit(state, admitted.iter()).await;
            worklist_view(Ok((entries, list.total)))
        }
    }
}

/// The ONE candidate read's failure, as every side will show it (#752 point 3): it serves all the
/// shown charts at once, so a bare operator chain on each side would not say what was being read.
/// **Pure.**
fn names_read_error(e: anyhow::Error) -> String {
    operator_chain(&e.context("reading the names of the shown charts"))
}

/// Each side whose record read failed, and each entry whose flags read failed (#757), with the
/// cut named if the window cut the read off (#893). `cairn-node` words those failures as text
/// inside the list, so only its words can say so (`name_cut_in`: a read refused for its own
/// reason keeps them). **Pure.**
fn name_cut_in_sides(items: &mut [WorklistItem], cut: Option<cairn_gui_live::CutOff>) {
    for item in items.iter_mut() {
        let failed = [
            item.entry.flags.as_mut().err(),
            item.newer.as_mut().err(),
            item.older.as_mut().err(),
        ];
        for text in failed.into_iter().flatten() {
            *text = cairn_gui_live::name_cut_in(text, cut);
        }
    }
}

/// Every chart of every READ side of `items`, sorted, once each — the ids of the ONE candidate
/// read. A side whose record could not be read contributes nothing. **Pure.**
fn charts_of(items: &[WorklistItem]) -> Vec<Uuid> {
    let mut ids: Vec<Uuid> = items
        .iter()
        .flat_map(|i| [&i.newer, &i.older])
        .filter_map(|side| side.as_ref().ok())
        .flat_map(|set| set.members().iter().copied())
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// db/054's doubt boolean for every linked read side of `items`, once per distinct record. A
/// failed read is kept per side, worded (operator chain, saying so if `cut` was cut off), so it
/// becomes that side's error — never "not doubted".
async fn doubted_sides<C: tokio_postgres::GenericClient + Sync>(
    client: &C,
    items: &[WorklistItem],
    cut: &cairn_gui_live::CutWatch,
) -> Doubted {
    let mut doubted = Doubted::new();
    let linked = items
        .iter()
        .flat_map(|i| [&i.newer, &i.older])
        .filter_map(|side| side.as_ref().ok())
        .filter(|set| set.is_linked());
    for set in linked {
        if doubted.contains_key(set.members()) {
            continue;
        }
        let read = cairn_node::patient::edges::record_is_doubted(client, set)
            .await
            .map_err(|e| operator_chain(&cut.explain(e)));
        doubted.insert(set.members().to_vec(), read);
    }
    doubted
}

/// One side's candidates, taken from the shared read, and whether its links are in doubt: the
/// record's error if the node could not read it, else the candidate read's error, else the doubt
/// read's error (a linked side whose doubt is unread is an error, never "not doubted"), else
/// every member chart found. **Pure.**
fn side_candidates(
    side: &Result<ChartSet, String>,
    found: &Found,
    doubted: &Doubted,
) -> Result<(Vec<Candidate>, bool), String> {
    let set = side.as_ref().map_err(Clone::clone)?;
    let found = found.as_ref().map_err(Clone::clone)?;
    let in_doubt = if set.is_linked() {
        match doubted.get(set.members()) {
            Some(read) => read.clone()?,
            None => return Err("whether a link among its charts is in doubt was not read".into()),
        }
    } else {
        false
    };
    let cands = set
        .members()
        .iter()
        .filter_map(|id| found.get(id).cloned())
        .collect();
    Ok((cands, in_doubt))
}

/// One entry's view and the charts it puts on screen (to admit). **Pure.** `open_chart` is `Some`
/// only when that chart is among the newer side's candidates — i.e. it will be in
/// `AppState::shown` — so Review is never offered for a chart `open_chart` would refuse.
fn entry_of_item(
    item: &WorklistItem,
    found: &Found,
    doubted: &Doubted,
) -> (WorklistEntryView, Vec<Candidate>) {
    let newer = side_candidates(&item.newer, found, doubted);
    let older = side_candidates(&item.older, found, doubted);
    let open = item.entry.open_chart;
    let open_chart = newer
        .as_ref()
        .is_ok_and(|(c, _)| c.iter().any(|c| c.patient_id == open))
        .then(|| open.to_string());
    let admitted: Vec<Candidate> = [&newer, &older]
        .into_iter()
        .flatten()
        .flat_map(|(c, _)| c)
        .cloned()
        .collect();
    // Unread flags draw neither note; `flags_unread_note` below says they are unknown (#757).
    let read = item.entry.flags.as_ref().copied().unwrap_or_default();
    let flags = EntryFlags {
        vetoed: read.vetoed,
        accepted: item.entry.accepted,
        disputed: read.disputed,
    };
    let row = |(c, in_doubt): (Vec<Candidate>, bool)| {
        PersonRow::new(c).map(|r| person_row_view(&r.with_doubt(in_doubt)))
    };
    let mut view = entry_view(
        flags,
        &item.entry.band,
        newer.map(row),
        older.map(row),
        (item.entry.open_chart, item.entry.older_chart),
        open_chart,
    );
    if let Err(e) = &item.entry.flags {
        view.notes.push(flags_unread_note(e));
    }
    (view, admitted)
}

/// Put the tray's charts on the list of charts `open_chart` will open.
pub(crate) async fn admit<'a>(state: &AppState, cands: impl Iterator<Item = &'a Candidate>) {
    let mut shown = state.shown.lock().await;
    for c in cands {
        shown.insert(c.patient_id, c.clone());
    }
}

/// `--mock`: one entry from the fixture population — FIXTURE_UUID as the newer record (it opens to
/// the fixture chart), the next fixture as the one on file. The mock has no link model (#722).
pub(crate) fn fixture_pair() -> (Vec<Candidate>, Vec<Candidate>) {
    let pop = cairn_gui_data::mock::fixtures::starting_population();
    let cand = |i: usize| Candidate {
        kind: cairn_patient_search::PatientKind::Real,
        patient_id: pop[i].uuid,
        display_name: pop[i].display_name.clone(),
        age: None,
        trust: pop[i].trust,
        last_activity: None,
        locale: None,
        photo_ref: None,
    };
    (vec![cand(0)], vec![cand(1)])
}

/// Tauri forwarder for [`tray_count_impl`]; never `Err` — every failure is a worded line.
#[tauri::command]
pub async fn duplicate_tray_count(state: tauri::State<'_, AppState>) -> Result<TrayCountView, ()> {
    Ok(tray_count_impl(&state).await)
}

/// Tauri forwarder for [`worklist_impl`]; never `Err` — every failure is a worded line.
#[tauri::command]
pub async fn duplicate_worklist(state: tauri::State<'_, AppState>) -> Result<WorklistView, ()> {
    Ok(worklist_impl(&state).await)
}

#[cfg(test)]
mod tests;
