//! The possible-duplicate worklist's node reads (repair path R5b, #680; design page "R5b — the
//! worklist, designed 2026-10-08"): the front door's tray, "Possible duplicates (N)".
//!
//! Every row comes from db/057's `match_proposal_open` — the ONE "still needs a human" predicate
//! the banner shares — and an entry is a PAIR OF RECORDS, not a proposal row: two charts of one
//! person proposed against one other person are one entry, counted once. A record's key is
//! `COALESCE(person_member.person_id, chart)` (a never-linked chart is a record of one), the same
//! `person_member` notion db/057 uses for "same record", so the count, the list and the view can
//! never disagree about who is one person.
//!
//! Two reads, split by cost: [`worklist_count`] is ONE statement (the front door pays for it on
//! every show); [`worklist`] reads the rows, groups them here ([`group_by_record_pair`], pure),
//! and only then pays for the shown entries: ONE statement for their veto and dispute flags
//! ([`with_pair_flags`] folds them in) and the two records of each. The flags are deliberately
//! NOT in the row query: `cairn_match_veto` per OPEN row would make every front-door return wait
//! on the whole backlog, on the connection the funnel's search shares.
//!
//! The two stages have two types, so the flags cannot be forgotten: the grouping makes a
//! [`RecordPairEntry`] (no flags at all), and [`with_pair_flags`] is the only way to turn one into
//! the [`WorklistEntry`] the tray shows. An entry whose flags were never read would otherwise look
//! exactly like one read and found clean — and the veto and dispute notes would silently vanish.
use super::{is_another_record, Band, DISPUTED_SQL};
use crate::db_diagnosis::operator_chain;
use crate::patient::person::person_charts;
use anyhow::Context;
use cairn_medication_view::ChartSet;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use tokio_postgres::GenericClient;
use uuid::Uuid;

/// One open proposal, as the list query reads it: both charts and the record each belongs to.
/// Canonical order: `low < high`. No veto or dispute flag — those are read afterwards for the
/// shown entries only (see the module doc).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposalRow {
    pub low: Uuid,
    pub high: Uuid,
    /// `COALESCE(person_member.person_id, low)` — the record `low` belongs to.
    pub low_record: Uuid,
    pub high_record: Uuid,
    pub band: Band,
    /// A human accepted the pair as the same person: `status = 'accepted'`, read in SQL as the
    /// banner reads it (`open_proposals_touching`), so "accepted" is spelled the same way in both.
    pub accepted: bool,
    /// When the proposal was written, epoch milliseconds — ordering only.
    pub created_ms: i64,
}

/// One pair of records as the grouping finds it, BEFORE its veto and dispute flags are read.
/// Deliberately has no flag fields: [`with_pair_flags`] turns it into a [`WorklistEntry`].
/// Field meanings are [`WorklistEntry`]'s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordPairEntry {
    pub newer_record: Uuid,
    pub older_record: Uuid,
    pub open_chart: Uuid,
    pub older_chart: Uuid,
    pub pairs: Vec<(Uuid, Uuid)>,
    pub band: Band,
    pub accepted: bool,
    pub newest_ms: i64,
}

/// One tray entry: every open proposal between ONE pair of records, with its flags read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorklistEntry {
    /// The record holding the most recently registered chart; Review opens it.
    pub newer_record: Uuid,
    pub older_record: Uuid,
    /// The newer record's side of the entry's newest proposal — the chart Review opens.
    pub open_chart: Uuid,
    /// The other side of that same proposal — what Review compares against.
    pub older_chart: Uuid,
    /// Every open pair this entry stands for, canonical `(low, high)`, sorted, no duplicates.
    pub pairs: Vec<(Uuid, Uuid)>,
    /// The strongest band over the pairs (`AutoCandidate` over `Review`).
    pub band: Band,
    /// The pairs' veto and dispute flags, ORed: `vetoed` if any pair is vetoed by the db/016 floor
    /// NOW, `disputed` if an un-attested unlink stands for any (`DISPUTED_SQL`, ADR-0078). `Err`
    /// when the one flags read failed: the flags are UNKNOWN, never "neither" (principle 4), and
    /// the entry still shows (#757).
    pub flags: Result<PairFlag, String>,
    /// A human already accepted any pair as the same person (status `accepted`, #736).
    pub accepted: bool,
    /// The newest of the pairs' `created_ms` — orders the tray, newest first.
    pub newest_ms: i64,
}

