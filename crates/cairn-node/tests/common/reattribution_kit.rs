//! The reattribution suites' fixture (slice 2): two charts, a note author who is also the mover,
//! a note compound that is wholly the author's own, and the move made the way `cairn-node
//! note-reattribute` makes it.
//!
//! Include it with `#[path = "common/reattribution_kit.rs"] mod reattribution_kit;`. The
//! including binary must ALSO declare `mod common;` and `#[path = "common/note_vouch_kit.rs"]
//! mod note_vouch_kit;`. Kept out of `common/mod.rs` so its helpers do not join
//! `identity_scaffolding_shared.rs`'s derived list (the medication_kit precedent).
#![allow(dead_code)] // each including suite uses a different subset

use crate::common::{note_setup, submit_registration, submit_signed_with_id, EventSpec};
use crate::note_vouch_kit::{address_hex, submit_vouch, timer_part, Vouch, ORIGIN};
use cairn_event::note_attestation::{VouchAct, VouchRole};
use cairn_event::reattribution::Basis;
use cairn_event::registration::{
    registration_assertion_body, render_registration_twin, RegistrationAssertion,
    RegistrationClass, REGISTRATION_EVENT_TYPE, REGISTRATION_SCHEMA_VERSION,
};
use cairn_event::SigningKey;
use cairn_node::chart_link::Reviewer;
use cairn_node::medication::AuthorParams;
use cairn_node::node_key::NodeKey;
use cairn_node::note::sign::{sign_note, SignNoteInput};
use cairn_node::reattribution::{move_statement, submit_move, Moved, StatementMove};
use tokio_postgres::Client;
use uuid::Uuid;

pub const REASON: &str = "signed into the wrong patient's chart";

/// The node, the note author (the vault member `notewriter`, who moves), and two charts.
pub struct World {
    pub node_sk: SigningKey,
    pub node_kid: String,
    pub human_sk: SigningKey,
    pub human_kid: String,
    pub a: Uuid,
    pub b: Uuid,
}

impl World {
    pub fn mover(&self) -> Reviewer<'_> {
        Reviewer {
            human_sk: &self.human_sk,
            human_kid: &self.human_kid,
        }
    }

    pub fn author(&self) -> AuthorParams<'_> {
        AuthorParams {
            human_sk: &self.human_sk,
            human_kid: &self.human_kid,
        }
    }
}

pub async fn world(c: &Client) -> World {
    let (node_sk, node_kid, human_sk, human_kid, a) = note_setup(c).await;
    c.batch_execute("TRUNCATE event_reattribution, chart_dispute")
        .await
        .unwrap();
    let b = Uuid::now_v7();
    submit_registration(c, &node_sk, &node_kid, b, 0).await;
    World {
        node_sk,
        node_kid,
        human_sk,
        human_kid,
        a,
        b,
    }
}

/// A note part the author signed on `chart`, as an addendum to `to` when given.
pub async fn signed(c: &mut Client, w: &World, chart: Uuid, to: Option<Uuid>) -> Uuid {
    try_signed(c, w, chart, to)
        .await
        .expect("the part is signed")
}

/// [`signed`], returning the refusal (the floor's words, or the window's refusal) instead.
pub async fn try_signed(
    c: &mut Client,
    w: &World,
    chart: Uuid,
    to: Option<Uuid>,
) -> Result<Uuid, String> {
    let input = SignNoteInput {
        draft: Uuid::now_v7(),
        patient: chart,
        terminal: "ward-3-pc",
        writer: Some("notewriter"),
        narrative: "reviewed: improving",
        stated: None,
        node_origin: ORIGIN,
        addendum_to: to,
        also_vouches: &[],
    };
    match sign_note(c, NodeKey::Full(&w.node_sk), &input, &w.author()).await {
        Ok(Ok(done)) => Ok(done.event_id),
        Ok(Err(refusal)) => Err(format!("{refusal:?}")),
        Err(e) => Err(format!("{e:#}")),
    }
}

/// A note compound on `chart`, every part of it the author's own: a part the quarantine timer
/// committed unsigned, the author's later signature of it (an `addendum` vouch), and an addendum
/// the author signed. Returns (root, vouch, addendum).
pub async fn compound(c: &mut Client, w: &World, chart: Uuid) -> (Uuid, Uuid, Uuid) {
    let root = timer_part(c, &w.node_sk, chart).await;
    let vouch = submit_vouch(
        c,
        &Vouch {
            patient: chart,
            target: root,
            address: address_hex(c, root).await,
            act: VouchAct::Addendum,
            role: VouchRole::Attested,
            sk: &w.human_sk,
            kid: &w.human_kid,
        },
    )
    .await
    .expect("the author signs their timer part");
    let addendum = signed(c, w, chart, Some(root)).await;
    (root, vouch, addendum)
}

/// The move as the CLI makes it: the note's whole statement, computed by the database.
pub async fn mv(c: &mut Client, w: &World, root: Uuid, to: Uuid) -> Result<Moved, String> {
    move_statement(c, &w.mover(), ORIGIN, &note_move(root, to))
        .await
        .map_err(|e| format!("{e:#}"))
}

/// A move of exactly `events` from `from` to `to`, as given: the floor's own set checks are what
/// a test of this exercises.
pub async fn mv_set(
    c: &mut Client,
    w: &World,
    from: Uuid,
    to: Uuid,
    events: &[Uuid],
) -> Result<Uuid, String> {
    let ids: Vec<String> = events.iter().map(Uuid::to_string).collect();
    let tx = c.transaction().await.unwrap();
    let m = note_move(events[0], to);
    let (id, _) = submit_move(&tx, &w.mover(), ORIGIN, from, to, &m, &ids)
        .await
        .map_err(|e| format!("{e:#}"))?;
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(id)
}

pub fn note_move(root: Uuid, to: Uuid) -> StatementMove<'static> {
    StatementMove {
        event: root,
        to,
        reason: REASON,
        basis: Basis::Misfiled,
        dose_received_by: None,
    }
}

/// Register a TRAINING chart (ADR-0115): an unidentified registration with the mark set.
pub async fn register_synthetic(c: &Client, w: &World) -> Uuid {
    let patient = Uuid::now_v7();
    let a = RegistrationAssertion {
        class: RegistrationClass::Unidentified,
        synthetic: true,
        basis: Some("fixture"),
        search: None,
    };
    submit_signed_with_id(
        c,
        &w.node_sk,
        &w.node_kid,
        Uuid::now_v7(),
        EventSpec {
            patient,
            event_type: REGISTRATION_EVENT_TYPE,
            schema_version: REGISTRATION_SCHEMA_VERSION,
            payload: registration_assertion_body(&a),
            plaintext_twin: Some(render_registration_twin(&a)),
            wall: 0,
        },
    )
    .await
    .expect("the training registration is accepted");
    patient
}
