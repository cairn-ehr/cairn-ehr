//! The medicines and allergies a move has just put together (reattribution slice 5c-2, #1302,
//! ADR-0127).
//!
//! A newly written medication line meets an allergy check before it is signed; a moved one does
//! not, and neither does the allergy that arrives beside a medicine already there. So after the
//! move the medication list's OWN check (`crate::allergy_check::check_list`) is run on the right
//! chart, and what it marks because of this move is named where the mover is looking.
//!
//! It holds nothing up and changes nothing: the move is in the record before it starts, and a
//! check that cannot be made is a sentence, never a failed move. The front door's tray runs the
//! same check after a countersignature (`countersign_tray/act.rs`), with a sentence of its own:
//! "the other chart" could be either there.
use crate::allergy_check::check_list;
use crate::allergy_pane::read_list_in;
use crate::countersign_tray::event_types;
use crate::state::AppState;
use cairn_event::allergy::ALLERGY_EVENT_TYPE;
use cairn_medication_view::MedicationRow;
use cairn_node::allergy::check::LineCheck;
use cairn_node::db_diagnosis::{operator_chain, LocalDbFault};
use cairn_node::medication::read::list_patient_medications;
use cairn_node::medication::snapshot::in_snapshot;
use std::collections::{HashMap, HashSet};
use tokio_postgres::GenericClient;
use uuid::Uuid;

/// The check failed: the two lists must be read by eye.
pub const COULD_NOT: &str = "What was moved could not be checked against the allergies and \
     medicines on the other chart. Look at both there.";
/// A move that waits has put nothing there yet. Said alone when nothing else was checked.
pub const WAITS_OUT: &str = "What waits has not been checked against the allergies and medicines \
     on the other chart.";

/// What the check found on the right chart; absent when it has nothing to say.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct CheckView {
    /// The medicines it marks because of this move, each with the medication list's own words.
    pub found: Vec<FoundView>,
    /// The medicines it could not check.
    pub unchecked: Vec<String>,
    /// The caller's "could not be checked" sentence ([`COULD_NOT`] on the move sheet),
    /// [`WAITS_OUT`].
    pub notes: Vec<&'static str>,
}

/// A person's text: drawn in elements of its own.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FoundView {
    pub drug: String,
    pub warnings: Vec<String>,
}

/// What the check of `rows` says because of this move: everything on a medicine that moved (one of
/// `threads`), and what a moved allergy (one of `events`) marks on a medicine that was there.
///
/// On a medicine that was there, ALL its warnings are named once a moved allergy has any part in
/// them: which words came from which record is not always one to one (`LineCheck::worse_accounts`),
/// and over-warning is the safe error. For the same reason a medicine that was there and could not
/// be checked is named when an allergy moved (`allergy_moved`): silence would read as a clean one.
/// Pure.
fn because_of_the_move(
    rows: &[MedicationRow],
    checks: &HashMap<Uuid, LineCheck>,
    threads: &HashSet<Uuid>,
    events: &HashSet<Uuid>,
    allergy_moved: bool,
) -> CheckView {
    let mut out = CheckView::default();
    for row in rows {
        let Some(check) = checks.get(&row.group_id) else {
            continue;
        };
        let moved = row
            .members
            .iter()
            .any(|m| threads.contains(&m.medication_id));
        let accounts = [
            &check.against,
            &check.worse_accounts,
            &check.adverse_against,
            &check.adverse_worse_accounts,
        ];
        let met = accounts.into_iter().flatten().any(|e| events.contains(e));
        let warnings = [check.marks.as_slice(), check.notes.as_slice()].concat();
        if (moved || met) && !warnings.is_empty() {
            out.found.push(FoundView {
                drug: row.display_name().to_string(),
                warnings,
            });
        }
        if (moved || allergy_moved) && check.unverified {
            out.unchecked.push(row.display_name().to_string());
        }
    }
    out
}

/// The medication threads the entries `events` are on: what ties a moved medication line to its
/// row in a list.
pub(crate) async fn threads_of(
    c: &(impl GenericClient + Sync),
    events: &[Uuid],
) -> anyhow::Result<HashMap<Uuid, Uuid>> {
    let events: Vec<String> = events.iter().map(Uuid::to_string).collect();
    c.query(
        "SELECT e.event_id::text, m.medication_id::text \
           FROM medication_statement m JOIN event_log e ON e.content_address = m.content_address \
          WHERE e.event_id = ANY($1::text[]::uuid[])",
        &[&events],
    )
    .await
    .map_err(|e| LocalDbFault::new("reading which medication lines some entries are on", e))?
    .iter()
    .map(|r| {
        Ok((
            r.get::<_, String>(0).parse()?,
            r.get::<_, String>(1).parse()?,
        ))
    })
    .collect()
}

/// Check `to` after `moved` arrived there, `waiting` being the events of the moves that have not.
/// `None` when neither holds an allergy or a medicine, or nothing is found and nothing is left out.
/// `could_not` is what is said when the check cannot be made.
///
/// It takes the connection again, in a hold of its own: a slow check must not be cut off as part
/// of a move that is already in the record (`NodeConnection::ANSWER_WITHIN` times a whole hold).
pub(crate) async fn check_after(
    state: &AppState,
    to: Uuid,
    moved: &[Uuid],
    waiting: &[Uuid],
    could_not: &'static str,
) -> Option<CheckView> {
    let read = async {
        let mut db = state
            .db
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("no database connection"))?
            .lock()
            .await?;
        in_snapshot(&mut db, async |tx| {
            tx.batch_execute("SET LOCAL statement_timeout = '4s'")
                .await
                .map_err(|e| LocalDbFault::new("limiting the check after a move", e))?;
            let types = event_types(tx, &[moved, waiting].concat()).await?;
            // A note, or a "none known" statement, warns of nothing.
            let holds = |of: &[Uuid], kind: &str| {
                let mut types = of.iter().filter_map(|e| types.get(e));
                types.any(|t| t.starts_with(kind))
            };
            const MEDICINE: &str = "clinical.medication";
            let left_out = holds(waiting, ALLERGY_EVENT_TYPE) || holds(waiting, MEDICINE);
            let allergy_moved = holds(moved, ALLERGY_EVENT_TYPE);
            if !allergy_moved && !holds(moved, MEDICINE) {
                return Ok((CheckView::default(), left_out));
            }
            let threads = threads_of(tx, moved).await?.into_values().collect();
            let (_, allergies, _) = read_list_in(tx, to).await?;
            let list = list_patient_medications(tx, to).await?;
            let checks = check_list(Some(tx), &allergies, &list).await;
            let events = moved.iter().copied().collect();
            let found = because_of_the_move(&list.rows, &checks, &threads, &events, allergy_moved);
            Ok((found, left_out))
        })
        .await
        .map_err(|e| db.explain(e))
    };
    let (mut view, left_out) = read.await.unwrap_or_else(|e: anyhow::Error| {
        eprintln!(
            "the check after a move was not made: {}",
            operator_chain(&e)
        );
        let mut view = CheckView::default();
        if !moved.is_empty() {
            view.notes.push(could_not); // else nothing has arrived there to be looked at
        }
        (view, !waiting.is_empty()) // what it is was not read either
    });
    if left_out {
        view.notes.push(WAITS_OUT);
    }
    (view != CheckView::default()).then_some(view)
}

#[cfg(test)]
#[path = "after_move_tests.rs"]
mod tests;
