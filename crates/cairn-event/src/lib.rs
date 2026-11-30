//! Cairn walking skeleton — the signed event envelope (Spike 0001 §4).
//!
//! This crate is the safety-critical core, kept small and reviewable per the §9
//! blast-radius rule. It encodes the three structural moves the spike validates:
//!
//!   1. **Sign the bytes; never re-serialize.** [`sign`] produces `signed_bytes`
//!      — a COSE_Sign1 (RFC 9052) wire blob whose payload is the canonical-CBOR
//!      body. That blob is stored verbatim; [`verify_with`] checks the signature
//!      over those exact bytes. Nothing ever round-trips the structure back to
//!      bytes for verification.
//!   2. **Self-describing, algorithm-tagged.** [`event_address`] and
//!      [`blob_address`] are multihashes (sha2-256 = 0x12, BLAKE3 = 0x1e), so the
//!      algorithm travels with the digest and the choice is migratable.
//!   3. **Re-attestation is overlay.** Not exercised here, but the COSE `alg`
//!      header is what lets a future event re-sign an old one under a stronger
//!      primitive as an ordinary overlay event.
//!
//! Every signature this crate mints is **domain-separated by a signing context**
//! (ADR-0040): events, attestation tokens, and pairing bundles are distinct signed
//! kinds, and a signature minted for one can never verify as another — see
//! [`SigningContext`].

pub mod signer;

use std::io::{Cursor, Read};

use ed25519_dalek::Verifier;
use serde::{Deserialize, Serialize};

// Re-exported so downstream crates (cairn-sync) need not depend on ed25519-dalek
// directly — the keypair type travels with this crate's signing API.
pub use attachment::{Attachment, Rendition, SealRef};
// Re-exported at the crate root because it is part of the verification API's shape, not a
// contributor-vocabulary detail: `verify_self_described_event` yields one through
// `VerifiedEvent::signer` (#412).
pub use contributor::VerifiedKid;
// `Signature` too: it is in `EventSigner::sign_tbs`'s signature, so a signer outside this crate needs it.
pub use ed25519_dalek::{Signature, SigningKey, VerifyingKey};
pub use signer::EventSigner;
// Re-exported at the crate root for the same reason `VerifiedKid` is: the unwrap-key cert API
// (`sign_unwrap_key_cert` / `verify_unwrap_key_cert`) lives here, so its key type is part of this
// module's shape, not only the seal plane's (#511). Note this makes THREE paths to one
// definition — `keys::`, `seal::` and here — and only the first two have callers today; this one
// exists so the cert API is usable without importing the seal plane. (Round-1 review found this
// comment sitting above the dalek re-export on the line before, describing that instead.)
pub use keys::{PublicKey32, Secret32};

pub mod allergy;
pub mod allergy_overlay;
pub mod attachment;
pub mod contributor;
pub mod demographics;
pub mod evidence;
pub mod framing;
pub mod identity;
pub mod identity_evidence;
pub mod john_doe;
pub mod keys;
pub mod medication;
pub mod note;
pub mod note_attestation;
pub mod note_discard;
pub mod reattribution;
pub mod reattribution_followup;
pub mod registration;
mod release_sig;
pub use release_sig::*;
pub mod safety;
pub mod schema_generation;
pub mod seal;
pub mod sensitivity;

pub const SHA2_256_MULTIHASH_PREFIX: [u8; 2] = [0x12, 0x20]; // sha2-256, 32 bytes
pub const BLAKE3_MULTIHASH_PREFIX: [u8; 2] = [0x1e, 0x20]; // blake3, 32 bytes

/// The nil UUID, used as `patient_id` on events that are about the NODE rather than a
/// patient — node enrolments, pairings, and the backup medium's own attestations.
///
/// It lives in `cairn-event` because it is a **wire** constant: it is serialized inside
/// signed bodies, so a second spelling in another crate would be a second wire format
/// that no test compares. `cairn_node::identity::NIL_PATIENT` re-exports this one value.
pub const NIL_PATIENT: &str = "00000000-0000-0000-0000-000000000000";

#[derive(Debug, thiserror::Error)]
pub enum EventError {
    #[error("CBOR encode/decode: {0}")]
    Cbor(String),
    #[error("COSE: {0}")]
    Cose(String),
    #[error("signature verification failed")]
    BadSignature,
    #[error("malformed key id (expected 32-byte Ed25519 public key)")]
    BadKeyId,
    #[error("body signer_key_id does not match the key the signature verified against")]
    SignerKeyMismatch,
    #[error("certificate kid does not match the key that signed it")]
    CertKidMismatch,
    #[error("missing COSE payload")]
    NoPayload,
    #[error("entropy: {0}")]
    Entropy(String),
    #[error("malformed blob address (expected blake3 multihash)")]
    BadAddress,
    #[error("signing-context mismatch: the blob was not signed for this context (wrong or missing domain-separation tag)")]
    ContextMismatch,
    #[error("algorithm mismatch: the protected header does not declare EdDSA (Ed25519)")]
    AlgMismatch,
    #[error("blob slice extraction: {0}")]
    BlobSlice(String),
    #[error("blob slice failed verification against the content address")]
    BlobVerify,
    #[error("seal: {0}")]
    Seal(String),
}

/// A signing context — the domain-separation tag for one *kind* of signed artifact
/// (ADR-0040). Cairn signs three structurally different things with the same Ed25519
/// key family: events, attestation tokens, and pairing bundles. Without a context
/// tag, a signature minted over one kind could verify as another the moment their
/// payload fields overlap (additive-only evolution makes overlap *more* likely over
/// time, since serde ignores unknown fields). The context string is bound twice:
///
///  1. as the COSE protected-header `content type` — self-describing on the wire, so
///     a reader decades later knows what the blob *is* (principle 11), and checked
///     for equality at verify (a legible `ContextMismatch` rejection);
///  2. as the COSE `external_aad` — inside the signed byte structure (RFC 9052
///     Sig_structure), so cross-context verification fails *cryptographically*, not
///     merely by a policy check a future caller could forget.
///
/// The registry of contexts is closed and additive-only: a new signed-artifact kind
/// gets a NEW string; an existing string never changes (it would invalidate every
/// signature ever minted under it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SigningContext(&'static str);

impl SigningContext {
    pub const fn as_str(self) -> &'static str {
        self.0
    }
    pub fn as_bytes(self) -> &'static [u8] {
        self.0.as_bytes()
    }
}

/// Clinical AND node-plane events (both sign an [`EventBody`]); the two planes are
/// separated *inside* the signed payload by `event_type` + the doors' fail-closed
/// classification, so they share one envelope context.
pub const CTX_EVENT: SigningContext = SigningContext("application/cairn-event+cbor");
/// Attestation tokens ([`AttestationBody`]) — the ADR-0030 responsibility proof.
pub const CTX_ATTESTATION: SigningContext = SigningContext("application/cairn-attestation+cbor");
/// Out-of-band pairing offers ([`PairingBundle`]) — ADR-0017 §7.
pub const CTX_PAIRING: SigningContext = SigningContext("application/cairn-pairing+cbor");
/// Unwrap-key certificates (ADR-0052 §4) — binds a node's X25519 DEK-unwrap
/// public key to its Ed25519 identity, in its own context so it can never be
/// replayed as an event, attestation, or pairing bundle.
pub const CTX_UNWRAP_KEY: SigningContext = SigningContext("application/cairn-unwrap-key+cbor");
/// Release-channel trust roots (#909 slice C2) — the steward's signed list of release
/// keys. Signed DETACHED (see `release_sig.rs`), in its own context so a root signature
/// can never verify as a manifest, an event, or anything else.
pub const CTX_TRUST_ROOT: SigningContext = SigningContext("application/cairn-trust-root+cbor");
/// Release manifests (#909 slice C2) — the signed list of one release's artifacts.
/// Signed DETACHED, like [`CTX_TRUST_ROOT`], in its own context.
pub const CTX_RELEASE_MANIFEST: SigningContext =
    SigningContext("application/cairn-release-manifest+cbor");

/// Build a COSE_Sign1 over `payload` bound to `ctx` (the one generic signer every
/// public signing function delegates to, so threading the context cannot be
/// forgotten): EdDSA alg + key id + the context string as protected-header content
/// type, and the same string as `external_aad` inside the signed Sig_structure.
fn cose_sign1_in_context(
    payload: Vec<u8>,
    sk: &(impl EventSigner + ?Sized),
    ctx: SigningContext,
) -> Result<Vec<u8>, EventError> {
    use coset::{CborSerializable, CoseSign1Builder};
    let sign1 = CoseSign1Builder::new()
        .protected(protected_header(&sk.verifying_key(), ctx))
        .payload(payload)
        // The fallible variant lets a vault-backed signer's refusal propagate as an error.
        .try_create_signature(ctx.as_bytes(), |tbs| {
            sk.sign_tbs(tbs).map(|sig| sig.to_bytes().to_vec())
        })?
        .build();
    sign1.to_vec().map_err(|e| EventError::Cose(e.to_string()))
}

/// The protected header every Cairn signature carries: EdDSA alg, the signer's public
/// key as key id, and the context string as content type. Shared by the attached signer
/// above and the detached release signer (`release_sig.rs`), so the two cannot drift.
pub(crate) fn protected_header(vk: &VerifyingKey, ctx: SigningContext) -> coset::Header {
    use coset::{iana, HeaderBuilder};
    HeaderBuilder::new()
        .algorithm(iana::Algorithm::EdDSA)
        .key_id(vk.to_bytes().to_vec())
        .content_type(ctx.as_str().to_string())
        .build()
}

/// The fail-closed header checks (1–3 in [`cose_verify1_parsed`]'s list), shared with the
/// detached release verifier (`release_sig.rs`) so every verifier applies the same gate.
pub(crate) fn check_protected_header(
    sign1: &coset::CoseSign1,
    ctx: SigningContext,
) -> Result<(), EventError> {
    use coset::{iana, ContentType, RegisteredLabelWithPrivate};
    match &sign1.protected.header.content_type {
        Some(ContentType::Text(t)) if t == ctx.as_str() => {}
        _ => return Err(EventError::ContextMismatch),
    }
    if sign1.unprotected.content_type.is_some() {
        return Err(EventError::ContextMismatch);
    }
    match sign1.protected.header.alg {
        Some(RegisteredLabelWithPrivate::Assigned(iana::Algorithm::EdDSA)) => Ok(()),
        _ => Err(EventError::AlgMismatch),
    }
}

/// The context-bound verification core over an already-parsed COSE_Sign1. Both
/// byte-level entry points below delegate here, so every verifier applies the same
/// fail-closed checks and a blob is parsed exactly once per verification:
///
///  1. the protected content type must name `ctx` — a wrong or missing tag is a
///     legible [`EventError::ContextMismatch`] (this also rejects all pre-ADR-0040
///     uncontextualized blobs);
///  2. no content type may ride in the UNPROTECTED bucket: it sits outside the
///     signed Sig_structure, so it could be added after signing to make a verified
///     blob carry a second, conflicting self-description to any consumer reading
///     headers with generic COSE tooling (RFC 9052 §3 makes a label present in
///     both buckets malformed anyway);
///  3. the protected `alg` must be EdDSA — the check below is Ed25519 regardless
///     of what the header claims, so without this gate a genuine key holder could
///     mint bytes that permanently lie about their own primitive (and the
///     module-doc re-attestation ladder keys off this header);
///  4. the signature is checked with `ctx` as `external_aad`, so a header that
///     lies about its context still fails cryptographically.
fn cose_verify1_parsed(
    sign1: coset::CoseSign1,
    vk: &VerifyingKey,
    ctx: SigningContext,
) -> Result<Vec<u8>, EventError> {
    check_protected_header(&sign1, ctx)?;
    sign1.verify_signature(ctx.as_bytes(), |sig, tbs| {
        let signature =
            ed25519_dalek::Signature::from_slice(sig).map_err(|_| EventError::BadSignature)?;
        vk.verify(tbs, &signature)
            .map_err(|_| EventError::BadSignature)
    })?;
    sign1.payload.ok_or(EventError::NoPayload)
}

