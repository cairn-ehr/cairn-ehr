//! The state, the items and the tags of a record's status, from what one snapshot read.
//!
//! Flow of [`status_view`]: every move mark, every exception mark, every note whose signatures are
//! not all well, and the notes that cannot be read each become ONE [`ItemView`] with a tone. Red
//! and amber items need attention and light the light; the rest is the history of what moved, which
//! never does. The worst tone is the light's, unless a link of the record is in doubt: then the
//! linked charts were not looked at, and the light says the status is unknown.
//!
//! Three rules hold in every view here:
//! - **Chart A never names chart B, and B never A.** No view carries a chart id, and an item about
//!   an entry that is not on this chart carries no id but the move's own.
//! - **A peer's text is never joined into a sentence.** The mover's reason is a field of its own.
//! - **What was not read is never green.**
//!
//! Pure functions, so every state is pinned without a database (`view_tests.rs`).
use crate::notes::compound::face::{face_line, in_trouble};
use crate::notes::compound::ORPHAN_LEAD;
use crate::reattribution::exception_view::exception_words;
use crate::reattribution::marks_view::{mark_words, mover_words};
use cairn_node::note::compound::{compounds, CompoundNote};
use cairn_node::note::read::PatientNoteList;
use cairn_node::note::unshown::UnshownNotes;
use cairn_node::reattribution_exception_marks::{ExceptionKind, ExceptionMark};
use cairn_node::reattribution_marks::{statement_kind, Mark, MarkKind, StatementKind};
use chrono::{DateTime, NaiveDate, TimeDelta, TimeZone, Utc};
use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap, HashSet};
use uuid::Uuid;

/// What one snapshot read of a record.
pub struct StatusRead {
    pub marks: Vec<Mark>,
    pub exceptions: Vec<ExceptionMark>,
    pub notes: PatientNoteList,
    /// The record's chart set holds a doubted link, so only the opened chart was read.
    pub in_doubt: bool,
    /// The moves whose mover is the person named in who's here.
    pub claims_moves: HashSet<Uuid>,
    /// Which medication line each marked event is on, for those that are on one.
    pub threads: HashMap<Uuid, Uuid>,
    /// The node's clock, which the 7 days are counted by.
    pub now: DateTime<Utc>,
}

impl StatusRead {
    /// A record holding nothing, read at `now`: fixture mode, which has no node to ask.
    pub(crate) fn nothing(now: DateTime<Utc>) -> Self {
        StatusRead {
            marks: vec![],
            exceptions: vec![],
            notes: PatientNoteList {
                notes: vec![],
                withheld_on_linked: 0,
                drafts: vec![],
                discards: vec![],
                discards_withheld_on_linked: 0,
                unshown: UnshownNotes::default(),
            },
            in_doubt: false,
            claims_moves: HashSet::new(),
            threads: HashMap::new(),
            now,
        }
    }
}

/// The light and what is behind it.
#[derive(Debug, serde::Serialize)]
pub struct RecordStatusView {
    /// "red", "unknown", "amber" or "green".
    pub state: &'static str,
    /// Red and amber items together.
    pub count: usize,
    /// The light's name, said aloud: the state is never told by colour alone.
    pub spoken: String,
    /// Said when a link is in doubt: what was not looked at.
    pub doubt: Option<&'static str>,
    /// What needs attention: red first, then amber, newest first within each.
    pub attention: Vec<ItemView>,
    /// What moved, newest first: the history, which never lights the light.
    pub moved: Vec<ItemView>,
    pub tags: Vec<TagView>,
    /// Said among the dashboard's alerts, without a press: it affects treatment.
    pub allergy_alert: Option<AlertView>,
}

/// One thing in the panel.
#[derive(Debug, serde::Serialize)]
pub struct ItemView {
    /// "{move id}:{kind word}", "note:{root id}" or "notes-unshown": what a tag opens, and what
    /// keeps the focus on the same item when the panel is drawn again.
    pub key: String,
    /// "red", "amber" or "history".
    pub tone: &'static str,
    pub words: String,
    /// Who may settle it and where, when no button here does.
    pub settle: Option<String>,
    /// The mover's reason as signed: drawn as text in an element of its own. `None` on what waits
    /// to arrive or was taken back.
    pub reason: Option<String>,
    /// The move, shown and what Withdraw names.
    pub move_id: Option<String>,
    pub can_withdraw: bool,
    /// A second person can settle it at the front door's tray, so the page offers to go there.
    pub show_at_front_door: bool,
    /// What the panes may know the entry on THIS chart by: its events, and its medication line
    /// (`StatusRead::threads`). Empty when it is not here.
    pub go_to: Vec<String>,
    pub go_to_label: &'static str,
}

