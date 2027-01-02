# HANDOVER — Cairn

## ⇒ NEXT

> [!IMPORTANT]
> **⇒ Reattribution slice 5c-2, the move sheet (#1302), is MERGED (2027-01-02, PR
> [#1494](https://github.com/cairn-ehr/cairn-ehr/pull/1494))**
> ([ADR-0127](spec/decisions/0127-one-sheet-moves-what-was-entered-on-the-wrong-chart.md), spec v0.129, `db/099`,
> generation and window floor 99). *Wrong chart?*, beside the patient's name, lists what the person here entered on this
> chart, ticks one visit's worth, and moves notes, allergies and medications with one signature, all or none; it then
> checks the medicines and allergies on the chart they arrived on.
> - **Next, in order:** **build 5c-3** on draft PR [#1502](https://github.com/cairn-ehr/cairn-ehr/pull/1502). The
>   maintainer approved its design on 2027-01-02 (section *Design — 5c-3* of the slice-5 design). The plan is
>   `docs/superpowers/plans/2027-01-02-reattribution-slice-5c3-set-countersign.md`: eight tasks, none started
>   (ADR-0128, spec v0.130, RUNBOOK §49; no database function changes). Its *Calls made while planning* lists seven
>   more calls for the maintainer. Then **design 5c-4** (unsigned work moves too), which needs approval too; then
>   slice 6 (the wrong-mark repair, with #1282).
> - **5c-3 in short:** the tray groups waiting moves by mover, charts and basis; one signature countersigns or
>   declines the ticked entries, all or none; a medication line is shown as the move sheet shows it, with every event
>   named and not shown in full (the maintainer's choice, 2027-01-02; **#1501**: the window shows a line's earlier
>   doses nowhere); a decline of a move already in effect makes the light's Withdraw checks (#1490's window half).
> - **A branch with no PR: `origin/claude/gifted-franklin-an824c`** (2026-12-18, two commits: a user guide under
>   `docs/users/` and a refresh of the developer manual and README, 3 086 lines). It predates slices 5c-1 and 5c-2, so
>   its page on moving a misfiled entry is out of date. The maintainer decides whether it becomes a PR.
> - **The maintainer should read "Calls made" in ADR-0126 and ADR-0127.** Above all: the order of the alerts; that the
>   sheet never ticks an earlier visit, and so ticks nothing after a visit that only changed or signed something, nor
>   when they last worked on the chart at another terminal; that a dose is named by the time it was given; that a note
>   open in the editor no longer holds a move up.
> - **A human owes RUNBOOK §47** (≤ 5 s to say what is outstanding) **and §48** (≤ 15 s from *Wrong chart?* to three
>   entries moved), with VoiceOver, a typed passphrase and plain Tab.
> - **#1490 is open and matters:** withdrawing a move can leave a dose given since on the other chart, so the order
>   reads as still to be given. The window's *Withdraw* refuses what it can see. **The tray's *Decline* makes none of
>   those checks, and the panel now sends people there**; nor does the command line. The fix belongs in the database
>   door, which still cannot see what another node has not sent yet.
> - **#1495 to #1500 hold what the final review of #1494 left.** #1495: unsigned work on a LINKED chart is neither
>   named nor counted by the sheet. #1496: the check after a move is silent about a medicine that was already marked.
>   #1497: a set holds the node's clock row across every re-fold (not measured). #1498: an entry on a chart not
>   registered here may be offered. #1499: a timer's re-read clears the move's outcome. #1500: test gaps and types.
> - **#1491** holds what slice 5c-1's reviews left: *Withdraw* can look live and do nothing, an older waiting allergy
>   is announced again once the newest is settled, and several older test files are over the size cap.

> [!IMPORTANT]
> **⇒ THE WINDOW'S FRAME IS MERGED (PR #1399, 2026-12-22). Three calls and RUNBOOK §46 are still owed.** Design
> [`superpowers/specs/2026-12-16-window-frame-design.md`](superpowers/specs/2026-12-16-window-frame-design.md): a
> dashboard over the note beside a tab pane, two splitters, every warning of a tab listed in the dashboard, and signing
> from the dashboard. **For the maintainer:** (1) the dashboard's per-line *Sign* gives way to *Open in list…* whenever
> any line in the list is set aside, broader than the two cases that need it (`med_list_sign.rs`: a Sign records a
> version set aside beside a charted line whatever is ticked, and one beside a list line with that line); (2) a *Sign*
> pressed within 0.8 s of a change to the summary signs nothing and says so; (3) the chart's warnings scroll with the
> medication names, because in the pinned head three of them made it taller than the workspace at 1000 × 720; the
> tallest head is now the allergies', about 278 px. Filed: **#1401** (`main.js` and `funnel.js` are over the 500-line
> cap, `med_list.js` at 498) and **#1402** (the final review's minor items; its point that the dashboard does not carry
> the moves' warnings is met by slice 5c-1). **Next, each its own step:** the visual restyle (its own design), then new
> tabs as their data arrives.

> [!IMPORTANT]
> **⇒ THE NEXT GOAL (maintainer, 2026-10-31): a GUI milestone** — register a clinician as a user, log in, search /
> select / register a patient, enter demographics, write a progress note, record an allergy, chart a medication,
> sign everything off, log out. Four decisions taken in conversation: (1) **a superuser role assigns new users**, at
> least one created at installation; (2) **a key vault holds the clinicians' signing keys** (login = "choose who you
> are + passphrase") — both built, ADR-0083; (3) **a draft auto-committed after the quarantine is RECORDED, NOT
> ATTESTED** — built, [ADR-0089](spec/decisions/0089-the-quarantine-commit-and-the-asserted-grade.md); (4) **"prescribe"
> in this milestone means CHARTED** (printed and electronic prescriptions come much later) — recorded in
> [ADR-0099](spec/decisions/0099-charting-a-medication.md) decision 1.
>
> **Its parts are ALL MERGED (2026-10-31 → 11-15).** Each ADR (its header links its design), ROADMAP and each
> `durable-rules.md` block carry the detail; this keeps what is still open, per slice. Never drop a number here.
> - **Sign-in / authorship** (builds ADR-0008 §5.11; slices 1 sign-in → 2 re-key (#247, #664 first) → 3 drafts +
>   `Asserted` grade + its display → 4 emergency key → 5 autonomous terminal nodes that sync credentials with
>   specified nodes). **1 → 3c-3c merged 2026-10-31 → 11-08**; RUNBOOK §16–§26 owed by a human. Warnings that outlive
>   them: **ruling R4** — remote apply admits any key in `actor_key_vouches`, so a leaked, rotated-away, UNrepudiated
>   key could inject events via a peer or medium; **a local-state export by this build will not decode on an older
>   build**, and one carrying a supervision row is one-way. Open issues by slice: **1** (PR #897, ADR-0083, `db/061`):
>   see the #909 box below. **2** (PRs #917 + #920, ADR-0085, `db/063`; #926 in ADR-0086; #919 + #924 accepted): #918
>   · #921 (a decision) · #922 · #927 · #929. **3a** (PR #931, ADR-0087, `db/064` + `db/065`; read notes
>   only from `clinical_note`, R8; `note.added` stays, #364):
>   #945 (half built) · #946 · #947 · #948 (ruled penned, ADR-0091) · #949 · #950 · #951 · #952 · #953 · #957 (a
> decision) · #960 · #962; RUNBOOK §18 half run 2026-11-03 (filed #954, #955). **3b-1** (PR #966,
>   ADR-0088, `db/066`; #958, #973 built): #963 (slice 5) · #964 · #965 · #967 · #968 · #971 · #976 · #978. **3b-2a**
>   (PR #981, ADR-0089, `db/067`; #974 ruled not `M > N`, #982 built): #979 (deferred) · #980 · #983. **3b-2b**
>   (PR #984, ADR-0090, `db/068` + `db/069`): #985 · #987 · #988 · #989 · #990 · #991. **3c-1** (PR #992,
>   ADR-0091, `db/070`): #993 (`K = 4 > N = 3`) · #994 · #995 · #996 · #998 · #999 (a decision). **3c-2** (PR #1000,
>   ADR-0092, `db/071`): #1001 · #1002 (the medication pane reads the strip while a note act is in flight; PR #1142
>   closed it for sign-off, Stop, Withhold, Release and the allergy presses — link and unlink remain) · #1003 · #1005.
>   **3c-3b** (PR #1006, ADR-0093): #1007 · #1008 · #1010 · #1011 (needs a gesture design) · #1012; #918's link half
>   stays open. **3c-3a** (PR #1013, ADR-0094, `db/072`): #1015 · #1016 · #1017 · #1018; its #1014 (two clocks in the
>   co-sign judgement) merged 2026-11-15 in PR #1124 (ADR-0107, spec v0.109), the restore-door follow-on **#1125** in
>   PR #1126; its final check filed #1127 (the six supervision ops are hand-copied across db/004, db/072 and db/052).
>   Not guaranteed: a CONCURRENT peer part from a clock ahead can still sort after a lift it never saw (no local clock
>   fixes that). **3c-3c** (PR #1019, ADR-0095, `db/073`): #1020 (two actors sharing a staff id) · #1021 (cut 5–6× in
>   PR #1025, a further ~18% in PR #1202; open for the obligations projection and the Pi figures) · #1022 · #1023
>   (incl. `funnel.js`, 473 lines since PR #1142 moved `closeChart` out) · #1024; RUNBOOK §26 also owes WebKit + real
>   Tauri IPC.
> - **Allergies** (born-sealed, **no clear `safety` signal**, #406/#401). **1** (PR #1026, ADR-0096, `db/074`): #1028
>   #1029 #1030 #1031 #1032 #1033 (both decisions) #1034 #1035 #1036 #1037; RUNBOOK §27. **2** (PR #1038, ADR-0097,
>   `db/075`; #1027 built): #1039 #1040 #1041 #1042 #1043 #1044 #1045 #1046 (a decision) #1047 #1048 #1049 #1050
>   #1051; RUNBOOK §28. **3** (PR #1052, ADR-0098, `db/076`, the one file that reads drugref): #1055 (drugref's
>   cephalosporin rule — `no-match` is not "safe") · #1056 · #1058 · #1060 (a reconciled group with an uncoded member
>   can read clean) · #1061 (a mild mark hides an unverified severe allergen — ruling needed) · #1062 · #1063 · #1064;
>   #1053, #1054, #1057, #1059 closed, #1065 → charting 3; RUNBOOK §29 (copy `drugref_allergy` from :5532 —
>   `drugref_profiles` has no groups).
> - **Charting a medication** ("prescribe" means CHARTED, ADR-0099 decision 1; its three PRs are done). **1a** (PR
>   #1066, ADR-0099, `db/077`; the override is general `warning_override {reason, against: [{source, ref}]}`): #1067 ·
>   #1068 · #1070 · #1071 · #1075 · #1076 · #1077; #1069 → slice 2, #1072 → batch charting, #1073 → slice 3; RUNBOOK
>   §30. **1b** (PR #1086, ADR-0101, the same-drug de-label offer): #1084 · #1085 · #1087; RUNBOOK §32. Maintainer
>   2026-11-13: the de-label row pre-fills today's date only on an *Already taking* line ("tolerated today" is untrue on
>   a *Start* line). **2** (PR #1106, ADR-0105, `db/082`, a stat dose ordered then given; rulings Q1–Q4 in the ADR):
>   #1107 · #1108 · #1109 · #1110 · #1111 · #1112 · #1113 · #1114 · #1115 · #1116 · #1117 · #1118 · #1119 · #1120;
>   RUNBOOK §36. **3** (PR #1121, ADR-0106, drug names in the pick; rulings R1–R3): #1122 · #1123; PBS forms (#1081) and
>   brand → combination (drugref#244) wait on data drugref does not have; RUNBOOK §37 (copy `drugref_synonyms`, not
>   `drugref_allergy`).
> - **Batch charting, #1072.** **1** (PRs #1078 + #1083, ADR-0100, `db/078`): #1081 (a decision) · #1082 (a
>   decision); RUNBOOK §31. **2a** (PR #1088, ADR-0102, `db/079`, "From:" and set-aside versions): #1089 · #1090 ·
>   #1091 (a decision) · #1092 · #1093 · #1094 · #1095; RUNBOOK §33. **2b** (PRs #1096 + #1098, ADR-0103, `db/080`,
>   restore and "checked: not current"): #1097 · #1099 · #1100; RUNBOOK §34. Its rulings R3–R12 are in ADR-0103 and
>   #1098's body — **the maintainer should read them**. **3** (PR #1101, ADR-0104, `db/081`, the warning threshold,
>   `cairn-node medication-set-warning-threshold`; rulings Q1–Q3): #1102 · #1103 · #1104 · #1105; RUNBOOK §35.
>
> **#898 + #899 MERGED in PR [#911](https://github.com/cairn-ehr/cairn-ehr/pull/911)** (2026-11-01,
> [ADR-0084](spec/decisions/0084-the-window-never-holds-the-owners-keys.md), `db/062`): the window's own login
> (`cairn_window`), no schema load, no release over an over-powered login; `cairn-node provision-window-role` is the
> one owner step for install AND upgrade and refuses any `trust` rule. **⚠️ RUNBOOK §0:** the measurement cluster is
> `scram-sha-256`, every window launch uses `$WINDOW_CONN`; since ADR-0110 a remote database is "local, or pinned".
>
> > [!WARNING]
> > **NOT YET GUARANTEED — gates on any pilot:** until **#909** slice B (merged, PR #1163, ADR-0110) ships to a site, which waits
> > on the genesis ceremony (#1182; slice C is merged), or slice 5 (every terminal its own node) lands, a facility has ONE usable terminal: the
> > one on the database's machine. (#912, no routine re-adjudication, is fixed: `cairn-sync run` runs the pass,
> > PR [#1195](https://github.com/cairn-ehr/cairn-ehr/pull/1195).) **#910**: a
> > Cairn-installed Postgres (brainstorm first). PR #911's review items (#913–#916) are fixed. **Slice 5's design must answer** (design §4; and since 2026-11-04 how a draft reaches the facility's other terminal-nodes, partitioned case included — drafts never sync, **#963**): synced sealed blobs on a
> > stolen terminal disk can be guessed offline, and the attempt counter is per node. Open from slice 1: **#900**
> > (a superuser key could sign a clinical event) · **#901** (bound stored Argon2 parameters) · **#902** (handle case) ·
> > **#903** (another's guesses can hold a member at the 300 s cap — a decision) · **#904** (an unreadable blob counts
> > as a wrong guess; `cairn_pgx` 0.5.0) · #905 fixed (CI's `test` job now runs `cairn-gui-tauri`'s DB-gated tests,
> > fail-closed `db_gate_ran`) · **#906** · #907, #908 fixed (a `cairn_pgx` reinstall now forces the replay: db/058 `pgx_extension`).
> > Human-key `&SigningKey` parameters slice 5 must move onto the seam: `identify.rs:83`, `apply_proposal.rs:94`.
> > **Local `cairn_pgx` reinstall on this Mac:** patch the dylib with `scripts/macos-patch-pgx-dylib.py` (CI unaffected).
> > **Key-hold terminals:** a released key is held only under the claim of nobody or of its own person (#1128 — before
> > it, a key typed by someone else signed the named person's later presses). The prefilled ID still turns a
> > passer-by's passphrase into a counted try against the person named; since #1138 the refusal names that ID (the
> > back-off itself is #903).

> [!NOTE]
> **Synthetic cohort + synthetic patients (#1214, #1219; NOT part of the GUI milestone).**
> `scripts/import_synthetic_cohort.py` (its header is the runbook) loads a SyntheticHealthData `cohort.sqlite`
> through `cairn-node`'s own verbs as **synthetic** charts (~0.2 s each, a re-run writes nothing; a scripted load
> needs `--register-past-candidates`). No door yet: #1206 (an author not enrolled here) · #1208 (results) · #1209
> (problem list) · #1210 (received documents) · #1211 (the window's fields, a read-back verb, an AU address profile;
> slice 1, `patient-demographics`, is built) · #1212 (notes/allergies outside the window, bulk registration) · #1213
> (ADR-0035 entities) · #1216 (the clinical verbs run only as the database owner). #1217 is fixed (`cairn-sync init`
> still has no UTF8 check). Generator limits: SyntheticHealthData #18–#20.
>
> **Synthetic patients ([ADR-0115](spec/decisions/0115-a-patient-is-marked-synthetic-at-registration.md), PRs
> #1222–#1256, `db/088` + `db/090`, generation and window floor 90):** the PATIENT is marked at registration, for the
> chart's life; the floor refuses a link across the line, the matcher never proposes one
> (`pipeline/synthetic_line.py`, split BEFORE the block cap; db/088 refuses such a row), the window bands and marks
> every row naming the patient (`patient_name_inventory_tests.rs` fails a new unclassified `display_name` read) and
> the CLI marks its rows (`register-john-doe --synthetic` is CLI only). Nothing is barred from sync:
> `cairn-sync serve` ships clinical events to ANY puller (ADR-0114 died of the opposite premise, #1207/#1220
> withdrawn; read `an_unadmitted_puller_replicates_events_but_gains_no_custody` first). Not guaranteed: an older build
> shows a synthetic chart as real; charts loaded before the mark are unmarked; only slice 6 repairs a wrong mark.
>
> **Reattribution (§5.5): what is built, and what is open.** Slices 2 → 4b (PRs #1261, #1264, #1275, #1280; ADR-0118 →
> ADR-0122; db/091 → db/096) move a note, an allergy line, a "no known allergies" statement, a demographic entry
> (always countersigned, **#1276**) and a medication line whole, by overlay, at the command line (`reattribute`,
> `reattribution-countersign`, `-withdraw`, `-pending`). In the window: **5a** (PR #1291, ADR-0123) moves a note; **5b-1**
> (PR #1304, ADR-0124) is the countersigner's tray at the front door; **5b-2** (PRs #1308 and #1312, ADR-0125, `db/098`)
> marks who countersigned and what was declined or undone; **5c-1** is the box at the top. Design:
> [`superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md`](superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md);
> rules: the blocks 5c-1 → 2 in `developers/durable-rules.md`. The maintainer should also read the "Calls made" of
> ADR-0124 (R1–R11) and ADR-0125, and the seven at the top of 4b's plan.
> - **From 5b-2 and 5c-1: #1311** (rulings 1, 2, 3 and 7 are built by 5c-1; **4, 5 and 6 are not**: *not moved* after
>   an older build's move, *no second signature that counts* in a state no door reaches, the tray's *has changed*. Of
>   its section 2, whose first three defects PR #1312 took, the stale notes after a failed re-read and the two-peers
>   case are open; so is section 3) · **#1310** · **#1309** (ruled 2026-12-06: a slice that ENDS the uncounted state
>   instead of marking it: #1265's heal, a re-ask on an actor link for #1267, the undo record; needs its own ADR) ·
>   #1402 · **#1490** · #1491 · #1492 (a moved line loses its thread's grade).
> - **From 5b-1:** #1307 (the final review's residuals). **From 5a:** **#1292** (a partition can leave a chart with no
>   slip) · #1293 (5c-1 lists every mark and gives a stale waiting move its Withdraw; the words on that one can still
>   be false) · #1296 (waiting reasons show event ids) · #1297 (no gesture-timing row) · **#1298** (every read of the
>   marks reads every move on the node, now once more per chart read) · #1299 (a11y residue) · #1300 (test gaps) ·
>   **#1303** (a peer's move strands an open addition) · #673 (two namesakes differ only by "opened here") · #1211 (no
>   window gesture for a demographic entry) · #1233 (never draw from twins).
> - **From 4b:** #1281 · #1282 (also `M > N`: two reconciled lines take 4 acts against paper's 3) · **#1283** ·
>   **#1285** (the CLI prints a peer's reason unescaped) · **#1286** · #1116 · #1287 · **#1288** (a later move's
>   re-fold drops a late coding; read, not reproduced) · #1289 · #1290. **From 4a:** **#1277** · **#1269** (parts left
>   behind) · **#1278** · **#1279**. **From 3:** #1265 · #1266 · #1267 · #1268 · #1271 (a ruling) · #1272 · #1273 ·
>   #1274 · #168, #1194, #1127. **From 2:** #1262 · #1263 · #1258. **Not tested:** the safety and attachment-flag
>   lists and the shred's tombstone filing.
> - **Owed by a human:** RUNBOOK §42 (the synthetic band), **§43** (move a note ≤ 10 s), **§44** (tray to a signed
>   countersign ≤ 15 s), **§45** (each mark read aloud; its two-node part needs a pair of nodes that sync), **§47**, **§48**.

