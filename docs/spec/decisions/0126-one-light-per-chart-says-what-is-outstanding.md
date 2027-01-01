# ADR-0126 — One light per chart says what is outstanding

- **Status:** Accepted
- **Date:** 2027-01-01
- **Spec version at acceptance:** 0.128
- **Builds:** [ADR-0118](0118-reattribution-moves-whole-statements-by-overlay.md) slice 5's fourth PR (5c-1), on the
  reads of [ADR-0123](0123-the-window-moves-a-note.md) and
  [ADR-0125](0125-the-marks-say-who-countersigned-and-what-was-undone.md).
- **Supersedes in part:**
  - ADR-0123 decisions 7 and 8, as to the window: where a move is withdrawn, which moves can be withdrawn there,
    where a mark is shown and in what words, and that it is read in the notes' own snapshot (what is shown is now
    read in the status's; the notes' still reads what a move holds, for *Move*). With them go the calls that repeat
    them: plan calls 4 and 5 and build call 8.
  - ADR-0125 decision 7 (where the exception marks are shown, and that a failed read of them fails the notes pane),
    decision 8's words, and decision 9 (how the notes pane draws them). Of its calls, as to the window: the
    maintainer's choice 1 (a mark on the note, or a line beside the notes), design calls 1 (*since WHEN*), 7 (a line
    beside the notes for the new kinds only), 9 (the bare time after *Filed by*) and 13 (an uncounted mark names no
    remedy), and design call 4 and plan call 3 as to the move's id, which a taken-back item now shows.
  - ADR-0124 decision 4's word *filed* in a tray row, now *recorded here*.

  What those three records decided about the database stands unchanged.
- **Design:**
  [`superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md`](../../superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md),
  section *5c-1: the status light* (maintainer-approved 2026-12-31), plan
  [`superpowers/plans/2026-12-31-reattribution-slice-5c1-status-light.md`](../../superpowers/plans/2026-12-31-reattribution-slice-5c1-status-light.md).
  Built in PR #1488. No database change: `SCHEMA_GENERATION` and the window floor stay 98.
