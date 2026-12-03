//! The marks a move leaves on a chart, as the window reads them (§5.5 reattribution, slice 5a;
//! #1219; design `docs/superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md`).
//!
//! On paper: a sheet filed in the wrong folder is taken out and filed in the right one, and a
//! slip is left where it was. Here a move is one signed event and nothing in `event_log`
//! changes, so the slip and the "moved here" mark are DERIVED: db/097's
//! `cairn_reattribution_marks(charts)` works them out from the moves held, and this module reads
//! it for the charts the notes pane shows.
//!
//! Flow of [`marks`]: resolve the charts the way `note::read::list_patient_notes` does (the
//! person's charts, or the opened chart alone when a link in the set is doubted), ask the
//! database once, and turn each jsonb object into a [`Mark`]. The database decides every rule
//! (which move marks an event, what "pending" means); this module only reads.
//!
//! A slip ([`MarkKind::Left`]) and a "waiting to arrive" line ([`MarkKind::WaitingToArrive`])
//! carry no event id and no chart id: the function never hands them over, so chart A's reader
//! cannot learn who chart B's patient is from what reaches the screen.

use crate::db_diagnosis::LocalDbFault;
use cairn_medication_view::ChartSet;
use chrono::{DateTime, Utc};
use tokio_postgres::GenericClient;
use uuid::Uuid;

/// What a move did to the charts read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkKind {
    /// Events read here now that were signed on a chart outside: "moved here from another
    /// patient's chart".
    Arrived,
    /// Events that read elsewhere now, taken out of these charts: the slip left behind.
    Left,
    /// A move from these charts waiting for a second signature: nothing has moved yet.
    WaitingHere,
    /// A move to these charts waiting for a second signature.
    WaitingToArrive,
}

impl MarkKind {
    /// The function's word for each kind; `None` for a word this build does not know.
    fn from_word(word: &str) -> Option<Self> {
        match word {
            "arrived" => Some(Self::Arrived),
            "left" => Some(Self::Left),
            "waiting-here" => Some(Self::WaitingHere),
            "waiting-to-arrive" => Some(Self::WaitingToArrive),
            _ => None,
        }
    }
}

/// One move's mark on the charts read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    /// The move (the reattribution event): what a withdraw names.
    pub move_id: Uuid,
    pub kind: MarkKind,
    /// Who moved it, when this node can name the key (`cairn_note_signer_name`).
    pub mover_name: Option<String>,
    /// When the move was recorded here.
    pub recorded_at: DateTime<Utc>,
    /// The mover's reason, as signed. A peer's text: draw it on its own, never join it into a
    /// sentence.
    pub reason: String,
    /// The events, for `Arrived` and `WaitingHere` only; empty for the other two.
    pub events: Vec<Uuid>,
    /// The types of the events, so the window can say what moved ([`statement_kind`]).
    pub event_types: Vec<String>,
}

/// What kind of statement a mark is about, in the window's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatementKind {
    Note,
    AllergyLine,
    MedicationLine,
    DemographicEntry,
    Record,
}

impl StatementKind {
    /// The words a sentence starts with: "A note was moved ...".
    pub fn words(self) -> &'static str {
        match self {
            Self::Note => "A note",
            Self::AllergyLine => "An allergy line",
            Self::MedicationLine => "A medication line",
            Self::DemographicEntry => "A demographic entry",
            Self::Record => "A record",
        }
    }
}

/// Pure. Every type `clinical.note…` → Note; `clinical.allergy…` → AllergyLine;
/// `clinical.medication…` → MedicationLine; `demographic.…` → DemographicEntry; empty, mixed or
/// anything else → Record.
pub fn statement_kind(event_types: &[String]) -> StatementKind {
    // The first prefix every type shares; an empty set has none.
    const KINDS: [(&str, StatementKind); 4] = [
        ("clinical.note", StatementKind::Note),
        ("clinical.allergy", StatementKind::AllergyLine),
        ("clinical.medication", StatementKind::MedicationLine),
        ("demographic.", StatementKind::DemographicEntry),
    ];
    KINDS
        .iter()
        .find(|(prefix, _)| {
            !event_types.is_empty() && event_types.iter().all(|t| t.starts_with(prefix))
        })
        .map_or(StatementKind::Record, |(_, kind)| *kind)
}

const MARKS_SQL: &str = "SELECT m::text FROM cairn_reattribution_marks($1::text[]::uuid[]) m";

/// The charts whose notes the notes pane shows for `patient` (`list_patient_notes`): the person's
/// charts, or `patient` alone while a link in the set is doubted (a note on another chart may then
/// be a stranger's, and is withheld). The one rule for "this record" that the marks read and the
/// window's Move check (`cairn-gui-tauri`'s `reattribution/move_note.rs`) share, so a note the
/// pane does not show can neither be marked nor moved from it. (`list_patient_notes` makes the
/// same two reads itself, because it also counts what the doubt withholds.)
pub async fn notes_pane_charts(
    client: &(impl GenericClient + Sync),
    patient: Uuid,
) -> anyhow::Result<ChartSet> {
    let charts = crate::patient::person::person_charts(client, patient).await?;
    if crate::medication::read::set_has_doubted_link(client, &charts).await? {
        Ok(ChartSet::single(patient))
    } else {
        Ok(charts)
    }
}

