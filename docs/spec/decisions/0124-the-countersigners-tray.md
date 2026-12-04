# ADR-0124 — The countersigner's tray

- **Status:** Accepted
- **Date:** 2026-12-05
- **Spec version at acceptance:** 0.126
- **Builds:** [ADR-0118](0118-reattribution-moves-whole-statements-by-overlay.md) slice 5's second PR (5b-1), on the
  floor of [ADR-0119](0119-reattribution-tier-3-is-the-two-person-rule.md) to
  [ADR-0123](0123-the-window-moves-a-note.md). It delivers ADR-0120's countersign and decline at the window, and
  #1284 (the countersigner sees who the mover says received a given dose).
- **Supersedes:** [ADR-0123](0123-the-window-moves-a-note.md) decision 9's sentence that the countersign door
  appends *; it cannot be countersigned here as it stands* to the open-addition refusal (decision 3 below). The rest
  of ADR-0123 stands.
- **Design:** [`superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md`](../../superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md),
  section "Design — 5b" (maintainer-approved 2026-12-05), plan
  [`superpowers/plans/2026-12-05-reattribution-slice-5b1-countersign-tray.md`](../../superpowers/plans/2026-12-05-reattribution-slice-5b1-countersign-tray.md).
  Built in PR #1304: `db/070`, `db/092` and `db/094` edited in place, no new door function, `SCHEMA_GENERATION` 97,
  window floor 97.
