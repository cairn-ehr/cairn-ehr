//! §5.2/§5.7 C2b — auto-apply of the matcher's `auto_candidate` band. Sibling of
//! `apply_proposal.rs` (the human-accepted C2 seam). Here the MATCHER authors the link
//! un-attested (contributor role `suggested`, no `responsibility`), so `submit_event`
//! requires NO attestation token (db/018: an identity link is additive +
//! targets_other_author=FALSE). Recallability comes for free: the matcher is a real
//! per-epoch `agent` actor (see `matcher_actor.rs`), so the db/006 recall surface can
//! recall a bad config's auto-links precisely.
//!
//! Split: pure body/provenance assembly (unit-tested, no DB) + IO functions — one
//! proposal (`apply_auto_candidate`) and the batch driver (`apply_auto_candidates`).

use crate::db_diagnosis::{operator_chain, LocalDbFault};
use crate::duplicate_review::{Band, DISPUTED_SQL};
use crate::matcher_actor::resolve_matcher_actor;
use cairn_event::identity::{link_assertion_body, render_link_twin, LinkAssertion};
use cairn_event::{event_address, sign, EventBody, Hlc, SigningKey};
use std::collections::HashMap;
use std::path::Path;
use tokio_postgres::Client;
use uuid::Uuid;

/// schema_version for a link event (mirrors the C1/C2 convention).
const LINK_SCHEMA_VERSION: &str = "identity.link/1";

/// Compose the §4.1 provenance for a matcher-AUTO-applied link. Distinct from C2's
/// `matcher:{v} accepted-by:{kid}`: there is NO human, so it reads `matcher:{v} auto` —
/// legible that the link was applied by the matcher alone (no human vouched).
pub fn compose_auto_provenance(matcher_version: &str) -> String {
    format!("matcher:{matcher_version} auto")
}

/// Assemble the un-attested `identity.link.asserted` EventBody the matcher will sign.
/// Pure: `event_id` is supplied by the caller (deterministic/testable). `low`/`high` are
/// the canonical pair (low < high); subject_a := low. The SOLE contributor is the matcher
/// with role `suggested` (ADR-0028 contributory, non-bearing) and NO `responsibility` key
/// — this keeps the event off the db/005 attestation gate.
pub fn build_suggested_link_body(
    event_id: Uuid,
    low: Uuid,
    high: Uuid,
    provenance: &str,
    confidence: Option<&str>,
    matcher_kid: &str,
    hlc: Hlc,
) -> EventBody {
    let low_s = low.to_string();
    let high_s = high.to_string();
    let la = LinkAssertion {
        subject_a: &low_s,
        subject_b: &high_s,
        provenance,
        confidence,
    };
    EventBody {
        event_id: event_id.to_string(),
        patient_id: low_s.clone(), // C1 convention: an identity event is "about" subject_a
        event_type: "identity.link.asserted".into(),
        schema_version: LINK_SCHEMA_VERSION.into(),
        hlc,
        t_effective: None,
        signer_key_id: matcher_kid.into(),
        // Authorship present (the matcher suggested the link), accountability ABSENT (no
        // `responsibility`) — principle 10 on the auto path. No responsibility ->
        // submit_event demands no attestation.
        contributors: serde_json::json!([
            {"actor_id": matcher_kid, "role": "suggested"}
        ]),
        payload: link_assertion_body(&la),
        attachments: vec![],
        plaintext_twin: Some(render_link_twin(&la)),
        clock_grade: cairn_event::ClockGrade::SelfAsserted,
        safety: None,
    }
}

/// The result of attempting to auto-apply one proposal.
pub enum AutoOutcome {
    /// A link event was appended; carries its event_id.
    Applied(Uuid),
    /// A veto appeared since propose; the proposal was kicked to human `review`.
    VetoedToReview,
    /// A human has already judged the pair — a standing ATTESTED `patient_link` row, which
    /// any matcher link loses to (ADR-0076 decision 5) — so nothing was written. `state` is
    /// that judgement (`link` or `unlink`). Its own variant, not a [`AutoOutcome::Skipped`],
    /// because the proposal stays `pending` and is met again on every run (#700): the
    /// operator's summary must be able to show it apart from a benign skip.
    AlreadyJudged { state: String },
    /// Another writer's UN-attested `unlink` stands for the pair (ADR-0078 decision 2, #741):
    /// "different people", unconfirmed. A matcher link would overrule it by HLC order — one
    /// machine overruling another — so the proposal went to human `review` and nothing was
    /// written. The worklist and banner show the dispute.
    DisputedToReview,
    /// One of the two charts changed after the matcher scored the pair, and the matcher
    /// worker has not re-scored it yet (a re-check notice still waits in db/056's
    /// `match_pending`). The proposal's band describes the charts as they WERE, so linking on
    /// it would act on a stale score (#763). Nothing was written; the proposal stays
    /// `pending` and is met again once the worker has re-scored it. Its own variant, not a
    /// [`AutoOutcome::Skipped`]: if the worker is down the same pairs return on every run,
    /// and the operator's summary must show that.
    AwaitingRecheck,
    /// Not eligible (not auto_candidate, not pending, absent), or the matcher link was
    /// outranked once submitted and rolled back; nothing changed. Carries the reason.
    Skipped(String),
}