/// An entry on this chart that may be another patient's, and the item that says why.
#[derive(Debug, serde::Serialize)]
pub struct TagView {
    /// One of its events, or its medication line: what the panes may know it by.
    pub id: String,
    /// That item's `key`.
    pub item: String,
}

/// A line among the dashboard's alerts, and the item it opens.
#[derive(Debug, PartialEq, serde::Serialize)]
pub struct AlertView {
    pub text: &'static str,
    /// That item's `key`.
    pub item: String,
}

const RED: &str = "red";
const AMBER: &str = "amber";
const HISTORY: &str = "history";
/// How long an undone move keeps the light amber. Nothing records that anybody has seen it, so
/// without a limit it would never go out.
const UNDONE_IS_NEWS_FOR: TimeDelta = TimeDelta::days(7);

fn mark_key(m: &Mark) -> String {
    let word = match m.kind {
        MarkKind::Arrived => "arrived",
        MarkKind::Left => "left",
        MarkKind::WaitingHere => "waiting-here",
        MarkKind::WaitingToArrive => "waiting-to-arrive",
    };
    format!("{}:{word}", m.move_id)
}

fn exception_key(m: &ExceptionMark) -> String {
    let word = match m.kind {
        ExceptionKind::Declined => "declined",
        ExceptionKind::Returned => "returned",
        ExceptionKind::TakenBack => "taken-back",
        ExceptionKind::ArrivedUncounted => "arrived-uncounted",
        ExceptionKind::LeftUncounted => "left-uncounted",
    };
    format!("{}:{word}", m.move_id)
}

/// What the panes may know an entry holding `events` by: the events themselves, and the medication
/// lines they are on, which is all the medication list shows of them. Pure.
fn ids(events: &[Uuid], threads: &HashMap<Uuid, Uuid>) -> Vec<String> {
    let lines: BTreeSet<&Uuid> = events.iter().filter_map(|e| threads.get(e)).collect();
    events.iter().chain(lines).map(Uuid::to_string).collect()
}

/// The marks that say an entry HERE may be another patient's, as (their item's key, the entry's
/// events): a move from here waits, or it arrived without a countersignature that counts. The one
/// rule for the tags and for [`held_by_moves`]. Pure.
fn holding<'a>(
    marks: &'a [Mark],
    exceptions: &'a [ExceptionMark],
) -> impl Iterator<Item = (String, &'a [Uuid])> {
    let waiting = marks
        .iter()
        .filter(|m| m.kind == MarkKind::WaitingHere)
        .map(|m| (mark_key(m), m.events.as_slice()));
    let uncounted = exceptions
        .iter()
        .filter(|m| m.kind == ExceptionKind::ArrivedUncounted)
        .map(|m| (exception_key(m), m.events.as_slice()));
    waiting.chain(uncounted)
}

/// The entries a move holds: named by a waiting move from here, or by an arrival that does not
/// count. The floor refuses a new move of any of them until that one is settled. Pure.
pub(crate) fn held_by_moves(marks: &[Mark], exceptions: &[ExceptionMark]) -> HashSet<Uuid> {
    holding(marks, exceptions)
        .flat_map(|(_, events)| events.iter().copied())
        .collect()
}

