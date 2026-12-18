# Duplicates and linked charts

Sometimes one patient ends up with two charts: a misspelled name at registration, a different date of birth, a
chart made at another site. Cairn never merges charts. Instead a clinician **links** them, and the linked charts
then read as one record, like clipping two paper folders together. Every chart, and every link, stays on record, so
a wrong link can always be undone. Why: [ADR-0076](../spec/decisions/0076-duplicate-repair-a-linked-chart-reads-as-one-and-a-human-judgement-outranks-a-machine.md).

Each link or unlink is your **judgement**, signed with your staff ID and passphrase in the signing strip (see
[Signing in](signing-in.md)). A clinician's judgement always outranks the duplicate check's.

## Link two charts: "Same person as…"

Use this when you are on a patient's chart and believe another chart is the same person.

1. On the open chart, press **Same person as…** (under the identity header). A panel opens: **Is this the same
   person as another chart?**
2. In the panel's own **Part of a name** (and optionally **Date of birth**), type enough to find the other chart.
3. Press the other chart's **Compare: …** button.
4. Read the comparison (see below).
5. If they are the same person, check that your staff ID and passphrase are in the strip, then press **Link — same
   person**.

The outcome line then reads "Linked — this record now combines N charts." and the chart is read again as one record.

To leave without linking, press **Close comparison** or Esc.

### Reading the comparison

The panel puts the facts that disagree first, then the two charts side by side, so that you meet the warnings before
the detail:

- **Facts that disagree**, for example "Verified facts differ", "Facts differ, not verified" or "Identifiers differ
  (format not checked)". If nothing disagrees, nothing is shown here. There is no "no conflicts" line.
- **The two records, side by side**: names, names struck as false, date of birth, sex at birth and identifiers,
  under **This record** and **Other record**. A missing fact reads "not recorded", never a blank.
- **On the other record — not part of this one until linked**: the other chart's current medications. They are
  someone else's until you link, so they cannot be signed or stopped from here.

If the comparison could not be read in full, the panel says what is missing and shows no **Link** button at all.

> [!NOTE]
> There is no "Are you sure?" question. The side-by-side comparison is the safety check, and a wrong link can always
> be undone with **Review this link…**.

## How a linked record reads

When a chart is linked to others, its header lists **This record combines linked charts, each with its own
identity:**, with each chart's own name and details. No single name is chosen as the winner, because the difference
is often the very typo that made the duplicate.

Below it, the medication list holds the lines of every linked chart, and each row names the chart it came from.
Progress notes from the linked charts are shown too.

From the front door, a linked person shows as one row, **One person — 2 linked charts**, with a button for each
chart. Either one opens the whole record.

## How these charts are linked

Under **How these charts are linked:** each link has its own line, for example:

> Mary SMITH (chart …) and Mary SMYTHE (chart …) — linked by a clinician's judgement, recorded … (UTC)

A link made by the duplicate check, or by someone whose signature this node cannot verify, reads "linked without a
clinician's confirmation on record here". A line may also end with a mark:

- **— in doubt: …** The node's identity check finds a clash between the two charts, such as two different verified
  dates of birth. While a link is in doubt, only lines recorded on this chart alone can be signed off, and notes from
  the linked charts are held back until a clinician has judged the link.
- **— unverified here: …** The two charts hold different identifiers in one system, and the node cannot tell a real
  mismatch from a formatting difference. This does not hold anything back.

Each line has a **Review this link…** button.

## Unlink a wrong link: "Review this link…"

1. On the wrong link's line, press **Review this link…**. A panel opens: **Are these two charts the same person?**,
   with the facts that disagree and the two charts side by side.
2. If they are not the same person, press **Unlink — not the same person**.

The outcome line reads "Unlinked — chart(s) … are no longer part of this record." Both charts and all their entries
stay on record, each on its own chart again.

If three or more charts are joined in a ring, removing one link may not separate them. The window then says
"Recorded that charts … and … are different people — but they still read as one record through other links …" and
the remaining links are listed for you to review.

## Confirm a link

A link made without a clinician's judgement (for example by the duplicate check) can be confirmed. When both charts
are held on this node, its review panel also offers **Same person — confirm**.

