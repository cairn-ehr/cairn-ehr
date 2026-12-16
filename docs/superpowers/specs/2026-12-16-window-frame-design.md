# Design — the window's frame: dashboard, rail, and a split workspace

- **Date:** 2026-12-16
- **Status:** Draft, awaiting the maintainer's approval.
- **Layer:** L3 reference UI ([ADR-0021](../../spec/decisions/0021-layering-the-node-api-and-ui-pluralism.md)).
  No event, door, command, grant or database file changes. No ADR and no spec change.
- **Builds:** the layout agreed in the
  [2026-07-12 shell design](2026-07-12-clinician-reference-gui-shell-design.md) (§2 decisions 1 and 2, §5),
  which the Tauri window never received.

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
   allergies or the identity and linking panels beside it.
2. A dashboard of brief sections is on screen for as long as the chart is: demographics, allergies, current
   medications, alerts and warnings.
3. Two splitters, both draggable and both operable by keyboard: dashboard height, and the note/tabs divide.
   Their positions and the active tab are remembered per person on that terminal.
4. Every behaviour the window has today still works, through the same element ids, commands and doors.

**Non-goals** (each is a later step; do not build them here)

- The visual restyle (type, colour, density). It follows as its own design. This step styles the frame only as
  far as it must to be usable, with the eight colour variables `style.css` already has.
- Layout state in the node: the manifest, `cairn-gui-shell`'s `Workspace`, a preference table (approach C below).
- Tabs in the left pane, opening or closing or reordering tabs, GP versus ED tab sets.
- Dashboard sections for a patient photo and for chronic diseases. The node holds neither yet (the problem
  list is #1209). They are left out, not shown empty.
- A "History" tab, for the same reason.
- Any change to the front door's content, the who's-here picker, or the terminal lock.

**Anti-goals** (the step has failed if any of these is true, even if everything else works)

- A warning that exists only inside a tab that is not showing.
- A modal, or any panel that covers the note.
- Typed text lost by switching tabs, dragging a splitter, or resizing the window.
- Keyboard and screen-reader order that differs from the order on screen.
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
- About thirty Rust test files read `index.html` and the scripts as text and pin the order of things in them
  (`source_guard::position`, about 110 call sites). Most pin order *within* a block that moves as a whole, and
  stay green. Those the move reddens are updated in the same PR to pin the same clinical fact in its new place.

## 4. Approaches

| | What | Trade-off |
|---|---|---|
| A | CSS grid places the existing markup; nothing moves in `index.html` | Cheapest, no test reddens. Keyboard and screen-reader order would no longer match the screen (the note is last in the markup, leftmost on screen). Rejected: that is the failure iced was retired for. |
| **B** | **Re-home the markup once; layout state lives in the window** | Ids unchanged, so the scripts keep working. One new script owns tabs and splitters. State is per person per terminal. Some order guards must be updated. **Chosen by the maintainer, 2026-12-16.** |
| C | B, plus layout state in the node (manifest, `Workspace`, a preference table) | What the July design specified and what gives GP and ED different tab sets. Adds a database file, a window grant, commands and tests before anything looks different. Deferred; B's tab names match the manifest's so C later changes only where state comes from. |

## 5. The frame

```
┌──────────────────────────────────────────────────────────────────────────┐
│ title bar: who's here · signer strip · node state                         │
├──────┬───────────────────────────────────────────────────────────────────┤
│ rail │ DASHBOARD  demographics │ allergies │ medications │ alerts         │
│      ├═══════════════════════════ splitter ══════════════════════════════┤
│ Find │ Progress note            ║ [Medications] [Past notes] [Allergies]  │
│ Chart│ (drafts, editor)         ║ [Identity]                              │
│ Staff│                          ║   the active tab's content              │
│      ├──────────────────────────╨────────────────────────────────────────┤
│      │ outcome line                                                       │
└──────┴───────────────────────────────────────────────────────────────────┘
```

### 5.1 Title bar (always on screen)

`#provisioning`, `#node-wait`, `#whos-here-bar` (with the person menu) and `#session` (the signer strip), in
today's order. `#update-line` stays outside `<main>`, above everything, as it is.

### 5.2 Rail (always on screen)

Three entries. The rail chooses what the workspace shows; it is not a second tab strip.

- **Find a patient** shows `#front-door`. With a chart open it is today's `#close-chart` act and is labelled
  as that button is ("Find another patient"). The chart closes exactly as it does today (`leave_chart.js`).
- **Chart** shows the open chart's workspace. Disabled when no chart is open.
- **Staff** shows the six staff panels (`#enrol-staff`, `#rekey-staff`, `#superuser-panel`,
  `#supervision-panel`, `#my-supervisees`, `#change-passphrase`). It does **not** close an open chart: the
  dashboard stays, and **Chart** returns to the note.

### 5.3 Dashboard (shown only while a chart is open)

Four sections side by side. Each scrolls on its own. A section never cuts a line silently: text wraps, and
the section scrolls.

| Section | Content | Source |
|---|---|---|
| Demographics | `#kind-band`, `#patient-heading`, `#identity-born`, `#identity-trust`, `#identity-id`, `#linked-charts-label`, `#linked-charts`, `#linked-charts-error`, `#reread` | Moved as they are. |
| Allergies | `#allergy-strip`, `#allergy-status`, and a "Show all" control that opens the Allergies tab | Moved as they are. |
| Medications | One line per medication that is not ceased: its Medication, Dose and Status cell text | **New drawing**, from the list `main.js` already holds. No new command. Any "list is incomplete / withheld / could not be shown" warning is repeated first, above the lines. |
| Alerts | One line per warning currently shown anywhere in a tab | **New drawing**, see §6. |

### 5.4 Workspace (while a chart is open)

**Left pane, the current note.** From `#notes`: `#note-drafts`, `#new-note`, `#note-editor`, `#note-status`.
It has no tabs.

**Right pane, four tabs.** The tab names match the manifest's `TabId`s where one exists.

| Tab (`TabId`) | Content, in today's relative order |
|---|---|
| Medications (`medications`) | `#possible-duplicates`, `#chart-warnings`, `#allergy-check-failed`, `#versions-not-read`, `#med-chart`, `#med-table`, `#empty-message`, `#sign-off` |
| Past notes (`past-notes`) | `#notes-withheld`, `#notes-error`, `#note-list`, `#note-slips`, `#note-move-exceptions`, `#note-arriving`, `#note-move-outcome`, `#note-discards` |
| Allergies (`allergies`) | The contents of `#allergy-details`: the full lists, the line templates, the entry form. The element keeps its id and stays open. |
| Identity (`demographics`) | `#record-links-label`, `#record-links`, `#record-links-error`, `#same-person`, `#link-panel`, `#unlink-panel` |

Inactive tab panels are hidden with the `hidden` attribute and stay in the document, so text typed in one
(a medication line, an allergy entry, a link search) is still there on return.

### 5.5 Outcome line (always on screen while a chart is open)

`#outcome` moves out of the Medications area to a line across the bottom of the workspace. `main.js`,
`holds.js` and `chart_stale.js` report through it for acts in more than one tab, and the house rule is
"never a dialog; never silence".

### 5.6 With no chart open

The dashboard is hidden. The workspace shows `#front-door` at full width, unchanged inside, or the staff
panels when **Staff** is chosen.

### 5.7 Narrow windows

Below a width where two panes cannot both be read, the frame falls back to one column in markup order, and
the splitters are hidden. Because the markup order is the reading order, this needs no script.

## 6. The alerts section

This is the one piece of new clinical behaviour, and it exists to prevent the first anti-goal.

- A fixed list of warning elements is named in one place (at least: `#chart-stale`, `#chart-unshown`,
  `#chart-incomplete`, `#chart-withheld`, `#chart-elsewhere`, `#allergy-check-failed`, `#versions-not-read`,
  `#possible-duplicates`, `#record-links-error`, `#notes-withheld`, `#notes-error`, `#link-problems`,
  `#unlink-problems`). The builder completes the list by reading every `role="alert"` and every warning
  paragraph that now lives in a tab.
- Whenever one of them is shown, hidden or reworded, the alerts section is redrawn: one line each, carrying
  the warning's own text (for `#possible-duplicates`, its heading), as a button that opens the warning's tab
  and moves focus to the warning.
- It is redrawn from the elements themselves, by one observer, so no existing script has to know the
  dashboard exists and a future script cannot forget to tell it.
- The section is a polite live region. A warning raised in a hidden tab is otherwise never spoken.
- When there is nothing to show it says so in words ("No warnings on this chart"), never blank.

## 7. Moving between regions

- **An act that opens or focuses something in another tab opens that tab first.** One function does it.
  Known callers: "Same person as…", a link's and a judgement's "Review…", the duplicate banner's Review, the
  allergy strip's "Show all", an addendum or a draft opened from Past notes (focus goes to the editor on the
  left), the de-label offer from the medication list, and the person menu's jumps (`person_menu.js` uses
  `scrollIntoView` today). About fifteen scripts call `.focus()`; the builder checks each.
