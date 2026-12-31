//! An opened row of the countersigner's tray (reattribution slice 5b-1, #1301): what the move
//! names, drawn as that statement's chart pane shows it, and whether it may be countersigned.
//!
//! On paper the records officer reads the misfiled sheet itself before initialling the slip, not
//! a summary of it. Here the "sheet" is the statement the move names (a note with its additions
//! and co-signatures, or an allergy line with its de-labels and withdrawals). Each part is drawn
//! from the event BODIES, through the panes' own reads (`list_patient_notes` → `note_row_view`;
//! the allergy reads → `allergy_pane::pane`), never from a legibility twin: twins are never
//! checked against bodies (#1233), so a peer could forge one.
//!
//! Flow of [`drawn_detail`] (`act::countersign_waiting_move_impl` calls it again before signing):
//! 1. ONE snapshot (`in_snapshot`, ruling R1) reads whether the move still waits (`pending`),
//!    the types of its events, the statement they belong to NOW and which of them this node can
//!    open (db/097's `cairn_reattribution_statement`), and, for a note or an allergy line, the
//!    pane's read of the `from` chart. The parts, the waiting check and the "still the same
//!    statement" answer therefore come from one moment.
//! 2. Pure code keeps the rows the move names ([`note_drawing`] / [`allergy_drawing`]) and asks
//!    [`drawable`] whether the whole statement was drawn and is still the one the move named.
//!
//! Countersign is offered only when [`drawable`] is `Ok`; every other answer is one sentence
//! from `view.rs`.
use super::event_types;
use super::view::{not_drawn, CHANGED, NOT_READABLE, NOT_SHOWN, NOT_WAITING};
use crate::allergy_pane::{pane, read_list_in, AllergyPane};
use crate::funnel::view::{ErrorView, Recorded, Retry};
use crate::notes::parts::note_row_view;
use crate::reattribution::marks_view::mover_words;
use crate::state::AppState;
use crate::write_failure::chart_read_failed;
use cairn_medication_view::ChartSet;
use cairn_node::allergy::read::{AllergyRow, PatientAllergies};
use cairn_node::allergy::thread::resolve;
use cairn_node::medication::snapshot::in_snapshot;
use cairn_node::note::read::{list_patient_notes, PatientNoteList};
use cairn_node::reattribution_followup::{pending, PendingMove};
use cairn_node::reattribution_marks::{statement_kind, StatementKind};
use chrono::{NaiveDate, TimeZone};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use tokio_postgres::GenericClient;
use uuid::Uuid;

/// One part of the statement, as its chart pane draws it. Each field is drawn in an element of
/// its own (the text is a peer's, and may hold anything).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DrawnPart {
    /// A note part: when it applies (`time_words`). An allergy line: "recorded 2026-12-05", as
    /// the pane says it. Empty for a "none known" or "Entered in error" line, whose text says it.
    pub when: String,
    /// A note part: its byline ("signed by … · co-signed by …"). An allergy line: "signed by Dr
    /// Bea", or by "someone not enrolled at this node" (`mover_words`). Empty when `when` is.
    pub byline: String,
    /// The text exactly as the pane shows it.
    pub text: String,
    /// An allergy line's older versions, as the pane words them ("Earlier: …"), newest first;
    /// empty for a note part.
    pub earlier: Vec<String>,
}

/// An opened row: the parts, and either Countersign or why not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MoveDetailView {
    pub move_id: String,
    pub parts: Vec<DrawnPart>,
    /// Why this move cannot be countersigned here (`not_drawn(kind)`, `NOT_READABLE`, `CHANGED`,
    /// `NOT_SHOWN`); `None` exactly when `can_countersign`.
    pub blocked: Option<String>,
    pub can_countersign: bool,
}

