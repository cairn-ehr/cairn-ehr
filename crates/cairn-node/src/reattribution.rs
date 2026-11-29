//! Move a misfiled note, whole, to the right chart (§5.5 reattribution, slice 2; ADR-0118).
//!
//! On paper: a sheet filed in the wrong folder is taken out, filed in the right one, and a slip
//! is left where it was. Here the "sheet" is a whole note (its addenda and the signatures on
//! them, `cairn_note_statement` in db/091), and the move is ONE signed, human-attested
//! `identity.reattribute.asserted` event. Nothing in `event_log` changes: db/091's applier writes
//! an overlay, and every projection then reads the note under the new chart.
//!
//! Flow of [`move_note`]: in one transaction, read the note's current chart and its closed set
//! from the database (the same function the floor checks the set against, so the two cannot
//! disagree), build the body (pure: [`reattribution_body`]), sign and attest it with the mover's
//! key, and submit it through the 3-argument `submit_event` door. The floor (db/091) decides
//! whether this move may be made by this person now; this module never second-guesses it, and
//! its refusal reaches the caller in the floor's own words.
//!
//! Identity events are CLEAR (db/005 refuses a sealed non-clinical body), so there is no seal
//! step: the same path as `chart_link`'s human judgement.

use crate::chart_link::Reviewer;
use crate::db_diagnosis::LocalDbFault;
use cairn_event::reattribution::{
    reattribution_assertion_body, render_reattribution_twin, Basis, ReattributionAssertion,
    REATTRIBUTE_EVENT_TYPE,
};
use cairn_event::{event_address, sign, sign_attestation, EventBody, Hlc};
use uuid::Uuid;

/// What the clinician asks for: move the note `root` (and everything that belongs to it) to
/// chart `to`, for `reason`.
#[derive(Debug, Clone)]
pub struct NoteMove<'a> {
    pub root: Uuid,
    pub to: Uuid,
    pub reason: &'a str,
    pub basis: Basis,
}

/// A move the floor admitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    /// The reattribution event.
    pub event_id: Uuid,
    /// The chart the note read under before the move.
    pub from: Uuid,
    /// Every event moved, sorted.
    pub events: Vec<Uuid>,
}

/// The signed body of a reattribution. Pure. `needs` is 0: this slice builds no countersignature
/// (slice 3), and the floor refuses a move that would need one.
pub fn reattribution_body(
    event_id: Uuid,
    from: Uuid,
    m: &NoteMove<'_>,
    events: &[String],
    human_kid: &str,
    hlc: Hlc,
) -> anyhow::Result<EventBody> {
    let (from_s, to_s) = (from.to_string(), m.to.to_string());
    let a = ReattributionAssertion {
        from: &from_s,
        to: &to_s,
        events,
        reason: m.reason,
        basis: m.basis,
        needs: 0,
    };
    let payload = reattribution_assertion_body(&a)?;
    Ok(EventBody {
        event_id: event_id.to_string(),
        // Filed under the chart the note leaves: the move is a fact about that chart's record
        // (its standing "removed to another chart" slip), and the floor checks it is so.
        patient_id: from_s.clone(),
        event_type: REATTRIBUTE_EVENT_TYPE.into(),
        schema_version: format!("{REATTRIBUTE_EVENT_TYPE}/1"),
        hlc,
        t_effective: None,
        signer_key_id: human_kid.into(),
        // ADR-0051: the mover both signs and attests; responsibility is held by them.
        contributors: serde_json::json!([
            {"actor_id": human_kid, "role": "attested",
             "responsibility": {"held_by": human_kid}}
        ]),
        plaintext_twin: Some(render_reattribution_twin(&a)),
        payload,
        attachments: vec![],
        clock_grade: cairn_event::ClockGrade::SelfAsserted,
        safety: None,
    })
}

