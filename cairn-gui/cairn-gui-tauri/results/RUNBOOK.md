# Paper-parity measurement runbook (§1.2 / [#288](https://github.com/cairn-ehr/cairn-ehr/issues/288))

**What this measures, and what it does not.** The plan's time budget — chart open → list
rendered → unsigned lines signed **≤ 15 s** for a 5-drug list, one cease **≤ 5 s** — was
*seeded, not measured*. This runbook produces the measured figure. It is one operator on one
machine: an honest data point, not a study.

**Explicitly excluded: finding the patient.** The window launches with `--patient <uuid>`
so sections 1–7 time the chart gestures alone. Every recorded run of those sections must repeat
that exclusion, because the paper counterpart — picking the right chart off a trolley — is a
real act with a real wrong-chart hazard, and a figure that quietly omits it would flatter the
architecture. **Finding the patient is measured separately, in section 8** (the §5.3/§5.8
funnel, built in slice 2c).

**The accessibility pass is a separate act.** It is a live screen-reader run (VoiceOver on
macOS, Orca on Linux, NVDA on Windows) against the same window, recorded in the same file.
Automating DOM assertions in CI is [#332](https://github.com/cairn-ehr/cairn-ehr/issues/332)
and needs a JS-toolchain decision this slice deliberately did not take.

---

## 0. Prerequisites

A node database with `cairn_pgx` installed, and this node's key. The rig is a throwaway Postgres cluster
of its OWN, on another port, made with a password and `scram-sha-256` from its first start: never switch the
shared development cluster (:5532, also `CAIRN_TEST_PG`, see getting-started) away from `trust`, because every
DB-gated test suite connects to it with no password. The binaries are the PG18 install `cairn_pgx` was installed
into (pgrx's `pg18` entry in `~/.pgrx/config.toml`), so `CREATE EXTENSION cairn_pgx` works in the new cluster too.
Not the `pg_config` on `PATH`, which may be another major version (on the maintainer's Mac it is PG 16). The `init` and later
`cairn-node` flags were run end-to-end on 2026-08-03 against a `trust` rig; the cluster steps (`initdb` to `start`)
and the window's own login (below) were written on 2026-11-01 for #898/#899 and have not yet been run end-to-end,
so a first run that needs a change is a finding:

```bash
# The PG18 install cairn_pgx is installed into: pgrx's pg18 pg_config, never the one on PATH.
export PGBIN="$("$(sed -n 's/^pg18 = "\(.*\)"$/\1/p' ~/.pgrx/config.toml)" --bindir)"
export MDATA=/tmp/cairn-measure-pg MPORT=5533
read -rs OWNER_PW && export OWNER_PW     # the owner's password; no spaces or quotes (it goes in a connection string)
( umask 077; printf '%s\n' "$OWNER_PW" > "$MDATA.pw" )
# The owner's password is set, and every pg_hba.conf line is scram-sha-256, before the server first starts.
"$PGBIN/initdb" -D "$MDATA" -U "$USER" --auth=scram-sha-256 --pwfile="$MDATA.pw"
rm "$MDATA.pw"
"$PGBIN/pg_ctl" -D "$MDATA" -o "-p $MPORT" -l "$MDATA.log" start

export PGPASSWORD="$OWNER_PW"            # psql reads it; tokio-postgres (cairn-node, the window) does not
export CONN="host=127.0.0.1 port=$MPORT user=$USER password=$OWNER_PW dbname=cairn_measure"
export NODE_KEY=/tmp/measure-node.key

"$PGBIN/psql" -h 127.0.0.1 -p "$MPORT" -d postgres -c "CREATE DATABASE cairn_measure"
"$PGBIN/psql" "$CONN" -c "CREATE EXTENSION IF NOT EXISTS cairn_pgx"

cairn-node --conn "$CONN" --key "$NODE_KEY" \
    init --name measure-rig --address 127.0.0.1:0 --insecure-plaintext   # test rig only
```

When the measurement is done: `"$PGBIN/pg_ctl" -D "$MDATA" stop && rm -rf "$MDATA" "$MDATA.log"`.

> `--key` is a **global** flag: it comes before the subcommand, not after it. Every command
> below follows that shape.

**The window runs on its own login, not the owner's** ([ADR-0084](../../../docs/spec/decisions/0084-the-window-never-holds-the-owners-keys.md),
#898/#899). Three consequences for this rig:

1. **The cluster must not trust anyone.** `provision-window-role` refuses while any `pg_hba.conf` rule (an included
   file's too) says `trust` (it names the file and line), and refuses rules changed since the server last loaded
   them. The cluster above is made that way from its first start, so neither refusal should fire; if one does, the
   cluster is not the one this section made.
2. **The owner provisions the window's login once**, after `init` (it also installs or upgrades the schema, which the
   window never does). The owner must be a database superuser (it reads `pg_hba_file_rules`). Choose the window's
   password and export it for the step (otherwise it is prompted for, twice). Like the owner's, it goes into a
   connection string, so no spaces or quotes. Run the `cairn-node` built from THIS checkout: the window refuses a
   database stamped by any other build ("prepared by a different build"), and a `cairn-node` on `PATH` from an
   older checkout is exactly that:

   ```bash
   export CAIRN_WINDOW_DB_PASSWORD='…'     # no spaces or quotes
   cargo run -p cairn-node --release -- --conn "$CONN" provision-window-role --role cairn_window_login
   export WINDOW_CONN="host=127.0.0.1 port=$MPORT user=cairn_window_login password=$CAIRN_WINDOW_DB_PASSWORD dbname=cairn_measure"
   ```

   Re-run it after every schema-changing build: a window refuses to start on a database its build has not been
   prepared for, and names this command.
3. **Every window launch below uses `"$WINDOW_CONN"`**; every `cairn-node` and `psql` step keeps the owner `"$CONN"`.
   The window gets it as `CAIRN_CONN="$WINDOW_CONN" cargo run …`, not `--conn`: the string carries a password, and a
   command-line argument is visible to every account on the machine (`ps`), an environment variable only to yours (and root).
   `cairn-node` reads `CAIRN_CONN` too. This rig's own `cairn-node` and `psql "$CONN"` lines pass the owner's string
   as an argument for brevity, which is acceptable only on a machine no one else logs into; on a shared machine,
   drop `--conn "$CONN"` and give `cairn-node` `CAIRN_CONN="$CONN"` in its environment instead, and give `psql`
   `-h 127.0.0.1 -p "$MPORT" -d cairn_measure` (it already reads `PGPASSWORD`).
   The connection must be on this machine (`127.0.0.1`, `localhost` or a socket): the window refuses any other host.
   A window started with `CAIRN_CONN="$CONN"` still opens and reads, but every signature and "Enrol staff" is refused with
   "more access than a window may have", and the reason is printed on the terminal's stderr.
4. **The window holds no node key, so registration and the timed commit of a note draft run in the node's terminal
   service** ([ADR-0109](../../../docs/spec/decisions/0109-the-terminal-service-and-the-keyless-window.md), #909). The
   window takes no `--key`. Provision the service's login and start it as section 38's setup does, and leave it
   running for every section that registers a chart from the window (section 8 and the sections that copy its launch)
   or waits on a draft's timer (section 20). Without it, a Register press waits 10 s and then says the service did not
   answer. The `cairn-node` lines below still take `--key "$NODE_KEY"`: the CLI signs with the node key itself.

## 1. Enrol the clinician who will sign

The window signs as an **enrolled human actor** (ADR-0053). Since the sign-in slice the window
opens no key file: each act carries the clinician's **staff ID and passphrase**, and the node's key
vault (db/061) releases their key for that act. A vault member is enrolled by a superuser
(`cairn-node vault-bootstrap-superuser` makes the first one at the console; the window's *Enrol
staff* form makes the rest — section 16 walks both). The `enroll-human` key files below are still what the
`cairn-node` CLI verbs (`link-charts`, …) sign with. Two clinicians need two *distinguishing determinants* — enrolling both as a bare
`{"role":"clinician"}` collides into one `actor_id` and is refused
([ADR-0044](../../../docs/spec/decisions/0044-enroll-fail-closed-on-actor-id-collision.md)).

```bash
cairn-node --conn "$CONN" --key /tmp/dr-a.key enroll-human --handle dr-a --insecure-plaintext
cairn-node --conn "$CONN" --key /tmp/dr-b.key enroll-human --handle dr-b --insecure-plaintext
```

> The launches below pass `--key-hold-seconds 900` (a personal workstation: one passphrase,
> then the key is held for the next acts). A shared terminal is the default, 0, where every act
> carries the staff ID and passphrase; say which you measured. Typing the credential is part of
> the gesture whenever no key was held.

## 2. Seed a five-drug chart, three of which are unsigned

The benchmark's row: *review a 5-drug list, sign 3 unsigned/stale lines.* So two lines must
already carry **someone else's** current signature — that is what proves the gesture leaves
another clinician's vouch alone rather than reassigning it.

Since [#345](https://github.com/cairn-ehr/cairn-ehr/issues/345) a chart must be **registered**
before anything can be recorded about it — the §5.3/§5.8 precedence rule, enforced in the
database. A hand-minted `uuidgen` id is refused by `medication-assert`, which is the point: you
cannot write on a chart nobody made, exactly as on paper. `patient-register` runs the
search-before-create funnel and prints the new chart id on the line that starts
`registered patient ` (the registration event's id follows on the next line, so read the chart
by that prefix, never by `tail -1`).

```bash
cnode() { cairn-node --conn "$CONN" --key "$NODE_KEY" "$@"; }   # a function: an unquoted $CONN would word-split
PATIENT=$(cnode patient-register --name "Bench Patient" --birth-date 1980-01-01 \
    --confirm-new | sed -n 's/^registered patient //p')
[ -n "$PATIENT" ] || { echo "registration failed — read the output above" >&2; exit 1; }

# Three lines nobody has signed.
cnode medication-assert "$PATIENT" \
    --term atorvastatin --dose-amount 40 --dose-unit mg --formulation tablet
cnode medication-assert "$PATIENT" \
    --term metformin --dose-amount 1 --dose-unit g --formulation tablet
cnode medication-assert "$PATIENT" \
    --term sertraline --dose-amount 50 --dose-unit mg --formulation tablet

# Two lines Dr B has already signed — author-time attestation in one act.
cnode medication-assert "$PATIENT" \
    --term amlodipine --dose-amount 5 --dose-unit mg --formulation tablet \
    --attest-as /tmp/dr-b.key
cnode medication-assert "$PATIENT" \
    --term perindopril --dose-amount 4 --dose-unit mg --formulation tablet \
    --attest-as /tmp/dr-b.key

echo "PATIENT=$PATIENT"
```

Confirm the chart before measuring anything — if it does not read the way you expect, the
measurement measures the wrong thing:

```bash
cnode medication-list "$PATIENT"
```

Expect exactly this shape — five lines, two carrying Dr B's short key id:

```
amlodipine 5 mg     [current] — signed by 2d234868
atorvastatin 40 mg  [current] — unsigned
metformin 1 g       [current] — unsigned
perindopril 4 mg    [current] — signed by 2d234868
sertraline 50 mg    [current] — unsigned
```

**If it reports groups missing from the chart, stop** and clear that first: you would be
timing a gesture over a chart the node already says is incomplete.

## 3. Launch the window

```bash
cd cairn-gui
CAIRN_CONN="$WINDOW_CONN" cargo run --release -p cairn-gui-tauri -- \
    --patient "$PATIENT" \
    --key-hold-seconds 900
```

`--release` matters: a debug build measures the compiler's tempo, not the design's.

## 4. The measured gestures

Start the stopwatch **when the window appears**, not when the command is typed — process
start-up is not a clinical act and is not what the budget is about.

1. **Review and sign.** Read the five lines, enter dr-a's staff ID and passphrase (unless a key
   is already held), press *Sign off 3 unsigned medication(s)*. Stop the clock when the outcome line reports the result. Record the wall
   time, and note whether the count on the button matched the number of lines you judged to
   need a signature.
2. **Cease one drug.** Type a reason into a current row and press *Stop*. Stop the clock when
   the outcome line reports it.

Repeat each gesture at least five times on fresh charts (re-run §2), because the aggregates
below are running estimates and a single sample tells you nothing about the tail.

## 5. Read the aggregates back

The node records what each *write* cost, with no user, no patient and no timestamp — see the
header of [`db/044_ui_gesture_timing.sql`](../../../db/044_ui_gesture_timing.sql) for why the
absent columns are the design.

```bash
psql "$CONN" -c "SELECT * FROM ui_gesture_timing ORDER BY gesture_kind, size_bucket"
```

These are the **write** costs. Your stopwatch figure is the **whole gesture** including human
review, and it is the one the §1.2 budget is about; the table exists so the write half keeps
being measured in use, long after this runbook is forgotten.

## 6. The accessibility pass

Run the window again with `--mock` (no database, and the fixture chart deliberately carries a
cross-patient line and an invisible group so the warnings are exercised):

```bash
cargo run -p cairn-gui-tauri -- --mock --patient 00000000-0000-0000-0000-000000000001
```

With the screen reader on, and **keyboard only**, confirm each of these. Record a verdict per
line, not one overall pass:

- [ ] Every drug line announces drug, dose, status **and whose signature it carries** in one
      utterance — not by hunting cell to cell.
- [ ] The chart-level warnings are announced **before** the table content.
- [ ] Each *Stop* button announces the drug it stops, not a bare "Stop".
- [ ] Each reason field announces which drug it belongs to.
- [ ] The sign-off button announces the real number of threads it will sign.
- [ ] Every control is reachable by Tab, and the focus ring is visible at every stop.
- [ ] A line that will be signed is identifiable **without colour** (its signature cell says
      "will be signed").
- [ ] A ceased line is identifiable without colour (its status cell says "ceased").

**A linked chart (ADR-0076 R1, added 2026-09-27).** The `--mock` fixture chart is never linked, so
these need the live window opened on a chart that shares a link component with another. The
identity header then lists each member chart's own name, date of birth and trust state (no winner
is chosen), and every drug line names the chart it was recorded on. Confirm, again per line:

- [ ] The header's member lines are announced with the identity header, before the table.
- [ ] Each drug line's source chart is announced in the same utterance as the drug, by its
      short tag ("recorded on chart B"), never a chart uuid
      ([#691](https://github.com/cairn-ehr/cairn-ehr/issues/691)). Each header member line
      leads with the same tag ("Chart B — …") and still ends with the chart's full id.
- [ ] The same drug recorded on both linked charts shows as two lines, **both flagged** as a
      possible duplicate — never two silent lines.
- [ ] If a member's identity cannot be read, the list still shows, with a warning announced.

## 7. Record it

Copy [`TEMPLATE.md`](TEMPLATE.md) to `YYYY-MM-DD-<host>.md` and fill it in. **Record the
number you measured, whatever it is.** If the observed p95 falls outside the provisional
15 s / 5 s budget, that is the finding — file an issue and write it down. Adjusting the
budget to match the result would make the benchmark unfalsifiable, which is the one thing
§1.2 cannot afford.

## 8. The front door: find or register a patient (§5.3/§5.8, slice 2c)

The funnel's own §1.2 figure. **The stopwatch half is a human act**: the machine half is already
measured (search latency, #639's figures in ROADMAP; how often the step-3 prompt truncates and
whether the duplicate survives,
[`2026-09-23-funnel-prompt-truncation.md`](2026-09-23-funnel-prompt-truncation.md)).

**Seed.** On the node from section 0, register a handful of charts the operator can look for
(no `enroll-human` needed: registration is signed by the node's own key). Each has its OWN date
of birth: with one shared date, every chart matches step 3's query on the date pass, John and
Mary Smith tie, and John comes first only because he was registered first — step 3 would then
pass without ranking doing anything.

```bash
while IFS='|' read -r n dob; do
    cnode patient-register --name "$n" --birth-date "$dob" --confirm-new
done <<'SEED'
Samantha Michaelowski|1975-02-02
John Smith|1968-11-30
Mary Smith|1981-04-17
Wei Ling Chen|1990-08-09
SEED
```

**Launch WITHOUT `--patient`**, so the window opens on the front door. Once live, then once with
`--mock` (same gestures; the mock's matching rule is not db/046's, so the two figures are
reported separately and never merged):

```bash
CAIRN_CONN="$WINDOW_CONN" cargo run --release -p cairn-gui-tauri
cargo run --release -p cairn-gui-tauri -- --mock
```

Start the stopwatch at the first keystroke, and stop it when the identity header shows the
right name.

1. **Find an existing chart.** Type a fragment (`mich`), pick the row. Budget **≤ 5 s**.
   Paper *N* = 3 (ask details, flip drawer, pull card); architecture *M* = 2 (type, pick).
2. **Register a new patient.** In the register form, type a full name and date of birth that
   are NOT on file, answer the prompt ("None of these — register a new patient"). Budget
   **≤ 20 s**. Paper *N* = 5; architecture *M* = 4 (type fragment, read list, complete the
   form, answer the prompt); *K* = 3 when the prompt is empty.
3. **Register someone already on file.** Type `John Smith` / `1968-11-30` in the register form.
   The prompt must show that chart FIRST — it matches on the name AND the date, Mary Smith on the
   name only — then pick it ("This is them — open chart"). Record whether it was first. This is
   the wrong-duplicate case the prompt exists for. (Four seeded charts never reach the cap of
   five, so this step exercises the ranking, not the truncation; the truncation rate is the
   measured figure linked above.)

**Accessibility, same pass:** the browse list and the prompt rows announce name, age and
identity state in one utterance; each prompt row's text includes "This is them"; opening a chart
moves focus to the patient's name; a failed search is announced as a failure, never as "no
match".

Record in the template's *Front door* section. A figure outside its budget is the finding: file
it, do not adjust the budget.

## 9. Compare and link: "Same person as…" (R2b-1, [#681](https://github.com/cairn-ehr/cairn-ehr/issues/681))

The repair path's own §1.2 figure. Start with a chart already open (`--patient <uuid>`, as in
section 3) — finding the chart is measured separately, in section 8.

**Live** — the node from section 0/2, with a second chart registered that is NOT the one you
opened (a plausible duplicate — same or a near-miss name):

```bash
cnode patient-register --name "Bench Patient" --birth-date 1980-01-01 --confirm-new
cd cairn-gui
CAIRN_CONN="$WINDOW_CONN" cargo run --release -p cairn-gui-tauri -- \
    --patient "$PATIENT" \
    --key-hold-seconds 900
```

**`--mock`** (no database; the fixture's second chart is reachable by typing a fragment of its
name). Fixture mode READS everything and refuses only the WRITE, so a `--mock` run ends at the
refusal line "fixture mode: this window is showing mock data and cannot write" in the panel's
status line, never at "Linked …" — stop the stopwatch there:

```bash
cargo run -p cairn-gui-tauri -- --mock --patient 00000000-0000-0000-0000-000000000001
```

Start the stopwatch at the press of **"Same person as…"**, not before — opening the panel is
part of the gesture; finding the chart you OPEN (section 8) is not. Finding the OTHER chart
(step 2) is inside the stopwatch. Stop it when the outcome line reads
"Linked — this record now combines N charts" (live), or at the fixture-refusal line (`--mock`).

1. Press **"Same person as…"**.
2. Type part of the other chart's name into the panel's own search.
3. Press **Compare**.
4. Read the panel: veto findings (if any), then the two-column table (**This record** / **Other
   record**), then the other record's current medications.
5. Press **Link — same person**.

Budget **review-and-link ≤ 20 s**, of which the side-by-side read is the load (§1.2 in the
design page's R2b section). Record, per run:

- the wall time from step 1 to the outcome line;
- the number of veto findings shown (0 is a legitimate answer — the panel renders nothing for
  an empty list, never "no conflicts");
- whether the clinician's key was already held, or the run also measures typing the credential.

Repeat at least five times (fresh chart pairs each time — `patient-register` again), because a
single sample tells you nothing about the tail.

**Accessibility, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] Pressing **Compare** announces the veto findings **before** the table (the findings appear
      on Compare, not when the panel opens — nothing has been compared yet then).
- [ ] The table's two column groups are announced as **"This record"** / **"Other record"**,
      not by position.
- [ ] An absent fact reads as a word ("not recorded", or "unknown — registration not yet
      received here" for a chart not held on this node), never silence.
- [ ] The Link button is reachable by Tab and announces when it is disabled (a link in flight).
      A comparison that could not be read in full shows NO Link button at all — it is hidden,
      not disabled, and the panel names what could not be read.
- [ ] Every outcome in the panel — a refusal, the fixture refusal, a failed Compare, an Outranked
      link ("Recorded, but NOT in effect …") — is both SHOWN and announced in the panel's status
      line, never silent. After a refusal that cannot change on retry, the Link button is gone
      (compare again to get it back). No key to sign is NOT such a refusal: the button stays —
      enter the staff ID and passphrase, then press "Link — same person" again.
- [ ] Closing the panel (Esc or "Close comparison") returns focus to "Same person as…"; opening
      or switching to a different chart closes the panel, and focus goes to the new chart's
      heading (or to the front door) — not to "Same person as…".

Record in the template's *Compare and link* section. **A figure outside the ≤ 20 s budget is a
finding to file, never a budget to adjust** (§1.2's own rule, echoed here because this is the
slice that first measures it).

## 10. Unlink one link: "Review this link…" (formerly "Not the same person…"; R2b-2, [#681](https://github.com/cairn-ehr/cairn-ehr/issues/681) · [#699](https://github.com/cairn-ehr/cairn-ehr/issues/699))

The repair path's second §1.2 figure. **Live only** — fixture charts are never linked, so a `--mock`
chart has no "How these charts are linked" list and nothing to unlink; there is no `--mock` variant to
time. Set up a wrongly linked pair, then open one of its charts:

`cnode` is section 2's function (`cairn-node --conn "$CONN" --key "$NODE_KEY"`); `link-charts` takes only the
human's `--attester-key` (the top-level `--key` is already in `cnode`). Register three charts, then
chain them A–B and B–C so that the wrong link (B–C) is the one that does not touch the chart you open:

```bash
reg() { cnode patient-register --name "Bench Patient" --birth-date 1980-01-01 \
    --confirm-new | sed -n 's/^registered patient //p'; }
A=$(reg); B=$(reg); C=$(reg)
[ -n "$A" ] && [ -n "$B" ] && [ -n "$C" ] || { echo "registration failed" >&2; exit 1; }
cnode link-charts "$A" "$B" --attester-key /tmp/dr-a.key
cnode link-charts "$B" "$C" --attester-key /tmp/dr-a.key
cd cairn-gui
CAIRN_CONN="$WINDOW_CONN" cargo run --release -p cairn-gui-tauri -- \
    --patient "$A" \
    --key-hold-seconds 900
```

Open A and unlink **B–C**, the link on the list that does not touch the chart you opened. **Note:**
this setup registers all three charts locally, so the unlink is filed under a subject (B or C), NOT under
the opened chart — it does not exercise the third-chart filing of ADR-0077 (#699 (a)). That live pass —
B and C held only through a peer, the unlink filed under the opened A — is still OWED (the human live
Tauri-IPC pass). To try a cycle instead, also `link-charts "$A" "$C"` in the setup. (For a
single-link run, register only A and B and link them.) `/tmp/dr-a.key` is the human key enrolled
earlier in this runbook; substitute your own.

> [!NOTE]
> Since R6 ([#716](https://github.com/cairn-ehr/cairn-ehr/issues/716)) the line's button reads
> **"Review this link…"** — one door per line, opening the same side-by-side panel, which now offers
> every verdict that applies. The panel's **Unlink — not the same person** is unchanged, but it is now
> signed only over the pair the panel read: if another judgement about the pair was recorded while you
> were reading, it is refused ("what stands between charts … changed while you were judging it
> (another judgement about the pair was recorded meanwhile) — nothing was done"), both verdicts go,
> and the window re-reads the chart by itself (#797): the outcome line adds "The chart has been read
> again — review it before you act on it." Review the line again from the re-read list. An
> un-attested link also shows **Same person — confirm** beside it when both charts are held on this
> node; that verdict is timed in section 13, not here. If the pair's attestation changed after the
> list was drawn (a colleague confirmed it, say), the panel opens with no comparison and no verdict,
> only "this pair has been judged since the list was drawn — nothing was done", and the chart is
> re-read the same way. A change that leaves the attestation as it was is caught later instead: each
> verdict is signed only over the judgement the panel read.

Start the stopwatch at the press of **"Review this link…"** on a link's line, not before — choosing
WHICH link is wrong is the cognitive load and is inside the gesture only from the press; the panel then
lays the two charts side by side. Stop it when the outcome line reads "Unlinked — chart(s) … are no
longer part of this record" (or "Recorded that charts … are different people — but they still read as
one record through other links …" for a cycle (A–B, B–C, A–C: unlinking one edge leaves the other two joining the charts), a legitimate outcome that also stops the clock).

1. Press **"Review this link…"** on the wrong link's line.
2. Read the panel: findings (if any), then the two-column comparison of the two charts.
3. Press **Unlink — not the same person**.

Budget **review-and-unlink ≤ 15 s** (§1.2 in the design page's R2b section). Record, per run: the wall
time from step 1 to the outcome line; the number of findings shown (0 is legitimate — nothing renders,
never "no conflicts"); whether a key was already held. Repeat at least five times with fresh pairs.

**Accessibility, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] Each link's button is announced with its **own** text — which two charts, how the link was made
      (a clinician's judgement, or without one on record here), and when — never a bare
      "Review this link…" repeated down the list.
- [ ] Pressing the button announces the findings **before** the table.
- [ ] An absent fact reads as a word, never silence.
- [ ] Opening the unlink panel closes the link panel and vice versa — the two are never on screen
      together.
- [ ] Every outcome (refusal, Outranked, StillJoined, a link that is gone) is shown AND announced.
- [ ] Close (Esc or "Close comparison") returns focus to the link button that opened the panel; after a
      successful unlink, focus lands on the patient's heading, not `<body>`.

Record in the template's *Unlink one link* section. **A figure outside the ≤ 15 s budget is a finding
to file, never a budget to adjust.**

## 11. Review a possible duplicate from the banner (R5a, [#680](https://github.com/cairn-ehr/cairn-ehr/issues/680))

The repair path's third §1.2 figure, and the first that measures the **ambient** banner. **Live
only** — fixture mode (`--mock`) has no proposals (no identity model, #722), so a `--mock` chart never
shows a banner and there is no mock variant to time.

Setup: register two near-identical charts (the same name and date of birth, as section 10's `reg`),
give B one active medication (section 2's seeding, on B — so the banner has a drug list to show),
run the duplicate-check worker once so the pair becomes a proposal, then open chart A. `--once` drains
the queue and exits (0 = clean; 1 = a chart failed or an uncaught non-database error; 2 = a database
error — see `docs/developers/running-the-duplicate-check.md`); anything but 0 means the banner you are
about to time may be missing, so fix that first:

```bash
reg() { cnode patient-register --name "Bench Patient" --birth-date 1980-01-01 \
    --confirm-new | sed -n 's/^registered patient //p'; }
A=$(reg); B=$(reg)
[ -n "$A" ] && [ -n "$B" ] || { echo "registration failed" >&2; exit 1; }
uv run --project matcher --extra pipeline cairn-matcher watch --once --dsn "$CONN"
cd cairn-gui
CAIRN_CONN="$WINDOW_CONN" cargo run --release -p cairn-gui-tauri -- \
    --patient "$A" \
    --key-hold-seconds 900
```

**Measurement 1 — review and judge.** Start the stopwatch at the press of **Review** on the banner
entry, not before — reading the banner is part of opening the chart, not of the gesture. Stop it when
the outcome line reads "Recorded: charts … are different people. …" (**Different people**) or
"Linked — this record now combines N charts." (**Link — same person**). Time both verdicts, on fresh
pairs.

1. Press **Review** on the entry. The compare panel opens pre-filled with the other chart.
2. Read the panel: findings (if any), then the two-column table and the other record's medications.
3. Press **Different people** or **Link — same person**.

Budget **banner-to-recorded-judgement ≤ 20 s** (§1.2 in the design page's R5a section), of which the
side-by-side read is the load. Record, per run: the wall time from step 1 to the outcome line; which
verdict; the number of findings shown (0 is legitimate); whether a key was already held.
Repeat at least five times with fresh pairs.

**Measurement 2 — chart open.** Time opening chart A (stopwatch from launch or the open gesture, to
the medication table and banner painted) **with** the banner present, against the same node opening a
chart with **no** proposal (a single-chart open — e.g. a chart registered with nothing similar).
Budget: banner open **≤ single-chart open**. The banner reads eagerly (the other record's lines
included); a miss decides whether the other record's lines move to a second paint — it is a finding,
not an adjustment. Five opens each, same session state (a key held or not, the same for both).

**Check 3 — the "running" line on a checked chart (R7, [#742](https://github.com/cairn-ehr/cairn-ehr/issues/742)).**
No stopwatch: it adds no act. With chart A checked (the worker drained) and **no** worker running,
register one more chart (`C=$(reg)`) and re-open A within five minutes **of registering C**. A's
*Identity* tab, under *Duplicate check* (and the dashboard's *Alerts and warnings*), reads "Duplicate
check running — 1 chart waiting." although A itself is checked: a duplicate registered after A's
check can only be proposed when IT is checked, so without the line "no banner" would mean "not yet
known". Since the human pass of 2026-12-18 the banner on *Medications* shows only a possible
duplicate, never the check's state. Later than five minutes the node correctly reads "Duplicate
check is behind — …; 1 chart waiting." instead (no worker ran) — a slow re-open, not a failure of
this check.
Then drain once (`cairn-matcher watch --once`) and re-open A: the line is gone, and C, being a
near-duplicate, now shows as a banner entry. A whole-population re-check alone (a matcher update)
never brings this line onto a checked chart.

**Accessibility, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] The banner is announced as a **region** with its label, **never as an alert** — no interruption
      on chart open, no sound, and it does not re-announce when you move around the chart.
- [ ] **Focus does not jump** on chart open: it lands where it did before (the chart's heading or the
      front door), never on the banner or on **Review**.
- [ ] Each **Review** button announces **whose record** it opens (its `aria-describedby` points at the
      entry's first identity line), so two entries are told apart by name and date of birth, never a
      bare "Review" repeated.
- [ ] The rotor's **heading list** names each entry by whose record it is ("Mary SMYTHE · born … · chart …",
      or "Chart <id>" when the record's identity could not be read), never N identical headings (#737); the entry's
      status ("Possible duplicate — not yet reviewed", or accepted) is the line read right after it.
- [ ] The other record's medications are announced under "On the other record — not part of this
      one until linked", never read as lines of the open chart; a failed read is a spoken line, not
      silence.
- [ ] Pressing **Review** shows both **Different people** and **Link — same person** (when the
      comparison is complete); a comparison that could not be read in full shows **neither**. After a
      refusal that cannot change on retry both are gone (compare again to get them back).
- [ ] Every outcome is shown AND announced, never silent: **Recorded** and **Linked** on the chart's
      outcome line (the panel closes and the chart, banner included, is re-read); a refusal or "already
      been judged or resolved" in the panel's status line.
- [ ] **A pair judged elsewhere meanwhile** (#745 point 3): launch a second window on the same chart
      (the launch command above again, in a second terminal), record "Different people" there, then press **Different people** in the first. The refusal says
      "nothing was done" and **never "reload the chart"**, and the banner redraws itself without the
      pair; a stop reason you had half-typed beside a drug is still there.
- [ ] **A chart that cannot be read** (#745 points 1–2): with a chart open, pause the chart read as in
      section 14, Measurement 2 (rename `cairn_person_charts`), and press **Sign off**. The outcome line
      says "Could not read the chart"; the banner does **not** vanish and offers no **Review** on a
      stale pair — it says "Could not check for possible duplicates: …". Rename the function back and
      press **Read this chart again**: the banner is back as before. (The rename keeps the fault to
      the read; a restarted Postgres is section 14's check (c).)
- [ ] Closing the panel (Esc or "Close comparison") returns focus to the **Review** that opened it
      (to "Same person as…" if the banner has been redrawn since).

Record in the template's *Review a possible duplicate* section. **A figure outside the ≤ 20 s budget,
or a banner open slower than the single-chart open, is a finding to file, never a budget to adjust.**

## 12. Clear the possible-duplicate tray (R5b, [#680](https://github.com/cairn-ehr/cairn-ehr/issues/680))

The repair path's fourth §1.2 figure: the records clerk's tray at the front door, which gets a human
to the right chart without knowing which one to open. **Review opens the NEWER record** (usually the
just-registered duplicate); its R5a banner then shows the older one, so the judgement itself is
section 11's gesture.

**Setup.** Five near-duplicate pairs, each pair a name and a date of birth registered twice (distinct
names and dates, so pairs do not match each other), then one drain of the duplicate-check worker
(exit 0, as in section 11). For a banner with a drug list to read, give the OLDER chart of a pair one
active medication first (section 2's seeding). Launch WITHOUT `--patient`, with the human key:

```bash
while IFS='|' read -r n dob; do
    for _ in 1 2; do
        cnode patient-register --name "$n" --birth-date "$dob" --confirm-new >/dev/null \
            || echo "registration failed: $n" >&2
    done
done <<'SEED'
Avery Alder|1961-01-11
Blake Birchall|1962-02-12
Casey Cedarwood|1963-03-13
Drew Dunmore|1964-04-14
Emery Elmsworth|1965-05-15
SEED
uv run --project matcher --extra pipeline cairn-matcher watch --once --dsn "$CONN"
cd cairn-gui
CAIRN_CONN="$WINDOW_CONN" cargo run --release -p cairn-gui-tauri -- --key-hold-seconds 900
```

The front door shows **"Possible duplicates (5)"** below the registration form (more if section 11's
pairs are still open; record the figure). A status line above the tray means the node is not Current;
record it, because then an empty tray would not mean "none".

**Measurement 1 — tray to recorded judgement.** Start the stopwatch at the first act on the tray and
stop it at section 11's outcome line ("Recorded: …" or "Linked — …").

1. Expand the tray (once per session; it stays open across returns).
2. Press the entry's **Review**. The newer chart opens.
3. Press **Review** on the chart's banner. The compare panel opens.
4. Read it.
5. Press **Different people** or **Link — same person**.

Then press **Find another patient**: the judged entry must be gone and the count one lower. Run the
first entry with the tray closed (5 acts) and the rest with it already open (4 acts, steps 2–5).
Budget **≤ 25 s per entry**. Record per run: the time, which verdict, and whether the tray was open.

> [!NOTE]
> The plan's step count (4 → 3) leaves out step 3, the banner's own Review. As built (UI),
> the count is **5** with the tray closed and **4** with it open, against paper's 4. Record the
> real count; whether the tray's Review should open the compare panel directly is [#754](https://github.com/cairn-ehr/cairn-ehr/issues/754).

**Measurement 2 — find, with the tray present and with it OPEN.** Re-run section 8's step 1 (`mich`,
budget **≤ 5 s**; needs section 8's seed on this node) three ways, five runs each: no open
proposals (tray hidden); tray present and closed; tray **open**, timed right after **Find another
patient**. An open tray re-reads its list on every return, over the connection the search shares.
All three must be inside ≤ 5 s, and the open-tray figure must not be visibly slower than the hidden
one. Record how many entries the tray showed.

**`--mock` variant.** `--mock` has one fixture entry, under the status line "Duplicate check has
never run on this node." Its Review opens the fixture chart with no banner (the mock has no
proposals, #722). Time only steps 1–2 there (expand → chart open), and keyboard-walk it. Report it
separately from the live figure; never merge the two.

**Accessibility, same pass as section 6** (VoiceOver, keyboard only):

- [ ] The tray's summary is announced with its count ("Possible duplicates (5)").
- [ ] It expands and collapses from the keyboard (Tab to the summary, then Space or Enter), with no
      mouse.
- [ ] Each **Review** announces the newer record's first identity line, so two entries are told
      apart by name, never a bare "Review" repeated.
- [ ] The rotor's **heading list** names each entry by BOTH its records ("Mary SMYTHE · 74 y · chart …
      — possibly the same person as Mary SMITH · 75 y · chart …"; "Chart <id>" for a side that could
      not be read), never N identical headings (#796); the entry's status is the line read right after
      it. A side with linked charts ("· and 1 linked chart") is never heard as linked to the OTHER side.
- [ ] Nothing in the tray takes focus by itself or is announced as an alert, on boot or on a return.
- [ ] On a non-Current node the status line is read before the tray, so "(0)" is never heard as
      "checked, none".

Record in the template's *Clear the possible-duplicate tray* section. **A figure outside its budget,
an open-tray find slower than the hidden one, or a step count above paper's is a finding to file,
never a budget to adjust.**

## 13. Confirm a doubted link (R6, [#716](https://github.com/cairn-ehr/cairn-ehr/issues/716) · [#723](https://github.com/cairn-ehr/cairn-ehr/issues/723))

The repair path's fifth §1.2 figure: the clinician vouches for a link the record holds but nobody has
judged, so the sign-off hold (R1b) lifts. **Live only** — fixture charts are never linked (#722), so a
`--mock` chart has no "How these charts are linked" list and no front-door doubted row.

**Setup A — a doubted machine link.** Two charts joined by an **un-attested** link (the matcher's)
that this node's hard identity check now finds a clash on (db/054's `clash`). Make the link with
section 11's pair: one drain of the duplicate-check worker, then `cnode apply-auto-candidates` (the owner's `$CONN`, not the window's `$WINDOW_CONN`: the command's own help says why). Its
summary line must read `auto-apply: applied 1 …`; a pair the worker scored for human review is not
linked. The clash itself needs a **verified** (provenance rank ≥ 60) date of birth or sex at birth that
differs between the two charts, or disjoint normalized identifiers in one system (db/016's hard veto) —
a vetoed pair is never auto-linked, so the clash must arrive AFTER the link. There is no one-line recipe
for that here; whatever you use, **check the setup before timing it**:

```bash
psql "$CONN" -Atc "SELECT low, high, kind FROM cairn_chart_set_doubts(ARRAY['$A','$B']::uuid[])"
```

It must print one `clash` row for the pair. If you cannot produce a clash, time the same gesture on an
**undoubted** machine link (every un-attested link offers the confirm) and record the run as
"no clash" — the side-by-side read of the clash is the load this budget is about, so never merge
those figures with the doubted ones.

**Setup B — a bridged separation.** Three charts linked by a clinician A–B, B–C and A–C, then a
clinician's "different people" on A–C: the record still joins A and C through B (StillJoined).

```bash
reg() { cnode patient-register --name "Bench Patient" --birth-date 1980-01-01 \
    --confirm-new | sed -n 's/^registered patient //p'; }
A=$(reg); B=$(reg); C=$(reg)
[ -n "$A" ] && [ -n "$B" ] && [ -n "$C" ] || { echo "registration failed" >&2; exit 1; }
cnode link-charts "$A" "$B" --attester-key /tmp/dr-a.key
cnode link-charts "$B" "$C" --attester-key /tmp/dr-a.key
cnode link-charts "$A" "$C" --attester-key /tmp/dr-a.key
cnode unlink-charts "$A" "$C" --attester-key /tmp/dr-a.key
cd cairn-gui
CAIRN_CONN="$WINDOW_CONN" cargo run --release -p cairn-gui-tauri -- \
    --patient "$A" \
    --key-hold-seconds 900
```

`cairn_chart_set_doubts` over the three charts must print one `separated` row for A–C.

**Measurement 1 — confirm a doubted link (Setup A).** Open one chart of the pair. Its "How these
charts are linked" line ends "— in doubt: this node's identity check finds a clash between these two
charts; while this link is in doubt, only lines recorded on this chart alone can be signed off". Start
the stopwatch at the press of **"Review this link…"** on that line — reading the mark is part of
opening the chart; choosing to act on it starts the gesture. Stop it at the outcome line
"Confirmed — charts … and … are recorded as the same person by your judgement."

1. Press **"Review this link…"** on the doubted line.
2. Read the panel: the findings (on Setup A the clash is one of them), then the two-column comparison.
3. Press **Same person — confirm**.

After the chart re-reads, the line has lost its mark and reads "linked by a clinician's judgement";
the medication list's doubted-link note is gone when no other link of the record is in doubt.

**Measurement 2 — re-link a bridged separation (Setup B).** The list carries a line "{A} and {C} — a
clinician recorded on {date} (UTC) that these are different people, but other links still join them".
Start at the press of **"Review this judgement…"** on it; stop at "Linked — your judgement that charts
… and … are the same person now stands over the earlier judgement that they were different people;
both stay on record."

1. Press **"Review this judgement…"**.
2. Read the panel: the comparison, and the note naming the earlier judgement and its date.
3. Press **Same person — link them**.

**No key to sign.** Run one pass with no key held and no credential typed: a press signs nothing
(the panel's status line says ""…" was not signed. Enter your staff ID and passphrase to sign."; the
button stays). Enter the credential and press again. Do not time that pass.

Budget **review-and-confirm ≤ 15 s** for both measurements (§1.2 in the design page's R6 section; the
same budget as section 10's unlink). Steps: confirm paper 2 → 2 acts; bridge paper 3 → 2 acts. Record,
per run: the wall time from step 1 to the outcome line; which measurement; the number of findings shown
(0 is legitimate on an undoubted link, never on Setup A); whether a key was already held. Repeat
at least five times with fresh pairs. An outcome of "Recorded, but NOT in effect: …" (Outranked)
means a colleague's judgement landed meanwhile — record it, and both verdicts must then be gone from
the panel.

**Measurement 3 — the front door (#723).** With a Setup A pair still doubted, re-run section 8's
find (≤ 5 s) for "Bench Patient". The person row reads **"Linked charts — a link between them is in
doubt (N charts)"**, never "One person — N linked charts"; after Measurement 1 confirms the link, the
same find reads "One person — 2 linked charts". The label adds no act, so the budget is section 8's.
In the CLI's `patient-search`, a doubted row's further charts are prefixed "↳ in doubt: " (an
undoubted row keeps "↳ linked: ").

**Check 4 — an unverified link (R7, [#743](https://github.com/cairn-ehr/cairn-ehr/issues/743)).**
No stopwatch: it adds no act (acting on it is Measurement 1's gesture). Setup: an **un-attested**
link (as Setup A) between two charts whose identifiers in ONE system differ while at least one side
carries no normalized form (no format profile — e.g. `00123` vs `123`: db/016's `degrade_hold`).
Registering the two charts with differing `--identifier` values does NOT build this: Setup A's
`apply-auto-candidates` refuses an auto-link on ANY veto, this soft one included, so the differing
identifiers must arrive AFTER the link — and there is no CLI recipe for an identifier assertion on
an existing chart here. Whatever you use, check the setup before looking:

```bash
psql "$CONN" -Atc "SELECT low, high, system FROM cairn_chart_set_unverified_links(ARRAY['$A','$B']::uuid[])"
```

It must print one row naming the system. The link's line then ends "— unverified here: the two
charts hold different {system} identifiers, and this node cannot tell a real mismatch from a
difference in formatting"; it is NOT marked "in doubt", and the medication list holds nothing back
because of it (db/016: a soft veto never demotes a link). "Review this link…" opens the usual panel;
after **Same person — confirm** the note is gone.

**Accessibility, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] The doubted row's label is read aloud as "Linked charts — a link between them is in doubt
      (N charts)".
- [ ] The doubted line's button is announced with its own line text (which two charts, how linked,
      and the doubt), never a bare "Review this link…" repeated.
- [ ] From the panel, **Tab reaches both verdicts** (Same person — confirm, and Unlink — not the same
      person) with no mouse; on a separated line, Tab reaches **Same person — link them**.
- [ ] While a verdict is in flight both verdicts are disabled; once one lands both are gone
      (Outranked included).
- [ ] **Escape closes the panel** and returns focus to the "Review…" button that opened it; after a
      confirm, focus lands on the patient's heading.
- [ ] Every outcome (Confirmed, Linked, Outranked, a refusal, "changed while you were judging it") is
      shown AND announced; the panel is never an alert and never takes focus on its own.

There is no *Confirm a doubted link* section in `TEMPLATE.md` yet; record this run in its own block
after the *Unlink one link* section, under the same headings. **A figure outside the ≤ 15 s budget, a
step count above paper's, or a doubted row read as "One person" is a finding to file, never a budget to
adjust.**

---

## 14. A colleague's link lands mid-review (#797)

The "the record changed under you" gesture: the clinician holds chart A, a colleague links A to B, and the
clinician's next write is refused. The window must re-read the chart itself and say what changed. **Live
only** (a `--mock` chart never changes under you). Paper counterpart: you write up a drug chart and a
colleague has meanwhile written a new one; the two are reconciled.

**Setup.** Two charts A and B, registered with section 13's `reg()` helper and **not** linked, at least one
unsigned line on A, the window open on A with dr-a's key held. A second node, or `cairn-node` on this same
node as another clinician, is ready to run `cnode link-charts "$A" "$B" --attester-key <the other
clinician's key>` (`cnode` as in section 13). Check the window shows no "How these charts are linked" line before you start.

**Measurement 1 — the refusal and the re-read.** Start the stopwatch at the press of **Sign off** (step 3);
stop it when the outcome line has finished saying "Now part of it: B.".

1. Open chart A.
2. From the second node, link A to B as the other clinician.
3. Press **Sign off** on A.
4. Read the outcome line: the refusal ("Sign-off failed: the linked charts changed while this list was on
   screen — nothing was done."), then "The chart has been read again — review it before you act on it.",
   then "This record changed while it was on screen. Now part of it: <B's identity line>." The list now shows B's lines and the link line.
5. Press **Sign off** again; it succeeds.

**Measurement 2 — Read this chart again.** (a) A read that fails and then recovers, while the node keeps
running: the fault is injected into the read itself. The chart read starts with `cairn_person_charts` (the record's chart
set; `cairn_node::patient::person::person_charts`), resolved by name on every read. With the chart open and
its list drawn, in a second terminal.

> [!WARNING]
> **Only on a throwaway measurement rig — never on a node anyone is charting on.** While the function is
> renamed, every chart read and write on that node fails.

```bash
psql "$CONN" -c "ALTER FUNCTION public.cairn_person_charts(uuid) RENAME TO cairn_person_charts_paused"
```

Press **Sign off**. Expect "Sign-off failed: …" then "Could not read the chart: …", both naming the missing
`cairn_person_charts(uuid)`; the rows stay and nothing is signed. Then:

```bash
psql "$CONN" -c "ALTER FUNCTION public.cairn_person_charts_paused(uuid) RENAME TO cairn_person_charts"
```

Press **Read this chart again**; time it from the press to the list drawn (1 act). The outcome line drops
"Could not read the chart: …" and keeps "Sign-off failed: …". (Pressed BEFORE the rename back, it fails
again and replaces the failure with the new one — it never adds a second.) (Why not `REVOKE`: `$CONN` connects as `$USER`, the cluster's
superuser on this rig, and a superuser ignores grants.) **Undo it before anything else.** Restarting the
window or the node does NOT heal a forgotten rename: a connect replays the schema only when its stamp has
changed (ADR-0080), so normally nothing recreates the function. The rename back is the remedy. If a schema
replay did run meanwhile (a cleared stamp, a different build, `cairn-sync init`), it recreated
`cairn_person_charts` and the rename back is refused because the name exists; then drop the copy instead:
`psql "$CONN" -c "DROP FUNCTION public.cairn_person_charts_paused(uuid)"`.

(b) The "This list is out of date …" notice with Sign off disabled fires only when a stale refusal succeeded and the re-read right after it failed, a one-round-trip
window: it is observable only with fault injection or the headless mock walk, never by hand. Do not look
for it in this pass.

(c) A lost CONNECTION (#807). The window reopens its one connection when it is lost. With the chart open,
restart the node's Postgres (`"$PGBIN/pg_ctl" restart -D "$MDATA"`, section 0's cluster), then
press **Read this chart again**: the list draws, with no window restart. The window's terminal shows "the
database connection was lost; reopened it". Pressed while Postgres is still down, it fails and the screen
says why: "…could not be reopened: connecting to the database: …" with the cause (#876). A press within
two seconds of that tries nothing and says so ("reopening it failed 0.8 s ago, so this press tried
nothing (press again in 1.2 s to retry)"); a later press tries again. Nothing retries on its own. A list that never comes back without a window restart is a finding, and so is a
failure that says only "connection closed". A node that ANSWERS and refuses (#880): restart Postgres,
and before pressing, rename the window's database from another one, `psql -h 127.0.0.1 -p "$MPORT" -d postgres -c 'ALTER DATABASE
<db> RENAME TO <db>_away'` (the window's reopen is then refused whatever the auth method, a superuser's
included, unlike a `REVOKE CONNECT`; stop any other node process on that database first, or the rename
is refused). Press **Read this chart again**: the screen names `[3D000]` and says "pressing again fails
the same way until an operator acts"; a press within two seconds says the same. (That button is always
shown, so it is not the retry to look for.) Press **Sign off** (or Stop on a line): it says "Nothing was
done: the connection …", names `[3D000]` and says "until an operator acts" — a write that says "press
again in … s to retry" here is a finding. Close the chart and search at the front door: it says "The
search FAILED — this is NOT a "no match"", names `[3D000]`, says "until an operator acts" once (#885), and
says "Try again" nowhere. Rename it back (`… RENAME TO <db>`), wait two seconds (a press inside the backoff
tries nothing and repeats the refusal), and search again: the results draw. A front-door search failure
that reads like an empty result, or says "Try again", is a finding. Then the front door's top line (#882):
fill the register form until its search result shows, restart Postgres, rename the database away again as
above, and press **Register**. It refuses, the line at the top of the front door says an operator must
act, and neither line says "until an operator acts" twice (#885). Rename it back, wait two seconds, and
search: the results draw and the top line clears. A top line still warning after the results draw is a
finding — on an enrolled node; an unenrolled one rightly keeps its enrolment warning, so enrol the rig's
node first.

(d) A command the node does not answer (#875 option 2). With the chart open, press **Read this chart again**:
no bar appears (an answer inside 2 s shows nothing — a bar that flashes on an ordinary press is a finding). Then,
from `psql` on the window's database, `BEGIN; LOCK TABLE medication_statement IN ACCESS EXCLUSIVE MODE;` and
leave it open (every chart read reads that table, through `medication_thread_group`). Press **Read this chart
again**: after about 2 s a bar at the top of the page reads "Waiting for the node…" and empties; at 15 s from the
press it reads "Reconnecting…", and the outcome line then says the read failed, ending in "connection closed". In
`psql`, `ROLLBACK;`, then press again: the list draws and the bar is gone. Record the time from the press to the
failed-read line (budget ≤ 15 s). A press made while another was already waiting gets its own 15 s once the
first is cut off, since the lock is still held: up to about 35 s from the first press. If a second machine is to
hand, repeat over the LAN to a node there, pulling its cable instead of taking the lock; there a queued press
fails once the reopen does (≤ 20 s). A window that stays frozen past those, a bar that never leaves, or a bar
announced more than twice by VoiceOver ("Waiting for the node…", then "Reconnecting…") is a finding.

**Check 3 — your OWN link is never announced.** Press **Same person as…** on A, compare with B, and link
them yourself. The outcome line reads "Linked — …" and nothing says "Now part of it". Then repeat with a
colleague's link landing at the same moment if you can; only the colleague's change may be named, and then
"The chart has been read again — review it before you act on it." comes before it (#811). (The wording after an
interrupted Link or Unlink, "If it was recorded, a change the re-read names may be your own link.", needs the connection to drop during
the commit, so it cannot be produced by hand. Do not look for it in this pass.)

Budget: **re-read and sentence ≤ the single-chart open time (section 8 / section 11) after the press**;
**Read this chart again ≤ that same open time, 1 act**. Steps: paper N = 3 (write the chart, be told by a colleague or nurse, reconcile; commonly
the discrepancy is never noticed at all) → forced M = 3 (the refused press, review the re-read list, press
again) → bundling target K = 3. Failed read: today 3 acts (close, find, reopen) → 1. Record, per run: the wall time from step 3 to the end of the sentence; whether the sentence named
exactly the colleague's chart. Repeat at least five times.
**A figure above the budget, a sentence naming your own link, a sentence before the list drew, or a list that
vanished when the read failed is a finding to file, never a budget to adjust.**

**Accessibility, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] The refusal, "The chart has been read again …" and "This record changed … Now part of it: B." are announced in
      that order.
- [ ] "Read this chart again" is reachable by Tab at all times (also with no failure), and announced by that label.
- [ ] Focus stays where the clinician put it; nothing takes focus on its own.

`TEMPLATE.md` carries a matching block (*A colleague's link lands mid-review*).

---

## 15. Withhold and release a drug (#832, ADR-0081 slice B)

The window's two new gestures: **Withhold** (the paper chart's "W", a time-bounded hold on a line that stays
current, signable and ceasable) and **Release** (ending a hold early). Paper counterpart: writing W in the
drug chart's administration slot(s) with initials and the reason in the slot code or a short note; rescinding is
a note; resuming is giving the next dose, no act. **Live only for the timings and the behaviour checks** (the
write is the measurement, and a `--mock` window refuses every press as "fixture mode" before reading the time);
the `--mock` window is enough for the accessibility checks below.

**Budgets (from the slice plan's §1.2).** Withhold **≤ 10 s from the chart open to recorded** (paper *N* = 2 →
architecture-forced *M* = 2 → UI bundling target *K* = 2: type the reason in the line's W field, press
*Withhold*. The wire needs an explicit end; the window bundles it — "until reviewed" is preselected on screen — so
no further act). A W *until a time* adds the time entry, as
paper's slot choice does. Release **≤ 5 s** (paper 1 → Cairn 1; its reason is optional). Resume is paper 0 →
Cairn 0: expiry is a read-time fold and writes no event. **A figure outside its budget, or `M > N`, is the
finding — file an issue; never adjust the budget.**

**Setup.** Section 0–3 (a throwaway database, enrolled clinician, window launched with `--patient`). The
chart needs at least two **current** drugs; section 2's five-drug chart is fine, or, minimal (run 2026-10-21
against a fresh database, same shape as sections 0–2):

```bash
cnode() { cairn-node --conn "$CONN" --key "$NODE_KEY" "$@"; }   # a function: an unquoted $CONN would word-split
PATIENT=$(cnode patient-register --name "Bench Patient" --birth-date 1980-01-01 \
    --confirm-new | sed -n 's/^registered patient //p')
cnode medication-assert "$PATIENT" --term atorvastatin --dose-amount 40 --dose-unit mg --formulation tablet
cnode medication-assert "$PATIENT" --term metformin --dose-amount 1 --dose-unit g --formulation tablet
cnode medication-list "$PATIENT"     # two lines, both [current] — unsigned
```

**Measurement 1 — Withhold.** Start the stopwatch when the window appears (as section 4). Enter the staff ID and
passphrase (unless a key is held), type a reason into the W field of one current line, leave *until* on "until reviewed", press *Withhold*. Stop when the
line draws its W ("W until reviewed"). Repeat with *until a time* and a time later today (stop at "W until
HH:MM"). Five runs each; repeated holds on one line are admitted, so a fresh chart is not needed per run.

**Measurement 2 — Release.** On a line that now shows a W, start the stopwatch, press *Release* (reason optional).
Stop when the W is gone from the line. Five runs.

**Behaviours to confirm while you are there** (each is a pinned guard; a miss is a finding):

- [ ] The W reads in **local time** ("W until 20:00"; "W from Thu 22 Oct 08:00" for a hold not yet started; a
      year only when it is not this year).
- [ ] Choosing *until a time* and leaving the time empty, or typing a **partial** time, is refused with a
      message; it is never recorded as "until reviewed". Typing a time alone switches the select to
      "until a time"; setting the select back to "until reviewed" empties the time field (a partly typed
      time too — WebKit needs the type reset in holds.js), and the W is then
      recorded "until reviewed" (never until the time that was typed).
- [ ] A second press during the write does nothing (the pressed button is disabled until the re-read). After
      a recorded W the line's W fields are empty; after a refusal they keep what you typed and the button
      works again — unless the refusal found the list out of date, when it stays down until the re-read draws
      the line afresh.
- [ ] A W *until a time* two minutes ahead: leave the window alone; within a few seconds of that minute the W is
      gone from the line and the status word reads "current" again, with no press. A W written from the CLI with
      `--from` two minutes ahead reads "W from HH:MM" and "current", then "withheld" at that minute.
- [ ] The line still counts in the *Sign off N unsigned* button and still has *Stop*.
- [ ] Hovering the W does not make it flicker (the detail must not move the table).
- [ ] A line that is both withheld and about to be signed shows both left bars (will-sign outermost).
- [ ] A Release while a colleague's newer W is on the line but not yet drawn (write one from the CLI after the
      window drew the line) leaves that W on the line, and the outcome line says so ("… added since this line was
      drawn are still on this line …"), even when every W the line drew had already gone ("… no longer on this
      line — nothing was done. 1 hold(s) added …", #839).
- [ ] On a line flagged as possibly another person's drug that has no record on the opened chart (§13's
      doubted-link set-up, opened from the OTHER chart), neither *Withhold* nor *Stop* is drawn, and the line
      says "… stop or withhold it from its own chart" (#841).

**Read it back (the same §5 query, plus the events).** The write half is aggregated with no user, patient or
timestamp, by gesture kind `withhold` and `release`:

```bash
psql "$CONN" -c "SELECT * FROM ui_gesture_timing ORDER BY gesture_kind, size_bucket"
```

Expect `withhold` and `release` rows beside `signoff` and `cease` once the window has done them (a fresh
database shows `(0 rows)` until then; the check constraint admits all four kinds). The record itself:

```bash
psql "$CONN" -At -c "SELECT event_type, count(*) FROM event_log
                     WHERE event_type LIKE 'clinical.medication-withhold%' GROUP BY 1"
cnode medication-list "$PATIENT"
```

Expect one `clinical.medication-withhold.asserted` per press of *Withhold* and one
`clinical.medication-withhold-release.asserted` per thread released. While a hold is live `medication-list`
prints under its line `    W withheld until reviewed: <reason> (by <kid>) [withhold <event id> on thread <id>]`;
after a release the line is bare again. To exercise the CLI half without the window (this is how the commands
above were checked): `cnode medication-withhold "$PATIENT" <thread> --reason "NBM" --until reviewed`, then
`cnode medication-release "$PATIENT" <thread> --withhold <event id>`.

**Accessibility, same pass as section 6** (VoiceOver on macOS, keyboard only; `--mock` is enough):

- [ ] Tab reaches each W; VoiceOver reads its visible text ("W until 20:00") and then the reason ("Withheld
      until … by <key>: <reason>").
- [ ] The *until* select and the time field are each labelled with the drug.
- [ ] *Withhold* and *Release* are named by drug, not a bare "Withhold".
- [ ] The reason field of the W announces which drug it belongs to.
- [ ] A ceased line whose cessation gave a reason has its status word as a button; its reason
      (`Stopped: <reason>`) reads on focus. A cessation with no reason leaves the word as plain text.
- [ ] A **current** line with a stopped member thread that gave a reason (the fixture's metformin, #861) has
      its status word as a button too; it reads `A stopped record of this drug gave: <reason>` on focus — never
      "Stopped".
- [ ] A pinned reason (click or Enter on a W) closes on **Escape**, and on a click elsewhere.
- [ ] A withheld line is identifiable without colour (the W text itself).

**What could not be run here.** The stopwatch figures, the VoiceOver checks and every `ui_gesture_timing` row
need the window and a human; this section's commands were run against a throwaway database for the CLI half only.
`TEMPLATE.md` carries a matching block (*Withhold and release*).

---

## 16. Sign in and sign (GUI sign-in slice 1, ADR-0083)

The slice's gestures: the **terminal lock** (gatekeeping: may anyone use this terminal?), the **signer strip**
(attribution: who signs this act?), **Enrol staff** (a superuser vouches for a new member) and the **key hold**.
Paper counterpart: the bedside chart. Anyone on staff reads it, each entry carries its writer's own signature, and
the next nurse picks up the pen with no ceremony. **Live only** (a `--mock` window has no vault: the lock screen
is not shown and every write is refused before it asks); `--mock` is enough for the strip's labels and Tab order.

**Budgets (design §7, the slice plan's §1.2).** Sign **≤ 3 s, credential included** (a pen signature is about
2 s). The strip is typed BEFORE the press, so the stopwatch starts at the **first keystroke in Staff ID** and stops
when the outcome line reports the result; record the press → outcome share beside it. Steps: paper *N* = 1 (a
signature) → architecture-forced *M* = 1 (the write gesture carries staff ID + passphrase) → UI bundling target
*K* = 1. **The next nurse: 0 extra acts** (paper 0 → Cairn 0: nothing is logged in to switch away from). The
terminal unlock is a gatekeeping act with no per-write cost. **A figure outside its budget, or `M > N`, is the
finding — file an issue; never adjust the budget.**

**Setup.** Sections 0 and 2 (a throwaway database with `cairn_pgx` **0.4.0** — db/061 refuses to load without
`cairn_vault_unseal` — and a seeded chart). Then, at the node's console, with the **owner** connection (the
console verbs were run against a fresh database on 2026-10-31; each passphrase is prompted twice with no echo, or
read for a script from `CAIRN_VAULT_PASSPHRASE` (the superuser's) and `CAIRN_TERMINAL_PASSPHRASE` (the terminal's).
They are two variables on purpose: one exported for both would make the shared terminal passphrase the superuser's):

```bash
cnode() { cairn-node --conn "$CONN" --key "$NODE_KEY" "$@"; }   # a function: an unquoted $CONN would word-split
cnode vault-bootstrap-superuser --staff-id boss --display-name "Site Admin" --email it@example.invalid
cnode vault-set-terminal-passphrase
psql "$CONN" -At -c "SELECT staff_id, role, enrolled_by FROM vault_member"   # boss|superuser|console
```

> [!WARNING]
> **Statement logging can write a passphrase, or a sealed key, into the server log.** The signing passphrase is a
> bind parameter of `cairn_vault_release`, and the sealed key blob one of `cairn_vault_enrol`/`cairn_vault_bootstrap`
> (which raise on every refusal). PostgreSQL prints bind parameters with a logged statement (`log_statement = 'all'`,
> `log_min_duration_statement` ≥ 0, `log_min_duration_sample` ≥ 0 with `log_statement_sample_rate` > 0, or
> `log_transaction_sample_rate` > 0, unless `log_parameter_max_length = 0`) and on an error
> (`log_parameter_max_length_on_error` other than 0). Check before every run, and on every real node:
>
> ```bash
> psql "$CONN" -c "SELECT name, setting FROM pg_settings WHERE name IN ('log_statement',
>   'log_min_duration_statement','log_min_duration_sample','log_statement_sample_rate',
>   'log_transaction_sample_rate','log_parameter_max_length','log_parameter_max_length_on_error') ORDER BY name"
> psql "$CONN" -c "SELECT * FROM pg_db_role_setting"   # per-role / per-database overrides
> ```
>
> Safe is `log_statement = none` (or `ddl`/`mod`: the release is a `SELECT`), `log_min_duration_statement = -1`,
> `log_min_duration_sample = -1`, `log_transaction_sample_rate = 0` and `log_parameter_max_length_on_error = 0` —
> PostgreSQL's defaults. A node that needs statement logging for
> other roles pins it off for the role the window connects as: `ALTER ROLE <role> SET log_statement = 'none'`,
> `… SET log_min_duration_statement = -1`, `… SET log_min_duration_sample = -1`,
> `… SET log_transaction_sample_rate = 0`, `… SET log_parameter_max_length_on_error = 0`.

> [!WARNING]
> **The window's connection is not encrypted** (ADR-0083 decision 3). A window on the node's own machine, connected
> over loopback (`host=127.0.0.1`, as in section 0) or a Unix socket, is fine. A window on another machine sends the passphrase and receives the signing key
> in clear. Since ADR-0084 the window refuses any database that is not on its own machine, so measure only on the
> node's machine, or through a tunnel that ends at `localhost`.

Launch the window as section 3, with **no** `--key-hold-seconds` (the default 0, a shared terminal) unless a step
says otherwise.

**Measurement 1 — the terminal lock.** The lock screen shows at launch, with focus in *Terminal passphrase*.

- [ ] A wrong passphrase: "That passphrase is not right." The field empties; the page behind stays unreachable
      by Tab.
- [ ] The right passphrase: the page shows and focus moves to *Staff ID*.
- [ ] On a node with no terminal passphrase set (skip `vault-set-terminal-passphrase` on a second rig): "No
      terminal passphrase is set. Run cairn-node vault-set-terminal-passphrase on the node."
- [ ] With the node's Postgres stopped: "The terminal could not be unlocked. Try again." — never "not right".

**Measurement 2 — enrol two nurses from the window.** Open *Enrol staff*. Type `boss` and its passphrase into the
signer strip; the new member types their own passphrase twice. Enrol `nurse-a` and `nurse-b` (role *nurse*, a
phone or an email). Time each from opening the form to "… (staff ID nurse-a) is enrolled as nurse." (no budget
yet — record it). Then confirm:

- [ ] Both passphrase fields and the strip's passphrase are empty after every attempt, success or refusal.
- [ ] Two different new passphrases: "The two new passphrases do not match. Nobody was enrolled."
- [ ] `nurse-a` again: "That staff ID is already in use. Nobody was enrolled." (asked before the superuser's key
      is released, so it costs boss no attempt).
- [ ] `nurse-a`'s own credential in the strip: "Only a superuser can enrol staff. …"
- [ ] After a successful enrol, no "Signed in for the next act" line ever names `boss`, whatever the key hold
      (repeat once at `--key-hold-seconds 900`): a superuser's key is never held.

**Measurement 3 — sign one act (the ≤ 3 s budget).** On the section 2 chart: Tab to *Staff ID*, type `nurse-a`,
Tab, type the passphrase, Tab to *Sign off* (or type a reason and Tab to a line's *Stop*), press it. Start at the
first keystroke in Staff ID; stop at the outcome line. Five runs (re-seed or Stop a different line each run).
Then:

- [ ] The passphrase field is empty after the act; with a key hold of 0 the Staff ID is empty too.
- [ ] `cnode medication-list "$PATIENT"` shows the act signed by nurse-a's key
      (`psql "$CONN" -At -c "SELECT staff_id, left(signing_key_id, 8) FROM vault_member"` maps key to person).
- [ ] `boss` and its passphrase on a clinical write: "A superuser cannot sign a clinical act. Enter your own staff
      ID." Nothing is signed.
- [ ] ` NURSE-A ` (capitals, spaces) signs as nurse-a: staff IDs are compared without case or surrounding spaces.

**Measurement 4 — the next nurse (0 extra acts).** Straight after nurse-a's act, nurse-b steps up, types her own
ID and passphrase and signs. Count every act she makes beyond those of Measurement 3 (target 0: no log-out, no
log-in). Then relaunch with `--key-hold-seconds 900` (a personal workstation) and repeat:

- [ ] nurse-a signs once; "Signed in for the next act: nurse-a." shows and the *Lock* button appears; her Staff ID
      stays in the strip and her next act needs no passphrase.
- [ ] nurse-b types only her Staff ID (no passphrase) and presses: "Enter your staff ID and passphrase to sign.";
      the "Signed in …" line clears (nurse-a's key is forgotten).
- [ ] nurse-b types her own credential: the act is signed by nurse-b (check with `medication-list`), and the line
      then names nurse-b.
- [ ] *Lock*: the line clears; the next act with an empty strip says "Enter your staff ID and passphrase to sign."
- [ ] Repudiated elsewhere (#1151): sign as nurse-b so the line shows, then from a second window as `boss`
      repudiate her key (*Repudiate key*, §17) and press her next act with no passphrase: "The key you signed in
      with here can no longer sign. Nothing was signed. Enter your staff ID and passphrase to sign with your
      current key, or to learn why you cannot."; the "Signed in …" line clears. Her passphrase then gets "Your signing key is no longer
      enrolled here. …". Re-key nurse-b from *Forgotten passphrase* (§17) before she signs again.
- [ ] The hold runs out: sign as nurse-a with `--key-hold-seconds 60`, wait past a minute with no act, and the
      "Signed in …" line goes by itself within about 10 s (the lock poll); the next empty-strip act asks for a
      credential.

**Measurement 5 — the back-off, read aloud.** With VoiceOver on, sign as nurse-a with a wrong passphrase, four
times. Tries 1–3 say "… That passphrase is not right for staff ID nurse-a." Try 4 says "That passphrase is not
right for staff ID nurse-a. Wait 1 s, then try again." (#1138: the ID tried is named.) A press inside that wait
says "Too many tries. Wait 1 s, then try again." and does not count as a failure. Then the right passphrase, after
the wait, signs. Confirm:

- [ ] VoiceOver reads each sentence once, whole, from the outcome line, and the wait is said in whole seconds.
- [ ] No sentence, on screen or spoken, contains the passphrase.
- [ ] Record whether the Staff ID had to be retyped after each refusal (on a hold of 0 it is cleared with the
      passphrase): every retype is a paper-parity cost to note.

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] The lock screen, the strip and the enrol form are reachable and complete by keyboard alone.
- [ ] *Staff ID*, *Passphrase*, *Terminal passphrase* and each enrol field are announced by their labels.
- [ ] Enter in the strip does not submit anything (it has no submit of its own); the act is the write button.
- [ ] "Signed in for the next act: …" is announced when it appears, and nothing takes focus on its own.
- [ ] The hint: typing a Staff ID and leaving the field shows "Your hint: …" for a member who set one.

**What could not be run here.** The window gestures, the stopwatch figures and the VoiceOver pass need the window
and a human. The console verbs and the release door's answers (`wrong`, `refused-purpose`) were run against a
throwaway database on 2026-10-31. `TEMPLATE.md` carries a matching block (*Sign in and sign*).

## 17. Enrol in person, re-key, change a passphrase, confirm (GUI sign-in slice 2, ADR-0085)

The slice's gestures: **Enrol staff** approved by an *enroller* (a member a superuser granted the role), **Forgotten
passphrase** (a re-key: the same person, a new key), **Change my passphrase** (the same key, a new passphrase) and the
superuser's panel, **Superuser: enrollers and keys** (grant the role; Confirm or Repudiate a key). Paper counterpart:
a newcomer signs their own name on their first note, with no ceremony; a pen has no passphrase to forget. **Live
only**, like section 16.

**Budgets (design §7, the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Enrolment by an enroller | the newcomer says "I'm new" | the outcome line after the newcomer's **first own signature** | **≤ 2 min** |
| Re-key in person | *Forgotten passphrase* opened | the member's first signature with the new passphrase | **≤ 1 min** |
| Change my passphrase | *Change my passphrase* opened | "Your passphrase is changed." | **≤ 30 s** |
| Superuser confirm | the superuser starts typing their passphrase in the strip (it is emptied after every press) | the row leaves the worklist | **≤ 10 s per row** |

Steps: enrolment paper *N* = 0 → forced *M* = 2 (the enroller's form and signature; the newcomer's passphrase twice),
once per person per node → bundling target *K* = 2. Re-key paper 0 → *M* = 2 → *K* = 2. Change of passphrase paper 0
→ *M* = 1 → *K* = 1. Confirm: 1 press per row. **`M > N` is already filed** ([#919](https://github.com/cairn-ehr/cairn-ehr/issues/919)); record
the observed counts against it. **A figure outside its budget is the finding — file an issue; never adjust the
budget.**

**Setup.** Section 16's setup (the database, the owner connection, `cnode`, the logging check, a superuser `boss`
and the terminal passphrase). Enrol, from the window as section 16 Measurement 2, a clinician `dr-a` (role
*clinician*, approved by `boss`: confirmed at once). Then, at the console:

```bash
# The site's optional expiry (off by default). Measure with it OFF; Measurement 6 turns it on and off again.
cnode vault-set-unconfirmed-expiry --none
# Who is unconfirmed, and who approved what, straight from the registry (owner connection):
psql "$CONN" -At -c "SELECT m.staff_id, cairn_key_confirmation(m.signing_key_id) FROM vault_member m ORDER BY 1"
```

**Measurement 1 — grant the enroller role.** Open *Superuser: enrollers and keys*. Type `boss` and its passphrase
into the strip; press *Grant* beside `dr-a`.

- [ ] "dr-a now has the enroller role. They can enrol staff while their own key is confirmed." The row now says
      "has the enroller role" and offers *Withdraw*.
- [ ] `dr-a`'s own credential and *Grant* beside another member: "Only a superuser can do this. …" Nothing changes.
- [ ] The strip's passphrase is empty after every press, success or refusal.

**Measurement 2 — enrolment by an enroller (the ≤ 2 min budget).** A colleague plays the newcomer. Start when they
say "I'm new". `dr-a` opens *Enrol staff*, types the newcomer's details (`locum-b`, role *clinician*, a contact) and
their own credential into the strip; the newcomer types their own passphrase twice and presses *Enrol*; then the
newcomer signs one act on the section 2 chart with their own staff ID and passphrase. Stop at that act's outcome
line. Three runs (new staff IDs each time).

- [ ] The enroller never sees the newcomer's passphrase, and the newcomer never chooses anything but a passphrase.
- [ ] The newcomer's act is signed by their own key (`medication-list`, then the `psql` line above: `unconfirmed`).
- [ ] `dr-a` choosing role *admin* or *superuser*: "Only a superuser can enrol a superuser or an admin. …"
- [ ] The newcomer's key appears under *Keys waiting for a superuser*: "… new key approved by dr-a on …".

**Measurement 3 — re-key in person (the ≤ 1 min budget).** `locum-b` has "forgotten" their passphrase. `dr-a` opens
*Forgotten passphrase*, types `locum-b`, role *clinician*, and their own credential in the strip; `locum-b` types a
new passphrase twice and presses *Give a new key*; then signs one act with it. Stop at that act's outcome line.

- [ ] "locum-b has a new key. Their old passphrase no longer works. A superuser must confirm the new key." (an
      enroller approved). Re-key another member with `boss` in the strip: the line ends at "no longer works.", since
      a superuser's approval confirms the key at once.
- [ ] `locum-b` signing with the OLD passphrase: "This passphrase was replaced on {date}, approved by {dr-a's name}.
      If you didn't ask for that, tell a superuser." It counts as a wrong try: the fourth in a row says "Wait 1 s".
- [ ] The act signed with the new passphrase is `locum-b`'s, on the same actor
      (`psql "$CONN" -At -c "SELECT op, left(signing_key_id,8) FROM actor_event WHERE actor_id = (SELECT actor_id FROM vault_member WHERE staff_id='locum-b') ORDER BY seq"`:
      `enroll`, then `rotate-key`).
- [ ] *Role* offers no *superuser*. A superuser is re-keyed only at the console:
      `cnode vault-rekey-superuser --staff-id boss` (passphrase prompted twice), then `boss` signs in with the new one.
- [ ] Leave *Role* on *clinician* and re-key a *nurse*: "… Check that the role is the one they are enrolled with: a
      re-key never changes a role. …" Nothing changes.

**Measurement 4 — change my passphrase (the ≤ 30 s budget).** `dr-a` opens *Change my passphrase*, types staff ID,
current passphrase and a new one twice, and presses *Change passphrase*.

- [ ] "Your passphrase is changed." The next sign with the new passphrase works; the old one is "not right" (no
      "replaced": the key did not change).
- [ ] A wrong current passphrase: the ordinary refusal ("That passphrase is not right for staff ID …."), and it
      counts as a try.
- [ ] The same passphrase as the current one: "Your new passphrase is the same as your current one. Nothing was changed."

**Measurement 5 — confirm and repudiate (the ≤ 10 s per row budget).** Back in the superuser's panel as `boss`.
Time *Confirm* on `locum-b`'s row (five rows: enrol more newcomers first).

- [ ] "The key is confirmed." The row leaves the worklist; the `psql` line says `confirmed`.
- [ ] *Repudiate* on another newcomer: no question is asked (principle 3). "The key is repudiated. Give the member a
      new key from the re-key form." That member's next sign: "Your signing key is no longer enrolled here. Nothing
      was signed. Ask a superuser or an enroller to re-key you."
- [ ] **A stale row is refused.** Keep the panel open, re-key a newcomer from *Forgotten passphrase* with `dr-a` in
      the strip, then press *Repudiate* on that newcomer's OLD row without reopening the panel: "The node refused
      this, so nothing was recorded. The lists may have been out of date …". The lists redraw with the new key.
- [ ] **A confirmed key, and the cascade.** Leave one newcomer `dr-a` approved unconfirmed. Under *Who has the
      enroller role*, press *Repudiate key* on `dr-a`'s row (a confirmed key: it is not on the worklist). No question is
      asked. `dr-a`'s row then says "Their key is repudiated: give them a new key from the re-key form." with no
      *Repudiate key*, and every key `dr-a` approved that is still unconfirmed says "Doubtful: approved by a
      repudiated enroller." Time the press as a confirm row. `dr-a` trying to enrol now: "Your own signing key was
      repudiated, so you cannot approve anyone with it. …". Then re-key `dr-a` with `boss` in the strip (a
      superuser's re-key is confirmed at once, and the grant is kept), so Measurement 6 can enrol through `dr-a`.

**Measurement 6 — the optional expiry.** `cnode vault-set-unconfirmed-expiry --days 5`, then enrol a newcomer
through `dr-a` (unconfirmed): the vault stops releasing its key in five days, inside the strip's seven-day
warning (a key a key-hold terminal already holds still signs until dropped). To see the stop itself on this
**throwaway** database only, back-date that key's registry rows past the limit as the tests do
(`vault_enrollers.rs`'s `age_key`: the owner disables `actor_event_no_update`, moves `recorded_at` back, and
re-enables it at once). Never on a real node: the registry is append-only. Then:

- [ ] Typing that member's staff ID in the strip (and leaving the field), within seven days of the stop: "Not yet
      confirmed by a superuser. {staff ID}'s passphrase is refused from {date}." Another staff ID clears it.
- [ ] The worklist row says "Passphrase refused from {date}." (or "Passphrase refused since …" once past).
- [ ] Past the stop, a sign: "No superuser has confirmed your signing key, and this site refuses an unconfirmed
      key's passphrase after a set time. Nothing was signed. …" Confirm it in the panel; the next sign works.
- [ ] `cnode vault-set-unconfirmed-expiry --none` afterwards. Record that a restore comes back with no expiry
      (the policy is outside the backups).

**Measurement 7 — re-key after a restore. Run it LAST:** it empties the vault, so every member enrolled above has
to be re-keyed (or the database re-seeded) before any earlier measurement is repeated. On the throwaway database:

```bash
psql "$CONN" -c "TRUNCATE vault_attempt, vault_member CASCADE"   # the vault is outside backups; the registry stays
cnode vault-rekey-superuser --staff-id boss --display-name "Site Admin" --email it@example.invalid
```

- [ ] With `boss` in the strip, re-key `dr-a` from the window with name and contact blank: "This staff ID has no
      vault entry here, as after a restore. Enter the member's display name and a phone or an email, then try again.
      Nobody was re-keyed." `boss`'s release was not spent (no attempt counted).
- [ ] Fill in the name and an email and press again: "dr-a has a new key. Their old passphrase no longer works." (a
      superuser approved: confirmed at once). `dr-a` signs with the new passphrase, on the same actor
      (`actor_event` shows a new `rotate-key` row for it).

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] *Forgotten passphrase*, *Change my passphrase* and the superuser's panel open, fill and submit by keyboard
      alone; *Enrol staff*'s new *admin* role is reachable in its list.
- [ ] Every field of the two new forms is announced by its label, and each contact field reads its note ("…it must work without any
      hospital login."); *Grant*/*Withdraw*, *Repudiate key* and *Confirm*/*Repudiate* are
      announced with the row they belong to (record if VoiceOver reads the button without its row).
- [ ] Each outcome sentence (re-key, change, grant, confirm, repudiate, "replaced", the expiry warning) is read once,
      whole, from its status line, and none speaks a passphrase.
- [ ] A double press on *Confirm* sends one act (the row's buttons are disabled while it is in flight).
- [ ] Nothing takes focus on its own when the worklist redraws.

**The window's DB-gated tests (CI runs them too,
[#905](https://github.com/cairn-ehr/cairn-ehr/issues/905)).** With the dev cluster (`CAIRN_TEST_PG` as in
`docs/developers/getting-started.md`), from `cairn-gui/`:

```bash
CAIRN_TEST_PG="host=127.0.0.1 port=5532 user=$USER dbname=cairn_test" \
  cargo test -p cairn-gui-tauri -- --nocapture   # no pipe: `| tail` or `| grep` would hide cargo's exit code
```

- [ ] No `skipped:` line, and `an_enroller_rekeys_from_the_window`, `a_replaced_sign_names_the_approver`,
      `a_superuser_grants_and_an_enroller_then_rekeys`, `a_repudiated_key_leaves_the_worklist_for_good` and
      `a_superuser_rekeys_a_restored_member_from_the_window` pass.
- [ ] Never beside `scripts/run-db-gated-tests.sh` on the same database (a shared schema replay deadlocks).

**What could not be run here.** Every gesture, stopwatch figure and the VoiceOver pass need the window and a human.
The doors behind them were run against throwaway databases by the slice's DB-gated tests on 2026-11-01.
`TEMPLATE.md` carries a matching block (*Enrol in person, re-key, change a passphrase, confirm*).

## 18. Write, autosave and sign a progress note (GUI sign-in slice 3a, ADR-0087)

The slice's gestures: **New note**, typing (saved by itself at the first keystroke, then at most once a second while typing, R14), an optional
**When it happened**, and **Sign note** with the signer strip of section 16. Paper counterpart: the progress sheet in
the bedside folder: pick it up, write (heading the entry with the time it happened, if not now), sign. **Live only**:
a `--mock` window lists no notes and refuses every note write ("fixture mode…").

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Open the editor | the press of *New note* | the caret blinking in *Progress note* | **≤ 1 s** |
| Sign a note, credential included | the first keystroke in the strip's Staff ID | "Signed — the note is on the chart." | **≤ 3 s** |
| Get a note back after a crash | the window reopened on the chart | the text back in the editor | **0 extra acts** |

Steps: writing and signing paper *N* = 3 (pick up the sheet, write, sign) → forced *M* = 3 (*New note*, type, sign) →
bundling target *K* = 3; a stated time is part of writing, as on paper. Reading a chart's notes 0 → 0 → 0. Getting a
note back after a crash: paper has no crash; *M* = 0. The write half of every sign is also timed by the node
(`gesture_kind = 'note-sign'`, section 5). **A figure outside its budget, or `M > N`, is the finding — file an issue;
never adjust the budget.**

**Setup.** Section 16's setup (the database with `cairn_pgx` 0.4.0, the owner connection, `cnode`, the logging check,
a superuser and the terminal passphrase) and `nurse-a` enrolled from the window. The section 2 chart. Launch as
section 3 with no `--key-hold-seconds`. The window keeps its terminal id in
`~/Library/Application Support/org.cairn-ehr.med-list/terminal-id` (macOS; the Tauri config directory elsewhere).
Read what the node holds with the owner connection:

```bash
notes()  { psql "$CONN" -c "SELECT left(narrative, 40) AS narrative, effective_basis, t_effective, recording_started, recording_ended FROM clinical_note ORDER BY t_effective"; }
drafts() { psql "$CONN" -c "SELECT left(p.narrative, 40) AS narrative, d.terminal_id, p.stated_time, p.last_keystroke FROM note_draft d JOIN note_draft_part p USING (draft_id) ORDER BY d.recording_started, p.seq"; }   # since 3b-1 (db/066) the text is in note_draft_part
```

- [ ] **The setup hook filled the terminal id.** After the first launch the file holds one UUID, and it is the same
      after a relaunch. A note typed straight after launch saves (no "this window is still starting" sentence).

> [!NOTE]
> **How *Past notes* reads a note, since the human pass of 2026-12-18.** Each part of a note reads "{its writer},
> {its time and date}" (e.g. "Nurse A, 19:30 18 Dec 2026 (stated)", or "Nurse A, no stated time · writing began 19:30
> 18 Dec 2026"), then its text, part after part. A note's byline ("signed by …", "written by ?… · signed by …", each
> " · co-signed by …", " · signed off by …", " · signed later by …" or " · re-signed by …", then " · {its time}") and
> its state line ("every part signed", "signed off by …") are read in its audit trail: the "1 part" or "{n} parts"
> disclosure at the note's foot, closed until opened. Trouble stays on the face, once, under the first line, in the
> node's words: "includes an unsigned part" or "includes a part whose signature this node cannot verify", then the
> full byline (without its time) of every part that is not signed, still owes a co-sign, or was signed or vouched for
> under an unconfirmed key, each part naming itself. Where a box in sections 18–26 quotes a byline or a state line,
> read it there.

**Measurement 1 — open the editor (≤ 1 s).** Press *New note*. Five runs (sign or reopen between runs: one draft is
written at a time).

- [ ] The editor shows with the caret in *Progress note*; *New note* is hidden and *Sign note* shown.
- [ ] Nothing is saved until something is typed (`drafts` lists no row for this press).

**Measurement 2 — write and sign (≤ 3 s).** Type `BP <90, [L] arm (R), see [x](http://example.org) \ ok`. Wait two
seconds, then type the strip's Staff ID and passphrase and press *Sign note*. Five runs, with and without a time in
*When it happened*.

- [ ] The listed note reads **exactly as typed**, under "{nurse-a's name}, {its time and date}"; its trail (*1 part*)
      reads "signed by" her name. `notes` shows the escaped narrative
      (`BP \<90, …`). Nothing was refused.
- [ ] With no time stated: the note's line reads "… no stated time · writing began HH:MM {date}", and `notes` shows
      `recording-started` with `t_effective` = `recording_started`. With a time: "… HH:MM {date} (stated)", basis
      `stated`.
- [ ] `recording_ended` is the last keystroke, not the press of Sign (the two-second wait shows as a gap).
- [ ] The press → outcome share of the gesture, and `ui_gesture_timing`'s `note-sign` row (section 5).
- [ ] **A partly typed time.** Type only part of *When it happened* (a date with no hour) and press *Sign note*: "the
      time it happened is only partly typed — finish it, or clear it if the note is about now". Nothing is signed and
      the text is kept. A saved stated time is not wiped by the partial one (`drafts` still shows it).
- [ ] **Read-only while signing.** In a second terminal, `psql "$CONN"` as the owner: `BEGIN; LOCK TABLE note_draft IN
      ACCESS EXCLUSIVE MODE;`. Press *Sign note*, then type in the editor and the time field: nothing appears and Sign
      is disabled. `ROLLBACK;` within 15 s: the sign completes with the text as it was at the press.
- [ ] **Stated seconds survive a reopen.** On this throwaway database only, give an open draft a time with seconds
      (`UPDATE note_draft_part SET stated_time = '2026-11-03T03:00:15+00' WHERE …`; `note_draft` before 3b-1), reopen the chart, and sign without
      touching the field: `notes` shows `t_effective` at `:15`.

**Measurement 3 — a crash loses nothing.** Type a note, wait two seconds, then kill the window hard
(`pkill -9 -f cairn-gui-tauri`, so no close-time save can run). Relaunch on the same chart.

- [ ] The draft is back in the editor, with its stated time, and the status line reads "unsigned draft · started … ·
      last typed …". Count every act before typing can continue (target 0). **Since 3b-1** a relaunch forgets who's here, and a
      draft reopens into the editor only once somebody has said who is writing: record the acts as they now are
      (expected: *Continue here* asks, one pick, then the editor) — section 19's Measurement 5 (#974).
- [ ] Kill it again within a second of a keystroke: record how much of the last typing was lost (the bound is the
      one-second save interval, R14).
- [ ] Stop the node's Postgres while typing: "not saved yet — your text is still here" shows and the text stays.
      *Sign note* says "This press signed nothing: …" and keeps the text. Start Postgres; the next keystroke saves.
- [ ] **Another terminal's draft.** Quit, move the terminal-id file aside, relaunch: the draft is listed, read-only,
      "… · being written at another terminal" (since 3b-1 with **Continue here**: do not press it here, section 19 times it). Put the file back and relaunch: it reopens in
      the editor (since 3b-1, after a who's-here pick).

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] *New note*, *Progress note*, *When it happened* and *Sign note* are reachable and usable by keyboard alone;
      Enter in the time field signs nothing.
- [ ] *Progress note* and "When it happened — leave empty if it is now" are announced by their labels.
- [ ] Each listed note is read part by part: its writer, time and date, then its text. A grade that is trouble
      ("authorship claimed, not verified here", "writer not known") is read under the first line; "signed by …" only in
      the trail, with its time, once *1 part* is opened. On a doubted linked pair (section 13's rig), the
      withheld-notes sentence is read.
- [ ] The status line (`#note-status`) is read once per change. **Record whether the sign sentence is read twice**:
      it lands on `#note-status` and on the chart's `#outcome`, both live regions.
- [ ] No dialog appears at any point, and nothing takes focus on its own after a sign or a re-read.

**What could not be run here.** Every gesture, stopwatch figure and the VoiceOver pass need the real window. The
editor was walked headlessly in Chromium only (sign-in slice 3a, Task 6): WebKit's `readOnly`, `datetime-local`'s
partial input and seconds, Tauri's argument casing for `note_draft_save` / `note_sign`, and the setup hook that fills
the terminal id were never seen in the real window. The doors were run against throwaway databases by the slice's
DB-gated tests on 2026-11-03. `TEMPLATE.md` carries a matching block (*Write, autosave and sign a progress note*).

## 19. Who's here, the idle re-lock and a draft's parts (GUI sign-in slice 3b-1, ADR-0088)

The slice's gestures: **Who's here?** (the button in the bar, or Ctrl+Shift+H, Cmd+Shift+H on macOS) and its picker,
the **Return to …** offer, the **idle re-lock**, writing **below a colleague's part**, and **Continue here** on a draft
held at another terminal. Paper counterpart: the progress sheet in the bedside folder. Whoever picks up the pen writes
below what is there, nobody rubs out a colleague's ink, an open folder is put away when its reader walks off, and the
sheet is carried to wherever you sit down to finish it. **Live, except one check:** `--mock` lists two fixture staff
(Dr B, Nurse A), so the picker, the bar and the hot key can be walked there, but it holds no drafts and refuses every
note write.

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Hot key to named, 50 staff on the node | the press of Ctrl/Cmd+Shift+H, a chart open | the bar reads "Writing as …" | **≤ 3 s** |
| Back at the chart after the re-lock | the first keystroke in the terminal passphrase | the chart on screen, header read | **≤ 10 s** |
| Continue here | the press of *Continue here* | the caret in *Progress note*, the draft's parts above | **≤ 1 s** |
| A switch mid-typing | the hot key pressed within a second of a keystroke | the switched-out writer's part, read back | **nothing lost** |

Steps: reading a chart 0 → 0 → 0 (no name asked) · writing and signing 3 → 3 (say who's here once per stint, type,
sign with only the passphrase, the staff ID prefilled) → 3 · adding to a colleague's draft 1 → 1 → 1 · finishing at
another terminal 1 (plus the walk) → 1 with the writer already named here, 2 (*Continue here* + the pick) with nobody
named (#974) · after a window restart 3a's 0 → about 2 (#974) · resuming after the re-lock 2 (plus the walk to the folder) → 3 (unlock,
pick yourself, *Return to …*) → 3, which the maintainer ruled is not an architecture defect (maintainer decision 3, recorded in ADR-0088 decision 5).
**A figure outside its budget, or another `M > N`, is the finding — file an issue; never adjust the budget.**

**Setup.** Section 18's setup, with **two** enrolled clinical members besides `boss`: `nurse-a` and `dr-b`, each
enrolled from the window (section 17) so each has a passphrase. Launch as section 3 (with `--key-hold-seconds 900`,
so a held key exists to be forgotten) plus `--idle-lock-minutes 1` for Measurement 3 only. For Measurement 1, add 48
placeholder members **on this throwaway database only** (they cannot sign: their sealed seed is a placeholder nobody
can release), so the directory holds 50 clinical staff:

```bash
psql "$CONN" -c "INSERT INTO vault_member (staff_id, display_name, role, actor_id, signing_key_id, sealed, contact_email, enrolled_by)
  SELECT 'staff-' || i, 'Staff ' || chr(64 + (i % 26) + 1) || i, CASE WHEN i % 3 = 0 THEN 'clinician' ELSE 'nurse' END,
         decode(md5('actor' || i), 'hex'), md5('k' || i) || md5('l' || i), '\x00', 's' || i || '@x', 'console'
    FROM generate_series(1, 48) i"
parts() { psql "$CONN" -c "SELECT d.draft_id, d.patient_id, d.terminal_id, p.seq, p.writer, left(p.narrative, 40) AS narrative, p.last_keystroke FROM note_draft d JOIN note_draft_part p USING (draft_id) ORDER BY d.recording_started, p.seq"; }
revs()  { psql "$CONN" -c "SELECT seq, writer, terminal_id, left(narrative, 30) AS narrative, saved_at FROM note_draft_revision ORDER BY rev"; }
signed() { psql "$CONN" -c "SELECT left(n.narrative, 30) AS narrative, n.refs, e.contributors FROM clinical_note n JOIN event_log e USING (event_id) ORDER BY n.recording_started"; }
```

**Measurement 1 — hot key to named (≤ 3 s).** A chart open, nobody typing. Press the hot key, type the first letters
of `dr-b`'s display name, and pick them (Enter picks the first match). Five runs with the person among this terminal's
recent people (listed first) and five with someone never picked here.

- [ ] The chart leaves the screen before the picker shows; the picker has no passphrase field; the search has focus.
- [ ] The bar reads "Writing as …" and the signer strip's Staff ID holds that person's staff ID; the passphrase field
      is empty. With `--key-hold-seconds 900` and a key held before the press, the strip no longer shows it held.
- [ ] The offer "Return to …" shows, focused, for a person who had a chart open here before under their name (picked
      from a list, registered, or already open when they were named, as a `--patient` chart is); it is never opened by
      itself. Esc dismisses it; Enter opens that chart. **Record what it shows after the name** (an age for a chart
      picked from a list, #673; the date of birth as typed for one they registered).
- [ ] *Don't know / just reading* names nobody ("Writer not known"); *Back* keeps the name as it was; Enter on an empty
      search picks nobody.

**Measurement 2 — a switch mid-typing loses nothing; a colleague writes below.** As `nurse-a`: *New note*, type
`obs stable, BP 120/80`, and press the hot key within a second of the last keystroke. Pick `dr-b`, reopen the chart.

- [ ] `parts` shows part 1 by `nurse-a` holding **every** character typed. Nothing `dr-b` types lands in it.
- [ ] As `dr-b`: Nurse A's part is drawn read-only above an empty editor, headed "?Nurse A". Type `plan: review 4h`:
      `parts` shows part 2 by `dr-b`. Switch back to `nurse-a` and type: part 3 by `nurse-a`, part 1 unchanged.
- [ ] `revs` shows one row per real change, each with its writer and terminal; an idle second adds none.
- [ ] Switch to `dr-b` and sign with the editor empty (only the passphrase typed). Three notes are listed, the `nurse-a` ones reading "written by
      ?Nurse A · signed by …". `signed` shows part 1 with `drafted` + `attested` contributors, part 2 with `authored`,
      and parts 2 and 3 each with an `addendum-to` ref to the part before. `parts` is empty, `revs` too.

**Measurement 3 — the idle re-lock (≤ 10 s back at the chart).** Relaunch with `--idle-lock-minutes 1`. Name
`nurse-a`, open a chart from a list, type a few words, then leave the terminal alone for a minute.

- [ ] The chart leaves the screen, the terminal lock shows with its passphrase field focused, the bar reads "Nobody has
      said who is at this terminal" and the strip's Staff ID is empty. `parts` holds the typed words.
- [ ] Time unlock → pick `nurse-a` → *Return to …* → the chart on screen; count the acts (budget 3).
- [ ] Typing steadily in any field, the terminal passphrase field included, never re-locks; leaving the window open
      with no touch while the lock-state poll runs does re-lock (a poll is not activity).
- [ ] Press *Sign note* and hold the sign (section 18's `LOCK TABLE note_draft` trick) past the minute: the re-lock
      waits until the sign settles. Record what the clinician is told (by ruling nothing on the lock screen, #970).

**Measurement 4 — Continue here (≤ 1 s), and the move.** Type a draft as `nurse-a`, quit, move the terminal-id file
aside (a new terminal id), relaunch and name `nurse-a`.

- [ ] The draft is listed "… · being written at another terminal", with *Continue here*. Time its press to the caret.
      The draft is now this terminal's (`parts`' `terminal_id`).
- [ ] With the editor open on it, move it away from the owner connection:
      `psql "$CONN" -c "SELECT cairn_note_draft_take('<draft id>', '<patient id>', 'elsewhere-test')"`. Type one more
      word: the status line says the note is now being continued at another terminal, and the editor keeps only the
      new word as a new draft of its own (`parts` shows two drafts). Repeat with no new typing (the editor closes, the
      sentence says everything was saved into it) and after editing the saved text (the whole editor is kept, and
      said so).
- [ ] **Signed in another window** (final review I1, #945). With the editor open on a draft here, press *Continue
      here* on it at a second terminal, add a line there and sign it. Type one more word here: the status line says
      "This note was signed in another window. What you typed since the last save is kept here as a new draft.", and
      the editor keeps only the new word, as a new draft of its own. Repeat pressing *Sign note* here instead of
      typing: the refusal ("already signed") is followed by the same sentence, and the editor is never left on the
      signed draft.

**Measurement 5 — resuming with nobody named (#974; ruled not an `M > N` defect, ADR-0089 decision 13).** Two
cases the plan's step counts left out. Count the acts and time each one, five runs: the counts are still recorded.

- [ ] **Continue here with nobody named.** As in Measurement 4, but relaunch and do NOT pick anyone first: the bar
      reads "Nobody has said who is at this terminal". Press *Continue here*: the picker opens. Pick `nurse-a`. Count the
      acts from the press to the caret in *Progress note* (paper 1; expected 2), and time them.
- [ ] **Reopening a draft after a window restart.** Type a draft as `nurse-a`, wait two seconds, kill the window hard
      (`pkill -9 -f cairn-gui-tauri`) and relaunch on the same chart. The draft is listed, not in the editor. Count every
      act before typing can continue (3a's target 0; expected about 2: *Continue here* + the pick), and time them. Also
      record whether the terminal lock asked for its passphrase first (it is a separate gatekeeping act).

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] The hot key, the picker (type, Enter, Tab to a name, *Don't know*, *Back*, Esc) and the offer work by keyboard
      alone; after the picker closes focus is on *Who's here?* (a chart open) or the search (no chart), never lost.
- [ ] The bar is read once when the name changes, and not at each lock-state poll.
- [ ] A colleague's part is read as "unverified Nurse A", then its text; a part with no writer as "writer not known".
- [ ] A signed note Nurse A typed and Dr B signed is read "unverified Nurse A, {its time and date}", and in its trail
      "written by unverified Nurse A · signed by Dr B" (#973), never with a bare "question mark"; one signed under
      "Don't know" reads "writer not known, …", and in its trail "writer not known · signed by Dr B".
- [ ] No dialog appears at any point.

**Not a fault: a part 2 refused at a peer** ([#948](https://github.com/cairn-ehr/cairn-ehr/issues/948), until it is
decided). A two-writer note signs part 2 as an `addendum-to` part 1, and set-union sync does not promise order. A peer
that holds the body's key and receives part 2 before part 1 refuses it, and the pull reports it as failed. Do not
chase it: the refused part is penned and re-offered, and the failure heals once part 1 has landed.

**What could not be run here.** Every stopwatch figure and the VoiceOver pass need the real window. The picker, the
bar, the hot key, the switch order, the parts, *Continue here*, the moved fork and the re-lock were walked headlessly
in Chromium only, against a stubbed `invoke` (sign-in slice 3b-1, Task 6; the signed-in-another-window fork, the
`mayBeSigned` mark and the spoken byline in the final fix wave); WebKit, Tauri's argument casing for
`whos_here_pick`, `note_draft_take` and `relock`, and real timers over a real minute were not. The doors were run
against throwaway databases by the slice's DB-gated tests. `TEMPLATE.md` carries a matching block (*Who's here, the
idle re-lock and a draft's parts*).

## 20. A draft left untouched goes in unsigned (GUI sign-in slice 3b-2a, ADR-0089)

The slice has no new gesture: the point is that **nobody acts**. A draft nobody has typed into for the site's
quarantine goes into the record by itself, node-signed, and reads "went in unsigned". Paper counterpart: an entry left
unsigned on the progress sheet. It stays in the folder, readable by anyone, plainly not signed, and nobody acts to put
it there. **Live only**: a `--mock` window holds no drafts and commits nothing.

**Budgets (the slice plan's §1.2).**

| What | Start | Stop | Budget |
|---|---|---|---|
| The tick commits an overdue draft | the draft's due time (`due` below) | its note's row in `clinical_note` | **≤ 60 s** |
| A chart open that commits first | the press that opens the chart | the header read, the note listed | **≤ the single-chart open + 200 ms** |
| Reading a note that went in unsigned | — | — | **0 acts** |

Steps: walking away from a draft paper *N* = 0 → forced *M* = 0 → target *K* = 0; reading a note that went in
unsigned 0 → 0 → 0; setting the quarantine is not a clinical act (the owner, at the console, once). **A delay, not
an `M > N` case:** paper's unsigned entry is in the folder at once, Cairn's only after the quarantine. **A figure
outside its budget, or an `M > N`, is the finding — file an issue; never adjust the budget.**

**Setup.** Section 19's setup (`nurse-a` and `dr-b` enrolled from the window) and **two** charts, A and B (the
section 2 chart and one more). Launch as section 3, with the node's terminal service running (section 38's setup):
since [ADR-0109](../../../docs/spec/decisions/0109-the-terminal-service-and-the-keyless-window.md) the service commits
overdue drafts, never the window. Set the quarantine to two minutes at the console, and put it back at the end:

```bash
cnode note-set-quarantine --minutes 2     # prints: a draft left untouched for 2 minutes goes into the record unsigned
cnode note-set-quarantine --default       # at the end: 180 minutes (the default)
due()    { psql "$CONN" -c "SELECT d.draft_id, q.due, q.overdue, q.stuck, clock_timestamp() AS now FROM note_draft d, cairn_note_drafts_due(d.patient_id) q WHERE q.draft_id = d.draft_id"; }
went()   { psql "$CONN" -c "SELECT left(n.narrative, 30) AS narrative, e.contributors, e.signer_key_id, s.by_timer FROM clinical_note n JOIN event_log e USING (event_id) LEFT JOIN note_draft_spent s ON s.event_id = n.event_id ORDER BY n.recording_started"; }
```

`parts`, `revs` and `signed` are section 19's helpers.

**Measurement 1 — the tick (≤ 60 s past due), with the window on another chart.** As `nurse-a` on chart A: *New
note*, type `obs stable`. Switch to `dr-b`, reopen chart A and type `plan: review 4h` below (a two-writer draft).
Note the `due` time and check the first box below **while still on chart A, before it is due**. Then open chart B and
leave the terminal alone (with `--idle-lock-minutes` above 3, so the re-lock does not close chart B first), and watch
the log in a second terminal with `\watch 1` on `went`'s query. Five runs.

- [ ] On chart A, before it is due, the draft reads "… · goes into the record unsigned at HH:MM if nobody types in
      it", HH:MM matching `due`.
- [ ] Record the seconds from `due` to the rows appearing (budget ≤ 60 s). `went` shows **two** notes:
      `[{nurse-a's key, drafted}, {node, recorded}]` and `[{dr-b's key, drafted}, {node, recorded}]`, both signed by
      the node key, the second an `addendum-to` the first (`signed`). `parts` and
      `revs` are empty. `by_timer` is true on the FIRST note's row only (the spend names the first event;
      the second's reads empty).
- [ ] Open chart A: one note of two parts (the second adds to the first), read "?Nurse A, {its time and date}" and
      "?Dr B, {its time and date}" over their texts, with "includes an unsigned part" under the first line; its trail
      reads "written by ?Nurse A · went in unsigned" and "written by ?Dr B · went in unsigned". No "signed by"
      anywhere on it.

> [!NOTE]
> **Measurement 2 is retired (ADR-0109).** The window no longer commits before a chart read, so an overdue draft
> reads "overdue — not in the record yet; the node's terminal service puts it in unsigned at its next check" until the
> service's next tick (≤ 60 s). Section 38 Measurement 5 times that tick with no window open. The text below is kept
> as it was run before.

**Measurement 2 — a chart open that commits first (≤ the single-chart open + 200 ms).** Quit the window so no tick
runs. Leave a draft on chart A until `due` says `overdue` is true. Relaunch on chart B, then open chart A from a list
before the first tick (it waits a minute after launch). Five runs, and five opens of chart A with no draft for the
baseline.

- [ ] Chart A shows the note, "went in unsigned", and no draft. Record the open times against the baseline.

**Measurement 3 — typing into a just-committed draft.** With the editor open on chart A's draft, stop typing past
`due` and wait for the tick (`went` shows the note). Then type `; later: BP 90/60`.

- [ ] The status line reads "This note went into the record unsigned after it was left untouched. What you typed
      since the last save is kept here as a new draft.", and the editor holds only the new text, as a new draft
      (`parts` shows a new draft id). Repeat, but after the commit first delete a word of the text that was saved, then
      type: the status line reads the "Everything on this screen is kept here as a new draft; what was saved before is
      also in that note." sentence, and the whole editor is kept.
- [ ] Repeat pressing *Sign note* instead of typing (with the passphrase typed): "This press signed nothing: this
      note had already gone into the record unsigned — nothing was signed", then the new-draft sentence above (or
      the editor closes, when nothing was unsaved). Nothing is signed (`went`).

**Measurement 4 — a stuck draft (on this throwaway database only).** Leave a draft by `nurse-a`, then remove her
member row as the owner: `psql "$CONN" -c "DELETE FROM vault_attempt WHERE staff_id = 'nurse-a'; DELETE FROM
vault_member WHERE staff_id = 'nurse-a'"`. Check the first box **at once, before `due`**; then wait past `due` and
two ticks.

- [ ] Before `due`: `due` already shows `stuck` true, and the draft reads "… · cannot go into the record by itself —
      a writer of it is no longer enrolled on this node; it can go in only once they are enrolled again" (no time).
- [ ] After `due` and two ticks: the draft is still there (`parts`), nothing went in (`went`), and it reads "… ·
      overdue, but cannot go into the record by itself — a writer of it is no longer enrolled on this node; it goes in
      once they are enrolled again".
- [ ] The terminal service's stderr says the draft once, not at every tick (before ADR-0109: the window's).

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] A note that went in unsigned is read "written by unverified Nurse A · went in unsigned", never with a bare
      "question mark", and never "signed".
- [ ] A draft's due words are read with the draft, and the overdue and stuck sentences in full.
- [ ] The committed sentence on `#note-status` is read once.
- [ ] No dialog appears at any point.

**What could not be run here.** Every stopwatch figure and the VoiceOver pass need the real window. The commit door,
the race, the stuck case and the grade were run against throwaway databases by the slice's DB-gated tests, and the
pre-read commit by `cairn-gui-tauri`'s DB-gated tests (CI runs those too, #905). The committed fork was walked
headlessly in Chromium only, against a stubbed `invoke` (sign-in slice 3b-2a, Task 4); WebKit, a hidden or
minimised window's tick over a real minute, and Tauri's runtime spawning the tick were not seen. `TEMPLATE.md`
carries a matching block (*A draft left untouched goes in unsigned*).

## 21. Throw away your own draft (GUI sign-in slice 3b-2b, ADR-0090)

The slice's gesture: **Discard draft**, beside *Sign note*, with the signer strip of section 16. The draft leaves the
chart's drafts; the log keeps a signed record of what it said, and the chart lists it as one closed line, "Draft
discarded by Nurse A · HH:MM", its text behind a click. Paper counterpart: tearing up your own page before it goes in
the folder. You cannot tear a colleague's writing out of it. **Live only**: a `--mock` window holds no drafts and
refuses every note write ("fixture mode…").

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Discard a draft, credential included | the first keystroke in the strip's Staff ID | "Discarded. The draft is gone from the chart; the record keeps what it said." | **≤ 3 s** (Sign's, section 16) |
| See that a draft was discarded | — | — | **0 acts** (the marker is in the list) |
| Read what it said | the marker | its text | **1 press** |

Steps: discarding your own draft paper *N* = 1 (tear it up) → forced *M* = 1 (*Discard draft* + the strip, counted as
Sign is) → target *K* = 1; a draft of unknown writing 1 → 1 → 1; a draft holding a colleague's part: paper permits no
tear-up → refused; it goes in by the timer, or stays stuck (section 20) → no gesture. The write half is also timed by the node
(`gesture_kind = 'note-discard'`, section 5). **A figure outside its budget, or an `M > N`, is the finding — file an
issue; never adjust the budget.**

**Setup.** Section 19's setup (`nurse-a` and `dr-b` enrolled from the window) and the section 2 chart. Launch as
section 3. `parts` is section 19's helper; add:

```bash
discards() { psql "$CONN" -c "SELECT e.event_id, e.signer_key_id, e.contributors, e.t_effective, d.parts FROM clinical_note_discard d JOIN event_log e USING (event_id) ORDER BY e.t_effective"; }
spends()   { psql "$CONN" -c "SELECT draft_id, event_id, spent_at, by_timer, discarded_by FROM note_draft_spent ORDER BY spent_at"; }
```

**Measurement 1 — discard your own draft (≤ 3 s).** As `nurse-a`: *New note*, type `obs stable, BP 120/80`, wait two
seconds, then type the strip's Staff ID and passphrase and press *Discard draft*. Five runs.

- [ ] Record the time from the first keystroke in the Staff ID to "Discarded. The draft is gone from the chart; the
      record keeps what it said." (budget ≤ 3 s), and `ui_gesture_timing`'s `note-discard` row (section 5).
- [ ] No dialog. The editor closes; the draft is gone from the drafts (`parts`); no note was added.
- [ ] `discards` shows one event, signed by nurse-a's key, contributors `[{nurse-a's key, authored}, {node,
      recorded}]`, one part with `writer` `discarder` and the text as typed (escaped, as a note's is). `spends` shows
      its spend with `discarded_by` = nurse-a's key and `spent_at` = the event's `t_effective`.
- [ ] Repeat with an empty editor (*New note*, type a letter, delete it, *Discard draft*): "Discarded. The draft was
      empty, so nothing was kept." No event, no spend, no marker.
- [ ] With the strip empty and no key held, press *Discard draft*: "Not discarded: Enter your staff ID and passphrase
      to discard this draft." A key refusal under Discard never says "sign" (PR #984 review).

**Measurement 2 — a colleague's draft.** As `nurse-a` type `obs stable`; switch to `dr-b` and reopen the chart (Nurse
A's part is drawn read-only above dr-b's editor, as in section 19, Measurement 2), then press *Discard draft* with
dr-b's credential.

- [ ] The status line reads "Not discarded: someone else wrote part of this draft, and only its writer may throw
      their part away — nothing was thrown away; your text is still here." The draft is
      still there with nurse-a's part (`parts`), the editor still holds any text dr-b typed (it is saved again), and
      `discards` and `spends` are unchanged.
- [ ] Reopen the chart: the draft row's words say when it goes into the record unsigned (section 20's words), and the
      window offers no other step. (The editor itself shows no such line: #988.)

**Measurement 3 — a stuck draft (on this throwaway database only).** Leave a draft by `nurse-a`, then remove her
member row as the owner (section 20, Measurement 4's two `DELETE`s). As `dr-b`, reopen the chart and press *Discard
draft*.

- [ ] The same "Not discarded: someone else wrote part of this draft …" sentence; the draft is kept. Reopen the
      chart: the draft row's words say "stuck" (section 20's stuck sentence), never a time.

**Measurement 4 — a discard during the debounce.** As `nurse-a`, type `obs stable` and, within half a second of the
last keystroke, type `; recheck 1h` and press *Discard draft* at once (the strip filled beforehand).

- [ ] The marker's text (and `discards`' part) ends `; recheck 1h`: the audit copy holds what was on screen, not the
      last autosave.

**Measurement 5 — a who's-here switch during a discard.** Press *Discard draft* and, before the outcome shows, press
the hot key (Ctrl+Shift+H, Cmd+Shift+H on macOS).

- [ ] The picker opens only after the discard settles, and says "Your draft was discarded." above its heading. With
      the strip's passphrase wrong, it says "Your draft was NOT discarded — open the chart to see where it stands."
      It never says "signed".

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] *Discard draft* is reached by Tab after *Sign note* and pressed with Space or Enter; both are down while it runs.
- [ ] The marker is a closed disclosure ("Discarded drafts" list): VoiceOver reads its summary line and that it is
      collapsed; Space or Enter opens it, and each part's heading and text are read; the text is read as typed (markup
      characters as characters).
- [ ] The outcome on `#note-status` is read once; a refusal's sentence in full.
- [ ] No dialog appears at any point.

**Chromium and WebKit.** The window is WebKit (Tauri on macOS). Compare each step above with the headless walk
(below), and note any difference: the disclosure's keyboard behaviour, focus after the editor closes, and the
read-only editor during the discard.

**What could not be run here.** Every stopwatch figure and the VoiceOver pass need the real window. The door, the
rule, the race with a Sign, the commit-time refusal and the marker read were run against throwaway databases by the
slice's DB-gated tests, and the window's discard by `cairn-gui-tauri`'s DB-gated tests (CI runs those too, #905).
The button, the marker, a refusal, the debounce and a switch during a discard were walked headlessly in Chromium and
WebKit (Playwright, against a stubbed `invoke`; sign-in slice 3b-2b, Task 6); the real Tauri window, its argument
casing and VoiceOver were not seen. `TEMPLATE.md` carries a matching block (*Throw away your own draft*).

## 22. Add to a note, and read a note with its parts (GUI sign-in slice 3c-1, ADR-0091)

The slice's gestures: **Add to this note** on a signed note of the chart on screen, then type and *Sign note* with
section 16's strip; and reading a **compound note**: part after part, each part's "{its writer}, {its time and date}"
line above its text, any trouble ("includes an unsigned part") under the first line, and at the foot a closed **"{n}
parts"** disclosure, the audit trail, holding the state line and each part with its own heading (since the human pass
of 2026-12-18; until then a heading, a state line and "Added: …" seam lines). Paper counterpart: writing below an entry
on the progress sheet and signing; the page reads as one entry, and the handwriting shows who wrote which lines.
**Live only**: a `--mock` window holds no notes and refuses every note write ("fixture mode…").

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Add to a note and sign it, credential included | the first keystroke in the strip's Staff ID | the addendum inside the note, the editor closed | **≤ 3 s** (Sign's, section 16) |
| Open a compound's parts | the press on "{n} parts" | every part's heading and text on screen | **≤ 1 s** |
| See that a note includes an unsigned part | — | — | **0 acts** (the line under its first line) |

Steps: adding to a note and signing it paper *N* = 3 (find the entry, write below it, sign) → forced *M* = 3 (*Add to
this note*, type, Sign + the strip) → target *K* = 3; reading a note with additions 0 → 0 → 0; seeing who wrote which
part, and when, 0 → 0 → 0 (each part's own line); adding to a linked chart's note 3 → 3 →
**4** (open that chart first; a UI limit, #993). The write half is timed by the node (`gesture_kind = 'note-sign'`,
section 5). **A figure outside its budget, or an `M > N`, is the finding — file an issue; never adjust the budget.**

**Setup.** Section 19's setup (`nurse-a` and `dr-b` enrolled from the window) and the section 2 chart, with one
signed note on it by `nurse-a` (*New note*, `obs stable, BP 120/80`, a stated time, *Sign note*). Launch as section 3.
`signed` is section 19's helper (it shows each note's `refs`).

**Measurement 1 — add to a note and sign it (≤ 3 s).** As `dr-b`: press *Add to this note* on Nurse A's note. Five
runs: the first on Setup's note; before each later run, sign a new note as `nurse-a` (Setup's steps) and add to that
one.

- [ ] The editor opens with "Adding to the note of {its time}" above the text box. With nobody named at who's here,
      the picker asks first and the editor opens only once it is answered.
- [ ] Type `reviewed, plan unchanged`, then the strip's Staff ID and passphrase, then *Sign note*. Record the time
      from the first keystroke in the Staff ID until the addendum shows inside Nurse A's note (budget ≤ 3 s), and
      `ui_gesture_timing`'s `note-sign` row.
- [ ] No dialog. The chart shows ONE note: "Nurse A, {its time and date}" ABOVE her text, then "Dr B, {the addendum's
      time and date}" above the addendum's words, with no "signed by" and no "every part signed" on its face; then a
      closed "2 parts", which opens on "every part signed" and each part's byline. `signed` shows the addendum's `refs`
      as `[{"rel": "addendum-to", "event": <Nurse A's note>}]`. The note keeps its place in the list (it is placed by
      Nurse A's time, not the addendum's).
- [ ] Press *Sign note* within half a second of the last keystroke of a new addendum: it still lands inside the note,
      never as a new note.
- [ ] Close the window mid-addendum (text typed, not signed) and relaunch: the draft reopens with its "Adding to …"
      line, and signs inside the note.
- [ ] Two terminals (or two windows on two terminal ids), `nurse-a` and `dr-b`, each add to the same note and sign
      within a few seconds of each other: both addenda show inside the one note, in the order they were begun.

**Measurement 2 — read a note with its parts (≤ 1 s).** Let a draft added to a note go in by the timer (section 20,
quarantine set low), so one part went in unsigned.

- [ ] "includes an unsigned part" reads under the note's first line with no press, and the timer's part's own line
      names its writer with the `?` ("?{its writer}, {its time and date}"); its "went in unsigned" is in the trail.
- [ ] Press "3 parts" (or however many): record the time until every part's heading and text are on screen (budget
      ≤ 1 s). Each part reads with its own writer and how it went in ("went in unsigned" for the timer's part).

**Measurement 3 — the orphan heading (on this throwaway database only).** First, as `dr-b`, press *Add to this
note* on Nurse A's note (Setup's), type a line and leave the draft unsigned, with section 20's quarantine back above a
few minutes so the timer does not commit it. Then, as the owner, hide Nurse A's note from the read:
`psql "$CONN" -c "DELETE FROM clinical_note WHERE event_id = '<Nurse A's note>'"`. Reopen the chart.

- [ ] The addendum shows as a note of its own, its first line led by "Adds to a note not shown here · ", never as an
      ordinary note. The unsigned draft started before the `DELETE` reads "Adding to a note not shown here".
- [ ] Put the row back (`psql "$CONN" -c "SELECT cairn_reproject('clinical.note.')"`) and reopen the chart: one note
      again.

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] *Add to this note* is reached by Tab and pressed with Space or Enter; VoiceOver reads it as "Add to this note:
      {the note's time}", so a list of notes is not a list of identical buttons. A linked chart's note has none.
- [ ] The "{n} parts" disclosure is read as collapsed; Space or Enter opens it, and each part's heading and text are
      read; a claimed name reads "unverified …" (section 19).
- [ ] The "Adding to …" line is read with the editor; the note's first line, and any trouble under it, are read BEFORE
      the note's text.
- [ ] Each part's own line is read before its text, naming that part's writer, time and date; a claimed name reads
      "unverified …", never a bare `?`. Tab and the arrow keys reach no such line as a control (it is text).
- [ ] No dialog appears at any point.

**Chromium and WebKit.** The window is WebKit (Tauri on macOS). Compare each step above with the headless walk
(below), and note any difference: the disclosure's keyboard behaviour, focus when Add opens the editor, and whether a
button drawn before the editor opened is still on screen (it does nothing, #994).

**What could not be run here.** Every stopwatch figure and the VoiceOver pass need the real window. The doors, the
floor rule, the header-sourced target, the timer's addendum, two addenda signed at once and #948's penned refusal were
run against throwaway databases by the slice's DB-gated tests, and the window's commands by `cairn-gui-tauri`'s
DB-gated tests (CI runs those too, #905). The compound, "Add to this note", the "Adding to …" line, a reopened
addendum draft and the target on every save and Sign were walked headlessly in Chromium and WebKit (Playwright,
against a stubbed `invoke`; sign-in slice 3c-1, Task 6), and the heading-above-the-text order and the seam lines
again in the final fix wave; the face of 2026-12-18 (each part's line over its text, trouble under the first line, the
trail at the foot) in section 46's walk; the real Tauri window, its argument casing (`addendumTo`)
and VoiceOver were not seen. `TEMPLATE.md` carries a matching block (*Add to a note*).

## 23. Sign off a note, and sign your own earlier part later (GUI sign-in slice 3c-2, ADR-0092)

The slice's gestures: **Sign off this note** on a note that still needs a sign-off, with section 16's strip; and an
addendum's **Sign note** that also signs the writer's own earlier unsigned part, which the editor names on its "Your
signature also covers …" line before the press. The chart's new words are: "(student)" and "— not co-signed" on a
student's signed part; "(signer unconfirmed)"; a vouch's " · signed later by …", " · signed off by …" or " ·
co-signed by …"; and the state line "signed off by …". Paper counterpart: a supervisor countersigning beneath a
student's entry, and a nurse who comes back, writes a line and signs, covering her own earlier unsigned line.
**Live only**, like section 16.

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Sign off a note, credential included | the first keystroke in the strip's Staff ID | "Signed off — …" on screen and the byline re-read | **≤ 3 s** (Sign's, section 16) |
| Finish your own unsigned note | the press of *Add to this note* | the addendum inside the note, the earlier part reading "signed later by …" | Sign's **≤ 3 s** from the strip's first keystroke |
| See that a student's part is not yet countersigned | — | — | **0 acts** (the byline, on the note's face while the co-sign is owed) |

Steps: countersigning a note paper *N* = 2 (read, sign) → forced *M* = 2 (*Sign off this note*, the strip's
passphrase) → target *K* = 2; finishing one's own unsigned note 3 → 3 (*Add to this note*, type, Sign) → 3; seeing
a student's part not yet countersigned 0 → 0 → 0. The write half is timed by the node (`gesture_kind =
'note-sign-off'` for the sign-off, `'note-sign'` for the addendum, section 5). **A figure outside its budget, or an
`M > N`, is the finding — file an issue; never adjust the budget.**

**Setup.** Section 19's setup (`nurse-a` and `dr-b` enrolled from the window) and the section 2 chart. Enrol from
*Enrol staff*, approved by `boss`, two students: `sam` ("Sam") and `sue` ("Sue"), each with role **student**. The
role list offers *student* after *nurse*, in *Enrol staff* and in the re-key form. For Measurement 3 you also need a
member whose key is still **unconfirmed**: one an enroller approved and no superuser has confirmed (section 17's
`locum-b`, or enrol one the same way). Check with section 17's `cairn_key_confirmation` query. Launch as section 3.
`signed` is section 19's helper. Add:

```bash
vouches() { psql "$CONN" -c "SELECT a.target, a.act, a.role, m.staff_id AS by, a.patient_id FROM clinical_note_attestation a LEFT JOIN vault_member m ON m.signing_key_id = a.signer_key_id ORDER BY a.hlc_wall, a.hlc_counter"; }
```

**Measurement 1 — sign off a student's note (≤ 3 s).** As `sam`: *New note*, `obs stable, BP 120/80`, a stated time,
*Sign note*. Five runs, each on a new note of Sam's.

- [ ] Sam's note reads "Sam, {its time and date}" and, under it, "signed by Sam (student) — not co-signed (no
      supervisor recorded)" (the suffix since
      slice 3c-3a: nobody supervises Sam, section 25) and offers *Sign off this note*. A note `dr-b` signed alone offers
      none.
- [ ] As `dr-b` (who's here and the strip): record the time from the first keystroke in the strip's Staff ID, through
      the press of *Sign off this note*, until "Signed off — every part of this note now carries your signature."
      shows and the note is re-read (budget ≤ 3 s), and `ui_gesture_timing`'s `note-sign-off` row.
- [ ] No dialog. The line under "Sam, …" is gone; the trail's byline reads "signed by Sam (student) · co-signed by Dr
      B", with no "— not co-signed", and the button is gone. `vouches` shows one row: Sam's note, `sign-off`,
      `co-signed`, by `dr-b`, on Sam's chart.
- [ ] Sue presses *Sign off this note* on another of Sam's notes: it reads "… · co-signed by Sue (student)" and STILL
      "— not co-signed", and the button stays. With no supervisor recorded, only a non-student's co-sign clears the mark
      (ADR-0094 decision 13).
- [ ] Sam presses *Sign off this note* on his own note: "You have already signed every part of this note. Nothing
      more was signed." Nothing is written.
- [ ] Two terminals, both showing one of Sam's notes. On one, `nurse-a` adds to it and signs. On the other, `dr-b`,
      without reopening the chart, presses *Sign off this note*: "This note changed since it was shown — read the
      chart again, then sign it off. Nothing was signed." The pane re-reads, and *Sign off this note* is still offered
      on the note, now two parts.
- [ ] While a sign-off press is in flight, *New note*, *Add to this note* and *Continue here* do nothing, and the
      button is down until the press settles.

**Measurement 2 — finish your own unsigned note (≤ 3 s), and the covers line.** As `nurse-a`, write a note and let
it go in by the timer (section 20, quarantine set low; put it back above a few minutes afterwards). It reads
"written by ?Nurse A · went in unsigned · …".

- [ ] With who's here naming `nurse-a`, press *Add to this note*. Below "Adding to the note …" the editor reads "Your
      signature also covers your earlier unsigned part of this note: begun {its time}" (or its stated time with
      "(stated)", if one was stated). It is text, not a question, and nothing is asked before the press.
- [ ] Type `reviewed, all done`, fill the strip as `nurse-a`, press *Sign note*: "Signed — the note is on the chart.
      Your earlier unsigned part now reads as signed." Record the time (budget ≤ 3 s). The note's face no longer reads
      "includes an unsigned part"; in its trail the first part's byline ends " · signed later by Nurse A" and the
      state line reads "every part signed".
- [ ] Close the window mid-addendum (text typed, not signed) and relaunch. The draft reopens with its "Adding to …"
      line AND its covers line, and its Sign covers the part.
- [ ] **Review Focus 1.** Repeat with a fresh unsigned part of `nurse-a`'s. Who's here names `nurse-a`, but fill the
      strip as `dr-b`. The covers line names Nurse A's part. Sign: "Signed — the note is on the chart. 1 listed part(s)
      were not covered: not yours by key, or already signed." Nurse A's part still reads "went in unsigned" with no
      "signed later by", and `vouches` has no new row.
- [ ] As `dr-b`, sign off that note: the state line reads "signed off by Dr B", and the timer's part reads "… · signed
      off by Dr B".

**Measurement 3 — the unconfirmed mark.** As the unconfirmed member, sign a note. Its byline reads "signed by {them}
(signer unconfirmed)". Make a note of two parts nobody has signed off: as `dr-b`, write and sign a note; as
`nurse-a`, add to it and sign. As the unconfirmed member, press *Sign off this note* on it: under its first line each
part now reads "signed by … · co-signed by {them} (signer unconfirmed)", though every part is signed. As `boss`,
*Confirm* their key (section 17), then reopen the chart: the marks are gone.

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] *Sign off this note* is reached by Tab and pressed with Space or Enter. VoiceOver reads it as "Sign off this
      note: {the note's time}", so a list of notes is not a list of identical buttons.
- [ ] The trouble words "(student) — not co-signed" and "(signer unconfirmed)" (a vouch's included) are read under the
      note's first line, before its text; each " · co-signed by …" / " · signed later by …" is read in the trail. A
      claimed name still reads "unverified …" (section 19).
- [ ] The covers line is read with the editor, after the "Adding to …" line and before the text box.
- [ ] The outcome lines ("Signed off — …", "This note changed …", "You have already signed …") are read when they
      appear.
- [ ] No dialog appears at any point.

**Chromium and WebKit.** The window is WebKit (Tauri on macOS). Compare each step with the headless walk below and
note any difference: focus after a sign-off re-reads the pane; whether a button drawn before the editor opened is
still on screen (it does nothing, #994, now *Sign off this note* too); a forked draft's covers line (#1001).

**What could not be run here.** Every stopwatch figure and the VoiceOver pass need the real window. Several things
were run against throwaway databases by the slice's DB-gated tests: the floor at both doors, the projection, the
read's two checks, the sign-off as shown, two sign-offs at once, an unplaceable signer's part, a shredded part, and
the addendum's vouch with key and claim differing. The window's commands were run by `cairn-gui-tauri`'s DB-gated
tests (CI runs those too, #905). The button, the gate, the in-flight guards, the covers line and `alsoVouches` on
Sign were walked headlessly in Chromium only (Playwright, against a stubbed `invoke`; sign-in slice 3c-2, Task 6).
WebKit, the real Tauri window, its argument casing (`shownParts`, `alsoVouches`) and VoiceOver were not seen.
`TEMPLATE.md` carries a matching block (*Sign off a note*).

## 24. A repudiated signature counts as unsigned, until its writer re-signs (GUI sign-in slice 3c-3b, ADR-0093)

The slice's gesture: the real person's **Sign off this note** on their own part, signed under a key a superuser has
since repudiated, with section 16's strip. The chart's new words are: " (key had been repudiated)" after a signer's
name; " — counts as unsigned" on such a part until it is re-signed; " · re-signed by …" on the vouch that re-signs
it; and the state line "includes an unsigned part" on a note of two or more parts that holds one. Paper counterpart:
an entry signed by an impostor is annotated, never torn out, and the real clinician reads it and signs it again.
**Live only**, like section 16.

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Re-sign one's own repudiated part, credential included | the first keystroke in the strip's Staff ID | "Signed off — …" on screen and the byline re-read | **≤ 3 s** (Sign's, section 16) |
| See that a part's signature no longer counts | — | — | **0 acts** (the byline, or the state line, on the note's face) |

Steps: seeing that a part's signature no longer counts paper *N* = 1 (find and read the annotation) → forced *M* =
0 → target *K* = 0; the real person re-signing 2 (read, sign) → 2 (*Sign off this note*, the strip's passphrase) →
2. Finding the parts to re-sign is chart by chart until slice 3c-3c's person menu (ADR-0093 (e)). The write half is
timed by the node (`gesture_kind = 'note-sign-off'`, section 5). **A figure outside its budget, or an `M > N`, is
the finding — file an issue; never adjust the budget.**

**Setup.** Section 23's setup (`nurse-a`, `dr-b`, the student `sam`, the section 2 chart, its `vouches` helper),
and section 16's superuser `boss`. Launch as section 3. Add:

```bash
conf() { psql "$CONN" -c "SELECT staff_id, cairn_key_confirmation(signing_key_id) FROM vault_member ORDER BY staff_id"; }
```

**Measurement 1 — the mark, and a colleague clears nothing.** As `nurse-a`: *New note*, `obs stable`, *Sign note*;
then *Add to this note*, `reviewed`, *Sign note* again, so the note has two parts. Then sign five more one-part notes
of hers, a second two-part note of hers alone (`fluids`, then `reviewed`), and a note two people write: she signs
`bp 120/80`, then `dr-b` presses *Add to this note*, types `agree`, *Sign note* — all for Measurement 2. As `boss`,
in *Superuser: enrollers and keys*, press *Repudiate key* on `nurse-a`'s row ("The key is repudiated. Give the member
a new key from the re-key form."). `conf` says `repudiated` for her. Re-key her from *Forgotten passphrase* with
`boss` in the strip (section 17): the same person, a new key; `conf` now says `confirmed` for her (a superuser's re-key is confirmed at once).

- [ ] Reopen the chart. Under each of Nurse A's notes' first line, with nothing opened, each of her parts reads
      "signed by Nurse A (key had been repudiated) — counts as unsigned", led on her two-part notes, and on the note
      she and Dr B wrote, by "includes an unsigned part; ". The old signature is still named: nothing is struck from
      the chart. *Sign off this note* is offered.
- [ ] As `dr-b`, press *Sign off this note* on the first two-part note (`obs stable`): "Signed off — every part of this
      note now carries your signature." Each part now reads "… — counts as unsigned · signed off by Dr B" (still on the
      face, under the first line), the state line still reads "includes an unsigned part", and NOT "signed off by Dr B".
      `vouches` shows Dr B's rows as `sign-off`, **`attested`** (never `co-signed`).
- [ ] Dr B's button is still offered. Pressing it again answers "You have already signed every part of this note.
      Nothing more was signed." (ADR-0093 (c), #1008: record it, it is known).

**Measurement 2 — the real person re-signs (≤ 3 s).** As `nurse-a` on her NEW key.

- [ ] On the first two-part note she is offered *Sign off this note* and is NOT told "You have already signed every
      part …". After her press each part reads "signed by Nurse A (key had been repudiated) · signed off by Dr B ·
      re-signed by Nurse A", with no "— counts as unsigned", and the state line reads "signed off by Dr B". No
      dialog.
- [ ] On her second two-part note, which no colleague touched, her one press re-signs both parts: each reads
      "signed by Nurse A (key had been repudiated) · re-signed by Nurse A", and the state line reads "signed off by
      Nurse A" (ADR-0093 decision 10). `vouches` shows her rows as `sign-off`, `attested`.
- [ ] The known gap (ADR-0093 (h), #1011): on the note she and Dr B wrote, her press to re-sign her own part also
      vouches Dr B's. His part reads "signed by Dr B · co-signed by Nurse A", the state line reads "signed off by
      Nurse A", and `vouches` shows her row on Dr B's part as `co-signed`. On paper she would initial only her own
      entry. Record it.
- [ ] Time her press on the five one-part notes: from the first keystroke in the strip's Staff ID until "Signed off
      — …" shows and the note is re-read (budget ≤ 3 s), and `ui_gesture_timing`'s `note-sign-off` row. Each then
      reads "signed by Nurse A (key had been repudiated) · re-signed by Nurse A".
- [ ] A student: as `sam`, sign a note; repudiate and re-key `sam`. The part reads "signed by Sam (student) (key had
      been repudiated) — counts as unsigned", with no "— not co-signed" beside it. Note how the two parentheses read
      to a clinician. After Sam re-signs, it reads "… — not co-signed (no supervisor recorded) · re-signed by Sam (student)". Then `dr-b`
      presses *Sign off this note*: it reads "signed by Sam (student) (key had been repudiated) · re-signed by Sam
      (student) · co-signed by Dr B", the mark cleared, and `vouches` shows Dr B's row as `co-signed`.
- [ ] The known gap (ADR-0093 (d), #1010): on another of Sam's notes, `dr-b` signs off BEFORE Sam re-signs. After
      Sam's re-sign the part reads "— not co-signed (no supervisor recorded) · signed off by Dr B · re-signed by Sam
      (student)". Since slice 3c-3a *Sign off this note* stays offered: Dr B's press answers "You have already signed
      every part of this note. Nothing more was signed.", and another clinician's press co-signs the part and clears
      the mark (ADR-0094 (b)). Record it.

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] Each part's "(key had been repudiated) — counts as unsigned", one-part note or longer, is read under the note's
      first line, before the text; each " · re-signed by …" in the trail. The spoken form is the shown one (a claimed
      name still reads "unverified …").
- [ ] A longer note's "includes an unsigned part" is read first under its first line, before those parts' words.
- [ ] *Sign off this note* is reached by Tab and read as "Sign off this note: {the note's time}".
- [ ] No dialog appears at any point.

**Chromium and WebKit.** The window is WebKit (Tauri on macOS). The slice changes no webview code, so compare the
words above with section 23's walk and note any difference in wrapping of the longer bylines.

**What could not be run here.** Every stopwatch figure and the VoiceOver pass need the real window. The rules and the
words were run as pure tests (`vouch_tests.rs`, `view_tests.rs`, `compound.rs`), and the flow through a throwaway
database by `note_repudiated_signer.rs` (repudiate and re-key, a colleague's sign-off attested and clearing nothing,
the real person's re-sign). The window's offer follows `needs_sign_off` (`notes_sign_off_tests.rs`). The real
window, the superuser panel's repudiate followed by a re-key, WebKit and VoiceOver were not seen. `TEMPLATE.md`
carries a matching block (*A repudiated signature*).

## 25. Supervision and the mandatory co-sign (GUI sign-in slice 3c-3a, ADR-0094)

The slice's gestures: a **supervision act** in the assigner's panel (*Supervision: who supervises whom*) or in *My
supervisees*, each with section 16's strip; and **Co-sign as reviewed** on a supervisee's note that owed no
co-signature. The chart's new words are: " — not co-signed" on the part of a writer the record requires to be
co-signed; " — not co-signed (no supervisor recorded)" when that writer, or a student, has no supervisor now; and,
in the assigner's panel, the gap row "needs co-signing · no supervisor recorded". Paper counterpart: a list of who
supervises whom in a staff file, a probationer's entries countersigned until the supervisors end the probation, and
a supervisor initialling a registrar's entry as read. **Live only**, like section 16.

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| A supervision act, credential included | the first keystroke in the strip's Staff ID | the act's sentence on screen and the list re-read | **≤ 3 s** (Sign's, section 16) |
| Co-sign as reviewed, credential included | the first keystroke in the strip's Staff ID | "Your review signature was recorded — …" on screen and the byline re-read | **≤ 3 s** (Sign's, section 16) |
| See that a part still needs its supervisor | — | — | **0 acts** (the byline, on the note's face) |

Steps: record "B supervises C" paper *N* = 1 (write it on the list) → forced *M* = 1 (one act, the strip's
passphrase counted with it) → target *K* = 1; set or lift co-signing 1 → 1 → 1; co-sign a reviewed note from the
opened chart 2 (open the folder, sign) → 2 (*Co-sign as reviewed*, the passphrase) → 2; see that a part still needs
its supervisor 1 (look for the countersignature) → 0 → 0. Finding what to co-sign is chart by chart until slice
3c-3c's person menu. The node times a review's write half under **`note-sign-off`**, the same kind as a sign-off
(ADR-0094 (f)), so take the review runs in a stretch with no sign-offs, or tell them apart by time. A supervision act
has no node timing: the stopwatch is its only figure. **A figure outside its budget, or an `M > N`, is the finding —
file an issue; never adjust the budget.**

**Setup.** Section 23's setup (`nurse-a`, `dr-b`, the student `sam`, the section 2 chart, its `vouches` helper),
section 16's superuser `boss` and section 24's `conf`. Enrol from *Enrol staff*, approved by `boss`, two clinicians:
`dr-p` ("Dr P", the probationer) and `dr-c` ("Dr C", nobody's supervisor). A superuser's approval confirms a key at
once; `conf` must say `confirmed` for everyone who presses a supervision button other than `boss` (a supervision act
needs a confirmed key, unless a superuser's). Launch as section 3. Add:

```bash
sup() { cairn-node --conn "$CONN" supervision-list; }   # one line per member, as the assigner's panel reads
```

**Measurement 1 — record supervision (≤ 3 s).** As `boss` in the strip, open *Supervision: who supervises whom*.
Time five acts, each from the first keystroke in the strip's Staff ID until the act's sentence shows and the list is
re-read.

- [ ] The panel lists every member but `boss`. Dr P's row reads "Dr P (dr-p): co-signing not required.". Sam's reads
      "Sam (sam): needs co-signing (student) · no supervisor recorded." (the gap row) and offers no *Require
      co-signing*: a student needs it by role.
- [ ] *Require co-signing* on Dr P's row: "dr-p now needs every signed note co-signed." Her row now reads "… needs
      co-signing · no supervisor recorded."
- [ ] Type `dr-b` in "Supervisor's staff ID for Dr P", press *Link a supervisor*: "dr-b now supervises dr-p." Her row
      reads "… needs co-signing · supervised by dr-b."
- [ ] *Grant assign-supervision right* on Dr P's row: "dr-p may now assign supervision while their own key is
      confirmed." Then, with `dr-p` in the strip, press *Unlink dr-b* on her own row: "The node refused this, so
      nothing was recorded. …" and the list is re-read; she still reads "supervised by dr-b". Nobody acts on their own
      supervision as the supervisee, even holding the right (ADR-0094 decision 2). As `boss`, *Withdraw
      assign-supervision right* on her row.
- [ ] With `dr-c` in the strip, *Link a supervisor* on Sam's row with `dr-c`: refused in the same sentence (`dr-c`
      holds no right). Then, with `boss`, link `dr-c` as Sam's supervisor and unlink again: Sam's row reads "… ·
      supervised by dr-c." then the gap row again.
- [ ] Every press clears the strip, refusals included. `sup` prints the same state as the panel. No dialog.

**Measurement 2 — the mark, and only a supervisor clears it.** Dr P needs co-signing and `dr-b` supervises her.

- [ ] As `dr-p`: *New note*, `obs stable`, *Sign note*. It reads "Dr P, {its time and date}" and, under it, "signed
      by Dr P — not co-signed", and
      offers *Sign off this note*. Pressed by `dr-p` herself: "You have already signed every part of this note.
      Nothing more was signed." (ADR-0094 (i)).
- [ ] As `dr-c`: *Sign off this note*. The byline reads "signed by Dr P — not co-signed · co-signed by Dr C" and the
      button stays: Dr C is not her supervisor. `vouches` shows Dr C's row as `sign-off`, `co-signed`. Note how the
      success line "Signed off — every part of this note now carries your signature." reads beside a mark that
      stayed (the reading #1012 records for a repudiated part).
- [ ] As `dr-b`: *Sign off this note*. The line under "Dr P, …" is gone, its trail reads "signed by Dr P · co-signed
      by Dr C · co-signed by Dr B", and the button is gone.
- [ ] As `dr-p`, sign a second note. Then, with `dr-b` named in who's here and in the strip, open *My supervisees*:
      Dr P's row offers *Lift co-signing* and *Step away*. Press *Lift co-signing*: "dr-p no longer needs notes
      co-signed. Notes signed while it was required still need a co-signature if they have none." The second note
      still reads "— not co-signed"; a note Dr P signs now reads "signed by Dr P" with no mark.
- [ ] The byline "(no supervisor recorded)": as `sam`, sign a new note. It reads "signed by Sam (student) — not
      co-signed (no supervisor recorded)". With nobody recorded, any non-student's sign-off clears it: `dr-c`'s press makes it
      "signed by Sam (student) · co-signed by Dr C".

**Measurement 3 — Co-sign as reviewed (≤ 3 s).** Dr P no longer needs co-signing; `dr-b` still supervises her. As
`dr-p`, sign five one-part notes, and one note that `nurse-a` then adds to (*Add to this note*, `agree`, *Sign note*).

- [ ] With `dr-c` named in who's here, none of these notes offers *Co-sign as reviewed*. With `dr-b` named, each of
      these notes offers it beside no *Sign off this note* (the five) and beside *Sign off this note* on the shared note.
- [ ] As `dr-b`, press it on the five, timing each from the first keystroke in the strip's Staff ID until
      "Your review signature was recorded — the chart shows which parts it covers." shows and the byline is re-read (budget
      ≤ 3 s); then `ui_gesture_timing`'s `note-sign-off` rows. Each reads "signed by Dr P · co-signed by Dr B", the
      button is gone, and `vouches` shows Dr B's row as `sign-off`, `co-signed`.
- [ ] On the shared note it co-signs Dr P's part only: Nurse A's part carries no "co-signed by Dr B", and `vouches`
      shows one new row.
- [ ] Key and claim differ: `dr-b` named in who's here, `dr-c` in the strip, on a fresh note of Dr P's: "There is
      nothing here for you to co-sign as reviewed. Nothing was signed." Nothing is written.
- [ ] A who's-here switch while a review is in flight: the picker says "Your review co-signature went through — open
      the chart to see which parts it covers."
- [ ] *Step away* in *My supervisees*: "dr-b no longer supervises dr-p."; the list reads "You supervise nobody
      here."; once the chart is read again, a fresh note of Dr P's no longer offers *Co-sign as reviewed* to `dr-b`. Close and reopen the assigner's panel (the
      panels do not refresh each other, ADR-0094 (g)): her row reads "Dr P (dr-p): co-signing not required."

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] Both panels' summaries are reached by Tab and open with Space or Enter. Each button is read with its whose-row
      name: "Require co-signing for Dr P", "Grant assign-supervision right for Dr P", "Unlink dr-b from Dr P", "Link a
      supervisor for Dr P", the field "Supervisor's staff ID for Dr P", "Lift co-signing for Dr P", "Step away from
      supervising Dr P". Enter in the link field does nothing (ADR-0094 (h)): press the button.
- [ ] Each act's sentence is read when it appears (the panels' status lines are live regions).
- [ ] *Co-sign as reviewed* is reached by Tab and read as "Co-sign as reviewed: {the note's time}".
- [ ] "— not co-signed (no supervisor recorded)" is read under the note's first line, before its text.
- [ ] No dialog appears at any point.

**Chromium and WebKit.** The window is WebKit (Tauri on macOS). This slice adds webview code (`supervision.js`, the
review button) that no headless walk has seen, in either engine. Note anything that differs from the words above,
and whether *My supervisees* still lists the previous person's supervisees after a who's-here switch (it is not
re-read until reopened, ADR-0094 (g)).

**What could not be run here.** Every stopwatch figure and the VoiceOver pass need the real window. The doors were run
against throwaway databases by `supervision_doors.rs`, `supervision_doors_approver.rs`, `supervision_admin_lib.rs` and
`restore_actor_registry_supervision.rs`; the record's effect on the chart by `note_supervision.rs`; the review by
`note_review_cosign.rs`. The window's commands were run by `cairn-gui-tauri`'s DB-gated tests (`notes_review_db_tests.rs`,
`supervision_panel_tests.rs`; CI runs those too, #905). The webview was checked by source guards only. The real
window, WebKit, Chromium and VoiceOver were not seen. `TEMPLATE.md` carries a matching block (*Supervision and the
mandatory co-sign*).

## 26. The person menu: "Waiting for you" (GUI sign-in slice 3c-3c, ADR-0095)

The slice's gestures: **"Waiting for you: N"** on the who's-here bar, a `<details>` that opens on three groups ("Your
signature", "Needs your co-signature", and the closed "Your supervisees' recent notes (last 7 days)"); **Open note**
on each row; and the picker's **" · N waiting"** after each person's entry. N counts the first two groups only.
Reading the menu signs nothing and asks for no passphrase. Paper counterpart: walking the ward or a stack of folders
to find the entries that wait for your signature or countersignature, and pulling a supervisee's files at random to
audit them. **Live only**: a `--mock` window draws an empty menu and no counts.

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| The menu read, 20 supervisees and a week of notes | the press on a name in the picker | "Waiting for you: N" on the bar | **≤ 1 s** |
| The picker's counts, same fixture | the picker's list on screen | the last " · N waiting" on screen | **≤ 1 s** |
| A pick while the picker's counts are still loading, same fixture | the press on a name in the picker, before the last " · N waiting" is on screen | the new name on the bar | **≤ 1 s** |
| Co-sign from the menu, credential included | the first keystroke in the strip's Staff ID, on the note "Open note" opened | "Signed off — …" or "Your review signature was recorded — …" and the byline re-read | **≤ 3 s** (Sign's, section 16) |

Steps: find what waits for my signature paper *N* = one walk per folder → forced *M* = 2 (open the menu, read it) →
target *K* = 1 (the bar's count); countersign one note from the menu 2 (open the folder, sign) → 3 (*Open note*,
*Sign off this note* or *Co-sign as reviewed*, the strip's passphrase) → 3, **ruled not an `M > N` defect**
(ADR-0095 decision 4: paper's "open the folder" includes finding it and walking to it); audit a supervisee's recent
work: pull files at random → 2 (open the menu, open the review group) → 2. Opening the menu shows the last read at
once and runs the same read again, so a pick, which runs it with a visible stop, is the stopwatch's view of "the menu
opens". The menu is a read, and the node times
only writes (section 5), so the stopwatch is the only figure for the first three rows; the co-sign's write half is
timed as **`note-sign-off`**. **A figure outside its budget, or an `M > N`, is the finding — file an issue; never
adjust the budget.** A miss on the first three rows is the case the query's `shortcut:` comment names: record it
on [#1021](https://github.com/cairn-ehr/cairn-ehr/issues/1021), the projection of open obligations ADR-0095
decision 1 names.

**Setup.** A FRESH node with section 25's Setup only, not its measurements: section 25's Measurement 2 leaves a
note of Dr P's without her supervisor's co-sign, which comes back into the lists below once `dr-b` and `dr-c` are
linked again, and every count below would then be one too many. From that Setup: the people (`nurse-a`, `dr-b`, the
student `sam`, `dr-p`, `dr-c`, `boss`), the section 2 chart (**chart A** below), `vouches`, `conf` and `sup`; also
section 20's `due` and `went` helpers, and one more chart, **chart B**. Launch as section 3. Put the supervision
record in this state at the console, then check it with `sup`:

```bash
cairn-node --conn "$CONN" supervision-set --op require-cosign --staff-id dr-p
cairn-node --conn "$CONN" supervision-set --op link-supervisor --staff-id dr-p --supervisor dr-b
cairn-node --conn "$CONN" supervision-set --op link-supervisor --staff-id dr-p --supervisor dr-c
cairn-node --conn "$CONN" supervision-set --op link-supervisor --staff-id nurse-a --supervisor dr-b
```

Dr P needs co-signing and has two supervisors; Nurse A is Dr B's supervisee and needs none.

**Measurement 1 — whose menu, what it counts, the three groups.**

- [ ] With nobody named ("Don't know" in the picker), the bar shows no "Waiting for you". Name `dr-c`: the bar reads
      "Waiting for you: 0". Opened, each of the first two groups reads "Nothing here.", and the third is a closed
      summary with no count.
- [ ] As `dr-p` on chart A: *New note*, `obs stable`, *Sign note*. Name `dr-b`: "Waiting for you: 1". Opened, under
      "Needs your co-signature": the patient, "Progress note · {its time}", "By Dr P — needs your co-signature (you or
      Dr C)", and *Open note*. Name `dr-c`: the same row reads "(you or Dr B)".
- [ ] As `nurse-a` on chart B: sign a one-part note. Name `dr-b`: still "Waiting for you: 1" (the review group is never
      counted). Open "Your supervisees' recent notes (last 7 days)": "By Nurse A — not yet reviewed". Name `dr-c`: no
      such row (Nurse A is not Dr C's supervisee).
- [ ] As `dr-b` on chart B: *New note*, type `plan`, and close the chart without signing. "Waiting for you: 2"; under
      "Your signature", first: "Draft note", and "goes into the record unsigned at {time} if nobody types in it".
- [ ] `cnode note-set-quarantine --minutes 2` (section 20) and leave the terminal alone with the menu CLOSED: once
      `went` lists the note, the bar is re-read within 60 s, and the row reads "Progress note" and "Went in unsigned —
      sign it", still counted. With the menu open the 60 s re-read is skipped (ADR-0095 (a)): reopen it to see the
      change. Put the quarantine back with `cnode note-set-quarantine --default`.
- [ ] With `dr-b` named, open *My supervisees* and press *Lift co-signing* on Dr P's row. Dr P's part from the second
      box is still under "Needs your co-signature" and still counted (a requirement lifted after the signing leaves
      the part waiting). As `dr-c`, *Sign off this note* on it: once the menu is read again (open it), the row has
      left Dr B's list too.
- [ ] Open "Who's here?": the list draws at once and the suffixes join it. Dr B's entry ends " · N waiting" with the
      N her bar shows once she is picked; an entry whose count is 0 has no suffix.

**Measurement 2 — Open note, and co-sign from it (≤ 3 s).** After Measurement 1, Dr B's list holds one COUNTED row,
her part that went in unsigned on chart B (her review group also holds Nurse A's note, which this measurement's
review row uses). Re-require co-signing for Dr P (the first console line above) and have her
sign **six** one-part notes on chart A, P1 to P6 in order. Name `dr-b`: "Waiting for you: 7".

- [ ] From the front door: *Open note* on P1's row. Chart A opens on the *Past notes* tab, scrolled to that note,
      which has the focus (VoiceOver reads it). The menu is closed.
- [ ] As `dr-b` on chart B: *New note*, type `later`. With the draft still being typed into, *Open note* on P2's row.
      The typing is saved (section 19's `parts`), the front door shows for a moment, then chart A opens on P2. Once
      the note pane draws, "Waiting for you: 8" (the new draft is hers).
- [ ] P1 to P5, one at a time: *Open note* on its row, press *Sign off this note* and time it, from the first
      keystroke in the strip's Staff ID until "Signed off — …" shows and the byline is re-read; then
      `ui_gesture_timing`'s `note-sign-off` rows. The bar's count drops by one each time once the note pane is
      re-read: 8 → 3 (the part gone in unsigned, the `later` draft, P6).
- [ ] The same from a review row: *Open note* on Nurse A's note from the review group, then *Co-sign as reviewed*
      (section 25 Measurement 3); the row leaves the review group, and the count stays 3.
- [ ] A row that vanished: open Dr B's menu on P6's row (her only row on chart A now), then at the console
      `cairn-node --conn "$CONN" supervision-set --op unlink-supervisor --staff-id dr-p --supervisor dr-b` and press
      *Open note* on that row. "That note no longer waits in your list — the list was read again." shows on the bar,
      with the focus on it; the list is redrawn without P6, "Waiting for you: 2"; no chart opens. Link her again
      afterwards (the second console line above): once the menu is read again, P6 is back and the count is 3.
- [ ] A drawn row of the previous person: with `dr-b`'s menu drawn, pick `dr-c` in who's here; the bar is re-read for
      Dr C at once, and no row of Dr B's stays on screen.

**Measurement 3 — the ≤ 1 s budgets, with 20 supervisees and a week of notes.** There is no seeding tool for this
fixture: enrol 20 clinicians from *Enrol staff* (section 17), link each to `dr-b` with the console line above, and
have each sign at least three notes across charts A and B, some under a requirement (so `dr-b`'s groups 2 and 3 both
hold rows). Record the fixture's real size in the template: the supervisees, `psql "$CONN" -Atc "SELECT count(*)
FROM clinical_note"` (the menu's query scans every row of it, ADR-0095 (h)), and how many rows `dr-b`'s menu shows.
A fixture smaller than the budget's is a figure for that size only: say so in the template.

- [ ] Time five picks of `dr-b`, from the press on her name in the picker to "Waiting for you: N" on the bar. Pick
      "Don't know" between runs: it hides the menu, so the bar's "Waiting for you: N" coming back is the stop (a pick
      of the person already named does not read the menu again, and another person's bar may show the same N).
- [ ] Time five openings of the picker, from its list on screen to the last " · N waiting".
- [ ] Time five picks made while the picker's counts are still loading: open the picker and press `dr-b`'s name
      before the last " · N waiting" shows, from the press to her name on the bar. Both reads use the window's one
      database connection, so the pick waits behind the counts' read (ADR-0095 (h)).

A fixture this size (about 60 notes) cannot show a cliff that grows with history: the menu's read still scans every
part its keys ever wrote (and the counts' read every person's), keeping only the last week's and those that could still
be owed, so a node with years of notes is slower than any figure here
([#1021](https://github.com/cairn-ehr/cairn-ehr/issues/1021)). The reads at scale (no window, no human) are
measured by `cargo run --release --example measure_person_menu` in `crates/cairn-node`; its figures are in
[`crates/cairn-node/results/2026-11-08-person-menu-reads-macos-m3max.md`](../../../crates/cairn-node/results/2026-11-08-person-menu-reads-macos-m3max.md).

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] "Waiting for you: N" is reached by Tab, opens with Space or Enter, and is read "Waiting for you: N — open the
      list".
- [ ] Each row's button is reached by Tab and read "Open note: {patient}, {when}"; its visible words are "Open note".
- [ ] The review group's summary is reached by Tab, read with its heading only (no count), and opens with Space or
      Enter.
- [ ] After *Open note*, the focus is on the note (or the draft) it named, and VoiceOver reads it.
- [ ] The refusal sentence is read when it appears, and has the focus.
- [ ] The counts failing: as the owner, `psql "$CONN" -c "REVOKE EXECUTE ON FUNCTION cairn_note_people() FROM
      cairn_window"`, open the picker: the list draws, its entries carry no suffix, and "Waiting counts could not be
      read." is read in the picker's status line. Undo it with `GRANT EXECUTE ON FUNCTION cairn_note_people() TO
      cairn_window`.
- [ ] No dialog, and no passphrase asked, at any point but the co-sign's strip.

**Chromium and WebKit.** The window is WebKit (Tauri on macOS). The webview was walked headlessly in Chromium only,
with a stubbed `invoke`: note anything in WebKit that differs from the words above, and whether the 60 s re-read ever
pulls the focus out of an open menu (it should not: that tick skips an open menu).

**What could not be run here.** Every stopwatch figure and the VoiceOver pass need the real window. The doors were run
against throwaway databases by `note_menu_doors.rs`; the cross-chart read by `note_parts_by_keys.rs`; the groups and
counts by `note_person_menu.rs`. The window's commands were run by `cairn-gui-tauri`'s DB-gated
`person_menu_db_tests.rs` (CI runs those too, #905). The webview was checked by source guards
(`person_menu_webview_tests.rs`) and a Chromium walk with a stubbed `invoke`. The real window, WebKit, the real Tauri
IPC and VoiceOver were not seen. `TEMPLATE.md` carries a matching block (*The person menu*).

## 27. The allergy list: the strip and its form (allergy slice 1, ADR-0096)

The slice's gestures: the **allergy strip**, one line in the patient identity header that is never blank; **Show
all**, which opens the *Allergies* tab with the full lists, the two "none known" buttons and the form (before the
window's frame, section 46, a `<details>` named *Show all allergies* that opened in place); the form's **Sign**; and
the strip's own **No known allergies** / **No known drug allergies (NKDA)** buttons, shown while nothing has been
asked. Paper counterpart: the allergy box on the drug chart and the red sticker on the folder: write "Penicillin —
anaphylaxis 2014", or "NKDA", and initial it. A `--mock` window reads "Allergies not yet asked" and refuses every
write ("fixture mode: …"), which is enough for the labels and the Tab order; everything else is live only.

**Budgets (the slice plan's §1.2, design §6).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| A free-text entry, the form already open | the first keystroke in *Substance* | "Recorded." on the allergy status line and the strip redrawn | **≤ 10 s** |
| "None known", from the strip | the press on *No known drug allergies (NKDA)* | the strip reads "NKDA (asked …)" | **≤ 3 s** |
| Reading whether a dangerous allergy is recorded | the chart on screen | the strip read | no click |

The budgets are the plan's gesture, **with the key held** (`--key-hold-seconds 900`, one passphrase first). Time
each gesture again on a shared terminal (no hold: the staff ID and passphrase typed in the signer strip before the
press, the first keystroke there starting the clock) and record both. Steps: read the allergies paper *N* = 0 →
forced *M* = 0 → target *K* = 0; record an entry 1 → 1 → 1 (the form and Sign); "none known" 1 → 1 → 1 press. The
node times the write half of each as **`allergy-record`** and **`allergy-none`** (section 5). **A figure outside its
budget, or an `M > N`, is the finding — file an issue; never adjust the budget.**

**Setup.** Sections 0 and 2, then section 16's Setup and its Measurement 2 (the vault, the terminal passphrase, and
`nurse-a` enrolled from *Enrol staff*: any clinician records an allergy, nurses included). Nothing in this slice can
be withdrawn (ADR-0096 (b)), so every state below needs a fresh chart. Register them with the owner's connection,
each with its own name and date of birth:

```bash
cnode() { cairn-node --conn "$CONN" --key "$NODE_KEY" "$@"; }   # a function: an unquoted $CONN would word-split
achart() { cnode patient-register --name "$1" --birth-date "$2" --confirm-new | sed -n 's/^registered patient //p'; }
A1=$(achart "Allergy Alpha" 1961-01-01)   # not yet asked → NKDA → NKDA + latex
A2=$(achart "Allergy Bravo" 1962-02-02)   # no known allergies → penicillin + an adverse effect
N1=$(achart "Nkda One" 1971-03-01); N2=$(achart "Nkda Two" 1972-03-02); N3=$(achart "Nkda Three" 1973-03-03)
N4=$(achart "Nkda Four" 1974-03-04); N5=$(achart "Nkda Five" 1975-03-05)
for c in "$A1" "$A2" "$N1" "$N2" "$N3" "$N4" "$N5"; do [ -n "$c" ] || echo "a registration failed — read the output above" >&2; done
echo "A1=$A1 A2=$A2"
```

Launch as section 3 on `$A1`, first with `--key-hold-seconds 900`, and unlock the terminal (section 16 Measurement
1). Open the other charts with *Find another patient* and a search by name (section 8), never by relaunching
between runs of one gesture.

**Measurement 1 — the five strip states, read with no click.** Today's date reads in the form "9 Nov 2026".

- [ ] `$A1` opened: the strip reads **"Allergies not yet asked"**, not prominent, with *No known allergies* and *No
      known drug allergies (NKDA)* beside it. While the chart is read it says "Reading the allergy list…", never a
      blank line.
- [ ] As `nurse-a`, press *No known drug allergies (NKDA)* on the strip. The strip reads **"NKDA (asked {today}) ·
      other allergies: not yet asked"**, its two buttons are gone, and "Recorded." shows on the allergy status line,
      under the strip and above *Show all*.
- [ ] *Show all*, then, in the *Allergies* tab, the form: *Other substance*, *Substance* `latex`, *Allergy*,
      *Urticaria (hives)*, *Seen documented*, *Sign*. The strip reads **"NKDA (asked {today}) · Other: latex →
      urticaria"** (the "Allergy: " prefix dropped under "Other:"), now prominent: the warning colour, the bold weight
      and a bar at its left edge.
- [ ] `$A2`: press *No known allergies* on the strip. It reads **"No known allergies (asked {today})"**; *Show all*
      opens the *Allergies* tab on "No known allergies — asked {today} by {nurse-a's display name}".
- [ ] On `$A2`, the timed entry below (penicillin) and then an adverse effect: *Drug*, `metformin`, *Adverse
      effect*, *GI upset*, "What happened, in words" `loose bowel motions`, *When* `2019`, *Patient stated*,
      *Sign*. The strip reads **"Allergy: penicillin → anaphylaxis · 2014 · no known other allergies (asked {today})
      · +1 adverse effect"**: the drug allergy overrides "no known allergies" in its own list only, with no flag
      (ADR-0096 decision 13), and the adverse effect is counted, never named, on the strip. Opened, the lists read
      "No known other allergies — asked {today} by {nurse-a's display name}", "Drug allergies:" with the penicillin
      line (prominent), and "Adverse effects:" with "Previous adverse effect (2019): metformin → GI upset: loose bowel
      motions (patient stated)" (quiet); no "Previously recorded" line (the statement still stands for other
      allergies); each entry line ends " · recorded {YYYY-MM-DD} by {nurse-a's display name}".
- [ ] The wire words as signed, at the console: `psql "$CONN" -c "SELECT term, allergen_kind, kind,
      reaction_category, reaction_text, onset_precision, onset_value, source FROM clinical_allergy WHERE patient_id IN
      ('$A1', '$A2') ORDER BY hlc_wall"` shows latex / other / allergy / urticaria / (empty) / not-known / (empty) /
      seen-documented, penicillin / drug / allergy / anaphylaxis / (empty) / year / 2014 / seen-documented, and
      metformin / drug / adverse-effect / gi-upset / loose bowel motions / year / 2019 / patient-stated.

**Measurement 2 — the timings (five runs each, held key, then shared terminal).**

- [ ] **A free-text entry (≤ 10 s).** On `$A2` (the first run is Measurement 1's penicillin), the form open: start at
      the first keystroke in *Substance*; type `penicillin`, leave *Drug*, press *Allergy*, *Anaphylaxis*, type `2014`
      in *When*, press *Seen documented*, then *Sign*; stop when "Recorded." shows and the strip is redrawn. Later
      runs add `amoxicillin`, `cefalexin`, `trimethoprim`, `codeine` the same way, so the strip lists them newest first
      (all are anaphylaxis), joined with "; ".
- [ ] **"None known" (≤ 3 s).** On `$N1` to `$N5`, one each: from the press on the strip's *No known drug allergies
      (NKDA)* to "NKDA (asked {today})" on the strip.
- [ ] Then the write halves: `psql "$CONN" -c "SELECT * FROM ui_gesture_timing WHERE gesture_kind LIKE 'allergy-%'"`
      has `allergy-record` and `allergy-none` rows in bucket `1-3`.
- [ ] Relaunch with no `--key-hold-seconds` (a shared terminal) on fresh charts (register more with `achart`) and
      repeat both, the clock starting at the first keystroke in the signer strip's *Staff ID*.

**Measurement 3 — the refusals, before the key.** On any chart, the form open:

- [ ] A *Substance* typed and nothing pressed for "What kind": *Sign* answers **"Choose Allergy or Adverse effect."**
      under the "What kind:" row, and nothing is signed. The form never starts with *Allergy* or *Adverse effect* pressed, nor any
      "What happened" button, on load or after a signed entry.
- [ ] An empty *Substance*: "Name the substance." under it (said first, whatever else is missing). A kind pressed
      and nothing for "What happened": "Choose what happened, or Not known." under that row.
- [ ] *When* `31/02/2019`: "\"31/02/2019\" is not a date this window can read — type 2019, 03/2019 or 14/03/2019, or
      leave it empty if it is not known." under *When*. Next year (e.g. `2027`): "\"2027\" is after today — when it
      happened cannot be later than today." This month as `MM/YYYY` is accepted.
- [ ] After each refusal, what was typed stays, and the passphrase field is empty (ADR-0096 (g)): record each
      retype on a shared terminal as a paper-parity cost.
- [ ] Enter in a text field signs nothing; the only act is *Sign*.

**Measurement 4 — the real Tauri IPC** (the mock walk stubbed `invoke`, so it could not prove the argument names).
The webview sends `patientId`, `charts`, `entry`, `scope` and `credential`, and Rust takes `patient_id`; the entry's
own fields are snake_case (`allergen_kind`, `reaction_text`). A name Tauri cannot map fails the call with an
"invalid args" error.

- [ ] The strip reads a state of Measurement 1, never "Could not read the allergy list: invalid args …"
      (`allergy_list`).
- [ ] "Recorded." after an entry and after a "none known" press, and the console row of Measurement 1 shows every
      field as typed (`allergy_record`'s `entry`, `allergy_none`'s `scope`, `credential`).

**Measurement 5 — a chart left mid-act.** On a shared terminal, type the credential and an entry on `$A1`, press
*Sign* and at once *Find another patient*, and open `$A2` before the answer lands (a slow node helps; skip the
check if the answer always beats the click, and say so). `$A2`'s strip reads its own state, never "Reading…" stuck,
and nothing of `$A1`'s outcome shows on `$A2` (ADR-0096 decision 19). Reopen `$A1`: the entry is there.

**A chart whose link is in doubt (optional, section 13 Setup A).** If you have that pair, record an allergy on one
chart and open the other: the line is shown, on the strip and in the list, ending "(on a chart whose link to this
one is in doubt)", with a dashed rule beside it in the list. It is never withheld. A "none known" statement on
the doubted chart is the opposite: on the other chart the strip still reads "Allergies not yet asked" (with its
two buttons), and the statement shows only under "Previously recorded", ending with the same mark.

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] The strip is read with the identity header, as one line, and its new text is announced after a sign without
      taking the focus.
- [ ] *Show all* is reached by Tab, and Space or Enter opens the *Allergies* tab.
- [ ] Each toggle row is read with its label ("Allergen:", "What kind:", "What happened:", "Source:"), and each
      button with its pressed state ("selected" or not). A pressed toggle is visible without colour (its outline and
      weight change).
- [ ] *Substance*, "What happened, in words (optional)" and "When — leave empty if not known" are read by their
      labels, and *When*'s placeholder "2019 · 03/2019 · 14/03/2019" is read or visible.
- [ ] A field refusal is read when it appears, and again with its field when the focus reaches it (each error
      describes its control).
- [ ] An allergy line is distinguishable from an adverse effect without colour: its text says "Allergy" or "Patient
      stated allergy", the other "Previous adverse effect".
- [ ] No dialog at any point; the passphrase is asked only by the signer strip.

**WebKit.** The window is WebKit (Tauri on macOS). The webview was walked headlessly in Chromium and in Playwright's
WebKit with a stubbed `invoke`, never in the real window: note anything that differs from the words above, in
particular the toggles' `aria-pressed` reading and *Show all* opening the *Allergies* tab by keyboard.

**What could not be run here.** Every stopwatch figure, the VoiceOver pass, the real Tauri IPC and the real window's
WebKit need the window and a human. The floor was run by `db/tests/074_clinical_allergy_test.sql` and
`allergy_floor.rs`; the signing and the read by `allergy_sign.rs`, `allergy_read.rs` and `window_role_grants.rs`; the
strip's wording by `allergy/view_tests.rs`. The window's commands were run by `cairn-gui-tauri`'s DB-gated
`allergies_tests.rs` (CI runs those too, #905); the webview by source guards (`allergies_webview_tests.rs`) and
the stubbed walk. An outcome that is not known (#814) and a re-read that fails after a sign cannot be produced by
hand here; they are pinned by `allergies_tests.rs`'s `an_interrupted_sign_is_not_known_and_never_retried` and
`a_landed_sign_is_an_ok_with_or_without_its_pane`. `TEMPLATE.md` carries a matching block (*The allergy list*).

## 28. Correct, de-label and entered in error on the allergy list (allergy slice 2, ADR-0097)

The slice's gestures, all in the *Allergies* tab's list (*Show all*): **Correct** on a live line, which fills the
entry form from the line as recorded and says "Correcting: …" above it, then the form's *Sign*; **De-label** on a live
line, which opens one inline row under it (*Tolerated*, *When*, *Note (optional)*, *Sign*, *Cancel*); **Entered in
error** on a live line, a historical line or a "none known" line, an inline row (*Reason (optional)*, *Sign*,
*Cancel*); and **Withdraw de-label** on a historical line, the same row aimed at the de-label it rests on. A line from a
chart whose link to this one is in doubt carries no button (ADR-0097 decision 25). The chart's new words: "Earlier: …"
under a corrected line, "Historically reported: … Challenged: tolerated … (de-labelled {day} by {name})", "Entered in
error: …" (with the reason typed, " — {reason}"), "Not counted: …", " — differing accounts", and the byline markers
" (signer unconfirmed)" / " (key had been repudiated)". Paper
counterpart: strike the line in the drug chart's allergy box and write the corrected one beside it, initialled; write
"tolerated amoxil 03/22" against a struck penicillin line; strike a slip and initial it. **Live only**: a `--mock`
window refuses every write ("fixture mode: …"), which is enough for the button labels and the Tab order.

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Correct a line's reaction | the press on the line's *Correct* | "Recorded." on the allergy status line and the list redrawn, the old line under "Earlier:" | **≤ 15 s** |
| De-label a line | the press on the line's *De-label* | "Recorded." and the line under "Historically reported (de-labelled):" | **≤ 15 s** |
| Entered in error | the press on the line's *Entered in error* | "Recorded." and the line under "Entered in error:" | **≤ 5 s** |
| See that two accounts of one allergen differ | the chart on screen | the strip read | no click |

The budgets are the plan's gesture, **with the key held** (`--key-hold-seconds 900`, one passphrase first); time each
again on a shared terminal (no hold, the clock starting at the first keystroke in the signer strip's *Staff ID*) and
record both. Steps: correct paper *N* = 1 (strike and rewrite) → forced *M* = 1 (one entry carrying `correction-of`) →
target *K* = 1 (Correct, edit, Sign); de-label 1 → 1 → 1 (De-label, name what was tolerated, Sign); entered in error
1 → 1 → 1 (Entered in error, Sign); strike a de-labelled line 1 → 1 → 1 (*Entered in error* on the historical line,
Sign — aimed at its entry, never through *Withdraw de-label*). The node times the write half of
each as **`allergy-correct`**, **`allergy-challenge`** and **`allergy-retract`** (section 5). **A figure outside its
budget, or an `M > N`, is the finding — file an issue; never adjust the budget.**

**Setup.** Section 27's setup (sections 0 and 2, section 16's Setup and Measurement 2, `nurse-a`, its `cnode` and
`achart` functions), and section 19's `dr-b` (enrolled from the window, so with a passphrase). Section 1's
`/tmp/dr-a.key` links two charts. Register:

```bash
O1=$(achart "Overlay One" 1981-01-01)      # Correct, five timed runs
O2=$(achart "Overlay Two" 1982-02-02)      # De-label, five timed runs
O3=$(achart "Overlay Three" 1983-03-03)    # Entered in error, five timed runs
W1=$(achart "Overlay Words" 1984-04-04)    # Measurement 1: the words
L1=$(achart "Overlay Linked" 1985-05-05); L2=$(achart "Overlay Linked" 1985-05-05)
for c in "$O1" "$O2" "$O3" "$W1" "$L1" "$L2"; do [ -n "$c" ] || echo "a registration failed — read the output above" >&2; done
cnode link-charts "$L1" "$L2" --attester-key /tmp/dr-a.key
```

On each of `$O1`, `$O2` and `$O3`, record five drug allergies through the form as section 27 Measurement 2 does
(untimed): `penicillin`, `amoxicillin`, `cefalexin`, `trimethoprim`, `codeine`, each *Allergy*, *Rash*, *Seen
documented*. Launch as section 3 on `$W1` with `--key-hold-seconds 900`, and unlock the terminal.

**Measurement 1 — the words (on `$W1`).** Today reads "9 Nov 2026"; `{name}` is the signer's display name.

- [ ] Record `penicillin`, *Allergy*, *Rash*, *Seen documented* (every entry below is *Seen documented*, so its
      line starts "Allergy:"). *Correct* on its line: the form is filled with penicillin / Drug /
      Allergy / Rash / Seen documented, and "Correcting: Allergy: penicillin → rash" shows above it. Press
      *Anaphylaxis*, *Sign*. The list reads "Allergy: penicillin → anaphylaxis" with, under it, muted, "Earlier:
      Allergy: penicillin → rash (recorded {today} by {name})"; the strip reads "Allergy: penicillin → anaphylaxis";
      the form is empty and "Correcting" is gone.
- [ ] *De-label* on that line: one row opens under it, *Tolerated* EMPTY (*Sign* now: "Name what was tolerated." in
      the row). Type `amoxicillin`, *When* `03/2022`, *Sign*. The line moves under "Historically reported
      (de-labelled):" and reads "Historically reported: penicillin allergy. Challenged: tolerated amoxicillin Mar 2022
      (de-labelled {today} by {name})", muted, carrying *Withdraw de-label* and *Entered in error*; the strip reads
      "Allergies not yet asked · +1 historical" and shows the two "none known" buttons.
- [ ] *Withdraw de-label* on the historical line, *Sign*: the anaphylaxis is back on the strip, prominent, and the
      list shows "Entered in error: de-label — tolerated amoxicillin (withdrawn {today} by {name})" under "Entered in
      error:".
- [ ] *Entered in error* on the live anaphylaxis line: its row opens with "This strikes the line and its earlier
      versions. To undo a correction, press Correct and record it as it was." above *Reason* (the line has an
      "Earlier:" version; on a line with none, the row has no such sentence). *Reason* `wrong patient`, *Sign*: the
      strip reads "Allergies not yet asked"; the list reads "Entered in error: Allergy: penicillin → anaphylaxis
      (withdrawn {today} by {name}) — wrong patient", with the "Earlier:" rash line under it. No "Entered in error"
      line carries a button (a withdrawal is never withdrawn, ADR-0097 (a)).
- [ ] Strike a de-labelled line in one act: record `codeine`, *Allergy*, *Rash*; *De-label* it (`codeine`, *When*
      empty, *Sign*); then *Entered in error* on its historical line, *Reason* `wrong patient`, *Sign*. The strip
      never shows codeine between the two acts; the list reads "Entered in error: Allergy: codeine → rash (withdrawn
      {today} by {name}) — wrong patient — de-labelled {today} by {name}: tolerated codeine", and the historical
      heading is gone.
- [ ] Differing accounts: record `penicillin`, *Allergy*, *Rash*, then a second entry `Penicillin`, *Allergy*,
      *Anaphylaxis*. The strip reads "Allergy: Penicillin → anaphylaxis — differing accounts; Allergy: penicillin →
      rash — differing accounts", with no click. Record `penicillin`, *Allergy*, *Not known*: that line carries no
      mark ("not known" never differs).
- [ ] *No known drug allergies (NKDA)* in the list (`$W1`'s drug allergies override it, so it is listed under
      "Previously recorded:"), then *Entered in error* on that line, *Sign*: it reads "Entered in error: no known drug
      allergies (asked {today} by {name})", and "Previously recorded:" no longer lists it.
- [ ] As `nurse-a`, *Entered in error* on a line `dr-b` signed: it signs (a nurse may strike a doctor's line, as on
      paper; ADR-0097 decision 2).
- [ ] Each history list sits under its own heading, never under "Other allergies:".

**Measurement 2 — a linked chart's line (ADR-0097 decision 8).** Open `$L2` and record `latex`, *Other substance*,
*Allergy*, *Urticaria*. Open `$L1`: the latex line is listed. *Correct* it to *Angioedema* and *Sign*: "Recorded.",
and `$L1`'s list shows the corrected line. Then:

- [ ] `psql "$CONN" -c "SELECT patient_id, term, reaction_category, refs FROM clinical_allergy WHERE term = 'latex'
      ORDER BY hlc_wall"` shows both rows with `patient_id` = `$L2`, the second with `refs` =
      `[{"rel": "correction-of", "event": "<the first row's event_id>"}]`.
- [ ] *De-label* and *Entered in error* on a linked chart's line land on its chart the same way
      (`clinical_allergy_challenge`, `clinical_allergy_retraction`, column `patient_id`).
- [ ] **A doubted link (ADR-0097 decision 25).** With section 13's Setup B (A–C separated, still joined through B;
      `cairn_chart_set_doubts` prints its `separated` row), record `latex`, *Other substance*, *Allergy*, *Urticaria*
      on `$C`, and open `$A`: the latex line reads "… (on a chart whose link to this one is in doubt)" and carries NO
      button (no *Correct*, *De-label* or *Entered in error*). Open `$C`: there its own line carries all three.

**Measurement 3 — the timings (five runs each, held key, then shared terminal).**

- [ ] **Correct (≤ 15 s).** On `$O1`, one line per run: from the press on *Correct* to "Recorded." and the redraw,
      pressing *Anaphylaxis* in place of *Rash* and *Sign*.
- [ ] **De-label (≤ 15 s).** On `$O2`, one line per run: from the press on *De-label*, typing `amoxicillin` in the
      empty *Tolerated* and `03/2022` in *When*, *Sign*, to "Recorded." and the line under the historical heading.
- [ ] **Entered in error (≤ 5 s).** On `$O3`, one line per run: from the press on *Entered in error*, *Sign* with no
      reason, to "Recorded." and the line under "Entered in error:".
- [ ] The write halves: `psql "$CONN" -c "SELECT * FROM ui_gesture_timing WHERE gesture_kind IN ('allergy-correct',
      'allergy-challenge', 'allergy-retract')"` has a row for each, bucket `1-3`. A correction never adds to
      `allergy-record`.
- [ ] Relaunch with no `--key-hold-seconds` on fresh charts (register and seed more with `achart` and the form) and
      repeat all three.

**Measurement 4 — the refusals, before the key.**

- [ ] *De-label*, *Tolerated* left empty, *Sign*: "Name what was tolerated." in the row (not under the form's
      *Substance*), what was typed kept. *When* `2999`: "\"2999\" is after today — when it happened cannot be later than
      today." in the row.
- [ ] Correct on a line, then empty *Substance* and *Sign*: "Name the substance." under it.
- [ ] *Cancel* and Escape close a row signing nothing; Escape returns the focus to the line's first button. Neither
      closes the row while a *Sign* is in flight.
- [ ] **A line changed on another terminal (two terminals, as section 23).** Both windows on one chart, both lists
      drawn. On terminal A, *Entered in error* on a line and *Sign*. On terminal B, without reading the chart again,
      *De-label* that line and *Sign*: "That allergy line is no longer on this chart — read it again.", and the list
      is read again. Nothing is signed (`clinical_allergy_challenge` has no new row).
- [ ] **The suspended correction (R-6a).** Terminal B: *Correct* on a live line and change its reaction, leaving the
      form unsigned. Terminal A: *Entered in error* on that line. Terminal B: *Sign*. The window reads the list again;
      the form keeps what was typed, *Sign* is disabled, and "The line you were correcting has changed on the record,
      or its chart's link came into doubt — press Correct on its current line if it has one, or Cancel correction."
      replaces "Correcting: …". Pressing *Sign* again sends
      nothing. *Cancel correction* empties the form and *Sign* comes back.
- [ ] Skip the two-terminal checks if a second window cannot be run against this node, and say so.

**Measurement 5 — the real Tauri IPC** (the walk stubbed `invoke`, so it could not prove the argument names). The
webview sends `patientId`, `charts`, `target`, `tolerated`, `date`, `text` and `credential`, and the entry's own
snake_case `corrects`; a name Tauri cannot map fails the call with an "invalid args" error.

- [ ] "Recorded." after a correction, a de-label, a withdrawal of a line, of a "none known" statement and of a
      de-label, never "invalid args" (`allergy_record` with `entry.corrects`, `allergy_challenge`, `allergy_retract`).
- [ ] The console rows of Measurements 1 and 2 show each field as typed: `tolerated_term`, `date_precision` /
      `date_value` (`month` / `2022-03`), `text` (`wrong patient`, and `NULL` where nothing was typed).

**The byline markers (optional, with section 24's setup and its `conf` helper).**

- [ ] As `nurse-a`, record `penicillin`, *Allergy*, *Anaphylaxis* on a fresh chart, then *Entered in error* on it.
      As `boss`, repudiate `nurse-a`'s key (section 24 Measurement 1). Reopen the chart: the anaphylaxis is back on the
      strip; the list reads "Not counted: entered in error by {Nurse A's name} (key had been repudiated)" under "Not
      counted:", and the line's byline ends " by {Nurse A's name} (key had been repudiated)". A repudiated key takes
      no warning away (ADR-0097 decision 11).
- [ ] A signer whose key `conf` reports `unconfirmed` (section 23's Measurement 3 member): her lines' bylines end
      " (signer unconfirmed)", and her *Entered in error* counts.

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] Each line's buttons are reached by Tab and read with the line: "Correct: Allergy: penicillin → rash …",
      "De-label: …", "Entered in error: …", "Withdraw de-label: Historically reported: …", "Entered in error:
      Historically reported: …".
- [ ] Whether the retract row's "This strikes the line and its earlier versions. …" is read when the row opens (it
      is a paragraph before the focused *Reason* field, not its description).
- [ ] An inline row is read as a group named for its button and line, its fields by their labels (*Tolerated*, "When —
      leave empty if not known", *Note (optional)*, *Reason (optional)*); the focus lands in its first field.
- [ ] A refusal in a row is read when it appears.
- [ ] Note whether "Correcting: …" is read when *Correct* moves the focus to *Substance* (it is a paragraph above the
      form, not the field's description), and whether the suspension sentence is announced (it is not an alert).
- [ ] Each history list is read with its heading ("Historically reported (de-labelled):", "Entered in error:", "Not
      counted:", "Previously recorded:").
- [ ] A historical or entered-in-error line is distinguishable from a live allergy without colour: its text starts
      "Historically reported:" or "Entered in error:".
- [ ] No dialog at any point; the passphrase is asked only by the signer strip.

**WebKit.** The window is WebKit (Tauri on macOS). The webview was walked headlessly in Chromium and Playwright's
WebKit with a stubbed `invoke`, never in the real window: walk each act above in the real window, including the
suspended correction, and note anything that differs from the words above, in particular the inline row's focus,
Escape, and the muted nested "Earlier:" lists.

**What could not be run here.** Every stopwatch figure, the VoiceOver pass, the real Tauri IPC, the two-terminal
checks and the real window's WebKit need the window and a human. The floor was run by
`db/tests/075_allergy_overlays_test.sql` and `allergy_overlay_floor.rs`; signing and reading by `allergy_overlays.rs`
and `window_role_grants.rs`; the fold and its words by `allergy/thread_tests.rs`, `allergy/view_overlay_tests.rs` and
`allergy/view_history_tests.rs`. The window's commands were run by `cairn-gui-tauri`'s DB-gated
`allergy_overlays_tests.rs` (CI runs those too, #905), the target rule also by the pure
`allergy_overlays_pure_tests.rs`; the webview by source guards (`allergy_overlays_webview_tests.rs`) and the stubbed
walk. An outcome that is not known (#814) is pinned by `allergy_overlays_pure_tests.rs`'s
`an_interrupted_overlay_is_not_known_and_never_retried`.
`TEMPLATE.md` carries a matching block (*Allergy overlays*).

## 29. A drug allergy coded against drugref, and the medication check (allergy slice 3, ADR-0098)

The slice's gestures:
- **The pick.** While the allergen is *Drug*, three letters in *Substance* list drugs and drugref allergy groups under
  the field (a group reads "{name} (group)", unless its name already says "group": the real "Penicillins (allergy group)"
  reads as it is). Choosing one codes the entry. Typing on, or pressing *Other substance*,
  drops the coding, and the entry is then recorded as typed.
- **The check.** Every current line of the medication list is read against the live drug allergies on every read:
  - a hit carries the loud **Allergy** tag beside the drug's name and its words on a row under the line;
  - a previous adverse effect is a muted row;
  - a line some live allergy could not be verified against carries the small **not checked** tag and no words.
- **The review status.** A group that is not clinically reviewed is said in the *Allergies* tab's list only:
  " (drug group not clinically reviewed)".

Paper counterpart: write "Penicillin — anaphylaxis" in the drug chart's allergy box. The prescriber or pharmacist then
reads that box against every line of the drug chart before a dose is given. **Live only**: a `--mock` window has no
drug list (the pick shows its hint) and no allergies.

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| A coded entry, the form open | the first keystroke in *Substance* | "Recorded." and the medication list's tags redrawn | **≤ 15 s** |
| A free-text entry, the pick present | the first keystroke in *Substance* | "Recorded." | **≤ 10 s** |
| The pick appears | the third letter typed | the option list drawn | **≤ 300 ms** |
| Reading a hit on a medication line | the list on screen | the tag and its words read | no click, no hover |
| Telling an unchecked line from a checked one | the list on screen | read | at a glance |
| The medication pane's open, drugref present vs absent | the chart opened | the list drawn | **+ ≤ 100 ms** |

The budgets are the plan's gestures, **with the key held** (`--key-hold-seconds 900`). Time the two entries again on
a shared terminal (no hold, the clock starting at the first keystroke in the signer strip's *Staff ID*) and record
both. Steps:
- record a coded entry: paper *N* = 1 (write the line) → forced *M* = 1 (one signed event; the coding rides on it) →
  target *K* = 1 (type, choose or keep typing, Sign);
- check the list: 1 (read the box against the chart) → 0 → 0, computed on every read.

The node times the write half of an entry as **`allergy-record`** (section 5), coded or not. **A figure outside its
budget, or an `M > N`, is the finding: file an issue, and never adjust the budget.**

**Setup A: a drugref WITH its allergy groups.** The check needs drugref's `allergy_group` table and its
`allergy_check` function (drugref db/067–069, drugref PR #225). Which local database to copy it from (all on :5532,
checked 2026-11-10):

| Database | Has the allergy groups? | Use it? |
|---|---|---|
| `drugref_allergy` | Yes: built by drugref's allergy-groups round, at drugref db/069, groups ingested (MeSH 2026). One group, "Penicillins (allergy group)", `structural-seed`. Its `allergy_check` result shape matches db/076's string exactly. | **Yes, the source.** drugref's notes say never patch it, so only `pg_dump` from it. |
| `drugref_profiles` | **No**: it is at drugref db/065. | No: Cairn would read it as "no drug list". |
| `drugref_test` | It has db/067–069 but no groups, and drugref's pytest recreates it. | Never: it is not a source. |

If `drugref_allergy` is gone, build a new one from the drugref repository, as its own HANDOVER describes:
1. `createdb -T drugref_profiles drugref_allergy`;
2. migrate it to db/069;
3. `drugref ingest allergy-groups --release 2026 --desc … --supp …` (the MeSH 2026 descriptor and supplementary files).

Then check the source before copying it. The query below must print exactly the line under it; any other shape reads
as "no drug list" on purpose (ADR-0098 decision 14), and is a finding against db/076's shape string, not something to
patch around:

```bash
psql -h 127.0.0.1 -p 5532 -d drugref_allergy -Atc "SELECT pg_get_function_result('drugref.allergy_check(uuid,uuid)'::regprocedure)"
# TABLE(outcome text, match_kind text, reason text, group_class_uuid uuid, group_name text, group_mesh_ui text, review_status text, allergen_component uuid, prescribed_component uuid)
```

**Install it into the rig's Cairn database as the schema `drugref`, OWNED BY THE OWNER** (ADR-0098 decision 13):
whoever can replace `drugref.allergy_check` runs SQL with the door owner's rights every time the window reads a
medication list. Build this checkout first. Then let any owner `cnode` command load db/076 (every owner connect
replays the schema), and re-run section 0's `provision-window-role`, because the build moves `SCHEMA_GENERATION` to
76. Use the PG18 `pg_dump` from `$PGBIN`, never the one on `PATH` (on the maintainer's Mac that is PG16, which refuses a
PG18 server):

```bash
"$PGBIN/pg_dump" -h 127.0.0.1 -p 5532 -d drugref_allergy -n drugref --no-owner --no-privileges \
  | "$PGBIN/psql" "$CONN" -v ON_ERROR_STOP=1 -q
psql "$CONN" -Atc "SELECT nspowner::regrole FROM pg_namespace WHERE nspname = 'drugref'"   # the owner ($USER)
psql "$CONN" -Atc "SELECT cairn_drug_available()"                                          # t
psql "$WINDOW_CONN" -Atc "SELECT count(*) FROM cairn_drug_search('amox', 12)"              # ≥ 1: the window may call the doors
psql "$WINDOW_CONN" -Atc "SELECT 1 FROM drugref.substance_moiety LIMIT 1"                  # permission denied: and nothing else
```

The grants are as follows:
- **Restored this way**, the owner owns the schema, so no grant is needed.
- **A non-superuser door owner, with drugref owned by another role**, needs USAGE on the schema `drugref`, EXECUTE on
  `drugref.allergy_check(uuid, uuid)`, and SELECT on **every** drugref table and view that `allergy_check` reads.
  That is not only the three that `cairn_drug_available()` checks: `moiety_allergy_fold`, `allergy_group_member`,
  `allergy_mesh_placement`, `identity_claim` and `substance_composition` too. Without them, the facts door raises and
  every line reads "not checked" (ADR-0098 decision 12). That is honest, but it is not a check.
- **Never grant drugref to `cairn_window`.** The four doors are its whole interface.

The drug codes the seed below needs come from the copy (`dr` is a function, like `cnode`):

```bash
dr() { psql "$CONN" -Atc "SELECT moiety_uuid FROM drugref.substance_moiety WHERE display_name = '$1'"; }
cmed() { cnode medication-assert "$1" --term "$2" --dose-amount 1 --dose-unit g --formulation tablet \
           --coding-system drugref-moiety --coding-code "$(dr "$2")" --coding-display "$2"; }
umed() { cnode medication-assert "$1" --term "$2" --dose-amount 1 --dose-unit g --formulation tablet; }   # uncoded
for d in amoxicillin flucloxacillin cephalexin metformin perindopril codeine; do [ -n "$(dr $d)" ] || echo "no moiety $d" >&2; done
```

**Setup B: the charts.** Use section 27's setup: sections 0 and 2, section 16's Setup and Measurement 2, `nurse-a`,
and the `cnode` and `achart` functions. Then:

```bash
K1=$(achart "Check Group" 1991-01-01)      # a GROUP allergy against five lines
K2=$(achart "Check Moiety" 1992-02-02)     # a DRUG allergy (amoxicillin) and an adverse effect
K3=$(achart "Check Typed" 1993-03-03)      # a typed (uncoded) allergy and a drug in no group
T1=$(achart "Check Timed" 1994-04-04)      # Measurement 3's entries
for c in "$K1" "$K2" "$K3" "$T1"; do [ -n "$c" ] || echo "a registration failed — read the output above" >&2; done
for c in "$K1" "$K2" "$K3"; do cmed "$c" amoxicillin; cmed "$c" flucloxacillin; cmed "$c" cephalexin; cmed "$c" metformin; done
umed "$K1" Augmentin; cmed "$K2" perindopril; cmed "$K3" perindopril
```

Launch as section 3 on `$K1` with `--key-hold-seconds 900`, and unlock the terminal.

**Measurement 1: the pick and the words, through the real `med_list` command** (ADR-0098 (d): no test drives the
whole command against a real drugref; this measurement does).

- [ ] **The pick.** On `$K1`, open the *Allergies* tab and press *Drug*, then type `pe`: no list. Type `n`: within
      a blink, a list. With the real drugref, `pen`, `penic`, `penicillin` and `penicillins` each list the group
      **first**, reading "Penicillins (allergy group)" with no second "(group)", then drugs (ruling F2, #1057).
- [ ] Choose the group with ↓ and Enter. The field reads "Penicillins (allergy group)" and the list closes. Under the
      field, with no hover, a line reads **"Coded as: Penicillins (allergy group)"** (ruling F3). Press
      *Allergy*, *Anaphylaxis*, *Seen documented*, *Sign*. The strip reads "Allergy: Penicillins (allergy group) →
      anaphylaxis" with no suffix. The *Allergies* tab's line ends **" (drug group not clinically reviewed)"**, because
      the group is `structural-seed`.
- [ ] **The medication list, redrawn without a refresh** (the act re-reads it). Each line reads as follows, and every
      tag and every row of words shows with no click or hover:
      - **amoxicillin**: the **Allergy** tag, and under the line "amoxicillin is a Penicillins (allergy group); allergy
        recorded: anaphylaxis";
      - **flucloxacillin**: the same, with "flucloxacillin is a …";
      - **cephalexin**: **no tag**. drugref answers `no-match`, because it has no cross-allergy rule (ADR-0098 (a),
        #1055). This is the known gap: note it, and do not file it again;
      - **metformin**: no tag (`no-match`, a verified negative);
      - **Augmentin** (uncoded): the small **not checked** tag and no words.
- [ ] The wire, at the console: `psql "$CONN" -c "SELECT term, coding FROM clinical_allergy WHERE patient_id = '$K1'"`
      shows `{"code": "55a1d1a0-…", "system": "drugref-class", "display": "Penicillins (allergy group)"}`. Check the
      class uuid against `psql "$CONN" -Atc "SELECT class_uuid FROM drugref.allergy_group"`.
- [ ] **A drug allergen.** On `$K2`, type `amox`. The list starts "amoxapine", "amoxecaine", then "amoxicillin": note
      whether a look-alike first option makes the wrong pick easy (amoxapine is an antidepressant). Press ↓ once and
      Enter: the line under the field reads **"Coded as: amoxapine (drug)"** — the wrong pick is visible. Type one
      letter: the line goes. Clear the field, type `amox` again and choose "amoxicillin": the line reads "Coded as:
      amoxicillin (drug)". Then *Allergy*, *Anaphylaxis*, *Sign*; the line goes with the emptied form. Then
      record an adverse effect: type `metf`, choose "metformin", *Adverse effect*, *GI upset*, *Sign*. The list reads:
      - **amoxicillin**: **Allergy**, "Allergy recorded: amoxicillin → anaphylaxis";
      - **flucloxacillin**: **Allergy**, "flucloxacillin is in the same group as amoxicillin (Penicillins (allergy
        group)); allergy recorded: anaphylaxis";
      - **metformin**: no tag, and a muted "Previous adverse effect: metformin → GI upset" (never the loud tag);
      - **cephalexin** and **perindopril**: no tag (`no-match`).
- [ ] **Not checked.** On `$K3`, type `penicillin` and *do not choose*: *Allergy*, *Rash*, *Sign*. Every coded line
      reads **not checked** (an uncoded allergen cannot be checked by code). Then type `codei`, choose "codeine",
      *Allergy*, *Rash*, *Sign*. drugref places codeine in no group (`allergen-in-no-group`), so every line still
      reads **not checked**, and none is marked (ruling R1).
- [ ] **An edit drops the coding.** On a fresh chart (`achart`), type `amoxi`, choose "amoxicillin", then add a
      letter to the field and delete it (the name reads as before), then sign. Separately, choose a drug and then
      press *Other substance*, then *Drug* again, then sign. In both cases the console row's `coding` is `null`.
- [ ] **Correct keeps the coding.** On `$K2`, press *Correct* on the amoxicillin line and change the reaction only,
      then *Sign*: the new row's `coding` is the same as the old one's. Press *Correct* again, change the *Substance*
      text, and *Sign*: `coding` is `null`.
- [ ] **No drug list.** At the console, run `psql "$CONN" -c "ALTER SCHEMA drugref RENAME TO drugref_off"`, then
      reopen `$K2`.
      - The pick shows "No drug list on this terminal: the name is recorded as typed" under *Substance*.
      - The amoxicillin line is still marked (by name and code). flucloxacillin, cephalexin, perindopril and
        metformin read **not checked**: there is no group answer without drugref, and the amoxicillin allergy can no
        longer be verified against them. metformin keeps its muted note.
      - Nothing fails, and nothing reads "could not be read".

      Then run `psql "$CONN" -c "ALTER SCHEMA drugref_off RENAME TO drugref"`.

**Measurement 2: the pane's open time, drugref present vs absent (+ ≤ 100 ms).** The window times no pane open, so
measure what this slice adds directly: the facts door, timed as the window, for five allergens by twenty lines (a
worst case worth timing). The window cannot read drugref, so build the two arrays as the owner:

```bash
A=$(psql "$CONN" -Atc "SELECT array_agg(moiety_uuid)::text FROM (SELECT moiety_uuid FROM drugref.substance_moiety ORDER BY moiety_uuid LIMIT 5) s")
M=$(psql "$CONN" -Atc "SELECT array_agg(moiety_uuid)::text FROM (SELECT moiety_uuid FROM drugref.substance_moiety ORDER BY moiety_uuid OFFSET 100 LIMIT 20) s")
for i in 1 2 3 4 5; do psql "$WINDOW_CONN" -c '\timing on' -c "SELECT count(*) FROM cairn_drug_facts('$A'::uuid[], '$M'::uuid[])"; done
```

- [ ] Record the five times. 100 pairs took about 5 ms on the maintainer's Mac (`drugref.allergy_check` called
      directly, 2026-11-10). A figure near 100 ms is the finding.
- [ ] Then by eye, or with a screen recording stepped frame by frame: open `$K1` five times with drugref present and
      five times with it renamed away, as above. Note any visible difference in when the list draws.

**Measurement 3: the timings (five runs each, held key, then shared terminal).**

- [ ] **A coded entry (≤ 15 s).** On `$T1`, with the form open: start at the first keystroke in *Substance*, type
      `amoxi`, ↓, Enter, *Allergy*, *Anaphylaxis*, *Seen documented*, *Sign*; stop when "Recorded." shows and the
      list's tags are redrawn. On later runs, pick `penicillins` (the group), `codei`, `trimeth` and `flucl`.
- [ ] **A free-text entry with the pick present (≤ 10 s).** The same gesture, ignoring the list: type `penicillin`,
      *Allergy*, *Anaphylaxis*, *Seen documented*, *Sign*. The list must not get in the way. Note whether Enter, Tab
      or the open list ever cost a step.
- [ ] **The pick (≤ 300 ms).** With a screen recording, step from the frame where the third letter appears to the
      frame where the list draws, five times. This is 150 ms of deliberate delay plus the search.
- [ ] Then the write halves: `psql "$CONN" -c "SELECT * FROM ui_gesture_timing WHERE gesture_kind = 'allergy-record'"`.
- [ ] Relaunch with no `--key-hold-seconds` on fresh charts and repeat both entries.

**Measurement 4: the real Tauri IPC** (the walk stubbed `invoke`). The webview sends `drug_search`'s `text`, and
`allergy_record`'s `coding` (`{system, code, display}`) beside `entry`. A name Tauri cannot map fails the call with an
"invalid args" error.

- [ ] The pick lists options. It never reads "No drug list on this terminal" while drugref is installed: that would
      mean the call failed and was read as no list (#1058).
- [ ] A picked entry's console row carries its coding (Measurement 1). A medication list that fails shows its own
      error, never an empty list.

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] **The loud tag.** A marked line's row header is read with the drug's name **and the word "Allergy"**, and each
      mark's row under the line is read as text. Neither relies on colour: the tag is a word.
- [ ] **The small tag.** An unchecked line's row header is read with "not checked". It is told apart from a checked
      line by that word, not by colour or weight.
- [ ] A muted adverse-effect row is read, and it is distinguishable from a mark by its words ("Previous adverse
      effect: …").
- [ ] "Allergies could not be read: medications not checked against them" is read when it appears (it is a status,
      above the list). It cannot be produced by hand on this rig; `allergy_check_db_tests.rs`'s
      `med_list_draws_when_the_allergy_read_fails` pins its words. If a real failure shows it, note whether it was read.
- [ ] *Substance* is announced as a combo box. Whether the option count, or the active option during ↓ / ↑, is
      announced (the list is a `listbox` with `aria-expanded` on the field). Escape closes it.
- [ ] The hint "No drug list on this terminal: …" is read or visible.
- [ ] No dialog at any point.

**WebKit.** The window is WebKit (Tauri on macOS). The webview was walked headlessly in Chromium, with a stubbed
`invoke` and rows drawn by `nameCell`/`allergyRows` directly; a headless WebKit walk covered only the pick's labels
and the "Coded as" line. **The real window's WebKit has not been walked.** Walk the pick in the real window and note anything that differs from the words above, in particular:
- ↓ / ↑ / Enter / Escape in the field;
- a click on an option, which moves the focus;
- the list left open when Tab leaves the field (there is no blur close, #1058);
- the tags' layout inside the row header on a narrow window.

**What could not be run here.** Every stopwatch figure, the VoiceOver pass, the real Tauri IPC, the real window's
WebKit and the full `med_list` command against a real drugref need the window and a human. The rest was run as
follows:
- **The floor:** `db/tests/074_clinical_allergy_test.sql` and `db/tests/076_drug_read_door_test.sql` section 4.
- **The doors against a stub:** `db/tests/076_drug_read_door_test.sql` and `drug_read_door.rs`,
  `drug_read_door_shape.rs` and `drug_answers_read.rs`. That includes `the_window_role_can_call_the_doors`.
- **The check:** `allergy/check_tests.rs` and `check_unverified_tests.rs`.
- **The window's commands:** `cairn-gui-tauri`'s DB-gated `allergy_check_db_tests.rs`, on the stub and on a
  rolled-back transaction (CI runs those too, #905).
- **The webview:** source guards (`drug_pick_webview_tests.rs`) and the stubbed walks (Chromium; the pick's labels and
  "Coded as" line in Chromium and WebKit).

The real drugref's group-first order (#1057) was checked only by running the door's query read-only against
`drugref_allergy`, never in the window. `TEMPLATE.md` carries a matching block (*The medication check*).

## 30. Charting a medication from one line, and the check at charting (charting slice 1a, ADR-0099)

> [!NOTE]
> This section records slice 1a's lone-line Sign. Batch charting slice 1 (section 31) replaced it in the window,
> and #1139 deleted its `med_chart` command, so the Sign gestures here can no longer be run as written: the line
> editor now only reads and checks, and Sign is the list's (section 31). Sections 31 and 35 still use this section's
> budgets as their baseline.

The slice's gestures:
- **The presses.** Over a chart on screen the medication pane shows *Start medication* and *Already taking*. Either one
  opens one line, and the pressed one reads as pressed.
- **The line.** Type the drug, then the directions: `amox 500mg tds`. From the 4th letter of a drug part a list of
  drugs drops down (drugs only, never a group), the top one highlighted. Enter takes it, and "Coded as: …" shows under
  the line. A combination is typed as its parts, `amox + clav 875/125 bd`, one pick per part. Under the line the
  read-back row says "Drug · Form · Strength · Dose · Route · How often", "—" for each field not read, then "not read:
  …".
- **The check.** The line carries ADR-0098's **Allergy** tag and words, a muted note, or the small **not checked** tag,
  before Sign. On *Start medication* a mark also shows "Reason for charting despite the warning", and Sign stays
  unavailable until something is typed there. *Already taking* shows the mark and asks no reason.
- **Cancel**, or Escape with no list open, discards the unsigned line.
- **After Sign** the line closes, "Charted." is said, and the list shows the line with its dose cell as `dose — sig`.

Paper counterpart: write "Amoxycillin 500 mg tds PO" on the drug chart and sign it; write "penicillin allergy —
benefit outweighs risk" beside a new order. **Live only**: a `--mock` window shows no presses.

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Chart a common drug from the line, the pick present | the press of *Start medication* | "Charted." and the line drawn in the list | **≤ 10 s** |
| The same, no drug list (drugref renamed away) | the press | "Charted." | — (record) |
| Reading the line before Sign | the line typed | the drug, dose, route and any allergy hit read | no click, no hover |
| An override: Start against a listed allergy | the press | "Charted." | — (record; the reason typed is the one extra step) |
| A combination by its parts (`amox + clav 875/125 bd`) | the press | "Charted." | — (record; two picks) |
| *Already taking* × 10 lines (a home list) | the first press | the tenth "Charted." | — (record; #1072) |

The budgets are the plan's gestures, **with the key held** (`--key-hold-seconds 900`). Time them again on a shared
terminal (no hold, the clock starting at the press) and record both. Steps:
- chart a line: paper *N* = 1 (write and sign) → forced *M* = 1 (one signed event) → target *K* = 1 (the line and Sign);
- an override: *N* = 1 written note → *M* = 0 extra (it is in the event) → *K* = 1 typed field;
- *Start* vs *Already taking*: *N* = 0 on paper → *M* = 0 extra → the press replaces one Add;
- a home list of *n* lines: paper *N* = 1 signature → as built *n* Signs. **This is the `M > N` candidate filed as
  #1072**: record the figure there, do not re-file it.

The node times the write half of a charted line as **`medication-chart`** (section 5). **A figure outside its budget,
or an `M > N` other than #1072, is the finding: file an issue, and never adjust the budget.**

**Setup.** Section 29's Setup A (drugref with its allergy groups, owned by the owner). Build
this checkout first, let an owner `cnode` command replay the schema, and re-run section 0's `provision-window-role`,
because the build moves `SCHEMA_GENERATION` to 77. Then three charts with section 27's `achart`:

```bash
C1=$(achart "Chart Penicillin" 1981-01-01)   # a GROUP allergy: Penicillins (allergy group)
C2=$(achart "Chart Clean" 1982-02-02)        # no allergies
C3=$(achart "Chart Timed" 1983-03-03)        # the timings
for c in "$C1" "$C2" "$C3"; do [ -n "$c" ] || echo "a registration failed — read the output above" >&2; done
```

Launch as section 3 on `$C1` with `--key-hold-seconds 900`, and unlock the terminal. On `$C1`, record the allergy
in the window as section 29 Measurement 1 does: *Drug*, `penicillin`, choose "Penicillins (allergy group)",
*Allergy*, *Anaphylaxis*, *Seen documented*, *Sign*. On `$C2`, record "No known drug allergies".

**Measurement 1: the line, the pick and the read-back.**

- [ ] On `$C2`, press *Start medication*. It reads as pressed, and the field has the focus. Type `amo`: no list.
      Type `x`: a list of drugs, no group in it, each by its full name. Note the first option and whether it is the
      drug most charted on this node (on a fresh rig, the shortest name).
- [ ] Press ↓ until "amoxicillin" is highlighted, then Enter. "Coded as: amoxicillin" shows under the line. Type
      ` 500mg tds`. The read-back reads "Drug amoxicillin · Form — · Strength — · Dose 500 mg · Route — · How often
      three times daily". Sign.
- [ ] The list shows **amoxicillin** with the dose cell "500 mg — 500mg tds". At the console:
      `psql "$CONN" -c "SELECT charted_as, route, strength, components FROM medication_charting WHERE patient_id = '$C2'"`
      reads `started-here` with the rest empty.
- [ ] **The parse never guesses.** Without signing, type each of these and read the read-back, then Cancel:
      - `ceftriaxone 1g IV stat`: Dose 1 g, Route iv, How often "stat";
      - `amox 1,5mg tds`: Dose —, "not read: 1,5mg";
      - `amox 500mg 250mg tds`: Dose —, both doses under "not read";
      - `amox bd tds`: How often —, "not read: bd tds";
      - `amox tab 500mg`: Form tablet, Strength 500 mg, Dose — (no count is assumed).
- [ ] **An edit drops the coding.** Pick "amoxicillin", then change one letter of the drug word and change it back.
      "Coded as" is gone, and the line reads **not checked** until a new check answers. Sign. Then the newest thread on
      the chart has no coding:

      ```bash
      psql "$CONN" -c "SELECT s.medication_id, s.term, c.coding_code FROM medication_statement s
        LEFT JOIN medication_coding c USING (medication_id) WHERE s.patient_id = '$C2'
        ORDER BY s.medication_id DESC LIMIT 1"   # coding_code is empty
      ```

      (Thread ids are UUIDv7, so the largest is the newest.)
- [ ] **Cancel.** Open the line, type something, press Cancel: the line closes, nothing is signed, and the focus is
      on *Start medication*. Open it again and press Escape with no list open: the same. With the list open, Escape
      closes only the list.

**Measurement 2: the check at charting, and the reason.**

- [ ] On `$C1`, *Start medication*, `amox`, choose "amoxicillin", ` 500mg tds`. Before Sign, with no click: the
      **Allergy** tag and "amoxicillin is a Penicillins (allergy group); allergy recorded: anaphylaxis" on the line,
      and "Reason for charting despite the warning" below it. Sign is unavailable.
- [ ] Type three spaces in the reason: Sign stays unavailable. Type `benefit outweighs risk`, Sign. "Charted.".
      `psql "$CONN" -c "SELECT override_reason, override_against FROM medication_charting WHERE patient_id = '$C1'"`
      reads the reason and one `{"source": "allergy", "ref": <uuid>}` entry. Check the `ref` against
      `psql "$CONN" -Atc "SELECT event_id FROM clinical_allergy WHERE patient_id = '$C1'"`.
- [ ] **Already taking.** On `$C1`, *Already taking*, `flucl`, choose "flucloxacillin", ` 500mg qid`. The mark shows,
      and no reason field. Sign. The row reads `pre-existing`, no override.
- [ ] **A combination.** On `$C1`, *Start medication*, type `amox`, choose it, then ` + clav`, choose "clavulanic
      acid", then ` 875/125 bd`. "Coded as" reads both parts. The mark shows (through the amoxicillin part). Type a
      reason, Sign. The list's name reads "amoxicillin + clavulanic acid", and its line carries the **Allergy** tag. The
      console row's `components` holds both parts, each with its coding.
      - **If the drug list has no clavulanic acid**, leave ` clav` unpicked. "Coded as" reads "amoxicillin + clav (not
        coded)", and the mark still shows. Sign: the list's name reads **"amoxicillin + clav"** (an unpicked part keeps
        its words), it carries the **Allergy** tag, and the console row's second component has `"coding": null`.
- [ ] **A brand typed as the drug.** On `$C1`, *Start medication*, `Augmentin 875/125 bd`, no pick (the drug list has
      no brand names, #1065). The line reads **not checked** and asks no reason. Note it: this is the gap #1065 owes.
- [ ] **The check is re-run at Sign.** An allergy recorded elsewhere while a line is open cannot be produced by hand
      on this rig: there is no console verb for an allergy, and an allergy recorded in this window re-reads the list,
      which checks the open line again. `med_list_db_tests.rs::an_allergy_entered_after_the_tick_refuses_and_unticks_only_that_line`
      and `med_list_review_db_tests.rs::a_warning_recorded_before_the_tick_but_never_drawn_refuses` pin it.
      What can be seen, on a fresh `achart` (not `$C1`, which Measurement 3 needs) with the Penicillins allergy
      recorded: open a *Start* line for amoxicillin, see its mark, then sign the allergy's *Entered in error* in the
      allergy list. The open line reads **not checked** at once, then clean, and the reason field goes.
- [ ] **No drug list.** `psql "$CONN" -c "ALTER SCHEMA drugref RENAME TO drugref_off"`, then on `$C1` press *Start
      medication* and type `amox`: "No drug list on this terminal: the medication is charted as typed". Type
      ` 500mg tds`. The line reads **not checked** and asks no reason (ADR-0099 (h): an uncoded line cannot be checked
      against a coded group allergy). Sign: it charts uncoded, and the list line reads **not checked**. Then
      `psql "$CONN" -c "ALTER SCHEMA drugref_off RENAME TO drugref"`.

**Measurement 3: the timings (five runs each, held key, then shared terminal).**

- [ ] **A common drug (≤ 10 s).** On `$C3`, from the press of *Start medication* to "Charted.": `amox`, Enter on the
      right option, ` 500mg tds`, Sign. On later runs: `paracet` ` 1g qid po`, `cefal` ` 500mg qid`, `metfo` ` 500mg
      bd`, `atorv` ` 40mg nocte`. Note how often the top option was the wrong drug.
- [ ] **No drug list.** The same gesture with drugref renamed away (record).
- [ ] **An override.** On `$C1`: the same gesture plus the reason (record).
- [ ] **A home list.** On a fresh `achart`, ten lines by *Already taking*, one after another (record; #1072).
- [ ] Then the write halves:
      `psql "$CONN" -c "SELECT * FROM ui_gesture_timing WHERE gesture_kind = 'medication-chart'"`.
- [ ] Relaunch with no `--key-hold-seconds` on fresh charts and repeat the common drug.

**Measurement 4: the real Tauri IPC** (the webview tests stubbed `invoke`). The webview sends `med_line_read`'s
`text`, `med_drug_search`'s `text`, and `med_line_check`'s `patientId`, `charts`, `typedDrug` and `parts`; Sign is
`med_list_sign`, whose arguments are section 31's. A name Tauri cannot map fails the call with an "invalid args"
error.

- [ ] The read-back fills as you type, the pick lists options with drugref installed (never the no-drug-list hint),
      and the line's tag follows the allergies (Measurement 2).
- [ ] A signed line's console rows match Measurements 1 and 2.

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] The two presses are reached by Tab and read with their pressed state.
- [ ] The line is announced as a combo box. Note whether the active option is announced during ↓ / ↑ (it is not
      expected to be: #1070).
- [ ] Note whether the **Allergy** tag and its words are announced when they appear while typing (they are not live
      regions: #1070). Whether "Coded as: …" and the read-back are read (both are polite live regions).
- [ ] The reason field is reached by Tab and read with its label. A refusal under the line is read when it appears.
- [ ] A charted line's row is read with its dose cell, "500 mg — 500mg tds", never "dose not recorded" for a
      line with directions.
- [ ] No dialog at any point.

**WebKit.** The window is WebKit (Tauri on macOS). The webview was pinned by source guards and walked headlessly
with a stubbed `invoke`. **The real window's WebKit has not been walked.** Walk the line in the real window and note
anything that differs from the words above, in particular ↓ / ↑ / Enter / Escape in the field, a click on an option,
and the line on a narrow window.

**What could not be run here.** Every stopwatch figure, the VoiceOver pass, the real Tauri IPC and the real window's
WebKit need the window and a human. The rest was run as follows:
- **The wire:** `cairn-event`'s `medication/charting.rs` tests.
- **The floor, projection and door:** `medication_charting_floor.rs`, `medication_charting_projection.rs`,
  `medication_drug_search_door.rs`, `medication_chart.rs` (DB-gated, against the drug stub).
- **The parser and the check:** `medication/line_tests.rs`, `allergy/check_combination_tests.rs`.
- **The window's commands:** `cairn-gui-tauri`'s `med_chart_tests.rs` and `med_chart_rows_tests.rs` (pure) and
  `med_chart_db_tests.rs` (the check) and `med_list_signed_db_tests.rs` (what the list's Sign signs), DB-gated; CI
  runs those too, #905.
- **The webview:** source guards (`med_chart_webview_tests.rs`, `med_chart_line_webview_tests.rs`).

`TEMPLATE.md` carries a matching block (*Charting a medication*).

## 31. Charting a medication list under one signature (batch charting slice 1, ADR-0100)

The slice's gestures:
- **The list.** *Start medication* and *Already taking* each add a line to the list under the medication pane, headed
  "Unsigned lines typed by {name}". Each line has a tick box, *Remove* and section 30's line editor. A line saves one
  second after its last change. While typed it reads `unfinished`; Enter, Escape or leaving it finishes it.
- **The ticks.** A finished line that is complete (drug picked, form, dose and how often read), checked clean, and on a
  chart whose drug allergies were asked, is drawn ticked. Every other line reads "not ticked: Sign leaves it unsigned"
  until ticked by hand. On a *Start* line with an allergy mark the box stays disabled until a reason is typed. A
  second line of a drug already in the list or on the chart reads "already on the list: {line}" and is not ticked.
- **Sign ticked lines** charts every ticked line under one key release, each its own event, and says
  `Charted {k} of {n}`, then each line not charted with its reason. Charted lines leave the list; the rest stay.
- **The list waits.** It is never charted by a timer. "Waiting for you" counts it ("{n} unsigned medication
  line(s)", *Open medication list*). Another terminal holding it shows "These lines are open on another terminal: …"
  and *Continue here*. *Remove* asks nothing and leaves no record.

Paper counterpart: the admission medication history, lines written under each other and one signature at the
bottom; a line crossed out. **Live only**: a `--mock` window has no list.

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| A common line in the list | the press (or Enter after the last line) | the line drawn ticked or not | **≤ 10 s** (as section 30) |
| Sign over a 10-line list | the press of *Sign ticked lines* | `Charted 10 of 10` drawn | **≤ 3 s** (M3 Max) |
| A 10-line home list, start to finish | the first press | `Charted 10 of 10` | — (record; compare section 30's ten Signs) |
| Resuming after being called away | opening the chart again | the list back as left | **0 acts** |
| Removing a line | — | — | **1 press**, no dialog |

The budgets are with the key held (`--key-hold-seconds 900`); repeat the Sign on a shared terminal and record both.
Steps:
- a 12-line home list: paper *N* = 12 lines + 1 signature → forced *M* = 1 human signature act (12 events) → target
  *K* = 12 lines + 1 Sign, plus one more Sign only when a warning arrived meanwhile;
- resuming: *N* = 0 (the sheet lies there) → *M* = 0 → *K* = 0;
- removing a line: *N* = 1 (cross it out) → *K* = 1 press.

The node times the Sign as **`medication-chart`** (section 5), its count the lines charted. **A figure outside its
budget, or an `M > N`, is the finding: file an issue, and never adjust the budget.**

**Setup.** As section 30 (drugref with its allergy groups), but build this checkout and re-run section 0's
`provision-window-role`, because the build moves `SCHEMA_GENERATION` to 78. Then:

```bash
L1=$(achart "List Penicillin" 1984-04-04)   # Penicillins (allergy group) recorded, as section 30's $C1
L2=$(achart "List Clean" 1985-05-05)        # "No known drug allergies" recorded
L3=$(achart "List Unasked" 1986-06-06)      # nothing recorded: allergies not yet asked
for c in "$L1" "$L2" "$L3"; do [ -n "$c" ] || echo "a registration failed — read the output above" >&2; done
```

Record the allergy on `$L1` and "No known drug allergies" on `$L2` in the window, as section 30's Setup does. Name a
clinician in who's here (`dr-a`) before typing any line.

**Measurement 1: the list and its ticks.**

- [ ] On `$L2`, *Already taking*, `amox`, choose "amoxicillin", ` cap 500mg tds`, Enter. The line is drawn ticked.
      *Already taking*, `metfo`, choose it, ` 500mg bd`, Enter: no form word, so it reads "not ticked: Sign leaves it
      unsigned" (#1081). Note how many lines of a real home list need a typed form word.
- [ ] Type a third line, `atorv`, and leave it mid-word: it reads `unfinished` and is not ticked.
- [ ] *Already taking*, `amox` again, choose it, ` cap 250mg tds`, Enter: both amoxicillin lines are untouched by the
      default tick from now on, and the new one reads "already on the list: amox cap 500mg tds".
- [ ] Untick the first amoxicillin line by hand. Close the chart and open it again: it is still unticked. Change one
      word of it: the veto is gone with the old words.
- [ ] On `$L3` (allergies not yet asked), type a complete clean line: it is **never** drawn ticked. Tick it by hand.
- [ ] On `$L1`, *Start medication* amoxicillin ` cap 500mg tds`: the **Allergy** mark, the box disabled. Type a
      reason: the box can be ticked.

**Measurement 2: one Sign, and what it refuses.**

- [ ] On `$L2`, with three lines ticked and one not, *Sign ticked lines*: one passphrase (on a shared terminal), then
      `Charted 3 of 3`. The three are in the medication list; the unticked line stays in the draft list.
- [ ] **A warning after the tick.** On a fresh `achart` with "No known drug allergies", tick an amoxicillin line. In a
      second window (or the console, if one exists by then) record the Penicillins allergy on that chart, then press
      *Sign ticked lines* in the first: "1 ticked line(s) changed since they were ticked: nothing was signed. Look at
      them again", the line unticked with its mark. Press Sign again: the rest go in.
- [ ] **Another person's list.** Switch who's here to `dr-b`: `dr-a`'s lines leave the screen. Type `dr-a`'s staff ID
      in the strip while `dr-b` is named: Sign is refused "This list was written by …; only they can sign it", and no
      passphrase is spent.
- [ ] **Another terminal.** Type two lines as `dr-a`, quit, move the terminal-id file aside (section 18's path),
      relaunch, name `dr-a` and open the chart: it reads "These lines are open on another terminal: …", with Sign
      unavailable. *Continue here* moves the list here, and its lines can be edited and signed again.
- [ ] **Remove.** *Remove* on a line: no dialog, the line is gone, and
      `psql "$CONN" -c "SELECT count(*) FROM medication_draft_line WHERE line_id = '<its id>'"` reads 0.
- [ ] **Waiting for you.** Leave two unsigned lines on `$L2`, close the chart: the who's-here bar counts them; the
      menu reads "2 unsigned medication line(s)", and *Open medication list* opens `$L2` on its medication pane.
- [ ] **Interrupted.** Quit the window with lines typed and one ticked. Relaunch, name `dr-a`, open the chart: the
      list is back as left, ticks re-derived (time it: 0 acts budget).

**Measurement 3: the timings (five runs each, held key, then shared terminal).**

- [ ] A 10-line home list on a fresh `achart` with "No known drug allergies": from the first press to
      `Charted 10 of 10` (record), and from *Sign ticked lines* to the outcome (≤ 3 s). Compare with section 30's ten
      Signs.
- [ ] The write halves: `psql "$CONN" -c "SELECT * FROM ui_gesture_timing WHERE gesture_kind = 'medication-chart'"`.

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] Each tick box is read "Tick to sign: {line}" with its state; each *Remove* "Remove: {line}".
- [ ] `unfinished`, "not ticked: Sign leaves it unsigned" and "already on the list: …" are read with their line.
- [ ] The outcome (`Charted {k} of {n}` and each line not charted) is announced once.
- [ ] Enter on a finished line puts the focus on the press that started it, so Enter adds the next line.
- [ ] No dialog at any point.

**WebKit and the real Tauri IPC.** The webview was walked headlessly with a stubbed `invoke`. Walk the list in the
real window: `med_list_read` (`patientId`, `charts`), `med_list_save` (`patientId`, `charts`, `line`, `writer`),
`med_list_delete` (`patientId`, `lineId`, `writer`), `med_list_take` (`patientId`) and `med_list_sign` (`patientId`,
`charts`, `ticked`, `credential`). A name Tauri cannot map fails the call with an "invalid args" error.

**What could not be run here.** Every stopwatch figure, the VoiceOver pass, the real Tauri IPC and the real window's
WebKit need the window and a human. The rest was run as follows:
- **The store:** `medication_draft_list_store.rs`, `medication_draft_list_ticks.rs` (DB-gated).
- **The tick rules:** `medication/draft_tick_tests.rs`.
- **The one-line sign and its spend:** `medication_draft_line_sign.rs` (DB-gated).
- **The window's commands:** `cairn-gui-tauri`'s `med_list_tests.rs` (pure) and `med_list_db_tests.rs`,
  `med_list_held_db_tests.rs`, `med_list_review_db_tests.rs` (DB-gated; CI runs those too, #905).
- **The webview:** `med_list_webview_tests.rs`, `med_list_review_webview_tests.rs`, `med_list_claim_webview_tests.rs`.

`TEMPLATE.md` carries a matching block (*Charting a medication list*).

## 32. The same-drug de-label offer, and a coded tolerated drug (charting slice 1b, ADR-0101)

The slice's gestures:
- **The offer.** An unsigned line in the medication list whose drug is **the same drug** as a live drug allergy shows a
  button under the line, "De-label the {allergy} allergy: tolerates {drug} (recorded by {name})". "Same drug" means the
  identical drugref code: amoxicillin against a *Penicillins* allergy, a name match, or a line typed without a pick
  offers nothing. A line already charted offers nothing. Two live entries for one drug show two buttons.
- **The press** opens the allergy list's own *De-label* row for that allergy, with *Tolerated* filled in with the
  drug ("Coded as: {drug} (drug)") and the note empty; the date is today for an *Already taking* line and empty (not
  known) for a *Start medication* line. It signs nothing. The clinician signs the row
  (the signer strip; a held key costs no passphrase) and the allergy line is struck at once, before and apart from the
  list's Sign. Afterwards the lists are read again and the line's mark is gone.
- **The pick on the row.** *Tolerated* gains a drugs-only pick (three characters offer drugs). Choosing is optional;
  typing over a picked name drops the "Coded as" line, and the drug is then signed as typed.

Paper counterpart: strike the allergy line, write "tolerated amoxil {date}" beside it, initial it. **Live only**: a
`--mock` window has no list.

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Offer press to the struck line | the press of the offer | the allergy line drawn struck | **≤ 10 s**, key held |
| The offer readable before the press | the line finished | the button drawn | **0 clicks**: the drug and the allergy are both in its words |

Steps: strike, note and initial on paper *N* = 1 act → forced *M* = 1 signed de-label → target *K* = 1 press + 1 Sign on
the pre-filled row. From the allergy list directly *K* is as before plus an optional pick. **A figure outside its
budget, or an `M > N`, is the finding: file an issue, and never adjust the budget.**

**Setup.** As section 31, but build this checkout, let an owner `cnode` command replay the schema (the `db/075` edit
changes its hash; `SCHEMA_GENERATION` stays 78), then re-run section 0's `provision-window-role`: the window refuses a
database whose schema hash changed ("prepared by a different build") until you do. Then:

```bash
D1=$(achart "Delabel Amoxicillin" 1983-03-03)   # an allergy coded to the drug amoxicillin (picked from the drug list)
D2=$(achart "Delabel Penicillin" 1984-04-04)    # an allergy coded to the group Penicillins
D3=$(achart "Delabel Typed" 1985-05-05)         # an allergy "amoxicillin" typed with no pick
for c in "$D1" "$D2" "$D3"; do [ -n "$c" ] || echo "a registration failed — read the output above" >&2; done
```

Record each allergy in the window, then name a clinician in who's here (`dr-a`).

**Measurement 1: when the offer appears.**

- [ ] On `$D1`, *Already taking*, `amox`, choose "amoxicillin": the line carries the offer button with the allergy's
      byline. The same on a *Start medication* line.
- [ ] On `$D2`, the same line (amoxicillin): the **Allergy** mark, **no** offer.
- [ ] On `$D3`, the same line: no offer (the allergy has no code).
- [ ] On `$D1`, a line typed `amoxicillin` with no pick: no offer.
- [ ] On `$D1`, chart the amoxicillin line and sign it (de-label first, or with the mark's reason): the charted
      medication row offers nothing.
- [ ] On `$D1`, record a second amoxicillin allergy: the line shows two buttons, one per record; each press brings its own record's line into view.

**Measurement 2: the press and the de-label.**

- [ ] Press the offer on `$D1`: the allergy pane opens, the *De-label* row is open on that allergy, *Tolerated* reads
      amoxicillin, "Coded as: amoxicillin (drug)" shows, the date is today (an *Already taking* line; on a *Start
      medication* line the date is empty). Nothing is signed (no new allergy event):
      `psql "$CONN" -c "SELECT count(*) FROM clinical_allergy_challenge"` has not moved.
- [ ] Sign the row: one passphrase on a shared terminal, none with a held key; the allergy reads "Historically
      reported" with its byline and date, and the list line's mark and offer are gone.
      `psql "$CONN" -c "SELECT tolerated_term, tolerated_coding FROM clinical_allergy_challenge"` shows the coding
      `{"system": "drugref-moiety", …}`.
- [ ] With two amoxicillin allergies, press the first offer and sign: the second still warns and still offers.
- [ ] Press the offer, edit one letter of *Tolerated*: "Coded as" goes. Sign: the de-label lands uncoded (the
      query above reads NULL for it).
- [ ] From the allergy list directly (no offer): *De-label*, type `amox`, pick it, Sign: the coding lands.
- [ ] Press an offer, then (second window) have another clinician de-label the same allergy first, then Sign: the
      window refuses it as no longer on the list, and no key is asked.

**Measurement 3: the timing (five runs each, held key, then shared terminal).**

- [ ] The press of the offer to the struck line (≤ 10 s). Compare with the same de-label from the allergy list.

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] The offer button reads its whole sentence; Tab reaches it; Enter presses it.
- [ ] Focus goes into the opened De-label row; the pick list is reachable by keyboard (#1070 applies).
- [ ] "Coded as: …" is read when it appears or goes (it is a polite live region).
- [ ] No dialog at any point.

**WebKit and the real Tauri IPC.** The webview was walked headlessly with a stubbed `invoke`. Walk it in the real
window: `med_list_read` now returns `delabel_offers` on a line, and `allergy_challenge` takes `toleratedCoding`
(`{system, code, display}` or null). A name Tauri cannot map fails the call with an "invalid args" error.

**What could not be run here.** Every stopwatch figure, the VoiceOver pass, the real Tauri IPC and the real window's
WebKit need the window and a human. The rest was run as follows:
- **The rule:** `crates/cairn-node/src/allergy/delabel_offer_tests.rs`.
- **The door:** `crates/cairn-node/tests/allergy_overlay_floor.rs` and `db/tests/075_allergy_overlays_test.sql`
  (DB-gated).
- **The window's commands:** `cairn-gui-tauri`'s `med_list_delabel_tests.rs` (pure), `med_list_delabel_db_tests.rs`
  and `allergy_overlays_coded_tests.rs` (DB-gated; CI runs those too, #905).
- **The webview:** `delabel_webview_tests.rs`.

`TEMPLATE.md` carries a matching block (*The same-drug de-label offer*).

## 33. "From:", the why, and a set-aside version (batch charting slice 2a, ADR-0102)

The slice's gestures:
- **"From:".** Above the medication list: a choice of *Patient*, *Carer / family*, *GP letter*, *Pharmacy*, *Packets /
  Webster pack seen* or *Other*, and a free-text box beside it. Each line **typed after** it takes it: the choice
  becomes the line's source category and the text (or, when empty, the choice's own words) says where it came from. A
  line typed before "From:" keeps what it had. Each line also has its own *From:* choice and a *Why* box, closed until
  opened.
- **Set aside.** A list line of the same coded drug as another list line, or as a medication already charted on this
  chart, shows *Set aside*. Pressed, the line reads "set aside — not current", has no tick, and is signed as a version of
  that line, not as a medication. With two such lines the pick asks "Version of which line?". Pressed again, it is an
  ordinary line, unticked.
- **Sign** records every version beside a ticked line in that line's own transaction; one beside a line already charted
  signs by itself, even when nothing is ticked. The list says "Sign also records {n} set-aside version(s), as not
  current" while it will. A version whose line was not charted stays in the list and says why.
- **Next morning.** A charted line shows "{n} other version(s)" under it, closed; opened, each reads
  `{source}: {drug line} — set aside, not current`, then `— {why}`.

Paper counterpart: the line believed written out, the other figure beside it crossed through with where it came from
and why it was not believed. **Live only**: a `--mock` window has no list.

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Setting "From:" for the lines after it | the choice made | it is drawn kept | **≤ 3 s** |
| Setting a line aside | the press of *Set aside* | the line drawn "set aside — not current" | **≤ 2 s** |
| Sign over a 10-line list with 2 versions | the press of *Sign ticked lines* | the outcome drawn | **≤ 3 s** (slice 1's budget, M3 Max) |
| Reading a version the next morning | opening the chart | the version's line read | **2 presses** (open the chart, open "{n} other version(s)") |

The budgets are with the key held (`--key-hold-seconds 900`); repeat the Sign on a shared terminal and record both.
Steps: a version on paper *N* = 1 act (the second figure written beside, with its source) → forced *M* = 1 signature (a
line and its version are two events in one transaction) → target *K* = 1 press of *Set aside* + the list's one Sign;
"From:" is *K* = 1 choice for every line after it. **A figure outside its budget, or an `M > N`, is the finding: file an
issue, and never adjust the budget.**

**Setup.** As section 31, but build this checkout and re-run section 0's `provision-window-role`, because the build
moves `SCHEMA_GENERATION` to 79. Then:

```bash
V1=$(achart "Version Home" 1981-01-01)     # "No known drug allergies" recorded
V2=$(achart "Version Charted" 1982-02-02)  # "No known drug allergies" recorded; atorvastatin already charted and signed
for c in "$V1" "$V2"; do [ -n "$c" ] || echo "a registration failed — read the output above" >&2; done
```

Name a clinician in who's here (`dr-a`) before typing any line.

**Measurement 1: "From:".**

- [ ] On `$V1`, choose *GP letter* in "From:" and type `letter of 3 March`. *Already taking*, `atorv`, choose it,
      ` tab 40mg nocte`, Enter. Open the line's source: *GP letter*, `letter of 3 March`. Close the chart and open it
      again: "From:" is still set.
- [ ] Choose *Patient* in "From:", leaving the text empty. Type a second line: its source reads *Patient*. The first
      line is unchanged.
- [ ] Clear "From:" (the first choice), then edit one word of the first line: its source is not changed by it.
- [ ] Type a line, then choose *Pharmacy* in "From:": the line already typed keeps its source; the next line takes
      *Pharmacy*.
- [ ] Open a line's *Why*, type `packet says 20 mg`, leave it. The line is saved, and if it was ticked by hand the tick
      is gone. A line you had unticked stays unticked.
- [ ] With *GP letter* in "From:", type a new line and keep typing through two pauses of about a second (two saves
      before the list is read again). Open its source: still *GP letter*. Sign it and check
      `SELECT s.info_source, c.source_detail FROM medication_statement s JOIN medication_charting c
      USING (medication_id)` shows `external-record`, `GP letter`.
- [ ] A line's own *From:* set back to "not set": its source and detail are cleared. A line with no source of its own
      (no "From:" set when it was typed, and none chosen) signs with its press's default: *Start* `clinician-observed`,
      *Already taking* `patient-reported`. **A set-aside version with no source of its own does NOT**: it signs
      `unknown`, whichever button it was pressed with, and its twin reads "unknown reported …". Check `info_source` in
      `medication_statement` and `medication_set_aside`.
- [ ] Sign every line of the list: "From:" is cleared with the last line (it lives only while you have a line on the
      chart), so the next admission's lines are not stamped with today's source. While any line of yours remains,
      "From:" stays.

**Measurement 2: set a version aside.**

- [ ] On `$V1`, type a second atorvastatin line, `atorv`, ` tab 20mg nocte`, and a third, ` tab 30mg nocte`. *Set aside*
      appears on all three. Pressing it on the 20 mg line asks "Version of which line?", naming the 40 mg and the 30 mg
      lines; choose the 40 mg line. The 20 mg line reads "set aside — not current", with no tick and no reason box.
      Remove the 30 mg line.
- [ ] Press *Set aside* on the set-aside line again: it is an ordinary line, **unticked** (even if the default tick
      would give it).
- [ ] An uncoded line (typed, no pick) and a combination show no *Set aside*.
- [ ] Set the 20 mg line aside again, tick the 40 mg line. The list reads "Sign also records 1 set-aside version(s), as
      not current". *Sign ticked lines*: one passphrase on a shared terminal, then `Charted 1 of 1; 1 version(s) set
      aside`. Both lines left the list.
      `psql "$CONN" -c "SELECT term, dose_amount, info_source, source_detail, why FROM medication_set_aside"` shows the
      20 mg line; `SELECT term, dose_amount FROM medication_statement WHERE patient_id = '$V1'` shows only the 40 mg line.
- [ ] On `$V2`, with atorvastatin already charted, type an atorvastatin line, *Set aside*: with the charted line the
      only candidate, no pick is asked; the line reads "set aside — not current". Tick nothing. The list reads "Sign
      also records 1 set-aside version(s)". *Sign ticked lines*: the version is signed alone.
- [ ] Set a line aside, reopen it and change its dose, wait two seconds (it saves, unfinished) and quit the window
      while the line is still open. Reopen the chart: the version reads "unfinished", the "Sign also records" count
      does not include it, and a Sign keeps it, saying "version kept: it is not finished".
- [ ] A version whose companion is not ticked: set a line aside beside a second list line, untick the second, Sign.
      The version stays in the list and says "its line was not charted".
- [ ] A version kept while its companion IS charted: set a line aside, then edit its companion to another drug and tick
      it. Sign charts the companion; the version stays in the list as an ordinary unticked line and says "no longer set
      aside: its line was charted; set it aside again", never "version kept".
- [ ] Remove the companion line from the list: its version is an ordinary line, unticked.
- [ ] A companion stopped in a second window after the version was marked: Sign refuses it ("its line is no longer
      current") and the version stays in the list.

**Measurement 3: read it next morning.**

- [ ] Close and reopen `$V1`: the 40 mg line shows "1 other version(s)", closed. Open it: `{source}: atorvastatin 20 mg
      … (…) — set aside, not current` and the why when given. The current-medication count and the allergy check do not
      see it.
- [ ] Stop the 40 mg line: the version is still shown under it.

**Measurement 4: the timings (five runs each, held key, then shared terminal).**

- [ ] "From:" chosen to drawn (≤ 3 s); *Set aside* to the line drawn set aside (≤ 2 s).
- [ ] A 10-line list with 2 versions: *Sign ticked lines* to the outcome (≤ 3 s).
- [ ] The write halves: `psql "$CONN" -c "SELECT * FROM ui_gesture_timing WHERE gesture_kind = 'medication-chart'"`.

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] "From:", each line's *From:*, its detail and *Why* are read with their line ("From, for {line}", "Why, for
      {line}"); *Set aside* is read "Set aside: {line}" with its pressed state.
- [ ] The pick "Version of which line?" is reachable by Tab; each choice names its line.
- [ ] "set aside — not current" is read with its line; "Sign also records …" is read near Sign.
- [ ] "{n} other version(s)" opens with Enter or Space and each version is read.
- [ ] No dialog at any point.

**WebKit and the real Tauri IPC.** The webview was walked headlessly with a stubbed `invoke`. Walk the list in the real
window: `med_list_from_save` (`patientId`, `charts`, `preset`, `detail`, `writer`), and `med_list_save`'s `line` now carrying
`info_source`, `source_detail`, `why` and `set_aside_of` on every save. A name Tauri cannot map fails the call with an
"invalid args" error.

**What could not be run here.** Every stopwatch figure, the VoiceOver pass, the real Tauri IPC and the real window's
WebKit need the window and a human. The rest was run as follows:
- **The floor and the projection:** `medication_set_aside_floor.rs`, `medication_set_aside_peer.rs`, `medication_source_note_floor.rs` (DB-gated).
- **The draft store and the signing:** `medication_draft_list_versions_store.rs`, `medication_set_aside_sign.rs`
  (DB-gated); `medication/draft_versions_tests.rs` (pure).
- **The window's commands:** `cairn-gui-tauri`'s `med_list_versions_tests.rs` (pure) and `med_list_versions_db_tests.rs`,
  `med_list_versions_kept_db_tests.rs`, `med_list_source_db_tests.rs` (DB-gated; CI runs those too, #905).
- **The webview:** `med_list_versions_webview_tests.rs`, `med_list_source_webview_tests.rs`.

`TEMPLATE.md` carries a matching block (*"From:", the why, and a set-aside version*).

## 34. Settling a set-aside version: the restore and "checked: not current" (batch charting slice 2b, ADR-0103)

The slice's gestures:
- **Under a charted line**, each set-aside version of the opened chart shows two buttons, *Use this version instead*
  and *Checked: not current*. The summary reads "{n} other version(s)", and ", {u} to check" while any version beside
  a current line was never checked or restored.
- **Use this version instead** signs nothing. It adds a line to your list, pre-filled from the version (its drug, and
  its directions), marked "restores the {source} version", and opens it in the line editor. Edit what has changed
  since, give the line its own *From:* and *Why* (what the call found), and *Sign ticked lines* charts it. The same
  transaction stops the line it replaces, with the reason "replaced by the {source} version".
- **Checked: not current** opens a row under the version: *From:*, the document or person, *Why*, *Sign* and
  *Cancel*. The row signs nothing until its own *Sign*.
- **Next look.** A checked version reads "checked by {who}, {when}: not current — from {source}" (and "— {why}") and
  keeps both buttons. A restored version reads "restored by {who}, {when}" and has none. The new line reads
  "replaced: {old drug line} — {who}, {when}" under it.

Paper counterpart: next morning the reviewer rings the GP, rewrites the line ("confirmed with GP: 50 mg bd") or initials
the crossed-out figure as checked. **Live only**: a `--mock` window has no list.

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Restore: the press to the line in the editor | the press of *Use this version instead* | the pre-filled line open in the editor | **≤ 2 s** |
| Restore: its Sign | the press of *Sign ticked lines* | the outcome drawn | **≤ 3 s** (slice 1's Sign budget, not this plan's §1.2; M3 Max) |
| Check: its Sign | the press of the check row's *Sign* | the version drawn "checked by …" | **≤ 3 s** (slice 1's Sign budget) |
| Reading what was settled | the chart open | the settle line read | **1 press** (open "{n} other version(s)") |

The budgets are with the key held (`--key-hold-seconds 900`); repeat each Sign on a shared terminal and record both.
Steps: a restore on paper *N* = 2 acts (rewrite the line, note the call) → forced *M* = 1 signed act (the stop and the
new line under one key release, in one transaction) → target *K* = 1 press + the line's *From:* + *Why* + Sign (+ the
edits when the dose changed). A check: *N* = 1 (initial the figure) → *M* = 1 → *K* = 1 press + *Why* + Sign. The
restore's Sign is timed as **`medication-chart`** (section 5); **the check's write half is not timed** (it has no
`ui_gesture_timing` kind), so its stopwatch figure is the only one. **A figure outside its budget, or an `M > N`, is
the finding: file an issue, and never adjust the budget.**

**Setup.** As section 33, but build this checkout and re-run section 0's `provision-window-role`, because the build
moves `SCHEMA_GENERATION` to 80. Then:

```bash
S1=$(achart "Settle Restore" 1983-03-03)  # "No known drug allergies" recorded
S2=$(achart "Settle Check" 1984-04-04)    # "No known drug allergies" recorded
for c in "$S1" "$S2"; do [ -n "$c" ] || echo "a registration failed — read the output above" >&2; done
```

Name a clinician in who's here (`dr-a`). On each chart, as section 33's Measurement 2, chart atorvastatin
` tab 40mg nocte` (*Already taking*) with a second line ` tab 20mg nocte` set aside beside it (*From:* *Packets /
Webster pack seen*), and Sign. Close the chart.

**Measurement 1: restore.**

- [ ] Open `$S1`: the 40 mg line shows "1 other version(s), 1 to check", closed. Open it: the 20 mg version with
      *Use this version instead* and *Checked: not current*.
- [ ] Choose *Patient* in "From:" above the list. Start the stopwatch, press *Use this version instead*: stop when
      the line editor is open on a new line pre-filled with the version's drug and `tab 20mg nocte` (≤ 2 s). The line
      is marked "restores the Packets / Webster pack seen version", reads *Already taking* (the companion's press),
      and has no source of its own: "From:" never stamps a restore line. Nothing was signed:
      `psql "$CONN" -c "SELECT count(*) FROM medication_restore WHERE patient_id = '$S1'"` is 0.
- [ ] Change the dose to 25 mg, set the line's own *From:* to *GP letter*, `surgery, by phone`, and *Why* `dispensed
      25 mg since March`, and finish the line.
- [ ] The restore line is ticked by default (it is not a duplicate of the 40 mg line it replaces). *Sign ticked
      lines* (≤ 3 s): `Charted 1 of 1`. The 40 mg line is stopped; the 25 mg line is current and reads
      "replaced: atorvastatin 40 mg … — {your name}, {when}" under it; the version reads "restored by {your name},
      {when}", with no buttons, and no longer counts "to check".
- [ ] `psql "$CONN" -c "SELECT reason FROM medication_cessation WHERE patient_id = '$S1'"` shows
      `replaced by the Packets / Webster pack seen version`;
      `SELECT version_id FROM medication_restore WHERE patient_id = '$S1'` shows the version;
      `SELECT count(*) FROM medication_restore_pending` is 0.
- [ ] A restore line with no *From:* of its own signs `unknown`: repeat on a fresh version, clear the line's source,
      Sign, and check `info_source` in `medication_statement`.
- [ ] On a fresh chart set up as above with TWO versions beside the line, restore both: both restore lines read as
      duplicates of each other and neither is ticked. Tick both by hand and Sign: the first charts; the second is not
      charted, saying "another restore of the same line is signed first; signed after it, this one replaces it",
      and stays in the list.
- [ ] A version set aside beside the restored 25 mg line, then restored: its line is **not** ticked by default
      (it replaces a restore). Tick it by hand and Sign: the 25 mg line is stopped, one atorvastatin line is current.
- [ ] On a fresh chart, stop the 40 mg line for another reason: its version keeps its buttons and "to check" no
      longer counts it. Restore it: the line reads "restores the … version — its line has since been stopped" and
      is **not** ticked by default. Tick it by hand and Sign: it stops nothing and charts its line.
- [ ] Restore a version, then stop the 40 mg line from the chart before signing: on the re-read the restore line
      gains "— its line has since been stopped" and loses its tick.
- [ ] Restore a version and tick it **by hand**; then, from another terminal, stop the 40 mg line. Sign: nothing
      is charted and the restore line comes back unticked with "— its line has since been stopped" (the tick was
      given against the line that stood). Tick it again and Sign: it stops nothing and charts its line.
- [ ] A linked chart's version (open a chart linked to `$S1`): no buttons.
- [ ] With the list open on another terminal ("These lines are open on another terminal: …"), *Use this version
      instead* is down and nothing can be added.

**Measurement 2: checked, not current.**

- [ ] Open `$S2`, open "1 other version(s), 1 to check", press *Checked: not current*: the row opens with focus on
      *From:*. Choose *Pharmacy*, type `dispensing history`, *Why* `dispensed 40 mg only`.
- [ ] Start the stopwatch, press the row's *Sign* (one passphrase on a shared terminal): stop when the version reads
      "checked by {your name}, {when}: not current — from dispensing history — dispensed 40 mg only" (≤ 3 s). Its
      buttons stay; the summary no longer says "to check". The 40 mg line is unchanged.
- [ ] The check's row, `psql "$CONN" -c`
      `"SELECT info_source, source_detail, why FROM medication_set_aside_checked WHERE patient_id = '$S2'"`, shows
      `external-record`, `dispensing history`, `dispensed 40 mg only`.
- [ ] Check it again with no *From:* choice and the detail `ward pharmacist`: a second "checked by" line, oldest first;
      the row's `info_source` is `unknown`, the detail kept.
- [ ] *Cancel* closes the row with nothing signed and focus back on *Checked: not current*. A redraw of the pane
      while the row is open (a list line saving, or the chart read again) keeps what was typed.
- [ ] A checked version can still be restored (Measurement 1's press): it then reads both lines.

**Measurement 3: the timings (five runs each, held key, then shared terminal).**

- [ ] The restore press to the editor open (≤ 2 s); the restore's Sign (≤ 3 s); the check row's Sign (≤ 3 s).
- [ ] The restore's write half:
      `psql "$CONN" -c "SELECT * FROM ui_gesture_timing WHERE gesture_kind = 'medication-chart'"`.

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] Each button is read with its version ("Use this version instead: {version line}", "Checked: not current:
      {version line}") and reachable by Tab.
- [ ] The check row is read as a group named for its version; *From:* and the detail are read "…, for the check of
      {version line}"; *Why* is read with its label. Record whether Escape closes the row (it is not built to).
- [ ] "restores the … version" is read with its list line; each settle line and "replaced: …" is read.
- [ ] A refusal is read beside the version it is about.
- [ ] No dialog at any point.

**WebKit and the real Tauri IPC.** The webview was walked headlessly in Chromium with a stubbed `invoke`. Walk it in
the real window: `med_list_restore_open` (`patientId`, `charts`, `versionId`) and `med_version_check` (`patientId`,
`charts`, `versionId`, `preset`, `detail`, `why`, `credential`). A name Tauri cannot map fails the call with an
"invalid args" error.

**What could not be run here.** Every stopwatch figure, the VoiceOver pass, the real Tauri IPC and the real window's
WebKit need the window and a human. The rest was run as follows:
- **The wire:** `cairn-event`'s `medication/charting_tests.rs` and `medication/version_checked.rs` (pure).
- **The floor and the projections:** `medication_restore_floor.rs`, `medication_restore_replaces.rs`,
  `medication_version_checked_floor.rs` (DB-gated); `db/tests/078_medication_version_checked_test.sql`.
- **The draft store and the signing:** `medication_draft_list_restore_store.rs`, `medication_version_settle.rs`
  (DB-gated).
- **The window's commands:** `cairn-gui-tauri`'s `med_list_restore_tests.rs` (pure) and `med_list_restore_db_tests.rs`,
  `med_list_restore_chain_db_tests.rs`, `med_version_check_db_tests.rs` (DB-gated; CI runs those too, #905).
- **The webview:** `med_versions_settle_webview_tests.rs`.

`TEMPLATE.md` carries a matching block (*Settling a set-aside version*).

## 35. The warning threshold (batch charting slice 3, ADR-0104)

The slice's one administrator gesture and what it changes for the clinician:
- **At the node's console**, `cnode medication-set-warning-threshold --level adverse-effect` makes a previous adverse
  effect a warning when a line is charted; `--default` returns to allergy hits only. The verb prints the level now in
  force. No level switches allergy warnings off.
- **In the window**, on the line being charted and on each list line (never on a line already charted): a warned
  adverse effect keeps its words "Previous adverse effect: …", drawn as loud as an allergy mark, under a **Warning**
  tag (never "Allergy"); a *Start* line needs a typed reason; the line is never ticked by default.

Paper counterpart: the drug committee's memo ("acknowledge recorded adverse reactions in writing") and, at the bedside,
the prescriber reading the reaction box and writing a justification. **Live only**: a `--mock` window has no list.

**Budgets (the slice plan's §1.2).** No new clinician gesture: a *Start* line's Sign stays within section 30's budget
(the added read is one function call per check). Steps: paper *N* = read the box + write the justification → forced
*M* = the same → target *K* = *M*. The administrator: paper = one memo → one console command. **A figure outside
its budget, or an `M > N`, is the finding: file an issue, and never adjust the budget.**

**Setup.** As section 30, but build this checkout and re-run section 0's `provision-window-role`, because the build
moves `SCHEMA_GENERATION` to 81. Then:

```bash
T1=$(achart "Threshold Lowered" 1985-05-05)
T2=$(achart "Threshold Taking" 1986-06-06)
for c in "$T1" "$T2"; do [ -n "$c" ] || echo "a registration failed — read the output above" >&2; done
```

On each, record an **adverse effect** (not an allergy) to codeine, reaction rash.

**Measurement 1: the default.**

- [ ] `cnode medication-set-warning-threshold --default` prints "only allergy hits count as warnings when charting (the
      default)".
- [ ] *Start medication* `codeine 30mg tab qid`: the line shows "Previous adverse effect: codeine → rash" muted, no tag,
      no reason field required; it is ticked by default once finished (if complete and coded).

**Measurement 2: lowered.**

- [ ] `cnode medication-set-warning-threshold --level adverse-effect` prints "allergy hits and previous adverse
      effects now count as warnings when charting". A bare `cnode medication-set-warning-threshold` and
      `--level nothing` are refused (usage errors).
- [ ] Re-open `$T1`'s list: the codeine line's note is now loud, its tag reads **Warning** (never "Allergy"), its tick
      is gone, and the Reason field is required, labelled "Reason for charting despite the warning". With no reason
      the tick box stays disabled (the list Sign's per-line refusal "Charting despite a warning needs a reason",
      pinned by `med_list_signed_db_tests.rs`). Type `tolerated in hospital`, tick the line, Sign (≤ 3 s,
      section 30's budget): charted.
- [ ] `psql "$CONN" -c "SELECT cairn_clear_payload(e)->'warning_override' FROM event_log e WHERE patient_id = '$T1'
      AND event_type = 'clinical.medication.asserted'"` names the adverse-effect record as `{"source": "allergy", "ref": …}`.
- [ ] The charted codeine line on the medication list still shows the note **muted**, with no tag (ADR-0104 decision 6).
- [ ] On `$T2` (no codeine charted, so no duplicate can withhold the tick), *Already taking* `codeine 30mg tab
      qid`: loud, **Warning**, not ticked by default, no reason asked.
- [ ] `cnode medication-set-warning-threshold --default`. On `$T2`, untick the codeine line and tick it again (a hand
      tick at the default), then `--level adverse-effect` at the console, then Sign: the line is not charted and
      comes back unticked (the tick never saw the warning).
- [ ] VoiceOver reads the **Warning** tag and the note; keyboard-only, the Reason field is reachable.

**Measurement 3: a restore.**

- [ ] Record that a restore comes back at `allergy-hit` (the policy is outside the backups, like section 17's expiry):
      the documented limit (#1102). A restored database has no policy row, which `db/tests/081`'s no-row default pins
      as `allergy-hit`. After any real restore, on the restored database (`$RESTORED`, its connection string),
      `psql "$RESTORED" -c "SELECT cairn_medication_warning_threshold()"` reads `allergy-hit`; set it again.

Reset with `cnode medication-set-warning-threshold --default`.

**What a test already pins** (the stopwatch, the visual check, VoiceOver and WebKit need the window and a human):
- **The policy row:** `db/tests/081_medication_warning_policy_test.sql`; `cli_medication_warning_threshold.rs`.
- **The rule:** `cairn-node`'s `allergy/check_threshold_tests.rs` and `medication/draft_tick_tests.rs` (pure).
- **The window:** `cairn-gui-tauri`'s `med_chart_threshold_tests.rs`, `med_list_tests.rs` (pure) and
  `med_list_signed_db_tests.rs` (DB-gated; CI runs those too, #905).

`TEMPLATE.md` carries a matching block (*The warning threshold*).

## 36. A stat dose, ordered then given (charting slice 2, ADR-0105)

The slice's gestures:
- **The order.** *Start medication* `ceftriaxone 1g iv stat`, Sign: a stat ORDER. Under its drug line the list reads
  "stat · ordered {o} {orderer} · not yet given", and the line stays current.
- **Given** sits beside that line. It opens a row under it: "Time given" (pre-filled with now), *Sign* and *Cancel*.
  The row signs nothing until its own *Sign*. Signed, the outcome reads "Given.", the row's status reads **given**
  (struck as a ceased line is), and the stat line reads "stat · ordered {o} {orderer} · given {g} {giver}".
- **Entered in error** sits beside each standing give. Its row reads "Why (optional)", *Sign* and *Cancel*. Signed,
  the give gains its own line "given {g} {giver} — entered in error by {who}, {when}" (and "— {why}"), the line is
  current again, and the outcome reads "Entered in error: the stat dose is waiting to be given again."

Paper counterpart: the registrar writes "ceftriaxone 1 g IV stat" in the stat box and signs it; the nurse initials it
and writes the time given; a dose initialled in error is struck through, initialled and annotated. **Live only**: a
`--mock` window has no list.

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Give at now | the press of *Given* | the row drawn **given** with "· given {g} {giver}" | **≤ 3 s** |
| Give at an earlier time | the press of *Given* | the row drawn **given** | — (record; the one extra step is the edit) |
| Entered in error | the press of *Entered in error* | the line drawn current, "not yet given" | **≤ 3 s** (slice 1's Sign budget) |
| Reading whether it was given | the chart open | the stat line read | **no click** |

The budgets are with the key held (`--key-hold-seconds 900`); repeat each on a shared terminal (the clock starting at
the press, the credential typed) and record both. Steps: the order on paper *N* = 1 (write and sign) → forced *M* = 1
signed act → target *K* = 1 line + Sign. A give: *N* = 1 (initial and time) → *M* = 1 signed act (the stop and the
given under one key release, in one transaction) → *K* = 1 press + Sign (+ an edit of the time). A strike: *N* = 1
(strike, initial, note) → *M* = 1 → *K* = 1 press + the optional why + Sign. **Neither act has a `ui_gesture_timing`
kind**, so the stopwatch figure is the only one. **A figure outside its budget, or an `M > N`, is the finding: file an
issue, and never adjust the budget.**

**Setup.** As section 30 (drugref present), but build this checkout and re-run section 0's `provision-window-role`,
because the build moves `SCHEMA_GENERATION` to 82. Then:

```bash
G1=$(achart "Stat Given" 1987-07-07)     # "No known drug allergies" recorded
G2=$(achart "Stat Refused" 1988-08-08)   # "No known drug allergies" recorded
G3=$(achart "Stat Before" 1989-09-09)    # "No known drug allergies" recorded
for c in "$G1" "$G2" "$G3"; do [ -n "$c" ] || echo "a registration failed — read the output above" >&2; done
```

Name a clinician in who's here (`dr-a`) for the orders, and a second (`rn-b`) for the gives.

**Measurement 1: the order and its give.**

- [ ] On `$G1`, as `dr-a`, *Start medication* `ceftriaxone 1g iv stat` (pick ceftriaxone), Sign. The line is current
      and reads "stat · ordered {o} Dr A … · not yet given" under its drug line, with *Given* beside it.
      `psql "$CONN" -c "SELECT stat FROM medication_charting WHERE patient_id = '$G1'"` reads `t`.
- [ ] Not stat orders (chart each, read it, then stop it): `1g iv stat then daily`, `1g iv prn stat`, and *Already
      taking* `1g iv stat`. None shows a stat line or *Given*; `stat` reads `f` for each.
- [ ] Switch who's here to `rn-b`. Press *Given*: the row opens with "Time given" holding now. Read the chart again
      while the row is open: the row is redrawn as it was. *Cancel* closes it with nothing signed; record where focus
      lands.
- [ ] Start the stopwatch, press *Given*, then the row's *Sign* (one passphrase on a shared terminal): stop when the
      row reads **given** and the stat line reads "stat · ordered {o} Dr A … · given {g} RN B …" (≤ 3 s). The
      outcome reads "Given."; *Given* is gone, *Entered in error* is beside the give.
- [ ] The two events, one transaction, read with `psql "$CONN" -c`:
      `"SELECT reason FROM medication_cessation WHERE patient_id = '$G1' AND reason = 'stat dose given'"` reads one
      row; `"SELECT completes IS NOT NULL, given_at FROM medication_given WHERE patient_id = '$G1'"` reads `t` and
      the time given; the ceftriaxone line is no longer in `patient_medication_current`.

**Measurement 2: the time given.**

- [ ] On `$G2`, chart `ceftriaxone 1g iv stat` as `dr-a`. As `rn-b`, press *Given*. Type a time later than now (past
      the field's maximum): *Sign* is refused beside the line, "The time given cannot be later than now", and nothing
      is signed.
- [ ] Still on `$G2`'s open row, a partly typed time (the date only, no hour): *Sign* is refused beside the line ("the
      time given is only partly typed — finish it, or clear it if the dose was given now"). Read the chart again while
      the partial is in the field, then press *Sign*: still refused, "The time given was lost while it was being typed
      — type it again, or press Cancel and Given for now". Clear the field key by key and Sign: given at now.
- [ ] Record what a VoiceOver user hears for each refusal (it is not a live region, #1112).
- [ ] On `$G3`, chart `ceftriaxone 1g iv stat` as `dr-a`. As `rn-b`, press *Given* and set "Time given" to ten
      minutes before the order was charted. Sign: the stat line reads "stat · given {g} RN B …, before it was charted
      {o} Dr A …", in that order. Nothing was refused and nothing was reordered. ("Before" is earlier than the minute
      the order was charted: an untouched Given in the order's own minute reads after it.)

**Measurement 3: entered in error, and a stale press.**

- [ ] On `$G1`, as `dr-a`, press *Entered in error* beside the give, type `wrong patient`, Sign (≤ 3 s): the give
      gains its own line "given {g} RN B … — entered in error by Dr A …, {when} — wrong patient", the line is current
      and reads "· not yet given" again, and the outcome reads "Entered in error: the stat dose is waiting to be given
      again." *Given* is back.
- [ ] With `psql "$CONN" -c`:
      `"SELECT count(*) FROM medication_cessation WHERE patient_id = '$G1' AND reason = 'stat dose given'"` is 0;
      `"SELECT voids IS NOT NULL, text FROM medication_given_retraction WHERE patient_id = '$G1'"` reads `t`,
      `wrong patient`.
- [ ] Nothing to walk, but know it: a strike beside a second standing give or a real stop of the same line says
      only "Entered in error." and the line stays stopped. This window offers neither state (it refuses a second
      Given), so it arises only from two nodes or a raw client; `med_stat_db_tests.rs` pins both.
- [ ] A stale press: draw a waiting stat line on two terminals; give it on the first; press *Given* and Sign on the
      second. Refused beside the line, "That stat dose is no longer waiting to be given; read the chart again", with
      no event written (`SELECT count(*) FROM medication_given` is unchanged). Likewise strike a give on the first and
      *Entered in error* the same give on the second: "That given dose is no longer on this chart, or is already
      struck; read it again".
- [ ] A linked chart's stat line (open a chart linked to `$G1`): no *Given*, no *Entered in error*.

**Measurement 4: the timings (five runs each, held key, then shared terminal).**

- [ ] The give at now (≤ 3 s); the give at an earlier time (record); the strike (≤ 3 s).

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only), on BOTH rows:

- [ ] *Given* and each *Entered in error* are reachable by Tab and read with their drug line. Record whether two
      *Entered in error* buttons on one line can be told apart by ear (their visible text is alike; each spoken
      label names its drug, time given and giver, so two gives in the same minute by the same giver collide).
- [ ] The Given row and the strike row are each read as a group named for their line; "Time given" and "Why
      (optional)" are read with their labels; the time field is operable from the keyboard alone.
- [ ] The stat line, each struck line and the **given** status are read.
- [ ] After a Sign and the redraw, record where focus lands (it is lost today, #1112). Record whether Escape closes
      a row (it is not built to).
- [ ] No dialog at any point.

**WebKit and the real Tauri IPC.** The webview was walked headlessly in Chromium and WebKit with a stubbed `invoke`.
Walk it in the real window: `med_stat_give` (`patientId`, `charts`, `medicationId`, `givenAt`, `credential`) and
`med_stat_strike` (`patientId`, `charts`, `givenEvent`, `why`, `credential`). A name Tauri cannot map fails the call
with an "invalid args" error.

**What could not be run here.** Every stopwatch figure, the VoiceOver pass, the real Tauri IPC and the real window's
WebKit need the window and a human. The rest was run as follows:
- **The wire:** `cairn-event`'s `medication/given.rs` and `medication/charting_tests.rs` (pure).
- **The floor and the projections:** `medication_given_floor.rs`, `medication_given_retraction_floor.rs`,
  `medication_given_retraction_race.rs` (DB-gated); `db/tests/082_medication_given_test.sql`.
- **The node's acts and the read:** `medication_stat_give.rs` (DB-gated).
- **The window's commands:** `cairn-gui-tauri`'s `med_stat_tests.rs`, `chart_stat_tests.rs` (pure) and
  `med_stat_db_tests.rs` (DB-gated; CI runs those too, #905).
- **The webview:** `med_stat_webview_tests.rs`; the tab crate's `stat_view_tests.rs`.

`TEMPLATE.md` carries a matching block (*A stat dose, ordered then given*).

## 37. Drug names in the pick (charting slice 3, ADR-0106)

The slice's gestures:
- **Either pick, by the clinician's word.** Typing *adren*, *ligno*, *frus*, *amoxy* or *acetam* in the allergy pick
  (Substance) or the medication line lists the drug, each row reading "{the name that matched} → {drugref's name}":
  "Adrenaline → epinephrine", "Lignocaine → lidocaine" (a MeSH name keeps its own case; a UNII name reads lower
  case, "acetaminophen → paracetamol"). A name two drugs share lists both ("Cefalexin → cephalexin" and "cefalexin
  → cephalexin anhydrous").
- **Choosing it** fills the allergy field with the matched name ("Lignocaine"), and "Coded as: lidocaine (drug)"
  shows under it. On the medication line, Sign signs the word completed ("adren" signs "Adrenaline").
- **The lists** read generic first, the word after it: "epinephrine (Adrenaline)" on the medication list's name, and
  "Allergy: lidocaine (Lignocaine) …" on the allergy line and in the strip. A group-coded allergy keeps its words.

Paper counterpart: the nurse writes "adrenaline 1 mg IM" and the doctor "lignocaine — rash", each in their own
word. **Live only.**

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Chart a drug by a local name | the first key of `adrenaline 1mg im` | the line signed | **≤ 10 s** (slice 1a's) |
| Code an allergy by a local name | the first key of *ligno* | "Coded as: lidocaine (drug)" shown | no slower than by the display name |
| Read what was charted | the chart open | "epinephrine (adrenaline)" read | **no click** |

Steps: paper *N* = 1 (write the word) → forced *M* = 1 (the existing Sign) → target *K* = 1 pick. Record the figure
by the display name beside it ("epinephrine"): a local name slower than that is the finding. **A figure outside its
budget, or an `M > N`, is the finding: file an issue, and never adjust the budget.**

**Setup.** As section 30, but copy drugref from `drugref_synonyms`, which carries the names (drugref db/070 +
db/071; `drugref_allergy` does not), in place of `drugref_allergy`. Its `allergy_check` has db/076's shape. Drop
any drugref copied before (`DROP SCHEMA drugref CASCADE` on `$CONN`) first:

```bash
"$PGBIN/pg_dump" -h 127.0.0.1 -p 5532 -d drugref_synonyms -n drugref --no-owner --no-privileges \
  | "$PGBIN/psql" "$CONN" -v ON_ERROR_STOP=1 -q
psql "$CONN" -Atc "SELECT cairn_drug_names_available()"                                       # t
psql "$WINDOW_CONN" -Atc "SELECT display || ' ' || matched FROM cairn_drug_search('adren', 12)" # incl. epinephrine Adrenaline
N1=$(achart "Names Charted" 1990-10-10)
[ -n "$N1" ] || echo "the registration failed — read the output above" >&2
```

**Measurement 1: the medication pick.**

- [ ] On `$N1`, record "No known drug allergies". *Start medication*, type `adrenaline`: the pick lists
      "Adrenaline → epinephrine" (record where it ranks, #1122). Take it, add ` 1mg im`, Sign (stopwatch, ≤ 10 s).
      (Take the pick once the drug's word is whole: editing a part after the pick drops its coding.) The list's
      name reads "epinephrine (adrenaline)", the clinician's own case kept. `psql "$CONN" -Atc "SELECT
      term FROM medication_statement WHERE patient_id = '$N1'"` reads `adrenaline`.
- [ ] The same line typed `adren 1mg im` and left unfinished at the pick: Sign signs `Adrenaline`, never `adren`.
- [ ] *Already taking* `cefalexin 500mg qid`: the pick lists both cephalexin rows. Take one. Its name reads
      "cephalexin (cefalexin)" or "cephalexin anhydrous (cefalexin)", as taken.
- [ ] Add the same `adren` line to a batch list, close the window and open it again, then Sign the list: the term is
      still `Adrenaline` (the pick's name is saved with the line).

**Measurement 2: the allergy pick.**

- [ ] On a fresh chart, record an allergy, typing *ligno*: "Lignocaine → lidocaine". Take it: the field reads
      "Lignocaine", "Coded as: lidocaine (drug)". Sign. The strip and the line read "lidocaine (Lignocaine)".
- [ ] An allergy coded to the group "Penicillins (allergy group)" (choosing it writes that name into the field)
      reads its own words with no drug bracket; only a group's review-status words may follow them.
- [ ] Chart *Start medication* `lidocaine 1% 5ml sc`: the line is tagged **Allergy** (the coded check). Chart it
      again WITHOUT taking a pick (uncoded): still tagged **Allergy**, by the allergen's drug name (ADR-0106
      decision 10).
- [ ] De-label a drug allergy, typing *amoxy* as the tolerated drug: "Amoxycillin → amoxicillin". Take it: the field
      reads "Amoxycillin", and the de-label signs with the amoxicillin coding.
- [ ] Record what VoiceOver reads for an arrow row ("Adrenaline → epinephrine"), and whether it says the arrow.

**Without the names.** Restore `drugref_allergy` in place of `drugref_synonyms`: `cairn_drug_names_available()` reads
`f`, *adren* no longer finds epinephrine (only display-name matches such as adrenalone), *amox* still finds
amoxicillin, and every earlier section's pick behaves as before.

**Where it is pinned.**
- **The doors:** `crates/cairn-node/tests/drug_names_door.rs` and `db/tests/076_drug_read_door_test.sql` §5.
- **The term:** `cairn-node`'s `medication::line` tests (`term_to_sign_completes_to_the_matched_name`) and
  `cairn-gui-tauri`'s `med_chart_tests.rs` (`a_picked_alias_signs_the_matched_name`).
- **The lists:** `cairn-medication-view`'s `shown_name` tests, the tab crate's `row_view_tests.rs`, and
  `cairn-node`'s `allergy/names_tests.rs`.
- **The webview:** `drug_pick_webview_tests.rs` and `med_chart_webview_tests.rs`
  (`a_drug_found_by_another_name_reads_name_arrow_drug`).

`TEMPLATE.md` carries a matching block (*Drug names in the pick*).

## 38. The terminal service and the keyless window (#909 slice A, ADR-0109)

What changed: no window holds the node's signing key, and the window takes no `--key`. The two acts the node itself
signs from the window, registering a patient and the timed commit of an abandoned note draft, run in
`cairn-node terminal-service` on the database's machine. The window writes a registration request and waits for the
service's answer; the service commits overdue drafts every minute whether or not any window is open.

Paper counterpart: the clerk searches the card index, finds no card, writes a new card and files it; an entry left
unsigned on the progress sheet is in the folder without anyone acting. **Live only**: a `--mock` window neither
registers through the service nor holds drafts.

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Register, service running: the added round trip | the request's `submitted_at` | its `settled_at`, plus one 200 ms window poll | **≤ 0.5 s median** |
| Register, service stopped | the press of *Register* | the not-running sentence | — (record; about 10 s, a stated cost) |
| A draft past due goes in, no window open | the draft's `due` | its note's row in `clinical_note` | **≤ 60 s** |

Steps: registration paper *N* = 3 (search, decide no match, write the card) → forced *M* = 3 → target *K* = 3; the
request and the service's re-run are machine steps. **A figure outside its budget, or an `M > N`, is the finding:
file an issue, and never adjust the budget.**

**Setup.** As section 0, then, **from the repository root** (not `cairn-gui/`, where section 3 leaves you), build this
checkout's `cairn-node` (the service refuses a database stamped by another build) and provision the service's own
login with the owner's connection. Its password goes into a connection string and into the plist's XML below, so no
spaces, quotes, `&` or `<`:

```bash
cd "$(git rev-parse --show-toplevel)"
cargo build --release -p cairn-node
export CAIRN_NODE_BIN="${CARGO_TARGET_DIR:-$PWD/target}/release/cairn-node"
export CAIRN_TERMINAL_SERVICE_DB_PASSWORD='…'     # no spaces, quotes, & or <
"$CAIRN_NODE_BIN" --conn "$CONN" provision-terminal-service-role --role cairn_terminal_service_login
export SERVICE_CONN="host=127.0.0.1 port=$MPORT user=cairn_terminal_service_login password=$CAIRN_TERMINAL_SERVICE_DB_PASSWORD dbname=cairn_measure"
```

**Run it under a supervisor, with restart-on-failure.** The service exits with an error if its first connection
fails at startup; after that it reopens a lost connection itself. The rig's node key was made with
`--insecure-plaintext`; a sealed key also needs `CAIRN_KEY_PASSPHRASE` in the service's environment (the service never
prompts). Both files below hold a password: keep them readable by their owner only.

On macOS (launchd), as a user agent:

```bash
PLIST="$HOME/Library/LaunchAgents/org.cairn-ehr.terminal-service.plist"
( umask 077; cat > "$PLIST" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>org.cairn-ehr.terminal-service</string>
  <key>ProgramArguments</key><array>
    <string>$CAIRN_NODE_BIN</string><string>--key</string><string>$NODE_KEY</string><string>terminal-service</string>
  </array>
  <key>EnvironmentVariables</key><dict><key>CAIRN_CONN</key><string>$SERVICE_CONN</string></dict>
  <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
  <key>StandardErrorPath</key><string>/tmp/cairn-terminal-service.log</string>
</dict></plist>
EOF
)
SVC="gui/$(id -u)/org.cairn-ehr.terminal-service"
svc_start() { launchctl bootstrap "gui/$(id -u)" "$PLIST"; }
svc_stop()  { launchctl bootout "$SVC"; }
svc_kill()  { launchctl kill SIGKILL "$SVC"; }     # launchd restarts it
```

Its log, in a second terminal (a shell function would not reach that terminal): `tail -f /tmp/cairn-terminal-service.log`.

On Linux (systemd), as a user unit (a production node uses a system unit with `User=` and an `EnvironmentFile=` of
mode 0600):

```bash
UNIT="$HOME/.config/systemd/user/cairn-terminal-service.service"
mkdir -p "$(dirname "$UNIT")"
( umask 077; cat > "$UNIT" <<EOF
[Unit]
Description=Cairn terminal service (#909)

[Service]
Environment="CAIRN_CONN=$SERVICE_CONN"
ExecStart=$CAIRN_NODE_BIN --key $NODE_KEY terminal-service
Restart=on-failure
RestartSec=1

[Install]
WantedBy=default.target
EOF
)
systemctl --user daemon-reload
svc_start() { systemctl --user start cairn-terminal-service; }
svc_stop()  { systemctl --user stop cairn-terminal-service; }
svc_kill()  { systemctl --user kill -s KILL cairn-terminal-service; }   # Restart=on-failure brings it back
```

Its log, in a second terminal: `journalctl --user -fu cairn-terminal-service`.

Then:

```bash
svc_start    # its log (second terminal, above) says "terminal service running"
reqs() { psql "$CONN" -c "SELECT request_id, name, status, patient_id, left(refusal, 40) AS refusal, settled_at - submitted_at AS took FROM registration_request ORDER BY submitted_at"; }
```

- [ ] `svc_kill`: the log says "terminal service running" again, within about 10 s (launchd throttles a restart to
      one per 10 s; systemd's `RestartSec=1`): the supervisor restarted it.
- [ ] With the window's login, `CAIRN_CONN="$WINDOW_CONN" "$CAIRN_NODE_BIN" --key "$NODE_KEY" terminal-service` exits at
      once, refusing the login and naming `provision-terminal-service-role`; it never says "running".

Launch the window as section 8 does (no `--patient`), with no `--key`. Passing `--key` is now refused by the window's
own argument parser, which is the check that it is gone.

**Measurement 1 — Register with the service running (the added round trip ≤ 0.5 s median).** Note when it starts,
`M1_START=$(psql "$CONN" -Atc "SELECT now()")`, so the figures below count this measurement's requests only. Register
five fresh names, each with its own date of birth, through the front door. Five runs, more if the figures spread.

- [ ] Each opens its chart, as before this slice. `reqs` lists each as `registered`, with its chart.
- [ ] Read the median and the slowest:

  ```bash
  psql "$CONN" -c "SELECT count(*), percentile_cont(0.5) WITHIN GROUP (ORDER BY extract(epoch FROM settled_at - submitted_at)) AS median_s, max(extract(epoch FROM settled_at - submitted_at)) AS max_s FROM registration_request WHERE status = 'registered' AND submitted_at >= '$M1_START'"
  ```

  The figure against the budget is `median_s` plus 0.2 s (the window reads the request every 200 ms). Also record the
  stopwatch from the press of *Register* to the chart's header, for context.

**Measurement 2 — Register with the service stopped.** `svc_stop`, then register a fresh name.

- [ ] After about 10 s (record it) the outcome reads "Nothing was saved, and pressing Register again fails the same way
      until an operator acts: registration needs the node's terminal service (cairn-node terminal-service), which did
      not answer". `reqs` shows the request `expired`, and
      `psql "$CONN" -Atc "SELECT count(*) FROM patient_registration"` is unchanged.
- [ ] Press *Register* again: the same sentence after the same wait, and no chart.
- [ ] `svc_start`, press *Register*: the chart opens, once (one new `patient_registration` row).

**Measurement 3 — the service stops in the middle of a registration.** Hold the node's clock row so the service
blocks inside its registration, in a separate `psql "$CONN"` session: `BEGIN; SELECT * FROM hlc_state FOR UPDATE;`.
Press *Register* on a fresh name. Within 3 s, `svc_kill`; then `ROLLBACK;` in the held session within 3 s more.

- [ ] Exactly one of: the chart opens (the restarted service registered it before its deadline), or the not-running
      sentence (the window expired it). If the window's answer took longer than 15 s it may instead read "Whether this
      registration was recorded is NOT known"; record which. `reqs` agrees with what the window said: `registered`
      with one chart, or `expired` with none. Never "Nothing was saved" with a chart in `patient_registration`.
- [ ] Repeat five times and record each outcome.

**Measurement 4 — a forged search is refused.** Take the first request of a name registered in Measurement 1 (its
displayed list cannot name that chart, which did not exist yet), and send it again under a new id as the window's own
login. Its claim of what the clerk was shown is now false, since that chart exists:

```bash
NAME='<a Measurement 1 name>'     # no apostrophes
Q=$(psql "$CONN" -Atc "SELECT query::text FROM registration_request WHERE name = '$NAME' ORDER BY submitted_at LIMIT 1")
D=$(psql "$CONN" -Atc "SELECT displayed::text FROM registration_request WHERE name = '$NAME' ORDER BY submitted_at LIMIT 1")
R=$(uuidgen | tr 'A-Z' 'a-z')
psql "$WINDOW_CONN" -v r="$R" -v n="$NAME" -v q="$Q" -v d="$D" <<'SQL'
SELECT cairn_registration_submit(:'r'::uuid, :'n', :'q'::jsonb, :'d'::jsonb, current_date::text);
SELECT pg_sleep(1);
SELECT status, refusal FROM cairn_registration_status(:'r'::uuid);
SQL
```

- [ ] The last line reads `refused` and "a new possible match has appeared since the search — search again", and no
      chart was added.
- [ ] As the window's login, `SELECT * FROM cairn_registration_claim()` is refused (permission denied): only the
      service may claim.

**Writers for Measurements 5 and 6.** Section 20 Measurement 4 removes `nurse-a`'s member row on this rig, and every
draft she writes after that is stuck, which STUCK's sentence would hide. So write these drafts as `dr-b` (section 19
enrolled both from the window), or as `nurse-a` only if section 20 Measurement 4 has not been run. Use a chart with no
other open draft (`due` lists them).

**Measurement 5 — a draft past its quarantine goes in within 60 s, with no window open.** Section 20's setup
(quarantine two minutes, its `due` and `went` helpers). As `dr-b` on chart A, write `obs stable`, note `due`, then
**quit the window**. Watch `went` with `\watch 1`. Five runs. (A tick commits at most 20 drafts, so a larger
backlog drains at 20 a minute; one draft is well inside that.)

- [ ] Record the seconds from `due` to the note's row (budget ≤ 60 s). The note is node-signed, `drafted` for
      dr-b, and read "went in unsigned" once the window is opened again.

**Measurement 6 — a draft that would not go in.** In this order: the stuck step last, because it removes a member.

- [ ] **Overdue, not failed.** `svc_stop`. As `dr-b`, leave a draft on chart A past `due`, with no failure recorded:
      within three minutes of `due` it reads "overdue — not in the record yet; the node's terminal service puts it in
      unsigned at its next check".
- [ ] **Not put in.** With the service still stopped, open chart A again more than three minutes past `due`: the same
      draft reads "overdue — the node's terminal service has not put it in the record; sign it, or tell the site's
      operator".
- [ ] **Failed.** With the service still stopped, record a failure for THAT draft as the service would, its id from
      `due`: `psql "$CONN" -c "INSERT INTO note_draft_commit_failure (draft, failed_at) VALUES ('<the draft>', now())"`.
      Open chart A again: the draft reads "overdue — could not go into the record by itself (the node's last try
      failed; the cause is in the terminal service's log); sign it, or tell the site's operator". `svc_start`: about a
      minute later (its first commit tick is 60 s after it starts) the note goes in (`went`) and
      `SELECT count(*) FROM note_draft_commit_failure WHERE draft = '<the draft>'` reads 0.
- [ ] **Stuck.** Section 20 Measurement 4's stuck draft (`nurse-a`'s, then her member row removed), with the service
      running. After its tick `note_draft_commit_failure` holds that draft, yet the window shows the STUCK sentence
      ("overdue, but cannot go into the record by itself — a writer of it is no longer enrolled on this node; it goes
      in once they are enrolled again"), never the failed one: stuck wins. The service's log says the draft once, not
      every minute.

**Results (fill in).**

| Figure | n | median | slowest | Budget | Inside? |
|---|---|---|---|---|---|
| Added round trip: `median_s` + 0.2 s | | | | ≤ 0.5 s | |
| Press of *Register* → chart header (stopwatch, context) | | | | — | |
| Register with the service stopped → the sentence | | | | — (≈ 10 s) | |
| A draft's `due` → its note's row, no window open | | | | ≤ 60 s | |

| Behaviour | Verdict | Notes |
|---|---|---|
| A killed service is restarted by the supervisor | | |
| Service stopped: the not-running sentence, no chart, the same on a second press | | |
| Stopped mid-registration: one outcome, and the window says the one `reqs` shows (5 runs) | | |
| A forged "saw no one" by `psql` as the window's login is refused | | |
| The window's login cannot claim | | |
| FAILED, OVERDUE and STUCK each read as above; stuck wins | | |

**Where it is pinned.**
- **The doors:** `crates/cairn-node/tests/terminal_service_doors.rs` (the expire behind a claim, the window's missing
  doors, the purge) and `register_in_tx.rs`.
- **The service:** `terminal_service_registration.rs` (the bounded compare, a forged search, a poison request, two
  services, a dropped transaction), `terminal_service_commit.rs`, `terminal_service_run.rs`,
  `provision_terminal_service_role.rs`; the unit tests of `terminal_service/{registration,run,commit}.rs` and
  `patient/register_request.rs` (`deadline_matches_db_083`).
- **The window:** `cairn-gui-live/tests/registration_queue.rs` and `funnel.rs`'s tests; `cairn-gui-tauri`'s
  `node_key_guard_tests.rs` and `notes_commit_tests.rs` (CI runs the DB-gated window tests too, #905).

`TEMPLATE.md` carries a matching block (*The terminal service and the keyless window*).

## 39. The pinned terminal gateway (#909 slice B, ADR-0110)

What changed: a window on ANOTHER machine of the facility's network can read and sign. It reaches the node's database
only through a gateway inside the terminal service (`terminal-service --gateway-listen`), over TLS 1.3 pinned in both
directions: the terminal pins the node's key at its first launch, from a fingerprint typed in, and the node admits
only terminals its operator has admitted. The gateway pipes each admitted connection to Postgres over loopback, so
Postgres is never restarted, reloaded or reconfigured, and still listens only to its own machine. A revoke ends the
terminal's open sessions, and cancels what they are running.

Paper counterpart: a clinician at a ward desk reading and writing the chart that was carried to them. **This section
needs two machines** on one wired LAN: the node (section 0's rig, with section 38's service) and a **terminal**, a
second machine with this checkout, where the window is built and run. **Live only.**

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Open a chart: remote median minus local median (ten each) | the press on the front door's row | the chart's identity header | **≤ 0.2 s** |
| Sign a note: remote median minus local median (ten each) | `ui_gesture_timing`'s `note-sign` p50, per machine | | **≤ 0.2 s** |
| A revoke ends the terminal's open session | `revoke-terminal` returns | its backend is gone | **≤ 2 s** |

Steps: paper *N* = 0 extra acts to read or sign at a remote desk → forced *M* = 0 → target *K* = 0. The one-time
ceremony per terminal is an operator's, not a clinical workflow. **A figure outside its budget, or an `M > N`, is the
finding: file an issue, and never adjust the budget.**

**Setup, on the node.** As sections 0 and 38, with section 38's supervised service running. This build adds `db/084`,
and the window and the service each refuse a database prepared by another build, so rebuild `cairn-node` from this
checkout, re-run section 0's `provision-window-role` and section 38's `provision-terminal-service-role` with the
owner's connection, and `svc_stop; svc_start`. Then choose the gateway's port and note the node's LAN address:

```bash
cd "$(git rev-parse --show-toplevel)"
export GW_PORT=5543 NODE_IP=<the node machine's address on the LAN>
psql "$CONN" -Atc "SELECT pg_postmaster_start_time(), pg_conf_load_time(), current_setting('listen_addresses')" > /tmp/pg-before.txt
```

**Step 1 — the gateway refuses to start with no route recorded.** Run it once in the foreground (the supervised one
stays as it is):

```bash
CAIRN_CONN="$SERVICE_CONN" "$CAIRN_NODE_BIN" --key "$NODE_KEY" terminal-service --gateway-listen "0.0.0.0:$GW_PORT"
```

- [ ] It exits at once, never saying "running": "No gateway route is recorded, so --gateway-listen has nowhere to
      forward to. As the owner, run cairn-node gateway-setup --upstream <127.0.0.1:5432 or the socket path>."

**Step 2 — `gateway-setup` on a cluster that trusts no one.** Section 0's cluster is `scram-sha-256` on every line.
**This is the only place its success path runs**: the test cluster (`CAIRN_TEST_PG`) is `trust`, which the verb
refuses, so the tests reach only its refusals and the record step on its own.

```bash
"$CAIRN_NODE_BIN" --conn "$CONN" gateway-setup --upstream "127.0.0.1:$MPORT"
```

- [ ] It prints `node fingerprint: XXXX-XXXX-XXXX-XXXX-XXXX` and no warning. Write it down as `NODE_FP`.
- [ ] `psql "$CONN" -c "SELECT * FROM terminal_gateway"` shows one row: upstream `127.0.0.1:5533`, `checked_by` your
      owner login.
- [ ] Postgres was not touched: rerun the setup's `psql … pg_postmaster_start_time() …` line into `/tmp/pg-after.txt`,
      and `diff /tmp/pg-before.txt /tmp/pg-after.txt` prints nothing (no restart, no reload, `listen_addresses`
      unchanged).
- [ ] A remote route: `… gateway-setup --upstream 10.0.0.5:5432` fails with "'10.0.0.5:5432' is not a loopback
      address (127.0.0.1 or ::1)".
- [ ] Not a superuser: `"$CAIRN_NODE_BIN" --conn "$WINDOW_CONN" gateway-setup --upstream "127.0.0.1:$MPORT"` fails
      with "could not read this server's access rules; run this step as the schema owner, who must be a database
      superuser for it", and `terminal_gateway` is unchanged.
- [ ] **A database with no schema loaded** (carried from the build's review: no test reaches it, because the test
      cluster refuses earlier). It must fail legibly and write nothing:

  ```bash
  psql "$CONN" -c "CREATE DATABASE cairn_empty"
  "$CAIRN_NODE_BIN" --conn "host=127.0.0.1 port=$MPORT user=$USER password=$OWNER_PW dbname=cairn_empty" gateway-setup --upstream "127.0.0.1:$MPORT"
  psql "$CONN" -c "DROP DATABASE cairn_empty"
  ```

  Expected, from the code (not yet seen run): `Error: reading this node's identity (a database not yet set up: run
  cairn-node init)`, then `Caused by:` and `relation "local_node" does not exist`. Record the text exactly. A bare
  `db error` with no cause is a finding, and so is a sentence that names no next step: file it.

**Step 3 — run the gateway under the supervisor.** `svc_stop`, then write section 38's plist again with
`<string>--gateway-listen</string><string>0.0.0.0:$GW_PORT</string>` after `<string>terminal-service</string>`
(systemd: `ExecStart=$CAIRN_NODE_BIN --key $NODE_KEY terminal-service --gateway-listen 0.0.0.0:$GW_PORT`, then
`systemctl --user daemon-reload`), and `svc_start`. On macOS, allow incoming connections for `cairn-node` if the
firewall asks.

- [ ] Its log says "terminal service running", then "terminal gateway listening on 0.0.0.0:5543".
- [ ] `svc_kill`: after the restart the log says "terminal gateway listening on 0.0.0.0:5543" again.

**Step 4 — the ceremony, on the terminal.** Build this checkout there, and give the window a connection string that
names the NODE's address and the gateway's port (its password is the window login's, from section 0):

```bash
export TERM_DIR="$HOME/.cairn-terminal-measure"
export REMOTE_CONN="host=<NODE_IP> port=5543 user=cairn_window_login password=<the window login's password> dbname=cairn_measure"
cd cairn-gui
CAIRN_CONN="$REMOTE_CONN" cargo run --release -p cairn-gui-tauri
```

- [ ] With no flag, the launch is refused: "the node's database is on another machine (<NODE_IP>), and this
      connection would carry passphrases and signing keys in clear text. … To reach it from this machine through the
      node's gateway, start with --terminal-dir <dir> and, the first time, --node-fingerprint <the node's
      fingerprint>."
- [ ] With `-- --terminal-dir "$TERM_DIR"` only: "this terminal has not pinned the node yet: start it once with
      --node-fingerprint <fingerprint>, as the node's operator reads it out from gateway-setup." `ls "$TERM_DIR"`
      shows no `terminal.key`.
- [ ] With `-- --terminal-dir "$TERM_DIR" --node-fingerprint <NODE_FP with one digit changed>`: "the node at
      <NODE_IP>:5543 did not present a key with the fingerprint … Check the fingerprint with the node's operator.",
      and no `node.pin` is written.
- [ ] With the right `NODE_FP` **typed** (never pasted from a message someone else sent): the launch ends with "this
      terminal is not admitted by the node (it may be new, or it may have been revoked). Ask the node's operator: …",
      then "At the node, its operator runs:" and `cairn-node admit-terminal <TERM_FP> --label "<where this terminal
      is>"`. Note `TERM_FP`. `ls -la "$TERM_DIR"`: the directory `drwx------`, `terminal.key` and `node.pin` both
      `-rw-------`.

Back on the node:

- [ ] `"$CAIRN_NODE_BIN" --conn "$CONN" list-terminals` shows one line,
      `<TERM_FP>  pending   (no label)  last seen …`. The service's log says "terminal gateway: N unadmitted
      handshakes refused" (at most one such line a second, not one per attempt).
- [ ] `"$CAIRN_NODE_BIN" --conn "$CONN" admit-terminal <TERM_FP, typed as the terminal shows it> --label "ward desk"`
      prints `terminal <TERM_FP> admitted as "ward desk"; it can connect from its next attempt`.

On the terminal, `CAIRN_CONN="$REMOTE_CONN" cargo run --release -p cairn-gui-tauri -- --terminal-dir "$TERM_DIR"`:

- [ ] The window opens on the front door. The node's log says "terminal session opened: peer <the terminal's
      address>:…, terminal <TERM_FP>, login "cairn_window_login"".
- [ ] Find a section 8 name and open the chart: it reads as on the node's own window.

**Measurement 1 — chart open and Sign, local and remote (each ≤ 0.2 s slower at the median).** First record the
link's round trip for context: `ping -c 10 <NODE_IP>` on the terminal. Then, the same chart and the same writer
(`dr-b`, section 19) on both machines, the node's own window first (`CAIRN_CONN="$WINDOW_CONN"`, no flags), then the
terminal's. Only one window open at a time. Before each machine's set, reset the Sign row (a rig only: it is a running
estimate): `psql "$CONN" -c "DELETE FROM ui_gesture_timing WHERE gesture_kind = 'note-sign'"`.

- [ ] **Open a chart**, ten times on each machine: from the press on the front door's row to the chart's identity
      header. A stopwatch is coarse at this size; a screen recording read frame by frame is better. Record both
      medians.
- [ ] **Sign a note**, ten times on each machine: a one-line progress note, signed. After each set,
      `psql "$CONN" -c "SELECT n, p50_ms, p95_ms FROM ui_gesture_timing WHERE gesture_kind = 'note-sign'"`. Record
      `p50_ms` per machine.
- [ ] The budget is the remote median minus the local one, for each gesture.

**Measurement 2 — the gateway's own connection drops** (Review Focus 5; this stops the service's job loop too, which
reconnects by itself). With the terminal's window open on a chart, on the node:

```bash
psql "$CONN" -c "ALTER ROLE cairn_terminal_service_login NOLOGIN"
psql "$CONN" -c "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE usename = 'cairn_terminal_service_login'"
```

- [ ] A press on the terminal still reads: an open session does not need the gateway's own connection.
- [ ] Kill the terminal window's session too, so its next press reopens: `psql "$CONN" -c "SELECT
      pg_terminate_backend(pid) FROM pg_stat_activity WHERE usename = 'cairn_window_login'"`. Press anything that
      reads: it says "connection to the node was lost and could not be reopened: connecting to the database: the
      node's terminal gateway cannot check logins right now; try again shortly [57P03]". It is an outage, not a
      refusal: it names no operator, and a second press within 2 s says "press again in … s to retry".
- [ ] `psql "$CONN" -c "ALTER ROLE cairn_terminal_service_login LOGIN"`; within a few seconds a press reads again.
      The window was never told it is not admitted.

**Measurement 3 — the service stopped.** `svc_stop`.

- [ ] On the terminal, the next press says "connection to the node was lost and could not be reopened: connecting to
      the database: error connecting to server: Connection refused (os error …)" (61 on macOS, 111 on Linux): an
      outage, naming no operator. The node's own window still reads and signs.
- [ ] `svc_start`: a few seconds later a press on the terminal reads again.

**Measurement 4 — another key at the node's address.** To the terminal, a node that presents a key other than its
pin is the same whoever it is, so replace the pin. Quit the terminal's window, then:

```bash
cp "$TERM_DIR/node.pin" "$TERM_DIR/node.pin.real"
( umask 077; openssl rand -hex 32 > "$TERM_DIR/node.pin" )
CAIRN_CONN="$REMOTE_CONN" cargo run --release -p cairn-gui-tauri -- --terminal-dir "$TERM_DIR"
```

- [ ] The launch is refused: "the node presented a different key than this terminal pinned (or could not prove it
      holds the pinned one), so nothing was sent to it. If the node's key really changed, ask the node's operator
      before deleting this terminal's node.pin to pin it again." No session opens in the node's log.
- [ ] Adding `--node-fingerprint "$NODE_FP"` does not override it: "this terminal already pinned a node whose
      fingerprint is not …, and a pin is never replaced by a flag. …".
- [ ] `mv "$TERM_DIR/node.pin.real" "$TERM_DIR/node.pin"`: the launch opens the window again.

**Measurement 5 — a revoke during an open chart (≤ 2 s, then refused).** Last, because revoked is final. Quit the
node's own window (its backend would be counted below too). With the terminal's window open on a chart, on the node,
in one terminal:

```bash
psql "$CONN" -c "SELECT clock_timestamp(), count(*) FROM pg_stat_activity WHERE usename = 'cairn_window_login'" -c '\watch 0.5'
```

and in another:
`psql "$CONN" -Atc "SELECT clock_timestamp()"; "$CAIRN_NODE_BIN" --conn "$CONN" revoke-terminal <TERM_FP>`.

- [ ] It prints `terminal <TERM_FP> revoked; its open sessions close within 2 s and any statement it is running is
      cancelled`, and the count reaches 0 within 2 s of the time printed before it. The node's log says "terminal
      session closed: …, terminal <TERM_FP>, login "cairn_window_login": ended: the terminal is no longer admitted".
- [ ] The terminal's window learns it at its next press: "connection to the node was lost and could not be reopened:
      this terminal is not admitted by the node (it may be new, or it may have been revoked). Ask the node's operator:
      a new terminal is admitted with cairn-node admit-terminal <TERM_FP> --label "<where this terminal is>"; a
      revoked terminal needs a new terminal key. This workstation could not complete the sign-in the node asked for,
      so pressing again fails the same way until an operator acts." A second press says it "tried nothing" and the
      same refusal, with no "press again" offer.
- [ ] `"$CAIRN_NODE_BIN" --conn "$CONN" admit-terminal <TERM_FP> --label again` fails: "terminal <TERM_FP> is revoked
      and cannot be admitted (only a pending one can) [P0001]". `list-terminals` shows it `revoked`.

**Measurement 6 — a revoke while a statement is running.** The terminal needs a new key: quit its window,
`rm "$TERM_DIR/terminal.key"`, and launch it with `--terminal-dir` again.

- [ ] It is refused BEFORE any dial: "this terminal has pinned a node but its key (terminal.key) is missing, … Ask
      the node's operator to revoke this terminal's old fingerprint (see list-terminals); then delete node.pin in the
      terminal directory and start again with --node-fingerprint." `ls "$TERM_DIR"` shows no `terminal.key`: a lost
      key is never quietly replaced beside an old pin.

Then `rm "$TERM_DIR/node.pin"` and launch with `--terminal-dir "$TERM_DIR" --node-fingerprint <NODE_FP>` (refused as not
admitted, naming a NEW fingerprint), admit that one at the node, and launch again. Open a chart and write a one-line
note. In a separate `psql "$CONN"` session on the node, hold the node's clock row:
`BEGIN; SELECT * FROM hlc_state FOR UPDATE;`. Press *Sign* on the terminal: it waits. Note
`psql "$CONN" -Atc "SELECT count(*) FROM clinical_note"`. Then, within 10 s of the press, revoke the new fingerprint as
in Measurement 5, with the `\watch` running.

- [ ] Before the revoke, the `\watch` shows the terminal's backend; `pg_stat_activity` reads it `active`, waiting on a
      `Lock`. Within 2 s of the revoke the count reaches 0, while the held session still holds the row: the
      cancel ended it, not the socket.
- [ ] `ROLLBACK;` in the held session. `clinical_note`'s count is unchanged, and the terminal never says the note was
      signed. Record exactly what it says.

**Results (fill in).**

| Figure | n | local median | remote median | remote − local | Budget | Inside? |
|---|---|---|---|---|---|---|
| Open a chart (stopwatch or recording) | 10 + 10 | | | | ≤ 0.2 s | |
| Sign a note (`note-sign` p50) | 10 + 10 | | | | ≤ 0.2 s | |
| A revoke → the idle session's backend gone | | | | | ≤ 2 s | |
| A revoke → the running statement's backend gone | | | | | ≤ 2 s | |
| `ping` round trip, terminal → node (context) | 10 | | | | — | |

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

**Where it is pinned.**
- **The doors:** `crates/cairn-node/tests/terminal_gateway_doors.rs` (the trust set, the 64-row cap, admit and
  revoke, the turn, the window's and the service's missing grants).
- **The gateway:** `terminal_gateway_e2e.rs` (admitted reads, unadmitted recorded pending, revoke within 2 s with a
  running statement and idle in a transaction, 28000 for the service's login, no reply to plain text, 57P03 while its
  connection is down, the 65th waits, the 10 s deadline, the 129th closed), `terminal_gateway_e2e_refusals.rs`,
  `terminal_gateway_login_facts.rs`, `terminal_service_gateway_check.rs`, `gateway_setup.rs` and
  `terminal_admin_verbs.rs`; the unit tests of `terminal_service/gateway/` and `terminal_service/run.rs`.
- **The terminal:** `terminal_link.rs`, `transport.rs` and the unit tests of `terminal_link/`;
  `cairn-gui-live/tests/pinned_reopen.rs`; `cairn-gui-tauri`'s `launch_posture_tests.rs` and `terminal_launch.rs`
  (CI runs the DB-gated window tests too, #905).

`TEMPLATE.md` carries a matching block (*The pinned terminal gateway*).

## 40. An upgrade disturbs no one: the window floor, Update now, the replay's lock timeout (#909 slice C1, ADR-0111)

What changed: an upgrade of the node no longer refuses every window's next launch. The database's stamp carries a
**floor** (`db/085`): a window at or above it keeps working and shows "An update is waiting; it installs when this
terminal is next idle." with **Update now**; one below it finishes the chart in hand, opens no other and registers
nothing. The window restarts into the program installed at its own path only if that program fits the database. The
upgrade's replay waits for each lock under a 2 s `lock_timeout` instead of holding every clinical read behind one long
reader, and the terminal service exits with status 75 on a changed stamp so that its supervisor restarts it from the
new binary.

Paper counterpart: a revised form. Old stock stays valid until used up; a recalled form is finished on the sheet in
hand, then a new pad is taken. **Live only** (`--mock` never polls or restarts). Measurements 2 and 8 need section 39's
two machines; the rest runs on the node's machine.

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Update now → the restarted window | the press | its terminal lock, ready for a passphrase | **≤ 10 s** |
| The service's restart, seen by a remote window | the service's "schema changed" line | a press on the remote window reads | **≤ 5 s** |
| A remote terminal untouched at its lock restarts by itself | the service's "schema changed" line | the remote window's new process | **≤ 75 s** (derived below) |
| A waiting window restarts once the node is back | Postgres's restart | the window's new process | **≤ 70 s** (derived below) |
| A clinical press during an upgrade under a 60 s reader | the press | its outcome | **never past the 15 s cut-off** |
| The heal's longest lock, ~100 k events | the heal's start | its end (its locks are held to the end) | stated; **> 15 s is a finding** |

Steps: paper *N* = 1 (take the new pad) → forced *M* = 0 at an idle update, 1 press (Update now) when someone is
working → target *K* = 0 or 1; below the floor, 0 extra acts on the open chart. **A figure outside its budget, or an
`M > N`, is the finding: file an issue, and never adjust the budget.**

> [!NOTE]
> Every generation below (85, 86, 87, the floor 85) is written for the C1 build, and the probe script asserts it: on a
> later checkout (generation 86 since #909 slice C2) it fails. Run the whole section from a worktree of C1's merge
> commit, `git worktree add --detach "$HOME/.cairn-measure/c1" d6163b5d`, with every command below run inside it.

> [!WARNING]
> This section **leaves the rig at generation 87**, and a `cairn-node` built from this checkout (generation 85) then
> refuses to load it ("refusing to load schema: this database was last loaded at schema generation 87, …"). Run it
> last, and rebuild the rig per section 0 before any later section.

**Setup: the install paths.** As sections 0, 38 and (for Measurements 2 and 8) 39, with the supervised service
running. An update replaces the program at the path it runs from, so both programs run from paths of their own, never
from `target/` (a probe copied over a build output would outlive the next `cargo build` unseen):

```bash
cd "$(git rev-parse --show-toplevel)"
# Not under /tmp: on macOS /tmp is a symlink, and a window launched through a symlinked path never updates.
export NODE_DIR="$HOME/.cairn-measure/node" WIN_DIR="$HOME/.cairn-measure/window" PROBE=/tmp/cairn-probe-bins
mkdir -p "$NODE_DIR" "$WIN_DIR" "$PROBE"/{85a,85b,86,87}
cargo build --release -p cairn-node
cargo build --release --manifest-path cairn-gui/Cargo.toml -p cairn-gui-tauri
cp "${CARGO_TARGET_DIR:-$PWD/target}/release/cairn-node" "$NODE_DIR/cairn-node"
cp "${CARGO_TARGET_DIR:-$PWD/cairn-gui/target}/release/cairn-gui-tauri" "$PROBE/85a/cairn-gui-tauri"
cp "$PROBE/85a/cairn-gui-tauri" "$WIN_DIR/cairn-gui-tauri"
# Install = copy beside, then rename over: a running program's file is never written in place
# (Linux refuses with "Text file busy"; macOS may kill a program whose signed file changed).
install_at() { cp "$1" "$2.new" && mv -f "$2.new" "$2"; }
```

`svc_stop`, `export CAIRN_NODE_BIN="$NODE_DIR/cairn-node"`, write section 38's plist or unit again (with section 39's
`--gateway-listen`), and `svc_start`.

- [ ] Its log says "terminal service running (it exits with status 75 when the node's schema changes: run it under a
      supervisor that restarts it)".
- [ ] `"$WIN_DIR/cairn-gui-tauri" --print-schema-generation` prints `85 ` and 64 hex digits, opens no window and
      exits at once.

**Setup: the probe builds** (never committed). A worktree of this checkout makes three more programs: `85b`, the same
generation with another content hash; `86`, one generation newer with the floor left at 85; and `87`, a window newer
than the database will be:

```bash
git worktree add --detach /tmp/cairn-probe HEAD
probe_generation() {   # $1 = the next generation; the floor stays 85
  ( cd /tmp/cairn-probe && python3 - "$1" <<'PY'
import pathlib, sys
g = sys.argv[1]
name = f"0{g}_runbook_probe"
pathlib.Path(f"db/{name}.sql").write_text(f"-- RUNBOOK section 40's probe generation {g}: never committed.\nSELECT 1;\n")
db = pathlib.Path("crates/cairn-node/src/db.rs"); s = db.read_text()
end = "\n];\n\n/// Name a database connection"
assert s.count(end) == 1
s = s.replace(end, f'\n    ("{name}", include_str!("../../../db/{name}.sql")),{end}')
db.write_text(s)
gen = pathlib.Path("crates/cairn-event/src/schema_generation.rs"); t = gen.read_text()
old = f"pub const SCHEMA_GENERATION: i32 = {int(g) - 1};"
assert old in t
t = t.replace(old, f"pub const SCHEMA_GENERATION: i32 = {g};")
tail = "}];\n\n/// What an old window misses"
assert t.count(tail) == 1
t = t.replace(tail, f'}}, FloorEntry {{ generation: {g}, floor: 85, why: "RUNBOOK probe", old_window_misses: None }}];\n\n/// What an old window misses')
gen.write_text(t)
PY
  ); }
probe_build() {   # $1 = the folder under $PROBE; $2 = node to build cairn-node too
  ( cd /tmp/cairn-probe && unset CARGO_TARGET_DIR \
    && cargo build --release --manifest-path cairn-gui/Cargo.toml -p cairn-gui-tauri \
    && cp cairn-gui/target/release/cairn-gui-tauri "$PROBE/$1/" \
    && if [ "${2:-}" = node ]; then cargo build --release -p cairn-node && cp target/release/cairn-node "$PROBE/$1/"; fi ); }
echo "-- RUNBOOK section 40: another build of generation 85" >> /tmp/cairn-probe/db/085_window_floor.sql
probe_build 85b
probe_generation 86 && probe_build 86 node
probe_generation 87 && probe_build 87 node
for v in 85a 85b 86 87; do "$PROBE/$v/cairn-gui-tauri" --print-schema-generation; done
```

- [ ] The last line prints four lines: `85`, `85`, `86` and `87`, each with its hash, and the two `85` hashes differ.

Launch the node's own window from its install path, with a one-minute idle re-lock so the idle cases fit in a sitting:
`CAIRN_CONN="$WINDOW_CONN" "$WIN_DIR/cairn-gui-tauri" --idle-lock-minutes 1`. Sign in, and keep touching it while you
work (the re-lock is one minute).

- [ ] No update line shows: the database is at the window's generation.

**Measurement 1 — the upgrade under a 60 s reader (no clinical press past 15 s).** In a second terminal, hold a reader
on `event_log` for 60 s, named so that the replay's log can name it:

```bash
PGAPPNAME=runbook-long-reader psql "$CONN" -c "BEGIN" -c "SELECT count(*) FROM event_log" -c "SELECT pg_sleep(60)" -c "COMMIT"
```

Within 5 s, install the new node program and run the upgrade with it, timing it:

```bash
install_at "$PROBE/86/cairn-node" "$NODE_DIR/cairn-node"
time "$NODE_DIR/cairn-node" --conn "$CONN" provision-window-role --role cairn_window_login
```

- [ ] While the reader is open, the upgrade prints lines like "schema replay: <a migration's name> is waiting for a lock
      (attempt 1); these sessions may be holding it: runbook-long-reader (pid …, transaction open …); retrying in
      250 ms", the pause doubling to 5000 ms and staying there. Record the first line exactly.
- [ ] Meanwhile, on the window: open a chart, write and Sign a one-line note, open another chart, three times or
      more. Record the longest wait from a press to its outcome. **None waits past 15 s** or is cut off; expect each
      to wait about 2 s per lock the replay waits on, longer when a file already holds a lock the press needs (it
      keeps it through its later waits), and a write longest during the heal, which holds its row locks to its end
      (Measurement 7).
- [ ] Once the reader commits, the upgrade completes. Record its `real` time.
      `psql "$CONN" -Atc "SELECT version, window_floor, window_floor_for, window_floor_reason FROM node_schema"` reads
      `86|85|86|this node's update notices`.

**Measurement 2 — the service exits and its supervisor restarts it (≤ 5 s blip on a remote window).** Before
Measurement 1, open a chart on section 39's terminal. Within 5 s of the stamp:

- [ ] The service's log says "the node's schema changed (…); exiting so the supervisor restarts this service with the
      new build", then "terminal service running (…)" and "terminal gateway listening on 0.0.0.0:5543" again. The exit
      status was 75: launchd, `launchctl print "$SVC" | grep "last exit code"`; systemd,
      `systemctl --user status cairn-terminal-service` (`status=75`).
- [ ] From that exit line, press something that reads on the terminal's chart, again until one reads; record the
      seconds (stopwatch). Budget **≤ 5 s**. Record the text any failed press showed.

**Measurement 3 — the calm line and Update now (≤ 10 s).** Within 60 s of the stamp the node's window shows "An update
is waiting; it installs when this terminal is next idle." and **Update now**.

- [ ] Nothing else changed: the open chart still reads and signs, and another chart still opens.
- [ ] **Nothing newer installed.** Press Update now: "No newer version is installed on this terminal yet — ask
      whoever installs Cairn here." The window does not restart.
- [ ] **Too new.** `install_at "$PROBE/87/cairn-gui-tauri" "$WIN_DIR/cairn-gui-tauri"`, press Update now: "The
      version installed here does not fit this node yet." No restart; the window works on.
- [ ] **It fits.** `install_at "$PROBE/85b/cairn-gui-tauri" "$WIN_DIR/cairn-gui-tauri"`. With a chart open and a line
      typed into a note's draft, press Update now and time from the press to the restarted window's terminal lock,
      ready for a passphrase. Budget **≤ 10 s**. Sign in again, open the chart: the draft line is there. The calm line
      shows again (generation 85 is still behind 86).
- [ ] Repeat **It fits** five times, alternating `85a` and `85b` (an install identical to the running program reads
      as nothing newer). Record each.
- [ ] **A Sign in flight.** In a separate `psql "$CONN"` session hold the node's clock row
      (`BEGIN; SELECT * FROM hlc_state FOR UPDATE;`), install the other `85` variant, press Sign on a note, then
      Update now. The install check waits behind the Sign (they share the window's one connection). The Sign meets
      the 15 s cut-off and its line says it did not go through, or that it is not known whether it did; the check then
      answers, and the chart stays on screen with that line, and the window does **not** restart. Record what the
      Sign said. `ROLLBACK;`, then press Update now again: the window restarts.

**Measurement 4 — the idle restarts.** Install the other `85` variant each time.

- [ ] **An untouched lock screen.** Quit the window, launch it again as above, install the other variant, and touch
      nothing (not even the mouse): within about two
      minutes (a whole idle minute, then the next 60 s poll) it restarts by itself. `pgrep -f cairn-gui-tauri` shows a
      new pid. Record the minutes.
- [ ] **Someone typing at the lock.** Install the other variant, then at the lock press a key into the passphrase
      field every 30 s for three minutes: it never restarts under you.
- [ ] **The idle re-lock.** Install the other variant, sign in, open a chart, and leave it: one minute later the
      re-lock closes the chart, shows the lock, and the window restarts.
- [ ] **The node unreachable: no restart into an outage.** The window has just restarted and sits at its lock,
      untouched. Install the other variant at once, then stop the node's database within that first minute:
      `"$PGBIN/pg_ctl" -D "$MDATA" stop -m fast`. After a whole idle minute the next poll cannot read the stamp, so
      the window judges the install on the stamp it read last and says "This terminal cannot reach the node right
      now; the update installs once it can." It does not restart (`pgrep -f cairn-gui-tauri` shows the same pid) and
      closes nothing. Watch two more polls: the same. Press Update now: the same line, no restart. Then start it
      again, `"$PGBIN/pg_ctl" -D "$MDATA" -o "-p $MPORT" -l "$MDATA.log" start`, and time to the window's restart (a
      new pid). Budget **≤ 70 s**: the next poll after the database is back (≤ 60 s), its reopen (≤ 5 s) and the
      installed program's answer (≤ 5 s). Nobody is named on a freshly restarted window and the 10 s lock poll reads
      no database, so no other command's failed reopen can skip the poll's. Sign in: the window works.

**Measurement 5 — below the floor.** Raise the floor by hand (the service's exact check ignores these columns, so it
keeps running):

```bash
psql "$CONN" -c "UPDATE node_schema SET window_floor = 86, window_floor_reason = 'a test floor this runbook set'"
```

Keep the window open on a chart, and the `85` variant that is running also installed (nothing newer).

- [ ] Within 60 s a persistent alert: "This terminal needs its update: it does not show a test floor this runbook
      set. Finish what you are doing." with Update now. The open chart still reads, saves and signs.
- [ ] Open a DIFFERENT patient from the front door: "This terminal needs its update before it can open another
      chart." Register a fresh name: the same sentence, and `reqs` (section 38) shows no new request.
- [ ] Close the chart by hand: "No newer version is installed on this terminal yet — …"; the alert stays.
- [ ] **A front door below the floor waits** (no test reaches it).
      `install_at "$PROBE/86/cairn-gui-tauri" "$WIN_DIR/cairn-gui-tauri"`, and keep touching the front door for two
      minutes: the window does not restart.
      Press Update now: it restarts into generation 86, and no line shows.
- [ ] **A launch below the floor.** Quit it, `install_at "$PROBE/85a/cairn-gui-tauri" "$WIN_DIR/cairn-gui-tauri"`, and
      launch: refused, "This window is older than the node's database can show correctly: it does not show a test
      floor this runbook set. Install the window that matches the node."

Then put the floor back:
`psql "$CONN" -c "UPDATE node_schema SET window_floor = 85, window_floor_reason = 'this node''s update notices'"`.

**Measurement 6 — the behaviours the build could not test.**

- [ ] **A symlink-swap install never updates.** Quit the window. `mkdir -p "$WIN_DIR"/{v1,v2}`, copy `85a` into `v1`
      and `85b` into `v2`, `ln -sfn v1 "$WIN_DIR/current"`, and launch `"$WIN_DIR/current/cairn-gui-tauri"` (as above).
      Swap the link (`ln -sfn v2 "$WIN_DIR/current"`) and press Update now. Expected, on Linux: "No newer version is
      installed on this terminal yet — …" (Tauri resolves the link to `v1` once, when the window loads); on macOS:
      "This terminal cannot check which version is installed here; restart it once the update is installed." (a path
      through any link reads as no path at all). No restart either way. A site must install by replacing the file at
      a path with no symlink in it, never by swapping a link.
- [ ] **An unsupervised service that exits stays down.** `svc_stop`, then run the service in the foreground:
      `CAIRN_CONN="$SERVICE_CONN" "$NODE_DIR/cairn-node" --key "$NODE_KEY" terminal-service`. In another terminal,
      `psql "$CONN" -c "UPDATE node_schema SET schema_hash = NULL"`. Within 5 s it prints the "schema changed" line
      and `echo $?` reads `75`; nothing starts it again, and a Register press on the window says the terminal service
      did not answer. Restore the stamp by replaying it,
      `"$NODE_DIR/cairn-node" --conn "$CONN" provision-window-role --role cairn_window_login`, then `svc_start`.

**Measurement 7 — the heal's longest lock (~100 k events).** On a throwaway database, never `cairn_measure`. The
reproject benchmark, cut to 100 000 events, builds it and runs the same heal the upgrade runs
(`cairn_reproject('', …)`) as its step (2):

```bash
export PGHOST=127.0.0.1 PGPORT="$MPORT"    # the rig's cluster (cairn_pgx, and PGPASSWORD from section 0)
perl -pe 's/2004000/100000/g; s/2,004,000/100,000/g' scripts/bench-reproject.sh > scripts/.bench-100k.sh
bash scripts/.bench-100k.sh cairn_heal_probe; rm scripts/.bench-100k.sh
```

While its step (2) runs, in a second terminal:

```bash
psql -d cairn_heal_probe -c "SELECT l.relation::regclass, l.mode FROM pg_locks l JOIN pg_stat_activity a USING (pid) WHERE a.query LIKE '%cairn_reproject%' AND a.pid <> pg_backend_pid() AND l.locktype = 'relation' AND l.mode <> 'AccessShareLock' ORDER BY 1"
```

- [ ] Record the relations the heal holds stronger than `AccessShareLock`, and its `elapsed_ms` (the script prints it
      from `reproject_log`).
- [ ] Still during step (2), time a WRITE to an existing projection row: one more `dob` assertion for bench patient
      `…00a`, whose `dob` row the heal re-projects. The heal's upserts (`INSERT … ON CONFLICT DO UPDATE`) lock every row
      they touch, even one their `WHERE` leaves unchanged, and hold those row locks to the heal's end, so this write
      waits for the whole heal (a medication Stop or a demographics edit on a node would too); a read does not wait.

      ```bash
      psql -d cairn_heal_probe -c "\timing on" -c "INSERT INTO event_log (event_id, patient_id, event_type, schema_version, hlc_wall, hlc_counter, node_origin, signed_bytes, content_address, body, contributors, signer_key_id, plaintext_twin) VALUES (uuidv7(), '00000000-0000-7000-8000-00000000000a', 'demographic.field.asserted', 'bench-1', 1900000000000, 0, 'bench-node', 'heal-probe'::bytea, '\x1220'::bytea || digest('heal-probe'::bytea, 'sha256'), jsonb_build_object('field', 'dob', 'value', '1970-01-01', 'provenance', 'patient-reported'), '[]'::jsonb, 'bench-key', 'heal probe write')"
      ```

      Record its time. **Over 15 s is a finding** (design §4.6: the heal holds a clinical table past the cut-off):
      file it, never widen the budget. Then `dropdb cairn_heal_probe`.

**Measurement 8 — a remote terminal untouched at its lock learns of an upgrade (≤ 75 s).** Its connection runs only
through the service's gateway, so the service's exit on the new stamp drops it, and nothing at an untouched lock but
the update poll reopens it. The budget is derived from the code: the gateway's restart (≤ 5 s, Measurement 2), then
the window's first poll after the gateway is back (polls are 60 s apart, and one that falls inside the restart learns
nothing), that poll's reopen (up to 5 s; a reopen is never tried within 2 s of a failed one, which at an untouched
lock only the poll itself could have been: the 10 s lock poll reads no database, and the person menu's 60 s re-read
runs only while someone is named), and the installed program's answer (up to 5 s): 5 + 60 + 5 + 5 = 75 s. The
restart needs a stamp read just then, so a terminal that cannot reach the node says it and waits instead.
A second upgrade, 86 → 87, makes the window old only once it is already waiting at its lock.

On the terminal, copy the two windows from the node (`scp` from `$PROBE/86/` and `$PROBE/87/`), define `install_at`
as in the setup, install generation 86 at a link-free path (`$HOME/.cairn-measure/window/cairn-gui-tauri`), and
launch it from there as section 39 does, adding `--idle-lock-minutes 1`. Then install 87 at the same path, and
touch nothing on the terminal from here on.

- [ ] It opens at its lock with no update line (the database is at its generation, 86). Note its pid
      (`pgrep -f cairn-gui-tauri`).
- [ ] After at least a minute untouched, on the node:
      `install_at "$PROBE/87/cairn-node" "$NODE_DIR/cairn-node"` and
      `"$NODE_DIR/cairn-node" --conn "$CONN" provision-window-role --role cairn_window_login`. Start a stopwatch at
      the service's "schema changed" line.
- [ ] The terminal's window restarts by itself into generation 87: a new pid, its lock, and no update line. Record
      the seconds. Budget **≤ 75 s**. If it shows the calm line and does not restart, record that and what Update now
      then says (a "No newer version…" answer would mean it judged the program it launched from, not the one installed).

**Afterwards.** `git worktree remove --force /tmp/cairn-probe`, `rm -rf "$PROBE"`, and rebuild the rig per section 0
for any later section (the warning above).

**Results (fill in).**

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

**Where it is pinned.**
- **The floor and the stamp:** `cairn-event`'s `schema_generation` ledger tests;
  `crates/cairn-node/tests/schema_replay_gate.rs::the_floor_is_stamped_and_read_only_for_its_own_generation`;
  `src/window_floor_tests.rs` (`window_verdict_cases`, `install_fit_cases`).
- **The doors:** `tests/window_door_surface.rs` (the snapshot, the pure `door_drift`, and `raise_excuses`: a raise
  excuses only a snapshot whose `# generation N` predates it).
- **The replay:** `tests/replay_lock_timeout.rs` (a waiting change lets readers through and lands; the loader's
  connection keeps no `lock_timeout`; a failing file's text is `load_migration`'s) and `src/replay_wait_tests.rs`.
- **The service:** `tests/terminal_service_stamp.rs` and `terminal_service/run.rs`'s unit tests (the 5 s tick; an
  unread stamp stops the startup, never the loop).
- **The window:** `cairn-gui-tauri`'s `update_tests.rs` (the printed line, the flag read before clap, a hung program,
  the gate, mock) and `update_webview_tests.rs` (the copy, the restart's order and an act that did not settle well,
  the lock-screen idle period).

`TEMPLATE.md` carries a matching block (*An upgrade disturbs no one*).

## 41. A terminal follows its node: the signed window release (#909 slice C2, ADR-0112)

What changed: the owner takes one steward-signed release into the node (`cairn-node release-intake`), and a Linux
terminal fetches its window program from it through the pinned gateway, by itself. The window only carries the bytes
into `/var/lib/cairn-terminal/incoming/`; a root-owned installer (`cairn-terminal-install`, started by a systemd path
unit) re-verifies them against the terminal's **own** trust file, test-runs the new program as `cairn-window`, swaps it
in atomically keeping `.prev`, and writes `state/status.json`, which the window reads to show the calm line or the
refusal. Section 40's restart then takes the new program.

Paper counterpart: none; the slice moves program files, and no clinical workflow gains or loses a step
(`Paper-parity: not clinical-surface`). What a human owes here is the timing on real hardware and the on-screen
sentences. **This section needs two machines** on one wired LAN: the node (section 0's rig, with sections 38 and 39's
supervised service and gateway) and a **Raspberry Pi 4 or 5 running Raspberry Pi OS Lite 64-bit**, freshly imaged, as
the terminal. **Live only.** Nothing here has run on a Pi before: every unit, `install.sh`, the installer's drop to
`cairn-window` and the rename over a running program are first seen here.

**Budgets (the slice design's §7).**

| Figure | Start | Stop | Budget |
|---|---|---|---|
| Intake of one bundle | `release-intake` starts | it prints "Release N taken in …" | stated |
| LAN download of one program to the Pi | `artifact.bin` first grows | `complete` appears | stated (with its size) |
| The longest press delay during a download | the press | its outcome, minus the same press with no download | **≤ ~200 ms** |
| The installer's swap | the journal's start of `cairn-terminal-install.service` | "installed release N" | stated |
| Intake → the terminal's calm line | `release-intake` returns | "An update is waiting; …" on the Pi | stated (≤ two polls + download + swap, ~125 s on a LAN) |

**A figure outside its budget is the finding: file an issue, and never adjust the budget.** A press that reaches the 15
s cut-off during a download is a finding whatever the budget.

> [!WARNING]
> This rehearses the genesis ceremony with **throwaway keys** on a throwaway channel (`runbook-41`). The official
> ceremony ([#1182](https://github.com/cairn-ehr/cairn-ehr/issues/1182)) is the maintainer's, on an offline machine, and
> none of its keys may ever touch this rig. The section leaves release rows in the rig's database (see **Afterwards**).

**Setup: the node at generation 86.** As sections 0, 38 and 39. This build adds `db/086`, so rebuild `cairn-node` from
this checkout, re-run section 0's `provision-window-role` and section 38's `provision-terminal-service-role` with the
owner's connection, and `svc_stop; svc_start`, as section 39's setup does. Keep `NODE_FP` and `REMOTE_CONN` from section
39.

**Step 1 — the ceremony, rehearsed** (on the node's machine, standing in for the steward's offline one):

```bash
cd "$(git rev-parse --show-toplevel)"
cargo build --release -p cairn-release
export REL="${CARGO_TARGET_DIR:-$PWD/target}/release/cairn-release" STEWARD="$HOME/.cairn-measure/steward"
mkdir -p "$STEWARD" && cd "$STEWARD"
export CAIRN_RELEASE_PASSPHRASE='runbook 41 rehearsal only'
ROOT_PUB=$("$REL" keygen --out root.key)
REL_PUB=$("$REL" keygen --out release.key)
"$REL" genesis --channel runbook-41 --root-signer "$ROOT_PUB" --root-threshold 1 \
  --release-signer "$REL_PUB" --release-threshold 1 --key root.key --out root.cbor
shasum -a 256 root.cbor     # Linux: sha256sum
```

- [ ] Each `keygen` printed 64 hex digits (the public key) on stdout and "RECOVERY CODE (shown once; write it on paper
      and store it apart): …" on stderr. Write both codes on paper. Time the whole step, keygen to fingerprint.
- [ ] `"$REL" keygen --out root.key` again: "… already exists; refusing to overwrite a key", and `root.key` is
      unchanged.
- [ ] **The second channel.** Publish the SHA-256 somewhere other than the file's own route (read it out by phone, or
      write it on paper), as the steward will publish the official one. It is compared on the Pi in Step 3.

**Step 2 — three releases from CI, two bundles.** Run `.github/workflows/release-build.yml` three times on this commit,
with `release_version` **1**, **2** and **3** (a manual run once the workflow is on `main`, or a `release-<N>` tag), and
download each run's artifact into `$STEWARD/r1`, `r2`, `r3`
(`gh run download <run id> -n cairn-window-release-<N>-aarch64 --dir r<N>`). Then, in `$STEWARD`:

```bash
for n in 1 2 3; do cat r$n/window.json; (cd r$n && sha256sum -c SHA256SUMS || shasum -a 256 -c SHA256SUMS); done
for n in 2 3; do "$REL" bundle --history root.cbor --key release.key --artifact r$n/cairn-window \
  --sidecar r$n/window.json --release-version $n --out bundle-$n.cbor; done
```

- [ ] Each `window.json` names its own `release_version`, the same `generation_line` (one commit, one schema) and
      `"platform":"debian-13"`. That generation line equals the node's: in this checkout,
      `cargo run --release --manifest-path cairn-gui/Cargo.toml -p cairn-gui-tauri -- --print-schema-generation` prints
      the same line. Every checksum is `OK`. The workflow's log shows no signing step and no secret.

**Step 3 — the terminal's genesis: the first hand install** (on the Pi). Copy `r1/`, `root.cbor` and this checkout's
`packaging/terminal/` to the Pi; `chmod +x r1/cairn-window r1/cairn-terminal-install`.

- [ ] `. /etc/os-release && echo "$ID-$VERSION_ID"` prints the platform every `window.json` names. Another value is a
      finding: every offer would then be filtered out and the terminal would never fetch.
- [ ] **A terminal is remote by definition.** With no connection and no fingerprint, the script refuses before touching
      anything: "a first install needs both --conn and --node-fingerprint (a terminal reaches its node remotely)". With
      only `--node-fingerprint`: "give both --conn and --node-fingerprint, or neither (on a re-run)".

```bash
sudo ./packaging/terminal/install.sh --window r1/cairn-window --installer r1/cairn-terminal-install --trust root.cbor
```

- [ ] **A wrong trust file stops the install** (ruling R29). Once, before the real install: `head -c 200 /dev/urandom >
      junk.cbor`, then the second command below with `--trust junk.cbor`. It ends with "install.sh: the installer did
      not report idle in /var/lib/cairn-terminal/state/status.json. If it says a fault on the terminal itself, the trust
      file /etc/cairn/channel-root.cbor …", never "Installed.", and `status.json` reads `"state": "refused"`. Then
      remove the junk by hand (`sudo rm /etc/cairn/channel-root.cbor /var/lib/cairn-terminal/state/status.json`): the
      script never replaces a different trust file.

```bash
export CAIRN_WINDOW_CONN="$REMOTE_CONN"     # section 39's, naming the node's address and the gateway's port
sudo -E ./packaging/terminal/install.sh --window r1/cairn-window --installer r1/cairn-terminal-install \
  --trust root.cbor --node-fingerprint <NODE_FP, typed>
```

- [ ] It ends with "Trust file SHA-256 (compare with the second channel before use):" and a sum **equal to Step 1's**,
      then "Installed. Reboot to start the kiosk." Record the match. Earlier it said "install.sh: recorded the installed
      window as release 1." (ruling R29: the installer's "newer" gate starts at the program in place), and
      `sudo cat /var/lib/cairn-terminal/state/installed_release` prints `1`.
- [ ] `stat -c '%U:%G %a %n' /var/lib/cairn-terminal/incoming /var/lib/cairn-terminal/state /etc/cairn/window.env` reads
      `root:cairn-window 2770`, `root:root 755` and `root:cairn-window 640`. `sysctl fs.protected_hardlinks` reads `1`.
- [ ] Reboot. The kiosk starts `cage` and the window on the screen; `ps -o user=,args= -C cage` names `cairn-window`,
      never root. The first launch is not yet admitted: its refusal, also in `journalctl -u cairn-window-kiosk`, names
      the terminal's fingerprint (`TERM_FP`). On the node,
      `"$CAIRN_NODE_BIN" --conn "$CONN" admit-terminal <TERM_FP> --label "pi"`. Within the kiosk's restarts (3 s apart)
      the window opens on its lock; sign in; it works as section 39's terminal.
- [ ] **The first status file.** The window fetches nothing until `state/status.json` exists, so `install.sh`'s last
      step started the installer once (with nothing staged it writes only the status), and would have stopped with "the
      installer did not report idle in /var/lib/cairn-terminal/state/status.json. …" otherwise.
      `cat /var/lib/cairn-terminal/state/status.json` reads `"state": "idle"`, `"installed_release": 1`,
      `"pinned_root_version": 1`, and `journalctl -u cairn-terminal-install` shows that one run.

**Measurement 1 — intake (node).** First the node's refusals that need no channel yet:

- [ ] `"$CAIRN_NODE_BIN" --conn "$CONN" release-intake "$STEWARD/bundle-2.cbor"` (no genesis): "No release channel is
      set up on this node yet, so it accepts no update. Whoever set it up must install the channel's first trust file."
- [ ] `head -c 1000 "$STEWARD/bundle-2.cbor" > "$STEWARD/damaged.cbor"`, and take that in: "This update file is damaged
      or is not a Cairn update; fetch it again."

On the Pi, stop the installer so that what the window stages waits for you
(`sudo systemctl stop cairn-terminal-install.path`), and start the download log of Measurement 2. Then:

```bash
time "$CAIRN_NODE_BIN" --conn "$CONN" release-intake "$STEWARD/bundle-2.cbor" --genesis-root "$STEWARD/root.cbor"
"$CAIRN_NODE_BIN" --conn "$CONN" release-status
```

- [ ] It prints "Release 2 taken in (1 file); terminals can now fetch it." Record `real`. `release-status` prints
      "Release channel: runbook-41 (trust file version 1)." and "Newest release held: 2.".
- [ ] Again with the same `--genesis-root` (the file the node holds, given again, is accepted: ruling R30), and again
      without it: both say "This node already has release 2; the update offered is release 2, which is not newer." A
      different first file is refused in Measurement 7.

**Measurement 2 — the LAN download, and one chunk's hold** (on the Pi, started before the intake above):

```bash
f=/var/lib/cairn-terminal/incoming
while :; do printf '%s %s %s\n' "$(date +%s.%N)" "$(stat -c %s "$f/artifact.bin" 2>/dev/null || echo -)" \
  "$([ -e "$f/complete" ] && echo complete)"; sleep 0.02; done > /tmp/dl.log
```

- [ ] Within about a minute of the intake (the window's next poll) the update line says "This terminal is fetching its
      update from the node." and `incoming/` fills: `meta.cbor`, `artifact.bin`, then `complete`, holding `2`. Stop the
      log (Ctrl-C). Record the time from the first line where `artifact.bin` is non-empty to the first `complete`, and
      the file's size (`stat -c %s "$f/artifact.bin"`).
- [ ] The longest gap between two successive sizes, an upper bound on how long one chunk holds the window's one
      connection (below). Record it; over 0.2 s is a finding.

```bash
awk '$2 != "-" && $2 != last { if (t) { d = $1 - t; if (d > m) m = d }; t = $1; last = $2 } END { print m }' /tmp/dl.log
```

- [ ] Keep a copy for Measurement 6: `sudo cp -a "$f" /root/staged-2`.

**Measurement 3 — a press during a download (≤ ~200 ms).** The window waits while anything is at `incoming/complete`,
and fetches one release at most three times a session. To make it fetch again, empty the folder:
`sudo sh -c 'rm -f /var/lib/cairn-terminal/incoming/*'`; the next poll fetches it afresh. After three fetches it gives
the release up until it restarts: `sudo systemctl restart cairn-window-kiosk`, sign in again.

- [ ] **Baseline:** ten presses with no download, from a press on a front-door row to the chart's identity header, timed
      from a screen recording read frame by frame (a phone at 60 fps, filming the screen, will do). Record the median.
- [ ] **During a download:** the same press, as many times as each fetch allows, over at least three fetches, ten
      presses or more. Record the slowest. The budget is the slowest minus the baseline median. A press waits behind at
      most one chunk (256 KiB) by design; one that waits longer, or one cut off at 15 s, is a finding.

**Measurement 4 — the first follow: NoChannel, then the swap.** With release 2 staged and the installer stopped, take
the terminal's trust file away, so that it has no pin at all (it has accepted no release yet, so it holds no
`roots.cbor`):

```bash
sudo mv /etc/cairn/channel-root.cbor /root/
sudo systemctl start cairn-terminal-install.path
```

- [ ] Within a minute the update line says "This terminal did not install the update: No release channel is set up on
      this terminal yet, so it accepts no update. Whoever set it up must install the channel's first trust file."
      `status.json` reads `"state": "refused"`, `"refused_release": null`, and `incoming/` is empty. The program is
      still release 1: `/opt/cairn/bin/cairn-window --print-release-version` prints `1`.

Put the trust file back (`sudo mv /root/channel-root.cbor /etc/cairn/`). In a second shell, watch who runs the new
program while the installer checks it: `while :; do ps -eo user:16,args | grep '[c]airn-window.new'; done`. The window
fetches release 2 again on a later poll (if it has fetched it three times already, restart the kiosk), and the
installer, started by the path unit, installs it.

- [ ] `journalctl -u cairn-terminal-install -o short-precise -n 20`: record the seconds from the service's start to
      "installed release 2". That is the swap time.
- [ ] Every line the `ps` loop printed names `cairn-window`, never `root`. (It may print nothing: the check takes well
      under a second. Run the loop through Measurement 5 too.)
- [ ] `ls -l /opt/cairn/bin/`: `cairn-window` and `cairn-window.prev`, both `root root` mode 755, no `.new`.
      `/opt/cairn/bin/cairn-window --print-release-version` prints `2`; `/opt/cairn/bin/cairn-window.prev` prints `1`.
      `sudo cat /var/lib/cairn-terminal/state/installed_release` prints `2`; `status.json` reads `"state": "installed"`,
      `"installed_release": 2`, `"pinned_root_version": 1`; `incoming/` is empty.
- [ ] **The restart into it (section 40's path on a real Linux terminal).** Within 60 s the window shows "An update is
      waiting; it installs when this terminal is next idle." and Update now. Press Update now: the window restarts (if
      `cage` exits with it, the kiosk unit starts it again 3 s later) into release 2, and the calm line is gone. "No
      newer version is installed on this terminal yet — …" instead is a finding: the window asked about the old program,
      not the file now at its path. Record what happened.

**Measurement 5 — intake to the calm line, end to end.** The installer running and the window at release 2, idle:

- [ ] On the node, `"$CAIRN_NODE_BIN" --conn "$CONN" release-intake "$STEWARD/bundle-3.cbor"` (no genesis now). Start a
      stopwatch when it returns; stop it when the Pi shows "An update is waiting; it installs when this terminal is next
      idle.". Record the seconds. Then let the terminal sit untouched at its lock: it restarts into release 3 by itself
      (section 40's idle restart).

**Measurement 6 — the refusals on screen.** Each refusal is said on the update line as "This terminal did not install
the update: <its sentence>" within a minute of the installer's run. For each one, stop the installer
(`sudo systemctl stop cairn-terminal-install.path`), wait until `incoming/complete` exists, do what the row says, start
the installer again, read the screen and `status.json`, then stop it again before the window's next fetch is installed.
Release 4 (below) never installs, so it can be fetched for every row; restart the kiosk after every third fetch of it.

```bash
sed 's/"release_version":3/"release_version":4/' r3/window.json > w4.json
"$REL" bundle --history root.cbor --key release.key --artifact r3/cairn-window --sidecar w4.json \
  --release-version 4 --out bundle-4.cbor
```

- [ ] **Not newer** (before release 4 is taken in): with the installer stopped and `incoming/` empty, copy
      `/root/staged-2`'s `meta.cbor` and `artifact.bin` into it, then its `complete` LAST. "This terminal already has
      release 3; the update offered is release 2, which is not newer." `status.json`'s `"refused_release": 2`.

Now take release 4 in on the node (`release-intake "$STEWARD/bundle-4.cbor"`), the installer still stopped.

- [ ] **A damaged program:** `echo x | sudo tee -a /var/lib/cairn-terminal/incoming/artifact.bin`. "A file in this
      update is not the file its signed list names. Do not install it; fetch the update again."
- [ ] **A damaged list:** `echo junk | sudo tee /var/lib/cairn-terminal/incoming/meta.cbor`. "This update file is
      damaged or is not a Cairn update; fetch it again."
- [ ] **Too large:** `sudo truncate -s 70M /var/lib/cairn-terminal/incoming/artifact.bin`. "The update file is larger
      than any Cairn program; it was not installed."
- [ ] **A damaged pin (the terminal's own fault):** `sudo cp -a /var/lib/cairn-terminal/state/roots.cbor /root/` and
      `echo junk | sudo tee /var/lib/cairn-terminal/state/roots.cbor`. "This terminal could not install the update
      because of a fault on the terminal itself; the program in place keeps running. Tell whoever looks after this
      terminal." That sentence on screen is the evidence: it is neither `WontStart`'s nor an install (a fall back to the
      genesis file would also leave release 3 in place, so the release alone proves nothing). Put `roots.cbor` back.
- [ ] **A bad `--run-as` (the terminal's own fault):** `sudo systemctl edit cairn-terminal-install.service` with
      `[Service]`, `ExecStart=`, `ExecStart=/opt/cairn/bin/cairn-terminal-install --run-as root`. The same "fault on the
      terminal itself" sentence; `incoming/` is cleared, and `systemctl is-failed cairn-terminal-install.path` does not
      say `failed`: the unit did not loop. `sudo systemctl revert cairn-terminal-install.service`.
- [ ] Each of the five rows above leaves `"refused_release": null`, and the window fetches release 4 again on a later
      poll (each is something a fresh fetch, or a fix on the terminal, can cure).
- [ ] **Will not start:** restart the kiosk, start the installer, and leave both running. Release 4's program prints
      release 3, not the 4 its manifest names: "The new program does not start on this terminal; the one in place keeps
      running. Tell whoever looks after the node." The program stays release 3 and no `.new` is left. The window fetches
      release 4 three times this session (three "refused:" lines in `journalctl -u cairn-terminal-install`), then no
      more until it restarts.

The verifier's other refusals cannot be reached with the steward's tool, which verifies what it writes; their sentences
are pinned by `cairn-release`'s `refusal_tests.rs::every_refusal_speaks_plainly`, and each case by its test: `ChainGap`
(`verify_tests.rs::a_missing_version_is_a_chain_gap`), `RootSignaturesShort` (`a_rotation_needs_the_previous_signers`),
`ReleaseSignaturesShort` (`verify_release_tests.rs::a_rotated_out_release_key_is_refused_once_seen`), and
`NoProgramForThisTerminal` (`cairn-terminal-install`'s `decide_tests.rs::a_platform_mismatch_names_this_terminal`; the
node's offer door never offers another platform's program).

**Measurement 7 — the node's channel refusals and the fork freeze** (on the node; run it last, it freezes updates):

```bash
"$REL" genesis --channel runbook-41-other --root-signer "$ROOT_PUB" --root-threshold 1 \
  --release-signer "$REL_PUB" --release-threshold 1 --key root.key --out other.cbor
"$REL" bundle --history other.cbor --key release.key --artifact r3/cairn-window --sidecar w4.json \
  --release-version 4 --out other-4.cbor
for v in a b; do "$REL" rotate --history root.cbor --root-signer "$ROOT_PUB" --root-threshold 1 \
  --release-signer "$REL_PUB" $([ $v = b ] && echo --release-signer "$ROOT_PUB") --release-threshold 1 \
  --key root.key --out v2$v.cbor; done
for n in 5 6; do sed "s/\"release_version\":3/\"release_version\":$n/" r3/window.json > w$n.json; done
"$REL" bundle --history root.cbor --history v2a.cbor --key release.key --artifact r3/cairn-window --sidecar w5.json \
  --release-version 5 --out bundle-5.cbor
"$REL" bundle --history root.cbor --history v2b.cbor --key release.key --artifact r3/cairn-window --sidecar w6.json \
  --release-version 6 --out bundle-6.cbor
```

- [ ] `release-intake other-4.cbor`: "This update is from channel "runbook-41-other", but this node follows
      "runbook-41"." `release-intake other-4.cbor --genesis-root other.cbor`: "This node already holds a release
      channel's trust file, so it will not take a different first one."
- [ ] Stop the Pi's installer first (release 5 does not start either). `release-intake bundle-5.cbor` is taken in, and
      `release-status` now says trust file version 2.
- [ ] `release-intake bundle-6.cbor`: "Two different trust files both claim version 2. Updates are stopped on this node
      until the Cairn project resolves it; nothing that runs is affected." `release-status` ends with "Updates are
      stopped: Two different trust files …". As the window's login, the offer door is silent and the chunk door refuses:
      `psql "$WINDOW_CONN" -c "SELECT count(*) FROM cairn_release_offer('linux', 'aarch64', 'debian-13')"` reads `0`,
      and `psql "$WINDOW_CONN" -c "SELECT cairn_release_chunk('\x00'::bytea, 0, 1)"` fails with "release updates are
      stopped while an incident is open". The Pi keeps running release 3 and fetches nothing.
- [ ] There is no verb that resolves an incident (ADR-0112's limits). As the owner:
      `psql "$CONN" -c "UPDATE release_incident SET resolved_at = now() WHERE resolved_at IS NULL"`; the offer door
      answers again.

**Afterwards.** On the node, as the owner, empty the release store so that a later section starts without a channel.
Keep `$STEWARD` only as long as the rig: its keys are throwaway, and never a release key.

```bash
psql "$CONN" -c "DELETE FROM release_artifact; DELETE FROM release_bundle; DELETE FROM release_root; DELETE FROM release_incident"
```

**Results (fill in).**

| Figure | n | median | slowest | Budget | Inside? |
|---|---|---|---|---|---|
| The rehearsed ceremony, keygen to fingerprint (minutes, context) | 1 | | | — | |
| Intake of one bundle (`real`), size: ___ MB | 3 | | | stated | |
| LAN download of one program to the Pi, size: ___ MB | ≥ 3 | | | stated | |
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

**Where it is pinned.**
- **The signatures and the documents:** `cairn-event`'s `release_sig.rs` tests; `cairn-release`'s `docs_tests.rs` (byte
  strings, strict decode, no official root), `verify_tests.rs` and `verify_release_tests.rs` (the chain, the fork, the
  gap, distinct signers, weak keys, the newest root's release set), `refusal_tests.rs` (the copy, a sanitised channel
  name), `steward_tests.rs` and `tests/cli.rs`.
- **The node:** `crates/cairn-node/tests/release_store_doors.rs` (window kind only, the cap, the incident freeze on both
  doors) and `tests/release_intake.rs` (all or nothing, a different genesis refused and the same one accepted, the fork
  incident, pruning by entry, stored roots re-verified).
- **The window:** `cairn-gui-tauri`'s `update_tests.rs` (the release flag before clap), `release_fetch_tests.rs` (`due`
  and its lowest `idx`, any `complete` waits, three fetches, `complete` last) and the DB-gated
  `release_fetch_db_tests.rs` (`a_press_waits_at_most_one_chunk`; CI runs it too, #905);
  `crates/cairn-node/src/window_floor_tests.rs` (`a_same_schema_higher_release_fits`, `a_lower_release_is_same`).
- **The installer:** `cairn-terminal-install`'s `decide_tests.rs`, `run_tests.rs` (the swap and `.prev`, a program that
  will not start, a half-staged folder, a fork until a human clears it, the terminal's own faults, a forged release that
  cannot lock out the genuine one, a bad trust file with nothing staged, a `--run-as` user in group 0) and
  `tests/packaging.rs` (the units, the modes, no secret in the workflow, the recorded release, the idle requirement).
  The privilege drop itself is untested: the tests cannot drop from root.

`TEMPLATE.md` carries a matching block (*A terminal follows its node*).

## 42. A training patient at the window: the band, the marks, the separate act (#1219, ADR-0115)

**What this section is for.** A synthetic (training) patient must be impossible to mistake for a real
person at the window, and registering one must take a deliberate act. This is also the measurement the
slice's paper-parity benchmark owes: the paper counterpart is a blank chart stamped TRAINING on its
cover. **Not yet run by a human; every box below is open.**

Needs a node at generation 90 with its terminal service running, and a window built from the same
commit.

- [ ] On the front door, **Register a training patient instead…** stands above the registration
      form. Pressing it shows the band `SYNTHETIC PATIENT — not a real person. This form now
      registers a training patient…` above the form, and the Register button reads `Register
      training patient`. Nothing was registered by pressing it.
- [ ] **Back to registering a real patient** takes the band down and the button reads `Register new
      patient` again. A search shown before the switch is gone in both directions: Register searches
      again first.
- [ ] As the training form: type a name, press Register (the search shows), press it again. The
      chart opens with the band `SYNTHETIC PATIENT — not a real person` above the name. There is no
      way to dismiss it. Time from the first key to the open chart: ____ s; the same registration as a
      real patient: ____ s. Budget: no measurable difference.
- [ ] Leave the chart. The front door is the ordinary form again (no band), without being asked.
- [ ] Search for the training patient by name. Its row reads `[SYNTHETIC] <name>`; a real patient
      of a similar name beside it carries no mark. At the narrowest supported window width the mark
      is fully visible and the row wraps or scrolls, never cut.
- [ ] Open a real patient's chart: no band, and no empty space where one would be.
- [ ] Open the training patient, press **Same person as…**, and try to link it to the real patient.
      It is refused, and the words say an attestation does not help.
- [ ] On the node: `cairn-node medication-list --patient <training chart>` begins `SYNTHETIC patient:
      not a real person.`
- [ ] With a window built BEFORE generation 90 against this node: it is told to take its update and
      opens no further chart.
- [ ] Time to recognise a training chart from a cold look at the open chart: ____ s. Budget: under
      1 s, with no click.

## 43. Move a misfiled note to the correct patient, and the marks on both charts (reattribution slice 5a, ADR-0123)

**Where the marks are now.** Since slice 5c-1 (ADR-0126) no mark of a move is in or beside the notes. They are in the
panel behind the small light at the right-hand corner of the patient's name (**the light** below; section 47 measures
it). Only the tag *may be another patient's* is left on a note.

**What replaced the row.** Since slice 5c-2 (ADR-0127) the row that opened under a note is the **move sheet**, above the
tabs. This section's Measurement 1 to 3 still hold for one note, read with these differences: the button under the note
opens the sheet with that note ticked; *Sign and move 1* takes the place of *Move*, and is down until a patient is picked;
*Another patient* is unchanged; the sentence on readers is *Everyone who can read the other chart will be able to read
these.*; the outcome reads *Moved 1 entry.* or *Not moved yet: 1 entry waits for a second person's signature:* and stands
above the tabs. Section 48 measures the sheet with several entries.

**What this section is for.** A note signed into the wrong patient's chart is moved to the right one from the
window, in one act, and both charts say so. This is the measurement the slice's paper-parity benchmark owes. Paper
counterpart: the sheet is taken out of the wrong folder, filed in the right one, and a slip is left where it was
(*removed to another chart*, date, initials). Paper *N* = 3 (pull, file, leave the slip) → forced *M* = 1 (one
attested event; the slip and the mark are derived) → window *K* = 1 (*Move to the correct patient*: pick, sign,
press). When a second person is needed, paper has the same extra act. **Live only**: a `--mock` window holds no notes
and refuses every move ("fixture mode…"). **Not yet run by a human; every box below is open.**

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Move your own misfiled note, destination in the recent list, reason untyped, credential included | the press on *Move to the correct patient* | the note seen on the right chart (after *Open {name}*) | **≤ 10 s** |
| The same, destination found by *Another patient* | the same press | the same | stated (a finding if it is far over 10 s) |
| See on the wrong chart that a note left | — | — | **1 press** (the light; 0 before slice 5c-1, by the maintainer's ruling) |

The window writes no timing row for this gesture (db/044's `gesture_kind` admits none, #1297): the stopwatch is the
only figure. **A figure outside its budget, or an `M > N`, is the finding — file an issue; never adjust the budget.**

**Setup.** Section 19's setup (`nurse-a` and `dr-b` enrolled from the window), on a node at generation 98 with a window
built from the same commit. Register two patients, *A* and *B*, with different names. Launch as section 3.

The countersign in Measurement 3 runs at the CLI, which needs ONE person who is both a vault member (the
countersigner right is granted to a staff ID, and the door reads it by the signer's key in `vault_member`) and the
holder of a key FILE (`--attester-key` must be an enrolled human's key file; a window-enrolled member's key is sealed
in the vault and has no file). No verb makes such a person, so on this **throwaway database only** enrol `rec-c` with
a key file, give that same actor and key a vault row by hand (its sealed seed a placeholder: `rec-c` can never sign
in at the window, which this section does not need), then grant the right (a superuser cannot hold it):

```bash
cairn-node --conn "$CONN" --key /tmp/rec-c.key enroll-human --handle rec-c --insecure-plaintext
psql "$CONN" -c "INSERT INTO vault_member (staff_id, display_name, role, actor_id, signing_key_id, sealed, contact_email, enrolled_by)
  SELECT 'rec-c', 'Rec C', 'clinician', actor_id, signing_key_id, '\x00', 'rec-c@x', 'console'
    FROM actor_event WHERE op = 'enroll' AND pinned ->> 'handle' = 'rec-c'"
cnode countersigner-set --staff-id rec-c --grant
```

**Measurement 1 — move your own note (≤ 10 s).** Five runs. Before each: open chart *B*, then chart *A*, and as
`dr-b` sign a short note on *A* (*New note*, `chest pain, ECG normal`, *Sign note*). The note is now on the wrong
chart, and *B* is in this sitting's charts.

- [ ] Under the note, *Move to the correct patient*. The row opens with *B*'s person row ("{name} — {age} — identity
      {trust} — opened here HH:MM") and NO radio checked; the reason reads *Filed in the wrong chart*; the hint *This
      reason is shown on both charts. Do not name the patient.*; and *Everyone who can read the other chart will be
      able to read this note.* *A* itself is not listed.
- [ ] Press *Move* with nothing picked: nothing happens, no dialog.
- [ ] Pick *B*, type the strip's Staff ID and passphrase, press *Move*. Record the time from the press on *Move to
      the correct patient* until *B* is open and its notes show the note (budget ≤ 10 s): ____ s ×5.
- [ ] On *A*, before opening *B*: the note is gone. The light stays as it was (a finished move asks for nothing).
      Press it: under *What moved*, *A note was moved to another patient's chart by {dr-b's name}, recorded here
      {time}.*, then *Why: Filed in the wrong chart* and *Move:* a move id. Nothing on *A* names *B*'s patient, except
      *Moved.* and *Open {B's name}* in the outcome line until the next read of the notes.
- [ ] Press *Open {B's name}*. On *B* the note reads like any other, with no mark and no tag. The light's panel says,
      under *What moved*, *A note was moved here from another patient's chart by {dr-b's name}, recorded here {time}.*
      and *Why: Filed in the wrong chart*. Nothing on *B* names *A*'s patient.
- [ ] Re-open *A*: the panel still lists the move; the outcome line and *Open …* are gone.

**Measurement 2 — with a search.** Leave *B* out of the sitting (let the idle re-lock run, or name a different
person at who's here, which empties the list), then sign a note on *A* as in Measurement 1.

- [ ] The row says *No other chart was opened at this terminal in this sitting. Search for the patient.*
- [ ] Type *B*'s surname under *Another patient*, press Enter, pick *B*'s row, sign, *Move*: ____ s from the press on
      *Move to the correct patient* to the note seen on *B*. A row for *A*'s own record is never offered.

**Measurement 3 — a move that waits.** As `nurse-a`, sign a note on *A*; then as `dr-b` move it to *B* (another
person's note needs a second signature).

- [ ] The outcome reads *Not moved yet: it needs a second person's signature.* with the floor's reasons beneath,
      each after *Why:* (they name parts by event id, #1296). No *Open …* is offered.
- [ ] On *A* the note is still there, tagged *may be another patient's*, and offers no *Move to the correct patient*.
      The light is red, 1. Press the tag: the panel opens at *A note is waiting for a second signature before it moves
      to another patient's chart. Filed by {dr-b's name}, recorded here {time}.*, with *Withdraw the move*.
- [ ] Open *B*: the light is amber, 1; its panel says *A note is waiting to be moved here from another patient's
      chart. Filed by …* and where a countersigner finds it, with no *Why:* and no button.
- [ ] Back on *A*, *Withdraw the move* in the panel, with `dr-b`'s strip: *The move was withdrawn. A note stays on
      this chart.*; the tag is gone, the note offers *Move to the correct patient* again and *B*'s light is as it was
      before the move.
- [ ] File the move again, then at the console (the move's id is also in the light's panel, after *Move:*):
      `cnode reattribution-pending` prints the waiting move's id first on its line; then
      `cnode reattribution-countersign --move <that id> --attester-key /tmp/rec-c.key`. Re-read *A* and *B*: *What
      moved* on each says who countersigned it (the tray of section 44 does the same from the window).
- [ ] At a second terminal (or a second window on another terminal id), as `nurse-a`, start *Add to this note* on a note
      of *A*, type a few words, wait two seconds (a save that works says nothing), and leave the draft unsigned. At the
      first, *Move to the correct patient* on that note is refused in the floor's words (*someone is still adding to
      this note; it can be moved once that addition is signed or discarded*). Discard the draft at the second; the move
      goes through.

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] Tab reaches *Move to the correct patient*, and VoiceOver reads it as "Move to the correct patient: {the note's
      time}" and as collapsed; Space opens the row and it reads as expanded.
- [ ] Tab then walks the row in order: the destination radios, *Another patient* and *Search*, the reason (read with
      its hint), *Move* (read as "Move: {the note's time}").
- [ ] A refusal that keeps the row (pick *B* and empty the reason, then *Move*) is read once, and focus is on it;
      Tab from it continues through the row.
- [ ] After a move, the outcome line is read once (it is both the live region's text and focused: if it is read
      twice, add that to #1299), then *Open {name}* is reachable by Tab.
- [ ] The light, its panel and *Withdraw the move* are section 47's.
- [ ] No dialog appears at any point.

**Chromium and WebKit.** The window is WebKit (Tauri on macOS). Compare each step above with the headless walks
(below), and note any difference, especially focus after a refusal and after an outcome.

**What could not be run here.** Every stopwatch figure and the VoiceOver pass need the real window. The doors, the
marks read and the open-addition refusal were run against throwaway databases by the slice's DB-gated tests, and the
window's commands by `cairn-gui-tauri`'s DB-gated tests (CI runs those too, #905). The row, the marks, a reason
holding a newline or markup or 4 000 characters, *Open …* and the outcome's clearing on the next read were walked
headlessly in Chromium and WebKit (Playwright, against a stubbed `invoke`; slice 5a, Task 6); the real Tauri window,
its argument casing and VoiceOver were not seen. `TEMPLATE.md` carries a matching block (*Move a misfiled note*).

## 44. Countersign a waiting move from the tray (reattribution slice 5b-1, ADR-0124)

**What this section is for.** A move waiting for a second signature is countersigned or declined at the window,
from a tray at the front door, after the countersigner has read what moves and both patients. This is the
measurement the slice's paper-parity benchmark owes. Paper counterpart: a records officer handed a refiling slip
checks the sheet against the two folder labels and initials the slip, or hands it back. Paper *N* = 2 (compare,
initial) → forced *M* = 1 (one signed countersign or withdraw event) → window *K* = 2 (open the row, press with the
strip signed). Opening the row is the paper "compare"; nothing in it is a confirmation. **Live only**: a `--mock`
window has no waiting moves, so the tray stays hidden. **Not yet run by a human; every box below is open.**

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Countersign a waiting note move, the strip already holding the countersigner's ID, nothing to type | the click that opens the tray | the outcome *Countersigned. It now reads on the "To" chart.* | **≤ 15 s** |
| Decline a waiting move | the same click | *Declined. The move was withdrawn.* (slice 5b-2 shortened it, §45) | stated (a finding if it is far over 15 s) |
| Grant the countersigner right from the superuser panel | the press on *Countersigner: Grant* | the outcome *{staff id} may now countersign moves to another patient's chart.* | stated |

The window writes no timing row for these gestures (db/044's `gesture_kind` admits none, #1297): the stopwatch is the
only figure. **A figure outside its budget, or an `M > N`, is the finding — file an issue; never adjust the budget.**

**Setup.** Section 43's setup (`boss`, `nurse-a` and `dr-b` enrolled from the window; patients *A* and *B*; `rec-c` with
a key file, for the CLI medication move below), on a node at generation 98 with a window built from the same commit.
Also enrol `cs-d` (a senior clinician) from the window as section 17 does, so `cs-d` has a passphrase. Register *B* with
a date of birth and sex at birth (section 8) and leave *A*'s unrecorded, so the tray shows both forms. Launch as section
3 with `--key-hold-seconds 900`, so `cs-d`'s key can be held by the strip.

**Measurement 1 — the toggle.** As `boss` in the signer strip, open *Superuser: enrollers and keys*.

- [ ] The heading reads *Who may enrol staff, and who may countersign moves to another chart*. Each clinical member's
      row has *Countersigner: Grant*; `boss`'s own row (a superuser) has no countersigner button.
- [ ] Press *Countersigner: Grant* on `cs-d`'s row: ____ s to *cs-d may now countersign moves to another patient's
      chart.*; the button now reads *Countersigner: Withdraw*. Press it, see *…may no longer…*, then grant again.
- [ ] `cnode countersigner-list` agrees (`cs-d` holds it).

**Measurement 2 — countersign a waiting note move (≤ 15 s).** Five runs. Before each: as `nurse-a` sign a short note
on *A*; as `dr-b` move it to *B* (*Move to the correct patient*), which waits (another person's note). Close the
chart. Put `cs-d` in the signer strip with the key held (section 19's `--key-hold-seconds`), so that nothing is
typed during the measurement; if the window asks for the passphrase at the press, type it, include it in the figure
and say so in the notes.

- [ ] At the front door, below the possible-duplicate tray: *Moves waiting for a second signature (1)*, closed.
- [ ] Open it. The row reads *A note · moved by {dr-b's name} · recorded here {time}*, closed, with no button on it.
- [ ] Open the row. *From:* and *To:* each show the name, *Born:*, *Age:*, *Sex at birth:* and *Open*; *A*'s born and
      sex read *not recorded*; then *Basis: Filed in the wrong chart*, *Why:* and the reason, then the note's text
      with its time and *signed by …* byline, then *Countersign* and *Decline*.
- [ ] Press *Countersign*. Record the time from the click that opened the tray until *Countersigned. It now reads on the
      "To" chart.* (budget ≤ 15 s): ____ s ×5. The tray hides (nothing else waits); the outcome stays, and since slice
      5c-3 *To:* with *B*'s identity line and *Open* stands under it.
- [ ] Open *B*: the note reads there. Open *A*: the note is gone, and the light's panel lists it under *What moved*.

**Measurement 3 — decline, and the refusals.**

- [ ] File a waiting move as in Measurement 2. As `cs-d`, open its row and press *Decline*: *Declined. The move was
      withdrawn.* (slice 5b-2 shortened it, §45); the note is still on *A* and offers *Move to the correct
      patient*.
- [ ] File another. Put `dr-b` (the mover) in the strip and press *Countersign*: refused in the floor's words (*…the
      mover cannot countersign their own move; a second person must agree*); *Decline* as `dr-b` works.
- [ ] File another. Open its row, then at a second terminal, as `dr-b`, withdraw it on *A* (the light, *Withdraw the
      move*); press *Countersign* at the first: *This move no longer waits for a second signature.*, and the tray is
      read again.
- [ ] File another. Open its row, then as `nurse-a` sign an addition to the note at a second terminal. Press
      *Countersign*: *This has changed since the move was filed, so it cannot be countersigned: Decline
      withdraws it, and the mover can file it again.*, said before any passphrase is asked for. Open the row
      afresh: the addition is drawn too, with the same sentence and only *Decline*.
- [ ] File another, then as `nurse-a` start *Add to this note* at a second terminal, type a few words, wait two seconds
      (a save that works says nothing), and leave it unsigned. Open the row: it can be countersigned (an unsigned draft
      is not part of the note). Press *Countersign*: refused in the floor's words (*…someone is still adding to this
      note; once that addition is signed the move must be withdrawn and filed again, and once it is discarded it can be
      countersigned*). Discard the draft; *Countersign* goes through.

**Measurement 4 — a medication move: the dose line.** As `dr-b` chart a stat dose on *A* and record it
given (section 36). At the console, as `rec-c`, move the line to *B* (any event of the line, from `cnode
medication-list <A's id> --json`): `cnode reattribute <event> --to <B> --reason "Filed in the wrong
chart" --dose-received-by destination --attester-key /tmp/rec-c.key`. It waits.

- [ ] The tray row reads *A medication line · moved by …*. Opened, it shows *The mover states that the patient on the
      "To" chart received every dose recorded as given.*, then *Countersign* and *Decline*. Slice 5c-3 draws the line
      and names every event in it; section 49's Measurement 1 says what must be read there. Before that slice only
      *Decline* was offered.
- [ ] Countersign it at the CLI instead (`cnode reattribution-countersign --move <id> --attester-key …` needs a key
      file; with none, *Decline* it from the tray).

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] Tab reaches the tray's summary; VoiceOver reads *Moves waiting for a second signature (n)* and collapsed;
      Space opens it.
- [ ] Tab reaches each row's summary, read as its kind, mover and time, and *needs particular care* on a Tier-3 row
      (move a note to a training patient to see one, with its reason under *Needs particular care because:*).
- [ ] In an opened row, Tab walks *Open* (From), *Open* (To), then *Countersign* and *Decline*; each act button is
      read with its row's summary (its description), so VoiceOver says which move it acts on.
- [ ] The outcome line is read once after each act (it is a `role="status"` region).
- [ ] **After the last row's act the tray hides and the pressed button goes with it.** Note where focus lands (the
      headless walk could not judge real focus) and whether the outcome is still announced; if focus is lost to the
      page with nothing read, file it.
- [ ] A reason holding a newline or markup is read as plain text. No dialog appears at any point.

**Chromium and WebKit.** The window is WebKit (Tauri on macOS). Compare each step above with the headless walk
(below), and note any difference, especially focus after an act.

**What could not be run here.** Every stopwatch figure and the VoiceOver pass need the real window. The floor's
sentence and grants were run against throwaway databases by the slice's DB-gated tests, and the window's commands
(the list, the detail, Countersign and Decline, the toggle) by `cairn-gui-tauri`'s DB-gated tests (CI runs
those too, #905). The tray and the toggle were walked once headlessly with Playwright against a stubbed `invoke` (slice
5b-1, Task 6): two rows, a 4 000-character reason drawn as one text node, a medication row with its dose line and
only *Decline*, the outcome surviving the tray hiding; the real Tauri window, its argument casing, real focus and
VoiceOver were not seen. `TEMPLATE.md` carries a matching block (*Countersign from the tray*).

## 45. What the charts' readers see of a countersigned, declined, withdrawn or uncounted move (reattribution slice 5b-2, ADR-0125)

**What this section is for.** After slice 5b-2 both charts of a move say who countersigned it and since when it
has been in effect on this node, that a move was declined, that a countersigned move was withdrawn again, and
that a move is in effect on this node with no countersignature that counts. Slice 5c-1 (ADR-0126) moved every one of
these marks into the panel behind the light in the patient's name bar, and reworded them; the sentences below are
the present ones. This is the human pass the slice's paper-parity benchmark owes: each mark read aloud with VoiceOver
and reached by keyboard. Paper counterpart: the refiling slip, which carries both sets of initials and the date the
sheet went; a slip the records officer refused is handed back to whoever wrote it; a sheet filed and then pulled
back leaves a struck slip in the folder it visited. Paper *N* = 0 → forced *M* = 0 → window *K* = 1 since slice 5c-1
(press the light; it was 0), by the maintainer's ruling that administrative status leaves the clinical page; an entry
that may still be another patient's keeps its tag, 0 acts. **Live only**: a `--mock` window holds no notes and no moves.
**Not yet run by a human; every box below is open.**

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Learn that a move was countersigned, declined, withdrawn after a countersign, or is in effect uncounted | — | — | **1 press** (the light) |
| Read one mark | — | — | **one sentence**, plus the mover's reason on its own line |

**A mark missing, unreadable, or naming the other chart's patient is the finding — file an issue; never adjust
the budget.** Every time a mark shows is when *this node* recorded the event (*recorded here*), never when anyone
signed: on two nodes the same move can show different times, and that is correct.

**Setup.** Section 44's setup (`boss`, `nurse-a`, `dr-b`; `cs-d` holding the countersigner right; patients *A*
and *B*; `rec-c` with a key file), on a node at **generation 98** with a window built from the same commit.
Launch as section 3 with `--key-hold-seconds 900`. In what follows *a waiting move* means: as `nurse-a` sign a
short note on *A*, then as `dr-b` move it to *B* with *Move to the correct patient*; it waits, because the note
is another person's.

**Measurement 1 — a countersigned move names its countersigner.** File a waiting move; as `cs-d`, countersign it
from the tray (section 44, Measurement 2).

- [ ] Open *B* and press the light. Under *What moved*: *A note was moved here from another patient's chart by {dr-b's
      name}, recorded here {time}; countersigned by {cs-d's name}. Both signatures were recorded here by {time}.*,
      then *Why:* and the reason, then *Move:* and an id. Nothing on *B* names *A*'s patient.
- [ ] Open *A* and press the light. Under *What moved*: *A note was moved to another patient's chart by …*, and the
      rest the same.
- [ ] As `dr-b`, sign a note of `dr-b`'s own on *A* and move it to *B* (it needs no second signature). Its items end
      at *… by {dr-b's name}, recorded here {time}.*, with no *countersigned* and no *Both signatures*.

**Measurement 2 — a declined move.**

- [ ] File a waiting move; as `cs-d`, *Decline* it from the tray. On *A* the note is still there, with no tag, and
      offers *Move to the correct patient*. The light is amber; its panel says *A note was not moved to another
      patient's chart: the move was declined by {cs-d's name} (recorded here {time}). Filed by {dr-b's name}, recorded
      here {time}.*, then *Why:* and the reason, and *Go to the entry*. On *B*: nothing.
- [ ] File the same note again as `dr-b`: the declined item is gone and the waiting one stands. Now *Withdraw the
      move* as `dr-b`: the panel lists nothing of this note (a mover's own withdrawal leaves no mark).
- [ ] As section 44's Measurement 4, have `rec-c` move a medication line from *A* to *B* at the console, and as
      `cs-d` *Decline* it from the tray. On *A* the light's panel says *A medication line was not moved to another
      patient's chart: the move was declined by {cs-d's name} (recorded here {time}). Filed by {rec-c's name},
      recorded here {time}.*, then *Why:* and the reason, and no *Go to the entry* (until slice 5c-2).

**Measurement 3 — countersigned, then withdrawn (needs two nodes).** This state arises only when a countersign
and a withdraw are signed at two nodes that have not yet received each other's act: on one node, db/094 refuses
to withdraw a countersigned move and to countersign a withdrawn one. It needs two nodes that sync with each
other (`cairn-sync`), each holding both patients and the note, with every signer's key enrolled at both (the
remote door admits an event only once its signer is enrolled there: db/020's known limitation, the actor
registry does not replicate). **This runbook has no recipe for such a pair yet: record how yours was built.
Without a pair, mark these boxes *not run*.**

- [ ] With both nodes synced, file a waiting move at node 1 and let it reach node 2. Stop the sync. At node 1,
      as `cs-d`, countersign it from the tray. At node 2, as `dr-b`, *Withdraw the move* from *A*'s light.
      Start the sync again, both ways, and let it settle.
- [ ] On each node, open *A*. The note is on *A*; the light is amber and its panel says *A note was not moved to
      another patient's chart: the move was countersigned by {cs-d's name} (recorded here {time}) and withdrawn by
      {dr-b's name} (recorded here {time}). A withdrawal overrides a countersignature. It may have been readable on
      the other chart in between. Filed by {dr-b's name}, recorded here {time}.*, then *Why:*. A name that node's
      vault does not hold reads *someone not enrolled at this node*. The two nodes' times may differ; note both.
- [ ] On each node, open *B*. The light is amber and its panel says *A move of a note to this chart was withdrawn: it
      was countersigned by … and withdrawn by …. A withdrawal overrides a countersignature. It may have been readable
      here in between.*, then *Move:* and an id, with **no** *Why:* and nothing naming *A*'s patient.
- [ ] At node 1, move the note to *B* again (and countersign it): on *B* the withdrawn item is gone and the note reads
      there; on *A* the returned item is gone.

**Measurement 4 — a move in effect with no countersignature that counts (throwaway database only).** This
build's doors cannot make one on demand. One kind (#1265) is a move a node at generation 91 applied at once; the
other (#1267, a countersign whose key is later linked to the mover's own actor) is not reachable through this
node's doors as the issue states it (ADR-0125). The first shape can be made **on a throwaway database only**, by
writing as the database's owner the overlay rows an older build's applier wrote (the SQL of the test kit's
`uncounted_kit::old_build_rows`). File a waiting move; `cnode reattribution-pending` prints its id first on its
line:

```bash
MOVE=<the waiting move's id>
psql "$CONN" -v move="$MOVE" <<'SQL'
INSERT INTO event_reattribution
       (event_id, to_patient, by_event, by_hlc_wall, by_hlc_counter, by_origin, by_address)
SELECT x::uuid, (m.body ->> 'to')::uuid, m.event_id, m.hlc_wall, m.hlc_counter, m.node_origin, m.content_address
  FROM event_log m, jsonb_array_elements_text(m.body -> 'events') x
 WHERE m.event_id = :'move'::uuid;
SELECT cairn_refold_charts(
         ARRAY[(m.body ->> 'from')::uuid, (m.body ->> 'to')::uuid],
         ARRAY(SELECT DISTINCT el.event_type FROM event_log el
                WHERE el.event_id IN (SELECT x::uuid FROM jsonb_array_elements_text(m.body -> 'events') x)
                  AND cairn_event_type_movable(el.event_type)))
  FROM event_log m WHERE m.event_id = :'move'::uuid;
SQL
```

- [ ] Open *B*. The note reads there, tagged *may be another patient's*. The light is red and its panel says *A note
      was moved here from another patient's chart by {dr-b's name}, recorded here {time}. This node holds no second
      signature that counts for this move, so it may be returned to the other chart.*, then *Why:*. Nothing says a
      note is waiting to be moved here.
- [ ] On that note on *B*, *Move to the correct patient* is **not** offered: the rule calls its move waiting, so
      the floor would refuse any new move of the note (ADR-0125). A Move button here is the finding.
- [ ] Open *A*. The light is red and its panel says *A note was moved to another patient's chart by {dr-b's name},
      recorded here {time}. This node holds no second signature that counts for this move, so it may be returned to
      this chart.*, then who may settle it and where, *Why:*, then *Move:* and the id. Nothing says it waits.
- [ ] `cnode reattribution-pending` (it needs the owner's login, as `cnode` has): under the move's line, *IN
      EFFECT ON THIS NODE with no countersignature that counts*.
- [ ] The tray still lists it. Opened, it says *This move is already in effect here without a countersignature that
      counts. Declining withdraws it, and the entry goes back unless another move holds it too.*, with only *Decline*
      (slice 5c-3 reworded it, §49). As `cs-d`, *Decline* it: the tray says *Declined. The move was withdrawn.* (never
      *…and moved nothing*: this decline moved the note back); the note is back on *A*, whose panel lists the declined
      move as in Measurement 2; *B*'s panel shows nothing of it. (Section 47 withdraws such a move from *B* instead.)
- [ ] #1267's shape (*…, which does not count.*) cannot be made here; its words are pinned only by the window's
      tests (`exception_view_tests.rs`). Mark it *not run*.

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only), for every item above
that was produced:

- [ ] In the panel, with VoiceOver's own navigation (VO-Right), each item is read as its sentence, then *Why:* as a
      separate line (absent on a move withdrawn from this chart and on one waiting to arrive), then *Move:* and the
      id. Section 47 has the rest of the panel's checks.
- [ ] A reason holding a newline or markup is read as plain text, never as a second item.
- [ ] Opening another chart closes the panel: nothing from the chart before is read on the next.
- [ ] No dialog appears at any point.

**Chromium and WebKit.** The window is WebKit (Tauri on macOS). Compare each step above with the headless walk
(below), and note any difference.

**What could not be run here.** Every VoiceOver and keyboard check needs the real window. The floor's reads
(db/093's functions, db/097's new keys, db/098's five kinds and their lifetimes) and the command line's flag
were run against throwaway databases by the slice's DB-gated tests, and the window's read in the notes' snapshot
by `cairn-gui-tauri`'s DB-gated tests (CI runs those too, #905). The webview was walked once headlessly in
**Chromium only** (slice 5b-2, Task 6), as the marks were drawn then. Slice 5c-1 moved them into the panel; its walk,
in Chromium and WebKit, is described in section 47. The real Tauri window, its IPC and VoiceOver were not seen.
`TEMPLATE.md` carries a matching block (*What the charts' readers see*).

## 46. The window's frame: the note beside the tabs, the dashboard and its alerts (window-frame design, 2026-12-16)

**What this section is for.** The window was one column: a clinician writing a note scrolled away from it to read the
medications or an older note, and back. The frame keeps the note on screen and puts the chart's content in tabs beside
it: a title bar; a rail on the left (*Find another patient* while a chart is open, and *Staff*); while a chart is
open, a dashboard across the top (the patient, the allergies, *Health issues*, *Current medications* by name, with the
lines that need a signature shown whole and signed from there, *Alerts and warnings*); under it the note being written
on the left and the tabs on the right, with a splitter under the dashboard and one between the note and the tabs; and
a bottom line (the outcome and *Read this chart again*). The tabs are *Open chart for patient…* (the front door; the
selected tab whenever no chart is open), *Medications*, *Past notes*, *Allergies*, *Identity* and *Staff*. It adds no
event, door, command or database file. Paper counterpart: the open folder on the desk; the progress-note page lies in
front of the writer, the medication chart or an older note is laid beside it, and the cover's identity and allergy
stickers stay in view. Paper *N* = 1 (lay another page beside the note) → forced *M* = 0 (reading signs nothing and
writes no event) → window *K* = 1 (press a tab), 0 when the page wanted is already showing; the one-column window took
2 (scroll away, scroll back), the note out of sight in between. Signing from the dashboard has its own counterpart and
count (Measurement 4). **Live** for the stopwatches, the medication lines and the warnings; a `--mock` window opened
with `--patient` (section 6) is enough for the regions, the tabs, the splitters and the remembered layout. **Not yet
run by a human; every box below is open.**

**Where earlier sections' controls now are.** Sections 1–45 were written for the one-column window; their location
words were corrected where the frame made them untrue. What they name now sits in a tab, and an act that moves focus
into a tab opens that tab first:

| Tab | What it holds |
|---|---|
| *Open chart for patient…* | the front door: find, register (and *Register a training patient instead…*), the possible-duplicate tray, the countersigner's tray |
| *Medications* | the possible-duplicate banner (when there is a possible duplicate), *Warnings about this chart*, the medication pane (*Start medication*, *Already taking*, the unsigned list, *Sign ticked lines*), the medication table, the sign-off button |
| *Past notes* | the signed notes, each read part by part ("{its writer}, {its time and date}", then the text) with its audit trail at its foot, and beside them the discarded drafts (what moves left is in the record's status, section 47) |
| *Allergies* | the full lists, the two "none known" buttons and the form (the strip stays in the dashboard, with *Show all*) |
| *Identity* | how this record's charts are linked, the duplicate check's state (*Duplicate check*), *Same person as…*, and the two comparison panels |
| *Staff* | *Enrol staff*, *Forgotten passphrase*, *Superuser: enrollers and keys*, *Supervision: who supervises whom*, *My supervisees*, *Change my passphrase* |

The note pane on the left holds the drafts, *New note* and the editor. The rail's *Staff* opens the *Staff* tab, with
or without a chart open.

**Budgets (the plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Check a medication while writing a note | a second person names a drug on the chart | its dose read aloud | **≤ 2 s**, the note still in view |
| Lay the medication list beside the note | — | — | **1 press** (0 when *Medications* is showing) |
| Learn of a warning raised in a tab that is not showing | — | — | **0 acts** (listed in the dashboard, spoken once) |
| Sign the medication line just written, from the dashboard | the line left (Enter) | the outcome read in the bottom line | — (record), the note still in view |
| Acts to sign that line | — | — | **1 press** (*Sign* beside it; paper: 1 initial) |

**A figure outside its budget, a note that leaves the screen or loses a word, or anything to remember across the
switch is the finding — file an issue; never adjust the budget.**

**Setup.** Section 29's Setup A and Setup B (which bring sections 0 and 2, section 16's Setup and Measurement 2,
`nurse-a`, and the `cnode`, `achart`, `dr` and `cmed` functions). Build the node and the window from this checkout and
re-run section 0's `provision-window-role` (this build itself adds no database file). Then:

```bash
F1=$(achart "Frame Unasked" 1987-07-07)   # allergies never asked; amoxicillin and metformin charted at the console
F2=$(achart "Frame Strip" 1988-08-08)     # a long allergy strip
S1=$(achart "Frame Sign" 1989-09-09)      # Measurement 4: no known drug allergies, lines signed from the dashboard
S2=$(achart "Frame Reason" 1990-10-10)    # Measurement 4: a group allergy, so a Start line owes a reason
for c in "$F1" "$F2" "$S1" "$S2"; do [ -n "$c" ] || echo "a registration failed — read the output above" >&2; done
cmed "$F1" amoxicillin; cmed "$F1" metformin
```

Launch as section 3 with `--key-hold-seconds 900` but **without** `--patient`: Measurement 1 starts with no chart
open. Unlock the terminal and name `nurse-a` in who's here. Every chart below is opened from the front door by its
name (section 8): the section 2 chart is *Bench Patient*.

**Measurement 1 — the note beside the medications (the stopwatch).**

- [ ] At launch, with no chart open: no dashboard and no note pane; the tabs are *Open chart for patient…* (selected)
      and *Staff*; the rail shows *Staff* only.
- [ ] Open the section 2 chart (search `Bench`). The dashboard is across the top, the note pane on the left, the tabs
      on the right (*Medications* selected on a first run), the bottom line under them. *Open chart for patient…* is
      no longer a tab, and the rail shows *Find another patient*.
- [ ] *New note*, type two sentences, do not sign. Choose *Past notes*. A second person names one of the chart's
      drugs; start the stopwatch then, press *Medications*, read that drug's dose aloud, stop. Five runs, a different
      drug each time, choosing *Past notes* again between runs. Record each figure, and that the note and its two
      sentences stayed on screen throughout.
- [ ] The same with *Medications* already showing: 0 presses. Record the figure.
- [ ] Visit every tab and come back: the note's text is intact. *Show all* in the dashboard opens *Allergies*; the
      rail's *Staff* opens *Staff*.
- [ ] *Find another patient* from *Past notes*: the chart closes and *Open chart for patient…* is selected. Open the
      chart again: it opens on *Past notes*, the chart tab last chosen.
- [ ] **Past notes reads as notes** (the maintainer's ruling, human pass of 2026-12-18). Add to a note (section 22) and
      open *Past notes*: each part reads "{its writer}, {its time and date}", then its text, part after part, with no
      "signed by", "every part signed" or "Added:" on the face; "2 parts" at the note's foot opens on the state and
      each part's byline. On a note with an unsigned part (section 22's Measurement 2), "includes an unsigned part"
      reads under its first line with nothing opened. Record whether the tab reads as a page of progress notes.
- [ ] Narrow the window (it opens at 1000 × 720) below 60rem, 960 px at the default text size: the dashboard's
      sections, the note pane and the tab pane stack in that order, the splitters are gone, the tabs are still tabs,
      and the page scrolls as one.

**Measurement 2 — the splitters and the remembered layout (what the headless walk cannot see).**

- [ ] **They move in the real window.** Focus the dashboard's splitter (*Dashboard height*): ↑ and ↓ move it 2 points,
      Home and End to its limits. Focus the note and tabs splitter (*Note and tabs divide*): ← and → move it. The
      panes move on screen, not only the value: the window's content policy (`style-src 'self'`) must let the
      positions through. A value that changes while nothing moves is the finding.
- [ ] Neither splitter can squeeze off screen the patient's name, the kind band, the allergy strip with the outcome
      line under it, or the *Alerts and warnings* heading with its count; the note and tabs divide stops at 20% and
      80%.
- [ ] **A real mouse.** Drag each splitter: it follows the pointer and stays where it is let go.
- [ ] **A cancelled drag.** Mid-drag, press Escape; in a second try, leave the window with the button still held. The
      window gives Escape no meaning in a drag, so the splitter should go on following the pointer until the button is
      released. Record where it ends each time, and that quitting and relaunching shows it there. A splitter that
      jumps away from where it stopped is the finding.
- [ ] **Quitting and relaunching.** Move both splitters, choose *Allergies*, quit the window and launch it again, then
      open a chart: both splitters are where they were left and the chart opens on *Allergies*. **If the layout is
      back at the default** (dashboard 25%, panes half and half, *Medications*), record that the layout lasts for the
      session only, and file an issue.
- [ ] **A long strip on a small window.** Open `$F2` and record four allergies (*Other substance*, *Substance*
      `latex`, *Allergy*, *Rash*, *Seen documented*, *Sign*; then `nickel`, `iodine` and `sticking plaster` the same
      way), so that its strip is long; note how many lines it takes. Shrink the window step by step and record the
      size at which the note pane stops being usable (the editor cannot be read or typed into without scrolling the
      note pane). Nothing is cut off: when the dashboard's heads are taller than the window, the page scrolls and the
      bottom line can still be reached. This is a measurement for the later restyle, not a defect to fix here.

**Measurement 3 — the medications in the dashboard.**

- [ ] On the section 2 chart, *Current medications* lists each current drug by name, never a dose — except a line the
      sign-off will sign. Each of the three such lines reads its name, its dose as the table words it,
      `— needs signing`, then each of its warnings after ` · `. It is **not** greyed and has no Sign of its own.
      Straight after the chart's lines, before any unsigned entry, sits the tab's sign-off button again, in the same
      words (`Sign off N unsigned medication(s)`); it scrolls with those lines (scroll the section to reach it).
- [ ] In *Medications*, *Already taking*, type a line for a drug not on the chart, Enter. Choose *Past notes*: the
      dashboard lists it after the chart's lines, greyed, whole and in the tab's own words: `Already taking:`, the
      words as typed, then after ` · ` each part the tab's row shows (the read-back, the tag, each mark and warning
      note, a reason given, its state, its note), ending `— unsigned`. Until the node has checked the line against the
      allergies its words say `not checked`. Its button reads *Sign*, or *Open in list…* (Measurement 4).
- [ ] Withhold a drug (section 15): its entry reads `— withheld` after the name, or after the dose on a line that
      needs signing.
- [ ] On `$F1` before anything else: no entry carries `warning`. On a freshly registered chart with no medications:
      `No current medications.` While a chart's list has not been read, or could not be drawn, the section says
      `No medication list is shown.`, never `No current medications.` (record it if you see it).

**Measurement 4 — signing from the dashboard.** Paper counterpart: initialling the line just written on the drug
chart, the progress note still in front of the writer. Paper *N* = 1 → forced *M* = 1 (one signature act) → *K* = 1 in
the window (*Sign* beside the line in the dashboard). The dashboard signs only through the tab's own two gestures, the
list's Sign and the sign-off, and every outcome (charted, refused, changed, a fault) is said in the bottom line
whichever tab is showing. Work on `$S1`: open it and record *No known drug allergies* (as section 31's `$L2`), so that
a clean line is drawn ticked. Every line typed below is of a drug **not yet on `$S1`**, a different one each time (a
second line of a drug already on the chart or in the list reads "already on the list" and is not drawn ticked, section
31); keep metformin and atorvastatin for the boxes that name them. **Every *Sign* below:** a press within 0.8 s of the
medication summary changing (an entry comes or goes, its words change, *Open in list…* turns into *Sign*, a warning or
a drug line appears above it, *Sign off N* appears or goes) charts nothing and ticks nothing, and
`The medication summary has just changed. Read the line, then press Sign again.` is added to the end of what the
bottom line already says; read the line and press again. Record each time you see it. The sign-off button has no such
pause.

- [ ] **The stopwatch.** *New note*, type a sentence, do not sign. In *Medications*, *Already taking*, type a line of
      a drug not yet on `$S1`, Enter, then choose *Past notes*. Its entry reads *Open in list…* until the node has
      read the line, then *Sign*. Start the stopwatch at the Enter; press *Sign*; stop when you have read the outcome
      in the bottom line (`Charted 1 of 1`, section 31's words). Five runs. A press made while no key is held needs
      `nurse-a`'s staff ID and passphrase in the signer strip first (section 1's note: typing it is part of the
      gesture); record such a run apart, and a run whose first press said the summary had just changed (the second
      press is the one that charts). Record each figure, that the note and its sentence stayed on screen, and that
      *Past notes* stayed selected. The line leaves the unsigned entries.
- [ ] **That line and no other.** Type two clean lines of drugs not yet on `$S1` (both drawn ticked) and press *Sign*
      on the first only, **once**: once the first is charted its entry leaves and the second line's *Sign* may move
      under the pointer. It alone is charted; the second stays in the list, still ticked. While the first line's Sign
      is in flight, every entry reads *Open in list…*, the second line's too: look for it, but the Sign may settle
      faster than the eye can follow, and a missed glimpse is not a failure (the headless walk pins it).
- [ ] **A press just after the entries change.** Now press that second line's *Sign*. Then type a third clean line,
      Enter, and the moment its entry's button turns from *Open in list…* into *Sign*, press it. Pressed within 0.8 s
      of that change, the bottom line says `The medication summary has just changed. Read the line, then press Sign
      again.`, and nothing is charted; press again: the line is charted. A press slower than 0.8 s charts the line at
      once, which is right too: record which you saw, and how many tries it took to see the sentence (the headless
      walk pins it). Either way the second and third lines are charted on `$S1` by the end of this box.
- [ ] **A tick made here.** Type a line the node does not tick by itself (section 31's `metfo`, choose it,
      ` 500mg bd`): its row in *Medications* says "not ticked: Sign leaves it unsigned"; its dashboard entry does
      not, since the entry's *Sign* ticks the line. Press *Lock* in the signer strip if a key is held, type
      `nurse-a`'s staff ID and a **wrong** passphrase, and press that entry's *Sign*: the refusal is said in the
      bottom line and VoiceOver speaks it; nothing is charted. The list's own refusal line in *Medications* is an
      alert, so *Alerts and warnings* lists it too: record whether VoiceOver speaks the refusal once or twice. In
      *Medications* the line is now ticked: the press ticked it as a hand tick would, and the tab's next *Sign ticked
      lines* takes it.
- [ ] **Refused twice.** Type the wrong passphrase again (the strip empties it after every press) and press *Sign*
      again: VoiceOver speaks the same refusal again. After each refusal record where the focus is. Pressed by
      keyboard (the focus on *Sign*), the focus ends on the entry's words, never on *Sign* (the window never moves the
      focus onto *Sign* by itself), so an Enter there signs nothing. Pressed with the mouse, WebKit does not give a
      clicked button the focus: record what has it afterwards (the element VoiceOver names on VO-Right, or none). Do
      not press Enter if the focus is on any button.
- [ ] **Open in list… instead of Sign.** In each of these states the entry's button reads *Open in list…*. Where the
      box says *press it*, the press opens *Medications* with the focus on the line's tick box (on the line itself
      while the box cannot be ticked) and signs nothing; where it says *look only*, do not press: the state ends under
      the pointer, and a second press would land on a *Sign*. Record each. (1) On `$S1`, a line being typed, before
      its Enter: its entry; look only. After a one-second pause the line is saved and read, so it is the open editor,
      not the read, that keeps the button at *Open in list…*. Then *Remove* the line in *Medications*. (2) On `$S1`, a
      line already entered, opened in the editor in *Medications* (press its words): that entry only; look only
      (moving the focus out of the editor finishes the line). Then Enter, which closes the editor. (3) On `$S2`: first
      record the Penicillins allergy as section 29's Measurement 1 does (*Allergies*, *Drug*, `penicillin`, choose
      "Penicillins (allergy group)", *Allergy*, *Anaphylaxis*, *Seen documented*, *Sign*, with `nurse-a`'s staff ID
      and passphrase typed in the signer strip first: no key has been held since *A tick made here*, and one is held
      from this act on); then *Medications*, *Start medication*, `amox`, choose amoxicillin, ` cap 500mg tds`, Enter.
      The line carries the **Allergy** mark and its box is disabled until a reason is typed: its entry reads *Open in
      list…*; press it. Type a reason in the line's reason box: the entry shows the reason and reads *Sign*. Do
      **not** press it (it would chart amoxicillin on `$S2`); *Remove* the line. (4) Back on `$S1`, *Already taking*
      `atorv`, choose atorvastatin, ` tab 40mg nocte`, Enter, and again with ` tab 20mg nocte`; press *Set aside* in
      *Medications* on the 20 mg line (section 33: the 40 mg line is the only candidate, so no pick is asked):
      **every** entry reads *Open in list…*, both atorvastatin lines and any other; press one. The set-aside line's
      own entry has no tick box to focus (a set-aside line's is hidden): its press focuses the line itself. A
      Sign records a version set aside beside an already-charted line by itself, whatever is ticked, and one set aside
      beside a list line with that line when it is charted; one whose list line is not charted stays (section 33). No
      entry shows that, so the dashboard offers no *Sign* while any line is set aside, broader than those two cases
      need. Press *Set aside* again, then *Remove* both atorvastatin lines. (5) The list on another terminal (section
      31's *Another terminal*, with `$S1`'s lines left in its list, the chart opened by name after the relaunch):
      every entry; press one, then *Continue here*. With no chart list drawn every entry reads *Open in list…* too;
      that state cannot be made by hand.
- [ ] **A press on words that changed.** A press on an entry whose line changed after the entry was drawn redraws the
      dashboard, opens the line in the list and signs nothing. It needs a press inside one redraw and cannot be made
      by hand: mark it *not run*.
- [ ] **The sign-off, from the dashboard.** On the section 2 chart, with *Past notes* showing, find
      `Sign off N unsigned medication(s)` in *Current medications*, straight after the `— needs signing` lines (scroll
      the section if it is out of sight), move the focus onto it (Option+Tab, or Tab with *Keyboard navigation* on)
      and press Enter: the tab's own sign-off runs (its passphrase if no key is held), its outcome is said in the
      bottom line, and *Past notes* stays selected. The `— needs signing` lines then read as names only, the button
      hides, and the focus goes to the *Current medications* heading. It is hidden, too, whenever the tab's button
      reads *Nothing to sign off* and while the chart is marked out of date. If its words ever differ from the tab's
      button, a press redraws it and signs nothing (that cannot be made by hand).
- [ ] With VoiceOver, *Sign* is read as *Sign: {the words as typed}*, *Open in list…* as *Open in list: {the words as
      typed}*, and the sign-off by its words.

**Measurement 5 — a warning raised in a tab that is not showing.** Turn VoiceOver on (⌘F5) before the first box.

- [ ] Open `$F1` and choose *Allergies* (so *Medications* is not showing). Record the Penicillins allergy as section
      29 does (*Drug*, `penicillin`, choose "Penicillins (allergy group)", *Allergy*, *Anaphylaxis*, *Seen
      documented*, *Sign*). The act re-reads the medication list: *Alerts and warnings* gains a line led by
      `amoxicillin` and the mark's words, its heading's count goes up by one (`Alerts and warnings (N)`, N the lines
      listed), and amoxicillin's entry in *Current medications* carries `warning`.
- [ ] VoiceOver speaks the new line **once**, without the focus moving.
- [ ] Press *Read this chart again*: the chart is read again, the line stays, and **nothing** is spoken.
- [ ] Press the line in *Alerts and warnings*: *Medications* opens with the focus on amoxicillin's row. Press
      `warning` on its entry: the same.
- [ ] Choose *Allergies* again and mark the penicillin line *Entered in error* (section 28). The amoxicillin line
      leaves *Alerts and warnings* and the `warning` leaves its entry. With VoiceOver's own navigation (VO-Right)
      through *Alerts and warnings*, nothing of it can still be read; with no other warning on the chart the section
      reads *No warnings on this chart* and its heading carries no count.
- [ ] **The duplicate banner's line** (needs a chart with a possible duplicate open, section 11's Setup; without one,
      mark it *not run*): with *Medications* not showing, the line reads `Possible duplicate records (N)`, N the
      entries the banner lists (or `(N+)` when it says more are not shown), and it is **never** spoken. Pressing it
      opens *Medications* at the banner.
- [ ] **The duplicate check's line** (a chart whose check has not run since its identity details last changed, or a
      node whose check never ran — e.g. section 11's Setup before the worker drains): the check's state is **not** on
      *Medications* (no banner there unless there is a possible duplicate); it is in *Identity* under *Duplicate
      check*, before *Same person as…*. Its line in *Alerts and warnings* carries those words, is **never** spoken,
      and pressing it opens *Identity* at the lines.

**Keyboard and screen reader, same pass as section 6** (VoiceOver on macOS, keyboard only):

- [ ] **The regions in order.** F6 moves the focus to the first control of the next region, wrapping: the title bar,
      the rail, the dashboard, the note, the tabs (with no chart open: the title bar, the rail, the tabs); Shift+F6
      goes back. A region with no control showing is passed over. With the who's-here picker or the lock up, F6 does
      nothing.
- [ ] **The tabs.** VoiceOver reads the tab list *Sections*, each tab with its position and whether it is selected. ←
      and → move between the tabs shown, wrapping; Home and End go to the ends; the panel follows.
- [ ] **The splitters**, reached by keyboard: each is read with its name (*Dashboard height*, *Note and tabs divide*)
      and its value, which changes as the arrows move it. With the heads taller than the window (Measurement 2's small
      window) the dashboard's value can exceed 100: record what VoiceOver speaks.
- [ ] **Plain Tab.** macOS can let Tab move only through text fields (System Settings, Keyboard, *Keyboard
      navigation*); this was so before the frame. With the setting as you found it, record what Tab reaches. Then, for
      each of these, record which keys reach it: the rail's buttons, the tabs, each splitter, *Show all*, each alert
      line, and in *Current medications* each `warning`, *Sign*, *Open in list…* and the sign-off button. F6 lands on
      each region's first control only; the arrows move only within the tab list and on a focused splitter; record
      whether Option+Tab reaches the rest. **A control no key reaches is the finding.** Repeat with the setting turned
      on.
- [ ] `warning` is read as *Warning on {drug}*.
- [ ] No dialog appears at any point.

**Chromium and WebKit.** The window is WebKit (Tauri on macOS). Compare each step above with the headless walk
(below), and note any difference, especially focus after a tab opens and after a splitter is dragged.

**What could not be run here.** Every stopwatch figure, the VoiceOver pass, plain Tab under the macOS setting, the real
window's content policy, a real mouse, a drag cancelled in the real window and the layout across a restart need the
window and a human. The source guards (`frame_webview_tests.rs`, `frame_dashboard_webview_tests.rs` and the guards
updated beside them) pin the regions' order in the markup, what each pinned head holds, each tab's panel and ARIA
wiring, every alerts source inside a tab panel, `#outcome` and `#reread` outside them, `#close-chart`'s one listener,
and that browser storage holds one key, `cairn.frame.layout`, with `dash`, `split` and `tab` and no person's identity.
The webview was walked headlessly in **Chromium and WebKit** against a stubbed `invoke` (the house recipe; the walk is
scratch, not committed, and PR #1399's body carries its summary): every tab visited with the note's text intact, every
alerts source raised in a hidden tab and its line seen, a line said once and pressed to its warning, a flagged and a
withheld line in the summary, both splitters moved by keyboard and dragged by a scripted mouse, the layout restored
after a reload, the chart closed from *Past notes* and from *Staff*, the narrow window, and signing from the dashboard:
an unsigned line signed alone (only its id sent), its tick made first, a refusal said twice, a stale refusal said beside
what the re-read found, *Open in list…* while a line is not read, a reason is owed, no list is drawn, a Sign is in
flight, a line is in the editor or any line is set aside (its own press focusing the line), a press on changed words or
within 0.8 s of a change signing nothing, the focus never moved onto *Sign* and given to the section's heading when its
entry or alert line goes, the entry without the tab's "not ticked", and the dashboard's sign-off (after the lines it
signs, its words checked at the press, the focus to the heading when it hides), and at 1000 × 720 with three chart
warnings, a three-allergy strip and an allergy outcome line, the outcome, the note and the tabs all on screen (the
warnings' copy scrolls with the names; the tallest pinned head is then the allergies', about 278 px, left for the visual
restyle), and *Past notes* read as notes (each part's writer, time and date over its text, no signature words on the
face, trouble under the first line, the trail at the foot). 77 steps in each engine, all passing. The real Tauri window,
its IPC and VoiceOver were not seen. Every entry reading *Open in list…* while a Sign is in flight is pinned by that
walk (a stubbed Sign held open until released); by hand it lasts one round trip, so Measurement 4 asks only for a
glimpse. `TEMPLATE.md` carries a matching block (*The window's frame*).

## 47. The status light (reattribution slice 5c-1, ADR-0126)

**What this section is for.** One small light beside the patient's name says whether anything administrative is
outstanding on the chart: a move that waits or was undone, or a note whose signatures are not all well. A press lists
each thing with what settles it. This is the measurement the slice's paper-parity benchmark owes. Paper counterpart:
the ward clerk's coloured flag on the spine of the folder, with the slips and unsigned sheets behind it. Paper *N* = 2
(see the flag, turn to the flagged sheet) → forced *M* = 1 (one read) → window *K* = 1 (press the light). **Live
only**: a `--mock` window holds no notes and no moves, so its light is always green. **Not yet run by a human; every
box below is open.**

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Say what is outstanding on a chart | the press that opens the chart | the person has named it aloud | **≤ 5 s** |
| Say that nothing is outstanding | the same press | said aloud, with no panel opened | **≤ 5 s**, nothing to read |
| Withdraw a waiting move, passphrase typed | the press on the light | *The move was withdrawn. …* | stated |

**A figure outside its budget, or a light that says less than the record holds, is the finding — file an issue; never
adjust the budget.**

**Setup.** Section 45's setup (`nurse-a`, `dr-b`; `cs-d` with the countersigner right; `rec-c` with a key file;
patients *A* and *B*), on a node at generation 98 with a window built from this commit. Register a third patient *C*
and sign one note on it: nothing is outstanding there. Launch as section 3, but **without** `--key-hold-seconds`, so
that every act needs its passphrase typed. Then make three things outstanding:

1. As `nurse-a` sign a short note on *A*; as `dr-b` move it to *B* (*Move to the correct patient*). It waits.
2. As `nurse-a` record a drug allergy on *A* (section 29's Measurement 1). At the console, as `rec-c`, move it to *B*
   with the two commands below. It waits.
3. On a fourth patient, *D*, make a note with a part that went in unsigned (section 22, Measurement 2). Then put the
   quarantine back: `cnode note-set-quarantine --default`. The setting is the node's: left low, an addition left
   unsigned in Measurement 4 would go into the record by itself.

```bash
psql "$CONN" -Atc "SELECT event_id, term FROM clinical_allergy WHERE patient_id = '<A's id>'"
cnode reattribute <that event_id> --to <B's id> --reason "Filed in the wrong chart" --attester-key /tmp/rec-c.key
```

**Measurement 1 — what is outstanding here? (≤ 5 s).** The person timed has not seen the setup. A second person picks
the chart, in no fixed order, among *A*, *B*, *C* and *D*. Start the watch at the press that opens the chart; stop when
the person has said what is outstanding, or *nothing*. Eight runs, each chart twice.

- [ ] Record each figure, the chart, whether the answer was right, and whether the person pressed the light.
- [ ] On *B* the person says, without being asked, that **an allergy** is on its way. Record whether they read it in the
      dashboard's alerts or in the panel.
- [ ] Ask afterwards what the green circle on *C* meant to them. If the answer is "everything on this chart is signed",
      write it down: the light covers moves and note signatures only, not unsigned medication lines or drafts.

**Measurement 2 — the light without colour.** Turn on greyscale (System Settings, Accessibility, Display, *Colour
filters*, *Greyscale*).

- [ ] *A* and *B* show a filled square with a number, *D* a filled triangle with a number, *C* a small open circle.
      From a normal sitting distance, name each state without opening the panel.
- [ ] Repeat with the system's dark appearance. Turn the filter off afterwards.
- [ ] The *?* state, on a throwaway cluster only: stop the node's database with a chart open and press *Read this chart
      again*. The light shows a filled square with *?*, no row keeps its tag, and the alerts say *Whether an entry here
      may be another patient's could not be read.* Start the database again and re-read: the light is back. If the
      window does something else first (locks, closes the chart), write down what.

**Measurement 3 — the panel.**

- [ ] On *A*, press the light. The panel opens below the patient's name and covers neither the name nor the band. It
      lists two items under *Needs attention*, the newest first, each with *Why:*, *Move:* and an id, *Withdraw the
      move* and *Go to the entry*.
- [ ] *Go to the entry* on the allergy's item: *Allergies* opens with the focus on that line, and the panel closes. The
      same on the note's item, in *Past notes*.
- [ ] On *B*, both items say only what kind of thing is waiting, never what it is: no allergen, no text of the note, no
      *Why:*, and nothing that names *A*'s patient.
- [ ] Press somewhere else on the page: the panel stays. Press the light again: it closes.
- [ ] Open the panel on *A*, then *Find another patient* and open *C*: the panel is closed and nothing of *A* is shown.

**Measurement 4 — withdraw, with a typed passphrase.** On *A*, with the signer strip empty.

- [ ] Press the light, then type `dr-b`'s Staff ID and passphrase in the signer strip. The panel is still open and the
      passphrase still there. Press *Withdraw the move* on the note's item: ____ s from the press on the light to *The
      move was withdrawn. A note stays on this chart.* The passphrase field is empty.
- [ ] The count goes down by one, the note's tag is gone, and *Move to the correct patient* is offered on it again.
- [ ] Press *Withdraw the move* on the allergy's item with `nurse-a` in the strip: refused in the floor's words, and the
      item stays. (`rec-c` made the move, so `rec-c` or a countersigner may withdraw it; `cs-d` can.)
- [ ] Start a note (*New note*) and open the panel: *Withdraw the move* is down while the editor holds a draft.

An arrival with no second signature that counts is made with section 45's SQL (its Measurement 4), on this throwaway
database only: as `dr-b`, move `nurse-a`'s note from *A* to *B* again, then run the SQL on that move.

- [ ] On *B*, with nobody or `nurse-a` named in who's here, the item has no *Withdraw the move*. It reads *It can be
      withdrawn by {dr-b's name}, when named under "Who's here?", or by somebody who may countersign, at the front door
      under "Moves waiting for a second signature".* Name `dr-b` and open *B* again: the button is there.
- [ ] As `nurse-a`, at a second terminal, start *Add to this note* on that note, type a few words, wait two seconds (a
      save that works says nothing), and leave it unsigned. As `dr-b`, *Withdraw the move*: refused, *Someone is still
      writing an addition to it on this chart. Withdrawing would leave that behind. Ask them to discard it: once it is
      signed, the move cannot be withdrawn here.* It is refused before the passphrase is checked: a wrong one is refused
      in the same words. Say whether the whole sentence can be read in the panel at 1000 × 720.
- [ ] As `nurse-a`, discard that addition, then start another and sign it. As `dr-b`, *Withdraw the move* again:
      refused, *Something was added to it on this chart since. Withdrawing would leave it behind. Ask whoever runs the
      node.*
- [ ] The same for a medication line. This needs the drug list (section 31's setup): choose atorvastatin from the pick
      for both lines. Without a drug list, mark this box *not run*. As `dr-b`, chart atorvastatin 40 mg on *A*
      (section 31); at the console, as `rec-c`, move the line to *B* as section 44's Measurement 4 does, without
      `--dose-received-by`; run section 45's SQL on that move. On *B*, as `nurse-a`, type an atorvastatin 20 mg line
      and press *Set aside* (section 33), and sign nothing. With `rec-c` named in who's here, *Withdraw the move* on
      that item, with any passphrase: refused, *Someone is still writing a medication line that refers to it, on this
      chart or one linked to it. Withdrawing would leave that behind. Ask them to remove it: once it is signed, the
      move cannot be withdrawn here.* If who's here does not offer `rec-c`, mark this box *not run*.

**Measurement 5 — the tag and the alert.** Measurement 4 left its note on *B* for good. Register two new patients, *E*
and *F*, and repeat steps 1 and 2 of the Setup from *E* to *F*. In this measurement and in the keyboard pass, read *E*
for *A* and *F* for *B*.

- [ ] On *A*, the note and the allergy line in *Allergies* each carry *may be another patient's*, once. Say whether you
      met it before reading the entry. The strip at the top of the dashboard names the allergy **without** a tag: write
      down whether that misled anybody.
- [ ] On *B* at the window's first size (1000 × 720): the alerts' first line reads *An allergy line is waiting to* and
      is cut there. Record how much you could read without scrolling and whether it was enough; the order of the alerts
      is the maintainer's to confirm.
- [ ] Press that alert: the panel opens at the allergy's item. To see which allergy it is, close the chart and open the
      row under *Moves waiting for a second signature* at the front door. ____ s from the alert to the allergen named.

**Keyboard and screen reader** (VoiceOver on macOS, keyboard only):

- [ ] **The light.** VoiceOver reads *Record status: 2 things need attention*, *Record status: nothing outstanding* on
      *C*, and that it is collapsed or expanded. It never reads the square, the triangle or the circle.
- [ ] **The panel.** From the light, VO-Right goes into the panel. Each item is read as its sentence, then *Why:* and
      *Move:* as separate lines, then its buttons, each followed by the item's sentence. Escape closes the panel and the
      focus is on the light.
- [ ] **After a withdraw** (of the note's move) the outcome is heard. It is said in the panel and in the bottom line:
      record whether you hear it twice, and whether that is a nuisance.
- [ ] **The tag** is read *May be another patient's: see the record status*, before the entry's own words. Pressing it
      moves the focus to the item in the panel.
- [ ] **The alert.** Open *B*: *An allergy line is waiting to be moved here from another patient's chart.* is spoken
      once, with no press. *Read this chart again*: nothing is spoken again.
- [ ] **Plain Tab.** With macOS's *Keyboard navigation* setting as you found it, then turned on: record whether Tab (or
      Option+Tab) reaches the light, each button in the panel, and a tag. A control no key reaches is the finding.
- [ ] No dialog appears at any point.

**What could not be run here.** Every stopwatch figure, VoiceOver, plain Tab under macOS's settings and the real window
need a human. The states, the items and Withdraw were run against throwaway databases by `cairn-gui-tauri`'s DB-gated
tests (CI runs those too, #905). The page was walked headlessly in Chromium and WebKit against a stubbed `invoke`, 24
steps, all passing in both (the walk is scratch, not committed): every state in both themes and in greyscale, the panel
at four window sizes, the passphrase typed while the panel is open, a chart left during a read, focus and Escape, the
tags and the alerts. The walk did not draw the front door's tray. `TEMPLATE.md` carries a matching block (*The status
light*).

## 48. The move sheet: everything entered on the wrong chart, with one signature (reattribution slice 5c-2, ADR-0127)

**What this section is for.** A clinician who has written a note, recorded an allergy and charted a medicine on the
wrong patient moves all of it with one signature. This is the measurement the slice's paper-parity benchmark owes. Paper
counterpart: taking one's sheets out of the wrong folder, putting them in the right one, and leaving a signed line where
they were. Paper *N* = 3, however many sheets → forced *M* = 1 (one signature) → window *K* = 1 (*Wrong chart?*: pick,
sign, press). Each line with doses recorded as given adds one answer, which paper needs too. **Live only**: a `--mock`
window refuses ("fixture mode…"). **Not yet run by a human; every box below is open.**

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Move three entries, destination in the list, nothing typed but the passphrase | the press on *Wrong chart?* | *Moved 3 entries.* | **≤ 15 s** |
| The same, destination found by *Another patient* | the same press | the same | stated |
| Move one note by its own *Move to the correct patient* | that press | the note seen on the right chart (after *Open {name}*) | **≤ 10 s** (section 43's) |

**A figure outside its budget, an entry ticked that should not be, or one left behind without a word, is the finding:
file an issue; never adjust the budget.**

**Setup.** Section 47's setup (`nurse-a`, `dr-b`, `cs-d`; patients *A* and *B* with different names), on a node at
generation 99 with a window built from this commit, launched **without** `--key-hold-seconds`, so that the passphrase is
typed for each act. Name `dr-b` under *Who's here?*.

**Measurement 1 — three entries (≤ 15 s).** Five runs. Before each: open *B*, go back, open *A*; as `dr-b` sign a short
note, record a drug allergy and chart one medication line on *A*. Then find the mistake.

- [ ] *Wrong chart?* stands beside the patient's name and is seen without looking for it. Press it: the sheet opens above
      the tabs with all three entries ticked under *Entered by {dr-b's name} when this chart was open from HH:MM*, *B*
      offered and NOT picked, and *Sign and move* down, saying that a patient must be picked.
- [ ] Pick *B*, type the passphrase, press *Sign and move 3*. Record the time from the press on *Wrong chart?* to
      *Moved 3 entries.*: ____ s ×5.
- [ ] *Open {B's name}*: the note, the allergy and the medicine are there, and none of them is left on *A*.

**Measurement 2 — what must stay.** On *A*, as `nurse-a`, chart a medicine (*the patient's own*). As `dr-b`, in a new
opening of *A*: stop that medicine, write a note and sign it.

- [ ] *Wrong chart?*: the note is ticked. The medicine is under *Stays on this chart: put right here* with *You stopped
      it. Somebody else began it.* and has no tick. Its *Go to it* leads to the row, and the sheet is still open.
- [ ] Say whether you understood, without being told, that the stop has to be put right on *A* by hand.
- [ ] Cancel. As `dr-b` write a correct note on *A*, sign it, close the chart, open *B*, then open *A* again and write a
      wrong one. *Wrong chart?*: only the later note is ticked; the earlier one is in a group of its own with *Tick
      these*.
- [ ] Move the later note, then press *Wrong chart?* again: the earlier, correct note is NOT ticked.
- [ ] Open *B*, open *A* again and only stop one of its medicines. *Wrong chart?*: nothing is ticked, and the earlier
      note has its *Tick these*. Say whether it was clear why.
- [ ] With the sheet open, untick an entry, then add to it and sign. The sheet is read again: the entry is still
      unticked, and its new part is on it.
- [ ] Start a note and leave it unsigned in the editor. *Wrong chart?* names it under *Stays* as *Not signed yet, so it
      stays here. Sign it, then tick it here, and it can move too.* Sign it with the sheet open: it comes onto the list
      unticked, and the line beside *Sign and move* names it. Say whether you would have missed it.
- [ ] The same with a medication line: chart one and leave it unsigned. *Wrong chart?* names it under *Stays* as *Not
      signed yet…*. Sign it in *Medications* with the sheet open: the sheet is read again, the line comes onto the list
      unticked, and the line beside *Sign and move* names it. **A line still said to be unsigned after it was signed is
      the finding:** it would stay on the wrong chart without a word.
- [ ] Another terminal. As `dr-b` write a correct note on *A* here, sign it and close the chart. At a second terminal,
      as `dr-b`, record an allergy on *A*. Back here, open *A* and press *Wrong chart?*: NOTHING is ticked. The note has
      its group with *Tick these*; the allergy is under *at other times in the last 24 hours*. Say whether it was clear
      what to tick.
- [ ] Press *Wrong chart?* in the moment after pressing a medication Sign or a sign-off, before its outcome has
      settled: the bottom line keeps what that act said and ADDS *Something on this chart is still being signed or
      saved…*, and that sentence goes once the act is done.

**Measurement 3 — a dose, and a second signature.** As `dr-b` chart a stat order on *A* (section 36), as `nurse-a`
record it as given with a *Time given* an hour before now, and as `dr-b` write a note.

- [ ] *Wrong chart?*: the medicine names the nurse's dose and asks who received it, with no answer chosen. The dose is
      named by the time it was GIVEN, the time its row in *Medications* shows, not by the time it was charted. Under
      *Also holds* there is one line for the dose and none for a stop. *Sign and move* stays down until it is answered.
      Answer *this patient*: the line loses its tick and says why.
- [ ] Answer *the patient on the other chart*, and move both. The outcome says *Moved 1 entry. 1 waits for a second
      person's signature:* with the medicine and the reasons. The medicine is still on *A* with the tag *may be another
      patient's* on its row in *Medications*, and the light lists it.
- [ ] The front door's tray lists the waiting medicine. Since slice 5c-3 it is countersigned there (section 49). Write
      down how long that took, and whether the outcome on *A* should have said where it is done.

**Measurement 4 — the check after the move.** Give *B* a recorded allergy to a drug (section 29), then chart that drug
on *A* and move it to *B*.

- [ ] The outcome says *Check these medicines on the chart of {B's name}*, with the drug and the warning. All of it, and
      *Open {B's name}*, can be read at 1000 × 720 without scrolling the page: yes / no.
- [ ] The other way round: chart the drug on *B*, record the allergy on *A*, move the allergy. The same warning.

**Measurement 5 — refusals.**

- [ ] With the sheet open, add to one of its notes at a second terminal and sign. Press *Sign and move*: *Not moved: this
      entry has changed, or is not on this chart now. The sheet has been read again.*, with that note named, before the
      passphrase is looked at (type a wrong one). The destination, the reason and the other ticks are kept.
- [ ] A wrong passphrase: refused, nothing moved, the sheet still open with every choice kept.
- [ ] Put the workstation to sleep with *A* open, wake it and press *Wrong chart?*: the entries are listed, none is
      ticked, and the sheet says why.

**Keyboard and screen reader** (VoiceOver on macOS, keyboard only):

- [ ] *Wrong chart?* and each *Move to the correct patient* are reached by the keys that reach the other buttons. VoiceOver
      reads the second as "Move to the correct patient: {the entry}".
- [ ] The sheet opens with the focus on its heading. Tab walks the destinations, *Another patient*, each tick, the dose
      answers, the reason and *Sign and move*. Each tick is read with its entry's words.
- [ ] *Sign and move*, while it is down, is read with what it waits for. What it waits for is also heard by itself each
      time it changes (after a tick, an answer, a pick), as are the sheet's notices when it has been read.
- [ ] With two medicines that each hold a dose, each question about doses is read with its own medicine's words.
- [ ] Escape closes the sheet, and the focus is on the button that opened it.
- [ ] After a move the outcome is heard. Record whether it is read twice (#1299).
- [ ] No dialog appears at any point.

**What could not be run here.** Every stopwatch figure, VoiceOver and the real window need a human. The read, the set
move and the check after it were run against throwaway databases by DB-gated tests, as the window's own login. The page
was walked headlessly in Chromium and WebKit against a stubbed `invoke`, fourteen walks, all passing in both (scratch,
not committed): what is ticked, what is sent, ticks after a re-read and after a failed one, a blank reason, refusals, an
unknown outcome, focus, Escape and late answers. **Those walks were made before the final review's changes to the page
and were not made again:** the re-read after a medication is signed, the sentence added to the bottom line, the live
regions and the dose question's description rest on tests that read the page's source, and on the boxes above.
`TEMPLATE.md` carries a matching block (*The move sheet*).

## 49. Countersign a set with one signature (reattribution slice 5c-3, ADR-0128)

**What this section is for.** A countersigner opens one group at the front door, reads every entry, unticks what they do
not agree to and signs once. This is the measurement the slice's paper-parity benchmark owes. Paper counterpart: the
records officer handed a bundle of misfiled sheets with one refiling slip reads each sheet against both folder labels
and initials the slip once. Paper *N* = 2, however many sheets (read them, initial the slip) → forced *M* = 1 (one
signature; each countersign is its own signed event, at no extra act) → window *K* = 2 (open the group, press
*Countersign N*). The ticks are not a confirmation: all of them stand when the group opens. **Live only**: a `--mock`
window has no waiting moves, so the tray stays hidden. **Not yet run by a human; every box below is open.**

**Budgets (the slice plan's §1.2).**

| Gesture | Start | Stop | Budget |
|---|---|---|---|
| Countersign three entries, one of them a medication line, reading included, the passphrase typed once | the click that opens the tray | *Countersigned 3 entries. They now read on the "To" chart.* | **≤ 30 s** |
| From the light to the group | the press on *Show it at the front door* | the group open, the focus on it | **≤ 5 s** |
| Countersign one waiting note | section 44's | section 44's | **≤ 15 s** (section 44's) |

**A figure outside its budget, an entry signed for that was not read, or a refusal that does not say what to do, is the
finding: file an issue; never adjust the budget.**

**Setup.** Section 47's setup (`nurse-a`, `dr-b`; `cs-d` with the countersigner right; `rec-c` with a key file; patients
*A* and *B* with different names), on a node at generation 99 with a window built from this commit, launched **without**
`--key-hold-seconds`, so that the passphrase is typed for each act. In what follows *a waiting set* means: as `nurse-a`,
on *A*, sign a short note, record a drug allergy, and chart a stat order and record it as given with a *Time given* an
hour before now (section 36). Then, as `dr-b`, press *Move to the correct patient* on each of the three in turn, pick
*B* and press *Sign and move*, answering *the patient on the other chart* for the dose. Each waits, because the entries
are another person's. Leave the offered reason as it is. Use another drug for each set, and one that *B* has no allergy
to, except where a box says otherwise.

**Measurement 1 — three entries, one signature (≤ 30 s).** Five runs, each on a new waiting set, by somebody who has not
seen that set. Put `cs-d`'s Staff ID in the signer strip, without the passphrase.

- [ ] The tray reads *Moves waiting for a second signature (3)*: it counts moves, not groups. Opened, it holds ONE line,
      *3 entries · moved by {dr-b's name} · recorded here from {time}* (without *from* when all three times read the
      same).
- [ ] Open it. Both patients are named once, each with *Open*, then *Basis:* and *Why:*. Each of the three entries has a
      tick box, ticked, and its own words: the note's text with its time and *signed by …*, the allergy, the medicine.
      Nothing has to be opened again to be read.
- [ ] Under the medicine: *In this move, named here and not shown in full:*, then a line for *the entry itself* and one
      for *a dose recorded as given*, each with who is named on it. The dose is named by the time it was GIVEN. No line
      says *a stop*. Under them: *The mover states that the patient on the "To" chart received every dose recorded as
      given.*
- [ ] Read all three, type the passphrase, press *Countersign 3*. Record the time from the click that opened the tray to
      *Countersigned 3 entries. They now read on the "To" chart.*: ____ s ×5.
- [ ] Under the outcome stands *To:* with *B*'s name, *Born:*, *Age:*, *Sex at birth:* and *Open*, although the group is
      gone. Say whether it was clear whose chart was meant.
- [ ] Press that *Open*: *B* opens. The note, the allergy and the medicine are there, and none of them is left on *A*.
      The light of *B* names `cs-d` as the countersigner of each of the three.
- [ ] Ask the person timed what they signed for. Write down whether they name all three, and whether anything in the
      group was not understood.

**Measurement 2 — a part of the set.** On a new waiting set.

- [ ] Untick the note: the buttons read *Countersign 2* and *Decline 2*. Untick all: both are down. Tick two again and
      press *Countersign 2*: *Countersigned 2 entries. …*. The third still waits; its line now reads as a single move's.
- [ ] **An untick is kept.** On a new waiting set untick the allergy, close the group and open it again: the allergy is
      still unticked and the button reads *Countersign 2*. Now close the whole tray, open it and the group: all three
      are ticked again. Say whether you expected that.
- [ ] On another waiting set, press *Decline 3*: *Declined 3 entries. The moves were withdrawn.*, one signature. All
      three are on *A* and can be moved again.
- [ ] **A group of one.** With one waiting note, the line reads *A note · moved by … · recorded here …*. Opened, it has
      no tick box, and the buttons are *Countersign* and *Decline* without a number.
- [ ] Two movers: with a waiting set of `dr-b`'s, have `rec-c` move a second allergy of `nurse-a`'s from *A* to *B* at
      the console (section 47's Setup, step 2). The tray holds two lines, and one signature never covers both.
- [ ] A group that needs particular care: as `dr-b`, move two notes from *A* to a training patient (section 42). The
      line says *needs particular care* and stands first. Opened, the floor's reason is under *Needs particular care
      because:*, before the entries.

**Measurement 3 — an entry that cannot be countersigned.** On a new waiting set, as `nurse-a`, sign an addition to the
note on *A*.

- [ ] Open the group. The note has no tick box. It says *This has changed since the move was filed, so it cannot be
      countersigned: Decline withdraws it, and the mover can file it again.*, and has a *Decline* of its own. The others
      are ticked and the button reads *Countersign 2*.
- [ ] Press the note's own *Decline*: *Declined. The move was withdrawn.* The other two still wait, whatever was ticked.
      Say whether it was clear, before the press, which entries it would decline.
- [ ] Only with two nodes that sync with each other (section 45, Measurement 3); otherwise mark this box *not run*. This
      node's own door refuses a second move of an entry that waits, so the other has to come from a peer: with the sync
      stopped, move the same note of *A* at each node, then sync. Neither of the two can be ticked, and each says
      *Another waiting move names this same entry. Decline one of them, and the other can be countersigned.*

**Measurement 4 — refusals.** Each on a waiting set whose group is open at this window. After each refusal the group is
open again with the ticks as they were left.

- [ ] A wrong passphrase: refused, and all three still wait.
- [ ] As `nurse-a`, at a second terminal, sign an addition to the note. Press *Countersign 3* with a WRONG passphrase:
      the refusal begins *A note, recorded here {time}:* and says that it has changed. It is said before the passphrase
      is looked at.
- [ ] As `dr-b`, at a second terminal, withdraw one of the three (the light of *A*, *Withdraw the move*). Press
      *Countersign 3*: *One of these moves no longer waits for a second signature. The group has been read again.*, and
      nothing was signed.
- [ ] **Gone before the group is opened.** Open the tray and leave the group closed. Withdraw one of its moves at the
      second terminal, then open the group here: *One of these moves no longer waits for a second signature. The group
      has been read again.* stands above the tray, and the group opens by itself with the other two. It happens once:
      nothing opens and closes again.
- [ ] **During a press.** With two groups open, press *Countersign 3* in one. Until the answer comes, every button and
      tick box that acts on a move is down in both. Afterwards open the other group again: its buttons work.
- [ ] As `nurse-a`, at a second terminal, start *Add to this note* on the note, type a few words, wait two seconds and
      leave it unsigned. Press *Countersign 3*: *Nothing was countersigned. The node refused a note, recorded here
      {time}:*, then the floor's sentence about the open addition. All three still wait. Untick the note and press
      *Countersign 2*: it goes through.
- [ ] Put `dr-b` (the mover) in the strip and press *Countersign 3*: refused in the floor's words. The refusal names one
      entry, and unticking that one does not help. Say whether the floor's sentence made clear that the signer was the
      trouble and not the entry.
- [ ] With the group open, have `dr-b` move one more entry of `nurse-a`'s from *A* to *B* at the second terminal. Press
      *Countersign 3*: three are countersigned and the fourth still waits. Nobody signed for it.

**Measurement 5 — a move already in effect (throwaway database only).** On a new waiting set, run section 45's SQL (its
Measurement 4) on the note's move.

- [ ] Open the group. The note has no tick box and none of its own words. It says *This move is already in effect here
      without a countersignature that counts. Declining withdraws it, and the entry goes back unless another move holds
      it too.*, with a *Decline* of its own.
- [ ] As `nurse-a`, on *B*, start *Add to this note* on that note and leave it unsigned. As `cs-d`, press the note's own
      *Decline* with a WRONG passphrase: refused, *Someone is still writing an addition to it, on the "To" chart or one
      linked to it. Declining would leave that behind. Ask them to discard it: once it is signed, the move cannot be
      declined here.*
- [ ] As `nurse-a`, sign that addition. Press *Decline* again: refused, *Something was added to it on the "To" chart
      since. Declining would leave it behind. Ask whoever runs the node.*
- [ ] On another waiting set, run the SQL on its note's move and add nothing. The note's own *Decline*: *Declined. The
      move was withdrawn.*, and the note is back on *A*.

**Measurement 6 — the check after the countersignature.** Give *B* a recorded allergy to a drug (section 29). As
`nurse-a` chart that drug on *A*, and a note; as `dr-b` move both to *B*.

- [ ] *Countersign 2*: under the outcome stands *Check these medicines on the "To" chart:*, with the drug and the
      medication list's own warning. It can be read at 1000 × 720 without scrolling the page, with the *To* line under
      it: yes / no.
- [ ] Press *Open* on that *To* line, read *B*'s medication list, then *Find another patient*. Back at the front door
      the warning and *B*'s name are still there and *Open* is gone. Write down how you would get back to *B*, and
      whether you missed the button.
- [ ] Countersign another set: the warning goes with the next press. Say whether you would have needed it longer.
- [ ] The other way round: chart the drug on *B*, as `nurse-a` record the allergy on *A*, as `dr-b` move the allergy,
      countersign it. The same warning.
- [ ] Write down what you would do next as the countersigner, when the patient on *B* is not yours. Nothing tells the
      treating clinician but the mark in *B*'s own medication list.

**Measurement 7 — from the light to the group (≤ 5 s).** With a waiting set, open *A* and press the light.

- [ ] Each of the three items has *Show it at the front door*. Press it on the medicine's: the chart closes, the tray is
      open, the group is open and its line holds the focus. No outcome of an earlier press stands above it. Time from
      that press: ____ s ×5.
- [ ] The same from *B*, where the items say only what kind of thing is waiting.
- [ ] Leave the light's panel open on *A*, countersign that move at a second terminal, then press the button here: the
      front door says *This move no longer waits for a second signature.*
- [ ] On the item of a move that was declined, and on one that was countersigned, there is no such button.

**Keyboard and screen reader** (VoiceOver on macOS, keyboard only):

- [ ] The group's line is read as its words, and as collapsed or expanded. Space opens it.
- [ ] Tab walks *Open* (From), *Open* (To), each tick, then *Countersign 3* and *Decline 3*. Each tick is read with its
      entry's kind and time. Each button is read with its group's line, and an entry's own *Decline* with that entry's
      kind and time as well.
- [ ] With VoiceOver's own navigation, a medicine's named events are read as a list after the sentence above them.
- [ ] After a change of the ticks, the button's new number is read when the focus reaches it.
- [ ] After *Show it at the front door* the group's line is read, with no key pressed.
- [ ] After a countersignature the outcome is heard, and what the check found with it. Record whether it is read twice
      (#1299), and where the focus is once the group has gone.
- [ ] After a refusal the refusal is heard. The focus does not go to the group that is open again (ADR-0128): note where
      it is, and how many keys bring it back.
- [ ] **Plain Tab.** With macOS's *Keyboard navigation* setting as you found it, then turned on: record whether each
      tick and each button is reached. A control no key reaches is the finding.
- [ ] No dialog appears at any point.

**What could not be run here.** Every stopwatch figure, VoiceOver, plain Tab under macOS's settings and the real window
need a human. The group's read, the two sets, the verdicts before the key, the decline of a move in effect and the check
afterwards have DB-gated tests against throwaway databases (`countersign_tray/*_db_tests.rs`,
`crates/cairn-node/tests/reattribution_followup_set.rs`). The page was walked headlessly in Chromium and WebKit against
a stubbed `invoke` (scratch, not committed), sixteen scenarios, all passing in both; the walk cannot show how the real
window passes a command's arguments, a real key or a real node. It was made before the last changes to the page: the
*To* line under the outcome, the sentence about a move that has gone, the unticks kept while the tray is open and the
buttons down in every group rest on tests that read the page's source, and on the boxes above. That a set can deadlock
with a peer's follow-up (#1503) was read from the lock order; neither a test nor this section makes it happen.
`TEMPLATE.md` carries a matching block (*Countersign a set*).
