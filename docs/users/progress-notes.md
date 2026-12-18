# Progress notes

A progress note works like the progress sheet in the bedside folder: you pick it up, write, and sign. Your typing is
saved as you go, colleagues can write below you, and nothing is ever rubbed out. This page covers writing and
signing, drafts with several writers, unsigned drafts, adding to a signed note, sign-off and co-signing.

Notes are at the bottom of an open chart, under **Progress notes**. Before you write, say who's here (see
[Signing in](signing-in.md)), so the window knows whose writing it is.

## Write and sign a note

1. Press **New note**. The editor opens with the cursor in **Progress note**. (If nobody is named in who's here,
   the picker asks first.)
2. Type the note. It is saved by itself from the first keystroke, then about once a second while you type.
3. If the note is about an earlier time, fill in **When it happened — leave empty if it is now**. Leave it empty
   for a note about now.
4. Put your passphrase in the strip (your staff ID is already there from who's here).
5. Press **Sign note**.

The page says "Signed — the note is on the chart." The note appears in the list exactly as typed, with its byline,
for example:

> signed by Nurse A · 14:20 (stated)

"(stated)" means the time was typed into **When it happened**. With no time stated, the note reads "no stated time ·
writing began 14:05": the record also keeps when you started and stopped typing.

If you typed only part of a time (a date with no hour, say), signing is refused with "the time it happened is only
partly typed — finish it, or clear it if the note is about now". Your text is kept.

> [!TIP]
> There is no save button and no confirmation box. While a draft is open, the line under the editor reads "unsigned
> draft · started … · last typed …". If the node cannot be reached, it reads "not saved yet — your text is still
> here", and the next keystroke saves once the node is back.

### If the window closes or crashes

Your draft is on the node, not in the window. Open the chart again and the draft is listed there. Press **Continue
here** on it (and name yourself in who's here, if asked) to carry on typing. At most the last second or so of typing
can be lost.

### A draft started at another terminal

A draft you began at another workstation is listed read-only, "… · being written at another terminal", with
**Continue here**. Press it to bring the draft to this terminal, like carrying the sheet to where you sit down. If
someone continues it elsewhere while you are typing here, the window says so and keeps what you typed since the last
save as a new draft of its own. Nothing is lost.

## Several writers on one draft

A draft can hold parts by several people, as a paper sheet holds several hands:

- When you open a chart where a colleague has an unsigned draft, their part is shown read-only above an empty
  editor, headed with their name, for example **?Nurse A**. What you type becomes your own part below theirs.
- Nothing you type can land in a colleague's part, and nobody can edit yours.
- If you switch who's here in the middle of typing, everything typed so far stays in the previous person's part.

The **?** before a name means that name was *claimed* through who's here and not proved with a passphrase. Screen
readers read it as "unverified". Why parts work this way: [ADR-0088](../spec/decisions/0088-whos-here-and-a-drafts-parts.md).

When anyone signs the draft, every part goes into the record under that signature, each with its own writer. A
colleague's part then reads, for example, "written by ?Nurse A · signed by Dr B".

## A draft left untouched goes in unsigned

A draft is never left in limbo. If nobody types in it for your site's set time (three hours unless your site chose
otherwise), it goes into the record **unsigned**, by itself, with nobody pressing anything. This is the paper
equivalent of an entry left unsigned on the sheet: it stays in the folder, readable by anyone, plainly unsigned.

- Before then, the draft's line says when: "goes into the record unsigned at 17:05 if nobody types in it". Typing in
  it again moves that time on.
- Afterwards, the note reads, for example, "written by ?Nurse A · went in unsigned". It is **recorded, not
  attested**: on the record, but with no one's signature vouching for it. It never says "signed".
- It also appears in the writer's person menu as "Went in unsigned — sign it".

You can still sign it afterwards (see [Sign your own earlier part later](#sign-your-own-earlier-part-later)). Why it
works this way: [ADR-0089](../spec/decisions/0089-the-quarantine-commit-and-the-asserted-grade.md).

If you were typing in a draft just as it went in, the window tells you: "This note went into the record unsigned
after it was left untouched. …", and keeps your newer typing as a new draft.

> [!NOTE]
> A draft whose writer is no longer enrolled on this node reads "cannot go into the record by itself — a writer of it
> is no longer enrolled on this node …". It waits until they are enrolled again.

## Throw away your own draft

You may throw away your own draft before it goes in, like tearing up your own page before it goes into the folder.
The record keeps a signed copy of what it said, so a discard is never silent.

1. With the draft open in the editor, put your passphrase in the strip.
2. Press **Discard draft**.

The page says "Discarded. The draft is gone from the chart; the record keeps what it said." The notes list then
shows a closed line, for example **Draft discarded by Nurse A · 14:32**. Press it to read what the draft said. An
empty draft leaves nothing behind: "Discarded. The draft was empty, so nothing was kept."

You cannot throw away a colleague's writing. If anyone else wrote part of the draft, the discard is refused: "Not
discarded: someone else wrote part of this draft, and only its writer may throw their part away …". Such a draft is
signed, or goes in unsigned when its time comes. Why: [ADR-0090](../spec/decisions/0090-the-audited-discard.md).

## Add to a signed note

To write below an entry that is already signed, as you would write and sign beneath it on paper:

1. On the note, press **Add to this note**.
2. The editor opens with "Adding to the note of …" above it. Type your addition.
3. Put your passphrase in the strip and press **Sign note**.

The chart still shows **one** note. It reads in this order:

- the first writer's byline, and a state line saying how its parts went in;
- the note's text, with your addition after a seam line such as "Added: signed by Dr B · 15:10";
- a closed **2 parts** list. Press it to see each part with its own writer and time.

The note keeps its place in the list, by the time of its first part. The state line reads:

| State line | Meaning |
|---|---|
| every part signed | Every part carries its writer's signature. |
| includes an unsigned part | At least one part went in unsigned, or its signature no longer counts. |
| signed off by … | Someone has signed off every part of the note. |

Why: [ADR-0091](../spec/decisions/0091-the-compound-note-and-the-addendum.md).

## Sign your own earlier part later

If your own note went in unsigned, you sign it by adding to it:

1. With yourself named in who's here, press **Add to this note** on it.
2. Under "Adding to the note …", the editor says "Your signature also covers your earlier unsigned part of this
   note: …". This is information, not a question.
3. Type your addition (for example "reviewed"), put your passphrase in the strip, and press **Sign note**.

The page says "Signed — the note is on the chart. Your earlier unsigned part now reads as signed." Your earlier part
then ends "· signed later by Nurse A".

Only your own key can do this. If someone else signs, the page says "… listed part(s) were not covered: not yours by
key, or already signed." and your part stays unsigned.

## Sign off a note

**Sign off this note** appears on a note that still needs a signature: one that includes an unsigned part, a
student's note, or a note that is waiting for a co-signature. It is a countersignature at the foot of the page.

1. Read the note.
2. Put your staff ID and passphrase in the strip.
3. Press **Sign off this note**.

The page says "Signed off — every part of this note now carries your signature." and the byline gains, for example,
"· co-signed by Dr B" or "· signed off by Dr B".

If you wrote every part yourself, you see "You have already signed every part of this note. Nothing more was
signed." If the note changed after you opened the chart (a colleague added to it, say), you see "This note changed
since it was shown — read the chart again, then sign it off. Nothing was signed." The chart is read again so you can
look before pressing again. Why: [ADR-0092](../spec/decisions/0092-the-vouch-and-the-sign-off.md).

## Marks in a note's byline

| Mark | Meaning |
|---|---|
| (signer unconfirmed) | The signer's key was approved by an enroller and not yet confirmed by a superuser. |
| (student) | The signer is enrolled as a student. |
| — not co-signed | The record requires this writer's notes to be co-signed, and they are not yet. |
| — not co-signed (no supervisor recorded) | As above, and nobody is recorded as this writer's supervisor. |
| (key had been repudiated) — counts as unsigned | See below. |

## A repudiated signature counts as unsigned

If a superuser repudiates a key (for example because someone else was found to be using it), every part signed with
it reads "signed by Nurse A (key had been repudiated) — counts as unsigned". The old signature stays visible, like an
annotated entry on paper that is never torn out. Why: [ADR-0093](../spec/decisions/0093-a-repudiated-signature-counts-as-unsigned.md).

- A colleague's sign-off adds "· signed off by …" but does **not** make the part count as signed again.
- The real person, once given a new key (see [Signing in](signing-in.md)), reads the part, checks that it is theirs,
  and presses **Sign off this note**. It then reads "· re-signed by Nurse A", and the "counts as unsigned" mark goes.
- Such parts are listed in the writer's person menu as "Counts as unsigned — check it is yours, then sign or correct
  it".

## Supervision and the mandatory co-sign

Your site records who supervises whom, and whose notes must be co-signed (see
[Staff and roles](admin-staff-and-roles.md)). A student's notes always need a co-signature. Why:
[ADR-0094](../spec/decisions/0094-supervision-and-the-mandatory-co-sign.md).

### If your notes must be co-signed

You write and sign as usual. Your note then reads, for example, "signed by Dr P — not co-signed", until a supervisor
signs it off. You cannot clear the mark yourself.

- If you have a supervisor recorded, only a supervisor's sign-off clears the mark. A sign-off by anyone else is shown
  ("· co-signed by Dr C") but the mark stays.
- If no supervisor is recorded, the note reads "— not co-signed (no supervisor recorded)", and a sign-off by anyone
  who is not a student clears it.

### If you supervise someone

- Notes that need your co-signature are listed in your person menu under **Needs your co-signature**. Press **Open
  note**, read it, then press **Sign off this note** with your credential in the strip. The mark goes.
- A supervisee's note that needed no co-signature offers **Co-sign as reviewed** when you are named in who's here,
  like initialling a registrar's entry as read. Pressing it with your credential says "Your review signature was
  recorded — the chart shows which parts it covers." It covers only your supervisee's parts. Their recent notes are
  in the person menu under **Your supervisees' recent notes (last 7 days)**.
- **My supervisees** lists the people you supervise. **Lift co-signing** ends the requirement for one of them: "…
  no longer needs notes co-signed. Notes signed while it was required still need a co-signature if they have none."
  **Step away** ends your supervision of them.

> [!NOTE]
> **Co-sign as reviewed** is offered to the person named in who's here. If a different person's credential is in the
> strip, it signs nothing: "There is nothing here for you to co-sign as reviewed. Nothing was signed."

## Current limitations

- After the window restarts, reopening a draft takes a **Continue here** and a who's-here pick, where paper needs
  none ([#974](https://github.com/cairn-ehr/cairn-ehr/issues/974)).
- When a colleague's draft is open in your editor, the editor itself does not show when the draft will go in
  unsigned. Reopen the chart to see it on the draft's line ([#988](https://github.com/cairn-ehr/cairn-ehr/issues/988)).
- You cannot add to a note that belongs to a linked chart from the combined record: open that chart first
  ([#993](https://github.com/cairn-ehr/cairn-ehr/issues/993)).
- After a colleague has signed off a note whose signature was repudiated, **Sign off this note** stays offered to
  them, and pressing it signs nothing more ([#1008](https://github.com/cairn-ehr/cairn-ehr/issues/1008)).
- Re-signing your own repudiated part of a note two people wrote also co-signs the other writer's part, where on
  paper you would initial only your own ([#1011](https://github.com/cairn-ehr/cairn-ehr/issues/1011)).
- A student's part that goes in unsigned by itself is not marked as needing a co-signature, and any colleague's
  sign-off, even another student's, takes it off every list. The supervisor is not told
  ([#1132](https://github.com/cairn-ehr/cairn-ehr/issues/1132)).
