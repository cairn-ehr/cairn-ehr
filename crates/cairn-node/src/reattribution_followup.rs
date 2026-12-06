//! Reattribution slice 3 (#1219; ADR-0118/0119): a move that needs a countersignature waits, and
//! this module is what a clinician without the window uses to finish or abandon it, or to see
//! what is waiting.
//!
//! On paper: a sheet taken out of one folder and clipped, unfiled, to a "to be moved" slip until
//! a second person initials it (countersign) or the first person tears the slip up (withdraw).
//! Here the slip is a pending `identity.reattribute.asserted` and the initials are one more
//! signed, human-attested event naming it. Nothing moves until the countersign lands.
//!
//! This module never judges who may countersign or withdraw: the database door (db/094) does,
//! and its refusal reaches the caller in its own words. It only reads the move, builds the
//! follow-up's body (pure parts live in `cairn_event::reattribution_followup`), signs, attests
//! and submits through `submit_event`, exactly as [`crate::reattribution::submit_move`] does.

use crate::chart_link::Reviewer;
use crate::db_diagnosis::LocalDbFault;
use cairn_event::reattribution_followup::{
    reattribution_followup_body, render_followup_twin, FollowUp, ReattributionFollowUp,
};
use cairn_event::{event_address, sign, sign_attestation, ClockGrade, EventBody, Hlc};
use uuid::Uuid;

/// What a move says, read so the clinician sees what a follow-up acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveInfo {
    pub from: Uuid,
    pub to: Uuid,
    pub mover_key: String,
    pub basis: String,
    pub reason: String,
    pub events: Vec<Uuid>,
    /// The move's `dose_received_by` word as stored (slice 4b): who the mover states received a
    /// dose the moved line records as given. `None` when the move does not carry the key (or
    /// carries JSON null). Kept a string, never parsed: a peer may send a word this build does not
    /// know, and the countersigner must still see it. Read with `body ->> 'dose_received_by'`,
    /// which never fails: the remote door does not shape the key (db/091 section 2), so a peer's
    /// JSON number or object arrives too, and is shown as its JSON text (`1`, `{"a": 1}`).
    pub dose_received_by: Option<String>,
}

/// One move waiting for a countersignature, as `cairn_reattribution_pending` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingMove {
    pub move_id: Uuid,
    pub from: Uuid,
    pub to: Uuid,
    pub mover_key: String,
    pub recorded_at: String,
    pub basis: String,
    pub reason: String,
    pub events: Vec<Uuid>,
    pub tier3: bool,
    /// As [`MoveInfo::dose_received_by`].
    pub dose_received_by: Option<String>,
}

fn uuids(v: Vec<String>) -> anyhow::Result<Vec<Uuid>> {
    Ok(v.iter().map(|s| s.parse()).collect::<Result<_, _>>()?)
}

/// Read the move `move_id` (any state). Errors if it is not held on this node. A sealed row of
/// the move's type is not a move: no floor read it (db/020), and its body has none of these keys.
pub async fn read_move(client: &tokio_postgres::Client, move_id: Uuid) -> anyhow::Result<MoveInfo> {
    let row = client
        .query_opt(
            "SELECT body ->> 'from', body ->> 'to', signer_key_id, body ->> 'basis', \
                    body ->> 'reason', \
                    array(SELECT x FROM jsonb_array_elements_text(body -> 'events') \
                                        WITH ORDINALITY t(x, i) ORDER BY i), \
                    body ->> 'dose_received_by' \
               FROM event_log \
              WHERE event_id = $1::text::uuid AND event_type = 'identity.reattribute.asserted' \
                AND NOT sealed",
            &[&move_id.to_string()],
        )
        .await
        .map_err(|e| LocalDbFault::new("reading the move", e))?;
    let Some(r) = row else {
        anyhow::bail!("move {move_id} is not held on this node");
    };
    Ok(MoveInfo {
        from: r.get::<_, String>(0).parse()?,
        to: r.get::<_, String>(1).parse()?,
        mover_key: r.get(2),
        basis: r.get(3),
        reason: r.get(4),
        events: uuids(r.get(5))?,
        dose_received_by: r.get(6),
    })
}

