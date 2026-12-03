//! Move a misfiled statement, whole, to the right chart (§5.5 reattribution; ADR-0118).
//!
//! On paper: a sheet filed in the wrong folder is taken out, filed in the right one, and a slip
//! is left where it was. Here the "sheet" is a whole statement (a note with its addenda and the
//! signatures on them, an allergy line, a "no known allergies" statement, a demographic entry:
//! `cairn_statement_of` in db/095), and the move is ONE signed, human-attested
//! `identity.reattribute.asserted` event. Nothing in `event_log` changes: db/091's applier writes
//! an overlay, and every projection then reads the statement under the new chart.
//!
//! Flow of [`move_statement`]: in one transaction, read the event's current chart and its
//! statement (its closed set) from the database (the same function the floor checks the set
//! against, so the two cannot disagree), build the body (pure: [`reattribution_body`]), sign and
//! attest it with the mover's key, and submit it through the 3-argument `submit_event` door. The
//! floor (db/091) decides whether this move may be made by this person now; this module never
//! second-guesses it, and its refusal reaches the caller in the floor's own words.
//!
//! Identity events are CLEAR (db/005 refuses a sealed non-clinical body), so there is no seal
//! step: the same path as `chart_link`'s human judgement.

use crate::chart_link::Reviewer;
use crate::db_diagnosis::LocalDbFault;
use cairn_event::reattribution::{
    reattribution_assertion_body, render_reattribution_twin, Basis, DoseReceivedBy,
    ReattributionAssertion, REATTRIBUTE_EVENT_TYPE,
};
use cairn_event::{event_address, sign, sign_attestation, EventBody, Hlc};
use uuid::Uuid;

/// What the clinician asks for: move the whole statement `event` belongs to (any member of it
/// names it) to chart `to`, for `reason`.
#[derive(Debug, Clone)]
pub struct StatementMove<'a> {
    pub event: Uuid,
    pub to: Uuid,
    pub reason: &'a str,
    pub basis: Basis,
    /// Who received a dose the moved medication line records as given (db/096 refuses a line
    /// holding a standing given dose unless this says `Destination`); `None` states nothing.
    pub dose_received_by: Option<DoseReceivedBy>,
}

/// A move the floor admitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    /// The reattribution event.
    pub event_id: Uuid,
    /// The chart the statement read under before the move.
    pub from: Uuid,
    /// The type of the event the clinician named (`StatementMove::event`), so the caller can
    /// say what moved: a note part is a note; anything else is the statement of that event.
    pub event_type: String,
    /// Every event moved (or, when `needs` is 1, that WILL move once countersigned), sorted.
    pub events: Vec<Uuid>,
    /// 1 when the move waits for a countersignature (nothing has moved), else 0.
    pub needs: u8,
    /// Why it waits (empty when `needs` is 0), in the database's words.
    pub reasons: Vec<String>,
}

/// What the database says the move needs, and why (`cairn_reattribution_needs`, db/094).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Needs {
    pub needs: u8,
    pub reasons: Vec<String>,
}

/// The signed body of a reattribution. Pure. `needs` is what the move states: the floor refuses a
/// move that states fewer than the rules compute (`cairn_reattribution_needs`).
pub fn reattribution_body(
    event_id: Uuid,
    from: Uuid,
    m: &StatementMove<'_>,
    events: &[String],
    needs: u8,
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
        needs,
        dose_received_by: m.dose_received_by,
    };
    let payload = reattribution_assertion_body(&a)?;
    Ok(EventBody {
        event_id: event_id.to_string(),
        // Filed under the chart the statement leaves: the move is a fact about that chart's record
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

/// Move the whole statement `m.event` belongs to (any member names it), to `m.to`, as `mover`.
///
/// Errors: the event is not held here (no chart to move it from), it is of a kind this build does
/// not move or cannot be read here (empty statement), or the floor refused the move (its message
/// names why: a missing part, a part someone else signed, the window, ...). Either way the
/// transaction rolls back and nothing moves.
pub async fn move_statement(
    client: &mut tokio_postgres::Client,
    mover: &Reviewer<'_>,
    node_origin: &str,
    m: &StatementMove<'_>,
) -> anyhow::Result<Moved> {
    let tx = client
        .transaction()
        .await
        .map_err(|e| LocalDbFault::new("opening the move's transaction", e))?;
    // The event's chart NOW (after any earlier move), its whole statement and its type, in one
    // read. The statement is db/095's definition, the one the floor checks the set against; an
    // empty one means "not movable here" and the door refuses it too, so this read is only a
    // convenience. It goes through db/097's definer, not the two functions this read used to call
    // (`cairn_effective_chart`, `cairn_statement_of`), which the window's login may execute
    // neither of, so the window moves by this same path as the CLI.
    let row = tx
        .query_opt(
            "SELECT chart::text, array(SELECT x::text FROM unnest(events) x), event_type \
               FROM cairn_reattribution_statement($1::text::uuid)",
            &[&m.event.to_string()],
        )
        .await
        .map_err(|e| LocalDbFault::new("reading the statement to move", e))?;
    let Some(row) = row else {
        anyhow::bail!("event {} is not held on this node", m.event);
    };
    let from: Uuid = row.get::<_, String>(0).parse()?;
    let events: Vec<String> = row.get(1);
    let event_type: String = row.get(2);
    anyhow::ensure!(
        !events.is_empty(),
        "event {} cannot be moved in this build, or it or the statement it belongs to cannot be read on this node",
        m.event
    );

    let (event_id, needs) = submit_move(&tx, mover, node_origin, from, m.to, m, &events).await?;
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
        event_type,
        events,
        needs: needs.needs,
        reasons: needs.reasons,
    })
}

