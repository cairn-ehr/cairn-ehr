-- db/056_match_pending.sql
-- Repair path R4 (#679, ADR-0076 decision 7): the commit-time duplicate check's queue.
--
-- WHAT: whenever one of the advisory §5.2 matcher's INPUTS changes for a chart (a name, a DOB or
-- sex, an identifier, the §5.4 identity state, a repudiated name, a new chart, or the standing
-- link/unlink between two charts), a NOTICE row
-- is appended here. The node's matcher worker (`cairn-matcher watch`, matcher/) drains the
-- notices: it checks each chart against the population and writes match_proposal rows (db/017).
-- It NEVER links — a hit is a proposal a human resolves.
--
-- WHY APPEND-ONLY NOTICES, NOT ONE ROW PER PATIENT (design page, "R4 — designed 2026-10-04"):
--   * the hook below is a plain INSERT of a fresh bigserial key. It cannot conflict with
--     anything, so it never waits on the worker's open transaction and never raises a
--     serialization error, whatever isolation level a future writer picks. A keyed upsert
--     (ON CONFLICT) would make a clinical write wait behind the worker.
--   * the worker deletes exactly the notice ids it READ (captured before it reads the
--     projections, deleted by id, never by "id <=": a bigserial is assigned at INSERT, not
--     commit, so a slow transaction's lower id can commit mid-check), so a change landing
--     while the chart is being checked survives and is checked again. Deleting "the
--     patient's row" would lose it.
--
-- WHY IT CANNOT FAIL A CLINICAL WRITE ON ITS OWN: structurally, like db/029's collision
-- recorder — no RAISE, no EXCEPTION block, a null guard, an insert that cannot conflict. It is
-- deliberately NOT wrapped in EXCEPTION WHEN OTHERS: a swallowed failure is a silently skipped
-- check. What can still raise (a full disk, a dropped table) would fail the clinical write
-- anyway. It is not free: it adds one small insert, and its NOTIFY adds a brief commit-time
-- serialisation (PostgreSQL takes a cluster-wide lock on the notification queue while a
-- notifying transaction commits). It never waits on the worker.
-- Guarded by crates/cairn-node/tests/match_pending.rs::the_hook_has_no_raising_path.
--
-- WHICH WRITES QUEUE A CHECK: the projection upserts are conditional (DO UPDATE ... WHERE new >
-- old), and a row trigger fires only on a row that actually changes. So normal use queues one
-- notice per real change, an upgrade heal queues only charts whose winner changed, and a
-- `reproject --rebuild`, a restore or a new node's first pull queues every chart (correct: the
-- inputs were rewritten; the worker switches to one sweep for a large backlog).

CREATE TABLE IF NOT EXISTS match_pending (
    id         BIGSERIAL   PRIMARY KEY,
    patient_id UUID        NOT NULL,
    -- 'change': an input changed. 'config': the worker's matcher_version changed (or it ran for
    -- the first time), so every chart is re-checked. Labels the status; does not order the drain.
    reason     TEXT        NOT NULL CHECK (reason IN ('change', 'config')),
    queued_at  TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp()
);
-- The worker's two reads: "the newest notices, grouped by chart" and "the ids of this chart's
-- notices" (it deletes exactly those ids afterwards).
CREATE INDEX IF NOT EXISTS match_pending_patient_idx ON match_pending (patient_id, id);

-- One row, written only by the worker: the matcher_version it last ran (a change re-queues every
-- chart) and last_drained_at, the worker's PROGRESS stamp. Only completed work writes it: after
-- each chart it checks, about every 30 s while a sweep is SUCCESSFULLY scoring pairs, at the end
-- of a sweep that scored at least one pair (or had none to score), and after an empty round.
-- Never at the start of a sweep, during its blocking phase, or for a pair that failed, so a sweep
-- that fails every time (its blocking raises, or every pair raises) and is retried leaves it
-- untouched (ruling R15, review N3). It is both the status line's "last ran" time (the last
-- completed work, which stays earlier while a worker is crash-looping — on purpose) and the
-- "no progress" half of the stalled rule (cairn_duplicate_check_status). Its ABSENCE means no
-- worker has ever run on this node — see cairn_chart_check_pending.
CREATE TABLE IF NOT EXISTS match_worker_state (
    singleton       BOOLEAN     PRIMARY KEY DEFAULT TRUE CHECK (singleton),
    matcher_version TEXT        NOT NULL,
    last_drained_at TIMESTAMPTZ
);

-- The hook. TG_ARGV[0] names the chart-id column (patient_id; subject on the two identity
-- tables; low or high on patient_link). SECURITY DEFINER so every writer — the submit door,
-- the sync door, a restore, a rebuild, a test seeding rows directly — can append a notice
-- without its own grant.
CREATE OR REPLACE FUNCTION cairn_match_enqueue()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
BEGIN
    INSERT INTO match_pending (patient_id, reason)
    SELECT (to_jsonb(NEW) ->> TG_ARGV[0])::uuid, 'change'
    WHERE to_jsonb(NEW) ->> TG_ARGV[0] IS NOT NULL;
    -- One wake-up per transaction: NOTIFY collapses identical payloads within a transaction, so
    -- a rebuild that writes 500k rows wakes the worker once, at commit.
    PERFORM pg_notify('cairn_match_pending', '');
    RETURN NULL;
