//! §5.5 reattribution follow-ups: `identity.reattribute-countersign.asserted` and
//! `identity.reattribute-withdraw.asserted` (ADR-0118/0119). Pure: no I/O, no clock.
//!
//! A move with `needs` 1 waits for one countersignature; a pending move can instead be
//! withdrawn. Both follow-ups name the move the same way: by its event id and by its content
//! address (so the floor can tell the named event is the one the author meant). The floor
//! checks who may sign and whether the move is still pending; this module only shapes the
//! payload a node will sign and renders its legibility twin.
use serde_json::{json, Value};
use uuid::Uuid;

pub const REATTRIBUTE_COUNTERSIGN_EVENT_TYPE: &str = "identity.reattribute-countersign.asserted";
pub const REATTRIBUTE_WITHDRAW_EVENT_TYPE: &str = "identity.reattribute-withdraw.asserted";

/// Which follow-up this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FollowUp {
    Countersign,
    Withdraw,
}

impl FollowUp {
    /// The frozen wire event type.
    pub fn event_type(&self) -> &'static str {
        match self {
            FollowUp::Countersign => REATTRIBUTE_COUNTERSIGN_EVENT_TYPE,
            FollowUp::Withdraw => REATTRIBUTE_WITHDRAW_EVENT_TYPE,
        }
    }
}

/// One follow-up, naming the move it acts on.
#[derive(Debug, Clone)]
pub struct ReattributionFollowUp<'a> {
    pub kind: FollowUp,
    /// The id of the `identity.reattribute.asserted` event.
    pub reattribution: &'a str,
    /// That event's content address, as `event_log.content_address` holds it: the sha2-256
    /// multihash (`1220` and the 32-byte digest), 68 lowercase hex characters.
    pub reattribution_address: &'a str,
}

/// A caller error caught before signing (the floor refuses the same shapes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FollowUpShapeError {
    BadId,
    BadAddress,
}

impl std::fmt::Display for FollowUpShapeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadId => write!(f, "the reattribution id is not a lowercase hyphenated uuid"),
            Self::BadAddress => write!(
                f,
                "the address is not a content address (1220 and 64 lowercase hex characters)"
            ),
        }
    }
}

impl std::error::Error for FollowUpShapeError {}

/// Build the payload. Keys are frozen: `reattribution`, `reattribution_address`.
///
/// Both are canonical, as the floor (db/093) requires: the id in the one spelling
/// `Uuid::hyphenated` gives (lowercase, hyphens, no braces), and the address in lowercase hex.
/// A second spelling of the same id would let two follow-ups name one move differently.
pub fn reattribution_followup_body(f: &ReattributionFollowUp) -> Result<Value, FollowUpShapeError> {
    let id_ok = Uuid::parse_str(f.reattribution)
        .is_ok_and(|u| u.hyphenated().to_string() == f.reattribution);
    if !id_ok {
        return Err(FollowUpShapeError::BadId);
    }
    let a = f.reattribution_address;
    let digest = a.strip_prefix("1220").unwrap_or("");
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(FollowUpShapeError::BadAddress);
    }
    Ok(json!({ "reattribution": f.reattribution, "reattribution_address": a }))
}

/// The plaintext legibility twin: which move, and what was done to it.
pub fn render_followup_twin(f: &ReattributionFollowUp) -> String {
    match f.kind {
        FollowUp::Countersign => format!(
            "Countersigned the move {} of a note to another chart.",
            f.reattribution
        ),
        FollowUp::Withdraw => format!(
            "Withdrew the pending move {} of a note to another chart; nothing moved.",
            f.reattribution
        ),
    }
}

#[cfg(test)]
mod reattribution_followup_tests {
    use super::*;

    const ID: &str = "01900000-0000-7000-8000-000000000000";

    fn sample<'a>(kind: FollowUp, id: &'a str, addr: &'a str) -> ReattributionFollowUp<'a> {
        ReattributionFollowUp {
            kind,
            reattribution: id,
            reattribution_address: addr,
        }
    }

    fn addr() -> String {
        format!("1220{}", "ab12".repeat(16))
    }

    #[test]
    fn the_body_has_exactly_the_frozen_keys() {
        let a = addr();
        let v = reattribution_followup_body(&sample(FollowUp::Countersign, ID, &a)).unwrap();
        let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(|k| k.as_str()).collect();
        keys.sort();
        assert_eq!(keys, ["reattribution", "reattribution_address"]);
        assert_eq!(v["reattribution"], ID);
    }

    #[test]
    fn a_non_uuid_id_and_a_malformed_address_are_refused() {
        let a = addr();
        assert_eq!(
            reattribution_followup_body(&sample(FollowUp::Withdraw, "nope", &a)),
            Err(FollowUpShapeError::BadId)
        );
        for bad in [
            a.to_uppercase(),
            "ab12".to_string(),
            format!("{a}0"),
            "g".repeat(64),
            "ab12".repeat(16), // the bare digest, without the multihash prefix
            format!("1e20{}", "ab12".repeat(16)), // another multihash (blake3)
        ] {
            assert_eq!(
                reattribution_followup_body(&sample(FollowUp::Withdraw, ID, &bad)),
                Err(FollowUpShapeError::BadAddress),
                "{bad}"
            );
        }
    }

    #[test]
    fn only_the_canonical_spelling_of_the_id_is_accepted() {
        let a = addr();
        // Letters in it, so the uppercase spelling differs.
        let id = "0190abcd-0000-7000-8000-00000000beef";
        assert!(reattribution_followup_body(&sample(FollowUp::Countersign, id, &a)).is_ok());
        for bad in [
            id.to_uppercase(),
            format!("{{{id}}}"),
            id.replace('-', ""),
            String::new(),
        ] {
            assert_eq!(
                reattribution_followup_body(&sample(FollowUp::Countersign, &bad, &a)),
                Err(FollowUpShapeError::BadId),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn event_types_are_the_frozen_wire_names_and_twins_name_the_move() {
        let a = addr();
        let c = sample(FollowUp::Countersign, ID, &a);
        let w = sample(FollowUp::Withdraw, ID, &a);
        assert_eq!(
            c.kind.event_type(),
            "identity.reattribute-countersign.asserted"
        );
        assert_eq!(
            w.kind.event_type(),
            "identity.reattribute-withdraw.asserted"
        );
        assert_eq!(
            render_followup_twin(&c),
            format!("Countersigned the move {ID} of a note to another chart.")
        );
        assert_eq!(
            render_followup_twin(&w),
            format!("Withdrew the pending move {ID} of a note to another chart; nothing moved.")
        );
    }
}
