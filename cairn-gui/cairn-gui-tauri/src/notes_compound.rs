//! A note and all its later parts as the pane shows them: ONE note (sign-in slice 3c-1).
//!
//! A multi-writer draft signs as one event per writer's part, and a clinician can add to a note
//! already on the chart ("Add to this note"); on paper, all of that is one page someone wrote
//! more on. The node groups the events (`cairn_node::note::compound::compounds`); this module
//! words a group for the window: part after part, each part's "author, time and date" line above
//! its text (`notes_face.rs`, the human pass of 2026-12-18), trouble under the first line when the
//! signatures are not all well, and the audit trail at the foot, a "{n} parts" disclosure holding
//! each part's full byline (one-part notes too: "1 part"). Pure functions, so every sentence is
//! pinned without a database or a webview.
use super::parts::{note_row_view, NoteRowView};
use crate::reattribution::exception_view::{compound_exceptions, ExceptionOnNoteView};
use crate::reattribution::marks_view::{compound_marks, MovedHereView, WaitingView};
use cairn_node::note::compound::{compound_state, state_words, CompoundNote};
use cairn_node::note::read::NoteRow;
use cairn_node::note::review::can_review;
use cairn_node::note::view::instant;
use cairn_node::note::vouch::{addendum_covers, needs_sign_off};
use cairn_node::reattribution_exception_marks::ExceptionMark;
use cairn_node::reattribution_marks::Mark;
use chrono::{NaiveDate, TimeZone};
use face::{face_line, trouble};
use uuid::Uuid;

/// Heads a compound whose root adds to a note this read does not hold (any of
/// `CompoundNote::orphan`'s causes): the clinician must not read it as a note of its own.
pub(crate) const ORPHAN_LEAD: &str = "Adds to a note not shown here · ";

/// One compound note, as the pane shows it. The `text`/`byline`/`byline_spoken`/`when` names are
/// a one-part note's own (`NoteRowView`), so a webview that only knows notes still shows it.
// `Default` only so a drift guard's literal may leave the fields it does not read.
#[derive(Debug, Default, serde::Serialize)]
pub struct CompoundView {
    /// The root note's event id — what an addendum draft names as its target.
    pub root_event_id: String,
    /// Every part's text, in part order, one blank line between: the note as it reads. The window
    /// draws a one-part note from it (`noteItem`); a longer one from `segments`, which add the
    /// seams. Kept whole for any reader that wants the note's text in one piece.
    pub text: String,
    /// The root's byline (`view::part_byline`), led by [`ORPHAN_LEAD`] for an orphan.
    pub byline: String,
    /// The byline as a screen reader should say it, led the same way.
    pub byline_spoken: String,
    /// When the root applies (`view::time_words`).
    pub when: String,
    /// What the parts' signatures say together — "every part signed", "includes an unsigned
    /// part", … (`compound::state_words`); `None` for a one-part note, whose byline says it.
    /// Drawn in the audit trail; the face carries it only as [`CompoundView::trouble`].
    pub state: Option<String>,
    /// The audit trail's label, "3 parts", "1 part" (`None` never: every note has its trail).
    pub parts_label: Option<String>,
    /// Each part as its own note, root first, with its full byline: the audit trail.
    pub parts: Vec<NoteRowView>,
    /// The note's face, one segment per part, root first: "author, time and date", then the
    /// text (`face::face_line`).
    pub segments: Vec<SegmentView>,
    /// What the face says under its first line when the signatures are not all well, in the
    /// node's words (`face::trouble`); `None` while all is well.
    pub trouble: Option<String>,
    /// The trouble as a screen reader should say it ("written by unverified Nurse A …", #973).
    pub trouble_spoken: Option<String>,
    /// Whether "Add to this note" is offered: the root is on the chart on screen. A linked chart's
    /// note is not — the draft would live on a chart this pane does not list.
    pub can_add: bool,
    /// What an addendum to this note says it adds to (`adding_to_shown`): the line "Add to this
    /// note" opens the editor with, the very words the draft's `DraftView::adding_to` says once
    /// the pane is read again.
    pub adds_line: String,
    /// Whether "Sign off this note" is offered (`vouch::needs_sign_off`): no one but a student has
    /// yet signed every part, OR a part still awaits its mandatory co-sign (`cosign::awaits_cosign`:
    /// a student's or a required writer's part, until a supervisor of theirs, or with none recorded
    /// any clinician, signs it off). A linked chart's note too: each vouch files under its part's
    /// own chart, and no draft is involved.
    pub can_sign_off: bool,
    /// Every part's event id, in part order: what "Sign off this note" sends back, so the node
    /// refuses (`Changed`) if the note now holds any other.
    pub shown_parts: Vec<String>,
    /// The line below "Adding to …" when an addendum's signature would also cover the who's-here
    /// claim's own unsigned parts of this note ([`covers_of`]); `None` when there are none. The
    /// draft's `DraftView::covers_line` says the same once the pane is read again.
    pub covers_line: Option<String>,
    /// Those parts' event ids: what Sign sends as `also_vouches`. Empty with no line.
    pub covers: Vec<String>,
    /// Whether "Co-sign as reviewed" is offered (`review::can_review`, slice 3c-3a): the who's-here
    /// claim's actor supervises a writer whose signed part here owes no co-sign and awaits a
    /// review. False with no claim. It only decides the OFFER: the key the strip releases decides
    /// what is signed (ADR-0092 decision 16).
    pub can_review: bool,
    /// "Moved here from another patient's chart…" when a move brought any part of it here.
    pub moved_here: Option<MovedHereView>,
    /// The move of it waiting for a second signature, which "Withdraw the move" names.
    pub move_waiting: Option<WaitingView>,
    /// Whether "Move to the correct patient" is offered: no move of it waits already (the floor
    /// allows one waiting move per statement; Withdraw stands there instead), and it did not
    /// arrive uncounted (slice 5b-2): the rule calls that move pending, so the floor refuses any
    /// new move of the statement (db/091 check (e)); on this node it ends only by a withdraw (the
    /// tray's Decline, or `reattribution-withdraw`) or a rebuild. A declined or returned note can
    /// be filed again, so those marks leave it offered.
    pub can_move: bool,
    /// "Not moved to another patient's chart: the move was declined…" (slice 5b-2,
    /// `reattribution::exception_view`).
    pub move_declined: Option<ExceptionOnNoteView>,
    /// "Not moved…: the move was countersigned… and withdrawn…".
    pub move_returned: Option<ExceptionOnNoteView>,
    /// "Moved here… This node holds no second signature that counts for this move…".
    pub moved_here_uncounted: Option<ExceptionOnNoteView>,
}

