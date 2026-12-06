//! Every sentence the front door's possible-duplicate tray shows, as pure functions (repair path
//! R5b, #680; design page "R5b — the worklist, designed 2026-10-08").
//!
//! The tray is the records clerk's possible-duplicate tray: a collapsed `<details>` whose summary
//! counts the open pairs of records. It may be HIDDEN only when that is the truth — none open on a
//! node whose check is current; every failed read is a worded line (R5a's rule, one tray over).
use crate::duplicates::view::{
    chart_who, with_linked_count, EntryFlags, ACCEPTED_NOT_LINKED, DISPUTED_NOTE, NOT_YET_REVIEWED,
    VETO_NOTE,
};
use crate::funnel::rows::PersonRowView;
use cairn_node::duplicate_check::{status_line, CheckState};
use cairn_node::duplicate_review::Band;
use serde::Serialize;
use uuid::Uuid;

/// At most this many entries are drawn (each costs two record reads); the rest are counted.
pub const MAX_SHOWN: usize = 20;
pub const NEWER_LABEL: &str = "Registered more recently";
pub const OLDER_LABEL: &str = "Already on file";
pub const STRONG_NOTE: &str = "The matcher rates this a strong match.";
/// Why a side has no row although its record was read: no chart of it could be shown.
pub const NO_CHARTS: &str = "no charts were found for it.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TrayCountView {
    /// The `<summary>` text; `None` hides the tray (checked, none open, node current).
    pub summary: Option<String>,
    /// Why "0" or a count may be incomplete (R4's sentence); `None` on a Current node.
    pub status_line: Option<String>,
}

/// One side: a row, or why there is none — never both, never neither. Fields are `pub(super)`
/// (readable by the tray's tests; the tray builds one only through `side`) so nothing outside
/// the tray can build the blank side the clerk would read as "nothing on file" (#756).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SideView {
    pub(super) row: Option<PersonRowView>,
    pub(super) error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorklistEntryView {
    /// Both records, for the entry's `<h3>` — see `tray_heading` (#796).
    pub heading: String,
    /// "Not yet reviewed", or accepted as the same person (#736); the line under the heading.
    pub status: String,
    pub newer_label: String,
    pub newer: SideView,
    pub older_label: String,
    pub older: SideView,
    pub notes: Vec<String>,
    /// The chart Review opens (the newer record's); `None` when that side could not be read, so
    /// it is not in `AppState::shown` and Review could only be refused.
    pub open_chart: Option<String>,
}

/// The list, or why it could not be read. Fields are `pub(super)` for the same reason as
/// [`SideView`]'s: the tray builds one only through [`worklist_view`], so "no entries and no
/// error" always means the list was read and is empty (#756).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorklistView {
    pub(super) entries: Vec<WorklistEntryView>,
    pub(super) more: Option<String>,
    pub(super) error: Option<String>,
}

/// The summary and status line. **Pure.**
pub fn tray_count_view(
    count: Result<usize, String>,
    status: Result<CheckState, String>,
) -> TrayCountView {
    let status_line = match &status {
        Ok(CheckState::Current { .. }) => None,
        Ok(state) => Some(status_line(state)),
        Err(e) => Some(format!("Duplicate check status unknown: {e}")),
    };
    match count {
        Err(e) => TrayCountView {
            summary: Some(format!("Possible duplicates — could not be checked: {e}")),
            status_line,
        },
        Ok(0) if status_line.is_none() => TrayCountView {
            summary: None,
            status_line: None,
        },
        Ok(n) => TrayCountView {
            summary: Some(format!("Possible duplicates ({n})")),
            status_line,
        },
    }
}

/// "N more …" for entries beyond those shown. **Pure.**
pub fn more_line(shown: usize, total: usize) -> Option<String> {
    match total.saturating_sub(shown) {
        0 => None,
        1 => Some("1 more possible duplicate, older than these.".into()),
        n => Some(format!("{n} more possible duplicates, older than these.")),
    }
}

/// An entry whose veto and dispute flags could not be read (#757): both notes are UNKNOWN, so
/// their absence must not read as "nothing disagrees, nobody disputed it" (principle 4). The
/// entry itself still shows; Review's compare panel reads the facts fresh. **Pure.**
pub fn flags_unread_note(error: &str) -> String {
    format!(
        "Whether recorded facts disagree between these charts, or another writer recorded them \
         as not the same person, could not be checked: {error}"
    )
}

