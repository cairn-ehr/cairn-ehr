//! What the move sheet offers, ticks and leaves, on made-up reads. The words of real panes are in
//! `sheet_db_tests.rs`.
use super::*;
use cairn_node::note::view::{NoteGrade, PartWriter};
use cairn_node::reattribution_sheet::{Cannot, Held};
use chrono::Duration;

#[path = "sheet_view_dose_tests.rs"]
mod dose;

/// Minutes after 09:00 on the day the sheet is read (at 12:00), UTC.
fn at(minutes: i64) -> DateTime<Utc> {
    let nine = "2026-12-31T09:00:00Z".parse::<DateTime<Utc>>().unwrap();
    nine + Duration::minutes(minutes)
}

/// An event Dr Sue wrote now: `begins` for a statement's first.
fn held(event_type: &str, minutes: i64, begins: bool) -> Held {
    Held {
        id: Uuid::now_v7(),
        event_type: format!("clinical.{event_type}.asserted"),
        at: at(minutes),
        ended: None,
        given: None,
        completes: None,
        fresh: true,
        begins,
        adds: false,
        wrote: true,
        signed: false,
        others: vec![],
    }
}

/// The same, by Nurse B alone.
fn by_nurse(event_type: &str, minutes: i64, begins: bool) -> Held {
    Held {
        wrote: false,
        others: vec![Some("Nurse B".into())],
        ..held(event_type, minutes, begins)
    }
}

fn statement(events: Vec<Held>) -> Statement {
    Statement {
        chart: Uuid::now_v7(),
        named: false,
        placed_at: events[0].at,
        threads: vec![],
        doses: vec![],
        cannot: None,
        events,
    }
}

fn note(minutes: i64) -> Statement {
    statement(vec![held("note", minutes, true)])
}

fn span(from: i64, to: Option<i64>) -> Span {
    Span {
        from: at(from),
        to: to.map(at),
    }
}

/// Dr Sue's sheet over `statements`, the chart open since `from` for each of `spans` (newest
/// first).
fn read(statements: Vec<Statement>, spans: Vec<Span>) -> SheetRead {
    SheetRead {
        person: Some("Dr Sue".into()),
        one_entry: false,
        sheet: Sheet {
            now: at(180),
            statements,
            gone: vec![],
            unread: 0,
        },
        spans: Spans {
            known: spans,
            some_untimed: false,
        },
        notes: vec![],
        allergies: AllergyPane::default(),
        medications: vec![],
        unsigned: vec![],
    }
}

/// A note's words, as the notes pane read them.
fn part(st: &Statement, event: usize, text: &str) -> NoteRow {
    NoteRow {
        event_id: st.events[event].id,
        chart: st.chart,
        text: text.into(),
        t_effective: st.events[event].at,
        effective_basis: "stated".into(),
        recording_started: st.events[event].at,
        recorded_at: st.events[event].at,
        recorded_counter: 0,
        needs_cosigning: false,
        writer_supervisors: vec![],
        grade: NoteGrade::WriterNotKnown,
        addendum_to: None,
        writer: PartWriter::NotKnown,
        signed_by: None,
        drafted_actor: None,
        signer_human_actor: None,
        vouches: vec![],
    }
}

/// Each group as "heading: head, *ticked head*".
fn drawn(v: &SheetView) -> Vec<String> {
    let entry = |e: &EntryView| match e.ticked {
        true => format!("*{}*", e.head),
        false => e.head.clone(),
    };
    let group = |g: &GroupView| {
        let entries: Vec<String> = g.entries.iter().map(entry).collect();
        let offer = if g.tick_these { " [tick these]" } else { "" };
        format!("{}{offer}: {}", g.heading, entries.join("; "))
    };
    v.groups.iter().map(group).collect()
}

fn whys(v: &SheetView) -> Vec<&str> {
    v.stays.iter().map(|s| s.why.as_str()).collect()
}

const HIDDEN: &str = ", not shown on this chart's lists";

