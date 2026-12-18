# Key ideas

Cairn makes a few deliberate choices that differ from most electronic records. Each one comes from
a rule the whole project is built on. This page explains them in clinical terms, so that what the
window does makes sense the first time you meet it.

---

## Nothing is erased: corrections are new entries

Everything written to the chart is a **permanent, signed entry**. Nothing is overwritten and nothing
is deleted. A correction is a **new entry that points at the one it corrects**, and the chart shows
the current state with the history still readable underneath.

This is how a paper chart already works under medico-legal rules: you strike through an entry so
that it stays legible, initial it and write the correction beside it. You never use correction
fluid. In the window:

- an allergy line that was wrong is **corrected** or marked **entered in error**, and the original
  stays in its history ([Allergies](allergies.md));
- something you want to add to a signed note is written as an **addition** to it, shown
  underneath ([Progress notes](progress-notes.md));
- a note written in the wrong patient's chart is **moved**, and both charts keep a visible mark of
  the move ([Moving a misfiled entry](moving-a-misfiled-entry.md)).

The one thing you *can* throw away is your **own unsigned draft**, and even that leaves a signed
record that a draft was discarded ([Progress notes](progress-notes.md)).

[Why: ADR-0043](../spec/decisions/0043-suppression-self-only-disagreement-is-additive.md).

---

## You sign each act, with your own key

Clinicians do not log in to the window for a shift. You **sign the act you are doing**: you choose
who you are, type your passphrase, and press the button. Your signing key is kept in the node's
**key vault**, locked under your passphrase; it is unlocked for that one act and never stored on the
terminal. Every wrong passphrase is counted.

This is the paper equivalent of signing each entry yourself, rather than letting whoever last
unlocked the computer sign for you. A personal workstation can be set to hold your key for a short
while between acts; a shared terminal holds it for no time at all. See [Signing in](signing-in.md).

[Why: ADR-0083](../spec/decisions/0083-the-human-key-vault.md).

---

## Written and signed are not the same thing

Each entry records **who wrote it** and, separately, **who stands behind it**:

- a note signed by its writer reads as signed by them;
- a note written by a student or a supervisee can need a **co-signature** from a supervisor, and
  says so until it has one;
- a draft that nobody signed, and nobody touched for the site's set time, is **not lost**: it goes
  into the record by itself, and reads as **went in unsigned**, never as if someone had signed it.

The record never claims more certainty about who is responsible than it actually has.

[Why: ADR-0007](../spec/decisions/0007-authorship-and-accountability.md),
[ADR-0089](../spec/decisions/0089-the-quarantine-commit-and-the-asserted-grade.md).

---

## "Unknown" is a real answer

Cairn never forces you to type something you cannot vouch for to get past a required field. Where
you do not know, you say so. **Unknown** is recorded as unknown, which is a different fact from
**not yet asked** and from **declined to say**. An approximate date can be recorded as
approximate. Certainty can be added later, as a new entry, when you have it.

An honest "about 1950, unsure" is safer than a confident 01/01/1950 that the next person, or the
duplicate check, then trusts.

[Why: ADR-0003](../spec/decisions/0003-bitemporal-time-and-acknowledged-uncertainty.md).

---

## Two times on every entry

Every entry carries two times:

- **when it was recorded**, which the system stamps and nobody can change; and
- **when it applies**, which you state and which may be in the past: "seen at 02:10, written up at
  04:30".

Writing up after the event is normal clinical practice and is allowed. What paper allows and Cairn
does not is *hiding* that an entry was written later: the recorded time is always there to read.

---

## A patient's identity is a claim, and charts are linked, never merged

Patients arrive unidentified, misidentified, or registered twice. Cairn treats every identity as a
claim that can be revised:

- before registering a patient you **search first**, and a registration records the search that
  preceded it ([Finding and registering patients](finding-and-registering-patients.md));
- two charts that turn out to belong to one person are **linked**, not merged. A linked chart opens
  as one record, and every row still names the chart it came from. Like two paper folders clipped
  together, the clip can be taken off again, and nothing is lost
  ([Duplicates and linked charts](duplicates-and-linked-charts.md));
- a computer may **suggest** that two charts look like the same person. Only a person decides.

[Why: ADR-0076](../spec/decisions/0076-duplicate-repair-a-linked-chart-reads-as-one-and-a-human-judgement-outranks-a-machine.md).

---

## It keeps working when the network does not

The window talks only to its own node, and every node can write on its own. When the link to the
rest of the organisation is down, you can still open the charts this node holds and write to them.
When the link returns, nodes exchange what each has written. Because nothing is ever overwritten,
combining two nodes' records cannot destroy anything either has written. Where two clinicians
recorded different things, both are kept and shown, and nothing is resolved behind your back.

---

## No "Are you sure?" boxes

The window has **no confirmation dialogs**. They are clicked through without being read, and they
make every task slower than paper. Safety comes from what is always visible instead:

- the patient's name and identifiers stay at the top of the chart for as long as it is open, like
  the patient label on a paper chart;
- who is about to sign is shown in the place where you type your passphrase, **before** you press;
- an action that cannot be taken in the current state is not offered, or says why.

---

## Training patients are always marked

Invented patients for teaching and testing are marked **synthetic** when they are registered, and
the mark stays for the life of the chart. The window shows every such chart, and every row naming
such a patient, with a band. A synthetic chart can never be linked to a real one. See
[Finding and registering patients](finding-and-registering-patients.md).

[Why: ADR-0115](../spec/decisions/0115-a-patient-is-marked-synthetic-at-registration.md).
