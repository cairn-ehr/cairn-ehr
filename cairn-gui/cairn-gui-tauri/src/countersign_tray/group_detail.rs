//! A group of the countersigner's tray, opened (reattribution slice 5c-3, #1302): every entry
//! drawn, and for each whether it may be countersigned.
//!
//! On paper the records officer has the whole bundle of misfiled sheets and the refiling slip in
//! front of them at one moment. So [`drawn_group`] reads everything in ONE snapshot (`in_snapshot`):
//! the waiting list, the group's reasons for care, which moves are already in effect, and for each
//! entry the statement its events belong to NOW and the pane or list rows it is drawn from. A
//! move declined, or a statement grown, between two reads would otherwise be drawn as what it no
//! longer is. The parts of a note and of an allergy line are drawn by `detail.rs`, a medication
//! line by `medication.rs`.
//!
//! An entry's verdict, the first that holds: already in effect (drawn as that sentence alone);
//! another waiting move names one of its events; then the drawing's own test
//! (`medication_verdict`, or `detail::drawable`).
//!
//! [`shown`] is the fingerprint of what one entry's words were. The page sends it back with a
//! press, which reads again and refuses an entry whose words differ.
use super::decline::in_effect;
use super::detail::{allergy_drawing, drawable, not_waiting, note_drawing, Drawing, DrawnPart};
use super::event_types;
use super::group::{same_group, shares_an_entry};
use super::medication::{medication_drawing, medication_verdict, NAMED_LEAD};
use super::outcome::ONE_NOT_WAITING;
use super::view::{dose_words, GROUP_UNREAD, IN_EFFECT, NOT_ONE_GROUP, SAME_ENTRY};
use crate::allergy_pane::{pane, read_list_in, AllergyPane};
use crate::funnel::view::ErrorView;
use crate::link::judgement_view::stale;
use crate::reattribution::move_entries::read_failed;
use crate::state::AppState;
use anyhow::Context;
use cairn_gui_tab_medications::view::MedListRowView;
use cairn_medication_view::ChartSet;
use cairn_node::db_diagnosis::LocalDbFault;
use cairn_node::medication::read::list_patient_medications;
use cairn_node::medication::snapshot::in_snapshot;
use cairn_node::note::read::{list_patient_notes, PatientNoteList};
use cairn_node::reattribution_followup::{pending, PendingMove};
use cairn_node::reattribution_marks::{statement_kind, StatementKind};
use cairn_node::reattribution_sheet::{sheet, Statement};
use serde::Serialize;
use std::collections::HashSet;
use tokio_postgres::{GenericClient, Transaction};
use uuid::Uuid;

/// An opened group, as the page draws it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GroupDetailView {
    /// Why the group needs particular care, in the floor's words; empty for most.
    pub care: Vec<String>,
    pub entries: Vec<EntryDetailView>,
    /// [`ONE_NOT_WAITING`] when fewer moves still wait than were asked for ([`gone_words`]): the
    /// page says it before reading the tray again.
    pub gone: Option<&'static str>,
}

/// One entry of an opened group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EntryDetailView {
    pub move_id: String,
    pub parts: Vec<DrawnPart>,
    /// [`NAMED_LEAD`], exactly when `named` has lines.
    pub named_lead: Option<&'static str>,
    /// A medication line's events, named and not shown in full.
    pub named: Vec<String>,
    /// Why this entry cannot be countersigned here; `None` exactly when `can_countersign`.
    pub blocked: Option<String>,
    pub can_countersign: bool,
    /// [`shown`], to be sent back with a press.
    pub shown: String,
}

/// One entry as read and judged.
#[derive(Debug)]
pub(super) struct EntryDrawn {
    pub m: PendingMove,
    pub kind: StatementKind,
    pub parts: Vec<DrawnPart>,
    pub named: Vec<String>,
    pub verdict: Result<(), &'static str>,
    #[cfg_attr(not(test), allow(dead_code))] // the verdict says it; tests read it
    pub in_effect: bool,
}

/// The asked moves that still wait, in the order asked, and their reasons for care.
#[derive(Debug)]
pub(super) struct GroupDrawn {
    pub care: Vec<String>,
    pub entries: Vec<EntryDrawn>,
}

