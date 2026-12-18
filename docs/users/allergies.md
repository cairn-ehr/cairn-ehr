# Allergies

The allergy list is the red sticker on the folder and the allergy box on the drug chart: one line that is always on
screen with the patient's name, and a full list you open in place. This page covers recording an allergy (or "none
known"), correcting and de-labelling it, and the medication check it drives.

## The allergy strip

Under the patient's name, every chart shows one line about allergies, called the **allergy strip**. It is never blank,
so "nobody has asked" can never be mistaken for "no allergies". You read it with no click. It shows one of these:

- **Allergies not yet asked**, with two buttons beside it: **No known allergies** and **No known drug allergies
  (NKDA)**. Nobody has recorded anything yet.
- **No known allergies (asked 9 Nov 2026)** or **NKDA (asked 9 Nov 2026)**: someone asked and recorded "none known".
- The allergies themselves, drug allergies first, for example **Allergy: penicillin → anaphylaxis · 2014**. Several
  allergies in one list are joined with "; ", and the parts of the strip are separated by " · ". Other substances
  follow after **Other:** (for example **Other: latex → urticaria**).
- Counts for things that are not allergies: **+1 adverse effect**, **+1 historical** (a de-labelled allergy). An adverse
  effect is counted on the strip, never named there.
- **Reading the allergy list…** while the chart is being read.

When a real allergy is recorded, the strip becomes prominent: the warning colour, bold text and a bar at its left
edge. The text itself always says "Allergy", so you can tell without relying on colour.

> [!NOTE]
> A drug allergy overrides "no known allergies" for drugs only. If a patient was recorded as having no known allergies
> and someone later records a penicillin allergy, the strip reads, for example, **Allergy: penicillin → anaphylaxis ·
> 2014 · no known other allergies (asked 9 Nov 2026)**. Nothing is hidden and nothing asks you to choose.

## Opening the full list

1. Press **Show all allergies** under the strip. It opens in place; there is no pop-up.
2. The list is grouped under headings: **Drug allergies:**, **Other allergies:**, **Adverse effects:**. Each line ends
   with when it was recorded and by whom, for example "· recorded 2026-11-09 by Nurse A".
3. Lines that no longer stand are shown muted, each under its own heading: **Previously recorded:**, **Historically
   reported (de-labelled):**, **Entered in error:** and **Not counted:**. Nothing is ever erased.

Under the lists are the two "none known" buttons again and the form for a new entry.

## Recording "no known allergies"

Paper counterpart: writing "NKDA" in the allergy box and initialling it.

1. Make sure your staff ID and passphrase are in the signer strip, unless your key is already held (see
   [Signing in](signing-in.md)).
2. Press **No known allergies** or **No known drug allergies (NKDA)**. You can press either one on the strip itself
   (shown while nothing has been asked) or inside **Show all allergies**.
3. "Recorded." appears on the allergy status line, and the strip now reads, for example, **NKDA (asked 9 Nov 2026) ·
   other allergies: not yet asked**.

**No known drug allergies (NKDA)** covers drugs only, so the strip still says other allergies have not been asked.
**No known allergies** covers both.

## Recording an allergy or adverse effect

Paper counterpart: writing "Penicillin — anaphylaxis 2014" in the allergy box and initialling it. Any clinician can
record an allergy, nurses included.