/// The marks of the charts the notes pane shows for `patient` ([`notes_pane_charts`]). An object
/// whose `kind` this build does not know is skipped (a later node may add kinds; the jsonb shape
/// exists so it can).
pub async fn marks(
    client: &(impl GenericClient + Sync),
    patient: Uuid,
) -> anyhow::Result<Vec<Mark>> {
    let charts = notes_pane_charts(client, patient).await?;
    let shown: Vec<String> = charts.members().iter().map(Uuid::to_string).collect();
    let rows = client
        .query(MARKS_SQL, &[&shown])
        .await
        .map_err(|e| LocalDbFault::new("reading the marks moves left on the chart", e))?;
    let mut out = Vec::new();
    for r in rows {
        if let Some(m) = parse_mark(&serde_json::from_str(&r.get::<_, String>(0))?)? {
            out.push(m);
        }
    }
    Ok(out)
}

/// One object of `cairn_reattribution_marks` as a [`Mark`]; `None` for a kind this build does not
/// know. A missing key is an error, never a default: a mark that cannot say what it is about
/// must not be drawn as if it could.
fn parse_mark(v: &serde_json::Value) -> anyhow::Result<Option<Mark>> {
    let text = |k: &str| {
        v[k].as_str()
            .ok_or_else(|| anyhow::anyhow!("cairn_reattribution_marks: no `{k}` in {v}"))
    };
    let Some(kind) = MarkKind::from_word(text("kind")?) else {
        return Ok(None);
    };
    let strings = |k: &str| -> Vec<&str> {
        v[k].as_array()
            .map(|a| a.iter().filter_map(|x| x.as_str()).collect())
            .unwrap_or_default()
    };
    Ok(Some(Mark {
        move_id: text("move")?.parse()?,
        kind,
        mover_name: v["mover_name"].as_str().map(str::to_string),
        recorded_at: DateTime::parse_from_rfc3339(text("recorded_at")?)?.with_timezone(&Utc),
        reason: text("reason")?.to_string(),
        events: strings("events")
            .into_iter()
            .map(str::parse)
            .collect::<Result<_, _>>()?,
        event_types: strings("event_types")
            .into_iter()
            .map(str::to_string)
            .collect(),
    }))
}

#[cfg(test)]
mod tests {
    use super::{statement_kind, StatementKind};

    fn kind(types: &[&str]) -> StatementKind {
        statement_kind(&types.iter().map(|t| t.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn each_stream_reads_as_its_own_kind() {
        assert_eq!(
            kind(&[
                "clinical.note.asserted",
                "clinical.note-attestation.asserted"
            ]),
            StatementKind::Note
        );
        assert_eq!(
            kind(&["clinical.allergy.asserted"]),
            StatementKind::AllergyLine
        );
        assert_eq!(
            kind(&[
                "clinical.medication.asserted",
                "clinical.medication-stop.asserted"
            ]),
            StatementKind::MedicationLine
        );
        assert_eq!(
            kind(&["demographic.name.asserted"]),
            StatementKind::DemographicEntry
        );
        assert_eq!(kind(&["identity.link.asserted"]), StatementKind::Record);
    }

    #[test]
    fn a_mixed_or_empty_set_is_a_record() {
        assert_eq!(
            kind(&["clinical.note.asserted", "clinical.allergy.asserted"]),
            StatementKind::Record
        );
        assert_eq!(kind(&[]), StatementKind::Record);
    }

    /// A later node's kind is skipped, not an error; a slip has no `events` key and reads as none.
    #[test]
    fn an_unknown_kind_is_skipped_and_a_slip_names_no_event() {
        let obj = |kind: &str| {
            serde_json::json!({
                "move": "01938a6e-0000-7000-8000-000000000001", "kind": kind,
                "mover_key": "k", "mover_name": null,
                "recorded_at": "2026-12-03T04:43:47.089322+08:00",
                "basis": "misfiled", "reason": "r", "event_types": ["clinical.note.asserted"]
            })
        };
        assert_eq!(super::parse_mark(&obj("undone")).unwrap(), None);
        let slip = super::parse_mark(&obj("left"))
            .unwrap()
            .expect("a known kind");
        assert_eq!(slip.kind, super::MarkKind::Left);
        assert!(slip.events.is_empty());
        assert_eq!(slip.mover_name, None);
        assert_eq!(
            slip.recorded_at.to_rfc3339(),
            "2026-12-02T20:43:47.089322+00:00"
        );
    }

    #[test]
    fn the_words_are_the_windows() {
        let words: Vec<&str> = [
            StatementKind::Note,
            StatementKind::AllergyLine,
            StatementKind::MedicationLine,
            StatementKind::DemographicEntry,
            StatementKind::Record,
        ]
        .map(StatementKind::words)
        .to_vec();
        assert_eq!(
            words,
            [
                "A note",
                "An allergy line",
                "A medication line",
                "A demographic entry",
                "A record"
            ]
        );
    }
}