- **Tabs** follow the WAI-ARIA tabs pattern: a `tablist` of `tab` buttons with `aria-selected` and
  `aria-controls`, arrow keys between tabs, `tabpanel`s.
- **Splitters** follow the WAI-ARIA window-splitter pattern: `role="separator"`, focusable, arrow keys move
  it, `aria-valuenow` says where it is. Dragging uses pointer events.
- **F6 and Shift+F6** move focus between the regions (title bar, rail, dashboard, note, tabs).

## 8. Remembered layout

- What: dashboard height, the note/tabs divide, the active tab.
- Where: the webview's `localStorage`, keyed by the person named in who's here. Nothing clinical is stored.
- Defaults: dashboard 25% of the height, panes half and half, Medications active.
- Limits: dashboard 10% to 50%; either pane no narrower than 20%. A stored value that is missing, unreadable
  or out of range falls back to the default. It is never a broken layout and never an error message.
- Known limit, accepted: the layout does not follow a person to another terminal. Approach C fixes that.

## 9. Tests

- **Source guards (Rust, as today).** Update each guard the move reddens. Add guards for: the regions'
  order in the markup (title bar, rail, dashboard, note, tab panels, outcome line); every id in the alerts
  list exists in `index.html` and sits inside a tab panel; each tab has its panel and its ARIA wiring;
  `#outcome` is outside every tab panel.
- **Headless walk** (the stub-`invoke` recipe, in Chromium and WebKit, asserting *visibility*, not text):
  open a chart; type in the note and in a medication line; visit every tab and return, text intact; raise
  each warning in a hidden tab and see its line in the alerts section; press that line and land on the
  warning; move both splitters by keyboard; reload and find the layout restored; narrow the window and
  read one column.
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
- Whether the observer in §6 is a `MutationObserver` or a redraw called from the two or three shared
  show/hide helpers, if every warning already passes through them.
- How a warning already on screen in the active tab avoids being announced twice.
- The width at which §5.7's fallback applies.
- The order of work, provided every commit leaves the window usable.
