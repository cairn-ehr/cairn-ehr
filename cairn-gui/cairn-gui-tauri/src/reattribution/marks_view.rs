//! The marks a move leaves on a chart, worded for the notes pane (reattribution slice 5a, #1219).
//!
//! On paper a sheet moved out of a folder leaves a slip ("removed to another chart", date,
//! initials), and the sheet arrives in the right folder with the same note on it. Here a move is
//! one signed event, and `cairn_node::reattribution_marks::marks` works out what it left on the
//! charts the pane shows. This module only turns each mark into the window's words:
//!
//! - `Arrived` and `WaitingHere` name the events they are about, so each sits on the compound
//!   note holding ANY of them ([`compound_marks`]): "Moved here from another patient's chart…",
//!   or "Waiting for a second signature…" with the Withdraw it allows.
//! - `Left` (the slip) and `WaitingToArrive` name no event (the node never hands one over), so
//!   they sit beside the notes, as the discarded-draft markers do ([`move_marks_view`]).
//!
//! Two rules from the slice's design hold in every view here:
//! - **Chart A never names chart B, and B never A.** No view carries a chart id or an event id of
//!   the moved statement. A slip and a waiting line carry the move's own id (`move_id`), which a
//!   Withdraw needs and which names no chart.
//! - **A peer's text is never joined into a window sentence.** The mover's `reason` is its own
//!   field, which the webview draws in an element of its own after a label it wrote. The mover's
//!   NAME is joined in: it is a staff member's name the node read from its own vault
//!   (`cairn_note_signer_name`), as a note's byline is.
//!
//! Pure functions, so every sentence is pinned without a database (`marks_view_tests.rs`).
use super::exception_view::ExceptionLineView;
use cairn_node::note::view::instant;
use cairn_node::reattribution_marks::{statement_kind, Mark, MarkKind};
use chrono::{NaiveDate, TimeZone};
use uuid::Uuid;

/// A note that arrived from another patient's chart: the sentence, and the mover's reason.
#[derive(Debug, serde::Serialize)]
pub struct MovedHereView {
    pub words: String,
    /// The mover's reason as signed; drawn as text in an element of its own.
    pub reason: String,
}

/// A note whose move to another chart waits for a second signature: nothing has moved yet.
#[derive(Debug, serde::Serialize)]
pub struct WaitingView {
    pub words: String,
    pub reason: String,
    /// The waiting move, which "Withdraw the move" names.
    pub move_id: String,
}

/// The slip a moved statement left on this chart.
#[derive(Debug, serde::Serialize)]
pub struct SlipView {
    pub words: String,
    pub reason: String,
    pub move_id: String,
}

/// The marks that sit beside the notes rather than on one: the slips, one line for each
/// statement waiting to be moved here, and the exception marks no shown note holds (slice 5b-2,
/// `exception_view::exception_lines`). `Default` is "no marks" (fixture mode reads none).
#[derive(Debug, Default, serde::Serialize)]
pub struct MoveMarksView {
    pub slips: Vec<SlipView>,
    pub arriving: Vec<String>,
    pub exceptions: Vec<ExceptionLineView>,
}

/// What a compound note's own marks say: arrived from another chart, and/or a move waiting.
pub(crate) struct CompoundMarks {
    pub(crate) moved_here: Option<MovedHereView>,
    pub(crate) move_waiting: Option<WaitingView>,
}

/// The mover, as a sentence names them: their name, or that this node cannot name them (a key
/// enrolled elsewhere, or one no vault member here holds). Pure.
pub(crate) fn mover_words(name: Option<&str>) -> String {
    name.unwrap_or("someone not enrolled at this node")
        .to_string()
}

/// "{who}, {when}": the tail every mark's sentence ends with, `when` in the notes' own words.
fn by_when<Tz: TimeZone>(m: &Mark, tz: &Tz, today: NaiveDate) -> String
where
    Tz::Offset: std::fmt::Display,
{
    format!(
        "{}, {}",
        mover_words(m.mover_name.as_deref()),
        instant(m.recorded_at, tz, today)
    )
}

/// What follows "…chart by " in an arrived mark or a slip: "A, WHEN." for a move that needed no
/// second signature, and for one countersigned (slice 5b-2, #1295) "A, filed WHEN; countersigned
/// by B. {since} since WHEN₂." — WHEN₂ being `in_effect_at`, when this node recorded the later of
/// the move and its countersign: the time it can vouch for, never when anyone signed. `since` is
/// "On this chart" or "Gone from this chart". Pure.
fn moved_by<Tz: TimeZone>(m: &Mark, since: &str, tz: &Tz, today: NaiveDate) -> String
where
    Tz::Offset: std::fmt::Display,
{
    match &m.countersigned {
        None => format!("{}.", by_when(m, tz, today)),
        Some(c) => format!(
            "{}, filed {}; countersigned by {}. {since} since {}.",
            mover_words(m.mover_name.as_deref()),
            instant(m.recorded_at, tz, today),
            mover_words(c.name.as_deref()),
            instant(c.in_effect_at, tz, today)
        ),
    }
}

