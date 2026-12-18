# Signing in, saying who's here, and signing

Cairn separates three questions that a paper ward keeps apart without thinking about it: *may anyone use this
terminal?* (the terminal passphrase), *who is writing?* (who's here), and *who signs this entry?* (your staff ID and
passphrase, typed for the act itself). This page shows how each works at the window, and what to do at the end of
your shift.

> [!NOTE]
> There is no "log in to read" step. Anyone at an unlocked terminal can read a chart, as anyone on the ward can open
> the bedside folder. Your passphrase is asked for when you **sign**, because a signature is what a paper entry
> carries too. For why it works this way, see the key vault decision,
> [ADR-0083](../spec/decisions/0083-the-human-key-vault.md).

## Unlock the terminal

When the window starts, it shows **This terminal is locked**. The terminal passphrase is a shared passphrase for the
workstation, set by your site. It is not your personal passphrase.

1. Type the terminal passphrase into **Terminal passphrase**.
2. Press **Unlock** (or Enter).

The page appears and the cursor moves to **Staff ID**. If the passphrase is wrong you see "That passphrase is not
right." and the field empties. If you see "The terminal could not be unlocked. Try again.", the node could not be
reached: the passphrase was not the problem.

## Say who's here

Who's here is like writing your name at the top of the page you are writing on. It is **not a sign-in**: it asks for
no passphrase, and it only claims the writing as yours. Signing still asks for your passphrase.

The bar at the top of the window shows who is named, for example **Writing as Nurse A**. If nobody has said yet, it
reads "Nobody has said who is at this terminal".

To say who's here:

1. Press **Who's here?** in the bar, or press Ctrl+Shift+H (Cmd+Shift+H on a Mac). Any open chart is put away first,
   with your typing saved.
2. Type part of your name or staff ID into **Name or staff ID**. People who used this terminal recently are listed
   first, marked "· recent here".
3. Press your name, or press Enter to pick the first match.

Your staff ID is then filled in for you in the signing strip, so each act needs only your passphrase.

Other choices in the picker:

- **Don't know / just reading** names nobody. The bar reads "Writer not known", and anything typed is recorded with
  no writer named.
- **Back — keep the name as it was** (or Esc) closes the picker and changes nothing.

If you opened a chart at this terminal before, a button **Return to …** appears after you pick yourself, naming that
patient. Press it to go straight back, or press Esc to dismiss it. It never opens by itself.

> [!TIP]
> If you press **New note** (or another writing button) while nobody is named, the picker opens first. Once you
> answer it, the window carries on with what you asked for.

## Sign an act

Every act that goes into the record (signing a note, signing medication lines, recording an allergy) is signed with
the **signing strip** near the top of the page:

1. Check that **Staff ID** holds your staff ID. It is filled in from who's here; type it if not.
2. Type your personal passphrase into **Passphrase**.
3. Press the button for the act itself, for example **Sign note**.

Pressing Enter in the strip does nothing: the act is always the button you press. After every act, signed or
refused, the passphrase field is emptied so it is never left for the next person.

If something goes wrong, the reason appears on the page, never in a pop-up:

| You see | What it means |
|---|---|
| "Enter your staff ID and passphrase to sign." | The strip was empty. Nothing was signed. |
| "That passphrase is not right for staff ID …" | A wrong passphrase. Check the staff ID it names. |
| "… Wait 1 s, then try again." | Four or more wrong tries in a row. The wait doubles with each further try, up to five minutes. |
| "Too many tries. Wait … s, then try again." | You pressed during the wait. It does not count as another try. |
| "No one with that staff ID is enrolled here." | The staff ID is not known on this node. |
| "A superuser cannot sign a clinical act. Enter your own staff ID." | Superuser accounts are for administration only. |
| "This passphrase was replaced on …, approved by …" | You were given a new key (see below). If you did not ask for that, tell a superuser. |
| "Your signing key is no longer enrolled here. …" | Your key was withdrawn. Ask a superuser or an enroller to re-key you. |

Staff IDs are matched without regard to capitals or surrounding spaces.

### Your passphrase hint

If you set a hint when you were enrolled, it appears as "Your hint: …" after you type your staff ID and move out of
the field. Colleagues at a shared terminal can read it, so choose a hint that only you understand.

## Shared terminals and personal workstations

Your site decides, per terminal, whether your key is **held** between acts:

- **A shared terminal** (the usual setting) holds nothing. Every act needs your passphrase, and the next person can
  step up and sign with their own staff ID and passphrase with no log-out and no log-in, like the next nurse picking
  up the pen.
- **A personal workstation** may hold your key for a while after you sign (up to 15 minutes). The strip then shows
  "Signed in for the next act: …", a **Lock** button appears, and your next act needs no passphrase. As soon as
  someone else presses an act with their own staff ID in the strip, your held key is forgotten.

To forget a held key straight away, press **Lock**. Choosing a different person in who's here also forgets it.

