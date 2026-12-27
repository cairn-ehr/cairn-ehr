//! The note pane's views, built by pure functions: the signed notes, and each open draft as
//! every writer's part, each under its writer's claimed name, with which part (if any) this
//! terminal's current writer may edit (sign-in slice 3b-1).
//!
//! The rule the floor enforces, mirrored here so the editor opens on the right text: a writer
//! writes only the TAIL part, and only when it is theirs; otherwise their save appends a new
//! part. So only the tail can be `editable`, and only when the draft is held here and the tail's
//! writer is the current claim — a named person by staff id, or "Don't know" on an unknown tail
//! (ruling M3: two unknown writers share it, since the floor cannot tell them apart; the editor
//! must show its text, or an empty editor would REPLACE it on the next save). Pure functions.
use super::commit::due_words;
use super::compound::{compound_view, CompoundView};
use super::time::datetime_local;
use crate::reattribution::exception_view::exception_lines;
use crate::reattribution::marks_view::{move_marks_view, MoveMarksView};
use crate::whos_here::{claim_view, claimed_name, Claim, ClaimView};
use cairn_node::note::compound::compounds;
use cairn_node::note::draft::{DraftPart, NoteDraft};
use cairn_node::note::read::{DiscardMarker, NoteRow, PatientNoteList};
use cairn_node::note::view::{instant, part_byline, time_words};
use cairn_node::reattribution_exception_marks::ExceptionMark;
use cairn_node::reattribution_marks::Mark;
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// One signed note, as the pane shows it.
#[derive(Debug, serde::Serialize)]
pub struct NoteRowView {
    pub event_id: String,
    /// The text exactly as its writer typed it. The webview sets it as `textContent`.
    pub text: String,
    /// Who signed it, graded (`view::part_byline`): "signed by …", a claim, or writer not known,
    /// headed by who typed it when that is not the signer ("written by ?Nurse A", "writer not
    /// known", …), then who vouched for it since ("· co-signed by Dr Zed", slice 3c-2).
    pub byline: String,
    /// The byline as a screen reader should say it: "written by unverified Nurse A · …" (#973).
    pub byline_spoken: String,
    /// When it applies (`view::time_words`): a stated time, or when writing began.
    pub when: String,
}

/// What the note pane shows for the chart on screen.
#[derive(Debug, serde::Serialize)]
pub struct NotePane {
    /// The notes, each with all its later parts as ONE note (`notes_compound.rs`), newest first.
    pub notes: Vec<CompoundView>,
    /// Said when notes are not shown: on a linked chart, because a link is in doubt; or held by the
    /// node but not readable or in a format it cannot check (`UnshownNotes::sentence`, #959).
    pub withheld_sentence: Option<String>,
    /// Said while this terminal's id is kept for this session only: drafts written here now will
    /// not reopen here on their own after a restart (`AppState::terminal_notice`, #961). Set by
    /// `note_list`, from the window's state; `note_pane` never knows it.
    pub terminal_notice: Option<String>,
    pub drafts: Vec<DraftView>,
    /// Discarded drafts, newest first: a marker BESIDE the notes, never among them (slice 3b-2b).
    pub discards: Vec<DiscardView>,
    /// The claim the `editable` flags were chosen for: the window's editor captures ITS staff id
    /// as the writer, so the part it opens on and the writer it saves as cannot diverge.
    pub claim: ClaimView,
    /// The marks of moves that sit beside the notes: slips, statements waiting to arrive, and the
    /// exception marks no shown note holds (slice 5b-2).
    pub moves: MoveMarksView,
}

