# Contributing to Cairn

The full contribution guide and project governance live in one place:

### → [docs/principles/GOVERNANCE.md](docs/principles/GOVERNANCE.md)

A few essentials up front:

- **Clinical realism is a first-class contribution.** A well-described front-line failure mode — the
  workflow, its paper-era counterpart, exactly where it breaks, and the honest outcome it should have
  — is a genuine contribution, no code required. Open an issue.
- **The architecture spec is complete; the first clinical surface is under construction.** Much
  contribution is still design work on the Markdown spec under `docs/spec/`, but there is now a Rust/Cargo
  workspace (`crates/`, `extensions/`, `db/`) and an advisory Python matcher (`matcher/`), both with tests
  and CI gates (see *Continuous integration* below). Load-bearing decisions are recorded as immutable
  [ADRs](docs/spec/decisions/README.md) — read the relevant one before reopening a settled question.
- **AGPL-3.0, inbound = outbound, DCO not CLA.** Contributions are under the
  [AGPL-3.0](LICENSE); sign off every commit (`git commit -s`) per the
  [Developer Certificate of Origin](https://developercertificate.org/). The project deliberately uses
  **no CLA** — keeping the copyleft strong and the project uncapturable.
- **The mission is the tie-breaker**, and **paper-parity is the governing law**: no clinical workflow
  may be slower, harder, more cognitively demanding, or impossible than its paper equivalent.

## Running the tests locally

`cargo test --workspace` builds and runs everything, but a large part of this repo's test suite is
**DB-gated**: it needs a local PostgreSQL 18 with the `cairn_pgx` extension installed, reached
through three connection strings.

| Variable | Database | Needed by |
|---|---|---|
| `CAIRN_TEST_PG` | `cairn_test` | every in-DB floor / projection / identity / medication suite |
| `CAIRN_TEST_PG2` | `cairn_test2` | the multi-node convergence and schema-subset suites |
| `CAIRN_TEST_PG3` | `cairn_test3` | the three-node federation acceptance test |

`scripts/run-db-gated-tests.sh` bakes all three in and also runs the `db/tests/*.sql` mirrors — it is
the one command for the database slice of the local gate.

**Without a database, declare it: `export CAIRN_ALLOW_DB_SKIP=1`.** Every DB-gated test self-skips
when its connection string is missing, and a skipped test prints `ok` — so a run that proved nothing
is byte-identical to one that proved everything. `db_gate_actually_ran.rs` closes that by failing
when a gate variable the suite reads is unset, and it **fails closed**
([#450](https://github.com/cairn-ehr/cairn-ehr/issues/450)): an absent opt-out is not permission, and
neither is `CAIRN_ALLOW_DB_SKIP=false`. Only `1`/`true`/`yes`/`on` opts out. The same variable and
the same rule cover the matcher's Python DB-gated suite
([#451](https://github.com/cairn-ehr/cairn-ehr/issues/451)).

The guard binds **per-crate runs too**, not just the workspace one
([#481](https://github.com/cairn-ehr/cairn-ehr/issues/481)): a test binary only runs when its own
crate is tested, so until that issue `cargo test -p cairn-sync` reported `101 passed` with no
database in sight. Both crates that hold DB-gated tests now pull in one shared guard module rather
than keeping a copy each, and a test derived from the tree fails by name if a third crate grows
DB-gated tests without binding it.

You lose real coverage by setting it — that is the point of having to say so. The pure Rust crates
and the matcher's pure suite (`cd matcher && uv run pytest`, never venv/pip) still run in full.

### Local hooks — enable once per clone

```sh
git config core.hooksPath .githooks
```

- **`commit-msg`** runs `scripts/check_closing_keywords.py` on the message *before* the commit
  exists. CI checks the same thing on the PR, but by then the slip is in a pushed commit and the
  only fix is a force-push.
- **`pre-commit`**, when a `Cargo.toml`/`Cargo.lock` is staged, refuses if any of the three Cargo
  trees (root, `cairn-gui`, `extensions/cairn_pgx`) has a stale lockfile — the GUI and pgrx trees
  path-depend on root crates, and before this only CI's `--locked` GUI clippy noticed.

`.claude/settings.json` also wires a Claude Code **Stop hook**
(`scripts/hooks/claude-stop-unpushed-work.sh`): when a session's branch has commits beyond `main`
that are unpushed or have no PR, it reminds the session once per commit (house rule 8). It stays
silent when `gh` cannot reach GitHub. All three are tested by `bash scripts/tests/git_hooks_test.sh`.

## Continuous integration — the required checks

Every pull request must pass this set of **required status checks** before it can merge to `main`.
Each is a job in a workflow under [`.github/workflows/`](.github/workflows/); the check name is the
job's `name:` and GitHub matches required checks by that **exact name**.

| Required check | Workflow · job | What it gates |
|---|---|---|
| `build` | `docs-check.yml` · `build` | The docs site builds clean (`mkdocs build --strict`). |
| `rustfmt` | `rust.yml` · `fmt` | `cargo fmt --check` across **both** cargo trees (workspace + the `cairn_pgx` extension), against the pinned toolchain (`rust-toolchain.toml`). |
| `cargo-deny` | `rust.yml` · `deny` | AGPL-compatible license allow-list + RUSTSEC advisories + wildcard/source bans (`deny.toml`), on both trees. |
| `ruff + pytest` | `matcher.yml` · `lint-test` | The advisory Python matcher: `ruff check` + the **pure** pytest suite (no database). |
| `clippy + cargo test (cairn_pgx floor)` | `rust.yml` · `test` | The **in-DB safety floor**: builds `cairn_pgx` into a real PostgreSQL 18, then `cargo clippy -D warnings` + `cargo test --workspace` **and** the matcher's DB-gated suite, all with `CAIRN_TEST_PG` set so the gated tests actually run (they self-skip when it is unset). The same job also runs the `db/tests/*.sql` **mirrors** via `scripts/run-db-sql-tests.sh`, and — as its last steps — the **blocking half of the `cargo doc` gate** (root workspace, the `fixtures` feature, and `cairn_pgx`). |

### Where the `cargo doc` gate actually blocks

`cargo doc --no-deps` under `RUSTDOCFLAGS=-D warnings` runs over **all three** cargo trees, but not all
of it blocks a merge, so it is worth being precise rather than implying a uniform gate. A broken docs
build is a gap in the ADR-0021 public API surface, and — the reason [#439](https://github.com/cairn-ehr/cairn-ehr/issues/439)
mattered — it hides every subsequent rustdoc error behind the `-A` flags someone adds to get past it.

| Tree | Runs in | Blocks a merge? |
|---|---|---|
| root workspace (`cairn-event`, `cairn-node`, `cairn-sync`, …) | `test` (last steps) **and** `doc` | **Yes**, via `test` |
| `cairn-medication-view` with `--features fixtures` | `test` (last steps) | **Yes**, via `test` |
| `cairn_pgx` extension | `test` (last steps) | **Yes**, via `test` |
| cairn-gui workspace | `gui` | No — see below |

The root-workspace build is deliberately run **twice**: once in the fast standalone `doc` job for
feedback in under a minute, and once inside `test`, which is a required check. Both of #439's actual
defects were in the root workspace, so relying on the advisory job alone would have let the same
regression merge green.

### Jobs that run but do not yet block

Three jobs run on every pull request and are **not** in `main`'s branch-protection set, so today they can
go red without stopping a merge. Only a repository admin can promote them
([#444](https://github.com/cairn-ehr/cairn-ehr/issues/444)); until one does, treat a red run here as a
blocker by hand. **This table records the branch-protection state as of 2026-09-05** — it lives on
GitHub, not in this repo, so no gate can keep it honest. Verify with
`gh api repos/:owner/:repo/branches/main/protection`, and update this section when #444 lands.

| Check | Workflow · job | What it gates |
|---|---|---|
| `closing-keyword guard` | `closing-keywords.yml` · `guard` | That the PR **title**, its body and its commit messages do not hand GitHub a closing reference the text says is **not** a close — see the section below. Also prints, on every PR, the list of issues the merge will actually close. |
| `clippy + cargo test (cairn-gui)` | `rust.yml` · `gui` | The reference UI's separate cargo workspace — which `cargo test --workspace` does not cover — including the JS/Rust drift guard that is the only compensating control for a webview with no type checking. Also carries the cairn-gui half of the `cargo doc` gate. |
| `cargo doc (API surface)` | `rust.yml` · `doc` | The root workspace's docs build, as a **fast advisory duplicate** of the copy inside `test`. Nothing is gated only here — promoting it buys speed of signal, not coverage. |

Three things that have bitten us, so they are worth stating outright:

- **The floor check's name is deliberately PostgreSQL-version-independent** (`… (cairn_pgx floor)`, not
  `… (PG18 …)`). Encoding the PG major renames the check on every version bump, which *orphans* the
  required name in branch protection — the required check then never reports and every PR is silently
  blocked (this is exactly what a `PG16 → PG18` rename did once). Do not put the PG major in the job name.
- **Run the `db/tests/*.sql` mirrors only through `scripts/run-db-sql-tests.sh`.** They are destructive
  fixtures — several commit, and `017` drops constraints and replays a migration — so since
  [#169](https://github.com/cairn-ehr/cairn-ehr/issues/169) each one refuses any database that does not
  carry the `cairn_scratch_database` marker table, which that script stamps on the throwaway
  `cairn_sqltest` it drops and recreates at the start of every run. The script obeys the marker itself
  ([#411](https://github.com/cairn-ehr/cairn-ehr/issues/411)): it refuses to drop an existing database
  that lacks it, and names the `dropdb` to run by hand if that database is a leftover. Pointing a mirror
  at the shared `cairn_test` by hand used to collide with residue left by a finished `cargo test`;
  pointing one at a real node would have been much worse. Use `-f`, not stdin: psql's `\ir` cannot
  resolve the shared preamble from a piped script.
- **A `db/*.sql` change that removes or reshapes anything the reference window reaches raises the
  floor.** `db/window_door_surface.txt` snapshots every function and column `cairn_window` can reach
  and fails if one vanishes; a new state value in anything the window renders likewise raises the
  floor — add a `WINDOW_FLOOR_LEDGER` entry (`cairn-event`'s `schema_generation.rs`). A door the window
  never faced goes in `db/window_not_facing.txt` with a reason; new doors are recorded with
  `CAIRN_REGEN_DOOR_SURFACE=1 cargo test -p cairn-node --test window_door_surface`.
- **A door the window CALLS lands in a new `db/*.sql` file, never an in-place edit.** A window meets a
  database of its own generation as current whatever that database's content (ADR-0111 decision 2), so
  a door added in place (ADR-0080) lets a new window open a database without it, and fail there with
  "function does not exist". The new file's generation bump makes that window refuse the older
  database instead (`db/087` is the example).
- **Renaming any required job means updating branch protection in lockstep.** Because required checks are
  matched by exact name, changing a job's `name:` without updating `main`'s required-checks list orphans
  the old name. If you must rename, coordinate the branch-protection change with a maintainer.

See [GOVERNANCE.md](docs/principles/GOVERNANCE.md) for the rest — how decisions are made, the
defect-blast-radius rule for code, stewardship of the name, the code of conduct, and responsible
disclosure.

## Writing a PR body: never let a closing keyword touch an issue reference by accident

GitHub closes an issue when a merged PR body, **PR title** or **commit message** puts
`close`/`closes`/`closed`, `fix`/`fixes`/`fixed` or `resolve`/`resolves`/`resolved` immediately before a
reference to it. The title counts because GitHub's merge commit carries it as the commit body — that is
how `(closes #38)` in PR #42's title closed #38 one second after the merge, with nothing in the body or
any commit saying so. The parser reads **adjacency, never meaning**, so each of these closed an issue
while stating the opposite:

| Written | What GitHub did |
|---|---|
| `It does not fix #500` | closed #500 |
| `It does close #101 item 1` | closed #101 — items 2–3 with it |
| `Filed rather than fixed: #534` | closed #534 |
| `## Filed, not fixed` as a heading, then `#449` | closed #449 — and only #449, the first reference under it |

Seven issues were lost this way before anyone noticed — #101, #115, #434, #441, #468, #500, #534 —
including the tracking issue for the disaster-recovery slice then under construction, and one that
stayed wrongly closed for eight weeks. Nothing surfaced it: a wrongly closed issue simply stops
existing as far as triage, a ROADMAP cross-check or a `/techdebt-loop` run can tell.

**The rule: put a word between the keyword and the reference, or use a verb GitHub does not parse.**

- ✗ `does not fix #500` → ✓ `does not address #500`, or `#500 is not fixed by this slice`
- ✗ `Filed rather than fixed: #534` → ✓ `Filed rather than repaired: #534`
- ✗ `closes #101 item 1` → ✓ `closes item 1 of #101 only`
- ✗ a `## Filed, not fixed` heading with issues listed under it → ✓ `## Filed, not repaired`.
  **This is the one that catches people here**, because eight merged PRs have used that heading: a
  blank line does not break the adjacency, so the heading silently closes the *first* issue listed
  beneath it and leaves the rest open — which is exactly what happened to #449.

The conventional-commit scope `fix(#500):` is **safe** — the parenthesis breaks the adjacency, proven
by `fix(#288)` and `fix(#530)` sitting on `main` with both issues open. Keep using it.

`scripts/check_closing_keywords.py` catches the two shapes that have actually bitten us — a denial in
the same clause before the keyword, and a partial qualifier right after the reference — and prints what
the merge *will* close, so an unintended close is visible before the merge button rather than a month
after it. It **cannot** catch every denial: `It fails to fix #500` reads clean to it, so the rule above
stays yours to keep. Run it, and the shell that feeds it, directly with
`python3 scripts/tests/check_closing_keywords_test.py` and
`bash scripts/tests/collect_pr_text_test.sh`.

## CodeQL — advanced setup, and the model pack that keeps it honest

CodeQL runs as **advanced setup**: the workflow is [`.github/workflows/codeql.yml`](.github/workflows/codeql.yml),
its configuration is [`.github/codeql/codeql-config.yml`](.github/codeql/codeql-config.yml), and a **model
pack** at [`.github/codeql/packs/cairn/codeql-models`](.github/codeql/packs/cairn/codeql-models) refines how the
standard Rust queries model this repository's own functions. All three are reviewable in a diff, which is
the point — GitHub's default setup allows no tuning at all, and a permanently red check that nobody can fix
teaches everyone to merge past it. That is how alert #24, a real defect, sat unread for a week (#527).

**Why the model pack exists.** `rust/cleartext-logging` identifies its *sources* by **name**: a call to any
function whose name contains a sensitive word — `key`, `cert`, `secret`, `password`, `identifier`,
`trusted`, … — is treated as sensitive data, and there is no hook to declare a function innocent. A codebase
that names its key-handling functions honestly trips the rule on their harmless return values. The pack
holds one `barrierModel` row per such function, declaring that a specific part of its **return value** is
not sensitive for the `log-injection` taint kind. A row says nothing about the function's arguments, which
stay tainted, and nothing about any other query. The query itself stays fully armed — #24 and #575 are
why.

**When a new alert appears, in this order:**

1. **Read the alert, do not assume it.** `scripts/codeql-alerts.sh` prints the open list (read-only;
   `gh api` is deny-listed and must stay so). *"This operation writes `foo(...)` to a log file"* means the
   source is the **call** `foo(...)`, matched by name. *"writes `bar` to a log file"* names a **variable**
   or **field**, and no row can help — see 4.
2. **Decide whether it is real.** If the printed value genuinely derives from a secret, it is a defect: fix
   the code. #575 is an open example of this shape.
3. **If it is a name-heuristic false positive, add a row** to
   `.github/codeql/packs/cairn/codeql-models/models/cleartext-logging.model.yml`. The row must name the
   function's **return type** in its comment and say why that value is not the secret the name suggests.
   `ReturnValue` is the **call expression**, for `async fn` too — `ReturnValue.Future` alone and
   `neutralModel` were both tried and silently do nothing as barriers. A barrier cannot be narrower than
   the taint: CodeQL taints a tuple or struct built from one tainted part as a *whole*, so `…Field[0]` on
   a tuple return will not intercept it; when a row therefore covers more than what is printed, say what
   else it covers. The binary crate's functions are rooted at the package name with its hyphen
   (`cairn-node::f`), the library's at `cairn_node::module::f`. A row without a stated return type cannot
   be checked by a reviewer and should not be merged.
4. **A variable or field named like a secret** (`patient_id`, `trusted`) cannot be barriered by function
   path. Either the print is fine — a CLI echoing the patient id the operator just typed — and the alert
   is **dismissed in the Security tab** with the reason, or the name is misleading and renaming the local
   is the honest fix. Do not rename a *function* to dodge the scanner.
5. **If a modelled function's return type changes to carry key material, delete its row.** The row is now
   a false statement, and the diff will show it — which is why the reasoning lives in a file rather than
   in an issue thread.

**Reproducing an alert locally** takes about three minutes and needs no CI round trip:
`gh codeql database create db --language=rust --build-mode=none --source-root=crates/<crate>`, then
`gh codeql database analyze db codeql/rust-queries:queries/security/CWE-312/CleartextLogging.ql
--additional-packs=.github/codeql/packs --model-packs=cairn/codeql-models --format=sarif-latest --output=x.sarif`.
The `gh codeql` extension installs a CLI-only distribution, so the packs come from
`gh codeql pack download codeql/rust-queries codeql/rust-all` first. Pin the CLI to the version CI's
`Analyze` log names (`gh codeql set-version <v>`).

**If uploads are rejected with *"cannot be processed when the default setup is enabled"* although the
repository shows advanced setup:** the organization's security configuration is re-applying default setup
over the repository setting. Fix it at the organization (Settings → Code security → Configurations: set
CodeQL default setup to *Enabled with advanced setup allowed* or *Disabled*, and re-apply), then push a
commit: GitHub's own `Analyze (…)` jobs must no longer appear. This cost one round trip on 2026-09-12.

**How the pack is loaded, and why it is not under `packs:` in the config file.** That key resolves pack
*names* from the registry at `database init`, and this pack is unpublished. The workflow's Analyze step
sets `CODEQL_ACTION_EXTRA_OPTIONS` so that `codeql database run-queries` receives `--additional-packs`
(where to look in the checkout) and `--model-packs=cairn/codeql-models` (what to load). That is the
action's documented escape hatch; if it ever breaks, the fallback is publishing the pack to the GitHub
Container Registry and naming it under `packs:`.

## Paper-parity benchmark — a required slice-plan section

Paper-parity is the [governing law](docs/spec/vision.md#12-the-paper-parity-test-normative): §1.2
makes it **falsifiable** — *every clinical workflow must name its paper-era equivalent and benchmark
against it in time, steps, and cognitive load; a workflow that loses to paper is a design defect and
is tracked as one.* To keep that from being enforced by taste, **every slice plan for a slice that
adds or changes a clinical workflow — at any layer, the in-DB floor and event core included — must
carry a Paper-parity benchmark section:**

```markdown
## Paper-parity benchmark (§1.2)

- **Paper counterpart:** <named concretely — e.g. "the drug chart: one signature, one form, one act">
- **Steps (paper → Cairn):** paper N human acts → architecture forces M → UI bundling target K.
  <If M > N: "FAILS parity (architecture defect) → tracked as #NNN.">
- **Time + cognitive load:** budget — <e.g. "re-attest a 6-thread list in ≤ 1 gesture, ≤ 2 s">.
  Unmeasured (no runnable surface); measurement owed by <the slice that first exposes one>.
```

Copy the three limb labels (**Paper counterpart**, **Steps**, **Time + cognitive load**) verbatim —
the enforcing guard matches them exactly, so a re-worded label reads as a *missing* section and fails
the check (loudly and safely — a false-fail is never a false-pass, but it is an avoidable surprise).

Three things make this honest rather than ceremonial:

- **Steps are judged on what the architecture *forecloses*, not on rendered gestures.** Bundling N
  events into one human gesture is a UI/policy job ([ADR-0021](docs/spec/decisions/0021-layering-the-node-api-and-ui-pluralism.md));
  the architecture's duty is only to *not foreclose* it (and ideally promote it). So `M` is the human
  acts the design **forces** — the floor no UI can bundle away. **`M > N` is an architecture defect**
  (file an issue, per §1.2 and house rule 5). `M ≤ N` but a UI exposing more than `K` is a **UI**
  defect, tracked against that UI slice.
- **Only the step-count is binding at plan time.** Steps are countable from the design; *time* and
  *cognitive load* need a runnable workflow. So the section states a step-count claim now and a
  time/load *budget* now, with the measurement owed (and named) by the first slice that ships a
  runnable surface. Declaring a budget we cannot yet measure — rather than fabricating a number — is
  acknowledged uncertainty (principle 4) applied to our own process.
- **Below-the-clinical-surface plans take a forced-rationale escape,** not a checkbox. One line:

  ```markdown
  Paper-parity: not clinical-surface — <substantive recorded reason>.
  ```

  A confirmation-style "N/A" is refused; the reason must be substantive (this is §1.2's own permitted
  friction — a forced-rationale gate, never a click-through — applied to the plan document).

**Enforcement.** A no-DB source-guard test
([`crates/cairn-node/tests/paper_parity_plan_section.rs`](crates/cairn-node/tests/paper_parity_plan_section.rs))
runs inside the existing `cargo test` gate and fails any plan dated on/after 2026-07-24 that carries
neither the section nor a substantive escape line. It is **forward-only** — the plans written before
the rule are the historical record and are left untouched (principle 2). The Tauri reference-client
slice is the first plan it binds.
