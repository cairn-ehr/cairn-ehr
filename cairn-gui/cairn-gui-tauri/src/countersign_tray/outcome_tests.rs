//! Every sentence a press of the tray can answer with, in each state it is said in, for a set of
//! one (today's words) and of three. No database: `act_set_db_tests.rs` walks the presses.
use super::*;
use crate::funnel::view::{Recorded, Retry};

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn named(kind: StatementKind, when: &str) -> Named {
    Named {
        kind,
        when: when.into(),
    }
}

/// A note, an allergy line and a medication line, as a group of three.
fn three() -> Vec<Named> {
    vec![
        named(StatementKind::Note, "14:12"),
        named(StatementKind::AllergyLine, "14:12"),
        named(StatementKind::MedicationLine, "14:15"),
    ]
}

/// A commit that got no ordinary answer, as `cairn-node` marks it (#814).
fn lost() -> anyhow::Error {
    cairn_node::db_diagnosis::commit_outcome_unknown(id(9), anyhow::anyhow!("connection closed"))
}

#[test]
fn the_fixed_words() {
    assert_eq!(
        NOT_AS_SHOWN,
        "This is not what was shown when the group was opened. It has been read again."
    );
    assert_eq!(
        IN_EFFECT_ALONE,
        "This move is already in effect here, so it is declined on its own. The group has been \
         read again."
    );
    assert_eq!(
        ONE_NOT_WAITING,
        "One of these moves no longer waits for a second signature. The group has been read again."
    );
    assert_eq!(CHECK_LEAD, "Check these medicines on the \"To\" chart:");
    assert_eq!(
        UNCHECKED_LEAD,
        "Not checked against the allergies on the \"To\" chart:"
    );
    assert_eq!(
        COULD_NOT_TO,
        "What arrived could not be checked against the allergies and medicines on the \"To\" \
         chart. Look at both there."
    );
}

#[test]
fn an_entry_is_named_by_kind_and_time() {
    let [note, allergy, medication] = &three()[..] else {
        panic!("three")
    };
    assert_eq!(note.lead(), "A note, recorded here 14:12: ");
    assert_eq!(allergy.lead(), "An allergy line, recorded here 14:12: ");
    assert_eq!(
        medication.lead(),
        "A medication line, recorded here 14:15: "
    );
    assert_eq!(note.mid_lead(), "a note, recorded here 14:12: ");
    assert_eq!(allergy.mid_lead(), "an allergy line, recorded here 14:12: ");
    assert_eq!(
        medication.mid_lead(),
        "a medication line, recorded here 14:15: "
    );
}

/// Before the key: the reason alone for one; the entry, then the reason, for more.
#[test]
fn a_refusal_before_the_key_names_the_entry_of_a_set() {
    let note = named(StatementKind::Note, "14:12");
    for reason in [NOT_AS_SHOWN, IN_EFFECT_ALONE, "some verdict."] {
        let alone = before_the_key(reason, &note, 1);
        assert_eq!(alone.text, reason);
        let of_three = before_the_key(reason, &note, 3);
        assert_eq!(
            of_three.text,
            format!("A note, recorded here 14:12: {reason}")
        );
        for refusal in [alone, of_three] {
            assert_eq!(refusal.retry, Retry::AfterReread(Recorded::No));
        }
    }
    assert_eq!(one_not_waiting(1).text, super::super::view::NOT_WAITING);
    let of_three = one_not_waiting(3);
    assert_eq!(of_three.text, ONE_NOT_WAITING);
    assert_eq!(of_three.retry, Retry::AfterReread(Recorded::No));
}

#[test]
fn a_floor_refusal_names_where_it_was_raised() {
    let floor = || anyhow::anyhow!("the floor's sentence");
    for (kind, lead) in [
        (
            FollowUp::Countersign,
            "Nothing was countersigned. The node refused an allergy line, recorded here 14:12: ",
        ),
        (
            FollowUp::Withdraw,
            "Nothing was declined. The node refused an allergy line, recorded here 14:12: ",
        ),
    ] {
        let refused = set_failed(kind, &three(), FollowUpSetFailure::Refused(1, floor()));
        assert_eq!(
            refused.unwrap_err().text,
            format!("{lead}the floor's sentence")
        );
        let alone = [named(StatementKind::Note, "14:12")];
        let refused = set_failed(kind, &alone, FollowUpSetFailure::Refused(0, floor()));
        assert_eq!(refused.unwrap_err().text, "the floor's sentence");
    }
}

#[test]
fn a_fault_names_no_entry() {
    let fault = || FollowUpSetFailure::Failed(anyhow::anyhow!("deadlock detected"));
    for (kind, lead) in [
        (FollowUp::Countersign, "Nothing was countersigned. "),
        (FollowUp::Withdraw, "Nothing was declined. "),
    ] {
        let of_three = set_failed(kind, &three(), fault()).unwrap_err();
        assert_eq!(of_three.text, format!("{lead}deadlock detected"));
        let alone = set_failed(kind, &three()[..1], fault()).unwrap_err();
        assert_eq!(alone.text, "deadlock detected");
    }
}