/// An entry with both records read in full (`person_charts`). Each side is its own `Result`: a
/// record that could not be read is that side's failure alone, worded with the chart it was read
/// through ("reading the record of chart …"), and the other side and the other entries stand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorklistItem {
    pub entry: WorklistEntry,
    pub newer: Result<ChartSet, String>,
    pub older: Result<ChartSet, String>,
}

/// The tray: the newest entries read in full, and the count of ALL entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worklist {
    pub items: Vec<WorklistItem>,
    pub total: usize,
}

/// The millisecond a UUIDv7 chart id was minted — its registration time, as the registering
/// node's clock claimed it. Used only to decide which record Review opens; never shown.
pub fn registered_ms(id: Uuid) -> u64 {
    (id.as_u128() >> 80) as u64
}

/// Group open proposals into entries, one per pair of RECORDS; newest proposal first. **Pure.**
///
/// - A row whose two record keys are equal is no entry (they read as one record — db/057 already
///   drops it; kept here so a direct caller cannot be wrong).
/// - **Newer record**: the record holding the chart with the latest UUIDv7 time among the charts
///   the entry's pairs name; a tie goes to the SMALLER chart id.
/// - **`open_chart`**: the newer record's side of the entry's NEWEST proposal (what Review opens);
///   `older_chart` its other side. A `created_ms` tie picks the smaller `(low, high)`.
/// - `band` the strongest; `accepted` if ANY pair is. There are no veto / dispute flags yet:
///   they are read later, for the shown entries only, and folded in by [`with_pair_flags`].
/// - Ordering: `newest_ms` descending, then `(newer_record, older_record)` ascending — so the same
///   rows in any order give the same entries.
pub fn group_by_record_pair(rows: &[ProposalRow]) -> Vec<RecordPairEntry> {
    let mut groups: BTreeMap<(Uuid, Uuid), Vec<&ProposalRow>> = BTreeMap::new();
    for r in rows.iter().filter(|r| r.low_record != r.high_record) {
        let key = (
            r.low_record.min(r.high_record),
            r.low_record.max(r.high_record),
        );
        groups.entry(key).or_default().push(r);
    }
    let mut entries: Vec<RecordPairEntry> = groups.into_values().map(entry_of).collect();
    entries.sort_by(|a, b| {
        b.newest_ms
            .cmp(&a.newest_ms)
            .then_with(|| (a.newer_record, a.older_record).cmp(&(b.newer_record, b.older_record)))
    });
    entries
}

/// One entry from its (non-empty) group of rows. **Pure.**
fn entry_of(group: Vec<&ProposalRow>) -> RecordPairEntry {
    // Every chart the pairs name, with its record.
    let charts = group
        .iter()
        .flat_map(|r| [(r.low, r.low_record), (r.high, r.high_record)]);
    let (_, newer_record) = charts
        .max_by_key(|(chart, _)| (registered_ms(*chart), Reverse(*chart)))
        .expect("a group has at least one row");
    let newest = group
        .iter()
        .max_by_key(|r| (r.created_ms, Reverse((r.low, r.high))))
        .expect("a group has at least one row");
    let (open_chart, older_chart, older_record) = if newest.low_record == newer_record {
        (newest.low, newest.high, newest.high_record)
    } else {
        (newest.high, newest.low, newest.low_record)
    };
    let mut pairs: Vec<(Uuid, Uuid)> = group.iter().map(|r| (r.low, r.high)).collect();
    pairs.sort();
    pairs.dedup();
    RecordPairEntry {
        newer_record,
        older_record,
        open_chart,
        older_chart,
        pairs,
        band: group
            .iter()
            .map(|r| &r.band)
            .max()
            .expect("a group has at least one row")
            .clone(),
        accepted: group.iter().any(|r| r.accepted),
        newest_ms: newest.created_ms,
    }
}

/// The veto and dispute flags of each canonical pair, as [`read_pair_flags`] reads them.
pub type FlagsByPair = HashMap<(Uuid, Uuid), PairFlag>;

/// One pair's two flags.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PairFlag {
    /// The db/016 veto floor finds a disagreement between the two charts NOW.
    pub vetoed: bool,
    /// An un-attested unlink stands for the pair (`DISPUTED_SQL`, ADR-0078).
    pub disputed: bool,
}

impl PairFlag {
    /// The flags of two pairs taken together: each set if EITHER pair's is. The ONE fold of
    /// pairs into an entry (the banner's grouping and the tray's [`with_pair_flags`]), so a new
    /// flag is folded by adding it here, never by finding every hand-written `|=`. **Pure.**
    pub fn or(self, other: PairFlag) -> PairFlag {
        PairFlag {
            vetoed: self.vetoed || other.vetoed,
            disputed: self.disputed || other.disputed,
        }
    }
}

