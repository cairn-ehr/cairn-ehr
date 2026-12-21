//! The segment attestation: the signed object that makes a CAIRNB3 segment self-naming
//! and tamper-evident, without needing a whole-medium head marker.
//!
//! WHY A SEPARATE MODULE FROM `segment`: `segment.rs` already carries the section framing
//! (encode/decode, torn-tail vs. corruption, the plane/index/chain shape) at ~350 lines.
//! The attestation is a further ~200 — folding it in would push that file past the crate's
//! 500-line cap, the same pressure that forced the chunk/record/segment split one task ago.
//! So the attestation is its own concern here: it signs and verifies a [`crate::segment::Segment`]
//! the way [`crate::marker`] signs and verifies a whole CAIRNB2 medium, but bound to one
//! append increment instead of the whole set (see `crate::segment`'s module docs for why a
//! whole-set commitment cannot survive an append).
//!
//! WHAT IT BINDS, and why each bind matters:
//!   - the segment's own records ([`segment_commitment`]) — so altering, adding, or
//!     dropping one record invalidates the attestation;
//!   - the segment's `plane` and `index` — so a genuine segment cannot be replayed at a
//!     different position or relabelled to a different plane;
//!   - the segment's `prev_commitment` — so a genuine segment cannot be spliced elsewhere
//!     in the chain, even one whose records are identical.
//!
//! Together, contents + plane + position + predecessor are what let an append cost ONE
//! signature instead of a whole-file rewrite: each segment proves its own place in the
//! chain without needing anything written after it to also change.
//!
//! FAIL CLOSED, the same asymmetry [`crate::marker`] has: the signing key never leaves the
//! node that captured the segment, so an attacker holds no way to FORGE a wrong-but-valid
//! attestation — tampering can only WITHHOLD the identification, falling back to a manual
//! operator choice on restore. [`verify_segment_attestation`] therefore only ever returns
//! the genuinely attested id or `None`, never a guess.
//!
//! The remaining bind — that the named node actually has a genesis on THIS medium, signed
//! by the same key — needs the whole medium (every segment's records, not just one), so it
//! is not this module's job; it lives in `crate::verify`'s chain pass.

use crate::record::MediumRecord;
use crate::segment::{Plane, Segment};
use cairn_event::{event_address, sign, verify_self_described, EventBody, Hlc, SigningKey};

/// Event type of the in-container segment attestation. Like `node.self_attested` it NEVER
/// enters `node_event`, never syncs and is never registered in the in-DB twin registry —
/// it lives in the backup container only, which is what lets it record a local
/// self-distinction that set-union convergence would otherwise erase.
pub const SEGMENT_ATTEST_TYPE: &str = "node.segment_attested";

/// Commitment over a segment's records — over each record's `(event_address(signed_bytes),
/// source_seq, dek_wrapped, attestation, attester_key)`, the absence of each of the last three
/// included. Order-independent, sharing
/// `marker::commitment_over` (the per-record digest is fed straight back through it, so the
/// crate keeps ONE definition of what "a commitment over these bytes" means) — a build that
/// reorders the byte inputs before hashing would defeat that reuse, so don't; frame
/// reordering is harmless under set-union sync and must stay harmless here too.
///
/// WHY `source_seq` IS INCLUDED (C1, #500 final review — this used to commit to
/// `signed_bytes` alone): `source_seq` is the medium's cursor — `watermark()` returns
/// `max(source_seq)` over the verified prefix, and the NEXT capture trusts that value to
/// decide what to write. Before this fix nothing signed or committed to it: a single
/// flipped bit inside an 8-byte in-container field left every signature and every chain
/// link genuinely valid while silently jumping the watermark to ~4.6e18 — every future
/// capture on that medium then writes nothing, forever, while the medium reports itself
/// healthy and growing. That is the exact failure this whole slice exists to prevent.
///
/// WHY `dek_wrapped` IS NOW INCLUDED, absence and all (#524 — this used to be a named
/// RESIDUAL EXPOSURE below rather than something this function fixed): #524 was left open by
/// slice 2a with the explicit note that "which path owns custody is slice 2c's decision."
/// Slice 2c has now decided it — custody rides the medium — which makes a wrapped DEK
/// exactly the kind of fact this attestation exists to protect, the same way `source_seq`
/// is. A ONE-BYTE TAG (`0` = no DEK travelled, `1` = a DEK travelled, followed by its
/// digest) marks the presence/absence distinction explicitly rather than leaving it to fall
/// out of how the DEK happens to be folded in: `event_address` always emits a fixed-length
/// digest, so `None` (nothing appended) already differs in length from `Some(vec![])` (a
/// digest of zero bytes, still 34 bytes) even without the tag — but that is an incidental
/// property of hashing the DEK rather than appending it raw, not something to lean on. The
/// tag would be load-bearing on its own for any future variant that appended the DEK's raw
/// bytes instead of its digest, where `None` and `Some(vec![])` WOULD otherwise collide at
/// zero appended bytes; it costs one byte to make the distinction true unconditionally
/// rather than true today. Before this fix, deleting `dek_wrapped` out of an
/// already-verified segment left that segment's attestation intact and the medium reporting
/// fully healthy end to end, while a later restore found a sealed body it could never open —
/// see `deleting_a_wrapped_dek_breaks_the_commitment` below.
///
/// WHY `attestation` AND `attester_key` ARE NOW INCLUDED (#556 — this used to argue they could
/// stay out). The record's HUMAN-authorship sidecars (ADR-0053) are committed by the same
/// presence-tag-then-digest rule as the DEK. The old argument was that a stripped token is caught
/// fail-closed one layer up, because the clinical apply door refuses a suppressing or
/// responsibility-bearing event without one. That holds only for an event type the restoring node
/// can CLASSIFY. For one it cannot (principle 11's ordinary mixed-version case), db/020's deferred
/// arm stores whatever token travelled WITHOUT gating on it — and a stripped one means
/// `cairn_readjudicate_deferred` (db/043) later has nothing to verify, so the event can never
/// gain power. That was the DEK gap's exact shape: every signature and chain link valid, the
/// medium reported sound, the loss silent. Now the strip breaks the segment's attestation.
///
/// ⚠️ COMMITTED IS NOT VOUCHED. The commitment proves "this is the token the node held when it
/// captured the record" — nothing about whether the token is valid. A token held for a deferred
/// event was never verified (db/020 marks it in `event_attestation_unvouched`), and the medium
/// carries it exactly as held. Nothing may read a token's presence on a sound medium as a vouch;
/// verification stays where it is, at the apply door.
///
/// RESIDUAL, stated so nobody assumes it is closed: this closes the BACKUP route only. The token
/// also travels unsigned beside the event on the SYNC wire, where a relay can still strip it,
/// with the same never-promotable result (#778).
///
/// ⚠️ THIS RECIPE IS A WIRE FORMAT, not an internal implementation detail, the moment any
/// CAIRNB3 medium exists in the field (see the re-freeze note on
/// `segment_commitment_recipe_is_pinned_independently` in this module's tests for exactly
/// when that stopped being hypothetical). Changing what bytes go into `per_record` — field
/// order, the tag values, hashing vs. raw-appending the DEK — is a FORMAT BREAK needing a new
/// container revision, never a routine edit: two builds computing different values for
/// identical records split a fleet's chain verification silently (principle 11).
pub fn segment_commitment(records: &[MediumRecord]) -> String {
    let per_record: Vec<Vec<u8>> = records
        .iter()
        .map(|r| {
            let mut item = event_address(&r.signed_bytes);
            item.extend_from_slice(&r.source_seq.to_be_bytes());
            // #524 custody, then #556's two human-authorship sidecars — each committed by the
            // SAME rule, absence included, in this fixed order (see the doc comment above).
            push_optional_field(&mut item, r.dek_wrapped.as_deref());
            push_optional_field(&mut item, r.attestation.as_deref());
            push_optional_field(&mut item, r.attester_key.as_deref());
            item
        })
        .collect();
    let refs: Vec<&[u8]> = per_record.iter().map(Vec::as_slice).collect();
    crate::marker::commitment_over(&refs)
}

