//! The ONE definition of what a registration attests to.
//!
//! This constructor is the whole reason the crate exists. If the surface that displays
//! candidates and the act that attests to them each built their own answer to "what was
//! shown?", a registration could swear to candidates the clerk never saw — destroying
//! exactly the forensic record the funnel is for. So the attestation is derived FROM the
//! displayed list and cannot be constructed independently of one.
use crate::candidate::CandidateList;
use crate::query::SearchQuery;
use serde::Serialize;
use uuid::Uuid;

/// What a standard registration swears was on the screen.
///
/// The only way to get one is [`SearchAttestation::from_displayed`]:
///
/// ```
/// use cairn_patient_search::{CandidateList, SearchAttestation, SearchQuery};
/// let list = CandidateList { people: vec![], partial: None };
/// let a = SearchAttestation::from_displayed(&SearchQuery::new("smith", None, &[]), &list);
/// assert!(a.displayed().is_empty());
/// ```
///
/// A struct literal naming candidates of its own choosing is refused at compile time:
///
/// ```compile_fail,E0451
/// use cairn_patient_search::{SearchAttestation, SearchQuery};
/// let _forged = SearchAttestation {
///     query: SearchQuery::new("smith", None, &[]),
///     displayed: vec![uuid::Uuid::nil()],
///     incomplete: false,
/// };
/// ```
///
/// And so is reading one from bytes, which would be the same forgery by another road:
///
/// ```compile_fail,E0277
/// use cairn_patient_search::SearchAttestation;
/// let _forged: SearchAttestation = serde_json::from_str("{}").unwrap();
/// ```
///
/// The fields are private and there is no `Deserialize` (#355), so every attestation in the
/// process is the derivation of some `CandidateList`: the list a caller holds and the one it
/// attests cannot disagree. What the type cannot prove is that the list it was handed is the
/// one the screen drew — `CandidateList`'s own fields are public — so the round-trip test in
/// `cairn-node/tests/patient_register.rs` still pins the one real call path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchAttestation {
    query: SearchQuery,
    /// The chart ids that were on the screen, in display order (every member of every person
    /// row — `CandidateList::displayed_charts`, ADR-0076 D6).
    displayed: Vec<Uuid>,
    /// Carried straight through from the list — never re-decided here. It means the SEARCH was
    /// partial (see `CandidateList::partial`), never that fewer rows were shown than matched
    /// (ADR-0075 decision 3).
    incomplete: bool,
}

impl SearchAttestation {
    /// Derive the attestation from the query and the list that was actually displayed.
    pub fn from_displayed(query: &SearchQuery, list: &CandidateList) -> Self {
        Self {
            query: query.clone(),
            displayed: list.displayed_charts(),
            incomplete: list.is_partial(),
        }
    }

    /// The search the clerk ran.
    pub fn query(&self) -> &SearchQuery {
        &self.query
    }

    /// The chart ids that were on the screen, in display order.
    pub fn displayed(&self) -> &[Uuid] {
        &self.displayed
    }

    /// Whether the node knew the search was partial.
    pub fn incomplete(&self) -> bool {
        self.incomplete
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::candidate::{Candidate, CandidateList, TrustState};
    use crate::person::PersonRow;
    use uuid::Uuid;

    fn candidate(n: u128) -> Candidate {
        Candidate {
            kind: crate::PatientKind::Real,
            patient_id: Uuid::from_u128(n),
            display_name: format!("Patient {n}"),
            age: None,
            trust: TrustState::Confirmed,
            last_activity: None,
            locale: None,
            photo_ref: None,
        }
    }

    #[test]
    fn the_attestation_names_exactly_what_the_list_held_in_order() {
        let list = CandidateList {
            people: PersonRow::each_alone(vec![candidate(1), candidate(2)]),
            partial: None,
        };
        let q = SearchQuery::new("smith", None, &[]);
        let a = SearchAttestation::from_displayed(&q, &list);
        assert_eq!(a.displayed, vec![Uuid::from_u128(1), Uuid::from_u128(2)]);
        assert!(!a.incomplete);
    }

    #[test]
    fn a_linked_row_signs_every_member_in_row_order() {
        let list = CandidateList {
            people: vec![
                PersonRow::new(vec![candidate(5), candidate(2)]).unwrap(),
                PersonRow::alone(candidate(9)),
            ],
            partial: None,
        };
        let a = SearchAttestation::from_displayed(&SearchQuery::new("smith", None, &[]), &list);
        assert_eq!(
            a.displayed,
            vec![Uuid::from_u128(5), Uuid::from_u128(2), Uuid::from_u128(9)]
        );
    }

    #[test]
    fn incompleteness_propagates_from_the_list_it_was_built_from() {
        // The whole reason this constructor exists: the surface that DISPLAYS and the act
        // that ATTESTS must not be able to disagree. A registration must never swear to a
        // complete search over a list the node knew was partial.
        let list = CandidateList {
            people: PersonRow::each_alone(vec![candidate(7)]),
            partial: Some("one chart unreadable".into()),
        };
        let q = SearchQuery::new("smith", None, &[]);
        assert!(SearchAttestation::from_displayed(&q, &list).incomplete);
    }

    #[test]
    fn an_empty_list_attests_to_an_empty_search_not_to_no_search() {
        let list = CandidateList {
            people: vec![],
            partial: None,
        };
        let q = SearchQuery::new("nobody", None, &[]);
        let a = SearchAttestation::from_displayed(&q, &list);
        assert!(a.displayed.is_empty());
        assert_eq!(a.query.name_tokens, vec!["nobody"]);
    }
}