/// May the move be countersigned from what was drawn? **Pure.** Checked in this order, the first
/// failure wins:
/// 1. the statement is a note, an allergy line or a "none known" statement (this window draws no other kind yet);
/// 2. every event the move names is held here and readable (else `NOT_READABLE`);
/// 3. the statement those events belong to now is the move's set (order does not matter);
/// 4. every event the move names was drawn, or shown through a drawn row (`covered`: a note
///    part's co-signature; an allergy line's older versions, de-label or withdrawal, as its
///    words name them), else `NOT_SHOWN`.
pub fn drawable(
    kind: StatementKind,
    move_events: &[Uuid],
    statement_now: &[Uuid],
    drawn: &[Uuid],
    covered: &[Uuid],
    all_held_readable: bool,
) -> Result<(), &'static str> {
    use StatementKind::{AllergyLine, AllergyNone, Note};
    if !matches!(kind, Note | AllergyLine | AllergyNone) {
        return Err(not_drawn(kind));
    }
    if !all_held_readable {
        return Err(NOT_READABLE);
    }
    let set = |ids: &[Uuid]| ids.iter().copied().collect::<HashSet<Uuid>>();
    if set(statement_now) != set(move_events) {
        return Err(CHANGED);
    }
    if move_events
        .iter()
        .any(|e| !drawn.contains(e) && !covered.contains(e))
    {
        return Err(NOT_SHOWN);
    }
    Ok(())
}

/// What one pane read shows of the move's events.
#[derive(Debug, Default)]
struct Drawing {
    parts: Vec<DrawnPart>,
    /// The ids whose rows were drawn.
    drawn: Vec<Uuid>,
    /// The ids shown through a drawn row.
    covered: Vec<Uuid>,
}

/// The note parts the move names, root first, each as the notes pane words it; their
/// co-signatures are shown in their bylines, so they count as covered. **Pure.**
fn note_drawing<Tz: TimeZone>(
    list: &PatientNoteList,
    events: &[Uuid],
    tz: &Tz,
    today: NaiveDate,
) -> Drawing
where
    Tz::Offset: std::fmt::Display,
{
    let mut d = Drawing::default();
    // The read is newest first; a note reads as it was written, the root before its additions.
    for n in list
        .notes
        .iter()
        .rev()
        .filter(|n| events.contains(&n.event_id))
    {
        let row = note_row_view(n, tz, today);
        d.parts.push(DrawnPart {
            when: row.when,
            byline: row.byline,
            text: row.text,
            earlier: vec![],
        });
        d.drawn.push(n.event_id);
        d.covered.extend(n.vouches.iter().map(|v| v.event_id));
    }
    d
}

/// What each item the allergy pane draws SHOWS, keyed by the item's own id (a line's head, or
/// the struck event of an "Entered in error" line), from the same fold the pane is built on
/// (`allergy::thread::resolve`). Only what the item's words name is listed: its older versions
/// with the withdrawal or de-label its "Earlier:" line words, its own de-label or withdrawal. An
/// overlay the pane does not count, or an older de-label a newer one replaced, is in no list.
/// **Pure.**
fn allergy_shows(a: &PatientAllergies) -> HashMap<Uuid, Vec<Uuid>> {
    let r = resolve(a);
    // An "Earlier:" line words its version and the withdrawal, else the de-label, naming it.
    let older = |earlier: &[&AllergyRow]| -> Vec<Uuid> {
        earlier
            .iter()
            .flat_map(|e| {
                let overlay = r.withdrawals.get(&e.event_id).map(|w| w.event_id);
                let overlay = overlay.or_else(|| r.de_labels.get(&e.event_id).map(|c| c.event_id));
                std::iter::once(e.event_id).chain(overlay)
            })
            .collect()
    };
    let mut shows = HashMap::new();
    for h in &r.live {
        shows.insert(h.row.event_id, older(&h.earlier));
    }
    for h in &r.historical {
        let mut ids = older(&h.earlier);
        ids.push(h.challenge.event_id);
        shows.insert(h.head.event_id, ids);
    }
    for w in &r.withdrawn {
        let mut ids = older(&w.earlier);
        ids.push(w.by.event_id);
        // A de-labelled line struck in one act says its de-label too.
        ids.extend(r.de_labels.get(&w.row.event_id).map(|c| c.event_id));
        shows.insert(w.row.event_id, ids);
    }
    for w in &r.withdrawn_challenges {
        shows.insert(w.row.event_id, vec![w.by.event_id]);
    }
    for n in &r.withdrawn_none {
        let by = r.withdrawals.get(&n.event_id).map(|w| w.event_id);
        shows.insert(n.event_id, by.into_iter().collect());
    }
    shows
}