/// The first reason that holds against a countersignature, else the drawing's own answer. **Pure.**
fn first_verdict(
    in_effect: bool,
    shares_an_entry: bool,
    drawing: Result<(), &'static str>,
) -> Result<(), &'static str> {
    if in_effect {
        Err(IN_EFFECT)
    } else if shares_an_entry {
        Err(SAME_ENTRY)
    } else {
        drawing
    }
}

/// What one entry's words were: its parts, its named lines, the mover's dose statement and the
/// sentence that blocks it. **Pure.** Two reads that would draw the same entry give the same text.
pub(super) fn shown(e: &EntryDrawn) -> String {
    let dose = dose_words(e.m.dose_received_by.as_deref());
    serde_json::to_string(&(&e.parts, &e.named, dose, e.verdict.err()))
        .expect("strings and lists of strings always serialise")
}

/// The entry as the page is sent it. **Pure.**
fn entry_view(e: &EntryDrawn) -> EntryDetailView {
    EntryDetailView {
        move_id: e.m.move_id.to_string(),
        parts: e.parts.clone(),
        named_lead: (!e.named.is_empty()).then_some(NAMED_LEAD),
        named: e.named.clone(),
        blocked: e.verdict.err().map(Into::into),
        can_countersign: e.verdict.is_ok(),
        shown: shown(e),
    }
}

/// The statement the move's first event belongs to NOW, if it still reads under the move's
/// `from` chart; empty when it is not held, or reads under another chart (db/097).
async fn statement_now(
    tx: &(impl GenericClient + Sync),
    m: &PendingMove,
) -> anyhow::Result<Vec<Uuid>> {
    let Some(first) = m.events.first() else {
        return Ok(vec![]);
    };
    let row = tx
        .query_opt(
            "SELECT chart::text, array(SELECT x::text FROM unnest(events) x) \
               FROM cairn_reattribution_statement($1::text::uuid)",
            &[&first.to_string()],
        )
        .await?;
    let Some(row) = row else { return Ok(vec![]) };
    if row.get::<_, Option<String>>(0) != Some(m.from.to_string()) {
        return Ok(vec![]);
    }
    row.get::<_, Vec<String>>(1)
        .iter()
        .map(|s| Ok(s.parse()?))
        .collect()
}

/// The move's events this node holds AND can open, wherever they read now: each one its own
/// statement contains (db/097 returns no row for an event not held; db/095 gives '{}' for one it
/// cannot read). Asked per
/// event, never of `from`'s pane, so an event moved to another chart is still readable (and the
/// statement test then says CHANGED).
async fn openable(
    tx: &(impl GenericClient + Sync),
    events: &[Uuid],
) -> anyhow::Result<HashSet<Uuid>> {
    let events: Vec<String> = events.iter().map(Uuid::to_string).collect();
    tx.query(
        "SELECT u::text FROM unnest($1::text[]::uuid[]) u \
          WHERE u = ANY(COALESCE((SELECT events FROM cairn_reattribution_statement(u)), '{}'))",
        &[&events],
    )
    .await?
    .iter()
    .map(|r| Ok(r.get::<_, String>(0).parse()?))
    .collect()
}

/// What the snapshot read of one entry.
struct EntryRead {
    m: PendingMove,
    kind: StatementKind,
    statement: Vec<Uuid>,
    openable: HashSet<Uuid>,
    in_effect: bool,
    shared: bool,
    /// A medication line's statement as the move sheet reads it (`named`).
    line: Option<Statement>,
}

/// What the snapshot read of the group. The three pane reads are of the group's one `from` chart,
/// each made only when an entry needs it.
struct GroupRead {
    care: Vec<String>,
    entries: Vec<EntryRead>,
    notes: Option<PatientNoteList>,
    allergies: Option<AllergyPane>,
    medications: Vec<MedListRowView>,
}

/// Why the snapshot's reads gave no group: an answer, not a failure of the read.
enum NoGroup {
    NoneWaits,
    TwoGroups,
}

