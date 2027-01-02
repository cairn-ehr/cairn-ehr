//! *Sign and move* (reattribution slices 5a and 5c-2, #1219, #1302, ADR-0127): the window's command
//! over `cairn_node::reattribution_set`. The sheet it is pressed on is `sheet.rs`'s; withdrawing a
//! move is `withdraw.rs`.
//!
//! On paper: sheets filed in the wrong folder are taken out together and filed in the right one,
//! with one signed slip left behind; when a second person must agree, a sheet waits, clipped to a
//! "to be moved" slip, until they initial it or the first person tears the slip up. Here each entry
//! is ONE signed event, all of them filed in one transaction (`move_set`), and the database decides
//! whether each takes effect at once (`needs == 0`) or waits for a countersignature (`needs == 1`).
//! The window never judges that; it says what happened in fixed sentences.
//!
//! `move_entries_impl` is a thin, strictly ordered wrapper (pinned by `the_order_of_steps`), so
//! every verdict on the gesture is said before the key is asked for (a passphrase that moves
//! nothing is a step paper never has):
//!
//! 1. the chart on screen (`displayed_patient`), then fixture mode (it cannot write);
//! 2. the request: readable ids, at least one entry, and a reason that is not blank
//!    ([`move_request`]);
//! 3. the destination was in a list on screen (`AppState::shown`: the move's destinations, a
//!    search), is registered on this node (the floor's check (b), said without the chart's id),
//!    and is not one of the open record's own charts (a linked chart is the same record, never a
//!    destination);
//! 4. every entry still holds exactly the events it was drawn with, on a chart the panes show now
//!    (`charts_now` over `notes_pane_charts`: a doubted link narrows them to the open chart). The
//!    person signs for what they saw, so one that grew, left or can no longer be read is refused
//!    by name ([`CHANGED`]), and nothing is filed. The floor's own refusal would name the other
//!    chart's id; asking first keeps that off screen in every case but a move landing between this
//!    read and the door (the floor's sentence then shows, as it stands: #855's rule, stated in
//!    ADR-0123, never parsed). The destination check (3) keeps the WHOLE record, doubted links
//!    included;
//! 5. the key (`signer_for_act`), then `move_set`, which asks 4 again in its own transaction;
//! 6. once filed, the check of the right chart (`after_move.rs`), which can fail nothing. When the
//!    commit got no ordinary answer it is not made, and the outcome says so
//!    ([`UNCHECKED_IF_MOVED`]).
//!
//! No gesture-timing row: db/044's `gesture_kind` CHECK does not admit the act, and the runbook's
//! stopwatch measures this gesture (§1.2).
use super::after_move::{check_after, CheckView, COULD_NOT};
use crate::funnel::view::{ErrorView, Recorded};
use crate::link::chart_set_of;
use crate::link::judgement_view::{refused, stale};
use crate::signer::Credential;
use crate::state::{AppState, Now};
use crate::write_failure::{chart_read_failed, key_locked, node_cannot_write, retry_for};
use cairn_event::reattribution::DoseReceivedBy;
use cairn_node::chart_link::Reviewer;
use cairn_node::db_diagnosis::{commit_outcome_unknown_event, operator_chain};
use cairn_node::reattribution_marks::notes_pane_charts;
use cairn_node::reattribution_set::{charts_now, move_set, SetEntry, SetFailure, SetMoved};
use cairn_patient_search::PatientKind;
use uuid::Uuid;

/// The destination was in no list on screen (or the webview sent an unreadable id).
pub const NOT_SHOWN: &str = "That chart was not in a list on screen. Pick it again.";
/// The destination is one of the open record's charts: what is there is already this patient's.
pub const OWN_CHART: &str = "That is this patient's own chart.";
/// The reason is blank: a move with no stated reason is not filed.
pub const NO_REASON: &str = "Say why it is being moved.";
/// Nothing is ticked (the page keeps the button down; this is the backend's own answer).
pub const NOTHING_TICKED: &str = "Tick what is to be moved.";
/// An entry is not what the sheet drew: it grew, left this chart, or cannot be read. The page reads
/// the sheet again and names the entry.
pub const CHANGED: &str = "Not moved: this entry has changed, or is not on this chart now. The \
     sheet has been read again.";
