//! Pure tests of the worklist's grouping (`group_by_record_pair`), flags and item rules. Kept
//! beside `worklist.rs` rather than inside it so that file stays under its line budget (#757).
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
        band: Band::Review,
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
    r1.band = Band::AutoCandidate;
    let mut r2 = row(a2, b, a1, b, 2);
    r2.accepted = true;
    let got = &group_by_record_pair(&[r1, r2])[0];
    assert_eq!(got.band, Band::AutoCandidate);
    assert!(got.accepted);
}

/// The band is a closed set read ONCE at the row boundary (#756): db/017's two spellings parse
/// to their variants, anything else is kept as `Other` and ranks BELOW both, so "the strongest"
/// is `max()` and an unknown band can never outrank a known one. Only `AutoCandidate` is strong.
#[test]
fn a_band_parses_once_and_orders_by_strength() {
    assert_eq!(Band::parse("review"), Band::Review);
    assert_eq!(Band::parse("auto_candidate"), Band::AutoCandidate);
    let odd = Band::parse("auto_candidat");
    assert_eq!(odd, Band::Other("auto_candidat".into()));
    assert!(odd < Band::Review && Band::Review < Band::AutoCandidate);
    assert!(Band::AutoCandidate.is_strong());
    assert!(!Band::Review.is_strong() && !odd.is_strong());
}

/// `PairFlag::or` is the ONE fold of two pairs' flags (#756): each flag set if EITHER side's is.
#[test]
fn pair_flags_or_sets_each_flag_from_either_side() {
    let vetoed = PairFlag {
        vetoed: true,
        disputed: false,
    };
    let disputed = PairFlag {
        vetoed: false,
        disputed: true,
    };
    let both = PairFlag {
        vetoed: true,
        disputed: true,
    };
    assert_eq!(vetoed.or(disputed), both);
    assert_eq!(PairFlag::default().or(vetoed), vetoed);
    assert_eq!(
        PairFlag::default().or(PairFlag::default()),
        PairFlag::default()
    );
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