/// Append one optional byte field to a record's commitment item: a ONE-BYTE presence tag (`0`
/// = absent, `1` = present), then — when present — the field's content-address. **Pure.**
///
/// The tag makes `None` and `Some(vec![])` different facts unconditionally (the apply door
/// treats a missing attestation and an empty one differently), and one helper for all three
/// fields means the wrapped DEK and the two token fields cannot drift onto different rules.
fn push_optional_field(item: &mut Vec<u8>, field: Option<&[u8]>) {
    match field {
        None => item.push(0u8),
        Some(bytes) => {
            item.push(1u8);
            item.extend_from_slice(&event_address(bytes));
        }
    }
}

/// Build the signed attestation for one segment.
///
/// NOT pure: it mints a fresh `event_id` (`Uuid::now_v7`), exactly as
/// [`crate::marker::build_self_attestation`] does, so two calls differ. Harmless — the
/// `event_id` is neither committed to nor checked on verify; the authority comes from the
/// signature plus the four binds in the payload.
pub fn build_segment_attestation(
    sk: &SigningKey,
    key_id: &str,
    self_node_id_hex: &str,
    plane: Plane,
    index: u32,
    prev_commitment: &str,
    records: &[MediumRecord],
) -> Vec<u8> {
    // Signing a plane this build cannot name is a programming error, not a runtime
    // condition: an unknown plane only ever arrives by READING a newer Cairn's medium, and
    // nothing in this build can legitimately author one.
    debug_assert!(
        plane.is_known(),
        "refusing to author an attestation for an unknown plane tag {}",
        plane.tag()
    );
    let body = segment_attestation_body(
        key_id,
        self_node_id_hex,
        plane,
        index,
        prev_commitment,
        records,
    );
    sign(&body, sk)
        .expect("segment-attestation signing")
        .signed_bytes
}

/// The UNSIGNED attestation body for one segment — everything
/// [`build_segment_attestation`] signs.
///
/// Split out so a test that must sign a deliberately-wrong payload (one field off, every
/// other field genuine) can start from THIS body and change one field, instead of
/// hand-copying the shape. A hand copy drifts: the old `record_count` test's copy lacked
/// `plane_tag` once that bind was added, so it was refused at the wrong conjunct and
/// passed without testing anything (#525).
fn segment_attestation_body(
    key_id: &str,
    self_node_id_hex: &str,
    plane: Plane,
    index: u32,
    prev_commitment: &str,
    records: &[MediumRecord],
) -> EventBody {
    EventBody {
        event_id: uuid::Uuid::now_v7().to_string(),
        patient_id: cairn_event::NIL_PATIENT.into(),
        event_type: SEGMENT_ATTEST_TYPE.into(),
        schema_version: "node/1".into(),
        // Never ordered against anything, so a fixed 0/0 HLC — as the self-attestation does.
        hlc: Hlc {
            wall: 0,
            counter: 0,
            node_origin: self_node_id_hex.into(),
        },
        t_effective: None,
        signer_key_id: key_id.into(),
        contributors: serde_json::json!([{"actor_id": key_id, "role": "recorded"}]),
        payload: serde_json::json!({
            "self_node_id_hex": self_node_id_hex,
            // BOTH the human-legible label and the numeric on-disk tag are bound. The tag is
            // the load-bearing one: it is knowable for EVERY plane, including one this build
            // does not recognise, so a segment relabelled to an unknown plane tag still fails
            // its attestation rather than slipping past a conjunct we had to skip.
            "plane": plane.label(),
            "plane_tag": plane.tag(),
            "segment_index": index,
            "record_count": records.len(),
            "segment_commitment": segment_commitment(records),
            "prev_commitment": prev_commitment,
        }),
        attachments: vec![],
        plaintext_twin: None,
        clock_grade: cairn_event::ClockGrade::SelfAsserted,
        safety: None,
    }
}