1. Press **Show all allergies**.
2. Under **Allergen:**, **Drug** is already pressed. Press **Other substance** instead for latex, foods and so on.
3. Type the name in **Substance**. For a drug, a list of drugs may appear as you type (see [Coding a drug allergy
   against the drug list](#coding-a-drug-allergy-against-the-drug-list) below). You do not have to pick from it.
4. Under **What kind:**, press **Allergy** or **Adverse effect**. Nothing is pressed for you here: you have to choose.
5. Under **What happened:**, press one of **Anaphylaxis**, **Angioedema**, **Urticaria (hives)**, **Rash**, **GI upset**,
   **Other** or **Not known**. Again, nothing is pressed for you.
6. Optionally, describe it in **What happened, in words (optional)**, for example "loose bowel motions".
7. In **When — leave empty if not known**, type a year (`2019`), a month and year (`03/2019`) or a full date
   (`14/03/2019`), or leave it empty.
8. Under **Source:**, **Patient stated** is already pressed. Press **Seen documented** or **From another record** if
   that is where it came from.
9. Make sure your staff ID and passphrase are in the signer strip (unless your key is held), then press **Sign**.
10. "Recorded." appears and the strip is redrawn. The form empties, ready for the next entry.

Pressing Enter in a text field signs nothing. The only way to record an entry is **Sign**.

The words on the line depend on the source: a seen-documented allergy reads **Allergy: …**, a patient-stated one reads
**Patient stated allergy: …**, one from another record reads **Allergy (from another record): …**, and an adverse
effect reads **Previous adverse effect (2019): metformin → GI upset: loose bowel motions (patient stated)**.

### If Sign refuses

Nothing is signed, what you typed stays in the form, and a sentence appears under the field to fix:

- **Name the substance.** The substance is empty.
- **Choose Allergy or Adverse effect.** Nothing is pressed under "What kind:".
- **Choose what happened, or Not known.** Nothing is pressed under "What happened:".
- **"31/02/2019" is not a date this window can read — type 2019, 03/2019 or 14/03/2019, or leave it empty if it is not
  known.**
- **"2027" is after today — when it happened cannot be later than today.**

On a shared terminal the passphrase field is emptied after a refusal, so you type it again.

## What you may leave uncertain

You never have to invent a detail to record an allergy:

- **When** can be left empty (not known), or given as just a year or a month and year.
- **What happened** can be **Not known**. A patient-stated allergy with an unknown reaction reads, for example,
  **Patient stated allergy: penicillin. Effect not known.**
- **Other** with your own words covers a reaction not in the list.
- **"Not yet asked"** and **"none known"** are different states. The strip never shows one as the other.

Two things you cannot yet leave open: whether it is an allergy or an adverse effect (you must press one), and "could
not be asked" for a patient who is unconscious or declines (the strip keeps reading "not yet asked"). See [Current
limitations](#current-limitations).

## Correcting an allergy line

Paper counterpart: striking the line and writing the corrected one beside it, initialled. The old version stays on
the record; it is never overwritten.

1. Press **Show all allergies**.
2. On the line, press **Correct**. The form fills with the line as recorded, and **Correcting: …** appears above it
   with the line's words.
3. Change what is wrong (for example press **Anaphylaxis** instead of **Rash**).
4. Press **Sign**. "Recorded." appears. The line shows the corrected version, with the old one under it, muted:
   **Earlier: Allergy: penicillin → rash (recorded 9 Nov 2026 by Dr B)**.

To abandon a correction, press **Cancel correction**; the form empties.

If someone else changes or strikes that line while you are correcting it, your **Sign** is disabled and the form
says: **The line you were correcting has changed on the record, or its chart's link came into doubt — press Correct on
its current line if it has one, or Cancel correction.** What you typed is kept.

## De-labelling an allergy

Use this when the patient has since tolerated the drug, for example a penicillin "allergy" in someone who took
amoxicillin without a problem. Paper counterpart: writing "tolerated amoxil 03/22" against a struck penicillin line.

1. Press **Show all allergies**.
2. On the line, press **De-label**. A row opens under it with **Tolerated**, **When — leave empty if not known**,
   **Note (optional)**, **Sign** and **Cancel**.
3. In **Tolerated**, type what the patient tolerated. **Tolerated** starts empty: you name the drug yourself. A drug
   list may appear after three letters; picking from it is optional, and "Coded as: … (drug)" shows what you picked.
4. Optionally fill in **When** and **Note (optional)**.
5. Press **Sign**. The line moves under **Historically reported (de-labelled):** and reads, for example,
   **Historically reported: penicillin allergy. Challenged: tolerated amoxicillin Mar 2022 (de-labelled 9 Nov 2026 by
   Dr B)**.

A de-labelled line no longer counts as an allergy, so the strip may go back to **Allergies not yet asked · +1
historical**, with the two "none known" buttons.

To undo a de-label, press **Withdraw de-label** on the historical line and then **Sign** in the row that opens. The
allergy comes back on the strip.

When you are charting the same drug the patient is labelled allergic to, the medication list can offer the de-label
for you; see [The same-drug de-label offer](medications.md#the-same-drug-de-label-offer).

## Entered in error

Use this for a line that should never have been recorded on this chart at all. Paper counterpart: striking the line
and initialling it.

1. Press **Show all allergies**.
2. On the line, press **Entered in error**. You can do this on a live line, a historical (de-labelled) line, or a
   "none known" line.
3. Optionally type a reason in **Reason (optional)**. If the line has earlier versions, the row says **This strikes the
   line and its earlier versions. To undo a correction, press Correct and record it as it was.**
4. Press **Sign**. The line moves under **Entered in error:** and reads, for example, **Entered in error: Allergy:
   penicillin → anaphylaxis (withdrawn 9 Nov 2026 by Dr B) — wrong patient**.

A struck line carries no buttons: a withdrawal is never itself withdrawn. Any clinician may strike any line, as on
paper (a nurse may strike a doctor's line).

> [!WARNING]
> "Entered in error" says the line was wrong for this patient. If the allergy is real but was recorded on the wrong
> patient's chart, it belongs on the right patient. Moving an allergy line to another chart is currently done only by
> a site administrator; see [Moving a misfiled entry](moving-a-misfiled-entry.md).

**Cancel** or Escape closes a row without signing anything.

## Differing accounts from different people

Two people may record the same allergen differently, for example one "penicillin → rash" and another "Penicillin →
anaphylaxis". Cairn keeps both and never picks a winner. Each line ends with **— differing accounts**, on the strip and
in the list, so you see the disagreement with no click:

**Allergy: Penicillin → anaphylaxis — differing accounts; Allergy: penicillin → rash — differing accounts**

A line whose reaction is **Not known** never counts as differing. When the medication check warns about that allergen,
it uses the most severe account, so a disagreement never weakens a warning. Resolve it the paper way: ask, then
**Correct** or **Entered in error** the line that is wrong.

## Lines from a linked chart

If this patient's record combines linked charts (see [Duplicates and linked charts](duplicates-and-linked-charts.md)),
the allergy list shows the allergies from all of them. A correction, de-label or strike of a linked chart's line is
written on that line's own chart.

If a link is in doubt, the other chart's allergy lines are still shown (never withheld), ending **(on a chart whose
link to this one is in doubt)**, with a dashed rule beside them. Those lines have no buttons: correct them from their
own chart. A "none known" statement from a doubted chart does not count here; it is listed only under **Previously
recorded:**.

## Coding a drug allergy against the drug list

When your site has installed the drug reference (drugref), typing a drug allergy offers a pick, and picking from it
lets Cairn check the medication list against the allergy by code, not just by name.

1. In the form, keep **Drug** pressed and type at least three letters in **Substance**.
2. A list appears under the field. It holds single drugs and drug **groups**; a group reads, for example,
   **Penicillins (allergy group)**. Matching groups are listed first.
3. Choose with the arrow keys and Enter, or click. Under the field, **Coded as: …** shows exactly what you picked, for
   example **Coded as: Penicillins (allergy group)** or **Coded as: amoxicillin (drug)**.
4. Finish the form and **Sign** as usual.

Check the **Coded as** line before you sign. Look-alike names sit next to each other: typing `amox` lists "amoxapine"
(an antidepressant) before "amoxicillin". If the wrong drug is picked, the **Coded as** line shows it.

The pick also understands local names. Typing `adren`, `ligno` or `frus` lists, for example, **Lignocaine →
lidocaine**. Picking it keeps your word in the field and codes the generic drug ("Coded as: lidocaine (drug)"); the
strip and the list then name it **lidocaine (Lignocaine)**, generic first and your word after it.

Things that drop the coding, so the entry is recorded as typed: typing on after you picked, or pressing **Other
substance**. **Correct** keeps the coding if you change only the reaction, and drops it if you change the substance
text.

If this terminal has no drug list, the pick shows **No drug list on this terminal: the name is recorded as typed**.

In the expanded list, an allergy coded to a group that has not been clinically reviewed ends **(drug group not
clinically reviewed)**.

## The medication check

Paper counterpart: the prescriber or pharmacist reading the allergy box against every line of the drug chart before a
dose. Cairn does this on every read of the medication list, with no click and no hover. On each current medication
line you may see:

- **The Allergy tag** beside the drug's name, loud, with its words on a row under the line, for example
  **amoxicillin is a Penicillins (allergy group); allergy recorded: anaphylaxis**, or **flucloxacillin is in the same
  group as amoxicillin (Penicillins (allergy group)); allergy recorded: anaphylaxis**, or **Allergy recorded:
  amoxicillin → anaphylaxis**.
- **A muted note** for an adverse effect: **Previous adverse effect: metformin → GI upset**. An adverse effect never
  gets the loud Allergy tag. (Your site can make adverse effects count as warnings when a drug is charted; see
  [The warning threshold](medications.md#the-warning-threshold).)
- **The small "not checked" tag**, with no words, when Cairn could not verify the line against some allergy.
- **Nothing**, when the drug list confirmed there is no match.

A line is **not checked** when the drug or the allergy was typed without a pick, when the terminal has no drug list,
when the drug list could not place the allergen in a group (codeine, for example), or when an allergy record cannot be
read on this terminal. A match by name still shows the Allergy tag even with no drug list.

If the allergies themselves could not be read, a prominent line above the medication list says **Allergies could not
be read: medications not checked against them**. While drug allergies have not been asked, lines being charted carry
the note **Drug allergies not yet asked: not checked**.

> [!WARNING]
> **No tag does not mean safe.** The check only knows what the drug reference knows:
>
> - It has **no cross-allergy rules**. A cephalosporin such as cephalexin shows **no tag** against a penicillin
>   allergy. Judge cross-reactivity yourself.
> - A **brand name** typed without a pick (for example "Augmentin") cannot be coded, so it reads **not checked**.
> - An allergy recorded as an **Adverse effect** never produces the Allergy tag, and never makes a line "not
>   checked". Choose **Allergy** whenever it might be one.
> - An allergy to an **Other substance** (latex, foods) is never checked against medications.
> - Stopped (ceased) lines are not checked.
>
> The check is a second reader of the allergy box, not a replacement for reading it.

## Current limitations

- The form makes you choose **Allergy** or **Adverse effect**, with no "not known", and choosing Adverse effect
  weakens the check. **Source** starts at **Patient stated**. Both are under review
  ([#1231](https://github.com/cairn-ehr/cairn-ehr/issues/1231)).
- There is no way to record "unable to obtain" or "declined" for allergies, so an unconscious patient's strip reads
  **Allergies not yet asked** ([#1232](https://github.com/cairn-ehr/cairn-ehr/issues/1232)).
- The drug reference has no cross-allergy rules, so related drugs outside the recorded group are not flagged
  ([#1055](https://github.com/cairn-ehr/cairn-ehr/issues/1055)).
- Brand names are not in the drug list, so a brand typed as the drug reads "not checked"
  ([#1065](https://github.com/cairn-ehr/cairn-ehr/issues/1065)).
- An allergy line recorded on the wrong patient's chart can be moved only by a site administrator at the command line
  for now; see [Moving a misfiled entry](moving-a-misfiled-entry.md).

Why it works this way: [ADR-0096](../spec/decisions/0096-the-allergy-list.md) (the list),
[ADR-0097](../spec/decisions/0097-allergy-overlays-and-differing-accounts.md) (corrections and differing accounts),
[ADR-0098](../spec/decisions/0098-allergy-coding-and-the-medication-check.md) (coding and the check).
