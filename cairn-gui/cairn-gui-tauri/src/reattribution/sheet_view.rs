//! The move sheet's contents (reattribution slice 5c-2, #1302, ADR-0127): which entries are
//! offered, which are ticked, and what stays and why. Pure; `sheet.rs` reads what it is given.
//!
//! On paper: the sheets in one's own hand lie on top, the ones written just now first. What was in
//! the folder before stays in it.
//!
//! - **Offered** is a statement the person BEGAN in the last 24 h at this node
//!   (`Statement::begun_by_them`), and the one entry *Move* was pressed on, whoever began it.
//! - **Ticked** are the entries of ONE opening of the chart: the latest in which they did anything
//!   here, whether or not it left something that can move. They may only have stopped what somebody
//!   else began, or signed it, or what they wrote may be unsigned or moved already. Were any of
//!   those skipped, *Wrong chart?* would tick the correct note written before the mistake. An
//!   entry pressed by name is ticked alone.
//! - **Stays** is everything else of theirs, each with its reason: nothing is left behind without
//!   a word.
//!
//! A person's text (a note, an allergy, a drug) is always a string of its own in `lines`.
use super::sheet_words::{cannot_words, kind_words, not_theirs, others, what, you_did};
use crate::allergy_pane::AllergyPane;
use crate::openings::{Span, Spans};
use cairn_gui_tab_medications::view::MedListRowView;
use cairn_node::note::read::NoteRow;
use cairn_node::note::view::instant;
use cairn_node::reattribution_marks::{statement_kind, StatementKind};
use cairn_node::reattribution_sheet::{Sheet, Statement};
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use uuid::Uuid;

/// Everything the sheet is drawn from.
pub struct SheetRead {
    /// Who the terminal says is here; `None` for nobody named.
    pub person: Option<String>,
    /// *Move* was pressed on one entry (`Statement::named`), rather than *Wrong chart?*.
    pub one_entry: bool,
    pub sheet: Sheet,
    pub spans: Spans,
    pub notes: Vec<NoteRow>,
    pub allergies: AllergyPane,
    pub medications: Vec<MedListRowView>,
    /// The person's unsigned work on these charts.
    pub unsigned: Vec<Unsigned>,
}

