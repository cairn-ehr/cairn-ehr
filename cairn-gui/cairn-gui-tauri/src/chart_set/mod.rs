//! The chart SET on screen: the window's half of ADR-0076 decisions 1 and 3.
//!
//! A chart linked to other charts of the same person opens as ONE combined record (decision 1):
//! the medication list is read over every chart in the link component, and the identity header
//! lists each member's OWN line — no winner chosen, because the disagreement between two
//! duplicates is often the very typo that made them. This module turns those member identities
//! into the lines the header shows ([`member_line`]).
//!
//! And because the set can change under a clinician's eyes — a link or unlink landing while the
//! list is being reviewed — every chart command names the set that was DISPLAYED, and refuses
//! when it no longer matches (decision 3). That is PR #674's rule ("a chart command acts on the
//! chart on screen", `AppState::displayed_patient`) widened from one chart to a set, and
//! [`check_displayed_set`] is where it lives, once, as a pure function.
//!
//! # Two checks, both wanted
//!
//! The window checks the displayed set against its OWN fresh read (here), and the node's
//! sign-off orchestrator checks it again against ITS first read. They are two snapshots taken at
//! two moments: the window's is the early one, testable against `AppState::mock` with no
//! database; the orchestrator's is the authoritative one, taken inside the act itself. Neither
//! replaces the other. A CEASE gets only the first: `cease_medication` writes one thread and
//! has no notion of a chart set, so the window's check is the whole of decision 3 for it (see
//! `commands::cease_impl`).
pub mod change;
mod pane;

pub use pane::{chart_pane, ChartPane};

use crate::state::AppState;
use cairn_medication_view::{ChartSet, MedicationRow};
use cairn_node::patient::person::ChartIdentity;
use serde::Serialize;
use uuid::Uuid;

/// Why [`check_displayed_set`] refused. A TYPE, not two sentences compared as text: callers
/// (the link commands, the duplicates admit, sign-off, cease) must tell a CHANGED set from an
/// unreadable one by variant, so rewording a sentence can never silently change which
/// refusal a command gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartSetError {
    /// The webview's list of displayed charts could not be read (empty or unparseable). Not a
    /// change: nothing about the record moved, the window itself sent something it should not
    /// have. The way out is "Read this chart again", which redraws the set every command sends
    /// back — the same read reopening the chart would do, in one act instead of three.
    Unreadable,
    /// The set the record now resolves to differs from the one on screen. The screen is
    /// behind the record, so the right answer is a re-read (`Retry::AfterReread`), which the
    /// window starts by itself: the clinician need not press anything.
    Changed,
}

impl ChartSetError {
    /// The sentence for this refusal. Only the tests read it bare; the window reads
    /// [`ChartSetError::into_view`].
    #[cfg(test)]
    pub fn text(&self) -> &'static str {
        match self {
            Self::Unreadable => UNREADABLE,
            Self::Changed => CHANGED,
        }
    }

    /// The refusal as the funnel's error view: a change is `Retry::AfterReread` (the window
    /// re-reads the whole chart), an unreadable list a plain refusal.
    pub fn into_view(self) -> crate::funnel::view::ErrorView {
        match self {
            Self::Unreadable => crate::link::judgement_view::refused(UNREADABLE),
            Self::Changed => crate::link::judgement_view::stale(CHANGED),
        }
    }
}

/// The sentence for [`ChartSetError::Unreadable`]: a fault in what the window sent, mended by a
/// re-read (it redraws the set), so it names the button that does one. Its view is `refused`
/// (`Retry::Never`), not `stale`: nothing about the record moved, so the window must not re-read
/// by itself and say the record changed — the clinician presses the button the sentence names.
const UNREADABLE: &str = "this window could not tell which charts are on screen — nothing was \
     done; press \"Read this chart again\"";

/// The sentence for a set that changed while its list was on screen. It names no remedy: the
/// window re-reads the chart itself, so the clinician has nothing to press, and a sentence
/// sending them to "Read this chart again" would ask for a read already under way.
pub(crate) const CHANGED: &str =
    "the linked charts changed while this list was on screen — nothing was done";

