//! The local-state key (LSK): the key that seals a node's `CAIRNL1` local-state export
//! (ADR-0026 slice A7).
//!
//! WHY THIS LIVES HERE AND NOT IN `cairn-node` (issue #516). The LSK is wrapped exactly the way
//! a [`crate::seal::SealedKey`]'s DEK is — Argon2id KEKs from the operational passphrase and
//! the paper recovery code, XChaCha20-Poly1305 over the key — and it reuses the same low-level
//! helpers to do it. While this code lived in `cairn-node/src/localstate.rs`, those helpers
//! (`rand_bytes`, `aead_encrypt`, `aead_decrypt`, `wrap_dek`, `try_unwrap`) had to be `pub` for
//! it to reach them across the crate boundary, which let ANY dependant hand-roll a wrap past
//! this crate's façade. Owning the LSK here keeps them `pub(crate)`.
//!
//! Only the cryptography lives here. The `CAIRNL1`/`CAIRNX1` framing, the bundle's contents
//! and the file paths stay in `cairn_node::localstate`, which re-exports these items.
//!
//! The serde field names below ARE the on-disk wire shape of the `.lsk` sidecar and the
//! `CAIRNL1` export (`cairn-node/tests/localstate_wire_pins.rs` pins them): never rename one.

use crate::seal::{
    aead_decrypt, aead_encrypt, normalize_recovery_code, rand_bytes, try_unwrap, wrap_dek,
    ArgonParams, SealError, Wrap,
};
use cairn_event::keys::Secret32;
use serde::{Deserialize, Serialize};
// The decrypted bundle is variable-length, so it cannot be a `Secret32`; `Zeroizing` wipes it.
use zeroize::Zeroizing;

/// The dual-wraps of a long-lived local-state DEK (LSK), established ONCE at provisioning
/// (the can't-retrofit day-one piece). A random 32-byte LSK is wrapped under a KEK from the
/// operational passphrase AND a KEK from the recovery code; either secret recovers it.
/// This is the `.lsk` sidecar's payload. `Debug` is intentionally NOT derived (mirrors
/// `SealedKey`) so a stray `{:?}` cannot dump wrapped key material.
#[derive(Clone, Serialize, Deserialize)]
pub struct LskWraps {
    argon: ArgonParams,
    salt_op: [u8; 16],
    salt_rec: [u8; 16],
    wrap_op: Wrap,
    wrap_rec: Wrap,
}

/// A sealed local-state export: the stable LSK wraps PLUS this export's freshly-encrypted
/// bundle. Self-contained — an off-site restore needs only this (the recovery code unwraps
/// the LSK, which decrypts the payload). `Debug` deliberately not derived.
#[derive(Clone, Serialize, Deserialize)]
pub struct SealedLocalState {
    wraps: LskWraps,
    payload_nonce: [u8; 24],
    payload_ct: Vec<u8>,
}

impl SealedLocalState {
    /// Assemble a sealed export from its three parts.
    ///
    /// #511 rides-along 3, and worth stating precisely so nobody reads more into it than it
    /// gives: this does **not** make a mismatched pairing impossible — node A's wraps with
    /// node B's payload is still expressible, because nothing here can tell whose LSK sealed
    /// which ciphertext. What it removes is the ability to reach that state by poking one
    /// `pub` field of an otherwise-consistent value. A caller now has to name all three parts
    /// together, which is a deliberate, reviewable act rather than an edit that looks local.
    pub fn new(wraps: LskWraps, payload_nonce: [u8; 24], payload_ct: Vec<u8>) -> Self {
        SealedLocalState {
            wraps,
            payload_nonce,
            payload_ct,
        }
    }

    /// The LSK wraps this export was sealed under.
    pub fn wraps(&self) -> &LskWraps {
        &self.wraps
    }

    /// The AEAD nonce for the sealed payload.
    pub fn payload_nonce(&self) -> &[u8; 24] {
        &self.payload_nonce
    }

    /// The sealed bundle ciphertext.
    pub fn payload_ct(&self) -> &[u8] {
        &self.payload_ct
    }
}