/// The read as the pane shows it, at `now` in zone `tz`, the editable part chosen for
/// `claim`; `claim_actor`: that claim's actor, read beside the notes (`None` with no named claim
/// or one this node cannot place), for the "also covers" line (`compound::covers_of`); `opened`:
/// the chart on screen (only its notes can be added to); `failed`: the drafts whose last commit
/// by the node's terminal service failed; `marks`: the moves' marks on the charts read
/// (`reattribution::marks_view`); `exceptions`: their exception marks, each placed on the note
/// holding any of its events or beside the notes (`reattribution::exception_view`); and `now` the
/// database's clock (`commit::due_words`). Pure.
#[allow(clippy::too_many_arguments)] // each is one independent input of the pane's words
pub(crate) fn note_pane<Tz: TimeZone>(
    list: PatientNoteList,
    opened: Uuid,
    terminal: Option<&str>,
    claim: &Claim,
    claim_actor: Option<&str>,
    failed: &HashSet<Uuid>,
    marks: &[Mark],
    exceptions: &[ExceptionMark],
    now: DateTime<Utc>,
    tz: &Tz,
) -> NotePane
where
    Tz::Offset: std::fmt::Display,
{
    let today = now.with_timezone(tz).date_naive();
    let said: Vec<String> = [
        withheld_words(list.withheld_on_linked, list.discards_withheld_on_linked),
        list.unshown.sentence(),
    ]
    .into_iter()
    .flatten()
    .collect();
    let withheld_sentence = (!said.is_empty()).then(|| said.join(" "));
    let grouped = compounds(list.notes);
    let notes: Vec<CompoundView> = grouped
        .iter()
        .map(|c| compound_view(c, opened, claim_actor, marks, exceptions, tz, today))
        .collect();
    // Every shown part's id → its compound's view, whose "Adding to…" and "also covers" lines a
    // draft adding to it repeats (any part, not only the root: a link judgement can show the
    // root of a note an addendum's orphan target was part of).
    let shown: HashMap<Uuid, &CompoundView> = grouped
        .iter()
        .zip(&notes)
        .flat_map(|(c, v)| c.parts().iter().map(move |p| (p.event_id, v)))
        .collect();
    let drafts = list
        .drafts
        .iter()
        .map(|d| {
            let failed = failed.contains(&d.draft_id);
            draft_view(d, terminal, claim, failed, now, tz, today, &shown)
        })
        .collect();
    // An exception mark a shown note draws (`compound_view`) is never repeated beside the notes.
    let parts: Vec<Vec<Uuid>> = grouped
        .iter()
        .map(|c| c.parts().iter().map(|p| p.event_id).collect())
        .collect();
    let beside = exception_lines(exceptions, &parts, tz, today);
    NotePane {
        notes,
        withheld_sentence,
        terminal_notice: None,
        drafts,
        discards: list
            .discards
            .iter()
            .map(|m| discard_view(m, tz, today))
            .collect(),
        claim: claim_view(claim),
        moves: MoveMarksView {
            exceptions: beside,
            ..move_marks_view(marks, tz, today)
        },
    }
}

/// What the pane says when charts of the set are held back because a link is in doubt: `notes`
/// held-back notes and `discards` held-back discard markers. `None` when nothing is held back.
/// The notes sentence is unchanged when no marker is held back; markers alone get the same
/// sentence led by their own count. Pure.
fn withheld_words(notes: usize, discards: usize) -> Option<String> {
    if notes == 0 && discards == 0 {
        return None;
    }
    let lead = if notes > 0 {
        format!("{notes} note(s)")
    } else {
        format!("{discards} discarded draft(s)")
    };
    let mut words = format!(
        "{lead} on this patient's linked charts are not shown: a link in this record is in \
         doubt, so the node cannot yet vouch that they are this patient's. They are shown \
         once a clinician has judged the record's links (\"How these charts are linked\")."
    );
    if notes > 0 && discards > 0 {
        words.push_str(&format!(
            " {discards} discarded draft(s) on those charts are held back for the same reason."
        ));
    }
    Some(words)
}

/// One discarded draft, as the pane lists it: a one-line summary and the text it held.
#[derive(Debug, serde::Serialize)]
pub struct DiscardView {
    pub event_id: String,
    /// "Draft discarded by Nurse A · 3 Nov 03:40".
    pub summary: String,
    pub parts: Vec<DiscardPartView>,
}

/// One part of a discarded draft.
#[derive(Debug, serde::Serialize)]
pub struct DiscardPartView {
    /// "Part 1, written by Nurse A · started 3 Nov 03:12", or "Part 2, writer not known · …".
    pub heading: String,
    /// The text exactly as typed; the webview sets it as `textContent`.
    pub text: String,
}

/// The name a marker uses for a discarder the node cannot name.
const UNNAMED: &str = "someone this node cannot name";