/// One part on a note's face.
#[derive(Debug, serde::Serialize)]
pub struct SegmentView {
    /// "Nurse A, 19:30 18 Dec 2026 (stated)" (`face::face_line`); the first part's is led by
    /// [`ORPHAN_LEAD`] for an orphan.
    pub line: String,
    /// The line as a screen reader should say it ("unverified Nurse A, …", #973).
    pub line_spoken: String,
    /// The part's text exactly as typed; the webview sets it as `textContent`.
    pub text: String,
}

/// The face of a compound of `parts` (root first), in zone `tz`: one segment per part, the first
/// led by `lead`. Pure.
fn segments<Tz: TimeZone>(parts: &[NoteRow], lead: &str, tz: &Tz) -> Vec<SegmentView>
where
    Tz::Offset: std::fmt::Display,
{
    parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let (line, line_spoken) = face_line(p, if i == 0 { lead } else { "" }, tz);
            SegmentView {
                line,
                line_spoken,
                text: p.text.clone(),
            }
        })
        .collect()
}

/// What an addendum's signature also covers for the person `claim_actor` (the who's-here claim's
/// actor, `None` with no claim or one this node cannot place): the parts of `c` they drafted and
/// nobody signed (`vouch::addendum_covers`), as the strip's line — each part named by its stated
/// time (its `views` words), or, with none stated, "begun …" (as `adding_to_shown` names a note:
/// "no stated time · writing began …" would run into the next part's words) — and their ids,
/// dated against `today` in zone `tz`. `(None, [])` when there are none: the line is information
/// shown only when there is something to say, never a question. Pure.
fn covers_of<Tz: TimeZone>(
    c: &CompoundNote,
    views: &[NoteRowView],
    claim_actor: Option<&str>,
    tz: &Tz,
    today: NaiveDate,
) -> (Option<String>, Vec<String>)
where
    Tz::Offset: std::fmt::Display,
{
    let covered = claim_actor.map_or_else(Vec::new, |a| addendum_covers(c.parts(), a));
    if covered.is_empty() {
        return (None, vec![]);
    }
    let times: Vec<String> = c
        .parts()
        .iter()
        .zip(views)
        .filter(|(p, _)| covered.contains(&p.event_id))
        .map(|(p, v)| match p.effective_basis.as_str() {
            "stated" => v.when.clone(),
            _ => format!("begun {}", instant(p.recording_started, tz, today)),
        })
        .collect();
    let s = if covered.len() == 1 { "" } else { "s" };
    let line = format!(
        "Your signature also covers your earlier unsigned part{s} of this note: {}",
        times.join("; ")
    );
    (Some(line), covered.iter().map(Uuid::to_string).collect())
}