/// Establish the long-lived local-state DEK and dual-wrap it. Called ONCE at provisioning
/// (`init`/`seal-key`/`establish-local-state-key`) when BOTH secrets are in hand. The LSK
/// itself is discarded after wrapping — every later export re-derives it from the op-pass.
/// Reuses `seal::wrap_dek` (the same audited Argon2id+AEAD wrap the signing key uses).
pub fn establish_lsk(op_pass: &str, recovery_code: &str) -> Result<LskWraps, SealError> {
    let argon = ArgonParams::default();
    // The LSK is discarded after wrapping (every later export re-derives it from the
    // op-pass), so hold it in `Secret32` — it must not linger on the stack afterwards.
    // `random` fills it in place, so no unwiped copy is left behind (#544).
    let lsk = Secret32::random().map_err(|e| SealError::Entropy(e.to_string()))?;
    let salt_op = rand_bytes::<16>()?;
    let salt_rec = rand_bytes::<16>()?;
    let wrap_op = wrap_dek(&lsk, op_pass, &salt_op, &argon)?;
    // Normalize the recovery code so any spacing/case the human re-types still unseals.
    let wrap_rec = wrap_dek(
        &lsk,
        &normalize_recovery_code(recovery_code),
        &salt_rec,
        &argon,
    )?;
    Ok(LskWraps {
        argon,
        salt_op,
        salt_rec,
        wrap_op,
        wrap_rec,
    })
}

/// Seal the current bundle for export: unwrap the LSK with the op-pass (the unattended,
/// runtime-available secret), then AEAD-encrypt the bundle under the LSK with a fresh nonce.
/// The wraps are carried through unchanged (stable across exports — ADR-0026 point 5).
/// Errors if the op-pass cannot unwrap the LSK (never seals under a wrong/garbage key).
pub fn seal_local_state(
    wraps: &LskWraps,
    op_pass: &str,
    bundle: &[u8],
) -> Result<SealedLocalState, SealError> {
    let lsk = try_unwrap(&wraps.wrap_op, op_pass, &wraps.salt_op, &wraps.argon)
        .ok_or(SealError::LskUnwrap)?;
    let payload_nonce = rand_bytes::<24>()?;
    let payload_ct = aead_encrypt(lsk.as_bytes(), &payload_nonce, bundle)?;
    Ok(SealedLocalState {
        wraps: wraps.clone(),
        payload_nonce,
        payload_ct,
    })
}

/// Recover the bundle via the operational passphrase (re-export / self-verify path).
pub fn unseal_local_state_op(s: &SealedLocalState, op_pass: &str) -> Option<Zeroizing<Vec<u8>>> {
    let lsk = try_unwrap(&s.wraps.wrap_op, op_pass, &s.wraps.salt_op, &s.wraps.argon)?;
    // Zeroizing at the SOURCE, not at each call site. This buffer is the decrypted
    // bundle CBOR, which since ADR-0066 decision 3 holds the node's raw X25519 custody
    // secret in the clear. Returning a bare `Vec<u8>` made wiping a discipline every
    // caller had to remember. (`try_unwrap` itself returns a `Secret32` since #511, which
    // wipes itself; this wrapper is for the variable-length CBOR it decrypts, which cannot be
    // a `Secret32`.)
    aead_decrypt(lsk.as_bytes(), &s.payload_nonce, &s.payload_ct).map(Zeroizing::new)
}