/// Apply ONE proposal: read it `FOR UPDATE`, require band='auto_candidate' AND
/// status='pending', skip a pair a human has already judged (an attested `patient_link` row,
/// which any matcher link loses to), send a pair another writer unlinked without a clinician's
/// confirmation to `review` (ADR-0078), RE-CHECK the db/016 veto (any severity) — a veto that
/// appeared since propose kicks the pair to human `review` instead of auto-linking — leave a
/// pair alone while a re-check of either chart is still queued (its score may be stale, #763),
/// else build and sign an un-attested link with the matcher's key, submit it through the 1-arg
/// `submit_event` door, CONFIRM it is now the pair's standing winner (rolling back if it was
/// outranked), and mark the proposal 'auto_applied'. All in ONE transaction: any rejection
/// rolls back, so no event is written and the proposal stays 'pending' to retry (atomicity =
/// idempotency).
///
/// The pair may be passed in either order; it is canonicalized to `(least, greatest)` to
/// match match_proposal's `CHECK (patient_low < patient_high)`.
pub async fn apply_auto_candidate(
    client: &mut Client,
    low: Uuid,
    high: Uuid,
    matcher_sk: &SigningKey,
    matcher_kid: &str,
    hlc: Hlc,
) -> anyhow::Result<AutoOutcome> {
    let (low, high) = if low <= high {
        (low, high)
    } else {
        (high, low)
    };
    let (low_s, high_s) = (low.to_string(), high.to_string());
    // Every postgres call in this function names the operation it was performing, so a
    // failure on the §5.7 auto-apply ceremony says which step met the database and with
    // what SQLSTATE (#477). `LocalDbFault` renders legibly AND keeps the
    // `tokio_postgres::Error` reachable as `source()`.
    let tx = client
        .transaction()
        .await
        .map_err(|e| LocalDbFault::new("opening the auto-apply transaction", e))?;

    // 1. Lock the row; require it is an auto_candidate still awaiting disposition.
    let row = tx
        .query_opt(
            "SELECT band, status, score_total, matcher_version FROM match_proposal \
             WHERE patient_low=$1::text::uuid AND patient_high=$2::text::uuid FOR UPDATE",
            &[&low_s, &high_s],
        )
        .await
        .map_err(|e| LocalDbFault::new("locking the match proposal", e))?;
    let Some(row) = row else {
        return Ok(AutoOutcome::Skipped("no proposal for the pair".into()));
    };
    let band: String = row.get(0);
    let status: String = row.get(1);
    let score: f64 = row.get(2);
    let matcher_version: String = row.get(3);
    if !Band::parse(&band).is_strong() || status != "pending" {
        return Ok(AutoOutcome::Skipped(format!(
            "band='{band}' status='{status}' — not an actionable auto_candidate"
        )));
    }

    // 2. A HUMAN has already judged this pair (ADR-0076 decision 5, R2a). An attested
    //    link or unlink outranks any un-attested one in db/018's `patient_link`, so the
    //    matcher link built below would be admitted and then LOSE — changing nothing.
    //    Marking the proposal `auto_applied`, with `applied_event_id` naming that losing
    //    event, and counting it "applied" would be a precise untruth (principle 4) in the
    //    table the duplicate worklist reads. So write nothing: no event, no status change.
    //    (The proposal stays `pending` and is met again on every run — #700; the human's
    //    judgement, whether it arrived from a peer or was made here before the matcher
    //    proposed the pair, is what stands.)
    //
    //    BEFORE the veto re-check below, deliberately: a human who linked two charts that
    //    now trip a veto has already made the decision a veto forces, so kicking the pair
    //    to `review` would ask a clinician again.
    let judged: Option<String> = tx
        .query_opt(
            "SELECT state FROM patient_link \
             WHERE low=$1::text::uuid AND high=$2::text::uuid AND attested",
            &[&low_s, &high_s],
        )
        .await
        .map_err(|e| LocalDbFault::new("reading whether a human already judged the pair", e))?
        .map(|r| r.get(0));
    if let Some(state) = judged {
        return Ok(AutoOutcome::AlreadyJudged { state });
    }

    // 2b. ANOTHER WRITER says "different people", without a clinician's confirmation (ADR-0078
    //     decision 2). Step 2 returned for any ATTESTED row, so a row left here is un-attested.
    //     Linking over it would decide between two machine assertions by HLC; a human decides
    //     instead. Same move as a veto: to `review`, no event.
    //     `DISPUTED_SQL` is evaluated over the row locked in step 1 — the ONE spelling of
    //     "disputed" the banner and worklist show, so what auto-apply refuses to link over is
    //     exactly what a clinician is shown as a dispute.
    let disputed: bool = tx
        .query_one(
            &format!(
                "SELECT {DISPUTED_SQL} FROM match_proposal \
                  WHERE patient_low=$1::text::uuid AND patient_high=$2::text::uuid"
            ),
            &[&low_s, &high_s],
        )
        .await
        .map_err(|e| LocalDbFault::new("reading whether another writer unlinked the pair", e))?
        .get(0);
    if disputed {
        tx.execute(
            "UPDATE match_proposal SET status='review', updated_at=clock_timestamp() \
             WHERE patient_low=$1::text::uuid AND patient_high=$2::text::uuid",
            &[&low_s, &high_s],
        )
        .await
        .map_err(|e| LocalDbFault::new("sending a disputed pair to human review", e))?;
        tx.commit()
            .await
            .map_err(|e| LocalDbFault::new("committing the dispute-to-review update", e))?;
        return Ok(AutoOutcome::DisputedToReview);
    }

    // 3. Re-check the veto floor (no human backstop on this path). ANY veto (hard_veto or
    //    degrade_hold) forbids an auto-link — mirrors banding.py. A since-vetoed pair is
    //    kicked to a human, never auto-linked over.
    let vetoed: bool = tx
        .query_one(
            "SELECT EXISTS(SELECT 1 FROM cairn_match_veto($1::text::uuid, $2::text::uuid))",
            &[&low_s, &high_s],
        )
        .await
        .map_err(|e| LocalDbFault::new("re-checking the db/016 veto floor", e))?
        .get(0);
    if vetoed {
        tx.execute(
            "UPDATE match_proposal SET status='review', updated_at=clock_timestamp() \
             WHERE patient_low=$1::text::uuid AND patient_high=$2::text::uuid",
            &[&low_s, &high_s],
        )
        .await
        .map_err(|e| LocalDbFault::new("kicking a vetoed pair to human review", e))?;
        tx.commit()
            .await
            .map_err(|e| LocalDbFault::new("committing the veto-to-review update", e))?;
        return Ok(AutoOutcome::VetoedToReview);
    }

    // 3b. Is the score still current? (#763) Every change to a matcher input on a chart (a
    //     name, DOB, sex, identifier, identity state, or a link/unlink naming it — #755, which
    //     includes a link an earlier pair of this same run wrote) queues a re-check notice in
    //     db/056's `match_pending`, and the worker deletes it only once it has re-scored the
    //     chart — which re-bands or retracts this very proposal. So while a notice for EITHER chart
    //     is still queued, the band read in step 1 may describe charts that no longer look
    //     that way: a clerk may since have committed a DOB the matcher would now grade NEAR
    //     or DISAGREE, neither of which may auto-link (ADR-0079). The same holds after a
    //     matcher upgrade: the new worker's first run queues every chart. Write nothing and
    //     leave the proposal `pending`; a later run acts on the fresh score.
    //
    //     Placed AFTER steps 2–3 on purpose: those decide on what is true NOW (a standing
    //     human judgement, a dispute, a veto), not on the score, so they stay right even
    //     over a stale score. Only the link below trusts the score, so only it waits.
    //
    //     A notice committed by a concurrent edit after this read is not seen; that is the
    //     same as the edit landing just after this run, and the worker's re-score then
    //     meets a linked pair as any later edit would. The gap this closes is the long one:
    //     a worker that is down, backlogged or mid-sweep.
    let recheck_queued: bool = tx
        .query_one(
            "SELECT EXISTS(SELECT 1 FROM match_pending \
              WHERE patient_id IN ($1::text::uuid, $2::text::uuid))",
            &[&low_s, &high_s],
        )
        .await
        .map_err(|e| LocalDbFault::new("reading whether a duplicate re-check is still queued", e))?
        .get(0);
    if recheck_queued {
        return Ok(AutoOutcome::AwaitingRecheck);
    }

    // 4. Build + sign the un-attested matcher link.
    let provenance = compose_auto_provenance(&matcher_version);
    let confidence = format!("{score:.3}");
    let event_id = Uuid::now_v7();
    let body = build_suggested_link_body(
        event_id,
        low,
        high,
        &provenance,
        Some(&confidence),
        matcher_kid,
        hlc,
    );
    let signed = sign(&body, matcher_sk)?;

    // 5. Submit through the 1-arg (un-attested) door. The db/018 identity floor +
    //    patient_link_apply trigger run here.
    tx.execute("SELECT submit_event($1)", &[&signed.signed_bytes])
        .await
        .map_err(|e| LocalDbFault::new("submitting the matcher link through the floor", e))?;

    // 6. Did it take effect? db/018 ADMITS a link that loses the overlay, so the submit
    //    succeeding says nothing about whether it stands. Step 2 cannot see everything
    //    that outranks it: a peer's judgement committed after that read (the race #700
    //    names), or a standing assertion with a later HLC than the one this run was
    //    handed. Marking the proposal `auto_applied` over a losing event is the precise
    //    untruth step 2 exists to prevent — so read the winner back and, if it is not
    //    ours, return WITHOUT committing: the transaction rolls back when it drops, and
    //    the losing link (which would change nothing) is never written.
    let ours = event_address(&signed.signed_bytes);
    match crate::chart_link::standing_link(&tx, low, high).await? {
        Some(w) if w.is(&ours) => {}
        Some(w) if w.attested => return Ok(AutoOutcome::AlreadyJudged { state: w.state }),
        Some(w) => {
            return Ok(AutoOutcome::Skipped(format!(
                "the matcher link for ({low}, {high}) was outranked by a standing {} \
                 assertion once submitted — rolled back, nothing written",
                w.state
            )))
        }
        None => anyhow::bail!(
            "no patient_link row for ({low}, {high}) after submitting a link for it — \
             db/018's applier did not run"
        ),
    }

    // 7. Mark the proposal auto_applied (distinct from C2's human 'applied').
    let event_id_s = event_id.to_string();
    tx.execute(
        "UPDATE match_proposal SET status='auto_applied', applied_event_id=$3::text::uuid, updated_at=clock_timestamp() \
         WHERE patient_low=$1::text::uuid AND patient_high=$2::text::uuid",
        &[&low_s, &high_s, &event_id_s],
    )
    .await
    .map_err(|e| LocalDbFault::new("marking the proposal auto_applied", e))?;

    // The one commit here that writes an event, so the one that is marked (#817); the two
    // review commits above only set a status: a re-run after a lost one skips the row (now
    // `review`) or sends it to review again (still `pending`), both harmless.
    tx.commit()
        .await
        .map_err(|e| LocalDbFault::new("committing the auto-applied link", e))
        .map_err(|e| crate::db_diagnosis::commit_failure(event_id, e.into()))?;
    Ok(AutoOutcome::Applied(event_id))
}