/// Verify a COSE_Sign1 against a KNOWN key `vk` *in context `ctx`* and return its
/// payload (see [`cose_verify1_parsed`] for the fail-closed checks applied).
fn cose_verify1_in_context(
    signed_bytes: &[u8],
    vk: &VerifyingKey,
    ctx: SigningContext,
) -> Result<Vec<u8>, EventError> {
    use coset::{CborSerializable, CoseSign1};
    let sign1 = CoseSign1::from_slice(signed_bytes).map_err(|e| EventError::Cose(e.to_string()))?;
    cose_verify1_parsed(sign1, vk, ctx)
}

/// Verify a SELF-DESCRIBED COSE_Sign1 *in context `ctx`*: parse once, derive the
/// verifying key from the blob's own protected key id, and run the full
/// context-bound verification against it. Returns the 32 key bytes the signature
/// actually verified against plus the payload, so callers can bind the payload's
/// CLAIMED key to the PROVEN one (the `SignerKeyMismatch` gates). The shared seam
/// for `verify_self_described` and `verify_pairing_bundle` — one parse, not a
/// `key_id()`-then-reparse stitch at each call site.
fn cose_verify1_self_described(
    signed_bytes: &[u8],
    ctx: SigningContext,
) -> Result<([u8; 32], Vec<u8>), EventError> {
    use coset::{CborSerializable, CoseSign1};
    let sign1 = CoseSign1::from_slice(signed_bytes).map_err(|e| EventError::Cose(e.to_string()))?;
    let key_bytes: [u8; 32] = sign1
        .protected
        .header
        .key_id
        .as_slice()
        .try_into()
        .map_err(|_| EventError::BadKeyId)?;
    let vk = VerifyingKey::from_bytes(&key_bytes).map_err(|_| EventError::BadKeyId)?;
    let payload = cose_verify1_parsed(sign1, &vk, ctx)?;
    Ok((key_bytes, payload))
}

/// Hybrid Logical Clock stamp — the objective `t_recorded` ceiling (§3.6).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Hlc {
    pub wall: i64,
    pub counter: i32,
    pub node_origin: String,
}

/// The ADR-0027 clock-confidence ladder (issue #216, ADR-0058): how far this node's
/// wall clock can be trusted as wall-clock truth for `t_recorded`. Ordered,
/// best-corroboration-wins. `Unknown` is the honest read of an event that declares no
/// grade (foreign / pre-slice); `SelfAsserted` (RTC only) is the sole *minted* value
/// until a verified clock source lands (deferred). Serialized as its kebab-case name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ClockGrade {
    #[default]
    Unknown,
    SelfAsserted,
    NetworkSynced,
    HardwareSourced,
    ExternallyAnchored,
    MultiAnchorCorroborated,
}

/// The canonical event body — the thing that is CBOR-encoded and signed. Field
/// order here IS the canonical encoding order (structural move 1): one writer,
/// one serialization; verifiers byte-compare and never re-encode.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EventBody {
    pub event_id: String,   // UUIDv7
    pub patient_id: String, // immortal subject UUID
    pub event_type: String, // patient.amended | note.added | clinical.* | identity.* | demographic.*
    pub schema_version: String,
    pub hlc: Hlc,
    pub t_effective: Option<String>, // asserted effective time (ISO-8601); None = unknown
    pub signer_key_id: String,       // hex(Ed25519 public key) — see note on the registry below
    pub contributors: serde_json::Value, // §3.9 contributor set (skeleton: a single author)
    pub payload: serde_json::Value,  // clinical/demographic content; becomes the DB `body`
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    /// The §4.5 materialised legibility twin, authored into the signed body. Absent
    /// (None) for legacy event types whose twin submit_event still derives; present
    /// for demographic assertions, where the in-DB floor (db/010) requires it.
    /// `skip_serializing_if` ⇒ a None twin is omitted from the wire, so adding this
    /// field never changes an existing event's bytes/content-address (additive-only,
    /// principle 11 / ADR-0012).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plaintext_twin: Option<String>,
    /// ADR-0027 clock-confidence grade — born on every event (issue #216 / ADR-0058).
    /// Mandatory on new mints; `#[serde(default)]` reads a legacy/foreign body lacking it
    /// as `Unknown`. Appended (trailing) so existing signed bytes are never re-encoded and
    /// still verify (additive-only, principle 11 / ADR-0012).
    #[serde(default)]
    pub clock_grade: ClockGrade,
    /// The §5.9 de-identified safety signal, in the CLEAR (ADR-0063). Carries a `rung`
    /// chosen at authoring time from the sensitivity grade STANDING on the chart then
    /// (`cairn_prospective_sensitivity` — not `cairn_effective_sensitivity`, which needs an
    /// event id that does not exist yet), plus whatever that rung licenses — see
    /// [`safety::coarsen`]. At rung `precise`, which is what an ungraded chart gets, that
    /// includes the class itself. The precise claim ALSO lives inside the sealed payload;
    /// this is the tier a node without custody, or one reading a crypto-shredded event,
    /// still sees.
    ///
    /// `skip_serializing_if` ⇒ a None emits no CBOR key at all, and THAT is what keeps an
    /// existing event's bytes/content-address unchanged (additive-only, principle 11 /
    /// ADR-0012) — pinned by `an_absent_safety_field_changes_no_existing_content_address`.
    /// Appended TRAILING for a different guarantee: key-order stability for bodies that DO
    /// carry the field (the ADR-0058 `clock_grade` precedent). Two mechanisms, two
    /// guarantees; do not collapse them when editing.
    ///
    /// A `serde_json::Value` rather than a typed struct on purpose: the vocabulary is open
    /// (principle 11), a future peer's rung must decode rather than fail, and the read model
    /// that interprets it is the in-DB floor, not this crate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safety: Option<serde_json::Value>,
}

/// A signed event ready to enter `event_log`: the verbatim signed bytes plus
/// their self-describing content address.
#[derive(Debug, Clone)]
pub struct SignedEvent {
    pub signed_bytes: Vec<u8>,
    pub content_address: Vec<u8>,
}

/// Generate a fresh Ed25519 keypair. The skeleton's `signer_key_id` is the hex
/// of the public key, so an event is self-describing for verification.
///
/// NOTE: trusting the key embedded in the event is a *skeleton* shortcut. In
/// production the `signer_key_id` is resolved against the enrolled actor registry
/// (ADR-0011): origin is proven by signature, but *which* keys are trusted is a
/// registry decision, not a property of the event asserting its own key.
pub fn generate_key() -> Result<(SigningKey, String), EventError> {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(|e| EventError::Entropy(e.to_string()))?;
    let sk = SigningKey::from_bytes(&seed);
    let kid = hex::encode(sk.verifying_key().to_bytes());
    Ok((sk, kid))
}

/// Deterministic CBOR encoding of the body — the COSE payload (structural move 1).
pub fn canonical_cbor(body: &EventBody) -> Result<Vec<u8>, EventError> {
    let mut buf = Vec::new();
    ciborium::into_writer(body, &mut buf).map_err(|e| EventError::Cbor(e.to_string()))?;
    Ok(buf)
}

/// Multihash(sha2-256) of the signed bytes — the event's content address (move 2).
pub fn event_address(signed_bytes: &[u8]) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    let mut out = SHA2_256_MULTIHASH_PREFIX.to_vec();
    out.extend_from_slice(&Sha256::digest(signed_bytes));
    out
}

/// Multihash(BLAKE3) of a blob's bytes — its content address (§4.4). BLAKE3's
/// tree structure is what makes chunked, resumable, swarm fetch self-verifying.
pub fn blob_address(bytes: &[u8]) -> Vec<u8> {
    let mut out = BLAKE3_MULTIHASH_PREFIX.to_vec();
    out.extend_from_slice(blake3::hash(bytes).as_bytes());
    out
}

/// Compute the BLAKE3 verified-streaming **outboard** tree for a blob's bytes.
/// Stored alongside the bytes on a node that holds them; needed only to *serve*
/// slices. The bao root of this encoding equals `blake3::hash(bytes)` — i.e. the
/// `blob_address` payload — so it binds to the existing content address (§4.4).
pub fn blob_outboard(bytes: &[u8]) -> Vec<u8> {
    let (outboard, hash) = bao::encode::outboard(bytes);
    debug_assert_eq!(hash.as_bytes(), &blob_address(bytes)[2..]);
    outboard
}

/// Recover the 32-byte BLAKE3 root from a multihash blob address (`0x1e 0x20` + 32).
pub fn blake3_root_from_address(addr: &[u8]) -> Result<blake3::Hash, EventError> {
    if addr.len() != 34 || addr[0..2] != BLAKE3_MULTIHASH_PREFIX {
        return Err(EventError::BadAddress);
    }
    let bytes: [u8; 32] = addr[2..].try_into().map_err(|_| EventError::BadAddress)?;
    Ok(blake3::Hash::from(bytes))
}

/// Server side: extract a verified bao slice covering `[start, start+len)` from a
/// blob's `content` and precomputed `outboard` tree. The returned bytes are the
/// verified-streaming slice (interleaved tree nodes + data) the client decodes.
pub fn extract_slice(
    content: &[u8],
    outboard: &[u8],
    start: u64,
    len: u64,
) -> Result<Vec<u8>, EventError> {
    let mut ex = bao::encode::SliceExtractor::new_outboard(
        Cursor::new(content),
        Cursor::new(outboard),
        start,
        len,
    );
    let mut out = Vec::new();
    ex.read_to_end(&mut out)
        .map_err(|e| EventError::BlobSlice(e.to_string()))?;
    Ok(out)
}

/// Client side — THE safety seam (§4.4): decode and verify a slice against the
/// known root, returning the verified content bytes. A tampered slice, a slice
/// claimed at the wrong offset, or verification against the wrong root all error,
/// so a lying source can never have its bytes accepted.
pub fn verify_slice(
    slice: &[u8],
    root: &blake3::Hash,
    start: u64,
    len: u64,
) -> Result<Vec<u8>, EventError> {
    let mut dec = bao::decode::SliceDecoder::new(Cursor::new(slice), root, start, len);
    let mut out = Vec::new();
    dec.read_to_end(&mut out)
        .map_err(|_| EventError::BlobVerify)?;
    Ok(out)
}

/// Sign a body into `signed_bytes` (COSE_Sign1, Ed25519, bound to [`CTX_EVENT`])
/// plus its content address.
pub fn sign(
    body: &EventBody,
    signing_key: &(impl EventSigner + ?Sized),
) -> Result<SignedEvent, EventError> {
    let payload = canonical_cbor(body)?;
    let signed_bytes = cose_sign1_in_context(payload, signing_key, CTX_EVENT)?;
    let content_address = event_address(&signed_bytes);
    Ok(SignedEvent {
        signed_bytes,
        content_address,
    })
}

/// Read the COSE key id (the claimed Ed25519 public key) without verifying.
///
/// This proves NOTHING about the blob — no signature, no signing context, no kind
/// (it reads the header of an event, attestation, pairing bundle, or foreign junk
/// alike). Any decision based on it must be followed by a context-bound
/// verification (`verify_with` / `verify_self_described` / the token verifiers).
pub fn key_id(signed_bytes: &[u8]) -> Result<Vec<u8>, EventError> {
    use coset::{CborSerializable, CoseSign1};
    let sign1 = CoseSign1::from_slice(signed_bytes).map_err(|e| EventError::Cose(e.to_string()))?;
    Ok(sign1.protected.header.key_id)
}

/// Verify `signed_bytes` against a known key — in the event context (ADR-0040) —
/// and decode the body. This is the safety-critical seam (§9 / ADR-0002) that moves
/// into an in-DB pgrx gate in production so no unverified row can ever enter the log.
pub fn verify_with(signed_bytes: &[u8], vk: &VerifyingKey) -> Result<EventBody, EventError> {
    let payload = cose_verify1_in_context(signed_bytes, vk, CTX_EVENT)?;
    ciborium::from_reader(&payload[..]).map_err(|e| EventError::Cbor(e.to_string()))
}

