//! The marks a move leaves on a chart when the rule does NOT call it in effect, yet someone acted
//! on it all the same (§5.5 reattribution, slice 5b-2; #1305; design
//! `docs/superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md`, "Design — 5b-2").
//!
//! Beside `reattribution_marks` (db/097's slips and "moved here" marks), not inside it: that file
//! would pass 500 lines, and db/097's four kinds are final (a new kind is a new function). db/098's
//! `cairn_reattribution_exception_marks(charts)` answers a different, per-move question: which
//! moves were declined, or countersigned and then withdrawn, and which are in effect here with no
//! countersignature that counts.
//!
//! Flow of [`exception_marks`]: resolve the charts the notes pane shows
//! (`reattribution_marks::notes_pane_charts`, the one rule the marks and the window's Move check
//! share), ask the database once, and turn each jsonb object into an [`ExceptionMark`]. The
//! database decides every rule; this module only reads, and strictly: an unknown kind, or a key a
//! kind needs that is missing, is an error, never a mark dropped or drawn with a guess.
//!
//! A `taken-back` line and a `left-uncounted` line carry no id of the statement's events, and no
//! mark a chart id (5a's rule: a reader of a chart the statement is not on must not learn which
//! statement moved, nor to or from which chart); a `taken-back` line carries no reason either
//! (db/098 does not send one).

use crate::db_diagnosis::LocalDbFault;
use crate::reattribution_marks::notes_pane_charts;
use anyhow::Context;
use chrono::{DateTime, Utc};
use tokio_postgres::GenericClient;
use uuid::Uuid;

/// What happened to a move the rule does not call in effect, as seen from the charts read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExceptionKind {
    /// On the chart the statement stayed on (`from`): another person withdrew a waiting move that
    /// nobody had countersigned.
    Declined,
    /// On `from`: a move that was countersigned (counted or not) and then withdrawn.
    Returned,
    /// On `to`: the same move, seen from the chart it was taken back from.
    TakenBack,
    /// On `to`: a move in effect here with no countersignature that counts (db/093's
    /// `cairn_reattribution_in_effect_uncounted`).
    ArrivedUncounted,
    /// On `from`: the same move, seen from the chart its statement left.
    LeftUncounted,
}

impl ExceptionKind {
    /// The function's word for each kind; `None` for a word this build does not know.
    fn from_word(word: &str) -> Option<Self> {
        match word {
            "declined" => Some(Self::Declined),
            "returned" => Some(Self::Returned),
            "taken-back" => Some(Self::TakenBack),
            "arrived-uncounted" => Some(Self::ArrivedUncounted),
            "left-uncounted" => Some(Self::LeftUncounted),
            _ => None,
        }
    }

    /// The three kinds of the withdrawn group, each of which names who withdrew it and when.
    /// (Both tables here list every kind, so a new kind does not compile until it is placed.)
    fn is_withdrawn(self) -> bool {
        match self {
            Self::Declined | Self::Returned | Self::TakenBack => true,
            Self::ArrivedUncounted | Self::LeftUncounted => false,
        }
    }

    /// The kinds that name the move's events: never one drawn on the destination of a move that
    /// is not there (`TakenBack`) nor the slip's place (`LeftUncounted`).
    pub fn names_events(self) -> bool {
        match self {
            Self::Declined | Self::Returned | Self::ArrivedUncounted => true,
            Self::TakenBack | Self::LeftUncounted => false,
        }
    }
}

/// Who signed a follow-up, and when this node recorded it (the only time it can vouch for).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signed {
    /// The signer, when this node can name the key (`cairn_note_signer_name`).
    pub name: Option<String>,
    /// When this node recorded the follow-up event (its arrival here), not when it was signed.
    pub recorded_at: DateTime<Utc>,
}

/// The countersign that names a move: a counted one before one that is not, then the one this
/// node recorded first (db/098).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamingCountersign {
    /// The countersigner, when this node can name the key.
    pub name: Option<String>,
    /// When this node recorded the countersign.
    pub recorded_at: DateTime<Utc>,
    /// False when it was signed with a key of the mover's own (the mover's key itself, which a
    /// peer that skipped its door can send, or another key of the mover's actor): it does not
    /// count.
    pub counts: bool,
}

