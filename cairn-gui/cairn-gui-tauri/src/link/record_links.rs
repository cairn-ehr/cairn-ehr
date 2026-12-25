//! The pane's "How these charts are linked" list (repair path R2b-2, R6): one line per standing
//! link, plus one line per bridged "different people" judgement — a pair a clinician separated
//! that other links still join (db/054 case (c)). A standing link db/054 doubts is marked on its
//! own line, saying what is held back and why. A link this node cannot verify (R7, #743 part 2)
//! carries a note that holds nothing back.
//!
//! Per PAIR, not per member chart (maintainer, 2026-09-30): each pair appears once, so each
//! control does too, and an unlink that leaves two charts joined through another link can point
//! at one list. ONE door per line — "Review this link…" / "Review this judgement…" — whose review
//! panel offers every verdict that applies (R6): the panel, not the list, decides which.

use crate::chart_set::MemberLine;
use crate::state::AppState;
use cairn_medication_view::ChartSet;
use cairn_node::patient::edges::{DoubtKind, LinkDoubt, RecordEdge, UnverifiedLink};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// The door on a standing link's line.
pub const REVIEW_LINK: &str = "Review this link…";
/// The door on a bridged separation's line.
pub const REVIEW_JUDGEMENT: &str = "Review this judgement…";

/// Appended to a standing link db/054 doubts (case (a)/(b)). Says what is held, and by what. It
/// says "while", never "until": with two doubted links, judging this one leaves the hold. And it
/// names what CAN be signed (a line recorded on this chart alone, hazard.rs's one exception)
/// rather than what cannot, which a line shared with another chart would make untrue.
const CLASH_NOTE: &str = " — in doubt: this node's identity check finds a clash between these two \
     charts; while this link is in doubt, only lines recorded on this chart alone can be signed off";

/// Appended to an un-attested link whose charts hold different identifiers this node cannot
/// verify (db/054's `cairn_chart_set_unverified_links`, R7, #743 part 2). `systems` names each
/// identifier system once — db/054 returns one row per (pair, system), because db/016 compares
/// identifiers per system (an INTERSECT of the two charts' systems). It says only what is known: db/016's `degrade_hold` must never demote
/// a link, so nothing is held back, and the note claims nothing about sign-off — it stays true
/// whether or not another link of the record is in doubt. Acting on it is the line's own door.
fn unverified_note(systems: &[&str]) -> String {
    format!(
        " — unverified here: the two charts hold different {} identifiers, and this node cannot \
         tell a real mismatch from a difference in formatting",
        systems.join(" and ")
    )
}

/// What a line's pair IS, which decides the verdicts its review panel can offer. It travels to
/// the webview and comes back with "Review…", so the panel reviews the pair the line showed —
/// never a guess from the two ids alone (the same two charts can be a link one moment and a
/// separation the next).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PairKind {
    /// A standing link joining the two charts.
    Link,
    /// A standing "different people" judgement on two charts other links still join.
    Separated,
}

impl PairKind {
    /// The kind the webview sent back, in exactly the spelling serde sent it (`"link"` /
    /// `"separated"`). Anything else is `None`: the caller refuses it, never defaults it.
    pub fn parse(s: &str) -> Option<PairKind> {
        match s {
            "link" => Some(PairKind::Link),
            "separated" => Some(PairKind::Separated),
            _ => None,
        }
    }
}

/// The three reads the list is built from, made in one snapshot ([`read_record_links`]): the
/// standing links, db/054's doubts about the record's pairs, and the links it cannot verify.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordLinks {
    /// The record's standing links (`record_edges`).
    pub edges: Vec<RecordEdge>,
    /// What db/054 doubts (`record_doubts`): clashing links and bridged separations.
    pub doubts: Vec<LinkDoubt>,
    /// Un-attested links over a pair this node cannot verify (`record_unverified_links`, R7):
    /// a note on the line, never a doubt. A `Result` of its own, unlike the two reads above: the
    /// notes hold nothing back, so a failure to read them must not cost the lines and their
    /// repair doors (PR #788 review) — [`links_section`] draws the lines and says the notes are
    /// unknown.
    pub unverified: Result<Vec<UnverifiedLink>, String>,
}

/// Nothing read: no links, no doubts, no notes — what a single chart has.
impl Default for RecordLinks {
    fn default() -> Self {
        RecordLinks {
            edges: vec![],
            doubts: vec![],
            unverified: Ok(vec![]),
        }
    }
}