/// Mark `m` as an item. What waits to arrive is red when it may change treatment: an allergy line,
/// or something whose kind this node cannot tell. Pure.
fn mark_item<Tz: TimeZone>(
    m: &Mark,
    threads: &HashMap<Uuid, Uuid>,
    tz: &Tz,
    today: NaiveDate,
) -> ItemView
where
    Tz::Offset: std::fmt::Display,
{
    let (tone, here) = match m.kind {
        MarkKind::WaitingHere => (RED, true),
        MarkKind::WaitingToArrive => match statement_kind(&m.event_types) {
            StatementKind::AllergyLine | StatementKind::Record => (RED, false),
            StatementKind::Note
            | StatementKind::AllergyNone
            | StatementKind::MedicationLine
            | StatementKind::DemographicEntry => (AMBER, false),
        },
        MarkKind::Arrived => (HISTORY, true),
        MarkKind::Left => (HISTORY, false),
    };
    ItemView {
        key: mark_key(m),
        tone,
        words: mark_words(m, tz, today),
        settle: (m.kind == MarkKind::WaitingToArrive).then(|| {
            "Someone who may countersign finds it at the front door, under \"Moves waiting for a \
             second signature\"."
                .into()
        }),
        // Free text could name the allergen, or the other patient, before the entry is here.
        reason: (m.kind != MarkKind::WaitingToArrive).then(|| m.reason.clone()),
        move_id: Some(m.move_id.to_string()),
        can_withdraw: m.kind == MarkKind::WaitingHere,
        show_at_front_door: matches!(m.kind, MarkKind::WaitingHere | MarkKind::WaitingToArrive),
        go_to: if here {
            ids(&m.events, threads)
        } else {
            vec![]
        },
        go_to_label: "Go to the entry",
    }
}

/// When what mark `m` tells of happened here: its second signature, or else the move. Pure.
fn mark_at(m: &Mark) -> DateTime<Utc> {
    m.countersigned
        .as_ref()
        .map_or(m.recorded_at, |c| c.in_effect_at)
}

/// When what an exception mark tells of happened: the withdrawal, or else the move. Pure.
fn exception_at(m: &ExceptionMark) -> DateTime<Utc> {
    m.withdrawn
        .as_ref()
        .map_or(m.recorded_at, |w| w.recorded_at)
}

/// Who may withdraw an uncounted arrival, and where, for a reader who is offered no button. A mover
/// this node cannot name cannot be picked in who's here on it either, so that way is not told. Pure.
fn uncounted_settle(mover: Option<&str>) -> String {
    let here = mover.map_or("", |_| ", when named under \"Who's here?\"");
    format!(
        "It can be withdrawn by {}{here}, or by somebody who may countersign, at the front door \
         under \"Moves waiting for a second signature\".",
        mover_words(mover)
    )
}

/// Exception mark `m` as an item, at the node's clock `now`; `is_mover`: the person named in who's
/// here made the move. Only they are offered Withdraw on an uncounted arrival (#1311 ruling 3).
/// Pure.
fn exception_item<Tz: TimeZone>(
    m: &ExceptionMark,
    threads: &HashMap<Uuid, Uuid>,
    is_mover: bool,
    now: DateTime<Utc>,
    tz: &Tz,
) -> ItemView
where
    Tz::Offset: std::fmt::Display,
{
    let undone = if now - exception_at(m) <= UNDONE_IS_NEWS_FOR {
        AMBER
    } else {
        HISTORY
    };
    let (tone, can_withdraw, settle) = match m.kind {
        ExceptionKind::Declined | ExceptionKind::Returned | ExceptionKind::TakenBack => {
            (undone, false, None)
        }
        ExceptionKind::ArrivedUncounted if is_mover => (RED, true, None),
        ExceptionKind::ArrivedUncounted => {
            (RED, false, Some(uncounted_settle(m.mover_name.as_deref())))
        }
        ExceptionKind::LeftUncounted => (
            RED,
            false,
            Some(
                "Somebody who may countersign can settle it at the front door, under \"Moves \
                 waiting for a second signature\"."
                    .into(),
            ),
        ),
    };
    ItemView {
        key: exception_key(m),
        tone,
        words: exception_words(m, tz, now.with_timezone(tz).date_naive()),
        settle,
        // Written about the other chart's patient (ADR-0125); the floor does not send it either.
        reason: (m.kind != ExceptionKind::TakenBack).then(|| m.reason.clone()),
        move_id: Some(m.move_id.to_string()),
        can_withdraw,
        show_at_front_door: m.kind == ExceptionKind::LeftUncounted
            || (m.kind == ExceptionKind::ArrivedUncounted && !is_mover),
        go_to: if m.kind.names_events() {
            ids(&m.events, threads)
        } else {
            vec![]
        },
        go_to_label: "Go to the entry",
    }
}

