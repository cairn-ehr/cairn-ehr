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
use super::{is_another_record, DISPUTED_SQL};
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
    pub band: String,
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
    pub band: String,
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
    /// The strongest band over the pairs (`auto_candidate` over `review`).
    pub band: String,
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

/// The band's strength, for "the strongest of the pairs".
fn band_rank(band: &str) -> u8 {
    match band {
        "auto_candidate" => 2,
        "review" => 1,
        _ => 0,
    }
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
            .max_by_key(|r| band_rank(&r.band))
            .map(|r| r.band.clone())
            .unwrap_or_default(),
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
        let mut ored = PairFlag::default();
        for pair in &entry.pairs {
            let f = flags.get(pair).copied().unwrap_or_default();
            ored.vetoed |= f.vetoed;
            ored.disputed |= f.disputed;
        }
        ored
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
    person_charts(client, chart)
        .await
        .with_context(|| format!("reading the record of chart {chart}"))
        .map_err(|e| format!("{e:#}"))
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
                band: r.get("band"),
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
        .map_err(|e| format!("{e:#}"));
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
mod tests {
    use super::*;

    /// A chart id whose UUIDv7 time is `ms`, with `n` telling ids of one millisecond apart.
    fn at(ms: u64, n: u128) -> Uuid {
        Uuid::from_u128(((ms as u128) << 80) | n)
    }
    fn row(low: Uuid, high: Uuid, lr: Uuid, hr: Uuid, created_ms: i64) -> ProposalRow {
        ProposalRow {
            low: low.min(high),
            high: low.max(high),
            low_record: if low < high { lr } else { hr },
            high_record: if low < high { hr } else { lr },
            band: "review".into(),
            accepted: false,
            created_ms,
        }
    }

    #[test]
    fn registered_ms_reads_the_uuidv7_time() {
        assert_eq!(registered_ms(at(1_700_000_000_000, 7)), 1_700_000_000_000);
    }

    #[test]
    fn two_members_against_one_record_are_one_entry_with_both_pairs() {
        let (a1, a2, b) = (at(10, 1), at(11, 2), at(50, 3));
        let rec_a = a1; // a1 and a2 are one record keyed a1
        let rows = vec![row(a1, b, rec_a, b, 100), row(a2, b, rec_a, b, 200)];
        let got = group_by_record_pair(&rows);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].pairs.len(), 2);
        assert_eq!(got[0].newest_ms, 200);
    }

    #[test]
    fn the_newer_record_holds_the_most_recently_registered_chart_and_review_opens_it() {
        let (old, new) = (at(10, 1), at(99, 2));
        let got = group_by_record_pair(&[row(old, new, old, new, 5)]);
        assert_eq!(got[0].newer_record, new);
        assert_eq!(got[0].older_record, old);
        assert_eq!((got[0].open_chart, got[0].older_chart), (new, old));
        // Either orientation of the input row gives the same answer.
        assert_eq!(group_by_record_pair(&[row(new, old, new, old, 5)]), got);
    }

    #[test]
    fn a_registration_time_tie_goes_to_the_smaller_id() {
        let (x, y) = (at(10, 1), at(10, 2));
        let got = group_by_record_pair(&[row(x, y, x, y, 5)]);
        assert_eq!(got[0].newer_record, x);
        // x is the LOW side here: Review opens it, not the proposal's high side.
        assert_eq!((got[0].open_chart, got[0].older_chart), (x, y));
    }

    /// Review's chart is the newer RECORD's side of the newest proposal — not the newest chart,
    /// and not whichever side happens to be `high`. A = {a1, a3} (keyed a1) holds the latest
    /// registration, a3, but the newest proposal names A through a1, so Review opens a1.
    #[test]
    fn review_opens_the_newer_records_side_of_the_newest_proposal() {
        let (a1, b, a3) = (at(10, 1), at(20, 2), at(30, 3));
        let rows = vec![row(a1, b, a1, b, 200), row(a3, b, a1, b, 100)];
        let got = &group_by_record_pair(&rows)[0];
        assert_eq!(got.newer_record, a1, "A holds a3, the latest registration");
        assert_eq!(got.older_record, b);
        assert_eq!((got.open_chart, got.older_chart), (a1, b));
    }

    #[test]
    fn a_pair_inside_one_record_is_not_an_entry() {
        let (x, y) = (at(10, 1), at(11, 2));
        assert!(group_by_record_pair(&[row(x, y, x, x, 5)]).is_empty());
    }

    #[test]
    fn band_and_accepted_are_the_strongest_over_the_pairs() {
        let (a1, a2, b) = (at(10, 1), at(11, 2), at(50, 3));
        let mut r1 = row(a1, b, a1, b, 1);
        r1.band = "auto_candidate".into();
        let mut r2 = row(a2, b, a1, b, 2);
        r2.accepted = true;
        let got = &group_by_record_pair(&[r1, r2])[0];
        assert_eq!(got.band, "auto_candidate");
        assert!(got.accepted);
    }

    /// ANY pair's flag marks the entry — one pair vetoed, the OTHER disputed, both show; a pair
    /// with no flags row reads as neither.
    #[test]
    fn pair_flags_are_ored_into_the_entry() {
        let (a1, a2, b) = (at(10, 1), at(11, 2), at(50, 3));
        let entry = group_by_record_pair(&[row(a1, b, a1, b, 1), row(a2, b, a1, b, 2)]).remove(0);
        let mut flags = FlagsByPair::new();
        let vetoed = PairFlag {
            vetoed: true,
            disputed: false,
        };
        let disputed = PairFlag {
            vetoed: false,
            disputed: true,
        };
        flags.insert((a1, b), vetoed);
        flags.insert((a2, b), disputed);
        let got = with_pair_flags(entry.clone(), &Ok(flags));
        assert_eq!(
            got.flags,
            Ok(PairFlag {
                vetoed: true,
                disputed: true
            })
        );
        let none = with_pair_flags(entry, &Ok(FlagsByPair::new()));
        assert_eq!(none.flags, Ok(PairFlag::default()));
    }

    /// #757: a flags read that failed leaves every entry standing with its flags UNKNOWN — the
    /// read's error, never "neither" (principle 4: unknown is not false) — and the rest of the
    /// entry (its pairs, band, acceptance) exactly as grouped.
    #[test]
    fn a_failed_flags_read_is_every_entrys_unknown_never_clean() {
        let (x, y) = (at(10, 1), at(11, 2));
        let entry = group_by_record_pair(&[row(x, y, x, y, 5)]).remove(0);
        let failed: Result<FlagsByPair, String> = Err("reading the veto and dispute flags".into());
        let got = with_pair_flags(entry.clone(), &failed);
        assert_eq!(got.flags, Err("reading the veto and dispute flags".into()));
        assert_eq!((got.pairs, got.band), (entry.pairs, entry.band));
    }

    fn flagged(entry: RecordPairEntry) -> WorklistEntry {
        with_pair_flags(entry, &Ok(FlagsByPair::new()))
    }

    /// An unreadable side never hides a possible duplicate — on EITHER side, or both; only two
    /// readable records sharing a chart (a link landed between the reads) leave it out.
    #[test]
    fn only_two_readable_records_sharing_a_chart_leave_an_entry_out() {
        let (x, y) = (at(10, 1), at(11, 2));
        let entry = flagged(group_by_record_pair(&[row(x, y, x, y, 5)]).remove(0));
        let failed = || Err::<ChartSet, String>("reading the record of chart …".into());
        let (sx, sy) = (ChartSet::single(x), ChartSet::single(y));
        assert!(item_of(entry.clone(), failed(), Ok(sx.clone())).is_some());
        assert!(item_of(entry.clone(), Ok(sy.clone()), failed()).is_some());
        assert!(item_of(entry.clone(), failed(), failed()).is_some());
        assert!(
            item_of(entry.clone(), Ok(sy), Ok(sx)).is_some(),
            "two records: kept"
        );
        let one = ChartSet::new([x, y]).unwrap();
        assert!(
            item_of(entry, Ok(one.clone()), Ok(one)).is_none(),
            "now one record: left out"
        );
    }

    /// Two proposals of one entry written in the SAME millisecond: the smaller `(low, high)` is
    /// "the newest", whichever row comes first.
    #[test]
    fn a_created_ms_tie_inside_an_entry_picks_the_smaller_pair() {
        let (a1, a2, b) = (at(10, 1), at(11, 2), at(50, 3));
        let rows = vec![row(a2, b, a1, b, 7), row(a1, b, a1, b, 7)];
        let got = &group_by_record_pair(&rows)[0];
        assert_eq!(got.open_chart, b, "b is the newer record's chart");
        assert_eq!(
            got.older_chart, a1,
            "the newest proposal is the smaller pair, (a1, b)"
        );
        let mut rev = rows.clone();
        rev.reverse();
        assert_eq!(&group_by_record_pair(&rev)[0], got);
    }

    /// Two entries with the same `newest_ms` order by `(newer_record, older_record)`, whatever
    /// order the rows arrive in.
    #[test]
    fn entries_tied_on_newest_ms_order_by_their_records() {
        let (p, q, r, s) = (at(1, 1), at(2, 2), at(3, 3), at(4, 4));
        let rows = vec![row(r, s, r, s, 10), row(p, q, p, q, 10)];
        let got = group_by_record_pair(&rows);
        assert_eq!((got[0].newer_record, got[1].newer_record), (q, s));
        let mut rev = rows.clone();
        rev.reverse();
        assert_eq!(group_by_record_pair(&rev), got);
    }

    #[test]
    fn entries_are_newest_first_and_input_order_does_not_matter() {
        let (p, q, r, s) = (at(1, 1), at(2, 2), at(3, 3), at(4, 4));
        let rows = vec![row(p, q, p, q, 10), row(r, s, r, s, 20)];
        let got = group_by_record_pair(&rows);
        assert_eq!(got[0].newest_ms, 20);
        let mut rev = rows.clone();
        rev.reverse();
        assert_eq!(group_by_record_pair(&rev), got);
    }
}