/// The latest mark of `kind` naming any of `parts`. More than one can name a compound (a note
/// moved here, away and back); the newest is the one that says where it stands now.
fn mark_on<'a>(marks: &'a [Mark], kind: MarkKind, parts: &[Uuid]) -> Option<&'a Mark> {
    marks
        .iter()
        .filter(|m| m.kind == kind && m.events.iter().any(|e| parts.contains(e)))
        .max_by_key(|m| m.recorded_at)
}

/// The marks of the compound note whose parts are `parts` (any part's id places a mark on it,
/// root or addendum), dated against `today` in zone `tz`. Pure.
pub(crate) fn compound_marks<Tz: TimeZone>(
    parts: &[Uuid],
    marks: &[Mark],
    tz: &Tz,
    today: NaiveDate,
) -> CompoundMarks
where
    Tz::Offset: std::fmt::Display,
{
    let moved_here = mark_on(marks, MarkKind::Arrived, parts).map(|m| MovedHereView {
        words: format!(
            "Moved here from another patient's chart by {}",
            moved_by(m, "On this chart", tz, today)
        ),
        reason: m.reason.clone(),
    });
    let move_waiting = mark_on(marks, MarkKind::WaitingHere, parts).map(|m| WaitingView {
        words: format!(
            "Waiting for a second signature before it moves to another patient's chart. \
             Filed by {}.",
            by_when(m, tz, today)
        ),
        reason: m.reason.clone(),
        move_id: m.move_id.to_string(),
    });
    CompoundMarks {
        moved_here,
        move_waiting,
    }
}

/// The slips and the "waiting to be moved here" lines of `marks`, in the order read. Pure.
pub(crate) fn move_marks_view<Tz: TimeZone>(
    marks: &[Mark],
    tz: &Tz,
    today: NaiveDate,
) -> MoveMarksView
where
    Tz::Offset: std::fmt::Display,
{
    let of = |kind: MarkKind| marks.iter().filter(move |m| m.kind == kind);
    MoveMarksView {
        slips: of(MarkKind::Left)
            .map(|m| SlipView {
                words: format!(
                    "{} was moved to another patient's chart by {}",
                    statement_kind(&m.event_types).words(),
                    moved_by(m, "Gone from this chart", tz, today)
                ),
                reason: m.reason.clone(),
                move_id: m.move_id.to_string(),
            })
            .collect(),
        arriving: of(MarkKind::WaitingToArrive)
            .map(|m| {
                format!(
                    "{} is waiting to be moved here from another patient's chart. Filed by {}.",
                    statement_kind(&m.event_types).words(),
                    by_when(m, tz, today)
                )
            })
            .collect(),
        // The pane fills these: placing one needs the notes shown (`notes::parts::note_pane`).
        exceptions: vec![],
    }
}

/// Mark `m` as the record status's panel says it (slice 5c-1): one sentence for every kind, led by
/// what kind of statement it is about, dated against `today` in zone `tz`. "recorded here" because
/// this node vouches only for when an event reached it. Never holds `m.reason`. Pure.
pub(crate) fn mark_words<Tz: TimeZone>(m: &Mark, tz: &Tz, today: NaiveDate) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let kind = statement_kind(&m.event_types).words();
    let by = format!(
        "{}, recorded here {}",
        mover_words(m.mover_name.as_deref()),
        instant(m.recorded_at, tz, today)
    );
    let moved = |which_way: &str| {
        let moved = format!("{kind} was moved {which_way} another patient's chart by {by}");
        match &m.countersigned {
            None => format!("{moved}."),
            Some(c) => format!(
                "{moved}; countersigned by {}. Both signatures were recorded here by {}.",
                mover_words(c.name.as_deref()),
                instant(c.in_effect_at, tz, today)
            ),
        }
    };
    match m.kind {
        MarkKind::Arrived => moved("here from"),
        MarkKind::Left => moved("to"),
        MarkKind::WaitingHere => format!(
            "{kind} is waiting for a second signature before it moves to another patient's \
             chart. Filed by {by}."
        ),
        MarkKind::WaitingToArrive => format!(
            "{kind} is waiting to be moved here from another patient's chart. Filed by {by}."
        ),
    }
}

#[cfg(test)]
#[path = "marks_view_tests.rs"]
pub(crate) mod tests;
