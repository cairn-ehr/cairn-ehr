//! What the move sheet says of a statement, as fixed words (reattribution slice 5c-2, #1302):
//! what each event in it is, what the person did to it, and why it cannot move. Pure.
//!
//! The entry's own text (a note, an allergy, a drug) is a person's and never comes through here
//! as part of a sentence: `sheet_view.rs` keeps it in a field of its own. The one function that
//! words it, [`medication_words`], gives a string of its own too; it lives here so that the mover
//! (the move sheet) and the countersigner (`countersign_tray/medication.rs`) sign for the same
//! words.
use crate::reattribution::marks_view::mover_words;
use cairn_gui_tab_medications::view::MedListRowView;
use cairn_node::reattribution_marks::StatementKind;
use cairn_node::reattribution_sheet::{Cannot, Held};
use chrono::{DateTime, Utc};
use uuid::Uuid;

/// What an event of a type this build cannot name is called; [`known`] is this test.
const UNKNOWN: (&str, &str) = ("another entry", "changed it");

/// What one event is, and what the person who made it did. One row per type the sheet lists, so
/// the two cannot name different sets.
const ACTS: &[(&str, &str, &str)] = &[
    ("clinical.note-attestation", "a signature", "signed it"),
    (
        "clinical.allergy-none",
        "a “none known” statement",
        "wrote it",
    ),
    ("clinical.allergy-retraction", "a withdrawal", "withdrew it"),
    ("clinical.allergy-challenge", "a de-label", "de-labelled it"),
    ("clinical.medication-cessation", "a stop", "stopped it"),
    (
        "clinical.medication-dose-change",
        "a dose change",
        "changed its dose",
    ),
    (
        "clinical.medication-dose-correction",
        "a dose correction",
        "corrected its dose",
    ),
    ("clinical.medication-withhold", "a hold", "withheld it"),
    (
        "clinical.medication-withhold-release",
        "a release",
        "released it",
    ),
    (
        "clinical.medication-attestation",
        "a signature",
        "signed it",
    ),
    ("clinical.medication-coding", "a drug code", "coded it"),
    (
        "clinical.medication-coding-correction",
        "a corrected drug code",
        "corrected its code",
    ),
    (
        "clinical.medication-set-aside",
        "a version set aside",
        "set a version of it aside",
    ),
    (
        "clinical.medication-set-aside-checked",
        "a check of a version",
        "checked a version of it",
    ),
    (
        "clinical.medication-given",
        "a dose recorded as given",
        "recorded a dose as given",
    ),
    (
        "clinical.medication-given-retraction",
        "a dose struck out",
        "struck out a dose",
    ),
];

fn act(e: &Held) -> (&'static str, &'static str) {
    let name = e.event_type.trim_end_matches(".asserted");
    if let Some((_, what, did)) = ACTS.iter().find(|(t, ..)| *t == name) {
        return (what, did);
    }
    match (name, e.begins) {
        ("clinical.note", false) => ("an addition", "added to it"),
        ("clinical.allergy", false) => ("a correction", "corrected it"),
        ("clinical.medication", false) => ("a restored version", "restored a version of it"),
        (_, true) => ("the entry itself", "wrote it"),
        // A type a newer build of the node knows: said plainly, never dropped.
        _ => UNKNOWN,
    }
}

/// "a dose recorded as given", "the entry itself". Pure.
pub(crate) fn what(e: &Held) -> &'static str {
    act(e).0
}

/// This build can name `e`: false exactly when [`what`] says "another entry". Such an event is
/// never countersigned for in the window. Pure.
pub(crate) fn known(e: &Held) -> bool {
    act(e) != UNKNOWN
}

/// When `e` happened, as the chart's own lists say it: a dose's time GIVEN, which the medication
/// list shows and which may be hours before it was charted; anything else's time recorded. Pure.
pub(crate) fn said_at(e: &Held) -> DateTime<Utc> {
    e.given.unwrap_or(e.at)
}

