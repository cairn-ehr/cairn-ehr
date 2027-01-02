//! "Withdraw the move" on a record's status (reattribution slice 5c-1, #1302), for a statement of
//! any kind.
//!
//! On paper: the person who clipped a "to be moved" slip on a sheet tears it up. Two moves can be
//! withdrawn from the chart on screen, and no other ([`withdrawable`]):
//!
//! - one WAITING on it for a second signature: nothing has moved, and the statement stays;
//! - one that ARRIVED on it without a second signature that counts: the statement goes back.
//!
//! The second undoes a move that is in effect, and the undo sends back only the events the move
//! named (db/093). Whatever was added on this chart since was signed here and would stay: a stat
//! dose given since would be parted from its order, the order would read as still to be given on
//! the other chart, and the patient could be given the dose twice (#1490). So an arrival that has
//! grown is refused ([`grown`]), and so is one whose statement cannot be read here. It is refused
//! too while somebody is still writing an addition to it, or a medication line that refers to it:
//! left behind, neither could be signed ([`being_written`]).
//!
//! KNOWN GAPS. In these cases the withdraw still goes ahead, and something stays behind (#1490). A
//! check in the database door would close the first three for every client. The door makes none
//! today, so a withdraw from the command line or straight at the door is refused for none of what
//! this file checks either (#1490):
//!
//! - an addition this node HOLDS but cannot open: db/095 and db/096 leave it out of the statement,
//!   so nothing seems to have been added. If it is a dose, the order goes back alone;
//! - a medication line reconciled with another line since it arrived: that adds no event to the
//!   line, and the line goes back alone, so one "same drug" group then spans two patients' charts;
//! - anything recorded, or begun and not signed, between the check and the act, which are two
//!   transactions because the key is asked for in between;
//!
//! and two that no check in this node's door can see:
//!
//! - what was recorded, or is being written, on this chart at ANOTHER node and has not reached this
//!   one. A recorded event arrives later and stays on this chart; unsigned work never travels;
//! - words typed at a terminal that has not saved them here yet.
//!
//! Nor does a sensitivity grade given to a medication THREAD go back with its line: it is a statement
//! about the chart it was signed on. Any move has this gap, not only a withdraw (#1492).
//!
//! The steps, every verdict before the key is asked for (pinned by `the_order_of_steps`): the chart
//! on screen, fixture mode, a readable id, [`withdrawable`], the key, the act. WHO may withdraw is
//! the database door's decision (db/094), not this file's.
//!
//! The front door's tray makes the same two checks before it declines a move already in effect
//! (`countersign_tray/decline.rs`, slice 5c-3), so they answer [`Since`], which each caller words
//! for where it stands.
use super::move_entries::{led, not_known, read_failed, FIXTURE};
use crate::countersign_tray::event_types;
use crate::funnel::view::{ErrorView, Recorded};
use crate::link::judgement_view::{refused, stale};
use crate::notes::NoteSignReport;
use crate::signer::Credential;
use crate::state::{AppState, Now};
use crate::write_failure::{key_locked, node_cannot_write};
use cairn_event::medication::given::GIVEN_EVENT_TYPE;
use cairn_node::chart_link::Reviewer;
use cairn_node::db_diagnosis::{commit_outcome_unknown_event, LocalDbFault};
use cairn_node::medication::draft::{read_draft_lines, writer_drafts};
use cairn_node::medication::snapshot::in_snapshot;
use cairn_node::note::draft::open_drafts;
use cairn_node::patient::person::person_charts;
use cairn_node::reattribution_exception_marks::{exception_marks, ExceptionKind};
use cairn_node::reattribution_followup::withdraw_move;
use cairn_node::reattribution_marks::{marks, statement_kind, MarkKind, StatementKind};
use tokio_postgres::Transaction;
use uuid::Uuid;

/// The move id the webview sent is not a move this chart can withdraw now.
pub const NOT_WAITING: &str =
    "That move is not waiting on this chart now. The list has been read again.";
