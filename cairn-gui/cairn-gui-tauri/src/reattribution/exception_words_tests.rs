//! Tests for `exception_words` (slice 5c-1): the record status's sentence of every exception mark,
//! verbatim, for a note and for an allergy line; both forms of the countersign clause; the
//! uncounted tail; a key this node cannot name. And, over every kind of BOTH mark types, what no
//! sentence may hold: the mover's reason, or the words the panel replaced.
use super::tests::{bne, mark, nov3, uncounted};
use super::*;
use crate::reattribution::marks_view::{mark_words, tests as marks};
use cairn_node::reattribution_marks::MarkKind;

const EVERY_KIND: [ExceptionKind; 5] = [
    ExceptionKind::Declined,
    ExceptionKind::Returned,
    ExceptionKind::TakenBack,
    ExceptionKind::ArrivedUncounted,
    ExceptionKind::LeftUncounted,
];

fn said(m: &ExceptionMark) -> String {
    exception_words(m, &bne(), nov3())
}

fn of_an_allergy(m: ExceptionMark) -> ExceptionMark {
    ExceptionMark {
        event_types: vec!["clinical.allergy.asserted".into()],
        ..m
    }
}

/// `{kind}` stands for the statement's words, `{of kind}` for them inside a sentence.
fn assert_said(kind: ExceptionKind, expected: &str) {
    for (m, words, inside) in [
        (mark(kind, 90, &[1]), "A note", "a note"),
        (
            of_an_allergy(mark(kind, 90, &[1])),
            "An allergy line",
            "an allergy line",
        ),
    ] {
        let expected = expected
            .replace("{kind}", words)
            .replace("{of kind}", inside);
        assert_eq!(said(&m), expected);
    }
}

#[test]
fn declined() {
    assert_said(
        ExceptionKind::Declined,
        "{kind} was not moved to another patient's chart: the move was declined by Dr Eve \
         (recorded here 04:10). Filed by Dr Bea, recorded here 03:40.",
    );
}

#[test]
fn returned() {
    assert_said(
        ExceptionKind::Returned,
        "{kind} was not moved to another patient's chart: the move was countersigned by Dr Cid \
         (recorded here 03:50) and withdrawn by Dr Eve (recorded here 04:10). A withdrawal \
         overrides a countersignature. It may have been readable on the other chart in between. \
         Filed by Dr Bea, recorded here 03:40.",
    );
    assert_eq!(
        said(&uncounted(mark(ExceptionKind::Returned, 90, &[1]))),
        "A note was not moved to another patient's chart: the move was countersigned with a key \
         of the mover's own (recorded here 03:50), which does not count, and withdrawn by Dr Eve \
         (recorded here 04:10). A withdrawal overrides a countersignature. It may have been \
         readable on the other chart in between. Filed by Dr Bea, recorded here 03:40."
    );
}

#[test]
fn taken_back() {
    assert_said(
        ExceptionKind::TakenBack,
        "A move of {of kind} to this chart was withdrawn: it was countersigned by Dr Cid \
         (recorded here 03:50) and withdrawn by Dr Eve (recorded here 04:10). A withdrawal \
         overrides a countersignature. It may have been readable here in between.",
    );
    assert_eq!(
        said(&uncounted(mark(ExceptionKind::TakenBack, 90, &[]))),
        "A move of a note to this chart was withdrawn: it was countersigned with a key of the \
         mover's own (recorded here 03:50), which does not count, and withdrawn by Dr Eve \
         (recorded here 04:10). A withdrawal overrides a countersignature. It may have been \
         readable here in between."
    );
}

#[test]
fn arrived_uncounted() {
    let plain = "{kind} was moved here from another patient's chart by Dr Bea, recorded here \
                 03:40. This node holds no second signature that counts for this move, so it may \
                 be returned to the other chart.";
    assert_said(ExceptionKind::ArrivedUncounted, plain);
    assert_eq!(
        said(&uncounted(mark(ExceptionKind::ArrivedUncounted, 90, &[1]))),
        plain.replace("{kind}", "A note")
            + " It was countersigned with a key of the mover's own (recorded here 03:50), which \
               does not count."
    );
}

#[test]
fn left_uncounted() {
    let plain = "{kind} was moved to another patient's chart by Dr Bea, recorded here 03:40. \
                 This node holds no second signature that counts for this move, so it may be \
                 returned to this chart.";
    assert_said(ExceptionKind::LeftUncounted, plain);
    assert_eq!(
        said(&uncounted(mark(ExceptionKind::LeftUncounted, 90, &[]))),
        plain.replace("{kind}", "A note")
            + " It was countersigned with a key of the mover's own (recorded here 03:50), which \
               does not count."
    );
}

/// The mover, the countersigner and the withdrawer, each a key this node cannot name.
#[test]
fn a_key_this_node_cannot_name_reads_as_not_enrolled() {
    let mut m = mark(ExceptionKind::Returned, 90, &[1]);
    m.mover_name = None;
    m.countersign.as_mut().unwrap().name = None;
    m.withdrawn.as_mut().unwrap().name = None;
    assert_eq!(
        said(&m),
        "A note was not moved to another patient's chart: the move was countersigned by someone \
         not enrolled at this node (recorded here 03:50) and withdrawn by someone not enrolled at \
         this node (recorded here 04:10). A withdrawal overrides a countersignature. It may have \
         been readable on the other chart in between. Filed by someone not enrolled at this node, \
         recorded here 03:40."
    );
}

/// Every kind of both types: no sentence holds the mover's reason (a peer's text), nor "filed
/// WHEN" or a "since" (#1311 ruling 1: the node vouches only for when it recorded an event).
#[test]
fn no_sentence_holds_the_reason_or_a_time_nobody_can_vouch_for() {
    const TOKEN: &str = "QZXV-reason-token";
    let mut all: Vec<String> = vec![];
    for kind in EVERY_KIND {
        let m = ExceptionMark {
            reason: TOKEN.into(),
            ..mark(kind, 90, &[1])
        };
        all.push(said(&m));
        all.push(said(&uncounted(m)));
    }
    for kind in [
        MarkKind::Arrived,
        MarkKind::Left,
        MarkKind::WaitingHere,
        MarkKind::WaitingToArrive,
    ] {
        let mut m = marks::mark(kind, 90, &[1]);
        m.reason = TOKEN.into();
        all.push(mark_words(&m, &bne(), nov3()));
        let m = marks::countersigned_by(m, Some("Dr Cid"));
        all.push(mark_words(&m, &bne(), nov3()));
    }
    assert_eq!(all.len(), 18);
    for words in all {
        assert!(words.contains("recorded here"), "{words}");
        for never in [
            TOKEN,
            ", filed ",
            "On this chart since",
            "Gone from this chart",
        ] {
            assert!(!words.contains(never), "{never:?} in {words}");
        }
    }
}