/// Every read of the group, on the one snapshot `tx`.
async fn read_group(
    tx: &Transaction<'_>,
    node_origin: &str,
    moves: &[Uuid],
) -> anyhow::Result<Result<GroupRead, NoGroup>> {
    // The whole waiting list: whether another move names an entry is a question of all of them.
    let all = pending(tx, None).await?;
    // An id asked twice is one entry: `shares_an_entry` would not see the copy.
    let mut seen = HashSet::new();
    let asked: Vec<&PendingMove> = moves
        .iter()
        .filter(|id| seen.insert(**id))
        .filter_map(|id| all.iter().find(|m| m.move_id == *id))
        .collect();
    let Some(&first) = asked.first() else {
        return Ok(Err(NoGroup::NoneWaits));
    };
    if !same_group(&asked) {
        return Ok(Err(NoGroup::TwoGroups));
    }
    let (from, to) = (first.from, first.to);
    // The node ranks by the charts and the basis, which a group shares.
    let care = if first.tier3 {
        tx.query_one(
            "SELECT cairn_reattribution_tier3_reasons($1::text::uuid, $2::text::uuid, $3)",
            &[&from.to_string(), &to.to_string(), &first.basis],
        )
        .await?
        .get(0)
    } else {
        vec![]
    };
    let uncounted = in_effect(tx, to).await?;
    let mut entries = vec![];
    for &m in &asked {
        let types = event_types(tx, &m.events).await?;
        let types: Vec<String> = m
            .events
            .iter()
            .filter_map(|e| types.get(e).cloned())
            .collect();
        entries.push(EntryRead {
            kind: statement_kind(&types),
            statement: statement_now(tx, m).await?,
            openable: openable(tx, &m.events).await?,
            in_effect: uncounted.contains_key(&m.move_id),
            shared: shares_an_entry(m, &all),
            line: None,
            m: m.clone(),
        });
    }
    // An entry in effect is drawn as that sentence alone, so nothing is read for it: a read that
    // failed must not hide the sentence.
    let any = |kinds: &[StatementKind]| {
        let mut drawn = entries.iter().filter(|e| !e.in_effect);
        drawn.any(|e| kinds.contains(&e.kind))
    };
    let has_notes = any(&[StatementKind::Note]);
    let has_allergies = any(&[StatementKind::AllergyLine, StatementKind::AllergyNone]);
    let has_medications = any(&[StatementKind::MedicationLine]);
    // Each pane's own read of `from`: a waiting move has moved nothing.
    let notes = match has_notes {
        true => Some(list_patient_notes(tx, from).await?),
        false => None,
    };
    let allergies = match has_allergies {
        true => {
            let (set, a, groups) = read_list_in(tx, from).await?;
            Some(pane(&a, &set, &groups))
        }
        false => None,
    };
    let mut medications = vec![];
    if has_medications {
        let list = list_patient_medications(tx, from).await?;
        medications = cairn_gui_tab_medications::build_view(&list).rows;
        // LAST in the snapshot, and under its own limit: db/099's question grows with the node's
        // moves. A limit below the watchdog's 15 s means that a slow read that alone is refused in
        // words and the connection kept (`reattribution/sheet.rs`). The limit is per statement and
        // there is one per medication entry, so several slow ones, or one after slow earlier
        // reads, can still pass 15 s: the connection is then cut, and nothing is drawn.
        tx.batch_execute("SET LOCAL statement_timeout = '8s'")
            .await
            .map_err(|e| LocalDbFault::new("limiting the read of what can move", e))?;
        let charts = ChartSet::new([from]).context("a set of one chart")?;
        for e in &mut entries {
            if e.kind == StatementKind::MedicationLine && !e.in_effect {
                // No staff id: with one, that person's own part is left out of `others`, and
                // their events would be named as nobody's.
                let answer = sheet(tx, &charts, None, node_origin, e.m.events.first().copied());
                e.line = answer.await?.statements.into_iter().find(|s| s.named);
            }
        }
    }
    Ok(Ok(GroupRead {
        care,
        entries,
        notes,
        allergies,
        medications,
    }))
}

