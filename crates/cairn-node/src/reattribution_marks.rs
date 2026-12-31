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
//! carry no id of a moved event and no chart id (only the move's own id, by design): the function
//! never hands them over, so chart A's reader cannot learn who chart B's patient is from what
//! reaches the screen.

use crate::db_diagnosis::LocalDbFault;
use anyhow::Context;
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
    /// The key that signed the move: how the window asks whether who's here is the mover.
    pub mover_key: String,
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
    /// Who countersigned the move and since when it has been in effect here: on `Arrived` and
    /// `Left` of a move that waited for a countersignature, `None` otherwise.
    pub countersigned: Option<Countersigned>,
}

/// The countersign that put a waiting move in effect here: the counted one this node recorded
/// first (db/097).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Countersigned {
    /// Who countersigned, when this node can name the key (`cairn_note_signer_name`).
    pub name: Option<String>,
    /// When the move took effect here: the later of the move's and the countersign's arrival.
    /// The only time this node can vouch for (it recorded both); not when anyone signed.
    pub in_effect_at: DateTime<Utc>,
}

/// What kind of statement a mark is about, in the window's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatementKind {
    Note,
    AllergyLine,
    /// A "none known" statement with no allergy in it: moving it carries no allergy warning.
    AllergyNone,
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
            Self::AllergyNone => "A \"none known\" allergy statement",
            Self::MedicationLine => "A medication line",
            Self::DemographicEntry => "A demographic entry",
            Self::Record => "A record",
        }
    }
}

/// Pure. Every type `clinical.note…` → Note; `clinical.allergy…` → AllergyLine;
/// `clinical.medication…` → MedicationLine; `demographic.…` → DemographicEntry; empty, mixed or
/// anything else → Record. Of the allergy sets, a "none known" assertion with nothing but
/// retractions beside it → AllergyNone.
pub fn statement_kind(event_types: &[String]) -> StatementKind {
    // The first prefix every type shares; an empty set has none.
    const KINDS: [(&str, StatementKind); 4] = [
        ("clinical.note", StatementKind::Note),
        ("clinical.allergy", StatementKind::AllergyLine),
        ("clinical.medication", StatementKind::MedicationLine),
        ("demographic.", StatementKind::DemographicEntry),
    ];
    let kind = KINDS
        .iter()
        .find(|(prefix, _)| {
            !event_types.is_empty() && event_types.iter().all(|t| t.starts_with(prefix))
        })
        .map_or(StatementKind::Record, |(_, kind)| *kind);
    const NONE: &str = "clinical.allergy-none.asserted";
    const STRUCK: &str = "clinical.allergy-retraction.asserted";
    if kind == StatementKind::AllergyLine
        && event_types.iter().any(|t| t == NONE)
        && event_types.iter().all(|t| t == NONE || t == STRUCK)
    {
        return StatementKind::AllergyNone;
    }
    kind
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
/// whose `kind` this build does not know is an error, never skipped: db/097's four kinds are
/// final (a new kind is a new function), so one can only be a defect, and a dropped mark would
/// hide a move from the clinician. (The jsonb shape lets a later slice add KEYS, which are
/// ignored.)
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
        out.push(parse_mark(&serde_json::from_str(&r.get::<_, String>(0))?)?);
    }
    Ok(out)
}

/// One object of `cairn_reattribution_marks` as a [`Mark`]; an unknown kind is an error (see
/// [`marks`]). A missing key is an error, never a default: a mark that cannot say what it is about
/// must not be drawn as if it could. `mover_name` may be JSON null (this node cannot name the key)
/// but never missing. So `event_types` is required on every kind and `events` on
/// `arrived` and `waiting-here`, each an array of strings (of uuids, for `events`); an element
/// that is not one is an error, never dropped. A slip's or a waiting-to-arrive line's `events`
/// is never read: db/097 writes none, and the struct keeps them empty.
fn parse_mark(v: &serde_json::Value) -> anyhow::Result<Mark> {
    let text = |k: &str| {
        v[k].as_str()
            .ok_or_else(|| anyhow::anyhow!("cairn_reattribution_marks: no `{k}` in {v}"))
    };
    let word = text("kind")?;
    let kind = MarkKind::from_word(word).ok_or_else(|| {
        anyhow::anyhow!("cairn_reattribution_marks: unknown kind `{word}` in {v}")
    })?;
    let strings = |k: &str| -> anyhow::Result<Vec<&str>> {
        let bad = || anyhow::anyhow!("cairn_reattribution_marks: `{k}` is not strings in {v}");
        v[k].as_array()
            .ok_or_else(bad)?
            .iter()
            .map(|x| x.as_str().ok_or_else(bad))
            .collect()
    };
    let events = match kind {
        MarkKind::Arrived | MarkKind::WaitingHere => strings("events")?
            .into_iter()
            .map(str::parse)
            .collect::<Result<_, _>>()
            .with_context(|| format!("cairn_reattribution_marks: `events` not uuids in {v}"))?,
        MarkKind::Left | MarkKind::WaitingToArrive => Vec::new(),
    };
    Ok(Mark {
        move_id: text("move")?
            .parse()
            .with_context(|| format!("cairn_reattribution_marks: `move` not a uuid in {v}"))?,
        kind,
        mover_key: text("mover_key")?.to_string(),
        mover_name: match v.get("mover_name") {
            Some(serde_json::Value::Null) => None,
            _ => Some(text("mover_name")?.to_string()),
        },
        recorded_at: DateTime::parse_from_rfc3339(text("recorded_at")?)
            .with_context(|| format!("cairn_reattribution_marks: `recorded_at` not a time in {v}"))?
            .with_timezone(&Utc),
        reason: text("reason")?.to_string(),
        events,
        event_types: strings("event_types")?
            .into_iter()
            .map(str::to_string)
            .collect(),
        countersigned: parse_countersigned(v)?,
    })
}

/// The three countersigner keys of one object: all absent is `None` (the move never waited, or
/// the mark is not an arrival or a slip). Present, `countersigner_key` must be text and
/// `in_effect_at` a time, never guessed; `countersigner_name` is text or JSON null (this node
/// cannot name the key), never missing, as `mover_name`.
fn parse_countersigned(v: &serde_json::Value) -> anyhow::Result<Option<Countersigned>> {
    const KEYS: [&str; 3] = ["countersigner_key", "countersigner_name", "in_effect_at"];
    if KEYS.iter().all(|k| v.get(k).is_none()) {
        return Ok(None);
    }
    let bad = |k: &str| anyhow::anyhow!("cairn_reattribution_marks: no text `{k}` in {v}");
    v["countersigner_key"]
        .as_str()
        .ok_or_else(|| bad("countersigner_key"))?;
    let name = match v.get("countersigner_name") {
        Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(s)) => Some(s.clone()),
        _ => return Err(bad("countersigner_name")),
    };
    let at = v["in_effect_at"]
        .as_str()
        .ok_or_else(|| bad("in_effect_at"))?;
    let in_effect_at = DateTime::parse_from_rfc3339(at)
        .with_context(|| format!("cairn_reattribution_marks: `in_effect_at` not a time in {v}"))?
        .with_timezone(&Utc);
    Ok(Some(Countersigned { name, in_effect_at }))
}

#[cfg(test)]
#[path = "reattribution_marks_tests.rs"]
mod tests;