/// One move's exception mark on the charts read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExceptionMark {
    /// The move (the reattribution event).
    pub move_id: Uuid,
    pub kind: ExceptionKind,
    /// The key that signed the move.
    pub mover_key: String,
    /// Who moved it, when this node can name the key.
    pub mover_name: Option<String>,
    /// When the move was recorded here.
    pub recorded_at: DateTime<Utc>,
    /// The mover's reason, as signed. A peer's text: draw it on its own, never join it into a
    /// sentence. Empty on `TakenBack`: the floor does not send it (the statement is not on that
    /// chart, and the reason was written about the other chart's patient).
    pub reason: String,
    /// The move's events; empty for `TakenBack` and `LeftUncounted`, which never name one.
    pub events: Vec<Uuid>,
    /// The types of the events concerned that are held here, so the window can say what moved.
    pub event_types: Vec<String>,
    /// Who withdrew the move and when this node recorded it: `Some` for the three withdrawn
    /// kinds, `None` for the two uncounted ones.
    pub withdrawn: Option<Signed>,
    /// The countersign that names the move, when one does.
    pub countersign: Option<NamingCountersign>,
}

const EXCEPTION_MARKS_SQL: &str =
    "SELECT m::text FROM cairn_reattribution_exception_marks($1::text[]::uuid[]) m";

/// The exception marks of the charts the notes pane shows for `patient` (`notes_pane_charts`).
pub async fn exception_marks(
    client: &(impl GenericClient + Sync),
    patient: Uuid,
) -> anyhow::Result<Vec<ExceptionMark>> {
    let charts = notes_pane_charts(client, patient).await?;
    exception_marks_of(client, charts.members()).await
}

/// The exception marks of exactly `charts`, for a caller that asks about one chart alone (a move
/// between two of the charts given marks nothing). An object whose `kind` this build does not
/// know is an error, never skipped: a dropped mark would hide a move from the clinician
/// (db/097's rule, for the same reason).
pub async fn exception_marks_of(
    client: &(impl GenericClient + Sync),
    charts: &[Uuid],
) -> anyhow::Result<Vec<ExceptionMark>> {
    let shown: Vec<String> = charts.iter().map(Uuid::to_string).collect();
    let rows = client
        .query(EXCEPTION_MARKS_SQL, &[&shown])
        .await
        .map_err(|e| LocalDbFault::new("reading the exception marks on the chart", e))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(parse_exception_mark(&serde_json::from_str(
            &r.get::<_, String>(0),
        )?)?);
    }
    Ok(out)
}

/// The error every parse failure carries, so a failed read names the function it came from.
fn bad(v: &serde_json::Value, what: &str) -> anyhow::Error {
    anyhow::anyhow!("cairn_reattribution_exception_marks: {what} in {v}")
}

/// `v[key]` as text; a missing key or a non-string is an error.
fn text<'a>(v: &'a serde_json::Value, key: &str) -> anyhow::Result<&'a str> {
    v[key]
        .as_str()
        .ok_or_else(|| bad(v, &format!("no text `{key}`")))
}

/// `v[key]` as a name: JSON null when this node cannot name the key, else text; missing or any
/// other value is an error, never read as "not enrolled here".
fn name(v: &serde_json::Value, key: &str) -> anyhow::Result<Option<String>> {
    match v.get(key) {
        Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(s)) => Ok(Some(s.clone())),
        _ => Err(bad(v, &format!("no name `{key}`"))),
    }
}

/// `v[key]` as a time (the database's `timestamptz`, RFC 3339).
fn time(v: &serde_json::Value, key: &str) -> anyhow::Result<DateTime<Utc>> {
    Ok(DateTime::parse_from_rfc3339(text(v, key)?)
        .map_err(|_| bad(v, &format!("`{key}` not a time")))?
        .with_timezone(&Utc))
}