/// Ask the database whether the move `probe` (a body stating any `needs`) needs a countersignature,
/// and why. Read in the move's own transaction, just before signing, so what the body states is
/// what the floor will compute (it recomputes and refuses a lower statement).
async fn needs_of(
    tx: &tokio_postgres::Transaction<'_>,
    probe: &EventBody,
    from: Uuid,
    to: Uuid,
    events: &[String],
) -> anyhow::Result<Needs> {
    let b = serde_json::to_string(probe)?;
    let ids = events.to_vec();
    let row = tx
        .query_one(
            "SELECT cairn_reattribution_needs($1::text::jsonb, $2::text::uuid, $3::text::uuid, \
                    $4::text[]::uuid[])::text",
            &[&b, &from.to_string(), &to.to_string(), &ids],
        )
        .await
        .map_err(|e| LocalDbFault::new("asking what the move needs", e))?;
    let v: serde_json::Value = serde_json::from_str(&row.get::<_, String>(0))?;
    Ok(Needs {
        // No default: a missing `needs` read as 0 would state "no countersignature needed".
        needs: u8::try_from(v["needs"].as_u64().ok_or_else(|| {
            anyhow::anyhow!("cairn_reattribution_needs returned no `needs`: {v}")
        })?)?,
        reasons: v["reasons"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default(),
    })
}

/// Sign, attest and submit one reattribution of exactly `events` from `from` to `to`, inside the
/// caller's transaction. [`move_statement`] computes the set; this takes it as given, so the floor's
/// refusal of a set that is not one whole statement can be exercised (and so a later slice can move
/// another kind of statement). `m.event` is not read here; `m.to` must equal `to`. Returns the
/// event's id and the needs it stated.
pub async fn submit_move(
    tx: &tokio_postgres::Transaction<'_>,
    mover: &Reviewer<'_>,
    node_origin: &str,
    from: Uuid,
    to: Uuid,
    m: &StatementMove<'_>,
    events: &[String],
) -> anyhow::Result<(Uuid, Needs)> {
    anyhow::ensure!(m.to == to, "the move names two destinations");
    let hlc = crate::db::next_hlc(tx, node_origin).await?;
    let event_id = Uuid::now_v7();
    let probe = reattribution_body(event_id, from, m, events, 0, mover.human_kid, hlc.clone())?;
    let needs = needs_of(tx, &probe, from, to, events).await?;
    let body = reattribution_body(event_id, from, m, events, needs.needs, mover.human_kid, hlc)?;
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
    Ok((event_id, needs))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_body_is_filed_under_the_source_chart_and_carries_the_needs_it_is_given() {
        let (from, to) = (Uuid::now_v7(), Uuid::now_v7());
        let m = StatementMove {
            event: Uuid::now_v7(),
            to,
            reason: "wrong patient's folder",
            basis: Basis::Misfiled,
            dose_received_by: Some(DoseReceivedBy::Destination),
        };
        let events = vec![m.event.to_string()];
        let hlc = Hlc {
            wall: 1,
            counter: 0,
            node_origin: "n".into(),
        };
        let b = reattribution_body(Uuid::now_v7(), from, &m, &events, 1, "kid", hlc).unwrap();
        assert_eq!(b.patient_id, from.to_string());
        assert_eq!(b.payload["from"], from.to_string());
        assert_eq!(b.payload["to"], to.to_string());
        assert_eq!(b.payload["needs"], 1);
        assert_eq!(b.event_type, "identity.reattribute.asserted");
        assert_eq!(b.contributors[0]["responsibility"]["held_by"], "kid");
        assert_eq!(b.payload["dose_received_by"], "destination");
        let twin = b.plaintext_twin.unwrap();
        assert!(twin.contains("wrong patient's folder"));
        assert!(
            twin.contains("the patient on the destination chart"),
            "{twin}"
        );
    }
}
