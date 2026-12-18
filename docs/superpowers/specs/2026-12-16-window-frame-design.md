# Design — the window's frame: dashboard, rail, and a split workspace

- **Date:** 2026-12-16
- **Status:** Approved for building by the maintainer, 2026-12-17, with three rulings of that day folded in:
  one layout per terminal for now (§8); unsigned medication lines are shown in the dashboard (§5.3); with
  no chart open the active tab is "Open chart for patient…" (§5.4).
- **Layer:** L3 reference UI ([ADR-0021](../../spec/decisions/0021-layering-the-node-api-and-ui-pluralism.md)).
  No event, door, command, grant or database file changes. No ADR and no spec change.
- **Builds:** the layout agreed in the
  [2026-07-12 shell design](2026-07-12-clinician-reference-gui-shell-design.md) (§2 decisions 1 and 2, §5),
  which the Tauri window never received.

All paths below are under `cairn-gui/cairn-gui-tauri/`.

## 1. Intent and why

The window is one column. A chart stacks the identity header, the allergy list, the linking panels, the
warnings, the medication list and, last, the progress note. A clinician writing a note cannot see the
medications or an older note beside it; they scroll away from the note and back.

The maintainer's requirement, in his words: nothing may prevent *viewing different types of information side by
side*. The agreed layout is a horizontal dashboard on top, a vertical menu bar on the left, and a split working
area with the current progress note on the left and tabs on the right.

This design re-homes what the window already shows into that frame. It adds no clinical capability.

## 2. Goals, non-goals, anti-goals

**Goals**

1. With a chart open, the current note stays on screen while the clinician reads medications, older notes,
   allergies, the identity and linking panels, or the staff panels beside it.
2. A dashboard of brief sections is on screen for as long as the chart is: patient, allergies, health
   issues, current medications, alerts and warnings. Brief means brief: the detail is in the tabs.
3. Two splitters, both draggable and both operable by keyboard: dashboard height, and the note/tabs divide.
   Their positions and the active tab are remembered (§8).
4. Every behaviour the window has today still works, through the same element ids, commands and doors.

**Non-goals** (each is a later step; do not build them here)

- The visual restyle (type, colour, density). It follows as its own design. This step styles the frame only as
  far as it must to be usable, with the eight colour variables `style.css` already has.