/// One line as the pane lists it. `low`/`high`/`kind` travel back with the line's door.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RecordLinkView {
    /// The pair's lower chart id.
    pub low: String,
    /// The pair's higher chart id.
    pub high: String,
    /// The whole line as the clinician reads it.
    pub text: String,
    /// What the pair is: a standing link, or a bridged separation.
    pub kind: PairKind,
    /// Whether the line showed the pair's standing judgement as a clinician's. It travels back
    /// with the door, so the review panel can tell a line drawn before a colleague's confirm
    /// from the pair as it stands now (`unlink::line_still_shows`). Always true for a separation:
    /// db/054 reports only a clinician's "different people".
    pub attested: bool,
    /// The line's one door ([`REVIEW_LINK`] or [`REVIEW_JUDGEMENT`]).
    pub button: String,
}

/// A chart as a link line names it: its member line's name and its id, or the id alone when
/// the member lines could not be read (the member warning then keys each row's chart tag to
/// its id, `chart_set::chart_pane`, so the ids still tie the line to the rows).
fn chart_label(chart: Uuid, members: &[MemberLine]) -> String {
    let id = chart.to_string();
    match members.iter().find(|m| m.patient_id == id) {
        Some(m) => format!("{} (chart {id})", m.name),
        None => format!("chart {id}"),
    }
}

/// One link's line. "Attested" is db/018's stored definition; its absence is worded as what
/// is known — no clinician's confirmation is on record HERE — never as "the matcher", which a
/// peer's human link with an attester this node has not enrolled would make untrue (principle 4).
pub fn record_link_line(edge: &RecordEdge, members: &[MemberLine]) -> RecordLinkView {
    let how = if edge.attested {
        "linked by a clinician's judgement"
    } else {
        "linked without a clinician's confirmation on record here"
    };
    RecordLinkView {
        low: edge.low.to_string(),
        high: edge.high.to_string(),
        text: format!(
            "{} and {} — {how}, recorded {} (UTC)",
            chart_label(edge.low, members),
            chart_label(edge.high, members),
            edge.recorded_on
        ),
        kind: PairKind::Link,
        attested: edge.attested,
        button: REVIEW_LINK.into(),
    }
}

/// A bridged "different people" (case (c)) — not a standing link, so its own line.
fn separated_line(d: &LinkDoubt, members: &[MemberLine]) -> RecordLinkView {
    RecordLinkView {
        low: d.low.to_string(),
        high: d.high.to_string(),
        text: format!(
            "{} and {} — a clinician recorded on {} (UTC) that these are different people, but \
             other links still join them",
            chart_label(d.low, members),
            chart_label(d.high, members),
            d.recorded_on
        ),
        kind: PairKind::Separated,
        attested: true,
        button: REVIEW_JUDGEMENT.into(),
    }
}

/// Is this standing link one db/054 finds a clash on? Matched by the canonical pair, which
/// both reads carry.
fn has_clash(edge: &RecordEdge, doubts: &[LinkDoubt]) -> bool {
    doubts
        .iter()
        .any(|d| d.kind == DoubtKind::Clash && (d.low, d.high) == (edge.low, edge.high))
}

/// The identifier systems db/054 cannot verify on this standing link, matched by the canonical
/// pair. A row naming a pair that is not a standing link is never matched, so it is dropped: it
/// cannot come from one snapshot, and no hold depends on it (unlike an orphan clash).
fn unverified_systems<'a>(edge: &RecordEdge, unverified: &'a [UnverifiedLink]) -> Vec<&'a str> {
    unverified
        .iter()
        .filter(|u| (u.low, u.high) == (edge.low, edge.high))
        .map(|u| u.system.as_str())
        .collect()
}

/// Does db/054 report a clash on a pair that is not among the standing links? Unreachable from
/// one consistent read; [`links_section`] refuses to draw the list when it happens.
fn has_orphan_clash(links: &RecordLinks) -> bool {
    links
        .doubts
        .iter()
        .filter(|d| d.kind == DoubtKind::Clash)
        .any(|d| {
            !links
                .edges
                .iter()
                .any(|e| (e.low, e.high) == (d.low, d.high))
        })
}