/// The signed body of follow-up `f`, filed under `from` (the chart the move leaves: the floor
/// refuses any other). Pure, so the test kits sign exactly what [`submit_followup`] signs, and
/// the `schema_version` (a join key no floor checks, §3.13) is pinned by a test below.
pub fn followup_event_body(
    event_id: Uuid,
    from: Uuid,
    f: &ReattributionFollowUp<'_>,
    human_kid: &str,
    hlc: Hlc,
) -> anyhow::Result<EventBody> {
    Ok(EventBody {
        event_id: event_id.to_string(),
        patient_id: from.to_string(),
        event_type: f.kind.event_type().into(),
        schema_version: format!("{}/1", f.kind.event_type()),
        hlc,
        t_effective: None,
        signer_key_id: human_kid.into(),
        // ADR-0051: the signer both signs and attests; responsibility is held by them.
        contributors: serde_json::json!([
            {"actor_id": human_kid, "role": "attested",
             "responsibility": {"held_by": human_kid}}
        ]),
        plaintext_twin: Some(render_followup_twin(f)),
        payload: reattribution_followup_body(f)?,
        attachments: vec![],
        clock_grade: ClockGrade::SelfAsserted,
        safety: None,
    })
}

/// Sign, attest and submit one follow-up of `kind` to the move `move_id`, inside the caller's
/// transaction. The follow-up is filed under the move's `from` chart and names the move by id
/// and content address (so the floor can tell it is the move the signer meant).
pub async fn submit_followup(
    tx: &tokio_postgres::Transaction<'_>,
    signer: &Reviewer<'_>,
    node_origin: &str,
    kind: FollowUp,
    move_id: Uuid,
) -> anyhow::Result<Uuid> {
    let row = tx
        .query_opt(
            "SELECT body ->> 'from', encode(content_address, 'hex') FROM event_log \
              WHERE event_id = $1::text::uuid AND event_type = 'identity.reattribute.asserted' \
                AND NOT sealed",
            &[&move_id.to_string()],
        )
        .await
        .map_err(|e| LocalDbFault::new("reading the move to follow up", e))?;
    let Some(row) = row else {
        anyhow::bail!("move {move_id} is not held on this node");
    };
    let (from, address): (String, String) = (row.get(0), row.get(1));
    let id = move_id.hyphenated().to_string();
    let f = ReattributionFollowUp {
        kind,
        reattribution: &id,
        reattribution_address: &address,
    };
    let event_id = Uuid::now_v7();
    let kid = signer.human_kid;
    let hlc = crate::db::next_hlc(tx, node_origin).await?;
    let body = followup_event_body(event_id, from.parse()?, &f, kid, hlc)?;
    let signed = sign(&body, signer.human_sk)?;
    let ca = event_address(&signed.signed_bytes);
    let token = sign_attestation(&ca, kid, "attested", signer.human_sk)?;
    let vk = signer.human_sk.verifying_key().to_bytes().to_vec();
    tx.execute(
        "SELECT submit_event($1,$2,$3)",
        &[&signed.signed_bytes, &token, &vk],
    )
    .await
    .map_err(|e| LocalDbFault::new("submitting the follow-up through the floor", e))?;
    Ok(event_id)
}

/// One transaction around [`submit_followup`]; a refusal rolls back and nothing changes.
async fn follow_up(
    client: &mut tokio_postgres::Client,
    signer: &Reviewer<'_>,
    node_origin: &str,
    kind: FollowUp,
    move_id: Uuid,
) -> anyhow::Result<Uuid> {
    let tx = client
        .transaction()
        .await
        .map_err(|e| LocalDbFault::new("opening the follow-up's transaction", e))?;
    let event_id = submit_followup(&tx, signer, node_origin, kind, move_id).await?;
    // An unanswered commit may have landed (#814): name the event so the caller re-reads.
    tx.commit().await.map_err(|e| {
        let fault = anyhow::Error::new(LocalDbFault::new("committing the follow-up", e));
        crate::db_diagnosis::commit_failure(event_id, fault)
    })?;
    Ok(event_id)
}

/// Countersign the pending move `move_id` as `signer`. Returns the countersign event's id.
pub async fn countersign_move(
    client: &mut tokio_postgres::Client,
    signer: &Reviewer<'_>,
    node_origin: &str,
    move_id: Uuid,
) -> anyhow::Result<Uuid> {
    follow_up(client, signer, node_origin, FollowUp::Countersign, move_id).await
}

/// Withdraw the pending move `move_id` as `signer`. Returns the withdraw event's id.
pub async fn withdraw_move(
    client: &mut tokio_postgres::Client,
    signer: &Reviewer<'_>,
    node_origin: &str,
    move_id: Uuid,
) -> anyhow::Result<Uuid> {
    follow_up(client, signer, node_origin, FollowUp::Withdraw, move_id).await
}

