//! The exception marks a move leaves on a chart, worded for the notes pane (reattribution slice
//! 5b-2, #1305; design `docs/superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md`,
//! "Design — 5b-2", sections 3 and 4).
//!
//! `marks_view.rs` words the marks of a move that waits or is in effect. This module words the
//! marks of one the rule does NOT call in effect, yet someone acted on all the same
//! (`cairn_node::reattribution_exception_marks`): a move declined, a move countersigned and then
//! withdrawn, and a move in effect here with no second signature that counts. On paper these are
//! the slip the records officer handed back, and the struck slip left in a folder a sheet visited.
//!
//! Where each mark is drawn (the maintainer's choice 1):
//! - `Declined`, `Returned` and `ArrivedUncounted` name the move's events, so each sits on the
//!   compound note holding ANY of them ([`compound_exceptions`]). One that no shown note draws
//!   (none holds its events, or the note draws a newer mark of its kind for another part)
//!   becomes a line beside the notes, led by what kind of statement it was ([`exception_lines`]).
//! - `TakenBack` and `LeftUncounted` name no event (the node never hands one over), so they are
//!   always lines beside the notes.
//!
//! The same two rules as `marks_view.rs`: no view carries a chart id or an event id of the moved
//! statement, and the mover's `reason` (a peer's free text) is never joined into `words`. Names
//! are joined in, as a byline is, through [`mover_words`].
//!
//! Pure functions, so every sentence is pinned without a database (`exception_view_tests.rs`).
use crate::reattribution::marks_view::mover_words;
use cairn_node::note::view::instant;
use cairn_node::reattribution_exception_marks::{ExceptionKind, ExceptionMark};
use cairn_node::reattribution_marks::statement_kind;
use chrono::{NaiveDate, TimeZone};
use uuid::Uuid;

/// An exception mark on the note it names: the sentence, and the mover's reason.
#[derive(Debug, serde::Serialize)]
pub struct ExceptionOnNoteView {
    pub words: String,
    /// The mover's reason as signed; drawn as text in an element of its own.
    pub reason: String,
}

/// An exception mark beside the notes.
#[derive(Debug, serde::Serialize)]
pub struct ExceptionLineView {
    pub words: String,
    /// The mover's reason; `None` on a taken-back line (it was written about the other chart's
    /// patient).
    pub reason: Option<String>,
    /// The move's id; only a left-uncounted line carries it (as a slip does).
    pub move_id: Option<String>,
}

/// What a compound note's own exception marks say: at most one of each on-note kind.
pub(crate) struct CompoundExceptions {
    pub(crate) move_declined: Option<ExceptionOnNoteView>,
    pub(crate) move_returned: Option<ExceptionOnNoteView>,
    pub(crate) moved_here_uncounted: Option<ExceptionOnNoteView>,
}

/// Where a sentence is drawn: on the note it names, or beside the notes, where it leads with what
/// kind of statement it was about ("An allergy line was not moved …").
#[derive(Clone, Copy)]
enum Place {
    OnNote,
    Beside,
}

/// "{verb} by {who} (recorded here {when})" for a follow-up this node recorded: a withdrawal or a
/// countersign. `who` through [`mover_words`], `when` the notes' own time words. Pure.
fn recorded<Tz: TimeZone>(
    verb: &str,
    who: Option<&str>,
    at: chrono::DateTime<chrono::Utc>,
    tz: &Tz,
    today: NaiveDate,
) -> String
where
    Tz::Offset: std::fmt::Display,
{
    format!(
        "{verb} by {} (recorded here {})",
        mover_words(who),
        instant(at, tz, today)
    )
}

/// The withdrawal clause, "{verb} by C (recorded here WHEN)". Bare `verb` for a mark carrying no
/// withdrawal, which cannot reach here: `exception_marks` never returns a withdrawn kind without
/// one (its parser requires it). Never a name or a time guessed. Pure.
fn withdrawal<Tz: TimeZone>(verb: &str, m: &ExceptionMark, tz: &Tz, today: NaiveDate) -> String
where
    Tz::Offset: std::fmt::Display,
{
    m.withdrawn.as_ref().map_or_else(
        || verb.to_string(),
        |w| recorded(verb, w.name.as_deref(), w.recorded_at, tz, today),
    )
}

