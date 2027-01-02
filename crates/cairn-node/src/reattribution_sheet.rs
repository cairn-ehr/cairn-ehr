//! What a person entered on the wrong chart, for the window's move sheet (§5.5 reattribution,
//! slice 5c-2; #1302, ADR-0127; design
//! `docs/superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md`, "5c-2").
//!
//! The database decides every rule (db/099's `cairn_reattribution_sheet`); this module asks once
//! and turns the answer into types, strictly: a key that is missing, or a reason this build does
//! not know, is an error, never an entry dropped or offered with a guess.
//!
//! The charts are the caller's: `reattribution_marks::notes_pane_charts`, the charts the panes
//! show (while a link in the record is doubted, the open chart alone).

use crate::db_diagnosis::LocalDbFault;
use anyhow::Context;
use cairn_medication_view::ChartSet;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer};
use tokio_postgres::GenericClient;
use uuid::Uuid;

/// The answer: see db/099 section 4 for what each part is.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Sheet {
    /// The node's clock, which every time here was read from.
    #[serde(deserialize_with = "time")]
    pub now: DateTime<Utc>,
    pub statements: Vec<Statement>,
    /// Every time the person worked here in the last 24 h on something that reads on another chart
    /// now: several for one note. Nothing says what or where.
    #[serde(deserialize_with = "times")]
    pub gone: Vec<DateTime<Utc>>,
    /// How many allergy and medication events on these charts this node cannot read.
    pub unread: i64,
}

/// One whole statement: what one move carries.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Statement {
    pub chart: Uuid,
    /// The entry the person pressed *Move* on.
    pub named: bool,
    /// When its beginning was made: a note's when it was started, anything else's when recorded.
    #[serde(deserialize_with = "time")]
    pub placed_at: DateTime<Utc>,
    /// The medication threads it is on; empty for a note or an allergy.
    pub threads: Vec<Uuid>,
    /// Its standing given doses, oldest first.
    pub doses: Vec<Uuid>,
    /// (`deserialize_with`: a missing key is then an error, not "it can move".)
    #[serde(deserialize_with = "Option::deserialize")]
    pub cannot: Option<Cannot>,
    /// Oldest first.
    pub events: Vec<Held>,
}

/// One event of a statement.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Held {
    pub id: Uuid,
    #[serde(rename = "type")]
    pub event_type: String,
    /// When this node recorded it.
    #[serde(deserialize_with = "time")]
    pub at: DateTime<Utc>,
    /// When a note was last typed in, `None` for anything else: the timer may commit it much later.
    #[serde(deserialize_with = "time_or_none")]
    pub ended: Option<DateTime<Utc>>,
    /// When a dose recorded as given was GIVEN, `None` for anything else. `at` is when it was
    /// charted, which may be hours later: the medication list shows this time, so the sheet must.
    #[serde(deserialize_with = "time_or_none")]
    pub given: Option<DateTime<Utc>>,
    /// The stop this dose completes, `None` for anything else. Giving a stat order signs that stop
    /// with the dose (db/082): it is part of the give, and nobody pressed *Stop*.
    #[serde(deserialize_with = "Option::deserialize")]
    pub completes: Option<Uuid>,
    /// Recorded in the last 24 h, and made at this node.
    pub fresh: bool,
    /// It begins a statement: it adds to, corrects and restores nothing.
    pub begins: bool,
    /// A note that adds to another note.
    pub adds: bool,
    /// The person wrote it (whoever signed it).
    pub wrote: bool,
    /// The person's key signed it, or they vouched for it: true of their own words too, when they
    /// signed those themselves, and false of words the quarantine timer committed for them.
    pub signed: bool,
    /// Everybody else in it, `None` for one this node cannot name.
    pub others: Vec<Option<String>>,
}

/// Why a statement cannot move now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cannot {
    /// A move of it waits for a countersignature.
    Waiting,
    /// It arrived here by a move with no countersignature that counts.
    Uncounted,
    /// A medication line reconciled with another line.
    Reconciled,
    /// Somebody is adding to the note now.
    Adding,
    /// This node cannot read it as a whole.
    Unreadable,
}

/// A time as the database writes it into jsonb (RFC 3339).
fn time<'de, D: Deserializer<'de>>(d: D) -> Result<DateTime<Utc>, D::Error> {
    let s = String::deserialize(d)?;
    parsed(&s).map_err(serde::de::Error::custom)
}

/// One that may be null; a missing key is still an error.
fn time_or_none<'de, D: Deserializer<'de>>(d: D) -> Result<Option<DateTime<Utc>>, D::Error> {
    let s = Option::<String>::deserialize(d)?;
    s.map(|s| parsed(&s).map_err(serde::de::Error::custom))
        .transpose()
}

/// A list of them.
fn times<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<DateTime<Utc>>, D::Error> {
    Vec::<String>::deserialize(d)?
        .iter()
        .map(|s| parsed(s).map_err(serde::de::Error::custom))
        .collect()
}

fn parsed(s: &str) -> Result<DateTime<Utc>, chrono::ParseError> {
    Ok(DateTime::parse_from_rfc3339(s)?.with_timezone(&Utc))
}

impl Statement {
    /// The person began it: its beginning is held here, and they wrote every beginning in it in the
    /// last 24 h at this node. What somebody else put into it since (a nurse's dose) does not
    /// change that. What they only signed, or added to somebody else's entry, is not theirs; nor
    /// is a statement with no beginning here, whose first event left may be their own stop of
    /// somebody else's medicine.
    pub fn begun_by_them(&self) -> bool {
        let mut begins = self.events.iter().filter(|e| e.begins).peekable();
        begins.peek().is_some() && begins.all(|e| e.wrote && e.fresh)
    }
}

/// Read the sheet of `charts` for the staff member `staff` (`None`: nobody is named, so only
/// `named` is answered). `named` is the event id of the entry *Move* was pressed on, or a
/// medication line's thread id.
pub async fn sheet(
    client: &(impl GenericClient + Sync),
    charts: &ChartSet,
    staff: Option<&str>,
    node_origin: &str,
    named: Option<Uuid>,
) -> anyhow::Result<Sheet> {
    let charts: Vec<String> = charts.members().iter().map(Uuid::to_string).collect();
    let answer: String = client
        .query_one(
            "SELECT cairn_reattribution_sheet($1::text[]::uuid[], $2, $3, $4::text::uuid)::text",
            &[&charts, &staff, &node_origin, &named.map(|n| n.to_string())],
        )
        .await
        .map_err(|e| LocalDbFault::new("reading what was entered on this chart", e))?
        .get(0);
    serde_json::from_str(&answer).context("cairn_reattribution_sheet answered what was not asked")
}