/// The moves waiting for a countersignature, optionally only those touching `chart`. What the
/// mover stated about a given dose is read from the listed move's own body, by its id. Any
/// client, so a caller can read it inside a snapshot with what it draws (the window's tray).
pub async fn pending(
    client: &(impl tokio_postgres::GenericClient + Sync),
    chart: Option<Uuid>,
) -> anyhow::Result<Vec<PendingMove>> {
    let chart = chart.map(|c| c.to_string());
    let rows = client
        .query(
            "SELECT p.move::text, p.from_chart::text, p.to_chart::text, p.mover_key, \
                    p.recorded_at::text, p.basis, p.reason, \
                    array(SELECT x::text FROM unnest(p.events) x), p.tier3, \
                    (SELECT el.body ->> 'dose_received_by' FROM event_log el \
                      WHERE el.event_id = p.move) \
               FROM cairn_reattribution_pending($1::text::uuid) p",
            &[&chart],
        )
        .await
        .map_err(|e| LocalDbFault::new("listing the pending moves", e))?;
    rows.iter()
        .map(|r| {
            Ok(PendingMove {
                move_id: r.get::<_, String>(0).parse()?,
                from: r.get::<_, String>(1).parse()?,
                to: r.get::<_, String>(2).parse()?,
                mover_key: r.get(3),
                recorded_at: r.get(4),
                basis: r.get(5),
                reason: r.get(6),
                events: uuids(r.get(7))?,
                tier3: r.get(8),
                dose_received_by: r.get(9),
            })
        })
        .collect()
}

/// Of `moves`, those IN EFFECT on this node with no countersignature that counts (db/093's
/// `cairn_reattribution_in_effect_uncounted`: an older build applied it at once, #1265, or a late
/// actor link made its countersigner the mover's own actor, #1267), each mapped to whether a
/// countersign names it. `reattribution-pending` flags these rows: the rule lists them as
/// waiting, yet their statements already read on the destination chart.
///
/// A query of its own, not a column of [`pending`]: that read is shared with the window's tray,
/// and the predicate is not window-facing. So this runs on the database owner's connection only.
pub async fn uncounted(
    client: &(impl tokio_postgres::GenericClient + Sync),
    moves: &[Uuid],
) -> anyhow::Result<std::collections::HashMap<Uuid, bool>> {
    let ids: Vec<String> = moves.iter().map(Uuid::to_string).collect();
    let rows = client
        .query(
            "SELECT m.event_id::text, \
                    EXISTS (SELECT 1 FROM cairn_reattribution_naming_countersigns(m)) \
               FROM event_log m \
              WHERE m.event_id = ANY ($1::text[]::uuid[]) \
                AND m.event_type = 'identity.reattribute.asserted' AND NOT m.sealed \
                AND cairn_reattribution_in_effect_uncounted(m)",
            &[&ids],
        )
        .await
        .map_err(|e| LocalDbFault::new("reading which moves are in effect uncounted", e))?;
    rows.iter()
        .map(|r| Ok((r.get::<_, String>(0).parse()?, r.get(1))))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_follow_up_body_is_filed_under_the_moves_chart_at_schema_version_1() {
        let (from, id) = (Uuid::now_v7(), Uuid::now_v7().to_string());
        let address = format!("1220{}", "ab".repeat(32));
        for (kind, version) in [
            (
                FollowUp::Countersign,
                "identity.reattribute-countersign.asserted/1",
            ),
            (
                FollowUp::Withdraw,
                "identity.reattribute-withdraw.asserted/1",
            ),
        ] {
            let f = ReattributionFollowUp {
                kind,
                reattribution: &id,
                reattribution_address: &address,
            };
            let hlc = Hlc {
                wall: 1,
                counter: 0,
                node_origin: "n".into(),
            };
            let b = followup_event_body(Uuid::now_v7(), from, &f, "kid", hlc).unwrap();
            assert_eq!(b.schema_version, version);
            assert_eq!(b.patient_id, from.to_string());
            assert_eq!(b.signer_key_id, "kid");
            assert_eq!(b.contributors[0]["responsibility"]["held_by"], "kid");
            assert_eq!(b.payload["reattribution"], id);
            assert_eq!(b.payload["reattribution_address"], address);
        }
    }
}
