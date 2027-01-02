# ADR-0127 — One sheet moves everything a person entered on the wrong chart

- **Status:** Accepted
- **Date:** 2027-01-01
- **Spec version at acceptance:** 0.129
- **Builds:** [ADR-0118](0118-reattribution-moves-whole-statements-by-overlay.md) slice 5's fifth PR (5c-2), on the
  doors of ADR-0118 to [ADR-0122](0122-a-medication-line-moves-as-its-restore-lineage.md) and the window of
  [ADR-0123](0123-the-window-moves-a-note.md) and [ADR-0126](0126-one-light-per-chart-says-what-is-outstanding.md).
- **Supersedes in part:**
  - ADR-0123 decision 5: the command is now `move_entries`. It takes notes, allergies, "none known" statements and
    medication lines, and refuses one that changed since it was drawn. Decision 6: an outcome's words, where it shows,
    and that it says what to check on the other chart. With them go its build calls 11 (a note that grew moves whole)
    and 13 (`#note-move-outcome`). Its destinations (decision 4) and the rest of its order of checks stand.
  - ADR-0126 decision 6, as to which rows carry the tag and *Go to*: medication lines now do too.
- **Design:**
  [`superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md`](../../superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md),
  section *5c-2: the move sheet* (maintainer-approved 2026-12-31), plan
  [`superpowers/plans/2027-01-01-reattribution-slice-5c2-move-sheet.md`](../../superpowers/plans/2027-01-01-reattribution-slice-5c2-move-sheet.md).
  Built in PR #1494: `db/099_reattribution_sheet.sql`, `SCHEMA_GENERATION` 99, window floor 99.