END $$;
REVOKE EXECUTE ON FUNCTION cairn_match_enqueue() FROM PUBLIC;

-- The matcher's inputs. patient_chart is INSERT-ONLY: db/002 UPDATEs that row for a
-- registration, the legacy patient.amended, and every note.added (last_activity, note_count), so
-- an UPDATE hook there would queue a duplicate check on every note. The matcher reads only the
-- chart list from patient_chart, so a new chart is the only patient_chart event it cares about.
-- A table added here that a moved type writes belongs in db/091's cairn_refold_charts list too.
CREATE OR REPLACE TRIGGER match_enqueue AFTER INSERT ON patient_chart
    FOR EACH ROW EXECUTE FUNCTION cairn_match_enqueue('patient_id');
CREATE OR REPLACE TRIGGER match_enqueue AFTER INSERT OR UPDATE ON patient_name
    FOR EACH ROW EXECUTE FUNCTION cairn_match_enqueue('patient_id');
CREATE OR REPLACE TRIGGER match_enqueue AFTER INSERT OR UPDATE ON patient_demographic
    FOR EACH ROW EXECUTE FUNCTION cairn_match_enqueue('patient_id');
CREATE OR REPLACE TRIGGER match_enqueue AFTER INSERT OR UPDATE ON patient_identifier
    FOR EACH ROW EXECUTE FUNCTION cairn_match_enqueue('patient_id');
CREATE OR REPLACE TRIGGER match_enqueue AFTER INSERT OR UPDATE ON chart_identity_state
    FOR EACH ROW EXECUTE FUNCTION cairn_match_enqueue('subject');
CREATE OR REPLACE TRIGGER match_enqueue AFTER INSERT OR UPDATE ON name_repudiation
    FOR EACH ROW EXECUTE FUNCTION cairn_match_enqueue('subject');