/// The record's member charts that the standing links read do not join to `opened`, in the
/// set's own order (#712). A single chart is joined to nothing and has none. Pure.
///
/// It walks outward from the opened chart over `edges` (a link joins its two ends either way)
/// and returns the members the walk never arrives at. So it catches a member no link names AND
/// a group of members linked to each other but cut off from the opened chart: both draw lines
/// that do not explain why the chart is in this record.
///
/// Three things leave a member unreached, and they are mended differently:
/// - the set and the links were read at different moments and a link changed between them (a
///   re-read mends it);
/// - db/018 left the membership stale-but-honest after skipping an oversized component's
///   recompute (only the operator mends it: `identity_projection_flag` is their worklist);
/// - the member IS joined, through a chart this record does not show: db/088 drops a chart on
///   the other side of the synthetic line from the set, and `record_edges` reads only links
///   with both ends in the set (a peer's link across that line is the operator's to repair).
pub(super) fn unreached_members(
    charts: &ChartSet,
    edges: &[RecordEdge],
    opened: Uuid,
) -> Vec<Uuid> {
    let mut joined: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for e in edges {
        joined.entry(e.low).or_default().push(e.high);
        joined.entry(e.high).or_default().push(e.low);
    }
    let mut reached = HashSet::from([opened]);
    let mut to_visit = vec![opened];
    while let Some(at) = to_visit.pop() {
        for other in joined.get(&at).into_iter().flatten() {
            if reached.insert(*other) {
                to_visit.push(*other);
            }
        }
    }
    charts
        .members()
        .iter()
        .filter(|id| !reached.contains(id))
        .copied()
        .collect()
}

/// The sentence for [`unreached_members`], or `None` when every member is reached.
///
/// It says what is known (no link read here joins the chart to the opened one) and names the
/// two things that may be true instead of asserting either (principle 4): the chart no longer
/// belongs to the record, or it is joined through a chart not shown here. Both ways out are
/// named, because the causes differ: a re-read mends a race, the operator the other two.
fn unreached_sentence(unreached: &[Uuid], members: &[MemberLine]) -> Option<String> {
    let pronoun = match unreached.len() {
        0 => return None,
        1 => "it",
        _ => "they",
    };
    let named: Vec<String> = unreached
        .iter()
        .map(|id| chart_label(*id, members))
        .collect();
    Some(format!(
        "No standing link read here joins {} to the chart you opened: {pronoun} may no longer \
         belong to this record, or may be joined only through a chart not shown here — \
         press \"Read this chart again\"; if this persists, the node needs its operator.",
        named.join(", ")
    ))
}

/// Read the record's standing links, db/054's doubts about them, and the links it cannot verify.
/// All three are empty for a single chart (nothing joins it); an error, never an empty list, when
/// a linked set cannot be read — see [`links_section`]. Only the notes may fail alone: their
/// failure is kept in `unverified`, and the links and doubts already read are returned. Takes
/// `state.db`'s lock, which means the caller must not already hold it: `tokio::sync::Mutex` is
/// not re-entrant.
///
/// All three reads run in ONE read-only REPEATABLE READ transaction, so they describe the same
/// moment. The lock alone would not do that: it keeps out only this window's other commands, while the
/// sync door commits peer links through its own connection, and each autocommit statement takes
/// its own snapshot. Two snapshots could mark a clash on a link the edge read had not yet seen.
pub async fn read_record_links(state: &AppState, charts: &ChartSet) -> Result<RecordLinks, String> {
    if !charts.is_linked() {
        return Ok(RecordLinks::default());
    }
    let Some(db) = state.db.as_ref() else {
        return Err("there is no database to read the links from".into());
    };
    let mut db = db.lock().await.map_err(|e| e.to_string())?;
    // Taken before the snapshot borrows the guard: says a cut-off read was cut off (#893).
    let cut = db.cut_watch();
    let snapshot = db
        .build_transaction()
        .isolation_level(tokio_postgres::IsolationLevel::RepeatableRead)
        .read_only(true)
        .start()
        .await
        .map_err(|e| {
            format!(
                "could not open a read of the links: {:#}",
                cut.explain(e.into())
            )
        })?;
    let diagnose = |e: anyhow::Error| cairn_node::db_diagnosis::operator_chain(&cut.explain(e));
    let edges = cairn_node::patient::edges::record_edges(&snapshot, charts)
        .await
        .map_err(diagnose)?;
    let doubts = cairn_node::patient::edges::record_doubts(&snapshot, charts)
        .await
        .map_err(diagnose)?;
    // The notes' read goes LAST, so its failure cannot cost the two reads above: they are
    // already in memory, and a failed statement only aborts the rest of the transaction.
    let unverified = cairn_node::patient::edges::record_unverified_links(&snapshot, charts)
        .await
        .map_err(diagnose);
    if unverified.is_ok() {
        // Read-only: dropping would roll back just as well; committing says the read is finished.
        snapshot.commit().await.map_err(|e| {
            format!(
                "could not finish the read of the links: {:#}",
                cut.explain(e.into())
            )
        })?;
    }
    // On a failed notes read the aborted transaction is dropped, which rolls it back.
    Ok(RecordLinks {
        edges,
        doubts,
        unverified,
    })
}