- **Issues:** [#1302](https://github.com/cairn-ehr/cairn-ehr/issues/1302) (tracking),
  [#1311](https://github.com/cairn-ehr/cairn-ehr/issues/1311),
  [#1293](https://github.com/cairn-ehr/cairn-ehr/issues/1293),
  [#1402](https://github.com/cairn-ehr/cairn-ehr/issues/1402),
  [#1490](https://github.com/cairn-ehr/cairn-ehr/issues/1490),
  [#1491](https://github.com/cairn-ehr/cairn-ehr/issues/1491) (what the slice's reviews left open).

## Context

After slice 5b-2 every move left marks: sentences on the note, and lists of lines beside the notes. Three things
were wrong with that.

- The marks stood in the middle of clinical text. A reader of a note read who filed a move, when, and why, among the
  note's own words. Extending that to allergies and medications would have put it in all three panes.
- A mark about an allergy or a medication line had no row in the notes pane. Some became a line under the notes; an
  arrival, or a move waiting to leave this chart, was not shown at all (#1293).
- Nothing said, in one place, whether anything on a chart was waiting for somebody.

On 2026-12-31 the maintainer ruled (the third ruling in the design's 5c section): **administrative status leaves the
clinical display.** One small light per chart says whether anything is outstanding, and a press lists it.

A **move** is a signed `identity.reattribute.asserted` event. It moves a **statement** (a whole note, allergy line
or medication line) from one chart to another. A move is **uncounted** when it is in effect on this node although
the node holds no second signature that counts for it (ADR-0125).

## Decision

1. **One light per chart, never by colour alone.** It is a button at the right-hand corner of the dashboard's pinned
   patient head. Shape, count and spoken name say the same thing. The first state that applies wins, in the table's
   order.

   | State | Drawn | When |
   |---|---|---|
   | Not known | ■ and *?* | the read failed, or a link of this record is in doubt |
   | Red | ■ and the count | an entry here may be another patient's (a move of it waits, or it arrived uncounted); an entry left uncounted; an allergy line, or a statement whose kind this node cannot tell, waits to arrive |
   | Amber | ▲ and the count | anything else waits to arrive; a note's signatures are not all well; a note here cannot be read; a move was declined, or countersigned and then withdrawn, in the last 7 days |
   | Green | ○ | none of these |

   Before the first answer it is ◌ and *…*.

   Red means that what is on the chart may be wrong, or that something may be missing from it which changes
   treatment. Amber means that somebody owes an act, or should know of one. The count is of red and amber items
   together. Spoken: *Record status: 2 things need attention*, *… nothing outstanding*, *… could not be read*, *…
   being read*.

2. **What was not read is never green.** A failed read replaces the last answer: its items and its tags go, and the
   light shows *?*. When a link of the record is in doubt, the marks and notes are read for the opened chart alone
   (as the notes pane does). The light then shows *?* even when that chart has nothing outstanding, and the panel
   says the linked charts were not looked at; what the opened chart itself holds is still listed. A note this node
   holds but cannot read is an amber item. A move waiting to arrive whose kind this node cannot tell is red, because
   it may be an allergy line.

3. **Seven days for what was undone.** A declined, or countersigned and then withdrawn, move asks nothing of the
   reader: it is news. Nothing records that anybody has read it, so without a limit it would light the chart for as
   long as the node marks it. After 7 days, counted by this node's clock from when it recorded the withdrawal, the
   item moves to the history. A move its own mover withdrew, with no countersignature, leaves no mark (ADR-0125).

4. **The panel lists each thing with what settles it.** *Needs attention* holds red items, then amber, newest first
   within each; unreadable notes come last. *What moved* is the history: what arrived, what left, and what was
   undone more than 7 days ago. It never lights the light. Each mark is one item, for a statement of any kind, which
   ends #1293's gap. An item is its sentence and, where it has them: who may settle it, when somebody else must; the
   mover's reason; the move's id; and its buttons, *Withdraw the move*, and *Go to the entry* or *Go to the note*,
   shown while a row on screen holds it. A note is one item however many of its parts are in trouble.

5. **A move that waits is not in effect, so the chart it waits to enter learns only the kind.** What it carries is
   another patient's until a second person agrees. The item and the alert name no allergen or other content, say
   that it is *An allergy line*, and carry no reason, because the reason is free text and could name the content or
   the other patient. Whoever needs the content of a waiting allergy line opens the move in the front door's tray.
   The chart a statement was taken back from is not told the reason either (ADR-0125).

6. **The panes keep one short tag.** A note or an allergy line that may be another patient's carries *may be another
   patient's*, a button that opens the panel at its item. A reader must meet that where the entry is read. One
   function (`holding`) picks the marks for the tags and for the notes pane's *Move*, so a tagged note offers no
   *Move*. Each allergy row lists every event its words show, its older versions included (`shown_ids`); the tags
   and the countersigner's tray use that one list. A move never holds up the notes: when the marks cannot be read,
   or not within a few seconds, the notes are drawn and none offers *Move*.

7. **What affects treatment is also in the dashboard's alerts**, without a press: *An allergy line is waiting to be
   moved here from another patient's chart*, while one waits to arrive, and *Whether an entry here may be another
   patient's could not be read*, when the status read failed. A waiting "none known" statement raises no alert. A
   link in doubt raises none of its own: it has its warning on the page already.

8. **One read, in one snapshot.** One command, `record_status`, reads the marks, the exception marks, the notes, the
   doubt and the node's clock in one read-only snapshot. Read one after another, a move declined in between could be
   missing from both: not yet among the exception marks, and no longer among the waiting ones. The light would then
   say green. It is read whenever the notes are read (the chart is opened, *Read this chart again* is pressed, an
   act ends by reading the chart again) and after an allergy act. The notes, the allergies and the medications are
   asked for first: the window has one connection to the node, and clinical content comes before this. The last
   answer stays up until the next one arrives.

9. **Withdraw works for a statement of any kind, and also for an uncounted arrival.** The command takes a move that
   waits on this chart, or one that arrived here uncounted, and no other. The panel offers the first to everybody
   and the second to the move's own mover (#1311 ruling 3), compared by person, so a mover with a new key is still
   the mover; the floor (db/094) decides who may sign. An uncounted arrival is refused, before the key is asked for,
   when anything was added to the statement since: the withdrawal sends back only what the move named. A dose given
   since would stay here without its order, and the order would read as not given on the other chart. It is refused
   too when the node cannot read the statement, and while somebody's unsigned work on this chart, or on a chart
   linked to it (one whose link is in doubt included), refers to it. Left behind, that work could never be signed.
   For an addition to a note: *Someone is still writing an addition to it, on this chart or one linked to it.
   Withdrawing would leave that behind. Ask them to discard it: once it is signed, the move cannot be withdrawn
   here.* For a medication line set aside beside the one that arrived, or restoring one of its versions: *Someone is
   still writing a medication line that refers to it, on this chart or one linked to it. Withdrawing would leave
   that behind. Ask them to remove it: once it is signed, the move cannot be withdrawn here.* Signing is no way out,
   because what is signed is then part of the statement and the withdrawal is refused for that. A waiting move is
   never refused for any of this: nothing leaves the chart.

   On an uncounted arrival, everybody but the mover reads *It can be withdrawn by A, when named under "Who's here?",
   or by somebody who may countersign, at the front door under "Moves waiting for a second signature".* The words
   about *Who's here?* are left out when this node cannot name the mover.

10. **The panel is not a dialog.** A press elsewhere does not close it, because the passphrase for *Withdraw the
    move* is typed in the signer strip, outside it. The light, Escape while the focus is on the light or in the
    panel, a *Go to* and leaving the chart close it. *Withdraw* is down while a note is open in the editor, and one
    act runs at a time.

11. **The words** (#1311 rulings 1, 2 and 7). A node can vouch only for when it recorded a move, so every sentence
    says *recorded here WHEN*; the tray's rows do too. `KIND` is *A note*, *An allergy line*, *A "none known"
    allergy statement* (new: "an allergy line" would say the opposite), *A medication line*, *A demographic entry*
    or *A record* (a mix, or a kind this node cannot tell). The mover's reason follows on a line of its own after
    *Why:*, never inside a sentence.

    | Item | Sentence |
    |---|---|
    | Arrived | *KIND was moved here from another patient's chart by A, recorded here WHEN.* |
    | Left | *KIND was moved to another patient's chart by A, recorded here WHEN.* |
    | Either, countersigned | *… by A, recorded here WHEN; countersigned by B. Both signatures were recorded here by WHEN₂.* |
    | Waiting here | *KIND is waiting for a second signature before it moves to another patient's chart. Filed by A, recorded here WHEN.* |
    | Waiting to arrive | *KIND is waiting to be moved here from another patient's chart. Filed by A, recorded here WHEN.* |
    | Declined | *KIND was not moved to another patient's chart: the move was declined by B (recorded here WHEN). Filed by A, recorded here WHEN.* |
    | Returned | *KIND was not moved to another patient's chart: the move was countersigned by B (recorded here WHEN) and withdrawn by C (recorded here WHEN). A withdrawal overrides a countersignature. It may have been readable on the other chart in between. Filed by A, recorded here WHEN.* |
    | Taken back | *A move of KIND to this chart was withdrawn: it was countersigned by B (recorded here WHEN) and withdrawn by C (recorded here WHEN). A withdrawal overrides a countersignature. It may have been readable here in between.* |
    | Arrived uncounted | *KIND was moved here from another patient's chart by A, recorded here WHEN. This node holds no second signature that counts for this move, so it may be returned to the other chart.* |
    | Left uncounted | *KIND was moved to another patient's chart by A, recorded here WHEN. This node holds no second signature that counts for this move, so it may be returned to this chart.* |

    ADR-0125's clauses for a countersign that does not count are unchanged. Ruling 7 replaces *On this chart since
    WHEN₂*: the node knows when it had both signatures, not since when the entry has been on the chart.

## Calls made, for the maintainer to check

**In the plan:**

1. Before the first answer the light is a dotted circle, neither green nor red.
2. "Only the mover" is asked per person, not per key.
3. Everybody but the mover of an uncounted arrival reads who can withdraw it, in one sentence led by *It can be
   withdrawn by*. The build made it longer (build call 8).
4. When the marks cannot be read the notes are still drawn, and offer no *Move*.
5. When the node cannot tell whether an uncounted arrival has grown, *Withdraw* is refused.
6. A note's item names it by the writer and time of its first part, in the words a screen reader hears.
7. The panel stays open when the clinician presses elsewhere.

**During the build:**

1. What waits to arrive shows no *Why:*. The design gave every item its reason.
2. *Go to the entry* closes the panel: at 1000×720 the panel covered the entry it led to.
3. The panel opens below the whole pinned head, so the patient's name stays in sight while a button is pressed.
4. Several allergy lines waiting to arrive give one alert, which opens the newest. Once that one is settled, the
   alert for the next is announced again, as if another had arrived (#1491).
5. The two alerts stand first in the alerts list. At 1000×720 less than half of the sentence shows without scrolling
   (*An allergy line is waiting to*), and other alerts need a scroll. In a window too narrow for three columns the
   alerts are a scroll down the page; the light is not.
6. A *Withdraw* outcome is said in the panel and in the line at the bottom of the window, so a screen reader may say
   it twice. In the panel it stays until the next *Withdraw* or until the panel closes.
7. When a *Withdraw* of an uncounted arrival may or may not have been recorded, the message says *The chart shows
   whether the entry is still here.*
8. The sentence for everybody but the mover of an uncounted arrival is longer than the approved one (decision 9). A
   mover who had not named themselves under *Who's here?* read their own name and saw no button. It now says what to
   do, and where somebody else can settle it.
9. *Withdraw* of an uncounted arrival is refused while somebody has an addition to it open. The design named only
   what had been added. The refusal asks for a discard, which only the writer can make.
10. The same for an unsigned medication line that refers to the one that arrived.

## Paper parity (§1.2)

The paper counterpart is the ward clerk's coloured flag on the spine of the folder, with the slips and unsigned
sheets behind it. Paper takes N = 2 acts (see the flag, turn to the flagged sheet); the architecture forces M = 1
(one read) and the window takes K = 1 (press the light). The budget is 5 s or less from opening the chart to naming
what is outstanding, with nothing to read when the light is green. A human measures it in RUNBOOK §47.

One thing now takes more. ADR-0125 claimed 0 acts to read that a note was moved here or had left; it now takes one
press, and the light does not ask for it, because a finished move is history. That is the price of the maintainer's
ruling. The entry that may still be another patient's keeps its tag and takes none.

## Consequences

- **Built:** `cairn-gui-tauri`'s `record_status/` (the read, the states, the items, the tags, the alert),
  `reattribution/withdraw.rs`, one sentence function each in `marks_view.rs` and `exception_view.rs`, `shown_ids` in
  `allergy_pane.rs`, `src-ui/record_status.js`; in `cairn-node`, `mover_key` on the exception marks and
  `StatementKind::AllergyNone`. The marks, the slips and their lists left the notes pane. The tests that hold each
  rule are named in [`durable-rules.md`](../../developers/durable-rules.md).
- **Not guaranteed:**
  - **Green covers moves and note signatures, and no more.** An unsigned medication line, an unfinished draft, a
    possible duplicate chart and every other warning have their own places and are not counted, although the light
    says *nothing outstanding*.
  - **The status is as old as its last read.** Time passing, a peer's event arriving and opening the panel do not
    read it again. Nor do giving or striking a stat dose, settling a set-aside version or signing medication lines
    when they succeed. A move that reached the node after the chart was opened shows on the next read.
  - **A withdraw can still leave something behind (#1490).** The check does not see an addition this node holds but
    cannot open, a medication line reconciled with another since, or anything recorded, or begun, between the check
    and the signature. A check in the node's own door would close those. It also does not see what was recorded, or
    is being written, on this chart at another node and has not reached this one, or words typed at a terminal that
    has not saved them yet, and no check in this node's door could. If what is left behind is a dose, the order goes
    back alone, reads as not given, and could be given again. A countersigner's *Decline* in the tray and the
    command line make none of *Withdraw*'s checks, and the panel sends people to that tray.
  - **A sensitivity grade given to a medication thread does not go with the line (#1492).** It stays on the chart it
    was signed on, so a line that is moved, or withdrawn back, can lose that protection on the other chart.
  - **Medication lines have no tag, and their items no *Go to*, until 5c-2.** Their moves are listed and counted. A
    reader of the medication list alone is not told that a line may be another patient's, except by the light.
  - ***Withdraw the move* can look live and do nothing.** While an act started elsewhere in the window is in flight,
    the button may not yet be down; a press then does nothing and says nothing (#1491).
  - **The one-line allergy strip has no tag.** It names an allergy that may be another patient's like any other; the
    tag is on the row in the Allergies tab.
  - **An allergy whose kind the node cannot tell raises no alert.** A move can arrive before the events it names.
    While it waits to arrive the light is red, but the alert is for what is known to be an allergy line.
  - **The allergen must be looked up.** The clinician learns that an allergy is waiting, not which, and finds it in
    the front door's tray. The floor still sends the waiting move's reason to any window (db/097); only this window
    withholds it.
  - **7 days are this node's.** After a restore or a catch-up from a peer, an old undone move is recorded anew and
    is amber again.
  - **Three sentences can be false**, each after a move made at another node or by an older build. A waiting move
    whose entry another move already took says *KIND is waiting*, and its withdrawal says *KIND stays on this
    chart*. When two moves took one entry here and one of them is uncounted, withdrawing that one says *has gone
    back to the other chart* although the entry stays. Both were found by reading the code; no test builds them. The
    third is ADR-0125's *was not moved* for an older build's move that had taken effect (#1311 ruling 4).
  - ***It can be withdrawn by A* can be false too**, and so can A's own button. The panel does not look at what
    *Withdraw* refuses for: A presses, and reads why. After a restore, a mover the vault does not hold yet is named
    but cannot be picked under *Who's here?*. The front door's tray stays open to a countersigner.
  - **While a link is in doubt, a linked chart's allergy lines wear no tag.** The allergies pane still draws them, each
    saying that the link is in doubt, but the linked chart's marks are not read (decision 2). The light shows *?*.
  - **A missing *Move* can go unexplained.** When only the notes' own read of the marks fails, no note offers *Move*
    and nothing says why; the fault is in the program's log.
  - **The tag and the row are two reads.** They can disagree while only one has answered, and, when a move arrives
    or is settled between the two, until the chart is read again: a note can then wear the tag and offer *Move*,
    which the floor refuses. If a re-read of the notes fails, the old notes stay on screen (#1311).
  - **No test races a move against the read.** A test reads the source and fails if a read leaves the one snapshot;
    none declines a move between two of its reads.
  - **Nobody has used the real window.** The page was walked in headless Chromium and WebKit against a stubbed node.
    The stopwatch, a screen reader and the system's own Tab order are RUNBOOK §47.
- **Cost:** the status read is about one more whole read of the notes each time a chart is read. Measured once on a
  fast laptop in a debug build: 6 ms at about 100 notes, 19 ms at about 500. A Raspberry Pi was not measured. The
  reads of the marks grow with the node's moves (#1298).
- **#1311:** rulings 1, 2, 3 and 7 are settled here. Rulings 4, 5 and 6 (*not moved* after an older build's move;
  *no second signature that counts* in a state no door reaches; the tray's *has changed*) stay open.
- **Next:** 5c-2, moving an allergy line and a medication line from the window
  ([#1302](https://github.com/cairn-ehr/cairn-ehr/issues/1302)).
