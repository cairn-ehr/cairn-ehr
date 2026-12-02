# HANDOVER — Cairn

## ⇒ NEXT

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
> **Its parts are ALL MERGED (2026-10-31 → 11-15).** Each ADR, ROADMAP and each `durable-rules.md` block carry the
> detail; this keeps what is still open, per slice. Never drop a number here while condensing.
> - **Sign-in / authorship** (design
>   [`superpowers/specs/2026-10-31-gui-sign-in-and-authorship-design.md`](superpowers/specs/2026-10-31-gui-sign-in-and-authorship-design.md),
>   builds ADR-0008 §5.11; slices 1 sign-in → 2 re-key (#247, #664 first) → 3 drafts + `Asserted` grade + its display →
>   4 emergency key → 5 autonomous terminal nodes that sync credentials with specified nodes). **1 → 3c-3c merged
>   2026-10-31 → 11-08**; RUNBOOK §16–§26 owed by a human. Warnings that outlive them: **ruling R4** — remote apply
>   admits any key in `actor_key_vouches`, so a leaked, rotated-away, UNrepudiated key could inject events via a peer or
>   medium; **a local-state export by this build will not decode on an older build**, and one carrying a supervision row
>   is one-way. Open issues by slice:
>   **1** (PR #897, [ADR-0083](spec/decisions/0083-the-human-key-vault.md), `db/061`): see the #909 box below.
>   **2** (PRs #917 + #920, [ADR-0085](spec/decisions/0085-in-person-enrolment-and-re-key.md), `db/063`; #926 in
>   [ADR-0086](spec/decisions/0086-who-may-act-after-a-repudiation.md); #919 + #924 accepted): #918 · #921 (a decision) ·
>   #922 · #923 · #925 · #927 · #929.
>   **3a** (PR #931, [ADR-0087](spec/decisions/0087-the-first-note-stream-and-its-draft.md), `db/064` + `db/065`; read
>   notes only from `clinical_note`, R8; `note.added` stays, #364): #945 (half built) · #946 · #947 · #948 (ruled
>   penned, ADR-0091) · #949 · #950 · #951 · #952 · #953 · #957 (a decision) · #959 · #960 · #961 · #962; RUNBOOK §18
>   half run 2026-11-03 (filed #954, #955).
>   **3b-1** (PR #966, [ADR-0088](spec/decisions/0088-whos-here-and-a-drafts-parts.md), `db/066`; #958, #973 built):
>   #963 (slice 5) · #964 · #965 · #967 · #968 · #969 · #970 · #971 · #972 · #975 · #976 · #977 · #978.
>   **3b-2a** (PR #981, [ADR-0089](spec/decisions/0089-the-quarantine-commit-and-the-asserted-grade.md), `db/067`;
>   #974 ruled not `M > N`, #982 built): #979 (deferred) · #980 · #983.
>   **3b-2b** (PR #984, [ADR-0090](spec/decisions/0090-the-audited-discard.md), `db/068` + `db/069`): #985 · #986 ·
>   #987 · #988 · #989 · #990 · #991.
>   **3c-1** (PR #992, [ADR-0091](spec/decisions/0091-the-compound-note-and-the-addendum.md), `db/070`): #993
>   (`K = 4 > N = 3`) · #994 · #995 · #996 · #998 · #999 (a decision).
>   **3c-2** (PR #1000, [ADR-0092](spec/decisions/0092-the-vouch-and-the-sign-off.md), `db/071`): #1001 · #1002 (the
>   medication pane reads the strip while a note act is in flight; PR #1142 closed it for sign-off, Stop, Withhold,
>   Release and the allergy presses — link and unlink remain) · #1003 · #1005.
>   **3c-3b** (PR #1006, [ADR-0093](spec/decisions/0093-a-repudiated-signature-counts-as-unsigned.md)): #1007 · #1008 ·
>   #1010 · #1011 (needs a gesture design) · #1012; #918's link half stays open. Design of 3c-3:
>   [`superpowers/specs/2026-11-06-sign-in-slice-3c-3-supervision-and-pending-signatures-design.md`](superpowers/specs/2026-11-06-sign-in-slice-3c-3-supervision-and-pending-signatures-design.md).
>   **3c-3a** (PR #1013, [ADR-0094](spec/decisions/0094-supervision-and-the-mandatory-co-sign.md), `db/072`): #1015 ·
>   #1016 · #1017 · #1018. Its #1014 (two clocks in the co-sign judgement) MERGED 2026-11-15 in PR #1124
>   ([ADR-0107](spec/decisions/0107-supervision-on-the-nodes-hlc.md), spec v0.109); the restore-door follow-on **#1125**
>   MERGED 2026-11-15 in PR [#1126](https://github.com/cairn-ehr/cairn-ehr/pull/1126); its final check filed #1127 (the six
>   supervision ops are hand-copied across db/004, db/072 and db/052). Not guaranteed: a CONCURRENT peer part from a clock ahead
>   can still sort after a lift it never saw (no local clock fixes that).
>   **3c-3c** (PR #1019, [ADR-0095](spec/decisions/0095-the-person-menu.md), `db/073`): #1020 (two actors sharing a
>   staff id) · #1021 (cut 5–6× in PR #1025, a further ~18% in PR #1202; open for the obligations projection and the Pi figures) ·
>   #1022 · #1023 (incl. `funnel.js`, 473 lines since PR #1142 moved `closeChart` out) · #1024; RUNBOOK §26 also owes WebKit + real Tauri IPC.
> - **Allergies** (design [`superpowers/specs/2026-11-08-allergy-stream-design.md`](superpowers/specs/2026-11-08-allergy-stream-design.md);
>   born-sealed, **no clear `safety` signal**, #406/#401).
>   **1** (PR [#1026](https://github.com/cairn-ehr/cairn-ehr/pull/1026), [ADR-0096](spec/decisions/0096-the-allergy-list.md),
>   `db/074`): #1028 · #1029 · #1030 · #1031 · #1032 (a decision) · #1033 (a decision) · #1034 · #1035 · #1036 ·
>   #1037; RUNBOOK §27.
>   **2** (PR [#1038](https://github.com/cairn-ehr/cairn-ehr/pull/1038), [ADR-0097](spec/decisions/0097-allergy-overlays-and-differing-accounts.md),
>   `db/075`; #1027 built): #1039 · #1040 · #1041 · #1042 · #1043 · #1044 · #1045 · #1046 (a decision) · #1047 · #1048 ·
>   #1049 · #1050 · #1051; RUNBOOK §28.
>   **3** (PR [#1052](https://github.com/cairn-ehr/cairn-ehr/pull/1052), [ADR-0098](spec/decisions/0098-allergy-coding-and-the-medication-check.md),
>   `db/076`, the one file that reads drugref): #1055 (drugref's cephalosporin rule — `no-match` is not "safe") ·
>   #1056 · #1058 · #1060 (a reconciled group with an uncoded member can read clean) · #1061 (a mild mark hides an
>   unverified severe allergen — ruling needed) · #1062 · #1063 · #1064; #1053, #1054, #1057, #1059 closed, #1065 →
>   charting 3; RUNBOOK §29 (copy `drugref_allergy` from :5532 — `drugref_profiles` has no groups).
> - **Charting a medication** (design [`superpowers/specs/2026-11-10-charting-a-medication-design.md`](superpowers/specs/2026-11-10-charting-a-medication-design.md);
>   "prescribe" means CHARTED, ADR-0099 decision 1; its three PRs are done).
>   **1a** (PR [#1066](https://github.com/cairn-ehr/cairn-ehr/pull/1066), [ADR-0099](spec/decisions/0099-charting-a-medication.md),
>   `db/077`; the override is general `warning_override {reason, against: [{source, ref}]}`): #1067 · #1068 · #1070 ·
>   #1071 · #1074 (**CI flake**: a schema-replay `40P01` between test binaries despite `test_serial_guard` — a red floor
>   job with that signature is it) · #1075 · #1076 · #1077; #1069 → slice 2, #1072 → batch charting, #1073 → slice 3;
>   RUNBOOK §30.
>   **1b** (PR [#1086](https://github.com/cairn-ehr/cairn-ehr/pull/1086), [ADR-0101](spec/decisions/0101-the-same-drug-delabel-offer.md),
>   the same-drug de-label offer): #1084 · #1085 · #1087; RUNBOOK §32. Maintainer 2026-11-13: the de-label row
>   pre-fills today's date only on an *Already taking* line ("tolerated today" is untrue on a *Start* line).
>   **2** (PR [#1106](https://github.com/cairn-ehr/cairn-ehr/pull/1106), [ADR-0105](spec/decisions/0105-a-stat-dose-ordered-then-given.md),
>   `db/082`, a stat dose ordered then given; rulings Q1–Q4 in the ADR): #1107 · #1108 · #1109 · #1110 · #1111 · #1112 ·
>   #1113 · #1114 · #1115 · #1116 · #1117 · #1118 · #1119 · #1120; RUNBOOK §36.
>   **3** (PR [#1121](https://github.com/cairn-ehr/cairn-ehr/pull/1121), [ADR-0106](spec/decisions/0106-drug-names-in-the-pick.md),
>   drug names in the pick; rulings R1–R3): #1122 · #1123; PBS forms (#1081) and brand → combination (drugref#244) wait
>   on data drugref does not have; RUNBOOK §37 (copy `drugref_synonyms`, not `drugref_allergy`).
> - **Batch charting, #1072** (design [`superpowers/specs/2026-11-11-batch-charting-1072-design.md`](superpowers/specs/2026-11-11-batch-charting-1072-design.md)).
>   **1** (PRs [#1078](https://github.com/cairn-ehr/cairn-ehr/pull/1078) + [#1083](https://github.com/cairn-ehr/cairn-ehr/pull/1083),
>   [ADR-0100](spec/decisions/0100-charting-a-list-under-one-signature.md), `db/078`): #1081 (a decision) · #1082 (a
>   decision); RUNBOOK §31.
>   **2a** (PR [#1088](https://github.com/cairn-ehr/cairn-ehr/pull/1088), [ADR-0102](spec/decisions/0102-set-aside-versions-and-the-source-of-a-line.md),
>   `db/079`, "From:" and set-aside versions): #1089 · #1090 · #1091 (a decision) · #1092 · #1093 · #1094 · #1095;
>   RUNBOOK §33.
>   **2b** (PRs [#1096](https://github.com/cairn-ehr/cairn-ehr/pull/1096) + [#1098](https://github.com/cairn-ehr/cairn-ehr/pull/1098),
>   [ADR-0103](spec/decisions/0103-settling-a-set-aside-version.md), `db/080`, restore and "checked: not current"):
>   #1097 · #1099 · #1100; RUNBOOK §34. Its rulings R3–R12 are in ADR-0103 and #1098's body — **the maintainer should
>   read them**.
>   **3** (PR [#1101](https://github.com/cairn-ehr/cairn-ehr/pull/1101), [ADR-0104](spec/decisions/0104-the-warning-threshold.md),
>   `db/081`, the warning threshold, `cairn-node medication-set-warning-threshold`; rulings Q1–Q3): #1102 · #1103 ·
>   #1104 · #1105; RUNBOOK §35.
>
> **#898 + #899 MERGED in PR [#911](https://github.com/cairn-ehr/cairn-ehr/pull/911)** (2026-11-01,
> [ADR-0084](spec/decisions/0084-the-window-never-holds-the-owners-keys.md), `db/062`): the window's own login
> (`cairn_window`), no schema load, no release over an over-powered login; `cairn-node provision-window-role` is the
> one owner step for install AND upgrade and refuses any `trust` rule. **⚠️ RUNBOOK §0:** the measurement cluster is
> `scram-sha-256`, and every window launch uses `$WINDOW_CONN`. Since ADR-0110 a remote database is "local, or
> pinned".
>
> > [!WARNING]
> > **NOT YET GUARANTEED — gates on any pilot:** until **#909** slice B (merged, PR #1163, ADR-0110) ships to a site, which waits
> > on the genesis ceremony (#1182; slice C is merged), or slice 5 (every terminal its own node) lands, a facility has ONE usable terminal: the
> > one on the database's machine. (#912, no routine re-adjudication, is fixed: `cairn-sync run` runs the pass,
> > PR [#1195](https://github.com/cairn-ehr/cairn-ehr/pull/1195).) **#910**: a
> > Cairn-installed Postgres (brainstorm first). From PR #911's second review: **#914** (say "cannot sign" at launch, not at the first signature) · **#915** (the posture check's routes are a hand-kept list) · **#916** (small robustness residuals); #913 was fixed in the PR. **Slice 5's design must answer** (design §4; and since 2026-11-04 how a draft reaches the facility's other terminal-nodes, partitioned case included — drafts never sync, **#963**): synced sealed blobs on a
> > stolen terminal disk can be guessed offline, and the attempt counter is per node. Open from slice 1: **#900**
> > (a superuser key could sign a clinical event) · **#901** (bound stored Argon2 parameters) · **#902** (handle case) ·
> > **#903** (another's guesses can hold a member at the 300 s cap — a decision) · **#904** (an unreadable blob counts
> > as a wrong guess; `cairn_pgx` 0.5.0) · **#905** (CI never runs `cairn-gui-tauri`'s DB-gated tests — run them
> > locally) · **#906** · **#907** · **#908** (a `cairn_pgx` reinstall re-grants `cairn_vault_unseal` to PUBLIC unseen).
> > Human-key `&SigningKey` parameters slice 5 must move onto the seam: `identify.rs:83`, `apply_proposal.rs:94`.
> > **Local `cairn_pgx` reinstall on this Mac:** patch the dylib with `scripts/macos-patch-pgx-dylib.py` (CI unaffected).
> > **Key-hold terminals:** a released key is held only under the claim of nobody or of its own person (#1128 — before
> > it, a key typed by someone else signed the named person's later presses). The prefilled ID still turns a
> > passer-by's passphrase into a counted try against the person named; since #1138 the refusal names that ID (the
> > back-off itself is #903).

> [!NOTE]
> **Synthetic cohort + synthetic patients (#1214, #1219; NOT part of the GUI milestone).**
> `scripts/import_synthetic_cohort.py` loads a SyntheticHealthData `cohort.sqlite` (patients, medicines, sex,
> address, ethnicity) through `cairn-node`'s own verbs; its header is the runbook. 300 patients load as 300
> **synthetic** charts in ~0.2 s each, a re-run writes nothing; a scripted load needs `--register-past-candidates`
> (the funnel showed existing charts for 34 of 300). No door yet: #1206 (an author not enrolled here) · #1208
> (results) · #1209 (problem list) · #1210 (received documents) · #1211 (the window's fields, a read-back verb, an
> AU address profile; slice 1, `patient-demographics`, is built) · #1212 (notes/allergies outside the window, bulk
> registration) · #1213 (ADR-0035 entities) · #1216 (the clinical verbs run only as the database owner). #1217 is
> fixed (`cairn-sync init` still has no UTF8 check). Generator limits: SyntheticHealthData #18–#20.
>
> **Synthetic patients ([ADR-0115](spec/decisions/0115-a-patient-is-marked-synthetic-at-registration.md), built
> 2026-11-28/29, PRs #1222–#1256, `db/088` + `db/090`, generation and window floor 90).** The PATIENT is marked at
> registration, fixed for the chart's life; nothing is barred from sync (`cairn-sync serve` ships clinical events to
> ANY puller — do not rebuild a design on "only admitted peers are served", read
> `an_unadmitted_puller_replicates_events_but_gains_no_custody` first; ADR-0114 died of that premise, #1207/#1220
> withdrawn). `cairn_chart_synthetic` answers synthetic / real / unknown; the floor refuses a link across the line;
> the matcher never proposes across it (`pipeline/synthetic_line.py`, split BEFORE the block cap) and db/088 refuses
> such a proposal row; the window shows a band, marks every row naming the patient (`ChartIdentity.kind`,
> `ChartFacts.kind`; `patient_name_inventory_tests.rs` fails a new unclassified `display_name` read) and has
> **Register a training patient**; the CLI marks `patient-search`/`-register` rows and the one-patient commands;
> `medication-list --json` carries `.patient_kind`; `register-john-doe --synthetic` is CLI only (the terminal service
> has no John Doe door). **Accepted as not guaranteed:** an older build shows a synthetic chart as real; charts the
> importer loaded before the mark are unmarked; a wrong mark has no repair until reattribution is built.
>
> **Reattribution (§5.5) — slices 2, 3, 4a and 4b BUILT; ⇒ NEXT on this thread: slice 5 (the window), DESIGNED,
> NOT BUILT: draft PR #1291, branch `reattribution/slice-5a-window-notes`, design
> [`superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md`](superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md),
> APPROVED 2026-12-02; 5a's plan is `superpowers/plans/2026-12-02-reattribution-slice-5a-window-notes.md`
> (seven tasks, none started).** Three PRs: 5a a note moves from the window with its marks, 5b the
> countersigner's tray, 5c allergy and medication lines. Decided 2026-12-02: the destination is picked from this
> sitting's charts or a search. Found: a move strands an open "add to this note" draft (db/064 rule 6a; the CLI
> since slice 2; 5a refuses it at the local door). **Next: build 5a, Task 1 first.** **Slice 4b**
> (2026-12-02, **PR #1280**, `db/096` with db/031, db/034, db/048, db/091, db/094, db/095 in place, **generation 96,
> window floor 90**, [ADR-0122](spec/decisions/0122-a-medication-line-moves-as-its-restore-lineage.md), spec v0.124):
> a medication line moves by `cairn-node reattribute <any event of it>`. A line is every thread joined by a restore
> on the chart, with its set-aside versions and their checks (db/096's own two-way walk; db/080's lineage is
> one-sided when two versions share an id, **#1281**). A line reconciled with a line outside the move is refused
> until separated (**#1282**: move a group whole, slice 6). A line holding a standing given dose needs a
> countersignature and moves only when the move states `dose_received_by: destination` (`--dose-received-by`;
> `source` and `unknown` are refused, with the remedy); both rules run at filing and at countersign, at this node's
> doors only. A sign-off signed under another chart reads out of date; the sealed-medication count follows the
> event; db/031's #192 refusal now says "only a reattribution moves a line". **The maintainer should read the
> plan's seven calls** (`superpowers/plans/2026-12-02-reattribution-slice-4b-medication.md`, top), the first above
> all: the unit is the restore lineage, not one thread as the design's words had it. **Slice 4a** (PR #1275,
> `db/095`, [ADR-0121](spec/decisions/0121-a-statement-is-one-definition-and-one-chart.md)): an allergy line, a "no
> known allergies" statement and a demographic entry move; `cairn_statement_of` is the ONE definition of a whole
> statement, scoped to the named event's chart now; a demographic move always needs a countersignature (**#1276**);
> a callsign and a struck name are refused at this node's doors; the re-fold queues the duplicate check. **Slice 2**
> (PR #1261, `db/091`, [ADR-0118](spec/decisions/0118-reattribution-moves-whole-statements-by-overlay.md)): a note
> moves whole by overlay (`event_reattribution` and `cairn_event_as_projected` live in **db/005**; every invocation
> site routes through it; the applier re-folds on every application; direct `event_log` readers are counted per
> file, `event_chart_readers.rs`). **Slice 3** (PR #1264, `db/092`–`db/094`,
> [ADR-0120](spec/decisions/0120-the-countersigner-capability-and-withdraw.md); Tier 3 is one countersignature,
> [ADR-0119](spec/decisions/0119-reattribution-tier-3-is-the-two-person-rule.md)): the countersigner's standing is
> a granted capability (never a word in `role`, #1203's lesson); a `needs` 1 move is pending until countersigned;
> the mover or a holder can withdraw it, and a withdraw always wins over a countersign. CLI: `reattribute`,
> `reattribution-countersign`, `-withdraw`, `-pending`; no window gesture yet. Rules: the slice 4b, 4a, 3 and 2
> blocks in `developers/durable-rules.md`. **Next:** **5** (the window: gesture, tray, *under-review* marks, the
> countersigner's view of `dose_received_by`, **#1284**; owes the §1.2 measurements, ≤ 10 s to move, ≤ 15 s from the
> tray to a countersign), then **6** (the wrong-mark repair, with #1282). **Open from 4b:** #1281 · #1282 (also
> `M > N`: two reconciled lines take 4 acts against paper's 3) · **#1283** (a de-label accepted because of a
> misfiled medication stays on the source chart's allergy) · #1284 · **#1285** (the CLI prints a peer's reason and
> `dose_received_by` unescaped; the window must not) · **#1286** (the chart shows a dose struck by a strike filed
> under another line; the move door does not) · #1116 (commented: a peer's give with no time moves unasked) ·
> **#1287** (test and comment residue from the reviews) · **#1288** (a later move's re-fold drops a late coding
> from a moved line, silently; read, not yet reproduced) · #1289 (a version a peer moved alone cuts a restored
> line in two) · #1290 (unreadable members a move leaves behind are counted by no door).
> Not guaranteed (ADR-0122): `dose_received_by` is the mover's statement, checked only by the second signature; a
> peer's move is admitted as stated (a reconciled line then spans two charts, flagged only); a medication event
> this node cannot read stays behind; a generation-95 node's own door cannot move a line and its tier has no
> given-dose reason. **Open from 4a:** #1276 · **#1277** (`cairn_refold_charts` cannot use the chart index) ·
> **#1269** (parts left behind) · **#1278** (the statement walks scan whole tables) · **#1279** (split
> `reattribution_countersign_door.rs`, 563 lines). **Open from 3:** #1265 (a generation-91 node applies a `needs` 1
> move at once) · #1266 · #1267 · #1268 · #1270 (a late withdraw silently undoes a countersigned move) · #1271 (a
> ruling) · #1272 · #1273 · #1274 · #168, #1194, #1127 (commented). **From 2:** #1262, #1263, #1258. **Not
> tested:** the safety and attachment-flag lists and the shred's tombstone filing. Owed by a human: RUNBOOK §42 (the
> synthetic band's measurement).

> [!NOTE]
> **Merged 2026-10-18 → 10-31** (PRs #802 → #895; ROADMAP has each, durable-rules their blocks; ADR-0081, ADR-0082).
> Still open from them: **#858** · **#850** · **#837** · **#825** · **#185** · **#870** · **#871** · **#866** ·
> **#867** · **#891** (brainstorm first) · **#894** (satellite rig) · **#862** (`run-db-gated-tests.sh` with
> `CAIRN_TEST_PG*` but no `PGPORT` runs its SQL step against
> :5432 — pass `PGHOST=127.0.0.1 PGPORT=5532`). The repair path (#679 · #680 · #681)
> is built through R7. Design `docs/superpowers/specs/2026-09-27-duplicate-repair-path-679-680-681-design.md`; R4's
> runbook `docs/developers/running-the-duplicate-check.md`; human passes RUNBOOK §11–§14. spec **v0.84** (newest
> ADR-0082). DOB-near-miss follow-ups: #759 · #760 · #762 · #764 · #765 · #766. Trap: a new blocking key can generate
> a pair an older test asserts absent — fix the fixture date, never the assertion.
>
> **⇒ NEXT, in order:**
> 0. Check `gh pr list` before trusting this list (house rule 8).
> 1. **Gating any pilot: the 2026-11-28 whole-project review**
>    ([`code_reviews/2026-11-28-whole-project-review.md`](code_reviews/2026-11-28-whole-project-review.md), PR #1242).
>    Critical: **#1226** (wrong-chart entry: a misfiled note, allergy line, demographic entry or medication line
>    moves, slices 2 to 4b, PRs #1261, #1264, #1275, #1280, by the CLI only until slice 5; a note wrong for every
>    patient still cannot be retracted). #1227 FIXED (ADR-0117, `db/089`; **a worker login needs
>    `GRANT cairn_matcher`**; filed #1250, auto-apply enrols an unseen matcher version). #1230 FIXED (db/034 in place;
>    its author half is **#1254**, a decision). Important, open: **#1228** (a same-generation older binary undoes an
>    in-place floor fix) · **#1229** (lock-then-read doors trust the caller's isolation; extends #1196) · **#1231**,
>    **#1232** (allergy uncertainty: decisions) · **#1233** (twin never checked against body) · **#1234** (revoke vs a
>    LAN-listening Postgres) · **#1235**, **#1236** (a terminal cannot reach its own fix) · **#1237**, **#1238**
>    (decisions) · **#1239** (a peer's human-signed events are penned) · **#1240**; minors **#1241** (item 1 done for
>    `cairn_window` only); #905 widened (~27 files). The decided small or medium fixes (**#1229**, #1228, #1234,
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
>    2027-02-18 (**#1160**, migrate off chrono); **#389**'s glib ignore runs to the same date (gtk 0.19 +
>    webkit2gtk 3 exist on glib 0.22; no tauri uses them yet).
> 5. **Otherwise:** sign-in **slice 4** (the emergency key, design §5.6, brainstorm first); **#1021**'s obligations
>    projection and Pi figures (the Pi refused this Mac's SSH key 2026-11-27); #965, #964 (design §10 findings 4–5;
>    3 is deferred, #979). Slice 3's design:
>    [`superpowers/specs/2026-11-03-sign-in-slice-3-notes-drafts-and-whos-here-design.md`](superpowers/specs/2026-11-03-sign-in-slice-3-notes-drafts-and-whos-here-design.md).
> 6. **Owed by a human:** switch the measurement cluster to `scram-sha-256` before the next RUNBOOK run (§0); RUNBOOK
>    **§14** (c)/(d), **§15** (#838, #861's check) and **§16–§41**, each section naming its budgets (the newest: §38
>    the terminal service, §39 the gateway on two machines, §40 the rollout, §41 a terminal following its node on a
>    Pi, §42 the synthetic band). **#894** needs the satellite rig; #891 a brainstorm first. **Decisions owed:**
>    #870 · #871 · #866 · #867 · #825 · #850 · #837 item 3 · #834. Also #858; an idempotent registration re-send
>    (#807, #649); #728 (the Pi re-measure). #699 stays open until the maintainer closes it.
> 7. **Decided in the #797 brainstorm (2026-10-17):** #803 (slice A PR #831, slice B PR #838, both merged; follow-ups #833 ward-level
>    list, #834 no marker for an undecryptable event) → **#804** (on link, show only where the two charts' medication
>    lists DIFFER, with continue / discontinue / withhold per line; needs #803 and **#690**). From #797's reviews:
>    **#812** (window type/test tightening) · **#808** (two outcome-line races) · **#809** (window tech debt).
>    **Open repair-path issues:** #712's items 1, 2, 4, 5 · from R7 **#790** · **#791** (both decisions) ·
>    from R6 **#784** · **#785** · from R5b **#750** · **#751** · **#753** · **#755** · **#756** · **#757** · from R5a
>    **#738** · **#739** · **#746** (a decision) · **#747** · #722 · from R4 **#730** (a decision) · **#731** ·
>    **#734**. Earlier: **#709** · **#710** · **#712** · **#714** · **#715** · **#718** · **#719** · **#720** ·
>    **#699** · **#703** · **#705** · **#706** · from R1: #690 (a decision) · #691 · #692 · #693 · #694 · #695 · #696;
>    #333, #220 and #335 gained comments.
> 8. **Human acts still owed** — see *Four things still owed* below; the repair path adds a **linked chart's open**,
>    **runbook §10's unlink** (≤ 15 s), the **live Tauri-IPC + VoiceOver pass on a linked pair** (the #699 (a) third-chart
>    unlink, a doubted pair's withheld lines, R3's person row), **RUNBOOK §11** (R5a: Review → judgement ≤ 20 s; a chart
>    open with the banner ≤ the single-chart open; the banner's VoiceOver checks), **RUNBOOK §12** (R5b: tray →
>    judgement ≤ 25 s, tray closed and open; the find ≤ 5 s with the tray OPEN; the tray's VoiceOver/keyboard checks),
>    **RUNBOOK §13** (R6: confirm a doubted link and re-link a bridged separation ≤ 15 s each; the front door's doubted
>    row; VoiceOver/keyboard — `TEMPLATE.md` has no §13 section yet), and R4's **running a supervised worker** on a real
>    node per the runbook (launchd/systemd; one worker per node; its role's `statement_timeout` ≥ 30 s).
> 9. **#620**, the only open item that can still change the wire (brainstorm first). Then **#769**, **#652 + #655**,
>    the advisory-tier **#640**, **#641**, and **#683–#686** (#685 needs the maintainer's permission to clear
>    `cairn_test`'s fixtures).
>
> **⇒ DURABLE RULES — READ BEFORE TOUCHING THE CODE THEY NAME:**
> [`developers/durable-rules.md`](developers/durable-rules.md) carries every slice's "do not undo" block (#1219/#1226 reattribution slices 4b, 4a, 3 and 2, #1230, #1227, #1021, #912 + #1175, #909 slice C2, #909 slice C1, #909 slice B, #909 slice A, #1138, charting 3, charting 2, batch charting 3, 2b, 2a, batch charting 1, charting 1b, charting 1a, allergy 3, allergy 2, allergy 1, sign-in 3c-3c, 3c-3a, 3c-3b, 3c-2, 3c-1, 3b-2b, 3b-2a, 3b-1, 3a, 2, 1, #898/#899, #745·#752·#740, R7, R6, R5b,
> R5a, #725, R4, R3, R1b, R2a, R2b-1, R2b-2, R1, the funnel) and the **eighteen traps**, each with its pin and its
> tempting wrong fix. A slice that adds rules adds its block there, not here.
>
> **Open from the funnel run:** #355 · #645 · #647 · #649 · #650 · #652 · #655 · #656 · #657 (multi-event rollback
> untested in both trees) · #658 · #662 · #663 · #664 · #665 · #666 · #667 · #668 · #669 · #670 · #672 (identifier
> entry) · #673 (the header shows age, not DOB) · #676 (the clerk reads `operator_chain` text) · #682 (an NFD trailing
> accent is lost — fixed in PR #776) · #683 · #684 (`1980-3-7` misses `1980-03-07` in db/046's DOB pass — a SET gap) ·
> #685 · #686.
>
> **⇒ THE NODE PLANE AND DR ARE CLOSED OUT; NO DECIDED-AND-UNBUILT ITEM REMAINS THERE.** Newest first:
> #621 ([ADR-0074](spec/decisions/0074-a-deterministic-door-failure-is-a-refusal-not-a-fault.md)), #619
> (ADR-0073), #614 + #615 (ADR-0072), #594 (ADR-0071: `restore` exits **3 INCOMPLETE**, **1 = BLOCKED**),
> #584 (ADR-0070), ADR-0069, the §1.2 restore measurement (100 003 events in 116.7 s against 600 s;
> **#512** stays open, `M > N`), DR slices 2c/2d (ADR-0067/0068). A solo clinic can lose its disk,
> restore, **open a chart** and rehearse it unattended. The durable rules are traps 1–18 in `developers/durable-rules.md`.
> - **⚠️ Citation discipline.** Rows coming back is NOT a body opening: cite
>   `restore_reads_the_clinical_plane.rs` and `restore_cli_surface.rs::a_scripted_restore_brings_the_clinical_record_back`,
>   never `dr_clinical_guarantee_gap.rs`'s counts. **Never cite ADR-0026 decision 1's promise 2** as met: no
>   node-default key tier exists (ADR-0067).
> - **The pen-release rule (#578):** a pen row carrying a wrapped DEK is released only when custody for its event is
>   SETTLED (`cairn_release_pen_row`, db/052; `pen_rows_leave_through_one_door.rs`). #585: nothing reads Postgres
>   notices. **`verify-backup` (#567)** fails `backup SHORT` only on evidence; operators run it AFTER `backup`.
>   Residuals #551 · #589 · #590 · #591 · #592 (#553 fixed in PR #774).
> - **#527/#562's triage note is false**; the real fix is **#575** (the minted recovery code reaches stderr). A retry
>   after a crashed restore must move the installed `<key>.unwrap` aside first (#596).
> - **Open decisions (none a patch):** #575 · #611 · #613 · #620. **Restore residuals:** #617 · #596–#599. **PR #601's
>   wave:** #605 · #606 · #607 · #609 · #610. **Node plane:** #268 · #301 (both `loop:needs-human`). **From
>   #619/#621:** #622 · #624 · #625 · #628 · #629 · #631 · #632 · #633 · #634. (Fixed by the 2026-10-12/13 cloud passes:
>   #602 · #603 · #604 · #608 · #616 · #569 · #626.) **Search:** #636 · #637
>   (the materialised token table — the right fix for the ~860 ms Pi floor, its own slice) · #639 · #640 · #641 · #643.
> - **Still broken, named rather than assumed away:** #549 · #552 · #502 item 4 · #101 items 2–3 · #583 · #586 ·
>   #587 · #556–#563 (ranges absorb issues that leave them; #536 is closed).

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
(db/048's `NOT EXISTS`) — **#245**'s first SQL counterpart, not its mirror; operator-surface §1.2 budget met (residual
**#436**). **C+D (ADR-0065)** are a custody ladder (admission → named nodes → named actors) under one invariant:
**narrowing changes the cost and noise of reading, never whether content can be REACHED** (audited break-glass at every
rung; rung-1 glass is a NETWORK act, **#498**). The node's DEK is the keyring, the floor the glass (LOCAL); custody
composes by INTERSECTION, which can EMPTY (**#499**); it narrows on `event`/`patient`, never `thread`. **C1** = rung 1
(`custody.nodes`, both doors, serve-door withholding) + audited break-glass + in-chart location signal; rung 2 is
**#496** (needs a reader identity, §5.11). Related: **#494** (ADR-0052's `event_dek` sentence vs the built table),
**#377**, **#235** (shred authorization hooks), **#236** (FTS/RAG must build on `event_clear`).
**Two §5.9 facts that outlive their slices.** `REVOKE SELECT (column)` is inert while a table-level grant stands, so
`cairn_agent` holds an explicit 23-column grant on `event_log` omitting `safety` — a new column must be granted in db/049
§8 (`safety_read_grants.rs`), and that grant is cost-raising, not a floor (**#425**, **#427**; **#432** asks whether a
node should attempt one at all). Slice-65 follow-ons: **#374**, **#378** (withdrawal rationale is clear text forever —
the UI must warn today), **#379**, **#436** (#374/#379 each need a DECISION). The `arrayref` residue is **#454**.

> [!IMPORTANT]
> **Two code traps that outlive their slices, because both look like tidy-ups.** (1) **`content_address IS NOT
> NULL` is the "did anything win" test — never `subject_kind <> 'none'`** (`none` is a legal open-vocabulary value;
> ADR-0062 E6). (2) **Unknown ranks MAX in `db/048`/`db/049`, inverting `db/040`'s `ELSE 0`.** There rank 0
> withholds reject power (safe); here it would withhold protection. ADR-0065 adds a third member that agrees for a
> DIFFERENT reason (it withholds quiet access, reachable by break-glass) — do not carry that justification into a
> site where reachability is not guaranteed.

**Four things still owed are HUMAN acts an agent cannot do:** (1) **the §1.2 stopwatch figures** — follow
[`cairn-gui/cairn-gui-tauri/results/RUNBOOK.md`](../cairn-gui/cairn-gui-tauri/results/RUNBOOK.md) into a dated
`TEMPLATE.md` copy: sections 1–7 for the med-list gestures (only the *write* half is measured, median 222 ms,
**PARTIAL**; write-cost half **#360** unwired; also a **linked chart's open**, budget ≤ the single-chart open) and
**section 8 for the front door** (find ≤ 5 s, register ≤ 20 s, live and `--mock`; db/044's `gesture_kind` CHECK still
refuses a registration timing row until widened); (2) **the accessibility pass** — a live VoiceOver run through the
runbook's checks, front door included, keyboard-only, and on a **linked pair** (the source-chart label, #691; R3's
person-row label); DOM assertions automated by **#332**; (3)+(4) **make CI jobs REQUIRED status checks** (**#444**,
admin-only — "clippy + cargo test (cairn-gui)", "cargo doc (API surface)", and `CodeQL (rust)`). **If a measurement
falls outside its budget, that is the finding — file an issue, never adjust the budget.**

**Other build candidates** (nothing blocks a choice): the **drugref term→anchor lookup** (the §9 advisory tier; closes
the coded↔uncoded case ADR-0059 decision 5 leaves open; needs a connection-model decision; `safety_class_map` its empty
seam) · **the node/actor plane's two divergences** — db/007 fail-closes on an unmappable type (**#301**), and the node
puller skips-and-advances a verifiable refusal where the clinical one pens it (**#268**); both `loop:needs-human`.

**Standing gate:** whole-project review cycles repeat periodically; no release for clinical use before repeated cycles
pass cleanly. Full passes: 2026-07-02, 2026-07-15 (#187–#217, fully closed) and **2026-11-28** (#1226–#1241, open; two
Critical). The milestone-scoped review 2026-11-15 filed #1128–#1139.

> [!TIP]
> **The tech-debt loop is stopped, and stays stopped** (maintainer decision, 2026-08-09) while a human session
> holds the main repo — they contend on one cargo lock and one `test_serial_guard` advisory lock. **A live IDE
> contends the same way** (rust-analyzer holds `target/`); use a scratch `CARGO_TARGET_DIR=/tmp/…`, never kill
> the IDE. Loop gaps **#326**, **#312**, **#322**.

---

**Session date:** 2026-12-02 (reattribution slice 5 designed, draft PR #1291, nothing built) · 2026-12-02 (reattribution slice 4b built, PR #1280: ADR-0122, `db/096`; #1281–#1290 filed, #1116 and #1269 commented) · 2026-12-01 (reattribution slice 4a built, PR #1275: ADR-0121, `db/095`; #1276, #1277 filed, #1269 commented) · 2026-12-01 (reattribution slice 3 built, PR #1264: ADR-0120, `db/092`–`db/094`; #1265–#1274 filed) · 2026-11-30 (reattribution slice 2 built, PR #1261) · 2026-11-29 (reattribution: spike 2, two rulings, ADR-0118, the slice-2 plan) · 2026-11-29 (the reattribution design, PR #1257; #1258 filed) · 2026-11-29 (#1230 fixed, db/034 in place; #1254 filed) · 2026-11-29 (#1227 fixed: ADR-0117, `db/089`, PR #1251; #1250 filed) · 2026-11-29 (#1224 ethnicity, ADR-0116, PR #1248) · 2026-11-28 (#1219 built, PRs #1222–#1256; the whole-project review, PR #1242). Earlier sessions, each with its PRs and filed issues: ROADMAP and git. ·
**Spec:** **v0.124** (newest ADR-0122, a medication line moves whole; reattribution slices 2, 3, 4a and 4b built). Each version's ADR, PR and db file: the ADR index (`spec/decisions/README.md`) and ROADMAP; [ADR-0067](spec/decisions/0067-a-restore-reads-the-clinical-plane.md) supersedes ADR-0026 decision 2's implementation wording only. · **`SCHEMA_GENERATION`:** **96**, window floor **90** (`db/096`, PR #1280; 95 `db/095`, PR #1275; 94 `db/092`–`db/094`, PR #1264; 91 `db/091`, PR #1261; 90 `db/090`, PR #1252). Each generation's file and its in-place edits: ROADMAP and git. · **Phase:** architecture
complete; **first production clinical surface RUNNING** — `cairn-node` plus a Tauri 2 window: the funnel front door (one
row per person) onto a medication chart that reads linked charts as one; a per-node matcher worker proposes duplicates,
a banner on the chart shows each one for a human to judge, a tray at the front door lists them all, and a
doubted link can be confirmed from the window; clinicians sign in per act and write, autosave and sign a progress note,
several writers to a draft, an untouched draft goes in unsigned by itself, a clinician can discard their own draft, leaving a signed record of it, and can add to a signed note, which then reads as one note with its parts; a part can be signed later, by its writer or by a supervisor's sign-off (PR #1000), and a part signed by a since-repudiated key counts as unsigned until its real writer re-signs (PR #1006); supervision is recorded, a supervisee's part needing a co-sign waits for a supervisor, and a supervisor can co-sign a supervisee's note as reviewed (PR #1013); the person named in who's here sees in one menu what waits for their signature or co-signature (PR #1019); allergies are recorded, coded and checked, and medications are charted one line at a time or as a list under one Sign (PRs #1026–#1078).

**Built so far** (orientation only; ROADMAP + ADR log + git carry the detail): demographics 1–5 · §5.2 advisory Python
matcher · §5.7 identity core C1–C5 (C5+ `reattribute`: notes, allergies, demographic entries and medication lines move, ADR-0118–0122; the window is slice 5) · §5.4 John-Doe (§5.12
push-alert open) · §5.3/§5.8 funnel (ADR-0061; precedence #345 at db/005 step 8b; ranking ADR-0075; one row per
PERSON since R3, PR #721) · `clinical.medication` 1–6b under born-sealed bodies (ADR-0052) + per-write human authorship
(ADR-0053 — grading half-live until #245) · §5.9 stream through its read surface · the text progress note `clinical.note.asserted` + its draft store (ADR-0087, slice 3a), per-writer parts (ADR-0088) the quarantine commit + `Asserted` (ADR-0089) the audited discard (ADR-0090) and the compound note + addendum (ADR-0091) and the vouch + sign-off (ADR-0092, PR #1000) · med-list node tier (read + whole-list
sign-off over a linked set, R1) · human link/unlink judgements (`chart_link`, attested-first `patient_link`, R2a) · the
compare-and-link panel (R2b-1, PR #707) + unlink from a record (R2b-2, PR #711) + a doubted set withholds every line
not on the opened chart (R1b, PR #717) · the commit-time duplicate check (`db/056`, `cairn-matcher watch`, `cairn-node
duplicate-check`; R4, PR #724; per-chart range blocking anchored, #725) · the possible-duplicate banner + "Different
people" (`db/057`; R5a, PR #735) + the front door's possible-duplicate tray (R5b, PR #749) · confirming a doubted link
from the window and a doubted row at the front door (R6, PR #777) · a "running" line on a checked chart and a note on an unverified link (R7, PR #788) · generic reprojection (ADR-0057; ADR-0070) ·
ADR-0056 admit-uninterpreted floor · **the L3 reference UI** `cairn-gui/` (standalone workspace, one-way GUI → crates;
`cairn-gui-tauri`, the iced shell FAILED a11y, spike 0004; plain JS, no npm); pane/routing/freshness state machine
tested but **not wired**.

---

## Recent sessions — what to carry forward

ROADMAP carries the per-slice narrative and every open issue number; this keeps only lessons that generalise (each
slice's own rules are its block in `developers/durable-rules.md`). **Every session since 10-16 found HANDOVER stale on
arrival** (a merged PR still "awaiting") — house rule 8's check is not optional.

### 2026-12-02 (latest) — reattribution slice 4b (PR #1280)
- **⇒ A design's unit is a claim about every act that makes a sibling.** "One medication thread" was the unit until
  a restore turned out to start a second thread. Before planning a unit, list the acts that create something
  beside it.
- **⇒ A helper's comment is a claim about what a PEER can send.** db/080's lineage is "rooted: the same tree from
  any thread" only while versions have distinct ids, and its own comment expects the other case (#1281). A walk a
  door will compare sets with must be symmetric by construction.
- **⇒ "Already" in a design is a claim; grep the function.** The design said a given dose "already" needed a
  countersignature. The tier function had no such rule, because no medication event could reach it before.
- **⇒ A sentence true before a slice can be made false by it.** "A medication_id belongs to one chart for life" was
  exactly what a clinician would read after writing to the chart a line had left. Grep refusal sentences for the
  words a slice falsifies.
- **⇒ A plan that schedules a test's rewrite for a later task leaves a red commit.** The rewrite belongs to the task
  that breaks the test. **A test green on first run is untested until mutated** paid again: every Task 2 test
  passed at once, and seven mutations showed each had teeth.
- **⇒ A safety predicate must agree with what the screen shows.** "Standing given dose" trusted any strike naming
  the dose; the chart pairs a strike only on the same chart (#1286: not yet by line). Five task reviews passed it; the
  whole-branch review, asked to trace one question through every layer, did not. **A fixture that is easier to
  build than the product's own shape hides the product's path:** every test dose was an ordinary give, while the
  only dose the product authors is a stat dose with a stop.
- **⇒ A new check at the remote door is a fork risk even when it is "only structural":** older nodes admit what
  the new one would refuse (ADR-0056). Judge a new key at this node's own doors.

### 2026-11-30 → 12-01 — reattribution slices 2, 3 and 4a (PRs #1261, #1264, #1275), condensed 2026-12-02
- **⇒ Being dispatched is being eligible** (R6): a rule that re-asked "replay-eligible?" broke db/043's promotion.
  **Under READ COMMITTED, two appliers that each read before they lock miss each other:** take the shared lock
  first and re-read under every later lock (`40001` if the set grew).
- **⇒ A plan's data format, a reviewer's failure scenario, a ruling's predicate and a refusal sentence copied from
  a plan are each a claim:** `content_address` is the `1220` multihash (read db/001's CHECK); "a clock stepped
  back" was false through every door (the real residual is #1266); R11's `attested` alone still let one person
  co-sign then move (R12); "the statement has grown since the move" was false for a peer's move that never named
  the part. Walk every path that reaches a refusal before freezing its words.
- **⇒ Define a unit relative to where it is NOW,** and make a set-returning definition contain its own argument: a
  "whole statement" read across both charts made a split statement unmovable for good.
- **⇒ Never put an overlay sub-select in an `OR`** (the planner does not pull it up: gather candidates first, UNION
  in a MATERIALIZED CTE; #1277 is slice 2's instance, still open). **A lock pinned by a race test can be shadowed
  by an incidental one** (`hlc_state`). **An HLC is not a clock:** a policy window reads `recorded_at` against
  `clock_timestamp()`.
- **⇒ "Read the effective chart" is not uniformly right** (a sensitivity grade is filed where the event sat); ask
  per reader what its chart MEANS. **A whole-row reference is a grant on every column.** **A peer's move is
  admitted as stated,** so a "never moves" rule lives where the overlay is READ, not at a door. A repo-root
  `.cargo/config.toml` changes all three trees and CI (R10); `git add` aborts whole on one bad pathspec.

### 2026-11-29 — spike 2 + ADR-0118 (PR #1260), #1230 (PR #1255), #1227 (PR #1251), #1224 (PRs #1246, #1248), condensed 2026-11-30
- **⇒ A mechanism test green on its first run is untested until mutated**; a heal over rows an applier already holds
  proves nothing (heal a FIRST projection). Fixtures truncate `event_log` but not every projection: rebuild your own
  baseline. `cairn_reproject` replays types in `event_type` order. Undo an experiment by restoring the backup, never
  by an inverse substitution.
- **⇒ A view the window reads cannot gain a column cheaply** (#1230): keep the safety verdict in its existing boolean
  and ask the same function again for the words. ADR-0093's "only the real person re-signs" is about authorship; a
  list sign-off is a review anyone may give afresh.
- **⇒ A column grant on a state column is a state machine handed to the client** (#1227: a definer door reading the
  attested judgement from the same transaction, `xmin = pg_current_xact_id()`); `SELECT … FOR UPDATE` needs UPDATE
  privilege. A test that loads its own migration hides a missing loader registration: run `--lib` early
  (`full_schema_list_carries_the_repo_generation`). Never `cp -c -R target` (>133 GB).
- **⇒ Check the branch before every commit** (#1246 merged mid-session; four commits went to `origin/main` unreviewed,
  fixed in #1248). **"Patient-stated authoritative" in prose is not an ordering** (#1245: db/013 ranks by recency);
  check the SQL before reusing a field's rule.

### 2026-11-28 — the whole-project review (PR #1242)
- **⇒ An inherited role is a grant nobody reviewed.** `GRANT cairn_agent TO cairn_window` (db/062) carried the
  matcher's table writes to every terminal; the door-surface guard lists only EXECUTE and SELECT, so it could not
  see it (#1227, #1241 item 1). When a role inherits another, list the parent's write grants.
- **⇒ A rule built for one stream is owed by its siblings.** Repudiation (ADR-0093) reached notes and allergies, not
  medications (#1230). Grep every stream when one gains a rule.
- **⇒ A deferral without an issue number is invisible.** Reattribute sat in ROADMAP as "waits on a note surface"
  for a month after that surface existed (#1226).

### 2026-11-24 → 11-27 — #909 C1/C2, #912 + #1175, #1021's levers, identifier spelling (condensed 2026-11-29)
- **⇒ A free-text key compared as exact text is a silent safety switch** (#1203, ADR-0113): the hard veto keys on
  `system`; convention now lowercase, region last (`medicare-au`, `nhi-nz`, `nhs-number-gb`).
- **⇒ Measure a lever before building it** (#1021, PR #1202: the cost was db/065's attester door, a lever nobody
  listed). **A door the window calls lands in a NEW file** (ADR-0111 d2; CONTRIBUTING's checklist; nothing tests
  it). The rig loads no schema; a fresh database needs `CREATE EXTENSION cairn_pgx` before `cairn-node init`.
- **⇒ Before granting a definer to a runtime role, list ALL the session state it trusts** (#912: grep
  `current_setting('cairn.` across the gates it reaches, and count the isolation level; #1196). **Moving a call out
  from under a lock moves the lock's guarantees too.**
- **⇒ A root process reads what an unprivileged one wrote as hostile** (`O_NOFOLLOW`, regular files, capped reads)
  and acts on the bytes it verified in memory (C2, PR #1181). **A "never again" keyed on an unverified field is a
  lock-out weapon** (R23); count attempts, not failures (R19); delete by the key a row was written under (R15).
- **⇒ C1 (PR #1176):** `pg_blocking_pids` is empty once a `lock_timeout` fired; read the platform crate before
  promising a path; act only on a fresh read; sample "is anything in flight" BEFORE an await; a plan-time premise
  is a claim too.

### 2026-11-15 → 11-22 — the whole-milestone review (#1128–#1139), #1138, #909 slice B (PRs #1162, #1163)
- **⇒ Per-slice reviews cannot see seams**: five passes, one question each traced through every layer, found one
  Critical and nine Important defects ~20 slice reviews had passed. When a rule tightens, the old tests that go red
  may be pinning the defect (nine allergy tests relied on #1128): name the signer first (`here_as`).
- **⇒ At a protocol door, allow-list what passes** (Postgres applies every startup key AFTER the login was vetted);
  a transient condition never wears a permanent refusal's code (57P03, never 28000); closing a socket does not stop
  a busy backend, so a revoke also cancels; a `trust` test cluster cannot reach a verb that refuses `trust` (RUNBOOK
  §39); a fixture that builds half a state can hide the defect it should catch.
- **#1138: a finding's "fix size" is a claim**, and "the floor still refuses it" must hold for every rule the
  fallback covers. Filed: #1149 (the item-7 guard sees only named doors), #1150 (the line editor's check lacks the
  note), #1151 (a wipe says no reason).

### 2026-11-11 → 11-15 — charting 2–3, batch charting 1–3, #1014/#1125 (PRs #1078 → #1126): lessons
- **Floors and projections.** A reader's fallback for old rows must be applied by every door protecting it (#1125).
  An undo that reverses a projection needs its same-transaction pairing pinned at the floor
  (`xmin = pg_current_xact_id()`) and a two-connection race test (#855's keyed advisory lock). A column inside an
  HLC-winner-gated upsert is arrival-order dependent: provenance goes in its own insert-or-nothing projection. A
  deferred trigger runs outside the strict door's `SET cairn.remote_apply`. A JSON `null` refused at the remote door
  wedges a peer.
- **Invariants.** "Never two current lines" took four review rounds (#1098): put the closure in ONE function both
  floor and window read. A test giving every member of a set one value pins none of them (#1127).
- **Words, defaults, tests.** Outcome words come from the state after the act; a default honest for one record kind
  can be a fabrication for its sibling; "follows X's pattern" can import X's limit (#1102). Build key-set fixtures
  at their richest; a CLI test can pass before the verb exists (exit 2 either way); walk a datetime-local with real
  Backspace; build into a fresh scratch `CARGO_TARGET_DIR` and connect tests as `$USER`.
- **Process.** A merged PR is checked against its PLAN's task list, never its title (#1078 merged without Task 7). A
  push reporting a new branch means the PR merged mid-session (#1096). Fact-check an ADR's sentences before review.

### 2026-11-06 → 11-08 — slices 3c-2, 3c-3b, 3c-3a, 3c-3c (PRs #1000, #1006, #1013, #1019) and #1021, condensed 2026-11-22

Each plan → SDD with a final review (3c-3c's ADR fact-check found 1 false + 8 imprecise sentences); RUNBOOK §23–§26
owed (human). #1021's rig is `examples/measure_person_menu.rs`, its figures
`crates/cairn-node/results/2026-11-08-person-menu-reads-macos-m3max.md`; `MenuRead` carries `read_at`.
- **⇒ Profile before choosing the big fix** (#1021: 88% of the cost was ~0.9 M calls of definer key doors for 40 keys,
  fixed by a CTE; prove "identical" with `EXCEPT ALL` both ways). **A time limit on what is OWED hides it; one on what
  is SHOWN is free** (a SUPERSET keep rule, each term traced to a group). **Mutation-check a superset filter, and the
  mutation tool too** (`(FALSE AND term)`, not `FALSE`). **Fact-check your own figures** (a nested total
  double-counts).
- **⇒ Two clocks in one comparison is a finding, even when each is right** (#1014). A fallback must accept what the
  floor can ADMIT; "who wrote it" has one predicate per question (`writer_actor` vs `writer_signature`); walk an
  overlay BEFORE and AFTER its repair (#1009); a test filter is a claim about which tests ran; a new act can break an
  invariant the old acts only implied (`signInFlight()`; the medication pane still is not, #1002); a Review Focus test
  must set up that focus's scenario; a plan's outcome sentence is a claim about every state.
- **⇒ A count belongs to a person: hide it the moment the claim changes**; a budget's fixture must reach the cliff;
  grep the payload before adding a field; a plan's "one exception" to a house rule is a plan defect.

### 2026-10-31 → 11-05 — sign-in slices 1 → 3c-1, condensed 2026-11-22

PRs #897 (1), #895 (#893), #911 (#898 + #899), #917 + #920 (2), #931 (3a), #966 (3b-1), #981 (3b-2a), #984 (3b-2b),
#992 (3c-1); rulings in ADR-0083–0091 and their durable-rules blocks. Slice 2's two real cases (a junior's password
sent to an inbox; a locum's Friday-night start) turned "re-key by token" into in-person enrolment. 3c-1's review
commented #994, #946, #995, #996; slice 1 filed #898–#902; #911 filed #909, #910, #912.
- **⇒ Pin WHEN a condition is evaluated, not only its TEXT** (#970); a plan's copy borrowed from a sibling gesture is
  a claim about THIS gesture (#986); bind a signature to an instant the door mints under the lock (#987); a door that
  delegates must not leave a half-made row. "Spent by a note" means by THIS transaction's note (`xmin`); blank is
  `cairn_twin_is_present`, never `btrim(…) <> ''`; an escape is a wire decision; fact-checking an ADR is a code
  review.
- **⇒ A transactional counter is no throttle against a raw-SQL client** (`BEGIN; guess; ROLLBACK;`): count where a
  rollback cannot undo, BEFORE revealing anything. Check every role the login is a MEMBER of (#898); a definer calling
  helpers by bare name runs whoever can `CREATE` in `public`; a permission walk on EMPTY data proves nothing; an
  aborted tokio-postgres task gives every pending query `Error::closed()` (#893).
- **Mechanics:** a harness background job can be SIGTERMed (exit 143): run the 2 h gate detached in a worktree pinned
  to the PR head; a second scratch DB set (`cairn_sdd/2/3` on :5532) lets DB work run beside it.

### 2026-10-04 → 10-30 — R4–R7, cloud passes, #797, the W, interrupted commits, the lost connection (PRs #724–#890)

Condensed 2026-11-07 (ROADMAP has each PR, durable-rules each slice's rules): R4–R7 (PRs #724–#788), the cloud passes
(#770–#776), #797 (PR #805; the maintainer's rule *tell the clinician only what changed from ANOTHER source since they
took the chart*), the W (#831 + #838), interrupted commits and the lost connection (PRs #813–#895). **Still open from
them:** #220 · #427 · #585 (nothing reads Postgres notices) · #712 · #718 · #738 · #755 · #756 · #757 · #778 · #784 ·
#785 · #790 · #791 · #803 · #804 · #812 (items 7–10) · #837 · #891; **decisions owed:** #613 · #628 · #649 · #780
(`casefold()`) · #825 · #850 · #866 · #867 · #870 · #871. Turkish dotless `ı` is the ADR-0014 profile's job.
- **⇒ A timeout around a tokio-postgres call does not free the connection**: abort the connection TASK and
  `pg_terminate_backend` the old backend; a timeout around a call with its own must be LONGER. A deferred trigger
  that sleeps makes COMMIT the slow statement.
- **⇒ Route a cause by TYPE end to end** (`RefusalScope::Stale` → `DataError::Stale` → `Retry::AfterReread`); a `From`
  impl makes `?` compile where it is wrong; **an outcome that MAY have written settles like a success**; a floor
  `P0001` carries no scope — re-ask it, never parse it (#855); the logical clock is not a wall clock (#803); two
  humans with the same determinants are ONE actor (#152).
- **⇒ Walk every remedy, absence or future-event sentence through every state it is shown in**; a remedy naming a
  command is a claim (run it, name the LIGHTEST, #787); count steps against the as-built window (#754); read the
  design's filter against its issue (#700); diagnose before choosing a fix (#725). **"Never over-erase" is half a
  rule** (a winner-takes-all scrub owes a re-fold; a new projection beside a one-winner one needs a second apply fn, a
  generation bump, the shred delete, BOTH registry counts). **Check a mutation APPLIED before trusting the green**;
  webview JS is pinned by `source_guard::js_fn`; a real mouse finds what `element.click()` cannot.
- **⇒ #726: a connect replays the schema only when it changed** (ADR-0080; tests call `db::force_schema_replay`).
  Also: a case-mapping change on one side of a subset invariant breaks it (#775); COMMITTED IS NOT VOUCHED (#556); a
  judgement carries what was compared (#708); an unknown outcome is its own ROOT marker (#713); a per-row lock cannot
  guard a whole-log scan (#773); an issue's fix can be wrong about MVCC (#560) or predate a guard (#608 vs #633); a
  count is not a set (#553); a lenient arm can be worse than silent (#768, #606). A title is a claim (ADR-0078); one
  in-memory truth (#786).
- **⇒ ROLLBACK HAZARD:** with `SCHEMA_GENERATION` unchanged, an OLDER binary on a database this branch loaded fails
  "cannot change return type" on db/056 — `DROP FUNCTION cairn_duplicate_check_status();` before switching back.
- **Cloud rig** (runs the FULL DB gate): micromamba + conda-forge `postgresql=18`, `cargo install cargo-pgrx --version
  =0.18.1 --locked`, `cargo pgrx init --pg18 <conda pg_config>` with an `xlocale.h` shim in `CFLAGS` and
  `BINDGEN_EXTRA_CLANG_ARGS`, `initdb` as `postgres`, `CREATE ROLE root SUPERUSER`; never pre-create `cairn_pgx` in
  `template1`; `apt-get install libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev`; `target/` ~23 GB; a new db/tests
  mirror needs `\ir _scratch_database_guard.sql`. `cargo doc -D warnings` reads `<date>` as an unclosed HTML tag; a
  test assert must never echo identity-built text (CodeQL failed #795 after merge).

### 2026-08-20 → 10-03 — restore, node plane, doors, search, funnel UI 2a–2c, #671, repair path R1–R3

Narrative: ROADMAP; its lessons now live as durable-rules traps 7–18 and in memory ("SDD evidence + ADR fact-check",
"SET ROLE fault-injection seam", "a gate is evidence only for the tree it ran against"). In short: a remedy or count
sentence is a safety claim, walked through every case; "inside the transaction" is not "serialized" (take the lock
every writer holds, CARNLK); a test that cannot see its own predicate proves nothing, so mutate to check; a new ADR
needs its `mkdocs.yml` nav line. Its issues still open: #335 · #583 · #586 · #598 · #620 · #624 · #656 · #657 · #658 ·
#703 · #712 · #718 · #719 · #720 · #722.

**⇒ OPEN ISSUES OLDER SESSIONS OPENED, INDEXED** (never drop an open number while condensing):

[#288](https://github.com/cairn-ehr/cairn-ehr/issues/288) · [#327](https://github.com/cairn-ehr/cairn-ehr/issues/327) · [#394](https://github.com/cairn-ehr/cairn-ehr/issues/394) · [#402](https://github.com/cairn-ehr/cairn-ehr/issues/402) · [#406](https://github.com/cairn-ehr/cairn-ehr/issues/406) · [#407](https://github.com/cairn-ehr/cairn-ehr/issues/407) · [#408](https://github.com/cairn-ehr/cairn-ehr/issues/408) · [#409](https://github.com/cairn-ehr/cairn-ehr/issues/409) · [#413](https://github.com/cairn-ehr/cairn-ehr/issues/413) · [#420](https://github.com/cairn-ehr/cairn-ehr/issues/420) · [#422](https://github.com/cairn-ehr/cairn-ehr/issues/422) · [#428](https://github.com/cairn-ehr/cairn-ehr/issues/428) · [#430](https://github.com/cairn-ehr/cairn-ehr/issues/430) · [#431](https://github.com/cairn-ehr/cairn-ehr/issues/431) · [#447](https://github.com/cairn-ehr/cairn-ehr/issues/447) · [#458](https://github.com/cairn-ehr/cairn-ehr/issues/458) · [#463](https://github.com/cairn-ehr/cairn-ehr/issues/463) · [#464](https://github.com/cairn-ehr/cairn-ehr/issues/464) · [#470](https://github.com/cairn-ehr/cairn-ehr/issues/470) · [#483](https://github.com/cairn-ehr/cairn-ehr/issues/483) · [#484](https://github.com/cairn-ehr/cairn-ehr/issues/484) · [#485](https://github.com/cairn-ehr/cairn-ehr/issues/485) · [#487](https://github.com/cairn-ehr/cairn-ehr/issues/487) · [#488](https://github.com/cairn-ehr/cairn-ehr/issues/488) · [#490](https://github.com/cairn-ehr/cairn-ehr/issues/490) · [#491](https://github.com/cairn-ehr/cairn-ehr/issues/491) · [#492](https://github.com/cairn-ehr/cairn-ehr/issues/492) · [#494](https://github.com/cairn-ehr/cairn-ehr/issues/494) · [#504](https://github.com/cairn-ehr/cairn-ehr/issues/504) · [#505](https://github.com/cairn-ehr/cairn-ehr/issues/505) · [#506](https://github.com/cairn-ehr/cairn-ehr/issues/506) · [#507](https://github.com/cairn-ehr/cairn-ehr/issues/507) · [#508](https://github.com/cairn-ehr/cairn-ehr/issues/508) · [#509](https://github.com/cairn-ehr/cairn-ehr/issues/509) · [#513](https://github.com/cairn-ehr/cairn-ehr/issues/513) · [#518](https://github.com/cairn-ehr/cairn-ehr/issues/518) · [#521](https://github.com/cairn-ehr/cairn-ehr/issues/521) · [#522](https://github.com/cairn-ehr/cairn-ehr/issues/522) · [#529](https://github.com/cairn-ehr/cairn-ehr/issues/529) · [#530](https://github.com/cairn-ehr/cairn-ehr/issues/530) · [#543](https://github.com/cairn-ehr/cairn-ehr/issues/543) · [#545](https://github.com/cairn-ehr/cairn-ehr/issues/545) · [#557](https://github.com/cairn-ehr/cairn-ehr/issues/557) · [#558](https://github.com/cairn-ehr/cairn-ehr/issues/558) · [#559](https://github.com/cairn-ehr/cairn-ehr/issues/559) · [#560](https://github.com/cairn-ehr/cairn-ehr/issues/560) · [#561](https://github.com/cairn-ehr/cairn-ehr/issues/561)

---

## Read these first (the durable state)

CLAUDE.md carries the document hierarchy in full; this adds only what it does not.
**`docs/developers/durable-rules.md`** — the per-slice rules and the numbered trap list every session must hold (moved out
of this file in R7; a new rule or trap goes there, never here). **`docs/spikes/`** — 0001 (walking
skeleton — Bet A ✓ → ADR-0015; Bet B ✓ twice); 0002 (advisory-actor, C1–C5 ✓ → ADR-0029/0030); 0003 (Postgres on
Android, G0–G3 ✓); 0004 (iced UI — FAIL on a11y → Tauri 2). **`docs/case-studies/0001`**: 16 GP-software failure modes,
all absorbed, **0 new architecture**. **`docs/ecosystem/`** 0001, 0003 · **`docs/principles/`** — mission/governance.
Code workspace: `/crates` (`cairn-db-keepalive`, `cairn-event`, `cairn-keystore`, `cairn-medium`, `cairn-wire`, `cairn-sync`, `cairn-node`,
`cairn-medication-view`, `cairn-patient-search`), `/extensions` (`cairn_pgx`), `/db`, `/cairn-gui` (separate workspace);
`poc/` is frozen historical spikes. **Where the build is:**

- **First federating node** (ADR-0017) — `cairn-node`: Ed25519 keystore, pairing/`peers`/`unpeer`, mTLS pinned to the
  trust set, set-union `node_event` sync, `db/007`'s doors with a deny-all admission gate, genesis-stable `node_id`.
  Custody travels, the clinical event log reaches the medium, and a restore reads it back (ADR-0067); optional escrow
  rungs (Shamir/QR/TPM) remain. **Dual-identifier discipline** (ADR-0031): the canonical plane (UUIDv7 + multihash) is
  the only identifier on the wire; the projection plane may intern node-local `bigint` surrogates (`db/008`).
- **Test rig:** DB-gated tests need local PG18 + `cairn_pgx`, self-serializing via a Postgres advisory lock
  (`db::test_serial_guard`). **Advisory locks are scoped PER DATABASE** (#467; ~124 comments still say otherwise,
  **#476**), so every caller takes the guard against `CAIRN_TEST_PG`. The tech-debt loop (`/techdebt-loop`,
  `/techdebt-next`) is STOPPED (above).

---

## Open threads — pick one (today's-work menu)

**Desk-doable now (no external dependency):**
- **⇒ Eval 0005 follow-ups (CockroachDB lessons), accepted 2026-11-03 — epic [#933](https://github.com/cairn-ehr/cairn-ehr/issues/933).**
  Order: the **syncnemesis** convergence harness first ([#934](https://github.com/cairn-ehr/cairn-ehr/issues/934),
  plan `superpowers/plans/2026-11-03-syncnemesis-harness.md`, slices S0–S6), then **F1**
  ([#935](https://github.com/cairn-ehr/cairn-ehr/issues/935)): the HLC drift ceiling trusts the local clock, so a node
  running behind refuses honest node-plane events (revocations included), mints corrections below their targets,
  aborts a DR restore onto a box whose clock is behind (db/009), and, more than 24 h behind its own HLC, refuses its
  *own* clinical writes (db/005; PR #932's review, #935's consequence 4 and option D, a local-door rule, since an
  offline node has no peers to ask). **Decision owed before S4 step 2 (plan D7, options A/B/C; B recommended):** where
  the per-node clock skew lives (a redefined `cairn_wall_ms()` does not survive `cairn-sync`'s replay, and the #726
  replay-skip does not fit one `node_schema` stamp shared by two loaders). ADR threads #937–#939; engineering #936,
  #940–#943.
- **⇒ The repair path: the open repair-path issues** — see ⇒ NEXT.
- **⇒ DR — closed and rehearsable end to end.** Not there, though a reader expects it: **2d does NOT drive
  `cairn-sync`'s puller through `MediumTransport`**; **the per-peer quarantine quota does not apply to a
  restore-originated pen** (`restore_pen_is_uncapped.rs`). Filed by the chain, beyond ⇒ NEXT's node-plane list: #525 ·
  #541 (no CI job compiles `cairn_pgx`'s `pg_test`) · #531/#329 (decompose `cairn-sync/src/main.rs` — maintainer picks
  one) · #532 · #534 · #535 · #537 · #538 · #624–#626. (Ranges absorb issues that leave them: re-check against GitHub.)
- **§5.9 parts C/D** (#232) — above.
- **`clinical.medication` — slices 1–6b DONE, read over a linked set since R1.** Next: #690 (reconciling across linked
  charts), the **drugref term→anchor lookup**, fuzzy/automatic reconciliation + a Tier-A dictionary, structured
  sig/frequency, correcting a dose event's effective date. Cross-cutting debt **#185**. Spine: `db/031`–`db/035`,
  `db/041`, `db/042`, `db/054`. **No allergy stream exists yet** — the repair path's "active medications" becomes
  "allergies and active medications" when one does.
- **Demographics / matcher / identity — next slices** (`db/010`–`db/030` + `cairn-event::demographics`). B3-driven: gold
  set, locale packs, hub-tier duplicate sweep (R4 is its per-node sibling), proposal retraction. Identity: C5+
  `reattribute` slices 5 (the window), 6; §5.12 push-alert. Deferred **#168**, **#287**; rest in ROADMAP.
- **⇒ Test env — `scripts/run-db-gated-tests.sh` is the ONE command for the local gate**, the only one catching all
  three demonstrated hiding modes (fail-fast · a piped exit status · a cross-crate suite `-p <crate>` never builds).
  **The CLUSTER is discovered** (`scripts/pg-target.sh`, PG ≥ 18; set `PGPORT` to name one). **Cost depends on what
  changed — measure, never budget from a figure here.** Without the three env strings the DB suites self-skip, so a
  bare run FAILS unless `CAIRN_ALLOW_DB_SKIP=1` is declared (#450). Mirrors are DESTRUCTIVE, refusing any DB lacking the
  `cairn_scratch_database` marker (#169). Matcher: `cd matcher && CAIRN_TEST_PG=… uv run --extra pipeline pytest` (uv,
  never pip; gap **#314**). `clinical_pull` flakes under a full run: `--test-threads=2`.
- **Clinical case-mining** — historically the highest-signal generative mode. Bring a real ED/hospital failure mode;
  record in [`docs/case-studies/`](case-studies/README.md). Open from Case 0001: **① re-affirmation-without-change
  currency** (#163); **② open-loop/obligation**, a projection surfaced by salience not a modal; **③ impossible-vs-uncertain**
  for the in-DB floor.
- **Landing-page polish** — a non-developer page for the generated site (`web/`).

**Blocked on hardware / external access:** **Bet B — Pi compute-cost run**
([Spike 0001 §9](spikes/0001-walking-skeleton-wan-sync-and-pi-cost.md)): PASS twice; fold the un-caveated B4 number into
ADR-0015 to drop "provisional"; **#272** (reproject bench on the Pi). **easyGP session** — port
[ADR-0020](spec/decisions/0020-active-write-thin-encounters-and-the-delete-vs-erase-distinction.md)'s deferred items with
live schema access (`rx!`/`tx!` parser + state machine; formulation/drug source + forced-manual rule table; prefetch
warming daemon); pre-read `scratch/ui-sketches/easygp-prefetch-notes.md`. **Byte-tier throughput lever** — connection
reuse / persistent streaming instead of one TCP connection per slice.

---

## Parked · Working context

- **Parked (don't re-litigate without new reason):** legal entity & jurisdiction — deferred until momentum/funding
  geography is clearer; trademark registration — principle recorded, instrument deferred.
- **CLAUDE.md carries the working context in full and is loaded every session.** Canonical docs win.
- **Governance done** ([GOVERNANCE.md](principles/GOVERNANCE.md) + root `CONTRIBUTING.md`): AGPL-3.0
  inbound=outbound, DCO, **no CLA**; mission as tie-breaker. Names/domains/packages secured.
