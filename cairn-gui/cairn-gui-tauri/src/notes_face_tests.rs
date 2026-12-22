//! Tests for `notes_face.rs`: the face of a note in Past notes — each part's "author, time and
//! date" line above its text, and trouble (never all-well signature words) under the first line
//! (human pass, 2026-12-18). Pure: no state, no database.
use super::*;
use crate::notes::compound::tests::{id, note, one, signed, view_of, OPENED};
use crate::notes::tests::{bne, utc};
use cairn_event::note_attestation::{VouchAct, VouchRole};
use cairn_node::note::view::{NoteGrade, PartWriter};
use cairn_node::note::vouch_read::{PartVouch, Signer};

/// Time first, then the date, always — today too, unlike `view::instant`, which drops today's
/// date: the face line reads alike on every note, as the maintainer's example does. An unstated
/// time still says so (ADR-0087 decision 2, ruling 1): never passed off as a stated one.
#[test]
fn the_time_reads_time_then_date_and_says_when_it_was_not_stated() {
    // 19:30 on 18 Dec 2026 in Brisbane (UTC+10); writing began at 19:12.
    let stated = utc("2026-12-18T09:30:00Z");
    let began = utc("2026-12-18T09:12:00Z");
    let words = |basis, t| face_time_words(basis, t, began, &bne());
    assert_eq!(words("stated", stated), "19:30 18 Dec 2026 (stated)");
    assert_eq!(
        words("recording-started", stated),
        "no stated time · writing began 19:12 18 Dec 2026"
    );
    // Only "stated" claims a stated time; any other basis reads as not stated.
    assert_eq!(
        words("", stated),
        "no stated time · writing began 19:12 18 Dec 2026"
    );
    // Another day, another year: the same form, the year always written.
    assert_eq!(
        words("stated", utc("2026-12-16T22:05:00Z")),
        "08:05 17 Dec 2026 (stated)"
    );
    assert_eq!(
        words("stated", utc("2025-11-02T17:00:00Z")),
        "03:00 3 Nov 2025 (stated)"
    );
}

/// The author is who WROTE the part, as the byline names them: the signer for their own part, a
/// drafted writer's name marked `?` (a claim this node cannot verify; heard "unverified"), and the
/// node's own words when no one can be named.
#[test]
fn the_author_is_who_wrote_the_part() {
    let same = |s: &str| (s.to_string(), s.to_string());
    assert_eq!(
        author(&note(1, OPENED, None, 0, signed("Dr Ada"))),
        same("Dr Ada")
    );
    let mut typed = note(2, OPENED, None, 0, signed("Dr Bo"));
    typed.writer = PartWriter::Drafted("Nurse A".into());
    assert_eq!(
        author(&typed),
        ("?Nurse A".to_string(), "unverified Nurse A".to_string()),
        "the writer, not the signer"
    );
    typed.writer = PartWriter::DraftedUnnamed;
    assert_eq!(author(&typed), same("someone not named here"));
    typed.writer = PartWriter::NotKnown;
    assert_eq!(author(&typed), same("writer not known"));
    // A student's own part keeps "(student)": who wrote it, as "Sam (MS3)" on paper, not a
    // signature state (the controller's ruling, fix round 1).
    let mut sam = note(4, OPENED, None, 0, signed("Sam"));
    sam.signed_by = Some(student_signer("Sam", false));
    assert_eq!(author(&sam), same("Sam (student)"));
    let claimed = note(3, OPENED, None, 0, NoteGrade::Claimed);
    assert_eq!(
        author(&claimed),
        same("authorship claimed, not verified here")
    );
}