/// The lead of a withdraw that filed nothing.
const NOT_WITHDRAWN: &str = "Not withdrawn: ";
/// A dose was given on this chart since the statement arrived.
pub const DOSE_SINCE: &str = "A dose was recorded on this chart since. Withdrawing would leave it \
                              behind. Ask whoever runs the node.";
/// Anything else was added to it here since.
pub const ADDED_SINCE: &str = "Something was added to it on this chart since. Withdrawing would \
                               leave it behind. Ask whoever runs the node.";
/// Somebody's addition to the note is open on this chart or one linked to it, not signed. Only a discard helps: signed,
/// it is part of the statement, and the refusal is [`ADDED_SINCE`].
pub const BEING_ADDED_TO: &str = "Someone is still writing an addition to it, on this chart \
                                  or one linked to it. Withdrawing would leave that behind. Ask them to discard it: \
                                  once it is signed, the move cannot be withdrawn here.";
/// A medication line on this chart or one linked to it, not signed yet, is a version of the arrived line or restores
/// one of its versions. Only taking it off the list helps, as for an addition. ("Remove" is the
/// list's own word for that.)
pub const LINE_REFERS: &str = "Someone is still writing a medication line that refers to it, on \
                               this chart or one linked to it. Withdrawing would leave that behind. Ask them to \
                               remove it: once it is signed, the move cannot be withdrawn here.";
/// The statement cannot be read whole here, so nobody can say whether it grew.
pub const CANNOT_TELL: &str = "Whether anything was added to it since cannot be read here, so the \
                               move was not withdrawn. Ask whoever runs the node.";

/// What stands in the way of sending an arrived statement back: what the checks found, not yet
/// worded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Since {
    /// A dose was recorded on the chart it arrived on.
    Dose,
    /// Anything else was added to it there.
    Added,
    /// Someone's addition to it is open and not signed.
    BeingAddedTo,
    /// An unsigned medication line refers to it.
    LineRefers,
    /// The statement cannot be read whole here.
    CannotTell,
}

impl Since {
    /// The finding for the clinician who is looking at the chart it arrived on. Pure.
    fn on_this_chart(self) -> &'static str {
        match self {
            Since::Dose => DOSE_SINCE,
            Since::Added => ADDED_SINCE,
            Since::BeingAddedTo => BEING_ADDED_TO,
            Since::LineRefers => LINE_REFERS,
            Since::CannotTell => CANNOT_TELL,
        }
    }
}

/// A move that may be withdrawn from the chart on screen, as read before the key.
#[derive(Debug, Clone, Copy)]
struct Found {
    /// What the move is about, for the outcome's words.
    kind: StatementKind,
    /// It arrived here without a second signature that counts; otherwise it waits here.
    uncounted: bool,
}

/// The withdraw's outcome in the clinician's words. Pure.
fn outcome(result: anyhow::Result<Uuid>, found: Found) -> Result<NoteSignReport, ErrorView> {
    // An uncounted arrival never waited: what shows whether it went back is the entry itself.
    let (now, after) = if found.uncounted {
        (
            "has gone back to the other chart",
            "the entry is still here",
        )
    } else {
        ("stays on this chart", "it still waits")
    };
    match result {
        Ok(_) => Ok(NoteSignReport {
            text: format!("The move was withdrawn. {} {now}.", found.kind.words()),
            behind_the_record: None,
        }),
        Err(e) => match commit_outcome_unknown_event(&e) {
            Some(event) => Ok(NoteSignReport {
                text: not_known("the move was withdrawn", after, &e, event),
                behind_the_record: Some(Recorded::Unknown),
            }),
            None => Err(led(NOT_WITHDRAWN, &e)),
        },
    }
}

