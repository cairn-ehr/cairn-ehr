//! Tests for `notes_compound.rs`: a note and its addenda as the pane shows them — ONE text, one
//! heading, a parts disclosure only when there is more than one part — and an addendum draft's
//! "Adding to…" line (sign-in slice 3c-1). Pure: no state, no database.
use super::*;
use crate::notes::parse_target;
use crate::notes::parts::{draft_view, note_pane};
use crate::notes::tests::{bne, utc};
use crate::whos_here::Claim;
use cairn_node::note::compound::compounds;
use cairn_node::note::draft::{DraftPart, NoteDraft};
use cairn_node::note::read::{NoteRow, PatientNoteList};
use cairn_node::note::view::{NoteGrade, PartWriter};
use cairn_node::note::vouch_read::Signer;

/// The chart on screen.
const OPENED: u128 = 7;
/// A chart linked to it (ADR-0076): its notes are read, but a draft cannot live there.
const LINKED: u128 = 8;

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn nov(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, d).unwrap()
}

/// Note `n` on chart `chart`, adding to `to`, begun (and stated for) `min` minutes after
/// 2025-11-02 17:00Z — last year, so its words carry the date whatever today is.
fn note(n: u128, chart: u128, to: Option<u128>, min: i64, grade: NoteGrade) -> NoteRow {
    let t = utc("2025-11-02T17:00:00Z") + chrono::Duration::minutes(min);
    NoteRow {
        event_id: id(n),
        chart: id(chart),
        text: format!("part {n}"),
        t_effective: t,
        effective_basis: "stated".into(),
        recording_started: t,
        recorded_at: t,
        recorded_counter: 0,
        needs_cosigning: false,
        writer_supervisors: vec![],
        // `Some` exactly when the grade is `Signed`, as the node's read builds it.
        signed_by: match &grade {
            NoteGrade::Signed { by } => Some(Signer {
                actor: format!("actor-{by}"),
                name: by.clone(),
                student: false,
                unconfirmed: false,
                repudiated: false,
            }),
            _ => None,
        },
        grade,
        addendum_to: to.map(id),
        writer: PartWriter::TheSigner,
        drafted_actor: None,
        signer_human_actor: None,
        vouches: vec![],
    }
}

fn signed(by: &str) -> NoteGrade {
    NoteGrade::Signed { by: by.into() }
}

/// The one compound `notes` group into.
fn one(notes: Vec<NoteRow>) -> CompoundNote {
    let mut all = compounds(notes);
    assert_eq!(all.len(), 1, "{all:?}");
    all.remove(0)
}

fn view_of(c: &CompoundNote) -> CompoundView {
    compound_view(c, id(OPENED), None, &[], &[], &bne(), nov(3))
}

/// A one-part note reads exactly as a note did before 3c-1: its own text and heading, no
/// disclosure, no state (its byline already says how it went in).
#[test]
fn a_one_part_note_has_no_parts_label_or_state() {
    let v = view_of(&one(vec![note(1, OPENED, None, 0, signed("Dr Ada"))]));
    assert_eq!(v.root_event_id, id(1).to_string());
    assert_eq!(v.text, "part 1");
    assert_eq!(v.byline, "signed by Dr Ada");
    assert_eq!(v.byline_spoken, "signed by Dr Ada");
    assert_eq!(v.when, "3 Nov 2025 03:00 (stated)");
    assert_eq!((v.state, v.parts_label), (None, None));
    assert!(v.parts.is_empty(), "no disclosure for one part");
    assert!(v.can_add, "a note on the chart on screen can be added to");
    // What "Add to this note" opens the editor saying, before any draft exists to read it from.
    assert_eq!(
        v.adds_line,
        "Adding to the note of 3 Nov 2025 03:00 (stated)"
    );
}

/// Three parts (a later writer's, then an addendum by another clinician) read as one text in
/// part order, headed by the root; the disclosure holds each part, and the state says one part
/// went in unsigned.
#[test]
fn a_three_part_note_reads_as_one_text() {
    let v = view_of(&one(vec![
        note(3, OPENED, Some(1), 30, NoteGrade::WentInUnsigned),
        note(1, OPENED, None, 0, signed("Dr Ada")),
        note(2, OPENED, Some(1), 10, signed("Dr Bo")),
    ]));
    assert_eq!(v.text, "part 1\n\npart 2\n\npart 3");
    assert_eq!(v.byline, "signed by Dr Ada", "the root's heading");
    assert_eq!(v.when, "3 Nov 2025 03:00 (stated)");
    assert_eq!(v.parts_label.as_deref(), Some("3 parts"));
    assert_eq!(v.state.as_deref(), Some("includes an unsigned part"));
    let parts: Vec<&str> = v.parts.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(parts, ["part 1", "part 2", "part 3"]);
    assert_eq!(v.parts[2].event_id, id(3).to_string());
    // Every part signed is said too, once there is more than one part.
    let both = view_of(&one(vec![
        note(1, OPENED, None, 0, signed("Dr Ada")),
        note(2, OPENED, Some(1), 10, signed("Dr Bo")),
    ]));
    assert_eq!(both.state.as_deref(), Some("every part signed"));
    assert_eq!(both.parts_label.as_deref(), Some("2 parts"));
}