/// Verify using the self-described key id (skeleton convenience — see the note on
/// [`generate_key`]; the registry replaces "trust the embedded key" in production).
pub fn verify_self_described(signed_bytes: &[u8]) -> Result<EventBody, EventError> {
    let (key_bytes, payload) = cose_verify1_self_described(signed_bytes, CTX_EVENT)?;
    let body: EventBody =
        ciborium::from_reader(&payload[..]).map_err(|e| EventError::Cbor(e.to_string()))?;
    // Bind the body's claimed signer to the key the signature actually verified
    // against. The COSE header key is what the signature *proves*; body.signer_key_id
    // is what the registry resolves and what the projection records as the author.
    // If they may disagree, a holder of ANY (even unenrolled) key can author events
    // that verify yet are ATTRIBUTED to an enrolled victim — forged authorship that
    // also leaves signed_bytes (header key) inconsistent with the signer_key_id
    // column. The signature must prove the claimed origin (founding principle 2).
    if body.signer_key_id != hex::encode(key_bytes) {
        return Err(EventError::SignerKeyMismatch);
    }
    Ok(body)
}

/// A body whose signature this node has verified, carrying the key the signature actually
/// used (#412).
///
/// The point of the wrapper is that a plain [`EventBody`] — the thing a deserialiser hands
/// you — cannot produce a [`VerifiedKid`], so grading authorship cannot be reached from an
/// unverified blob **by accident**. Be precise about the strength of that claim: it is not
/// that a `VerifiedKid` is obtainable from nowhere else, because
/// [`VerifiedKid::from_event_log_column`] is public and its premise is one the compiler
/// cannot check. What this type removes is the *path of least resistance* — the forgeable
/// line that used to be the natural one to write. The remaining route requires naming a
/// constructor whose name contradicts what a wrong caller would be doing.
#[derive(Debug)]
pub struct VerifiedEvent {
    body: EventBody,
    /// Hex of the key the COSE signature verified against. Equal to `body.signer_key_id`
    /// by construction: [`verify_self_described`] refuses the pair when they disagree.
    signer_kid_hex: String,
}

impl VerifiedEvent {
    /// The verified body.
    pub fn body(&self) -> &EventBody {
        &self.body
    }

    /// Take the body out, once the caller is done with the proof.
    pub fn into_body(self) -> EventBody {
        self.body
    }

    /// The signer, as a value that carries its provenance in its type.
    ///
    /// Mints through the crate-private `from_verified_signature`, NOT through
    /// `from_event_log_column`: this value never came from a column, and using the DB
    /// constructor here would plant a permanent false positive in the one audit
    /// [`VerifiedKid`] actually relies on — a grep for call sites asserting DB provenance.
    pub fn signer(&self) -> VerifiedKid<'_> {
        VerifiedKid::from_verified_signature(&self.signer_kid_hex)
    }
}

/// Verify self-described bytes and return the body TOGETHER WITH its verified signer.
///
/// The same check as [`verify_self_described`] — this adds no leniency and no strictness —
/// but the result cannot be confused with a deserialised body, which is the whole of #412.
/// Prefer it wherever the signer is about to be used for a trust decision (authorship
/// grading, display of "authenticated by"); [`verify_self_described`] stays for callers
/// that only need the content.
pub fn verify_self_described_event(signed_bytes: &[u8]) -> Result<VerifiedEvent, EventError> {
    let body = verify_self_described(signed_bytes)?;
    // Taken from the body only AFTER the bind above proved it equals the key the
    // signature used; the two are the same string by then, and this is the one place
    // allowed to rely on that.
    let signer_kid_hex = body.signer_key_id.clone();
    Ok(VerifiedEvent {
        body,
        signer_kid_hex,
    })
}

/// Mechanically derive the §3.13 plaintext legibility twin from a body. This is BOTH the
/// canonical generic *authoring* renderer (a conformant author materialises this into the body
/// via `materialise_generic_twin`, then signs it in — ADR-0039) AND the crude shape the floor
/// falls back to when an event arrives without an authored twin. Crude on purpose: derivable by
/// *any* node from the structured content, so a node generations behind still reads it as prose.
pub fn plaintext_twin(body: &EventBody) -> String {
    let when = body.t_effective.as_deref().unwrap_or("(time unknown)");
    let content = serde_json::to_string_pretty(&body.payload).unwrap_or_default();
    format!(
        "[{}] {} for patient {} (recorded {}:{} @ {}; effective {})\n{}",
        body.event_type,
        body.schema_version,
        body.patient_id,
        body.hlc.wall,
        body.hlc.counter,
        body.hlc.node_origin,
        when,
        content,
    )
}

/// True iff a twin is present and not just whitespace. The single blank-test shared by
/// `resolve_twin` and `materialise_generic_twin` (DRY).
///
/// This is the RUST HALF OF A CROSS-BOUNDARY CONTRACT, which is why it is public: the in-DB
/// floor answers the same question in SQL (`cairn_twin_is_present`, db/005_submit.sql), and
/// the two must agree exactly or the same signed event can be judged differently on two
/// nodes — `cairn_event_twin` is also the remote-apply gate (db/020) and RAISEs for a
/// hard-require type, so a disagreement is a set-union convergence break (issue #75).
/// `crates/cairn-node/tests/twin_blank_parity.rs` holds the two sides to that equality
/// exhaustively; keep any change here in step with the SQL class.
///
/// "Whitespace" means Unicode `White_Space=Yes` — `str::trim` uses `char::is_whitespace`,
/// so U+00A0 NO-BREAK SPACE and friends count as blank, while the zero-width look-alikes
/// U+200B and U+FEFF do NOT (they are `White_Space=No`, hence present).
pub fn twin_is_present(twin: Option<&str>) -> bool {
    matches!(twin, Some(t) if !t.trim().is_empty())
}

/// Resolve the twin to STORE for an event, following the globalised-twin rule (ADR-0039):
/// prefer the author-materialised twin (principle 11 — the author renders it faithfully and
/// signs it in, so a reader generations behind never re-derives from a schema it may not
/// understand); fall back to the mechanically-derived twin only when the author left it absent
/// or blank (an older / non-conformant peer). The in-DB floor (db/005 `cairn_event_twin`)
/// mirrors this exact rule for the validated write door — keep the two in sync; the blank-test
/// itself is shared as [`twin_is_present`] / SQL `cairn_twin_is_present`.
/// Note: the derived (fallback) twin is a non-authoritative LOCAL projection — two nodes may
/// render a twin-less event's derived twin differently, but the signed body is the convergent
/// artifact, so this never breaks set-union.
pub fn resolve_twin(body: &EventBody) -> String {
    if twin_is_present(body.plaintext_twin.as_deref()) {
        // Safe: twin_is_present guarantees Some(non-blank).
        body.plaintext_twin.clone().unwrap()
    } else {
        plaintext_twin(body)
    }
}

/// Materialise the generic authored twin into a body BEFORE signing, so a conformant author
/// globalises the §3.13 twin in one call (ADR-0039). Idempotent: an already-authored twin
/// (e.g. a demographic builder's tailored twin) is left untouched, so this is safe to call on
/// any body. Must run before `sign`, as the twin becomes part of the signed/content-addressed body.
pub fn materialise_generic_twin(mut body: EventBody) -> EventBody {
    if !twin_is_present(body.plaintext_twin.as_deref()) {
        body.plaintext_twin = Some(plaintext_twin(&body));
    }
    body
}

/// Bet B (B4) — Ed25519 sign/verify throughput, ops/s. Pure CPU; the number that
/// matters on ARM (a Pi), where the safety-critical verify gate must keep up with
/// sync + chart reads.
pub fn bench_sign_verify(iters: u32) -> (f64, f64) {
    use ed25519_dalek::{Signer, Verifier};
    // House rule 6: bench key material is DERIVED at runtime, never a byte literal —
    // a literal in a crypto context re-trips CodeQL's hard-coded-value query (#146),
    // and keeping that query literal-free keeps it live for production code.
    let sk = SigningKey::from_bytes(&std::array::from_fn(|i| (i as u8).wrapping_add(7)));
    let vk = sk.verifying_key();
    let msg = vec![0xABu8; 512]; // a representative signed-event size (~A5: ~500 B)

    let t = std::time::Instant::now();
    for _ in 0..iters {
        std::hint::black_box(sk.sign(&msg));
    }
    let sign_per_s = iters as f64 / t.elapsed().as_secs_f64();

    let sig = sk.sign(&msg);
    let t = std::time::Instant::now();
    for _ in 0..iters {
        vk.verify(&msg, &sig).unwrap();
    }
    let verify_per_s = iters as f64 / t.elapsed().as_secs_f64();
    (sign_per_s, verify_per_s)
}

/// Bet B (B4) — SHA-256 vs BLAKE3 hashing throughput, MB/s each. This is the one
/// input that could revisit ADR-0015's *provisional* blob-digest default: if BLAKE3
/// is not faster than SHA-256 on ARM and offers no offsetting benefit, revisit.
pub fn bench_hash_mbps(total_mb: usize) -> (f64, f64) {
    use sha2::{Digest, Sha256};
    let buf = vec![0x5Au8; 1 << 20]; // 1 MiB

    let t = std::time::Instant::now();
    for _ in 0..total_mb {
        std::hint::black_box(Sha256::digest(&buf));
    }
    let sha = total_mb as f64 / t.elapsed().as_secs_f64();

    let t = std::time::Instant::now();
    for _ in 0..total_mb {
        std::hint::black_box(blake3::hash(&buf));
    }
    let blake = total_mb as f64 / t.elapsed().as_secs_f64();
    (sha, blake)
}

/// A §3.9 contributor: who contributed, in what role, and — only when an
/// attestation token backs it — whether they bear responsibility. The agent
/// authors with role `triaged` and `responsibility = None`, so "AI-generated /
/// un-vouched" is emergent (C1): there is no `is_ai` flag anywhere.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Contributor {
    pub actor_id: String,
    // TODO: a closed ContributorRole enum (ADR-0028) — String for the spike
    pub role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responsibility: Option<String>,
}

/// Render a contributor set as the JSON that rides in the signed body's
/// `contributors` field (and lands in `event_log.contributors`).
pub fn contributors_json(set: &[Contributor]) -> serde_json::Value {
    serde_json::to_value(set).expect("contributor set serializes")
}

/// The payload of an attestation token: a human (or attesting actor) binds their
/// key and a responsibility-bearing role to a specific event's content-address.
/// Signed as a COSE_Sign1, verified in-DB by cairn_pgx (ADR-0008: the token, never
/// the DB session, is what confers responsibility / stops a forged human author).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AttestationBody {
    pub content_address_hex: String,
    pub attester_key_id: String,
    pub role: String,
}

/// Sign an attestation token over `content_address` (a COSE_Sign1, Ed25519, bound
/// to [`CTX_ATTESTATION`]).
pub fn sign_attestation(
    content_address: &[u8],
    attester_key_id: &str,
    role: &str,
    sk: &(impl EventSigner + ?Sized),
) -> Result<Vec<u8>, EventError> {
    let body = AttestationBody {
        content_address_hex: hex::encode(content_address),
        attester_key_id: attester_key_id.to_string(),
        role: role.to_string(),
    };
    let mut payload = Vec::new();
    ciborium::into_writer(&body, &mut payload).map_err(|e| EventError::Cbor(e.to_string()))?;
    cose_sign1_in_context(payload, sk, CTX_ATTESTATION)
}

/// Verify an attestation token against `vk`, confirm it binds `content_address`, AND
/// confirm the token's CLAIMED `attester_key_id` is the key that actually signed it.
///
/// That last check mirrors the event-side `signer_key_id` gate (see `verify_self_described`
/// / `SignerKeyMismatch`): without it, the `attester_key_id` field is forgeable attribution
/// to any consumer that reads it out of a stored token (audit UI, re-verification on sync) —
/// the signature would verify while naming a different attester. Responsibility attribution
/// (ADR-0007) must not be forgeable, so the claimed key must equal the verifying key.
pub fn verify_attestation(token: &[u8], content_address: &[u8], vk: &VerifyingKey) -> bool {
    // Context-bound verification (ADR-0040): a signature minted for any other
    // context — an event, a pairing bundle, a pre-ADR-0040 uncontextualized blob —
    // fails here regardless of whether its payload would parse as an attestation.
    // COSE_Sign1 signs over the payload in its TBS structure, so the payload
    // returned is exactly the bytes that were verified.
    let payload = match cose_verify1_in_context(token, vk, CTX_ATTESTATION) {
        Ok(p) => p,
        Err(_) => return false,
    };
    let body: AttestationBody = match ciborium::from_reader(&payload[..]) {
        Ok(b) => b,
        Err(_) => return false,
    };
    body.content_address_hex == hex::encode(content_address)
        && body.attester_key_id == hex::encode(vk.to_bytes())
}

