# Medications

The medication pane is the drug chart: the patient's current and stopped medications, and below it the lines you are
writing now, which you sign together. This page covers charting medications, where a line came from, the allergy
warning as you chart, stat doses, withholding and stopping a drug, and signing the list off.

> [!NOTE]
> **"Prescribe" means charted, in this release.** Charting a medication records it, signed, on the patient's chart.
> Nothing is printed, sent to a pharmacy or dispensed: there are no printed or electronic prescriptions yet. See
> [ADR-0099](../spec/decisions/0099-charting-a-medication.md).

## Reading the medication list

The table is captioned "Current and ceased medications, with the clinician responsible for each", with the columns
**Medication**, **Dose**, **Status**, **Signature** and **Stop or withhold**.

- **Medication** is the drug's name. A drug picked by a local name reads generic first, your word after it:
  **epinephrine (adrenaline)**. On a record that combines linked charts, it also says which chart the line was
  recorded on. Allergy tags sit beside the name (see [The allergy warning](#the-allergy-warning-as-you-chart)).
- **Dose** is the dose and the directions as signed, for example **500 mg — 500mg tds**.
- **Status** is **current**, **withheld** or **ceased** (or **given**, for a stat dose that has been given). A stopped line that gave a reason has its status word as a
  button: focus or click it to read **Stopped: {reason}**.
- **Signature** says who vouches for the line: **signed by {key}**, **not signed**, **signed by {key} — out of
  date**, or **signed by {key} (key had been repudiated) — counts as unsigned**.
- Under a line you may see flags starting with "!", for example **! possible duplicate — not yet reconciled**.

## Before you chart: name yourself

The lines you type belong to you. Name yourself at **Who's here?** before you start (see [Signing in](signing-in.md)).
The list is headed **Unsigned lines typed by {your name}**; another person named at Who's here does not see or sign
your lines.

## Charting one medication

Paper counterpart: writing "Amoxycillin 500 mg tds PO" on the drug chart and signing it.

1. Over the medication list, press **Start medication** (a drug you are starting) or **Already taking** (a drug the
   patient was on before). The pressed one reads as pressed, and a new line opens in your list.
2. In **Medication, then dose and how often (a combination: amox + clav)**, type the drug.
3. From the fourth letter, a list of drugs drops down, with the top one highlighted. Press Enter (or choose with the
   arrow keys, or click) to take it. **Coded as: …** shows under the line. Picking is optional, but an unpicked drug
   cannot be checked against coded allergies.
4. Type the directions after the drug: `amox 500mg tds`. For a combination, type its parts with a `+`, picking each:
   `amox + clav 875/125 bd`.
5. Read the **read-back** under the line: **Drug amoxicillin · Form — · Strength — · Dose 500 mg · Route — · How
   often three times daily**. A dash means that field was not read. Anything Cairn could not read is listed after
   **not read:**. It never guesses: `amox 1,5mg tds` reads "Dose —" and "not read: 1,5mg".
6. Press Enter or Escape (with no drug list open), or move away from the line, to finish it. The line saves itself a
   second after your last change.
7. Press **Sign ticked lines** (see [Charting a list under one signature](#charting-a-list-under-one-signature)). The
   outcome reads **Charted 1 of 1**, and the line appears in the medication table.

> [!TIP]
> Check the **Coded as** line. Look-alike names sit next to each other in the pick (typing `amox` can offer
> "amoxapine" first). If you edit the drug's word after picking, the coding is dropped and the line reads **not
> checked** until it is checked again.

### Drug names in the pick

The pick knows local names. Typing `adren`, `ligno`, `frus` or `amoxy` lists rows such as **Adrenaline →
epinephrine**: the name that matched, then the drug it codes to. A name two drugs share lists both. Taking the row
signs your word ("adren" signs "Adrenaline"), and the list shows **epinephrine (adrenaline)**.

If this terminal has no drug list, the line says **No drug list on this terminal: the medication is charted as
typed**, and every line reads **not checked**.

## Charting a list under one signature

Paper counterpart: the admission medication history, lines written one under another with one signature at the
bottom.

1. Add each line with **Start medication** or **Already taking**, as above. After you finish a line, Enter puts you
   back on the button that started it, so Enter again adds the next line.
2. Each line has a tick box (**Tick to sign: {line}**) and **Remove**. A line is drawn **ticked** for you only when it
   is finished, complete (drug picked, form, dose and how often read), checked clean, and drug allergies have been
   asked. Every other line reads **not ticked: Sign leaves it unsigned**. Tick it yourself if you mean to sign it.
3. Other words a line may carry: **unfinished** (still being typed), and **already on the list: {line}** for a
   second line of a drug already in the list or on the chart (never ticked for you).
4. To change a line, click its text to reopen it. To drop it, press **Remove**: no question is asked, and no record
   is kept of a line never signed.
5. Press **Sign ticked lines**. On a shared terminal you type your passphrase once. Every ticked line is charted,
   each as its own entry, and the outcome reads **Charted {k} of {n}**, then one line for each line not charted:
   **{line} — not charted: {reason}**. Charted lines leave your list; the rest stay.

The list waits for you. It is never charted by a timer. If you are called away, close the chart: your unsigned lines
are kept, and the **Waiting for you** menu counts them (**{n} unsigned medication line(s)**, with **Open medication
list**). If you left them on another terminal, this one shows **These lines are open on another terminal: …** with
**Continue here**, which brings the list to this terminal.

### When Sign refuses

- **{n} ticked line(s) changed since they were ticked: nothing was signed. Look at them again** — for example, an
  allergy was recorded after you ticked. The changed lines come back unticked, showing their warning. Look, tick
  again, and sign.
- **This list was written by {name}; only they can sign it** — the staff ID in the signer strip is not the person
  who typed the list. No passphrase is spent.

## The allergy warning as you chart

Each line is checked against the patient's allergies as you type it, before you sign, and again at Sign. What the
line can show is explained in [The medication check](allergies.md#the-medication-check): the loud **Allergy** tag with
its words, a muted adverse-effect note, the small **not checked** tag, or nothing. While drug allergies have not been
asked, each line carries **Drug allergies not yet asked: not checked**.

On a **Start medication** line with a warning, a field appears: **Reason for charting despite the warning**. The tick
box stays disabled until you type a reason (spaces alone do not count). Paper counterpart: writing "penicillin allergy
— benefit outweighs risk" beside a new order. The reason is signed with the line.

On an **Already taking** line, the warning shows but no reason is asked: you are recording what the patient takes, not
deciding to start it. Such a line is never ticked for you.

> [!WARNING]
> **No tag is not "safe".** The check has no cross-allergy rules (a cephalosporin is not flagged against a penicillin
> allergy), cannot check a brand name typed without a pick, and cannot check a line typed without a pick against a
> coded group allergy. A line reading **not checked** has not been checked.

### The warning threshold

By default, only an **allergy** is a warning when you chart. Your site may choose to make a **previous adverse
effect** a warning too; this is set by a site administrator, not in the window (see [Administration: staff and
roles](admin-staff-and-roles.md)). When it is:

- The adverse-effect note on a line you are charting is shown as loud as an allergy, under a **Warning** tag (never
  "Allergy").
- A **Start medication** line needs a **Reason for charting despite the warning**.
- The line is never ticked for you.

Lines already charted keep showing the adverse effect as a muted note. No setting switches allergy warnings off.

## The same-drug de-label offer

If you chart the very drug the patient is labelled allergic to (picked from the drug list, matching the allergy's own
drug code), the line offers a button under it: **De-label the {allergy} allergy: tolerates {drug} (recorded by
{name})**. Paper counterpart: striking the allergy line and writing "tolerated amoxil {date}" beside it.

1. Press the offer. Nothing is signed yet. The allergy list opens on that allergy's **De-label** row, with
   **Tolerated** filled in with the drug and **Coded as: {drug} (drug)** under it. The date is today for an **Already
   taking** line, and empty (not known) for a **Start medication** line.
2. Check or edit the row, then press its **Sign**. The allergy is de-labelled at once, separately from your list's
   Sign. The lists are read again and the line's warning is gone.

There is no offer for a drug that only belongs to an allergy group (amoxicillin against a "Penicillins" allergy), for
a name match, for a line typed without a pick, or on a line already charted. Two allergy entries for one drug give two
buttons. See [De-labelling an allergy](allergies.md#de-labelling-an-allergy).

## Where a line came from: "From:" and Why

Paper counterpart: writing the source beside the admission list ("per GP letter").

1. Above your list, choose a source in **From:**: **Patient**, **Carer / family**, **GP letter**, **Pharmacy**,
   **Packets / Webster pack seen** or **Other**. Optionally type the document or person in the box beside it (for
   example "GP letter, dated Aug 2025").
2. Every line you type **after** setting it takes that source. Lines typed before keep what they had. The line shows
   **From: {source}** under it.
3. To give one line its own source, or a reason, open its **Why** box: it holds the line's own **From:** choice, the
   document or person, and **Why** (for example "packet says 20 mg").

"From:" lasts while you have lines on this chart; it clears with the last line you sign. A line with no source of its
own is recorded with its button's default: patient-reported for **Already taking**, clinician-observed for **Start
medication**. A set-aside version or a restored line (both below) with no source of its own is recorded as "unknown".

## Set-aside versions

When two sources disagree (the packet says 20 mg, the GP letter 40 mg), you chart the one you believe and keep the
other beside it, marked not current. Paper counterpart: the other figure written beside the line, crossed through,
with where it came from.

1. Type both lines (each picked from the drug list).
2. On the line you do not believe, press **Set aside**. It reads **set aside — not current** and has no tick. With
   more than one line it could belong to, Cairn asks **Version of which line?**; press the line it is a version of.
3. Near Sign the list says **Sign also records {n} set-aside version(s), as not current**. **Sign ticked lines**
   records each version beside its line.

Press **Set aside** again to make it an ordinary line (unticked). A line already charted can also have a version set
aside beside it. A version whose line was not charted stays in your list with **version kept: its line was not
charted**.

Afterwards, a charted line with versions shows **{n} other version(s)** under it, closed. Open it to read each one:
**{source}: {drug line} — set aside, not current**, then its why. Versions are never counted as current and never
checked against allergies.

### Settling a set-aside version

Paper counterpart: next morning the reviewer rings the GP, then rewrites the line or initials the crossed-out figure
as checked. While a version beside a current line is unsettled, the summary adds **, {u} to check**. Each version has
two buttons:

**Use this version instead** (the version was right):

1. Press it. Nothing is signed. A new line is added to your list, filled from the version and marked **restores the
   {source} version**.
2. Edit what has changed since, and open its **Why** box to give its own **From:** and why (what the call found).
3. **Sign ticked lines** charts the new line and, in the same act, stops the line it replaces with the reason
   **replaced by the {source} version**. Afterwards the version reads **restored by {who}, {when}**, and the new line
   shows **replaced: {old line} — {who}, {when}** under it.

**Checked: not current** (the version was wrong):

1. Press it. A row opens with **From:**, the document or person, **Why**, **Sign** and **Cancel**.
2. Fill it in and press the row's **Sign**. The version reads **checked by {who}, {when}: not current — from
   {source}** (and its why). It keeps both buttons, so it can still be restored later.

A version on a linked chart has no buttons.

## A stat dose, ordered then given

Paper counterpart: the doctor writes "ceftriaxone 1 g IV stat" in the stat box and signs; the nurse initials it and
writes the time given.

**Ordering it:**

1. Press **Start medication**, type the drug and directions ending in `stat` (for example `ceftriaxone 1g iv stat`),
   and sign as usual.
2. Under the drug's line the table reads **stat · ordered {time} {who} · not yet given**, and the line stays current.

Only a one-off **Start medication** line is a stat order. `1g iv stat then daily`, `1g iv prn stat` and any **Already
taking** line are ordinary lines.

**Giving it:**

1. Press **Given** beside the stat line. A row opens with **Time given** (already set to now), **Sign** and
   **Cancel**.
2. If it was given earlier, change the time. A time later than now is refused (**The time given cannot be later than
   now**). An earlier time is accepted, even before the order was charted: the line then reads **stat · given {time}
   {who}, before it was charted {time} {who}**.
3. Press the row's **Sign**. The outcome reads **Given.**, the status reads **given**, and the stat line reads **stat
   · ordered … · given {time} {who}**.

**If it was recorded as given in error:** press **Entered in error** beside the give, optionally fill **Why
(optional)**, and **Sign**. The give gains its own line, **given {time} {who} — entered in error by {who}, {when}**,
and the outcome reads **Entered in error: the stat dose is waiting to be given again.** **Given** comes back.

A stat line on a linked chart has no **Given** and no **Entered in error**; act on it from its own chart.

## Withholding and releasing a drug

A hold is the paper chart's "W": the drug stays current, but is not to be given for now. Paper counterpart: writing W
in the administration slot with initials and the reason.

1. In the drug's row, under **Stop or withhold**, type the reason in the **W reason** field.
2. Leave **until reviewed** selected for an open-ended hold, or choose **until a time** and set the time. Typing a
   time switches the choice to "until a time" for you.
3. Press **Withhold**. The status reads **withheld**, and a **W** appears: **W until reviewed**, or **W until 20:00**.
   Focus or click the W to read who withheld it and why.

A hold **until a time** ends by itself at that time, with no press: the W goes and the status reads **current** again.
To end a hold early, type an optional reason in **release reason (optional)** and press **Release**. Release ends only
the holds shown on that line; if a colleague added a newer hold you had not seen, it stays and the outcome says so.

A withheld line is still current: it can still be signed off and stopped. Choosing **until a time** with no time, or a
partly typed time, is refused, never recorded as "until reviewed".

## Stopping a drug

Paper counterpart: drawing a line through the drug and writing why.

1. In the drug's row, type why in the **reason** field.
2. Press **Stop**. A reason is required: with none, nothing is stopped.
3. The status reads **ceased**. Focus or click it to read **Stopped: {reason}**.

There is no confirmation box. Typing the reason is the deliberate act.

## Signing a medication list off

Some lines may carry no clinician's signature (for example, lines recorded without one), or a signature that is out of
date because the line changed since. Signing off is how you vouch for them all in one act. Paper counterpart: reviewing
the drug chart and signing at the bottom.

1. Read the list. In the **Signature** column, the lines that will be signed say **— will be signed**.
2. Make sure your staff ID and passphrase are in the signer strip (unless your key is held).
3. Press **Sign off {n} unsigned medication(s)**. The count is of records, which can be higher than the rows you see
   when a row combines reconciled records. The outcome line reports the result.

Lines another clinician has already signed keep their signature. With nothing to sign, the button reads **Nothing to
sign off**.

## Current limitations

- No printed or electronic prescriptions, orders or administration records beyond the stat dose.
- No cross-allergy rules, and no brand names in the drug list: see [Allergies, current
  limitations](allergies.md#current-limitations).
- A line typed without a form word (for example `metformin 500mg bd`) is not ticked for you; tick it by hand
  ([#1081](https://github.com/cairn-ehr/cairn-ehr/issues/1081)).
- A hold that starts in the future can be written only at the command line.
- After a database restore, the warning threshold goes back to its default (allergies only) until your site sets it
  again ([#1102](https://github.com/cairn-ehr/cairn-ehr/issues/1102)).
- A medication line charted on the wrong patient can be moved only by a site administrator at the command line for
  now; see [Moving a misfiled entry](moving-a-misfiled-entry.md).

Why it works this way: [ADR-0081](../spec/decisions/0081-medication-withhold-is-a-time-bounded-hold.md) (holds),
[ADR-0100](../spec/decisions/0100-charting-a-list-under-one-signature.md) (one signature),
[ADR-0102](../spec/decisions/0102-set-aside-versions-and-the-source-of-a-line.md) and
[ADR-0103](../spec/decisions/0103-settling-a-set-aside-version.md) (versions),
[ADR-0104](../spec/decisions/0104-the-warning-threshold.md) (the threshold),
[ADR-0105](../spec/decisions/0105-a-stat-dose-ordered-then-given.md) (stat doses).