/// One entry's words and verdict from the group's reads. **Pure** but for the zone and today.
fn draw(
    e: EntryRead,
    notes: Option<&PatientNoteList>,
    allergies: Option<&AllergyPane>,
    medications: &[MedListRowView],
) -> EntryDrawn {
    let (mut parts, mut named) = (vec![], vec![]);
    let mut verdict = Ok(());
    // A move in effect is drawn as that sentence alone: its events no longer read on `from`.
    if !e.in_effect {
        let today = chrono::Local::now().date_naive();
        let readable = e.m.events.iter().all(|id| e.openable.contains(id));
        if e.kind == StatementKind::MedicationLine {
            if let Some(line) = &e.line {
                (parts, named) = medication_drawing(line, medications, &chrono::Local, today);
            }
            let line = e.line.as_ref();
            verdict = medication_verdict(&e.m.events, &e.statement, line, medications, readable);
        } else {
            let d = match (e.kind, notes, allergies) {
                (StatementKind::Note, Some(list), _) => {
                    note_drawing(list, &e.m.events, &chrono::Local, today)
                }
                (StatementKind::AllergyLine | StatementKind::AllergyNone, _, Some(view)) => {
                    allergy_drawing(view, &e.m.events)
                }
                // A kind this window does not draw: `drawable` says so.
                _ => Drawing::default(),
            };
            verdict = drawable(
                e.kind,
                &e.m.events,
                &e.statement,
                &d.drawn,
                &d.covered,
                readable,
            );
            parts = d.parts;
        }
    }
    EntryDrawn {
        verdict: first_verdict(e.in_effect, e.shared, verdict),
        m: e.m,
        kind: e.kind,
        parts,
        named,
        in_effect: e.in_effect,
    }
}

/// The asked moves that still wait, each drawn and judged, all read in ONE snapshot (module doc).
/// `Err` when the read failed, none of them waits (NOT_WAITING), or they are not one group.
pub(super) async fn drawn_group(state: &AppState, moves: &[Uuid]) -> Result<GroupDrawn, ErrorView> {
    let Some(db) = state.db.as_ref() else {
        return Err(not_waiting());
    };
    let mut db = db.lock().await?;
    let read = in_snapshot(&mut db, async |tx| {
        read_group(tx, &state.node_origin, moves).await
    })
    .await
    .map_err(|e| read_failed(&format!("{GROUP_UNREAD} "), db.explain(e)))?;
    drop(db);
    let read = read.map_err(|none| match none {
        NoGroup::NoneWaits => not_waiting(),
        NoGroup::TwoGroups => stale(NOT_ONE_GROUP),
    })?;
    let (notes, allergies) = (read.notes.as_ref(), read.allergies.as_ref());
    let entries = read.entries.into_iter();
    Ok(GroupDrawn {
        care: read.care,
        entries: entries
            .map(|e| draw(e, notes, allergies, &read.medications))
            .collect(),
    })
}

/// What to say when `drawn` of the moves `asked` for still wait; an id asked twice is one move.
/// **Pure.**
fn gone_words(asked: &[String], drawn: usize) -> Option<&'static str> {
    (drawn < asked.iter().collect::<HashSet<_>>().len()).then_some(ONE_NOT_WAITING)
}

/// A group opened: the moves the page names that still wait. An id that is no id is no waiting
/// move.
pub async fn countersign_group_detail_impl(
    state: &AppState,
    move_ids: &[String],
) -> Result<GroupDetailView, ErrorView> {
    let ids: Vec<Uuid> = move_ids.iter().filter_map(|id| id.parse().ok()).collect();
    let drawn = drawn_group(state, &ids).await?;
    Ok(GroupDetailView {
        gone: gone_words(move_ids, drawn.entries.len()),
        care: drawn.care,
        entries: drawn.entries.iter().map(entry_view).collect(),
    })
}

/// Tauri forwarder for [`countersign_group_detail_impl`]. JS key: `moveIds`.
#[tauri::command]
pub async fn countersign_group_detail(
    state: tauri::State<'_, AppState>,
    move_ids: Vec<String>,
) -> Result<GroupDetailView, ErrorView> {
    countersign_group_detail_impl(&state, &move_ids).await
}

#[cfg(test)]
#[path = "group_detail_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "group_detail_db_tests.rs"]
pub(crate) mod db_tests;
