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
//! two-person rule). A move of a medication line may also carry `dose_received_by` (below).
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

/// Who received a dose the moved medication line records as given (#1219, slice 4b). A given
/// dose is a fact about the patient who received it: the floor (db/096) lets a line holding a
/// standing given dose move only when the mover states that the patient on the DESTINATION
/// chart received it. An additive, optional payload key: absent, the body is exactly what it was
/// before slice 4b.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoseReceivedBy {
    Destination,
    Source,
    Unknown,
}

impl DoseReceivedBy {
    /// Every answer, in wire order (the floor's word list agrees with it).
    pub const ALL: [DoseReceivedBy; 3] = [
        DoseReceivedBy::Destination,
        DoseReceivedBy::Source,
        DoseReceivedBy::Unknown,
    ];

    /// The frozen wire spelling.
    pub fn wire(&self) -> &'static str {
        match self {
            DoseReceivedBy::Destination => "destination",
            DoseReceivedBy::Source => "source",
            DoseReceivedBy::Unknown => "unknown",
        }
    }

    /// Read a wire word back; `None` for a word this build does not know.
    pub fn from_wire(word: &str) -> Option<Self> {
        DoseReceivedBy::ALL.into_iter().find(|d| d.wire() == word)
    }

    /// The twin's words for it.
    fn twin_words(&self) -> &'static str {
        match self {
            DoseReceivedBy::Destination => "the patient on the destination chart",
            DoseReceivedBy::Source => "the patient on the source chart",
            DoseReceivedBy::Unknown => "not known",
        }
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
    /// Who received a dose the moved line records as given; `None` leaves the key out.
    pub dose_received_by: Option<DoseReceivedBy>,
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

/// Build the payload. Keys are frozen: `from`, `to`, `events`, `reason`, `basis`, `needs`, and
/// `dose_received_by` only when stated.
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
    let mut body = json!({
        "from": a.from,
        "to": a.to,
        "events": a.events,
        "reason": a.reason,
        "basis": a.basis.wire(),
        "needs": a.needs,
    });
    if let Some(d) = a.dose_received_by {
        body["dose_received_by"] = d.wire().into();
    }
    Ok(body)
}

/// The plaintext legibility twin: both charts, how many events, the basis and the reason, and
/// who received a given dose when the move states it.
pub fn render_reattribution_twin(a: &ReattributionAssertion) -> String {
    let n = a.events.len();
    let dose = a
        .dose_received_by
        .map(|d| {
            format!(
                "; who received the dose recorded as given: {}",
                d.twin_words()
            )
        })
        .unwrap_or_default();
    format!(
        "reattributed: {n} event{} moved from chart {} to chart {} ({}): {}{dose}",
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
            dose_received_by: None,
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
    fn every_dose_word_reads_back_and_an_unknown_word_is_none() {
        let words: Vec<&str> = DoseReceivedBy::ALL.iter().map(|d| d.wire()).collect();
        assert_eq!(words, ["destination", "source", "unknown"]);
        for d in DoseReceivedBy::ALL {
            assert_eq!(DoseReceivedBy::from_wire(d.wire()), Some(d));
        }
        assert_eq!(DoseReceivedBy::from_wire("maybe"), None);
    }

    #[test]
    fn the_dose_key_is_carried_only_when_stated() {
        let e = ids(1);
        for d in DoseReceivedBy::ALL {
            let a = ReattributionAssertion {
                dose_received_by: Some(d),
                ..sample(&e)
            };
            let v = reattribution_assertion_body(&a).unwrap();
            assert_eq!(v.as_object().unwrap().len(), 7, "{v}");
            assert_eq!(v["dose_received_by"], d.wire());
        }
        let v = reattribution_assertion_body(&sample(&e)).unwrap();
        assert!(v.get("dose_received_by").is_none(), "{v}");
    }

    #[test]
    fn the_twin_says_who_received_the_dose_only_when_stated() {
        let e = ids(1);
        let said = |d| {
            render_reattribution_twin(&ReattributionAssertion {
                dose_received_by: Some(d),
                ..sample(&e)
            })
        };
        let lead = "; who received the dose recorded as given: ";
        for (d, words) in [
            (
                DoseReceivedBy::Destination,
                "the patient on the destination chart",
            ),
            (DoseReceivedBy::Source, "the patient on the source chart"),
            (DoseReceivedBy::Unknown, "not known"),
        ] {
            let t = said(d);
            assert!(t.ends_with(&format!("{lead}{words}")), "{t}");
        }
        assert!(!render_reattribution_twin(&sample(&e)).contains("who received"));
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