/// Final review, Important 2: in the continuous text, each later part is preceded by a SEAM line
/// saying who added it and when it applies, in the very words its own heading uses in the
/// disclosure — paper shows each addition's writer and date inline, so the time must not hide
/// behind "{n} parts". The root has no seam (the compound's heading is its). Walked through each
/// writer's case: a signed part, a part that went in unsigned under a drafted (unverified) name,
/// writer not known, and a part with no stated time.
#[test]
fn each_later_part_is_seamed_with_its_writer_and_time() {
    let mut unknown = note(4, OPENED, Some(3), 40, NoteGrade::WriterNotKnown);
    unknown.writer = PartWriter::NotKnown;
    unknown.effective_basis = "recording-started".into();
    let mut drafted = note(3, OPENED, Some(2), 30, NoteGrade::WentInUnsigned);
    drafted.writer = PartWriter::Drafted("Nurse A".into());
    let v = view_of(&one(vec![
        unknown,
        drafted,
        note(1, OPENED, None, 0, signed("Dr Ada")),
        note(2, OPENED, Some(1), 10, signed("Dr Bo")),
    ]));
    let seams: Vec<(Option<&str>, Option<&str>, &str)> = v
        .segments
        .iter()
        .map(|s| (s.seam.as_deref(), s.seam_spoken.as_deref(), s.text.as_str()))
        .collect();
    let same = |s| (Some(s), Some(s));
    let (a, b) = same("Added: signed by Dr Bo · 3 Nov 2025 03:10 (stated)");
    let (c, d) = same("Added: writer not known · no stated time · writing began 3 Nov 2025 03:40");
    assert_eq!(
        seams,
        [
            (None, None, "part 1"),
            (a, b, "part 2"),
            (
                Some("Added: written by ?Nurse A · went in unsigned · 3 Nov 2025 03:30 (stated)"),
                // The `?` is heard as "unverified" (#973), never skipped as a bare glyph.
                Some(
                    "Added: written by unverified Nurse A · went in unsigned · 3 Nov 2025 03:30 \
                     (stated)"
                ),
                "part 3"
            ),
            (c, d, "part 4"),
        ]
    );
    // The heading stays the ROOT's: the compound keeps its place by the root's time.
    assert_eq!(v.byline, "signed by Dr Ada");
    // A one-part note has no segments: it is drawn from `text`, as before 3c-1.
    let lone = view_of(&one(vec![note(1, OPENED, None, 0, signed("Dr Ada"))]));
    assert!(lone.segments.is_empty());
}

/// A note on a linked chart is shown, but offers no "Add to this note": the draft would live on a
/// chart this pane does not list.
#[test]
fn a_linked_charts_note_cannot_be_added_to() {
    let v = view_of(&one(vec![note(1, LINKED, None, 0, signed("Dr Ada"))]));
    assert!(!v.can_add);
    // Decided by the ROOT's chart: an addendum on the chart on screen to a linked chart's note
    // does not make the note one this pane can add to.
    let mixed = view_of(&one(vec![
        note(1, LINKED, None, 0, signed("Dr Ada")),
        note(2, OPENED, Some(1), 10, signed("Dr Bo")),
    ]));
    assert!(!mixed.can_add);
}

/// An addendum whose note this read does not hold (withheld on a doubted link) heads its own
/// compound, and says so — never reading as a note of its own.
#[test]
fn an_orphan_says_it_adds_to_a_note_not_shown() {
    let v = view_of(&one(vec![note(2, OPENED, Some(1), 10, signed("Dr Bo"))]));
    assert_eq!(v.byline, "Adds to a note not shown here · signed by Dr Bo");
    assert_eq!(
        v.byline_spoken,
        "Adds to a note not shown here · signed by Dr Bo"
    );
    assert_eq!(v.text, "part 2");
}