- **Issues:** [#1301](https://github.com/cairn-ehr/cairn-ehr/issues/1301) (tracking),
  [#1284](https://github.com/cairn-ehr/cairn-ehr/issues/1284),
  [#1294](https://github.com/cairn-ehr/cairn-ehr/issues/1294);
  [#1219](https://github.com/cairn-ehr/cairn-ehr/issues/1219),
  [#1226](https://github.com/cairn-ehr/cairn-ehr/issues/1226). 5b-2:
  [#1305](https://github.com/cairn-ehr/cairn-ehr/issues/1305).

## Context

After slice 5a a move of another clinician's note waited for a second signature, and the window said so on both
charts, but only `cairn-node reattribution-countersign` could give that signature. No countersigner at a terminal
runs it, so a waiting move stayed waiting. The countersigner also needs to see what they are signing: on paper the
records officer handed a refiling slip reads the sheet against both folder labels before initialling it.

Two things stood in the way at the floor. The window could not read who holds the countersigner right
(`cairn_countersigner_staff()` was owner only), so the superuser panel could not show who holds it. And the
countersign door's open-addition refusal (ADR-0123 decision 9) told the countersigner something false: *it can be
moved once that addition is signed or discarded*, then *it cannot be countersigned here as it stands*. Once the
addition is signed, the statement has grown, so check (4) refuses the waiting move as leaving it out. It must then be
withdrawn and filed again (#1294).

## Decision

1. **The floor gains grants, no door.** `cairn_countersigner_staff()` (db/092) is granted to `cairn_window` and
   revoked from `cairn_agent` (#1129), for the superuser panel's countersigner toggle.
   `cairn_reattribution_tier3_reasons` (db/094 section 1a, invoker's rights) is granted the same way, so the tray can
   show why a move needs particular care. Both are new lines in `db/window_door_surface.txt`; the generation stays 97
   and the window floor 97, because an older window never calls either and misses nothing.

2. **The floor's Tier-3 reason strings are now window copy.** The tray shows each string
   `cairn_reattribution_tier3_reasons` returns, verbatim, under *Needs particular care because:*. Rewording one in SQL
   changes what a countersigner reads. Pinned by
   `countersign_tray/tests.rs::a_move_across_the_training_line_lists_why_it_needs_care`.

3. **The countersign door's open-addition refusal has its own sentence.**
   `cairn_reattribution_open_addition_countersign_refusal(p_ids)` (db/070, beside the move door's
   `cairn_reattribution_open_addition_refusal`, owner only) answers *someone is still adding to this note; once that
   addition is signed the move must be withdrawn and filed again, and once it is discarded it can be countersigned*.
   db/094's check (4) tail calls it after the medication refusal and raises it as `'%: %'`, with no tail. The
   medication refusal keeps its tail *; it cannot be countersigned here as it stands*. **This supersedes ADR-0123
   decision 9's "appends *; it cannot be countersigned here as it stands*"** for the open-addition case. The move door
   (db/091) still calls the move door's own function. One rule, two sentences, each with one home.

4. **The tray is window composition over reads that exist** (`cairn-gui-tauri/src/countersign_tray/`). At the front
   door, below the possible-duplicate tray and built as it is: a `<details>` whose summary is *Moves waiting for a
   second signature ({n})*, hidden only when nothing waits, re-read on every front-door show. Its list reads, under
   one hold of the connection, `reattribution_followup::pending(None)` (every waiting move on the node, Tier 3
   first, the node's order kept), the types of the events each move names, the movers' names
   (`cairn_note_signer_name`; a key this node cannot name reads *someone not enrolled at this node*), the Tier-3
   reasons, and one `candidates_by_id` and one `chart_facts` over both charts of every move. These are separate
   statements, not one snapshot. Each row's two charts are then admitted to `AppState::shown`, so **Open** works as
   any shown chart opens. A row's summary is the kind (*A note*, *An allergy line*, …), the mover and the time filed,
   with *needs particular care* on a Tier-3 row. Opened, it shows both patients (name with its kind mark, date of
   birth with its precision, age, sex at birth from `patient_demographic`, each with **Open**), the basis in words,
   the mover's reason after *Why:*, the Tier-3 reasons, and the mover's dose statement when the move carries one
   (#1284). The dose word is one of three sentences, or *The mover's statement of who received the dose recorded as
   given is not one this window can read.* for a word this build does not know, which is never echoed.

5. **What moves is drawn from bodies, never twins, and as its chart pane draws it.** A legibility twin is never
   checked against its body (#1233), so a peer could sign a move whose twin says one thing and whose body another. An
   opened row's detail (`countersign_move_detail`, `detail.rs`) reads, in ONE `REPEATABLE READ READ ONLY` snapshot
   (`in_snapshot`): whether the move still waits (`pending`), the types of its events, the statement its first event
   belongs to now (`cairn_reattribution_statement`, db/097, counted only if it reads under the move's `from`), which
   of its events this node holds and can open (each one asked of its own statement), and the pane's read of the `from`
   chart: `list_patient_notes` for a note, and for an allergy line the allergy pane's own read,
   `allergy_pane::read_list_in` (`person_charts`, `list_patient_allergies`, `group_status`), which reads on the
   caller's snapshot, so it joins this one. Pure code keeps the rows the move names: a note part through the notes
   pane's `note_row_view`, root first; an allergy item through `allergy_pane::pane`, including its *Earlier:* versions
   and *Entered in error* lines. A note part's co-signatures count as shown through its byline; an allergy item's
   older versions, de-label and withdrawal count as shown when its words name them (`allergy_shows`, over
   `allergy::thread::resolve`, the fold the pane is built on).

6. **Countersign is offered only for a statement the detail drew whole and unchanged.** `drawable` answers, first
   failure winning: the kind is a note or an allergy line, or *This window cannot show {kind} yet, so it cannot be
   countersigned here. Decline it, or countersign it at the node's command line.*; every named event is held and can
   be opened, or *Part of what this move names cannot be read on this node, so it cannot be countersigned here.*; the
   statement now is the move's set, in any order, or *This has changed since the move was filed, so it cannot be
   countersigned: Decline withdraws it, and the mover can file it again.*; every named event was drawn or shown
   through a drawn row, or *Part of what this move names is not shown on the chart, so it cannot be countersigned
   here.* Otherwise only **Decline** and the two **Open** buttons remain. **The command re-runs the same test
   before it signs**, so a
   stale screen cannot sign: `countersign_waiting_move` checks, in a pinned order
   (`act_tests.rs::the_order_of_steps`), fixture mode, then one `drawn_detail` call (still waiting, else *This move no
   longer waits for a second signature.*; drawn whole and unchanged, else its sentence), then the strip's key, then
   `countersign_move`. Every verdict the window can judge is said before the key is asked for; the floor's own
   refusals (a mover countersigning their own move, a signer without the countersigner right) come after it, at the
   commit. Nothing is remembered in `AppState`. The floor's check (4) still refuses a statement that changes between
   that test and the commit.

7. **Decline is a withdraw, signed by whoever presses it.** `decline_waiting_move` checks fixture mode and that the
   move still waits (`still_waiting`: the node's waiting list alone), asks for the key, and calls `withdraw_move`. It
   reads neither the statement nor the pane: a countersigner may decline what this window cannot show, and a pane read
   that fails cannot hold a decline hostage. The floor (db/094) decides who may: the mover or a holder of the
   countersigner right.

8. **The outcome is worded from the state after the act.** A refusal is the floor's own sentence, prefixed by
   nothing. A commit with no ordinary answer (#814) is *Whether this was countersigned is NOT known: the node did
   not answer. The list has been read again.* (or *…declined…*), with one line naming the event to look for and the
   cause (as 5a's move door does), never "not countersigned". A recorded countersign
   asks where the statement reads now (`cairn_reattribution_statement` of the first event) and has five arms: on
   `to`, *Countersigned. It now reads on the "To" chart.*; on `from`, on another chart, or not held, *Countersigned,
   but it has not moved on this node:* with one line saying which; and when that read fails, *Countersigned. Where
   it reads now could not be read:* with the read's error. A recorded decline is *Declined. The move was withdrawn
   and moved nothing.* It says only what the withdraw did and reads nothing more: a peer's move of the same
   statement may have been admitted while this one waited (db/091 allows one pending move per statement only at
   this node's door), so "it stays on the From chart" could be false. The outcome line sits outside the tray's
   `<details>`, so it stays on screen when settling the last waiting move hides the tray. When a row's move was
   settled at another terminal, opening or pressing it puts *This move no longer waits for a second signature.* on
   the outcome line, and the tray is read again.

9. **Each press is one act in flight, signed by the strip.** **Countersign** and **Decline** exist only on an opened
   row, never on a list line. A press runs through `leave_chart.js`'s `chartAct` (#1002), takes the strip's
   credential, and clears the strip both ways out (`clearSigner(true)` after any answer that is not a refusal, an
   outcome NOT known included). Each button is described by its row's summary (`aria-describedby`), so a screen
   reader says which move it acts on. Every peer's text (a patient's name, a recorded value, the reason, a part's
   text) is set as text in an element of its own after a label the window wrote; a staff member's name this node
   read from its own vault (the mover's, a part's byline) is the one exception, as in 5a's marks.

10. **The superuser panel grants the right.** `list_enrollers` also reads `cairn_countersigner_staff()` and gives each
    member `countersigner: Some(holds)`, or `None` for a superuser or admin, whom the list omits because the floor
    refuses them as holders. A row with a flag gets **Countersigner: Grant** or **Countersigner: Withdraw**, which
    calls `set_countersigner` through the token door `cairn_vault_set_countersigner`, as `set_enroller` does. The
    outcome is *{staff id} may now countersign moves to another patient's chart.* or *…may no longer…*. The panel's
    heading reads *Who may enrol staff, and who may countersign moves to another chart*.

11. **Generation 97, window floor 97.** Nothing an older window shows becomes false. The marks still name the filer
    and the filing time until 5b-2 (#1305) raises the floor.

## Calls made, for the maintainer to check

**In the design** (its six, as built):

1. The tray is node-wide and visible to anyone at the front door, as the duplicate tray is; the floor decides who
   may sign.
2. Countersign is offered only for a move whose statement the tray drew from bodies, as its pane shows it, with
   coverage proved by the floor's set test; otherwise only Decline and Open. In 5b-1 that is notes and allergy
   lines; medication lines wait for 5c (the maintainer's choice), demographic entries for #1211.
3. The parts are drawn from bodies, never twins (#1233).
4. No decline reason in 5b (no wire change).
5. The countersigner toggle sits in each member's row of the superuser panel, beside Grant/Withdraw enroller,
   worded *Countersigner: Grant / Withdraw*.
6. The window floor stays at 97 in 5b-1 and rises in 5b-2 (#1305).

**In the plan** (its seven):

1. "Is this move one the tray showed?" is asked of the node, not remembered: each act first checks the move is
   pending now. The tray is node-wide, so that is the same set.
2. The detail reads the panes' existing reads, not a third `notes_sql!` variant.
3. A note's co-signatures count as drawn through its part's byline, and an allergy de-label or withdrawal through
   the line it targets.
4. The front door re-reads this tray from `worklist.js`'s `refreshTray`, not from `funnel.js`.
5. In `--mock` the tray is empty, so hidden.
6. #1294 adds a second sentence function in db/070 beside the move door's.
7. This ADR, with spec v0.126.

**During the build** (rulings R1 to R11):

1. **One snapshot (R1).** `drawn_detail` does not call `allergies::read_list`, which takes the connection's lock and
   runs its own snapshot. It runs those three reads inside its own snapshot, with the waiting check and the statement
   read, so the parts, "still waiting" and "still the same statement" come from one moment. The final review gave the
   three reads one home, `allergy_pane::read_list_in`, which reads on the caller's snapshot: `allergies::read_list`
   runs it in a snapshot of its own, `drawn_detail` in the detail's.
2. **The webview's tests are source guards plus one walk (R2).** No JS test rig exists, by design. The tray and the
   toggle were walked once headlessly with Playwright against a stubbed `invoke`; between walks their behaviour is
   pinned only by source guards, as every other window script's is.
3. In `--mock` the tray is hidden (R3).
4. Each of Tasks 3 to 5 added the webview code that calls its own commands, because the command-registry guard
   fails while a registered command has no JS caller (R4).
5. **The node's reasons and the basis are shown in words (R5).** The design asked for "enough to verify what they
   countersign"; the tray shows the floor's Tier-3 reasons verbatim (decision 2), the basis as the window words it,
   and the mark *needs particular care*. It costs one more window grant.
6. The outcome line is outside the tray's `<details>` (R6).
7. **"Drawn" means what the allergy pane draws (R7).** Older versions count through *Earlier:*, a withdrawal or
   de-label through the words that name it. An event the pane does not draw (an overlay it does not count, an older
   de-label a newer one replaced) is *not shown on the chart* (`NOT_SHOWN`, a sentence the plan did not have).
   `NOT_READABLE` is kept for an event not held or not openable.
8. Countersign's "still waiting" and "drawn" checks are one `drawn_detail` call (R8); Decline ignores the drawn
   verdict.
9. A countersign that did not move the statement here has no floor reasons to quote, so its sentence is never left
   ending on a colon (R9).
10. **The five-arm outcome (R10)** of decision 8, each arm's line a constant in `view.rs`.
11. The superuser panel's heading names the countersign right (R11, found by the walk).

**Corrections to the design's words, found by fact-checking this record against the code:**

- The design put the tray's read in `cairn-node` (`reattribution_tray.rs` or beside `pending`). It is window
  composition in `cairn-gui-tauri/src/countersign_tray/` over existing reads; `pending` gained only a generic client
  so the detail can call it inside its snapshot.
- The commands are `countersign_waiting_move` and `decline_waiting_move`, not `countersign_move` / `decline_move`.
- The CLI's `reattribution-pending` does not print date of birth or sex (the design left it to the builder).
- "The detail says so in the floor's terms (*this has changed since the move was filed; the mover must withdraw it
  and file again*)": the CHANGED sentence (decision 6) is the window's own wording of that advice; the floor's
  sentences for the same case name event ids.

## Paper parity (§1.2)

The paper counterpart is a records officer handed a refiling slip, who checks the sheet against the two folder
labels and initials the slip, or hands it back. Paper takes N = 2 acts (compare, initial). The architecture forces
M = 1: one signed countersign or withdraw event. The window takes K = 2: open the row, press with the strip signed.
Opening the row is the paper "compare"; nothing in it is a confirmation. M ≤ N. The budget is **≤ 15 s from opening
the tray to a signed countersign**, the strip already holding the countersigner's ID; nothing to type. It is
measured by RUNBOOK §44, which a human runs. A figure outside the budget is a finding to file, never a budget to
change.

## Consequences

- **Built:** db/070's countersign sentence and db/094's two tails; the window's grants on
  `cairn_countersigner_staff()` and `cairn_reattribution_tier3_reasons`; `countersign_tray/` (`mod.rs` the count and
  list, `view.rs` every sentence, `detail.rs` the drawn detail, `act.rs` Countersign and Decline);
  `src-ui/countersign_tray.js`; the superuser panel's countersigner toggle; the allergy pane's *Entered in error*
  lines carry their event id. No new event type, no wire change.
- **Not guaranteed:**
  - **The tray is at the front door, so anyone at the terminal can read a waiting move's text and both patients'
    names,** as anyone can open any chart without signing in today. The tray adds that the two charts are connected.
    Showing it only to a countersigner needs a signed-in session the window does not have.
  - **A decline carries no reason** (`ReattributionFollowUp` has none); adding one is a wire change. Until 5b-2
    (#1305), a declined move leaves no mark: the mover learns of it only by finding the move gone.
  - **Identity lines are name, date of birth, age, sex at birth and kind.** Two patients alike on all five are told
    apart by opening both charts.
  - **Until 5c ([#1302](https://github.com/cairn-ehr/cairn-ehr/issues/1302)), a waiting medication move is
    countersigned only at the CLI; until #1211, a demographic one.** The tray lists both, with the dose statement,
    Decline and Open.
  - **Until 5b-2 (#1305), the marks name the filer and the filing time** (#1295), and a move a late withdraw undid
    is unmarked (#1270).
  - **A press carries no fingerprint of what was drawn.** The countersignature covers the move by its address, not the
    screen. A part's text cannot change between the opening and the press: the statement is checked to be the move's
    set at the opening, again at the press, and by the floor at the commit, and an event's body never changes. Only a
    part's annotations can: who signed it and their key's standing, a chart's doubt mark, the drug list's review
    suffix, the relative date words. A change in which parts the pane draws is *Part of what this move names is not
    shown on the chart, so it cannot be countersigned here.* at the press.
  - **The tray's list is not one snapshot** (decision 4): a name or a date of birth asserted between its reads can
    show beside an older one. The detail, which decides Countersign, is one snapshot.
  - **Rewording a Tier-3 reason in SQL changes the tray's copy** (decision 2).
  - **After the last waiting move is settled, the pressed button goes with the tray,** so keyboard focus falls to
    the page. The outcome line is a `role="status"` region and should be announced; RUNBOOK §44 checks it with
    VoiceOver.
  - **The webview's behaviour is pinned by source guards and one headless walk** (ruling 2), never by the real Tauri
    window, until RUNBOOK §44 is run.
- **Next:** 5b-2, what the charts' readers see ([#1305](https://github.com/cairn-ehr/cairn-ehr/issues/1305): #1295,
  #1270, the declined-move mark, the window floor raised), then 5c, the allergy and medication lines
  ([#1302](https://github.com/cairn-ehr/cairn-ehr/issues/1302)), then slice 6 (the wrong-mark repair, with #1282).