/// An allergy line's byline, as the pane's "by …": who signed it (with the key's marker), or
/// that this node cannot name them. **Pure.**
fn signed_by(signer: Option<&str>) -> String {
    format!("signed by {}", mover_words(signer))
}

/// The allergy pane's items the move names (lines, "none known" statements, "Entered in error"
/// lines), each as the pane draws it; what each item's words show ([`allergy_shows`]) counts as
/// covered. **Pure.**
fn allergy_drawing(a: &PatientAllergies, view: &AllergyPane, events: &[Uuid]) -> Drawing {
    let mut d = Drawing::default();
    let shows = allergy_shows(a);
    let named = |id: &str| id.parse().ok().filter(|id| events.contains(id));
    let mut draw = |id: Uuid, part: DrawnPart| {
        d.parts.push(part);
        d.drawn.push(id);
        d.covered.extend(shows.get(&id).into_iter().flatten());
    };
    let lines = [
        &view.drug_allergies,
        &view.other_allergies,
        &view.adverse_effects,
        &view.historical,
    ];
    for l in lines.into_iter().flatten() {
        if let Some(id) = named(&l.event_id) {
            let part = DrawnPart {
                // The pane's own words: "recorded 2026-12-05", then who signed it.
                when: format!("recorded {}", l.recorded),
                byline: signed_by(l.signer.as_deref()),
                text: l.text.clone(),
                earlier: l.earlier.clone(),
            };
            draw(id, part);
        }
    }
    // A "none known" line and an "Entered in error" line name when and by whom in their words.
    let worded = view.standing_none.iter().chain(&view.previously_none);
    let worded = worded.map(|n| (&n.event_id, &n.text, &[][..]));
    let struck = view.entered_in_error.iter();
    let struck = struck.map(|e| (&e.event_id, &e.text, &e.earlier[..]));
    for (id, text, earlier) in worded.chain(struck) {
        if let Some(id) = named(id) {
            let part = DrawnPart {
                when: String::new(),
                byline: String::new(),
                text: text.clone(),
                earlier: earlier.to_vec(),
            };
            draw(id, part);
        }
    }
    d
}