/// A draft with the target on screen.
fn draft(n: u128, addendum_to: Option<Uuid>) -> NoteDraft {
    let t = utc("2026-11-02T17:12:00Z");
    NoteDraft {
        draft_id: id(n),
        terminal_id: "pc-1".into(),
        recording_started: t,
        last_keystroke: t,
        parts: vec![DraftPart {
            seq: 1,
            writer: None,
            writer_name: None,
            narrative: "obs stable".into(),
            stated_time: None,
            recording_started: t,
            last_keystroke: t,
        }],
        due: utc("2026-11-02T20:12:00Z"),
        overdue: false,
        stuck: false,
        addendum_to,
    }
}

/// An addendum draft has its own line saying what it adds to, apart from its `words`: the note's
/// stated time, or when its writing began when no time was stated (never "no stated time · writing
/// began …", which would run into the draft's own "started …" and leave two unstated notes alike);
/// "a note not shown here" when the pane does not show it. A new note's draft has no such line.
#[test]
fn an_addendum_draft_says_what_it_adds_to() {
    let mut unstated = note(5, OPENED, None, -60, signed("Dr Cy"));
    unstated.effective_basis = "recording-started".into();
    let list = PatientNoteList {
        notes: vec![
            note(1, OPENED, None, 0, signed("Dr Ada")),
            note(2, OPENED, Some(1), 10, signed("Dr Bo")),
            unstated,
        ],
        withheld_on_linked: 0,
        drafts: vec![
            draft(50, Some(id(1))),
            draft(51, Some(id(404))),
            draft(52, None),
            // A target that is a later part, not the root: the raw-SQL case, and the one where
            // a link judgement shows the note an orphan added to. The note IS shown.
            draft(53, Some(id(2))),
            draft(54, Some(id(5))),
        ],
        discards: vec![],
        discards_withheld_on_linked: 0,
    };
    let pane = note_pane(
        list,
        id(OPENED),
        Some("pc-1"),
        &Claim::NotAsked,
        None,
        &Default::default(),
        &[],
        &[],
        utc("2026-11-03T00:00:00Z"),
        &bne(),
    );
    let lines: Vec<Option<&str>> = pane.drafts.iter().map(|d| d.adding_to.as_deref()).collect();
    assert_eq!(
        lines,
        [
            Some("Adding to the note of 3 Nov 2025 03:00 (stated)"),
            Some("Adding to a note not shown here"),
            None,
            Some("Adding to the note of 3 Nov 2025 03:00 (stated)"),
            Some("Adding to the note begun 3 Nov 2025 02:00"),
        ]
    );
    // The words are a draft's words, as before 3c-1: the line is said once, on its own.
    let new_note = draft_view(
        &draft(52, None),
        Some("pc-1"),
        &Claim::NotAsked,
        false,
        utc("2026-11-03T00:00:00Z"),
        &bne(),
        nov(3),
        &Default::default(),
    );
    assert!(new_note.words.starts_with("unsigned draft · "));
    for d in &pane.drafts {
        assert_eq!(d.words, new_note.words);
        assert!(!d.words.contains("Adding to"), "{}", d.words);
    }
    // The window sends back exactly the draft's own target with every save, Sign and Discard:
    // a different one would be refused as `elsewhere` (worded "belongs to another chart").
    let targets: Vec<Option<String>> = pane.drafts.iter().map(|d| d.addendum_to.clone()).collect();
    assert_eq!(
        targets,
        [
            Some(id(1).to_string()),
            Some(id(404).to_string()),
            None,
            Some(id(2).to_string()),
            Some(id(5).to_string()),
        ]
    );
    assert_eq!(pane.notes.len(), 2, "a note and its addendum are one");
    // The editor "Add to this note" opens says the note's own line, the very words its draft
    // reads back with once the pane is read again (stated and unstated alike).
    for (note, d) in [
        (&pane.notes[0], &pane.drafts[0]),
        (&pane.notes[1], &pane.drafts[4]),
    ] {
        assert_eq!(d.adding_to.as_deref(), Some(note.adds_line.as_str()));
    }
}

/// The target the webview sends: absent is a new note; a malformed id is refused, never read as
/// a new note (which would sign the addendum as a note of its own).
#[test]
fn a_target_is_read_or_refused() {
    assert_eq!(parse_target(None).unwrap(), None);
    assert_eq!(parse_target(Some(&id(1).to_string())).unwrap(), Some(id(1)));
    let bad = parse_target(Some("not-a-uuid")).unwrap_err();
    assert_eq!(bad.text, "not a note id");
}