/// `C1`, the countersign clause: "countersigned by B (recorded here WHEN)" when it counts, and
/// when it does not (signed with a key of the mover's own: no name is joined, it is the mover's)
/// "countersigned with a key of the mover's own (recorded here WHEN), which does not count," —
/// "own", not "another": a peer that skipped its door can send one signed with the mover's SAME
/// key. The comma closes the relative clause, since the clause is always followed by "and
/// withdrawn by C": without it, read aloud, the countersign would seem to be what was withdrawn.
/// Bare "countersigned" for a mark naming none, which cannot reach here: the parser
/// (`cairn_node::reattribution_exception_marks`) refuses a `returned` or `taken-back` mark with no
/// countersign, since db/098 makes them those kinds BECAUSE one names the move. Pure.
fn countersign_clause<Tz: TimeZone>(m: &ExceptionMark, tz: &Tz, today: NaiveDate) -> String
where
    Tz::Offset: std::fmt::Display,
{
    match &m.countersign {
        None => "countersigned".to_string(),
        Some(cs) if cs.counts => recorded(
            "countersigned",
            cs.name.as_deref(),
            cs.recorded_at,
            tz,
            today,
        ),
        Some(cs) => format!(
            "countersigned with a key of the mover's own (recorded here {}), which does not \
             count,",
            instant(cs.recorded_at, tz, today)
        ),
    }
}

/// `U1`, the tail of the two uncounted sentences: said only when the countersign naming the move
/// does NOT count. One that counts (a counted countersign, then a withdrawal, with the overlay
/// rows still standing: a state no door of this node reaches) adds nothing: "which does not
/// count" would be false of it. Pure.
fn uncounted_tail<Tz: TimeZone>(m: &ExceptionMark, tz: &Tz, today: NaiveDate) -> String
where
    Tz::Offset: std::fmt::Display,
{
    match &m.countersign {
        Some(cs) if !cs.counts => format!(
            " It was countersigned with a key of the mover's own (recorded here {}), which \
             does not count.",
            instant(cs.recorded_at, tz, today)
        ),
        _ => String::new(),
    }
}

const OVERRIDES: &str = "A withdrawal overrides a countersignature.";
const NO_SECOND: &str = "This node holds no second signature that counts for this move, so it may \
                         be returned to";

/// Mark `m`'s sentence, drawn at `place` (section 4 of the design, verbatim), dated against
/// `today` in zone `tz`. `TakenBack` and `LeftUncounted` are only ever drawn beside the notes.
/// Never holds `m.reason`. Pure.
fn words<Tz: TimeZone>(m: &ExceptionMark, place: Place, tz: &Tz, today: NaiveDate) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let kind = statement_kind(&m.event_types).words();
    let mover = mover_words(m.mover_name.as_deref());
    let filed = instant(m.recorded_at, tz, today);
    // The two withdrawn-on-`from` kinds lead the same way: "Not moved" on the note, the
    // statement's kind beside the notes.
    let not_moved = match place {
        Place::OnNote => "Not moved".to_string(),
        Place::Beside => format!("{kind} was not moved"),
    };
    match m.kind {
        ExceptionKind::Declined => format!(
            "{not_moved} to another patient's chart: the move was {}. Filed by {mover}, {filed}.",
            withdrawal("declined", m, tz, today)
        ),
        ExceptionKind::Returned => format!(
            "{not_moved} to another patient's chart: the move was {} and {}. {OVERRIDES} {} may \
             have been readable on the other chart in between. Filed by {mover}, {filed}.",
            countersign_clause(m, tz, today),
            withdrawal("withdrawn", m, tz, today),
            match place {
                Place::OnNote => "This note",
                Place::Beside => "It",
            },
        ),
        ExceptionKind::TakenBack => format!(
            "{kind} moved here from another patient's chart is not on this chart: the move was {} \
             and {}. {OVERRIDES} It may have been readable here in between.",
            countersign_clause(m, tz, today),
            withdrawal("withdrawn", m, tz, today),
        ),
        ExceptionKind::ArrivedUncounted => format!(
            "{} here from another patient's chart by {mover}, filed {filed}. {NO_SECOND} the other \
             chart.{}",
            match place {
                Place::OnNote => "Moved".to_string(),
                Place::Beside => format!("{kind} was moved"),
            },
            uncounted_tail(m, tz, today),
        ),
        ExceptionKind::LeftUncounted => format!(
            "{kind} was moved to another patient's chart by {mover}, filed {filed}. {NO_SECOND} \
             this chart.{}",
            uncounted_tail(m, tz, today),
        ),
    }
}

