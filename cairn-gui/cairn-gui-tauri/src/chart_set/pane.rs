//! The pane `med_list` hands the webview, and its pure assembly ([`chart_pane`]).
//!
//! Moved verbatim out of `chart_set/mod.rs` (#712 item 3) to keep that file under 500 lines;
//! `mod.rs` re-exports [`ChartPane`] and [`chart_pane`], so callers still name them
//! `chart_set::…`. What stays in `mod.rs` is the set check, the cease plan, the member lines and
//! the reads; what is here is how one chart read becomes what the clinician sees.

use super::{cease_plan, MemberLine};
use crate::hold::plan::release_plan;
use cairn_gui_tab_medications::chart_tag;
use cairn_gui_tab_medications::view::{build_view, MedListView};
use cairn_medication_view::{ChartSet, MedicationStatus, PatientMedicationList};
use cairn_node::allergy::check::LineCheck;
use serde::Serialize;
use std::collections::HashMap;
use uuid::Uuid;

/// What `med_list` hands the webview: the list, and — when the chart is linked to others — one
/// identity line per member chart, shown under the identity header (ADR-0076 decision 1).
#[derive(Debug, Serialize)]
pub struct ChartPane {
    pub list: MedListView,
    /// Empty unless the list is a combined read over linked charts whose names were read.
    pub members: Vec<MemberLine>,
    /// Set when the chart is linked but its member identities could NOT be read. The list is
    /// still shown — a clinician must always be able to read (availability over consistency) —
    /// and this says, where the member lines would have been, that the list is combined and
    /// what is missing: the names, dates of birth AND identity states, all three (they are read
    /// together). The last matters most — a member `under-review` is exactly what should stop a
    /// clinician trusting the combination, and its line is gone. Without this warning a combined
    /// list would read as a single chart.
    pub members_error: Option<String>,
    /// The standing links joining the record's charts, one line each (R2b-2), then one line per
    /// bridged "different people" judgement (R6) — empty for a chart linked to nothing.
    pub links: Vec<crate::link::record_links::RecordLinkView>,
    /// Set when those links could not be read (the list is then empty), or when only the
    /// "unverified here" notes could not be (the lines show, without notes), or when the links
    /// read do not join every member to the opened chart (the lines show, and this names the
    /// members they do not reach, #712); the member lines still show in every case.
    pub links_error: Option<String>,
    /// The possible-duplicate banner (R5a); empty and hidden when checked and none open.
    pub duplicates: crate::duplicates::view::DuplicateSection,
    /// On a re-read only: the one sentence naming the charts that joined or left the record
    /// since the set the window had on screen (#797, [`super::change::set_change_sentence`]).
    /// `None` when nothing changed, the window sent no set to compare, or it sent one that
    /// could not be compared (`change::SetChange::NotCompared`, which `med_list_impl` logs).
    pub set_change: Option<String>,
    /// Set when the allergy list could not be read, so no line was checked against it
    /// (`allergy_check::ALLERGIES_NOT_READ`); the window draws it above the list.
    pub allergy_check_failed: Option<String>,
    /// Set when the set-aside versions could not be read (`chart_versions::VERSIONS_NOT_READ`),
    /// so none is drawn under its line; the window draws it above the list.
    pub versions_error: Option<String>,
    /// Set when the stat orders could not be read (`chart_stat::STAT_NOT_READ`), so no line
    /// shows whether it was given; the window draws it above the list.
    pub stat_error: Option<String>,
    /// The band over the chart, as the node answers NOW (ADR-0115): `Some("")` for a chart of a
    /// real person (the page hides the band), `Some(words)` for a synthetic patient or a chart
    /// whose registration this node does not hold, worded by
    /// `cairn_node::patient::kind::kind_band`. `None` when it was NOT read (no database, or the
    /// read failed): the page then leaves standing the band the chart was opened with, because
    /// "not read" must never take a synthetic chart's band down. Filled by `med_list_impl`
    /// ([`super::read_band`]), so it is re-read with the list, and a chart opened before its
    /// registration arrived says what it is as soon as the node knows.
    pub band: Option<String>,
}

/// The row sentence on a hazard line whose Withhold and Stop [`chart_pane`] did not draw (#841):
/// the remedy the refused press used to give, so the way forward is not hidden with the buttons.
pub(crate) const NOT_ON_OPENED_CHART: &str = "this line has no record on the chart you opened — \
     stop or withhold it from its own chart";

/// The row sentence on a hazard line whose Release [`chart_pane`] did not draw (#844): every hold
/// on it sits on another chart's thread. Its own sentence, because Withhold and Stop may still
/// stand (the line has a thread here), so [`NOT_ON_OPENED_CHART`] would be false.
pub(crate) const HOLD_NOT_ON_OPENED_CHART: &str = "this line's hold is not on the chart you \
     opened — release it from its own chart";