#[test]
fn a_lost_commit_is_not_known() {
    let traced = vec![format!("event {}: connection closed", id(9))];
    let not_known =
        |kind, of: &[Named]| set_failed(kind, of, FollowUpSetFailure::Failed(lost())).unwrap();
    for (kind, one, many) in [
        (
            FollowUp::Countersign,
            super::super::view::NOT_KNOWN_CS,
            "Whether these were countersigned is NOT known: the node did not answer. The list has \
             been read again.",
        ),
        (
            FollowUp::Withdraw,
            super::super::view::NOT_KNOWN_DECLINE,
            "Whether these were declined is NOT known: the node did not answer. The list has been \
             read again.",
        ),
    ] {
        // A countersignature may have moved something, and no check was run: said last. A
        // decline moves nothing on To that a check would look at.
        let mut reasons = traced.clone();
        if kind == FollowUp::Countersign {
            reasons.push(
                "If anything moved, it was NOT checked against the allergies and medicines on \
                 the \"To\" chart: look at both there."
                    .into(),
            );
        }
        let report = not_known(kind, &three());
        assert_eq!((report.text.as_str(), &report.reasons), (many, &reasons));
        assert!(report.check.is_none());
        let report = not_known(kind, &three()[..1]);
        assert_eq!((report.text.as_str(), &report.reasons), (one, &reasons));
    }
}

/// Three read on `to` (chart 2), from chart 1.
fn read(now: [anyhow::Result<Option<Uuid>>; 3]) -> ActReport {
    countersigned(id(1), id(2), three().into_iter().zip(now).collect())
}

#[test]
fn a_recorded_countersign_of_three() {
    let all = read([Ok(Some(id(2))), Ok(Some(id(2))), Ok(Some(id(2)))]);
    assert_eq!(
        all.text,
        "Countersigned 3 entries. They now read on the \"To\" chart."
    );
    assert!(all.reasons.is_empty());
    assert_eq!(
        (all.check_lead, all.unchecked_lead),
        (CHECK_LEAD, UNCHECKED_LEAD)
    );

    let some = read([Ok(Some(id(1))), Ok(Some(id(2))), Ok(Some(id(7)))]);
    assert_eq!(
        some.text,
        "Countersigned 3 entries. Not all of them read on the \"To\" chart on this node:"
    );
    assert_eq!(
        some.reasons,
        [
            "A note, recorded here 14:12: It still reads on the \"From\" chart.",
            "A medication line, recorded here 14:15: It now reads on another chart.",
        ]
    );
    let gone = read([Ok(Some(id(2))), Ok(None), Ok(Some(id(2)))]);
    assert_eq!(
        gone.reasons,
        ["An allergy line, recorded here 14:12: This node does not hold it now."]
    );

    // One entry not re-read: every entry not KNOWN to read on To has its line, in the order sent.
    let header = "Countersigned 3 entries. Not all of them are known to read on the \"To\" chart \
                  on this node:";
    let unread = || Err(anyhow::anyhow!("connection reset").context("reading where it reads"));
    let mixed = read([Ok(Some(id(2))), Ok(Some(id(1))), unread()]);
    assert_eq!(mixed.text, header);
    assert_eq!(
        mixed.reasons,
        [
            "An allergy line, recorded here 14:12: It still reads on the \"From\" chart.",
            "A medication line, recorded here 14:15: where it reads now could not be read: \
             reading where it reads: connection reset",
        ]
    );
    let none_read = read([unread(), unread(), unread()]);
    assert_eq!(none_read.text, header);
    assert_eq!(
        none_read.reasons,
        three()
            .iter()
            .map(|entry| format!(
                "{}where it reads now could not be read: reading where it reads: connection reset",
                entry.lead()
            ))
            .collect::<Vec<_>>()
    );
}

#[test]
fn a_recorded_countersign_of_one_says_todays_words() {
    let after = |now| {
        countersigned(
            id(1),
            id(2),
            vec![(named(StatementKind::Note, "14:12"), now)],
        )
    };
    let moved = after(Ok(Some(id(2))));
    assert_eq!(
        moved.text,
        "Countersigned. It now reads on the \"To\" chart."
    );
    assert!(moved.reasons.is_empty());
    for (now, reason) in [
        (Ok(Some(id(1))), "It still reads on the \"From\" chart."),
        (Ok(Some(id(7))), "It now reads on another chart."),
        (Ok(None), "This node does not hold it now."),
    ] {
        let report = after(now);
        assert_eq!(
            report.text,
            "Countersigned, but it has not moved on this node:"
        );
        assert_eq!(report.reasons, [reason]);
    }
    let unread = after(Err(anyhow::anyhow!("connection reset")));
    assert_eq!(
        unread.text,
        "Countersigned. Where it reads now could not be read:"
    );
    assert_eq!(unread.reasons, ["connection reset"]);
}

#[test]
fn a_recorded_decline() {
    assert_eq!(declined(1).text, "Declined. The move was withdrawn.");
    assert_eq!(
        declined(3).text,
        "Declined 3 entries. The moves were withdrawn."
    );
    assert!(declined(3).reasons.is_empty() && declined(3).check.is_none());
    assert_eq!(decline_outcome(Ok(id(9))).unwrap(), declined(1));
}

/// The single decline's failures: as a set of one's.
#[test]
fn a_single_decline_that_failed() {
    let report = decline_outcome(Err(lost())).unwrap();
    assert_eq!(report.text, super::super::view::NOT_KNOWN_DECLINE);
    assert_eq!(
        report.reasons,
        [format!("event {}: connection closed", id(9))]
    );
    let floor = anyhow::anyhow!("reattribution withdraw: the floor's sentence");
    let refusal = decline_outcome(Err(floor)).unwrap_err();
    assert_eq!(refusal.text, "reattribution withdraw: the floor's sentence");
    assert_ne!(refusal.retry, Retry::AfterReread(Recorded::Unknown));
}
