//! ADR-0052 seal-at-write: the ONE path every clinical verb submits through.
//!
//! WHY THIS EXISTS: every clinical body must be born sealed so the ADR-0005
//! erasure ladder stays reachable forever (erasability, not confidentiality —
//! the node holds custody by default). The pure verb builders keep producing a
//! CLEAR `EventBody` (payload + `Some(clear twin)`) so they stay testable in
//! cairn-event; this module seals that body under a fresh per-event DEK, signs
//! the SEALED form (seal-then-sign: the signature covers ciphertext and survives
//! a shred), verifies this node's unwrap key is registered (ADR-0066 decision 6 —
//! REGISTERING it is a provisioning act, `cairn-node init` /
//! `cairn-node establish-unwrap-key`; the write path only checks), and hands the
//! DEK to the strict door for its floor checks, custody wrap, and the operational
//! clear view.
//!
//! For a junior reader: think of it as "encrypt the clinical content, sign the
//! envelope, then knock on the one write door with the key the door needs to
//! peek inside and stash a recoverable copy of that key". The verb never touches
//! `submit_event` directly any more — it hands its clear body here.

use crate::node_key::NodeKey;
use anyhow::Context;
use cairn_event::seal::{seal_event_payload, seal_stub_twin};
use cairn_event::{sign, EventBody, EventSigner};

/// The human who AUTHORS a clinical event (#204 / ADR-0053) — the FIRST half of
/// principle 10, the mirror of `AttestParams` (attestation.rs, the second half). The
/// human's key SIGNS the sealed content event (`session ≠ author`); the node still
/// holds custody. Threaded explicitly so the verb paths stay pure functions of their
/// arguments. `None` ⇒ device-additive (the node signs, `recorded`-only), unchanged.
pub struct AuthorParams<'a> {
    pub human_sk: &'a dyn EventSigner,
    pub human_kid: &'a str,
}

/// Apply an optional human author to a clear clinical body and pick the key that must
/// SIGN it — the ONE place ADR-0053's authoring rewrite happens (house rule 4).
///
/// `Some` ⇒ the body is rewritten to `{human, authored} + {node, recorded}` and the
/// HUMAN's key signs; `None` ⇒ the body is untouched and the NODE signs (device-additive,
/// unchanged). Custody is NOT decided here and never follows the signature: the node's
/// own provisioned unwrap key holds custody whoever signed, and every caller verifies it
/// is registered (born-sealed erasability, ADR-0052; provisioning, ADR-0066 decision 6).
///
/// WHY A HELPER: the single-thread door (`seal_sign_submit`) and the two-thread
/// reconcile/separate path both need this pair, and `with_human_author` is NOT idempotent
/// — calling it twice prepends a SECOND `authored` contributor. Funnelling both callers
/// through one function is what guarantees it is applied exactly once per body, and that
/// the rewrite and the signing-key choice can never drift apart.
pub fn apply_author<'a>(
    body: EventBody,
    author: Option<&'a AuthorParams<'a>>,
    node: NodeKey<'a>,
) -> anyhow::Result<(EventBody, &'a dyn EventSigner)> {
    Ok(match author {
        Some(a) => (
            cairn_event::contributor::with_human_author(body, a.human_kid),
            a.human_sk,
        ),
        // Only the device-additive path needs the node's SECRET; a public-id-only holder refuses.
        None => (body, node.signer()?),
    })
}

