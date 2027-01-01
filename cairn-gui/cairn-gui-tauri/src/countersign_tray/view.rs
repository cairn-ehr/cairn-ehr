//! Every sentence the countersigner's tray shows, as pure functions (reattribution slice 5b-1,
//! #1301; design "Design — 5b", approved 2026-12-05).
//!
//! On paper a refiling slip goes to a records officer, who checks the sheet against the two folder
//! labels before initialling it. The tray is that pile of slips: a `<details>` at the front door
//! whose summary counts the moves waiting for a second signature, and whose rows name both
//! patients well enough to tell them apart (name, date of birth, age, sex at birth, kind) — the
//! "folder labels". Like the duplicate tray beside it (`worklist/view.rs`), it hides only when
//! that is the truth: nothing waits. A failed read is a worded line, never an empty tray.
//!
//! A peer's text (the mover's reason, a patient's name or recorded values) is never joined into a
//! sentence here: each is its own field, which the webview draws in an element of its own after a
//! label it wrote. The mover's NAME is the one exception, as in 5a's marks: it is a staff member's
//! name this node read from its own vault (`cairn_note_signer_name`).
use crate::funnel::view::candidate_view;
use crate::reattribution::marks_view::mover_words;
use crate::worklist::view::TrayCountView;
use cairn_event::reattribution::Basis;
use cairn_node::note::view::instant;
use cairn_node::patient::compare::{ChartFacts, FieldFact};
use cairn_node::patient::kind::kind_band;
use cairn_node::reattribution_followup::PendingMove;
use cairn_node::reattribution_marks::{statement_kind, StatementKind};
use cairn_patient_search::Candidate;
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use serde::Serialize;
use std::collections::HashMap;
use uuid::Uuid;

pub const DOSE_DESTINATION: &str =
    "The mover states that the patient on the \"To\" chart received every dose recorded as given.";
pub const DOSE_SOURCE: &str =
    "The mover states that the patient on the \"From\" chart received the dose recorded as given.";
pub const DOSE_UNKNOWN: &str =
    "The mover states that it is not known which patient received the dose recorded as given.";
pub const DOSE_UNREADABLE: &str =
    "The mover's statement of who received the dose recorded as given is not one this window can read.";

/// Part of what the move names is not held on this node, or cannot be opened here
/// (`detail::drawable`).
pub const NOT_READABLE: &str =
    "Part of what this move names cannot be read on this node, so it cannot be countersigned here.";
/// Part of what the move names is held and readable, but the chart pane does not draw it (an
/// overlay the pane does not count, or an older de-label a newer one replaced).
pub const NOT_SHOWN: &str =
    "Part of what this move names is not shown on the chart, so it cannot be countersigned here.";
/// The statement the move named is no longer the statement its events belong to.
pub const CHANGED: &str = "This has changed since the move was filed, so it cannot be countersigned: Decline withdraws it, and the mover can file it again.";
/// The move is not in the node's list of waiting moves now.
pub const NOT_WAITING: &str = "This move no longer waits for a second signature.";