/// Batch outcome counts for the operator's summary line.
#[derive(Default)]
pub struct AutoSummary {
    pub applied: usize,
    pub vetoed_to_review: usize,
    /// Pairs sent to human review because another writer's UN-attested unlink stands
    /// ([`AutoOutcome::DisputedToReview`], ADR-0078).
    pub disputed_to_review: usize,
    /// Pairs a human has already judged ([`AutoOutcome::AlreadyJudged`]). Counted apart
    /// from `skipped` because each stays `pending` and returns on every run (#700) — the
    /// operator sees how many, rather than having them hidden among benign skips.
    pub human_judged: usize,
    /// Pairs left `pending` because a chart changed after it was scored and the matcher
    /// worker has not re-scored it yet ([`AutoOutcome::AwaitingRecheck`], #763). A link
    /// queues its charts too (#755), so a pair sharing a chart with one this run linked is
    /// counted here and linked by a later run. A count that stays up across runs means the
    /// worker is not draining its queue.
    pub awaiting_recheck: usize,
    pub skipped: usize,
    /// Pairs that hit a HARD error (matcher-actor resolve failed, or the apply txn errored).
    /// Kept separate from the benign `skipped` bucket so a systematic failure (a floor
    /// change rejecting every submit, a sealed-but-unopenable key, a revoked epoch) can
    /// never masquerade as a healthy quiet run — the CLI turns any `errored` into a
    /// non-zero exit.
    pub errored: usize,
    /// The pair whose link COMMIT got no ordinary answer, if one did (#823). Not counted in
    /// `errored`: it may have landed. The run stops there — the session is dead or cannot be
    /// trusted with the next pair — so at most one pair is ever here.
    pub outcome_unknown: Option<UnknownOutcome>,
    /// The run stopped because the connection failed somewhere OTHER than a link commit
    /// (#823 review): found closed before a pair, or the pair's HLC tick failed (the tick raises
    /// nothing of its own, db/007, so a failed tick is the session failing). The cause is on
    /// stderr. Usually the pair before died on that connection and is counted in `errored`, but
    /// `errored` can be 0: a connection can close idle between two good pairs. A lost LINK commit
    /// is never this (it is `outcome_unknown`), but a lost review-status commit (veto/dispute →
    /// review) may have landed, which a re-run handles: that proposal is no longer `pending`.
    pub connection_lost: bool,
    /// Pairs left untouched because the run stopped (`outcome_unknown` or `connection_lost`).
    /// `pending` when this run read its worklist, so the next run takes them unless something
    /// else has acted on them since.
    pub not_attempted: usize,
}