/// Verify this node's X25519 public unwrap key is registered before a sealed write.
///
/// ADR-0066 decision 6: registering it is a PROVISIONING act (`cairn-node init` /
/// `cairn-node establish-unwrap-key`), not a side effect of the first write. Before
/// ADR-0066 this function derived the secret from the signing key and registered it on
/// every write, which quietly meant "whatever key this signer implies is this node's
/// custody key" — and tied custody to identity, the coupling that emptied a restored
/// node's clinical record (#495).
///
/// The door needs the key committed and visible so it can wrap this event's DEK into
/// recoverable custody. A node without one would write sealed bodies it can never
/// crypto-shred — foreclosing the ADR-0005 erasure ladder ADR-0052 exists to keep
/// reachable — so this refuses rather than degrades, and names the remedy, because a
/// refusal an operator cannot act on is not a safety control.
///
/// This reads only the PUBLIC half's presence; the secret never enters the database, so a
/// DB backup alone still cannot unwrap a DEK. `db/005`'s `submit_event` enforces the same
/// requirement at the floor — this check is the legible, remedy-naming failure one layer
/// up, never a substitute for it.
pub async fn ensure_unwrap_key(
    client: &(impl tokio_postgres::GenericClient + Sync),
) -> anyhow::Result<()> {
    let registered: bool = client
        .query_one("SELECT EXISTS (SELECT 1 FROM node_unwrap_key)", &[])
        .await?
        .get(0);
    anyhow::ensure!(
        registered,
        "this node has no registered unwrap key, so a sealed body could not be given \
         recoverable custody — run `cairn-node establish-unwrap-key` (ADR-0066)"
    );
    Ok(())
}

/// Seal a CLEAR clinical body and sign the sealed form. This is the single place
/// seal-then-sign happens: the clear payload + clear twin go under a fresh per-event
/// DEK, the outer `plaintext_twin` becomes the mechanical stub (principle 11 — the row
/// stays self-describing as WHAT it is), and the signature is computed over the
/// resulting ciphertext container. Returns the signed wire bytes and the DEK the strict
/// door needs as its 4th argument.
///
/// Pure (no I/O), so the seal-then-sign discipline lives in exactly one place.
///
/// §5.9: NO PRODUCTION CODE OUTSIDE THIS FILE CALLS THIS (ADR-0063, #394). The clear
/// disclosure rung is chosen by `apply_safety_rung`, which cannot live here: the choice
/// needs a database and this function is pure. It lives one step up, in
/// `prepare_sealed_as`, the only production caller, which every sealed write reaches
/// (through `seal_sign_submit`, `prepare_sealed`, or directly). A caller that sealed a body
/// here by itself would emit no clear signal at all: harmless for a body with no drug
/// claim, and a precise claim sealed with nothing published beside it for a body with one.
/// Two call sites once did exactly that (the two-thread reconcile/separate door's attested
/// arm, and the attestation event), on convention alone. `tests/sealing_has_one_home.rs`
/// now fails (a test in the `cargo test` gate, not the compile) if another shipped file
/// names this function, or if this file comes to call it a second time.
///
/// It stays `pub` for the test kits under `tests/`, which build sealed fixtures with it.
pub fn seal_and_sign(
    mut body: EventBody,
    sk: &(impl EventSigner + ?Sized),
) -> anyhow::Result<(Vec<u8>, cairn_event::seal::Secret32)> {
    // The clear twin travels INSIDE the sealed region under the same DEK as its body
    // (ADR-0052 / #92 (a)); the OUTER twin is the mechanical stub. Take() the clear twin
    // out of the body before we overwrite plaintext_twin with the stub.
    let clear_twin = body.plaintext_twin.take().ok_or_else(|| {
        anyhow::anyhow!(
            "seal_and_sign: a clear clinical body must carry its plaintext twin to seal"
        )
    })?;
    let (container, dek) = seal_event_payload(&body.payload, &clear_twin, &body.event_id)?;
    body.payload = container;
    body.plaintext_twin = Some(seal_stub_twin(&body.event_type));
    let signed = sign(&body, sk)?;
    Ok((signed.signed_bytes, dek))
}