- **Issues:** [#1302](https://github.com/cairn-ehr/cairn-ehr/issues/1302) (tracking),
  [#1226](https://github.com/cairn-ehr/cairn-ehr/issues/1226),
  [#1219](https://github.com/cairn-ehr/cairn-ehr/issues/1219).

## Context

Until now the window moved one note at a time. An allergy or a medication line filed on the wrong chart could be moved
only at the command line. But the commonest misfile is not one note. A clinician with two charts on the go writes the
note, records the allergy and charts two medicines, all on the wrong patient, and sees it afterwards. On paper they
take their own sheets out of the folder together.

"Everything I entered here" is a dangerous phrase to compute. The chart holds the patient's own medicines, and the
clinician may have stopped one of them in the same visit, believing it was the other patient's. A rule that took along
whatever the clinician had touched would move this patient's own medicine out of their chart.

A **statement** is what one move carries: a whole note with its additions and signatures, an allergy line with its
corrections, a "none known", or a medication line with its doses and stops. An **opening** is one stretch of time for
which a chart was open at this terminal.

## Decision

1. **Two ways in, one sheet.** *Wrong chart?*, beside the patient's name, opens the sheet with the entries of one
   opening ticked. *Move to the correct patient*, on a note, an allergy line, a "none known" statement or a medication
   line, opens it with that entry ticked, whoever wrote it, and the person's other entries below it, unticked. No
   *Move* is offered on a note a move already holds, nor on an allergy or medication row of a linked chart whose link
   is in doubt.

2. **The sheet offers what the person BEGAN, not what they touched.** A statement is offered when it has a beginning
   and every beginning in it was written by the person named under *Who's here?*, in the last 24 h (the floor's own
   constant, `cairn_reattribution_window_ms()`), at this node.
   - *Written by* means the event names one of the person's keys as `authored` or `drafted`, a key they have since
     replaced included. Signing a nurse's words does not make them the doctor's entry, and a note the quarantine timer
     committed is still its writer's.
   - *A beginning* is a note that adds to nothing, an allergy that corrects nothing, a "none known", or a medication
     entry that restores nothing. An event this node cannot read begins nothing.
   - *At this node*, because a peer's old entry that arrives today was recorded here today.

   So a medicine somebody else began, and this person stopped, is never offered by *Wrong chart?*. Neither is one
   whose beginning this node cannot read, or whose beginning is on another chart.

3. **One opening is ticked: the one in which the person LAST did anything to this chart's notes, allergies or
   medications.** What they did need not be anything that can move. They may only have stopped, corrected, added to or
   signed what was there before, or typed a few words more into a note started on an earlier visit; what they wrote may
   not be signed yet, or may already have been moved away. Were any of those skipped, *Wrong chart?* would tick the
   correct entries of an earlier visit. So when nothing of that visit can move, nothing is ticked. And when what they
   last did was done in no opening this window knows (at another terminal, or in an earlier sitting), nothing is ticked
   either: an older opening is never taken in its place. The quarantine timer's commit of a note is not something its
   writer did, so it marks no opening. Each other opening is a group of its own with *Tick these*. A note is listed
   under the opening it was STARTED in, everything else under the one it was recorded in.

4. **How long ago a chart was opened is measured, never read from a clock.** An entry's time is the node's, and the
   workstation's clock may be wrong. The window keeps the start and the end of each opening as a reading of the
   workstation's steady clock, which measures, beside one of its wall clock, which shows a sleep or a set clock. It
   turns them into the node's time from the node's own "now", which the sheet's read returns. When the workstation
   slept or its clock was set since, that opening and every older one are left out. When what the person last did is
   older than every opening still known, so that it may lie in one left out, nothing is ticked and the sheet says why.
   Openings live in window memory with the sitting (ADR-0123 decision 4) and end with it.

5. **Nothing is left behind without a word.** *Stays on this chart: put right here* lists every other statement holding
   something the person wrote or signed at this node in the last 24 h, with what they did to it (*You stopped it.*), why
   it stays, and *Go to it* while a row on screen holds it. It also lists what cannot move and why: it waits to move
   already; it arrived with no second signature that counts; it is reconciled with another line; somebody is adding to
   it; part of it cannot be read here. The person's unsigned notes and medication lines on the open chart are named
   there too. Two fixed sentences stand on the sheet: *Anything you changed under Identity stays too.* and *Everyone who
   can read the other chart will be able to read these.* When this node holds allergy, medication or note events of the
   chart that it cannot read, the sheet says that part of what is moved may stay behind.

6. **What somebody else put into an entry is named under it, and moves with it.** Whether the move then needs a
   countersignature is the floor's own question, as before (db/094: who signed or vouched for each event, which is not
   who is named here; a part a nurse drafted and the mover signed is named and needs none). A line with doses recorded
   as given asks who received them, with no answer chosen (ADR-0122). Each dose is named by the time it was GIVEN, the
   time the medication list shows, not by when it was charted. Any answer but *the patient on the other chart* unticks
   the line and says what to do instead. The stop that giving a stat order signs with the dose is not said as a stop:
   nobody pressed *Stop*.

7. **Nothing is chosen that could file an entry in a chart nobody picked.** No destination is preselected, no dialog
   asks for confirmation (principle 3), and *Sign and move* stays down, saying what it waits for, until no addition to
   a note is open in the editor, a destination is picked, something is ticked, every ticked line's doses are answered
   and a reason stands.

8. **All of it is filed, or none.** One press signs one move per ticked statement and submits them in one transaction
   (`reattribution_set::move_set`) through the door that exists. Before the key is asked for, and again inside the
   transaction, each entry must still hold exactly the events it was drawn with, on a chart the panes show: the person
   signs for what they saw. If one has changed, or the floor refuses one, nothing is filed and the refusal names that
   entry. A failure that is not the floor's verdict (a lost connection, a deadlock, a time limit) files nothing either
   and names no entry: it is about the set, and naming the entry it struck would have a sound one unticked and left
   behind. What needs no countersignature moves at once, so an allergy is not held up by a dose that must wait. A
   commit with no ordinary answer is *NOT known* for the whole set (#814), and the outcome says that nothing was checked
   on the other chart. What was all or none is the filing: an entry that was filed has left the chart or waits, and the
   words say so.

9. **After the move, the window checks the medicines on the right chart.** A newly written medication line meets an
   allergy check before it is signed; a moved one does not, and neither does an allergy that arrives beside a medicine
   already there. So the medication list's own check (`allergy_check::check_list`) runs on the destination, and the
   outcome names each medicine it marks because of this move, with the list's own words, and each it could not check.
   When an allergy or a medicine of the set still waits, it says that this has not been checked. When the check cannot
   be made it says so. The window's bottom line says, without naming a patient or a drug, that the other chart must be
   looked at, because the outcome goes when the chart closes. It holds nothing up: the move is in the record before the
   check starts.

10. **The read decides nothing and hands over little.** `cairn_reattribution_sheet(charts, staff, node, entry)`
    (db/099, `STABLE`, `SECURITY DEFINER`, granted to `cairn_window` and refused to `cairn_agent`) answers only for
    statements that read now on the charts it is asked about. Of what has left those charts it gives the times at which
    the person worked on it and nothing else: a reader of this chart must not learn what moved where. Which entries to
    move is the person's press, and the move door judges each move again.

11. **The sheet stands in the page, above the tabs, not in a dialog.** The passphrase is typed in the signer strip,
    which a dialog would put out of reach. It closes with its chart, and a late answer draws nothing. While it is open
    it is read again whenever the record status is: with every read of the chart, and after every note, allergy or
    medication act that signed. After the first drawing nothing more is ticked for the clinician: an
    entry keeps the tick they left it with even if it has grown, was off the list for a while, or a read in between
    failed. An entry that was not there before comes unticked, and a line beside *Sign and move* names it until it is
    ticked. An answer about doses holds for the very same events only.

12. **A medication line that may be another patient's carries the tag of ADR-0126,** and its item offers *Go to the
    entry*. The medication list knows its rows by their threads, so the status read adds the thread of each named event.

13. **Generation 99, window floor 99.** The ledger's `old_window_misses` reads *moving allergies and medications
    entered on the wrong chart, and moving several entries with one signature*.

## Calls made, for the maintainer to check

**In the plan:**

1. The sheet never falls back to an earlier opening (decision 3). When nothing in the latest one can move, nothing is
   ticked.
2. A note belongs to the opening it was started in.
3. The 24 h is read inside the function, so the window cannot ask about a longer time; the person is named by staff id,
   not by key.
4. Opening times are measured (decision 4).
5. The sheet is in the page (decision 11).
6. An entry no pane shows (an allergy whose words this node cannot read, for one) is named by its kind and time, with
   *not shown on this chart's lists*, never left out.
7. A set can make the database stop it, or the other side. The plan said this of two sheets at once; the final review
   found that those queue on the node's clock row and never meet, and that the other side is a PEER's event: the sync
   door takes a chart's lock first and that row last, while a set holds the row and takes each chart's lock in turn.
   The side that is stopped files nothing and says so, naming no entry
   ([#1497](https://github.com/cairn-ehr/cairn-ehr/issues/1497)).

**During the build:**

1. Everything the person did counts when the opening to tick is chosen (decision 3): a stop, an addition or a signature
   on what was there before, a note of their own begun on an earlier visit included, and the last time an unsigned note
   was typed in. Opening a chart puts such a note back in the editor, so a mistaken visit may hold nothing else. The
   price: after such a visit *Wrong chart?* ticks nothing, and the earlier visit takes one press more (*Tick these*).
2. When the entry chosen by its own *Move* cannot move, it leads the *Stays* list and a line at the top says so.
3. A note open in the editor no longer holds a move up, unless it is an addition to a signed note: the node knows of an
   addition only once it is saved, so the sheet waits and says so. The *Move* under a note is offered whatever the
   editor holds.
4. What is typed but not saved yet is sent before the sheet is read, so that it is listed as staying.
5. When the outcome is *NOT known* the sheet closes: what it lists may have moved.
6. The sheet takes up to 80% of the tab pane's height and scrolls inside itself, so a row reached by *Go to it* can be
   seen under it.
7. Several doses on one line are asked about in one question: *if they were not all given to one patient, choose "not
   known"*.
8. On a medicine already on the other chart, every warning it has is named once a moved allergy has any part in them.
   Which words came from which entry is not always known, and too much is the safe error.
9. The medication table's last column is now headed *Stop, withhold or move*.
10. `move_statement` and the command line are unchanged: `cairn-node reattribute` still moves one statement.
11. What is signed on the chart while the sheet stands open comes onto it unticked, as decision 11 says: it may well be
    for this patient. So the approved sentence *Sign it first and it can move too* became *Sign it, then tick it here,
    and it can move too*, and what came unticked is named beside the press.

**In the final review of PR #1494:**

1. Nothing is ticked when what the person last did on the chart was done in no opening this window knows (decision 3).
   Before, the newest known opening they had worked in was ticked, whatever they did later elsewhere: a correct note
   written here at 09:05 was ticked for a mistake made at the next terminal at 09:10. The price is the one press of
   build call 1.
2. The timer's commit of a note is no time its writer worked on the chart (decision 3), on the sheet and among the
   times of what has left (`gone`). It used to mark the opening it fell in, though the person only read the chart then.
3. The read gained two keys before its release: `given` (when a dose was given) and `completes` (the stop a stat dose
   signs with it). Decision 6 uses both.
4. The sleep is said only when it may be why nothing is ticked (decision 4), and never for an entry pressed by its own
   *Move*. Its sentence ends *so this sheet cannot tell which entries to tick for you*: the clinician's own ticks may
   stand by then.
5. A fault that is not the floor's refusal names no entry (decision 8).
6. Signing a medication line reads the open sheet again (decision 11); before, only a note or an allergy did, and a
   line the sheet had asked to be signed first stayed behind unsaid.
7. *Something on this chart is still being signed or saved* is added to the bottom line and taken down when that act
   is done. It used to replace what the act had just reported there.

## Paper parity (§1.2)

The paper counterpart is taking one's sheets out of the wrong folder, putting them in the right one, and leaving a
signed line where they were. Paper takes N = 3 acts, however many sheets. The architecture forces M = 1: one signature,
each statement being its own signed event at no extra act. The window takes K = 1: *Wrong chart?*, pick, sign, press.
Each line with doses recorded as given adds one answer, which paper needs too. The budget is 15 s or less from the
press on *Wrong chart?* to three entries moved, with the destination in the list and nothing typed but the passphrase.
A human measures it in RUNBOOK §48.

## Consequences

- **Built:** `db/099`; `cairn_node::reattribution_sheet` (the typed read) and `reattribution_set` (the set);
  `cairn-gui-tauri`'s `openings.rs`, `reattribution/{sheet,sheet_view,sheet_words,move_entries,after_move}.rs`,
  `src-ui/move_sheet.js` and `move_sheet_to.js`; the threads in `record_status/`. The *Move* row under each note, its
  command `move_note` and `src-ui/notes_move.js` are gone. No new event type, no wire change, no door changed. The
  tests that hold each rule are named in [`durable-rules.md`](../../developers/durable-rules.md).
- **Not guaranteed:**
  - **What moves is what the person ticks.** The sheet cannot know that a note it ticks was correct for this patient.
    An entry made at another terminal of this node is ticked too if this chart was open here at that time.
  - **A visit in which the person only changed something under Identity, or only discarded a draft, is not seen as one
    they worked in,** because the read carries neither time. *Wrong chart?* then ticks the visit before it. Of a note
    typed in on several visits only the first and the last keystroke are known.
  - **Nothing is ticked when the sitting does not know the chart:** it was opened at launch with `--patient`, the
    window was restarted, the idle re-lock ended the sitting, or a different person was named. Nor when the person last
    worked on it at another terminal. The entries are listed under their opening, or under *at other times in the last
    24 hours*, and the sheet does not say why none is ticked, except after a sleep or a clock change.
  - **Unsigned work on a LINKED chart is neither named nor counted**
    ([#1495](https://github.com/cairn-ehr/cairn-ehr/issues/1495)): only the open chart's drafts are read. A visit to
    the linked chart that left only a draft is not seen as one the person worked in.
  - **Older than 24 h, or made at another node:** not offered, but for the one entry whose own *Move* is pressed.
  - **Demographic entries and what a registration wrote stay**
    ([#1211](https://github.com/cairn-ehr/cairn-ehr/issues/1211)), as do reconciled medication lines
    ([#1282](https://github.com/cairn-ehr/cairn-ehr/issues/1282)) and the person's changes to other people's entries:
    each must be put right by hand.
  - **The check after a move looks at allergies against medicines only.** A "none known" statement on the other chart
    that a moved allergy contradicts, and a medicine now charted there twice, are left to that chart's own panes. It
    reads the chart as this node holds it. Of a medicine there that already carries an allergy mark it cannot say that
    a moved allergy went uncompared ([#1496](https://github.com/cairn-ehr/cairn-ehr/issues/1496)). The outcome
    outlives the move's own re-read of the chart and goes at the next, a timer's included
    ([#1499](https://github.com/cairn-ehr/cairn-ehr/issues/1499)).
  - **A sensitivity grade on a medication line does not move with it**
    ([#1492](https://github.com/cairn-ehr/cairn-ehr/issues/1492)).
  - **Each waiting entry needs its own countersignature** until 5c-3, and unsigned work does not move until 5c-4. A
    medication line that waits, which every line with a dose recorded as given does, can be countersigned only at the
    command line: the front door's tray does not draw one yet
    ([ADR-0124](0124-the-countersigners-tray.md)).
  - **The reasons an entry waits are the floor's sentences,** event ids included
    ([#1296](https://github.com/cairn-ehr/cairn-ehr/issues/1296)).
  - **An entry this node can no longer read whole is refused as one that changed,** which is not the exact reason.
  - **The dashboard's medication summary carries no tag.**
  - **The read grows with the node's moves:** it looks through every move on the node once for each statement it lists
    ([#1298](https://github.com/cairn-ehr/cairn-ehr/issues/1298)). It is given 8 s of the 15 s the whole sheet may take,
    and a slower one is an error, not a shorter list. A Raspberry Pi was not measured. Nor was the move: a set re-folds
    both charts once for each entry, in one transaction that holds the node's clock row
    ([#1497](https://github.com/cairn-ehr/cairn-ehr/issues/1497)).
  - **Nobody has used the real window.** The page was walked in headless Chromium and WebKit against a stubbed node.
    The stopwatch, a screen reader and the system's own Tab order are RUNBOOK §48.
- **Next:** 5c-3 (one countersignature for the set) and 5c-4 (unsigned work moves too), each to be designed first
  ([#1302](https://github.com/cairn-ehr/cairn-ehr/issues/1302)).
