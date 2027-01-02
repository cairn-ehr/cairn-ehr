//! An opened row of the countersigner's tray (reattribution slice 5b-1, #1301): what the move
//! names, drawn as that statement's chart pane shows it, and whether it may be countersigned.
//!
//! On paper the records officer reads the misfiled sheet itself before initialling the slip, not
//! a summary of it. Here the "sheet" is the statement the move names (a note with its additions
//! and co-signatures, an allergy line with its de-labels and withdrawals, or a "none known"
//! statement with its withdrawals). Each part is drawn from the event BODIES, through the panes'
//! own reads (`list_patient_notes` → `note_row_view`; the allergy reads → `allergy_pane::pane`),
//! never from a legibility twin: twins are never checked against bodies (#1233), so a peer could
//! forge one.
//!
//! The read is `group_detail.rs`'s, in one snapshot; this file keeps the pure half: which pane
//! rows a move names ([`note_drawing`] / [`allergy_drawing`]) and whether the whole statement was
//! drawn and is still the one the move named ([`drawable`]).
//!
//! Countersign is offered only when the verdict is `Ok`; every other answer is one sentence
//! from `view.rs`.
use super::group_detail::drawn_group;
use super::view::{not_drawn, CHANGED, NOT_READABLE, NOT_SHOWN, NOT_WAITING};
use crate::allergy_pane::AllergyPane;
use crate::funnel::view::{ErrorView, Recorded, Retry};
use crate::notes::parts::note_row_view;
use crate::reattribution::marks_view::mover_words;
use crate::state::AppState;
use cairn_node::note::read::PatientNoteList;
use cairn_node::reattribution_followup::PendingMove;
use cairn_node::reattribution_marks::StatementKind;
use chrono::{NaiveDate, TimeZone};
use serde::Serialize;
use std::collections::HashSet;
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
    /// `NOT_SHOWN`, `IN_EFFECT`, `SAME_ENTRY`, or the floor's reconciled-line sentence,
    /// `cannot_words(Cannot::Reconciled)`); `None` exactly when `can_countersign`.
    pub blocked: Option<String>,
    pub can_countersign: bool,
}

/// May the move be countersigned from what was drawn? **Pure.** Checked in this order, the first
/// failure wins:
/// 1. the statement is a note, an allergy line or a "none known" statement (the kinds judged here;
///    a medication line has its own test, `medication::medication_verdict`);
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
pub(super) struct Drawing {
    pub(super) parts: Vec<DrawnPart>,
    /// The ids whose rows were drawn.
    pub(super) drawn: Vec<Uuid>,
    /// The ids shown through a drawn row.
    pub(super) covered: Vec<Uuid>,
}

/// The note parts the move names, root first, each as the notes pane words it; their
/// co-signatures are shown in their bylines, so they count as covered. **Pure.**
pub(super) fn note_drawing<Tz: TimeZone>(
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

/// An allergy line's byline, as the pane's "by …": who signed it (with the key's marker), or
/// that this node cannot name them. **Pure.**
fn signed_by(signer: Option<&str>) -> String {
    format!("signed by {}", mover_words(signer))
}

/// The allergy pane's items the move names (lines, "none known" statements, "Entered in error"
/// lines), each as the pane draws it; every event an item's words show (its `shown_ids`, the
/// pane's own list) counts as covered. **Pure.**
pub(super) fn allergy_drawing(view: &AllergyPane, events: &[Uuid]) -> Drawing {
    let mut d = Drawing::default();
    let named = |id: &str| id.parse().ok().filter(|id| events.contains(id));
    let mut draw = |id: Uuid, shown: &[String], part: DrawnPart| {
        d.parts.push(part);
        d.drawn.push(id);
        d.covered.extend(shown.iter().filter_map(|s| named(s)));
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
            draw(id, &l.shown_ids, part);
        }
    }
    // A "none known" line and an "Entered in error" line name when and by whom in their words.
    let worded = view.standing_none.iter().chain(&view.previously_none);
    let worded = worded.map(|n| (&n.event_id, &n.shown_ids, &n.text, &[][..]));
    let struck = view.entered_in_error.iter();
    let struck = struck.map(|e| (&e.event_id, &e.shown_ids, &e.text, &e.earlier[..]));
    for (id, shown, text, earlier) in worded.chain(struck) {
        if let Some(id) = named(id) {
            let part = DrawnPart {
                when: String::new(),
                byline: String::new(),
                text: text.clone(),
                earlier: earlier.to_vec(),
            };
            draw(id, shown, part);
        }
    }
    d
}

/// One waiting move as the group's read draws it (`group_detail::drawn_group`, of that one move):
/// the move, its parts and whether it may be countersigned. `Err` when the read failed, or the
/// move does not wait (NOT_WAITING). `act::countersign_waiting_move_impl` calls it again before
/// signing, so it needs no waiting check of its own.
///
/// A medication line that the group's read would countersign is refused here: this shape carries
/// no named events, and nothing is signed that was not drawn.
pub async fn drawn_detail(
    state: &AppState,
    move_id: Uuid,
) -> Result<(PendingMove, Vec<DrawnPart>, Result<(), &'static str>), ErrorView> {
    let mut drawn = drawn_group(state, &[move_id]).await?;
    let Some(e) = drawn.entries.pop() else {
        return Err(not_waiting());
    };
    // until Task 7 removes this command: the old page cannot show a medication line's named events
    let verdict = match e.verdict {
        Ok(()) if !e.named.is_empty() => Err(not_drawn(StatementKind::MedicationLine)),
        verdict => verdict,
    };
    Ok((e.m, e.parts, verdict))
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
    // until Task 7 removes this command: the old page cannot show a medication line's named events
    // (`drawn_detail` refuses the line, so this answer is blocked too).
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
