# ADR-0128 — One signature countersigns a set of waiting moves

- **Status:** Accepted
- **Date:** 2027-01-02
- **Spec version at acceptance:** 0.130
- **Builds:** [ADR-0118](0118-reattribution-moves-whole-statements-by-overlay.md) slice 5's sixth PR (5c-3), on the
  countersign and withdraw doors of [ADR-0120](0120-the-countersigner-capability-and-withdraw.md), the tray of
  [ADR-0124](0124-the-countersigners-tray.md), the light of
  [ADR-0126](0126-one-light-per-chart-says-what-is-outstanding.md) and the move sheet of
  [ADR-0127](0127-one-sheet-moves-what-was-entered-on-the-wrong-chart.md).
- **Supersedes in part:** [ADR-0124](0124-the-countersigners-tray.md).
  - Decision 6, for medication lines: one can now be countersigned in the window, and an event that is *named* counts as
    shown (decision 4 below). Notes, allergy lines and "none known" statements keep its rule. A press now also carries
    what was shown, which ADR-0124 said it did not (decision 3 below).
  - Decision 7: a decline still *reads neither the statement nor the pane* of a move that only waits. Of a move already
    in effect it now reads the statement and the unsigned work that refers to it (decision 8 below).
  - Decisions 4, 5, 8 and 9, as to the row: the tray lists groups, its commands act on a list of moves, and for two
    entries or more a refusal and an outcome have words of their own.
- **Design:**
  [`superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md`](../../superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md),
  section *Design — 5c-3: one countersignature for the set* (maintainer-approved 2027-01-02), plan
  [`superpowers/plans/2027-01-02-reattribution-slice-5c3-set-countersign.md`](../../superpowers/plans/2027-01-02-reattribution-slice-5c3-set-countersign.md).
  Built in PR #1502. No database change: `SCHEMA_GENERATION` stays 99 and the window floor stays 99.