/// Note `c` as an item, with when its newest part in trouble was recorded; `None` while its
/// signatures are all well. One item however many parts are in trouble: the note itself says
/// which. It is named by its first line on the page, as a screen reader hears it. Pure.
fn note_item<Tz: TimeZone>(c: &CompoundNote, tz: &Tz) -> Option<(DateTime<Utc>, ItemView)>
where
    Tz::Offset: std::fmt::Display,
{
    let troubled = c.parts().iter().filter(|p| in_trouble(p));
    let at = troubled.map(|p| p.recorded_at).max()?;
    let lead = if c.is_orphan() { ORPHAN_LEAD } else { "" };
    let (_, spoken) = face_line(&c.parts()[0], lead, tz);
    let item = ItemView {
        go_to: c.parts().iter().map(|p| p.event_id.to_string()).collect(),
        go_to_label: "Go to the note",
        ..plain_item(
            format!("note:{}", c.root()),
            format!("A note's signatures are not all well: {spoken}."),
        )
    };
    Some((at, item))
}

/// An amber item that is no move and leads nowhere. Pure.
fn plain_item(key: String, words: String) -> ItemView {
    ItemView {
        key,
        tone: AMBER,
        words,
        settle: None,
        reason: None,
        move_id: None,
        can_withdraw: false,
        show_at_front_door: false,
        go_to: vec![],
        go_to_label: "Go to the entry",
    }
}

/// What the light and its panel show for `read`, in zone `tz`. Pure.
pub(crate) fn status_view<Tz: TimeZone>(read: &StatusRead, tz: &Tz) -> RecordStatusView
where
    Tz::Offset: std::fmt::Display,
{
    let today = read.now.with_timezone(tz).date_naive();
    let marks = read
        .marks
        .iter()
        .map(|m| (mark_at(m), mark_item(m, &read.threads, tz, today)));
    let exceptions = read.exceptions.iter().map(|m| {
        let is_mover = read.claims_moves.contains(&m.move_id);
        let item = exception_item(m, &read.threads, is_mover, read.now, tz);
        (exception_at(m), item)
    });
    let grouped = compounds(read.notes.notes.clone());
    let notes = grouped.iter().filter_map(|c| note_item(c, tz));
    // No time is known for a note that cannot be read, so its line goes last.
    let unshown = read.notes.unshown.sentence().map(|words| {
        (
            DateTime::<Utc>::MIN_UTC,
            plain_item("notes-unshown".into(), words),
        )
    });
    let mut items: Vec<(DateTime<Utc>, ItemView)> = marks
        .chain(exceptions)
        .chain(notes)
        .chain(unshown)
        .collect();
    items.sort_by_key(|(at, item)| (item.tone != RED, Reverse(*at)));
    let (moved, attention): (Vec<ItemView>, Vec<ItemView>) = items
        .into_iter()
        .map(|(_, item)| item)
        .partition(|item| item.tone == HISTORY);
    let count = attention.len();
    RecordStatusView {
        // Red stands first, so the first item's tone is the worst one's.
        state: match attention.first() {
            _ if read.in_doubt => "unknown",
            Some(worst) => worst.tone,
            None => "green",
        },
        count,
        spoken: match count {
            _ if read.in_doubt => "Record status: could not be read".into(),
            0 => "Record status: nothing outstanding".into(),
            1 => "Record status: 1 thing needs attention".into(),
            n => format!("Record status: {n} things need attention"),
        },
        doubt: read.in_doubt.then_some(
            "A link of this record is in doubt, so the linked charts' entries were not looked at.",
        ),
        attention,
        moved,
        tags: holding(&read.marks, &read.exceptions)
            .flat_map(|(item, events)| {
                let tag = move |id| TagView {
                    id,
                    item: item.clone(),
                };
                ids(events, &read.threads).into_iter().map(tag)
            })
            .collect(),
        // Of several, the newest: the first of them in the panel.
        allergy_alert: read
            .marks
            .iter()
            .filter(|m| {
                m.kind == MarkKind::WaitingToArrive
                    && statement_kind(&m.event_types) == StatementKind::AllergyLine
            })
            .min_by_key(|m| Reverse(m.recorded_at))
            .map(|m| AlertView {
                text: "An allergy line is waiting to be moved here from another patient's chart.",
                item: mark_key(m),
            }),
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