/// The newest mark of `kind` naming any of `parts`: the one a note draws. More than one can name
/// a compound when two moves each name a different part of it (a peer's move names any subset;
/// for the same events db/098 keeps only the newer move's mark). The newest by when the move was
/// recorded here is drawn on the note, and [`exception_lines`] draws the others beside the notes.
fn newest_on<'a>(
    marks: &'a [ExceptionMark],
    kind: ExceptionKind,
    parts: &[Uuid],
) -> Option<&'a ExceptionMark> {
    marks
        .iter()
        .filter(|m| m.kind == kind && m.events.iter().any(|e| parts.contains(e)))
        .max_by_key(|m| m.recorded_at)
}

/// The newest mark of each on-note kind naming any of `parts`. Pure.
pub(crate) fn compound_exceptions<Tz: TimeZone>(
    parts: &[Uuid],
    marks: &[ExceptionMark],
    tz: &Tz,
    today: NaiveDate,
) -> CompoundExceptions
where
    Tz::Offset: std::fmt::Display,
{
    let on = |kind| {
        newest_on(marks, kind, parts).map(|m| ExceptionOnNoteView {
            words: words(m, Place::OnNote, tz, today),
            reason: m.reason.clone(),
        })
    };
    CompoundExceptions {
        move_declined: on(ExceptionKind::Declined),
        move_returned: on(ExceptionKind::Returned),
        moved_here_uncounted: on(ExceptionKind::ArrivedUncounted),
    }
}

/// The lines beside the notes: every mark that no note draws. `notes` holds each shown compound's
/// part ids. A TakenBack or LeftUncounted is never on a note; a Declined, Returned or
/// ArrivedUncounted is left out here only when it is the one some note draws
/// ([`compound_exceptions`]), so a second mark naming another part of that note is still shown
/// (#1311: a dropped mark hides a move). In the order read. Pure.
pub(crate) fn exception_lines<Tz: TimeZone>(
    marks: &[ExceptionMark],
    notes: &[Vec<Uuid>],
    tz: &Tz,
    today: NaiveDate,
) -> Vec<ExceptionLineView>
where
    Tz::Offset: std::fmt::Display,
{
    let drawn = |m: &ExceptionMark| {
        m.kind.names_events()
            && notes
                .iter()
                .any(|parts| newest_on(marks, m.kind, parts).is_some_and(|n| std::ptr::eq(n, m)))
    };
    marks
        .iter()
        .filter(|m| !drawn(m))
        .map(|m| ExceptionLineView {
            words: words(m, Place::Beside, tz, today),
            reason: (m.kind != ExceptionKind::TakenBack).then(|| m.reason.clone()),
            move_id: (m.kind == ExceptionKind::LeftUncounted).then(|| m.move_id.to_string()),
        })
        .collect()
}

/// Mark `m` as the record status's panel says it (slice 5c-1): one sentence for every kind, led by
/// what kind of statement it is about, dated against `today` in zone `tz`. Never holds `m.reason`.
/// Pure.
pub(crate) fn exception_words<Tz: TimeZone>(m: &ExceptionMark, tz: &Tz, today: NaiveDate) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let kind = statement_kind(&m.event_types).words();
    let by = format!(
        "{}, recorded here {}",
        mover_words(m.mover_name.as_deref()),
        instant(m.recorded_at, tz, today)
    );
    match m.kind {
        ExceptionKind::Declined => format!(
            "{kind} was not moved to another patient's chart: the move was {}. Filed by {by}.",
            withdrawal("declined", m, tz, today)
        ),
        ExceptionKind::Returned => format!(
            "{kind} was not moved to another patient's chart: the move was {} and {}. {OVERRIDES} \
             It may have been readable on the other chart in between. Filed by {by}.",
            countersign_clause(m, tz, today),
            withdrawal("withdrawn", m, tz, today),
        ),
        ExceptionKind::TakenBack => format!(
            "A move of {} to this chart was withdrawn: it was {} and {}. {OVERRIDES} It may have \
             been readable here in between.",
            kind.to_lowercase(),
            countersign_clause(m, tz, today),
            withdrawal("withdrawn", m, tz, today),
        ),
        ExceptionKind::ArrivedUncounted => format!(
            "{kind} was moved here from another patient's chart by {by}. {NO_SECOND} the other \
             chart.{}",
            uncounted_tail(m, tz, today),
        ),
        ExceptionKind::LeftUncounted => format!(
            "{kind} was moved to another patient's chart by {by}. {NO_SECOND} this chart.{}",
            uncounted_tail(m, tz, today),
        ),
    }
}

#[cfg(test)]
#[path = "exception_view_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "exception_words_tests.rs"]
mod words_tests;

#[cfg(test)]
#[path = "exception_db_tests.rs"]
mod db_tests;