/// Verify one segment's attestation against the segment it sits in. Returns the attested
/// `self_node_id_hex` IFF every bind holds, else `None`.
///
/// Fail closed, in the same asymmetry the CAIRNB2 marker has: an attacker holds no private
/// key, so tampering can only WITHHOLD the identification (falling back to a manual
/// choice), never misdirect it. The four binds:
///   - the attestation's own signature verifies and it is a `node.segment_attested`;
///   - its `segment_commitment` matches THIS segment's records;
///   - its `plane`, `segment_index` and `record_count` match this segment's position;
///   - its `prev_commitment` matches this segment's — so a genuine segment replayed
///     elsewhere in the chain fails.
///
/// The remaining bind — that the named node has a genesis on THIS medium, signed by the
/// same key — needs the whole medium and lives in `crate::verify`'s chain pass.
///
/// ON THE `None`/`Some(vec![])` ASYMMETRY WITH `MediumRecord`: `Segment::attestation`
/// collapses an EMPTY attestation chunk into this same `None` at decode time (see
/// `segment::take_section`) — unlike `MediumRecord::attestation`, where `None` (no token
/// travelled) and `Some(vec![])` (an empty token travelled) are deliberately kept
/// distinguishable, because the clinical apply door treats them differently (refuses a
/// suppressing event outright vs. reports an invalid token). Nothing plays that role here:
/// an empty byte string is never a valid signed event, so this function returns `None` for
/// "no attestation chunk" and for "a zero-length one" alike, and no caller — this one
/// included — ever needs to tell them apart. Collapsing the two at the segment layer is
/// therefore not a shortcut that quietly loses information a door needs; it is the honest
/// reflection of a distinction that is load-bearing one layer down and meaningless here.
pub fn verify_segment_attestation(seg: &Segment) -> Option<String> {
    let bytes = seg.attestation.as_deref()?;
    let body = verify_self_described(bytes).ok()?;
    if body.event_type != SEGMENT_ATTEST_TYPE {
        return None;
    }
    let p = &body.payload;
    // The numeric tag binds for EVERY plane, known or not — see `build_segment_attestation`.
    // The label is checked only when this build knows the plane's name; for an unknown plane
    // the tag conjunct still holds, so nothing is skipped, only unnameable.
    let label_ok = match seg.plane.label() {
        Some(known) => p.get("plane")?.as_str()? == known,
        None => true,
    };
    let matches = p.get("segment_commitment")?.as_str()? == segment_commitment(&seg.records)
        && u8::try_from(p.get("plane_tag")?.as_u64()?).ok()? == seg.plane.tag()
        && label_ok
        && p.get("segment_index")?.as_u64()? == u64::from(seg.index)
        && p.get("record_count")?.as_u64()? == seg.records.len() as u64
        && p.get("prev_commitment")?.as_str()? == seg.prev_commitment;
    if !matches {
        return None;
    }
    Some(p.get("self_node_id_hex")?.as_str()?.to_ascii_lowercase())
}

/// Shared test fixtures for building signed segments. `segment.rs`'s own tests use these
/// directly; `container.rs` (the CAIRNB3 container task) and `verify.rs` (the chain-pass
/// task) also need signed segments, and must build them through THIS builder rather than
/// their own copies — every attestation assertion in this crate rests on exactly what
/// `signed` produces, and three independent copies would be three places for that meaning
/// to quietly drift apart.
#[cfg(test)]
pub(crate) mod tests_support {
    use super::*;
    use cairn_event::SigningKey;

    /// Runtime-derived record bytes, made distinct by `(lineage, n)`.
    ///
    /// `lineage` says which fixture MEDIUM a record belongs to; `n` its position within that
    /// medium. **`lineage` is load-bearing, not decoration.** Without it every fixture chain is
    /// byte-identical, so a segment "spliced from another medium" would carry an identical
    /// predecessor commitment and a cross-medium splice test would pass while asserting
    /// nothing. NEVER a literal byte array — house rule 6 (#146).
    ///
    /// ## Why this parameter is not called `salt` (#527)
    ///
    /// It was, and it cost eighteen critical CodeQL alerts at once. `rust/hard-coded-
    /// cryptographic-value` picks its sink by the NAME of the binding a value flows into, so
    /// every call site passing a constant to a parameter called `salt` was reported as
    /// "this hard-coded value is used as a salt" — even though nothing in this crate derives
    /// a key, and the sibling helpers `testkit::bytes(seed, …)` and
    /// `wire_pins::placeholder(seed, …)` run the identical arithmetic unflagged.
    ///
    /// Runtime derivation does not clear it: the loop below is a pure function of its two
    /// arguments, which the scanner folds straight through. The name is the whole finding.
    /// Guarded by `cairn-node`'s `crypto_sink_names_are_genuine.rs`.
    pub(crate) fn distinct_record(lineage: u8, n: u8) -> MediumRecord {
        let mk = |seed: u8, len: usize| -> Vec<u8> {
            (0..len)
                .map(|i| {
                    seed.wrapping_add(lineage)
                        .wrapping_mul(n.wrapping_add(1))
                        .wrapping_add(i as u8)
                })
                .collect()
        };
        MediumRecord {
            signed_bytes: mk(1, 40),
            attestation: Some(mk(2, 16)),
            attester_key: None,
            dek_wrapped: Some(mk(4, 48)),
            source_seq: i64::from(n) + 1,
        }
    }

