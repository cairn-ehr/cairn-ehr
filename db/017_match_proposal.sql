-- db/017_match_proposal.sql
-- §5.2 advisory match-proposal worklist (matcher piece B2 output).
--
-- WHAT: the durable, advisory output of the probabilistic matcher — one row per scored
-- patient pair the matcher thinks MIGHT be the same person. A review UI reads it; the
-- (future, §5.7) link-apply seam (piece C) consumes it.
--
-- ADVISORY, NOT A SAFETY GATE. There is no validated submit door here and no
-- submit_event involvement: a bad row is a bad PROPOSAL a human reviews, never record
-- corruption. The safety-critical floor is db/016 (cairn_match_veto), which the matcher
-- CALLS before writing; this table only records the advisory verdict.
--
-- Additive: no event-format change, no submit_event change. Reads nothing.
--
-- ONE RULE IS ENFORCED ON THIS TABLE ALL THE SAME, and it lives in db/088 (section 5): no open
-- proposal between a synthetic patient's chart and a real patient's (ADR-0115). It is a
-- trigger there, not here, because it calls a function that file defines.
--
-- WRITERS — five sites, two languages. The Python matcher INSERTs the proposal and retracts
-- it (pipeline/db.py upsert_proposal / retract_pending_proposal), as a role granted
-- cairn_agent by the GRANT at the foot of this file. The Rust apply seams then move
-- `status` — chart_link.rs's assert_link_in_tx (the one human-judgement writer: C2's
-- apply_accepted_proposal and R2a's link_charts/unlink_charts both go through it) and
-- auto_apply.rs (C2b, ×2); auto_apply
-- runs on an OWNER connection, not cairn_agent, because its caller must also enroll the
-- per-epoch matcher actor and the db/004 trust-anchor floor deliberately bars cairn_agent
-- from enroll_actor (see matcher_actor.rs). Ownership bypasses the GRANT, so that path does
-- not depend on it at all.
--
-- Note `band` specifically: only the Python pipeline ever writes that COLUMN — the Rust
-- seams touch status/applied_event_id/updated_at and never band. That is what makes the
-- CHECK below a guard against a writer nobody has written yet, rather than against an
-- existing one. This list used to read "only the Python pipeline writes here", flatly, which
-- was already false when the C2/C2b seams landed and is corrected here (#79); keep it
-- current, because two comments below reason about who writes.

CREATE TABLE IF NOT EXISTS match_proposal (
    -- The pair is stored in canonical (least, greatest) order so it is a natural unique
    -- key and the whole table is symmetric: propose(a,b) and propose(b,a) touch one row,
    -- mirroring cairn_match_veto's symmetry. The CHECK enforces the ordering invariant.
    patient_low        UUID    NOT NULL,
    patient_high       UUID    NOT NULL,
    score_total        DOUBLE PRECISION NOT NULL,
    -- The matcher's IMMUTABLE propose-time assessment ('auto_candidate' | 'review'). It is
    -- NOT the disposition axis: when C2b (cairn-node::auto_apply) re-checks the veto and
    -- finds a pair vetoed since propose, it moves `status` to 'review' but leaves `band`
    -- unchanged (the matcher still assessed it auto_candidate). A human-review worklist must
    -- therefore filter on `status`, not `band`.
    -- CONSTRAINED, unlike `status` below: the two band values are owned by the Python
    -- `cairn_matcher.pipeline.banding.Band` enum and that set is CLOSED, so a CHECK costs
    -- nothing and stops a writer that is NOT the matcher pipeline (a psql session, a
    -- migration script, a future service) storing a band no reader can interpret (#79).
    -- Named, not auto-named, so the paired ALTER below can find it idempotently.
    band               TEXT    NOT NULL
        CONSTRAINT match_proposal_band_check CHECK (band IN ('auto_candidate','review')),
    veto_findings      JSONB   NOT NULL,   -- cairn_match_veto rows, verbatim (explainability)
    evidence           JSONB   NOT NULL,   -- per-field MatchScore breakdown (explainability)
    matcher_version    TEXT    NOT NULL,   -- cairn_matcher version + config digest (ADR-0014)
    -- The disposition axis: 'pending' -> human 'accepted'/'rejected'/'applied' (C2) or
    -- matcher 'auto_applied'/'review' (C2b) or matcher 'retracted' (the pair dropped below
    -- the review floor after being surfaced — e.g. a §5.4 forced-REVIEW Doe was identified,
    -- issue #135; matcher-owned and reversible: a genuine re-proposal reverts it to
    -- 'pending').
    --
    -- CONSTRAINED since #744; it was deliberately open before, so a later slice could add a
    -- disposition without a schema change. That openness failed in the dangerous direction:
    -- db/057's match_proposal_open lists the OPEN statuses, so a status no reader recognises
    -- (a typo in any writer, a raw-SQL session) silently reads as CLOSED, and a possible
    -- duplicate reaches neither the banner nor the worklist — while "no banner" must only ever
    -- mean "checked, none open". The guarded ALTER below makes widening one edit to its list.
    -- A NEW STATUS NEEDS: this list, the guarded ALTER's list and `want` literal, db/057's view
    -- if it is open, and chart_link.rs's OPEN_PROPOSAL_STATUSES if a human judgement resolves it.
    status             TEXT    NOT NULL DEFAULT 'pending'  -- disposition (see band note above)
        CONSTRAINT match_proposal_status_check CHECK (status IN
            ('pending', 'accepted', 'review', 'rejected', 'applied', 'auto_applied', 'retracted')),
    created_at         TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    -- NO UPDATE TRIGGER, DELIBERATELY (#79). EVERY writer listed in the header sets
    -- updated_at = clock_timestamp() explicitly today: db.py's upsert_proposal (in its
    -- ON CONFLICT DO UPDATE arm) and retract_pending_proposal, plus chart_link.rs's
    -- assert_link_in_tx and auto_apply.rs (×2). A BEFORE UPDATE trigger would be more robust against a future
    -- writer that forgets — but this is the advisory tier, where a stale updated_at costs a
    -- worklist a wrong sort order, never record integrity, and the project keeps in-DB
    -- machinery for the safety-critical floor (ADR-0001's "fat Postgres" is about the
    -- floor, not about advisory bookkeeping). Recorded here so a future reader does not add
    -- one as a "bug fix". The condition that flips the trade is a writer that FORGETS the
    -- column — not merely an additional writer, of which there are already five.
    updated_at         TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (patient_low, patient_high),
    CHECK (patient_low < patient_high)
);

-- #207 paired-ALTER discipline. The CREATE TABLE above is IF NOT EXISTS, so on a database
-- that already has match_proposal it is a no-op and the inline CONSTRAINT never lands —
-- the table would stay unconstrained forever while the file *looks* like it constrains it.
-- Every schema file is replayed on each connect, so this block must be idempotent.
--
-- GUARDED ON THE DEFINITION, NOT THE NAME. The obvious `IF NOT EXISTS (… conname = …)`
-- form (which db/041 still uses — filed as issue #315) is subtly wrong for a set that can
-- WIDEN: once the constraint
-- exists, a later edit to the value list is silently skipped on every database that already
-- has it, so a new band would be storable only on freshly-created databases. Both test
-- suites build their databases fresh, so neither could ever catch that — it would surface
-- only on long-lived rigs and real nodes. Comparing the deparsed definition instead makes a
-- STALE constraint converge like an absent one. Steady state stays free: one catalog read,
-- no lock, no table scan. db/tests/017 pins both halves (convergence AND the write-free
-- steady state, via constraint oid stability).
--
-- ADDED `NOT VALID`, DELIBERATELY. A plain ADD validates every existing row, so ONE
-- uninterpretable band on this ADVISORY table would abort the schema load, which
-- connect_and_load_schema treats as fatal. That takes out `init`, `restore`, `reproject`
-- and `deferred` — provisioning and recovery, i.e. exactly the commands an operator reaches
-- for when something is already wrong. (`serve`/`run` use plain db::connect and never replay
-- the schema, so a RUNNING node would not notice.) Losing the recovery paths over an
-- advisory worklist row still inverts availability-over-consistency. NOT VALID
-- enforces the CHECK on every future INSERT/UPDATE (which is the entire point — it guards
-- against a writer that is not the matcher) while leaving any pre-existing junk row alone
-- to be found by a query rather than by an outage. It also skips the validation scan.
DO $$
DECLARE
    -- What Postgres deparses `CHECK (band IN ('auto_candidate','review'))` back to. If a
    -- future PG version changes that rendering, the oid-stability test in db/tests/017
    -- fails loudly rather than letting this block re-add the constraint on every connect.
    want CONSTANT text :=
        'CHECK ((band = ANY (ARRAY[''auto_candidate''::text, ''review''::text])))';
    have text;
BEGIN
    -- Strip the NOT VALID suffix before comparing: the constraint this block adds carries
    -- it while the one the CREATE TABLE above adds does not, and both are up to date.
    SELECT regexp_replace(pg_get_constraintdef(oid), '\s+NOT VALID$', '') INTO have
      FROM pg_constraint
     WHERE conname = 'match_proposal_band_check'
       AND conrelid = 'match_proposal'::regclass;

    -- NULL (absent) or a different expression (stale) both converge to the current set.
    IF have IS DISTINCT FROM want THEN
        ALTER TABLE match_proposal DROP CONSTRAINT IF EXISTS match_proposal_band_check;
        ALTER TABLE match_proposal
            ADD CONSTRAINT match_proposal_band_check
            CHECK (band IN ('auto_candidate','review')) NOT VALID;
    END IF;
END $$;

-- #744 — the same paired, definition-guarded, NOT VALID ALTER for `status` (the column note
-- above says why it is constrained at all). Every reason given for the band block applies
-- unchanged, NOT VALID above all: a pre-existing row with an unrecognised status must never
-- become a schema-load outage on the recovery commands. NOT VALID does not make such a row
-- harmless, though: the next UPDATE of it (the matcher's ON CONFLICT refresh, auto_apply's review
-- move) raises 23514 and so stalls that pair's duplicate check, loudly, until the row is repaired
-- by hand. Only a raw-SQL write could have left one — every writer in the tree has always set a
-- listed status. Pinned by
-- db/tests/017 (installed on an existing table, write-free once current, every writer's status
-- storable, a misspelt one refused).
DO $$
DECLARE
    want CONSTANT text :=
        'CHECK ((status = ANY (ARRAY[''pending''::text, ''accepted''::text, ''review''::text, '
        '''rejected''::text, ''applied''::text, ''auto_applied''::text, ''retracted''::text])))';
    have text;
BEGIN
    SELECT regexp_replace(pg_get_constraintdef(oid), '\s+NOT VALID$', '') INTO have
      FROM pg_constraint
     WHERE conname = 'match_proposal_status_check'
       AND conrelid = 'match_proposal'::regclass;
    IF have IS DISTINCT FROM want THEN
        ALTER TABLE match_proposal DROP CONSTRAINT IF EXISTS match_proposal_status_check;
        ALTER TABLE match_proposal
            ADD CONSTRAINT match_proposal_status_check
            CHECK (status IN ('pending', 'accepted', 'review', 'rejected', 'applied',
                              'auto_applied', 'retracted')) NOT VALID;
    END IF;
END $$;

-- #747 — the duplicate banner's read (duplicate_review::open_proposals_touching) runs on every
-- chart open and asks "which proposals have one side among these charts". The primary key
-- serves the patient_low side; this serves patient_high. Without it that read is a full scan,
-- which on a hub running the background sweep grows with every proposal ever made.
-- NOT PARTIAL on the open statuses, deliberately: a partial predicate would be one more copy of
-- db/057's open-status list (the `status` note above already names four places a new status
-- must reach), and letting it drift would silently bring the full scan back. A chart has few
-- proposals in any status, so the closed rows an index lookup also visits cost nothing.
CREATE INDEX IF NOT EXISTS match_proposal_high_idx ON match_proposal (patient_high);

-- Readers. cairn_agent (db/004) reads the worklist; it WRITES nothing here since #1227: every
-- window login inherits cairn_agent, so the matcher's INSERT/UPDATE belong to cairn_matcher
-- (db/089, which also revokes them from a database loaded before it), and the window moves a
-- proposal only through db/089's settle door. Retraction is a status UPDATE ('pending' ->
-- 'retracted'), never a DELETE: the advisory row's history is preserved, so no DELETE is granted.
GRANT SELECT ON match_proposal TO cairn_agent;