/// The destination is a chart this node holds no registration for (`PatientKind::Unknown`, drawn
/// `[unregistered here]`): the floor refuses every move to it (db/091 check (b)), in words
/// carrying its id, so the window refuses first, before the key.
pub const NOT_REGISTERED: &str =
    "That chart is not registered on this node, so nothing can be moved to it here.";
/// Said when the commit got no ordinary answer: the check of the right chart (`after_move.rs`) is
/// then not made, and a medicine or an allergy may have arrived there unchecked. True whatever was
/// in the set: nothing was checked.
pub const UNCHECKED_IF_MOVED: &str = "If anything moved, it was NOT checked against the allergies \
     and medicines on the other chart: look at both there.";
/// The lead of a failure that filed nothing.
const NOT_MOVED: &str = "Not moved: ";
/// Fixture mode's refusal, worded as every other write's.
pub(crate) const FIXTURE: &str = "fixture mode: this window is showing mock data and cannot write";

/// One ticked entry as the webview sends it: the events the sheet drew it with, and who received
/// the doses it records as given (`DoseReceivedBy::wire`), when it holds any.
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryArg {
    pub events: Vec<String>,
    pub dose_received_by: Option<String>,
}

/// What one *Sign and move* did.
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct SetReport {
    /// What moved and what waits ([`moved_words`]), or that the outcome is NOT known.
    pub text: String,
    /// At least one entry moved, so "Open" is offered.
    pub moved: bool,
    /// The entries that wait, in the order they were sent.
    pub waits: Vec<WaitView>,
    /// What to look at on the right chart.
    pub check: Option<CheckView>,
    /// `Unknown` when the commit got no ordinary answer (#814): the panes may be behind.
    pub behind_the_record: Option<Recorded>,
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct WaitView {
    /// Which of the entries sent.
    pub entry: usize,
    /// Why it waits, in the database's words.
    pub reasons: Vec<String>,
}

/// A refusal: nothing was filed. `entry` is the one it is about, for the page to name.
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct MoveRefused {
    #[serde(flatten)]
    pub error: ErrorView,
    pub entry: Option<usize>,
}

impl From<ErrorView> for MoveRefused {
    fn from(error: ErrorView) -> Self {
        Self { error, entry: None }
    }
}

/// The entry at `i` is not what was drawn. Pure.
fn changed(i: usize) -> MoveRefused {
    MoveRefused {
        error: stale(CHANGED),
        entry: Some(i),
    }
}

/// The entries and the destination read from what the webview sent, and the reason checked. An
/// unreadable destination cannot have been in a list on screen. Pure.
pub(crate) fn move_request(
    entries: &[EntryArg],
    to: &str,
    reason: &str,
) -> Result<(Vec<SetEntry>, Uuid), ErrorView> {
    let entry = |e: &EntryArg| {
        let events = e.events.iter().map(|id| id.parse().ok());
        let dose_received_by = match &e.dose_received_by {
            None => None,
            Some(word) => Some(DoseReceivedBy::from_wire(word)?),
        };
        Some(SetEntry {
            events: events.collect::<Option<_>>()?,
            dose_received_by,
        })
    };
    let set: Option<Vec<SetEntry>> = entries.iter().map(entry).collect();
    let set = set.ok_or_else(|| refused("not an entry of the sheet"))?;
    if set.is_empty() {
        return Err(refused(NOTHING_TICKED));
    }
    let to = to.parse().map_err(|_| refused(NOT_SHOWN))?;
    if reason.trim().is_empty() {
        return Err(refused(NO_REASON));
    }
    Ok((set, to))
}

/// A failure that filed nothing, led by what it means (`lead`), in the node's words: the floor's
/// own sentence for a refusal, never rewritten. The retry is the failure's class
/// (`write_failure::retry_for`): a lost connection may be pressed again, a refusal may not.
pub(crate) fn led(lead: &str, e: &anyhow::Error) -> ErrorView {
    ErrorView {
        text: format!("{lead}{}", operator_chain(e)),
        retry: retry_for(&cairn_gui_live::error::data_error_from(e)),
    }
}

/// What a commit with no ordinary answer means (#814): `what` may have been recorded, so it is
/// never reported as not done. Pure.
pub(super) fn not_known(what: &str, after: &str, e: &anyhow::Error, event: Uuid) -> String {
    format!(
        "Whether {what} is NOT known: no ordinary answer came back while saving it (event \
         {event}: {}). The chart shows whether {after}.",
        cairn_gui_live::cause_of(e)
    )
}

/// "Moved 2 entries. 1 waits for a second person's signature:"; the page draws what waits, and
/// why, under it. Pure.
pub(crate) fn moved_words(moved: usize, waits: usize) -> String {
    let entries = |n: usize| match n {
        1 => "1 entry".to_string(),
        n => format!("{n} entries"),
    };
    let wait = match waits {
        1 => "waits",
        _ => "wait",
    };
    match (moved, waits) {
        (n, 0) => format!("Moved {}.", entries(n)),
        (0, w) => format!(
            "Not moved yet: {} {wait} for a second person's signature:",
            entries(w)
        ),
        (n, w) => format!(
            "Moved {}. {w} {wait} for a second person's signature:",
            entries(n)
        ),
    }
}

/// The outcome in the clinician's words, before the check of the right chart; `sent` is how many
/// entries were sent. Pure.
pub(crate) fn set_outcome(
    result: Result<Vec<SetMoved>, SetFailure>,
    sent: usize,
) -> Result<SetReport, MoveRefused> {
    match result {
        Ok(moves) => {
            let waits: Vec<WaitView> = moves
                .into_iter()
                .enumerate()
                .filter(|(_, m)| m.needs > 0)
                .map(|(entry, m)| WaitView {
                    entry,
                    reasons: m.reasons,
                })
                .collect();
            let moved = sent - waits.len();
            Ok(SetReport {
                text: moved_words(moved, waits.len()),
                moved: moved > 0,
                waits,
                check: None,
                behind_the_record: None,
            })
        }
        Err(SetFailure::Changed(i)) => Err(changed(i)),
        Err(SetFailure::Refused(i, e)) => Err(MoveRefused {
            error: led(NOT_MOVED, &e),
            entry: Some(i),
        }),
        Err(SetFailure::Failed(e)) => match commit_outcome_unknown_event(&e) {
            Some(event) => {
                // One transaction: a lost answer is about all of them.
                let (what, after) = match sent {
                    1 => (
                        "this entry was moved".to_string(),
                        "the move was filed: the entry has then left this chart, or waits for a \
                         second signature",
                    ),
                    n => (
                        format!("these {n} entries were moved"),
                        "the moves were filed, all of them or none: each entry has then left this \
                         chart, or waits for a second signature",
                    ),
                };
                Ok(SetReport {
                    text: format!(
                        "{} {UNCHECKED_IF_MOVED}",
                        not_known(&what, after, &e, event)
                    ),
                    moved: false,
                    waits: vec![],
                    check: None,
                    behind_the_record: Some(Recorded::Unknown),
                })
            }
            None => Err(led(NOT_MOVED, &e).into()),
        },
    }
}

/// A pre-check read that failed, led so it says nothing was filed (`lead`); its own cause and
/// retry class are kept.
pub(crate) fn read_failed(lead: &str, e: anyhow::Error) -> ErrorView {
    let failure = chart_read_failed(e);
    ErrorView {
        text: format!("{lead}{}", failure.text),
        retry: failure.retry,
    }
}

/// Move `entries` from the chart on screen to `to`, for `reason`, all signed with the strip's key.
/// See the module doc for the order of steps.
pub async fn move_entries_impl(
    state: &AppState,
    patient_id: &str,
    to: &str,
    reason: &str,
    entries: &[EntryArg],
    credential: Option<Credential>,
) -> Result<SetReport, MoveRefused> {
    let patient = state.displayed_patient(patient_id).await.map_err(refused)?;
    if state.is_mock() {
        return Err(refused(FIXTURE).into());
    }
    let (set, to) = move_request(entries, to, reason)?;
    match state.shown.lock().await.get(&to).map(|c| c.kind) {
        None => return Err(refused(NOT_SHOWN).into()),
        Some(PatientKind::Unknown) => return Err(refused(NOT_REGISTERED).into()),
        Some(_) => {}
    }
    let own = chart_set_of(state, patient).await?;
    if own.contains(&to) {
        return Err(refused(OWN_CHART).into());
    }
    let db = state
        .db
        .as_ref()
        .ok_or_else(|| node_cannot_write("no database connection"))?;
    let shown = {
        let db = db.lock().await.map_err(ErrorView::from)?;
        let read = async {
            let shown = notes_pane_charts(&*db, patient).await?;
            let now = charts_now(&*db, &shown, &set).await?;
            anyhow::Ok(now.map(|_| shown))
        };
        let now = read
            .await
            .map_err(|e| read_failed(NOT_MOVED, db.explain(e)))?;
        now.map_err(changed)?
    };
    let (human_sk, human_kid) = state
        .signer_for_act(credential, Now::read())
        .await
        .map_err(|r| key_locked(&r))?;
    let mover = Reviewer {
        human_sk: &human_sk,
        human_kid: &human_kid,
    };
    let result = {
        let mut db = db.lock().await.map_err(ErrorView::from)?;
        let filed = move_set(
            &mut db,
            &mover,
            &state.node_origin,
            &shown,
            to,
            reason,
            &set,
        )
        .await;
        filed.map_err(|e| match e {
            SetFailure::Changed(i) => SetFailure::Changed(i),
            SetFailure::Refused(i, e) => SetFailure::Refused(i, db.explain(e)),
            SetFailure::Failed(e) => SetFailure::Failed(db.explain(e)),
        })
    };
    let mut report = set_outcome(result, set.len())?;
    if report.behind_the_record.is_none() {
        let waits: Vec<usize> = report.waits.iter().map(|w| w.entry).collect();
        let (waiting, moved): (Vec<_>, Vec<_>) =
            (set.iter().enumerate()).partition(|(i, _)| waits.contains(i));
        let events = |of: Vec<(usize, &SetEntry)>| {
            let all = of.into_iter().flat_map(|(_, e)| e.events.clone());
            all.collect::<Vec<Uuid>>()
        };
        let (moved, waiting) = (events(moved), events(waiting));
        report.check = check_after(state, to, &moved, &waiting, COULD_NOT).await;
    }
    Ok(report)
}

/// *Sign and move*, for the webview (`move_sheet.js`). JS keys: `patientId, to, reason, entries`
/// (each `{ events, doseReceivedBy }`) `, credential`.
#[tauri::command]
pub async fn move_entries(
    state: tauri::State<'_, AppState>,
    patient_id: String,
    to: String,
    reason: String,
    entries: Vec<EntryArg>,
    credential: Option<Credential>,
) -> Result<SetReport, MoveRefused> {
    move_entries_impl(&state, &patient_id, &to, &reason, &entries, credential).await
}

#[cfg(test)]
#[path = "move_entries_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "move_entries_db_tests.rs"]
pub(crate) mod db_tests;

#[cfg(test)]
#[path = "move_entries_filed_db_tests.rs"]
mod filed_db_tests;

#[cfg(test)]
#[path = "move_set_db_tests.rs"]
pub(crate) mod set_db_tests;