/// The list, or — when it could not be read — no lines and a sentence saying so. An unread
/// list must never render as an empty one: that reads as "nothing joins these charts". Unread
/// NOTES are the one partial case: the lines draw without them, and the sentence says so, since a
/// line with no note would otherwise read as "verified".
///
/// The lines: one per standing link, carrying [`CLASH_NOTE`] when db/054 doubts it, else the
/// unverified note when it cannot verify it (a clash line already says "in doubt"); then one per
/// bridged separation. A link nothing doubts or notes reads exactly as it did before R6.
///
/// `charts` is the record's chart set. A linked record (more than one chart) whose read
/// returned NO standing links is contradictory (something joins these charts), so it is said,
/// not shown — whatever doubts were read beside it, since a separation joins nothing; an
/// unlinked single chart legitimately has none and stays silent. A linked record whose links
/// join only SOME of its members to `opened` — the chart the clinician opened — draws the lines
/// it read and names the members they do not reach ([`unreached_members`]), beside the
/// unread-notes sentence if that holds too.
pub fn links_section(
    links: Result<RecordLinks, String>,
    members: &[MemberLine],
    charts: &ChartSet,
    opened: Uuid,
) -> (Vec<RecordLinkView>, Option<String>) {
    match links {
        Ok(links) if links.edges.is_empty() && charts.is_linked() => (
            vec![],
            Some(
                "No standing link joining these charts could be read here — press \"Read this chart again\" \
                 before undoing any."
                    .to_string(),
            ),
        ),
        // A clash is a property of a standing link (db/054), so one naming no standing link
        // means the two reads disagree. Drawn anyway, the doubt would vanish while the R1b hold
        // still points at a marked line nobody can find: said, never dropped.
        Ok(links) if has_orphan_clash(&links) => (
            vec![],
            Some(
                "Which of these links is in doubt could not be read consistently — \
                 press \"Read this chart again\" before judging any; if this persists, the node \
                 needs its operator."
                    .to_string(),
            ),
        ),
        Ok(links) => {
            let notes: &[UnverifiedLink] = links.unverified.as_deref().unwrap_or(&[]);
            let link_lines = links.edges.iter().map(|e| {
                let mut line = record_link_line(e, members);
                if has_clash(e, &links.doubts) {
                    line.text.push_str(CLASH_NOTE);
                } else {
                    let systems = unverified_systems(e, notes);
                    if !systems.is_empty() {
                        line.text.push_str(&unverified_note(&systems));
                    }
                }
                line
            });
            let separated_lines = links
                .doubts
                .iter()
                .filter(|d| d.kind == DoubtKind::Separated)
                .map(|d| separated_line(d, members));
            let lines = link_lines.chain(separated_lines).collect();
            let notes_unread = links.unverified.as_ref().err().map(|e| {
                format!(
                    "Whether this node can verify these links could not be read, so a link may \
                     lack its \"unverified here\" note — press \"Read this chart again\"; if this persists, the \
                     node needs its operator: {e}"
                )
            });
            let unreached =
                unreached_sentence(&unreached_members(charts, &links.edges, opened), members);
            let said: Vec<String> = unreached.into_iter().chain(notes_unread).collect();
            (lines, (!said.is_empty()).then(|| said.join(" ")))
        }
        Err(e) => (
            vec![],
            Some(format!(
                "The links joining these charts could not be read, so none can be judged from \
                 here — press \"Read this chart again\"; if this persists, the node needs its operator: {e}"
            )),
        ),
    }
}

#[cfg(test)]
#[path = "record_links_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "record_links_unverified_tests.rs"]
mod unverified_tests;