/// One side of an entry. **Pure.** A side with no row is worded, never left blank: the clerk
/// must not read an empty side as "nothing on file".
fn side(read: Result<Option<PersonRowView>, String>) -> SideView {
    match read {
        Ok(Some(row)) => SideView {
            row: Some(row),
            error: None,
        },
        Ok(None) => SideView {
            row: None,
            error: Some(format!("This record could not be read here: {NO_CHARTS}")),
        },
        Err(e) => SideView {
            row: None,
            error: Some(format!("This record could not be read here: {e}")),
        },
    }
}

/// One entry. **Pure.** `open_chart` is passed through as given: the CALLER must pass `Some` only
/// for a chart the newer side's read returned and `AppState::shown` admitted (`worklist/mod.rs`'s
/// `entry_of_item` enforces it), since Review opens exactly that chart.
pub fn entry_view(
    flags: EntryFlags,
    band: &Band,
    newer: Result<Option<PersonRowView>, String>,
    older: Result<Option<PersonRowView>, String>,
    // The entry's proposal's two charts, (newer side's, older side's): what a side whose
    // read failed, or found no chart, is headed by.
    charts: (Uuid, Uuid),
    open_chart: Option<String>,
) -> WorklistEntryView {
    let mut notes = vec![];
    if band.is_strong() {
        notes.push(STRONG_NOTE.into());
    }
    if flags.pair.vetoed {
        notes.push(VETO_NOTE.into());
    }
    if flags.pair.disputed {
        notes.push(DISPUTED_NOTE.into());
    }
    let (newer_chart, older_chart) = charts;
    let heading = tray_heading(
        side_heading(newer.as_ref(), newer_chart),
        side_heading(older.as_ref(), older_chart),
    );
    WorklistEntryView {
        heading,
        // An accepted pair is worded by its status, not as unreviewed (#736).
        status: if flags.accepted {
            ACCEPTED_NOT_LINKED
        } else {
            NOT_YET_REVIEWED
        }
        .into(),
        newer_label: NEWER_LABEL.into(),
        newer: side(newer),
        older_label: OLDER_LABEL.into(),
        older: side(older),
        notes,
        open_chart,
    }
}

/// One side of an entry's heading. **Pure.** The side's first chart as the row shows it — name,
/// age (the funnel's rows carry an age, not a date of birth) and WHOLE chart id — then how many
/// more charts the record holds. A side with no row (unread, or no chart found) is headed by
/// the proposal's own chart on that side, `fallback`; its error line below says why.
fn side_heading(read: Result<&Option<PersonRowView>, &String>, fallback: Uuid) -> String {
    match read {
        Ok(Some(row)) if !row.members.is_empty() => {
            let first = &row.members[0];
            let who = chart_who(&first.name, &first.age, &first.patient_id);
            with_linked_count(who, row.members.len())
        }
        _ => format!("Chart {fallback}"),
    }
}

/// A tray entry's `<h3>`: both records, newer first. **Pure.**
///
/// The heading exists to tell entries apart in a screen reader's heading list (#796, the tray's
/// half of #737). One record can sit in several entries (A with B, A with C), and an exact
/// namesake pair is the matcher's strongest case, so a heading naming one side, or names
/// alone, would repeat. Both sides' chart ids make it unique. The status ("not yet reviewed",
/// or accepted) is the line under it, as on the banner.
///
/// The two sides are joined by WORDS, "possibly the same person as", never by punctuation alone:
/// a screen reader often speaks "·" and "—" as a pause or not at all, and a side's own
/// `· and 1 linked chart` followed by `— and <other>` was heard as "…and one linked chart, and
/// chart Y" — the proposed duplicate taken for an already-linked chart, the very distinction this
/// tray exists to protect. "Possibly" stays true of an accepted pair too (accepted, not linked;
/// the status line says which).
fn tray_heading(newer: String, older: String) -> String {
    format!("{newer} — possibly the same person as {older}")
}

/// The list, or why it could not be read. **Pure.** `Ok` carries `(entries, total)`.
pub fn worklist_view(read: Result<(Vec<WorklistEntryView>, usize), String>) -> WorklistView {
    match read {
        Err(e) => WorklistView {
            entries: vec![],
            more: None,
            error: Some(format!("Could not read the possible duplicates: {e}")),
        },
        Ok((entries, total)) => WorklistView {
            more: more_line(entries.len(), total),
            entries,
            error: None,
        },
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
