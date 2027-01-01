//! The marks of a move the rule does NOT call in effect, yet someone acted on all the same, in the
//! window's words (reattribution slices 5b-2 and 5c-1, #1305, #1302).
//!
//! `marks_view.rs` words the marks of a move that waits or is in effect. [`exception_words`] words
//! the rest (`cairn_node::reattribution_exception_marks`): a move declined, one countersigned and
//! then withdrawn, and one in effect here with no second signature that counts. On paper these are
//! the slip the records officer handed back, and the struck slip left in a folder a sheet visited.
//! One sentence for each mark, whatever kind of statement it is about; the record's status
//! (`record_status::view`) lists it, and nothing else shows it.
//!
//! The same two rules as `marks_view.rs`: no sentence names the other chart, and the mover's
//! `reason` (a peer's free text) is never joined into one. Names are joined in, as a byline is,
//! through [`mover_words`].
//!
//! Pure functions, so every sentence is pinned without a database (`exception_view_tests.rs`).
use super::marks_view::{mover_recorded, mover_words};
use cairn_node::note::view::instant;
use cairn_node::reattribution_exception_marks::{ExceptionKind, ExceptionMark};
use cairn_node::reattribution_marks::statement_kind;
use chrono::{NaiveDate, TimeZone};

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

/// Mark `m` as the record status's panel says it (slice 5c-1): one sentence for every kind, led by
/// what kind of statement it is about, dated against `today` in zone `tz`. Never holds `m.reason`.
/// Pure.
pub(crate) fn exception_words<Tz: TimeZone>(m: &ExceptionMark, tz: &Tz, today: NaiveDate) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let kind = statement_kind(&m.event_types).words();
    let by = mover_recorded(m.mover_name.as_deref(), m.recorded_at, tz, today);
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
#[path = "exception_db_tests.rs"]
mod db_tests;
