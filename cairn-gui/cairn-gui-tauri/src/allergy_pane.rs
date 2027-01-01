//! The allergy section as the webview reads it ([`AllergyPane`]): `cairn_node`'s pure
//! `build_view`, mapped onto plain strings in this terminal's zone, with the chart set the rows
//! were read over. Moved out of `allergies.rs` (allergy slice 2) to keep that file small; the
//! commands there and in `allergy_overlays.rs` answer with it.
use cairn_medication_view::ChartSet;
use cairn_node::allergy::check::{note_unreviewed_groups, unreviewed_groups};
use cairn_node::allergy::read::{AllergyRow, PatientAllergies};
use cairn_node::allergy::thread::{resolve, Resolved};
use cairn_node::allergy::view::{build_view, EntryLine, ListStatus, NoneLine};
use chrono::Offset;
use std::collections::HashMap;
use tokio_postgres::GenericClient;
use uuid::Uuid;

/// The allergy pane's three reads on `tx`, the caller's snapshot: the chart set `patient`
/// belongs to, every member chart's allergy rows, and the review status of the drug groups they
/// are coded to. A failed status read is an empty map, never a failed list
/// (`allergy_check::group_status`, D11). The ONE home of the pane's read: the pane
/// (`allergies::read_list`) and the countersigner's tray (`countersign_tray::detail`) both call
/// it, inside their own snapshots, so what the tray draws is what the pane draws.
pub(crate) async fn read_list_in(
    tx: &(impl GenericClient + Sync),
    patient: Uuid,
) -> anyhow::Result<(ChartSet, PatientAllergies, HashMap<Uuid, String>)> {
    let set = cairn_node::patient::person::person_charts(tx, patient).await?;
    let allergies = cairn_node::allergy::read::list_patient_allergies(tx, patient).await?;
    let groups = crate::allergy_check::group_status(tx, &allergies).await;
    Ok((set, allergies, groups))
}

/// The allergy section as the webview reads it: `cairn_node`'s `AllergyView`, mapped onto plain
/// strings the way every other pane here is (the node's types carry no `Serialize`).
#[derive(Debug, serde::Serialize)]
#[cfg_attr(test, derive(Default))]
pub struct AllergyPane {
    /// The one-line header strip.
    pub strip: String,
    /// `"entries"`, `"none-known"` or `"not-yet-asked"`, for the drug list and the other list.
    pub drug: &'static str,
    pub other: &'static str,
    pub drug_allergies: Vec<AllergyLine>,
    pub other_allergies: Vec<AllergyLine>,
    pub adverse_effects: Vec<AllergyLine>,
    /// "Previously recorded: …" lines: "none known" statements standing for no list (overridden,
    /// superseded, of an unknown scope, of a suspect (repudiated or doubtful) key, or on a chart
    /// whose link is in doubt).
    pub previously_none: Vec<NoneLineView>,
    /// The standing "none known" statement(s), each naming when and by whom it was signed.
    pub standing_none: Vec<NoneLineView>,
    /// De-labelled lines ("Historically reported: … Challenged: tolerated …"), never prominent;
    /// each names the de-label it rests on (`challenge`), which the window can withdraw.
    pub historical: Vec<AllergyLine>,
    /// Withdrawn entries, de-labels and "none known" statements: "Entered in error: …".
    pub entered_in_error: Vec<EnteredInErrorLine>,
    /// De-labels and withdrawals that count for nothing, and why: "Not counted: …".
    pub ignored_overlays: Vec<String>,
    /// Allergy records on this chart set this terminal cannot read (no custody, or shredded):
    /// the strip leads with them, and the window shows it prominent.
    pub unreadable: usize,
    /// The chart set these rows were read over: the webview sends it back with every write.
    pub charts: Vec<String>,
}

