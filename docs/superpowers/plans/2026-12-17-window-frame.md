# The window's frame (dashboard, rail, split workspace) — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for
> tracking.

**Goal:** With a chart open, the current progress note stays on screen beside a tab of the clinician's
choosing, under a dashboard that is always in view; nothing the window does today stops working.

**Architecture:** The existing markup is re-homed once in `index.html`, every element id unchanged, so the
forty scripts keep working. Two new classic scripts own what is new: `frame.js` (tabs, splitters, remembered
layout, region keys) and `dashboard.js` (the medication summary and the alerts mirror). No Rust command, door,
grant or database file changes.

**Tech stack:** plain JS and CSS in a Tauri 2 webview (no npm, no bundler); Rust source guards
(`cairn-gui-tauri`'s `*_webview_tests.rs`); a throwaway Playwright walk in Chromium and WebKit.

**Spec:** [`specs/2026-12-16-window-frame-design.md`](../specs/2026-12-16-window-frame-design.md). Read it
first; section numbers below (§5.3, §6, …) are its.

All paths are under `cairn-gui/cairn-gui-tauri/` unless they start with `docs/` or `crates/`.

## Rulings and calls

**The maintainer's rulings, 2026-12-17** (in the design; repeated here because they shape the tasks):

- One layout per terminal, for now.
- With no chart open, the active tab is "Open chart for patient…". It holds the front door.
- Unsigned medication lines are listed in the dashboard, greyed, each with a sign button.
- The chart's warnings shown twice in the dashboard (above the medication names, and in the alerts section)
  are a feature.
- Built subagent-driven.

**Calls made in writing this plan (for the maintainer to check):**

1. **The dashboard's button on an unsigned line is "Sign…" and opens the Medications tab at that line.** It
   does not sign from the dashboard: a tick vouches only for the warnings drawn on its line, and the
   dashboard shows neither the dose nor the read-back. Per-line signing outside the tab would be a change
   to batch charting, with its own design.
   **Overruled by the maintainer, 2026-12-17** ("'Sign…' allows signing there and then"): see Task 6. Tasks
   1–5 were built to this call; Task 6 replaces it.
2. **The tab pane and the bottom line sit beside `#chart-view`, not inside it** (design §5.7). One stylesheet
   rule hides the chart's tabs, panels and bottom line whenever `#chart-view` is hidden, and the opposite
   rule hides the "Open chart for patient…" tab while a chart is open.
3. **The "Open chart for patient…" tab is not shown while a chart is open.** Finding another patient closes
   the open chart first, and that is the rail's button.
4. **`#allergy-details` becomes a plain `<div>` with the same id**, and its `<summary>` goes. A `<details>`
   with no visible summary could be closed by `clearAllergies` and never reopened.
5. **The Staff tab is never the remembered tab.** A chart always opens on a chart tab.
6. **The alerts section speaks a warning only when its own tab is hidden.** A warning in the showing tab is
   announced by its own element; the dashboard lists it without saying it twice.
7. **The narrow-window fallback applies below 60rem.**
8. **Two new sentences are worded in the window**, not in Rust: "No current medications." and "No medication
   list is shown." Each is pinned by a guard, as `LIST_NOT_SHOWN` is.

## Global Constraints

- Plain JS and CSS. No bundler, no new dependency, classic scripts only (no `defer`, `async`, `module`).
- **No element id is renamed.** No guard is weakened: a guard is updated to pin its fact in the new place.
- Native semantic elements only. A tab is a `<button role="tab">`; a splitter is a focusable
  `role="separator"`. No `<dialog>`, `confirm(`, `alert(` or `prompt(`.
- The markup's order is the order on screen (design §5.7).
- Nothing carries meaning by colour alone. Use the eight variables `style.css` already has.
- All sizing relative (`%`, `fr`, `rem`, `vh`); no fixed pixel layout.
- **No inline style.** The window's content policy is `style-src 'self'` (`tauri.conf.json`). Positions are
  set with `element.style.setProperty(...)`, never a `style` attribute and never `setAttribute("style", …)`.
- **No person's identity in browser storage.** `localStorage` holds one key, `cairn.frame.layout`, with
  exactly `dash`, `split` and `tab`.
- A JS variable holding a DOM table row is never named `row`: `fields_read_in(js, "row")` reads `row.` as a
  field of the Rust row.
- Every script under 500 lines (house rule). Comments say why, for a junior developer.
- Commit messages end with a `Co-Authored-By:` line naming the model that wrote the change. Never write
  "closes/fixes #N" unless the commit closes that issue (the commit-msg hook checks).

## Review Focus

Each line is pinned by a walk step in the task named.

1. **A chart closes while any tab is showing** (Find another patient, or a who's-here switch): no panel,
   tab or outcome line of that chart stays on screen, and "Open chart for patient…" is the active tab.
   (Task 1)
2. **The stored layout is garbage, out of range, names the Staff tab, or storage throws**: the defaults apply
   and nothing is said. (Task 2)
3. **The window shrinks, or the allergy strip wraps to more lines, after the dashboard was dragged to its
   minimum**: the name, the kind band and the strip are still fully in view. (Task 2)
4. **A re-read redraws a warning with the same words while its tab is hidden**: it is not spoken again.
   (Task 3)
5. **The medication list could not be drawn or is not read yet**: the dashboard never reads as "no
   medications". (Task 4)

## File structure

| File | Responsibility |
|---|---|
| `src-ui/index.html` | The re-homed markup (Task 1); dashboard sections (Tasks 3, 4) |
| `src-ui/style.css` | The frame's grid, panes that scroll on their own, the chart-only rule, the narrow fallback |
| `src-ui/frame.js` (new) | Tabs, `revealInTab`, chart open/close, rail; then splitters, layout memory, F6 |
| `src-ui/dashboard.js` (new) | The alerts mirror and chart-warning copy; then the medication summary |
| `src/frame_webview_tests.rs` (new) | Every guard this plan adds |
| `src/command_registry_tests.rs` | Its script list gains the two new scripts |
| `results/RUNBOOK.md` | §46: the human pass |

## The walk rig (built in Task 1, extended by every task)

There is no committed rig; follow the house recipe. In a scratch directory outside the repo (`$WALK`):

- `site/`: a copy of `src-ui/`, with `<script src="stub.js"></script>` inserted before `main.js`.
- `site/stub.js`: defines `window.__TAURI__ = { core: { invoke } }` before `main.js` loads. `invoke` answers
  every command the scripts call (`grep -oh 'invoke("[a-z_]*"' src-ui/*.js | sort -u`) with a payload shaped
  as the Rust `Serialize` struct for it, records calls in `window.__calls`, and reads `window.__mode` to
  switch answers. Fixture: one patient, "Edith SAMPLE", whose list has a plain current drug, a withheld drug,
  a current drug with one flag, a ceased drug with no flag, a ceased drug with one flag, and a current drug
  with one allergy mark; one possible duplicate; one signed note and one draft.
- `walk.py`: `uv run --with playwright==1.49.1 python walk.py chromium` and `… webkit`. Serve `site/` with
  `context.route` (WebKit cannot reach a local server). Assert **visibility** with
  `expect(locator).to_be_visible()` / `.to_be_hidden()`, never text alone. Collect `pageerror` events and
  fail on any.

Each task adds its walk steps **first**, sees them fail, then implements. The rig is not committed; the walk's
final output goes in the PR body.

---

### Task 1: Re-home the markup, with working tabs

**Files:**
- Modify: `src-ui/index.html`, `src-ui/style.css`
- Create: `src-ui/frame.js`
- Modify: `src-ui/link.js:66,94`, `src-ui/unlink.js:87,166`, `src-ui/med_list_delabel.js:81-82`,
  `src-ui/person_menu.js:178-179,189-190`, `src-ui/funnel.js:493`, `src-ui/leave_chart.js:106`,
  `src-ui/whos_here.js:194,269`, `src-ui/allergies.js:415`
- Create: `src/frame_webview_tests.rs`; modify `src/main.rs` (one `mod` line, in alphabetical place),
  `src/command_registry_tests.rs` (the `webview` list), `src/waiting_webview_tests.rs` (its `SCRIPTS` list)
- Modify guards: `src/allergies_webview_tests.rs:68-84`, `src/read_again_webview_tests.rs:23-46`,
  `src/notes_webview_tests.rs:229-233`, `src/allergy_overlays_webview_tests.rs:19-24`,
  `src/delabel_webview_tests.rs:62`, and any guard that pins whitespace the re-indent changes

**Interfaces — produces (all top-level in `frame.js`):**
- `const CHART_TABS = ["medications", "past-notes", "allergies", "demographics"];`
- `function openTab(name)`: selects tab `name` (one of `CHART_TABS`, `"open-chart"` or `"staff"`) and hides
  every other panel with `hidden`. Any other name does nothing. Moves no focus.
- `function revealInTab(node)`: if `node` is inside a `[role="tabpanel"]` that is hidden, `openTab`s it.
  Returns `node`, so callers chain `.focus()` or `.scrollIntoView()`.
- `function chartIsOpen()`: `!el("chart-view").hidden`.
- `const layout = { dash: 25, split: 50, tab: "medications" };` The window's layout. `layout.tab` is the
  chart tab to open a chart on. (Task 2 fills it from storage and saves it.)

**The markup (the decision; ids and order are fixed, indentation follows the file's):**

```html
<main inert>
  <div id="title-bar">
    <!-- #provisioning, #node-wait, #whos-here-bar, #session: today's blocks, unchanged, in today's order -->
  </div>
  <nav id="rail" aria-label="Window">
    <button id="close-chart" type="button" hidden>Find another patient</button>
    <button id="rail-staff" type="button">Staff</button>
  </nav>
  <div id="workspace">
    <section id="chart-view" hidden>
      <header id="identity" aria-label="Patient on this chart">
        <section id="dash-patient" class="dash-section" aria-label="Patient">
          <div class="dash-head"><!-- #kind-band, #patient-heading --></div>
          <div class="dash-body"><!-- #identity-born, #identity-trust, #identity-id, #linked-charts-label,
               #linked-charts, #linked-charts-error --></div>
        </section>
        <section id="dash-allergies" class="dash-section" aria-label="Allergies">
          <div class="dash-head"><!-- #allergy-strip --></div>
          <div class="dash-body"><!-- #allergy-status -->
            <button id="dash-allergies-all" type="button">Show all</button></div>
        </section>
        <section id="dash-issues" class="dash-section" aria-labelledby="dash-issues-heading">
          <div class="dash-body"><h2 id="dash-issues-heading">Health issues</h2>
            <p>This window does not record health issues yet.</p></div>
        </section>
        <!-- #dash-meds: Task 4.  #dash-alerts: Task 3. -->
      </header>
      <!-- #dash-splitter: Task 2 -->
      <section id="notes" aria-labelledby="notes-heading">
        <!-- #notes-heading, #notes-error, #note-drafts, #new-note, #note-editor, #note-status -->
      </section>
    </section>
    <!-- #pane-splitter: Task 2 -->
    <div id="tab-pane">
      <div id="tabs" role="tablist" aria-label="Sections">
        <button role="tab" id="tab-open-chart" data-tab="open-chart" aria-controls="panel-open-chart"
                aria-selected="true" class="door-only" type="button">Open chart for patient…</button>
        <!-- the same shape for medications "Medications", past-notes "Past notes", allergies "Allergies",
             demographics "Identity": aria-selected="false" tabindex="-1" class="chart-only" -->
        <button role="tab" id="tab-staff" data-tab="staff" aria-controls="panel-staff"
                aria-selected="false" tabindex="-1" type="button">Staff</button>
      </div>
      <div id="panel-open-chart" role="tabpanel" aria-labelledby="tab-open-chart" class="door-only">
        <section id="front-door" aria-labelledby="find-heading" hidden><!-- unchanged inside --></section>
      </div>
      <div id="panel-medications" role="tabpanel" aria-labelledby="tab-medications" class="chart-only" hidden>
        <!-- #possible-duplicates, #chart-warnings, #allergy-check-failed, #versions-not-read, #med-chart,
             #med-table, #empty-message, #sign-off -->
      </div>
      <div id="panel-past-notes" role="tabpanel" aria-labelledby="tab-past-notes" class="chart-only" hidden>
        <!-- #notes-withheld, #note-list, #note-slips, #note-move-exceptions, #note-arriving,
             #note-move-outcome, #note-discards -->
      </div>
      <div id="panel-allergies" role="tabpanel" aria-labelledby="tab-allergies" class="chart-only" hidden>
        <div id="allergy-details"><!-- today's content, without the <summary> --></div>
      </div>
      <div id="panel-demographics" role="tabpanel" aria-labelledby="tab-demographics" class="chart-only" hidden>
        <!-- #record-links-label, #record-links, #record-links-error, #same-person, #link-panel,
             #unlink-panel -->
      </div>
      <div id="panel-staff" role="tabpanel" aria-labelledby="tab-staff" hidden>
        <!-- #enrol-staff, #rekey-staff, #superuser-panel, #supervision-panel, #my-supervisees,
             #change-passphrase: unchanged inside -->
      </div>
    </div>
    <div id="bottom-line" class="chart-only"><!-- #outcome, #reread --></div>
  </div>
</main>
```

Each block moves **whole and unedited** apart from indentation; the comments above it move with it and are
corrected where they state a position that is no longer true ("under the identity header", "below the list").
The file's header comment gains a paragraph naming the regions and their order.

- [ ] **Step 1: Baseline.** From the repo root, with `CAIRN_ALLOW_DB_SKIP=1` exported:
  `cargo test --locked --manifest-path cairn-gui/Cargo.toml -p cairn-gui-tauri`. Record the passed count. If
  cargo waits on a lock the IDE holds, set `CARGO_TARGET_DIR` to a fresh scratch directory; do not kill it.

- [ ] **Step 2: Write the new guards** in `src/frame_webview_tests.rs` (`use crate::source_guard::position;`,
  `include_str!` for `index.html`, `style.css`, `frame.js` and the four changed scripts):

  - `the_regions_sit_in_reading_order`: these needles appear in `index.html` in strictly rising position:
    `<div id="title-bar">`, `<nav id="rail"`, `<div id="workspace">`, `<section id="chart-view" hidden>`,
    `<header id="identity"`, `<section id="notes"`, `<div id="tab-pane"`, `id="panel-open-chart"`,
    `<section id="front-door"`, `id="panel-medications"`, `id="panel-past-notes"`, `id="panel-allergies"`,
    `id="panel-demographics"`, `id="panel-staff"`, `<div id="bottom-line"`, `id="outcome"`, `id="reread"`,
    `</main>`.
  - `every_element_sits_in_its_region`: for each region, slice `index.html` from its opening needle to the
    next region's, and assert each listed `id="…"` is in the slice, in the listed order. The regions and
    lists are exactly the comments in the markup above: the title bar, the rail, `#dash-patient`,
    `#dash-allergies`, `#dash-issues`, `#notes`, the six panels, the bottom line.
  - `each_tab_names_its_panel`: for `open-chart`, `medications`, `past-notes`, `allergies`, `demographics`,
    `staff`: `index.html` contains `id="tab-{t}" data-tab="{t}" aria-controls="panel-{t}"` and
    `<div id="panel-{t}" role="tabpanel" aria-labelledby="tab-{t}"`. The four chart tabs and panels carry
    `class="chart-only"`; the open-chart tab and panel carry `class="door-only"`; the Staff tab and panel
    carry neither. `js_const(FRAME_JS, "CHART_TABS")` names the four.
  - `each_tab_shows_only_in_its_state`: `style.css` contains the two rules of Step 10 as written, and a
    `#chart-view` rule with `display: contents`. `<div id="bottom-line" class="chart-only">` is in
    `index.html`.
  - `no_inline_style_and_no_dialog`: `index.html` has no `style="` and no `<dialog`; `frame.js` has no
    `setAttribute("style"`, `confirm(`, `alert(` or `prompt(`.
  - `find_another_patient_is_in_the_rail`: `<button id="close-chart" type="button" hidden>` sits between
    `<nav id="rail"` and `</nav>`.
  - `a_focus_into_a_tab_opens_the_tab_first`: the scripts contain exactly these call sites:
    `revealInTab(el("link-heading")).focus();` and `revealInTab(own || el("same-person")).focus();`
    (`link.js`), `revealInTab(el("unlink-heading")).focus();` and `if (target) revealInTab(target).focus();`
    (`unlink.js`), `revealInTab(li).scrollIntoView({ block: "nearest" });` (`med_list_delabel.js`),
    `revealInTab(pane).scrollIntoView();` and `revealInTab(target).scrollIntoView();` (`person_menu.js`),
    `revealInTab(el("browse-name")).focus();` (`funnel.js` and `leave_chart.js`),
    `revealInTab(el(displayedPatient === null ? "browse-name" : "whos-here-switch")).focus();` and
    `revealInTab(b).focus();` (`whos_here.js`). No script contains `el("allergy-details").open`.
  - `frame_js_loads_before_the_boot`: `<script src="frame.js"></script>` is after `main.js` and before
    `funnel.js` (the boot can open a chart).

- [ ] **Step 3: Rewrite the three guards that pin a reversed position.** Each keeps its other assertions; its
  doc comment says what changed and cites the design.
  - `allergies_webview_tests.rs`, `the_strip_is_inside_the_identity_header`: `header < id_line < strip <
    closes` stays. `details` is now `<div id="allergy-details">`, and
    `closes < position("id=\"panel-allergies\"") < details < position("id=\"panel-demographics\"")`.
  - `read_again_webview_tests.rs`, `the_read_again_control_is_always_there_and_re_reads`: the button is
    after `<div id="bottom-line"`, after `id="outcome"`, after `id="panel-staff"`, and before `</main>`. The
    label, the no-`aria-label`, the classic-scripts and the click-wiring assertions are unchanged.
  - `notes_webview_tests.rs`: `position("<section id=\"notes\"") < position("<div id=\"tab-pane\"")`, message
    "the current note comes before the tabs it is read beside"; and `<ol id="note-list"></ol>` is between
    `id="panel-past-notes"` and `id="panel-allergies"`.
  - Also update: `allergy_overlays_webview_tests.rs`'s `details()` helper (slice from
    `<div id="allergy-details">` to `id="panel-demographics"`), and `delabel_webview_tests.rs:62` (the needle
    becomes `revealInTab(li).scrollIntoView({ block: "nearest" });`).

- [ ] **Step 4: Add `frame.js` to the two hand-written lists of every loaded script**, in the position it
  loads: `command_registry_tests.rs`'s `webview` and `waiting_webview_tests.rs`'s `SCRIPTS`.

- [ ] **Step 5: Run the guards; see them fail.**
  `cargo test --locked --manifest-path cairn-gui/Cargo.toml -p cairn-gui-tauri frame_webview` and the four
  rewritten tests by name. Expected: FAIL (the needles are not in the page yet).

- [ ] **Step 6: Build the walk rig and write Task 1's walk steps; see them fail.**
  1. No chart: "Open chart for patient…" is selected and `#front-door` is visible; the only other visible
     tab is Staff; `#close-chart` and `#bottom-line` are hidden. Press `#rail-staff`: `#panel-staff` and
     `#enrol-staff` are visible and `#front-door` is hidden. Click "Open chart for patient…": the front door
     is back, with what was typed in `#browse-name` intact.
  2. Open the chart: `#identity`, `#notes`, `#med-table`, `#close-chart`, `#outcome`, `#reread` visible;
     `#note-list` and the "Open chart for patient…" tab hidden; Medications selected.
  3. New note, type `abc`. Click each tab in turn: its panel's first listed element is visible and the other
     panels are hidden. Back on Medications, `#note-text` holds `abc`. Then type a medication line, select
     Past notes and come back: the line is in `#med-list`, unsigned (design §7).
  4. With a tab focused, ArrowRight selects the next tab, ArrowLeft the previous, Home and End the ends.
  5. Pressing Tab from the top of the page enters the regions in the order title bar, rail, dashboard, note,
     tab pane, bottom line (assert the order of first entry).
  6. From Medications, press the duplicate banner's Review: Identity is selected, `#link-panel` is visible,
     focus is on `#link-heading`. Close comparison: Medications is selected and focus is on that Review.
  7. Select Past notes, press Find another patient: every chart panel, every chart tab and `#bottom-line`
     are hidden; "Open chart for patient…" is selected and `#front-door` is visible. *(Review Focus 1)*
  8. Open the chart, select Staff, press Find another patient: "Open chart for patient…" is selected, not
     Staff. Open the chart again: Past notes is selected (the last chart tab).

- [ ] **Step 7: Move the markup** as specified. Remove `<summary>Show all allergies</summary>`.

- [ ] **Step 8: Write `frame.js`** (after `main.js`, whose `el` it uses; before `funnel.js`).
  - Tab clicks and arrow keys call `openTab`. Selection sets `aria-selected`, and `tabindex` 0 on the
    selected tab and -1 on the rest. Arrow keys skip tabs that are not displayed.
  - `openTab` on a chart tab sets `layout.tab`.
  - One `MutationObserver` on `#chart-view`'s `hidden` attribute, and one call at load, run this rule:
    **chart open**: show `#close-chart`; `openTab(layout.tab)`.
    **no chart open**: hide `#close-chart`; `openTab("open-chart")`.
  - `#rail-staff`: `openTab("staff")`, then focus `#tab-staff`.
  - `#dash-allergies-all`: `openTab("allergies")`, then focus `#tab-allergies`.

- [ ] **Step 9: Change the eleven call sites** to the strings in Step 2, and delete `allergies.js:415`.
  The front door's four matter because the observer of Step 8 runs after the script that closed the chart:
  `leave_chart.js` focuses `#browse-name` while its panel is still hidden, unless it reveals it first.
  Every other `.focus()` in `src-ui/` was read while planning and stays as it is: its target is outside the
  tabs (the title bar, the dashboard, the note pane) or in the tab the press came from.

- [ ] **Step 10: Write the frame's CSS.** `main` fills the window's height; `#workspace` is a grid with the
  dashboard across the top, the note and the tab pane side by side, the bottom line across the bottom, and
  custom properties `--dash` (default `25%`) and `--split` (default `50%`) for the two sizes. `#chart-view`
  is `display: contents`. Each `.dash-section` is a column whose `.dash-head` never scrolls and whose
  `.dash-body` scrolls; `#notes` and each panel scroll on their own. With `#chart-view` hidden, `#tab-pane`
  fills the workspace. Below `60rem`, the workspace is one column in markup order. The two rules that show
  each tab only in its state:

  ```css
  #chart-view[hidden] ~ #tab-pane .chart-only,
  #chart-view[hidden] ~ .chart-only {
    display: none !important;
  }

  #chart-view:not([hidden]) ~ #tab-pane .door-only {
    display: none !important;
  }
  ```

- [ ] **Step 11: Run the whole crate's tests.** Every failure is one of three kinds. (a) A needle whose
  whitespace or tag changed (`waiting_webview_tests.rs:171` is one), or that quotes a call site Step 9
  changed: update the needle, nothing else. (b) One
  of Step 3's guards: finish the rewrite. (c) Anything else: **stop and report it**; it is not expected.
  Expected at the end: PASS, the count being Step 1's plus the eight new tests.

- [ ] **Step 12: Run the walk in both engines.** Expected: every step passes, no `pageerror`.

- [ ] **Step 13: Commit** (`feat(gui): the window's frame, with the chart's content in tabs beside the note`).

### Task 2: Splitters, the remembered layout, and region keys

**Files:**
- Modify: `src-ui/index.html` (two separators), `src-ui/frame.js`, `src-ui/style.css`
- Test: `src/frame_webview_tests.rs`

**Interfaces — consumes:** `openTab`, `CHART_TABS`, `layout`, `chartIsOpen` (Task 1).
**Produces:**
- `const LAYOUT_KEY = "cairn.frame.layout";`
- `const LAYOUT_DEFAULTS = { dash: 25, split: 50, tab: "medications" };` (percentages)
- `function readLayout()`: an object with `dash`, `split`, `tab`, each the stored value when it is valid and
  the default otherwise. Valid: `dash` a finite number from 0 to 50; `split` a finite number from 20 to 80;
  `tab` one of `CHART_TABS`. Never throws: `getItem` and `JSON.parse` are inside one `try`.
- `function saveLayout()`: writes `layout`'s three values; a refusal by the browser is ignored.
- `function dashMinPercent()`: the tallest `.dash-head`'s height as a percentage of `#workspace`'s, rounded up.
- `function applyLayout()`: clamps `layout.dash` to `dashMinPercent()`…50 and `layout.split` to 20…80, sets `--dash` and
  `--split` on `#workspace` with `style.setProperty`, and sets `aria-valuemin`, `aria-valuemax` and
  `aria-valuenow` on both separators.

**The markup:**

```html
<div id="dash-splitter" role="separator" tabindex="0" aria-orientation="horizontal"
     aria-label="Dashboard height" aria-controls="identity"></div>   <!-- after </header>, in #chart-view -->
<div id="pane-splitter" role="separator" tabindex="0" aria-orientation="vertical"
     aria-label="Note and tabs divide" aria-controls="notes"></div>  <!-- before #tab-pane -->
```

- [ ] **Step 1: Write the guards.**
  - `the_splitters_are_separators`: both elements as written above; `#dash-splitter` between `</header>` and
    `<section id="notes"`, `#pane-splitter` between `</section>` closing `#chart-view` and `<div id="tab-pane"`.
  - `the_layout_holds_no_identity`: `frame.js` contains `localStorage` exactly twice:
    `localStorage.getItem(LAYOUT_KEY)` and
    `localStorage.setItem(LAYOUT_KEY, JSON.stringify({ dash: layout.dash, split: layout.split, tab: layout.tab }))`.
    It contains no `sessionStorage` and no `indexedDB`. `js_const(FRAME_JS, "LAYOUT_KEY")` is
    `cairn.frame.layout`.
  - `positions_go_through_the_style_object`: `frame.js` contains `.style.setProperty("--dash"` and
    `.style.setProperty("--split"`.
  - `f6_stays_out_from_under_the_picker`: `js_fn(FRAME_JS, "cycleRegion")` reads `.inert` before it moves
    focus.

- [ ] **Step 2: Run them; see them fail.** `… -p cairn-gui-tauri frame_webview`. Expected: FAIL.

- [ ] **Step 3: Add the walk steps; see them fail.**
  1. Fresh storage, chart open: `aria-valuenow` is 25 and 50.
  2. Focus `#dash-splitter`, ArrowUp twenty times: `aria-valuenow` equals `aria-valuemin`, and the bounding
     boxes of `#patient-heading`, `#kind-band` (the fixture shows it) and `#allergy-strip` lie inside
     `#identity`'s. ArrowDown forty times: 50. Home and End reach the ends.
  3. Focus `#pane-splitter`: ArrowLeft forty times gives 20; ArrowRight eighty times gives 80.
  4. Drag `#pane-splitter` 100 px left with the mouse: `aria-valuenow` falls by `100 / workspace width`,
     within 2. `#note-text` still holds what was typed before the drag.
  5. With the dashboard at its minimum, resize the viewport to 900×500, then make the fixture's allergy strip
     three lines long and re-read: the three heads still lie inside `#identity`. *(Review Focus 3)*
  6. Select Past notes, reload, open the chart: the two values are as left and Past notes is selected. Select
     Staff, reload, open the chart: Past notes is selected.
  7. For each of `{`, `{"dash": 900, "split": -3, "tab": "staff"}`, `{"dash": "x"}` stored under the key, and
     for a `Storage.prototype.getItem` that throws: after reload the values are 25, 50 and Medications,
     `#outcome` is empty, and there is no `pageerror`. *(Review Focus 2)*
  8. Focus in `#note-text`, press F6: focus is inside `#tab-pane`. F6 again: inside `#title-bar`. Shift+F6
     goes back. With no chart open, F6 goes title bar, rail, tab pane. With the who's-here picker open, F6
     moves nothing.
  9. Viewport 700 px wide: both splitters are hidden, `#notes` is above `#tab-pane`, and the tabs still
     switch.

- [ ] **Step 4: Implement.**
  - Keys on a separator: an arrow moves it 2 (percentage points), Home and End go to the limits. Each change
    calls `applyLayout` then `saveLayout`.
  - Dragging: `pointerdown` captures the pointer, `pointermove` sets the value from the pointer's position
    within `#workspace`, `pointerup` saves.
  - `applyLayout` runs at load, on `resize`, and from one `ResizeObserver` on the `.dash-head` elements.
  - `layout` is initialised from `readLayout()`; `openTab` on a chart tab saves.
  - `function cycleRegion(back)`: does nothing while `<main>` is inert. The regions, in order: `#title-bar`,
    `#rail`, then `#identity` and `#notes` when a chart is open, then `#tab-pane`. Focus goes to the next
    region's first focusable element. F6 and Shift+F6 call it.

- [ ] **Step 5: Run the guards and the walk in both engines.** Expected: PASS.

- [ ] **Step 6: Commit** (`feat(gui): splitters for the dashboard and the note, remembered per terminal`).

### Task 3: The alerts section

**Files:**
- Create: `src-ui/dashboard.js` (loaded after `frame.js`, before `funnel.js`)
- Modify: `src-ui/index.html`, `src-ui/style.css`, `src/command_registry_tests.rs`,
  `src/waiting_webview_tests.rs` (both script lists, as Task 1 Step 4)
- Test: `src/frame_webview_tests.rs`

**Interfaces — consumes:** `revealInTab` (Task 1); `el`, `cell` (`main.js`).
**Produces:**
- `const ALERT_SOURCES = "#chart-stale, #chart-unshown, #chart-incomplete, #chart-withheld, #chart-elsewhere, #allergy-check-failed, #versions-not-read, #stat-not-read, #possible-duplicates, #record-links-error, #notes-withheld, #link-problems, #unlink-problems";`
- `const ALERT_ROLES = '#tab-pane [role="tabpanel"] [role="alert"]';`
- `const AMBIENT = "#possible-duplicates";`
- `function alertLines()`: one `{ key, text, source, ambient }` per source that is **shown in its tab**, in
  document order, each element once. Task 4 appends the per-line medication warnings here.
- `function redrawDash()`: redraws the chart-warning copy, the alerts list and the announcer.

**The markup** (in `<header id="identity">`, after `#dash-issues`; `#dash-meds` is Task 4's and goes between):

```html
<section id="dash-alerts" class="dash-section" aria-labelledby="dash-alerts-heading">
  <div class="dash-body">
    <h2 id="dash-alerts-heading">Alerts and warnings</h2>
    <ul id="dash-alerts-list"></ul>
    <p id="dash-alerts-none">No warnings on this chart</p>
    <p id="dash-alerts-say" class="visually-hidden" role="status" aria-live="polite"></p>
  </div>
</section>
```

**Rules:**
- *Shown in its tab*: the source has text, and neither it nor any ancestor **below its tab panel** is
  `hidden`. The panel's own `hidden` (an inactive tab) does not count.
- *A line's text*: the source's text with whitespace collapsed. For `#possible-duplicates`: when
  `#duplicates-entries` lists entries, `#duplicates-heading`'s text and the count, as
  `Possible duplicate records (2)`; otherwise the text of `#duplicates-error` if shown, else of
  `#duplicates-checks`.
- *A line* is a `<button type="button">` in an `<li>`; pressing it calls `revealInTab(source)`, gives the
  source `tabIndex = -1` and focuses it.
- *The announcer* says a line only when it is new since the last redraw, not ambient, and its source's panel
  is hidden. A line whose key was listed last time is never said again.
- One `MutationObserver` on `#tab-pane` (`subtree`, `childList`, `characterData`, and `attributes` filtered to
  `hidden`) schedules one `redrawDash` per burst of changes. `redrawDash` also runs once at load.

- [ ] **Step 1: Write the guards.**
  - `every_alert_source_sits_in_a_tab_panel`: the ids in `js_const(DASHBOARD_JS, "ALERT_SOURCES")` are exactly
    the thirteen above. `stat-not-read` is made by `med_stat.js` (it contains `id: "stat-not-read"` and
    `el("versions-not-read").after(p)`); every other id's `id="…"` is in `index.html` between
    `<div id="tab-pane"` and `<div id="bottom-line"`.
  - `the_duplicate_banner_stays_silent`: `js_const(DASHBOARD_JS, "AMBIENT")` is `#possible-duplicates`;
    `<ul id="dash-alerts-list"></ul>` carries no `role` and no `aria-live`; the `#possible-duplicates` tag in
    `index.html` carries no `role="alert"`.
  - `the_alerts_section_is_never_blank`: `index.html` contains
    `<p id="dash-alerts-none">No warnings on this chart</p>` and the `#dash-alerts-say` line as written.
  - `dashboard_js_keeps_no_store_and_no_dialog`: no `localStorage`, `sessionStorage`, `indexedDB`,
    `confirm(`, `alert(`, `prompt(`; under 500 lines.

- [ ] **Step 2: Run them; see them fail.** Add `dashboard.js` to both script lists in the same step.

- [ ] **Step 3: Add the walk steps; see them fail.**
  1. A chart with nothing wrong: `#dash-alerts-none` is visible and the list is empty.
  2. With Past notes selected, for each id in `ALERT_SOURCES` (except `#possible-duplicates`): raise it from
     the page (`setMessage(el(id), "x " + id)`, un-hiding `#chart-warnings`, `#link-panel` or `#unlink-panel`
     where it lives in one), and see a visible line with that text; clear it and see the line go.
  3. Set the stub to an incomplete list and press Read this chart again with Past notes selected: the
     incomplete sentence is a visible line and `#dash-alerts-say` contains it. Press Read this chart again:
     `#dash-alerts-say` records no mutation. *(Review Focus 4)* Press the line: Medications is selected and
     focus is on `#chart-incomplete`.
  4. The same warning raised with Medications selected: the line is listed and `#dash-alerts-say` is empty.
  5. Duplicates listed: the line is `Possible duplicate records (1)`, and `#dash-alerts-say` never contains
     it. The stub's duplicate read failing: the line is the banner's error sentence and does not contain
     "Possible duplicate records".
  6. In Allergies, press Sign with nothing chosen, then select Medications: each field refusal is a line.

- [ ] **Step 4: Implement `dashboard.js`** and the section's CSS.

- [ ] **Step 5: Run the guards and the walk in both engines.** Expected: PASS.

- [ ] **Step 6: Commit** (`feat(gui): every warning in a tab is listed in the dashboard`).

### Task 4: The medication summary

**Files:**
- Modify: `src-ui/dashboard.js`, `src-ui/index.html`, `src-ui/style.css`,
  `src-ui/main.js` (`renderRow`, `drawList`, `clearDrawnList`: one line each)
- Test: `src/frame_webview_tests.rs`

**Interfaces — consumes:** `alertLines`, `redrawDash` (Task 3); `revealInTab` (Task 1); `nameCell`
(`allergy_tags.js`); `medLines`, `drugWords` (`med_list.js`), read inside functions only.
**Produces:**
- `const DASH_MEDS_NONE = "No current medications.";`
- `const DASH_MEDS_NOT_SHOWN = "No medication list is shown.";`
- `const DASH_WARNING = "warning";`
- `const DASH_UNSIGNED = "unsigned";`
- `const DASH_SIGN = "Sign…";`
- `function unsignedWarnings(line)`: `line.view.check.marks` then `line.view.check.warning_notes`, or none
  while the node has not read the line (`line.view` is null).
- `function lineWarnings(row)`: `row.flags` then `row.allergy_marks`. **The one place** that says what counts
  as a warning on a line; a later kind (an interaction, a dosing warning) is added here and nowhere else.
- `function drawDashMeds(rows)`: `rows` is the list's rows, or `null` when no list is on screen. Keeps
  `rows` for `alertLines`, then calls `redrawDash`.

**The markup** (in `<header id="identity">`, between `#dash-issues` and `#dash-alerts`):

```html
<section id="dash-meds" class="dash-section" aria-labelledby="dash-meds-heading">
  <div class="dash-head">
    <h2 id="dash-meds-heading">Current medications</h2>
    <ul id="dash-med-warnings" aria-label="Warnings about this chart"></ul>
  </div>
  <div class="dash-body">
    <ul id="dash-med-list"></ul>
    <ul id="dash-med-unsigned" aria-label="Unsigned medication lines"></ul>
    <p id="dash-med-empty">No medication list is shown.</p>
  </div>
</section>
```

**Rules:**
- `#dash-med-warnings` (drawn by `redrawDash`): one `<li>` for each `<p>` of `#chart-warnings` that is shown
  in its tab, with its text. Not a live region.
- An entry is listed when `row.current`, or when `lineWarnings(row)` is not empty.
- An entry's text is `nameCell(row).textContent` (the name, its source chart on a combined record, and its
  "Allergy" or "not checked" tag). No dose.
- When `row.status_label` is not `"current"`, the entry adds ` — ` and that word. (`main.js` already reads
  this word for row styling; a reworded label makes every entry say its status, never hide one.)
- When `lineWarnings(row)` is not empty, the entry ends with a button whose text is `DASH_WARNING` and whose
  accessible name is `Warning on <row.primary>`; pressing it focuses the line's table row through
  `revealInTab`. `renderRow` marks that row: `tr.dataset.medGroup = row.group_id;`.
- `#dash-med-unsigned` (drawn by `redrawDash`, so every change to the unsigned list redraws it through
  Task 3's observer): one entry per line of `medLines`, in list order. Its text is
  `drugWords(line.view.parts)` once the node has read the line, the words as typed until then
  (`line.snapshot ? line.snapshot.text : line.content.line_text`), then ` — ` and `DASH_UNSIGNED`. The entry
  is greyed (`color: var(--muted)`); the word says it without the colour. It ends with a button whose text
  is `DASH_SIGN` and whose accessible name is `Sign <the entry's words>: open the medication list`; pressing
  it reveals the line's `<li>` (`#med-list li[data-line="<line.id>"]`) through `revealInTab` and focuses
  that line's tick box. **It signs nothing** (call 1). When `unsignedWarnings(line)` is not empty the entry
  also carries the `DASH_WARNING` button, as a chart line does.
- `#dash-med-empty` says `DASH_MEDS_NOT_SHOWN` when `rows` is `null`, `DASH_MEDS_NONE` when neither list
  has an entry, and is hidden otherwise.
- `alertLines` gains, after the chart-level sources, one line per `lineWarnings` entry (text
  `<row.primary>: <warning>`, source the line's table row) and one per `unsignedWarnings` entry (text
  `<the entry's words> (unsigned): <warning>`, source the line's `<li>`). None is ambient.

- [ ] **Step 1: Write the guards.**
  - `the_list_draws_the_dashboard_with_it`: `js_fn(MAIN_JS, "drawList")` contains `drawDashMeds(view.rows);`;
    `js_fn(MAIN_JS, "clearDrawnList")` contains `drawDashMeds(null);`; `js_fn(MAIN_JS, "renderRow")` contains
    `tr.dataset.medGroup = row.group_id;`.
  - `a_line_warning_is_general`: `js_fn(DASHBOARD_JS, "lineWarnings")` contains `row.flags` and
    `row.allergy_marks`; outside that function `dashboard.js` contains neither.
  - `the_summary_names_and_does_not_dose`: `js_fn(DASHBOARD_JS, "drawDashMeds")` and the functions it calls
    contain `row.current` and `nameCell(row).textContent`, and none of `row.dose`, `row.dose_cell`, `row.sig`.
  - `the_dashboard_sentences`: the five constants have the values above.
  - `the_dashboard_never_signs`: `dashboard.js` contains no `invoke(`, no `signMedList` and no
    `tickMedLine`.
  - `an_unsigned_line_says_so_in_words`: the function that draws `#dash-med-unsigned` contains
    `DASH_UNSIGNED` and `DASH_SIGN`; `<ul id="dash-med-unsigned" aria-label="Unsigned medication lines">` is in
    `index.html`, after `<ul id="dash-med-list">`.
  - `dashboard_js_reads_only_fields_the_row_has`: the drift guard, as
    `med_stat_webview_tests.rs:400-425` does it for `row`.

- [ ] **Step 2: Run them; see them fail.**

- [ ] **Step 3: Add the walk steps; see them fail.** (The fixture's six drugs.)
  1. The summary lists four entries: the plain drug, the withheld drug ending ` — withheld`, the flagged
     current drug and the ceased flagged drug ending ` — ceased`, plus the drug with an allergy mark (five in
     all); the ceased drug with no flag is absent. No entry contains a dose from the fixture.
  2. The three entries with warnings each carry a visible `warning` button; the others carry none.
  3. With Past notes selected, press the flagged drug's `warning`: Medications is selected and focus is on
     that drug's table row. The alerts list holds `<drug>: <flag text>` for each flag and each allergy mark.
  4. An incomplete list: its sentence is visible in `#dash-med-warnings`, above the names.
  5. A list read that throws while drawing (`showUnshownList`): `#dash-med-empty` is visible with
     `No medication list is shown.`, the unshown sentence is in `#dash-med-warnings`, and no entry is listed.
     While a read is in flight after the chart opens: the same sentence, never `No current medications.`
     *(Review Focus 5)*
  6. A chart with only ceased, unflagged drugs: `No current medications.`
  7. Press Start medication, type a line and leave it: with Past notes selected, the drug is in
     `#dash-med-unsigned` ending ` — unsigned`, its computed colour the muted one, with a visible `Sign…`
     button. Press it: Medications is selected, focus is on that line's tick box, and `window.__calls` holds
     no sign command. Type a line that meets the fixture's allergy: its entry carries `warning`, and the
     alerts list holds `<drug> (unsigned): <mark>`. Remove the line: its entry and its alert go.
  8. Switch who's here: the last person's unsigned lines leave the dashboard with their list.

- [ ] **Step 4: Implement**, with the three one-line changes in `main.js`.

- [ ] **Step 5: Run the whole crate's tests, then the walk in both engines.** Expected: PASS.

- [ ] **Step 6: Commit** (`feat(gui): current medications by name in the dashboard, warnings marked`).

### Task 5: The human pass, the docs, and the gate

**Files:**
- Modify: `results/RUNBOOK.md` (new §46, and corrected location words), `README.md`,
  `docs/HANDOVER.md`, `docs/ROADMAP.md`

- [ ] **Step 1: Write RUNBOOK §46, "The window's frame"**, in the form of §45. It asks a human for:
  - the stopwatch of the benchmark below;
  - a VoiceOver pass: the regions in order, the tabs, both splitters by keyboard, a warning raised in a
    hidden tab being spoken once, the duplicate banner's line not being spoken;
  - the three things the walk cannot see: the splitters move in the real window (the content policy lets
    `style.setProperty` through), a splitter drags under a real mouse, and the layout survives quitting and
    restarting the window (if it does not, record that the layout lasts for the session and file an issue).

- [ ] **Step 2: Correct the RUNBOOK's location words.** `grep -n "below\|scroll\|above the list\|under the"
  results/RUNBOOK.md` gives about eighty lines. Change each one the move makes untrue (for example "scroll
  down to the notes" becomes "in the note pane, on the left"); leave the rest.

- [ ] **Step 3: README.** In "What this window deliberately does not do (yet)", say the frame is the window's
  own and that `cairn-gui-shell`'s state machine and the manifest are still not wired (design approach C).

- [ ] **Step 4: HANDOVER and ROADMAP.** Record the frame as built, the human pass (§46) as owed, and the two
  later steps (the visual restyle; new tabs as their data arrives) as next. Reflow to the files' line width.

- [ ] **Step 5: The gate**, each command judged on its own exit code, never piped, from the repo root with
  `CAIRN_ALLOW_DB_SKIP=1`, all **after the last edit**:

  ```bash
  cargo fmt --all --check --manifest-path cairn-gui/Cargo.toml
  cargo clippy --locked --workspace --tests --manifest-path cairn-gui/Cargo.toml -- -D warnings
  cargo test --locked --workspace --manifest-path cairn-gui/Cargo.toml
  RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps --workspace --manifest-path cairn-gui/Cargo.toml
  cargo deny --manifest-path cairn-gui/Cargo.toml check
  ```

  Then every root source guard, DB-free (a new file under `cairn-gui/*/src` is read by them):
  `grep -ln "production_rust_files\|read_source\|repo_root" crates/*/tests/*.rs`, and
  `cargo test -p cairn-node --test <each>`. Then the docs build:
  `uv run --with-requirements docs/requirements.txt -- mkdocs build`.

- [ ] **Step 6: The full walk, both engines, one last time**; paste its summary into the PR body.

- [ ] **Step 7: Commit, push, and update PR #1399's title and body** (`gh pr view 1399 --json state` first).

### Task 6: Signing from the dashboard

Added 2026-12-17 on the maintainer's rulings: "'Sign…' allows signing there and then"; an entry that can
be signed shows its **full line and its warnings in words**; charted lines are signed by **one "Sign off N"
button** in the dashboard (the node's sign-off signs every such line in one gesture and cannot sign one);
an unsigned line keeps a per-line Sign that signs just that line; a charted line that needs signing is not
greyed. No change to the node and no new Tauri command: the dashboard runs the two gestures the
Medications tab already has.

**Files:**
- Modify: `src-ui/dashboard.js`, `src-ui/med_list_sign.js` (`signMedList` and its press wrapper),
  `src-ui/index.html`, `src-ui/style.css`
- Test: `src/frame_webview_tests.rs` (and any guard that pins `signMedList`'s text, updated to pin the same
  fact in its new form)

**Interfaces — consumes:** `signMedList`, `medListSigning`, `medListSignInFlight`, `MED_LIST_SIGN_FAULT`
(`med_list_sign.js`); `tickMedLine`, `drawnTicked`, `drawReadBack`, `drawMarks`, `MED_PRESS_WORDS`
(`med_list.js`, `med_chart.js`); `signInFlight` (`notes.js`); `say` (`main.js`); `#sign-off` (`main.js`,
`chart_stale.js`).
**Produces:**
- `const DASH_SIGN = "Sign";` (was `"Sign…"`: the button now signs)
- `const DASH_OPEN = "Open in list…";`
- `function signMedList(only)`: with `only` (one line id) the ids sent are `[only]`; with none, every line
  drawn ticked, as today. Nothing else in it changes.
- `function pressMedListSign(only)`: the press wrapper today's `#med-list-sign` listener holds inline
  (`signInFlight` check, `medListSignInFlight`, `medListSigning`, the `MED_LIST_SIGN_FAULT` catch), moved
  into a named function so the tab's button and the dashboard run **the same** press. Returns the promise.
- `<button id="dash-sign-off" type="button" hidden></button>` in `#dash-meds`'s `.dash-head`, after
  `#dash-med-warnings`. (Overruled by the final review, 2026-12-17: it sits in the `.dash-body`, straight
  after `#dash-med-list`, the lines it signs.)

**Rules:**
- **An unsigned entry shows the whole line**, in the tab's own words: the press word
  (`MED_PRESS_WORDS[line.content.charted_as]`), the words as typed, the node's read-back, the tag and every
  mark and warning note in words, the line's state words and its note — whatever `drawLine` shows for that
  line outside its controls, and nothing it hides. Use the tab's own drawing functions into the entry's
  elements, or mirror the drawn row's text: whichever keeps the words identical with the least code. The
  entry stays greyed and still says `unsigned` (and `not checked`) in words.
- **Its button signs that line and no other.** When the line's tick box in the tab is enabled or already
  ticked, the button reads `DASH_SIGN`, accessible name `Sign: <the words as typed>`. A press: if the line
  is not drawn ticked, `tickMedLine(line, true)` (the same vouch a hand tick makes, for the warnings drawn
  now); then `pressMedListSign(line.id)`. Another ticked line is **not** signed by it. The selected tab
  does not change.
- **When the line cannot be signed from here** (its tick box is disabled and unticked: not read yet, a
  reason is owed, the list is on another terminal, a Sign is in flight) the button reads `DASH_OPEN`,
  accessible name `Open in list: <the words as typed>`, and does what `Sign…` did: reveals the line and
  focuses it. It signs nothing.
- **The outcome is said where it can be seen.** Whatever words the Sign settles with (`{ words }`: the
  outcome, a refusal, the changed-picture sentence, the fault) are also said in the bottom line (`say`), so
  a press made with another tab showing is never silent. The tab's own messages are drawn as today.
- **A charted entry that needs signing shows the whole line**: `nameCell(row).textContent`, then
  `row.dose_cell`, then ` — needs signing`, then every `lineWarnings(row)` entry in words. It carries **no
  button** (the per-line `Sign…` goes); it keeps the `warning` button when it has warnings. A charted entry
  that does not need signing is unchanged: name only, no dose.
- **`#dash-sign-off` is the tab's sign-off, there and then.** It mirrors `#sign-off`: the same text and the
  same `disabled`, and it is hidden while `#sign-off` is disabled or no chart list is drawn. A press calls
  `el("sign-off").click()` — the one handler, with its in-flight guard and its outcome in the bottom line.
  The observer's attribute filter gains `disabled`, so a sign-off taken away (a stale chart) is taken away
  here in the same redraw.
- **The dashboard writes nothing by itself.** `dashboard.js` contains no `invoke(`. It signs only through
  `pressMedListSign(` and `el("sign-off").click()`.
- `row.dose_cell` is read in **one** function of `dashboard.js`, called only for a row with
  `row.will_be_signed`; `row.dose` and `row.sig` are read nowhere in it.

- [ ] **Step 1: Rewrite the guards.**
  - `the_dashboard_never_signs` becomes `the_dashboard_signs_only_through_the_tabs_gestures`: no `invoke(`
    in `dashboard.js`; it contains `pressMedListSign(` and `el("sign-off").click()`; it does not contain
    `signMedList(` or `signOff(`.
  - `the_summary_names_and_does_not_dose` becomes `only_a_line_to_be_signed_shows_its_dose`: `row.dose_cell`
    occurs in exactly one function of `dashboard.js`, and every call of that function sits under a
    `row.will_be_signed` test; `row.dose` (as a whole field) and `row.sig` occur nowhere.
  - `the_dashboard_sentences`: `DASH_SIGN` is `Sign`, `DASH_OPEN` is `Open in list…`.
  - `one_press_for_the_list_sign`: `js_fn(MED_LIST_SIGN_JS, "pressMedListSign")` holds `signInFlight()`,
    `medListSignInFlight = true`, `signMedList(only)` and `MED_LIST_SIGN_FAULT`; the `#med-list-sign`
    listener calls `pressMedListSign()` and holds none of them itself.
  - `a_sign_with_one_line_sends_one_line`: `js_fn(MED_LIST_SIGN_JS, "signMedList")` builds `ticked` from
    `only` when given.
  - `#dash-sign-off` is in `index.html`, inside `#dash-meds`, after `#dash-med-warnings`, `hidden`, with no
    text of its own.

- [ ] **Step 2: Run them; see them fail.**

- [ ] **Step 3: Add the walk steps; see them fail.** Each with Past notes selected, so the tab is hidden.
  1. An unsigned line, read: its entry shows the press word, the typed words (dose included), the read-back
     and, for the line that meets the fixture's allergy, the mark in words; the button reads `Sign`.
  2. Two unsigned lines, the other one ticked in the tab. Press the first's `Sign`: `window.__calls` holds
     exactly one `med_list_sign`, its `ticked` is that one id; the selected tab is still Past notes; the
     outcome sentence is visible in `#outcome`; after the re-read the signed line's entry is gone and the
     other line's entry is still there.
  3. The stub refuses the Sign: the refusal's words are visible in `#outcome`, and the entry is still listed.
  4. A line the node has not read yet: the button reads `Open in list…`; a press selects Medications,
     focuses the line, and `window.__calls` holds no `med_list_sign`.
  5. A charted line that needs signing: its entry shows the table's dose words and ` — needs signing`, its
     warning in words, and no `Sign` button of its own; a signed line shows no dose.
  6. `#dash-sign-off` is visible with exactly `#sign-off`'s text. Press it: one `sign_off` call, the tab is
     still Past notes, the outcome is visible in `#outcome`. With nothing to sign off it is hidden. With the
     chart marked stale (`#sign-off` disabled) it is hidden.
  7. While a list Sign is in flight (hold the stub's answer): no entry offers `Sign`.
  8. Every earlier step still passes; the steps that pressed `Sign…` are rewritten to the new buttons, and
     the report lists each rewritten step and what it now pins.

- [ ] **Step 4: Implement.**

- [ ] **Step 5: Run the whole crate's tests, clippy, fmt, then the walk in both engines.** Expected: PASS.

- [ ] **Step 6: Commit** (`feat(gui): sign from the dashboard: one line, or the list's sign-off`).

## Paper-parity benchmark (§1.2)

- **Paper counterpart:** the open folder on the desk. The progress-note page lies in front of the writer; the
  medication chart or an older note is laid beside it; the cover's identity and allergy stickers stay in view.
- **Steps:** paper N = 1 (lay another page beside the note) → architecture M = 0 (reading signs nothing and
  writes no event) → window K = 1 (press a tab), 0 when the page wanted is already showing. Today's window
  takes 2 (scroll away, scroll back) with the note out of sight in between. M ≤ N.
  Signing (Task 6): paper N = 1 (sign the line just written) → architecture M = 1 (one signed event per
  line, one key release) → window K = 1 (press Sign beside the line in the dashboard). The Medications tab
  takes 2 (tick, then Sign) and so does paper when several lines are signed with one flourish; both stay.
- **Time + cognitive load:** ≤ 2 s from deciding to check a medication to reading it, the note still in view
  and nothing to remember across the switch. Measured by RUNBOOK §46, which this plan writes and a human runs.
  Outside the budget is a finding to file, never a budget to change.