/// Every note — one part or many — reads as the maintainer's paper does: "author, time and date",
/// then that part's text, part after part. No signature words ("signed by", "Added:") on the face:
/// those are the trail's. Walked through each writer's case: a signed part, a part that went in
/// unsigned under a drafted (unverified) name, writer not known, and a part with no stated time.
#[test]
fn every_part_reads_author_time_then_text() {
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
    let face: Vec<(&str, &str, &str)> = v
        .segments
        .iter()
        .map(|s| (s.line.as_str(), s.line_spoken.as_str(), s.text.as_str()))
        .collect();
    let unknown_line = "writer not known, no stated time · writing began 03:40 3 Nov 2025";
    assert_eq!(
        face,
        [
            (
                "Dr Ada, 03:00 3 Nov 2025 (stated)",
                "Dr Ada, 03:00 3 Nov 2025 (stated)",
                "part 1"
            ),
            (
                "Dr Bo, 03:10 3 Nov 2025 (stated)",
                "Dr Bo, 03:10 3 Nov 2025 (stated)",
                "part 2"
            ),
            (
                "?Nurse A, 03:30 3 Nov 2025 (stated)",
                // The `?` is heard as "unverified" (#973), never skipped as a bare glyph.
                "unverified Nurse A, 03:30 3 Nov 2025 (stated)",
                "part 3"
            ),
            (unknown_line, unknown_line, "part 4"),
        ]
    );
    // The trail keeps every part's full byline, in part order.
    let trail: Vec<&str> = v.parts.iter().map(|p| p.byline.as_str()).collect();
    assert_eq!(
        trail,
        [
            "signed by Dr Ada",
            "signed by Dr Bo",
            "written by ?Nurse A · went in unsigned",
            "writer not known"
        ]
    );
    // A one-part note has its one line too.
    let lone = view_of(&one(vec![note(1, OPENED, None, 0, signed("Dr Ada"))]));
    let lone: Vec<(&str, &str)> = lone
        .segments
        .iter()
        .map(|s| (s.line.as_str(), s.text.as_str()))
        .collect();
    assert_eq!(lone, [("Dr Ada, 03:00 3 Nov 2025 (stated)", "part 1")]);
}

/// An addendum whose note this read does not hold leads its first line with `ORPHAN_LEAD`, so it
/// never reads as a note of its own.
#[test]
fn an_orphans_first_line_says_it_adds_to_a_note_not_shown() {
    let v = view_of(&one(vec![note(2, OPENED, Some(1), 10, signed("Dr Bo"))]));
    assert_eq!(
        v.segments[0].line,
        "Adds to a note not shown here · Dr Bo, 03:10 3 Nov 2025 (stated)"
    );
    assert_eq!(v.segments[0].line_spoken, v.segments[0].line);
}

/// A student signer, the key not yet confirmed: `Signer`'s two marks of trouble.
fn student_signer(name: &str, unconfirmed: bool) -> Signer {
    Signer {
        actor: format!("actor-{name}"),
        name: name.into(),
        student: !unconfirmed,
        unconfirmed,
        repudiated: false,
    }
}

