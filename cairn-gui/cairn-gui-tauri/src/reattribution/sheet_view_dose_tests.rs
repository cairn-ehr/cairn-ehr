//! What the move sheet says of a dose given, on made-up reads.
use super::*;

/// *Given* on a stat order signs a stop with the dose. One press: the person who pressed it did
/// not stop the medicine, and the sheet does not say they did, of them or of anybody else.
#[test]
fn a_dose_given_is_not_also_a_stop() {
    let order = || by_nurse("medication", 1, true);
    let stop = held("medication-cessation", 32, false);
    let dose = Held {
        completes: Some(stop.id),
        ..held("medication-given", 32, false)
    };
    let struck = held("medication-given-retraction", 34, false);
    let r = read(
        vec![
            statement(vec![order(), stop.clone(), dose.clone()]),
            // Struck out since: the stop no longer stands, and is still not said.
            statement(vec![order(), stop.clone(), dose.clone(), struck]),
        ],
        vec![span(30, None)],
    );
    assert_eq!(
        whys(&sheet_view(&r, &Utc)),
        [
            "You recorded a dose as given. Somebody else began it.",
            "You recorded a dose as given and struck out a dose. Somebody else began it.",
        ]
    );

    // Nurse B's give on the person's own line is one line under "Also holds", not two.
    let by_b = |e: &Held| Held {
        wrote: false,
        others: vec![Some("Nurse B".into())],
        ..e.clone()
    };
    let mut st = statement(vec![held("medication", 31, true), by_b(&stop), by_b(&dose)]);
    st.doses = vec![dose.id];
    let v = sheet_view(&read(vec![st], vec![span(30, None)]), &Utc);
    assert_eq!(
        v.groups[0].entries[0].also,
        ["a dose recorded as given 09:32, Nurse B"]
    );
}

/// A dose is named by when it was GIVEN, the time the medication list shows, not by when it was
/// charted: given at 08:00 and charted at 09:50, it is "08:00" in the question and under "Also
/// holds", or the clinician could not find the dose they are asked about.
#[test]
fn a_dose_is_named_by_when_it_was_given() {
    let given = Held {
        given: Some(at(-60)),
        ..by_nurse("medication-given", 50, false)
    };
    let mut st = statement(vec![held("medication", 31, true), given]);
    st.doses = vec![st.events[1].id];
    let v = sheet_view(&read(vec![st], vec![span(30, None)]), &Utc);
    let e = &v.groups[0].entries[0];
    assert_eq!(e.also, ["a dose recorded as given 08:00, Nurse B"]);
    assert_eq!(
        e.doses.as_ref().unwrap().question,
        "Who received the dose recorded as given 08:00?"
    );
}

/// Two doses are one question, and each answer says what it does.
#[test]
fn the_dose_question() {
    let mut st = statement(vec![
        held("medication", 31, true),
        held("medication-given", 40, false),
        held("medication-given", 50, false),
    ]);
    st.doses = vec![st.events[1].id, st.events[2].id];
    let v = sheet_view(&read(vec![st], vec![span(30, None)]), &Utc);
    let d = v.groups[0].entries[0].doses.as_ref().unwrap();
    assert_eq!(
        d.question,
        "Who received the doses recorded as given 09:40, 09:50? Answer for all of them \
         together: if they were not all given to one patient, choose “not known”."
    );
    // The values are the wire's own words, in this order.
    use cairn_event::reattribution::DoseReceivedBy as By;
    let wire = [By::Destination, By::Source, By::Unknown].map(|b| b.wire());
    assert_eq!(d.answers.each_ref().map(|a| a.value), wire);
    assert_eq!(
        d.answers.each_ref().map(|a| a.stays.is_some()),
        [false, true, true]
    );
    // Each word's label, pinned as a pair: "destination" labelled "this patient" would file the
    // dose with the wrong patient, and the floor would accept it.
    assert_eq!(
        d.answers.each_ref().map(|a| (a.value, a.label)),
        [
            ("destination", "the patient on the other chart"),
            ("source", "this patient"),
            ("unknown", "not known"),
        ]
    );
}