/// Compound `c` worded for the pane, `opened` being the chart on screen, `claim_actor` the
/// who's-here claim's actor ([`covers_of`]), `marks` the moves' marks on the charts read
/// (`compound_marks` picks this compound's) and `exceptions` their exception marks
/// (`compound_exceptions` picks this compound's), dated against `today` in zone `tz`. Pure.
pub(crate) fn compound_view<Tz: TimeZone>(
    c: &CompoundNote,
    opened: Uuid,
    claim_actor: Option<&str>,
    marks: &[Mark],
    exceptions: &[ExceptionMark],
    tz: &Tz,
    today: NaiveDate,
) -> CompoundView
where
    Tz::Offset: std::fmt::Display,
{
    let views: Vec<NoteRowView> = c
        .parts()
        .iter()
        .map(|p| note_row_view(p, tz, today))
        .collect();
    let n = views.len();
    let lead = if c.is_orphan() { ORPHAN_LEAD } else { "" };
    // `compounds` never makes an empty compound: `views[0]` is the root.
    let byline = format!("{lead}{}", views[0].byline);
    let byline_spoken = format!("{lead}{}", views[0].byline_spoken);
    let when = views[0].when.clone();
    let adds_line = adding_to_shown(&c.parts()[0], &when, tz, today);
    let text = c
        .parts()
        .iter()
        .map(|p| p.text.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    let segments = segments(c.parts(), lead, tz);
    let state = compound_state(c.parts());
    let (trouble, trouble_spoken) = trouble(c.parts(), &views, &state).unzip();
    let (covers_line, covers) = covers_of(c, &views, claim_actor, tz, today);
    let ids: Vec<Uuid> = c.parts().iter().map(|p| p.event_id).collect();
    let moves = compound_marks(&ids, marks, tz, today);
    let exceptions = compound_exceptions(&ids, exceptions, tz, today);
    CompoundView {
        root_event_id: c.root().to_string(),
        text,
        byline,
        byline_spoken,
        when,
        state: state_words(&state),
        parts_label: Some(format!("{n} part{}", if n == 1 { "" } else { "s" })),
        parts: views,
        segments,
        trouble,
        trouble_spoken,
        can_add: c.chart() == opened,
        adds_line,
        can_sign_off: needs_sign_off(c.parts()),
        shown_parts: c.parts().iter().map(|p| p.event_id.to_string()).collect(),
        covers_line,
        covers,
        can_review: claim_actor.is_some_and(|a| can_review(c.parts(), a)),
        can_move: moves.move_waiting.is_none() && exceptions.moved_here_uncounted.is_none(),
        moved_here: moves.moved_here,
        move_waiting: moves.move_waiting,
        move_declined: exceptions.move_declined,
        move_returned: exceptions.move_returned,
        moved_here_uncounted: exceptions.moved_here_uncounted,
    }
}

/// The "Adding to…" line for a draft adding to the note whose root is `root` and whose words say
/// it applies `when`. A stated time names the note: "Adding to the note of 3 Nov 03:00 (stated)".
/// With none stated, `when` would read "no stated time · writing began …" — run into the draft's
/// own "started …" and alike for every unstated note — so the line names when its writing began
/// instead: "Adding to the note begun 3 Nov 02:00". Pure.
fn adding_to_shown<Tz: TimeZone>(root: &NoteRow, when: &str, tz: &Tz, today: NaiveDate) -> String
where
    Tz::Offset: std::fmt::Display,
{
    if root.effective_basis == "stated" {
        format!("Adding to the note of {when}")
    } else {
        format!(
            "Adding to the note begun {}",
            instant(root.recording_started, tz, today)
        )
    }
}

/// The note's face: each part's "author, time and date" line, and its trouble (`notes_face.rs`).
#[path = "notes_face.rs"]
pub(crate) mod face;

#[cfg(test)]
#[path = "notes_compound_tests.rs"]
mod tests;
