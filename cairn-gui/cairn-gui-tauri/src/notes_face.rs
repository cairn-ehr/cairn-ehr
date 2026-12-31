//! The face of a note in Past notes: what the clinician reads WITHOUT opening anything (human
//! pass, the maintainer's ruling of 2026-12-18).
//!
//! On paper, a page of progress notes reads serially: "Dr Herb, 19:30 12/10/2026", what he wrote,
//! "Dr Herb, 19:58 12/10/2026", what he added. Who signed what, and how, is the audit trail's
//! business, read when someone asks. So each part of a note gets one line, "author, time and
//! date" ([`face_line`]), above its text; the full bylines stay in the "{n} parts" disclosure at
//! the note's foot (`notes_compound.rs`).
//!
//! Two limits keep the face honest:
//! * An unstated time still says so (ADR-0087 decision 2, principle 4): "no stated time · writing
//!   began 19:30 18 Dec 2026", never a bare "19:30" passed off as a stated time.
//! * Signature words leave the face only while all is well. When they are not, the node's own
//!   words stay on it ([`trouble`]): a reader must never have to open the trail to learn that a
//!   part is unsigned or a co-sign is still owed.
//!
//! Pure functions, so every sentence is pinned without a database or a webview.
use crate::notes::parts::NoteRowView;
use cairn_node::note::compound::{state_words, CompoundState};
use cairn_node::note::cosign::awaits_cosign;
use cairn_node::note::read::NoteRow;
use cairn_node::note::view::{grade_words, PartWriter};
use cairn_node::note::vouch::part_is_signed;
use chrono::{DateTime, TimeZone, Utc};

/// `t` as "19:30 18 Dec 2026" in `tz`: time first, then the date, ALWAYS — today too. Unlike
/// `view::instant` (shared with drafts and other lines, so left alone), which drops today's date
/// and puts the date first: the face line reads alike on every note, as the maintainer's example
/// does. Pure.
fn dated<Tz: TimeZone>(t: DateTime<Utc>, tz: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    t.with_timezone(tz).format("%H:%M %-d %b %Y").to_string()
}

/// When a part applies, for its face line: "19:30 18 Dec 2026 (stated)" when its writer stated a
/// time, else "no stated time · writing began 19:30 18 Dec 2026" — the very words of
/// `view::time_words`, with the date always written. Only "stated" claims a stated time. Pure.
pub(crate) fn face_time_words<Tz: TimeZone>(
    basis: &str,
    t_effective: DateTime<Utc>,
    recording_started: DateTime<Utc>,
    tz: &Tz,
) -> String
where
    Tz::Offset: std::fmt::Display,
{
    if basis == "stated" {
        format!("{} (stated)", dated(t_effective, tz))
    } else {
        format!(
            "no stated time · writing began {}",
            dated(recording_started, tz)
        )
    }
}

/// Who WROTE part `p`, shown and spoken, as its byline names them (`view::part_byline`): a drafted
/// writer's name marked `?` (a claim this node cannot verify, heard "unverified", #973); "someone
/// not named here" or "writer not known" when that is all the node knows; else the signer's name
/// for their own part, "(student)" kept after a student's name (who wrote it, as "Sam (MS3)" on
/// paper, not a signature state), or, with no signer, the grade's own words ("writer not known",
/// …). The key marks ("(signer unconfirmed)", "(key had been repudiated)") are not repeated here:
/// while they matter, [`trouble`] says them. Pure.
pub(crate) fn author(p: &NoteRow) -> (String, String) {
    let same = |s: String| (s.clone(), s);
    match &p.writer {
        PartWriter::Drafted(name) => (format!("?{name}"), format!("unverified {name}")),
        PartWriter::DraftedUnnamed => same("someone not named here".into()),
        PartWriter::NotKnown => same("writer not known".into()),
        PartWriter::TheSigner => same(match &p.signed_by {
            Some(s) if s.student => format!("{} (student)", s.name),
            Some(s) => s.name.clone(),
            None => grade_words(&p.grade),
        }),
    }
}

/// Part `p`'s face line, shown and spoken: "Nurse A, 19:30 18 Dec 2026 (stated)", led by `lead`
/// (`ORPHAN_LEAD` for an orphan's first part, else ""). Pure.
pub(crate) fn face_line<Tz: TimeZone>(p: &NoteRow, lead: &str, tz: &Tz) -> (String, String)
where
    Tz::Offset: std::fmt::Display,
{
    let when = face_time_words(&p.effective_basis, p.t_effective, p.recording_started, tz);
    let (shown, spoken) = author(p);
    (
        format!("{lead}{shown}, {when}"),
        format!("{lead}{spoken}, {when}"),
    )
}

/// Part `p`'s byline carries a mark of trouble: it is not signed (unsigned, unverifiable, or
/// signed by a since-repudiated key not re-signed), a co-sign is still owed on it, or a key not
/// confirmed signed it or vouched for it since (a sign-off, a co-sign, a re-sign: its words read
/// "(signer unconfirmed)", and over-reporting is the safe direction), or a key this node cannot
/// name vouched for it (an empty actor, read "a key this node does not know"). Pure.
pub(crate) fn in_trouble(p: &NoteRow) -> bool {
    !part_is_signed(p)
        || awaits_cosign(p)
        || p.signed_by.as_ref().is_some_and(|s| s.unconfirmed)
        || p.vouches
            .iter()
            .any(|v| v.by.unconfirmed || v.by.actor.is_empty())
}

/// What stays on the face when a note's signatures are not all well, shown and spoken, in the
/// node's own words; `None` while all is well (the trail says the rest). `parts` and `views` are
/// the note's parts and their views, root first; `state` the compound's (`compound_state`).
///
/// * One part: its full byline ("written by ?Nurse A · went in unsigned").
/// * Two or more: the state's words when it names an unsigned or unverifiable part, then the
///   full byline of EVERY part in trouble, joined by "; ". Each part names itself: "includes an
///   unsigned part" says THAT, never WHICH or WHY ("— counts as unsigned" for a repudiated key,
///   ADR-0093), and says nothing of a co-sign owed or a key unconfirmed.
///
/// "every part signed" and "signed off by …" are all-well words: they go to the trail. Pure.
pub(crate) fn trouble(
    parts: &[NoteRow],
    views: &[NoteRowView],
    state: &CompoundState,
) -> Option<(String, String)> {
    let mut shown: Vec<&str> = vec![];
    let mut spoken: Vec<&str> = vec![];
    let state = match state {
        CompoundState::IncludesUnsigned | CompoundState::IncludesUnverified => state_words(state),
        _ => None,
    };
    if let Some(words) = state.as_deref() {
        shown.push(words);
        spoken.push(words);
    }
    for (p, v) in parts.iter().zip(views) {
        if in_trouble(p) {
            shown.push(&v.byline);
            spoken.push(&v.byline_spoken);
        }
    }
    (!shown.is_empty()).then(|| (shown.join("; "), spoken.join("; ")))
}

#[cfg(test)]
#[path = "notes_face_tests.rs"]
mod tests;