/// The design's own day: a correct note at 09:05, the chart opened again by mistake at 09:30.
#[test]
fn only_the_latest_opening_is_ticked() {
    let spans = || vec![span(30, Some(40)), span(0, Some(10))];
    let first = format!(
        "Entered by Dr Sue when this chart was open from 09:00 [tick these]: Note 09:05{HIDDEN}"
    );
    let v = sheet_view(&read(vec![note(5), note(32)], spans()), &Utc);
    assert_eq!(
        drawn(&v),
        [
            format!("Entered by Dr Sue when this chart was open from 09:30: *Note 09:32{HIDDEN}*"),
            first.clone(),
        ]
    );
    assert!(v.notices.is_empty() && v.stays.is_empty());

    // What they LAST did here was done in no opening this window knows (at the next terminal,
    // say, at 10:40). The mistake is likelier that than the 09:32 note, so nothing is ticked: the
    // opening before it is never taken in its place.
    let v = sheet_view(&read(vec![note(5), note(32), note(100)], spans()), &Utc);
    assert_eq!(
        drawn(&v),
        [
            format!(
                "Entered by Dr Sue when this chart was open from 09:30 [tick these]: \
                 Note 09:32{HIDDEN}"
            ),
            first,
            format!("Entered by Dr Sue at other times in the last 24 hours: Note 10:40{HIDDEN}"),
        ]
    );
    assert!(v.notices.is_empty() && v.stays.is_empty());
}

/// The quarantine timer's commit of their words is not a time they worked here. A note typed at
/// 09:32 and committed at 10:40, while the chart was open again only to be read, is still ticked:
/// the 10:35 opening holds nothing they did.
#[test]
fn the_timers_commit_marks_no_opening() {
    let mut typed = note(100);
    typed.placed_at = at(32);
    typed.events[0].ended = Some(at(33));
    let spans = vec![span(95, None), span(30, Some(40))];
    let v = sheet_view(&read(vec![typed.clone()], spans.clone()), &Utc);
    assert!(v.groups[0].entries[0].ticked && !v.groups[0].tick_these);
    // Signed by their own hand at 10:40, it is: they were at work in that opening.
    typed.events[0].signed = true;
    let v = sheet_view(&read(vec![typed], spans), &Utc);
    assert!(!v.groups[0].entries[0].ticked && v.groups[0].tick_these);
}

/// The latest opening holds the mistake even when nothing of it can move from here: it was moved
/// already, it cannot move, or it is not signed. The correct note of the first visit stays
/// unticked every time.
#[test]
fn what_cannot_move_still_marks_the_opening() {
    let spans = || vec![span(30, None), span(0, Some(10))];
    let unticked = |r: SheetRead, case: &str| {
        let v = sheet_view(&r, &Utc);
        assert_eq!(v.groups.len(), 1, "{case}");
        assert!(!v.groups[0].entries[0].ticked, "{case}");
        assert!(v.groups[0].tick_these, "{case}");
        v
    };

    let mut moved_already = read(vec![note(5)], spans());
    moved_already.sheet.gone = vec![at(32)];
    unticked(moved_already, "moved already");

    let waits = Statement {
        cannot: Some(Cannot::Waiting),
        ..note(32)
    };
    let v = unticked(read(vec![note(5), waits], spans()), "waits");
    assert_eq!(whys(&v), [cannot_words(Cannot::Waiting)]);

    let mut not_signed = read(vec![note(5)], spans());
    not_signed.unsigned = vec![Unsigned {
        what: "Note not signed yet",
        at: at(33),
        text: "chest\n  pain".into(),
    }];
    let v = unticked(not_signed, "not signed");
    assert_eq!(
        (&v.stays[0].lines[0], whys(&v)),
        (&"chest pain".into(), vec![NOT_SIGNED])
    );

    // An opening holding nothing is passed over: the chart was opened again only to put it right.
    let v = sheet_view(&read(vec![note(5)], spans()), &Utc);
    assert!(v.groups[0].entries[0].ticked && !v.groups[0].tick_these);
}