/// The target the webview sent reaches the node on every write — never a hard-coded `None`,
/// which would put a Sign or Discard pressed inside the debounce in as a new note (Review Focus
/// 2). Read from the source, because a fixture window refuses before the door is reached.
#[test]
fn every_write_hands_the_node_the_target() {
    let flat = |src: &str, f: &str| -> String {
        crate::source_guard::rust_fn(src, f)
            .split_whitespace()
            .collect()
    };
    let notes = include_str!("notes.rs");
    let save = flat(notes, "note_draft_save_impl");
    assert!(save.contains("narrative,stated,target,"), "{save}");
    let sign = flat(notes, "note_sign_impl");
    assert!(sign.contains("addendum_to:target,"), "{sign}");
    let discard = flat(include_str!("notes_discard.rs"), "discard_attempt");
    assert!(discard.contains("addendum_to:target,"), "{discard}");
    for body in [save, sign, discard] {
        assert!(body.contains("parse_target(addendum_to)?"), "{body}");
    }
}

/// A move of this note waiting for a second signature takes Move away (the floor allows one
/// waiting move per statement; Withdraw stands there instead). The mark names only the addendum,
/// and still sits on the compound.
#[test]
fn a_waiting_move_takes_move_away() {
    use cairn_node::reattribution_marks::{Mark, MarkKind};
    let c = one(vec![
        note(1, OPENED, None, 0, signed("Dr Ada")),
        note(2, OPENED, Some(1), 5, signed("Dr Bo")),
    ]);
    let plain = view_of(&c);
    assert!(plain.can_move);
    assert!(plain.move_waiting.is_none() && plain.moved_here.is_none());
    let waiting = Mark {
        move_id: id(90),
        kind: MarkKind::WaitingHere,
        mover_name: Some("Dr Ada".into()),
        recorded_at: utc("2026-11-02T17:40:00Z"),
        reason: "Filed in the wrong chart".into(),
        events: vec![id(2)],
        event_types: vec!["clinical.note.asserted".into()],
        countersigned: None,
    };
    let v = compound_view(&c, id(OPENED), None, &[waiting], &[], &bne(), nov(3));
    assert!(!v.can_move);
    assert_eq!(v.move_waiting.expect("waiting").move_id, id(90).to_string());
}

/// Slice 5b-2 (#1305): the pane places each exception mark. A declined move naming the shown
/// note's addendum sits on that compound (and alone leaves Move offered: it can be filed again);
/// one naming no shown part is a line beside the notes; the uncounted arrival and the
/// countersigned return sit on the note too, each in its own field. A note that arrived uncounted
/// offers no Move: its move is pending by the rule, and the floor refuses a move of a statement a
/// pending move names (db/091 check (e)).
#[test]
fn the_pane_places_each_exception_mark() {
    use cairn_node::reattribution_exception_marks::{ExceptionKind, ExceptionMark, Signed};
    let mark = |kind, move_id: u128, event: u128| ExceptionMark {
        move_id: id(move_id),
        kind,
        mover_name: Some("Dr Ada".into()),
        recorded_at: utc("2026-11-02T17:40:00Z"),
        reason: "Filed in the wrong chart".into(),
        events: vec![id(event)],
        event_types: vec!["clinical.note.asserted".into()],
        withdrawn: Some(Signed {
            name: Some("Dr Bo".into()),
            recorded_at: utc("2026-11-02T18:10:00Z"),
        }),
        countersign: None,
    };
    let pane_of = |exceptions: &[ExceptionMark]| {
        let list = PatientNoteList {
            notes: vec![
                note(1, OPENED, None, 0, signed("Dr Ada")),
                note(2, OPENED, Some(1), 10, signed("Dr Bo")),
            ],
            withheld_on_linked: 0,
            drafts: vec![],
            discards: vec![],
            discards_withheld_on_linked: 0,
        };
        note_pane(
            list,
            id(OPENED),
            Some("pc-1"),
            &Claim::NotAsked,
            None,
            &Default::default(),
            &[],
            exceptions,
            utc("2026-11-03T00:00:00Z"),
            &bne(),
        )
    };
    let declined = pane_of(&[mark(ExceptionKind::Declined, 90, 2)]);
    assert!(
        declined.notes[0].can_move,
        "a declined note can be moved again"
    );
    let pane = pane_of(&[
        mark(ExceptionKind::Declined, 90, 2),
        mark(ExceptionKind::Declined, 91, 404),
        mark(ExceptionKind::ArrivedUncounted, 92, 1),
    ]);
    let v = &pane.notes[0];
    let declined = v.move_declined.as_ref().expect("declined on the note");
    assert!(
        declined.words.starts_with("Not moved"),
        "{}",
        declined.words
    );
    assert!(v.moved_here_uncounted.is_some());
    assert!(v.move_returned.is_none());
    assert!(!v.can_move, "a note that arrived uncounted offers no Move");
    let lines: Vec<&str> = pane
        .moves
        .exceptions
        .iter()
        .map(|l| l.words.as_str())
        .collect();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("A note was not moved"), "{}", lines[0]);
}