/// Recursively sort object keys so the encoding is canonical regardless of input
/// key order, then return the value re-built with BTreeMap-ordered objects.
fn canonicalize(v: &serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match v {
        Value::Object(m) => {
            let mut sorted = serde_json::Map::new();
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            for k in keys {
                sorted.insert(k.clone(), canonicalize(&m[k]));
            }
            Value::Object(sorted)
        }
        Value::Array(a) => Value::Array(a.iter().map(canonicalize).collect()),
        other => other.clone(),
    }
}

/// Content-address of an arbitrary JSON value: the `0x1220` sha2-256 multihash of
/// its canonical CBOR encoding. Used to derive an actor's identity from its pinned
/// determinant set (Spike 0002 / ADR-0011), so identity is the *hash of what is
/// pinned* — bumping any determinant (incl. skill_epoch) yields a new identity.
/// Determinant values are expected to be strings (model/version/skill_epoch); integer
/// numbers encode deterministically, but float values are NOT guaranteed stable across
/// serialization round-trips and must not be used as determinants.
pub fn canonical_json_address(v: &serde_json::Value) -> Vec<u8> {
    let canon = canonicalize(v);
    let mut cbor = Vec::new();
    ciborium::into_writer(&canon, &mut cbor).expect("canonical json encodes to CBOR");
    use sha2::{Digest, Sha256};
    let mut out = SHA2_256_MULTIHASH_PREFIX.to_vec();
    out.extend_from_slice(&Sha256::digest(&cbor));
    out
}

/// A human-verifiable short fingerprint of an Ed25519 public key (hex): the
/// sha2-256 of the 32 key bytes, rendered as five 4-hex-digit groups. This is the
/// out-of-band code an operator reads aloud / scans to confirm a peer's identity
/// at pairing (the MITM antidote — ADR-0017 §7). Display-only; the DB pins the key.
pub fn short_fingerprint(pubkey_hex: &str) -> Result<String, EventError> {
    use sha2::{Digest, Sha256};
    let raw = hex::decode(pubkey_hex).map_err(|_| EventError::BadKeyId)?;
    if raw.len() != 32 {
        return Err(EventError::BadKeyId);
    }
    let digest = Sha256::digest(&raw);
    let groups: Vec<String> = digest[..10]
        .chunks(2)
        .map(|c| format!("{:02X}{:02X}", c[0], c[1]))
        .collect();
    Ok(groups.join("-"))
}

/// The out-of-band pairing offer (ADR-0017 §7): a signed, operator-carried bundle
/// that introduces one node to another. The fingerprint is the human check; the
/// pubkey is what the trust set pins.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PairingBundle {
    pub node_id_hex: String,
    pub pubkey_hex: String,
    pub address: String,
    pub fingerprint: String,
    pub nonce: String,
    pub hlc: Hlc,
}

/// Sign a pairing bundle as a COSE_Sign1 (Ed25519, bound to [`CTX_PAIRING`]).
pub fn sign_pairing_bundle(b: &PairingBundle, sk: &SigningKey) -> Result<Vec<u8>, EventError> {
    let mut payload = Vec::new();
    ciborium::into_writer(b, &mut payload).map_err(|e| EventError::Cbor(e.to_string()))?;
    cose_sign1_in_context(payload, sk, CTX_PAIRING)
}

/// Verify a pairing bundle against the key it embeds — in the pairing context
/// (ADR-0040) — and confirm it does not lie about its own fingerprint (the
/// fingerprint must derive from the embedded key).
pub fn verify_pairing_bundle(token: &[u8]) -> Result<PairingBundle, EventError> {
    // The bundle is self-described: the claimed key comes from the blob's own
    // protected header and is proven by the context-bound verification (one
    // parse — see `cose_verify1_self_described`).
    let (key_bytes, payload) = cose_verify1_self_described(token, CTX_PAIRING)?;
    let b: PairingBundle =
        ciborium::from_reader(&payload[..]).map_err(|e| EventError::Cbor(e.to_string()))?;
    // The bundle must be honest about the key it carries and that key's fingerprint.
    if b.pubkey_hex != hex::encode(key_bytes) || b.fingerprint != short_fingerprint(&b.pubkey_hex)?
    {
        return Err(EventError::SignerKeyMismatch);
    }
    Ok(b)
}

/// The unwrap-key certificate's CBOR payload: binds a node's X25519 DEK-unwrap
/// public key to its Ed25519 identity. `kid` duplicates the COSE protected key
/// id inside the signed payload (checked for equality at verify, same shape as
/// [`PairingBundle`]'s `pubkey_hex`/fingerprint binding) so the payload alone
/// is self-describing to an offline reader — principle 11 — without requiring
/// COSE-header tooling to know who issued it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct UnwrapKeyCertBody {
    kid: String,
    x25519_pub: String,
}

/// A node's signed unwrap-key certificate: binds its X25519 public unwrap key
/// to its Ed25519 identity, in its own ADR-0040 signing context so it can
/// never be replayed as an event or attestation. CBOR payload:
/// `{"kid": <hex ed25519 pub>, "x25519_pub": <hex 32 bytes>}`.
pub fn sign_unwrap_key_cert(
    sk: &SigningKey,
    x25519_pub: &PublicKey32,
) -> Result<Vec<u8>, EventError> {
    let body = UnwrapKeyCertBody {
        kid: hex::encode(sk.verifying_key().to_bytes()),
        x25519_pub: hex::encode(x25519_pub.as_bytes()),
    };
    let mut payload = Vec::new();
    ciborium::into_writer(&body, &mut payload).map_err(|e| EventError::Cbor(e.to_string()))?;
    cose_sign1_in_context(payload, sk, CTX_UNWRAP_KEY)
}