    /// One signed segment over `records`, correctly positioned in a chain.
    pub(crate) fn signed(
        sk: &SigningKey,
        self_id: &str,
        plane: Plane,
        index: u32,
        prev: &str,
        records: Vec<MediumRecord>,
    ) -> Segment {
        let kid = hex::encode(sk.verifying_key().to_bytes());
        let attestation =
            build_segment_attestation(sk, &kid, self_id, plane, index, prev, &records);
        Segment {
            plane,
            index,
            prev_commitment: prev.to_string(),
            self_node_id_hex: self_id.to_string(),
            attestation: Some(attestation),
            records,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{bytes, enroll, segment, sk};

    /// Shorthand for this module's tests: `n` distinct records under one signed segment.
    /// Delegates to `tests_support::signed` rather than building its own segment — ONE
    /// fixture builder for the whole crate, because every attestation assertion below
    /// rests on exactly what it produces.
    fn signed_segment(
        sk: &SigningKey,
        self_id: &str,
        plane: Plane,
        index: u32,
        prev: &str,
        n: usize,
    ) -> Segment {
        let records = (0..n)
            .map(|i| tests_support::distinct_record(1, i as u8))
            .collect();
        tests_support::signed(sk, self_id, plane, index, prev, records)
    }

    #[test]
    fn a_signed_segment_verifies_and_names_its_node() {
        let sk = sk();
        let seg = signed_segment(&sk, "abcd", Plane::Clinical, 0, "", 3);
        assert_eq!(verify_segment_attestation(&seg), Some("abcd".to_string()));
    }

    /// The commitment is order-independent: frame reordering is harmless under set-union,
    /// so it must not invalidate an attestation.
    ///
    /// `a` and `b` MUST genuinely differ in `signed_bytes`, `source_seq` and/or `dek_wrapped` —
    /// the fields `segment_commitment` covers (see its doc comment above). **`dek_wrapped` joined
    /// that list in slice 2c (#524); this doc said the commitment "deliberately excludes" it,
    /// which stopped being true the moment custody started riding the medium.**
    /// `testkit::record(flags)` still varies only `attestation` and `attester_key`, which the
    /// commitment does not cover, so two `record(_)` fixtures remain byte-identical on the
    /// covered axis — swapping two identical items proves nothing, and this test would still
    /// pass even if a refactor made the commitment order-DEPENDENT. Use
    /// `distinct_record(lineage, n)` (which varies both covered fields by `(lineage, n)`) or
    /// build records inline with distinct
    /// values instead — do NOT simplify this fixture back to `record(...)`.
    #[test]
    fn the_commitment_is_order_independent() {
        let a = tests_support::distinct_record(1, 0);
        let b = tests_support::distinct_record(1, 1);
        // Prove the fixtures are genuinely distinct on exactly the axis that matters: if the
        // single-record commitments differ, `signed_bytes`/`source_seq` differ too — so a
        // future edit that quietly re-vacuums this fixture (e.g. back to `record(flags)`)
        // trips this assertion before the order-independence check below could go vacuous again.
        assert_ne!(
            segment_commitment(std::slice::from_ref(&a)),
            segment_commitment(std::slice::from_ref(&b)),
            "fixture bug: a and b must differ in the fields segment_commitment covers"
        );
        assert_eq!(
            segment_commitment(&[a.clone(), b.clone()]),
            segment_commitment(&[b, a]),
            "reordering records must not change the commitment"
        );
    }

    /// Adding, removing or altering ONE record breaks the attestation.
    #[test]
    fn altering_a_record_breaks_the_attestation() {
        let sk = sk();
        let mut seg = signed_segment(&sk, "abcd", Plane::Node, 0, "", 2);
        seg.records[0].signed_bytes[0] ^= 0xff;
        assert_eq!(verify_segment_attestation(&seg), None, "must fail closed");

        let mut short = signed_segment(&sk, "abcd", Plane::Node, 0, "", 2);
        short.records.pop();
        assert_eq!(verify_segment_attestation(&short), None);
    }

    /// The attestation binds the segment's POSITION as well as its contents: replaying a
    /// genuine segment at another index, or under another plane tag, fails.
    #[test]
    fn the_attestation_binds_plane_index_and_predecessor() {
        let sk = sk();
        let good = signed_segment(&sk, "abcd", Plane::Clinical, 4, "cafe", 2);
        assert!(verify_segment_attestation(&good).is_some());

        for mutated in [
            Segment {
                index: 5,
                ..good.clone()
            },
            Segment {
                plane: Plane::Node,
                ..good.clone()
            },
            Segment {
                prev_commitment: "f00d".into(),
                ..good.clone()
            },
        ] {
            assert_eq!(
                verify_segment_attestation(&mutated),
                None,
                "a genuine attestation must not validate a segment moved in the chain"
            );
        }
    }

    /// C1 (#500 final review): `source_seq` is the medium's cursor — `watermark()` trusts
    /// `max(source_seq)` over the verified prefix — yet it is COSE-signed nowhere (only
    /// `signed_bytes` is) and, before this fix, was not committed to either. Altering it
    /// after signing must now break the segment's attestation exactly like altering any
    /// other field of a record does.
    #[test]
    fn altering_source_seq_breaks_the_attestation() {
        let sk = sk();
        let mut seg = signed_segment(&sk, "abcd", Plane::Clinical, 0, "", 2);
        // Flip the sign bit: the same shape of damage the finding describes — a single bit
        // turning a modest seq into a huge one (~4.6e18), which is what would silently wreck
        // the watermark if this field were uncommitted.
        seg.records[0].source_seq ^= i64::MIN;
        assert_eq!(
            verify_segment_attestation(&seg),
            None,
            "source_seq must be bound into the commitment, or a corrupted cursor verifies clean"
        );
    }

    /// An unsigned segment yields no attested id — never a wrong one. Fail closed.
    #[test]
    fn an_unsigned_segment_attests_nothing() {
        let seg = Segment {
            attestation: None,
            ..segment(Plane::Clinical, 0, 1)
        };
        assert_eq!(verify_segment_attestation(&seg), None);
    }

    /// A tampered attestation withholds the id rather than misdirecting it. The attacker
    /// holds no private key, so a WRONG-but-valid attestation cannot be forged — the only
    /// achievable outcome is withholding, which fails closed.
    #[test]
    fn a_tampered_attestation_fails_closed() {
        let sk = sk();
        let mut seg = signed_segment(&sk, "abcd", Plane::Clinical, 0, "", 1);
        let att = seg.attestation.as_mut().unwrap();
        let last = att.len() - 1;
        att[last] ^= 0x01;
        assert_eq!(verify_segment_attestation(&seg), None);
    }

    /// `event_set_commitment` keeps its exact CAIRNB2 value after being refactored to
    /// share `commitment_over` with `segment_commitment`. A changed value would
    /// invalidate every existing signed medium in the field.
    ///
    /// I9 (#500 final review): the ORIGINAL version of this test derived N=1 independently
    /// but only `assert_ne!`'d N=2 against itself — and N=1 alone does not pin the JOIN.
    /// The most plausible future change (inserting a separator between the concatenated
    /// addresses before hashing) is IDENTICAL to today's value at N=1 (there is only one
    /// address to "separate" from nothing) and also satisfies a bare `assert_ne!` at N=2 (a
    /// different-but-still-wrong value is still different from `one`). So the guard passed
    /// while the exact case it claims to pin — every medium with more than one record —
    /// silently broke. Derive N=2 independently too, by the same recipe `commitment_over`
    /// documents (sort the addresses, concatenate with NO separator, hash), and assert
    /// EQUALITY, not just difference.
    #[test]
    fn event_set_commitment_is_unchanged_by_the_shared_helper() {
        let sk = sk();
        let e1 = enroll(&sk, "a");
        let e2 = enroll(&sk, "b");
        // Pinned by construction: the commitment of a one-event set is the multihash of
        // that event's own address, which we can compute here independently.
        let one = crate::marker::event_set_commitment(std::slice::from_ref(&e1));
        let expected_one =
            hex::encode(cairn_event::event_address(&cairn_event::event_address(&e1)));
        assert_eq!(
            one, expected_one,
            "the CAIRNB2 commitment must not change (N=1)"
        );

        let two = crate::marker::event_set_commitment(&[e1.clone(), e2.clone()]);
        let mut addresses = [
            cairn_event::event_address(&e1),
            cairn_event::event_address(&e2),
        ];
        addresses.sort();
        let expected_two = hex::encode(cairn_event::event_address(&addresses.concat()));
        assert_eq!(
            two, expected_two,
            "the CAIRNB2 commitment must not change (N=2) — a changed join (e.g. an \
             inserted separator) is invisible at N=1 and would still pass a bare assert_ne!"
        );
        assert_ne!(
            one, two,
            "sanity: different sets must commit to different values"
        );
    }

    /// `record_count` is checked as its OWN conjunct, not merely riding along with
    /// `segment_commitment`.
    ///
    /// Mutation testing (task 6 review) found that deleting the `record_count` conjunct
    /// turned no test red: `build_segment_attestation`'s public API always derives
    /// `record_count` and `segment_commitment` from the SAME records slice, so every
    /// existing test that shortens or alters a segment's records changes its
    /// `segment_commitment` too — that conjunct alone already catches them, leaving
    /// `record_count` untested. Per house rule 5, a conjunct no test kills gets a test
    /// added, not quietly deleted. This test signs the builder's own body
    /// (`segment_attestation_body`) with ONE field changed: `segment_commitment` still
    /// matches the segment's real records, `record_count` deliberately does not —
    /// isolating the one conjunct that can actually catch it.
    ///
    /// The control assertion is what keeps this honest (#525): it was once a hand-built
    /// payload that silently lacked `plane_tag`, so verification refused it at THAT
    /// conjunct and the test passed without ever reaching `record_count`.
    #[test]
    fn record_count_is_checked_independently_of_segment_commitment() {
        let sk = sk();
        let kid = hex::encode(sk.verifying_key().to_bytes());
        let records = vec![
            tests_support::distinct_record(1, 0),
            tests_support::distinct_record(1, 1),
        ];
        let segment_with = |body: &EventBody| Segment {
            plane: Plane::Clinical,
            index: 0,
            prev_commitment: String::new(),
            self_node_id_hex: "abcd".into(),
            attestation: Some(sign(body, &sk).expect("signing").signed_bytes),
            records: records.clone(),
        };
        let mut body = segment_attestation_body(&kid, "abcd", Plane::Clinical, 0, "", &records);
        assert_eq!(
            verify_segment_attestation(&segment_with(&body)),
            Some("abcd".to_string()),
            "control: the unaltered body must verify, or the refusal below proves nothing"
        );
        // Deliberately WRONG: one more than `records.len()`; everything else is genuine.
        body.payload["record_count"] = serde_json::json!(records.len() as u64 + 1);
        assert_eq!(
            verify_segment_attestation(&segment_with(&body)),
            None,
            "record_count must be checked even when segment_commitment matches"
        );
    }

    /// `segment_commitment`'s recipe is pinned by an INDEPENDENT derivation, exactly as
    /// `event_set_commitment` already is.
    ///
    /// `source_seq.to_be_bytes()` -> `to_le_bytes()` survived the whole suite, because every
    /// other assertion computes the expected value with the very function under test. This
    /// value is written ONTO the medium as every segment's `prev_commitment` and is verified
    /// by OTHER NODES ON OTHER BUILDS — principle 11 makes a mixed-version fleet the normal
    /// case, so a changed recipe splits the fleet silently. N=1 and N=2 both, because the
    /// N=2 case is what pins the separator-free sorted join.
    ///
    /// ⚠️ RE-FROZEN 2026-09-05 (#524, slice 2c). `by_hand` below changed ON PURPOSE: the
    /// segment commitment gained `dek_wrapped` (absence included, via a one-byte presence
    /// tag). This is the golden pin for that recipe — this crate has no literal-hex pin for
    /// it in `wire_pins.rs` because `segment_commitment`'s output is a computed string fed
    /// into a signed JSON payload, not a fixed on-disk byte layout `wire_pins.rs` frames; an
    /// INDEPENDENT re-derivation (not a copy of the function under test) is what "pinned"
    /// means here, same as `event_set_commitment`'s pin above. It cost no compatibility
    /// because at that moment NOTHING outside this crate's own tests wrote CAIRNB3 —
    /// `backup_to` still wrote CAIRNB2 — so no medium in the field carried the old
    /// commitment. After slice 2c that is no longer true: from here on a change to this
    /// recipe is a FORMAT BREAK and needs a new container revision, not a re-freeze.
    ///
    /// ⚠️ RE-FROZEN AGAIN 2026-10-13 (#556): the commitment gained `attestation` and
    /// `attester_key`, by the DEK's presence-tag-then-digest rule. A re-freeze rather than a new
    /// container revision ON THE MAINTAINER'S CONFIRMATION that nothing is deployed: no CAIRNB3
    /// medium and no distributed record exists outside development and test rigs, so no medium
    /// in the field carries the old value. That is a fact about 2026-10-13, not a precedent —
    /// once a release ships a CAIRNB3 writer, the paragraph above governs again.
    #[test]
    fn segment_commitment_recipe_is_pinned_independently() {
        // Derive the expectation by hand, from the format definition rather than from the
        // function: content-address each record's bytes, append its big-endian source_seq,
        // then for each of the DEK (#524), the attestation and the attester key (#556) a
        // one-byte presence tag (0 = absent; 1 = present, followed by that field's own
        // content-address), and feed the whole item through the crate's one commitment
        // primitive.
        let by_hand = |records: &[MediumRecord]| -> String {
            let items: Vec<Vec<u8>> = records
                .iter()
                .map(|r| {
                    let mut v = cairn_event::event_address(&r.signed_bytes);
                    v.extend_from_slice(&r.source_seq.to_be_bytes());
                    // The same presence-tag-then-digest rule, in this order, for the wrapped
                    // DEK (#524) and then the two human-authorship sidecars (#556).
                    for field in [&r.dek_wrapped, &r.attestation, &r.attester_key] {
                        match field {
                            None => v.push(0u8),
                            Some(b) => {
                                v.push(1u8);
                                v.extend_from_slice(&cairn_event::event_address(b));
                            }
                        }
                    }
                    v
                })
                .collect();
            let refs: Vec<&[u8]> = items.iter().map(Vec::as_slice).collect();
            crate::marker::commitment_over(&refs)
        };

        let one = vec![tests_support::distinct_record(1, 0)];
        assert_eq!(
            segment_commitment(&one),
            by_hand(&one),
            "N=1 recipe drifted"
        );
        // A LITERAL golden value, not merely a match against `by_hand`: a mirrored edit to
        // both `segment_commitment` and `by_hand` in the same commit (e.g. moving the tag
        // after the digest, or flipping which of 0/1 means "present") would keep the
        // assertion above green while silently changing the wire value every other build
        // verifies against. Only a hard-coded expectation catches that class of change.
        assert_eq!(
            segment_commitment(&one),
            "122031999f74cdfdac9a842e35731d86ed1c4db7108013ee6ea819af0bade31493e5",
            "N=1 golden commitment changed — this is a FORMAT BREAK, see segment_commitment's docstring"
        );

        let two = vec![
            tests_support::distinct_record(1, 0),
            tests_support::distinct_record(1, 1),
        ];
        assert_eq!(
            segment_commitment(&two),
            by_hand(&two),
            "N=2 recipe drifted"
        );

        // And the two differ, so the N=2 case is not vacuously equal to the N=1 case.
        assert_ne!(segment_commitment(&one), segment_commitment(&two));

        // `source_seq` really is inside the commitment: changing only it must change the
        // value. (This is the C1 fix from the earlier review; pinned here against the
        // endianness mutation as well.)
        let mut moved = one.clone();
        moved[0].source_seq += 1;
        assert_ne!(
            segment_commitment(&one),
            segment_commitment(&moved),
            "source_seq must be bound, or the watermark is authenticated by nothing"
        );

        // #524: the DEK-ABSENCE branch (tag 0) is pinned too, not just the presence branch.
        // `distinct_record` always sets a DEK, so without this case the `by_hand` recipe
        // above would never exercise the tag's other arm, and a build that dropped the tag
        // entirely for `None` (collapsing back to today's undetectable-strip bug) would
        // still pass every assertion before this one.
        let mut no_dek = one.clone();
        no_dek[0].dek_wrapped = None;
        assert_eq!(
            segment_commitment(&no_dek),
            by_hand(&no_dek),
            "N=1 no-DEK recipe drifted"
        );
        assert_ne!(
            segment_commitment(&one),
            segment_commitment(&no_dek),
            "the DEK-presence tag must change the commitment, or absence is invisible again"
        );
        // The no-DEK branch gets its own golden literal too, for the same reason as `one`'s
        // above: a mirrored 0/1 flip changes BOTH `one` and `no_dek` in a way that could
        // still satisfy every relative `assert_ne!`/`assert_eq!` above, but cannot satisfy
        // two independently-pinned literals at once.
        assert_eq!(
            segment_commitment(&no_dek),
            "1220060ce248d7501d2e4990bb869e3efead2f8069b94abd8323c2f68d5800088156",
            "N=1 no-DEK golden commitment changed — this is a FORMAT BREAK, see segment_commitment's docstring"
        );
    }

    /// A runtime-derived stand-in for a wrapped DEK, distinguished only by `seed`. NEVER a
    /// byte-array literal (house rule 6a, #146) — and kept named `dek_bytes`, not `salt`/
    /// `nonce`/`iv` (house rule 6b, #527): those three names are CodeQL sinks regardless of
    /// how the value was derived, but "dek" is not, and a wrapped DEK is genuinely what this
    /// stands in for, so its real name is also the safe name.
    fn dek_bytes(seed: u8) -> [u8; 32] {
        std::array::from_fn(|i| seed ^ i as u8)
    }

    /// A record carrying a human-authorship token and attester key, both runtime-derived and
    /// distinguished by `seed` (house rule 6 — never literals). Everything else is fixed, so a
    /// commitment difference between two calls is attributable to the token fields alone.
    fn record_with_token(
        attestation: Option<Vec<u8>>,
        attester_key: Option<Vec<u8>>,
    ) -> MediumRecord {
        MediumRecord {
            signed_bytes: bytes(1, 40),
            attestation,
            attester_key,
            dek_wrapped: None,
            source_seq: 1,
        }
    }

    fn token(seed: u8) -> Vec<u8> {
        bytes(seed, 64)
    }

    /// #556: the human-authorship token is committed to. Stripping it out of a medium used to
    /// leave every signature and chain link valid; for an event of a type the restoring node
    /// cannot classify yet, the door then stores it tokenless and re-adjudication (db/043) has
    /// nothing to verify — the event can never gain power, silently. Deleting, swapping, or
    /// emptying either sidecar must now change the commitment.
    #[test]
    fn stripping_or_swapping_a_human_authorship_token_breaks_the_commitment() {
        let carried = segment_commitment(&[record_with_token(Some(token(3)), Some(token(4)))]);
        for (what, altered) in [
            (
                "attestation stripped",
                record_with_token(None, Some(token(4))),
            ),
            (
                "attester key stripped",
                record_with_token(Some(token(3)), None),
            ),
            (
                "attestation swapped",
                record_with_token(Some(token(5)), Some(token(4))),
            ),
            (
                "attester key swapped",
                record_with_token(Some(token(3)), Some(token(5))),
            ),
            (
                "attestation emptied",
                record_with_token(Some(vec![]), Some(token(4))),
            ),
            (
                "attester key emptied",
                record_with_token(Some(token(3)), Some(vec![])),
            ),
        ] {
            assert_ne!(
                carried,
                segment_commitment(&[altered]),
                "{what}: the commitment must change, or the strip is invisible on the medium"
            );
        }
    }

    /// The two sidecars are committed in separate slots, so the same bytes moved from one field
    /// to the other is a different record. Without the per-field tag this could collide.
    #[test]
    fn a_token_in_the_wrong_slot_is_a_different_record() {
        assert_ne!(
            segment_commitment(&[record_with_token(Some(token(3)), None)]),
            segment_commitment(&[record_with_token(None, Some(token(3)))]),
        );
    }

    /// #556, end to end: stripping the token out of an already-SIGNED segment breaks its
    /// attestation — the path `chain_report` and restore actually take.
    #[test]
    fn stripping_a_token_breaks_a_signed_segments_attestation() {
        let sk = sk();
        let mut seg = signed_segment(&sk, "abcd", Plane::Clinical, 0, "", 2);
        assert!(
            seg.records[0].attestation.is_some(),
            "fixture bug: nothing to strip"
        );
        seg.records[0].attestation = None;
        assert_eq!(
            verify_segment_attestation(&seg),
            None,
            "stripping a human-authorship token out of a verified segment must break its \
             attestation, or a restored event can silently never gain power (#556)"
        );
    }

    /// A `MediumRecord` fixture for isolating the DEK's effect on the commitment.
    /// `signed_bytes` is always the SAME fixed bytes (`bytes(1, 40)`) regardless of `n` —
    /// unlike `distinct_record`, which varies it — and only `source_seq` tracks `n`. Call it
    /// with the SAME `n` and different `dek`s, as both `#524` tests below do, and any
    /// commitment difference is attributable to `dek_wrapped` alone.
    fn record_with_dek(n: u8, dek: Option<[u8; 32]>) -> MediumRecord {
        MediumRecord {
            signed_bytes: bytes(1, 40),
            attestation: None,
            attester_key: None,
            dek_wrapped: dek.map(|d| d.to_vec()),
            source_seq: i64::from(n),
        }
    }

    /// #524: the attestation bound `(event_address(signed_bytes), source_seq)` and NOT the
    /// DEK, so stripping custody out of a verified segment left the medium reporting fully
    /// intact and the restored body silently unopenable.
    #[test]
    fn deleting_a_wrapped_dek_breaks_the_commitment() {
        let with_custody = vec![record_with_dek(1, Some(dek_bytes(7)))];
        let stripped = vec![record_with_dek(1, None)];
        assert_ne!(
            segment_commitment(&with_custody),
            segment_commitment(&stripped),
            "removing a DEK must change the commitment, or the deletion is undetectable"
        );
    }

    /// Swapping a wrapped DEK for a different one (not just deleting it) must also change
    /// the commitment — the commitment covers the DEK's CONTENT, not merely its presence.
    #[test]
    fn a_different_wrapped_dek_breaks_the_commitment() {
        let a = vec![record_with_dek(1, Some(dek_bytes(7)))];
        let b = vec![record_with_dek(1, Some(dek_bytes(8)))];
        assert_ne!(segment_commitment(&a), segment_commitment(&b));
    }

    /// #524 review: `MediumRecord::dek_wrapped`'s doc says `None` (no DEK travelled) and
    /// `Some(vec![])` (an empty DEK travelled) are DIFFERENT facts — the exact distinction
    /// the presence tag names in its own rationale but which no test exercised. Unlike
    /// `attestation`, where that None/Some(vec![]) distinction matters because a downstream
    /// door treats them differently, nothing downstream distinguishes an empty DEK from no
    /// DEK — but the commitment must still tell them apart, or a future variant that folds
    /// the DEK in differently (see the docstring on `segment_commitment`) could silently
    /// reintroduce the collision this tag exists to rule out.
    #[test]
    fn an_empty_dek_differs_from_no_dek() {
        let none = vec![record_with_dek(1, None)];
        let mut empty = record_with_dek(1, None);
        empty.dek_wrapped = Some(vec![]);
        assert_ne!(
            segment_commitment(&none),
            segment_commitment(&[empty]),
            "an empty wrapped DEK must not commit identically to no DEK travelling at all"
        );
    }

    /// #524, end-to-end: stripping a wrapped DEK out of an already-SIGNED segment must break
    /// its attestation, not merely change the bare `segment_commitment` value in isolation —
    /// this is the actual restore-time path #524 is about (`verify_segment_attestation` is
    /// what `chain_report`/restore call). Same shape as
    /// `altering_source_seq_breaks_the_attestation` above: sign a segment honestly, mutate
    /// one record afterwards the way an attacker or corruption would, and confirm the
    /// signature that used to verify no longer does.
    #[test]
    fn deleting_a_wrapped_dek_breaks_a_signed_segments_attestation() {
        let sk = sk();
        let mut seg = signed_segment(&sk, "abcd", Plane::Clinical, 0, "", 2);
        assert!(
            seg.records[0].dek_wrapped.is_some(),
            "fixture bug: nothing to strip"
        );
        seg.records[0].dek_wrapped = None;
        assert_eq!(
            verify_segment_attestation(&seg),
            None,
            "stripping a wrapped DEK out of a verified segment must break its attestation, or \
             a restored body silently becomes unopenable while the medium reports healthy (#524)"
        );
    }

    /// A validly-signed event of the WRONG TYPE is not a segment attestation.
    ///
    /// Deleting the `event_type` check survived the suite: every existing fixture failed on a
    /// later payload-key lookup instead, so the type check was never the thing under test.
    /// It is the one bind that stops a GENUINE signed object being replayed into the wrong
    /// role — the payload keys alone are not a type.
    #[test]
    fn a_signed_event_of_the_wrong_type_is_not_a_segment_attestation() {
        let sk = crate::testkit::sk();
        let key_id = crate::testkit::kid(&sk);
        let records = vec![tests_support::distinct_record(1, 0)];
        let seg = Segment {
            plane: Plane::Clinical,
            index: 0,
            prev_commitment: String::new(),
            self_node_id_hex: "abcd".into(),
            attestation: None,
            records: records.clone(),
        };

        // Every payload field a real attestation carries, correct in every particular —
        // only `event_type` is wrong.
        let body = EventBody {
            event_id: uuid::Uuid::now_v7().to_string(),
            patient_id: cairn_event::NIL_PATIENT.into(),
            event_type: "clinical.medication".into(),
            schema_version: "node/1".into(),
            hlc: Hlc {
                wall: 0,
                counter: 0,
                node_origin: "abcd".into(),
            },
            t_effective: None,
            signer_key_id: key_id.clone(),
            contributors: serde_json::json!([{"actor_id": key_id, "role": "recorded"}]),
            payload: serde_json::json!({
                "self_node_id_hex": "abcd",
                "plane": Plane::Clinical.label(),
                "plane_tag": Plane::Clinical.tag(),
                "segment_index": 0,
                "record_count": records.len(),
                "segment_commitment": segment_commitment(&records),
                "prev_commitment": "",
            }),
            attachments: vec![],
            plaintext_twin: None,
            clock_grade: cairn_event::ClockGrade::SelfAsserted,
            safety: None,
        };
        let impostor = sign(&body, &sk).expect("signing").signed_bytes;

        let seg = Segment {
            attestation: Some(impostor),
            ..seg
        };
        assert_eq!(
            verify_segment_attestation(&seg),
            None,
            "a genuinely signed event whose payload happens to match is still not a \
             `node.segment_attested`; without the type check any signed object with the \
             right keys could be replayed into this role"
        );

        // Positive control: the SAME segment with a real attestation verifies, so the
        // rejection above is about the type and nothing else.
        let real =
            build_segment_attestation(&sk, &key_id, "abcd", Plane::Clinical, 0, "", &records);
        let good = Segment {
            attestation: Some(real),
            ..seg
        };
        assert_eq!(verify_segment_attestation(&good), Some("abcd".into()));
    }
}