/// One marker's words, dated against `today` in zone `tz`. A part the discarder wrote is
/// headed with the discarder's name (the rule lets only the discarder's own parts be discarded,
/// so "written by" is the discarder); any other part says its writer is not known. Pure.
pub(crate) fn discard_view<Tz: TimeZone>(
    m: &DiscardMarker,
    tz: &Tz,
    today: NaiveDate,
) -> DiscardView
where
    Tz::Offset: std::fmt::Display,
{
    let name = m.discarder.as_deref().unwrap_or(UNNAMED);
    DiscardView {
        event_id: m.event_id.to_string(),
        summary: format!(
            "Draft discarded by {name} · {}",
            instant(m.discarded_at, tz, today)
        ),
        parts: m
            .parts
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let writer = if p.by_discarder {
                    format!("written by {name}")
                } else {
                    "writer not known".to_string()
                };
                DiscardPartView {
                    heading: format!(
                        "Part {}, {writer} · started {}",
                        i + 1,
                        instant(p.recording_started, tz, today)
                    ),
                    text: p.text.clone(),
                }
            })
            .collect(),
    }
}

/// One note's words, dated against `today`. Pure.
pub(crate) fn note_row_view<Tz: TimeZone>(note: &NoteRow, tz: &Tz, today: NaiveDate) -> NoteRowView
where
    Tz::Offset: std::fmt::Display,
{
    let byline = part_byline(note);
    NoteRowView {
        event_id: note.event_id.to_string(),
        text: note.text.clone(),
        byline: byline.shown,
        byline_spoken: byline.spoken,
        when: time_words(
            &note.effective_basis,
            note.t_effective,
            note.recording_started,
            tz,
            today,
        ),
    }
}

/// One writer's part of an open draft.
#[derive(Debug, serde::Serialize)]
pub struct PartView {
    /// "?Nurse A", or "writer not known" (`whos_here::claimed_name`).
    pub writer_shown: String,
    /// "unverified Nurse A": the accessible name, so the `?` is heard, not just seen.
    pub writer_spoken: String,
    /// The RAW text as typed; the webview sets it as `textContent`.
    pub text: String,
    /// The writer's stated time as the `datetime-local` field holds it (`2026-11-03T03:00`, this
    /// machine's zone; with seconds when it has them), `None` when none was stated.
    pub stated_time: Option<String>,
    /// "started 03:12 · last typed 03:40".
    pub words: String,
    /// Whether the editor opens on this part (see the module doc).
    pub editable: bool,
}

/// One open draft on the chart. (`Default` only so a drift guard's literal may leave fields out.)
#[derive(Debug, Default, serde::Serialize)]
pub struct DraftView {
    pub draft_id: String,
    /// Whether the draft is held by THIS terminal — the only place it may be edited.
    pub here: bool,
    /// "unsigned draft · started 03:12 · last typed 03:40", plus where it is being written, and
    /// when it goes into the record unsigned (`commit::due_words`).
    pub words: String,
    /// Its parts in writing order.
    pub parts: Vec<PartView>,
    /// The note this draft adds to (its root's event id), exactly as the node holds it; `None`
    /// for a new note. The webview sends it back with every save, Sign and Discard.
    pub addendum_to: Option<String>,
    /// What an addendum draft adds to, as its own line in the drafts list and above the editor
    /// (`adding_to_line`); `None` for a new note's draft.
    pub adding_to: Option<String>,
    /// The line below `adding_to`: what this addendum's signature also covers of the who's-here
    /// claim's own unsigned parts — its note's `CompoundView::covers_line`, the same words "Add
    /// to this note" opened with. `None` for a new note, a note not shown, or nothing covered.
    pub covers_line: Option<String>,
    /// Those parts' ids (`CompoundView::covers`): what Sign sends as `also_vouches`.
    pub covers: Vec<String>,
}

/// Is `part` the current claim's? A named writer by staff id (both normalised by the vault), or an
/// unknown writer for "Don't know". Nobody asked owns no part.
fn is_claims(part: &DraftPart, claim: &Claim) -> bool {
    match claim {
        Claim::NotAsked => false,
        Claim::Unknown => part.writer.is_none(),
        Claim::Named { staff_id, .. } => part.writer.as_deref() == Some(staff_id.as_str()),
    }
}