/// One line of an expanded list.
#[derive(Debug, serde::Serialize)]
pub struct AllergyLine {
    pub event_id: String,
    /// Every event this line's words show, its own first ([`shown_ids`]).
    pub shown_ids: Vec<String>,
    /// The line as the clinician reads it, doubt mark included.
    pub text: String,
    /// The red sticker: an allergy, not an adverse effect or a kind this node does not know.
    pub prominent: bool,
    pub doubted_chart: bool,
    /// Who signed it, when this node can name the key.
    pub signer: Option<String>,
    /// The local day it was recorded, `YYYY-MM-DD`.
    pub recorded: String,
    /// The chart the entry is filed under (a correction, de-label or withdrawal of it is too, D2).
    pub chart: String,
    /// This line's older versions, "Earlier: …", newest first.
    pub earlier: Vec<String>,
    /// On a historical line: the de-label it rests on (the window withdraws it). `None` otherwise.
    pub challenge: Option<String>,
    /// On a live line: its words as recorded, which the Correct form starts from. `None` on a
    /// historical line, which is never corrected (its de-label is withdrawn, or it is struck).
    pub words: Option<LineWords>,
}

/// A live line's words as recorded, in wire vocabulary (`cairn_event::allergy`), so the Correct
/// form can be filled exactly as the entry was signed.
#[derive(Debug, serde::Serialize)]
pub struct LineWords {
    pub allergen_kind: String,
    pub term: String,
    pub kind: String,
    pub category: String,
    pub reaction_text: Option<String>,
    pub onset_precision: String,
    pub onset_value: Option<String>,
    pub source: String,
    /// The drug or group the entry was coded to, or `None` for a name as typed. Correct holds it
    /// again (until the name is edited), so correcting only the reaction keeps the coding.
    pub coding: Option<crate::allergy_check::CodingArg>,
}

/// One "none known" line: its words, and the statement it reads (the window withdraws it).
#[derive(Debug, serde::Serialize)]
pub struct NoneLineView {
    pub event_id: String,
    /// Its own id ([`shown_ids`]): its words show no other event.
    pub shown_ids: Vec<String>,
    pub text: String,
    /// On a chart whose link to this one is in doubt: the window offers no act on it (review C1).
    pub doubted_chart: bool,
}

/// One "Entered in error: …" line, with the older versions a withdrawn entry had replaced.
#[derive(Debug, serde::Serialize)]
pub struct EnteredInErrorLine {
    /// The event struck: the withdrawn entry, de-label or "none known" statement.
    pub event_id: String,
    /// Every event this line's words show, the struck one first ([`shown_ids`]).
    pub shown_ids: Vec<String>,
    pub text: String,
    pub earlier: Vec<String>,
}

/// `cairn_node`'s pure view over `a`, in this terminal's zone (the node never knows it), as the
/// pane, with the chart set it was read over. `groups` is the drug list's review status of the
/// groups `a` is coded to (`allergy_check::group_status`): every group it does not say is
/// `reviewed` gets the not-reviewed suffix on its expanded-list line (D11, M7).
pub(crate) fn pane(
    a: &PatientAllergies,
    set: &ChartSet,
    groups: &HashMap<Uuid, String>,
) -> AllergyPane {
    let resolved = resolve(a);
    let shows = allergy_shows(&resolved);
    let unreviewed = unreviewed_groups(&resolved, groups);
    let v = note_unreviewed_groups(
        build_view(a, chrono::Local::now().offset().fix()),
        a,
        &unreviewed,
    );
    let status = |s: &ListStatus| match s {
        ListStatus::Entries => "entries",
        ListStatus::NoneKnown { .. } => "none-known",
        ListStatus::NotYetAsked => "not-yet-asked",
    };
    let line = |l: EntryLine, words: Option<LineWords>| AllergyLine {
        event_id: l.event_id.to_string(),
        shown_ids: shown_ids(l.event_id, &shows),
        text: l.text,
        prominent: l.prominent,
        doubted_chart: l.doubted_chart,
        signer: l.signer,
        recorded: l.recorded.to_string(),
        chart: l.chart.to_string(),
        earlier: l.earlier,
        challenge: l.challenge.map(|c| c.to_string()),
        words,
    };
    // A live line carries its words for the Correct form; a historical one does not.
    let lines = |ls: Vec<EntryLine>| -> Vec<AllergyLine> {
        ls.into_iter()
            .map(|l| {
                let words = line_words(a, l.event_id);
                line(l, words)
            })
            .collect()
    };
    let nones = |ls: Vec<NoneLine>| -> Vec<NoneLineView> {
        ls.into_iter()
            .map(|n| NoneLineView {
                event_id: n.event_id.to_string(),
                shown_ids: shown_ids(n.event_id, &shows),
                text: n.text,
                doubted_chart: n.doubted_chart,
            })
            .collect()
    };
    AllergyPane {
        strip: v.strip,
        drug: status(&v.drug),
        other: status(&v.other),
        drug_allergies: lines(v.drug_allergies),
        other_allergies: lines(v.other_allergies),
        adverse_effects: lines(v.adverse_effects),
        previously_none: nones(v.previously_none),
        standing_none: nones(v.standing_none),
        unreadable: v.unreadable,
        historical: v.historical.into_iter().map(|l| line(l, None)).collect(),
        entered_in_error: v
            .entered_in_error
            .into_iter()
            .map(|e| EnteredInErrorLine {
                event_id: e.event_id.to_string(),
                shown_ids: shown_ids(e.event_id, &shows),
                text: e.text,
                earlier: e.earlier,
            })
            .collect(),
        ignored_overlays: v.ignored_overlays,
        charts: set.members().iter().map(Uuid::to_string).collect(),
    }
}