/// Refuse unless the charts the webview DISPLAYED are exactly the set just read; on a match,
/// return the displayed set.
///
/// `read` is the set a fresh read of the open chart resolved; `displayed` is what the webview
/// sent back — the `charts` field of the `MedListView` it rendered. Order does not matter (both
/// sides go through `ChartSet`, which sorts and de-duplicates); membership does. An empty or
/// unparseable list is refused as "could not tell", never treated as a match: a command that
/// cannot say what it saw must not act.
///
/// Returns the DISPLAYED set rather than `()` so a caller hands the node's orchestrator what
/// the clinician actually saw, visibly at the call site — equal to `read` here, but the
/// orchestrator's own compare is then literally against the screen, not against a set a
/// reviewer has to prove equal to it.
pub fn check_displayed_set(
    read: &ChartSet,
    displayed: &[String],
) -> Result<ChartSet, ChartSetError> {
    let parsed: Vec<Uuid> = displayed
        .iter()
        .map(|id| id.parse::<Uuid>())
        .collect::<Result<_, _>>()
        .map_err(|_| ChartSetError::Unreadable)?;
    let shown = ChartSet::new(parsed).ok_or(ChartSetError::Unreadable)?;
    if &shown == read {
        Ok(shown)
    } else {
        Err(ChartSetError::Changed)
    }
}

/// The sign-off report's sentence naming the charts a combined gesture read across, or `None`
/// for a single chart.
///
/// The CLI prints the same fact after a combined sign-off (`main.rs`, `medication-sign-off`),
/// and for the same reason: "Signed 3 medication thread(s)" on a combined list could be read
/// as "recorded on the chart I opened". Each line was signed on the chart it was recorded on
/// (ADR-0076 decision 2), and the report says so. `None` for a never-linked chart, whose report
/// is unchanged.
pub fn signed_across_message(charts: &ChartSet) -> Option<String> {
    charts.is_linked().then(|| {
        format!(
            "This gesture read across {} linked charts; each line was signed on the chart it \
             was recorded on.",
            charts.members().len()
        )
    })
}

/// Which member threads a cease gesture on one displayed line writes, and which it holds back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CeasePlan {
    /// `(thread, the chart its own statement is on)` — each cessation is written to its
    /// thread's own chart (ADR-0076 decision 2).
    pub write: Vec<(Uuid, Uuid)>,
    /// Threads deliberately NOT stopped, each with the sentence the report shows for it.
    pub held_back: Vec<String>,
}

/// Plan a cease of `row` from the chart the clinician opened.
///
/// An ordinary line stops every member thread, each on its own chart. A line withheld as a
/// WRONG-CHART HAZARD (`MedicationRow::is_wrong_chart_hazard`) stops only the threads on the opened
/// chart: the node itself says this line may carry another person's drug — the group reaches
/// a chart outside the set, or the set holds a link the node doubts and the line is not
/// recorded only on the opened chart, or a synced event on it named another chart (#836) —
/// so "stop this drug" can only
/// be trusted to mean it for the patient in front of the clinician. The other threads are
/// held back and NAMED, never skipped in silence (ADR-0060 decision 2); they can be stopped
/// from their own chart. Without this, Stop on a line spanning a doubted link would write a
/// cessation onto a chart the node believes may be someone else's.
///
/// This holds back more than strictly needed when the other thread is on a linked chart of
/// the same person (a hazard line reaching OUTSIDE the set also spans the set): stopping less
/// and saying so is the safe error. A never-linked chart is unaffected — all its members are
/// on the opened chart. A doubted-set line on another member only (#697 (b)) is held back
/// entirely. Pure, so the rule is tested without a database.
pub fn cease_plan(row: &MedicationRow, opened: Uuid) -> CeasePlan {
    let mut plan = CeasePlan {
        write: vec![],
        held_back: vec![],
    };
    for m in &row.members {
        if !row.is_wrong_chart_hazard() || m.patient_id == opened {
            plan.write.push((m.medication_id, m.patient_id));
        } else {
            plan.held_back.push(format!(
                "thread {} on chart {}: NOT stopped from here — this line may carry another \
                 person's drug, so only this chart's own threads are stopped; stop it from its \
                 own chart",
                m.medication_id, m.patient_id
            ));
        }
    }
    plan
}

/// One member chart's line under the identity header of a combined record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MemberLine {
    /// The member chart's id — the chart a row's source label names by its tag (#691).
    pub patient_id: String,
    /// The display name as the line shows it — the name, or its worded absence — so a link line
    /// can name both charts without a second read.
    pub name: String,
    /// `born <date>`, or its worded absence — with `name`, what a banner entry's heading
    /// names the record by (#737), again without a second read.
    pub born: String,
    /// Whether this node holds the chart's registration (`ChartIdentity::held`). The banner cannot
    /// tell whether a chart not held here is duplicate-checked, so it words that line apart (#739).
    pub held: bool,
    /// The whole line as the clinician reads it; see [`member_line`].
    pub text: String,
}