> [!WARNING]
> **Lock** only forgets the held key. It does not close the chart, the note you are writing, or your name in
> who's here. Someone who types next at that terminal is still recorded as writing under your name. See
> [Leaving the terminal](#leaving-the-terminal).

## The idle re-lock

A terminal that nobody touches for a while (15 minutes unless your site set otherwise) locks itself, like a folder
put back in the rack:

- the chart leaves the screen, with your typing saved;
- any held key is forgotten, and so is who's here;
- the terminal passphrase is asked for again.

Typing, clicking or scrolling anywhere counts as activity, so the re-lock never happens under your hands. If you
pressed **Sign note** just before, the re-lock waits for the signature to finish.

To get back to where you were: unlock the terminal, pick yourself in who's here, and press **Return to …**.

## Waiting for you: the person menu

When someone is named in who's here, the bar shows **Waiting for you: N**. N counts the things that need your
signature or co-signature, wherever they are, like walking the ward to find the entries awaiting your initials.
Opening the menu signs nothing and asks for no passphrase.

Press **Waiting for you: N** to open it. It has three groups:

- **Your signature**: your own work that is not signed. Rows read, for example, "Draft note" with the time it goes
  into the record unsigned, "Went in unsigned — sign it", "Counts as unsigned — check it is yours, then sign or
  correct it", or a number of unsigned medication lines.
- **Needs your co-signature**: notes by someone you supervise that the record requires to be co-signed, for example
  "By Dr P — needs your co-signature (you or Dr C)".
- **Your supervisees' recent notes (last 7 days)**: closed at first and not counted. Rows read "By … — not yet
  reviewed".

An empty group reads "Nothing here."

To act on a row, press **Open note** (or **Open medication list**). The chart opens at that note, and you sign it
there with the usual strip. If the row has gone meanwhile (someone else signed it, say), you see "That note no
longer waits in your list — the list was read again." and nothing opens.

In the who's-here picker, each person's entry also ends with " · N waiting" when something waits for them.

The menu is read again about once a minute while it is closed. Close and reopen it to see a change straight away.

## Getting enrolled

You cannot enrol yourself. Your site's superuser, or a colleague they have made an **enroller**, enrols you in
person at a terminal (see [Staff and roles](admin-staff-and-roles.md) for their side). Your part:

1. They fill in your staff ID, name, role and a contact, and type their own staff ID and passphrase into the strip.
2. You type your own new passphrase into **New passphrase** and again into **New passphrase again**. Nobody else
   sees it.
3. Optionally, type a **Passphrase hint**.
4. Press **Enrol**.

The page says "… (staff ID …) is enrolled as …". You can sign at once. Your contact must be a personal mobile or an
outside email address, because it has to work without any hospital login.

If an enroller (rather than a superuser) approved you, your key stays **unconfirmed** until a superuser confirms
it. Until then, your signature on a note reads "(signer unconfirmed)" after your name. Some sites stop unconfirmed
keys signing after a set number of days. If yours does, typing your staff ID shows "Not yet confirmed by a
superuser. …'s key stops signing on …" a week ahead.

## Forgotten passphrase

A forgotten passphrase cannot be recovered: you are given a **new key** instead. You stay the same person on the
record, and everything you signed before still reads as yours.

1. Find your superuser or an enroller. They open **Forgotten passphrase**, enter your staff ID and role, and type
   their own credential into the strip.
2. You type a new passphrase twice and press **Give a new key**.

The page says "… has a new key. Their old passphrase no longer works." If an enroller approved it, a superuser must
confirm the new key. If you later try the old passphrase, the refusal tells you when it was replaced and who
approved it.

## Change your passphrase

If you still know your passphrase and want a different one:

1. Open **Change my passphrase**.
2. Fill in **Staff ID**, **Current passphrase**, **New passphrase** and **New passphrase again**. A hint is
   optional.
3. Press **Change passphrase**.

The page says "Your passphrase is changed." A wrong current passphrase counts as a wrong try, as it would when
signing.

## Leaving the terminal

There is **no log-out button yet**. Until there is one, do this at the end of a shift or whenever you walk away from
a terminal:

1. Sign what you have written. An unsigned draft stays on the chart and later goes into the record **unsigned**
   (see [Progress notes](progress-notes.md)).
2. Press **Who's here?** (or Ctrl+Shift+H). This puts the open chart away with your typing saved.
3. Press **Don't know / just reading**. Your name leaves the bar, and any key held for you is forgotten.

The next person then starts by naming themselves, and nothing they type can land under your name. If you simply
walk away, the idle re-lock does the same after its timeout, and also locks the terminal.

## Current limitations

- There is no log-out gesture. **Lock** forgets only the held key, not who's here or the open note
  ([#1134](https://github.com/cairn-ehr/cairn-ehr/issues/1134)).
- After the window restarts, nobody is named. Reopening a draft you were writing takes a who's-here pick first
  ([#974](https://github.com/cairn-ehr/cairn-ehr/issues/974)).
- Enrolment and re-keying take more steps than paper, where a newcomer simply signs their first note
  ([#919](https://github.com/cairn-ehr/cairn-ehr/issues/919)).
- The person menu reads every note its people ever signed, so it may slow down on a node with years of history
  ([#1021](https://github.com/cairn-ehr/cairn-ehr/issues/1021)).