/// Why the uncounted arrival of `events` may not be withdrawn: the statement they belong to holds
/// an event the move did not name, or cannot be read. `None` when nothing more is seen in it, which
/// is not always proof that nothing was added (the module doc's KNOWN GAPS).
pub(crate) async fn grown(tx: &Transaction<'_>, events: &[Uuid]) -> anyhow::Result<Option<Since>> {
    let ids: Vec<String> = events.iter().map(Uuid::to_string).collect();
    // One row for each event; no statement, or none this node can read, is an empty array.
    let rows = tx
        .query(
            "SELECT ARRAY(SELECT x::text \
                            FROM cairn_reattribution_statement(e) s, unnest(s.events) x) \
               FROM unnest($1::text[]::uuid[]) e",
            &[&ids],
        )
        .await
        .map_err(|e| LocalDbFault::new("reading what was added since a move", e))?;
    let statements: Vec<Vec<String>> = rows.iter().map(|r| r.get(0)).collect();
    // A mark that names no event says as little as a statement that cannot be read.
    if statements.is_empty() || statements.iter().any(Vec::is_empty) {
        return Ok(Some(Since::CannotTell));
    }
    let added = statements
        .concat()
        .iter()
        .filter(|e| !ids.contains(e))
        .map(|e| e.parse())
        .collect::<Result<Vec<Uuid>, _>>()?;
    if added.is_empty() {
        return Ok(None);
    }
    let types = event_types(tx, &added).await?;
    Ok(Some(if types.values().any(|t| t == GIVEN_EVENT_TYPE) {
        Since::Dose
    } else {
        Since::Added
    }))
}

/// Why the uncounted arrival of `events` may not be withdrawn yet: work nobody has signed, on one of
/// the person's charts, refers to it: a linked chart whose link is in doubt included, although the
/// marks are not read there, because the work would be stranded all the same. Such work keeps the chart it was begun on, so it
/// would be left there referring to something on another patient's chart, and could not be signed.
/// The move door refuses a move for an open addition in the same way (db/070).
///
/// Only work the node has SAVED, in the two stores it has for it: note drafts (db/065) and the
/// medication list (db/078). One discarded, signed or put in the record by the timer is in neither.
pub(crate) async fn being_written(
    tx: &Transaction<'_>,
    patient: Uuid,
    events: &[Uuid],
) -> anyhow::Result<Option<Since>> {
    let ids: Vec<String> = events.iter().map(Uuid::to_string).collect();
    // The two ways an unsigned medication line names a charted one: set aside beside it
    // ("med:<thread>"), or restoring one of its set-aside versions.
    let named = tx
        .query_one(
            "SELECT ARRAY(SELECT 'med:' || m.medication_id \
                            FROM medication_statement m \
                            JOIN event_log e ON e.content_address = m.content_address \
                           WHERE e.event_id = ANY($1::text[]::uuid[])), \
                    ARRAY(SELECT version_id::text FROM medication_set_aside \
                           WHERE event_id = ANY($1::text[]::uuid[]))",
            &[&ids],
        )
        .await
        .map_err(|e| LocalDbFault::new("reading what an unsigned line may refer to", e))?;
    let (lines, versions): (Vec<String>, Vec<String>) = (named.get(0), named.get(1));
    let writers = writer_drafts(tx).await?;
    let charts = person_charts(tx, patient).await?;
    for &chart in charts.members() {
        let drafts = open_drafts(tx, chart).await?;
        if drafts
            .iter()
            .any(|d| d.addendum_to.is_some_and(|to| events.contains(&to)))
        {
            return Ok(Some(Since::BeingAddedTo));
        }
        // A list is one writer's; the lines of a writer not known are a list of their own.
        let named_writers = writers.iter().filter(|(_, on, ..)| *on == chart);
        let named_writers = named_writers.map(|(writer, ..)| Some(writer.as_str()));
        for writer in named_writers.chain([None]) {
            let refers = read_draft_lines(tx, chart, writer).await?.iter().any(|l| {
                l.set_aside_of.as_ref().is_some_and(|m| lines.contains(m))
                    || l.restores
                        .is_some_and(|v| versions.contains(&v.to_string()))
            });
            if refers {
                return Ok(Some(Since::LineRefers));
            }
        }
    }
    Ok(None)
}