/// Choose the CLEAR §5.9 disclosure rung for a body that carries a precise safety claim,
/// and attach it to the envelope (ADR-0063). A no-op for every body that carries none,
/// which is the overwhelmingly common case.
///
/// For a junior reader, the shape of the decision:
///
/// 1. The verb builder has already put the PRECISE `{class, severity}` in the clear
///    payload, where it will shortly be sealed. That tier is never coarsened.
/// 2. This function asks the database what grade currently stands on the chart (and on the
///    thread, when the body names one) and turns that into a disclosure RUNG.
/// 3. `cairn_event::safety::coarsen` cuts the precise claim down to that rung, and the
///    result goes on `body.safety` — in the clear, inside the signed bytes.
///
/// It must run BEFORE `seal_and_sign`, which consumes the clear payload.
///
/// Takes `&mut EventBody` rather than returning a new one so the ownership dance around
/// `seal_and_sign` (which consumes the body) stays in the caller, where it is already
/// written once.
async fn apply_safety_rung(
    client: &(impl tokio_postgres::GenericClient + Sync),
    body: &mut cairn_event::EventBody,
) -> anyhow::Result<()> {
    // Cloned out first so the immutable borrow of `body.payload` ends before we write
    // `body.safety`. The value is two short strings; a clone here is not worth a dance.
    let Some(precise) = body.payload.get("safety").cloned() else {
        // Every in-repo builder initialises `body.safety` to `None`, so this is a no-op in
        // practice today. It is written explicitly anyway: this function is the ONE seam
        // that decides the clear `safety` field, and a caller that set it directly (rather
        // than through a verb builder) must not have an uncoarsened precise claim smuggled
        // past that seam just because this body carries no `payload.safety` to coarsen from.
        body.safety = None;
        return Ok(());
    };
    // A half-formed claim emits NOTHING in the clear rather than a signal the strict door
    // would refuse — refusing here would cancel the clinical event this signal rides on
    // (ADR-0060). See `crate::safety::usable_precise_claim` for the full argument.
    let Some((class, severity)) = crate::safety::usable_precise_claim(&precise) else {
        // REPORTED, NOT SWALLOWED (#395, 2026-08-14 review). This branch and
        // `advisory_or_withheld` reach the same outcome — no clear signal — but only the
        // other one said so, and THIS is the branch an operator misconfiguration triggers.
        //
        // The failure it announces: a deployment populates `safety_class_map` from a
        // drugref export and one row lands with a blank class or severity (the columns are
        // NOT NULL but not non-blank). Every later medication naming that drug then seals a
        // precise claim, emits nothing in the clear, and drops off the chart's warning list
        // — permanently, because the class is captured pre-seal and carried, never
        // re-derived. Without this line there is no signal anywhere in the system that it
        // happened, and a silently degraded safety projection looks exactly like a
        // correctly empty one.
        eprintln!(
            "safety: event {} carries a half-formed payload.safety claim ({precise}); \
             emitting no clear signal and continuing — check safety_class_map for a blank \
             class or severity (ADR-0060, #395)",
            body.event_id
        );
        // Same guarantee as above: a half-formed precise claim must not leave a
        // caller-supplied `body.safety` standing uncoarsened.
        body.safety = None;
        return Ok(());
    };

    let patient: uuid::Uuid = body.patient_id.parse().with_context(|| {
        format!(
            "seal_sign_submit: patient_id {:?} is not a uuid",
            body.patient_id
        )
    })?;
    // The thread when the body names one; medication verbs always do, and a future
    // thread-free clinical verb honestly passes None (the chart-wide arms still apply).
    // A malformed thread id degrades to None rather than failing the write: an unresolved
    // thread is db/049 section 6's conservative bound, so it can only COARSEN.
    //
    // DELIBERATELY NOT `thread_id_of` (below), THOUGH IT READS THE SAME KEY. That helper
    // returns `anyhow::Error` on a malformed id; this one returns `None`. Deduping the two
    // onto the erroring form would convert a safe coarsening degradation into a FAILED
    // CLINICAL WRITE — the exact ADR-0060 violation this slice closed. The duplication is
    // the point; `thread_id_of` carries the matching note.
    let thread = body
        .payload
        .get("medication_id")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<uuid::Uuid>().ok());

    // A grade lookup that ERRORS falls back to the COARSEST rung rather than propagating.
    // Propagating would cancel the clinical event this advisory signal merely decorates —
    // the third route ADR-0060 forbids, beside the apply door (decision 6) and a body the
    // local door would refuse (`usable_precise_claim`). Existence is the withholding
    // direction: if we cannot learn what the chart's grade licenses, we disclose nothing,
    // and a reader that needs more breaks glass. The sealed tier is untouched either way,
    // so a custody-holder loses nothing.
    let rung = crate::safety::advisory_or_withheld(
        crate::safety::prospective_rung(client, patient, thread).await,
        cairn_event::safety::SafetyRung::Existence,
        "the prospective sensitivity grade",
    );
    body.safety = Some(cairn_event::safety::coarsen(
        &cairn_event::safety::PreciseSafety {
            class: &class,
            severity: &severity,
        },
        rung,
    ));
    Ok(())
}