/// Move the note `m.root`, with its addenda and their vouches, to `m.to`, as `mover`.
///
/// Errors: the note is not held here (no chart to move it from), or the floor refused the move
/// (its message names why: a missing part, a part someone else signed, the window, ...). Either
/// way the transaction rolls back and nothing moves.
pub async fn move_note(
    client: &mut tokio_postgres::Client,
    mover: &Reviewer<'_>,
    node_origin: &str,
    m: &NoteMove<'_>,
) -> anyhow::Result<Moved> {
    let tx = client
        .transaction()
        .await
        .map_err(|e| LocalDbFault::new("opening the move's transaction", e))?;
    // The note's chart NOW (after any earlier move) and its whole statement, in one read.
    let row = tx
        .query_opt(
            "SELECT cairn_effective_chart(el)::text, \
                    array(SELECT x::text FROM unnest(cairn_note_statement(el.event_id)) x) \
               FROM event_log el \
              WHERE el.event_id = $1::text::uuid AND el.event_type = 'clinical.note.asserted'",
            &[&m.root.to_string()],
        )
        .await
        .map_err(|e| LocalDbFault::new("reading the note to move", e))?;
    let Some(row) = row else {
        anyhow::bail!("note {} is not held on this node", m.root);
    };
    let from: Uuid = row.get::<_, String>(0).parse()?;
    let events: Vec<String> = row.get(1);
    anyhow::ensure!(
        !events.is_empty(),
        "note {} cannot be read on this node, so it cannot be moved",
        m.root
    );

    let event_id = submit_move(&tx, mover, node_origin, from, m.to, m, &events).await?;
    // A commit the server never answered may have landed (#814): `commit_failure` marks it so,
    // naming the event, and the caller must re-read before moving again, never report "failed".
    tx.commit().await.map_err(|e| {
        let fault = anyhow::Error::new(LocalDbFault::new("committing the move", e));
        crate::db_diagnosis::commit_failure(event_id, fault)
    })?;

    let mut events: Vec<Uuid> = events.iter().map(|s| s.parse()).collect::<Result<_, _>>()?;
    events.sort();
    Ok(Moved {
        event_id,
        from,
        events,
    })
}

/// Sign, attest and submit one reattribution of exactly `events` from `from` to `to`, inside the
/// caller's transaction. [`move_note`] computes the set; this takes it as given, so the floor's
/// refusal of a set that is not one whole note can be exercised (and so a later slice can move
/// another kind of statement). `m.root` is not read here; `m.to` must equal `to`.
pub async fn submit_move(
    tx: &tokio_postgres::Transaction<'_>,
    mover: &Reviewer<'_>,
    node_origin: &str,
    from: Uuid,
    to: Uuid,
    m: &NoteMove<'_>,
    events: &[String],
) -> anyhow::Result<Uuid> {
    anyhow::ensure!(m.to == to, "the move names two destinations");
    let hlc = crate::db::next_hlc(tx, node_origin).await?;
    let event_id = Uuid::now_v7();
    let body = reattribution_body(event_id, from, m, events, mover.human_kid, hlc)?;
    let signed = sign(&body, mover.human_sk)?;
    let ca = event_address(&signed.signed_bytes);
    let token = sign_attestation(&ca, mover.human_kid, "attested", mover.human_sk)?;
    let attester_vk = mover.human_sk.verifying_key().to_bytes().to_vec();
    tx.execute(
        "SELECT submit_event($1,$2,$3)",
        &[&signed.signed_bytes, &token, &attester_vk],
    )
    .await
    .map_err(|e| LocalDbFault::new("submitting the move through the floor", e))?;
    Ok(event_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_body_is_filed_under_the_source_chart_and_needs_no_countersignature() {
        let (from, to) = (Uuid::now_v7(), Uuid::now_v7());
        let m = NoteMove {
            root: Uuid::now_v7(),
            to,
            reason: "wrong patient's folder",
            basis: Basis::Misfiled,
        };
        let events = vec![m.root.to_string()];
        let hlc = Hlc {
            wall: 1,
            counter: 0,
            node_origin: "n".into(),
        };
        let b = reattribution_body(Uuid::now_v7(), from, &m, &events, "kid", hlc).unwrap();
        assert_eq!(b.patient_id, from.to_string());
        assert_eq!(b.payload["from"], from.to_string());
        assert_eq!(b.payload["to"], to.to_string());
        assert_eq!(b.payload["needs"], 0);
        assert_eq!(b.event_type, "identity.reattribute.asserted");
        assert_eq!(b.contributors[0]["responsibility"]["held_by"], "kid");
        assert!(b.plaintext_twin.unwrap().contains("wrong patient's folder"));
    }
}