/// The latest opening is the latest in which they did ANYTHING here. On that visit they may have
/// touched only what was there before, by mistake; the correct note of the visit before must not be
/// ticked for it.
#[test]
fn a_visit_that_only_changed_something_ticks_nothing_older() {
    let only_signed = |event_type, minutes, begins| Held {
        signed: true,
        ..by_nurse(event_type, minutes, begins)
    };
    let of_nurse = |event| statement(vec![by_nurse("medication", 1, true), event]);
    let mut added_to = note(5);
    added_to.events.push(Held {
        adds: true,
        ..held("note", 32, false)
    });
    // Started on the first visit, signed on this one.
    let mut signed_later = note(32);
    signed_later.placed_at = at(5);
    let cases = [
        (
            "stopped",
            vec![note(5), of_nurse(held("medication-cessation", 32, false))],
        ),
        (
            "signed a change",
            vec![
                note(5),
                of_nurse(only_signed("medication-dose-change", 32, false)),
            ],
        ),
        (
            "signed a nurse's note",
            vec![note(5), statement(vec![only_signed("note", 32, true)])],
        ),
        ("added to their own note", vec![added_to]),
        ("signed the note begun before", vec![signed_later]),
    ];
    for (case, statements) in cases {
        let v = sheet_view(
            &read(statements, vec![span(30, None), span(0, Some(10))]),
            &Utc,
        );
        assert_eq!(v.groups.len(), 1, "{case}");
        assert!(!v.groups[0].entries[0].ticked, "{case}");
        assert!(v.groups[0].tick_these, "{case}");
    }

    // Started on the first visit, typed in on this one, and committed by the timer much later.
    let mut typed_later = note(100);
    typed_later.placed_at = at(5);
    typed_later.events[0].ended = Some(at(32));
    let closed = vec![span(30, Some(40)), span(0, Some(10))];
    let v = sheet_view(&read(vec![typed_later], closed), &Utc);
    assert!(!v.groups[0].entries[0].ticked && v.groups[0].tick_these);

    // What somebody else did meanwhile is not the person's visit, nor is what came from a peer.
    for theirs in [
        by_nurse("medication-given", 32, false),
        Held {
            fresh: false,
            ..held("medication-cessation", 32, false)
        },
    ] {
        let r = read(
            vec![note(5), of_nurse(theirs)],
            vec![span(30, None), span(0, Some(10))],
        );
        assert!(sheet_view(&r, &Utc).groups[0].entries[0].ticked);
    }
}

/// *Move* on one entry ticks that one alone; the others are there to add.
#[test]
fn a_chosen_entry_is_ticked_alone() {
    let chosen = Statement {
        named: true,
        ..statement(vec![by_nurse("note", 4, true)])
    };
    let mut r = read(vec![note(32), chosen], vec![span(30, None)]);
    r.one_entry = true;
    let v = sheet_view(&r, &Utc);
    assert_eq!(
        drawn(&v),
        [
            format!("The entry you chose: *Note 09:04{HIDDEN}*"),
            format!(
                "Entered by Dr Sue when this chart was open from 09:30 [tick these]: \
                 Note 09:32{HIDDEN}"
            ),
        ]
    );
    assert_eq!(
        v.groups[0].entries[0].also,
        ["the entry itself 09:04, Nurse B"]
    );

    // Nobody named at the terminal: that one entry still moves.
    r.person = None;
    r.sheet.statements.remove(0);
    let v = sheet_view(&r, &Utc);
    assert_eq!((v.groups.len(), v.notices.as_slice()), (1, &[NOBODY][..]));

    // It cannot move: said at the top, and it leads what stays.
    r.person = Some("Dr Sue".into());
    r.sheet.statements[0].cannot = Some(Cannot::Adding);
    let others = statement(vec![
        by_nurse("note", 1, true),
        held("note-attestation", 2, false),
    ]);
    r.sheet.statements.insert(0, others);
    let v = sheet_view(&r, &Utc);
    assert_eq!(v.notices, [CHOSEN_STAYS, NOTHING]);
    assert_eq!(
        whys(&v),
        [
            cannot_words(Cannot::Adding),
            "You signed it. Somebody else began it."
        ]
    );

    // It left the chart since the list was drawn.
    r.sheet.statements.clear();
    assert_eq!(sheet_view(&r, &Utc).notices, [NOT_ON_IT, NOTHING]);

    // Db/099 names one statement at most. Were it ever two, both are offered: none is dropped.
    let named = || Statement {
        named: true,
        ..note(4)
    };
    r.sheet.statements = vec![named(), named()];
    let v = sheet_view(&r, &Utc);
    assert_eq!((v.groups.len(), v.groups[0].entries.len()), (1, 2));
}

/// A statement the person only changed is never offered, and says what they did.
#[test]
fn somebody_elses_statement_stays() {
    let stop = || held("medication-cessation", 32, false);
    let signed = Held {
        wrote: false,
        signed: true,
        ..held("medication-dose-change", 33, false)
    };
    let yesterday = Held {
        fresh: false,
        ..held("medication", 3, true)
    };
    let r = read(
        vec![
            statement(vec![by_nurse("medication", 1, true), stop(), signed]),
            statement(vec![yesterday, stop()]),
            // The beginning could not be opened here.
            statement(vec![by_nurse("medication", 1, false), stop()]),
        ],
        vec![span(30, None)],
    );
    let v = sheet_view(&r, &Utc);
    assert!(v.groups.is_empty());
    assert_eq!(v.notices, [NOTHING]);
    assert_eq!(
        whys(&v),
        [
            "You stopped it and signed it. Somebody else began it.",
            "You wrote it and stopped it. You began it more than 24 hours ago, or at another node.",
            "You stopped it. How it began cannot be read here.",
        ]
    );
    let ids: Vec<String> = r.sheet.statements[0]
        .events
        .iter()
        .map(|e| e.id.to_string())
        .collect();
    assert_eq!(v.stays[0].go_to, ids);
}