1. Press **Review this link…** on the line.
2. Read the comparison.
3. Press **Same person — confirm**.

The outcome reads "Confirmed — charts … and … are recorded as the same person by your judgement." The line now
reads "linked by a clinician's judgement", and an "in doubt" mark goes, along with what it was holding back.

### Re-link charts someone judged different

If a clinician recorded two charts as different people but other links still join them, the list has a line
"… — a clinician recorded on … (UTC) that these are different people, but other links still join them", with
**Review this judgement…**. Pressing it shows the comparison and the earlier judgement. If you believe they are the
same person, press **Same person — link them**. Your judgement then stands over the earlier one, and both stay on
record. If they really are different people, unlink one of the links still joining them instead.

## The possible-duplicate banner on a chart

The duplicate check runs in the background and suggests charts that may belong to the same person. When it has a
suggestion for the chart you have open, a section **Possible duplicate records** appears above the medication list.
It does not pop up, make a sound or take the cursor.

Each entry names the other record, says "Possible duplicate — not yet reviewed", and lists that record's current
medications under **On the other record — not part of this one until linked**. A note may say "Some recorded facts
disagree between these charts — Review shows which."

To judge it:

1. Press **Review** on the entry. The comparison panel opens with the other chart already chosen.
2. Read it.
3. Press **Different people — not the same person** or **Link — same person**.

"Different people" reads "Recorded: charts … and … are different people. This pair is closed on this node, and on
every node once the judgement syncs." The entry then leaves the banner. Why a machine's own unlink does not close
the question: [ADR-0078](../spec/decisions/0078-a-machine-unlink-does-not-settle-a-possible-duplicate.md).

The banner area may also say how current the duplicate check is, for example "Duplicate check running — 1 chart
waiting." or "Duplicate check is behind — …". No banner means "checked, nothing found" only when no such line is
shown.

## The possible-duplicate tray at the front door

At the front door, below the registration form, **Possible duplicates (N)** lists every open suggestion on this node,
newest first. It is closed until you press it, and stays open once you have opened it.

Each entry shows both records ("Registered more recently" and "Already on file").

1. Press **Possible duplicates (N)** to open the tray.
2. Press **Review** on an entry. The newer chart opens, usually the duplicate that was just registered.
3. On that chart's banner, press **Review**, and judge as above.
4. Press **Find another patient**. The judged entry is gone and the count is one lower.

If a line above the tray says the duplicate check is behind or has never run, a count of 0 does not mean "none".

## When someone else changes the record while you are working

A colleague at another terminal may link or unlink one of this patient's charts while you have it open. Your next
signing act is then refused rather than signed against a record that has changed. For example:

> Sign-off failed: the linked charts changed while this list was on screen — nothing was done.

The window then reads the chart again by itself and says what changed:

> The chart has been read again — review it before you act on it. This record changed while it was on screen. Now
> part of it: …

Look over the newly joined chart's entries, then press the button again. It works this time. This is the paper
equivalent of being told by a colleague that a second folder has turned up, and reconciling the two.

If a link you were judging was judged by someone else meanwhile, the panel says so ("… nothing was done") and
nothing is recorded.

If two judgements disagree, the outcome reads "Recorded, but NOT in effect: a later judgement on this pair says …".
Settle it with the person who made the other judgement. Pressing again only records a newer judgement over theirs.

## Training patients

A training (synthetic) patient's chart can never be linked to a real patient's. The link is refused, and no
signature lifts the refusal. See [Finding and registering patients](finding-and-registering-patients.md).

## Current limitations

- Reviewing an entry from the front-door tray takes one more press than it should: **Review** opens the newer chart,
  and you press **Review** again on its banner ([#754](https://github.com/cairn-ehr/cairn-ehr/issues/754)).
- A note on a linked chart cannot be added to from the combined record. Open that chart itself first
  ([#993](https://github.com/cairn-ehr/cairn-ehr/issues/993)).
- Confirming a link, or re-linking a separated pair, is possible only on a node that holds both charts. The panel
  says so when it cannot be offered.