/// Work the person has written here and not signed: what it is, when they last worked on it, and
/// its words.
pub struct Unsigned {
    pub what: &'static str,
    pub at: DateTime<Utc>,
    pub text: String,
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct SheetView {
    /// The offered entries; the group with ticked ones first.
    pub groups: Vec<GroupView>,
    /// What does not move, and why.
    pub stays: Vec<StayView>,
    /// Sentences about the sheet as a whole.
    pub notices: Vec<&'static str>,
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct GroupView {
    pub heading: String,
    /// Offer *Tick these*: an opening whose entries are not ticked already.
    pub tick_these: bool,
    pub entries: Vec<EntryView>,
}

/// One entry: one tick, one move.
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct EntryView {
    /// Every event it holds now: sent back with the press, so a change since is seen.
    pub events: Vec<String>,
    pub head: String,
    /// Its words as the panes show them, each a person's text.
    pub lines: Vec<String>,
    /// What somebody else put into it, which moves too.
    pub also: Vec<String>,
    /// Asked before it can move: who received what it records as given.
    pub doses: Option<DoseView>,
    pub ticked: bool,
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct DoseView {
    pub question: String,
    pub answers: [AnswerView; 3],
}

/// One answer. Nothing is chosen for the clinician.
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct AnswerView {
    /// The wire word (`DoseReceivedBy::wire`).
    pub value: &'static str,
    pub label: &'static str,
    /// Why this answer keeps the line here, and what to do instead; `None` when it lets it move.
    pub stays: Option<&'static str>,
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct StayView {
    pub head: String,
    pub lines: Vec<String>,
    pub why: String,
    /// What the panes may know it by; empty when there is nothing to go to.
    pub go_to: Vec<String>,
}

pub const NOT_SIGNED: &str =
    "Not signed yet, so it stays here. Sign it, then tick it here, and it can move too.";
pub const NOBODY: &str = "Nobody is named at this terminal, so what you entered cannot be \
     listed. An entry's own Move button still moves that entry.";
pub const NOT_ON_IT: &str = "The entry you chose is not on this chart now.";
pub const CHOSEN_STAYS: &str = "The entry you chose cannot move now: why is below.";
pub const NOTHING: &str = "Nothing you entered on this chart in the last 24 hours can move.";
pub const UNTIMED: &str = "This workstation slept, or its clock was changed, since this chart was \
     opened, so nothing is ticked for you.";
pub const UNREAD: &str = "Some entries on this chart cannot be read on this node, so part of what \
     you move may stay behind.";
/// Each answer's own "why not", after db/096's refusals.
const STAYS_GIVEN: &str = "It stays on this chart, where the dose was given. If it is still \
     current, stop it here and chart it afresh on the other chart.";
const STAYS_UNKNOWN: &str = "It stays on this chart, where the dose must stay visible. If it is \
     still current, stop it here and chart it afresh on the other chart.";

const ANSWERS: [AnswerView; 3] = [
    AnswerView {
        value: "destination",
        label: "the patient on the other chart",
        stays: None,
    },
    AnswerView {
        value: "source",
        label: "this patient",
        stays: Some(STAYS_GIVEN),
    },
    AnswerView {
        value: "unknown",
        label: "not known",
        stays: Some(STAYS_UNKNOWN),
    },
];

/// The words of a note are shown short: enough to know it by.
const SHORT: usize = 120;

fn short(text: &str) -> String {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match one_line.char_indices().nth(SHORT) {
        Some((end, _)) => format!("{}…", &one_line[..end]),
        None => one_line,
    }
}

/// How the sheet words times: in the terminal's zone, today's without the day.
struct Clock<'a, Tz: TimeZone> {
    tz: &'a Tz,
    today: NaiveDate,
}

impl<Tz: TimeZone> Clock<'_, Tz>
where
    Tz::Offset: std::fmt::Display,
{
    fn at(&self, t: DateTime<Utc>) -> String {
        instant(t, self.tz, self.today)
    }
}

/// What each event of `st` is called, so nothing else need look.
fn kind_of(st: &Statement) -> StatementKind {
    let types: Vec<String> = st.events.iter().map(|e| e.event_type.clone()).collect();
    statement_kind(&types)
}

/// The statement's words, as the panes show them: every part of a note, every line an allergy
/// statement stands as (one statement may be two current lines), a medication's row. Empty when no
/// pane shows it.
fn words_of(st: &Statement, read: &SheetRead) -> Vec<String> {
    let holds = |id: &str| st.events.iter().any(|e| e.id.to_string() == id);
    let a = &read.allergies;
    let lines = [
        &a.drug_allergies,
        &a.other_allergies,
        &a.adverse_effects,
        &a.historical,
    ];
    let lines = lines.into_iter().flatten().map(|l| (&l.event_id, &l.text));
    let none = a.standing_none.iter().chain(&a.previously_none);
    let none = none.map(|n| (&n.event_id, &n.text));
    let struck = a.entered_in_error.iter().map(|e| (&e.event_id, &e.text));
    let mut out: Vec<String> = match kind_of(st) {
        // The read is newest first; a note reads as it was written.
        StatementKind::Note => {
            let parts = read.notes.iter().rev();
            let parts = parts.filter(|n| st.events.iter().any(|e| e.id == n.event_id));
            parts.map(|n| short(&n.text)).collect()
        }
        StatementKind::MedicationLine => {
            let on = |r: &&MedListRowView| {
                r.threads
                    .iter()
                    .any(|t| st.threads.iter().any(|s| s.to_string() == *t))
            };
            let rows = read.medications.iter().filter(on);
            let state = |r: &MedListRowView| match r.status_label.as_str() {
                "current" => String::new(),
                other => format!(" ({other})"),
            };
            rows.map(|r| format!("{}, {}{}", r.primary, r.dose_cell, state(r)))
                .collect()
        }
        _ => {
            let mine = lines.chain(none).chain(struck).filter(|(id, _)| holds(id));
            mine.map(|(_, text)| text.clone()).collect()
        }
    };
    out.dedup();
    out
}

/// "Note 14:02", or, for what no pane shows, that too.
fn head_of<Tz: TimeZone>(st: &Statement, lines: &[String], clock: &Clock<'_, Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let head = format!("{} {}", kind_words(kind_of(st)), clock.at(st.placed_at));
    match lines.is_empty() {
        true => format!("{head}, not shown on this chart's lists"),
        false => head,
    }
}

/// What others put into it, one line each: "a dose recorded as given 14:10, Nurse B".
fn also<Tz: TimeZone>(st: &Statement, clock: &Clock<'_, Tz>) -> Vec<String>
where
    Tz::Offset: std::fmt::Display,
{
    let theirs = st.events.iter().map(|e| (e, others(e)));
    theirs
        .filter(|(_, who)| !who.is_empty())
        .map(|(e, who)| format!("{} {}, {}", what(e), clock.at(e.at), who.join(" and ")))
        .collect()
}

fn doses<Tz: TimeZone>(st: &Statement, clock: &Clock<'_, Tz>) -> Option<DoseView>
where
    Tz::Offset: std::fmt::Display,
{
    let given = st.events.iter().filter(|e| st.doses.contains(&e.id));
    let times: Vec<String> = given.map(|e| clock.at(e.at)).collect();
    let question = match times.as_slice() {
        [] => return None,
        [one] => format!("Who received the dose recorded as given {one}?"),
        many => format!(
            "Who received the doses recorded as given {}? Answer for all of them together: if \
             they were not all given to one patient, choose “not known”.",
            many.join(", ")
        ),
    };
    Some(DoseView {
        question,
        answers: ANSWERS,
    })
}

fn known_by(st: &Statement) -> Vec<String> {
    let ids = st.events.iter().map(|e| &e.id).chain(&st.threads);
    ids.map(Uuid::to_string).collect()
}

/// The opening whose entries are ticked: the latest in which they did anything here (module doc).
/// `None` when they did nothing in any opening known here.
///
/// A note they started counts when it was started (`placed_at`), when it was last typed in and when
/// it was signed: on the later visit they were at work here too, and nothing of that visit is
/// theirs to take, so nothing is ticked. Opening a chart puts this terminal's draft back in the
/// editor, so the later visit may hold nothing but a few more words in it.
fn latest_used(read: &SheetRead) -> Option<&Span> {
    let statements = &read.sheet.statements;
    let begun = statements.iter().filter(|s| s.begun_by_them());
    let acts = statements.iter().flat_map(|s| &s.events);
    let acts = acts.filter(|e| e.fresh && (e.wrote || e.signed));
    let times: Vec<DateTime<Utc>> = begun
        .map(|s| s.placed_at)
        .chain(acts.flat_map(|e| [Some(e.at), e.ended]).flatten())
        .chain(read.sheet.gone.iter().copied())
        .chain(read.unsigned.iter().map(|u| u.at))
        .collect();
    let holds_any = |s: &&Span| times.iter().any(|t| s.holds(*t));
    read.spans.known.iter().find(holds_any)
}

/// The sheet as the window draws it, in zone `tz`. Pure.
pub fn sheet_view<Tz: TimeZone>(read: &SheetRead, tz: &Tz) -> SheetView
where
    Tz::Offset: std::fmt::Display,
{
    let today = read.sheet.now.with_timezone(tz).date_naive();
    let clock = Clock { tz, today };
    let chosen = read.sheet.statements.iter().find(|s| s.named);
    let (offered, mut stay): (Vec<&Statement>, Vec<&Statement>) = read
        .sheet
        .statements
        .iter()
        .partition(|s| s.cannot.is_none() && (s.named || s.begun_by_them()));
    let entry = |st: &Statement, ticked: bool| {
        let lines = words_of(st, read);
        EntryView {
            events: st.events.iter().map(|e| e.id.to_string()).collect(),
            head: head_of(st, &lines, &clock),
            lines,
            also: also(st, &clock),
            doses: doses(st, &clock),
            ticked,
        }
    };

    stay.sort_by_key(|s| !s.named); // the chosen one first (a stable sort)

    let ticked_span = latest_used(read).filter(|_| !read.one_entry);
    let who = read.person.as_deref().unwrap_or_default();
    let mut groups: Vec<GroupView> = vec![];
    let (named, mut rest): (Vec<&Statement>, Vec<&Statement>) =
        offered.into_iter().partition(|s| s.named);
    if let Some(st) = named.first() {
        groups.push(GroupView {
            heading: "The entry you chose".into(),
            tick_these: false,
            entries: vec![entry(st, true)],
        });
    }
    for span in &read.spans.known {
        let (here, others): (Vec<_>, Vec<_>) =
            rest.into_iter().partition(|s| span.holds(s.placed_at));
        rest = others;
        if here.is_empty() {
            continue;
        }
        let ticked = ticked_span == Some(span);
        groups.push(GroupView {
            heading: format!(
                "Entered by {who} when this chart was open from {}",
                clock.at(span.from)
            ),
            tick_these: !ticked,
            entries: here.into_iter().map(|s| entry(s, ticked)).collect(),
        });
    }
    if !rest.is_empty() {
        groups.push(GroupView {
            heading: format!("Entered by {who} at other times in the last 24 hours"),
            tick_these: false,
            entries: rest.into_iter().map(|s| entry(s, false)).collect(),
        });
    }

    let stays = stay.into_iter().map(|st| {
        let lines = words_of(st, read);
        let theirs = match st.begun_by_them() || st.named {
            true => None,
            false => Some((you_did(&st.events), not_theirs(&st.events))),
        };
        let (did, not) = theirs.map_or((None, None), |(d, n)| (d, Some(n)));
        // What cannot be read says only that: how it began is not known to have been looked at.
        let why = [did.as_deref(), st.cannot.map(cannot_words).or(not)];
        StayView {
            head: head_of(st, &lines, &clock),
            lines,
            why: why.into_iter().flatten().collect::<Vec<_>>().join(" "),
            go_to: known_by(st),
        }
    });
    let unsigned = read.unsigned.iter().map(|u| StayView {
        head: u.what.into(),
        lines: vec![short(&u.text)],
        why: NOT_SIGNED.into(),
        go_to: vec![],
    });
    let stays: Vec<StayView> = stays.chain(unsigned).collect();

    let ticked_any = groups.iter().flat_map(|g| &g.entries).any(|e| e.ticked);
    let notices = [
        (read.one_entry && chosen.is_none(), NOT_ON_IT),
        (chosen.is_some_and(|s| s.cannot.is_some()), CHOSEN_STAYS),
        (read.person.is_none(), NOBODY),
        (read.person.is_some() && groups.is_empty(), NOTHING),
        (
            !ticked_any && !groups.is_empty() && read.spans.some_untimed,
            UNTIMED,
        ),
        (read.sheet.unread > 0, UNREAD),
    ];
    SheetView {
        groups,
        stays,
        notices: notices.into_iter().filter(|n| n.0).map(|n| n.1).collect(),
    }
}

#[cfg(test)]
#[path = "sheet_view_tests.rs"]
mod tests;