/// What another clinician put into the person's own line moves too, and is named.
#[test]
fn another_persons_part_is_named() {
    let given = by_nurse("medication-given", 50, false);
    let unnamed = Held {
        others: vec![None],
        ..by_nurse("medication-dose-change", 55, false)
    };
    let nobody = Held {
        others: vec![],
        ..by_nurse("medication-withhold", 57, false)
    };
    let mut st = statement(vec![held("medication", 31, true), given, unnamed, nobody]);
    st.doses = vec![st.events[1].id];
    let v = sheet_view(&read(vec![st], vec![span(30, None)]), &Utc);
    let e = &v.groups[0].entries[0];
    assert_eq!(
        e.also,
        [
            "a dose recorded as given 09:50, Nurse B",
            "a dose change 09:55, someone not enrolled at this node",
            "a hold 09:57, someone not enrolled at this node",
        ]
    );
    let d = e.doses.as_ref().unwrap();
    assert_eq!(d.question, "Who received the dose recorded as given 09:50?");
}

/// A note's words: every part, oldest first, one line each and cut short.
#[test]
fn a_note_shows_its_parts() {
    let st = statement(vec![held("note", 31, true), held("note", 35, false)]);
    let mut r = read(vec![st], vec![span(30, None)]);
    let long = "é".repeat(SHORT + 1);
    let st = &r.sheet.statements[0];
    r.notes = vec![
        part(st, 1, &long),
        part(st, 0, "Chest\npain"),
        part(&note(1), 0, "other"),
    ];
    let v = sheet_view(&r, &Utc);
    let e = &v.groups[0].entries[0];
    assert_eq!(e.head, "Note 09:31");
    assert_eq!(
        e.lines,
        ["Chest pain".into(), format!("{}…", "é".repeat(SHORT))]
    );
}

/// The sleep and the unreadable entries are said; the sleep only when it may be why nothing is
/// ticked.
#[test]
fn the_notices() {
    let mut r = read(vec![note(5)], vec![]);
    r.spans.some_untimed = true;
    r.sheet.unread = 1;
    assert_eq!(sheet_view(&r, &Utc).notices, [UNTIMED, UNREAD]);
    r.spans.known = vec![span(0, None)];
    assert_eq!(sheet_view(&r, &Utc).notices, [UNREAD]);
    r.sheet.unread = 0;

    // Opened again after the sleep, and on that visit they only stopped a nurse's medicine.
    // Nothing is ticked because nothing of that visit can move: the sleep is not why.
    let stopped = statement(vec![
        by_nurse("medication", 1, true),
        held("medication-cessation", 32, false),
    ]);
    r.sheet.statements.push(stopped);
    r.spans.known = vec![span(30, None)];
    let v = sheet_view(&r, &Utc);
    assert!(!v.groups[0].entries[0].ticked && v.notices.is_empty());

    // *Move* on one entry ticks by name, never by time, so the sleep is not said either.
    r.sheet.statements.truncate(1);
    r.sheet.statements[0].named = true;
    r.spans.known = vec![];
    r.one_entry = true;
    let v = sheet_view(&r, &Utc);
    assert!(v.groups[0].entries[0].ticked && v.notices.is_empty());
}

/// Yesterday's times carry their day, in the terminal's zone.
#[test]
fn times_are_the_terminals() {
    let brisbane = chrono::FixedOffset::east_opt(10 * 3600).unwrap();
    let v = sheet_view(&read(vec![note(-12 * 60)], vec![]), &brisbane);
    assert_eq!(v.groups[0].entries[0].head, format!("Note 07:00{HIDDEN}"));
    let v = sheet_view(&read(vec![note(-20 * 60)], vec![]), &brisbane);
    assert_eq!(
        v.groups[0].entries[0].head,
        format!("Note 30 Dec 23:00{HIDDEN}")
    );
}