/// The pair whose auto-applied link may or may not have been recorded (#823).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownOutcome {
    pub low: Uuid,
    pub high: Uuid,
    /// The link event the lost commit carried.
    pub event_id: Uuid,
}

/// The run's last line when it must not end quietly, or `None` for a clean run. **Pure.**
///
/// The CLI turns `Some` into its error (a non-zero exit, so a cron job notices). An unknown
/// outcome leads (#823): before #823, the next pair's first call failed on the dead connection
/// and the run's last line was a plain "connection closed", which reads as an outage. "Running
/// it again is safe" is true because a link and its proposal's `auto_applied` status commit in
/// ONE transaction ([`apply_auto_candidate`] step 7): a landed link has left the `pending`
/// worklist, and a rolled-back one is still on it.
pub fn run_verdict(s: &AutoSummary) -> Option<String> {
    if let Some(u) = &s.outcome_unknown {
        let mut line = format!(
            "auto-apply stopped after pair ({},{}): whether its link (event {}) was recorded is \
             NOT known — no ordinary answer came back, so the connection could not be trusted \
             with the next pair. {} pair(s) were not attempted. Running auto-apply again is \
             safe: a link that landed has left the pending list and is skipped.",
            u.low, u.high, u.event_id, s.not_attempted
        );
        if s.errored > 0 {
            line.push_str(&format!(
                " {} other pair(s) errored (see stderr above).",
                s.errored
            ));
        }
        return Some(line);
    }
    if s.connection_lost {
        return Some(format!(
            "auto-apply stopped: the connection to the database failed (the cause is on stderr \
             above). {} pair(s) were not attempted and {} pair(s) errored. Running auto-apply \
             again is safe: a pair that did not commit is still pending.",
            s.not_attempted, s.errored
        ));
    }
    (s.errored > 0).then(|| {
        format!(
            "{} pair(s) errored during auto-apply (see stderr above)",
            s.errored
        )
    })
}