/// `v[key]` as an array of strings; an element that is not one is an error, never dropped.
fn strings<'a>(v: &'a serde_json::Value, key: &str) -> anyhow::Result<Vec<&'a str>> {
    let not = || bad(v, &format!("`{key}` is not strings"));
    v[key]
        .as_array()
        .ok_or_else(not)?
        .iter()
        .map(|x| x.as_str().ok_or_else(not))
        .collect()
}

/// One object of `cairn_reattribution_exception_marks` as an [`ExceptionMark`]. Required on every
/// kind: `move`, `kind`, `mover_key`, `mover_name` (null or text), `recorded_at`, `event_types`.
/// `basis` and `reason` are required on every kind but `taken-back`, which carries neither.
/// `events` is required on the kinds that name events and never read on the two that do not. The
/// withdrawn group's `withdrawn_by_key`, `withdrawn_by_name` and `withdrawn_at` are required on it
/// and never read on the uncounted kinds. `returned` and `taken-back` say a countersign names the
/// move (db/098 makes them those kinds BECAUSE one does), so on them the countersign is required;
/// `declined` says none does, so on it a countersign is an error (the sentence would drop it).
fn parse_exception_mark(v: &serde_json::Value) -> anyhow::Result<ExceptionMark> {
    let word = text(v, "kind")?;
    let kind =
        ExceptionKind::from_word(word).ok_or_else(|| bad(v, &format!("unknown kind `{word}`")))?;
    let events = if kind.names_events() {
        strings(v, "events")?
            .into_iter()
            .map(str::parse)
            .collect::<Result<_, _>>()
            .with_context(|| bad(v, "`events` not uuids"))?
    } else {
        Vec::new()
    };
    let withdrawn = if kind.is_withdrawn() {
        text(v, "withdrawn_by_key")?;
        Some(Signed {
            name: name(v, "withdrawn_by_name")?,
            recorded_at: time(v, "withdrawn_at")?,
        })
    } else {
        None
    };
    let reason = if kind == ExceptionKind::TakenBack {
        String::new()
    } else {
        text(v, "basis")?;
        text(v, "reason")?.to_string()
    };
    let countersign = parse_countersign(v)?;
    if matches!(kind, ExceptionKind::Returned | ExceptionKind::TakenBack) && countersign.is_none() {
        return Err(bad(v, "no countersign on a kind that says one"));
    }
    if kind == ExceptionKind::Declined && countersign.is_some() {
        return Err(bad(v, "a countersign on `declined`, which says none"));
    }
    Ok(ExceptionMark {
        move_id: text(v, "move")?
            .parse()
            .with_context(|| bad(v, "`move` not a uuid"))?,
        kind,
        mover_key: text(v, "mover_key")?.to_string(),
        mover_name: name(v, "mover_name")?,
        recorded_at: time(v, "recorded_at")?,
        reason,
        events,
        event_types: strings(v, "event_types")?
            .into_iter()
            .map(str::to_string)
            .collect(),
        withdrawn,
        countersign,
    })
}

/// The four countersign keys of one object: all absent is `None` (no countersign names the move).
/// Any present means all must be: `countersigner_key` text, `countersigner_name` null or text,
/// `countersigned_at` a time, `countersign_counts` a boolean; never guessed.
fn parse_countersign(v: &serde_json::Value) -> anyhow::Result<Option<NamingCountersign>> {
    const KEYS: [&str; 4] = [
        "countersigner_key",
        "countersigner_name",
        "countersigned_at",
        "countersign_counts",
    ];
    if KEYS.iter().all(|k| v.get(k).is_none()) {
        return Ok(None);
    }
    text(v, "countersigner_key")?;
    Ok(Some(NamingCountersign {
        name: name(v, "countersigner_name")?,
        recorded_at: time(v, "countersigned_at")?,
        counts: v["countersign_counts"]
            .as_bool()
            .ok_or_else(|| bad(v, "no boolean `countersign_counts`"))?,
    }))
}

#[cfg(test)]
#[path = "reattribution_exception_marks_tests.rs"]
mod tests;