/// The tray entry for `entry`: `vetoed` / `disputed` set if ANY of its pairs is. **Pure.**
///
/// `flags` is the ONE flags read's result: when it failed, every entry carries that error as its
/// flags (unknown, #757) rather than the whole tray failing or the entry reading clean.
///
/// [`read_pair_flags`] returns a row for every pair it is given — it reads the pairs straight
/// from its input and does not re-check that their proposals are still open — so in
/// [`worklist`] no pair is ever missing here. A pair missing from `flags` can only come from a
/// caller passing pairs that were never read; it counts as neither, adding no false note.
pub fn with_pair_flags(
    entry: RecordPairEntry,
    flags: &Result<FlagsByPair, String>,
) -> WorklistEntry {
    let flags = flags.as_ref().map_err(Clone::clone).map(|flags| {
        entry
            .pairs
            .iter()
            .map(|pair| flags.get(pair).copied().unwrap_or_default())
            .fold(PairFlag::default(), PairFlag::or)
    });
    WorklistEntry {
        newer_record: entry.newer_record,
        older_record: entry.older_record,
        open_chart: entry.open_chart,
        older_chart: entry.older_chart,
        pairs: entry.pairs,
        band: entry.band,
        flags,
        accepted: entry.accepted,
        newest_ms: entry.newest_ms,
    }
}

/// The open proposals with both sides' record keys — the ONE spelling of a record key, shared
/// by the count and the list. A record key is `COALESCE(person_member.person_id, chart)`.
const RECORDS_FROM: &str = "\
      FROM match_proposal_open \
      LEFT JOIN person_member a ON a.patient_id = patient_low \
      LEFT JOIN person_member b ON b.patient_id = patient_high";
const LOW_RECORD: &str = "COALESCE(a.person_id, patient_low)";
const HIGH_RECORD: &str = "COALESCE(b.person_id, patient_high)";

/// "Possible duplicates (N)": the number of distinct pairs of RECORDS with an open proposal.
/// ONE statement, no per-chart reads, and deliberately NO veto or dispute column — the front
/// door pays for this on every show, and `cairn_match_veto` is paid only for the shown entries,
/// never by the count.
pub async fn worklist_count(client: &(impl GenericClient + Sync)) -> anyhow::Result<usize> {
    // `lr <> hr` is DEFENSIVE ONLY: db/057 already excludes a pair whose charts read as one
    // record, so no open row has equal record keys today. It stays so the count and
    // `group_by_record_pair` (which drops such a row too) cannot disagree if the view changes.
    let sql = format!(
        "SELECT count(*) FROM (SELECT DISTINCT LEAST(lr, hr), GREATEST(lr, hr) \
           FROM (SELECT {LOW_RECORD} AS lr, {HIGH_RECORD} AS hr {RECORDS_FROM}) r \
          WHERE lr <> hr) s"
    );
    let n: i64 = client
        .query_one(&sql, &[])
        .await
        .context("counting the open possible duplicates")?
        .get(0);
    Ok(n as usize)
}

/// The veto and dispute flags of exactly `pairs` (canonical), in ONE statement. `DISPUTED_SQL` is
/// written over `match_proposal_open`'s column names, so the unnest's columns are aliased to
/// `patient_low` / `patient_high` and the one spelling of "disputed" reads them unchanged.
pub async fn read_pair_flags(
    client: &(impl GenericClient + Sync),
    pairs: &[(Uuid, Uuid)],
) -> anyhow::Result<FlagsByPair> {
    if pairs.is_empty() {
        return Ok(FlagsByPair::new());
    }
    let lows: Vec<String> = pairs.iter().map(|p| p.0.to_string()).collect();
    let highs: Vec<String> = pairs.iter().map(|p| p.1.to_string()).collect();
    let sql = format!(
        "SELECT u.patient_low::text AS low, u.patient_high::text AS high, \
                EXISTS (SELECT 1 FROM cairn_match_veto(u.patient_low, u.patient_high)) AS vetoed, \
                {DISPUTED_SQL} AS disputed \
           FROM unnest($1::text[]::uuid[], $2::text[]::uuid[]) AS u(patient_low, patient_high)"
    );
    let rows = client
        .query(&sql, &[&lows, &highs])
        .await
        .context("reading the veto and dispute flags of the shown possible duplicates")?;
    rows.iter()
        .map(|r| {
            let pair = (
                r.get::<_, String>("low").parse()?,
                r.get::<_, String>("high").parse()?,
            );
            let flag = PairFlag {
                vetoed: r.get("vetoed"),
                disputed: r.get("disputed"),
            };
            Ok((pair, flag))
        })
        .collect()
}