/// The thread a single-thread attested verb vouches for lives in `payload.medication_id`
/// (the immortal thread key, distinct from the event's own id). Read it out of the CLEAR
/// body before it is consumed by the seal.
///
/// ERRORS on a missing/malformed id, and that is correct HERE: an attestation that cannot
/// name the thread it vouches for is not a valid clinical act. `apply_safety_rung` reads
/// the same key and deliberately returns `None` instead, because there the id only scopes
/// an ADVISORY grade lookup and failing the write would violate ADR-0060. **Do not dedupe
/// the two onto this function** — the differing failure behaviour is the whole point.
fn thread_id_of(body: &EventBody) -> anyhow::Result<uuid::Uuid> {
    body.payload
        .get("medication_id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            anyhow::anyhow!(
                "seal_sign_submit: an attested verb body must name its thread in payload.medication_id"
            )
        })?
        .parse()
        .context("seal_sign_submit: payload.medication_id is not a valid uuid")
}

/// A clinical body sealed, signed and ready for the strict door: its id (what a lost commit
/// names), the signed wire bytes, and the DEK the door needs as its 4th argument.
pub(crate) struct Prepared {
    pub event_id: uuid::Uuid,
    pub signed_bytes: Vec<u8>,
    pub dek: cairn_event::seal::Secret32,
}

/// Everything a single-thread clinical write does BEFORE it knocks on the strict door: apply the
/// human author, choose the clear §5.9 rung, seal-then-sign, and verify the node's unwrap key.
///
/// Split out of `seal_sign_submit` so a caller that must submit inside a transaction of ITS OWN
/// (the progress note, `note::sign`, which spends its draft in the same transaction) gets the
/// identical prefix without a second copy of it. Takes any `GenericClient`, so a `Transaction`
/// serves as well as a `Client`. It writes nothing.
pub(crate) async fn prepare_sealed(
    client: &(impl tokio_postgres::GenericClient + Sync),
    node: NodeKey<'_>,
    body: EventBody,
    author: Option<&AuthorParams<'_>>,
) -> anyhow::Result<Prepared> {
    // ADR-0053: when a human authors, rewrite the device-shaped body so the human is
    // an `authored` contributor AND the signer; the node stays `recorded` + custodian.
    let (body, signing_sk) = apply_author(body, author, node)?;
    prepare_sealed_as(client, body, signing_sk).await
}

/// [`prepare_sealed`] for a body whose authorship is ALREADY rewritten, signed by `signer`: the
/// note's attested parts (`with_attesting_signer`, sign-in slice 3b-1), which must not pass
/// through `apply_author` too — `with_human_author` on top would add a second bearing entry.
/// Everything after the authorship rewrite (the §5.9 rung, seal-then-sign, the unwrap-key
/// check) is this one function, so the two entries cannot drift apart.
pub(crate) async fn prepare_sealed_as(
    client: &(impl tokio_postgres::GenericClient + Sync),
    mut body: EventBody,
    signing_sk: &dyn EventSigner,
) -> anyhow::Result<Prepared> {
    // §5.9 part B (ADR-0063): choose the CLEAR disclosure rung from the grade standing on
    // this chart RIGHT NOW, and attach it to the envelope.
    //
    // WHY HERE. This is the one path every clinical verb submits through, so no future verb
    // can forget it — the same argument that already put seal-then-sign here. Doing it in
    // each verb instead would make the safety floor a convention rather than a structural
    // property, and a convention is exactly what a peer's raw-SQL client does not honour.
    //
    // WHY BEFORE THE SEAL. `body.payload` is still CLEAR at this point; further down
    // `seal_and_sign` consumes it and replaces it with ciphertext, after which the
    // precise claim is unreadable from here. The pair (sealed precise claim, clear rung)
    // must be decided together and frozen into the signed bytes.
    apply_safety_rung(client, &mut body).await?;

    let event_id: uuid::Uuid = body
        .event_id
        .parse()
        .with_context(|| format!("prepare_sealed: event_id {:?} is not a uuid", body.event_id))?;

    let (signed_bytes, dek) = seal_and_sign(body, signing_sk)?;
    // Custody is the NODE's regardless of who signed (born-sealed erasability, ADR-0052).
    // VERIFY the node's provisioned unwrap key is registered (ADR-0066 decision 6): the
    // door needs it committed and visible so it can wrap this event's DEK into recoverable
    // custody, and a node without one must be refused rather than write a body it could
    // never crypto-shred.
    ensure_unwrap_key(client).await?;
    Ok(Prepared {
        event_id,
        signed_bytes,
        dek,
    })
}