/// Session advisory-lock key for the auto-apply ceremony. Two-int form (namespace
/// 0x4341524E = "CARN", slot 2) so it occupies a DIFFERENT lock space from the
/// single-bigint `db::test_serial_guard` and can never collide with it.
const AUTO_APPLY_LOCK_NS: i32 = 0x4341524E;
const AUTO_APPLY_LOCK_SLOT: i32 = 2;

/// Auto-apply EVERY pending auto_candidate proposal. Resolves the matcher actor once per
/// distinct epoch (cached), then applies each pair in its own transaction so one bad pair
/// never rolls back the batch (skip-and-report, mirroring pipeline/sweep.py). The exception is
/// a failed connection or a link commit with no ordinary answer: the run stops there and
/// returns its summary, the rest counted as not attempted ([`AutoSummary::connection_lost`],
/// [`AutoSummary::outcome_unknown`], #823). Owner-run: `resolve_matcher_actor` enrolls actors,
/// which the runtime role may not.
pub async fn apply_auto_candidates(
    client: &mut Client,
    keystore_dir: &Path,
    secret: Option<&str>,
    node_origin: &str,
) -> anyhow::Result<AutoSummary> {
    // Serialize concurrent owner ceremonies. Two apply-auto-candidates runs racing on a
    // brand-new epoch would BOTH see no key file and BOTH mint+enroll it (a TOCTOU on the
    // per-epoch key file -> divergent on-disk keys and duplicate enroll rows). A session
    // advisory lock makes the ceremony single-writer; it auto-releases when this
    // short-lived connection closes.
    let got_lock: bool = client
        .query_one(
            "SELECT pg_try_advisory_lock($1, $2)",
            &[&AUTO_APPLY_LOCK_NS, &AUTO_APPLY_LOCK_SLOT],
        )
        .await
        .map_err(|e| LocalDbFault::new("taking the auto-apply advisory lock", e))?
        .get(0);
    if !got_lock {
        anyhow::bail!(
            "another apply-auto-candidates run holds the auto-apply lock — retry once it \
             finishes (or, after an interrupted run, once the server has closed that run's session)"
        );
    }

    // Run the ceremony body, then release the lock on EVERY exit — success or error
    // (#213: the body's `?` returns previously kept the session lock held, so one failed
    // run on a long-lived owner connection blocked every run on every OTHER session until
    // disconnect — advisory locks stack within one session, so that session's own later
    // runs still get in). Disconnect still releases it as the backstop. The unlock stays
    // non-fatal — the run's own result is what the caller needs — but a failure on a live
    // session is SAID (#488): a statement timeout leaves the lock held, and runs on other
    // sessions would otherwise blame "another run" that has long finished. A closed session
    // is not tried: its lock went with it, and a line saying it "may still be held" would be
    // false.
    let result = ceremony_locked(client, keystore_dir, secret, node_origin).await;
    if client.is_closed() {
        return result;
    }
    if let Err(e) = client
        .execute(
            "SELECT pg_advisory_unlock($1, $2)",
            &[&AUTO_APPLY_LOCK_NS, &AUTO_APPLY_LOCK_SLOT],
        )
        .await
        .map_err(|e| LocalDbFault::new("releasing the auto-apply advisory lock", e))
    {
        eprintln!("{}", unlock_failure_line(&e.into()));
    }
    result
}

/// The operator line for an advisory unlock that failed (#488). **Pure.**
///
/// Said rather than swallowed because the session keeps the lock until it closes: until
/// then a run on any other session bails with "another apply-auto-candidates run holds the
/// lock", and this line is what tells the operator that run was this one.
fn unlock_failure_line(e: &anyhow::Error) -> String {
    format!(
        "auto-apply: {} — the lock may still be held by this session until it closes",
        operator_chain(e)
    )
}

/// The operator line for a pair [`apply_auto_candidate`] skipped (#488). **Pure.**
///
/// Printed for every skip because one reason is alarming: "no proposal" means a row the
/// worklist read as a pending `auto_candidate` was gone when locked. Counted only, it looked
/// like a benign already-dispositioned pair.
fn skipped_line(low: Uuid, high: Uuid, why: &str) -> String {
    format!("auto-apply ({low},{high}) skipped: {why}")
}

/// The operator line for an epoch whose matcher actor could not be resolved. **Pure.**
///
/// # Why `operator_chain` and not `{e}` (issue #477)
///
/// `anyhow`'s plain `Display` prints only the OUTERMOST message. Before this change every
/// postgres call below reached the database with a bare `?`, so the outermost error WAS a
/// `tokio_postgres::Error` — whose own `Display` is the literal string `db error`, and
/// that was the whole content of this line on the §5.7 identity auto-apply ceremony.
///
/// It matters more here than the two words suggest. The caller counts the failure and
/// CONTINUES, so a run where every pair failed for one missing grant looked exactly like a
/// run where every pair failed for a different reason — and this path is the one that
/// links two patient charts together without a human in the loop.
///
/// Both halves of the fix are needed, and it is worth being exact about which does what:
/// `resolve_matcher_actor`'s three registry calls now name their operation, so the
/// outermost `Display` is already legible; `operator_chain` is what keeps that true when a
/// caller adds a context layer, and what still renders a call somebody forgets to name.
fn resolve_failure_line(version: &str, e: &anyhow::Error) -> String {
    format!(
        "auto-apply resolve epoch '{version}': {}",
        operator_chain(e)
    )
}