/// The countersign took effect: the statement reads on the move's `to` chart now.
pub const COUNTERSIGNED: &str = "Countersigned. It now reads on the \"To\" chart.";
/// The countersign was recorded, but the statement does not read on `to` here; the reasons follow,
/// each its own line.
pub const COUNTERSIGNED_WAITS: &str = "Countersigned, but it has not moved on this node:";
/// A reason under [`COUNTERSIGNED_WAITS`]: the statement still reads on the move's `from` chart.
pub const STILL_ON_FROM: &str = "It still reads on the \"From\" chart.";
/// A reason under [`COUNTERSIGNED_WAITS`]: it reads on a chart that is neither `from` nor `to`.
pub const ON_ANOTHER_CHART: &str = "It now reads on another chart.";
/// A reason under [`COUNTERSIGNED_WAITS`]: this node does not hold the statement's event now.
pub const NOT_HELD_NOW: &str = "This node does not hold it now.";
/// The countersign was recorded, but reading where the statement reads now failed; that read's
/// error follows as the one reason (never "has not moved": that is not known).
pub const COUNTERSIGNED_UNPLACED: &str = "Countersigned. Where it reads now could not be read:";
/// The decline (a withdraw signed by the countersigner, or the mover) was recorded. It says only
/// what the withdraw did: where the statement reads is not read (a peer's move of it may have been
/// admitted meanwhile, so "it stays on From" could be false). Slice 5b-1 added "and moved
/// nothing"; slice 5b-2 took it out: declining a move that was in effect here uncounted (the tray
/// lists it as waiting) undoes it, and the statement goes back to the "From" chart.
pub const DECLINED: &str = "Declined. The move was withdrawn.";
/// The countersign's commit got no ordinary answer (#814): it may have landed.
pub const NOT_KNOWN_CS: &str =
    "Whether this was countersigned is NOT known: the node did not answer. The list has been read again.";
/// The decline's commit got no ordinary answer (#814): it may have landed.
pub const NOT_KNOWN_DECLINE: &str =
    "Whether this was declined is NOT known: the node did not answer. The list has been read again.";

/// `NOT_DRAWN` with the kind's words: a `&'static str` per kind, so the detail's verdict needs
/// no allocation (`detail::drawable`).
macro_rules! not_drawn {
    ($kind:literal) => {
        concat!(
            "This window cannot show ",
            $kind,
            " yet, so it cannot be countersigned here. Decline it, or countersign it at the \
             node's command line."
        )
    };
}

/// Why a move of `kind` cannot be countersigned at this window (only notes, allergy lines and "none
/// known" statements are drawn yet). Every kind has its sentence, so a caller never needs a
/// fallback. **Pure.**
pub fn not_drawn(kind: StatementKind) -> &'static str {
    match kind {
        StatementKind::Note => not_drawn!("a note"),
        StatementKind::AllergyLine => not_drawn!("an allergy line"),
        StatementKind::AllergyNone => not_drawn!("a \"none known\" allergy statement"),
        StatementKind::MedicationLine => not_drawn!("a medication line"),
        StatementKind::DemographicEntry => not_drawn!("a demographic entry"),
        StatementKind::Record => not_drawn!("a record"),
    }
}

/// The mark on a row the node ranks first (`tier3`): its reasons are listed when it is opened.
pub const CARE_MARK: &str = "needs particular care";
/// An absent identity value; the webview's label ("Born:", "Age:", …) precedes it.
pub const NOT_RECORDED: &str = "not recorded";
/// An absent value on a chart whose registration this node does not hold (principle 4).
pub const NOT_RECEIVED: &str = "unknown — registration not yet received here";

/// The count, as the tray's `<summary>` says it.
pub fn summary(n: usize) -> String {
    format!("Moves waiting for a second signature ({n})")
}

/// One patient's identity line: enough to tell two patients apart before countersigning.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChartLineView {
    /// The whole chart id: what **Open** sends back to `open_chart`.
    pub patient_id: String,
    /// The name as every list row shows it: `[SYNTHETIC] ` or `[unregistered here] ` leads it.
    pub name: String,
    /// The date of birth as recorded, its precision said when coarser than a day; or why there
    /// is none.
    pub born: String,
    /// `"54 y"`, or why there is none.
    pub age: String,
    /// The sex recorded at birth, as recorded; or why there is none.
    pub sex: String,
    /// The chart's band when it is not known to be a real person's (`kind_band`); empty for a
    /// real person, so the webview hides it.
    pub kind: String,
}