/// The ids of every event the item `id` shows: itself first, then what its words name. A move's
/// tag must sit on the line that shows ANY event of the moved statement (#1293), and the
/// countersigner's tray may sign only for events it drew, so both read this one list. **Pure.**
fn shown_ids(id: Uuid, shows: &HashMap<Uuid, Vec<Uuid>>) -> Vec<String> {
    let named = shows.get(&id).into_iter().flatten();
    std::iter::once(&id)
        .chain(named)
        .map(Uuid::to_string)
        .collect()
}

/// What each item the pane draws SHOWS, keyed by the item's own id (a line's head, or the struck
/// event of an "Entered in error" line), from the fold `r` the pane is built on. Only what the
/// item's words name is listed: its older versions with the withdrawal or de-label its "Earlier:"
/// line words, its own de-label or withdrawal. An overlay the pane does not count, or an older
/// de-label a newer one replaced, is in no list. **Pure.**
fn allergy_shows(r: &Resolved) -> HashMap<Uuid, Vec<Uuid>> {
    // An "Earlier:" line words its version and the withdrawal, else the de-label, naming it.
    let older = |earlier: &[&AllergyRow]| -> Vec<Uuid> {
        earlier
            .iter()
            .flat_map(|e| {
                let overlay = r.withdrawals.get(&e.event_id).map(|w| w.event_id);
                let overlay = overlay.or_else(|| r.de_labels.get(&e.event_id).map(|c| c.event_id));
                std::iter::once(e.event_id).chain(overlay)
            })
            .collect()
    };
    let mut shows = HashMap::new();
    for h in &r.live {
        shows.insert(h.row.event_id, older(&h.earlier));
    }
    for h in &r.historical {
        let mut ids = older(&h.earlier);
        ids.push(h.challenge.event_id);
        shows.insert(h.head.event_id, ids);
    }
    for w in &r.withdrawn {
        let mut ids = older(&w.earlier);
        ids.push(w.by.event_id);
        // A de-labelled line struck in one act says its de-label too.
        ids.extend(r.de_labels.get(&w.row.event_id).map(|c| c.event_id));
        shows.insert(w.row.event_id, ids);
    }
    for w in &r.withdrawn_challenges {
        shows.insert(w.row.event_id, vec![w.by.event_id]);
    }
    for n in &r.withdrawn_none {
        let by = r.withdrawals.get(&n.event_id).map(|w| w.event_id);
        shows.insert(n.event_id, by.into_iter().collect());
    }
    shows
}

/// The recorded words of entry `event_id`, looked up among `a`'s rows (`None` if it is not one).
/// Pure.
pub(crate) fn line_words(a: &PatientAllergies, event_id: Uuid) -> Option<LineWords> {
    let r = a.entries.iter().find(|r| r.event_id == event_id)?;
    Some(LineWords {
        allergen_kind: r.allergen_kind.clone(),
        term: r.term.clone(),
        kind: r.kind.clone(),
        category: r.category.clone(),
        reaction_text: r.reaction_text.clone(),
        onset_precision: r.onset_precision.clone(),
        onset_value: r.onset_value.clone(),
        source: r.source.clone(),
        coding: r.coding.as_ref().map(|c| crate::allergy_check::CodingArg {
            matched: None,
            system: c.system.clone(),
            code: c.code.clone(),
            display: c.display.clone(),
        }),
    })
}
