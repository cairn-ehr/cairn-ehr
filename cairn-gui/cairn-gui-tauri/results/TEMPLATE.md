# Paper-parity measurement — YYYY-MM-DD, \<host>

> Copy to `YYYY-MM-DD-<host>.md`. Follow [`RUNBOOK.md`](RUNBOOK.md). Record what you
> measured, not what the budget hoped for.

## Rig

| | |
|---|---|
| Host / CPU / RAM | |
| OS + webview version | |
| Build profile | `--release` / `--debug` |
| PostgreSQL version | |
| Database size (`event_log` rows) | |
| Operator | |

## Chart under test

| | |
|---|---|
| Lines displayed | |
| Of which unsigned or stale | |
| Of which already signed by someone else | |
| Reconciled groups (rows with >1 thread) | |
| Groups missing from chart | should be 0 — see runbook §2 |

## Measured — whole gesture, by stopwatch

Excludes finding the patient (`--patient` at launch). Finding it is timed separately, in *Front door* below.

| Gesture | n | median | p95 | Provisional budget | Inside? |
|---|---|---|---|---|---|
| Chart open → list rendered → unsigned lines signed | | | | ≤ 15 s | |
| Cease one drug | | | | ≤ 5 s | |

## Measured — write cost only, from `ui_gesture_timing`

| gesture_kind | size_bucket | n | p50_ms | p95_ms |
|---|---|---|---|---|
| | | | | |

## Step count against the paper counterpart (§1.2)

Paper counterpart: the inpatient drug chart.

| Act | Paper *N* | Architecture-forced *M* | Observed UI *K* |
|---|---|---|---|
| Review a 5-drug list, sign 3 unsigned/stale lines | 3 signatures | 1 | |
| Cease one drug | 2 (strike + initial/date) | 1 | |