/// Render one member's own identity line.
///
/// Every absence is NAMED rather than left blank (principle 4): a header reading "born " with
/// nothing after it is indistinguishable from a rendering fault, and "(no name recorded)" is a
/// recordable state the clinician needs to see — the wording matches the single-chart header's
/// (`funnel::view`). The chart id is always last and always whole, so the rare reader who needs
/// the actual record id finds it here; on a combined record [`chart_pane`] then leads the line
/// with the short tag ("Chart B — …") that ties it to each medication row's source label (#691).
///
/// A chart whose registration this node does not HOLD (`ChartIdentity::held` — a link naming
/// a chart that has not fully arrived here) is worded differently: an absent name or date is
/// then UNKNOWN, not "not recorded" — nothing says it was never recorded, only that it has not
/// arrived — and the line says the registration is missing. A name or date that did arrive
/// is still shown. A name every one of whose values was struck reads "unknown" with that
/// reason, and a date coarser than a day names its precision (#693).
pub fn member_line(identity: &ChartIdentity) -> MemberLine {
    let (no_name, no_dob) = if identity.held {
        ("(no name recorded)", "date of birth not recorded")
    } else {
        ("(name unknown)", "date of birth unknown")
    };
    // The chart's kind leads its name (ADR-0115), with the words every list row uses
    // (`funnel::view::candidate_view`). A chart NOT held is the exception for `Unknown`: its
    // line already ends "registration not yet received on this node", and saying it twice
    // makes the line longer without saying more.
    let said_by_not_held =
        !identity.held && identity.kind == cairn_patient_search::PatientKind::Unknown;
    let kind = if said_by_not_held {
        cairn_patient_search::PatientKind::Real // no prefix; the suffix below says it
    } else {
        identity.kind
    };
    // A chart whose every name was struck as known-false (db/025) is "unknown now", not "never
    // recorded" — and not merely "not arrived" either, so this wins over `held` (#693).
    let no_name = if identity.name_struck {
        "(name unknown — recorded name struck as false)"
    } else {
        no_name
    };
    let name = cairn_node::patient::candidate_text::name_with_kind(
        kind,
        identity.name.as_deref().unwrap_or(no_name),
    );
    // A precision coarser than a day is said, so a year-only date never reads as a precise day
    // (#693; the countersign tray's and link panel's rule).
    let born = match (
        identity.birth_date.as_deref(),
        identity.birth_date_precision.as_deref(),
    ) {
        (None, _) => no_dob.to_string(),
        (Some(d), None | Some("day")) => format!("born {d}"),
        (Some(d), Some(precision)) => format!("born {d} ({precision} precision)"),
    };
    let not_held = if identity.held {
        ""
    } else {
        " · registration not yet received on this node"
    };
    MemberLine {
        patient_id: identity.patient_id.to_string(),
        name: name.clone(),
        born: born.clone(),
        held: identity.held,
        text: format!(
            "{name} · {born} · identity {}{not_held} · chart {}",
            identity.trust, identity.patient_id
        ),
    }
}

/// The member lines for a chart set, or none when it is not linked.
///
/// None for a single chart: its identity is already the header, and a one-line "linked charts"
/// list would claim a link that does not exist. A LINKED set with no database to read from
/// (fixture mode — unreachable today, since `AppState::mock` serves single-chart fixtures only)
/// is an error, not an empty list, for the reason that follows. A failed read is
/// an ERROR, not an empty list: a combined record whose header silently lost its member lines
/// would read as a single chart while its rows came from several. The caller
/// ([`chart_pane`]) turns that error into a warning beside the list, never a failed open.
pub async fn linked_members(
    state: &AppState,
    charts: &ChartSet,
) -> Result<Vec<MemberLine>, String> {
    if !charts.is_linked() {
        return Ok(vec![]);
    }
    chart_identities(state, charts.members()).await
}