- **Issues:** [#1302](https://github.com/cairn-ehr/cairn-ehr/issues/1302) (tracking),
  [#1311](https://github.com/cairn-ehr/cairn-ehr/issues/1311) (ruling 6),
  [#1490](https://github.com/cairn-ehr/cairn-ehr/issues/1490) (the window's half).

## Context

One *Sign and move* (ADR-0127) can leave three entries waiting for a second signature. Until now the countersigner
opened three rows and signed three times, and a medication line among them could not be countersigned in the window at
all. On paper the records officer is handed the bundle with one slip, reads each sheet against both folder labels and
initials the slip once.

One signature for several entries has its own dangers. The countersigner may sign for an entry they never saw, because
it joined the pile after they read it. One press may decline three entries when one was meant.

The tray also had a gap of its own. **Decline** asked only whether a move still waits. A move can be listed as waiting
and be in effect at this node all the same, without a countersignature that counts (ADR-0125). Declining it sends the
entry back without what was added to it since (#1490).

## Decision

1. **The tray lists groups.** A group is the waiting moves with the same mover's key, the same *From*, the same *To* and
   the same basis. The node ranks a move for particular care by its two charts and its basis, so a group needs that care
   whole or not at all. Nothing in a signed move says which moves one *Sign and move* filed together, and nothing is
   added to say it. A group stands where its first move stood in the node's order. Its summary reads *3 entries · moved
   by Dr A · recorded here from 14:12*; a group of one keeps the words the row had. The tray's count stays the number of
   waiting moves.

2. **An opened group is read in one snapshot, and every entry of it is judged.** Each entry that can be countersigned
   has a tick box, ticked: the countersigner reads and unticks. An entry that cannot be countersigned has no tick box.
   It says why, and has a **Decline** of its own, so the group's Decline never takes in an entry nobody ticked. Two
   waiting moves that name the same entry cannot both be countersigned, and one refusal would stop the whole set. So
   neither is offered, whoever filed it, and each says that one of them must be declined first. When the group cannot be
   read it says so, and its entries are listed by kind and time, each with its own Decline.

   An untick is kept for as long as the tray is open, however often the group is read or drawn again, and is forgotten
   when the tray closes. While a press is in flight, every button and tick box that acts on a move is down, in every
   group. When some moves of a group wait no longer by the time it is opened, *One of these moves no longer waits for a
   second signature. The group has been read again.* stands above the tray. The list is read again and the group is
   opened again. If a move has gone once more by then, that is said too and the group stays closed, so this cannot loop.
   When none of them waits, the sentence is *This move no longer waits for a second signature.* and the list is read
   again.

3. **What was shown goes back with the press.** The read gives each entry its `shown`: the words it drew, the events it
   named, the mover's dose statement and the sentence that blocks it, as one text. The page sends it back unread, with
   the group's reasons for particular care. The command reads the group again and compares both before the key is asked
   for. So an entry whose words have changed though no event was added is refused (after midnight, for one, when a time
   reads with its date), and so is a group on whose charts a dispute was opened since. A move that joined the group
   after it was drawn was never sent, so it is not signed.

4. **A medication line is drawn in the move sheet's words, and every event of the move is named.** The mover and the
   countersigner sign for the same words: the drug, the dose and directions, and the state, one line for each row of the
   medication list. Under *In this move, named here and not shown in full:* stands each event, the beginning included:
   what it is, when this node recorded it (a dose recorded as given is named by when it was given), and who is named on
   it. The stop that giving a stat order signed with the dose has no line of its own. Somebody this node cannot name
   reads *someone not enrolled at this node*, and an event that names nobody but the recording node says *nobody this
   node can name*. The line can be countersigned when all of these hold, and the first that fails gives the reason:
   - every event of the move is held here and can be opened;
   - the statement those events belong to now is still the move's set;
   - a row of the medication list stands for the line, and this build can say what every event is;
   - no such row also stands for another line. A row that does is two lines recorded as the same drug, and its words may
     be the other line's.

   **The price** is that the countersigner does not see an earlier dose, a superseded signature or a drug code
   ([#1501](https://github.com/cairn-ehr/cairn-ehr/issues/1501)). The window shows a line's earlier doses on no screen.

5. **Every verdict the window can give comes before the key, and all of the set is filed or none.** In one snapshot the
   ticked moves must all still wait, be one group, be fit to countersign, and read as they were shown. When two or more
   are ticked, a refusal about one of them names it by its kind and time. Then the key is asked for once, and one
   transaction files a signed countersign for each move, through the door that exists, in ascending order of the moves'
   ids. The floor judges each of them again. If it refuses one, nothing is filed: *Nothing was countersigned. The node
   refused an allergy line, recorded here 14:12:*, then the floor's sentence. That says where the refusal was raised. It
   does not say that unticking the entry helps, because what the floor holds against the signer is raised at the first
   entry it reaches. A failure that is not the floor's verdict files nothing and names no entry. A commit with no
   ordinary answer is *NOT known* for the whole set (#814). **Decline N** files a withdraw for each move in the same
   way. Before the key it asks only that all still wait, that they are one group, and what decision 8 says.

6. **A set can deadlock with a peer's event, and the database says so.** The door takes a move's lock first and then the
   locks of both its charts, and all are held until the commit. So after its first follow-up a set holds the charts
   while it asks for the next move's lock. A peer's countersign of that next move, being applied, holds that move's lock
   and asks for the same charts. Postgres detects this and stops one side (40P01), and it may be either. Nothing is
   half-filed: a set that is stopped files nothing and its outcome says so, and a peer's event that is stopped is tried
   again by the sync. [#1503](https://github.com/cairn-ehr/cairn-ehr/issues/1503) records the remedy, every move's lock
   before the first follow-up, which needs a database change. Two sets at this node do not stop each other this way:
   each waits at the node's clock row before it takes any lock. That row gives the other deadlock `db/093` lists, which
   a single countersignature can meet too: a peer's follow-up of the same move takes the move's lock first and the row
   last.

7. **A move already in effect without a countersignature that counts is said as that.** *This move is already in effect
   here without a countersignature that counts. Declining withdraws it, and the entry goes back unless another move
   holds it too.* None of the entry's own words are drawn with it, and it has no tick box, because this node's door
   refuses to countersign it: its events no longer read on *From*. The window asks the marks of ADR-0125 of the *To*
   chart alone. A move between two of the charts asked about has no mark, so asking about *From* as well would hide it.

8. **Every decline in the tray asks, before the key, whether its move is in effect.** A move in effect is declined on
   its own: **Decline N** is refused when it holds one. The entry's own Decline then makes the two checks the light's
   *Withdraw the move* makes (ADR-0126). It is refused before the key when something was added to the entry on the *To*
   chart since, when unsigned work refers to it, or when that cannot be read. The sentences are that command's, said for
   the front door: *A dose was recorded on the "To" chart since. Declining would leave it behind. Ask whoever runs the
   node.* A move that only waits is asked none of this, because nothing has moved. The command line and the database
   door make no such check (#1490 stays open for them).

9. **After a countersignature the medicines on the right chart are checked.** ADR-0127 checks only what moves at once.
   It tells the mover that a waiting allergy or medicine has not been checked, and nothing checked it when it arrived.
   The same check now runs on *To* for what arrived, once the countersignature is in the record, in a hold of the
   connection of its own. It cannot undo the countersignature or make it read as failed. It names each medicine it marks
   because of what arrived, with the medication list's own warnings, and each it could not check. **A check that was not
   made is said:**
   - when it could not be made: *What arrived could not be checked against the allergies and medicines on the "To"
     chart. Look at both there.*;
   - when the commit got no answer: *If anything moved, it was NOT checked against the allergies and medicines on the
     "To" chart: look at both there.*

   An entry whose chart could not be read again after the commit counts as arrived, so the check looks at it.

   These sentences speak of the *To* chart, and the group that named it may be gone once the tray has been read again.
   So whatever a Countersign answers, unless it was refused, is followed by the group's own *To* line: the patient's
   name, date of birth, age and sex at birth, and **Open**. Once a chart has been left, that **Open** is taken away and
   the name and the warnings stay. Leaving a chart empties the list of charts this window may open, so the button could
   be refused.

10. **The light leads to the tray.** An item about a move that waits to leave or to arrive, one that left without a
    countersignature that counts, and one that arrived without one when the reader is not its mover, has *Show it at the
    front door*. It leaves the chart as *Find another patient* does, clears what an earlier press said at the front
    door, opens the tray and the group that holds the move, and puts the focus on that group's line. If the chart does
    not leave, nothing more happens. When no group holds the move, the window asks the node for that one move and says
    its refusal above the tray: *This move no longer waits for a second signature.* The page passes the move's id, which
    the item already carried. No chart id is added to what the light is sent.

11. **Generation 99 and window floor 99 stand.** No database function, grant or table changes. Two comments on lock
    order, in `db/093` and `db/094`, are corrected.

## Calls made, for the maintainer to check

**In the design:**

1. The group's key holds the basis, so that *needs particular care* is true of the whole group.
2. Everything that can be countersigned is ticked when the group opens. The reading is the check.
3. Tick boxes stand only on entries that can be countersigned. Any other keeps a Decline of its own.
4. All or none, for Countersign and for Decline.
5. A group of one reads as a row did.
6. Every event of a medication line is named, the beginning included. An event this build cannot name blocks
   Countersign. An event that names nobody does not, and says so.
7. What was shown goes back with the press (decision 3).
8. A line reconciled with another is not offered, with the move sheet's reason, before the key.
9. Two waiting moves of one entry are not offered.
10. Every decline asks whether its move is in effect, and one that is makes the light's checks (decision 8).
11. The sentence for a move in effect is not #1311 ruling 6's *declining returns the statement*: another move may hold
    the entry too.
12. The allergy check runs after a countersignature too. It closes a gap ADR-0127 left.
13. A floor refusal names the entry it was raised at, and does not say that unticking it helps.
14. The button reads *Show it at the front door* and leaves the chart as *Find another patient* does.
15. No database function changes.
16. The budget is 30 s for three entries, reading included. RUNBOOK §44's 15 s stays for one.
17. This ADR records that decisions 6 and 7 of ADR-0124 change.

**In the plan:**

1. `shown` is the words themselves, not a digest. It costs a few kilobytes for each press.
2. The reasons for particular care come with the group's read, in the same snapshot, and no longer with the list. A
   group whose read fails shows the mark alone.
3. `countersign_group_detail`, `countersign_waiting_moves` and `decline_waiting_moves` are new. `decline_waiting_move`
   stays, for an entry's own Decline. `countersign_move_detail` and `countersign_waiting_move` are gone.
4. A press checks that its moves are one group. Otherwise a page that sent moves of two would have one signed under the
   other's reasons for care.
5. Whether two moves name one entry is asked of the whole waiting list, not of the group.
6. A set of one keeps the sentences ADR-0124 gave a row, and a floor refusal with no lead.
7. The sentences the design left open were fixed in the plan.

**During the build:**

1. **A set does open a new deadlock** (decision 6). The approved design said that it *opens no new pair of transactions
   that stop each other*. The review of the first task found that this was wrong, and the design and the comments in the
   SQL were corrected.
2. A refusal is one text, the lead and then the floor's sentence. The plan asked for two elements. That rule is for a
   peer's words, and the floor's are this node's own.
3. When one of several ticked moves no longer waits, or none of them does, the refusal is *One of these moves no longer
   waits for a second signature. The group has been read again.* The sentence for one move speaks of *this move*, which
   is false of a set.
4. Moves of two groups are refused with *These moves are not one group. The list has been read again.* Only a fault of
   the page can cause it.
5. An entry whose chart could not be read again counts as arrived for the check (decision 9). The price is a warning
   about an entry that did not in fact arrive.
6. When several were countersigned and not all are known to read on *To*, each such entry has its line, with where it
   reads or that this could not be read.
7. A countersignature with no answer says that no check was made (decision 9). The plan's fixed words left that out.
8. After a Countersign the outcome carries the *To* line with its **Open** (decision 9). The plan had the check speak of
   *the "To" chart* when nothing on the page named it any more, and a clinician could have looked at the next group's.
   The price is that a patient's name stands at the front door until the tray says something else.
9. That **Open** goes when a chart has been left (decision 9). The price is that the patient must be found by search the
   second time.
10. A move that has gone when its group is opened is said (decision 2). The plan had the group close and the list read
    again without a word. The price is that this sentence takes the place of whatever stood there.
11. The group is then opened again, once, because the sentence says that it has been read again.
12. Unticks are kept while the tray is open, and all buttons and tick boxes are down during a press (decision 2). Before
    that, a group drawn again during a press could show a tick the clinician had taken away. The price is that closing
    the tray forgets the unticks: opened again, everything that can be countersigned is ticked.
13. **This ADR supersedes more of ADR-0124 than the design's call 17 says.** Call 17 names decisions 6 and 7. Decisions
    4, 5, 8 and 9 speak of a tray of rows, each with its own commands and outcome, and that is no longer so either.

## Paper parity (§1.2)

- **Paper counterpart:** the records officer handed a bundle of misfiled sheets with one refiling slip reads each sheet
  against both folder labels and initials the slip once.
- **Steps:** paper takes N = 2 acts, however many sheets: read them, initial the slip. The architecture forces M = 1:
  one signature, each countersign being its own signed event at no extra act. The window takes K = 2: open the group,
  press **Countersign N**.
- **Time and cognitive load:** 30 s or less from the front door to three entries countersigned, one of them a medication
  line, reading included and the passphrase typed once. 5 s or less from the light's button to the group open with the
  focus on it. Nobody has measured either. A human does, in RUNBOOK §49.

## Consequences

- **Built:** `cairn_node::reattribution_followup_set` (several follow-ups in one transaction) and `exception_marks_of`
  (the marks of exactly the charts given); in `cairn-gui-tauri`,
  `countersign_tray/{group,group_detail,medication,decline,outcome}.rs`; `src-ui/countersign_group.js`; the move sheet's
  words, the light's two withdraw checks and the check after a move, now shared with the tray. No new event type, no
  wire change, no door changed. The tests that hold each rule are named in
  [`durable-rules.md`](../../developers/durable-rules.md).
- **Not guaranteed:**
  - **A group is not "what was filed together".** Two sets that one mover filed between the same two charts on the same
    basis read as one group. What moved at once, needing no second signature, is not in it.
  - **A medication line's earlier doses, superseded signatures and drug codes are named, not shown** (#1501). Who is
    named on an event is whoever its contributor list names, apart from the node that recorded it. The time is this
    node's.
  - **`shown` is of the words this window draws.** What it only names, an earlier dose for one, is covered by the test
    that the statement is still the move's set: an event's body never changes, and a new event changes the set.
  - **What changes between the window's check and the commit is judged by the floor alone.** The key is asked for in
    between, so they are two transactions. The floor asks again whether the statement has grown or moved and whether the
    line is reconciled. It does not ask what was shown, so a dispute opened in that moment stops nothing.
  - **The checks before a decline of a move in effect are the window's.** The command line and the database door make
    none, and the gaps that `withdraw.rs` lists stand here too (#1490).
  - **A set can deadlock with a peer's follow-up of one of its moves** (decision 6, #1503). It was found by reading the
    lock order; no test makes it happen.
  - **The check after a countersignature informs the countersigner,** who may not be the one treating the patient. The
    medication list on *To* marks the same medicine for whoever opens that chart. The check's limits are those ADR-0127
    lists.
  - **A move in effect between two charts that have since been linked to each other** is marked by the tray, which asks
    about *To* alone, and not by the light, which asks about the whole record.
  - **A group with many medication lines may not be readable.** The query that reads the events of one medication line
    is stopped after 8 s. Nothing else in the group's read has a limit of its own. The whole read is one hold of the
    connection, which is cut off after 15 s, so several slow lines can pass that though none of them took 8 s. Past
    either limit nothing of the group can be countersigned now, and each entry keeps its own Decline.
  - **A demographic entry still cannot be countersigned in the window**
    ([#1211](https://github.com/cairn-ehr/cairn-ehr/issues/1211)). Nor can a move none of whose events this node holds:
    it is called *a record*, and its sentence offers the node's command line, where the door refuses it too.
  - **What a press said stands only until the tray says something else,** its warnings about medicines included. The
    next press clears it, and so does *Show it at the front door*. Opening a group from which a move has gone puts
    another sentence in its place. The medication list on *To* keeps its own marks.
  - **The focus does not follow a group that is opened again,** after a refusal or after a move has gone, and a press
    does not put the focus back: the button that was pressed went with the list. Only *Show it at the front door* moves
    it.
  - **Nobody has used the real window.** The page was walked headlessly in Chromium and WebKit against a stand-in for
    the node. That cannot show how the real window passes a command's arguments, a real key, or a real node's answers
    and delays. Those, a screen reader, the system's own Tab order and the stopwatch are RUNBOOK §49.
- **Next:** 5c-4 (unsigned work moves too), to be designed first
  ([#1302](https://github.com/cairn-ehr/cairn-ehr/issues/1302)).