/// Recover the bundle via the recovery code (the disaster-recovery path — the only
/// guaranteed-available secret after total disk loss). The code is normalized first.
pub fn unseal_local_state_rec(
    s: &SealedLocalState,
    recovery_code: &str,
) -> Option<Zeroizing<Vec<u8>>> {
    let lsk = try_unwrap(
        &s.wraps.wrap_rec,
        &normalize_recovery_code(recovery_code),
        &s.wraps.salt_rec,
        &s.wraps.argon,
    )?;
    // Zeroizing at the source, for the reason `unseal_local_state_op` gives.
    aead_decrypt(lsk.as_bytes(), &s.payload_nonce, &s.payload_ct).map(Zeroizing::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OP: &str = "op-pass";
    const REC: &str = "AB12C-D34EF";
    /// Stands in for a serialized `LocalState`: the crypto here never looks inside the bundle.
    const BUNDLE: &[u8] = b"a local-state bundle";

    #[test]
    fn lsk_seal_then_unseal_via_both_recipients() {
        let wraps = establish_lsk(OP, REC).unwrap();
        let sealed = seal_local_state(&wraps, OP, BUNDLE).unwrap();
        // Either secret recovers the same plaintext bundle.
        assert_eq!(
            unseal_local_state_op(&sealed, OP)
                .as_deref()
                .map(Vec::as_slice),
            Some(BUNDLE)
        );
        assert_eq!(
            unseal_local_state_rec(&sealed, REC)
                .as_deref()
                .map(Vec::as_slice),
            Some(BUNDLE),
            "the recovery code (off-node escrow) must unseal — the disaster-recovery path"
        );
    }

    #[test]
    fn lsk_unseal_rejects_wrong_secret_and_tamper() {
        let wraps = establish_lsk(OP, REC).unwrap();
        let sealed = seal_local_state(&wraps, OP, BUNDLE).unwrap();
        assert_eq!(
            unseal_local_state_op(&sealed, "nope"),
            None,
            "wrong op-pass => None"
        );
        assert_eq!(
            unseal_local_state_rec(&sealed, "ZZZZZ"),
            None,
            "wrong recovery code => None"
        );
        // Flip a byte of the payload ciphertext: AEAD tag must fail.
        let mut t = sealed.clone();
        t.payload_ct[0] ^= 1;
        assert_eq!(
            unseal_local_state_op(&t, OP),
            None,
            "tampered payload must fail unseal"
        );
        // The LSK wrap is where the key actually lives on disk (the real storage-attacker
        // target): a flipped wrap ciphertext must fail the unwrap's AEAD tag, not silently
        // recover a corrupted key.
        let mut t2 = sealed.clone();
        t2.wraps.wrap_op.ct[0] ^= 1;
        assert_eq!(
            unseal_local_state_op(&t2, OP),
            None,
            "tampered op-wrap must fail unseal"
        );

        let mut t3 = sealed.clone();
        t3.wraps.wrap_rec.ct[0] ^= 1;
        assert_eq!(
            unseal_local_state_rec(&t3, REC),
            None,
            "tampered rec-wrap must fail unseal"
        );
    }

    #[test]
    fn seal_local_state_needs_the_op_pass_to_unwrap_the_lsk() {
        // seal_local_state unwraps the LSK with the op-pass; a wrong op-pass cannot
        // unwrap it, so sealing must fail rather than silently produce a bundle under a
        // wrong/garbage key.
        let wraps = establish_lsk(OP, REC).unwrap();
        let err = seal_local_state(&wraps, "wrong-op", BUNDLE)
            .err()
            .expect("a wrong op-pass must not seal");
        // cairn-node prints this to the operator; it predates the move (#516) — keep it.
        assert_eq!(
            err.to_string(),
            "operational passphrase did not unwrap the local-state key"
        );
    }

    #[test]
    fn re_export_keeps_wraps_stable_but_refreshes_the_payload() {
        // ADR-0026 point 5 / Approach 1: the LSK (and thus its dual-wraps) is long-lived
        // across exports — only the payload re-encrypts. So two seals over the SAME wraps
        // must carry byte-identical wrap_op/wrap_rec (the recovery code still unseals both)
        // but DIFFERENT payload ciphertext (fresh nonce), and each unseals to its own bundle.
        let wraps = establish_lsk(OP, REC).unwrap();
        let a = seal_local_state(&wraps, OP, b"bundle-A").unwrap();
        let b = seal_local_state(&wraps, OP, b"bundle-B").unwrap();
        assert_eq!(
            a.wraps.wrap_op.ct, b.wraps.wrap_op.ct,
            "LSK op-wrap is stable across exports"
        );
        assert_eq!(
            a.wraps.wrap_rec.ct, b.wraps.wrap_rec.ct,
            "LSK rec-wrap is stable across exports"
        );
        assert_ne!(
            a.payload_ct, b.payload_ct,
            "each export re-encrypts the payload (fresh nonce)"
        );
        assert_eq!(
            unseal_local_state_rec(&a, REC)
                .as_deref()
                .map(Vec::as_slice),
            Some(b"bundle-A".as_slice())
        );
        assert_eq!(
            unseal_local_state_rec(&b, REC)
                .as_deref()
                .map(Vec::as_slice),
            Some(b"bundle-B".as_slice())
        );
    }
}
