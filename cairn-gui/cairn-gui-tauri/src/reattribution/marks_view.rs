//! The marks a move leaves on a chart, in the window's words (reattribution slices 5a and 5c-1,
//! #1219, #1302).
//!
//! On paper a sheet moved out of a folder leaves a slip ("removed to another chart", date,
//! initials), and the sheet arrives in the right folder with the same note on it. Here a move is
//! one signed event, and `cairn_node::reattribution_marks::marks` works out what it left on a
//! chart. [`mark_words`] turns one mark into one sentence, for a statement of any kind; the
//! record's status (`record_status::view`) lists it, and nothing else shows it. Marks of a move
//! the rule does not call in effect, yet someone acted on, are worded by `exception_view.rs`.
//!
//! Two rules from the slices' designs hold in every sentence here:
//! - **Chart A never names chart B, and B never A.**
//! - **A peer's text is never joined into a window sentence.** The mover's `reason` stays a field
//!   of its own, which the webview draws in an element of its own after a label it wrote. The
//!   mover's NAME is joined in: it is a staff member's name the node read from its own vault
//!   (`cairn_note_signer_name`), as a note's byline is.
//!
//! Pure functions, so every sentence is pinned without a database (`marks_view_tests.rs`).
use cairn_node::note::view::instant;
use cairn_node::reattribution_marks::{statement_kind, Mark, MarkKind};
use chrono::{DateTime, NaiveDate, TimeZone, Utc};

/// The mover, as a sentence names them: their name, or that this node cannot name them (a key
/// enrolled elsewhere, or one no vault member here holds). Pure.
pub(crate) fn mover_words(name: Option<&str>) -> String {
    name.unwrap_or("someone not enrolled at this node")
        .to_string()
}

/// "{who}, recorded here {when}": who made a move, and the one time this node can vouch for, when
/// the move reached it. The tail of every sentence here and in `exception_view.rs`. Pure.
pub(super) fn mover_recorded<Tz: TimeZone>(
    name: Option<&str>,
    at: DateTime<Utc>,
    tz: &Tz,
    today: NaiveDate,
) -> String
where
    Tz::Offset: std::fmt::Display,
{
    format!(
        "{}, recorded here {}",
        mover_words(name),
        instant(at, tz, today)
    )
}

/// Mark `m` as the record status's panel says it (slice 5c-1): one sentence for every kind, led by
/// what kind of statement it is about, dated against `today` in zone `tz`. Never holds `m.reason`.
/// Pure.
pub(crate) fn mark_words<Tz: TimeZone>(m: &Mark, tz: &Tz, today: NaiveDate) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let kind = statement_kind(&m.event_types).words();
    let by = mover_recorded(m.mover_name.as_deref(), m.recorded_at, tz, today);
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