/// Seal, sign, register the unwrap key, and submit a CLEAR clinical body through the
/// strict door — the single-thread path shared by assert / cessation / dose-change /
/// dose-correction (and any future single-thread clinical verb).
///
/// `attest = None` → device-additive: one 4-arg `submit_event` call (auto-commit), no
/// attestation. Unchanged clinical semantics, now sealed.
///
/// `attest = Some` → the verb's submit AND the human's responsibility attestation for the
/// thread the body names run in ONE transaction (the atomic author-time shape
/// `assert_medication` used before ADR-0052), so the attestation's commitment sees the
/// content event just submitted. A rejected attestation rolls the whole verb back with it.
///
/// Returns the content event's id (`body.event_id`). The routing facts (patient, node
/// origin, and — only when attesting — the thread) are read out of the CLEAR body before
/// `prepare_sealed` consumes it, so the verb call sites keep the tidy
/// `(client, node, body, author, attest)` shape.
pub async fn seal_sign_submit(
    client: &mut tokio_postgres::Client,
    node: NodeKey<'_>,
    body: EventBody,
    author: Option<&AuthorParams<'_>>,
    attest: Option<&super::AttestParams<'_>>,
) -> anyhow::Result<uuid::Uuid> {
    let patient: uuid::Uuid = body.patient_id.parse().with_context(|| {
        format!(
            "seal_sign_submit: patient_id {:?} is not a uuid",
            body.patient_id
        )
    })?;
    let node_origin = body.hlc.node_origin.clone();
    // Only the attested path needs the thread; extract it before consuming the body.
    let thread = match attest {
        Some(_) => Some(thread_id_of(&body)?),
        None => None,
    };

    let Prepared {
        event_id,
        signed_bytes,
        dek,
    } = prepare_sealed(&*client, node, body, author).await?;

    match attest {
        // Either arm's final step can be lost mid-flight with the event already written: the
        // unattested arm's autocommit statement IS its commit. Both are marked outcome-unknown
        // when the server never answered (#814), and pass a refusal it DID answer through as is.
        None => {
            client
                .execute(
                    "SELECT submit_event($1, NULL, NULL, $2)",
                    &[&signed_bytes, &dek.as_bytes().as_slice()],
                )
                .await
                .map_err(|e| crate::db_diagnosis::commit_failure(event_id, e.into()))?;
        }
        Some(params) => {
            let thread = thread.expect("thread id is extracted whenever attest is Some");
            let attest_hlc = crate::db::next_hlc(client, &node_origin).await?;
            let tx = client.transaction().await?;
            tx.execute(
                "SELECT submit_event($1, NULL, NULL, $2)",
                &[&signed_bytes, &dek.as_bytes().as_slice()],
            )
            .await?;
            super::attest_thread_in_tx(&tx, params, patient, thread, attest_hlc).await?;
            tx.commit()
                .await
                .map_err(|e| crate::db_diagnosis::commit_failure(event_id, e.into()))?;
        }
    }
    Ok(event_id)
}

#[cfg(test)]
#[path = "sealed_submit_tests.rs"]
mod tests;