/// Signature words leave the face only while all is well. When they are not — a part unsigned or
/// unverifiable, a co-sign still owed, a signer's key unconfirmed — the node's own words stay on
/// the face, once, under the first line: the compound's state, then the full byline of EVERY part
/// in trouble, so each names itself (fix round 1); for a one-part note, its full byline.
#[test]
fn trouble_stays_on_the_face() {
    // All well: nothing on the face; "every part signed" is still said, in the trail.
    let well = view_of(&one(vec![
        note(1, OPENED, None, 0, signed("Dr Ada")),
        note(2, OPENED, Some(1), 10, signed("Dr Bo")),
    ]));
    assert_eq!((well.trouble, well.trouble_spoken), (None, None));
    assert_eq!(well.state.as_deref(), Some("every part signed"));
    let lone = view_of(&one(vec![note(1, OPENED, None, 0, signed("Dr Ada"))]));
    assert_eq!(lone.trouble, None);

    // A part went in unsigned: the compound's state, in its words.
    let mut unsigned = note(2, OPENED, Some(1), 10, NoteGrade::WentInUnsigned);
    unsigned.writer = PartWriter::Drafted("Nurse A".into());
    let v = view_of(&one(vec![
        note(1, OPENED, None, 0, signed("Dr Ada")),
        unsigned.clone(),
    ]));
    assert_eq!(
        (v.trouble.as_deref(), v.trouble_spoken.as_deref()),
        (
            Some("includes an unsigned part; written by ?Nurse A · went in unsigned"),
            Some("includes an unsigned part; written by unverified Nurse A · went in unsigned")
        )
    );

    // One part, unsigned: its full byline, heard with "unverified".
    unsigned.addendum_to = None;
    let v = view_of(&one(vec![unsigned]));
    assert_eq!(
        (v.trouble.as_deref(), v.trouble_spoken.as_deref()),
        (
            Some("written by ?Nurse A · went in unsigned"),
            Some("written by unverified Nurse A · went in unsigned")
        )
    );

    // A co-sign owed: every part is signed, so the state is all well, yet the student's part
    // waits — its byline says so on the face.
    let mut sam = note(2, OPENED, Some(1), 10, signed("Sam"));
    sam.signed_by = Some(student_signer("Sam", false));
    let v = view_of(&one(vec![note(1, OPENED, None, 0, signed("Dr Ada")), sam]));
    assert_eq!(v.state.as_deref(), Some("every part signed"));
    assert_eq!(
        v.trouble.as_deref(),
        Some("signed by Sam (student) — not co-signed (no supervisor recorded)")
    );

    // A signer whose key is unconfirmed, on a one-part note.
    let mut bo = note(1, OPENED, None, 0, signed("Dr Bo"));
    bo.signed_by = Some(student_signer("Dr Bo", true));
    let v = view_of(&one(vec![bo]));
    assert_eq!(
        v.trouble.as_deref(),
        Some("signed by Dr Bo (signer unconfirmed)")
    );

    // Both at once: the state, then the signed part still in trouble, joined.
    let mut cy = note(3, OPENED, Some(1), 20, signed("Cy"));
    cy.signed_by = Some(student_signer("Cy", false));
    let mut gone = note(2, OPENED, Some(1), 10, NoteGrade::WriterNotKnown);
    gone.writer = PartWriter::NotKnown;
    let v = view_of(&one(vec![
        note(1, OPENED, None, 0, signed("Dr Ada")),
        gone,
        cy,
    ]));
    assert_eq!(
        v.trouble.as_deref(),
        Some(
            "includes an unsigned part; writer not known; signed by Cy (student) — not co-signed \
             (no supervisor recorded)"
        )
    );
    // Whatever the face says, the trail holds every part, root first.
    assert_eq!(v.parts[0].event_id, id(1).to_string());
}

/// A standing signer, `name`, of actor `actor-{name}` (the actor `note` gives a signer).
fn standing(name: &str, unconfirmed: bool) -> Signer {
    Signer {
        actor: format!("actor-{name}"),
        name: name.into(),
        student: false,
        unconfirmed,
        repudiated: false,
    }
}

/// A vouch on a part: `act` with `role`, by `by`.
fn vouch(act: VouchAct, role: VouchRole, by: Signer) -> PartVouch {
    PartVouch {
        event_id: id(90),
        act,
        role,
        by,
        at: utc("2025-11-02T18:00:00Z"),
        counter: 0,
        by_supervisor: false,
        writer_supervised: false,
    }
}

