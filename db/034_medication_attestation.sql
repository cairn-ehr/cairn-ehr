-- 034_medication_attestation.sql — slice 4 of the clinical.medication surface.
--
-- One additive verb: clinical.medication-attestation.asserted. A human takes
-- clinical responsibility (principle 10, ADR-0007) for one medication_id thread,
-- pinning a convergent commitment of the thread's content-event SET it reviewed.
-- Responsibility is enforced entirely by the db/005 attestation gate (the payload
-- carries a responsibility-bearing contributor -> the 3-arg door demands a valid
-- human token). This migration is purely structural floor + a set-commitment helper
-- + an overlay/projection (part 2). db/031, db/032, db/033 are UNTOUCHED, and the
-- current-list views are NOT widened (replay rule). See ADR-0049.
BEGIN;

-- 1. Register the verb (fail-closed registry, ADR-0010). Additive: an attestation
--    adds accountability and forecloses on nothing, so ADR-0043's owner-gate does
--    NOT apply and a clinician may vouch for a thread another author recorded.
INSERT INTO event_type_class (event_type, mode, targets_other_author) VALUES
    ('clinical.medication-attestation.asserted', 'additive', FALSE)
ON CONFLICT (event_type) DO NOTHING;

-- 2. Structural floor. Culture-neutral, OFFLINE-FIRST (no check the thread exists
--    locally — set-union sync may deliver the attestation before the thread). The
--    twin requirement is enforced by the db/005 dispatcher via twin_required_msg
--    (step 3), NOT here. Mirrors cairn_check_medication_reconciliation.
--    One check is NOT purely structural: the wrong-chart refusal at the end (#689),
--    which reads where the thread lives and so runs at the strict local door only.
CREATE OR REPLACE FUNCTION cairn_check_medication_attestation(p_type text, b jsonb)
RETURNS void LANGUAGE plpgsql AS $$
DECLARE
    p jsonb := b -> 'payload';
    v_thread_chart uuid;  -- #689: the chart the attested thread lives on, if known here
BEGIN
    IF p IS NULL THEN
        RAISE EXCEPTION 'medication attestation: missing payload';
    END IF;
    -- M1 (issue #181): a responsibility-bearing contributor is what this event type
    -- EXISTS to carry (principle 10 — an attestation confers responsibility). Its
    -- absence is only reachable by a hostile/buggy raw-SQL client: such a body skips
    -- the db/005 attestation gate (v_bears is false, no token demanded, attester_key
    -- stays NULL) and, without this check, would fail only later at the part-2 apply
    -- trigger's `attester_kid TEXT NOT NULL` with a cryptic "null value violates
    -- not-null constraint". Reject it HERE, legibly, at the floor — the clean
    -- hostile-client rejection point (principle 12, mirroring db/026's blob-verify
    -- errors). The predicate mirrors the db/005 gate's own `e ? 'responsibility'`, so
    -- the floor and the gate agree on what "carries responsibility" means.
    --
    -- Be precise about what the type guard buys (door path vs. direct call): BOTH
    -- submit doors compute v_bears — EXISTS(SELECT 1 FROM
    -- jsonb_array_elements(b->'contributors') ...) — BEFORE this floor runs (db/005
    -- submit_event, db/020 apply_remote_event). So through a door, an array WITHOUT a
    -- responsibility contributor (and the absent/empty-array cases) make v_bears false
    -- and reach HERE for the legible rejection — but a *non-array* `contributors` is
    -- already rejected upstream at the v_bears line with a cryptic "cannot extract
    -- elements from a scalar" (a pre-existing, all-types legibility gap tracked in
    -- issue #184, NOT closed by this check). The `jsonb_typeof(...) IS DISTINCT FROM
    -- 'array'` guard is therefore defense-in-depth for a DIRECT caller of this check fn
    -- (a future door, or the floor_check_fn_directly_rejects_non_array_contributors
    -- test): the OR short-circuits so jsonb_array_elements never runs on a non-array,
    -- yielding this legible message instead of the scalar-extract error. The production
    -- Rust builder always includes the contributor, so no well-formed event is affected.
    IF jsonb_typeof(b -> 'contributors') IS DISTINCT FROM 'array'
       OR NOT EXISTS (
            SELECT 1 FROM jsonb_array_elements(b -> 'contributors') AS e
            WHERE e ? 'responsibility') THEN
        RAISE EXCEPTION 'medication attestation: requires a responsibility-bearing contributor (an attestation confers responsibility; ADR-0049/principle 10)';
    END IF;
    IF jsonb_typeof(p -> 'medication_id') IS DISTINCT FROM 'string' THEN
        RAISE EXCEPTION 'medication attestation: medication_id must be a uuid string';
    END IF;
    BEGIN
        PERFORM (p ->> 'medication_id')::uuid;
    EXCEPTION WHEN others THEN
        RAISE EXCEPTION 'medication attestation: medication_id must be a valid uuid';
    END;
    IF jsonb_typeof(b -> 'patient_id') IS DISTINCT FROM 'string' THEN
        RAISE EXCEPTION 'medication attestation: patient_id must be a uuid string';
    END IF;
    BEGIN
        PERFORM (b ->> 'patient_id')::uuid;
    EXCEPTION WHEN others THEN
        RAISE EXCEPTION 'medication attestation: patient_id must be a valid uuid';
    END;
    -- reviewed_commitment: a non-empty, EVEN-length hex string (the pinned set
    -- commitment). Even length is required because the part-2 apply trigger
    -- decode()s this value as bytea ('hex') — an odd-length string makes decode()
    -- raise a cryptic low-level error instead of a legible floor rejection. Reject
    -- it HERE, at the floor (the clean hostile-client rejection point, principle 12),
    -- not in the trigger (Task-3 review Minor).
    IF jsonb_typeof(p -> 'reviewed_commitment') IS DISTINCT FROM 'string'
       OR (p ->> 'reviewed_commitment') !~ '^[0-9a-fA-F]+$'
       OR length(p ->> 'reviewed_commitment') % 2 <> 0 THEN
        RAISE EXCEPTION 'medication attestation: reviewed_commitment must be a non-empty even-length hex string';
    END IF;
    -- reviewed_count: a non-negative integer legibility hint.
    IF jsonb_typeof(p -> 'reviewed_count') IS DISTINCT FROM 'number'
       OR (p ->> 'reviewed_count')::numeric < 0
       OR (p ->> 'reviewed_count')::numeric <> floor((p ->> 'reviewed_count')::numeric) THEN
        RAISE EXCEPTION 'medication attestation: reviewed_count must be a non-negative integer';
    END IF;
    -- #689: a vouch must be filed under the chart its thread lives on. Without this, an
    -- attestation of chart A's thread naming chart B was admitted, and the projection
    -- (medication_attestation_apply) stores the ENVELOPE's chart — a signed,
    -- responsibility-bearing vouch recorded against the wrong patient. ADR-0076's combined
    -- read puts a linked chart's threads on another chart's screen, so a client is one wrong
    -- argument away from it; the floor, not the client, is the boundary (principle 12).
    -- The dose-correction door has had the same guard since #273 (db/031's #192 guard).
    --
    -- STRICT DOOR ONLY. Where a thread lives is node-local knowledge (it depends on what has
    -- synced), so on the sync door this would make a verifiable peer event refusable on one
    -- node and not another — forking the event set and freezing the pull (ADR-0056). db/020
    -- raises cairn.remote_apply BEFORE it runs this check (its step 8), exactly so a check
    -- like this one or db/041's coding sub-tier can tell the doors apart; deferred
    -- re-adjudication (db/043) raises it too. submit_event pins it off (#602), so a client
    -- cannot switch this refusal off by raising the marker itself.
    -- The lenient arm's trace (#768): unlike db/031's guard (a conflict flag) the admitted
    -- misfiling is surfaced at READ time, as db/033's cross-patient check is — the
    -- medication_attestation_misfiled view (section 7b) names it, and
    -- medication_thread_attestation reads such a vouch as stale, never as a signature.
    --
    -- A thread not known here passes (principle 4: the attestation may arrive before the
    -- thread — see orphan_attestation_renders_nothing_until_thread_arrives). A plain RAISE
    -- is SQLSTATE P0001, the deliberate-refusal code callers classify as "fix the request"
    -- (ADR-0074).
    IF current_setting('cairn.remote_apply', true) IS DISTINCT FROM 'on' THEN
        v_thread_chart := cairn_medication_thread_patient((p ->> 'medication_id')::uuid);
        IF v_thread_chart IS NOT NULL
           AND v_thread_chart <> (b ->> 'patient_id')::uuid THEN
            RAISE EXCEPTION
                'medication attestation: thread % lives on chart %, but this attestation is filed under chart % — a vouch must be recorded on the chart of the thread it vouches for (issue #689)',
                p ->> 'medication_id', v_thread_chart, b ->> 'patient_id';
        END IF;
    END IF;
END;
$$;
-- PUBLIC holds EXECUTE by default; the cairn_check_* family is revoked uniformly (#382,
-- convention stated in db/005 above cairn_check_twin_registry_fn).
REVOKE EXECUTE ON FUNCTION cairn_check_medication_attestation(text, jsonb) FROM PUBLIC;

-- 3. Register the verb's floor + HARD twin requirement in the #173/ADR-0048 registry
--    (the single db/005 dispatcher reads these rows). Placed AFTER the check fn above
--    so the fail-closed registry trigger sees cairn_check_medication_attestation(text,
--    jsonb) declared at load time (an implementer catch from #173: registry INSERT must
--    follow the CREATE, or a fresh load rolls back).
INSERT INTO cairn_event_twin_check (event_type, check_fn, twin_required_msg) VALUES
    ('clinical.medication-attestation.asserted', 'cairn_check_medication_attestation',
     'medication attestation requires a non-empty authored twin (§3.13/§3.3)')
-- DO UPDATE, not DO NOTHING (#214): replay must converge the row to the migration text;
-- the IS DISTINCT FROM guard keeps the steady-state replay write-free (see db/031's
-- medication registration for the rationale).
ON CONFLICT (event_type) DO UPDATE SET
    check_fn          = EXCLUDED.check_fn,
    twin_required_msg = EXCLUDED.twin_required_msg
WHERE (cairn_event_twin_check.check_fn, cairn_event_twin_check.twin_required_msg)
      IS DISTINCT FROM (EXCLUDED.check_fn, EXCLUDED.twin_required_msg);

-- 4. The set-commitment SINGLE SOURCE. Sorted-concat-hash of the thread's content-event
--    content_addresses (byte order -> order-independent, collation-free; mirrors
--    event_set_commitment in medium.rs). Called at BOTH author time (the orchestrator
--    pins this value) and read time (the staleness view recomputes it) -> byte-identity
--    guaranteed, no Rust<->SQL drift. NULL when the thread has no local content events
--    (orphan): the orchestrator bails, the projection reads NULL -> stale. Content
--    events EXCLUDE reconciliation/separation/attestation (not thread content).
--
--    SECURITY DEFINER SINCE 2026-08-16 (#405 part 1 fallout, NOT a widening of intent).
--    `cairn_clear_payload(el)` takes a WHOLE-ROW `event_log` composite, and a whole-row
--    reference requires SELECT on EVERY column. db/049 section 8 dropped cairn_agent from a
--    table-level grant to an explicit column list (to withhold `safety`), which silently
--    made this invoker-rights body fail with 42501 for that role — reached from the
--    cairn_agent-granted `medication_thread_attestation` view and the medication chart read
--    (medication/read.rs). Definer rights are the same remedy db/049 section 7 applied to
--    its own readers for the identical cause. `pg_temp` is listed LAST so a caller cannot
--    shadow `event_log` in its temporary schema and feed this a decoy set — a definer that
--    pins only `public` is still searched through pg_temp first for relation names.
--    Pinned by safety_read_grants.rs::the_column_grant_does_not_break_whole_row_event_log_readers.
--
--    NO INLINING COST HERE, unlike the trade #420 is weighing for db/048. Postgres refuses
--    to inline a SQL function whose body carries an aggregate, and both bodies below are
--    aggregate queries (`string_agg`/`count(*)`) — so they were never inlinable and the
--    definer clause takes nothing away. Do not generalise this to the other definers.
CREATE OR REPLACE FUNCTION cairn_medication_thread_commitment(p_medication_id uuid)
RETURNS bytea LANGUAGE sql STABLE
SECURITY DEFINER SET search_path = public, pg_temp
AS $$
    -- ADR-0052: a sealed content event carries CIPHERTEXT in event_log.body, so its
    -- medication_id lives in the event_clear shadow — the thread lookup must read the
    -- CLEAR payload via cairn_clear_payload (unsealed rows resolve to body unchanged,
    -- the same sealed-aware read the projection triggers use). content_address is on
    -- event_log for EVERY row (it hashes the signed bytes, sealed or not).
    --
    -- CAUTION — ADR-0049 FALSE-FRESH hazard (Tasks 8/9 MUST close this): routing the
    -- thread filter through cairn_clear_payload makes this commitment a function of
    -- CUSTODY, not of the event SET. A node that holds an attestation's custody but is
    -- MISSING a later content event's custody recomputes H({ca1}) for a thread that has
    -- actually grown to {ca1, ca2} -> the staleness view reads stale = FALSE and shows the
    -- thread FRESH when it in fact grew. That is a FALSE-FRESH — the exact unsafe direction
    -- ADR-0049 exists to forbid: staleness-signal CORRUPTION, NOT honest degradation.
    -- UNREACHABLE today (the apply door does not populate custody yet), but Tasks 8/9 MUST
    -- gate the staleness view to force stale/unknown whenever the readable content-event
    -- count is LESS THAN the attestation's reviewed_count. See ADR-0052 (+ the issue to be
    -- filed for the sealed-aware staleness gate).
    SELECT CASE WHEN count(*) = 0 THEN NULL
                ELSE digest(string_agg(el.content_address, ''::bytea ORDER BY el.content_address), 'sha256')
           END
    FROM event_log el
    WHERE el.event_type IN (
            'clinical.medication.asserted',
            'clinical.medication-cessation.asserted',
            'clinical.medication-dose-change.asserted',
            'clinical.medication-dose-correction.asserted',
            'clinical.medication-withhold.asserted',
            'clinical.medication-withhold-release.asserted')
      AND (cairn_clear_payload(el) ->> 'medication_id')::uuid = p_medication_id;
$$;

-- 4a. The READABLE content-event count for a thread — the ADR-0049 FALSE-FRESH gate's
--     tripwire (Task 8, issues #189/#92). Deliberately the SAME filter as the commitment
--     fn above (six content types, read through cairn_clear_payload) and byte-identical
--     to how the author-time orchestrator sizes reviewed_count
--     (crates/cairn-node/src/medication/attestation.rs::thread_commitment_on) — so on a
--     FULL-custody node readable_count == reviewed_count and the gate below never fires
--     spuriously; on a PARTIAL-custody node (a sealed content event synced in WITHOUT its
--     DEK is invisible to cairn_clear_payload) it reads SHORT.
--
--     Task 8 is the task that first populates custody on the sync path (db/020's sealed
--     arm), so the false-fresh hazard cairn_medication_thread_commitment warns about goes
--     LIVE here: a node that cannot reproduce the reviewed set must never read a grown
--     thread as "fresh". The staleness view (part 2) forces stale whenever this count is
--     LESS than the attestation's reviewed_count.
--
--     SECURITY DEFINER for exactly the reason spelled out on cairn_medication_thread_commitment
--     above, and independently of it: this body carries its own whole-row
--     `cairn_clear_payload(el)`, so a fix that converted only the commitment fn would leave
--     the staleness view broken for cairn_agent at its second call.
CREATE OR REPLACE FUNCTION cairn_medication_thread_readable_count(p_medication_id uuid)
RETURNS bigint LANGUAGE sql STABLE
SECURITY DEFINER SET search_path = public, pg_temp
AS $$
    SELECT count(*)
    FROM event_log el
    WHERE el.event_type IN (
            'clinical.medication.asserted',
            'clinical.medication-cessation.asserted',
            'clinical.medication-dose-change.asserted',
            'clinical.medication-dose-correction.asserted',
            'clinical.medication-withhold.asserted',
            'clinical.medication-withhold-release.asserted')
      AND (cairn_clear_payload(el) ->> 'medication_id')::uuid = p_medication_id;
$$;

-- The grant floor for the two readers above, mandatory NOW THAT THEY ARE DEFINERS (#382):
-- Postgres grants EXECUTE to PUBLIC by default and every role is a member of PUBLIC, so a
-- definer left un-REVOKEd runs OWNER-rights code for a below-the-floor adversary with raw
-- SQL. While they were invoker-rights the default was harmless — they could reach nothing
-- the caller could not already reach — so this block arrives with the definer clause, not
-- before it. cairn_agent is granted back because the medication chart path calls both,
-- directly (medication/read.rs) and through medication_thread_attestation below.
REVOKE EXECUTE ON FUNCTION cairn_medication_thread_commitment(uuid) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_medication_thread_readable_count(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION cairn_medication_thread_commitment(uuid) TO cairn_agent;
GRANT EXECUTE ON FUNCTION cairn_medication_thread_readable_count(uuid) TO cairn_agent;

-- 4b. Read-time support for the set-commitment fn. Unlike the other medication read views (which
--     read trigger-maintained projection TABLES), the commitment is re-derived straight from
--     event_log at BOTH author and read time — that direct read is deliberate (one source, no
--     Rust<->SQL drift), but the thread filter `(body ->> 'medication_id')::uuid = $1` lands on a
--     jsonb expression no existing event_log index covers. The staleness view calls the fn once per
--     attested thread, so without this the projection scans event_log per thread. A PARTIAL
--     functional index (only the six content-event types the fn sums) makes each commitment a
--     bounded index lookup. `(body ->> 'medication_id')` is immutable and the ::uuid cast is
--     immutable, so the expression is indexable. ADR-0052: sealed rows carry ciphertext in `body`
--     (read through cairn_clear_payload), so this index speeds only the UNSEALED path; a sealed
--     thread is a small scan, acceptable pre-clinical (an event_clear index if it becomes hot).
--     Named _idx2 since #803 added the two withhold types: an IF NOT EXISTS index never picks up an
--     edited predicate, so a changed predicate needs a new name (db/059 drops the old one).
CREATE INDEX IF NOT EXISTS event_log_medication_thread_idx2
    ON event_log (((body ->> 'medication_id')::uuid))
    WHERE event_type IN (
        'clinical.medication.asserted',
        'clinical.medication-cessation.asserted',
        'clinical.medication-dose-change.asserted',
        'clinical.medication-dose-correction.asserted',
        'clinical.medication-withhold.asserted',
        'clinical.medication-withhold-release.asserted');

COMMIT;

BEGIN;

-- 5. The attestation overlay: one row per attestation event (append-only; every
--    vouch retained for audit). attester_kid is the VERIFIED responsible human,
--    read from event_log.attester_key (the db/005 gate stored it after checking the
--    token + kind='human'). reviewed_commitment stored as bytea for a direct compare.
CREATE TABLE IF NOT EXISTS medication_attestation (
    event_id            UUID PRIMARY KEY,       -- the attestation event's own id
    medication_id       UUID NOT NULL,
    patient_id          UUID NOT NULL,
    attester_kid        TEXT NOT NULL,          -- hex of the verified human attester key
    reviewed_commitment BYTEA NOT NULL,
    reviewed_count      INTEGER NOT NULL,
    hlc_wall            BIGINT NOT NULL,
    hlc_counter         INTEGER NOT NULL,
    origin              TEXT NOT NULL,
    content_address     BYTEA NOT NULL,
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp()
);
GRANT SELECT ON medication_attestation TO cairn_agent;
CREATE INDEX IF NOT EXISTS medication_attestation_thread_idx
    ON medication_attestation (medication_id);

-- 6. Apply fn: fold each attestation event into the overlay (door-agnostic —
--    fires for both the local submit door and the db/020 remote-apply door). Append
--    a row keyed by the event's own id; a re-delivered event is deduped by the PK.
--
-- The per-type trigger is superseded by cairn_projection_dispatch_trg (db/005,
-- ADR-0057); this fn is now registered in cairn_projection_apply below (#208).
DROP TRIGGER IF EXISTS medication_attestation_apply_trg ON event_log;
-- The old zero-arg trigger-function signature is superseded by the (event_log)
-- apply-fn signature below; CREATE OR REPLACE cannot change a function's arg
-- list (it would overload, not replace), so drop the old signature explicitly —
-- without it an upgraded-in-place DB keeps BOTH the zero-arg trigger fn and its
-- trigger, double-firing every projection (ADR-0057).
DROP FUNCTION IF EXISTS medication_attestation_apply();

CREATE OR REPLACE FUNCTION medication_attestation_apply(e event_log)
RETURNS void LANGUAGE plpgsql AS $$
DECLARE
    -- ADR-0052: sealed rows carry ciphertext in body; the clear payload lives
    -- in event_clear (populated by the door BEFORE this row, same txn). NULL =
    -- sealed without custody here: nothing to project — honest degradation.
    p jsonb := cairn_clear_payload(e);
BEGIN
    IF p IS NULL THEN RETURN; END IF;
    -- ADR-0056 / PR #302 finding F2: attester_key may hold a token the remote door CARRIED
    -- without verifying (a deferred event's gate is deferred with the interpretation). This
    -- fn's whole output keys on it as the responsible human, so an unvouched one must yield
    -- NO ROW rather than a false vouch — honest degradation, the §3.13 discipline, and the
    -- same shape as the p IS NULL arm above. RETURN, never RAISE: a raise here would abort
    -- the apply and wedge the event forever (the ADR-0058 hazard).
    IF NOT cairn_attestation_vouched(e.event_id) THEN
        RETURN;
    END IF;
    INSERT INTO medication_attestation
        (event_id, medication_id, patient_id, attester_kid, reviewed_commitment,
         reviewed_count, hlc_wall, hlc_counter, origin, content_address)
    VALUES (
        e.event_id,
        (p ->> 'medication_id')::uuid,
        e.patient_id,
        -- attester_kid is read from attester_key (the VERIFIED responsible human the
        -- db/005 gate stored), NOT signer_key_id. This is deliberate: responsibility is
        -- SEPARABLE from authorship (principle 10 / ADR-0007) — signature proves origin,
        -- attestation confers responsibility. Today the two coincide because the
        -- attestation orchestrator (attestation.rs) has the human key both sign the event
        -- AND mint the token, so every test uses signer == attester; but a future flow
        -- could sign with one key and vouch with another, and this projection must key on
        -- WHO took responsibility (attester_key), never who happened to sign.
        -- INVARIANT, and its real basis: attester_key is non-NULL and VERIFIED here. A
        -- `-attestation.asserted` event always carries a responsibility contributor
        -- (enforced by the M1 floor check above), which trips the db/005 gate that populates
        -- attester_key at the local door AND db/043's gate 1 on the deferred path — so the
        -- token is verified on every route that reaches this fn. Note that is a property of
        -- the EVENT TYPE, not of the column: a type bearing no responsibility can be
        -- promoted with its carried token unchecked, which is what the unvouched guard at
        -- the top of this fn defends against.
        encode(e.attester_key, 'hex'),
        decode(p ->> 'reviewed_commitment', 'hex'),
        (p ->> 'reviewed_count')::integer,
        e.hlc_wall, e.hlc_counter, e.node_origin, e.content_address)
    ON CONFLICT (event_id) DO NOTHING;                    -- append-only, idempotent
    RETURN;
END;
$$;
-- A trigger fn could never be called directly; a plain fn gets PUBLIC EXECUTE by
-- default. Same discipline as every privileged fn in db/005 (Task-1 review finding).
REVOKE EXECUTE ON FUNCTION medication_attestation_apply(event_log) FROM PUBLIC;

-- 7. Per-thread standing attestation: the LATEST vouch per thread (by its own
--    convergent position), with the staleness verdict = "the thread's current
--    content-set commitment differs from what this vouch reviewed". Because thread
--    content is append-only (grow-only), ANY later content event (higher OR lower
--    HLC) changes the commitment -> stale. content_address is bytea -> byte-order
--    tiebreak needs no COLLATE.
--
--    ADR-0049 FALSE-FRESH gate (Task 8, issues #189/#92): the commitment above is
--    computed through cairn_clear_payload, so it is CUSTODY-dependent, not event-set-
--    dependent. On a PARTIAL-custody node (a sealed content event synced WITHOUT its DEK
--    is unreadable, hence uncountable and un-hashable for its thread) the recomputed
--    commitment can coincidentally match what the vouch pinned even though the attester
--    reviewed MORE — reading a grown thread as FALSE-FRESH, the exact unsafe direction
--    ADR-0049 forbids. The FIRST disjunct closes that: when this node cannot even
--    reproduce the reviewed set (its readable content count < reviewed_count), the vouch
--    is forced stale/unknown — never "current" — regardless of whether the partial
--    commitment happens to match. Safe direction: uncertainty can only WITHHOLD "fresh".
--    (Residual, tracked as follow-up: when readable_count == reviewed_count but the thread
--    grew via a content event this node cannot attribute to the thread at all — a sealed-
--    no-custody row — the tripwire cannot see it; closing that needs thread-membership
--    metadata that survives custody loss, a separate design decision. See
--    cairn_medication_thread_commitment's CAUTION note.)
CREATE OR REPLACE VIEW medication_thread_attestation AS
SELECT DISTINCT ON (a.medication_id)
       a.medication_id,
       a.patient_id,
       a.attester_kid,
       a.hlc_wall     AS attested_wall,
       a.hlc_counter  AS attested_counter,
       a.reviewed_count,
       (cairn_medication_thread_readable_count(a.medication_id) < a.reviewed_count
        OR cairn_medication_thread_commitment(a.medication_id) IS DISTINCT FROM a.reviewed_commitment
        -- #768: a vouch filed under a chart its thread does not live on (a peer's, admitted by
        -- the sync door; the strict door refuses it) is NOT a signature on the thread's chart —
        -- the clinician gave it while looking at another patient. Its commitment can match
        -- exactly, so without this the list read "signed". Forced stale: uncertainty may only
        -- WITHHOLD fresh (ADR-0049), and "out of date — sign again" is the right remedy. Same
        -- predicate as medication_attestation_misfiled (7b): an UNKNOWN thread chart is never
        -- disagreement, hence COALESCE to false rather than letting NULL decide.
        OR COALESCE(cairn_medication_thread_patient(a.medication_id) <> a.patient_id, false)
        -- #1219: a sign-off moved with its line was given looking at another patient's chart: its
        -- signed chart is not the one the re-fold projected it under. Moved back, they agree.
        -- IS DISTINCT FROM: a missing log row reads stale; uncertainty only withholds fresh (unlike
        -- #768's above, which COALESCEs an unknown thread chart to false: no data is not disagreement).
        OR a.patient_id IS DISTINCT FROM
           (SELECT el.patient_id FROM event_log el WHERE el.event_id = a.event_id)
        -- #1230 (ADR-0093 applied to the list): a vouch by a key repudiated since it signed
        -- counts as unsigned. The signature still verifies (it proves the key, not who held
        -- it), so only the registry knows; the newest vouch by a standing key clears it.
        -- `medication::read` asks the same function again only to choose the words.
        OR cairn_key_confirmation(a.attester_kid) = 'repudiated')
           AS stale
FROM medication_attestation a
ORDER BY a.medication_id, a.hlc_wall DESC, a.hlc_counter DESC, a.content_address DESC;
GRANT SELECT ON medication_thread_attestation TO cairn_agent;

-- 7b. #768 — every vouch filed under a chart its thread does not live on.
--
--    The strict door refuses this (#689, cairn_check_medication_attestation above); the SYNC
--    door must admit it, because where a thread lives is node-local knowledge and refusing a
--    peer's verifiable event forks the event set (ADR-0056). This view is the trace the lenient
--    arm owes, as db/031's #192 guard leaves a conflict flag and db/033 leaves
--    medication_group_cross_patient. A VIEW, not a ledger row written at admission, for the
--    reason db/033 chose one: the contradiction appears when EITHER event arrives second — the
--    thread may land after its vouch — and a read-time join sees it whichever order they came
--    in. (Slice 68's rule — flag what cannot self-heal, view what can — points the same way:
--    a later correct re-signature repairs the standing vouch, so the hazard is not permanent.)
--
--    The thread's chart comes from cairn_medication_thread_patient, the SAME source the strict
--    door's check and every #192 guard read. A thread whose chart is unknown here contributes
--    nothing: no data is never disagreement (principle 4), and the strict door passes it too.
--
--    It NAMES each vouch (never a count): which attestation, by whom, filed where, belonging
--    where. A row stays listed after a correct re-signature — the event is history (never
--    erase); what changes is that the thread's standing vouch reads fresh again. The same
--    predicate is folded into `stale` in medication_thread_attestation (section 7, above), and
--    THAT is what puts it on the list a clinician reads — a view alone would be a signal that
--    reaches nobody (#606).
CREATE OR REPLACE VIEW medication_attestation_misfiled AS
SELECT a.event_id AS attestation_event_id,
       a.medication_id,
       a.patient_id   AS filed_under,
       tp.patient_id  AS thread_chart,
       a.attester_kid,
       a.hlc_wall,
       a.hlc_counter
FROM medication_attestation a
CROSS JOIN LATERAL (
    SELECT cairn_medication_thread_patient(a.medication_id) AS patient_id
) tp
WHERE tp.patient_id IS NOT NULL
  AND tp.patient_id <> a.patient_id;
GRANT SELECT ON medication_attestation_misfiled TO cairn_agent;

-- 8. Group rollup (conservative): a reconciled group is "attested & current" iff
--    EVERY member thread has a non-stale attestation. Singletons (group_id =
--    medication_id) reduce trivially to their thread. medication_thread_group (db/033)
--    lists every locally-asserted thread with its group_id, so an orphan attestation
--    (no local assert) is simply not a member -> renders nothing until it arrives.
CREATE OR REPLACE VIEW medication_group_attestation AS
SELECT g.group_id,
       g.patient_id,
       bool_and(ta.medication_id IS NOT NULL AND NOT ta.stale)      AS attested_current,
       count(*) FILTER (WHERE ta.medication_id IS NULL)             AS unattested_members,
       count(*) FILTER (WHERE ta.stale)                             AS stale_members
FROM medication_thread_group g
LEFT JOIN medication_thread_attestation ta ON ta.medication_id = g.medication_id
GROUP BY g.group_id, g.patient_id;
GRANT SELECT ON medication_group_attestation TO cairn_agent;

-- Registered apply fn for the #208/ADR-0057 generic dispatcher (db/005) +
-- cairn_reproject heal/rebuild (db/039). #214 + steady-state discipline: converge
-- this row to the migration text on every connect, but stay write-free once already
-- converged (no dead tuples, no validate-trigger fire).
INSERT INTO cairn_projection_apply AS r (event_type, apply_fn, projection_tables, run_order, heal_safe)
VALUES ('clinical.medication-attestation.asserted', 'medication_attestation_apply',
        ARRAY['medication_attestation'], 10, TRUE)
ON CONFLICT (event_type, apply_fn) DO UPDATE SET
    projection_tables = EXCLUDED.projection_tables,
    run_order         = EXCLUDED.run_order,
    heal_safe         = EXCLUDED.heal_safe
WHERE (r.projection_tables, r.run_order, r.heal_safe)
      IS DISTINCT FROM (EXCLUDED.projection_tables, EXCLUDED.run_order, EXCLUDED.heal_safe);

COMMIT;
