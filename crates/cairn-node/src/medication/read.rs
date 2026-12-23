//! Cairn's first clinical READ path (#288 med-list slice), read over a chart SET (ADR-0076).
//!
//! Everything before this slice authored events; nothing read clinical content back out
//! in Rust. This module maps the existing medication projections into the shared
//! `cairn_medication_view` model — and it is the ONLY such mapping: the CLI verbs read
//! through it today, and the med-list UI and the future native API (ADR-0023, Phase 8) are
//! expected to wrap this same function rather than re-derive the joins.
//!
//! WHAT "A CHART" MEANS HERE (ADR-0076 decision 1). Opening a chart reads every chart in
//! its link component — the charts `cairn_person_charts` (db/054) says are this person —
//! as ONE list. A chart that was never linked is a set of one and gains no header, source
//! label or line from the combined read (pinned by the golden test in
//! `tests/combined_read.rs`). The one change it does see is #334's fix below: a group it
//! shares with ANOTHER person's chart now shows on it, flagged and withheld, where it used to
//! vanish.
//!
//! SELECTED BY MEMBERSHIP, NOT BY DISPLAY OWNER (the #334 fix). A medication group is on
//! this list when ANY of its member threads lives on a chart in the set. It used to be
//! selected by the `patient_id` column of `patient_medication_current`/`_past`, but that
//! column is `medication_group_display`'s single DISTINCT ON winner — so a group whose
//! threads spanned two charts displayed on the winner's chart only and silently vanished
//! from the other. Finding a group through its own members cannot lose it that way.
//!
//! WHY SEVERAL SMALL QUERIES AND NOT ONE JOIN. Up to fifteen statements — the chart set, the
//! set's threads and their vouches (two, #336), each group's charts, the charts a group reaches, the patient conflicts
//! on listed lines (#836), two advisory flags, whether the set holds a doubted link (skipped
//! for a never-linked chart), the holds, the cessation reasons, the two list views (one
//! builder), the membership of the groups the hazard flags name, and the lines on other
//! charts carrying this set's events (`elsewhere.rs`, #848) — answer
//! different questions over different grains (chart set, group, thread, worklist,
//! mis-reconciliation, cross-patient hazard). One join would need two levels of
//! aggregation and would be far harder for a reviewer to check against the view
//! definitions in db/031-034 and db/054. Plain queries plus an explicit assembly step in
//! Rust is the reviewer-legible shape §9 asks for, and each query is independently
//! checkable against its view.
//!
//! Generic over `GenericClient` so a caller can read through an open transaction as well
//! as a plain client. ONE SNAPSHOT (#864): on a plain client at READ COMMITTED each of these
//! statements takes a fresh snapshot, so a stop landing mid-read gave a line stopped with no
//! reason. Every production caller therefore reads through `snapshot::in_snapshot` (one
//! `REPEATABLE READ READ ONLY` transaction). The sign-off orchestrator (`signoff.rs`) reads the
//! list twice to re-check it before writing: two snapshots, a best-effort compare, NOT an
//! isolation guarantee for its writes. See `signoff.rs` and issue #335.
//!
//! UUID BINDING. `tokio-postgres` has no `ToSql`/`FromSql` impl for `uuid::Uuid` without the
//! `with-uuid-1` feature, which this crate deliberately does not enable (mirrors the
//! text-cast pattern already used throughout `cairn-node`, e.g. `medication/dose.rs`,
//! `medication/attestation.rs`, `auto_apply.rs`). So every UUID parameter is bound as text
//! and cast in SQL (`$1::text::uuid`, or `$1::text[]::uuid[]` for a list), and every UUID
//! column is cast back to text in the SELECT list and parsed on the Rust side.
use super::elsewhere::read_elsewhere;
use super::hazard::wrong_chart_reasons;
use cairn_medication_view::{
    ChartSet, MedicationHold, MedicationRow, MedicationStatus, MemberVouch, VouchState,
    WrongChartReasons,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

// The chart model, its repair instruction and its renderer moved to the shared pure crate
// when the med-list window became their second consumer (see `cairn_medication_view::chart`
// for why). Re-exported rather than relocated in every caller: these paths are the CLI's
// and the sign-off orchestrator's, and a mechanical rename across them would have buried
// the one change that matters in this commit.
pub use cairn_medication_view::{
    elsewhere_report, format_hazard_groups, PatientMedicationList, MISSING_GROUP_INSTRUCTION,
    SEPARATION_INSTRUCTION,
};

/// Read the medication list of the person `patient` is a chart of: current drugs AND
/// ceased ones, over every chart linked to `patient` (ADR-0076 decision 1).
///
/// The chart set comes from `person_charts` (db/054's `cairn_person_charts`), the one
/// answer every combined read shares; a never-linked chart is a set of one. The list
/// itself is `list_chart_set_medications` over that set — see it for what the list holds.
/// `patient` is passed on as the OPENED chart: the hazard rule needs to know which member of a
/// set holding a doubted link the clinician is signing for (#697 (b)).
pub async fn list_patient_medications(
    client: &(impl tokio_postgres::GenericClient + Sync),
    patient: Uuid,
) -> anyhow::Result<PatientMedicationList> {
    let charts = crate::patient::person::person_charts(client, patient).await?;
    list_chart_set_medications(client, &charts, patient).await
}

/// Read one medication list over a chart set that `person_charts` just answered.
///
/// PRIVATE ON PURPOSE. Its hazard rule (`medication::hazard::wrong_chart_reasons`) is relative to
/// the set it is handed, so re-reading a STALE set — the set a clinician was shown before an
/// unlink — would read a group spanning the two now-separate charts as "inside the set" and
/// drop its cross-patient withholding. The right response to a changed set is ADR-0076
/// decision 3's: refuse and reload (`signoff/rules.rs::ensure_same_charts`), never re-read
/// the old set. The only caller is `list_patient_medications`, which always reads the CURRENT
/// set.
///
/// Ceased rows are retained deliberately. A struck line stays visible on a paper drug
/// chart; dropping it here would lose that parity and would hide a drug the clinician may
/// need to see was recently stopped. They carry `MedicationStatus::Ceased` and are never
/// sign-off targets (`cairn_medication_view::sign_off_targets`).
///
/// THE ASSEMBLY, IN ORDER:
/// 1. `members` — every thread on a chart in the set, by the group it displays under.
/// 2. `groups` — the keys of `members`. THIS is the #334 fix: a group is found through its
///    own members, never through the list views' single display-winner `patient_id`.
/// 3. the rows of the two list views for exactly those groups.
/// 4. per group: the charts its threads sit on (`source_charts`) and why it is a wrong-chart
///    hazard, if it is (`wrong_chart`, from `medication::hazard::wrong_chart_reasons` over
///    the set, the `opened` chart, and every chart the group touches, `touched_charts`) —
///    reaching another chart of the same person is not a hazard, reaching someone else's is,
///    and so is any line not recorded only on the opened chart while the set holds a link the
///    node doubts (#697 (b)), and any line a synced event naming another person's chart landed
///    on (#836, `read_conflict_charts`).
/// 5. the advisory flags, each scoped to the set, and whether the set holds a doubted link
///    (an input to the hazard rule in step 4, read just before it is applied).
/// 6. last, the lines on OTHER charts that carry an event recorded for this set
///    (`PatientMedicationList::elsewhere`, #848) — every line shown above left out.
async fn list_chart_set_medications(
    client: &(impl tokio_postgres::GenericClient + Sync),
    charts: &ChartSet,
    opened: Uuid,
) -> anyhow::Result<PatientMedicationList> {
    let members = read_member_vouches(client, charts).await?;
    let groups: Vec<Uuid> = sorted_unique(members.keys().copied());

    let group_charts = read_group_charts(client, &groups).await?;
    let reached = read_cross_patient_charts(client, &groups).await?;
    let (conflicts_by_group, conflicts_by_thread) =
        read_conflict_charts(client, &groups, &members).await?;
    let reconciliation_flagged = read_reconciliation_flagged_groups(client, charts).await?;
    let coding_conflict = read_coding_conflict_groups(client, &groups).await?;
    let doubted = set_has_doubted_link(client, charts).await?;
    let holds = read_group_holds(client, &groups).await?;
    let cessation_reasons = read_cessation_reasons(client, &groups).await?;

    // Each group's wrong-chart reasons (`medication::hazard`), over EVERY chart it touches
    // (`touched_charts`: the union of three sources, any one naming a chart is enough), and
    // the charts a flagged sync conflict on its threads named (#836).
    // Over-warn, never under-warn.
    let reasons: HashMap<Uuid, WrongChartReasons> = groups
        .iter()
        .copied()
        .map(|g| {
            let touched = touched_charts(g, &group_charts, &reached, &members);
            let conflict =
                group_conflict_charts(g, &conflicts_by_group, &conflicts_by_thread, &members);
            (
                g,
                wrong_chart_reasons(charts, opened, doubted, &touched, &conflict),
            )
        })
        .collect();

    // The two chart views, each mapped by the same `list_sql` builder (see its comment for
    // why one shared column list rather than two literals), bound to the member-found groups.
    let group_strs = uuid_strings(&groups);
    let mut rows = Vec::new();
    for (view, status) in [
        ("patient_medication_current", MedicationStatus::Active),
        ("patient_medication_past", MedicationStatus::Ceased),
    ] {
        for db_row in client.query(&list_sql(view), &[&group_strs]).await? {
            let group_id: Uuid = db_row.get::<_, String>("medication_id").parse()?;
            let (shown, others) = cessation_reasons
                .get(&group_id)
                .cloned()
                .unwrap_or_default();
            let (cessation_reason, other_cessation_reasons, stopped_member_reasons) =
                reasons_for_status(status, shown, others);
            rows.push(MedicationRow {
                group_id,
                // The view's display owner (`medication_group_display`'s winner). For a
                // group spanning charts this can be any of them — `source_charts` below is
                // the field that says where the drug was recorded.
                display_chart: db_row.get::<_, String>("patient_id").parse()?,
                term: db_row.get("term"),
                coding_display: db_row.get("coding_display"),
                coding_system: db_row.get("coding_system"),
                coding_code: db_row.get("coding_code"),
                formulation: db_row.get("formulation"),
                dose_amount: db_row.get("dose_amount"),
                dose_unit: db_row.get("dose_unit"),
                sig: db_row.get("sig"),
                started_value: db_row.get("started_value"),
                started_precision: db_row.get("started_precision"),
                status,
                members: members.get(&group_id).cloned().unwrap_or_default(),
                reconciliation_flagged: reconciliation_flagged.contains(&group_id),
                coding_conflict: coding_conflict.contains(&group_id),
                // The only hazard field (#720): the `--json` `cross_patient` key is computed
                // from it at serialization.
                wrong_chart: row_reasons(&reasons, group_id),
                // Every group here came from `members`, which reads the same
                // `medication_thread_group` view as `read_group_charts`, so an entry exists
                // unless a concurrent separation re-keyed the group between the two
                // statements (on a bare client at READ COMMITTED; production reads share one
                // snapshot, #864) — in which case the group's row is normally gone too and
                // `groups_missing_from_chart` reports it.
                source_charts: group_charts.get(&group_id).cloned().unwrap_or_default(),
                // A hold rides BESIDE the status (ADR-0081): a withheld line is still Active.
                // Cessation wins over any hold (decision 5): a ceased row carries none.
                holds: if status == MedicationStatus::Active {
                    holds.get(&group_id).cloned().unwrap_or_default()
                } else {
                    vec![]
                },
                cessation_reason,
                other_cessation_reasons,
                stopped_member_reasons,
            });
        }
    }

    // DEDUPLICATE by group_id, keeping the first occurrence (issue #334). A group whose
    // member threads span two charts makes `medication_group_status` emit one row per
    // (group, patient), so the list views emit the SAME group once per chart it touches —
    // see `medication_group_cross_patient`'s view comment in db/033 for the mechanism. That
    // is now true of a group wholly INSIDE the set too (two linked charts of one person), and
    // selecting by membership returns every one of those rows. Without this dedup the group
    // would print once per chart: a duplicated drug line is a double-dose reading hazard on an
    // inpatient chart, not a cosmetic glitch. The duplicate rows are identical (every column
    // is a per-group value), so which one survives does not matter.
    let mut seen_groups: HashSet<Uuid> = HashSet::new();
    rows.retain(|row| seen_groups.insert(row.group_id));

    // Stable display order: the name the clinician actually SEES (`display_name` — coded
    // display when coded, else the asserted term), then the group id as the tiebreak.
    // Sorting on the invisible `term` when a coded display exists would file a coded drug
    // under a string the reader never sees (e.g. "Lipitor" sorted under "atorvastatin") —
    // real cognitive-load cost against the §1.2 paper-parity benchmark. Sorted in Rust
    // rather than SQL so the order cannot depend on the database's collation (ADR-0045 —
    // a locale-dependent ORDER BY is a node-local property).
    rows.sort_by(|a, b| {
        a.display_name()
            .as_bytes()
            .cmp(b.display_name().as_bytes())
            .then_with(|| a.group_id.cmp(&b.group_id))
    });

    let groups_missing_from_chart = missing_groups(groups.iter().copied(), &seen_groups);

    // The membership of every group this chart calls hazardous. It is listed for every kind of
    // hazard: separation (`medication-separate`, whose arguments these are) is the remedy only
    // for the outside-the-set case; a doubted-link line's remedy is a judgement of the link
    // (DOUBTED_LINK_INSTRUCTION), a conflict line's a new line (CONFLICT_INSTRUCTION). Scoped to the hazardous groups
    // rather than fetched for the whole chart: in normal operation both sets are empty and
    // this costs no query at all (`read_group_member_threads` returns early), whereas
    // whole-chart membership would be a second O(all members) read per chart open for data
    // nothing displays (issue #336).
    let hazardous: Vec<Uuid> = sorted_unique(
        reasons
            .iter()
            .filter(|(_, r)| r.any())
            .map(|(g, _)| *g)
            .chain(groups_missing_from_chart.iter().copied()),
    );
    let separation_targets = read_group_member_threads(client, &hazardous).await?;

    // What this set's patient has on OTHER charts' lines (#848), read last so it can leave out
    // every thread and line shown above.
    let listed_threads: Vec<Uuid> = members
        .values()
        .flatten()
        .map(|m| m.medication_id)
        .collect();
    let elsewhere = read_elsewhere(client, charts, &listed_threads, &groups).await?;

    Ok(PatientMedicationList {
        rows,
        groups_missing_from_chart,
        separation_targets,
        charts: charts.clone(),
        elsewhere,
    })
}

/// Every chart group `g` touches, from the three sources the read has — sorted, de-duplicated:
///
/// - `group_charts` (`medication_thread_group`, statement-derived): `source_charts`.
/// - `reached` (`medication_group_cross_patient.patients`), which ALSO sees a thread known only
///   through an orphan cessation (db/033, PR #219 finding 3) — the reason it is read at all.
/// - the charts of the group's `members` (`MemberVouch::patient_id`): the charts sign-off
///   WRITES to. Read in a separate statement (READ COMMITTED on a bare client; production
///   reads share one snapshot, #864), so a separation landing between two statements can leave
///   a member on a chart the first two no longer name — the rule must judge the very charts a
///   signature would go to (PR #717 review).
fn touched_charts(
    g: Uuid,
    group_charts: &HashMap<Uuid, Vec<Uuid>>,
    reached: &HashMap<Uuid, Vec<Uuid>>,
    members: &HashMap<Uuid, Vec<MemberVouch>>,
) -> Vec<Uuid> {
    let listed = [group_charts.get(&g), reached.get(&g)]
        .into_iter()
        .flatten()
        .flatten()
        .copied();
    let member_charts = members.get(&g).into_iter().flatten().map(|m| m.patient_id);
    sorted_unique(listed.chain(member_charts))
}

/// Every chart a conflict on group `g`'s threads involves (#836, #846) — sorted,
/// de-duplicated — from the two keys `read_conflict_charts` files a conflict under:
///
/// - `by_group`: the group the SQL mapped the flagged thread to. The only key for a flag on a
///   thread OUTSIDE the set, which has no `members` entry.
/// - `by_thread`, reached through `g`'s `members`: the threads sign-off WRITES to. The conflict
///   read is a separate statement (READ COMMITTED on a bare client; #864 gives production one
///   snapshot), so a reconciliation or separation landing between it and the member read can
///   file a member's flag under a group this read is not showing, and a group-only lookup would read the line as clean — the same hardening, and
///   for the same reason, as `touched_charts` (PR #845 review).
fn group_conflict_charts(
    g: Uuid,
    by_group: &HashMap<Uuid, Vec<Uuid>>,
    by_thread: &HashMap<Uuid, Vec<Uuid>>,
    members: &HashMap<Uuid, Vec<MemberVouch>>,
) -> Vec<Uuid> {
    let via_members = members
        .get(&g)
        .into_iter()
        .flatten()
        .filter_map(|m| by_thread.get(&m.medication_id))
        .flatten();
    sorted_unique(
        by_group
            .get(&g)
            .into_iter()
            .flatten()
            .chain(via_members)
            .copied(),
    )
}

/// A row's wrong-chart reasons, looked up in the map the read built over `groups`. Every row
/// is bound to those same groups, so a miss cannot happen today; if it ever did, the row's
/// charts would be unknown, and unknown must not read as safe — so it is withheld, worded as
/// the pre-#697 outside case. The one fallback in this rule that could otherwise under-warn.
fn row_reasons(reasons: &HashMap<Uuid, WrongChartReasons>, group: Uuid) -> WrongChartReasons {
    reasons.get(&group).copied().unwrap_or(WrongChartReasons {
        outside_set: true,
        ..WrongChartReasons::default()
    })
}

/// Groups with a member thread on a chart in the set but no row on the list — sorted.
///
/// A DEFENSIVE NET, not an expected state. Before the combined read this was how #334 was
/// caught: a cross-chart group displayed only on its display-winner's chart, so the other
/// chart's thread had nowhere to show. Rows are now selected by the very groups `members`
/// found, so by construction this is empty — unless a list view drops a group it should
/// emit (a projection defect), or a concurrent reconciliation/separation re-keys a group
/// between this read's statements. Either way the list is INCOMPLETE and every renderer must
/// say so; kept rather than deleted because "cannot happen" is exactly the claim a silent
/// omission of a drug would need to be wrong about only once.
fn missing_groups(member_groups: impl Iterator<Item = Uuid>, shown: &HashSet<Uuid>) -> Vec<Uuid> {
    sorted_unique(member_groups.filter(|g| !shown.contains(g)))
}

/// Collect ids into ascending, de-duplicated order — Rust's own `Uuid` ordering, so no
/// result this module returns depends on the database agreeing about order (ADR-0045).
fn sorted_unique(ids: impl Iterator<Item = Uuid>) -> Vec<Uuid> {
    let mut v: Vec<Uuid> = ids.collect();
    v.sort();
    v.dedup();
    v
}

/// Ids as the `text[]` this module binds (see the module's "UUID BINDING" note).
fn uuid_strings(ids: &[Uuid]) -> Vec<String> {
    ids.iter().map(Uuid::to_string).collect()
}

/// Parse a `text[]` column of uuids into a sorted, de-duplicated list.
fn parse_uuid_list(texts: Vec<String>) -> anyhow::Result<Vec<Uuid>> {
    let ids: Result<Vec<Uuid>, uuid::Error> = texts.iter().map(|t| t.parse()).collect();
    Ok(sorted_unique(ids?.into_iter()))
}

/// The chart query for one of the two list views, written ONCE.
///
/// `view` is ALWAYS one of the two compile-time literals in `list_chart_set_medications`'s
/// loop — never a runtime value, so this is not a SQL-injection surface (the groups are
/// still a bind parameter; only the relation name is interpolated, and identifiers cannot
/// be bound). Sharing one builder is what keeps the two queries from drifting into reading
/// different columns from the two views — a divergence no assertion would obviously catch.
///
/// Filtered by GROUP (`medication_id` is the view's group key), never by the view's
/// `patient_id`: that column is the display winner, and filtering on it is what lost a
/// cross-chart group from every chart but one (#334). The caller binds the groups its
/// members were found in.
///
/// The column list is deliberately the subset `patient_medication_current` and
/// `patient_medication_past` genuinely SHARE: `_past` also carries
/// `stopped_value`/`stopped_precision`/`reason`, and each view must keep its own column set
/// stable across migrations (the db/033 replay-safety constraint on `CREATE OR REPLACE
/// VIEW` — a widened view must stay append-only, or a live node's re-replay of an earlier
/// migration fails).
fn list_sql(view: &str) -> String {
    format!(
        "SELECT medication_id::text AS medication_id, \
         patient_id::text AS patient_id, term, formulation, dose_amount, \
         dose_unit, sig, started_value, started_precision, coding_display, coding_system, coding_code \
         FROM {view} WHERE medication_id = ANY($1::text[]::uuid[])"
    )
}

/// The holds in force or pending on each group (db/059 `cairn_medication_group_holds`), latest
/// start first (ADR-0081). The ORDER BY is ours: a set-returning function's internal order
/// is not a caller guarantee. Instants come back as RFC 3339 UTC text to the second (a hold
/// until 08:00:45 is still in force at 08:00:30, so minutes would mislead), and an open
/// hold's end as the wire's own `"reviewed"`, never null.
///
/// Each hold also carries the instant a recorded release will end it, when that is still
/// ahead (#835, db/059 `cairn_medication_hold_release_pending`). Both functions are asked at
/// ONE instant, `n.now`, read once in the FROM clause: `clock_timestamp()` in the select list
/// would be re-evaluated per row, and a release could then be both "not yet" for the fold and
/// "not pending" for the predicate, so said nowhere.
async fn read_group_holds(
    client: &(impl tokio_postgres::GenericClient + Sync),
    groups: &[Uuid],
) -> anyhow::Result<HashMap<Uuid, Vec<MedicationHold>>> {
    const FMT: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'";
    let sql = format!(
        "SELECT group_id::text AS group_id, medication_id::text AS medication_id, \
         withhold_event_id::text AS withhold_event_id, reason, withholder_kid, pending, \
         to_char(starts_at AT TIME ZONE 'UTC', {FMT}) AS starts_at_txt, \
         CASE WHEN until_reviewed THEN 'reviewed' \
              ELSE to_char(until_at AT TIME ZONE 'UTC', {FMT}) END AS until_at, \
         to_char(cairn_medication_hold_release_pending(withhold_event_id, n.now) \
                 AT TIME ZONE 'UTC', {FMT}) AS release_pending \
         FROM (SELECT clock_timestamp() AS now) n, \
              cairn_medication_group_holds($1::text[]::uuid[], n.now) \
         ORDER BY group_id, starts_at DESC, withhold_event_id"
    );
    let mut out: HashMap<Uuid, Vec<MedicationHold>> = HashMap::new();
    for r in client.query(&sql, &[&uuid_strings(groups)]).await? {
        let group: Uuid = r.get::<_, String>("group_id").parse()?;
        out.entry(group).or_default().push(MedicationHold {
            withhold_event_id: r.get::<_, String>("withhold_event_id").parse()?,
            medication_id: r.get::<_, String>("medication_id").parse()?,
            reason: r.get("reason"),
            starts_at: r.get("starts_at_txt"),
            until: r.get("until_at"),
            withholder: r.get("withholder_kid"),
            pending: r.get("pending"),
            release_pending: r.get("release_pending"),
        });
    }
    Ok(out)
}

/// For each group with at least one stopped member — whether its line reads stopped or, kept
/// current by a sibling, still current (#861) — its stop reasons: the one a stopped line shows
/// (`medication_group_cessation`'s, the stop whose date it shows; `None` when blank) and every
/// OTHER distinct reason any of its stops gave (db/060's per-stop rows, #857), newest recorded
/// first. A group with no stop has no entry.
///
/// ONE statement, so both come from one snapshot: two reads could each see a different set of
/// stops, and a stop landing between them would then be said twice or not at all.
async fn read_cessation_reasons(
    client: &(impl tokio_postgres::GenericClient + Sync),
    groups: &[Uuid],
) -> anyhow::Result<HashMap<Uuid, (Option<String>, Vec<String>)>> {
    // The groups' members are resolved ONCE (`g`), then every reason aggregated per group
    // (`rs`). A per-line ARRAY(...) subquery instead re-scans medication_statement for every
    // stopped line: `medication_thread_group.group_id` is a COALESCE no index serves (PR #860
    // review measured 56 ms -> 1 s on a 50-stopped-line chart).
    let sql = "WITH g AS (SELECT medication_id, group_id FROM medication_thread_group \
                         WHERE group_id = ANY($1::text[]::uuid[])), \
                    rs AS (SELECT g.group_id, \
                                  array_agg(r.reason ORDER BY r.hlc_wall DESC, \
                                            r.hlc_counter DESC, r.origin COLLATE \"C\" DESC, \
                                            r.content_address DESC) AS all_reasons \
                           FROM medication_cessation_reason r JOIN g USING (medication_id) \
                           GROUP BY g.group_id) \
               SELECT gc.group_id::text AS group_id, gc.reason, \
                      coalesce(rs.all_reasons, '{}') AS all_reasons \
               FROM medication_group_cessation gc LEFT JOIN rs USING (group_id) \
               WHERE gc.group_id = ANY($1::text[]::uuid[])";
    let mut out = HashMap::new();
    for r in client.query(sql, &[&uuid_strings(groups)]).await? {
        let shown = r
            .get::<_, Option<String>>("reason")
            .filter(|s| !s.trim().is_empty());
        let others = other_reasons(shown.as_deref(), r.get("all_reasons"));
        out.insert(r.get::<_, String>("group_id").parse()?, (shown, others));
    }
    Ok(out)
}

/// The reasons a line lists beside the one it shows (#857): `all` (every stop's reason,
/// newest first) without `shown` and without repeats, compared ignoring surrounding whitespace
/// (Rust `trim`). **Pure.** Text that differs in any other way is kept: it is a different thing
/// said. A reason that is only whitespace says nothing and is dropped: db/060's CHECK uses
/// `btrim`, which strips only spaces, so a newline-only reason can reach here.
/// Shared with the CLI cease's thread note (`medication::cessation`).
pub(crate) fn other_reasons(shown: Option<&str>, all: Vec<String>) -> Vec<String> {
    let mut seen: Vec<String> = shown.map(|s| s.trim().to_string()).into_iter().collect();
    let mut out = Vec::new();
    for reason in all {
        let key = reason.trim().to_string();
        if !key.is_empty() && !seen.contains(&key) {
            seen.push(key);
            out.push(reason);
        }
    }
    out
}

/// Where a line's stop reasons go, as `(cessation_reason, other_cessation_reasons,
/// stopped_member_reasons)` (#861). **Pure.** A group reads active or ceased by
/// latest-effective-wins (ADR-0047), so a group with a stopped member may be either. A ceased
/// line shows its stop's reason and the others beside it; a current line carries EVERY reason,
/// the one a stopped line would show first, in a field of its own, so no renderer words it
/// "Stopped".
fn reasons_for_status(
    status: MedicationStatus,
    shown: Option<String>,
    others: Vec<String>,
) -> (Option<String>, Vec<String>, Vec<String>) {
    match status {
        MedicationStatus::Ceased => (shown, others, vec![]),
        MedicationStatus::Active => (None, vec![], shown.into_iter().chain(others).collect()),
    }
}

/// Every member thread of the given groups, regardless of which chart each member
/// belongs to — the one place this read path deliberately looks past the chart set.
///
/// Reads `medication_group_member` directly rather than `medication_thread_group`: the
/// latter is set-scoped by the caller everywhere else, and scoping here would return
/// exactly the half of the membership the operator already has. A singleton (never
/// reconciled) thread has no `medication_group_member` row at all, which is why this is
/// called only for groups already known to be hazardous — a cross-patient group always has
/// two or more members. A group that somehow yields no rows simply gets no entry, and the
/// callers degrade to naming the group alone rather than inventing a member list.
async fn read_group_member_threads(
    client: &(impl tokio_postgres::GenericClient + Sync),
    groups: &[Uuid],
) -> anyhow::Result<BTreeMap<Uuid, Vec<Uuid>>> {
    let mut out: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
    if groups.is_empty() {
        return Ok(out);
    }
    let sql = "SELECT gm.group_id::text AS group_id, gm.medication_id::text AS medication_id \
               FROM medication_group_member gm \
               WHERE gm.group_id = ANY($1::text[]::uuid[]) \
               ORDER BY gm.group_id, gm.medication_id";
    for row in client.query(sql, &[&uuid_strings(groups)]).await? {
        let group_id: Uuid = row.get::<_, String>("group_id").parse()?;
        let medication_id: Uuid = row.get::<_, String>("medication_id").parse()?;
        out.entry(group_id).or_default().push(medication_id);
    }
    // The SQL ORDER BY is on the uuid columns; sorting again in Rust pins the order to
    // Rust's own Uuid ordering so callers (and the tests' `sorted()` expectations) cannot
    // depend on the database agreeing about uuid collation. Same reasoning as the row sort.
    for members in out.values_mut() {
        members.sort();
    }
    Ok(out)
}

/// Every locally-known thread on a chart in `charts`, grouped by the row it displays under,
/// carrying the ADR-0049 vouch it holds and the chart it lives on.
///
/// This is the query that DECIDES what is on the list: its group keys are the groups the
/// list shows (see `list_chart_set_medications`). Scoped by the thread's own chart
/// (`medication_thread_group.patient_id`, from its statement), so a thread belonging to a
/// chart outside the set is never a member of this list's line — it can only appear as a
/// `separation_targets` argument.
///
/// A thread with no vouch has no row in `read_thread_vouches`' answer and reads
/// `VouchState::Absent`.
///
/// TWO STATEMENTS, NOT ONE JOIN (#336). `medication_thread_attestation` is a `DISTINCT ON`
/// view whose `stale` column calls two functions that each read `event_log`. Joined to the
/// threads, the chart filter reaches the view only as a join condition, which Postgres cannot
/// push below the `DISTINCT ON`, so one chart open computed `stale` for every attestation on
/// the node. A bound list of this set's thread ids is pushed down. Pinned by
/// `tests/medication_read_cost.rs`.
async fn read_member_vouches(
    client: &(impl tokio_postgres::GenericClient + Sync),
    charts: &ChartSet,
) -> anyhow::Result<HashMap<Uuid, Vec<MemberVouch>>> {
    let sql = "SELECT group_id::text AS group_id, medication_id::text AS medication_id, \
               patient_id::text AS patient_id \
               FROM medication_thread_group \
               WHERE patient_id = ANY($1::text[]::uuid[])";
    // (group, thread, the thread's own chart) for every thread on a chart in the set.
    let mut threads: Vec<(Uuid, Uuid, Uuid)> = Vec::new();
    for row in client
        .query(sql, &[&uuid_strings(charts.members())])
        .await?
    {
        threads.push((
            row.get::<_, String>("group_id").parse()?,
            row.get::<_, String>("medication_id").parse()?,
            row.get::<_, String>("patient_id").parse()?,
        ));
    }
    let thread_ids: Vec<Uuid> = threads.iter().map(|(_, thread, _)| *thread).collect();
    let mut vouches = read_thread_vouches(client, &thread_ids).await?;

    let mut out: HashMap<Uuid, Vec<MemberVouch>> = HashMap::new();
    for (group_id, medication_id, patient_id) in threads {
        out.entry(group_id).or_default().push(MemberVouch {
            medication_id,
            vouch: vouches.remove(&medication_id).unwrap_or(VouchState::Absent),
            // The chart the thread's own statement is on — what a combined sign-off must
            // attest it under (ADR-0076 decision 2), never the chart the list was opened on.
            patient_id,
        });
    }
    // Member order by thread id, in Rust rather than by SQL ORDER BY (ADR-0045).
    for members in out.values_mut() {
        members.sort_by_key(|m| m.medication_id);
    }
    Ok(out)
}

/// The standing ADR-0049 vouch of each of `threads` that has one, by thread id.
///
/// `stale` is read, never recomputed — db/034 derives it from the set-commitment compare and the
/// key's repudiation. The filter is on `medication_id`, the view's `DISTINCT ON` column, bound
/// as a parameter: the one shape Postgres pushes below the `DISTINCT ON` (#336).
async fn read_thread_vouches(
    client: &(impl tokio_postgres::GenericClient + Sync),
    threads: &[Uuid],
) -> anyhow::Result<HashMap<Uuid, VouchState>> {
    let mut out = HashMap::new();
    if threads.is_empty() {
        return Ok(out);
    }
    let sql = "SELECT medication_id::text AS medication_id, attester_kid, stale, \
               cairn_key_confirmation(attester_kid) = 'repudiated' AS repudiated \
               FROM medication_thread_attestation \
               WHERE medication_id = ANY($1::text[]::uuid[])";
    for row in client.query(sql, &[&uuid_strings(threads)]).await? {
        let by: String = row.get("attester_kid");
        let stale: Option<bool> = row.get("stale");
        // #1230: WHY a vouch is stale, for the words only. db/034's `stale` already counts a
        // repudiated key's vouch as unsigned; this asks the same function so the list can say
        // "key had been repudiated" rather than "out of date".
        let repudiated: Option<bool> = row.get("repudiated");
        // Principle 4 (acknowledged uncertainty): an uncertain staleness read must never
        // be silently upgraded to a confident "signed" one — that direction is unsafe,
        // because a stale vouch rendering as fresh is a signed claim the drug was
        // reviewed when it was not. So every arm is spelled explicitly rather than
        // falling through a wildcard toward Fresh.
        let vouch = match (stale, repudiated) {
            // A repudiated key's vouch reads Repudiated even if `stale` somehow said false: the
            // safe direction (it forces a re-signature) wins any disagreement.
            (_, Some(true)) => VouchState::Repudiated { by },
            (Some(true), _) => VouchState::Stale { by },
            (Some(false), _) => VouchState::Fresh { by },
            // `stale` is a boolean expression on `medication_thread_attestation` (db/034)
            // that is never NULL — this arm is unreachable today. It exists so that if that
            // invariant ever breaks (a future db/034 change), an attested-but-unknown-staleness
            // thread fails SAFE by reading Stale (forces re-signature) rather than Fresh.
            (None, _) => VouchState::Stale { by },
        };
        out.insert(row.get::<_, String>("medication_id").parse()?, vouch);
    }
    Ok(out)
}

/// Each group's source charts: the charts owning at least one of its member threads
/// (`medication_thread_group`, statement-derived), sorted — `MedicationRow::source_charts`.
///
/// Deliberately NOT scoped to the set: a group reaching a chart outside it must say so on
/// the row (it is exactly the row a clinician needs to trace), and the hazard test in
/// `list_chart_set_medications` reads this too.
async fn read_group_charts(
    client: &(impl tokio_postgres::GenericClient + Sync),
    groups: &[Uuid],
) -> anyhow::Result<HashMap<Uuid, Vec<Uuid>>> {
    let sql = "SELECT group_id::text AS group_id, \
               array_agg(DISTINCT patient_id::text) AS charts \
               FROM medication_thread_group \
               WHERE group_id = ANY($1::text[]::uuid[]) \
               GROUP BY group_id";
    read_group_chart_lists(client, sql, groups).await
}

/// For each of `groups` that `medication_group_cross_patient` lists (threads on more than
/// one chart), every chart its threads belong to.
///
/// Read for the charts `read_group_charts` cannot see: the view derives a thread's chart
/// through `cairn_medication_thread_patient` — the statement, else an ORPHAN CESSATION (a
/// stop event that arrived before the statement it stops, db/033 PR #219 finding 3) — so a
/// group reaching another person only through such a thread is still caught. Whether a
/// listed group is a HAZARD is not this query's call: that is
/// `medication::hazard::wrong_chart_reasons` against the set, because two charts of the same
/// person are no longer two people (ADR-0076).
async fn read_cross_patient_charts(
    client: &(impl tokio_postgres::GenericClient + Sync),
    groups: &[Uuid],
) -> anyhow::Result<HashMap<Uuid, Vec<Uuid>>> {
    let sql = "SELECT group_id::text AS group_id, patients::text[] AS charts \
               FROM medication_group_cross_patient \
               WHERE group_id = ANY($1::text[]::uuid[])";
    read_group_chart_lists(client, sql, groups).await
}

/// Every patient conflict (#836, #846) on a thread of `groups` or on one of `members`: the
/// charts each conflict names, the thread's standing chart and the chart the contradicting
/// event asserted. Returned keyed twice, by the group the SQL maps the thread to and by the thread
/// itself; `group_conflict_charts` unions the two for a line.
///
/// db/031's `cairn_guard_medication_patient` writes `medication_patient_conflict_flag` when a
/// SYNCED medication event names another chart than its thread's, and the event is projected
/// anyway (converge-and-flag: a node-local veto would fork the event set). Without this read the
/// flag reached no screen, and another person's W, release, dose or stop sat silently on this
/// line. The guard can only compare against a chart already known, so a stray dose, dose
/// correction or release that arrived BEFORE its thread's claim (by sync, or a dose or
/// correction written here, since the local door does not check that a thread exists) is never
/// flagged; db/059's `medication_thread_stray_chart` view finds those at read time, and both
/// feed this read (#846).
/// Whether a named chart makes the line a hazard is `wrong_chart_reasons`' call (a linked
/// chart of the same person does not). Empty, at the cost of one query, on a clean node.
async fn read_conflict_charts(
    client: &(impl tokio_postgres::GenericClient + Sync),
    groups: &[Uuid],
    members: &HashMap<Uuid, Vec<MemberVouch>>,
) -> anyhow::Result<(HashMap<Uuid, Vec<Uuid>>, HashMap<Uuid, Vec<Uuid>>)> {
    let mut by_group: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    let mut by_thread: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    if groups.is_empty() {
        return Ok((by_group, by_thread));
    }
    let threads: Vec<Uuid> = members
        .values()
        .flatten()
        .map(|m| m.medication_id)
        .collect();
    // A conflict is a flag (written when the stray event arrived AFTER its thread's chart was
    // known) or a row of db/059's `medication_thread_stray_chart` view. The view lists every
    // stray dose, dose correction or release whatever the arrival order, so it covers the one
    // that arrived FIRST, which the flag can never see (#846), and repeats most flagged ones;
    // the repeats collapse in `array_agg(DISTINCT ...)`. The flag still matters for what the
    // view cannot see: a stray claim (assert, stop, coding, W), and a stray correction since
    // overtaken by a later one. The view is filtered to `t`, every thread the outer filter
    // below can accept, so it never scans the whole node.
    // LEFT JOIN + COALESCE: a thread no reconciliation touched has NO `medication_group_member`
    // row and is its own group (db/033) — an inner join would miss every unreconciled line.
    let sql = "WITH t AS ( \
                 SELECT unnest($1::text[]::uuid[]) AS id \
                 UNION SELECT unnest($2::text[]::uuid[]) \
                 UNION SELECT medication_id FROM medication_group_member \
                       WHERE group_id = ANY($1::text[]::uuid[])), \
               conflict AS ( \
                 SELECT medication_id, standing_patient, asserted_patient \
                   FROM medication_patient_conflict_flag \
                 UNION ALL \
                 SELECT medication_id, standing_patient, asserted_patient \
                   FROM medication_thread_stray_chart \
                  WHERE medication_id = ANY(ARRAY(SELECT id FROM t))) \
               SELECT f.medication_id::text AS medication_id, \
               COALESCE(gm.group_id, f.medication_id)::text AS group_id, \
               array_agg(DISTINCT c::text) AS charts \
               FROM conflict f \
               LEFT JOIN medication_group_member gm ON gm.medication_id = f.medication_id \
               CROSS JOIN LATERAL unnest(ARRAY[f.standing_patient, f.asserted_patient]) AS c \
               WHERE COALESCE(gm.group_id, f.medication_id) = ANY($1::text[]::uuid[]) \
                  OR f.medication_id = ANY($2::text[]::uuid[]) \
               GROUP BY 1, 2";
    for row in client
        .query(sql, &[&uuid_strings(groups), &uuid_strings(&threads)])
        .await?
    {
        let thread: Uuid = row.get::<_, String>("medication_id").parse()?;
        let group: Uuid = row.get::<_, String>("group_id").parse()?;
        let charts = parse_uuid_list(row.get("charts"))?;
        by_group.entry(group).or_default().extend(&charts);
        by_thread.entry(thread).or_default().extend(charts);
    }
    Ok((by_group, by_thread))
}

/// Run a `(group_id text, charts text[])` query bound to `groups` and parse it into
/// group → sorted, de-duplicated charts. Shared by the group-chart readers so they parse
/// identically.
async fn read_group_chart_lists(
    client: &(impl tokio_postgres::GenericClient + Sync),
    sql: &str,
    groups: &[Uuid],
) -> anyhow::Result<HashMap<Uuid, Vec<Uuid>>> {
    let mut out = HashMap::new();
    if groups.is_empty() {
        return Ok(out);
    }
    for row in client.query(sql, &[&uuid_strings(groups)]).await? {
        let group_id: Uuid = row.get::<_, String>("group_id").parse()?;
        out.insert(group_id, parse_uuid_list(row.get("charts"))?);
    }
    Ok(out)
}

/// Groups holding an un-reconciled duplicate ACROSS the set (db/054
/// `cairn_medication_duplicate_groups`): active threads on any chart in the set sharing a
/// duplicate key while displaying under more than one group.
///
/// Scoped to the SET rather than to one chart because the same drug recorded on two linked
/// charts is two groups on two patients — the per-patient view db/033 keeps
/// (`patient_medication_reconciliation_flag`) can never see that pair, and a combined list
/// would then show one drug twice with no flag: a double-dose reading hazard. For a set of
/// one the rule is the per-patient rule unchanged (the golden pins it).
async fn read_reconciliation_flagged_groups(
    client: &(impl tokio_postgres::GenericClient + Sync),
    charts: &ChartSet,
) -> anyhow::Result<HashSet<Uuid>> {
    let sql = "SELECT g::text AS group_id \
               FROM cairn_medication_duplicate_groups($1::text[]::uuid[]) AS g";
    read_group_set(client, sql, charts.members()).await
}

/// Groups whose members carry two different drug anchors (ADR-0059 decision 5) — a
/// possible mis-reconciliation. The view is not patient-scoped, so it is bound to `groups`,
/// the groups with a member on a chart in the set (the keys of `read_member_vouches`). Bound,
/// not joined through `medication_thread_group`: `group_id` is the view's GROUP BY column, so
/// Postgres pushes a bound filter below the aggregate, where a join condition left it
/// aggregating every reconciled thread on the node (#336).
async fn read_coding_conflict_groups(
    client: &(impl tokio_postgres::GenericClient + Sync),
    groups: &[Uuid],
) -> anyhow::Result<HashSet<Uuid>> {
    let sql = "SELECT group_id::text AS group_id \
               FROM medication_group_coding_conflict \
               WHERE group_id = ANY($1::text[]::uuid[])";
    read_group_set(client, sql, groups).await
}

/// Whether the set holds a link this node doubts (db/054 `cairn_chart_set_has_doubted_link`:
/// an un-attested standing link that db/018 flagged on arrival, or that trips the hard veto
/// now, or a clinician's attested unlink between two charts the set still joins — see that
/// function for why all three) — an input to
/// `medication::hazard::wrong_chart_reasons`.
///
/// One Rust spelling of the read: [`crate::patient::edges::record_is_doubted`], which the
/// duplicate-review tray asks too (a set of one costs no query there either).
pub(crate) async fn set_has_doubted_link(
    client: &(impl tokio_postgres::GenericClient + Sync),
    charts: &ChartSet,
) -> anyhow::Result<bool> {
    crate::patient::edges::record_is_doubted(client, charts).await
}

/// Run a one-column `group_id` query bound to one uuid list (the set's charts, or the list's
/// groups) and collect the ids.
async fn read_group_set(
    client: &(impl tokio_postgres::GenericClient + Sync),
    sql: &str,
    bound: &[Uuid],
) -> anyhow::Result<HashSet<Uuid>> {
    let ids: Result<HashSet<Uuid>, uuid::Error> = client
        .query(sql, &[&uuid_strings(bound)])
        .await?
        .iter()
        .map(|r| r.get::<_, String>("group_id").parse())
        .collect();
    Ok(ids?)
}

/// Pure tests for the SQL builder and `missing_groups`. The hazard rule's own pure tests live
/// with it in `medication::hazard`. The chart model's own pure tests (the hazard-group renderer,
/// the repair instruction, the `--json` serializability of the whole struct) moved with it to
/// `cairn_medication_view::chart` — a test that stays behind when its subject moves is how
/// two copies of one rule start to drift. The DB-backed behaviour of this module lives in
/// `crates/cairn-node/tests/medication_read.rs` (one chart) and
/// `crates/cairn-node/tests/combined_read.rs` (a chart set, and the never-linked golden) and
/// `crates/cairn-node/tests/doubted_link_withholds.rs` (the doubted-link rule).
#[cfg(test)]
mod tests {
    use super::*;

    /// The two chart views must be read through the SAME column list — that is the whole
    /// reason `list_sql` exists rather than two literals.
    #[test]
    fn both_chart_views_are_read_with_the_same_columns() {
        let current = list_sql("patient_medication_current");
        let past = list_sql("patient_medication_past");
        assert_eq!(
            current.replace("patient_medication_current", "V"),
            past.replace("patient_medication_past", "V"),
            "the two list queries must differ ONLY in the view they read"
        );
        assert!(current.contains("WHERE medication_id = ANY($1::text[]::uuid[])"));
    }

    fn u(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    /// PR #717 review: the hazard rule must judge the chart each member thread is on, because
    /// that is the chart sign-off WRITES to (`MemberVouch::patient_id`). Here the statement view
    /// has (mid-separation) already moved the group to chart 1 alone, but a member read just
    /// before still puts a thread on chart 2 — so the group is not "only on the opened chart".
    #[test]
    fn a_groups_member_threads_charts_count_as_touched() {
        let group_charts = HashMap::from([(u(10), vec![u(1)])]);
        let members = HashMap::from([(
            u(10),
            vec![MemberVouch {
                medication_id: u(20),
                vouch: VouchState::Absent,
                patient_id: u(2),
            }],
        )]);
        let touched = touched_charts(u(10), &group_charts, &HashMap::new(), &members);
        assert!(
            touched.contains(&u(1)) && touched.contains(&u(2)),
            "{touched:?}"
        );
        let set = ChartSet::new([u(1), u(2)]).unwrap();
        assert!(wrong_chart_reasons(&set, u(1), true, &touched, &[]).doubted_link);
    }

    /// PR #845 review: the conflict read is its own statement (READ COMMITTED on a bare
    /// client; production reads share one snapshot, #864), so a reconciliation re-keying a
    /// flagged thread between it and the member read files the flag under a group the read is
    /// not showing. The flag must still reach the line through the
    /// member thread sign-off would write to — else another person's W reads as clean.
    #[test]
    fn a_member_threads_conflict_counts_even_when_its_group_was_re_keyed() {
        let members = HashMap::from([(
            u(10),
            vec![MemberVouch {
                medication_id: u(20),
                vouch: VouchState::Absent,
                patient_id: u(1),
            }],
        )]);
        // The SQL mapping filed thread 20's flag under group 11, not the group 10 shown.
        let by_group = HashMap::from([(u(11), vec![u(1), u(3)])]);
        let by_thread = HashMap::from([(u(20), vec![u(1), u(3)])]);
        assert_eq!(
            group_conflict_charts(u(10), &by_group, &by_thread, &members),
            vec![u(1), u(3)]
        );
        // And the SQL mapping alone is still enough (a flag on a thread outside the set).
        assert_eq!(
            group_conflict_charts(u(11), &by_group, &HashMap::new(), &HashMap::new()),
            vec![u(1), u(3)]
        );
        assert!(group_conflict_charts(u(12), &by_group, &by_thread, &members).is_empty());
    }

    #[test]
    fn touched_charts_unions_every_source() {
        let group_charts = HashMap::from([(u(10), vec![u(1)])]);
        let reached = HashMap::from([(u(10), vec![u(3)])]);
        let touched = touched_charts(u(10), &group_charts, &reached, &HashMap::new());
        assert_eq!(touched, vec![u(1), u(3)]);
        assert!(touched_charts(u(11), &group_charts, &reached, &HashMap::new()).is_empty());
    }

    /// A row whose group the hazard map lacks cannot occur today (rows are bound to the same
    /// groups), but if it ever did, its charts are unknown — and unknown must not read as safe.
    #[test]
    fn a_row_missing_from_the_hazard_map_is_a_hazard() {
        let reasons = HashMap::from([(u(10), WrongChartReasons::default())]);
        assert!(!row_reasons(&reasons, u(10)).any());
        assert!(row_reasons(&reasons, u(11)).any());
    }

    #[test]
    fn a_group_with_members_but_no_row_is_missing() {
        let shown: HashSet<Uuid> = [Uuid::from_u128(1)].into();
        assert_eq!(
            missing_groups([Uuid::from_u128(2), Uuid::from_u128(1)].into_iter(), &shown),
            vec![Uuid::from_u128(2)]
        );
    }

    /// #857: the list keeps every other reason once, newest first, never the one it shows —
    /// and keeps them all when the line shows none (a later stop that gave no reason).
    #[test]
    fn other_reasons_drop_the_shown_one_and_repeats_only() {
        let all = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            other_reasons(
                Some("patient request"),
                all(&["patient request", "angioedema"])
            ),
            all(&["angioedema"])
        );
        assert_eq!(
            other_reasons(None, all(&["angioedema", "rash", "angioedema "])),
            all(&["angioedema", "rash"])
        );
        assert_eq!(
            other_reasons(Some("rash "), all(&["rash", "Rash"])),
            all(&["Rash"]),
            "only surrounding space is ignored"
        );
        assert!(other_reasons(Some("x"), vec![]).is_empty());
        assert!(
            other_reasons(None, all(&["\n"])).is_empty(),
            "whitespace says nothing"
        );
    }

    /// #861: a ceased line's reasons go to the ceased fields; a current line's ALL go to
    /// `stopped_member_reasons` — including when the stop it would show gave none, so an
    /// earlier stop's "angioedema" is never dropped with it.
    #[test]
    fn reasons_split_by_status_and_a_current_line_keeps_every_one() {
        let all = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            reasons_for_status(
                MedicationStatus::Ceased,
                Some("rash".into()),
                all(&["angioedema"])
            ),
            (Some("rash".into()), all(&["angioedema"]), vec![])
        );
        assert_eq!(
            reasons_for_status(
                MedicationStatus::Active,
                Some("rash".into()),
                all(&["angioedema"])
            ),
            (None, vec![], all(&["rash", "angioedema"]))
        );
        assert_eq!(
            reasons_for_status(MedicationStatus::Active, None, all(&["angioedema"])),
            (None, vec![], all(&["angioedema"])),
            "the shown stop gave no reason; an earlier one did"
        );
    }
}