/// One waiting move, as its row in the tray shows it before it is opened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WaitingMoveView {
    pub move_id: String,
    /// "A note", "An allergy line", …: what kind of statement would move.
    pub kind_words: String,
    /// Who filed the move, or that this node cannot name them.
    pub mover: String,
    /// When this node recorded it, in the notes' own words (`instant`).
    pub filed: String,
    /// The node ranks these first (`cairn_reattribution_tier3`); the row is marked.
    pub tier3: bool,
    /// [`CARE_MARK`] on a tier-3 row, so the webview words nothing.
    pub care_mark: Option<&'static str>,
    /// Why the move needs particular care, each reason exactly as the floor words it
    /// (`cairn_reattribution_tier3_reasons`); empty when it is not tier 3.
    pub care: Vec<String>,
    /// The mover's basis, in the window's words ([`basis_words`]).
    pub basis: String,
    pub from: ChartLineView,
    pub to: ChartLineView,
    /// The mover's reason as signed: a peer's text, drawn in an element of its own.
    pub reason: String,
    /// The mover's statement of who received a given dose (#1284), when the move carries one.
    pub dose: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CountersignListView {
    pub error: Option<String>,
    pub rows: Vec<WaitingMoveView>,
}

/// What the list's reads gathered, keyed for lookup: the moves in `pending`'s order, the types of
/// their named events, the movers this node can name, and both charts of every move.
#[derive(Debug, Default)]
pub struct TrayRead {
    pub moves: Vec<PendingMove>,
    /// event id → event type, for the events this node holds.
    pub event_types: HashMap<Uuid, String>,
    /// move id → the floor's reasons it needs particular care (none: not tier 3).
    pub care: HashMap<Uuid, Vec<String>>,
    /// mover key → name; a key this node cannot name has no entry.
    pub mover_names: HashMap<String, String>,
    pub candidates: HashMap<Uuid, Candidate>,
    pub charts: HashMap<Uuid, ChartFacts>,
}

/// The tray's summary. **Pure.** Zero hides the tray: unlike the duplicate tray there is no
/// background check whose staleness could make "none" untrue, so there is never a status line.
pub fn count_view(read: Result<usize, String>) -> TrayCountView {
    let summary = match read {
        Ok(0) => None,
        Ok(n) => Some(summary(n)),
        Err(e) => Some(format!(
            "Moves waiting for a second signature — could not be checked: {e}"
        )),
    };
    TrayCountView {
        summary,
        status_line: None,
    }
}

/// The sentence for the mover's statement of who received a given dose (#1284). **Pure.** A
/// value this build does not know is a peer's text and is never echoed.
pub fn dose_words(dose_received_by: Option<&str>) -> Option<&'static str> {
    dose_received_by.map(|d| match d {
        "destination" => DOSE_DESTINATION,
        "source" => DOSE_SOURCE,
        "unknown" => DOSE_UNKNOWN,
        _ => DOSE_UNREADABLE,
    })
}

/// The mover's basis in the window's words. **Pure.** Read through `Basis::from_wire`, so the
/// spellings are the wire's own; a word this build does not know is never echoed.
pub fn basis_words(basis: &str) -> &'static str {
    match Basis::from_wire(basis) {
        Some(Basis::Misfiled) => "Filed in the wrong chart",
        Some(Basis::WrongChart) => "Written on the wrong chart",
        Some(Basis::WrongMark) => "The chart is marked wrongly as a training or a real patient",
        Some(Basis::IdentityTheft) => "Identity theft",
        Some(Basis::Other) => "Another reason",
        None => "A reason this window does not know",
    }
}

/// Why a value is absent: "not recorded" on a chart held here, "unknown" on one whose
/// registration has not arrived (nothing says it was never recorded; principle 4).
fn absent(f: &ChartFacts) -> String {
    if f.held { NOT_RECORDED } else { NOT_RECEIVED }.into()
}

/// A date of birth as recorded; a precision coarser than a day is said, so "1950" recorded as a
/// year never reads as a precise day (the link panel's rule, `link/view.rs`'s `dob_cell`).
fn born(d: &FieldFact) -> String {
    match d.precision.as_deref() {
        None | Some("day") => d.value.clone(),
        Some(precision) => format!("{} ({precision} precision)", d.value),
    }
}