- Layout state in the node: the manifest, `cairn-gui-shell`'s `Workspace`, a preference table (approach C below).
- Tabs in the left pane, closing or reordering tabs, GP versus ED tab sets.
- Recording or showing health issues. The node holds no problem list yet (#1209). The dashboard reserves the
  section's room and says so in words (§5.3); nothing more.
- A patient photo, and a "History" tab. The node holds neither; they are left out.
- Any change to the front door's content, the who's-here picker, or the terminal lock.

**Anti-goals** (the step has failed if any of these is true, even if everything else works)

- A warning that exists only inside a tab that is not showing. This includes a warning on one medication line.
- A modal, or any panel that covers the note.
- Typed text lost by switching tabs, dragging a splitter, or resizing the window.
- Keyboard and screen-reader order that differs from the order on screen.
- The patient's name, the kind band or the allergy strip scrolled or squeezed out of sight while a chart is open.
- An element id renamed, or a guard test weakened rather than updated.

## 3. Constraints

- **Plain JS and CSS, no bundler, no new dependency** (`main.js` header, #332).
- **Native semantic elements only**, and **DOM order is clinical**: a warning sits above what it qualifies
  (`index.html` header comment). The frame's regions appear in the markup in the order they are read on screen.
- **Nothing carries meaning by colour alone** (`style.css` header comment).
- **No confirmation dialogs** (principle 3).
- **All sizing relative**, no fixed pixel layout (2026-07-12 design, decision 1).
- **On-screen data is never silently changed.** The existing re-read and stale-flag rules
  (`chart_stale.js`) are untouched; a hidden tab's content is re-read exactly as it is today.
- **No person's identity in browser storage.** The window keeps recent people in Rust memory only
  (`whos_here.js` header), and guards ban browser storage in `notes.js`, `whos_here.js` and `idle.js`.
- About thirty Rust test files read `index.html` and the scripts as text and pin the order of things in them
  (`source_guard::position`, about 110 call sites). Most pin order *within* a block that moves as a whole, and
  stay green. The rest are handled as §9 says.

## 4. Approaches

| | What | Trade-off |
|---|---|---|
| A | CSS grid places the existing markup; nothing moves in `index.html` | Cheapest, no test reddens. Keyboard and screen-reader order would no longer match the screen (the note is last in the markup, leftmost on screen). Rejected: that is the failure iced was retired for. |
| **B** | **Re-home the markup once; layout state lives in the window** | Ids unchanged, so the scripts keep working. One new script owns tabs and splitters. Some order guards must be updated. **Chosen by the maintainer, 2026-12-16.** |
| C | B, plus layout state in the node (manifest, `Workspace`, a preference table) | What the July design specified and what gives GP and ED different tab sets. Adds a database file, a window grant, commands and tests before anything looks different. Deferred; B's tab names match the manifest's so C later changes only where state comes from. |

## 5. The frame

```
┌──────────────────────────────────────────────────────────────────────────┐
│ title bar: who's here · signer strip · node state                         │
├──────┬───────────────────────────────────────────────────────────────────┤
│ rail │ DASHBOARD  patient │ allergies │ health issues │ medications │ alerts│
│      ├═══════════════════════════ splitter ══════════════════════════════┤
│ Find │ Progress note            ║ [Medications] [Past notes] [Allergies]  │
│ Staff│ (drafts, editor)         ║ [Identity] [Staff]                      │
│      │                          ║   the active tab's content              │
│      ├──────────────────────────╨────────────────────────────────────────┤
│      │ outcome line · Read this chart again                               │
└──────┴───────────────────────────────────────────────────────────────────┘
```

With no chart open there is no dashboard and no note; the tabs fill the workspace, and they are
`[Open chart for patient…] [Staff]` (§5.4).

**There are still exactly two surfaces, one at a time: `#front-door` and `#chart-view`.** The frame adds no
third. Every script that shows one and hides the other (`funnel.js`, `leave_chart.js`, `whos_here.js`) keeps
working unchanged, and "a chart is open" means what it means today: `#chart-view` is not hidden. (After a
failed close the view stays up with no patient, to say so; `leave_chart.js`.)

### 5.1 Title bar (always on screen)

`#provisioning`, `#node-wait`, `#whos-here-bar` (with the person menu) and `#session` (the signer strip), in
today's order. `#update-line` stays outside `<main>`, above everything, as it is.

### 5.2 Rail (always on screen)

Two entries.

- **Find another patient** is the existing `#close-chart` button, moved here with its single listener. It is
  shown only while a chart is open; with none open the "Open chart for patient…" tab is already showing.
- **Staff** opens the Staff tab (§5.4).

### 5.3 Dashboard (`<header id="identity">`; on screen for as long as the chart is)

The existing identity header becomes the dashboard and keeps its id. Five sections side by side
(maintainer, 2026-12-16: room for health issues; medications by name only, dosing lives in the tab).

Each section has a **pinned head** that never scrolls and a body that scrolls on its own. Text wraps; no
line is cut. The dashboard's splitter cannot make it shorter than its pinned heads.

| Section | Pinned head | Scrolling body |
|---|---|---|
| Patient | `#kind-band`, `#patient-heading` | `#identity-born`, `#identity-trust`, `#identity-id`, `#linked-charts-label`, `#linked-charts`, `#linked-charts-error` |
| Allergies | `#allergy-strip`, `#allergy-status` | A "Show all" button that opens the Allergies tab |
| Health issues | (none) | One sentence: "This window does not record health issues yet." |
| Medications | `#dash-meds-heading` | First, every line of `#chart-warnings` that is showing, repeated. Then one entry per medication row that is **current or carries a flag or a mark**: the Medication cell's text only. See below for the two additions. Then the unsigned lines, see below. |
| Alerts | `#dash-alerts-heading`, with the count | §6 |

The Medications section is **new drawing**. `main.js` keeps no list, so it is drawn where the table is:
called from `drawList`, `showUnshownList` and `clearDrawnList`. "Current" is the row's `current` field, not
its label. An entry is the drug's name and no dose, with two additions that a bare name would hide:

- **A status that is not plain "current" is said beside the name** (withheld, or ceased on a flagged line).
  A withheld drug shown as a bare name reads as a drug being taken.
- **A line that carries a flag or an allergy mark says so beside the name**, as a button that opens the
  Medications tab at that line. The flag's or mark's own text is too long for this column, so it is carried
  in full by the Alerts section (§6). A flagged line is listed even when ceased: a flag (the wrong-chart
  hazard among them) must never be visible only in a tab.

**Unsigned lines are listed too** (maintainer, 2026-12-17), after the chart's own: each line of the unsigned
medication list on screen (`med_list.js`'s `medLines`, the list of the person named in who's here), greyed
and saying "unsigned" in words, with a **Sign…** button beside it. The entry is the drug as Rust read it, or
the words as typed until it has. The button opens the Medications tab at that line; it does not sign from
the dashboard. A tick vouches only for the warnings drawn on its line, and the dashboard shows neither the
dose nor the read-back, so a signature pressed here would attest words the signer cannot see. Signing a line
where it is listed, without the tab, is a change to batch charting and is not part of this step.

> [!NOTE]
> **Superseded the same day (maintainer, 2026-12-17): "'Sign…' allows signing there and then."** The
> paragraph above is how the frame was first built; this is how it stands.
>
> - **What is signed is on screen.** An entry that can be signed shows its whole line and its warnings in
>   words, in the Medications tab's own wording: an unsigned line with its press word, typed words, read-back
>   and marks; a charted line that needs signing with its dose. A signed medication stays a name.
> - **An unsigned line has its own Sign**, which ticks that line (the same vouch a hand tick makes) and signs
>   it and no other, through the list's one Sign. Where the tab would not let the line be ticked (not read
>   yet, a reason owed, the list held on another terminal) the button reads "Open in list…" and opens it.
> - **"Open in list…" in three more places**, each for its own reason: while any line is set aside; while the
>   line is open in the editor (its warnings are drawn there, not on the entry); and while no chart list is
>   drawn (the Sign would do nothing). The set-aside rule is **a call for the maintainer to confirm**
>   (2026-12-17). A Sign records a version set aside beside an already-charted line by itself, whatever is
>   ticked, and one set aside beside a list line with that line when it is charted; one whose list line is not
>   charted stays (`med_list_sign.rs`). No entry shows either, so the dashboard blocks on any set-aside line,
>   broader than those two cases need.
> - **A press on words that have changed signs nothing.** If an entry's words, or the sign-off button's, are
>   not the words drawn when it was pressed, the dashboard is drawn again and nothing is signed; an entry
>   then opens its line in the list.
> - **Focus never moves onto Sign by itself.** When an entry is redrawn under the clinician, focus goes to its
>   button with the same words, else to the one in the same place unless that is a *Sign*, else to the entry
>   itself; when the sign-off button hides while it has focus, focus goes to the "Current medications" heading.
> - **Charted lines are signed together**, by the tab's own sign-off button repeated in the dashboard ("Sign
>   off N unsigned medication(s)"). The node's sign-off signs every such line in one gesture and cannot sign
>   one; a per-line sign-off would be a new node capability with its own design.
> - **The outcome is said in the bottom line**, so a press made with another tab showing is never silent.
> - The dashboard still writes nothing by itself: it runs the two gestures the tab already has.

Three points were settled while building (2026-12-17; the first is a call for the maintainer to confirm):

- **A charted line that still needs a signature says so.** A chart entry the sign-off gesture will sign
  (`will_be_signed`: no signature, an out-of-date one, or one from a repudiated key) ends "— needs signing"
  and shows its dose. It is **not** greyed (confirmed by the maintainer the same day): the drug is on the
  record, and the table does not grey it either. It has no button of its own; see the note above.
- **Silence never reads as checked.** An unsigned entry says "not checked", in the tab's own words, until the
  node has read the line and checked it.
- **An unsigned line with no words yet is not listed.** There is nothing to name and nothing to sign.

The final review settled seven more (2026-12-17; the read guard and the place of the warnings' copy are the
controller's calls, for the maintainer to confirm):

- **"Sign off N" sits after the lines it signs**, in the section's scrolling body (as `#sign-off` follows the
  table), not in the pinned head: it scrolls with those lines and is never read apart from them.
- **The chart's warnings, copied above the names, top the section's scrolling body**, not its pinned head. A
  head that never scrolls cannot hold sentences of unbounded length: three of them, in a column about 126 px
  wide on a 1000 × 720 window, made the head taller than the whole workspace, pushing the note and the tabs
  off screen and leaving the names no room. They still come before the names and are on screen at the
  body's scroll top, and the alerts section lists and announces the same warnings. The head holds the
  heading alone.
- **An entry leaves out the tab's "not ticked: Sign leaves it unsigned".** That is true of the tab's Sign and
  false of the entry's own, which ticks the line. Every other state word is copied.
- **A line's Sign has a read guard of 0.8 s**, as Register has. It is armed by any change to the summary's
  scroller: one of its lists (the warnings' copy, the names, the unsigned entries) redrawn with a change, or
  "Sign off N" shown, hidden or reworded; a redraw that changed nothing never arms it, or steady re-reads
  would lock Sign out. A Sign pressed within 0.8 s ticks and signs nothing, and "The medication summary has
  just changed. Read the line, then press Sign again." is added to the bottom line, never put in place of what
  a re-read just said there, and never doubled: pressed again, the same line is said again. The sign-off
  button has no guard: it checks its own words instead.
- **A stale refusal keeps what the re-read said.** When the bottom line changed during a press, the press's
  words are added to it if missing, never put in its place, so "the chart has been read again" and what
  changed stay on screen.
- **Words that must stay in sight sit in pinned heads**: the allergy strip's outcome under the strip, and the
  alerts heading with its count ("Alerts and warnings (3)"; bare when none). Why a combined record's member
  identities are not shown stays in the patient section's body, after the member lines it replaces: it is a
  long sentence plus a raw error, which would fill a head that never scrolls, and it is an alert, so it is
  spoken when it appears.
- **Focus goes to the section's heading** when the entry or alert line it was on is gone (a line signed, a
  warning resolved), never to the page and never to a Sign.

**The chart's warnings are shown twice on purpose** (maintainer, 2026-12-17: "a feature"): above the
medication names they qualify, and in the alerts section.

### 5.4 Workspace

**Left pane, the current note** (`<section id="notes">`, keeping its id and `#notes-heading`):
`#notes-error`, `#note-drafts`, `#new-note`, `#note-editor`, `#note-status`. It has no tabs.
`#notes-error` sits here, first, because one read fills both the drafts and the past notes and its failure
is said only there; the left pane is always on screen and comes first in reading order.

**Right pane, six tabs.** Names match the manifest's `TabId`s where one exists. The first is shown only
while no chart is open; the next four only while one is.

| Tab (`TabId`) | Content, in today's relative order |
|---|---|
| Open chart for patient… (`open-chart`) | `#front-door`, unchanged inside: find, register, the two trays |
| Medications (`medications`) | `#possible-duplicates` (only while there is a possible duplicate; see below), `#chart-warnings`, `#allergy-check-failed`, `#versions-not-read`, `#med-chart`, `#med-table`, `#empty-message`, `#sign-off` |
| Past notes (`past-notes`) | `#notes-withheld`, `#note-list`, `#note-slips`, `#note-move-exceptions`, `#note-arriving`, `#note-move-outcome`, `#note-discards` |
| Allergies (`allergies`) | The contents of `#allergy-details`: the full lists, the line templates, the entry form. The element keeps its id but is no longer a collapse control: no `<summary>` is shown inside the tab, and the content is always open while the tab is. |
| Identity (`demographics`) | `#record-links-label`, `#record-links`, `#record-links-error`, `#duplicate-check` (the duplicate check's state), `#same-person`, `#link-panel`, `#unlink-panel` |
| Staff (`staff`) | `#enrol-staff`, `#rekey-staff`, `#superuser-panel`, `#supervision-panel`, `#my-supervisees`, `#change-passphrase`, unchanged inside |

**The possible-duplicate banner and the duplicate check's state are split** (the maintainer's ruling
2026-12-18, human pass). The banner in *Medications* is shown only for what matters beside the list: an
entry, its "N more" line, or its read failing (Rust's `banner_silent`). The check's state lines ("not yet
run since its identity details last changed", "never run on this node") have nothing for a clinician to
press, since the node's matcher worker runs the check, so they sit in *Identity*'s `#duplicate-check`, right
before *Same person as…*, and in the alerts section. Accepted cost: *Medications* no longer says "not
checked" beside the list; an absent banner there means no candidate is open, never "checked".

**Past notes reads as notes, the audit at the foot** (the maintainer's ruling 2026-12-18, human pass). Each
part of a note reads "{its writer}, {its time and date}" (time first, the date always written, an unstated
time still "no stated time · writing began …" per ADR-0087 decision 2), then its text, part after part.
Signature words ("signed by …", "every part signed", "Added: …", vouches) are the audit trail's: the
"{n} parts" disclosure at the note's foot, closed by default, "1 part" on a one-part note so no byline is
lost. They leave the face only while all is well: an unsigned or unverifiable part, a co-sign still owed or
an unconfirmed key (a vouch's included) stays on it in the node's words, once, under the first line: the
state's words, then the byline of every part in trouble, each naming itself (`notes_face.rs`). The author
keeps "(student)": who wrote the part, not a signature state.

Inactive tab panels are hidden with the `hidden` attribute and stay in the document.

**With no chart open** (maintainer, 2026-12-17) the dashboard, the note pane and the four chart tabs are
hidden, the tab pane fills the workspace, and **"Open chart for patient…" is the active tab**: at launch,
and after every close of a chart, whichever tab was showing. **Staff** is the only other tab then. With a
chart open the "Open chart for patient…" tab is not shown; the rail's Find another patient is the way to it,
because finding another patient closes this chart first.

`#front-door` is still shown and hidden by the scripts that do so today; the tab only frames it.

### 5.5 Bottom line (on screen while a chart is open)

`#outcome` and `#reread`, across the bottom of the workspace (§5.7). `main.js`, `holds.js` and `chart_stale.js`
report through `#outcome` for acts in more than one tab, and the house rule is "never a dialog; never
silence". `#reread` is the way out that failure sentences name, so it sits beside them and never scrolls.

### 5.6 Narrow windows

Below a width where two panes cannot both be read, the dashboard's sections, the note pane and the tab pane
stack in markup order, and the splitters are hidden. The tabs remain tabs. This needs no script.

### 5.7 Where each region sits in the markup (settled while planning, 2026-12-17)

The front door and the Staff tab must work with no chart open, so the tab pane cannot live inside
`#chart-view`. The order in `<main>` is: the title bar, the rail, then one workspace holding `#chart-view`
(the dashboard, its splitter, the note pane), the pane splitter, the tab pane (the tab list and all six
panels, `#front-door` inside the first) and the bottom line.

- `#chart-view` holds only the dashboard and the note pane. It is laid out as if its children were the
  workspace's own (`display: contents`), so the dashboard spans the note and the tabs.
- The four chart tabs, their panels and the bottom line are marked chart-only, and one stylesheet rule hides
  them whenever `#chart-view` is hidden. No script has to remember to; `clearChart` has already emptied them.
  The "Open chart for patient…" tab and its panel are hidden by the opposite rule.
- The window's content policy allows no inline style. The splitters set their positions through the style
  object, never through a `style` attribute.

## 6. The alerts section

This is the one piece of new clinical behaviour, and it exists to prevent the first anti-goal.

- **What it mirrors.** Every chart-level warning that lives in a tab. The sources are named in one place, by
  selector. At least: `#chart-stale`, `#chart-unshown`, `#chart-incomplete`, `#chart-withheld`,
  `#chart-elsewhere`, `#allergy-check-failed`, `#versions-not-read`, `#stat-not-read` (made at runtime by
  `med_stat.js`), `#possible-duplicates`, `#duplicates-checks`, `#record-links-error`, `#notes-withheld`,
  `#link-problems`, `#unlink-problems`, and any `role="alert"` inside a tab panel, id or none. The builder completes the list by
  reading every warning that now lives in a tab.
- **Per-line medication warnings are mirrored too**: every flag row and allergy-mark row under a medication
  line gets a line of its own here, led by the drug's name. This is general: it is not keyed on the warning
  being an allergy (interactions and dosing warnings will follow the same path). An unsigned line's warnings
  are mirrored the same way (§5.3).
- **How.** Whenever a source is shown, hidden or reworded, the section is redrawn: one line per shown source,
  carrying the source's own text, as a button that opens the source's tab and moves focus to it. It is redrawn
  from the elements themselves, by one observer, so no existing script has to know the dashboard exists and a
  future script cannot forget to tell it.
- **Two lists, by how the source speaks.** A source that is itself a live region (`role="alert"` or
  `role="status"`) is mirrored in a polite live region: raised in a hidden tab, it would otherwise never be
  spoken. An **ambient** source is mirrored in a plain list that makes no sound. `#possible-duplicates` and
  the duplicate check's state, `#duplicates-checks`, are ambient by specification (they take no focus, make
  no sound and are never re-popped) and stay so here.
- **The duplicate banner's line** says "Possible duplicate records" and the count only when the banner lists
  entries, and opens *Medications*. When the banner is up for another reason (a read fault, or only its "N
  more" line) the line carries that sentence instead. It never asserts duplicates nobody found. The check's
  state (such as "Duplicate check status unknown") is its own line, in its own words, opening *Identity*
  (the maintainer's ruling 2026-12-18, human pass).
  When the banner holds entries back ("N more … not shown here") the count reads "(N+)": a plain count would
  state a total that is false (settled while building, 2026-12-17).
- **A line is spoken once.** A re-read that redraws the same words is silent, and as soon as any spoken
  line is resolved the announcer is emptied, so it never keeps the words of a warning that has gone.
- When there is nothing to show it says so in words ("No warnings on this chart"), never blank.

## 7. Moving between regions

- **An act that opens or focuses something in another tab opens that tab first.** One function does it.
  Known callers: "Same person as…", a link's and a judgement's "Review…", the duplicate banner's Review, the
  dashboard's "Show all", an addendum or a draft opened from Past notes (focus goes to the editor on the
  left), the de-label offer from the medication list, and the person menu's jumps (`person_menu.js` uses
  `scrollIntoView` today). About fifteen scripts call `.focus()`; the builder checks each.
- **Tabs** follow the WAI-ARIA tabs pattern: a `tablist` of `tab` buttons with `aria-selected` and
  `aria-controls`, arrow keys between tabs, `tabpanel`s.
- **Splitters** follow the WAI-ARIA window-splitter pattern: `role="separator"`, focusable, arrow keys move
  it, `aria-valuenow` says where it is. Dragging uses pointer events.
- **F6 and Shift+F6** move focus between the regions (title bar, rail, dashboard, note, tabs; with no
  chart open: title bar, rail, tabs).
- **A typed medication line is finished when focus leaves it** (`med_chart.js`); that is today's behaviour and
  a tab press or F6 is one more way to leave. The text is not lost: it becomes an unsigned line in the list.

## 8. Remembered layout

- What: dashboard height, the note/tabs divide, the active tab.
- Defaults: dashboard 25% of the height, panes half and half, Medications active.
- Limits: dashboard no shorter than its pinned heads and no taller than 50%; either pane no narrower than
  20%. A stored value that is missing, unreadable or out of range falls back to the default. It is never a
  broken layout and never an error message.
- **One layout per terminal** (maintainer, 2026-12-17: acceptable for now). It is kept in `localStorage`
  and holds three values and no identity. A layout per person would write the staff ID of everyone who used
  a terminal to its disk in the clear, against §3's storage rule; it arrives with approach C, in the node.
  On a shared terminal a clinician inherits the last person's splitter positions. The builder confirms
  `localStorage` survives a restart of the Tauri webview; if it does not, the layout lasts for the session.

## 9. Tests

- **Source guards (Rust, as today).**
  - A guard whose fact survives the move is updated to pin it in its new place.
  - Three guards pin a position this design deliberately reverses. Each is rewritten to pin the new
    position, and its comment says what changed and why:
    `allergies_webview_tests.rs` (the strip *and* `#allergy-details` inside the header: the strip stays, the
    details move to their tab), `read_again_webview_tests.rs` (`#reread` after the header: still true, now
    on the bottom line), `notes_webview_tests.rs` (notes under the medication list: the note now precedes
    it).
  - New guards: the regions' order in the markup (title bar, rail, dashboard, note, tab panels, bottom
    line); every alerts source that is an id in `index.html` sits inside a tab panel, and one made at runtime
    names the script that makes it; each tab has its panel and its ARIA wiring; `#outcome` and `#reread` are
    outside every tab panel; `#close-chart` still has exactly one listener; the new script stores no
    identity.
- **Headless walk** (the stub-`invoke` recipe, in Chromium and WebKit, asserting *visibility*, not text):
  open a chart; type in the note; type a medication line, leave it and find it in the unsigned list; visit
  every tab and return, the note's text intact; raise each alerts source in a hidden tab and see its line;
  press that line and land on the warning; flag a medication line and, with another tab active, see its
  marker beside the name and its full text in the alerts; withhold a drug and read "withheld" beside its
  name; move both splitters by keyboard and fail to squeeze the name off screen; reload and
  find the layout restored; close the chart from any tab and land on "Open chart for patient…"; open
  Staff with and without a chart; type an unsigned line and find it greyed in the dashboard, its Sign
  signing that line alone and its Open in list… leading to the line; narrow the window.
- **Owed by a human** (new RUNBOOK section): a VoiceOver pass over the frame, and the paper-parity
  stopwatch below. The RUNBOOK's existing sections are searched for location words ("below", "scroll",
  "above the list") that the move makes untrue.

## 10. Paper-parity (for the plan's §1.2 section)

- **Paper counterpart:** the open folder on the desk. The progress-note page lies in front of the writer;
  the medication chart or an older note is laid beside it; the cover's identity and allergy stickers stay
  in view.
- **Steps:** paper, 1 act to lay another page beside the note. Today's window, 2 (scroll away, scroll
  back) and the note is out of sight in between. This frame, 1 (press a tab), 0 when it is already showing.
- **Time and cognitive load:** measured by the human pass in §9.

## 11. Left to the builder

- The new elements' ids and class names, and the grid's exact construction.
- Whether the observer in §6 is a `MutationObserver` or a redraw called from shared show/hide helpers, if
  every source already passes through them.
- How a warning already on screen in the active tab avoids being announced twice.
- Whether `#allergy-details` stays a `<details>` forced open or becomes a plain element with the same id;
  either way every script that reads or sets `.open` on it (`allergies.js`'s `clearAllergies` among them) is
  checked.
- The width at which §5.6's fallback applies.
- The order of work, provided every commit leaves the window usable.