/// The pane read a move's kind calls for, made in the detail's snapshot.
enum PaneRead {
    Notes(PatientNoteList),
    /// `allergy_pane::read_list_in`: the chart set, the rows, the groups' review status.
    Allergies(ChartSet, PatientAllergies, HashMap<Uuid, String>),
    /// A kind this window does not draw: nothing more is read.
    Nothing,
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

/// What the detail's snapshot read: the move as still waiting, its kind, its statement now, which
/// of its events can be opened, and the pane read its kind calls for.
struct SnapshotRead {
    m: PendingMove,
    kind: StatementKind,
    statement: Vec<Uuid>,
    openable: HashSet<Uuid>,
    read: PaneRead,
}

/// The waiting move `move_id`, its parts and whether it may be countersigned, all read in ONE
/// snapshot (module doc), the waiting check included: a move declined meanwhile is never drawn
/// with the Countersign slot. `Err` when the read failed, or the move does not wait (NOT_WAITING).
/// `act::countersign_waiting_move_impl` calls it again before signing, so it needs no waiting
/// check of its own.
pub async fn drawn_detail(
    state: &AppState,
    move_id: Uuid,
) -> Result<(PendingMove, Vec<DrawnPart>, Result<(), &'static str>), ErrorView> {
    let Some(db) = state.db.as_ref() else {
        return Err(not_waiting());
    };
    let mut db = db.lock().await?;
    let snap = in_snapshot(&mut db, async |tx| {
        let Some(m) = pending(tx, None)
            .await?
            .into_iter()
            .find(|m| m.move_id == move_id)
        else {
            return Ok(None);
        };
        let types = event_types(tx, &m.events).await?;
        let types: Vec<String> = m
            .events
            .iter()
            .filter_map(|e| types.get(e).cloned())
            .collect();
        let kind = statement_kind(&types);
        let statement = statement_now(tx, &m).await?;
        let openable = openable(tx, &m.events).await?;
        // The `from` chart's pane read, as its pane reads it: a waiting move has moved nothing.
        // (A move in effect uncounted is listed here as waiting and HAS moved its statement: the
        // detail then says the statement has changed, and only Decline is offered. ADR-0125.)
        let read = match kind {
            StatementKind::Note => PaneRead::Notes(list_patient_notes(tx, m.from).await?),
            // The pane's own read (`allergy_pane::read_list_in`), in this snapshot.
            StatementKind::AllergyLine | StatementKind::AllergyNone => {
                let (set, a, groups) = read_list_in(tx, m.from).await?;
                PaneRead::Allergies(set, a, groups)
            }
            _ => PaneRead::Nothing,
        };
        Ok(Some(SnapshotRead {
            m,
            kind,
            statement,
            openable,
            read,
        }))
    })
    .await
    .map_err(|e| chart_read_failed(db.explain(e)))?;
    drop(db);
    let Some(snap) = snap else {
        return Err(not_waiting());
    };
    let m = snap.m;
    let d = match snap.read {
        PaneRead::Notes(list) => {
            let today = chrono::Local::now().date_naive();
            note_drawing(&list, &m.events, &chrono::Local, today)
        }
        PaneRead::Allergies(set, a, groups) => {
            allergy_drawing(&a, &pane(&a, &set, &groups), &m.events)
        }
        PaneRead::Nothing => Drawing::default(),
    };
    let readable = m.events.iter().all(|e| snap.openable.contains(e));
    let verdict = drawable(
        snap.kind,
        &m.events,
        &snap.statement,
        &d.drawn,
        &d.covered,
        readable,
    );
    Ok((m, d.parts, verdict))
}

/// The move is not in the node's waiting list (or this is `--mock`, where nothing waits): the
/// window reads the list again, and nothing was recorded.
pub(super) fn not_waiting() -> ErrorView {
    ErrorView {
        text: NOT_WAITING.into(),
        retry: Retry::AfterReread(Recorded::No),
    }
}

/// An opened row: the move must still wait, then it is drawn. A move id that is not waiting
/// (countersigned, declined or withdrawn meanwhile, or no move at all) is [`NOT_WAITING`].
pub async fn countersign_move_detail_impl(
    state: &AppState,
    move_id: &str,
) -> Result<MoveDetailView, ErrorView> {
    let Ok(id) = move_id.parse::<Uuid>() else {
        return Err(not_waiting());
    };
    // Asked of the node, not remembered: the tray is node-wide, so this is the list it showed.
    let (m, parts, verdict) = drawn_detail(state, id).await?;
    Ok(MoveDetailView {
        move_id: m.move_id.to_string(),
        parts,
        blocked: verdict.err().map(Into::into),
        can_countersign: verdict.is_ok(),
    })
}

/// Tauri forwarder for [`countersign_move_detail_impl`].
#[tauri::command]
pub async fn countersign_move_detail(
    state: tauri::State<'_, AppState>,
    move_id: String,
) -> Result<MoveDetailView, ErrorView> {
    countersign_move_detail_impl(&state, &move_id).await
}

#[cfg(test)]
#[path = "detail_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "detail_db_tests.rs"]
pub(crate) mod db_tests;