/// Fix round 1, Critical 1: in a note of two or more parts, a part signed under a since-repudiated
/// key that its writer has not re-signed names itself on the face, beside the state — the reader
/// must see WHY the name carries no weight (ADR-0093), not only that some part is unsigned. Once
/// re-signed it reads clean.
#[test]
fn a_repudiated_part_names_itself_on_the_face_until_re_signed() {
    let mut bo = note(2, OPENED, Some(1), 10, signed("Dr Bo"));
    bo.signed_by = Some(Signer {
        repudiated: true,
        ..standing("Dr Bo", false)
    });
    let ada = || note(1, OPENED, None, 0, signed("Dr Ada"));
    let v = view_of(&one(vec![ada(), bo.clone()]));
    assert_eq!(
        v.trouble.as_deref(),
        Some(
            "includes an unsigned part; signed by Dr Bo (key had been repudiated) — counts as \
             unsigned"
        )
    );
    // Re-signed by the same person under a standing key: all well, nothing on the face.
    bo.vouches.push(vouch(
        VouchAct::SignOff,
        VouchRole::Attested,
        standing("Dr Bo", false),
    ));
    let v = view_of(&one(vec![ada(), bo]));
    assert_eq!((v.trouble, v.trouble_spoken), (None, None));
}

/// Fix round 1: a part whose signature this node cannot verify, in a note of two parts — the
/// state, then the part's own words.
#[test]
fn an_unverifiable_part_names_itself_on_the_face() {
    let v = view_of(&one(vec![
        note(1, OPENED, None, 0, signed("Dr Ada")),
        note(2, OPENED, Some(1), 10, NoteGrade::Claimed),
    ]));
    assert_eq!(
        v.trouble.as_deref(),
        Some(
            "includes a part whose signature this node cannot verify; authorship claimed, not \
             verified here"
        )
    );
}

/// Fix round 1, Critical 2: a vouch under an unconfirmed key is trouble — a later sign-off by it,
/// or a co-sign by it — whatever the part's own signer: its words carry "(signer unconfirmed)" and
/// must not hide in the trail. Over-reporting is the safe direction.
#[test]
fn a_vouch_by_an_unconfirmed_key_is_trouble() {
    for (act, role, how) in [
        (VouchAct::SignOff, VouchRole::Attested, "signed off"),
        (VouchAct::SignOff, VouchRole::CoSigned, "co-signed"),
    ] {
        let mut bo = note(2, OPENED, Some(1), 10, signed("Dr Bo"));
        bo.vouches.push(vouch(act, role, standing("Dr Cy", true)));
        let v = view_of(&one(vec![note(1, OPENED, None, 0, signed("Dr Ada")), bo]));
        assert_eq!(
            v.trouble,
            Some(format!(
                "signed by Dr Bo · {how} by Dr Cy (signer unconfirmed)"
            )),
            "{how}"
        );
    }
}

/// "signed off by …" is all-well: the trail says it, the face does not.
#[test]
fn a_signed_off_note_has_nothing_on_its_face() {
    let mut bo = note(2, OPENED, Some(1), 10, signed("Dr Bo"));
    bo.vouches.push(vouch(
        VouchAct::SignOff,
        VouchRole::Attested,
        standing("Dr Ada", false),
    ));
    let v = view_of(&one(vec![note(1, OPENED, None, 0, signed("Dr Ada")), bo]));
    assert_eq!(v.state.as_deref(), Some("signed off by Dr Ada"));
    assert_eq!((v.trouble, v.trouble_spoken), (None, None));
}

/// Re-review: a vouch by a key this node cannot name (the node gives it an empty actor and
/// `UNKNOWN_SIGNER`, neither unconfirmed nor repudiated) is trouble — the face must not read clean
/// while the only vouch on a part comes from a key nobody here can place.
#[test]
fn a_vouch_by_an_unknown_key_is_trouble() {
    let mut bo = note(2, OPENED, Some(1), 10, signed("Dr Bo"));
    bo.vouches.push(vouch(
        VouchAct::SignOff,
        VouchRole::Attested,
        Signer {
            actor: String::new(),
            ..standing(cairn_node::note::view::UNKNOWN_SIGNER, false)
        },
    ));
    let v = view_of(&one(vec![note(1, OPENED, None, 0, signed("Dr Ada")), bo]));
    assert!(v.trouble.is_some(), "the face read clean: {:?}", v.trouble);
}
