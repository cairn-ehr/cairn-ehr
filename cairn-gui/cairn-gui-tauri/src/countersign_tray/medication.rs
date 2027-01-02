//! A medication line in the countersigner's tray (reattribution slice 5c-3, #1302): may it be
//! countersigned, and how it is drawn. Pure; the group's read gives it the move sheet's read of
//! the line's statement and the medication list's rows.
//!
//! On paper the second signer reads the line on the chart, and the slip lists what else moves with
//! it. So the line is drawn in the move sheet's own words (the mover and the countersigner sign
//! for the same ones), and every event of the move is then NAMED, not shown in full: what it is,
//! when, and who. For medication lines that naming counts as shown (ADR-0124 decision 6 asks for
//! "drawn" of notes and allergy lines); the price is that an earlier dose, a superseded signature
//! or a drug code is not seen (#1501).
use super::detail::DrawnPart;
use super::view::{CHANGED, NOT_READABLE, NOT_SHOWN};
use crate::reattribution::marks_view::mover_words;
use crate::reattribution::sheet_words::{
    cannot_words, completed_by_a_dose, known, medication_words, what,
};
use cairn_gui_tab_medications::view::MedListRowView;
use cairn_node::note::view::instant;
use cairn_node::reattribution_sheet::{Cannot, Held, Statement};
use chrono::{NaiveDate, TimeZone};
use std::collections::HashSet;
use uuid::Uuid;

/// Above the named lines.
#[allow(dead_code)] // worded by the group's read in Task 4
pub const NAMED_LEAD: &str = "In this move, named here and not shown in full:";
/// An event may have no attester, so this is not "someone not enrolled at this node".
pub const NOBODY_NAMED: &str = "nobody this node can name";

/// May the move of this line be countersigned? **Pure.** The first failure wins, and gives the
/// sentence:
/// 1. every event of the move is held here and can be opened: nobody signs for what cannot be
///    read;
/// 2. the statement those events belong to now is the move's set (order does not matter): what
///    was added or taken since the move was filed is not what the mover signed for;
/// 3. the statement was read, a row of the list stands for it, and this build can name every
///    event: nothing is signed for unseen, or as "another entry";
/// 4. no row that stands for it carries another line's thread: such a row is two lines recorded
///    as one drug, and its words may be the other line's.
#[allow(dead_code)] // called by the group's read in Task 4
pub fn medication_verdict(
    move_events: &[Uuid],
    statement_now: &[Uuid],
    line: Option<&Statement>,
    rows: &[MedListRowView],
    all_held_readable: bool,
) -> Result<(), &'static str> {
    if !all_held_readable {
        return Err(NOT_READABLE);
    }
    let set = |ids: &[Uuid]| ids.iter().copied().collect::<HashSet<Uuid>>();
    if set(statement_now) != set(move_events) {
        return Err(CHANGED);
    }
    let Some(line) = line else {
        return Err(NOT_SHOWN);
    };
    let threads: Vec<String> = line.threads.iter().map(Uuid::to_string).collect();
    let mut standing = rows
        .iter()
        .filter(|r| r.threads.iter().any(|t| threads.contains(t)))
        .peekable();
    if standing.peek().is_none() || !line.events.iter().all(known) {
        return Err(NOT_SHOWN);
    }
    if standing.any(|r| r.threads.iter().any(|t| !threads.contains(t))) {
        return Err(cannot_words(Cannot::Reconciled));
    }
    Ok(())
}

/// Who is on `e`, joined with "and". The sheet is read so that `others` holds everybody; its
/// `wrote` and `signed` are not looked at. **Pure.**
fn who(e: &Held) -> String {
    if e.others.is_empty() {
        return NOBODY_NAMED.to_string();
    }
    let names: Vec<String> = e.others.iter().map(|n| mover_words(n.as_deref())).collect();
    names.join(" and ")
}

/// The line drawn: the rows' words, then one line per event of the move, oldest first, the
/// beginning included. The stop a given stat dose signed has none (`completed_by_a_dose`): it
/// is named through its dose. **Pure.**
#[allow(dead_code)] // called by the group's read in Task 4
pub fn medication_drawing<Tz: TimeZone>(
    line: &Statement,
    rows: &[MedListRowView],
    tz: &Tz,
    today: NaiveDate,
) -> (Vec<DrawnPart>, Vec<String>)
where
    Tz::Offset: std::fmt::Display,
{
    let parts = medication_words(&line.threads, rows)
        .into_iter()
        .map(|text| DrawnPart {
            when: String::new(),
            byline: String::new(),
            text,
            earlier: vec![],
        })
        .collect();
    let named = line
        .events
        .iter()
        .filter(|e| !completed_by_a_dose(e, &line.events))
        .map(|e| {
            let (what, who) = (what(e), who(e));
            match e.given {
                Some(given) => format!("{what} {}, {who}", instant(given, tz, today)),
                None => format!("{what}, recorded here {}, {who}", instant(e.at, tz, today)),
            }
        })
        .collect();
    (parts, named)
}

#[cfg(test)]
#[path = "medication_tests.rs"]
mod tests;