/// Assemble the pane from one chart read and the outcome of reading its member names.
///
/// Pure, so the availability rule is tested with no database: whatever happened to the member
/// read, the list itself always goes to the screen. A failure becomes `members_error`, worded to
/// say the list is combined, over how many charts, and that each member's identity state is
/// unknown — the facts the missing header lines would have conveyed.
///
/// `opened` is the chart the clinician opened: Withhold, Stop and Release are drawn only on a
/// line their command could write from there (#841, #844).
///
/// `allergy` is the medication check (`allergy_check::med_list_check`): each line's marks,
/// notes and "not checked" flag by group id, or the sentence saying the allergies could not be
/// read — the list itself is drawn either way, and on that failure every current line reads
/// "not checked" on the line too (#1059's rule: no allergy read, no line looks checked).
pub fn chart_pane(
    list: &PatientMedicationList,
    opened: Uuid,
    members: Result<Vec<MemberLine>, String>,
    links: Result<crate::link::record_links::RecordLinks, String>,
    duplicates: crate::duplicates::view::DuplicateSection,
    set_change: Option<String>,
    allergy: Result<HashMap<Uuid, LineCheck>, String>,
) -> ChartPane {
    let (checks, allergy_check_failed) = match allergy {
        Ok(checks) => (checks, None),
        Err(failed) => (HashMap::new(), Some(failed)),
    };
    let (members, members_error) = match members {
        Ok(members) => (members, None),
        Err(e) => (
            vec![],
            Some(format!(
                "The linked charts' names, dates of birth and identity states could not be read \
                 — this list covers {} charts, and whether any of them is under review is \
                 unknown: {e}. The lines below name the charts as: {}.",
                list.charts.members().len(),
                tag_key(&list.charts)
            )),
        ),
    };
    let (links, links_error) =
        crate::link::record_links::links_section(links, &members, &list.charts, opened);
    // #691: each header line leads with its chart's tag, the one the rows name it by ("recorded
    // on chart B"). Only here, after the link lines took their names: the tag belongs to the
    // header the rows point at, not to the sentences elsewhere that quote a member's line.
    let members = members
        .into_iter()
        .map(|mut m| {
            let tag = m
                .patient_id
                .parse()
                .ok()
                .and_then(|id| chart_tag(&list.charts, &id));
            if let Some(tag) = tag {
                m.text = format!("Chart {tag} — {}", m.text);
            }
            m
        })
        .collect();
    let mut view = build_view(list);
    // #841: a hazard line with no thread on the opened chart can only refuse a Withhold and can
    // stop nothing (a cease holds every thread back), so neither is offered — each asked by its
    // command's own rule, so they cannot drift. Hazard lines only: on an ordinary line a refusal
    // is an anomaly (its own thread missing from its members), and the press names it and its
    // remedy where a hidden button would say nothing. `build_view` keeps `list.rows`' order, so
    // the rows zip one to one.
    for (shown, row) in view.rows.iter_mut().zip(&list.rows) {
        debug_assert_eq!(shown.group_id, row.group_id.to_string());
        if let Some(c) = checks.get(&row.group_id) {
            shown.allergy_marks = c.marks.clone();
            shown.allergy_notes = c.notes.clone();
            shown.allergy_unverified = c.unverified;
        }
        // No allergy was read at all: every current line says "not checked" on the line, as one
        // unreadable record does (#1059) — the banner alone scrolls away on a long list.
        if allergy_check_failed.is_some() && row.status == MedicationStatus::Active {
            shown.allergy_unverified = true;
        }
        if !row.is_wrong_chart_hazard() {
            continue;
        }
        let offered = (shown.can_withhold, shown.can_cease);
        shown.can_withhold &= crate::hold::plan::withhold_target(row, opened).is_ok();
        shown.can_cease &= !cease_plan(row, opened).write.is_empty();
        // The refused press used to say where to go; with the buttons gone, the line says it.
        if offered != (shown.can_withhold, shown.can_cease) {
            shown.flags.push(NOT_ON_OPENED_CHART.to_string());
        }
        // #844: the window releases every hold the row drew, so ask the plan with all of them.
        let drawn: Vec<Uuid> = row.holds.iter().map(|h| h.withhold_event_id).collect();
        if shown.can_release && release_plan(row, &drawn, opened).write.is_empty() {
            shown.can_release = false;
            // Only when every hold is on one of the line's own threads. A hold on a NON-member
            // thread sits on a chart outside the record (a mis-reconciled group), so it may be
            // another person's own W: "release it from its own chart" would send the clinician
            // to end it. The row's separation remedy speaks for that line instead.
            let on_members = row.holds.iter().all(|h| {
                row.members
                    .iter()
                    .any(|m| m.medication_id == h.medication_id)
            });
            if on_members {
                shown.flags.push(HOLD_NOT_ON_OPENED_CHART.to_string());
            }
        }
    }
    ChartPane {
        list: view,
        members,
        members_error,
        links,
        links_error,
        duplicates,
        set_change,
        allergy_check_failed,
        versions_error: None,
        stat_error: None,
        // Read by the caller (`med_list_impl`), after this pure assembly.
        band: None,
    }
}

/// `chart A is <id>, chart B is <id>`: the key to the rows' source tags (#691) when there are
/// no header lines to lead with them — without it a row's "chart B" would name no folder. Pure.
fn tag_key(charts: &ChartSet) -> String {
    charts
        .members()
        .iter()
        .filter_map(|id| chart_tag(charts, id).map(|tag| format!("chart {tag} is {id}")))
        .collect::<Vec<_>>()
        .join(", ")
}
