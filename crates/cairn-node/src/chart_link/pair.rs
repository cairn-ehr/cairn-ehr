//! The two chart ids a link/unlink judgement passes around, typed so they cannot be swapped or
//! mis-ordered (#714).
//!
//! A judgement names several charts of ONE type (`Uuid`) side by side — the two subjects, and
//! for an unlink the chart it is made from. Bare, a swap compiles and, with all three charts
//! held, signs an attested "different people" about the wrong pair. So:
//!
//! - [`CanonicalPair`] is the pair, ordered `(low, high)` with `low < high` — the order
//!   `patient_link` and `match_proposal` store it in. It is built ONLY by
//!   [`CanonicalPair::new`], so a value of this type already satisfies the invariant and no
//!   function receiving one re-checks it.
//! - [`JudgedFrom`] wraps the chart the clinician judges FROM, so a call site has to write
//!   `Some(JudgedFrom(patient))` and cannot slip a subject into that slot by position.
//!
//! Deliberately plain: a private-field struct and a one-field newtype, nothing type-level.
use uuid::Uuid;

/// `(least, greatest)` — the order `patient_link` and `match_proposal` store a pair in, so
/// a caller naming the charts either way round finds the same rows. The pure ordering helper
/// behind [`CanonicalPair::new`]; tests and SQL lookups that only need the two ids use it
/// directly.
pub fn canonical_pair(a: Uuid, b: Uuid) -> (Uuid, Uuid) {
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}

/// Two DISTINCT charts, ordered `low < high`. The fields are private: the only way to get one
/// is [`CanonicalPair::new`], which orders the pair and refuses a chart paired with itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanonicalPair {
    low: Uuid,
    high: Uuid,
}

impl CanonicalPair {
    /// The pair `a`, `b` in canonical order — whichever order they are named in. `None` when
    /// `a == b`: a chart cannot be linked to (or kept apart from) itself, and each caller words
    /// that refusal for its own surface.
    pub fn new(a: Uuid, b: Uuid) -> Option<Self> {
        if a == b {
            return None;
        }
        let (low, high) = canonical_pair(a, b);
        Some(CanonicalPair { low, high })
    }

    /// The lesser chart id — `subject_a` of the assertion body.
    pub fn low(self) -> Uuid {
        self.low
    }

    /// The greater chart id — `subject_b` of the assertion body.
    pub fn high(self) -> Uuid {
        self.high
    }
}

/// The chart the clinician is judging an unlink FROM — the one on screen, whose record the
/// outcome reports (see `unlink_charts`). Never one of the subjects by accident: the newtype
/// makes the call site name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JudgedFrom(pub Uuid);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_pair_orders_either_way_round() {
        let (lo, hi) = (Uuid::from_u128(1), Uuid::from_u128(2));
        assert_eq!(canonical_pair(hi, lo), (lo, hi));
        assert_eq!(canonical_pair(lo, hi), (lo, hi));
    }

    #[test]
    fn a_canonical_pair_is_ordered_whichever_way_it_is_named() {
        let (lo, hi) = (Uuid::from_u128(1), Uuid::from_u128(2));
        for p in [CanonicalPair::new(lo, hi), CanonicalPair::new(hi, lo)] {
            let p = p.expect("two distinct charts make a pair");
            assert_eq!((p.low(), p.high()), (lo, hi));
        }
    }

    #[test]
    fn a_chart_is_never_paired_with_itself() {
        let a = Uuid::from_u128(7);
        assert_eq!(CanonicalPair::new(a, a), None);
    }
}
