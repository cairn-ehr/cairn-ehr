//! The group's read without a database: each verdict in its order, and what the fingerprint
//! (`shown`) does and does not notice (reattribution slice 5c-3).
use super::*;
use crate::countersign_tray::detail::note_drawing;
use crate::countersign_tray::outcome::ONE_NOT_WAITING;
use crate::countersign_tray::view::{CHANGED, DOSE_DESTINATION, DOSE_SOURCE};
use crate::notes::compound::tests::{note, signed};
use cairn_node::note::read::PatientNoteList;
use cairn_node::note::unshown::UnshownNotes;
use chrono::{NaiveDate, Utc};

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn pending_move(n: u128, events: &[Uuid]) -> PendingMove {
    PendingMove {
        move_id: id(n),
        from: id(1000),
        to: id(2000),
        mover_key: "k".into(),
        basis: "misfiled".into(),
        reason: "wrong folder".into(),
        events: events.to_vec(),
        dose_received_by: None,
        recorded_at: "2027-01-02 14:02:05+00".into(),
        tier3: false,
    }
}

fn part(text: &str) -> DrawnPart {
    DrawnPart {
        when: "today 14:02".into(),
        byline: "signed by Dr A".into(),
        text: text.into(),
        earlier: vec![],
    }
}

fn entry() -> EntryDrawn {
    EntryDrawn {
        m: pending_move(1, &[id(10)]),
        kind: StatementKind::Note,
        parts: vec![part("chest pain")],
        named: vec![],
        verdict: Ok(()),
        in_effect: false,
    }
}

/// The first that holds wins: in effect, then a shared entry, then the drawing's own answer.
#[test]
fn the_verdict_is_the_first_that_holds() {
    let own = Err(CHANGED);
    assert_eq!(first_verdict(true, true, own), Err(IN_EFFECT));
    assert_eq!(first_verdict(false, true, own), Err(SAME_ENTRY));
    assert_eq!(first_verdict(false, false, own), own);
    assert_eq!(first_verdict(false, false, Ok(())), Ok(()));
}

/// The same read twice is the same fingerprint; a part's words, a named line, the dose words and
/// the verdict's sentence each change it.
#[test]
fn shown_notices_every_word_of_the_entry() {
    let base = shown(&entry());
    assert_eq!(base, shown(&entry()));
    let changed = [
        EntryDrawn {
            parts: vec![part("chest pain, worse")],
            ..entry()
        },
        EntryDrawn {
            named: vec!["a signature, Dr A".into()],
            ..entry()
        },
        EntryDrawn {
            verdict: Err(CHANGED),
            ..entry()
        },
        EntryDrawn {
            m: PendingMove {
                dose_received_by: Some("destination".into()),
                ..entry().m
            },
            ..entry()
        },
    ];
    for other in &changed {
        assert_ne!(base, shown(other));
    }
    let dose = |d: &str| {
        shown(&EntryDrawn {
            m: PendingMove {
                dose_received_by: Some(d.into()),
                ..entry().m
            },
            ..entry()
        })
    };
    assert_ne!(dose("destination"), dose("source"));
    assert!(dose("destination").contains(&DOSE_DESTINATION[..40]));
    assert!(dose("source").contains(&DOSE_SOURCE[..40]));
}

/// Review Focus 1: a note drawn "today 17:00" reads with its date the next day, so a page held
/// across midnight sends a fingerprint that no longer matches.
#[test]
fn shown_differs_when_the_day_does() {
    let mut note = note(10, 7, None, 0, signed("Dr A"));
    note.text = "chest pain".into();
    let that_day = note.t_effective.date_naive();
    let next_day = that_day.succ_opt().expect("a next day");
    let list = PatientNoteList {
        notes: vec![note],
        withheld_on_linked: 0,
        drafts: vec![],
        discards: vec![],
        discards_withheld_on_linked: 0,
        unshown: UnshownNotes {
            unknown_format: 0,
            unreadable: 0,
        },
    };
    let drawn = |today: NaiveDate| {
        shown(&EntryDrawn {
            parts: note_drawing(&list, &[id(10)], &Utc, today).parts,
            ..entry()
        })
    };
    assert_eq!(drawn(that_day), drawn(that_day));
    assert_ne!(drawn(that_day), drawn(next_day));
}

/// Fewer still wait than were asked for: said. An id asked twice is one move.
#[test]
fn fewer_moves_than_asked_are_said() {
    let asked = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
    assert_eq!(gone_words(&asked(&["a", "b"]), 1), Some(ONE_NOT_WAITING));
    assert_eq!(gone_words(&asked(&["a", "b"]), 2), None);
    assert_eq!(gone_words(&asked(&["a", "a"]), 1), None);
}

/// An entry the page is sent: the lead only over named lines, the sentence only when blocked.
#[test]
fn an_entry_view_says_what_the_entry_holds() {
    let v = entry_view(&entry());
    assert_eq!(v.move_id, id(1).to_string());
    assert_eq!((v.named_lead, v.blocked), (None, None));
    assert!(v.can_countersign);
    assert_eq!(v.shown, shown(&entry()));
    let v = entry_view(&EntryDrawn {
        named: vec!["the entry itself, Dr A".into()],
        verdict: Err(SAME_ENTRY),
        ..entry()
    });
    assert_eq!(v.named_lead, Some(NAMED_LEAD));
    assert_eq!(v.blocked.as_deref(), Some(SAME_ENTRY));
    assert!(!v.can_countersign);
}