/// The move `move_id`, when it may be withdrawn from `patient`'s chart now; otherwise the refusal.
/// The id comes from the webview, so it must be one of this chart's own marks.
///
/// The marks, what was added since and what is being written are read in ONE snapshot. The act is a
/// second transaction (the module doc's KNOWN GAPS).
async fn withdrawable(state: &AppState, patient: Uuid, move_id: Uuid) -> Result<Found, ErrorView> {
    let mut db = state
        .db
        .as_ref()
        .ok_or_else(|| node_cannot_write("no database connection"))?
        .lock()
        .await?;
    in_snapshot(&mut db, async |tx| {
        let waiting = marks(tx, patient).await?;
        if let Some(m) = waiting
            .iter()
            .find(|m| m.kind == MarkKind::WaitingHere && m.move_id == move_id)
        {
            return Ok(Ok(Found {
                kind: statement_kind(&m.event_types),
                uncounted: false,
            }));
        }
        let exceptions = exception_marks(tx, patient).await?;
        let Some(m) = exceptions
            .iter()
            .find(|m| m.kind == ExceptionKind::ArrivedUncounted && m.move_id == move_id)
        else {
            return Ok(Err(stale(NOT_WAITING)));
        };
        // What was added is asked first: no signature or discard mends that.
        let why = match grown(tx, &m.events).await? {
            Some(why) => Some(why),
            None => being_written(tx, patient, &m.events).await?,
        };
        Ok(match why {
            Some(why) => Err(refused(why.on_this_chart())),
            None => Ok(Found {
                kind: statement_kind(&m.event_types),
                uncounted: true,
            }),
        })
    })
    .await
    .map_err(|e| read_failed(NOT_WITHDRAWN, db.explain(e)))?
}

/// Withdraw the move `move_id`, waiting on the chart on screen or arrived there uncounted, signed
/// with the strip's key. See the module doc for the order of steps.
pub async fn withdraw_impl(
    state: &AppState,
    patient_id: &str,
    move_id: &str,
    credential: Option<Credential>,
) -> Result<NoteSignReport, ErrorView> {
    let patient = state.displayed_patient(patient_id).await.map_err(refused)?;
    if state.is_mock() {
        return Err(refused(FIXTURE));
    }
    let move_id = move_id
        .parse::<Uuid>()
        .map_err(|_| refused("not a move id"))?;
    // Read before the key and kept: after the act the mark that says the kind is gone.
    let found = withdrawable(state, patient, move_id).await?;
    let (human_sk, human_kid) = state
        .signer_for_act(credential, Now::read())
        .await
        .map_err(|r| key_locked(&r))?;
    let mut db = state
        .db
        .as_ref()
        .ok_or_else(|| node_cannot_write("no database connection"))?
        .lock()
        .await?;
    let signer = Reviewer {
        human_sk: &human_sk,
        human_kid: &human_kid,
    };
    let result = withdraw_move(&mut db, &signer, &state.node_origin, move_id).await;
    outcome(result.map_err(|e| db.explain(e)), found)
}

/// "Withdraw the move" in the status panel, for the webview. JS keys: `patientId, moveId,
/// credential`.
#[tauri::command]
pub async fn withdraw_reattribution(
    state: tauri::State<'_, AppState>,
    patient_id: String,
    move_id: String,
    credential: Option<Credential>,
) -> Result<NoteSignReport, ErrorView> {
    withdraw_impl(&state, &patient_id, &move_id, credential).await
}

#[cfg(test)]
#[path = "withdraw_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "withdraw_db_tests.rs"]
mod db_tests;

#[cfg(test)]
#[path = "withdraw_unsigned_db_tests.rs"]
mod unsigned_db_tests;
