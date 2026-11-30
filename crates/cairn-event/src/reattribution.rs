//! §5.5 reattribution: `identity.reattribute.asserted` (ADR-0118). Pure: explicit inputs,
//! no I/O, no clock. The floor (db/091) checks the closed set, the tiers and the window; this
//! module only shapes the payload a node will sign and renders its legibility twin.
//!
//! # What a reattribution is
//!
//! A clinician filed something in the wrong chart. `event_log` is append-only, so the events
//! cannot be edited; instead this event records that `events` now belong to chart `to`, and
//! every projection reads them there (an overlay). The source chart keeps a standing record of
//! the move. It is reversed by another reattribution (moving the events back), never withdrawn.
//!
//! It is an identity-plane event, so it travels in the clear (ADR-0052 §2): `from`, `to`, the
//! moved event ids, a free-text `reason`, a closed-vocabulary `basis`, and `needs`, the number
//! of countersignatures the move waits for (0 or 1: ADR-0118 decision 9 as amended by ADR-0119, the
//! two-person rule).
use serde_json::{json, Value};

pub const REATTRIBUTE_EVENT_TYPE: &str = "identity.reattribute.asserted";

/// Why the events were in the wrong chart (ADR-0118 "The event"). A closed vocabulary:
/// `other` is the honest answer when none fits, and `reason` carries the words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    Misfiled,
    WrongChart,
    WrongMark,
    IdentityTheft,
    Other,
}

impl Basis {
    /// Every basis, in wire order (the CLI's choices and the floor's CHECK list agree with it).
    pub const ALL: [Basis; 5] = [
        Basis::Misfiled,
        Basis::WrongChart,
        Basis::WrongMark,
        Basis::IdentityTheft,
        Basis::Other,
    ];

    /// The frozen wire spelling.
    pub fn wire(&self) -> &'static str {
        match self {
            Basis::Misfiled => "misfiled",
            Basis::WrongChart => "wrong-chart",
            Basis::WrongMark => "wrong-mark",
            Basis::IdentityTheft => "identity-theft",
            Basis::Other => "other",
        }
    }

    /// Read a wire word back; `None` for a word this build does not know.
    pub fn from_wire(word: &str) -> Option<Self> {
        Basis::ALL.into_iter().find(|b| b.wire() == word)
    }
}

/// One reattribution, as the mover states it.
#[derive(Debug, Clone)]
pub struct ReattributionAssertion<'a> {
    /// The chart the events read under now.
    pub from: &'a str,
    /// The chart they are moved to.
    pub to: &'a str,
    /// The closed set of moved event ids (a whole statement: ADR-0118 decision 1).
    pub events: &'a [String],
    /// Why, in the mover's words. Required.
    pub reason: &'a str,
    pub basis: Basis,
    /// Countersignatures the move waits for: 0 or 1 (ADR-0119).
    pub needs: u8,
}

/// A caller error caught before signing. The floor refuses the same shapes; refusing here
/// gives the clinician the reason without a round trip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReattributionShapeError {
    NoEvents,
    NoReason,
    SameChart,
    NeedsOutOfRange(u8),
}

impl std::fmt::Display for ReattributionShapeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoEvents => write!(f, "a reattribution must name at least one event"),
            Self::NoReason => write!(f, "a reattribution needs a reason"),
            Self::SameChart => write!(f, "the destination is the chart the events are on"),
            Self::NeedsOutOfRange(n) => write!(f, "needs must be 0 or 1, not {n}"),
        }
    }
}

impl std::error::Error for ReattributionShapeError {}

/// Build the payload. Keys are frozen: `from`, `to`, `events`, `reason`, `basis`, `needs`.
pub fn reattribution_assertion_body(
    a: &ReattributionAssertion,
) -> Result<Value, ReattributionShapeError> {
    if a.events.is_empty() {
        return Err(ReattributionShapeError::NoEvents);
    }
    if a.reason.trim().is_empty() {
        return Err(ReattributionShapeError::NoReason);
    }
    if a.from == a.to {
        return Err(ReattributionShapeError::SameChart);
    }
    if a.needs > 1 {
        return Err(ReattributionShapeError::NeedsOutOfRange(a.needs));
    }
    Ok(json!({
        "from": a.from,
        "to": a.to,
        "events": a.events,
        "reason": a.reason,
        "basis": a.basis.wire(),
        "needs": a.needs,
    }))
}

/// The plaintext legibility twin: both charts, how many events, the basis and the reason.
pub fn render_reattribution_twin(a: &ReattributionAssertion) -> String {
    let n = a.events.len();
    format!(
        "reattributed: {n} event{} moved from chart {} to chart {} ({}): {}",
        if n == 1 { "" } else { "s" },
        a.from,
        a.to,
        a.basis.wire(),
        a.reason
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(n: usize) -> Vec<String> {
        (0..n)
            .map(|i| format!("0190000{i}-0000-7000-8000-000000000000"))
            .collect()
    }

    fn sample(events: &[String]) -> ReattributionAssertion<'_> {
        ReattributionAssertion {
            from: "chart-a",
            to: "chart-b",
            events,
            reason: "signed into the wrong chart",
            basis: Basis::Misfiled,
            needs: 0,
        }
    }

    #[test]
    fn the_body_has_exactly_the_frozen_keys() {
        let e = ids(2);
        let v = reattribution_assertion_body(&sample(&e)).unwrap();
        let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(|k| k.as_str()).collect();
        keys.sort();
        assert_eq!(keys, ["basis", "events", "from", "needs", "reason", "to"]);
        assert_eq!(v["basis"], "misfiled");
        assert_eq!(v["needs"], 0);
        assert_eq!(v["events"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn an_empty_set_an_empty_reason_one_chart_and_needs_above_one_are_refused() {
        let none: Vec<String> = vec![];
        assert_eq!(
            reattribution_assertion_body(&sample(&none)),
            Err(ReattributionShapeError::NoEvents)
        );
        let e = ids(1);
        let blank = ReattributionAssertion {
            reason: "  ",
            ..sample(&e)
        };
        assert_eq!(
            reattribution_assertion_body(&blank),
            Err(ReattributionShapeError::NoReason)
        );
        let same = ReattributionAssertion {
            to: "chart-a",
            ..sample(&e)
        };
        assert_eq!(
            reattribution_assertion_body(&same),
            Err(ReattributionShapeError::SameChart)
        );
        // ADR-0119: at most one countersignature, so `needs` 2 is refused like 3.
        for needs in [2, 3] {
            let over = ReattributionAssertion {
                needs,
                ..sample(&e)
            };
            assert_eq!(
                reattribution_assertion_body(&over),
                Err(ReattributionShapeError::NeedsOutOfRange(needs))
            );
        }
        for needs in 0..=1 {
            assert!(reattribution_assertion_body(&ReattributionAssertion {
                needs,
                ..sample(&e)
            })
            .is_ok());
        }
    }

    #[test]
    fn every_basis_reads_back_and_an_unknown_word_is_none() {
        for b in Basis::ALL {
            assert_eq!(Basis::from_wire(b.wire()), Some(b));
        }
        assert_eq!(Basis::from_wire("mistake"), None);
    }

    #[test]
    fn the_twin_names_both_charts_the_count_and_the_reason() {
        let one = ids(1);
        let t = render_reattribution_twin(&sample(&one));
        assert!(t.contains("chart-a") && t.contains("chart-b"), "{t}");
        assert!(t.contains("1 event moved"), "{t}");
        assert!(t.contains("signed into the wrong chart"), "{t}");
        let three = ids(3);
        assert!(render_reattribution_twin(&sample(&three)).contains("3 events moved"));
    }
}