/// What kind of chart `patient` is, as the band's words ([`ChartPane::band`]): asked of the
/// node afresh on every read of the chart.
///
/// `None` for "not read", never an error: this must not fail the medication list's read
/// (availability over consistency), and the page keeps the band it already shows. No database
/// (fixture mode) is `None` too: a fixture chart's band is whatever it was opened with.
pub async fn read_band(state: &AppState, patient: Uuid) -> Option<String> {
    let db = state.db.as_ref()?;
    let db = db.lock().await.ok()?;
    match cairn_node::patient::kind::chart_kind(&*db, patient).await {
        Ok(kind) => Some(crate::funnel::view::band_text(kind)),
        Err(e) => {
            // Passed through `explain` like every read on this connection, so a dropped link
            // is noticed here as anywhere; the words themselves are not shown for this read.
            let _ = db.explain(e);
            None
        }
    }
}

/// Each named chart's own identity line, read BY ID — the reader [`linked_members`] uses for
/// the header, and the re-read uses for the charts that LEFT the record (#797), which are no
/// longer part of any set this chart reads as.
///
/// By id, not by link component: `cairn_node::patient::person::chart_identities` reads each
/// chart's held state, name, date of birth and trust independently, so a chart that is no
/// longer linked to anything here — or whose registration never arrived (`held` false) — is
/// still read, and worded by [`member_line`]. No ids, no read. No database (fixture mode) is an
/// error: the caller words each chart as unread rather than guessing a line.
pub async fn chart_identities(state: &AppState, ids: &[Uuid]) -> Result<Vec<MemberLine>, String> {
    let Some(charts) = ChartSet::new(ids.iter().copied()) else {
        return Ok(vec![]);
    };
    let Some(db) = state.db.as_ref() else {
        return Err("there is no database to read the linked charts' identities from".into());
    };
    let db = db.lock().await.map_err(|e| e.to_string())?;
    let identities = cairn_node::patient::person::chart_identities(&*db, &charts)
        .await
        .map_err(|e| format!("{:#}", db.explain(e)))?;
    Ok(identities.iter().map(member_line).collect())
}

/// The re-read's "what changed" sentence (#797): compare the set the window had on screen
/// (`seen_charts`, as the webview sent it) with the set just read (`now`), and word the
/// difference with [`change::set_change_sentence`].
///
/// `members` are the pane's own member lines (read over `now`), reused for the charts that
/// JOINED; only the charts that LEFT are read here, by id ([`chart_identities`]), and a failed
/// read words each of them unread, with its error ([`change::DepartedLine::Unread`], #881) —
/// the change is still said, never dropped. Nothing is read when there is nothing to compare
/// ([`change::seen_set`]) or nothing left.
///
/// The answer is a [`change::SetChange`], not an `Option`: a set the window sent but that could
/// not be compared is `NotCompared`, kept apart from "nothing changed" (#812).
pub async fn set_change(
    state: &AppState,
    seen_charts: Option<&[String]>,
    opened: Uuid,
    now: &ChartSet,
    members: &[MemberLine],
) -> change::SetChange {
    use change::SetChange;
    let Some(seen) = change::seen_set(seen_charts, opened) else {
        // No set sent is a first read; a set sent that would not compare is a window fault.
        return match seen_charts {
            None => SetChange::Unchanged,
            Some(_) => SetChange::NotCompared,
        };
    };
    let gone = change::departed_ids(&seen, now);
    let departed: Vec<change::DepartedLine> = if gone.is_empty() {
        vec![]
    } else {
        match chart_identities(state, &gone).await {
            Ok(lines) => lines.into_iter().map(change::DepartedLine::Read).collect(),
            Err(why) => gone
                .into_iter()
                .map(|id| change::DepartedLine::Unread(id, why.clone()))
                .collect(),
        }
    };
    match change::set_change_sentence(&seen, now, members, &departed) {
        Some(sentence) => SetChange::Changed(sentence),
        None => SetChange::Unchanged,
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

/// The one read `set_change` makes, against a real node (#809).
#[cfg(test)]
#[path = "db_tests.rs"]
mod db_tests;

/// Every chart command actually CALLS the set check (ADR-0076 decision 3).
///
/// Declared beside the check (not in `commands.rs`) so a reader of `check_displayed_set` finds
/// the pins that every command calls it: the two writing commands refuse a changed set and the
/// read hands the webview the set to send back. A refactor that dropped the check from one
/// command would otherwise stay green while signing a list nobody reviewed.
#[cfg(test)]
#[path = "command_tests.rs"]
mod command_tests;
