# cairn-matcher

The Cairn advisory patient-matcher's **pure scoring core** (piece B1 of the §5.2
matching pipeline). Comparator API contract + culture-neutral comparators + a
Fellegi–Sunter combiner producing an explainable `MatchScore`.

**This is advisory** (fit-for-purpose, §9). It owns no thresholds, no band
classification, no veto logic (that is the in-DB floor, `db/016`), and no link
decision. It only *scores*.

**Pure functions only** — no Postgres, no I/O. Inputs are plain dataclasses. The DB
adapter and the veto-gate call live in the `pipeline/` sub-package (piece B2), and
blocking + the batch sweep (piece B2b) live there too (below); locale comparator packs
remain a later slice (B3). See `docs/superpowers/specs/2026-06-29-matcher-scoring-core-design.md`.

## pipeline/ (piece B2 — advisory pairwise pipeline)

`cairn_matcher.pipeline` connects the pure scoring core to a node's `patient_*`
projections and persists an advisory proposal. It is the only IO-bearing part:

- `adapter.py`, `banding.py` — **pure** (no psycopg); projection rows → `CandidateRecord`,
  and `MatchScore` + db/016 veto findings → a band (`auto_candidate` / `review` / none).
- `db.py`, `runner.py` — Postgres IO; require the optional `pipeline` extra (psycopg).

`runner.propose(conn, a, b)` scores a pair via B1, gates it on the in-DB
`cairn_match_veto` (db/016), and upserts a row into `match_proposal` (db/017). A veto
caps the band at `review` — never an auto-link, never an auto-reject. Below the review
threshold nothing is persisted (the B3 hub duplicate-sweep is the backstop).

### Blocking + batch sweep (piece B2b)

`runner.propose` scores *one given* pair; B2b decides **which** pairs to score across the
whole patient set, so an O(n²) all-pairs comparison is avoided:

- `db.generate_candidate_pairs(conn, *, max_block_size=100)` — a read-only blocking query:
  four passes (shared identifier / exact DOB / shared name token / name-token+birth-year)
  over the `patient_*` projections, deduped to one canonical `(low, high)` pair. The
  `name+year` compound pass is **additive** — it partitions an over-broad single-name-token
  block by birth-year so the sub-blocks survive the cap, and because pairs are deduped across
  passes it can only raise recall. Birth-year is the first 4-consecutive-digit run in the DOB
  value (`substring(value FROM '[0-9]{4}')`), so an ISO value and a day-first import of the
  same person both yield the same year; a DOB with no 4-digit run stays covered by the
  single-token pass.
  A blocking value shared by more than `max_block_size` patients is **skipped and reported**
  (`skipped_blocks`), never silently dropped — a huge block is non-discriminating and the B3
  hub sweep is the backstop.
- `sweep.sweep(conn, ...)` — generates the candidates, closes the read snapshot, then runs
  `propose()` on each (one transaction per pair; idempotent, so re-running is safe and a human
  `status` is preserved). A pair whose `propose()` raises is recorded in the result and
  skipped, never aborting the batch. Returns a `SweepResult` (counts by band, skipped blocks,
  per-pair errors). Blocking is **recall-oriented and advisory**: the SQL tokenizer is
  deliberately simple; the pure scorer remains the source of truth for comparison.

### Tests

- Pure suite (no DB): `uv run pytest`
- Integration (gated): needs PostgreSQL ≥ 18 + `cairn_pgx`; skips when `CAIRN_TEST_PG` is unset:
  `CAIRN_TEST_PG="host=127.0.0.1 port=5532 user=<your-pg-user> dbname=cairn_test" uv run --extra pipeline pytest`

## Eval harness (B3)

Measure the matcher against a labelled dataset (entity clusters = ground truth):

```bash
# scorer/banding metrics over the bundled gold set (pure, no DB):
uv run python -m cairn_matcher.eval

# a named dataset:
uv run python -m cairn_matcher.eval path/to/dataset.json

# also run blocking-recall metrics (needs a DB + the pipeline extra):
CAIRN_TEST_PG="host=127.0.0.1 port=5532 user=<your-pg-user> dbname=cairn_test" \
  uv run --extra pipeline python -m cairn_matcher.eval
```

Scorer metrics (precision/recall/F1 at strict and lenient bands, auto-false-link rate,
missed-match rate, score separation) are the lever for **weight-learning**; blocking
metrics (pair-completeness, reduction-ratio, dropped-true-matches) are the lever for
**compound blocking keys**. On a small hand-authored set these are a regression/tuning
instrument, not a statistical accuracy claim. Dataset format: see
`src/cairn_matcher/eval/fixtures/gold_v1.json`.

### Synthetic volume generator

`gold_v1.json` is small by design; measuring blocking at volume needs a bigger labelled
set without hand-authoring one. `eval/generator.py` (pure, stdlib-only — no psycopg) builds
one at any size: a clean "seed" record per entity plus one corrupted "clone" (cluster size
2), corrupted by one of five operators (DOB reformat, DOB typo, name edit, identifier
mangle, §5.4 estimated-age window). Every seed↔clone pair is **recoverable by
construction** — guaranteed to share at least one blocking key (estimated-age pairs may
need the anchored dob-range passes), repaired if corruption destroys them all — so this measures
blocking recall/reduction at volume, not real-world matching accuracy. Deterministic given
a seed. Generate, then feed straight into the eval CLI above:

```bash
python -m cairn_matcher.eval.generate --entities 200 --seed 1 --out synth.json
CAIRN_TEST_PG="host=127.0.0.1 port=5532 user=<your-pg-user> dbname=cairn_test" \
  uv run --extra pipeline python -m cairn_matcher.eval synth.json
```

Deferred (not built this slice): variable cluster size (>2 records/entity), a deliberately
unrecoverable fraction (to model the hub-sweep floor), hard negatives / scorer-precision
curves, and an A/B pass-toggle in `generate_candidate_pairs` for one-command before/after
comparisons across compound-key changes.

## Running the duplicate check

`cairn-matcher watch` is the commit-time worker: it drains the database's queue of identity changes and
writes `match_proposal` rows. It never links. Run it as a role holding `cairn_matcher` (db/089):

```bash
uv run --extra pipeline cairn-matcher watch    # PG* environment, or --dsn
```

The operator runbook (flags, `cairn-node duplicate-check`, launchd and systemd units) is
`docs/developers/running-the-duplicate-check.md`. To re-measure the per-chart check against a sweep:
`python -m cairn_matcher.eval.measure_check --sizes 2000 10000`.

## Develop

```bash
cd matcher
uv run pytest
```