`M > N` would be an architecture defect and must be filed (#217 rule). Record `K` as
observed, including typing the staff ID and passphrase if no key was held.

## Accessibility pass

Screen reader + version: \_\_\_\_ · Keyboard only: yes / no

| Check | Verdict | Notes |
|---|---|---|
| Line announces drug, dose, status and signatory in one utterance | | |
| Chart warnings announced before the table | | |
| Stop button names its drug | | |
| Reason field names its drug | | |
| Sign-off button announces the real thread count | | |
| Every control Tab-reachable, focus ring visible | | |
| "Will be signed" identifiable without colour | | |
| "Ceased" identifiable without colour | | |

## Front door — find or register (§5.3/§5.8, runbook §8)

| Gesture | Mode | n | median | p95 | Budget | Inside? | Observed K |
|---|---|---|---|---|---|---|---|
| Find an existing chart (fragment → pick → header shows the name) | live | | | | ≤ 5 s | | |
| Find an existing chart | `--mock` | | | | ≤ 5 s | | |
| Register a new patient (first keystroke → new chart open) | live | | | | ≤ 20 s | | |
| Register a new patient | `--mock` | | | | ≤ 20 s | | |

Register someone already on file (`John Smith` / `1975-02-02`): was that chart **first** in the
prompt? **yes / no**

| Front-door accessibility check | Verdict | Notes |
|---|---|---|
| A candidate row announces name, age and identity state in one utterance | | |
| A prompt row's text includes "This is them" | | |
| Opening a chart moves focus to the patient's name | | |
| A failed search is announced as a failure, never as "no match" | | |

## Compare and link — "Same person as…" (R2b-1, runbook §9)

| Gesture | Mode | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|---|
| "Same person as…" → Compare → read → Link → outcome line | live | | | | ≤ 20 s | |
| "Same person as…" → Compare → read → Link → fixture-refusal line | `--mock` | | | | ≤ 20 s | |

| Run | Findings shown | Key already held? |
|---|---|---|
| 1 | | |
| 2 | | |
| 3 | | |
| 4 | | |
| 5 | | |

| Compare-and-link accessibility check | Verdict | Notes |
|---|---|---|
| On Compare, veto findings announced before the table | | |
| Column groups announced as "This record" / "Other record" | | |
| An absent fact reads as a word, never silence | | |
| Link button Tab-reachable and announces disabled state (in flight); hidden, not disabled, for an incomplete comparison | | |
| Every panel outcome (refusal, fixture refusal, failed Compare, Outranked) shown AND announced | | |
| Close returns focus to "Same person as…"; a chart switch closes the panel without moving focus | | |

## Unlink one link — "Review this link…" (R2b-2, runbook §10)

| Gesture | Mode | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|---|
| "Review this link…" → read → Unlink → outcome line | live | | | | ≤ 15 s | |

| Run | Findings shown | Key already held? |
|---|---|---|
| 1 | | |
| 2 | | |
| 3 | | |
| 4 | | |
| 5 | | |

| Unlink accessibility check | Verdict | Notes |
|---|---|---|
| Each link's button announced with its own text | | |
| Findings announced before the table | | |
| An absent fact reads as a word, never silence | | |
| The link and unlink panels are never open together | | |
| Every outcome (refusal, Outranked, StillJoined, link gone) shown AND announced | | |
| Close returns focus to the opening link's button; after a successful unlink focus is on the heading | | |

## Review a possible duplicate — the banner (R5a, runbook §11)

| Gesture | Mode | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|---|
| Banner **Review** → read → Different people / Link → outcome line | live | | | | ≤ 20 s | |
| Chart open WITH a banner, vs a single-chart open (no proposal) | live | | | | banner open ≤ single-chart open | |

| Run | Verdict (Different people / Link) | Findings shown | Key already held? |
|---|---|---|---|
| 1 | | | |
| 2 | | | |
| 3 | | | |
| 4 | | | |
| 5 | | | |

| Banner accessibility check | Verdict | Notes |
|---|---|---|
| Banner announced as a region, never an alert; no re-announcement | | |
| Focus does not jump on chart open | | |
| Each Review announces whose record it opens | | |
| Heading list names each entry by its record, never N identical headings (#737) | | |
| Other record's medications announced under their own heading; a failed read is spoken | | |
| Review shows both verdict buttons only for a complete comparison; a refusal that cannot change hides both | | |
| Every outcome shown AND announced (Recorded/Linked on the chart line, refusals in the panel) | | |
| Close returns focus to the Review that opened it | | |

## Clear the possible-duplicate tray (R5b, runbook §12)

Entries in the tray at the start: \_\_\_\_ · status line shown above it? \_\_\_\_

| Gesture | Mode | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|---|
| Tray CLOSED → expand → Review → banner Review → read → verdict → outcome line (5 acts) | live | | | | ≤ 25 s | |
| Tray already OPEN → Review → banner Review → read → verdict → outcome line (4 acts) | live | | | | ≤ 25 s | |
| Find (`mich`), no open proposals (tray hidden) | live | | | | ≤ 5 s | |
| Find, tray present and closed | live | | | | ≤ 5 s | |
| Find, tray OPEN, right after "Find another patient" | live | | | | ≤ 5 s, not slower than hidden | |
| Expand → Review → fixture chart open | `--mock` | | | | — (reported apart) | |

| Run | Tray open before? | Verdict (Different people / Link) | Entry gone and count one lower on return? |
|---|---|---|---|
| 1 | no | | |
| 2 | yes | | |
| 3 | yes | | |
| 4 | yes | | |
| 5 | yes | | |

| Tray accessibility check | Verdict | Notes |
|---|---|---|
| Summary announced with its count | | |
| Expands and collapses by keyboard alone | | |
| Each Review announces the newer record's first identity line | | |
| Heading list names each entry by both its records, never N identical headings (#796) | | |
| Nothing in the tray takes focus or is announced as an alert | | |
| On a non-Current node the status line is read before the tray | | |

## A colleague's link lands mid-review (#797, runbook §14)

| Gesture | Mode | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|---|
| Sign off refused → chart re-read → "Now part of it: B." | live | | | | ≤ single-chart open time | |
| "Read this chart again" after a failed read (chart read paused by rename, then restored; 1 act) | live | | | | ≤ single-chart open time | |
| Press → failed-read line, the node not answering (§14 (d), table locked) | live | | | | ≤ 15 s (≤ 35 s queued) | |

| Run | Sentence named exactly the colleague's chart? | Own link announced? (must be no) |
|---|---|---|
| 1 | | |
| 2 | | |
| 3 | | |
| 4 | | |
| 5 | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| Refusal, "read again" and "Now part of it" announced in order | | |
| "Read this chart again" reachable by Tab at all times | | |
| Nothing takes focus on its own | | |
| Waiting bar: none on an ordinary press; announced at most twice ("Waiting…", "Reconnecting…") | | |

## Withhold and release (#832, runbook §15)

| Gesture | Mode | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|---|
| Chart open → W recorded (until reviewed) | live | | | | ≤ 10 s | |
| Chart open → W recorded (until a time) | live | | | | ≤ 10 s | |
| Release | live | | | | ≤ 5 s | |

Steps: Withhold paper *N* = 2 → forced *M* = 2 → observed *K* = \_\_ · Release paper 1 → 1 → observed \_\_.
`M > N` is an architecture defect (file it).

| Behaviour | Verdict | Notes |
|---|---|---|
| W reads in local time | | |
| Empty or partial time refused, never "until reviewed"; select back to "until reviewed" empties the time | | |
| Second press during the write does nothing; fields cleared after success, kept (button live) after a refusal | | |
| A W starting or ending redraws the line by itself, within seconds | | |
| Line still counted by Sign off and still has Stop | | |
| Hover does not flicker | | |
| Withheld + will-sign line shows both bars | | |
| Release beside an undrawn colleague's W leaves it and says so | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| Tab reaches each W; text then reason read | | |
| Until select and time field labelled with the drug | | |
| Withhold and Release named by drug | | |
| W reason field names the drug | | |
| Ceased line's reason (when one was given) reads on focus | | |
| Pinned reason closes on Escape, and on a click elsewhere | | |
| Withheld line identifiable without colour | | |

## Sign in and sign (GUI sign-in slice 1, runbook §16)

Logging settings checked before the run (`log_statement`, `log_min_duration_statement`,
`log_parameter_max_length_on_error`, `pg_db_role_setting`): **safe / not safe** \_\_ ·
Window on the node's machine, or over an encrypted link: \_\_

| Gesture | Mode | Key hold | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|---|---|
| Sign one act: first keystroke in Staff ID → outcome | live | 0 | | | | ≤ 3 s | |
| … of which press → outcome | live | 0 | | | | — | |
| Enrol one member: form opened → "is enrolled" | live | 0 | | | | (record) | |

Steps: sign paper *N* = 1 → forced *M* = 1 → observed *K* = \_\_ · next nurse paper 0 → Cairn 0 → observed extra
acts \_\_. `M > N` is an architecture defect (file it).

| Behaviour | Verdict | Notes |
|---|---|---|
| Lock: wrong / right / not set / node stopped each say their own sentence | | |
| Enrol: mismatch, duplicate, clinician credential each refused with their sentence; fields emptied | | |
| A superuser's key is never held, and is refused on a clinical write | | |
| A staff ID with capitals and spaces signs as the enrolled member | | |
| Hold 900: held key serves; the next nurse's credential replaces it; Lock clears it; a hold runs out | | |
| Hold 900: a key repudiated elsewhere says "The key you signed in with here can no longer sign. …" (#1151) | | |
| Back-off: tries 1–3 free, try 4 "Wait 1 s", a press inside the wait is "Too many tries" and not counted | | |
| Staff ID retyped after a refusal (count) | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| Lock screen, strip and enrol form complete by keyboard alone | | |
| Every field announced by its label | | |
| Each refusal and back-off sentence read once, whole; no passphrase spoken | | |
| "Signed in for the next act" announced; nothing takes focus on its own | | |

## Enrol in person, re-key, change a passphrase, confirm (GUI sign-in slice 2, runbook §17)

Site expiry during the timed runs: **off** \_\_ · Window on the node's machine: \_\_

| Gesture | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|
| Enrolment by an enroller: "I'm new" → the newcomer's first own signature | | | | ≤ 2 min | |
| Re-key in person: form opened → first signature with the new passphrase | | | | ≤ 1 min | |
| Change my passphrase: form opened → "Your passphrase is changed." | | | | ≤ 30 s | |
| Superuser confirm: press → row leaves the worklist | | | | ≤ 10 s per row | |

Steps: enrolment paper *N* = 0 → forced *M* = 2 → observed *K* = \_\_ · re-key paper 0 → *M* = 2 → observed \_\_ ·
change of passphrase paper 0 → *M* = 1 → observed \_\_ · confirm 1 press per row → observed \_\_. `M > N` is already
filed (#919); record the counts against that issue.

| Behaviour | Verdict | Notes |
|---|---|---|
| Grant: "now has the enroller role"; a non-superuser's credential refused; strip passphrase emptied | | |
| Enroller enrols a clinician; refused for admin or superuser; newcomer's key on the worklist | | |
| Re-key: old passphrase answers "replaced on …, approved by …" and counts as a try; same actor (`rotate-key`) | | |
| Superuser re-keyed only at the console (`vault-rekey-superuser`) | | |
| Change of passphrase: works; wrong current counted; same-as-current refused | | |
| Confirm leaves the worklist; Repudiate asks no question and the member is then refused | | |
| Repudiate key on a confirmed member's row; the row then says repudiated; their unconfirmed approvals turn doubtful | | |
| Re-key success line: enroller's says a superuser must confirm; superuser's does not | | |
| Expiry: strip warns naming the ID; worklist shows the stop date; an expired key refused, then confirmed | | |
| Measurement 7, run LAST (empties the vault): a re-key without name/contact refused before any release; with them, re-keyed on the same actor, superuser wording | | |
| Window DB-gated tests run (CI's `test` job since #905, or by hand): no `skipped:`, the five named tests pass | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| Both new forms and the panel complete by keyboard alone; `admin` reachable in Enrol staff | | |
| Every new field announced by its label; row buttons announced with their row | | |
| Every outcome sentence read once, whole; no passphrase spoken | | |
| A double press on Confirm sends one act; nothing takes focus when the worklist redraws | | |

## Write, autosave and sign a progress note (GUI sign-in slice 3a, runbook §18)

Window on the node's machine: \_\_ · Terminal-id file present after first launch: \_\_

| Gesture | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|
| Open the editor: *New note* → caret in *Progress note* | | | | ≤ 1 s | |
| Sign a note: first keystroke in Staff ID → "Signed — the note is on the chart." | | | | ≤ 3 s | |
| Sign a note: press → outcome share | | | | — | |
| Crash recovery: acts before typing can continue | | | | 0 | |

Steps: writing and signing paper *N* = 3 → forced *M* = 3 → observed *K* = \_\_ · reading the notes 0 → 0 → observed
\_\_ · after a crash paper — → *M* = 0 → observed \_\_. `note-sign` write cost (section 5): \_\_ ms.

| Behaviour | Verdict | Notes |
|---|---|---|
| Text that looks like markup signs and reads back exactly as typed; stored escaped | | |
| No stated time: "… no stated time · writing began HH:MM {date}", basis `recording-started`; a stated time: "… HH:MM {date} (stated)" | | |
| `recording_ended` is the last keystroke, not the press | | |
| A partly typed time refuses Sign with its sentence; the saved stated time is kept | | |
| The editor and time field are read-only while a Sign is in flight | | |
| A stated time with seconds survives a reopen and signs with its seconds | | |
| A hard kill: the draft is back on relaunch; loss within a second of a keystroke: \_\_ | | |
| Node unreachable: "not saved yet — your text is still here"; Sign says it cannot sign; next keystroke saves | | |
| Another terminal's draft listed read-only; editable again with the terminal id restored | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| New note, editor, time field and Sign complete by keyboard alone; Enter in the time field signs nothing | | |
| Editor and time field announced by their labels | | |
| Each note read with its text, grade and time; the withheld sentence read | | |
| Sign sentence read once, or twice (`#note-status` + `#outcome`) — record which | | |
| No dialog; nothing takes focus on its own | | |

## Who's here, the idle re-lock and a draft's parts (GUI sign-in slice 3b-1, runbook §19)

Staff on the node: \_\_ (50 for Measurement 1) · `--idle-lock-minutes`: \_\_ · `--key-hold-seconds`: \_\_

| Gesture | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|
| Hot key → "Writing as …", a recent person | | | | ≤ 3 s | |
| Hot key → "Writing as …", someone never picked here | | | | ≤ 3 s | |
| Re-lock: first passphrase keystroke → back at the chart | | | | ≤ 10 s | |
| Continue here: press → caret in *Progress note* | | | | ≤ 1 s | |
| A switch within a second of a keystroke: characters lost | | | | 0 | |
| Continue here with nobody named: acts / time to the caret (#974) | | | | paper 1 | |
| Reopen a draft after a hard kill: acts / time before typing (#974) | | | | 3a: 0 | |

Steps: writing and signing paper *N* = 3 → forced *M* = 3 → observed *K* = \_\_ · adding below a colleague 1 → 1 →
observed \_\_ · finishing at another terminal 1 → 1 → observed \_\_ · resuming after the re-lock 2 (+ walk) → 3 →
observed \_\_ · finishing elsewhere with nobody named 1 → 2 → observed \_\_ · after a crash (3a's target 0) observed \_\_.

| Behaviour | Verdict | Notes |
|---|---|---|
| The chart leaves the screen before the picker; no passphrase field; a held key is forgotten | | |
| Staff ID prefilled from the pick; passphrase empty; *Don't know* and the re-lock leave Staff ID empty | | |
| *Return to …* offered and focused, never auto-opened; what it shows after the name: \_\_ | | |
| Enter on an empty search names nobody; *Back* keeps the name | | |
| Nurse A's part holds every character after a mid-typing switch; Dr B's text never lands in it | | |
| A, B, A gives three parts; part 1 unchanged; one revision row per real change | | |
| Signed: part 1 `drafted` + `attested`, own part `authored`, later parts `addendum-to` the one before | | |
| Re-lock: chart gone, lock focused, bar "Nobody has said…", Staff ID empty | | |
| Typing in any field never re-locks; an untouched window with the poll running does | | |
| A Sign in flight is waited for by the re-lock; what the clinician is told: \_\_ | | |
| Moved: one new word kept as a new draft; nothing new closes the editor; an edited saved text keeps all | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| Hot key, picker and offer complete by keyboard alone; focus never left on a hidden element | | |
| The bar read once per change, never per poll | | |
| A colleague's part read "unverified Nurse A"; an unknown writer "writer not known" | | |
| A signed note read "unverified Nurse A, {time and date}", its trail's byline "written by unverified Nurse A · signed by Dr B" (#973) | | |
| No dialog | | |

## A draft left untouched goes in unsigned (GUI sign-in slice 3b-2a, runbook §20)

Quarantine set: \_\_ minutes · `--idle-lock-minutes`: \_\_ · the terminal service running (ADR-0109): \_\_

| What | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|
| The tick: `due` → the note in `clinical_note`, window on another chart | | | | ≤ 60 s | |
| A chart open that commits first (retired by ADR-0109: the window commits nothing) | | | | — | |
| The same chart open with no draft (the baseline) | | | | — | |

Steps: walking away paper *N* = 0 → forced *M* = 0 → observed \_\_ · reading a note that went in unsigned 0 → 0 →
observed \_\_.

| Behaviour | Verdict | Notes |
|---|---|---|
| Before due: "goes into the record unsigned at HH:MM if nobody types in it", matching `due` | | |
| Two writers: two node-signed notes, `drafted` + `recorded`, the second `addendum-to` the first; `by_timer` | | |
| One note, "?Nurse A, …" and "?Dr B, …" over their texts, "includes an unsigned part" under the first line; the trail "written by ?Nurse A · went in unsigned"; never "signed by" | | |
| Service stopped: the chart reads and the draft says overdue (ADR-0109) | | |
| Typing into a committed draft: the committed sentence, a new draft; after editing the saved text, all kept | | |
| Sign on a committed draft: "had already gone into the record unsigned — nothing was signed" | | |
| Stuck: kept, nothing in, the stuck sentence; before due the no-time stuck sentence; stderr once | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| A went-in-unsigned note read "written by unverified Nurse A · went in unsigned" | | |
| Due, overdue and stuck words read with the draft | | |
| The committed sentence read once | | |
| No dialog | | |

## Throw away your own draft (GUI sign-in slice 3b-2b, runbook §21)

| Gesture | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|
| Discard a draft: Staff ID keystroke → "Discarded. …" | | | | ≤ 3 s | |
| `ui_gesture_timing` `note-discard` (the write half) | | | | — | |

Steps: discarding your own draft paper *N* = 1 → forced *M* = 1 → observed \_\_ · a colleague's draft: refused, no
gesture · seeing a discard 0 → 0 → observed \_\_.

| Behaviour | Verdict | Notes |
|---|---|---|
| Own draft: no dialog; the draft gone; one event signed by the discarder, `authored` + `recorded`; `spent_at` = `t_effective` | | |
| Empty editor: "The draft was empty, so nothing was kept."; no event, no spend, no marker | | |
| No key held: "Not discarded: Enter your staff ID and passphrase to discard this draft." — never "sign" | | |
| A colleague's draft: the "someone else wrote part of this draft" sentence; draft kept; text saved again | | |
| A stuck draft: the same sentence; kept; its line reads the stuck words, no time | | |
| During the debounce: the audit copy ends with the last characters typed | | |
| A switch during a discard: the picker says the discard's outcome, never "signed" | | |
| WebKit (the real window) against the headless walk: any difference noted | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| *Discard draft* by keyboard; both buttons down while it runs | | |
| The marker read as a collapsed disclosure; opened by Space/Enter; parts read as typed | | |
| The outcome read once; a refusal's sentence in full | | |
| No dialog | | |

## Add to a note, and read a note with its parts (GUI sign-in slice 3c-1, runbook §22)

| Gesture | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|
| Add and sign: Staff ID keystroke → the addendum inside the note | | | | ≤ 3 s | |
| `ui_gesture_timing` `note-sign` (the write half) | | | | — | |
| Open a compound's parts: the press → every part on screen | | | | ≤ 1 s | |

Steps: adding to a note paper *N* = 3 → forced *M* = 3 → observed \_\_ · who wrote which part, and when, 0 → 0 →
observed \_\_ ·
a linked chart's note 3 → 3 → observed \_\_ (#993).

| Behaviour | Verdict | Notes |
|---|---|---|
| Add opens the editor with "Adding to the note of …"; with nobody named, the picker asks first | | |
| The addendum signs inside the note: "Nurse A, {time and date}" ABOVE her text, no "signed by" or "every part signed" on the face, a closed "2 parts" holding them; `refs` names the note | | |
| The addendum's own line, "Dr B, {its time and date}", sits before its text; the note keeps its place | | |
| Sign pressed inside the debounce: still an addendum, never a new note | | |
| A restart mid-addendum: the draft reopens with its line and signs inside the note | | |
| Two addenda signed at once on two terminals: both inside the one note, in order begun | | |
| A timer-committed addendum: "includes an unsigned part" under the first line with no press; its own line "?…, {its time and date}", "went in unsigned" in the trail | | |
| The orphan: first line "Adds to a note not shown here · …"; the draft begun before the `DELETE` reads "Adding to a note not shown here"; one note again after the reproject | | |
| WebKit (the real window) against the headless walk: any difference noted (a stale button: #994) | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| *Add to this note* by keyboard, read as "Add to this note: {time}"; none on a linked chart's note | | |
| "{n} parts" read as collapsed; opened by Space/Enter; each part's heading and text read | | |
| The "Adding to …" line read; the first line and any trouble under it read before the text | | |
| Each part's own line read before its text, with that part's writer, time and date; a claimed name heard "unverified …" | | |
| No dialog | | |

## Sign off a note, and sign your own earlier part later (GUI sign-in slice 3c-2, runbook §23)

| Gesture | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|
| Sign off: Staff ID keystroke → "Signed off — …" and the byline re-read | | | | ≤ 3 s | |
| `ui_gesture_timing` `note-sign-off` (the write half) | | | | — | |
| Finish your own unsigned note: Staff ID keystroke → the earlier part reads "signed later by …" | | | | ≤ 3 s | |

Steps: countersigning paper *N* = 2 → forced *M* = 2 → observed \_\_ · finishing one's own unsigned note 3 → 3 →
observed \_\_ · seeing a student's part not yet countersigned 0 → 0 → observed \_\_.

| Behaviour | Verdict | Notes |
|---|---|---|
| A student's part reads "(student) — not co-signed (no supervisor recorded)" and offers *Sign off this note*; a note one doctor signed alone offers none | | |
| A doctor's sign-off: "· co-signed by Dr B", the mark cleared, the button gone; one `sign-off`/`co-signed` vouch row on the part's chart | | |
| Another student's co-sign leaves "— not co-signed"; a student on their own note is told "already signed every part" | | |
| A colleague's addendum lands after the note was shown: "This note changed since it was shown …"; nothing written | | |
| Nothing opens, and no other press starts, while a sign-off is in flight | | |
| The covers line names the writer's own unsigned part; Sign says it "now reads as signed"; the face drops "includes an unsigned part", the trail's state reads "every part signed" | | |
| A restart mid-addendum: the draft reopens with its covers line | | |
| Who's here A, strip B: "1 listed part(s) were not covered …"; A's part stays unsigned | | |
| "signed off by Dr B" on a note with a timer part | | |
| "(signer unconfirmed)" on an unconfirmed key's part, and under the first line after its sign-off of a two-part note; gone after *Confirm* | | |
| WebKit (the real window) against the headless walk: any difference noted (#994, #1001) | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| *Sign off this note* by keyboard, read as "Sign off this note: {time}" | | |
| "(student) — not co-signed" and "(signer unconfirmed)" read under the first line; each vouch read in the trail | | |
| The covers line read after "Adding to …" and before the text box | | |
| The outcome lines read when they appear | | |
| No dialog | | |

## A repudiated signature counts as unsigned (GUI sign-in slice 3c-3b, runbook §24)

| Gesture | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|
| Re-sign one's own repudiated part: Staff ID keystroke → "Signed off — …" and the byline re-read | | | | ≤ 3 s | |
| `ui_gesture_timing` `note-sign-off` (the write half) | | | | — | |

Steps: seeing that a signature no longer counts paper *N* = 1 → forced *M* = 0 → observed \_\_ · re-signing 2 → 2 →
observed \_\_.

| Behaviour | Verdict | Notes |
|---|---|---|
| After *Repudiate key* and a re-key, under each note's first line with nothing opened, each of her parts "(key had been repudiated) — counts as unsigned", led on a longer note by "includes an unsigned part; "; *Sign off this note* offered | | |
| A colleague's sign-off: "· signed off by Dr B", `attested` (never `co-signed`), the part still "counts as unsigned", no "signed off by" state | | |
| The colleague's second press: "already signed every part" (#1008, known) | | |
| The real person is offered the press, not "already signed"; "· re-signed by Nurse A"; the mark and "includes an unsigned part" gone | | |
| Her own two-part note, nobody else's vouch on it: one press, each part "· re-signed by Nurse A", the state "signed off by Nurse A" | | |
| A note she and Dr B wrote: her press also vouches Dr B's part, "· co-signed by Nurse A", the state "signed off by Nurse A" (#1011, known) | | |
| A repudiated student part: "(student) (key had been repudiated) — counts as unsigned", no "— not co-signed"; after re-sign "— not co-signed (no supervisor recorded) · re-signed by Sam (student)"; a doctor's sign-off then "· co-signed by Dr B", the mark cleared | | |
| A doctor's sign-off BEFORE the student's re-sign: "— not co-signed (no supervisor recorded)" stays; the button stays offered, his press answers "already signed every part", another clinician's clears it (#1010, ADR-0094 (b), known) | | |
| WebKit (the real window): wrapping of the longer bylines | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| Each part's "(key had been repudiated) — counts as unsigned" read under the first line (after "includes an unsigned part" on a longer note); "· re-signed by …" in the trail | | |
| "includes an unsigned part" read before the text | | |
| *Sign off this note* by keyboard, read as "Sign off this note: {time}" | | |
| No dialog | | |

## Supervision and the mandatory co-sign (GUI sign-in slice 3c-3a, runbook §25)

| Gesture | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|
| A supervision act: Staff ID keystroke → the act's sentence and the list re-read | | | | ≤ 3 s | |
| Co-sign as reviewed: Staff ID keystroke → "Your review signature was recorded — …" and the byline re-read | | | | ≤ 3 s | |
| `ui_gesture_timing` `note-sign-off` (the review's write half; shares the sign-off kind) | | | | — | |

Steps: record "B supervises C" paper *N* = 1 → forced *M* = 1 → observed \_\_ · set or lift co-signing 1 → 1 →
observed \_\_ · co-sign a reviewed note 2 → 2 → observed \_\_ · see that a part still needs its supervisor 1 → 0 →
observed \_\_.

| Behaviour | Verdict | Notes |
|---|---|---|
| The gap row: "needs co-signing (student) · no supervisor recorded" for Sam; "needs co-signing · no supervisor recorded" for Dr P before a link | | |
| Require, link, grant: each act's sentence, the row re-read; every press clears the strip | | |
| The supervisee holding the right cannot unlink her own supervisor: refused, nothing recorded | | |
| A member without the right cannot link: refused, nothing recorded | | |
| `cairn-node supervision-list` agrees with the panel | | |
| Dr P's part "— not co-signed"; Dr C's co-sign leaves it and the button stays; Dr B's (her supervisor) clears it | | |
| Dr P's own press: "already signed every part" | | |
| After *Lift co-signing*: the earlier part still "— not co-signed"; a later part has no mark | | |
| Sam's new part "— not co-signed (no supervisor recorded)"; any clinician's co-sign clears it | | |
| *Co-sign as reviewed* offered only with her supervisor named in who's here; "· co-signed by Dr B" on Dr P's part only, never Nurse A's | | |
| Key and claim differ: "There is nothing here for you to co-sign as reviewed." Nothing written | | |
| A switch mid-review: "Your review co-signature went through — open the chart …" | | |
| *Step away*: "You supervise nobody here."; the assigner's panel agrees once reopened | | |
| WebKit (the real window): any difference from the runbook's words; *My supervisees* after a who's-here switch | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| Both panels by keyboard; every button read with its whose-row name; the link field named | | |
| Each act's sentence read when it appears | | |
| *Co-sign as reviewed* by keyboard, read as "Co-sign as reviewed: {time}" | | |
| "— not co-signed (no supervisor recorded)" read under the first line, before the text | | |
| No dialog | | |

## The person menu: "Waiting for you" (GUI sign-in slice 3c-3c, runbook §26)

Fixture: supervisees of `dr-b` \_\_ · `clinical_note` rows \_\_ · rows in `dr-b`'s menu \_\_ (smaller than 20
supervisees and a week of notes? say so: the figure is for this size only). A fixture this size cannot show a cliff that grows
with history (#1021).

| Gesture | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|
| The menu read: a pick of `dr-b` → "Waiting for you: N" on the bar | | | | ≤ 1 s | |
| The picker's counts: its list on screen → the last " · N waiting" | | | | ≤ 1 s | |
| A pick while the counts load: the press on `dr-b` → her name on the bar | | | | ≤ 1 s | |
| Co-sign from the menu: Staff ID keystroke on the opened note → "Signed off — …" and the byline re-read | | | | ≤ 3 s | |
| `ui_gesture_timing` `note-sign-off` (the co-sign's write half) | | | | — | |

Steps: find what waits for my signature paper *N* = one walk per folder → forced *M* = 2 → observed \_\_ ·
countersign one note from the menu 2 → 3 (ruled not an `M > N` defect) → observed \_\_ · audit a supervisee's
recent work unbounded → 2 → observed \_\_.

| Behaviour | Verdict | Notes |
|---|---|---|
| Nobody named: no "Waiting for you"; Dr C named: "Waiting for you: 0", "Nothing here." twice, the review summary closed and uncounted | | |
| Dr P's part in Dr B's "Needs your co-signature": "By Dr P — needs your co-signature (you or Dr C)"; "(you or Dr B)" for Dr C | | |
| Nurse A's note in Dr B's review group, "By Nurse A — not yet reviewed", and NOT counted; absent for Dr C | | |
| Dr B's draft: "Draft note", "goes into the record unsigned at {time} …", first in "Your signature", counted | | |
| After the quarantine commit: "Went in unsigned — sign it", re-read within 60 s while the menu is closed | | |
| After *Lift co-signing*: Dr P's earlier part still listed and counted; Dr C's sign-off takes it off Dr B's list | | |
| The picker: list first, then " · N waiting"; Dr B's N equals her bar's; no suffix at 0 | | |
| *Open note* from the front door: the chart opens on the note, focused; the menu closed | | |
| *Open note* from an open chart with a draft being typed: the typing saved, then the chart opens on the note | | |
| *Open note* on a review row, then *Co-sign as reviewed*: the row leaves the review group; the count unchanged | | |
| A vanished row: "That note no longer waits in your list — the list was read again." on the bar, focused; no chart opens | | |
| A who's-here switch: the menu re-read for the new person at once; no row of the previous person's stays | | |
| WebKit (the real window): any difference from the runbook's words; the 60 s re-read never takes focus from an open menu | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| "Waiting for you: N" by keyboard, read "Waiting for you: N — open the list" | | |
| Each row's button: visible "Open note", read "Open note: {patient}, {when}" | | |
| The review summary by keyboard, read with its heading only | | |
| After *Open note*, the focus on the note (or draft) it named | | |
| The refusal sentence read and focused | | |
| The counts failing: no suffix, "Waiting counts could not be read." read in the picker | | |
| No dialog; no passphrase but the co-sign's strip | | |

## The allergy list: the strip and its form (allergy slice 1, runbook §27)

| Gesture | Key | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|---|
| A free-text entry: first keystroke in *Substance* → "Recorded." and the strip redrawn | held | | | | ≤ 10 s | |
| The same, credential typed (first keystroke in *Staff ID*) | shared | | | | — (record) | |
| "None known": the strip's *NKDA* press → "NKDA (asked …)" | held | | | | ≤ 3 s | |
| The same, credential typed | shared | | | | — (record) | |
| `ui_gesture_timing` `allergy-record` / `allergy-none` (the write halves) | | | | | — | |

Steps: read the allergies paper *N* = 0 → forced *M* = 0 → observed \_\_ · record an entry 1 → 1 → observed \_\_ ·
"none known" 1 → 1 → observed \_\_. Passphrase retypes after a refusal on a shared terminal: \_\_.

| Behaviour | Verdict | Notes |
|---|---|---|
| Not yet asked: "Allergies not yet asked", never blank, the two buttons beside it | | |
| NKDA: "NKDA (asked {today}) · other allergies: not yet asked", the buttons gone | | |
| NKDA + latex: "NKDA (asked {today}) · Other: latex → urticaria", prominent | | |
| No known allergies: "No known allergies (asked {today})" | | |
| An allergy overrides "no known allergies"; the adverse effect counted ("+1 adverse effect"), named only in the list | | |
| "Previously recorded: no known allergies (asked {today})" in the list | | |
| The console row: every field as typed (the real Tauri IPC) | | |
| No kind pressed on load or after a sign; "Choose Allergy or Adverse effect." under its row | | |
| The onset refusals ("is not a date this window can read", "is after today") under *When* | | |
| A chart left mid-act: the next chart's strip its own, nothing of the left chart's outcome on it | | |
| A doubted link's line shown and marked (optional) | | |
| WebKit (the real window): any difference from the runbook's words | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| The strip read with the header; its new text announced without taking focus | | |
| *Show all* by Tab; Space or Enter opens the Allergies tab | | |
| Each toggle row read with its label, each button with its pressed state; pressed visible without colour | | |
| Each text field read by its label | | |
| A field refusal read when it appears and with its field | | |
| An allergy distinguishable from an adverse effect without colour | | |
| No dialog; no passphrase but the signer strip | | |

## Allergy overlays: correct, de-label, entered in error (allergy slice 2, runbook §28)

| Gesture | Key | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|---|
| Correct: the press on *Correct* → "Recorded." and the redraw | held | | | | ≤ 15 s | |
| The same, credential typed (first keystroke in *Staff ID*) | shared | | | | — (record) | |
| De-label: the press on *De-label* → "Recorded." and the line under the historical heading | held | | | | ≤ 15 s | |
| The same, credential typed | shared | | | | — (record) | |
| Entered in error: the press → "Recorded." and the line under "Entered in error:" | held | | | | ≤ 5 s | |
| The same, credential typed | shared | | | | — (record) | |
| `ui_gesture_timing` `allergy-correct` / `allergy-challenge` / `allergy-retract` (the write halves) | | | | | — | |

Steps: correct paper *N* = 1 → forced *M* = 1 → observed \_\_ · de-label 1 → 1 → observed \_\_ · entered in error 1 → 1 →
observed \_\_ · strike a de-labelled line 1 → 1 → observed \_\_ (1 expected: *Entered in error* on the historical line).
Passphrase retypes after a refusal on a shared terminal: \_\_.

| Behaviour | Verdict | Notes |
|---|---|---|
| Correct: the form filled from the line, "Correcting: …"; the old line under "Earlier:" after Sign | | |
| De-label: *Tolerated* starts empty; "Historically reported: … Challenged: tolerated amoxicillin Mar 2022 (de-labelled {today} by {name})"; strip "+1 historical" | | |
| Withdraw de-label: the allergy back on the strip; "Entered in error: de-label — …" | | |
| Entered in error on a live line: the row's "This strikes the line and its earlier versions. …" (only with an "Earlier:" line); off the strip; "Entered in error: … (withdrawn …) — wrong patient" with its "Earlier:" line | | |
| A de-labelled line struck in one act: "Entered in error: … — de-labelled …: tolerated …"; never back on the strip | | |
| A doubted link's line: marked, no button on it; its own chart's line carries all three | | |
| Entered in error on a "none known" line | | |
| No button on an "Entered in error" line | | |
| Differing accounts: " — differing accounts" on both lines on the strip, no click; none on a "not known" line | | |
| A nurse strikes a doctor's line | | |
| Each history list under its own heading | | |
| A linked chart's line: the correction, de-label and withdrawal filed under its chart (console) | | |
| "Name what was tolerated." and a future *When* said in the row, what was typed kept | | |
| *Cancel* / Escape close a row signing nothing; not while a *Sign* is in flight | | |
| Two terminals: a stale line refused ("… no longer on this chart …"), nothing signed | | |
| Two terminals: the suspended correction (words kept, *Sign* down, the sentence; *Cancel correction*) | | |
| The real Tauri IPC: "Recorded." after each act; console rows as typed | | |
| A repudiated key's withdrawal "Not counted", the anaphylaxis back (optional) | | |
| " (signer unconfirmed)" on an unconfirmed signer's byline (optional) | | |
| WebKit (the real window): any difference from the runbook's words | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| Each line's buttons reached by Tab and named with the line | | |
| An inline row read as a group named for its line; its fields by their labels; focus in its first field | | |
| A refusal in a row read when it appears | | |
| "Correcting: …" and the suspension sentence: read or not | | |
| Each history list read with its heading | | |
| A historical or entered-in-error line distinguishable without colour | | |
| No dialog; no passphrase but the signer strip | | |

## The medication check: drug allergies coded against drugref (allergy slice 3, runbook §29)

drugref copied from: \_\_ (database, its drugref db level, `allergy_check` shape line matched? yes / no)

| Gesture | Key | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|---|
| A coded entry: first keystroke in *Substance* → "Recorded." and the tags redrawn | held | | | | ≤ 15 s | |
| The same, credential typed (first keystroke in *Staff ID*) | shared | | | | — (record) | |
| A free-text entry with the pick present | held | | | | ≤ 10 s | |
| The same, credential typed | shared | | | | — (record) | |
| The pick: third letter → list drawn (screen recording) | — | | | | ≤ 300 ms | |
| `cairn_drug_facts`, 5 allergens × 20 lines, as the window | — | | | | — (pane + ≤ 100 ms) | |
| Pane open, drugref present vs renamed away (by eye / recording) | — | | | | + ≤ 100 ms | |
| `ui_gesture_timing` `allergy-record` (the write half) | | | | | — | |

Steps: record a coded entry paper *N* = 1 → forced *M* = 1 → observed \_\_ · check the list 1 → 0 → observed \_\_ (0
expected: no click). Passphrase retypes after a refusal on a shared terminal: \_\_.

| Behaviour | Verdict | Notes |
|---|---|---|
| `pen` / `penic` / `penicillin` / `penicillins` list the group first, reading "Penicillins (allergy group)" once (#1057) | | |
| Choosing the group fills the name, closes the list and shows "Coded as: Penicillins (allergy group)" under the field | | |
| `amox`, ↓, Enter shows "Coded as: amoxapine (drug)"; one typed letter removes the line; Sign empties it | | |
| Group-coded entry: the Allergies tab's line ends " (drug group not clinically reviewed)"; the strip has no suffix | | |
| `$K1`: amoxicillin and flucloxacillin **Allergy** + "… is a Penicillins (allergy group); …"; cephalexin and metformin no tag; Augmentin **not checked** | | |
| `$K2`: amoxicillin "Allergy recorded: …"; flucloxacillin "… in the same group as amoxicillin (…)"; metformin muted note only | | |
| `$K3`: a typed allergen, then codeine (in no group): every line **not checked**, none marked | | |
| `amox` lists a look-alike (amoxapine) first: easy to mis-pick? | | |
| An edit after a pick, or *Other* then *Drug*: `coding` null on the console | | |
| Correct keeps the coding; Correct with a changed name drops it | | |
| drugref renamed away: the hint; marks by name/code stay; the rest **not checked**; nothing fails | | |
| The real Tauri IPC: options listed; a picked entry's coding on the console | | |
| WebKit (the real window): ↓ / ↑ / Enter / Escape, click, Tab away (no blur close), tags on a narrow window | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| A marked line's row header read with "Allergy"; each mark row read | | |
| An unchecked line's row header read with "not checked" | | |
| An adverse-effect row read, told apart from a mark by its words | | |
| *Substance* announced as a combo box; options / active option announced; Escape closes | | |
| The no-drug-list hint read or visible | | |
| No dialog | | |

## Charting a medication: the one line and the check at charting (charting slice 1a, runbook §30)

drugref copied from: \_\_ (database, its drugref db level) · `SCHEMA_GENERATION` 77 and `provision-window-role` re-run? yes / no

| Gesture | Key | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|---|
| A common drug from the line: the press → "Charted." | held | | | | ≤ 10 s | |
| The same, credential typed (the clock from the press) | shared | | | | — (record) | |
| The same, no drug list | held | | | | — (record) | |
| An override (Start against a listed allergy, reason typed) | held | | | | — (record) | |
| *Already taking* × 10 lines (a home list, #1072) | held | | | | — (record) | |
| `ui_gesture_timing` `medication-chart` (the write half) | | | | | — | |

Steps: chart a line paper *N* = 1 → forced *M* = 1 → observed \_\_ · an override 1 → 0 extra → observed \_\_ extra
field(s) · a home list of 10: paper 1 signature → observed \_\_ Signs (#1072). Times the top option was the wrong
drug: \_\_ of \_\_. Passphrase retypes after a refusal on a shared terminal: \_\_.

| Behaviour | Verdict | Notes |
|---|---|---|
| The two presses show over a chart; the pressed one reads as pressed; the field takes the focus | | |
| `amo` lists nothing; `amox` lists drugs only, by full name; the first option noted | | |
| Enter on a pick shows "Coded as: …"; the read-back reads Drug · Form · Strength · Dose · Route · How often | | |
| The signed line's list cell is "500 mg — 500mg tds"; `medication_charting` reads `started-here` | | |
| `1g IV stat`, `1,5mg`, `500mg 250mg`, `bd tds`, `tab 500mg` read back as §30 says (never a guessed field) | | |
| An edit after a pick drops "Coded as" and reads **not checked** at once; signed uncoded | | |
| Cancel, and Escape with no list open, discard the line; Escape with the list open closes only the list | | |
| `$C1` Start amoxicillin: **Allergy** + words before Sign, no click; the reason field; Sign unavailable until typed | | |
| Spaces only in the reason: Sign stays unavailable; the signed reason and its one `against` uuid on the console | | |
| *Already taking* flucloxacillin: the mark, no reason field; `pre-existing` | | |
| `amox + clav 875/125 bd`: both parts coded; the list reads "amoxicillin + clavulanic acid" with the tag | | |
| `Augmentin` typed, no pick: **not checked**, no reason asked (#1065) | | |
| *Entered in error* on the allergy with a line open: the line reads not checked, then clean, the reason field gone | | |
| No drug list: the hint; a Start line on `$C1` reads **not checked** and asks no reason; it charts uncoded | | |
| The real Tauri IPC: read-back, pick and check all answer; console rows match | | |
| WebKit (the real window): ↓ / ↑ / Enter / Escape, click, the line on a narrow window | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| The two presses reached by Tab, read with their pressed state | | |
| The line announced as a combo box; the active option announced during ↓ / ↑? (not expected, #1070) | | |
| The **Allergy** tag and words announced when they appear? (not live regions, #1070); "Coded as" and the read-back read | | |
| The reason field read with its label; a refusal read when it appears | | |
| A charted row read with its dose cell ("500 mg — 500mg tds"), never "dose not recorded" beside directions | | |
| No dialog | | |

## Charting a medication list: one Sign over the list (batch charting slice 1, runbook §31)

`SCHEMA_GENERATION` 78 and `provision-window-role` re-run? yes / no

| Gesture | Key | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|---|
| A common line in the list: the press → drawn | held | | | | ≤ 10 s | |
| *Sign ticked lines* over 10 lines → `Charted 10 of 10` | held | | | | ≤ 3 s | |
| The same Sign, credential typed | shared | | | | — (record) | |
| A 10-line home list, first press → `Charted 10 of 10` | held | | | | — (record; vs §30's ten Signs) | |
| Resuming after quitting: acts before the list is back | | | | | 0 | |
| `ui_gesture_timing` `medication-chart` (the write half) | | | | | — | |

Steps: a 12-line list paper *N* = 12 + 1 signature → observed \_\_ Signs · resuming 0 → observed \_\_ acts · removing a
line 1 → observed \_\_ presses. Lines of a real home list needing a typed form word for the default tick (#1081):
\_\_ of \_\_.

| Behaviour | Verdict | Notes |
|---|---|---|
| A complete clean line on an asked chart is drawn ticked; `metfo 500mg bd` (no form) is not | | |
| A line mid-word reads `unfinished`, never ticked | | |
| A second amoxicillin line reads "already on the list: …"; neither is default-ticked | | |
| An untick survives closing and opening the chart; a changed word clears it | | |
| Allergies not yet asked: no line is ever drawn ticked; a hand tick signs | | |
| A *Start* line with a mark: the box disabled until a reason | | |
| Three ticked, one not: one passphrase, `Charted 3 of 3`, the unticked one stays | | |
| An allergy recorded after the tick: "1 ticked line(s) changed …", nothing signed; a second Sign signs the rest | | |
| A switch to `dr-b` hides `dr-a`'s lines; `dr-a`'s staff ID typed while `dr-b` is named is refused, no passphrase spent | | |
| Another terminal: "These lines are open on another terminal: …", *Continue here* moves them | | |
| *Remove*: no dialog, the row gone from `medication_draft_line` | | |
| "Waiting for you" reads "2 unsigned medication line(s)"; *Open medication list* opens the pane | | |
| Quit and relaunch: the list back as left | | |
| The real Tauri IPC: every `med_list_*` call answers | | |
| WebKit (the real window): the list, ticks, Remove, Sign | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| Each box read "Tick to sign: {line}" with its state; each Remove "Remove: {line}" | | |
| `unfinished`, "not ticked: …" and "already on the list: …" read with their line | | |
| The outcome announced once | | |
| Enter on a finished line focuses the press that started it | | |
| No dialog | | |

## The same-drug de-label offer (charting slice 1b, runbook §32)

This checkout built and connected to the measurement database (the `db/075` edit replayed)? yes / no

| Gesture | Key | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|---|
| The press of the offer → the allergy line drawn struck | held | | | | ≤ 10 s | |
| The same, credential typed | shared | | | | — (record) | |
| The same de-label from the allergy list directly | held | | | | — (record) | |

Steps: paper *N* = 1 act → observed \_\_ presses and \_\_ Signs. The offer readable before the press, without a
click: yes / no.

| Behaviour | Verdict | Notes |
|---|---|---|
| A line for the drug of a coded allergy offers the de-label (either press); two such allergies, two buttons | | |
| A group allergy, an uncoded allergy, an untyped-pick line and a charted row offer nothing | | |
| The press opens the De-label row pre-filled (drug, "Coded as"; date today on Already taking, empty on Start) and signs nothing | | |
| Sign: the allergy reads "Historically reported", the line's mark and offer go; the coding is stored | | |
| Editing *Tolerated* drops "Coded as"; the de-label lands uncoded | | |
| A de-label from the allergy list with a pick lands coded | | |
| An allergy struck elsewhere first: refused as no longer on the list, no key asked | | |
| The real Tauri IPC: `med_list_read` (`delabel_offers`) and `allergy_challenge` (`toleratedCoding`) answer | | |
| WebKit (the real window): the offer, the press, the pre-filled row | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| The offer button read as its whole sentence; reachable by Tab, Enter presses it | | |
| Focus enters the opened De-label row; the pick list reachable by keyboard | | |
| "Coded as: …" read when it appears or goes | | |
| No dialog | | |

## "From:", the why, and a set-aside version (batch charting slice 2a, runbook §33)

`SCHEMA_GENERATION` 79 and `provision-window-role` re-run? yes / no

| Gesture | Key | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|---|
| "From:" chosen → drawn kept | held | | | | ≤ 3 s | |
| *Set aside* → the line drawn "set aside — not current" | held | | | | ≤ 2 s | |
| *Sign ticked lines* over 10 lines with 2 versions → outcome | held | | | | ≤ 3 s | |
| The same Sign, credential typed | shared | | | | — (record) | |
| Reading a version next morning: presses | | | | | 2 | |

Steps: a version on paper *N* = 1 act → observed \_\_ presses and \_\_ Signs.

| Behaviour | Verdict | Notes |
|---|---|---|
| "From:" survives closing the chart; the next line takes it, the line already typed does not | | |
| A line's own *From:* and *Why* are saved; a *Why* clears a hand tick, not an untick | | |
| *Set aside* appears only beside a coded line of the same drug; two candidates ask "Version of which line?" | | |
| A set-aside line has no tick; undoing it leaves an unticked ordinary line | | |
| Sign records the version with its ticked line (`medication_set_aside` row, one current line) | | |
| A version beside a charted line signs alone, with nothing ticked; the count near Sign says so | | |
| A version whose line was not charted stays and says why | | |
| A version kept while its line WAS charted says "no longer set aside …", unticked | | |
| An unfinished version is kept ("it is not finished") and not counted near Sign | | |
| Two saves before a read keep "From:"'s source; "not set" clears a line's source; a line with none signs its press's default, a version with none signs `unknown` | | |
| "From:" is cleared with your last line on the chart (after Sign), kept while one remains | | |
| A charted line shows "{n} other version(s)", closed; a stopped line still shows them | | |
| The real Tauri IPC: `med_list_from_save` and the four fields on `med_list_save` answer | | |
| WebKit (the real window): "From:", the line's controls, the pick, the collapsed versions | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| "From:", each line's controls and *Set aside* read with their line | | |
| The pick reachable by Tab; each choice names its line | | |
| "set aside — not current" and "Sign also records …" read | | |
| "{n} other version(s)" opens by keyboard | | |
| No dialog | | |

## Settling a set-aside version: the restore and "checked: not current" (batch charting slice 2b, runbook §34)

`SCHEMA_GENERATION` 80 and `provision-window-role` re-run? yes / no

| Gesture | Key | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|---|
| *Use this version instead* → the pre-filled line open in the editor | held | | | | ≤ 2 s | |
| The restore's *Sign ticked lines* → outcome | held | | | | ≤ 3 s | |
| The same Sign, credential typed | shared | | | | — (record) | |
| The check row's *Sign* → the version drawn "checked by …" | held | | | | ≤ 3 s | |
| The same check, credential typed | shared | | | | — (record) | |
| Reading what was settled: presses | | | | | 1 | |

Steps: a restore on paper *N* = 2 acts → observed \_\_ presses and \_\_ Signs; a check on paper *N* = 1 act → observed
\_\_ presses and \_\_ Signs.

| Behaviour | Verdict | Notes |
|---|---|---|
| Each version of the opened chart shows both buttons; the summary says "{u} to check" | | |
| The restore press signs nothing; the line is pre-filled, marked "restores the … version", the companion's press, no source of its own | | |
| The restore line is ticked by default (not a duplicate of the line it replaces) | | |
| Sign stops the old line ("replaced by the … version") and charts the new one in one transaction; one current line | | |
| The new line reads "replaced: …"; the version reads "restored by …" and has no buttons | | |
| A restore line with no source of its own signs `unknown` | | |
| Two restores of one line: duplicates, neither ticked; both ticked → the second refused in words, kept | | |
| A restore replacing a restore is never ticked by default; ticked by hand, one current line | | |
| A stopped line's version: buttons kept, not "to check", its restore stops nothing | | |
| A linked chart's version: no buttons; the list on another terminal: the restore button down | | |
| The check row signs nothing until its Sign; signed, "checked by …" and both buttons kept | | |
| A check with no *From:* choice signs `unknown`, the detail kept; a second check is shown too | | |
| *Cancel* signs nothing, focus back on the button; a redraw keeps the typed row | | |
| The real Tauri IPC: `med_list_restore_open` and `med_version_check` answer | | |
| WebKit (the real window): the buttons, the check row, the editor opening on the restore line | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| Each button read with its version; reachable by Tab | | |
| The check row read as a group; its fields read with their version; Escape (not built: record) | | |
| "restores the … version", the settle lines and "replaced: …" read | | |
| A refusal read beside its version | | |
| No dialog | | |

## Verdict

- Observed p95 inside the provisional budget? **yes / no**
- If no: issue filed \_\_\_\_. **Do not adjust the budget to match the measurement.**
- Anything that surprised the operator:

## The warning threshold (batch charting slice 3, runbook §35)

`SCHEMA_GENERATION` 81 and `provision-window-role` re-run? yes / no

| Gesture | Key | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|---|
| A *Start* line with a warned adverse effect: *Sign ticked lines* → outcome | held | | | | ≤ 3 s | |

| Behaviour | Verdict | Notes |
|---|---|---|
| The verb prints the level in force; a bare verb and `--level nothing` are refused | | |
| At the default the adverse effect is muted, no tag, no reason, default-ticked | | |
| Lowered: loud, **Warning** (never "Allergy"), unticked, reason required; signs with it | | |
| The override names the adverse-effect record | | |
| A charted line's note stays muted (Q2) | | |
| A hand tick from before the lowering does not hold at Sign | | |
| VoiceOver reads the tag and the note; keyboard reaches Reason | | |
| A restore returns the threshold to `allergy-hit` (#1102) | | |

## A stat dose, ordered then given (charting slice 2, runbook §36)

`SCHEMA_GENERATION` 82 and `provision-window-role` re-run? yes / no

| Gesture | Key | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|---|
| *Given* → *Sign* at now → the row drawn **given** | held | | | | ≤ 3 s | |
| The same, credential typed | shared | | | | — (record) | |
| *Given* at an earlier time (the edit included) | held | | | | — (record) | |
| *Entered in error* → *Sign* → the line current, "not yet given" | held | | | | ≤ 3 s | |
| The same, credential typed | shared | | | | — (record) | |
| Reading whether it was given: clicks | | | | | 0 | |

Steps: a give on paper *N* = 1 act → observed \_\_ presses and \_\_ Signs; a strike on paper *N* = 1 act → observed
\_\_ presses and \_\_ Signs.

| Behaviour | Verdict | Notes |
|---|---|---|
| `ceftriaxone 1g iv stat` on *Start* signs `stat`; "stat · ordered … · not yet given", current | | |
| `1g iv stat then daily`, `1g iv prn stat`, *Already taking* `1g iv stat`: no stat line | | |
| Given: the row pre-filled with now; a redraw keeps it; *Cancel* signs nothing (focus: record) | | |
| Given's Sign: "Given."; the row reads **given** | | |
| One cessation (`stat dose given`) and one given with `completes`; the line leaves the current list | | |
| A later time: "The time given cannot be later than now", nothing signed | | |
| A partial time refused; still refused after a redraw (R9 words); cleared key by key, given at now | | |
| On a fresh order, an earlier time reads "given …, before it was charted …", in that order, not refused | | |
| Entered in error: its own struck line, the line current again, "waiting to be given again" | | |
| A stale Given and a stale strike refused in words, nothing written | | |
| A linked chart's stat line: no buttons | | |
| The real Tauri IPC: `med_stat_give` and `med_stat_strike` answer | | |
| WebKit (the real window): both rows, the time field | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| *Given* and each *Entered in error* reachable by Tab, read with their line; two strike buttons told apart? | | |
| Both rows read as groups; "Time given" and "Why (optional)" read; the time field keyboard-operable | | |
| The stat line, the struck lines and **given** read | | |
| A refusal read (not a live region, #1112); focus after a Sign; Escape (not built: record) | | |
| No dialog | | |

## Drug names in the pick (charting slice 3, runbook §37)

drugref copied from `drugref_synonyms`; `cairn_drug_names_available()` reads `t`? yes / no

| Gesture | Key | n | median | p95 | Budget | Inside? |
|---|---|---|---|---|---|---|
| `adrenaline 1mg im` by *adren* → Sign → the line signed | held | | | | ≤ 10 s | |
| The same by *epinephrine* (the display name, for comparison) | held | | | | — (record) | |
| An allergy by *ligno* → "Coded as: lidocaine (drug)" | | | | | ≤ by the display name | |
| Reading what was charted: clicks | | | | | 0 | |

Steps: on paper *N* = 1 act → observed \_\_ picks and \_\_ Signs.

| Behaviour | Verdict | Notes |
|---|---|---|
| *adren* lists "Adrenaline → epinephrine" in both picks (rank: record, #1122) | | |
| The list reads "epinephrine (adrenaline)"; the signed term is `adrenaline` (own case kept) | | |
| `adren` left unfinished at the pick signs `Adrenaline` | | |
| *cefalexin* lists both cephalexin rows | | |
| A batch line saved and reopened still signs `Adrenaline` | | |
| An allergy by *ligno*: field "Lignocaine", strip and line "lidocaine (Lignocaine)" | | |
| A group-coded allergy keeps its words, no bracket | | |
| `lidocaine` charted against it, coded and uncoded: tagged **Allergy** both times | | |
| `drugref_allergy` back in place: *adren* no longer finds epinephrine, *amox* still finds amoxicillin | | |

| Accessibility check | Verdict | Notes |
|---|---|---|
| VoiceOver reads an arrow row (and whether it says the arrow) | | |

## The terminal service and the keyless window (#909 slice A, runbook §38)

Supervisor: launchd / systemd · the node key sealed: yes / no

| Figure | n | median | slowest | Budget | Inside? |
|---|---|---|---|---|---|
| Added round trip: `median_s` + 0.2 s | | | | ≤ 0.5 s | |
| Press of *Register* → chart header (stopwatch, context) | | | | — | |
| Register with the service stopped → the sentence | | | | — (≈ 10 s) | |
| A draft's `due` → its note's row, no window open | | | | ≤ 60 s | |

Steps: registration paper *N* = 3 → observed \_\_.

| Behaviour | Verdict | Notes |
|---|---|---|
| A killed service is restarted by the supervisor | | |
| Service stopped: the not-running sentence, no chart, the same on a second press | | |
| Stopped mid-registration: one outcome, and the window says the one `reqs` shows (5 runs) | | |
| A forged "saw no one" by `psql` as the window's login is refused | | |
| The window's login cannot claim | | |
| FAILED, OVERDUE and STUCK each read as above; stuck wins | | |

## The pinned terminal gateway (#909 slice B, runbook §39)

Node: ___ · terminal: ___ · LAN: wired / other · `ping` median: ___ ms

| Figure | n | local median | remote median | remote − local | Budget | Inside? |
|---|---|---|---|---|---|---|
| Open a chart (stopwatch or recording) | 10 + 10 | | | | ≤ 0.2 s | |
| Sign a note (`note-sign` p50) | 10 + 10 | | | | ≤ 0.2 s | |
| A revoke → the idle session's backend gone | | | | | ≤ 2 s | |
| A revoke → the running statement's backend gone | | | | | ≤ 2 s | |

Steps: paper *N* = 0 → observed \_\_.

| Behaviour | Verdict | Notes |
|---|---|---|
| No route: the service exits naming `gateway-setup` | | |
| `gateway-setup` succeeds on a `scram-sha-256` cluster, prints the fingerprint, and Postgres is not restarted or reloaded | | |
| `gateway-setup` refuses a remote route and a non-superuser | | |
| `gateway-setup` on a database with no schema: its exact text | | |
| The ceremony: both fingerprints typed; the wrong one refused and no pin written; files at 0700/0600 | | |
| Admitted: the window opens and reads through the gateway | | |
| The gateway's own connection down: 57P03, an outage, never "not admitted" | | |
| The service stopped: an outage; it comes back by itself | | |
| Another key at the node's address: refused at launch, no override | | |
| Revoked: the reopen names the operator; re-admitting the old key refused | | |
| A revoke cancels a running statement; nothing is signed | | |

## An upgrade disturbs no one (#909 slice C1, runbook §40)

Supervisor: launchd / systemd · remote terminal (Measurements 2 and 8): ___ · rig events (Measurement 7): ___

| Figure | n | median | slowest | Budget | Inside? |
|---|---|---|---|---|---|
| Update now → the restarted window's lock, ready | 5 | | | ≤ 10 s | |
| The service's exit → a remote press reads | | | | ≤ 5 s | |
| The service's exit → an untouched remote lock restarted | 1 | | | ≤ 75 s | |
| A clinical press during the upgrade under a 60 s reader | ≥ 9 | | | never past 15 s | |
| The upgrade's `real` time under the reader (context) | 1 | | | — | |
| An untouched lock screen → restarted (minutes, context) | 1 | | | — (≤ about 2 min) | |
| The node back → the waiting window restarted | 1 | | | ≤ 70 s | |
| The heal's `elapsed_ms`, ~100 k events, and the wait of a write behind it | 1 | | | > 15 s is a finding | |

Steps: paper *N* = 1 → observed \_\_ (idle) / \_\_ (someone working).

| Behaviour | Verdict | Notes |
|---|---|---|
| The service's startup line names status 75 and a supervisor | | |
| The replay names the long reader and retries until it commits | | |
| The service exits 75 on the new stamp and its supervisor restarts it | | |
| The calm line within 60 s; nothing else changes | | |
| Update now: nothing newer → "No newer version is installed…", no restart | | |
| Update now: too new → "…does not fit this node yet.", no restart | | |
| A Sign cut off at 15 s keeps its chart and stops the restart; the draft survives a restart | | |
| An untouched lock screen restarts; someone typing at it is never restarted under | | |
| The idle re-lock restarts into a fitting install | | |
| The node unreachable: "cannot reach the node right now", no restart, nothing closed; restarted and working once it is back | | |
| Below the floor: the alert, the open chart works, another chart and a registration are refused | | |
| Below the floor: a front door waits for the idle re-lock or Update now | | |
| Below the floor: a launch is refused, naming the reason | | |
| A symlink-swap install never updates | | |
| An unsupervised service that exits stays down | | |
| An untouched remote terminal at its lock restarts after an upgrade | | |

## A terminal follows its node (#909 slice C2, runbook §41)

Node: ___ · terminal: Raspberry Pi ___ (Raspberry Pi OS Lite 64-bit, `ID-VERSION_ID` ___) · LAN: wired / other ·
program size: ___ MB

| Figure | n | median | slowest | Budget | Inside? |
|---|---|---|---|---|---|
| The rehearsed ceremony, keygen to fingerprint (minutes, context) | 1 | | | — | |
| Intake of one bundle (`real`) | 3 | | | stated | |
| LAN download of one program to the Pi | ≥ 3 | | | stated | |
| The longest gap between two chunks on the Pi | ≥ 3 | | | ≤ 0.2 s | |
| A press during a download, minus the baseline median | ≥ 10 | | | ≤ ~200 ms | |
| The installer's swap | 1 | | | stated | |
| Intake → the calm line on the Pi | 1 | | | stated (~125 s) | |

| Behaviour | Verdict | Notes |
|---|---|---|
| `keygen` prints the key and the recovery code; refuses to overwrite | | |
| The trust file's SHA-256 on the Pi equals the second channel's | | |
| `install.sh` refuses a first install without the connection and the fingerprint | | |
| A junk trust file: `install.sh` stops naming the trust file, never "Installed." | | |
| `install.sh` recorded the hand-installed release (`installed_release` = 1) | | |
| The modes; `fs.protected_hardlinks`; the kiosk never root | | |
| `install.sh` started the installer once: `status.json` idle, trust version 1 | | |
| The node's refusals: no channel, damaged, genesis already held, not newer, wrong channel | | |
| "This terminal is fetching its update from the node." during a fetch | | |
| No trust file on the terminal: the no-channel sentence; nothing installed | | |
| The swap: `.prev` kept, the release recorded, `incoming/` cleared | | |
| The start check runs as `cairn-window`, never root | | |
| The calm line after an install; Update now restarts into the new program on Linux | | |
| An untouched lock restarts into release 3 by itself | | |
| Not newer: refused for good, never fetched again | | |
| Damaged program, damaged list, too large: refused, fetched again | | |
| A damaged pin, a bad `--run-as`: the terminal's own fault, nothing installed, no loop | | |
| Will not start: refused, fetched three times, then not again | | |
| A fork freezes the node's doors; the terminal runs on | | |

## Move a misfiled note (reattribution slice 5a, runbook §43)

Node generation: ___ · window built from: ___ · engine: WebKit (Tauri) / other ___

| Figure | n | median | slowest | Budget | Inside? |
|---|---|---|---|---|---|
| Press on *Move to the correct patient* → the note seen on the right chart, destination in the recent list | 5 | | | ≤ 10 s | |
| The same, destination found by *Another patient* | ≥ 1 | | | stated | |

| Behaviour | Verdict | Notes |
|---|---|---|
| The row opens with no destination checked; *Move* does nothing until one is; no dialog | | |
| The open record's own chart is never offered | | |
| The empty sitting says to search | | |
| The light's panel on the source chart, *What moved*: words, *Why:*, *Move:* id; nothing names the other patient | | |
| The same on the destination: *A note was moved here from another patient's chart*; no mark or tag on the note; nothing names the source patient | | |
| *Open {name}* and the outcome go with the next read of the notes | | |
| A waiting move: *Not moved yet…* with its reasons; the tag on the note; an item behind the light on both charts | | |
| *Withdraw the move*, in the panel: the note stays, *Move* is offered again, the destination's item is gone | | |
| Countersigned at the CLI: *What moved* on both charts says by whom | | |
| A note someone is still adding to is refused in the floor's words; moves once the draft is discarded | | |
| Keyboard order through the row; each button names its note; VoiceOver reads the outcome once | | |

## Countersign from the tray (reattribution slice 5b-1, runbook §44)

Node generation: ___ · window built from: ___ · engine: WebKit (Tauri) / other ___

| Figure | n | median | slowest | Budget | Inside? |
|---|---|---|---|---|---|
| Click opening the tray → *Countersigned. It now reads on the "To" chart.*, the strip holding the countersigner's ID | 5 | | | ≤ 15 s | |
| The same click → *Declined…* | ≥ 1 | | | stated | |
| *Countersigner: Grant* → its outcome | ≥ 1 | | | stated | |
| Passphrase typed during the countersign figure? | | | | none | |

| Behaviour | Verdict | Notes |
|---|---|---|
| The superuser panel's heading names the countersign right; a superuser's row has no countersigner button | | |
| Grant / Withdraw follow the right; `countersigner-list` agrees | | |
| The tray sits below the possible-duplicate tray, closed, hidden when nothing waits | | |
| A row has no button until opened; both patients' name, born, age, sex at birth and *Open*; *not recorded* where absent | | |
| What moves is the note's text with its time and byline; Countersign and Decline only then | | |
| The outcome stays when the tray hides after the last row | | |
| Decline: the note stays on *A* and can be moved again | | |
| The mover's Countersign is refused in the floor's words; the mover's Decline works | | |
| A move withdrawn elsewhere: *This move no longer waits…*, the tray re-read | | |
| An addition signed after opening: CHANGED before any passphrase; a fresh open draws it, Decline only | | |
| An unsigned addition draft: the floor's open-addition sentence; countersigned once the draft is discarded | | |
| A medication move: the dose sentence; Countersign and Decline (since slice 5c-3, §49) | | |
| A Tier-3 row: *needs particular care* and the floor's reason | | |
| Keyboard order; each act button read with its row; the outcome read once | | |
| Where focus lands after the last row's act (the button goes with the tray) | | |

## What the charts' readers see (reattribution slice 5b-2, runbook §45)

Node generation: ___ · window built from: ___ · engine: WebKit (Tauri) / other ___ · second node (Measurement 3):
none / how it was built ___

| Figure | Budget | Seen? |
|---|---|---|
| Acts to learn what happened to a move | 1 (press the light) | |
| Sentences per mark | 1, plus the reason on its own line | |

| Behaviour | Verdict | Notes |
|---|---|---|
| Countersigned: *countersigned by …* and *Both signatures were recorded here by …* on both charts | | |
| A move needing no second signature: no *countersigned*, no *Both signatures* | | |
| Declined: the item's sentence, *Why:*, Move still offered on the note; nothing on *B* | | |
| Filing again replaces the declined item; the mover's own withdrawal leaves none | | |
| Declined medication line: an item worded by its kind, no *Go to the entry* | | |
| Two nodes: returned on *A* on each node; both nodes' times noted | | |
| Two nodes: taken-back on *B*, *Move:* and an id, no *Why:*, nothing naming *A* | | |
| Two nodes: moved to *B* again, both items go | | |
| Uncounted (hand-written rows): arrived-uncounted on *B*, the tag on the note, no waiting item | | |
| Uncounted: no *Move to the correct patient* on that note on *B* | | |
| Uncounted: left-uncounted on *A* with who settles it, *Why:* and *Move:*, no waiting item | | |
| Uncounted: `reattribution-pending` flags it | | |
| Uncounted: the tray says the move is already in effect here, Decline only; declining returns the note and marks *A* declined | | |
| Uncounted: after Decline the tray says *Declined. The move was withdrawn.* (no "moved nothing") | | |
| #1267's shape | not run (no door makes it) | |
| VoiceOver in the panel: each item one sentence, *Why:* and *Move:* separate | | |
| A reason with a newline or markup is read as plain text | | |
| Opening another chart closes the panel | | |

## The window's frame (window-frame design, runbook §46)

Window built from: ___ · engine: WebKit (Tauri) / other ___ · live / `--mock` · macOS *Keyboard navigation*: off / on

| Figure | n | median | slowest | Budget | Inside? |
|---|---|---|---|---|---|
| A drug named → its dose read aloud, from *Past notes* (1 press) | 5 | | | ≤ 2 s | |
| The same, *Medications* already showing (0 presses) | ≥ 1 | | | ≤ 2 s | |
| Window size at which the note pane stops being usable, `$F2`'s long strip | 1 | | | measured | |
| The line left (Enter) → *Sign* in the dashboard → the outcome read in the bottom line (1 press) | 5 | | | recorded | |

| Behaviour | Verdict | Notes |
|---|---|---|
| No chart: *Open chart for patient…* selected, *Staff* the only other tab, the rail shows *Staff* only | | |
| A chart: dashboard on top, note left, tabs right, bottom line; *Find another patient* in the rail | | |
| The note and its text stay on screen through every run and every tab | | |
| *Past notes* reads as notes: each part "{writer}, {time and date}" then its text; no "signed by", "every part signed" or "Added:" on the face; "{n} parts" at the foot opens on the state and the bylines; an unsigned part's "includes an unsigned part" under the first line (human pass 2026-12-18) | | |
| *Find another patient* from a tab: *Open chart for patient…*; the next chart opens on the tab last chosen | | |
| *Show all* in the dashboard opens *Allergies*; the rail's *Staff* opens *Staff* | | |
| Narrow window: stacked in order, splitters gone, tabs still tabs | | |
| The splitters move on screen by keys (the content policy lets them through) | | |
| No splitter squeezes the name, band, strip and its outcome line, or the alerts heading off screen; the divide stops at 20% and 80% | | |
| A real mouse drags each splitter | | |
| A drag with Escape, and one leaving the window: where each ended, kept after a relaunch | | |
| The layout after quitting and relaunching (if lost: "lasts for the session", issue filed) | | |
| Heads taller than the window: nothing cut, the page scrolls to the bottom line | | |
| Names only, no dose, except a line needing signing: name, dose, `— needs signing`, each warning; not greyed; no Sign of its own | | |
| The tab's sign-off repeated straight after the lines needing signing, in the same words; it scrolls with them | | |
| An unsigned line: whole in the tab's words, greyed, `— unsigned`, `not checked` until checked; *Sign* or *Open in list…* | | |
| `— withheld` after a withheld drug's name (after its dose on a line needing signing) | | |
| `$F1` before its allergy: no entry carries `warning` | | |
| `No current medications.` on an empty chart; `No medication list is shown.` only with no list on screen | | |
| *Sign*, pressed once: that line alone charted, the outcome in the bottom line, the note in view, the tab unchanged; every entry *Open in list…* while in flight (seen? a missed glimpse is not a failure) | | |
| *Sign* within 0.8 s of the summary changing: "The medication summary has just changed…" added to the bottom line, nothing charted; the next press charts (seen? tries: \_\_) | | |
| The entry never says "not ticked"; its row in *Medications* does. A tick made by a refused dashboard *Sign* stays; the tab's next Sign takes the line | | |
| A wrong passphrase twice: the refusal spoken both times (once or twice per press?); the focus after a keyboard press (never on *Sign*) and after a mouse press (where?) | | |
| *Open in list…*: a line being typed and a line in the editor (looked at, not pressed); reason owed, any line set aside, another terminal — each press opens the line and signs nothing; the set-aside line's own press focuses the line | | |
| A press on changed words signs nothing | not run (no hand can make it) | |
| The dashboard's sign-off, pressed by keyboard: the tab's sign-off runs, outcome said, tab unchanged; it hides and the focus goes to the heading | | |
| A warning raised in a hidden tab: listed, spoken once; the heading's count `(N)` goes up | | |
| *Read this chart again*: nothing spoken again | | |
| The alert's line and `warning` open *Medications* at the row | | |
| Resolved: the line goes; nothing of it readable in *Alerts and warnings*; no count with none listed | | |
| The duplicate banner's line: `(N)` or `(N+)`, never spoken | | |
| The duplicate check's line: its words, never spoken, opens *Identity* at *Duplicate check*; no banner on *Medications* without a possible duplicate | | |
| F6 / Shift+F6: the regions in order; nothing under the picker or the lock | | |
| The tabs read with position and state; arrows, Home, End | | |
| The splitters read with name and value; what VoiceOver speaks with heads taller than the window | | |
| Plain Tab: what it reaches, setting off and on | | |
| Which keys reach the rail, the tabs, each splitter, *Show all*, each alert line, `warning`, *Sign*, *Open in list…* and the sign-off (F6, arrows, Option+Tab); any reached by none | | |
| *Sign* read as *Sign: {words}*, *Open in list…* as *Open in list: {words}*, `warning` as *Warning on {drug}* | | |
| No dialog | | |

## The status light (reattribution slice 5c-1, runbook §47)

Node generation: ___ · window built from: ___ · engine: WebKit (Tauri) / other ___ · macOS *Keyboard navigation*: off / on

| Figure | n | median | slowest | Budget | Inside? |
|---|---|---|---|---|---|
| The press that opens the chart → what is outstanding named aloud (right answers only; wrong ones: ___) | 6 | | | ≤ 5 s | |
| The same on a chart with nothing outstanding → *nothing* said | 2 | | | ≤ 5 s | |
| The press on the light → *The move was withdrawn. …*, passphrase typed | ≥ 1 | | | stated | |
| The alert on *B* → the allergen named (front door's tray) | ≥ 1 | | | stated | |

| Behaviour | Verdict | Notes |
|---|---|---|
| The waiting allergy noticed without being asked: in the alerts / in the panel | | |
| What the green circle was taken to mean | | |
| Greyscale, light and dark: red, amber, green told apart without opening the panel | | |
| *?* when the read fails: the tags go, the alert says so; back after a re-read | | |
| The panel covers neither the patient's name nor the band | | |
| *Go to the entry*: the right tab, the focus on the row, the panel closed | | |
| On the chart something waits to enter: only its kind; no allergen, no *Why:*, no patient | | |
| A press elsewhere leaves the panel open; the light, Escape and another chart close it | | |
| The passphrase typed with the panel open is still there at *Withdraw the move*, and gone after it | | |
| After a withdraw: the count, the tag and *Move* follow | | |
| Somebody who may not withdraw is refused in the floor's words | | |
| *Withdraw the move* is down while a note is in the editor | | |
| Uncounted arrival: the button for the mover only, once named; everybody else reads who can withdraw it and where | | |
| Uncounted arrival: refused while an addition is being written, and once one is signed; the sentence readable at 1000 × 720 | | |
| Uncounted medication line: refused while an unsigned line refers to it | | |
| One tag per row, met before the entry; the strip without a tag misled: nobody / ___ | | |
| The alert at 1000 × 720: how much could be read without scrolling; enough? | | |
| VoiceOver: the light's name and expanded or collapsed; no shape read | | |
| VoiceOver: each item, its *Why:*, *Move:* and buttons; Escape returns to the light | | |
| The withdraw's outcome heard once / twice | | |
| The tag read before the entry; pressing it lands on the item | | |
| The allergy alert spoken once, not again on a re-read | | |
| Plain Tab: the light, the panel's buttons, a tag; setting off and on | | |
| No dialog | | |

## The move sheet (reattribution slice 5c-2, runbook §48)

Node generation: ___ · window built from: ___ · engine: WebKit (Tauri) / other ___ · macOS *Keyboard navigation*: off / on

| Figure | n | median | slowest | Budget | Inside? |
|---|---|---|---|---|---|
| The press on *Wrong chart?* → *Moved 3 entries.*, destination in the list, passphrase typed | 5 | | | ≤ 15 s | |
| The same, destination found by *Another patient* | ≥ 1 | | | stated | |
| A note's own *Move to the correct patient* → the note seen on the right chart | 5 | | | ≤ 10 s | |

| Behaviour | Verdict | Notes |
|---|---|---|
| *Wrong chart?* seen without looking for it | | |
| Nothing preselected; *Sign and move* down and saying what it waits for; no dialog | | |
| The patient's own medicine, stopped by the mover: not ticked, listed under *Stays* with why | | |
| Understood without being told that the stop must be put right by hand | | |
| A correct earlier note: not ticked, nor after the later one has moved, nor after a visit that only stopped something | | |
| An entry unticked, then added to: still unticked | | |
| An unsigned note named under *Stays*; signed with the sheet open, it is named beside the press, unticked | | |
| The same with an unsigned medication line, signed in *Medications* with the sheet open | | |
| A correct note here, then an allergy at a second terminal: nothing ticked; clear what to tick? | | |
| *Wrong chart?* pressed over an act still settling: its report kept, the sentence added, then gone | | |
| A dose given: asked about, no answer chosen; *this patient* unticks the line and says why | | |
| The dose named by its time GIVEN, as its row shows; one line under *Also holds*, none for a stop | | |
| One moves, one waits: the outcome says which and why; the tag on the medication row | | |
| The waiting medicine countersigned at the front door (§49): time taken; should the outcome have said where? | | |
| The check after the move, both ways; readable at 1000 × 720 with *Open {name}* | | |
| An entry changed meanwhile: named, refused before the passphrase; the other choices kept | | |
| A wrong passphrase: nothing moved, the sheet kept | | |
| After a sleep: listed, none ticked, and why | | |
| Keyboard order; each tick read with its entry; Escape returns to the opener | | |
| What the press waits for heard when it changes; each dose question read with its medicine | | |
| The outcome heard once / twice | | |

## Countersign a set (reattribution slice 5c-3, runbook §49)

Node generation: ___ · window built from: ___ · engine: WebKit (Tauri) / other ___ · macOS *Keyboard navigation*: off / on

| Figure | n | median | slowest | Budget | Inside? |
|---|---|---|---|---|---|
| The click that opens the tray → *Countersigned 3 entries. …*, one a medication line, reading and passphrase included | 5 | | | ≤ 30 s | |
| *Show it at the front door* → the group open with the focus on it | 5 | | | ≤ 5 s | |

| Behaviour | Verdict | Notes |
|---|---|---|
| The tray counts moves; the three stand on one line; both patients named once | | |
| Each entry ticked and read without opening anything more | | |
| The medicine: each event named, the dose by its time GIVEN, no stop, the mover's dose statement | | |
| The person timed names all three entries afterwards | | |
| Unticking: the number on both buttons; both down at none; what was not ticked still waits | | |
| An untick kept when the group is opened again; forgotten when the tray closes: expected? | | |
| *Decline 3* with one signature; all three back and movable | | |
| A group of one: no tick box, no number | | |
| Another mover's move on a line of its own | | |
| Particular care: the mark on the line, the reason in the opened group | | |
| An entry that changed: no tick box, why, a *Decline* of its own that takes nothing else | | |
| Two moves of one entry: neither can be ticked, and each says so | | |
| A wrong passphrase: nothing signed, the ticks kept | | |
| Changed while open: refused before the passphrase, the entry named | | |
| Withdrawn elsewhere: *One of these moves no longer waits…* | | |
| Gone before the group was opened: said, and the group opens again once with the rest | | |
| During a press every button and tick box is down, in every group | | |
| The floor's refusal names the entry; the other two go through without it | | |
| The mover as signer: clear that the signer is the trouble, not the entry? | | |
| A move filed after the group was opened: not signed for | | |
| In effect uncounted: its own sentence, no tick box, no words of the entry | | |
| In effect, an unsigned addition, then a signed one: both declines refused, each with its reason | | |
| *To:* with the patient's name and *Open* under the outcome: clear whose chart? | | |
| The check after the countersignature, both ways; readable at 1000 × 720 | | |
| After that chart was opened and left: the warning and the name stay, *Open* is gone; missed? | | |
| *Show it at the front door* from *A* and from *B*; a move that no longer waits says so | | |
| Keyboard order; each tick read with its entry, each button with its group | | |
| Where the focus is after a countersignature, and after a refusal | | |
| The outcome heard once / twice | | |