/// One chart's identity line, from the search's own candidate (name, kind, age) and
/// `chart_facts` (date of birth, sex at birth). **Pure.**
pub fn chart_line_view(c: &Candidate, f: &ChartFacts) -> ChartLineView {
    // The list rows' own view supplies the id, the kind-marked name and the age, so this line
    // cannot word them differently from the search.
    let row = candidate_view(c);
    ChartLineView {
        patient_id: row.patient_id,
        name: row.name,
        born: f.dob.as_ref().map_or_else(|| absent(f), born),
        // The list rows' "46 y" when there is an age; their absence words are their own.
        age: c.age.as_ref().map_or_else(|| absent(f), |_| row.age),
        sex: f
            .sex_at_birth
            .as_ref()
            .map_or_else(|| absent(f), |s| s.value.clone()),
        kind: kind_band(c.kind).unwrap_or_default().into(),
    }
}

/// When this node recorded a move, in the notes' words. `pending` gives Postgres's text form of
/// the time (`2026-12-03 14:02:05.123456+00`); should it ever not parse, the node's own text is
/// shown rather than nothing.
fn filed<Tz: TimeZone>(recorded_at: &str, tz: &Tz, today: NaiveDate) -> String
where
    Tz::Offset: std::fmt::Display,
{
    DateTime::parse_from_str(recorded_at, "%Y-%m-%d %H:%M:%S%.f%#z")
        .map(|t| instant(t.with_timezone(&Utc), tz, today))
        .unwrap_or_else(|_| recorded_at.to_string())
}

/// One row, or which chart the reads did not return (a bug in a read, never a blank patient).
fn row_view<Tz: TimeZone>(
    m: &PendingMove,
    read: &TrayRead,
    tz: &Tz,
    today: NaiveDate,
) -> Result<WaitingMoveView, String>
where
    Tz::Offset: std::fmt::Display,
{
    let line = |chart: Uuid| match (read.candidates.get(&chart), read.charts.get(&chart)) {
        (Some(c), Some(f)) => Ok(chart_line_view(c, f)),
        _ => Err(format!("chart {chart} was not read")),
    };
    // The types of the named events this node holds; one it does not hold has none, and the
    // detail (`detail::drawable`) says it cannot be read.
    let types: Vec<String> = m
        .events
        .iter()
        .filter_map(|e| read.event_types.get(e).cloned())
        .collect();
    Ok(WaitingMoveView {
        move_id: m.move_id.to_string(),
        kind_words: statement_kind(&types).words().into(),
        mover: mover_words(read.mover_names.get(&m.mover_key).map(String::as_str)),
        filed: filed(&m.recorded_at, tz, today),
        tier3: m.tier3,
        care_mark: m.tier3.then_some(CARE_MARK),
        care: read.care.get(&m.move_id).cloned().unwrap_or_default(),
        basis: basis_words(&m.basis).into(),
        from: line(m.from)?,
        to: line(m.to)?,
        reason: m.reason.clone(),
        dose: dose_words(m.dose_received_by.as_deref()).map(Into::into),
    })
}

/// The tray's list, in the order the node gave it, or why it could not be read. **Pure.**
/// `today` in zone `tz` dates the filed times, as the notes pane dates its own.
pub fn list_view<Tz: TimeZone>(
    read: Result<TrayRead, String>,
    tz: &Tz,
    today: NaiveDate,
) -> CountersignListView
where
    Tz::Offset: std::fmt::Display,
{
    let rows = read.and_then(|read| {
        read.moves
            .iter()
            .map(|m| row_view(m, &read, tz, today))
            .collect::<Result<Vec<_>, _>>()
    });
    match rows {
        Ok(rows) => CountersignListView { error: None, rows },
        Err(e) => CountersignListView {
            error: Some(format!(
                "Could not read the moves waiting for a second signature: {e}"
            )),
            rows: vec![],
        },
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
