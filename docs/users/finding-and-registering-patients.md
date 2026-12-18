# Finding and registering patients

The front door of the window is **Find a patient**. You always look for an existing chart before you make a new
one, the way a clerk checks the card index before starting a new folder. This page covers searching, reading what
comes back, registering a new patient, training patients, and opening and leaving a chart.

## Find an existing patient

1. In **Part of a name**, type any part of the patient's name: a fragment such as `mich` is enough.
2. Optionally, type a **Date of birth** as YYYY-MM-DD to narrow the list.
3. Read the list as it appears below the fields. It updates as you type.
4. Press the row of the right patient. The chart opens.

Each row reads like this:

> **Open chart: Samantha Michaelowski — 51 y — identity confirmed**

That is the name, the age (or "age not recorded"), and the chart's identity state. A line above the list says how
many charts were found, for example "3 existing chart(s) found." or "No existing chart matched."

> [!WARNING]
> If the line says **"The search FAILED — this is NOT a "no match""**, or that the list is not complete, the patient
> may well be on file. Do not register on the strength of it. Try again, or ask for help.

### People with more than one chart

If someone's charts have been linked as one person, the row reads **One person — 2 linked charts**, with a button
for each chart beneath it. Either button opens the same combined record (see
[Duplicates and linked charts](duplicates-and-linked-charts.md)).

If the row reads **Linked charts — a link between them is in doubt (N charts)**, the node has found a reason to
doubt that those charts are one person. You can still open them; the chart explains what is in doubt.

### What "identity" means on a row

| Word on the row | Meaning |
|---|---|
| confirmed | An ordinary registration. |
| unconfirmed | Who this patient is has not been established yet (for example, an unidentified patient). |
| under-review | Whether the entries on this chart belong to this patient is being disputed. Read it with care. |
| unknown | This node holds records for the chart but has not yet received its registration. |

A name that starts **[unregistered here]** is a chart whose registration has not reached this node yet.

## Register a new patient

Registration is always paired with the search that came before it. The record keeps which existing patients you
were shown when you decided to make a new chart. Why: [ADR-0061](../spec/decisions/0061-registration-is-an-act-that-carries-its-search.md).

1. Under **Not on file? Register a new patient**, type the name into **Name, as the patient gives it**. Type it as
   the patient says it. It is recorded exactly as typed.
2. Type the **Date of birth**: a full date (YYYY-MM-DD), just a year and month (YYYY-MM), or just a year (YYYY). Leave
   it blank if it is not known.
3. Read the search that appears under the fields (see below).
4. Press **Register new patient**, or, if the search showed people, **None of these — register a new patient**.

The new chart opens at once, under a header with the name and "born …" (or "date of birth not recorded").

> [!TIP]
> Only a name and a date of birth are asked for. Nothing else is required, and nothing has to be made up: an
> unknown date of birth is left blank, and a partly known one is typed as only the year, or the year and month.

### The search under the form

Once you have typed at least two words of the name and a date of birth, the record is searched for this person
automatically. Until then a line explains what it is waiting for, and that **Register** will search anyway.

- If nobody matches, the line reads "No existing chart matched what is typed. Registering will record that search."
- If somebody might match, a list headed **Could this be one of these existing patients?** appears, closest first.
  Each row reads **This is them — open chart: …**. Press the row if it is your patient: their chart opens and
  nothing new is registered.
- The list shows at most the five closest people. If more matched, the line says so ("the 5 closest of 12
  matches"): type more of the name or the full date of birth to narrow it.

Pressing **Register** before any search has run does not register: it runs the search and shows it first. Press it
again once you have read the result. If the result changed just as you pressed, the window says "The search result
above has just changed. Read it, then press Register again." and waits.

> [!WARNING]
> If you change the name or date after the search ran, the search is thrown away and runs again. If you edit the form
> while a registration is saving, that edit is not saved, and the window tells you to check the name and date of
> birth on the new chart.

## An unidentified patient

The window cannot yet register an unidentified ("John Doe") patient. Your site can register one at the node's
console (the `cairn-node register-john-doe` command). Such a chart opens under a placeholder name beginning
`Unknown-` rather than a made-up name, and its identity reads **unconfirmed** until the patient is identified.

## Training patients

A training patient is an invented patient for practice and teaching. It is marked as synthetic for the life of the
chart, like a blank chart with TRAINING stamped on its cover. Why: [ADR-0115](../spec/decisions/0115-a-patient-is-marked-synthetic-at-registration.md).

To register one:

1. At the front door, press **Register a training patient instead…** above the registration form. Nothing is
   registered yet.
2. A band appears: "SYNTHETIC PATIENT — not a real person. This form now registers a training patient. …", and the
   button now reads **Register training patient**.
3. Fill in the form and register as usual.

To go back without registering, press **Back to registering a real patient**. The front door also returns to the
ordinary form by itself once you leave the training chart.

How a training patient looks everywhere:

- Its chart carries the band **SYNTHETIC PATIENT — not a real person** above the name, for as long as it is open.
  It cannot be dismissed.
- Its name in every list starts with **[SYNTHETIC]**.
- It can never be linked to a real patient's chart. The window refuses the link however it is asked.

> [!WARNING]
> The training mark **cannot be changed** afterwards, in either direction. Never use a training patient for a real
> person, however little you know about them.

## Open and read a chart

An open chart always sits under its **identity header**, so you can see whose chart you are writing in at every
step, like the name label on a folder in your hand:

- a band, if the chart is not known to be a real person's (a training patient, or a registration not yet received);
- the patient's name, large;
- "born …" or an age, as known when the chart was opened;
- **Identity: …**, the identity state described above;
- **Chart …**, the chart's own number.

Below the header come the allergies ([Allergies](allergies.md)), any linked charts and possible duplicates
([Duplicates and linked charts](duplicates-and-linked-charts.md)), the medications ([Medications](medications.md)),
and the progress notes ([Progress notes](progress-notes.md)).

### Read this chart again

**Read this chart again** is always on the chart. Press it to fetch the chart fresh: if a read failed, if the
window says the record changed while it was on screen, or whenever you want to be sure you see the latest.

## Leave a chart

Press **Find another patient**. The front door comes back, empty, with the cursor in **Part of a name**.

If you pressed a signing button just before, the window waits for it to finish first. If that act did not go
through, the chart stays on screen so that you can read what happened. Press **Find another patient** again to leave
anyway.

Pressing **Who's here?** also puts the chart away, with any typing saved (see [Signing in](signing-in.md)).

## Entering or changing demographics

The window cannot yet record or change a patient's demographic details, such as an address, a phone number, sex at
birth or an identifier. It records only the name and date of birth typed at registration. Ask your site how
demographic details are entered for now.

## Other things at the front door

Below the registration form you may see:

- **Possible duplicates (N)**: charts the duplicate check thinks may be the same person. See
  [Duplicates and linked charts](duplicates-and-linked-charts.md).
- A tray of notes waiting to be moved to another patient's chart with a second signature. See
  [Moving a misfiled entry](moving-a-misfiled-entry.md).

## Current limitations

- An unidentified ("John Doe") patient can be registered only at the node's console, not from the window.
- The window has no gesture for entering or correcting demographic details after registration
  ([#1211](https://github.com/cairn-ehr/cairn-ehr/issues/1211)).
- A chart that was loaded before the training mark existed is not marked, and an older window shows a training chart
  as real. Only a later update will repair a wrong mark.