-- The standing identity edge (#755). Not an input the matcher SCORES, but one it SKIPS on
-- (judged.py) and reopens on (an `auto_applied` proposal overruled by an un-attested unlink,
-- ADR-0078). Without these, an agent's unlink — written here or arriving by sync — queued
-- neither chart, so the pair stayed off the banner and the worklist until an unrelated edit or
-- a sweep. A pair row names two charts, so two triggers, one per column. db/018's upsert is
-- conditional on the overlay winner, so an assertion that loses queues nothing. person_member
-- needs no hook: it moves only when patient_link does. A link is never a moved type (db/091).
CREATE OR REPLACE TRIGGER match_enqueue_low AFTER INSERT OR UPDATE ON patient_link
    FOR EACH ROW EXECUTE FUNCTION cairn_match_enqueue('low');
CREATE OR REPLACE TRIGGER match_enqueue_high AFTER INSERT OR UPDATE ON patient_link
    FOR EACH ROW EXECUTE FUNCTION cairn_match_enqueue('high');

-- Has THIS chart been checked since its identity evidence last changed? FALSE only when the
-- worker has run at least once, THIS NODE HOLDS the chart, and no notice for it is waiting.
-- TRUE ("not yet run") otherwise, because each other case would be a false "checked"
-- (principle 4):
--   * no worker has ever run: charts created before db/056 have no notices;
--   * a chart this node has never seen (no patient_chart row): a mistyped id, or a linked member
--     held only on another node (R3's "not held here"). It has no notices because nothing here
--     ever queued one, not because anything checked it;
--   * a notice is waiting.
-- A chart's registration writes its patient_chart row (db/002/047). A chart whose registration
-- has not reached this node yet (a peer's events may legitimately precede it) therefore reads
-- pending even once its names were checked: the imprecise, safe direction — never a false
-- "checked". R5's banner reads this.
-- SECURITY DEFINER because the node's runtime role (cairn_node) cannot SELECT patient_chart, yet
-- it is the role that asks (`cairn-node duplicate-check --patient`, R5's banner). The function
-- answers one yes/no question and returns no row data; EXECUTE is revoked from PUBLIC below and
-- granted only to the two roles that need it.
CREATE OR REPLACE FUNCTION cairn_chart_check_pending(p_patient uuid)
RETURNS boolean
LANGUAGE sql STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
    SELECT EXISTS (SELECT 1 FROM match_pending WHERE patient_id = p_patient)
        OR NOT EXISTS (SELECT 1 FROM match_worker_state)
        OR NOT EXISTS (SELECT 1 FROM patient_chart WHERE patient_id = p_patient)
$$;

-- The node-wide status (cairn-node `duplicate-check`; R5's front door later).
--
-- quiet_age_s: seconds since the OLDEST waiting notice or the worker's last completed work
-- (last_drained_at: after each chart it checks and, throttled, while a sweep scores pairs),
-- whichever is later. NULL when nothing waits. GREATEST ignores a NULL argument, so a worker that
-- has never completed work falls back to the oldest notice's age. The node calls the check
-- "behind" when this passes its threshold: a change has waited that long AND the worker has
-- completed nothing in that time, so it is stopped or stuck.
--
-- WHY NOT NOTICE AGE ALONE (ruling R13): a restore, a `reproject --rebuild` or a matcher-version
-- re-check queues every chart ALL AT ONCE. Five minutes later every notice is old while a healthy
-- worker is still working through the backlog (~9 s a chart at 10 000 records: 500 charts is over
-- an hour); its completed-work stamps are what keep that reading "running", not "behind" — a
-- false alarm would train staff to ignore the line.
-- WHY THE OLDEST NOTICE, NOT THE NEWEST (ruling R17): on a busy node an identity change arrives
-- every few minutes. Measured from the newest notice, those fresh notices would hide a fully
-- STOPPED worker — "running" forever while nothing is checked.
-- VOLATILE (the default): it reads clock_timestamp().
--
-- charts_changing (R7, #742): how many distinct charts have a waiting CHANGE notice. The banner
-- of a chart that is itself already checked shows the "running" line while one waits, because a
-- duplicate registered after this chart's check is proposed only when IT is checked — until then
-- "no banner" would mean "not yet known". A 'config' notice never counts: a whole-population
-- re-check queues every chart at once, before this chart's own check ran, so that check already
-- scored this chart against them (and the line on every chart for hours would train staff to
-- ignore it). KNOWN GAPS: a bulk 'change' backlog (rebuild, restore, first pull) is queued the
-- same way yet counts (#790), and a chart whose check keeps failing keeps a 'change' notice that
-- counts forever (#791) — both put the line on every checked chart.
--
-- The OUT columns have changed twice (newest_age_s -> quiet_age_s; then + charts_changing), and
-- CREATE OR REPLACE cannot change a function's return type. This heals a database that loaded ANY
-- older shape: the guard is the NEWEST column's absence, so one check covers every earlier shape.
-- It is a no-op on a current database. to_regprocedure resolves the name exactly as the DROP below
-- will (same search_path, no arguments) and is NULL when no such function exists, so the guard
-- inspects the very function it would drop, never a same-named one in another schema. The GRANT
-- at the end of this file restores EXECUTE after a DROP.
DO $$ BEGIN
    IF EXISTS (SELECT 1 FROM pg_proc
               WHERE oid = to_regprocedure('cairn_duplicate_check_status()')
                 AND NOT ('charts_changing' = ANY (proargnames))) THEN
        DROP FUNCTION cairn_duplicate_check_status();
    END IF;
END $$;
CREATE OR REPLACE FUNCTION cairn_duplicate_check_status(
    OUT charts_waiting    bigint,
    OUT quiet_age_s       bigint,
    OUT config_recheck    boolean,
    OUT worker_seen       boolean,
    OUT last_drained_hhmm text,
    OUT charts_changing   bigint)
LANGUAGE sql
SET search_path = public, pg_temp
AS $$
    SELECT
        (SELECT count(DISTINCT patient_id) FROM match_pending),
        (SELECT floor(extract(epoch FROM clock_timestamp() - GREATEST(
                    min(p.queued_at),
                    (SELECT last_drained_at FROM match_worker_state))))::bigint
           FROM match_pending p
          HAVING count(*) > 0),
        EXISTS (SELECT 1 FROM match_pending WHERE reason = 'config'),
        EXISTS (SELECT 1 FROM match_worker_state),
        -- "HH:MM" when the last completed work was today, else "YYYY-MM-DD HH:MM" (database-
        -- local date and time): "last ran 09:41" about a worker that stopped two days ago would
        -- read as this morning. The OUT column keeps its historical name and type (text); the DROP
        -- guard above is for the columns that did change.
        (SELECT to_char(last_drained_at,
                        CASE WHEN last_drained_at::date = current_date
                             THEN 'HH24:MI' ELSE 'YYYY-MM-DD HH24:MI' END)
           FROM match_worker_state),
        (SELECT count(DISTINCT patient_id) FROM match_pending WHERE reason = 'change')
$$;

-- The worker reads and clears notices, queues a 'config' re-check, and keeps its state row; since
-- #1227 those writes are cairn_matcher's (db/089), because every window login inherits
-- cairn_agent. cairn_agent and the node's runtime role only read.
GRANT SELECT ON match_pending, match_worker_state TO cairn_agent;
GRANT SELECT ON match_pending, match_worker_state TO cairn_node;
REVOKE EXECUTE ON FUNCTION cairn_chart_check_pending(uuid) FROM PUBLIC;   -- a definer: see above
GRANT EXECUTE ON FUNCTION cairn_chart_check_pending(uuid) TO cairn_agent, cairn_node;
GRANT EXECUTE ON FUNCTION cairn_duplicate_check_status() TO cairn_agent, cairn_node;