/// Verify a cert and return (signer hex kid, X25519 public key). Self-described
/// like [`verify_pairing_bundle`]: the claimed signer comes from the blob's own
/// protected header (`cose_verify1_self_described`, one parse), and the payload
/// must be honest about that key — a cert whose `kid` field disagrees with the
/// key that actually signed it is rejected the same way `verify_pairing_bundle`
/// rejects a bundle lying about its own pubkey, via the dedicated
/// [`EventError::CertKidMismatch`] (kept distinct from `SignerKeyMismatch`,
/// whose message names `body`/`signer_key_id` — an event-body-specific phrasing
/// that would be a lie if reused here), so the returned kid can never be forged
/// attribution.
///
/// Point validation: the all-zero encoding is Curve25519's canonical identity
/// point (order 1), so a cert advertising it is refused here — the cheapest
/// sound check available without performing a DH (x25519-dalek exposes no
/// direct point-validation API, and every OTHER low-order point looks like an
/// ordinary 32 bytes to this function). The full `was_contributory()` check
/// against non-identity low-order points runs where it is actually
/// load-bearing: at wrap/unwrap time in `seal.rs`, on the live DH shared
/// secret, regardless of what any cert claims.
pub fn verify_unwrap_key_cert(bytes: &[u8]) -> Result<(String, PublicKey32), EventError> {
    let (key_bytes, payload) = cose_verify1_self_described(bytes, CTX_UNWRAP_KEY)?;
    let body: UnwrapKeyCertBody =
        ciborium::from_reader(&payload[..]).map_err(|e| EventError::Cbor(e.to_string()))?;
    if body.kid != hex::encode(key_bytes) {
        return Err(EventError::CertKidMismatch);
    }
    let raw = hex::decode(&body.x25519_pub)
        .map_err(|_| EventError::Seal("malformed x25519_pub hex".into()))?;
    let x25519_pub = PublicKey32::from_slice(&raw)
        .ok_or_else(|| EventError::Seal("x25519_pub must be 32 bytes".into()))?;
    if x25519_pub.as_bytes() == &[0u8; 32] {
        return Err(EventError::Seal(
            "x25519_pub is the identity point (non-contributory)".into(),
        ));
    }
    Ok((body.kid, x25519_pub))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::Signer;
    use serde_json::json;

    fn sample() -> EventBody {
        EventBody {
            event_id: uuid::Uuid::now_v7().to_string(),
            patient_id: uuid::Uuid::now_v7().to_string(),
            event_type: "patient.amended".into(),
            schema_version: "patient/1".into(),
            hlc: Hlc {
                wall: 1_700_000_000_000,
                counter: 0,
                node_origin: "cape-york".into(),
            },
            t_effective: Some("2026-06-16T00:00:00Z".into()),
            signer_key_id: String::new(),
            // ADR-0051 ratified vocabulary — keep even pure wire fixtures conformant,
            // so nobody copy-pastes a shape the floor doors would refuse.
            contributors: json!([{"actor_id": "test-author-key", "role": "authored"}]),
            payload: json!({"name": "Test Patient", "dob": "1980-01-01", "sex": "F"}),
            attachments: vec![],
            plaintext_twin: None,
            clock_grade: ClockGrade::SelfAsserted,
            safety: None,
        }
    }

    // Bet A2 in miniature: a signed event survives a round-trip through bytes,
    // verifies, and any tampering is detected.
    #[test]
    fn sign_roundtrip_verifies_and_detects_tampering() {
        let (sk, kid) = generate_key().unwrap();
        let mut body = sample();
        body.signer_key_id = kid;

        let signed = sign(&body, &sk).unwrap();

        // Same bytes -> same content address (idempotent set-union, §3.14).
        assert_eq!(signed.content_address, event_address(&signed.signed_bytes));
        assert_eq!(signed.content_address[0..2], SHA2_256_MULTIHASH_PREFIX);

        // Round-trip the verbatim bytes (the "wire") and verify.
        let on_wire = signed.signed_bytes.clone();
        let decoded = verify_self_described(&on_wire).unwrap();
        assert_eq!(decoded, body);

        // Flip one byte of the payload region -> verification must fail.
        let mut tampered = signed.signed_bytes.clone();
        let mid = tampered.len() / 2;
        tampered[mid] ^= 0x01;
        assert!(verify_self_described(&tampered).is_err());
    }

    // Spike 0002 review (attribution forgery): signing with one key while claiming
    // another's signer_key_id must be rejected. The registry resolves the actor and
    // the projection records the author from signer_key_id, so it has to be bound to
    // the key the signature actually verified against.
    #[test]
    fn verify_rejects_body_claiming_a_different_signer_key() {
        let (sk, _kid) = generate_key().unwrap();
        let (_victim_sk, victim_kid) = generate_key().unwrap();
        let mut body = sample();
        body.signer_key_id = victim_kid; // claim the victim's key id...
        let signed = sign(&body, &sk).unwrap(); // ...but sign with our own key
        match verify_self_described(&signed.signed_bytes) {
            Err(EventError::SignerKeyMismatch) => {}
            other => panic!("expected SignerKeyMismatch, got {other:?}"),
        }
    }

    #[test]
    fn blob_address_is_blake3_multihash() {
        let a = blob_address(b"DICOM bytes here");
        assert_eq!(a[0..2], BLAKE3_MULTIHASH_PREFIX);
        assert_eq!(a.len(), 34);
        assert_eq!(&a[2..], blake3::hash(b"DICOM bytes here").as_bytes());
    }

    // Smoke tests for the Bet B microbenchmarks: a tiny iteration count proves the
    // crypto path runs end-to-end (sign/verify succeeds, both hashes produce a rate),
    // independent of the production numbers a release build on a Pi would yield.
    #[test]
    fn bench_sign_verify_runs() {
        let (sign_per_s, verify_per_s) = bench_sign_verify(4);
        assert!(sign_per_s > 0.0, "sign throughput should be positive");
        assert!(verify_per_s > 0.0, "verify throughput should be positive");
    }

    #[test]
    fn bench_hash_mbps_runs() {
        let (sha, blake) = bench_hash_mbps(2);
        assert!(sha > 0.0, "SHA-256 throughput should be positive");
        assert!(blake > 0.0, "BLAKE3 throughput should be positive");
    }

    #[test]
    fn outboard_root_equals_blob_address() {
        let data = vec![0x33u8; 700_000];
        let ob = blob_outboard(&data);
        // The bao root must equal the BLAKE3 root we content-address by.
        let addr = blob_address(&data);
        let root = blake3_root_from_address(&addr).unwrap();
        // Ground truth: the bao root (checked inside blob_outboard) and the recovered
        // address root must both equal the plain BLAKE3 hash of the content.
        assert_eq!(root, blake3::hash(&data));
        let slice = extract_slice(&data, &ob, 0, data.len() as u64).unwrap();
        let got = verify_slice(&slice, &root, 0, data.len() as u64).unwrap();
        assert_eq!(got, data);
    }

    #[test]
    fn verify_slice_accepts_good_and_rejects_bad() {
        let data: Vec<u8> = (0..600_000u32).map(|i| (i % 251) as u8).collect();
        let ob = blob_outboard(&data);
        let addr = blob_address(&data);
        let root = blake3_root_from_address(&addr).unwrap();

        let (start, len) = (256u64 * 1024, 256u64 * 1024);
        let slice = extract_slice(&data, &ob, start, len).unwrap();

        // Good slice verifies and returns the right bytes.
        let got = verify_slice(&slice, &root, start, len).unwrap();
        assert_eq!(got, data[start as usize..(start + len) as usize]);

        // Tampered slice bytes -> reject.
        let mut bad = slice.clone();
        let m = bad.len() / 2;
        bad[m] ^= 0x01;
        assert!(verify_slice(&bad, &root, start, len).is_err());

        // Right slice, wrong claimed offset -> reject.
        assert!(verify_slice(&slice, &root, 0, len).is_err());

        // Right slice, wrong claimed length -> reject (a source can't relabel a
        // slice's span any more than it can its offset or bytes).
        assert!(verify_slice(&slice, &root, start, len * 2).is_err());

        // Right slice, wrong root -> reject.
        let other = blake3_root_from_address(&blob_address(b"different")).unwrap();
        assert!(verify_slice(&slice, &other, start, len).is_err());
    }

    #[test]
    fn canonical_json_address_recurses_into_nested_objects_and_arrays() {
        let a = canonical_json_address(&json!({
            "outer": {"z": 1, "a": 2},
            "list": [{"y": "1", "x": "2"}]
        }));
        let b = canonical_json_address(&json!({
            "list": [{"x": "2", "y": "1"}],
            "outer": {"a": 2, "z": 1}
        }));
        assert_eq!(
            a, b,
            "nested object/array key order must not change the address"
        );
    }

    #[test]
    fn canonical_json_address_is_stable_under_key_order() {
        let a = canonical_json_address(&json!({"model": "m", "version": "1", "skill_epoch": "e"}));
        let b = canonical_json_address(&json!({"version": "1", "skill_epoch": "e", "model": "m"}));
        assert_eq!(a, b, "address must not depend on key order");
        assert_eq!(a[0..2], SHA2_256_MULTIHASH_PREFIX);
        assert_eq!(a.len(), 34);

        // A different pinned value yields a different actor identity (the C4 supersede trigger).
        let c = canonical_json_address(&json!({"model": "m", "version": "1", "skill_epoch": "e2"}));
        assert_ne!(a, c);
    }

    #[test]
    fn attestation_binds_key_and_content_address() {
        let (sk, kid) = generate_key().unwrap();
        let vk = sk.verifying_key();
        let ca = event_address(b"some signed event bytes");

        let token = sign_attestation(&ca, &kid, "attested", &sk).unwrap();
        assert!(
            verify_attestation(&token, &ca, &vk),
            "valid token for right key + address"
        );

        // Wrong content-address -> reject (a token cannot be replayed onto another event).
        let other = event_address(b"a different event");
        assert!(!verify_attestation(&token, &other, &vk));

        // Wrong key -> reject (a forged attester does not verify). Derived, not a
        // literal (house rule 6 / #146).
        let other_vk = SigningKey::from_bytes(&std::array::from_fn(|i| (i as u8).wrapping_add(5)))
            .verifying_key();
        assert!(!verify_attestation(&token, &ca, &other_vk));

        // Tampered token bytes -> reject.
        let mut bad = token.clone();
        let m = bad.len() / 2;
        bad[m] ^= 0x01;
        assert!(!verify_attestation(&bad, &ca, &vk));
    }

    #[test]
    fn attestation_rejects_forged_attester_key_id() {
        // Review fix M7: a token that SIGNS with sk but CLAIMS a different attester in the
        // payload must be rejected — otherwise the attester_key_id field is forgeable
        // attribution to any consumer that reads it out of a stored token.
        let (sk, _kid) = generate_key().unwrap();
        let vk = sk.verifying_key();
        let ca = event_address(b"evt");
        // Claim a victim's key id while signing with our own key. Derived, not a
        // literal (house rule 6 / #146).
        let victim_kid = hex::encode(
            SigningKey::from_bytes(&std::array::from_fn(|i| (i as u8).wrapping_add(9)))
                .verifying_key()
                .to_bytes(),
        );
        let forged = sign_attestation(&ca, &victim_kid, "attested", &sk).unwrap();
        // Signature verifies against vk and the content-address matches, but the claimed
        // attester_key_id != hex(vk), so the binding check must reject it.
        assert!(
            !verify_attestation(&forged, &ca, &vk),
            "a token whose attester_key_id != signing key must be rejected"
        );
    }

    #[test]
    fn agent_contributor_is_unvouched_by_construction() {
        let set = vec![Contributor {
            actor_id: "agent-aid".into(),
            role: "triaged".into(),
            responsibility: None,
        }];
        let v = contributors_json(&set);
        // role present, NO responsibility key, NO is_ai flag anywhere (C1).
        assert_eq!(v[0]["role"], json!("triaged"));
        assert!(v[0].get("responsibility").is_none());
        assert!(v[0].get("is_ai").is_none());
    }

    #[test]
    fn attested_contributor_serializes_responsibility_key() {
        let set = vec![Contributor {
            actor_id: "clinician-aid".into(),
            role: "attested".into(),
            responsibility: Some("authored".into()),
        }];
        let v = contributors_json(&set);
        assert_eq!(v[0]["role"], json!("attested"));
        assert_eq!(v[0]["responsibility"], json!("authored"));
    }

    #[test]
    fn fingerprint_is_deterministic_and_keyed() {
        let (_sk, kid) = generate_key().unwrap();
        let fp1 = short_fingerprint(&kid).unwrap();
        let fp2 = short_fingerprint(&kid).unwrap();
        assert_eq!(fp1, fp2, "same key -> same fingerprint");
        let (_sk2, kid2) = generate_key().unwrap();
        assert_ne!(
            fp1,
            short_fingerprint(&kid2).unwrap(),
            "different key -> different fingerprint"
        );
        assert!(short_fingerprint("not-hex").is_err());
    }

    // A None authored-twin must NOT change the wire bytes vs. the pre-field shape,
    // so every existing event's content-address is preserved (append-only, principle 1).
    // `clock_grade` (issue #216 / ADR-0058) is mandatory (no skip_serializing_if), so it
    // is carried on BOTH sides here — this test is specifically about `plaintext_twin`'s
    // optional-trailing-field pattern, not clock_grade's, so clock_grade is held constant
    // and appended last on `LegacyBody` too (matching EventBody's true field order once
    // the absent `plaintext_twin` slot is skipped).
    #[test]
    fn twin_absent_is_wire_identical_to_pre_field_shape() {
        #[derive(serde::Serialize)]
        struct LegacyBody<'a> {
            event_id: &'a str,
            patient_id: &'a str,
            event_type: &'a str,
            schema_version: &'a str,
            hlc: &'a Hlc,
            t_effective: Option<String>,
            signer_key_id: &'a str,
            contributors: &'a serde_json::Value,
            payload: &'a serde_json::Value,
            attachments: &'a Vec<Attachment>,
            clock_grade: ClockGrade,
        }
        let hlc = Hlc {
            wall: 1,
            counter: 0,
            node_origin: "n".into(),
        };
        let contributors = serde_json::json!([{"actor_id": "k", "role": "triaged"}]);
        let payload = serde_json::json!({"text": "hi"});
        let attachments: Vec<Attachment> = vec![];
        let legacy = LegacyBody {
            event_id: "e",
            patient_id: "p",
            event_type: "note.added",
            schema_version: "advisory/1",
            hlc: &hlc,
            t_effective: None,
            signer_key_id: "k",
            contributors: &contributors,
            payload: &payload,
            attachments: &attachments,
            clock_grade: ClockGrade::SelfAsserted,
        };
        let body = EventBody {
            event_id: "e".into(),
            patient_id: "p".into(),
            event_type: "note.added".into(),
            schema_version: "advisory/1".into(),
            hlc: hlc.clone(),
            t_effective: None,
            signer_key_id: "k".into(),
            contributors: contributors.clone(),
            payload: payload.clone(),
            attachments: vec![],
            plaintext_twin: None,
            clock_grade: ClockGrade::SelfAsserted,
            safety: None,
        };
        let mut legacy_bytes = Vec::new();
        ciborium::into_writer(&legacy, &mut legacy_bytes).unwrap();
        assert_eq!(
            canonical_cbor(&body).unwrap(),
            legacy_bytes,
            "None twin must encode byte-identically to the pre-field shape"
        );
    }

    // Issue #216 review (Finding 1): the additive-only guarantee for `clock_grade` must
    // be proven against a GENUINE field-absent wire blob, not a current-shape body that
    // already carries the field (the bug in the old
    // `tests/clock_grade.rs::absent_grade_deserializes_to_unknown`, which signed a body
    // that already had `clock_grade` set, so it proved nothing about a pre-#216 blob).
    // Because `EventBody` now has `clock_grade` as a mandatory (non-`Option`) field,
    // there is no way to construct a field-absent body via the typed `EventBody`
    // literal — the only way to get a genuine field-absent CBOR encoding is a private
    // struct that mirrors `EventBody` exactly minus `clock_grade`, same pattern as
    // `twin_absent_is_wire_identical_to_pre_field_shape` above. Sign the resulting
    // bytes through the SAME private `cose_sign1_in_context` call `sign()` makes (not a
    // higher-level helper), so this is a real COSE_Sign1 over a field-absent payload —
    // then verify it through the real `verify_self_described` wire path and check the
    // decoded body reads `Unknown`.
    #[test]
    fn pre_216_signed_blob_without_clock_grade_verifies_and_defaults_to_unknown() {
        #[derive(serde::Serialize)]
        struct LegacyBody<'a> {
            event_id: &'a str,
            patient_id: &'a str,
            event_type: &'a str,
            schema_version: &'a str,
            hlc: &'a Hlc,
            t_effective: Option<String>,
            signer_key_id: &'a str,
            contributors: &'a serde_json::Value,
            payload: &'a serde_json::Value,
            attachments: &'a Vec<Attachment>,
            #[serde(skip_serializing_if = "Option::is_none")]
            plaintext_twin: Option<&'a str>,
            // NOTE: deliberately no `clock_grade` field — this is the pre-#216 wire
            // shape the real fleet has millions of bytes of on disk already.
        }

        // Derived at runtime, not a literal (house rule 6).
        let (sk, kid) = generate_key().unwrap();
        let hlc = Hlc {
            wall: 1,
            counter: 0,
            node_origin: "n".into(),
        };
        let contributors = serde_json::json!([{"actor_id": "k", "role": "recorded"}]);
        let payload = serde_json::json!({"text": "a pre-existing note"});
        let attachments: Vec<Attachment> = vec![];
        let legacy = LegacyBody {
            event_id: "e",
            patient_id: "p",
            event_type: "note.added",
            schema_version: "advisory/1",
            hlc: &hlc,
            t_effective: None,
            signer_key_id: &kid,
            contributors: &contributors,
            payload: &payload,
            attachments: &attachments,
            plaintext_twin: None,
        };

        // Same canonical-CBOR encode path `canonical_cbor` uses, then sign the raw
        // payload bytes via the same private call `sign()` makes.
        let mut payload_bytes = Vec::new();
        ciborium::into_writer(&legacy, &mut payload_bytes).unwrap();
        let signed_bytes = cose_sign1_in_context(payload_bytes, &sk, CTX_EVENT).unwrap();

        // A blob predating the field must still verify — additive-only in fact, not
        // merely in the doc comment.
        let decoded = verify_self_described(&signed_bytes)
            .expect("a pre-#216 signed blob (no clock_grade key at all) must still verify");
        assert_eq!(
            decoded.clock_grade,
            ClockGrade::Unknown,
            "a field-absent body must read clock_grade as Unknown off the real wire path"
        );
    }

    // Bytes authored before the field existed must still decode (forward-compat).
    // Encode from a GENUINE pre-field struct (no `plaintext_twin` at all) so this test
    // is self-contained: it proves the decode path defaults a missing key to None on
    // its own, and would still catch a regression even if `skip_serializing_if` were
    // removed (it does not rely on the wire-identity test holding).
    #[test]
    fn legacy_bytes_decode_with_twin_none() {
        #[derive(serde::Serialize)]
        struct LegacyBody<'a> {
            event_id: &'a str,
            patient_id: &'a str,
            event_type: &'a str,
            schema_version: &'a str,
            hlc: &'a Hlc,
            t_effective: Option<String>,
            signer_key_id: &'a str,
            contributors: &'a serde_json::Value,
            payload: &'a serde_json::Value,
            attachments: &'a Vec<Attachment>,
        }
        let hlc = Hlc {
            wall: 1,
            counter: 0,
            node_origin: "n".into(),
        };
        let contributors = serde_json::json!([]);
        let payload = serde_json::json!({});
        let attachments: Vec<Attachment> = vec![];
        let legacy = LegacyBody {
            event_id: "e",
            patient_id: "p",
            event_type: "note.added",
            schema_version: "advisory/1",
            hlc: &hlc,
            t_effective: None,
            signer_key_id: "k",
            contributors: &contributors,
            payload: &payload,
            attachments: &attachments,
        };
        let mut bytes = Vec::new();
        ciborium::into_writer(&legacy, &mut bytes).unwrap();
        let decoded: EventBody = ciborium::from_reader(&bytes[..]).unwrap();
        assert_eq!(
            decoded.plaintext_twin, None,
            "a missing plaintext_twin key must decode to None (serde default)"
        );
    }

    // Task 2: EventBody.attachments now holds real Attachment values (Task 1's shape),
    // not the walking-skeleton AttachmentRef stub. Proves a non-empty attachments Vec
    // round-trips through the canonical CBOR encoding unchanged.
    #[test]
    fn event_with_one_attachment_round_trips_through_canonical_cbor() {
        let r = crate::attachment::Rendition::reference("original", b"jpegbytes", "image/jpeg");
        let att = crate::attachment::Attachment::single("id photo", r);
        let body = EventBody {
            event_id: "e".into(),
            patient_id: "p".into(),
            event_type: "identity.evidence.asserted".into(),
            schema_version: "identity.evidence.asserted/1".into(),
            hlc: Hlc {
                wall: 1,
                counter: 0,
                node_origin: "n".into(),
            },
            t_effective: None,
            signer_key_id: "k".into(),
            contributors: serde_json::json!([]),
            payload: serde_json::json!({"kind":"photo"}),
            attachments: vec![att.clone()],
            plaintext_twin: Some("t".into()),
            clock_grade: ClockGrade::SelfAsserted,
            safety: None,
        };
        let bytes = canonical_cbor(&body).unwrap();
        let back: EventBody = ciborium::from_reader(&bytes[..]).unwrap();
        assert_eq!(back.attachments, vec![att]);
    }

    #[test]
    fn pairing_bundle_roundtrips_and_rejects_tampering() {
        let (sk, kid) = generate_key().unwrap();
        let b = PairingBundle {
            node_id_hex: hex::encode(event_address(b"genesis-bytes")),
            pubkey_hex: kid.clone(),
            address: "10.0.0.2:7800".into(),
            fingerprint: short_fingerprint(&kid).unwrap(),
            nonce: "abcd1234".into(),
            hlc: Hlc {
                wall: 1,
                counter: 0,
                node_origin: "n".into(),
            },
        };
        let token = sign_pairing_bundle(&b, &sk).unwrap();
        assert_eq!(verify_pairing_bundle(&token).unwrap(), b);

        // A bundle that lies about its own fingerprint is rejected.
        let mut liar = b.clone();
        liar.fingerprint = "DEAD-BEEF".into();
        let bad = sign_pairing_bundle(&liar, &sk).unwrap();
        assert!(verify_pairing_bundle(&bad).is_err());

        // Tampered bytes -> reject.
        let mut t = token.clone();
        let m = t.len() / 2;
        t[m] ^= 0x01;
        assert!(verify_pairing_bundle(&t).is_err());
    }

    // Globalised-twin helpers (ADR-0039). A reusable note body whose payload renders into a twin.
    fn sample_note_body() -> EventBody {
        EventBody {
            event_id: "00000000-0000-7000-8000-000000000001".into(),
            patient_id: "00000000-0000-7000-8000-000000000002".into(),
            event_type: "note.added".into(),
            schema_version: "note/1".into(),
            hlc: Hlc {
                wall: 7,
                counter: 0,
                node_origin: "n".into(),
            },
            t_effective: None,
            signer_key_id: "k".into(),
            contributors: serde_json::json!([{"actor_id": "k", "role": "recorded"}]),
            payload: serde_json::json!({"text": "BP 120/80, afebrile"}),
            attachments: vec![],
            plaintext_twin: None,
            clock_grade: ClockGrade::SelfAsserted,
            safety: None,
        }
    }

    #[test]
    fn resolve_twin_prefers_authored_else_derives() {
        let mut body = sample_note_body();
        // Absent authored twin → derive (identical to the mechanical renderer).
        assert_eq!(resolve_twin(&body), plaintext_twin(&body));
        // Whitespace-only authored twin → still derive (treated as blank).
        body.plaintext_twin = Some("   \n".into());
        assert_eq!(resolve_twin(&body), plaintext_twin(&body));
        // Non-empty authored twin → carried verbatim.
        body.plaintext_twin = Some("Progress note: BP 120/80".into());
        assert_eq!(resolve_twin(&body), "Progress note: BP 120/80");
    }

    /// The code points with Unicode `White_Space=Yes` — exactly what `char::is_whitespace()`
    /// (hence `str::trim()`, hence [`twin_is_present`]) matches, and therefore exactly the set
    /// the in-DB mirror `cairn_twin_is_present` (db/005_submit.sql) must strip. Held as an
    /// explicit list so that drift in either direction shows up in a diff (issue #75).
    const UNICODE_WHITESPACE: [char; 25] = [
        '\u{0009}', '\u{000A}', '\u{000B}', '\u{000C}', '\u{000D}', // ASCII controls
        '\u{0020}', // SPACE
        '\u{0085}', // NEXT LINE
        '\u{00A0}', // NO-BREAK SPACE
        '\u{1680}', // OGHAM SPACE MARK
        '\u{2000}', '\u{2001}', '\u{2002}', '\u{2003}', '\u{2004}', '\u{2005}', '\u{2006}',
        '\u{2007}', '\u{2008}', '\u{2009}', '\u{200A}', // EN QUAD .. HAIR SPACE
        '\u{2028}', // LINE SEPARATOR
        '\u{2029}', // PARAGRAPH SEPARATOR
        '\u{202F}', // NARROW NO-BREAK SPACE
        '\u{205F}', // MEDIUM MATHEMATICAL SPACE
        '\u{3000}', // IDEOGRAPHIC SPACE
    ];

    /// Zero-width look-alikes that are `White_Space=No`. A twin made only of these is
    /// *present* on BOTH sides of the boundary — pinned explicitly because issue #75's own
    /// text mis-listed U+FEFF as Rust whitespace (it is not).
    const NOT_WHITESPACE: [char; 3] = ['\u{200B}', '\u{FEFF}', 'a'];

    /// The Rust half of the cross-boundary blank-test contract (issue #75).
    ///
    /// Two properties, both load-bearing for the in-DB mirror:
    ///   1. `twin_is_present` classifies a twin by Unicode `White_Space`, not by ASCII; and
    ///   2. [`UNICODE_WHITESPACE`] is the COMPLETE such set, so the code-point class the SQL
    ///      floor spells out is complete too. Property 2 is checked exhaustively over every
    ///      Unicode scalar value — a hand-picked list could otherwise silently go stale.
    #[test]
    fn twin_blankness_follows_unicode_white_space() {
        for c in UNICODE_WHITESPACE {
            let cp = c as u32;
            assert!(c.is_whitespace(), "U+{cp:04X} must be Unicode whitespace");
            assert!(
                !twin_is_present(Some(&c.to_string())),
                "a twin of only U+{cp:04X} is blank"
            );
        }
        for c in NOT_WHITESPACE {
            let cp = c as u32;
            assert!(!c.is_whitespace(), "U+{cp:04X} is not Unicode whitespace");
            assert!(
                twin_is_present(Some(&c.to_string())),
                "a twin of only U+{cp:04X} is present"
            );
        }

        // Exhaustive completeness: no scalar value ANYWHERE is whitespace outside the list.
        for cp in 0..=0x10FFFF {
            if let Some(c) = char::from_u32(cp) {
                assert_eq!(
                    c.is_whitespace(),
                    UNICODE_WHITESPACE.contains(&c),
                    "U+{cp:04X}: UNICODE_WHITESPACE is out of step with char::is_whitespace()"
                );
            }
        }

        // Mixed content is present even when padded with exotic whitespace.
        assert!(twin_is_present(Some("\u{00A0}BP 120/80\u{3000}")));
        assert!(!twin_is_present(None));
    }

    #[test]
    fn materialise_generic_twin_fills_blank_and_is_idempotent() {
        let body = sample_note_body();
        let m = materialise_generic_twin(body.clone());
        let twin = m.plaintext_twin.as_deref().expect("twin materialised");
        assert!(!twin.trim().is_empty(), "materialised twin is non-empty");
        assert_eq!(
            twin,
            plaintext_twin(&body),
            "materialised == the generic rendering"
        );
        // Idempotent: an already-authored twin is preserved unchanged.
        let mut authored = sample_note_body();
        authored.plaintext_twin = Some("kept verbatim".into());
        let m2 = materialise_generic_twin(authored);
        assert_eq!(m2.plaintext_twin.as_deref().unwrap(), "kept verbatim");
    }

    // ── ADR-0040: signing-context domain separation ────────────────────────────
    //
    // Cairn signs three kinds of artifact (events, attestation tokens, pairing
    // bundles) with the same key family. These tests pin the property that a
    // signature minted for one kind can NEVER verify as another — independent of
    // whether the payload fields happen to overlap (issue #95: before ADR-0040,
    // cross-context replay failed only by the "structural luck" of disjoint
    // required fields, which additive-only evolution erodes).

    /// Mint a PRE-ADR-0040 style COSE_Sign1: EdDSA + kid, but NO content-type and
    /// EMPTY external_aad — byte-for-byte what `sign`/`sign_attestation`/
    /// `sign_pairing_bundle` produced before domain separation. Used to prove the
    /// verifiers now fail closed against uncontextualized blobs.
    fn legacy_sign1(payload: Vec<u8>, sk: &SigningKey) -> Vec<u8> {
        use coset::{iana, CborSerializable, CoseSign1Builder, HeaderBuilder};
        let kid = sk.verifying_key().to_bytes().to_vec();
        let protected = HeaderBuilder::new()
            .algorithm(iana::Algorithm::EdDSA)
            .key_id(kid)
            .build();
        CoseSign1Builder::new()
            .protected(protected)
            .payload(payload)
            .create_signature(b"", |tbs| sk.sign(tbs).to_bytes().to_vec())
            .build()
            .to_vec()
            .unwrap()
    }

    /// CBOR-encode a valid AttestationBody for `ca` claimed by `kid` — a payload
    /// that parses perfectly in the attestation context regardless of which
    /// context it was SIGNED in.
    fn attestation_payload(ca: &[u8], kid: &str) -> Vec<u8> {
        let body = AttestationBody {
            content_address_hex: hex::encode(ca),
            attester_key_id: kid.to_string(),
            role: "attested".into(),
        };
        let mut payload = Vec::new();
        ciborium::into_writer(&body, &mut payload).unwrap();
        payload
    }

    // THE vulnerability class (issue #95): an uncontextualized signature over a
    // payload that parses as an attestation must NOT confer responsibility. Before
    // ADR-0040 this test fails — the legacy blob verifies as a valid attestation.
    #[test]
    fn uncontextualized_signature_over_attestation_payload_is_rejected() {
        let (sk, kid) = generate_key().unwrap();
        let vk = sk.verifying_key();
        let ca = event_address(b"some event");
        let legacy = legacy_sign1(attestation_payload(&ca, &kid), &sk);
        assert!(
            !verify_attestation(&legacy, &ca, &vk),
            "a signature minted without the attestation context must not verify as an attestation"
        );
    }

    // Same property across contexts: a blob signed IN the event context whose
    // payload parses as an attestation must be rejected by the attestation
    // verifier — and the identical payload signed in the RIGHT context must be
    // accepted (so rejection is attributable to the context alone).
    #[test]
    fn cross_context_signature_is_rejected_even_when_payload_parses() {
        let (sk, kid) = generate_key().unwrap();
        let vk = sk.verifying_key();
        let ca = event_address(b"some event");
        let payload = attestation_payload(&ca, &kid);

        let wrong_ctx = cose_sign1_in_context(payload.clone(), &sk, CTX_EVENT).unwrap();
        assert!(
            !verify_attestation(&wrong_ctx, &ca, &vk),
            "event-context signature must not verify as an attestation"
        );

        let right_ctx = cose_sign1_in_context(payload, &sk, CTX_ATTESTATION).unwrap();
        assert!(
            verify_attestation(&right_ctx, &ca, &vk),
            "the same payload signed in the attestation context must verify"
        );
    }

    // The header tag alone must not be sufficient: a blob CLAIMING the attestation
    // context in its protected header but signed with a different external_aad
    // must fail the cryptographic check. This pins that the aad is load-bearing —
    // domain separation lives in the signature math, not only in a policy check.
    #[test]
    fn claimed_header_context_without_matching_aad_is_rejected() {
        use coset::{iana, CborSerializable, CoseSign1Builder, HeaderBuilder};
        let (sk, kid) = generate_key().unwrap();
        let vk = sk.verifying_key();
        let ca = event_address(b"some event");
        let kid_bytes = sk.verifying_key().to_bytes().to_vec();
        let protected = HeaderBuilder::new()
            .algorithm(iana::Algorithm::EdDSA)
            .key_id(kid_bytes)
            .content_type(CTX_ATTESTATION.as_str().to_string())
            .build();
        // Header says "attestation", but the signature is minted with empty aad.
        let liar = CoseSign1Builder::new()
            .protected(protected)
            .payload(attestation_payload(&ca, &kid))
            .create_signature(b"", |tbs| sk.sign(tbs).to_bytes().to_vec())
            .build()
            .to_vec()
            .unwrap();
        assert!(
            !verify_attestation(&liar, &ca, &vk),
            "a lying header must not survive the external_aad signature check"
        );
    }

    // Every verifier fails closed against pre-ADR-0040 uncontextualized blobs —
    // deliberate: there is no production data, so no grandfathering (dev/test
    // events re-sign; a dev federation re-inits).
    #[test]
    fn legacy_uncontextualized_blobs_fail_closed_in_all_contexts() {
        let (sk, kid) = generate_key().unwrap();
        let mut body = sample();
        body.signer_key_id = kid.clone();
        let legacy_event = legacy_sign1(canonical_cbor(&body).unwrap(), &sk);
        assert!(
            verify_self_described(&legacy_event).is_err(),
            "legacy event blob must be rejected"
        );

        let bundle = PairingBundle {
            node_id_hex: hex::encode(event_address(b"genesis")),
            pubkey_hex: kid.clone(),
            address: "10.0.0.2:7800".into(),
            fingerprint: short_fingerprint(&kid).unwrap(),
            nonce: "abcd".into(),
            hlc: Hlc {
                wall: 1,
                counter: 0,
                node_origin: "n".into(),
            },
        };
        let mut payload = Vec::new();
        ciborium::into_writer(&bundle, &mut payload).unwrap();
        let legacy_pairing = legacy_sign1(payload, &sk);
        assert!(
            verify_pairing_bundle(&legacy_pairing).is_err(),
            "legacy pairing blob must be rejected"
        );
    }

    // The context is self-describing on the wire (principle 11): the protected
    // header carries the context string, so a reader decades later can tell what
    // kind of signed artifact a blob is without guessing at payload shapes.
    #[test]
    fn signed_artifacts_carry_their_context_in_the_protected_header() {
        use coset::{CborSerializable, ContentType, CoseSign1};
        let (sk, kid) = generate_key().unwrap();
        let mut body = sample();
        body.signer_key_id = kid.clone();
        let signed = sign(&body, &sk).unwrap();
        let s1 = CoseSign1::from_slice(&signed.signed_bytes).unwrap();
        assert_eq!(
            s1.protected.header.content_type,
            Some(ContentType::Text(CTX_EVENT.as_str().to_string())),
            "event blobs must self-describe as the event context"
        );

        let token = sign_attestation(&event_address(b"e"), &kid, "attested", &sk).unwrap();
        let s1 = CoseSign1::from_slice(&token).unwrap();
        assert_eq!(
            s1.protected.header.content_type,
            Some(ContentType::Text(CTX_ATTESTATION.as_str().to_string())),
            "attestation tokens must self-describe as the attestation context"
        );
    }

    // A cross-context blob is rejected at the domain gate with a LEGIBLE error —
    // not by the accident of its payload failing to parse (structural luck is
    // exactly what this ADR retires).
    #[test]
    fn cross_context_pairing_rejection_is_a_context_mismatch() {
        let (sk, kid) = generate_key().unwrap();
        let bundle = PairingBundle {
            node_id_hex: hex::encode(event_address(b"genesis")),
            pubkey_hex: kid.clone(),
            address: "10.0.0.2:7800".into(),
            fingerprint: short_fingerprint(&kid).unwrap(),
            nonce: "abcd".into(),
            hlc: Hlc {
                wall: 1,
                counter: 0,
                node_origin: "n".into(),
            },
        };
        let mut payload = Vec::new();
        ciborium::into_writer(&bundle, &mut payload).unwrap();
        let wrong_ctx = cose_sign1_in_context(payload, &sk, CTX_EVENT).unwrap();
        match verify_pairing_bundle(&wrong_ctx) {
            Err(EventError::ContextMismatch) => {}
            other => panic!("expected ContextMismatch, got {other:?}"),
        }
    }

    // ── ADR-0040 review hardening: the remaining lying-header classes ──────────

    /// Mint a Sign1 with an arbitrary (or absent) protected `alg` but everything
    /// else right for `ctx`: kid, content type, context-bound aad, and a genuine
    /// Ed25519 signature. Only a real key holder can produce these — the attack is
    /// a signed self-MISdescription, not a forgery.
    fn sign1_with_alg(
        payload: Vec<u8>,
        sk: &SigningKey,
        ctx: SigningContext,
        alg: Option<coset::iana::Algorithm>,
    ) -> Vec<u8> {
        use coset::{CborSerializable, CoseSign1Builder, HeaderBuilder};
        let mut hb = HeaderBuilder::new()
            .key_id(sk.verifying_key().to_bytes().to_vec())
            .content_type(ctx.as_str().to_string());
        if let Some(a) = alg {
            hb = hb.algorithm(a);
        }
        CoseSign1Builder::new()
            .protected(hb.build())
            .payload(payload)
            .create_signature(ctx.as_bytes(), |tbs| sk.sign(tbs).to_bytes().to_vec())
            .build()
            .to_vec()
            .unwrap()
    }

    // A header lying about its ALGORITHM is the same class as a header lying about
    // its context, and must fail the same way: the signature below is genuine
    // Ed25519, but accepting it would freeze into the immutable log signed bytes
    // that permanently misdescribe their own primitive — and the module-doc
    // re-attestation ladder (move 3) keys off exactly this header.
    #[test]
    fn lying_or_missing_alg_header_is_rejected() {
        let (sk, kid) = generate_key().unwrap();
        let mut body = sample();
        body.signer_key_id = kid;
        let payload = canonical_cbor(&body).unwrap();

        let lying = sign1_with_alg(
            payload.clone(),
            &sk,
            CTX_EVENT,
            Some(coset::iana::Algorithm::ES256),
        );
        match verify_self_described(&lying) {
            Err(EventError::AlgMismatch) => {}
            other => {
                panic!("an ES256-claiming header must be rejected as AlgMismatch, got {other:?}")
            }
        }

        let missing = sign1_with_alg(payload.clone(), &sk, CTX_EVENT, None);
        match verify_self_described(&missing) {
            Err(EventError::AlgMismatch) => {}
            other => panic!("an alg-less header must be rejected as AlgMismatch, got {other:?}"),
        }

        // Control: the identical payload under an honest EdDSA header verifies, so
        // rejection above is attributable to the alg claim alone.
        let honest = sign1_with_alg(payload, &sk, CTX_EVENT, Some(coset::iana::Algorithm::EdDSA));
        assert!(
            verify_self_described(&honest).is_ok(),
            "the honest-EdDSA control must verify"
        );
    }

    // The unprotected bucket sits OUTSIDE the Sig_structure, so anyone can add a
    // conflicting content type there after signing without breaking the signature.
    // Cairn's gate reads only the protected bucket, but generic COSE tooling may
    // surface either — a verified blob must not carry a second, unsigned
    // self-description (RFC 9052 §3 makes a label present in both buckets
    // malformed anyway).
    #[test]
    fn conflicting_unprotected_content_type_is_rejected() {
        use coset::{CborSerializable, ContentType, CoseSign1};
        let (sk, kid) = generate_key().unwrap();
        let mut body = sample();
        body.signer_key_id = kid;
        let signed = sign(&body, &sk).unwrap();
        // Control: untampered, the blob verifies.
        assert!(verify_self_described(&signed.signed_bytes).is_ok());

        // Post-signing mutation: an unprotected content type claiming another
        // context. The signature still passes (that is the attack surface), so the
        // verifier must reject by policy.
        let mut s1 = CoseSign1::from_slice(&signed.signed_bytes).unwrap();
        s1.unprotected.content_type = Some(ContentType::Text(CTX_ATTESTATION.as_str().to_string()));
        let mutated = s1.to_vec().unwrap();
        match verify_self_described(&mutated) {
            Err(EventError::ContextMismatch) => {}
            other => {
                panic!("a conflicting unprotected content type must be rejected, got {other:?}")
            }
        }
    }

    // The registry literals are WIRE-FROZEN: every signature ever minted binds one
    // of these exact strings, so the expected values are RE-TYPED here rather than
    // derived from the consts — a test deriving its expectation from the const it
    // checks would stay green through exactly the edit it exists to catch.
    #[test]
    fn signing_context_registry_is_pinned_and_distinct() {
        assert_eq!(CTX_EVENT.as_str(), "application/cairn-event+cbor");
        assert_eq!(
            CTX_ATTESTATION.as_str(),
            "application/cairn-attestation+cbor"
        );
        assert_eq!(CTX_PAIRING.as_str(), "application/cairn-pairing+cbor");
        // Pairwise distinct: a copy-paste collision between two consts would
        // silently merge two signing domains (the issue #95 class reborn).
        assert_ne!(CTX_EVENT, CTX_ATTESTATION);
        assert_ne!(CTX_EVENT, CTX_PAIRING);
        assert_ne!(CTX_ATTESTATION, CTX_PAIRING);
    }

    // The release plane's two contexts (#909 slice C2) freeze at the channel's genesis: every
    // trust root and manifest ever signed binds one of them. Re-typed, like the test above.
    #[test]
    fn release_signing_contexts_are_pinned_and_distinct() {
        assert_eq!(CTX_TRUST_ROOT.as_str(), "application/cairn-trust-root+cbor");
        assert_eq!(
            CTX_RELEASE_MANIFEST.as_str(),
            "application/cairn-release-manifest+cbor"
        );
        let all = [
            CTX_EVENT,
            CTX_ATTESTATION,
            CTX_PAIRING,
            CTX_UNWRAP_KEY,
            CTX_TRUST_ROOT,
            CTX_RELEASE_MANIFEST,
        ];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    // ── ADR-0052 §4: the unwrap-key certificate (CTX_UNWRAP_KEY) ───────────────

    #[test]
    fn unwrap_key_cert_round_trips_and_binds_signer() {
        let sk = generate_key().unwrap().0;
        let xpub = PublicKey32::from_bytes(std::array::from_fn(|i| i as u8));
        let cert = sign_unwrap_key_cert(&sk, &xpub).unwrap();
        let (kid, got) = verify_unwrap_key_cert(&cert).unwrap();
        assert_eq!(kid, hex::encode(sk.verifying_key().to_bytes()));
        assert_eq!(got, xpub);
    }

    #[test]
    fn unwrap_key_cert_rejects_event_context_tokens() {
        // ADR-0040 domain separation: an ordinary event signed blob must not
        // verify as an unwrap-key cert.
        let (sk, kid) = generate_key().unwrap();
        let mut body = sample();
        body.signer_key_id = kid;
        let ev = sign(&body, &sk).unwrap();
        assert!(verify_unwrap_key_cert(&ev.signed_bytes).is_err());
    }

    // Review fix (round 2, MINOR 4a): a cert whose payload `kid` disagrees with
    // the key that actually signed it must be rejected via the dedicated
    // CertKidMismatch variant — the same forged-attribution class already
    // guarded for events (SignerKeyMismatch) and pairing bundles.
    #[test]
    fn unwrap_key_cert_rejects_forged_kid() {
        let (sk, _kid) = generate_key().unwrap();
        let (_victim_sk, victim_kid) = generate_key().unwrap();
        let xpub: [u8; 32] = std::array::from_fn(|i| i as u8);
        // Hand-craft a cert body claiming the victim's kid while signing with sk.
        let body = UnwrapKeyCertBody {
            kid: victim_kid,
            x25519_pub: hex::encode(xpub),
        };
        let mut payload = Vec::new();
        ciborium::into_writer(&body, &mut payload).unwrap();
        let forged = cose_sign1_in_context(payload, &sk, CTX_UNWRAP_KEY).unwrap();
        match verify_unwrap_key_cert(&forged) {
            Err(EventError::CertKidMismatch) => {}
            other => panic!("expected CertKidMismatch, got {other:?}"),
        }
    }

    // Review fix (round 2, MINOR 4b): malformed x25519_pub payloads (bad hex,
    // wrong length) must fail legibly rather than panicking on the `[u8; 32]`
    // conversion.
    #[test]
    fn unwrap_key_cert_rejects_malformed_x25519_pub() {
        let (sk, kid) = generate_key().unwrap();

        let bad_hex = UnwrapKeyCertBody {
            kid: kid.clone(),
            x25519_pub: "not-valid-hex".into(),
        };
        let mut payload = Vec::new();
        ciborium::into_writer(&bad_hex, &mut payload).unwrap();
        let cert = cose_sign1_in_context(payload, &sk, CTX_UNWRAP_KEY).unwrap();
        let err = verify_unwrap_key_cert(&cert).unwrap_err();
        assert!(err.to_string().contains("malformed x25519_pub hex"));

        let wrong_len = UnwrapKeyCertBody {
            kid,
            x25519_pub: hex::encode([1u8; 16]), // 16 bytes, not 32
        };
        let mut payload = Vec::new();
        ciborium::into_writer(&wrong_len, &mut payload).unwrap();
        let cert = cose_sign1_in_context(payload, &sk, CTX_UNWRAP_KEY).unwrap();
        let err = verify_unwrap_key_cert(&cert).unwrap_err();
        assert!(err.to_string().contains("x25519_pub must be 32 bytes"));
    }

    // Review fix (round 2, IMPORTANT 1 continuation): the all-zero encoding is
    // Curve25519's canonical identity point — a cert advertising it must be
    // refused rather than accepted and later silently forcing every wrap to a
    // non-contributory (Mallory-style) shared secret.
    #[test]
    fn unwrap_key_cert_rejects_all_zero_x25519_pub() {
        let (sk, kid) = generate_key().unwrap();
        let body = UnwrapKeyCertBody {
            kid,
            x25519_pub: hex::encode([0u8; 32]),
        };
        let mut payload = Vec::new();
        ciborium::into_writer(&body, &mut payload).unwrap();
        let cert = cose_sign1_in_context(payload, &sk, CTX_UNWRAP_KEY).unwrap();
        let err = verify_unwrap_key_cert(&cert).unwrap_err();
        assert!(err.to_string().contains("identity point"));
    }

    // Review fix (round 2, MINOR 4c): the unwrap-key cert context must not
    // cross with EITHER of the other two non-event contexts, not just events
    // (already covered by unwrap_key_cert_rejects_event_context_tokens above).
    #[test]
    fn unwrap_key_cert_rejects_attestation_and_pairing_context_tokens() {
        let (sk, kid) = generate_key().unwrap();
        let xpub: [u8; 32] = std::array::from_fn(|i| i as u8);
        let body = UnwrapKeyCertBody {
            kid: kid.clone(),
            x25519_pub: hex::encode(xpub),
        };
        let mut payload = Vec::new();
        ciborium::into_writer(&body, &mut payload).unwrap();

        let as_attestation = cose_sign1_in_context(payload.clone(), &sk, CTX_ATTESTATION).unwrap();
        assert!(
            verify_unwrap_key_cert(&as_attestation).is_err(),
            "an attestation-context signature must not verify as an unwrap-key cert"
        );

        let as_pairing = cose_sign1_in_context(payload, &sk, CTX_PAIRING).unwrap();
        assert!(
            verify_unwrap_key_cert(&as_pairing).is_err(),
            "a pairing-context signature must not verify as an unwrap-key cert"
        );
    }

    // The cross-context tests above all use CTX_EVENT as the wrong context; this
    // pins the remaining pair (attestation vs pairing) so no two-context collision
    // can hide in the gaps of the suite.
    #[test]
    fn attestation_and_pairing_contexts_do_not_cross() {
        let (sk, kid) = generate_key().unwrap();
        let vk = sk.verifying_key();
        let ca = event_address(b"some event");
        let pairing_signed =
            cose_sign1_in_context(attestation_payload(&ca, &kid), &sk, CTX_PAIRING).unwrap();
        assert!(
            !verify_attestation(&pairing_signed, &ca, &vk),
            "a pairing-context signature must not verify as an attestation"
        );
    }

    #[test]
    fn materialised_twin_roundtrips_through_sign_verify() {
        let (sk, kid) = generate_key().unwrap();
        let mut body = sample_note_body();
        body.signer_key_id = kid;
        let body = materialise_generic_twin(body);
        let signed = sign(&body, &sk).unwrap();
        let decoded = verify_self_described(&signed.signed_bytes).unwrap();
        assert_eq!(decoded.plaintext_twin, body.plaintext_twin);
        assert!(
            decoded.plaintext_twin.is_some(),
            "a materialised twin survives the wire"
        );
    }

    #[test]
    fn an_absent_safety_field_changes_no_existing_content_address() {
        // Principle 11 / ADR-0012: a field added later must not re-encode existing signed
        // bytes. `skip_serializing_if` means a None emits NO CBOR key at all, so the encoding
        // of every event that carries no safety signal is byte-identical to the pre-field one.
        // Encoded from a GENUINE pre-field struct so the test cannot pass by accident — the
        // same idiom the plaintext_twin additive test above uses.
        #[derive(serde::Serialize)]
        struct PreSafetyBody<'a> {
            event_id: &'a str,
            patient_id: &'a str,
            event_type: &'a str,
            schema_version: &'a str,
            hlc: &'a Hlc,
            t_effective: Option<&'a str>,
            signer_key_id: &'a str,
            contributors: &'a serde_json::Value,
            payload: &'a serde_json::Value,
            attachments: &'a Vec<Attachment>,
            clock_grade: ClockGrade,
        }

        let body = EventBody {
            event_id: "01930000-0000-7000-8000-000000000001".into(),
            patient_id: "01930000-0000-7000-8000-000000000002".into(),
            event_type: "note.added".into(),
            schema_version: "note/1".into(),
            hlc: Hlc {
                wall: 1,
                counter: 0,
                node_origin: "n1".into(),
            },
            t_effective: None,
            signer_key_id: "kid".into(),
            contributors: serde_json::json!([]),
            payload: serde_json::json!({"text": "hello"}),
            attachments: vec![],
            plaintext_twin: None,
            clock_grade: ClockGrade::SelfAsserted,
            safety: None,
        };
        let pre = PreSafetyBody {
            event_id: &body.event_id,
            patient_id: &body.patient_id,
            event_type: &body.event_type,
            schema_version: &body.schema_version,
            hlc: &body.hlc,
            t_effective: None,
            signer_key_id: &body.signer_key_id,
            contributors: &body.contributors,
            payload: &body.payload,
            attachments: &body.attachments,
            clock_grade: body.clock_grade,
        };
        let mut pre_bytes = Vec::new();
        ciborium::into_writer(&pre, &mut pre_bytes).expect("pre-field body encodes");
        assert_eq!(
            canonical_cbor(&body).expect("body encodes"),
            pre_bytes,
            "adding `safety` must not change the bytes of an event that carries none"
        );
    }

    #[test]
    fn a_safety_signal_survives_sign_and_verify_unchanged() {
        let (sk, kid) = generate_key().expect("keypair");
        let mut body = EventBody {
            event_id: "01930000-0000-7000-8000-000000000003".into(),
            patient_id: "01930000-0000-7000-8000-000000000004".into(),
            event_type: "clinical.medication.asserted".into(),
            schema_version: "clinical.medication/1".into(),
            hlc: Hlc {
                wall: 2,
                counter: 0,
                node_origin: "n1".into(),
            },
            t_effective: None,
            signer_key_id: kid.clone(),
            contributors: serde_json::json!([]),
            payload: serde_json::json!({"medication_id": "x"}),
            attachments: vec![],
            plaintext_twin: Some("t".into()),
            clock_grade: ClockGrade::SelfAsserted,
            safety: None,
        };
        body.safety = Some(crate::safety::coarsen(
            &crate::safety::PreciseSafety {
                class: "rh-sensitizing",
                severity: "high",
            },
            crate::safety::SafetyRung::Kind,
        ));
        let signed = sign(&body, &sk).expect("signs");
        let decoded = verify_with(&signed.signed_bytes, &sk.verifying_key()).expect("verifies");
        assert_eq!(
            decoded.safety, body.safety,
            "the signal is inside the signature"
        );
        assert_eq!(decoded.safety.as_ref().unwrap()["rung"], "kind");
    }

    /// The nil UUID used as `patient_id` on events that are about the NODE, not a
    /// patient (node enrolments, pairings, backup-medium attestations). It lives here
    /// because it is a WIRE constant: it appears inside signed bodies, so a second
    /// spelling anywhere would be a second wire format.
    #[test]
    fn nil_patient_is_the_zero_uuid() {
        assert_eq!(
            crate::NIL_PATIENT,
            "00000000-0000-0000-0000-000000000000",
            "the nil patient id is a wire constant and must never drift"
        );
        assert!(
            crate::NIL_PATIENT.parse::<uuid::Uuid>().is_ok(),
            "it must parse as a UUID — it is bound as one at every apply door"
        );
    }
}