/// The tray item for `entry` once both records are read, or `None` to leave it out. **Pure.**
///
/// Left out ONLY when both records were read and they share a chart: a link landed between the
/// list read and these reads, so the two now read as one record (the race [`worklist`] documents).
/// A side that could not be read is never grounds to hide the entry — the possible duplicate is
/// still shown, with that side's error in its place.
pub fn item_of(
    entry: WorklistEntry,
    newer: Result<ChartSet, String>,
    older: Result<ChartSet, String>,
) -> Option<WorklistItem> {
    if let (Ok(n), Ok(o)) = (&newer, &older) {
        if !is_another_record(o, n) {
            return None;
        }
    }
    Some(WorklistItem {
        entry,
        newer,
        older,
    })
}

/// One side's record, read through `chart`; a failure is worded with the chart and returned as
/// that side's own error rather than failing the list. The banner's `possible_duplicates` reads
/// each other record through it too, so the two surfaces word an unread record alike (#757).
pub(super) async fn record_of(
    client: &(impl GenericClient + Sync),
    chart: Uuid,
) -> Result<ChartSet, String> {
    // `operator_chain`, never `{e:#}`: it keeps the SQLSTATE / DETAIL / HINT on one line (#467).
    person_charts(client, chart)
        .await
        .with_context(|| format!("reading the record of chart {chart}"))
        .map_err(|e| operator_chain(&e))
}

/// The worklist: every entry grouped, the newest `limit` read in full (both records).
///
/// Cost, in order: ONE row query over `match_proposal_open` (this query adds no per-row function
/// call of its own; the VIEW has made one per open row since db/088, two index reads of
/// `patient_registration` to keep a pair across the synthetic line off the list, ADR-0115), the
/// grouping (pure), ONE flags statement for the shown entries' pairs, then two record reads per
/// shown entry. The flags' cost therefore grows with `limit`, not with the backlog.
///
/// `total` is the number of entries at read time. An entry whose two records have meanwhile
/// come to share a chart (a link landing between this function's reads) is not shown; `total`
/// still counts it, so "N more" can be one high in that race — the next read is exact. A side
/// whose record could not be read is kept, carrying its error (see [`WorklistItem`]); a failed
/// flags read is kept the same way, as each entry's unknown flags ([`WorklistEntry::flags`]).
pub async fn worklist(
    client: &(impl GenericClient + Sync),
    limit: usize,
) -> anyhow::Result<Worklist> {
    let sql = format!(
        "SELECT patient_low::text AS low, patient_high::text AS high, \
                ({LOW_RECORD})::text AS low_record, ({HIGH_RECORD})::text AS high_record, \
                band, status = 'accepted' AS accepted, \
                (extract(epoch FROM created_at) * 1000)::bigint AS created_ms \
         {RECORDS_FROM} \
         ORDER BY created_at DESC, patient_low, patient_high"
    );
    let rows = client
        .query(&sql, &[])
        .await
        .context("reading the open possible duplicates")?;
    let parse = |r: &tokio_postgres::Row, col: &str| -> anyhow::Result<Uuid> {
        Ok(r.get::<_, String>(col).parse()?)
    };
    let rows: Vec<ProposalRow> = rows
        .iter()
        .map(|r| {
            Ok(ProposalRow {
                low: parse(r, "low")?,
                high: parse(r, "high")?,
                low_record: parse(r, "low_record")?,
                high_record: parse(r, "high_record")?,
                band: Band::parse(r.get("band")),
                accepted: r.get("accepted"),
                created_ms: r.get("created_ms"),
            })
        })
        .collect::<anyhow::Result<_>>()?;
    let entries = group_by_record_pair(&rows);
    let total = entries.len();
    let shown: Vec<RecordPairEntry> = entries.into_iter().take(limit).collect();
    let shown_pairs: Vec<(Uuid, Uuid)> = shown.iter().flat_map(|e| e.pairs.clone()).collect();
    // A failed flags read is every shown entry's unknown flags, never the tray's error (#757).
    let flags = read_pair_flags(client, &shown_pairs)
        .await
        .map_err(|e| operator_chain(&e));
    let mut items = Vec::new();
    for entry in shown {
        let entry = with_pair_flags(entry, &flags);
        let newer = record_of(client, entry.open_chart).await;
        let older = record_of(client, entry.older_chart).await;
        items.extend(item_of(entry, newer, older));
    }
    Ok(Worklist { items, total })
}

#[cfg(test)]
#[path = "worklist_tests.rs"]
mod tests;
