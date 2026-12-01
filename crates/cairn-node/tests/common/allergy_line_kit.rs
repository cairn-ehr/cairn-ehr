//! The reattribution slice-4a suites' allergy fixture (#1219; ADR-0118 decision 1): an allergy
//! LINE (an entry, its correction, a de-label of the corrected entry, a withdrawal of that
//! de-label and a withdrawal of the corrected entry), a "none known" statement with its
//! withdrawal, and `cairn_statement_of` read back as sorted ids.
//!
//! Every event is signed by the world's human (`World::author`), who is also the mover: an
//! allergy signed with a human author is signed by that human's key (ADR-0053), which is what
//! makes a line "the mover's own".
//!
//! All five roles of [`line`] are built exactly as named; no door refused any of them (db/075
//! lets a retraction target an entry that has a standing de-label).
//!
//! Include it with `#[path = "common/allergy_line_kit.rs"] mod allergy_line_kit;`. The including
//! binary must ALSO declare `mod common;` and `#[path = "common/reattribution_kit.rs"] mod
//! reattribution_kit;` (which itself needs `#[path = "common/note_vouch_kit.rs"] mod
//! note_vouch_kit;`). Kept out of `common/mod.rs` so its helpers do not join
//! `identity_scaffolding_shared.rs`'s derived list (the reattribution_kit precedent).
#![allow(dead_code)] // each including suite uses a different subset

use crate::common::db_msg;
use crate::reattribution_kit::World;
use cairn_event::allergy::{
    AllergenKind, AllergyEntry, EntryKind, NoneScope, Onset, ReactionCategory, Source,
};
use cairn_event::allergy_overlay::{AllergyChallenge, AllergyRetraction};
use cairn_node::allergy::sign::{
    sign_allergy, sign_allergy_challenge, sign_allergy_none, sign_allergy_retraction,
};
use cairn_node::node_key::NodeKey;
use tokio_postgres::Client;
use uuid::Uuid;

const ORIGIN: &str = "n";

/// One allergy line's five events, by role.
pub struct Line {
    /// The first entry ("penicillin").
    pub entry: Uuid,
    /// An entry correcting `entry` (`correction-of`): the line's standing entry.
    pub correction: Uuid,
    /// A de-label by challenge whose target is `correction`.
    pub challenge: Uuid,
    /// A withdrawal whose target is `correction`.
    pub retract_entry: Uuid,
    /// A withdrawal whose target is `challenge`.
    pub retract_challenge: Uuid,
}

impl Line {
    /// The five ids, sorted: what `cairn_statement_of` returns for any of them.
    pub fn all(&self) -> Vec<Uuid> {
        let mut v = vec![
            self.entry,
            self.correction,
            self.challenge,
            self.retract_entry,
            self.retract_challenge,
        ];
        v.sort();
        v
    }
}

/// Build a whole allergy line on `chart` (see [`Line`] for the roles).
pub async fn line(c: &mut Client, w: &World, chart: Uuid) -> Line {
    let first = entry(c, w, chart, "penicillin", None).await;
    let correction = entry(c, w, chart, "penicillin", Some(first)).await;
    let de_label = challenge(c, w, chart, correction).await;
    let retract_challenge = retraction(c, w, chart, de_label).await;
    let retract_entry = retraction(c, w, chart, correction).await;
    Line {
        entry: first,
        correction,
        challenge: de_label,
        retract_entry,
        retract_challenge,
    }
}

/// Sign one allergy entry of `term` on `chart`, as a correction of `corrects` when given.
pub async fn entry(
    c: &mut Client,
    w: &World,
    chart: Uuid,
    term: &str,
    corrects: Option<Uuid>,
) -> Uuid {
    try_entry(c, w, chart, term, corrects)
        .await
        .expect("the allergy entry is signed")
}

/// [`entry`], returning the door's refusal instead (`{e:#}`, so the database's words are in it).
pub async fn try_entry(
    c: &mut Client,
    w: &World,
    chart: Uuid,
    term: &str,
    corrects: Option<Uuid>,
) -> Result<Uuid, String> {
    let corrects = corrects.map(|u| u.to_string());
    let e = AllergyEntry {
        allergen_kind: AllergenKind::Drug,
        term,
        kind: EntryKind::Allergy,
        category: ReactionCategory::Anaphylaxis,
        reaction_text: None,
        onset: Onset::Year("2019".into()),
        source: Source::PatientStated,
        corrects: corrects.as_deref(),
        coding: None,
    };
    sign_allergy(
        c,
        NodeKey::Full(&w.node_sk),
        &w.node_kid,
        ORIGIN,
        chart,
        &e,
        &w.author(),
    )
    .await
    .map_err(|e| format!("{e:#}"))
}

/// A "no known drug allergies" statement on `chart` and a withdrawal of it: (none, retraction).
pub async fn none_with_retraction(c: &mut Client, w: &World, chart: Uuid) -> (Uuid, Uuid) {
    let none = none(c, w, chart).await;
    let retraction = retraction(c, w, chart, none).await;
    (none, retraction)
}

/// A "no known drug allergies" statement on `chart`.
pub async fn none(c: &mut Client, w: &World, chart: Uuid) -> Uuid {
    sign_allergy_none(
        c,
        NodeKey::Full(&w.node_sk),
        &w.node_kid,
        ORIGIN,
        chart,
        NoneScope::Drug,
        &w.author(),
    )
    .await
    .expect("the none-known statement is signed")
}

/// A de-label of `target` on `chart`: "tolerated amoxicillin in March 2022".
pub async fn challenge(c: &mut Client, w: &World, chart: Uuid, target: Uuid) -> Uuid {
    let t = target.to_string();
    let ch = AllergyChallenge {
        target: &t,
        tolerated: "amoxicillin",
        tolerated_coding: None,
        date: Onset::Month("2022-03".into()),
        text: Some("oral challenge"),
    };
    sign_allergy_challenge(
        c,
        NodeKey::Full(&w.node_sk),
        &w.node_kid,
        ORIGIN,
        chart,
        &ch,
        &w.author(),
    )
    .await
    .expect("the de-label is signed")
}

/// An entered-in-error withdrawal of `target` on `chart`.
pub async fn retraction(c: &mut Client, w: &World, chart: Uuid, target: Uuid) -> Uuid {
    try_retraction(c, w, chart, target)
        .await
        .expect("the withdrawal is signed")
}

/// [`retraction`], returning the door's refusal instead (`{e:#}`).
pub async fn try_retraction(
    c: &mut Client,
    w: &World,
    chart: Uuid,
    target: Uuid,
) -> Result<Uuid, String> {
    let t = target.to_string();
    let r = AllergyRetraction {
        target: &t,
        text: Some("entered in error"),
    };
    sign_allergy_retraction(
        c,
        NodeKey::Full(&w.node_sk),
        &w.node_kid,
        ORIGIN,
        chart,
        &r,
        &w.author(),
    )
    .await
    .map_err(|e| format!("{e:#}"))
}

/// `cairn_statement_of(event)`, as sorted ids (the function sorts; this keeps the order).
pub async fn statement_of(c: &Client, event: Uuid) -> Vec<Uuid> {
    let ids: Vec<String> = c
        .query_one(
            "SELECT cairn_statement_of($1::text::uuid)::text[]",
            &[&event.to_string()],
        )
        .await
        .unwrap_or_else(|e| panic!("cairn_statement_of({event}): {}", db_msg(&e)))
        .get(0);
    ids.iter().map(|s| s.parse().unwrap()).collect()
}