/// A medication line's words: one string per row of the list that stands for one of `threads`,
/// "{drug}, {dose}", with its state unless current. A person's text. Pure.
pub(crate) fn medication_words(threads: &[Uuid], rows: &[MedListRowView]) -> Vec<String> {
    let on = |r: &&MedListRowView| {
        r.threads
            .iter()
            .any(|t| threads.iter().any(|s| s.to_string() == *t))
    };
    let state = |r: &MedListRowView| match r.status_label.as_str() {
        "current" => String::new(),
        other => format!(" ({other})"),
    };
    rows.iter()
        .filter(on)
        .map(|r| format!("{}, {}{}", r.primary, r.dose_cell, state(r)))
        .collect()
}

/// `e` is the stop that giving a stat order signed with the dose (`Held::completes`, db/082): one
/// press of *Given*, and nobody pressed *Stop*. It is not said as an act of its own, and it stays
/// unsaid after the dose is struck out, when that stop no longer stands. Pure.
pub(crate) fn completed_by_a_dose(e: &Held, events: &[Held]) -> bool {
    events.iter().any(|dose| dose.completes == Some(e.id))
}

/// "You stopped it and signed it.", from the events the person has a hand in; `None` when they
/// have none. Somebody else's words they signed say so, not that they wrote them. Pure.
pub(crate) fn you_did(events: &[Held]) -> Option<String> {
    let mut did: Vec<&str> = vec![];
    let acts = events.iter().filter(|e| !completed_by_a_dose(e, events));
    for e in acts.filter(|e| e.wrote || e.signed) {
        let verb = if e.wrote { act(e).1 } else { "signed it" };
        if !did.contains(&verb) {
            did.push(verb);
        }
    }
    let last = did.pop()?;
    Some(match did.is_empty() {
        true => format!("You {last}."),
        false => format!("You {} and {last}.", did.join(", ")),
    })
}

/// Everybody else in `e`, named; empty when it is the person's alone. An event nobody here can
/// name, and they have no hand in, is somebody's all the same. Pure.
pub(crate) fn others(e: &Held) -> Vec<String> {
    if e.others.is_empty() && !e.wrote && !e.signed {
        return vec![mover_words(None)];
    }
    e.others.iter().map(|n| mover_words(n.as_deref())).collect()
}

/// Why a statement cannot move now, and what settles it. Pure.
pub(crate) fn cannot_words(c: Cannot) -> &'static str {
    match c {
        Cannot::Waiting => {
            "It already waits to be moved. To change that, withdraw the move first: the light \
             beside the patient's name lists it."
        }
        Cannot::Uncounted => {
            "It came from another patient's chart with no second signature that counts. Settle \
             that first: the light beside the patient's name lists it."
        }
        Cannot::Reconciled => {
            "It is recorded as the same drug as another line: separate them first, at the node's \
             command line."
        }
        Cannot::Adding => {
            "Somebody is adding to it now. It can move once that is signed or discarded."
        }
        Cannot::Unreadable => "Part of it cannot be read on this node.",
    }
}

/// Why a statement is not the person's to take along. Pure.
pub(crate) fn not_theirs(events: &[Held]) -> &'static str {
    let mut begins = events.iter().filter(|e| e.begins).peekable();
    if begins.peek().is_none() {
        "How it began cannot be read here."
    } else if begins.all(|e| e.wrote) {
        "You began it more than 24 hours ago, or at another node."
    } else {
        "Somebody else began it."
    }
}

/// What an entry is called on the sheet. Pure.
pub(crate) fn kind_words(kind: StatementKind) -> &'static str {
    match kind {
        StatementKind::Note => "Note",
        StatementKind::AllergyLine => "Allergy list entry",
        StatementKind::AllergyNone => "“None known” statement",
        StatementKind::MedicationLine => "Medication",
        StatementKind::DemographicEntry | StatementKind::Record => "Entry",
    }
}
