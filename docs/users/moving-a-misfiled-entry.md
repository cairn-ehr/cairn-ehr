# Moving a misfiled entry

When something was written in the wrong patient's chart, you move it to the right patient. Nothing is deleted: the
entry moves whole, both charts say a move happened, and the move itself can be undone by another move. This page
covers moving a misfiled progress note from the window, the second signature some moves need, and what both charts
show afterwards.

Paper counterpart: taking the sheet out of the wrong folder, filing it in the right one, and leaving a slip where it
was ("removed to another chart", date, initials). When a records officer must agree, paper has the same extra step.

## Move or "entered in error"?

- **Move** an entry that is true, but about another patient: a note written in the wrong chart.
- **Entered in error** is for an entry that is wrong for this patient and right for nobody, such as an allergy line
  recorded by mistake (see [Allergies](allergies.md#entered-in-error)). There is no "entered in error" for a progress
  note yet: see [Current limitations](#current-limitations).

## Moving a misfiled note

You can do this from the window for a **signed progress note**. A note being written (a draft) is not moved: sign it
or discard it first (see [Progress notes](progress-notes.md)).

1. Open the chart the note was wrongly written in.
2. Under the note, press **Move to the correct patient**. A row opens under the note. (The button is not shown while
   you have a note draft open.)
3. Under **To:**, choose the right patient:
    - The charts opened at this terminal in this sitting are listed first, newest first, each as a person row ending
      **opened here HH:MM**. None is chosen for you.
    - If the right patient is not listed, type their name under **Another patient:** and press **Search** (or Enter),
      then choose their row. With nothing opened yet, the row says **No other chart was opened at this terminal in
      this sitting. Search for the patient.**
    - The patient whose chart you are on is never offered.
4. Check **Why:**. It already reads **Filed in the wrong chart**; you may change it. The row reminds you: **This reason
   is shown on both charts. Do not name the patient.**
5. Note what moving means: **Everyone who can read the other chart will be able to read this note.**
6. Make sure your staff ID and passphrase are in the signer strip (unless your key is held). See
   [Signing in](signing-in.md).
7. Press **Move**.
8. If the move needed no second signature, the outcome reads **Moved.** with a button **Open {patient name}**. Press
   it to see the note on the right chart.

The whole note moves: every addition to it and every signature on it go with it.

The list of this sitting's charts holds up to five charts. It is emptied when a different person is named at **Who's
here?** and when the terminal locks itself after being left idle; after that, use the search.

### If Move refuses

Nothing is moved, and the row stays open with a sentence at its top:

- **Say why it is being moved.** The reason is empty.
- **That chart was not in a list on screen. Pick it again.**
- **That is this patient's own chart.**
- **That chart is not registered on this node, so nothing can be moved to it here.**
- **This note is not on this chart now. The list has been read again.** Someone else moved or changed it first.
- **This note cannot be moved: part of it cannot be read on this node yet.**
- A note someone is still adding to is refused, in words saying someone is still adding to this note and it can be
  moved once that addition is signed or discarded.

Pressing **Move** with no patient chosen does nothing.

## When a move waits for a second signature

A move takes effect at once only when **all** of these are true:

- every part of the note was signed (or vouched for) by you;
- it was recorded in the last 24 hours;
- both charts are on the same side of the training line (both real patients, or both training patients);
- no dispute is open on either chart.

Otherwise the move **waits** for a second person: someone your site has given the countersigner right, usually a
records officer or a senior clinician. Nothing moves until they countersign. This is the two-person rule: moving
another clinician's words, or old content, needs someone else to agree.

When a move waits:

1. The outcome reads **Not moved yet: it needs a second person's signature.**, with the reasons beneath, each after
   **Why:**. No **Open …** button is offered.
2. The note stays where it is, marked **Waiting for a second signature before it moves to another patient's chart.
   Filed by {your name}, {time}.**, then **Why:** and your reason.
3. On the destination chart, beside the notes, a line reads **A note is waiting to be moved here from another
   patient's chart. Filed by {your name}, {time}.**

You do not need to find the countersigner yourself: the move appears in their tray (below).

## Withdrawing your own waiting move

If you filed a move by mistake, or the countersigner should not act on it:

1. Open the chart the note is still on.
2. On the waiting note, press **Withdraw the move** (it stands where **Move to the correct patient** was).
3. With your staff ID and passphrase in the signer strip, the outcome reads **The move was withdrawn. The note stays on
   this chart.**

The note offers **Move to the correct patient** again, and the destination's waiting line goes. Your own withdrawal
leaves no mark on the note. A holder of the countersigner right can also withdraw a waiting move.

## The countersigner's tray

If moves are waiting on this node, the front door (where you find a patient) shows a closed tray, below the
possible-duplicate tray: **Moves waiting for a second signature ({n})**. Paper counterpart: a records officer checking a
refiling slip against the sheet and both folder labels, then initialling it or handing it back.

**Who can countersign.** Only a person given the countersigner right. A superuser grants it in **Superuser: enrollers
and keys**, under **Who may enrol staff, and who may countersign moves to another chart**, with **Countersigner:
Grant** on the person's row (and removes it with **Countersigner: Withdraw**); see [Administration: staff and
roles](admin-staff-and-roles.md). The person who filed a move can never countersign it.

To countersign or decline:

1. Open the tray. Each waiting move is one row, closed, reading, for example, **A note · moved by {name} · filed
   {time}**. A move that needs particular care (one between a training patient's chart and a real patient's, one
   with a dispute open on either chart, or one on the basis of identity theft) adds **· needs particular care**.
2. Open the row. It shows:
    - **From:** and **To:**, each with the patient's name, **Born:**, **Age:**, **Sex at birth:** and an **Open**
      button. A detail nobody recorded reads **not recorded**.
    - **Basis:** (for example **Filed in the wrong chart**) and **Why:** with the mover's reason.
    - For a move needing particular care, **Needs particular care because:** and the reasons.
    - What moves, drawn from the record as it is now: for a note, its text with its time and who signed it.
3. Compare the entry with both patients. Use **Open** to look at either chart if you need to.
4. With your own staff ID and passphrase in the signer strip, press **Countersign** or **Decline**.
5. The outcome stays above the tray: **Countersigned. It now reads on the "To" chart.** or **Declined. The move was
   withdrawn.** When nothing else waits, the tray hides.

Opening the row is the comparison, not a confirmation: nothing asks "are you sure?".

What the tray may say instead of offering **Countersign**:

- **This has changed since the move was filed, so it cannot be countersigned: Decline withdraws it, and the mover can
  file it again.** Someone added to the note after the move was filed. Only **Decline** is offered.
- **This move no longer waits for a second signature.** It was withdrawn or settled meanwhile; the tray is read again.
- **This window cannot show a medication line yet, so it cannot be countersigned here. Decline it, or countersign it
  at the node's command line.** (The same for a demographic entry.) Only **Decline** is offered.

A medication line move that includes a dose recorded as given also shows the mover's statement, for example **The
mover states that the patient on the "To" chart received every dose recorded as given.**

The window can countersign a **note** or an **allergy line**, when it can show it whole and unchanged.

## What both charts show afterwards

Every mark is read with the notes; you never have to click to learn that a move happened. Marks never name the other
patient. The times are when this node recorded the event, so two sites can show slightly different times for the same
move.

| Situation | Where | What it says |
|---|---|---|
| A note moved away | Beside the notes, on the chart it left (a slip) | **A note was moved to another patient's chart by {who}, {time}.** then **Why:** and **Move:** with an id |
| A note arrived | On the note, on the chart it reached | **Moved here from another patient's chart by {who}, {time}.** then **Why:** |
| Countersigned | Both charts | As above, but **…by {who}, filed {time}; countersigned by {countersigner}. On this chart since {time}.** (or **Gone from this chart since {time}.** on the slip) |
| Waiting | On the note / on the destination | **Waiting for a second signature…** / **A note is waiting to be moved here…** |
| Declined | On the note, on the chart it stayed on | **Not moved to another patient's chart: the move was declined by {who} (recorded here {time}). Filed by {mover}, {time}.** |
| Countersigned, then withdrawn | On the note, on the chart it stayed on | **Not moved to another patient's chart: the move was countersigned by {who} (recorded here {time}) and withdrawn by {who} (recorded here {time}). A withdrawal overrides a countersignature. This note may have been readable on the other chart in between.** |
| The same, on the chart it nearly reached | Beside the notes | **A note moved here from another patient's chart is not on this chart: …** **It may have been readable here in between.** |
| In effect with no countersignature that counts (uncounted) | Both charts | **…This node holds no second signature that counts for this move, so it may be returned to the other chart.** (or **…to this chart.** on the slip) |

A countersigned move then withdrawn happens only when two sites act at once without yet seeing each other's act: a
withdrawal always wins. An "uncounted" move is one this site holds as in effect with no second signature that counts
(for example, one applied by an older version of Cairn). A note that arrived uncounted offers no **Move to the correct
patient** until that is settled.

A name this site's staff list does not hold reads **someone not enrolled at this node**. A screen reader announces
the lines beside the notes as two lists, "Moved to another patient's chart" and "Moves that are not in effect or not
final". Opening another chart empties them.

## Other kinds of entry: administrator only, for now

From the window you can move a **progress note** only. An **allergy line** (with its corrections, de-labels and
strikes), a **"no known allergies" statement**, a **medication line** (with its versions and restores) and a
**demographic entry** can be moved, but only by a site administrator at the node's command line, with `cairn-node
reattribute`. Ask your site administrator if one of these is on the wrong chart. The same rules about a second
signature apply, and more:

- A demographic entry always needs a countersignature.
- A medication line with a dose recorded as given moves only when the mover states that the patient on the
  destination chart received the dose, and only with a countersignature.
- A medication line reconciled with another line of the same drug must be separated first.

When one of these moves, a slip appears beside the notes on the chart it left (for example **A medication line was
moved to another patient's chart by …**), and a declined move of one is marked there too. Only a note is marked on
arrival.

## Current limitations

- Allergy lines, "no known allergies" statements, medication lines and demographic entries cannot yet be moved from
  the window; a site administrator moves them at the command line
  ([#1302](https://github.com/cairn-ehr/cairn-ehr/issues/1302)).
- A progress note that is wrong for **every** patient (not misfiled, just wrong) cannot yet be retracted
  ([#1226](https://github.com/cairn-ehr/cairn-ehr/issues/1226)). Until it can, you can add to the note to say so (see
  [Progress notes](progress-notes.md)); the original stays readable.
- A medication line move, or a demographic entry move, cannot be countersigned from the tray: only declined there.
- The window does not show the id of a waiting move, and some waiting reasons name parts by an internal id.
- There is no undo button for a completed move. Moving it back is another move, with the same rules.

Why it works this way: [ADR-0118](../spec/decisions/0118-reattribution-moves-whole-statements-by-overlay.md) (moves
by overlay), [ADR-0119](../spec/decisions/0119-reattribution-tier-3-is-the-two-person-rule.md) (the two-person rule),
[ADR-0123](../spec/decisions/0123-the-window-moves-a-note.md) (the window moves a note),
[ADR-0124](../spec/decisions/0124-the-countersigners-tray.md) (the tray),
[ADR-0125](../spec/decisions/0125-the-marks-say-who-countersigned-and-what-was-undone.md) (the marks).