/// A draft's "Adding to…" line, from `shown` (every part the pane shows → its note's view, whose
/// `CompoundView::adds_line` it is); `None` for a new note's draft. "Adding to a note not shown here"
/// when its target is not among the shown parts. That is never a doubted link's withholding: a
/// draft's target must be a note this node shows on the draft's own chart when its header is made
/// (db/070's door), and a chart's own notes are never withheld. It is the honest fallback when
/// the target left the projection after the header was made (an erasure deletes its
/// `clinical_note` row, db/037) or for a header no door made, never a guess at which note it
/// was. Pure.
fn adding_to_line(
    addendum_to: Option<Uuid>,
    shown: &HashMap<Uuid, &CompoundView>,
) -> Option<String> {
    addendum_to.map(|target| {
        shown
            .get(&target)
            .map(|v| v.adds_line.clone())
            .unwrap_or_else(|| "Adding to a note not shown here".to_string())
    })
}

/// One draft's words, its parts, and which part the current claim may edit. `failed`: the node's
/// terminal service's last commit of it failed; `now`: the database's clock, for how long it has
/// been overdue (`commit::due_words`); `shown`: every note part the pane shows → its note's view
/// (`adding_to_line`, and the "also covers" line it repeats).
#[allow(clippy::too_many_arguments)] // each is one independent input of the draft's words
pub(crate) fn draft_view<Tz: TimeZone>(
    draft: &NoteDraft,
    terminal: Option<&str>,
    claim: &Claim,
    failed: bool,
    now: DateTime<Utc>,
    tz: &Tz,
    today: NaiveDate,
    shown: &HashMap<Uuid, &CompoundView>,
) -> DraftView
where
    Tz::Offset: std::fmt::Display,
{
    // `None`: this terminal's id is not read yet, so no draft can be known to be this one's.
    let here = terminal == Some(draft.terminal_id.as_str());
    let mut words = format!(
        "unsigned draft · started {} · last typed {}",
        instant(draft.recording_started, tz, today),
        instant(draft.last_keystroke, tz, today)
    );
    if !here {
        words.push_str(" · being written at another terminal");
    }
    words.push_str(" · ");
    words.push_str(&due_words(
        draft.due,
        draft.overdue,
        draft.stuck,
        failed,
        now,
        tz,
        today,
    ));
    // The note this draft adds to, when the pane shows it: its "also covers" words are this draft's.
    let target = draft.addendum_to.and_then(|t| shown.get(&t).copied());
    let tail = draft.parts.len().saturating_sub(1);
    let parts = draft
        .parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let name = claimed_name(p.writer_name.as_deref());
            PartView {
                writer_shown: name.shown,
                writer_spoken: name.spoken,
                text: p.narrative.clone(),
                stated_time: p.stated_time.map(|t| datetime_local(t, tz)),
                words: format!(
                    "started {} · last typed {}",
                    instant(p.recording_started, tz, today),
                    instant(p.last_keystroke, tz, today)
                ),
                editable: here && i == tail && is_claims(p, claim),
            }
        })
        .collect();
    DraftView {
        draft_id: draft.draft_id.to_string(),
        here,
        words,
        parts,
        addendum_to: draft.addendum_to.map(|id| id.to_string()),
        adding_to: adding_to_line(draft.addendum_to, shown),
        covers_line: target.and_then(|v| v.covers_line.clone()),
        covers: target.map_or_else(Vec::new, |v| v.covers.clone()),
    }
}

/// Whether any part the on-screen text does NOT replace holds text: every part, except the tail
/// when it is `writer`'s own (the editor rewrites that one). Lets a Sign with a blank editor under
/// a written part ask for the key: the node signs it, skipping blank parts.
pub(crate) fn others_have_text(parts: &[DraftPart], writer: Option<&str>) -> bool {
    let replaced = parts
        .last()
        .filter(|tail| tail.writer.as_deref() == writer)
        .map(|tail| tail.seq);
    parts
        .iter()
        .any(|p| Some(p.seq) != replaced && !p.narrative.trim().is_empty())
}

#[cfg(test)]
#[path = "notes_parts_tests.rs"]
mod tests;