> [!NOTE]
> **Merged 2026-10-18 → 10-31** (PRs #802 → #895; ROADMAP has each, durable-rules their blocks; ADR-0081, ADR-0082).
> Still open from them: **#858** · **#850** · **#837** · **#825** · **#185** · **#870** · **#871** · **#866** ·
> **#867** · **#891** (brainstorm first) · **#894** (satellite rig). The repair path (#679 · #680 · #681) is built
> through R7; design `docs/superpowers/specs/2026-09-27-duplicate-repair-path-679-680-681-design.md`; R4's runbook
> `docs/developers/running-the-duplicate-check.md`; human passes RUNBOOK §11–§14. DOB-near-miss follow-ups: #759 ·
> #760 · #762 · #764. Trap: a new blocking key can generate a pair an older test asserts absent — fix
> the fixture date, never the assertion.
>
> **⇒ NEXT, in order:**
> 0. Check `gh pr list` before trusting this list (house rule 8).
> 1. **Gating any pilot: the 2026-11-28 whole-project review**
>    ([`code_reviews/2026-11-28-whole-project-review.md`](code_reviews/2026-11-28-whole-project-review.md), PR #1242).
>    Critical: **#1226** (wrong-chart entry: a misfiled note, allergy line, demographic entry or medication line
>    moves, slices 2 to 4b, PRs #1261, #1264, #1275, #1280; from the window a note moves since 5a, PR #1291,
>    allergies and medications since 5c-2, PR #1494, and a waiting note or allergy is countersigned since 5b-1, PR
>    #1304; a demographic entry moves at the CLI; a note wrong for every patient still cannot be retracted). #1227 FIXED (ADR-0117, `db/089`; **a worker login needs
>    `GRANT cairn_matcher`**; filed #1250, auto-apply enrols an unseen matcher version). #1230 FIXED (db/034 in place;
>    its author half is **#1254**, a decision). Important, open: **#1228** (a same-generation older binary undoes an
>    in-place floor fix) · **#1229** (lock-then-read doors trust the caller's isolation; extends #1196) · **#1231**,
>    **#1232** (allergy uncertainty: decisions) · **#1233** (twin never checked against body) · **#1234** (revoke vs a
>    LAN-listening Postgres) · **#1235**, **#1236** (a terminal cannot reach its own fix) · **#1237**, **#1238**
>    (decisions) · **#1239** (a peer's human-signed events are penned) · **#1240**; minors **#1241** (item 1 done for
>    `cairn_window` only); #905 fixed (all ~30 files now run in CI). The decided small or medium fixes (**#1229**, #1228, #1234,
>    #1240) are the natural build beside reattribution.
> 2. **The genesis ceremony (#1182, a human act):** no release channel exists until it does, and **#909 slice B
>    must not ship to a site before it** (#909's slices A, B, C1, C2 are merged: ADR-0109 to ADR-0112, PRs #1152,
>    #1163, #1176, #1181). Open from them: #1153–#1159 (#1159: the re-search guards only the queue) · #1164
>    (`connection.rs` is 650 lines: a verbatim split) · #1165–#1172 · #1177 (a decision) · #1183–#1191 · #1193 ·
>    #1194 · #1196–#1199. #1192 was ruled accepted (no expiry, ADR-0055 d2 + d6; the clockless guard is #1199).
> 3. **The 2026-11-15 milestone review**
>    ([`code_reviews/2026-11-15-gui-milestone-review.md`](code_reviews/2026-11-15-gui-milestone-review.md)), its
>    fixes merged (PRs #1140, #1142, #1145, #1148). **Rulings owed:** **#1132** (a student's timer-committed part
>    escapes its co-sign: an ADR-0094 amendment) · **#1141** (does an equal-severity newer account unsettle a hand
>    tick?) · **#1133** (an unsigned medication list can be stranded) · **#1134** (no log-out gesture) · **#1135**
>    (medication co-sign for a supervisee) · **#1146** (a hold release past a new allergy) · **#1147** (no audit
>    trail on site policy). Open: #1143 (a UI decision) · #1144 · #1109 (widened) · #1002 + #709 (link and unlink
>    still read the strip outside the set).
> 4. **Time-sensitive:** RUSTSEC-2026-0543 (chrono unmaintained) is ignored in both `deny.toml` trees until
>    2027-02-18 (**#1160**, migrate off chrono). It is the only ignore left: tauri 2.13 cleared glib's (#389) and
>    tao's (#1418) on 2026-12-23. **Owed by a human:** open the window once on Linux, where that bump changed most.
> 5. **Otherwise:** sign-in **slice 4** (the emergency key, design §5.6, brainstorm first); **#1021**'s obligations
>    projection and Pi figures (the Pi refused this Mac's SSH key 2026-11-27); #965, #964 (slice 3's design §10
>    findings 4–5, linked from ADR-0088; 3 is deferred, #979).
> 6. **Owed by a human:** switch the measurement cluster to `scram-sha-256` before the next RUNBOOK run (§0); RUNBOOK
>    **§14** (c)/(d), **§15** (#838, #861's check) and **§16–§47**, each section naming its budgets (the newest: §47, the
>    status light ≤ 5 s). **#894** needs the satellite rig; #891 a brainstorm first. **Decisions owed:** #870 ·
>    #871 · #866 · #867 · #825 · #850 · #837 item 3 · #834. Also #858; an idempotent registration re-send (#807, #649);
>    #728 (the Pi re-measure).
> 7. **Decided in the #797 brainstorm (2026-10-17):** #803 (slice A PR #831, slice B PR #838, both merged; follow-ups #833 ward-level
>    list, #834 no marker for an undecryptable event) → **#804** (on link, show only where the two charts' medication
>    lists DIFFER, with continue / discontinue / withhold per line; needs #803 and **#690**). From #797's reviews:
>    **#1457** (outcome-line residue of #808); #808, #809 and #812 are fixed.
>    **Open repair-path issues:** from R7 **#790** · **#791** (both decisions) ·
>    from R6 **#784** · **#785** · from R5b **#750** · **#751** · **#753** · **#755** · **#756** · from R5a
>    **#738** · **#739** · **#746** (a decision) · **#747** · #722 · from R4 **#730** (a decision) · **#731** ·
>    **#734**. Earlier: **#709** · **#718** · **#719** ·
>    **#703** · **#705** · from R1: #690 (a decision);
>    #333, #220 and #335 gained comments.
> 8. **Human acts still owed** — see *Four things still owed* below, plus the repair path's: a **linked chart's
>    open**, **runbook §10's unlink** (≤ 15 s), the **live Tauri-IPC + VoiceOver pass on a linked pair** (the #699 (a)
>    third-chart unlink, a doubted pair's withheld lines, R3's person row), **RUNBOOK §11–§13** (R5a, R5b and R6: each
>    section's budgets and VoiceOver/keyboard checks; `TEMPLATE.md` has no §13 section yet), and R4's **running a
>    supervised worker** on a real node (launchd/systemd; one worker per node; its role's `statement_timeout` ≥ 30 s).
> 9. **#620**, the only open item that can still change the wire (brainstorm first). Then **#769**, **#655** (+ #1449),
>    the advisory-tier **#640**, **#641**, and **#683–#686** (#685 needs the maintainer's permission to clear
>    `cairn_test`'s fixtures).
>
> **⇒ DURABLE RULES — READ BEFORE TOUCHING THE CODE THEY NAME:**
> [`developers/durable-rules.md`](developers/durable-rules.md) carries every slice's "do not undo" block (#1074 grants come last in a migration, #1219/#1226 reattribution slices 5c-1, 5b-2, 5b-1, 5a, 4b, 4a, 3 and 2, #1230, #1227, #1021, #912 + #1175, #909 slice C2, #909 slice C1, #909 slice B, #909 slice A, #1138, charting 3, charting 2, batch charting 3, 2b, 2a, batch charting 1, charting 1b, charting 1a, allergy 3, allergy 2, allergy 1, sign-in 3c-3c, 3c-3a, 3c-3b, 3c-2, 3c-1, 3b-2b, 3b-2a, 3b-1, 3a, 2, 1, #898/#899, #745·#752·#740, R7, R6, R5b,
> R5a, #725, R4, R3, R1b, R2a, R2b-1, R2b-2, R1, the funnel) and the **eighteen traps**, each with its pin and its
> tempting wrong fix. A slice that adds rules adds its block there, not here.
>
> **Open from the funnel run:** #645 · #647 · #649 · #650 · #655 · #657 (multi-event rollback
> untested in both trees) · #658 · #662 · #663 · #664 · #665 · #666 · #667 · #668 · #670 · #672 (identifier
> entry) · #673 (the header shows age, not DOB) · #682 (an NFD trailing
> accent is lost — fixed in PR #776) · #683 · #684 (`1980-3-7` misses `1980-03-07` in db/046's DOB pass — a SET gap) ·
> #685 · #686.
>
> **⇒ THE NODE PLANE AND DR ARE CLOSED OUT; NO DECIDED-AND-UNBUILT ITEM REMAINS THERE.** Newest first: #621
> ([ADR-0074](spec/decisions/0074-a-deterministic-door-failure-is-a-refusal-not-a-fault.md)), #619 (ADR-0073), #614 +
> #615 (ADR-0072), #594 (ADR-0071: `restore` exits **3 INCOMPLETE**, **1 = BLOCKED**), #584 (ADR-0070), ADR-0069, the
> §1.2 restore measurement (100 003 events in 116.7 s against 600 s; **#512** stays open, `M > N`), DR slices 2c/2d
> (ADR-0067/0068). A solo clinic can lose its disk, restore, **open a chart** and rehearse it unattended. The durable
> rules are traps 1–18 in `developers/durable-rules.md`.
> - **⚠️ Citation discipline.** Rows coming back is NOT a body opening: cite `restore_reads_the_clinical_plane.rs` and
>   `restore_cli_surface.rs::a_scripted_restore_brings_the_clinical_record_back`, never
>   `dr_clinical_guarantee_gap.rs`'s counts. **Never cite ADR-0026 decision 1's promise 2** as met: no node-default
>   key tier exists (ADR-0067).
> - **The pen-release rule (#578):** a pen row carrying a wrapped DEK is released only when custody for its event is
>   SETTLED (`cairn_release_pen_row`, db/052; `pen_rows_leave_through_one_door.rs`). #585: nothing reads Postgres
>   notices. **`verify-backup` (#567)** fails `backup SHORT` only on evidence; operators run it AFTER `backup`.
>   Residuals #551 · #589 · #590 · #591 · #592 (#553 fixed in PR #774). **#527/#562's triage note is false**; the real
>   fix is **#575** (the minted recovery code reaches stderr). A retry after a crashed restore must move the installed
>   `<key>.unwrap` aside first; the clinical-apply error names it (#596), three later exits do not yet (#1367).
> - **Open decisions (none a patch):** #575 · #611 · #613 · #620. **Restore residuals:** #617 · #1367. **PR #601's
>   wave:** #605 · #606 · #607 · #609 · #610. **Node plane:** #268 · #301 (both `loop:needs-human`). **From
>   #619/#621:** #622 · #624 · #625 · #628 · #629 · #631 · #632 · #633 · #1448. (Fixed by the 2026-10-12/13 cloud
>   passes: #602 · #603 · #604 · #608 · #616 · #569 · #626.) **Search:** #636 · #637 (the materialised token table —
>   the right fix for the ~860 ms Pi floor, its own slice) · #639 · #640 · #641 · #643. **Still broken, named rather
>   than assumed away:** #549 · #552 · #101 items 2–3 · #583 · #586 · #587 · #556–#563 (ranges absorb
>   issues that leave them; #536 is closed).

> [!WARNING]
> **⇒ CODEQL: ZERO OPEN ALERTS (measured 2026-09-12), KEPT THAT WAY BY A MODEL PACK — AND ONE HUMAN
> ACT IS DUE: make `CodeQL (rust)` a required check (#444).** PR #576 replaced default setup with a
> committed workflow + model pack (`.github/codeql/packs/cairn/codeql-models`, one `barrierModel` row per
> NAME-heuristic source, each with its reason). The flip needed the **organization-level** configuration as
> well as the repository's. **Read the alert list with `scripts/codeql-alerts.sh`, never assume it.**

> [!IMPORTANT]
> **⇒ GITHUB CLOSES ON ADJACENCY, NOT ON SENTENCES (2026-09-04).** Seven issues (#101, #115, #434,
> #441, #468, #500, #534) were closed by prose *disclaiming* the close; all reopened. Guarded by
> `scripts/check_closing_keywords.py` + `.github/workflows/closing-keywords.yml` (**#444** would make it
> required). **`fix(#500):` is SAFE** — the parenthesis breaks the adjacency. The `.githooks/commit-msg`
> hook runs the script BEFORE the commit exists (enable: `git config core.hooksPath .githooks`): the slip
> lives in the commit message and fixing it needs a force-push. Residuals **#547**, **#548**.

**The §5.9 thread ([#232](https://github.com/cairn-ehr/cairn-ehr/issues/232)): parts A+B (authority floor + operator
surface) BUILT, enforcing nothing beyond display/emission; C+D DESIGNED, C1 the next §5.9 BUILD.** Read
**ADR-0062/0063/0064/0065** first. The authority floor is ONE predicate `cairn_claim_authority` (db/005) at ONE site
(db/048's `NOT EXISTS`), **#245**'s first SQL counterpart; operator-surface §1.2 budget met (residual **#436**).
**C+D (ADR-0065)** are a custody ladder (admission → named nodes → named actors) under one invariant: **narrowing
changes the cost and noise of reading, never whether content can be REACHED** (audited break-glass at every rung;
rung-1 glass is a NETWORK act, **#498**); custody composes by INTERSECTION, which can EMPTY (**#499**), and narrows on
`event`/`patient`, never `thread`. **C1** = rung 1 (`custody.nodes`, both doors, serve-door withholding) + audited
break-glass + in-chart location signal; rung 2 is **#496** (needs a reader identity, §5.11). Related: **#494**,
**#377**, **#235** (shred authorization hooks), **#236** (FTS/RAG must build on `event_clear`). **Two §5.9 facts that
outlive their slices.** `REVOKE SELECT (column)` is inert while a table-level grant stands, so `cairn_agent` holds an
explicit 23-column grant on `event_log` omitting `safety` — a new column must be granted in db/049 §8
(`safety_read_grants.rs`), a cost-raising grant, not a floor (**#425**, **#427**; **#432** asks whether a node should
attempt one at all). Slice-65 follow-ons: **#374**, **#378** (withdrawal rationale is clear text forever — the UI must
warn today), **#379**, **#436** (#374/#379 each need a DECISION). The `arrayref` residue is **#454**.

> [!IMPORTANT]
> **Two code traps that look like tidy-ups.** (1) **`content_address IS NOT NULL` is the "did anything win" test —
> never `subject_kind <> 'none'`** (`none` is a legal open-vocabulary value; ADR-0062 E6). (2) **Unknown ranks MAX in
> `db/048`/`db/049`, inverting `db/040`'s `ELSE 0`**: there rank 0 withholds reject power (safe), here it would
> withhold protection; ADR-0065's third member agrees for a DIFFERENT reason (break-glass reachability) — do not carry
> that justification where reachability is not guaranteed.

**Four things still owed are HUMAN acts an agent cannot do:** (1) **the §1.2 stopwatch figures** — follow
[`cairn-gui/cairn-gui-tauri/results/RUNBOOK.md`](../cairn-gui/cairn-gui-tauri/results/RUNBOOK.md) into a dated
`TEMPLATE.md` copy (sections 1–7 the med-list gestures: only the *write* half is measured, median 222 ms, **PARTIAL**,
write-cost half **#360** unwired; section 8 the front door, live and `--mock`; db/044's `gesture_kind` CHECK still
refuses a registration timing row); (2) **the accessibility pass** — VoiceOver and keyboard-only through the runbook's
checks, on a **linked pair** too (#691; R3's person-row label); DOM assertions automated by **#332**; (3)+(4) **make
CI jobs REQUIRED status checks** (**#444**, admin-only — "clippy + cargo test (cairn-gui)", "cargo doc (API surface)",
`CodeQL (rust)`). **A measurement outside its budget is the finding — file an issue, never adjust the budget.**

**Other build candidates** (nothing blocks a choice): the **drugref term→anchor lookup** (the §9 advisory tier; closes
ADR-0059 decision 5's coded↔uncoded case; needs a connection-model decision; `safety_class_map` its empty seam) ·
**the node/actor plane's two divergences** — db/007 fail-closes on an unmappable type (**#301**); the node puller
skips-and-advances a verifiable refusal the clinical one pens (**#268**); both `loop:needs-human`.

**Standing gate:** whole-project review cycles repeat; no release for clinical use before repeated cycles pass
cleanly. Full passes: 2026-07-02, 2026-07-15 (#187–#217, closed), **2026-11-28** (#1226–#1241, open; two Critical);
the 2026-11-15 milestone review filed #1128–#1139.

> [!TIP]
> **The tech-debt loop ran 2026-12-10 → 12-28** (PRs #1393 → #1487; what it closed is out of the lists here, and what
> it filed is `gh issue list --label loop:agent-filed`). It stopped on two failed cycles; both causes are merged (#1484,
> #1485). **It stays stopped** (maintainer, 2026-08-09) while a human session holds the main
> repo (one cargo lock, one `test_serial_guard` lock). **A live IDE contends the same way** (rust-analyzer holds
> `target/`): use a scratch `CARGO_TARGET_DIR=/tmp/…`, never kill the IDE. Loop gaps **#326**, **#312**, **#322**.

---

**Session date:** 2027-01-02 (reattribution slice 5c-3 designed and approved, planned, not built; draft PR #1502; #1501 filed) · 2027-01-01 → 01-02 (reattribution slice 5c-2 planned and built on PR #1494: ADR-0127, `db/099`) · 2026-12-31 → 2027-01-01 (reattribution slice 5c-1 built on PR #1488: ADR-0126, no database change) · 2026-12-29 → 12-31 (this file and ROADMAP brought up to the tech-debt loop's merges; reattribution slice 5c designed, then redesigned after the maintainer's rulings, draft PR #1488; #1490 filed) · 2026-12-16 → 12-17 (the window's frame designed, planned and built on draft PR #1399; #1401 filed; the maintainer's two rulings on the dashboard's medication lines taken and built) · 2026-12-05 → 12-06 (slice 5b-2 designed, approved, planned and built on PR #1308: ADR-0125, `db/098`; #1309, #1310 (the whole-branch review's residuals) and #1311 (the final review's) filed; the maintainer's rulings on both taken; PR #1312 for the residuals that needed none) · 2026-12-05 (reattribution slice 5b-1 built, PR #1304: ADR-0124; #1305 filed for 5b-2, #1307 the final review's residuals) · 2026-12-02 → 12-03 (reattribution slice 5a built, PR #1291: ADR-0123, `db/097`; #1292–#1303 filed, #673 and #1211 commented) · 2026-12-02 (reattribution slice 4b built, PR #1280: ADR-0122, `db/096`; #1281–#1290 filed, #1116 and #1269 commented) · 2026-12-01 (reattribution slice 4a built, PR #1275: ADR-0121, `db/095`; #1276, #1277 filed, #1269 commented) · 2026-12-01 (reattribution slice 3 built, PR #1264: ADR-0120, `db/092`–`db/094`; #1265–#1274 filed) · 2026-11-30 (reattribution slice 2 built, PR #1261) · 2026-11-29 (reattribution: spike 2, two rulings, ADR-0118, the slice-2 plan) · 2026-11-29 (the reattribution design, PR #1257; #1258 filed) · 2026-11-29 (#1230 fixed, db/034 in place; #1254 filed) · 2026-11-29 (#1227 fixed: ADR-0117, `db/089`, PR #1251; #1250 filed) · 2026-11-29 (#1224 ethnicity, ADR-0116, PR #1248) · 2026-11-28 (#1219 built, PRs #1222–#1256; the whole-project review, PR #1242). Earlier sessions, each with its PRs and filed issues: ROADMAP and git. ·
**Spec:** **v0.129** (newest ADR-0127, one sheet moves everything a person entered on the wrong chart). Each version's ADR, PR and db file: the ADR index (`spec/decisions/README.md`) and ROADMAP; [ADR-0067](spec/decisions/0067-a-restore-reads-the-clinical-plane.md) supersedes ADR-0026 decision 2's implementation wording only. · **`SCHEMA_GENERATION`:** **99**, window floor **99** (`db/099`, PR #1494; 98 `db/098`, PR #1308; 97 `db/097`, PR #1291, unchanged by PR #1304; 96 `db/096`, PR #1280; 95 `db/095`, PR #1275; 94 `db/092`–`db/094`, PR #1264; 91 `db/091`, PR #1261; 90 `db/090`, PR #1252). Each generation's file and its in-place edits: ROADMAP and git. · **Phase:** architecture
complete; **first production clinical surface RUNNING** — `cairn-node` plus a Tauri 2 window: the funnel front door (one
row per person) onto a medication chart that reads linked charts as one; a per-node matcher worker proposes duplicates,
a banner on the chart shows each one for a human to judge, a tray at the front door lists them all, and a
doubted link can be confirmed from the window; clinicians sign in per act and write, autosave and sign a progress note,
several writers to a draft, an untouched draft goes in unsigned by itself, a clinician can discard their own draft, leaving a signed record of it, and can add to a signed note, which then reads as one note with its parts; a part can be signed later, by its writer or by a supervisor's sign-off (PR #1000), and a part signed by a since-repudiated key counts as unsigned until its real writer re-signs (PR #1006); supervision is recorded, a supervisee's part needing a co-sign waits for a supervisor, and a supervisor can co-sign a supervisee's note as reviewed (PR #1013); the person named in who's here sees in one menu what waits for their signature or co-signature (PR #1019); allergies are recorded, coded and checked, and medications are charted one line at a time or as a list under one Sign (PRs #1026–#1078); a note signed into the wrong chart is moved to the right one in one act, and both charts say so (PR #1291), and a move that waits for a second signature is countersigned or declined from a tray at the front door (PR #1304); one small light per chart says whether a move or a note's signature is outstanding (PR #1488); one sheet moves all the notes, allergies and medications a person entered on the wrong chart (PR #1494).

**Built so far** (orientation only; ROADMAP + ADR log + git carry the detail): demographics 1–5 · §5.2 advisory Python
matcher · §5.7 identity core C1–C5 (C5+ `reattribute`, ADR-0118–0127: notes, allergies, demographic entries and
medication lines move; the window moves all but demographic entries with one signature, and countersigns notes and
allergies; one light per chart says what is outstanding; 5c-3 next) ·
§5.4 John-Doe (§5.12 push-alert open) · §5.3/§5.8 funnel (ADR-0061; precedence #345 at db/005 step 8b; ranking
ADR-0075; one row per PERSON since R3, PR #721) · `clinical.medication` 1–6b under born-sealed bodies (ADR-0052) +
per-write human authorship (ADR-0053 — grading half-live until #245) · §5.9 stream through its read surface · the
progress note with its drafts, parts, quarantine commit, discard, addendum, vouch and sign-off (ADR-0087 → ADR-0092,
PR #1000) · the duplicate repair path R1 → R7 (ADR-0076; PRs #688, #698, #707, #711, #717, #721, #724 + #725, #735,
#749, #777, #788) · generic reprojection (ADR-0057; ADR-0070) · ADR-0056 admit-uninterpreted floor · **the L3
reference UI** `cairn-gui/` (standalone workspace, one-way GUI → crates; `cairn-gui-tauri`, the iced shell FAILED
a11y, spike 0004; plain JS, no npm); pane/routing/freshness state machine tested but **not wired**.

---

## Recent sessions — what to carry forward

ROADMAP carries the per-slice narrative and every open issue number; this keeps only lessons that generalise. **Every
session since 10-16 found HANDOVER stale on arrival** — house rule 8's check is not optional.

### 2027-01-02 (latest) — reattribution slice 5c-3 designed, approved and planned (draft PR #1502)
- **⇒ Have a design fact-checked against the tree before it is handed over:** a fresh reviewer found nine imprecise
  claims and six flaws in a draft that read well. **"The window can already ask X" is a claim about what X answers
  for the NEW caller's arguments** (db/099 with nobody named names attesters, never the signing key). **A sentence
  from a command tied to the chart on screen (*this chart*, *the other chart*) is false at the front door.** **"In
  one transaction" is a claim about lock order:** a set holds the charts while it asks for its next move's lock,
  which a ruling forbade for one follow-up. **A page that sends back only ids signs for words nobody compared.**

### 2027-01-01 → 01-02 — reattribution slice 5c-2 (PR #1494)
- **⇒ WebKit drops a click when the pressed button's text is replaced between mouse down and mouse up** (a `change`
  listener fires in between): write a label only when it differs. Chromium does not show it, so a walk runs in both.
  **Break every new source guard once** (`27` faults at a time, in one build): a guard that was never red proves
  nothing. **Two suites side by side on two databases still share the server:** a test that ends connections by role
  name ends the other suite's. **A raised floor has sentences pinned in two other crates:** run the whole workspace
  without fail-fast once, early.
- **⇒ A rule about "what they did" needs a test in which they did the least** (only stopped something): the fresh review
  found that such a visit ticked the correct note of the visit before, past green tests and walks. **A page read again
  under the clinician's hands must not decide again for them.** **Have the FIXES reviewed too:** one was incomplete (a
  few words typed into an older draft) and another had made the sheet's own advice a trap. Have the branch reviewed
  BEFORE the documents are written: the findings changed five of them.
- **⇒ The final review found six more, all past green tests:** a signed medication line did not read the open sheet
  again (a new way to sign must call `readRecordStatus`); "the latest opening with any act in it" ticked an old visit
  when the last act was at another terminal; the timer's filing of a note counted as the person's act; a dose was
  named by when it was charted. **A time shown twice must be the same time in both places. The headless walks were
  not made again after these fixes:** RUNBOOK §48 has the boxes.

### 2026-12-31 → 2027-01-01 — reattribution slice 5c-1 (PR #1488)
- **⇒ A citation in a design is a claim** (the design and the plan gave ADR-0118 for a rule no ADR held; ADR-0126 now
  makes it). **A text that is on the page is not a text anybody sees:** the walk found a light drawn in one grey for
  every state, an outcome that never reached the bottom line and a panel over the patient's name, all past green source
  tests. **A name on screen with no button beside it needs the reason in the same sentence** (the mover who had not
  named themselves). **"Nothing outstanding" is a claim about what was looked at**: say what the light does not cover.

### 2026-12-05 → 12-06 — reattribution slices 5b-1 and 5b-2 (PR #1304, PR #1308)
- **⇒ A comment's reason for a state is a claim about every writer of it:** db/098's header said a withdrawn
  move's overlay rows stand "because a deferred withdraw has not removed them yet"; grepping every
  `INSERT INTO event_reattribution` showed no door reaches that state (a fixture builds it), and the design's
  "always false" was false there. A fixture can build a state no door reaches: say so where the state is handled
  (ADR-0125). **A copy ruling is a fact about reading aloud** (the comma in *…, which does not count, and
  withdrawn by C*). From 5b-1: "drawn as its pane shows it" is a claim about the pane, not the events (R7); **a
  snapshot belongs to the call site, not the helper** (R1); a floor string a window shows verbatim is copy; a
  test that cannot tell a twin from its body does not pin "never a twin".

### 2026-11-28 → 12-03 — reattribution slices 2 → 5a, spike 2, #1230, #1227, #1224, the whole-project review (condensed 2026-12-05)
- **⇒ A design's sentence about a set is a claim about its predicate** ("a pending move that names events that read
  here" was built as "whose `from` is here": a stale waiting move nobody can withdraw, #1293); **a design's unit is a
  claim about every act that makes a sibling** (a restore starts a second thread); **a helper's comment is a claim
  about what a PEER can send** (#1281: a walk a door compares sets with must be symmetric by construction);
  **"already" in a design is a claim** (grep the function); **a sentence true before a slice can be made false by
  it** (grep refusal sentences for the words a slice falsifies); **a safety predicate must agree with what the
  screen shows** (#1286); a fixture easier to build than the product's own shape hides the product's path.
- **⇒ A mark derived from moves is only as complete as the moves** (#1292); **"the winner" is the wrong question for
  a history-shaped mark**; **an act that opens a chart is an act in flight**; run the whole-branch review BEFORE the
  docs task. A new check at the remote door is a fork risk even when "only structural" (ADR-0056).
- **⇒ A test green on its first run is untested until mutated**; a plan that schedules a test's rewrite for a later
  task leaves a red commit. A heal over rows an applier already holds proves nothing. **Being dispatched is being
  eligible** (R6). **Under READ COMMITTED, two appliers that each read before they lock miss each other:** take the
  shared lock first and re-read under every later lock. **Never put an overlay sub-select in an `OR`** (#1277). A
  lock pinned by a race test can be shadowed by an incidental one. An HLC is not a clock. **Define a unit relative
  to where it is NOW**, and make a set-returning definition contain its own argument; a whole-row reference is a
  grant on every column; a peer's move is admitted as stated.
- **⇒ A view the window reads cannot gain a column cheaply** (#1230); **a column grant on a state column is a state
  machine handed to the client** (#1227); `SELECT … FOR UPDATE` needs UPDATE; run `--lib` early. **Check the branch
  before every commit** (#1246 merged mid-session). "Patient-stated authoritative" in prose is not an ordering
  (#1245). **An inherited role is a grant nobody reviewed** (#1227, #1241 item 1); **a rule built for one stream is
  owed by its siblings** (#1230); **a deferral without an issue number is invisible** (#1226).

### 2026-10-04 → 11-27 — R4–R7, #797, sign-in 1 → 3c-3c, allergies, charting, the milestone review, #909, #1021, #1203 (condensed 2026-12-05)
ROADMAP has each PR (#724 → #1202), durable-rules each slice's rules. Lessons that still bite:
- **⇒ Per-slice reviews cannot see seams**: one question traced through every layer finds what ~20 slice reviews
  passed (#1128–#1139). When a rule tightens, the old tests that go red may be pinning the defect. **A finding's
  "fix size" is a claim** (#1138; filed #1149, #1150, #1151).
- **⇒ Floors.** A reader's fallback for old rows must be applied by every door protecting it (#1125); an undo that
  reverses a projection needs its same-transaction pairing pinned (`xmin = pg_current_xact_id()`) and a race test;
  put an invariant's closure in ONE function floor and window both read (#1098); a JSON `null` refused at the remote
  door wedges a peer; allow-list what passes a protocol door; a transient condition never wears a permanent
  refusal's code. **Before granting a definer to a runtime role, list ALL the session state it trusts** (#912,
  #1196). **A door the window calls lands in a NEW file** (ADR-0111 d2). A free-text key compared as exact text is a
  silent safety switch (#1203). **Measure a lever before building it** (#1021). Two clocks in one comparison is a
  finding (#1014); a root process reads what an unprivileged one wrote as hostile (#909 C2).
- **⇒ Words.** Outcome words come from the state after the act; a default honest for one record kind can be a
  fabrication for its sibling (#1102); a plan's copy borrowed from a sibling gesture is a claim about THIS gesture
  (#986); pin WHEN a condition is evaluated (#970); a remedy naming a command is a claim (#787); walk every remedy
  or absence sentence through every state it is shown in; count steps against the as-built window (#754).
- **⇒ Mechanics.** A timeout around a tokio-postgres call does not free the connection. Route a cause by TYPE end to
  end (`Retry::AfterReread`); a floor `P0001` carries no scope, re-ask it, never parse it (#855); an outcome that MAY
  have written settles like a success. A connect replays the schema only when it changed (#726). **ROLLBACK
  HAZARD:** with `SCHEMA_GENERATION` unchanged, an OLDER binary on a database this branch loaded fails "cannot change
  return type" on db/056 — `DROP FUNCTION cairn_duplicate_check_status();` before switching back. Run the 2 h gate
  detached in a worktree; a second scratch DB set (`cairn_sdd/2/3` on :5532) lets DB work run beside it.
- **Cloud rig** (runs the FULL DB gate): micromamba + conda-forge `postgresql=18`, `cargo install cargo-pgrx
  --version =0.18.1 --locked`, `cargo pgrx init --pg18 <conda pg_config>` with an `xlocale.h` shim in `CFLAGS` and
  `BINDGEN_EXTRA_CLANG_ARGS`, `initdb` as `postgres`, `CREATE ROLE root SUPERUSER`; never pre-create `cairn_pgx` in
  `template1`; `apt-get install libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev`; `target/` ~23 GB; a new
  db/tests mirror needs `\ir _scratch_database_guard.sql`. `cargo doc -D warnings` reads `<date>` as an unclosed
  HTML tag; a test assert must never echo identity-built text (CodeQL).
- **Still open from these sessions:** #1002 · #1021 · #1102 · #1127 · #1196 · #1203 ·
  #1241 · #1245 · #1266 · #946 · #994 · #995 · #996 (commented by 3c-1) · #902 · #909 · #910 · #987 ·
  #220 · #427 · #585 (nothing reads Postgres notices) · #718 · #738 · #754 · #778 ·
  #784 · #785 · #790 · #791 · #804 · #837 · #891; **decisions owed:** #613 · #628 ·
  #649 · #780 (`casefold()`) · #825 · #850 · #866 · #867 · #870 · #871. Turkish dotless `ı` is the ADR-0014
  profile's job.

### 2026-08-20 → 10-03 — restore, node plane, doors, search, funnel UI 2a–2c, #671, repair path R1–R3
Narrative: ROADMAP; its lessons live as durable-rules traps 7–18 and in memory. In short: a remedy or count sentence
is a safety claim; "inside the transaction" is not "serialized"; a test that cannot see its own predicate proves
nothing; a new ADR needs its `mkdocs.yml` nav line. Still open: #335 · #583 · #586 · #606 · #620 · #624 ·
#703 · #718 · #719 · #722 · #725.

**⇒ OPEN ISSUES OLDER SESSIONS OPENED, INDEXED** (never drop an open number while condensing):

[#288](https://github.com/cairn-ehr/cairn-ehr/issues/288) · [#327](https://github.com/cairn-ehr/cairn-ehr/issues/327) · [#406](https://github.com/cairn-ehr/cairn-ehr/issues/406) · [#407](https://github.com/cairn-ehr/cairn-ehr/issues/407) · [#408](https://github.com/cairn-ehr/cairn-ehr/issues/408) · [#409](https://github.com/cairn-ehr/cairn-ehr/issues/409) · [#413](https://github.com/cairn-ehr/cairn-ehr/issues/413) · [#420](https://github.com/cairn-ehr/cairn-ehr/issues/420) · [#430](https://github.com/cairn-ehr/cairn-ehr/issues/430) · [#447](https://github.com/cairn-ehr/cairn-ehr/issues/447) · [#463](https://github.com/cairn-ehr/cairn-ehr/issues/463) · [#470](https://github.com/cairn-ehr/cairn-ehr/issues/470) · [#483](https://github.com/cairn-ehr/cairn-ehr/issues/483) · [#484](https://github.com/cairn-ehr/cairn-ehr/issues/484) · [#485](https://github.com/cairn-ehr/cairn-ehr/issues/485) · [#494](https://github.com/cairn-ehr/cairn-ehr/issues/494) · [#504](https://github.com/cairn-ehr/cairn-ehr/issues/504) · [#505](https://github.com/cairn-ehr/cairn-ehr/issues/505) · [#506](https://github.com/cairn-ehr/cairn-ehr/issues/506) · [#508](https://github.com/cairn-ehr/cairn-ehr/issues/508) · [#513](https://github.com/cairn-ehr/cairn-ehr/issues/513) · [#521](https://github.com/cairn-ehr/cairn-ehr/issues/521) · [#529](https://github.com/cairn-ehr/cairn-ehr/issues/529) · [#530](https://github.com/cairn-ehr/cairn-ehr/issues/530) · [#545](https://github.com/cairn-ehr/cairn-ehr/issues/545)

---

## Read these first (the durable state)

CLAUDE.md carries the document hierarchy in full; this adds only what it does not.
**`docs/developers/durable-rules.md`** — the per-slice rules and the numbered trap list every session must hold (a new
rule or trap goes there, never here). **`docs/spikes/`** 0001–0004 (Bet A ✓ → ADR-0015; Bet B ✓ twice; C1–C5 ✓ →
ADR-0029/0030; Postgres on Android G0–G3 ✓; iced FAIL on a11y → Tauri 2). **`docs/case-studies/0001`**: 16
GP-software failure modes, all absorbed, **0 new architecture**. **`docs/ecosystem/`** 0001, 0003. Code workspace:
`/crates` (`cairn-db-keepalive`, `cairn-event`, `cairn-keystore`, `cairn-medium`, `cairn-wire`, `cairn-sync`,
`cairn-node`, `cairn-medication-view`, `cairn-patient-search`), `/extensions` (`cairn_pgx`), `/db`, `/cairn-gui`
(separate workspace); `poc/` is frozen historical spikes. **Where the build is:**

- **First federating node** (ADR-0017) — `cairn-node`: Ed25519 keystore, pairing, mTLS pinned to the trust set,
  set-union `node_event` sync, `db/007`'s doors with a deny-all admission gate, genesis-stable `node_id`; custody
  travels and a restore reads the clinical log back (ADR-0067). **Dual identifiers** (ADR-0031): only the canonical
  plane (UUIDv7 + multihash) is on the wire; the projection plane may intern node-local `bigint` surrogates
  (`db/008`).
- **Test rig:** DB-gated tests need local PG18 + `cairn_pgx` and self-serialize via `db::test_serial_guard`, an
  advisory lock **scoped PER DATABASE** (#467), so every caller takes it
  against `CAIRN_TEST_PG`.

---

## Open threads — pick one (today's-work menu)

**Desk-doable now (no external dependency):**
- **⇒ Eval 0005 follow-ups (CockroachDB lessons), epic [#933](https://github.com/cairn-ehr/cairn-ehr/issues/933)**:
  the **syncnemesis** harness first (#934, plan `superpowers/plans/2026-11-03-syncnemesis-harness.md`, slices S0–S6),
  then **F1** (#935): the HLC drift ceiling trusts the local clock, so a node running behind refuses honest node-plane
  events, mints corrections below their targets, aborts a DR restore onto a box whose clock is behind (db/009), and,
  more than 24 h behind its own HLC, refuses its *own* clinical writes (db/005; PR #932's review, option D).
  **Decision owed before S4 step 2 (plan D7, options A/B/C; B recommended):** where the per-node clock skew lives. ADR
  threads #937–#939; engineering #940–#943.
- **⇒ The repair path's open issues** — see ⇒ NEXT. **§5.9 parts C/D** (#232) — above.
- **⇒ DR — closed and rehearsable end to end.** Not there, though a reader expects it: **2d does NOT drive
  `cairn-sync`'s puller through `MediumTransport`**; **the per-peer quarantine quota does not apply to a
  restore-originated pen** (`restore_pen_is_uncapped.rs`). Filed by the chain: #531/#329 (decompose
  `cairn-sync/src/main.rs` — maintainer picks one) · #624 · #625.
- **`clinical.medication` — slices 1–6b DONE, read over a linked set since R1.** Next: #690 (reconciling across linked
  charts), the **drugref term→anchor lookup**, fuzzy/automatic reconciliation + a Tier-A dictionary, structured
  sig/frequency, correcting a dose event's effective date; debt **#185**; spine `db/031`–`db/035`, `db/041`,
  `db/042`, `db/054`. Should the repair path's "active medications" now read "allergies and active medications"?
- **Demographics / matcher / identity** (`db/010`–`db/030` + `cairn-event::demographics`): gold set, locale packs,
  hub-tier duplicate sweep, proposal retraction; `reattribute` slices 5c-3 and 5c-4, then 6; §5.12 push-alert. Deferred
  **#168**, **#287**.
- **⇒ Test env — `scripts/run-db-gated-tests.sh` is the ONE command for the local gate** (it catches fail-fast, a
  piped exit status and a cross-crate suite that never builds). The cluster is discovered (`scripts/pg-target.sh`, PG
  ≥ 18; `PGPORT` names one, or `CAIRN_TEST_PG` does for both halves, #862); measure its cost, never budget from a
  figure here. A bare run FAILS unless `CAIRN_ALLOW_DB_SKIP=1` (#450). Mirrors are DESTRUCTIVE, refusing a DB without
  the `cairn_scratch_database` marker (#169). Matcher: `cd matcher && CAIRN_TEST_PG=… uv run --extra pipeline pytest`
  (gap **#314**). `clinical_pull` flakes under a full run: `--test-threads=2`.
- **Clinical case-mining** — the highest-signal generative mode; record in
  [`docs/case-studies/`](case-studies/README.md). Open from Case 0001: **①** re-affirmation-without-change currency
  (#163); **②** open-loop/obligation, a projection surfaced by salience not a modal; **③** impossible-vs-uncertain for
  the in-DB floor. **Landing-page polish** — a non-developer page for the generated site (`web/`).

**Blocked on hardware / external access:** **Bet B — Pi compute-cost run** ([Spike 0001
§9](spikes/0001-walking-skeleton-wan-sync-and-pi-cost.md)): PASS twice; fold the un-caveated B4 number into ADR-0015
to drop "provisional"; **#272** (reproject bench on the Pi). **easyGP session** — port ADR-0020's deferred items with
live schema access (`rx!`/`tx!` parser + state machine; formulation/drug source + forced-manual rule table; prefetch
warming daemon); pre-read `scratch/ui-sketches/easygp-prefetch-notes.md`. **Byte-tier throughput lever** — connection
reuse / persistent streaming instead of one TCP connection per slice.

---

## Parked · Working context

- **Parked (don't re-litigate without new reason):** legal entity & jurisdiction (until momentum/funding geography is
  clearer); trademark registration (principle recorded, instrument deferred). CLAUDE.md carries the working context;
  canonical docs win.
- **Governance done** ([GOVERNANCE.md](principles/GOVERNANCE.md) + root `CONTRIBUTING.md`): AGPL-3.0 inbound=outbound,
  DCO, **no CLA**; mission as tie-breaker; names/domains/packages secured.