/// The operator line for one pair whose apply transaction failed. **Pure.**
///
/// [`resolve_failure_line`]'s sibling, and the one that fires once per pair. Same defect,
/// same fix; the pair is named because the summary counts alone cannot say WHICH charts
/// were left unlinked.
///
/// The same exactness applies: `apply_auto_candidate`'s postgres calls are all wrapped, so
/// the outermost `Display` is legible on its own. `operator_chain` earns its place on the
/// paths that are NOT database errors at all — a signing failure, a future unwrapped call —
/// and on any context layer a caller adds above.
fn apply_failure_line(low: Uuid, high: Uuid, e: &anyhow::Error) -> String {
    format!("auto-apply ({low},{high}): {}", operator_chain(e))
}

/// The auto-apply ceremony body. MUST only run under the session advisory lock taken
/// by [`apply_auto_candidates`] — factored out so the lock/unlock bracket wraps every
/// early `?` return here by construction.
async fn ceremony_locked(
    client: &mut Client,
    keystore_dir: &Path,
    secret: Option<&str>,
    node_origin: &str,
) -> anyhow::Result<AutoSummary> {
    // Snapshot the worklist first (a read), then act — so we never hold a cursor across
    // the per-pair transactions.
    let rows = client
        .query(
            "SELECT patient_low::text, patient_high::text, matcher_version \
             FROM match_proposal WHERE band='auto_candidate' AND status='pending' \
             ORDER BY patient_low, patient_high",
            &[],
        )
        .await
        .map_err(|e| LocalDbFault::new("reading the auto-candidate worklist", e))?;

    let mut keys: HashMap<String, (SigningKey, String)> = HashMap::new();
    // Epochs whose resolve already failed this run — so we neither re-resolve nor re-log
    // for every remaining pair of a broken/revoked epoch, but STILL count each affected
    // pair as errored (the operator sees the true blast radius, not one line).
    let mut failed_versions: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut summary = AutoSummary::default();

    let total = rows.len();
    for (at, r) in rows.into_iter().enumerate() {
        // A dead connection refuses every pair left (#823 review): stop with the summary, rather
        // than count each as errored or let a call below end the run as a plain outage.
        if client.is_closed() {
            // Said here, as the pair before may have succeeded and printed nothing.
            eprintln!("auto-apply: the connection to the database closed after {at} pair(s)");
            summary.connection_lost = true;
            summary.not_attempted = total - at;
            break;
        }
        // A bare `?` that cannot fire (#488): these are `uuid` columns read as `::text`, and
        // Postgres's text form of a uuid always parses.
        let low: Uuid = r.get::<_, String>(0).parse()?;
        let high: Uuid = r.get::<_, String>(1).parse()?;
        let version: String = r.get(2);

        if failed_versions.contains(&version) {
            summary.errored += 1;
            continue;
        }

        // Resolve (and cache) the matcher key/actor for this epoch. Enrollment happens
        // BEFORE the event is submitted, so the event's admission-time stamp attributes
        // it 'pinned' to this epoch (db/006), not 'pre-registration'. A resolve FAILURE
        // (sealed key with no secret, or a revoked epoch we refuse to resurrect) must NOT
        // abort the batch — skip this epoch's pairs, count them errored, keep going, so one
        // bad epoch never strands healthy pairs of other epochs (the skip-and-report the
        // doc-comment promises).
        if !keys.contains_key(&version) {
            match resolve_matcher_actor(client, keystore_dir, secret, &version).await {
                Ok(resolved) => {
                    keys.insert(version.clone(), resolved);
                }
                Err(e) => {
                    eprintln!("{}", resolve_failure_line(&version, &e));
                    failed_versions.insert(version.clone());
                    summary.errored += 1;
                    continue;
                }
            }
        }
        // Clone out of the cache so no immutable borrow of `client`/`keys` is held across
        // the `&mut client` apply call below.
        let (sk, kid) = {
            let (sk, kid) = keys.get(&version).unwrap();
            (sk.clone(), kid.clone())
        };

        // Every tick failure stops the run, whether or not the client has noticed its connection
        // close yet (#827 review): the check above can lose that race, and a FATAL answering this
        // very call arrives before the close. `node_hlc_tick` raises nothing of its own (db/007),
        // so a failure here is the session, and it would fail for every pair left.
        let hlc = match crate::db::next_hlc(client, node_origin).await {
            Ok(hlc) => hlc,
            Err(e) => {
                eprintln!("auto-apply: {}", crate::db_diagnosis::operator_chain(&e));
                summary.connection_lost = true;
                summary.not_attempted = total - at;
                break;
            }
        };
        match apply_auto_candidate(client, low, high, &sk, &kid, hlc).await {
            Ok(AutoOutcome::Applied(_)) => summary.applied += 1,
            Ok(AutoOutcome::VetoedToReview) => summary.vetoed_to_review += 1,
            Ok(AutoOutcome::DisputedToReview) => summary.disputed_to_review += 1,
            Ok(AutoOutcome::AlreadyJudged { .. }) => summary.human_judged += 1,
            Ok(AutoOutcome::AwaitingRecheck) => summary.awaiting_recheck += 1,
            Ok(AutoOutcome::Skipped(why)) => {
                eprintln!("{}", skipped_line(low, high, &why));
                summary.skipped += 1;
            }
            Err(e) => {
                // No ordinary answer to the commit (#823): this pair MAY be linked, and the
                // session is dead (or cannot be trusted). Stop here with the summary, rather
                // than let the next pair's first call end the run as a plain outage. The line
                // leaves out the marker's "it may be recorded twice": a re-run cannot double
                // this link, and `run_verdict` says so.
                if let Some(event_id) = crate::db_diagnosis::commit_outcome_unknown_event(&e) {
                    let cause =
                        crate::db_diagnosis::commit_outcome_unknown_cause(&e).unwrap_or_default();
                    eprintln!(
                        "auto-apply ({low},{high}): no ordinary answer to the link's commit: \
                         {cause}"
                    );
                    summary.outcome_unknown = Some(UnknownOutcome {
                        low,
                        high,
                        event_id,
                    });
                    summary.not_attempted = total - at - 1;
                    break;
                }
                eprintln!("{}", apply_failure_line(low, high, &e));
                summary.errored += 1;
            }
        }
    }

    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real `tokio_postgres::Error` with a live `source()`, built with NO database:
    /// `Config`'s own parser is the only way to get one by hand, because `DbError` cannot
    /// be constructed outside `tokio-postgres`. The same fixture `db_diagnosis` uses.
    fn a_real_pg_error() -> tokio_postgres::Error {
        "host=localhost port=not-a-number"
            .parse::<tokio_postgres::Config>()
            .expect_err("a non-numeric port is not a parseable connection string")
    }

    /// Issue #477: both operator lines on the §5.7 auto-apply ceremony said `db error`.
    ///
    /// `apply_auto_candidate` returns `anyhow::Result` and reaches the database with a
    /// bare `?`, so the outermost error IS the `tokio_postgres::Error` — and `anyhow`'s
    /// plain `Display` prints only the outermost message, which is that literal string.
    /// The line then increments `summary.errored` and continues, so a run where EVERY
    /// pair failed for one missing grant is indistinguishable from one where every pair
    /// failed for a different reason.
    #[test]
    fn a_failed_resolve_names_the_epoch_and_the_diagnosis() {
        let e = anyhow::Error::from(a_real_pg_error());
        let line = resolve_failure_line("2026.07.1", &e);

        assert!(line.contains("2026.07.1"), "names the epoch: {line}");
        assert!(
            line.contains("port"),
            "…and the diagnosis, not the kind: {line}"
        );
        assert!(!line.ends_with("db error"), "#477's species: {line}");
        assert!(!line.contains('\n'), "one line per event: {line}");
    }

    /// The sibling line, and the one that fires once per pair.
    #[test]
    fn a_failed_apply_names_the_pair_and_the_diagnosis() {
        let (a, b, _) = ids();
        // The shape production builds since this change: a named operation over the
        // database error, with a caller's context layer on top.
        let e = anyhow::Error::from(LocalDbFault::new(
            "locking the match proposal",
            a_real_pg_error(),
        ))
        .context("auto-applying a matcher link");
        let line = apply_failure_line(a, b, &e);

        assert!(line.contains(&a.to_string()), "names the pair: {line}");
        assert!(line.contains(&b.to_string()), "names the pair: {line}");
        assert!(
            line.contains("locking the match proposal"),
            "…the operation that failed: {line}"
        );
        assert!(line.contains("port"), "…and the diagnosis: {line}");
        assert_eq!(
            line.matches("invalid value for option `port`").count(),
            1,
            "said exactly once: {line}"
        );
    }

    /// #488: a failed unlock is said, not swallowed. It names the operation and the cause, and
    /// says the lock may still be held, so a later "another run holds the lock" on another
    /// session is not read as a run still going.
    #[test]
    fn a_failed_unlock_is_said_with_its_cause_and_what_it_leaves_held() {
        let e = anyhow::Error::from(LocalDbFault::new(
            "releasing the auto-apply advisory lock",
            a_real_pg_error(),
        ));
        let line = unlock_failure_line(&e);
        assert!(
            line.contains("releasing the auto-apply advisory lock"),
            "{line}"
        );
        assert!(line.contains("port"), "the cause: {line}");
        assert!(line.contains("may still be held"), "what it leaves: {line}");
        assert!(!line.contains('\n'), "one line: {line}");
    }

    /// #488: a skipped pair is named with its reason, so "no proposal" (a pending row gone
    /// mid-run) is not hidden in the summary's `skipped` count beside benign skips.
    #[test]
    fn a_skipped_pair_is_named_with_its_reason() {
        let (_, a, b) = ids();
        let line = skipped_line(a, b, "no proposal for the pair");
        assert_eq!(
            line,
            format!("auto-apply ({a},{b}) skipped: no proposal for the pair")
        );
    }

    /// #823: a clean run ends quietly; an errored one keeps its old last line.
    #[test]
    fn a_run_without_an_unknown_outcome_keeps_its_verdict() {
        assert_eq!(run_verdict(&AutoSummary::default()), None);
        let errored = AutoSummary {
            errored: 2,
            ..AutoSummary::default()
        };
        assert_eq!(
            run_verdict(&errored).as_deref(),
            Some("2 pair(s) errored during auto-apply (see stderr above)")
        );
    }

    /// #823: after a pair whose outcome is unknown the run's last line names that pair as NOT
    /// known (never "errored", never a plain outage), counts what was not attempted, and says a
    /// re-run is safe — a landed link left the pending list in the same transaction.
    #[test]
    fn a_run_stopped_by_an_unknown_outcome_names_the_pair_and_says_a_rerun_is_safe() {
        let (event_id, low, high) = ids();
        let stopped = AutoSummary {
            applied: 1,
            not_attempted: 3,
            outcome_unknown: Some(UnknownOutcome {
                low,
                high,
                event_id,
            }),
            ..AutoSummary::default()
        };
        let line = run_verdict(&stopped).expect("a stopped run is not a quiet one");
        assert!(
            line.contains(&format!("({low},{high})")),
            "the pair: {line}"
        );
        assert!(line.contains(&event_id.to_string()), "its event: {line}");
        assert!(line.contains("NOT known"), "{line}");
        assert!(line.contains("3 pair(s) were not attempted"), "{line}");
        assert!(line.contains("again is safe"), "{line}");
        assert!(!line.contains("errored"), "nothing errored: {line}");

        // Errors before the stop are still counted, beside it.
        let both = AutoSummary {
            errored: 1,
            ..stopped
        };
        let line = run_verdict(&both).unwrap();
        assert!(line.contains("NOT known"), "{line}");
        assert!(line.contains("1 other pair(s) errored"), "{line}");
    }

    /// #823 review: a connection that died anywhere else (a statement, an unmarked commit, a
    /// transaction that would not open) stops the run too, with its summary and the same "safe to
    /// run again" — a pair that did not commit is still pending.
    #[test]
    fn a_run_stopped_by_a_lost_connection_says_so_and_counts_what_was_left() {
        let lost = AutoSummary {
            errored: 1,
            not_attempted: 4,
            connection_lost: true,
            ..AutoSummary::default()
        };
        let line = run_verdict(&lost).expect("a stopped run is not a quiet one");
        assert!(line.contains("connection to the database failed"), "{line}");
        assert!(line.contains("4 pair(s) were not attempted"), "{line}");
        assert!(line.contains("1 pair(s) errored"), "{line}");
        assert!(line.contains("again is safe"), "{line}");

        // A connection that closed idle between two good pairs errored nothing: still a stop,
        // still loud — the cause is the line the loop printed when it found the connection gone.
        let idle = AutoSummary {
            applied: 1,
            not_attempted: 2,
            connection_lost: true,
            ..AutoSummary::default()
        };
        let line = run_verdict(&idle).expect("a stopped run is not a quiet one");
        assert!(line.contains("0 pair(s) errored"), "{line}");
        assert!(line.contains("2 pair(s) were not attempted"), "{line}");
    }

    fn ids() -> (Uuid, Uuid, Uuid) {
        let a = Uuid::parse_str("00000000-0000-0000-0000-000000000001").unwrap();
        let b = Uuid::parse_str("00000000-0000-0000-0000-000000000002").unwrap();
        let eid = Uuid::parse_str("22222222-0000-0000-0000-000000000000").unwrap();
        (eid, a, b)
    }

    #[test]
    fn provenance_names_version_and_auto_not_human() {
        let p = compose_auto_provenance("0.3.0+abc");
        assert!(p.contains("0.3.0+abc"));
        assert!(p.contains("auto"));
        assert!(
            !p.contains("accepted-by"),
            "the auto path has no human voucher"
        );
    }

    #[test]
    fn body_contributor_is_suggested_with_no_responsibility() {
        let (eid, a, b) = ids();
        let body = build_suggested_link_body(
            eid,
            a,
            b,
            "matcher:x auto",
            None,
            "mkid",
            Hlc {
                wall: 5,
                counter: 0,
                node_origin: "n".into(),
            },
        );
        let c = &body.contributors[0];
        assert_eq!(c["actor_id"], "mkid");
        assert_eq!(c["role"], "suggested");
        assert!(
            c.get("responsibility").is_none(),
            "the matcher bears NO responsibility -> no attestation required"
        );
    }

    #[test]
    fn body_is_a_link_event_with_authored_twin_and_canonical_subjects() {
        let (eid, a, b) = ids();
        let body = build_suggested_link_body(
            eid,
            a,
            b,
            "matcher:x auto",
            Some("0.950"),
            "mkid",
            Hlc {
                wall: 5,
                counter: 0,
                node_origin: "n".into(),
            },
        );
        assert_eq!(body.event_type, "identity.link.asserted");
        assert_eq!(body.payload["subject_a"], a.to_string());
        assert_eq!(body.payload["subject_b"], b.to_string());
        assert_eq!(body.payload["confidence"], "0.950");
        assert!(
            body.plaintext_twin
                .as_deref()
                .unwrap()
                .starts_with("link: "),
            "authored twin required by the db/018 floor"
        );
    }
}
