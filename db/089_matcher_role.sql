-- db/089 — cairn_matcher: the matcher's table writes leave cairn_agent (#1227).
--
-- WHY: cairn_window inherits cairn_agent (db/062), and cairn_agent held the matcher's writes on
-- match_proposal, match_pending and match_worker_state (db/017, db/056). Every terminal holds
-- the window password, so a raw-SQL session on it (nobody signed in) could:
--   * INSERT an 'auto_candidate' row for two charts with an invented matcher_version, which the
--     owner's next `apply-auto-candidates` links as one person under a freshly minted actor;
--   * UPDATE a human-rejected auto_candidate back to 'pending', with the same result;
--   * DELETE a chart's match_pending notice, so cairn_chart_check_pending says "checked" for a
--     chart nobody checked (#763's guard);
--   * UPDATE match_worker_state, re-queueing every chart.
-- Signing a link still needs a key; making the OWNER's ceremony sign one did not.
--
-- WHAT:
--   1. cairn_matcher, a NOLOGIN group role holding cairn_agent plus the three tables' writes.
--      The matcher worker's login is granted cairn_matcher (docs/developers/
--      running-the-duplicate-check.md); the window never is.
--   2. cairn_agent keeps SELECT on all three (the banner, the worklist and the status read them)
--      and loses every write. db/017 and db/056 no longer grant them; the REVOKE below removes
--      them from a database loaded before this file.
--   3. The window's one legitimate write (moving an open proposal after a human judged the
--      pair, chart_link.rs) goes through two definer doors, not a column grant. A grant on
--      `status` would still let a raw-SQL window reopen a rejected auto_candidate or close a live
--      proposal (hiding a duplicate); the settle door reads the pair AND the direction from an
--      attested judgement this very transaction wrote, so it can only record what a human just
--      decided.
--
-- Additive for the wire: no event, body or projection changes. Raises the window floor to 89:
-- an older window updates match_proposal directly and its link judgements would be refused
-- (cairn_event::schema_generation::WINDOW_FLOOR_LEDGER).
--
-- Replay-safe: guarded CREATE ROLE, idempotent GRANT/REVOKE, CREATE OR REPLACE.

BEGIN;

DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'cairn_matcher') THEN
        CREATE ROLE cairn_matcher NOLOGIN;
    END IF;
EXCEPTION WHEN duplicate_object THEN NULL;  -- two loaders racing on a fresh cluster
END $$;

-- The worker reads what cairn_agent reads (cairn_match_veto, the demographic projections).
GRANT cairn_agent TO cairn_matcher;

-- 2. The writes move. TRUNCATE is revoked too: never granted, but a REVOKE costs nothing and
-- states the whole of what cairn_agent may no longer do.
REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON match_proposal, match_pending, match_worker_state
    FROM cairn_agent;
REVOKE USAGE ON SEQUENCE match_pending_id_seq FROM cairn_agent;

-- Retraction is an UPDATE, never a DELETE, so match_proposal gets no DELETE (db/017's note).
GRANT INSERT, UPDATE ON match_proposal TO cairn_matcher;
GRANT INSERT, DELETE ON match_pending TO cairn_matcher;
GRANT USAGE, SELECT ON SEQUENCE match_pending_id_seq TO cairn_matcher;
GRANT INSERT, UPDATE ON match_worker_state TO cairn_matcher;

-- 3a. Lock a pair's proposal row before the judgement is submitted.
--
-- chart_link.rs's LOCK ORDER (row, then db/018's CARNLK) needs `SELECT ... FOR UPDATE`, which
-- Postgres allows only to a role with UPDATE on the table. This door takes that lock and nothing
-- else. Residual, stated: a window login can hold a proposal row locked for as long as it holds
-- its transaction open, stalling a judgement or the matcher's write for that pair. That is a
-- denial of service by someone who already holds the login (the same class as db/062's
-- node_hlc_tick note), never a write.
CREATE OR REPLACE FUNCTION cairn_match_proposal_lock(p_low uuid, p_high uuid)
RETURNS void
LANGUAGE sql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
    SELECT 1 FROM match_proposal
     WHERE patient_low = p_low AND patient_high = p_high
       FOR UPDATE;
$$;
REVOKE EXECUTE ON FUNCTION cairn_match_proposal_lock(uuid, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION cairn_match_proposal_lock(uuid, uuid) TO cairn_window;

-- 3b. Move the pair's OPEN proposal the way a human judgement just decided it.
--
-- `p_judgement` is the event_id of an identity.link.asserted / identity.unlink.asserted event
-- that:
--   * is a CLEAR (unsealed) row, as db/005 requires of every identity event;
--   * carries a stored, VOUCHED human attestation — db/018's one definition of "attested"
--     (attester_key present AND cairn_attestation_vouched); a machine's link decides nothing here;
--   * was written by THIS transaction (db/065's `xmin = pg_current_xact_id()` idiom), so an old
--     judgement replayed later cannot close a proposal the matcher opened since.
-- The pair is read from the event's own body (subject_a/subject_b, as db/018's applier reads it)
-- and the status from its type: a link → 'applied' with applied_event_id = the judgement
-- (db/019: applied ⇔ applied_event_id set), an unlink → 'rejected'. Only an OPEN row moves
-- (chart_link.rs's OPEN_PROPOSAL_STATUSES; db/057 holds the same three open). Returns how many
-- rows moved: 0 is the honest answer for a pair the matcher never proposed.
CREATE OR REPLACE FUNCTION cairn_match_proposal_settle(p_judgement uuid)
RETURNS integer
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
    v_type     text;
    v_body     jsonb;
    v_attested boolean;
    v_mine     boolean;
    lo         uuid;
    hi         uuid;
    moved      integer;
BEGIN
    -- xmin is a system column, so it is read here by name (a %ROWTYPE would not carry it).
    SELECT e.event_type, e.body,
           e.attester_key IS NOT NULL AND cairn_attestation_vouched(e.event_id),
           e.xmin = pg_current_xact_id()::xid
      INTO v_type, v_body, v_attested, v_mine
      FROM event_log e
     WHERE e.event_id = p_judgement
       AND e.event_type IN ('identity.link.asserted', 'identity.unlink.asserted')
       AND NOT e.sealed;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'no link or unlink judgement % to settle a match proposal with',
            p_judgement;
    END IF;
    IF NOT v_attested THEN
        RAISE EXCEPTION 'judgement % is not attested by a human: only a human judgement settles a match proposal',
            p_judgement;
    END IF;
    IF NOT v_mine THEN
        RAISE EXCEPTION 'judgement % was not written by this transaction: a proposal is settled only by the judgement just made',
            p_judgement;
    END IF;

    lo := LEAST((v_body ->> 'subject_a')::uuid, (v_body ->> 'subject_b')::uuid);
    hi := GREATEST((v_body ->> 'subject_a')::uuid, (v_body ->> 'subject_b')::uuid);
    UPDATE match_proposal
       SET status = CASE WHEN v_type = 'identity.link.asserted' THEN 'applied' ELSE 'rejected' END,
           applied_event_id = CASE WHEN v_type = 'identity.link.asserted' THEN p_judgement END,
           updated_at = clock_timestamp()
     WHERE patient_low = lo AND patient_high = hi
       AND status IN ('pending', 'accepted', 'review');
    GET DIAGNOSTICS moved = ROW_COUNT;
    RETURN moved;
END;
$$;
REVOKE EXECUTE ON FUNCTION cairn_match_proposal_settle(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION cairn_match_proposal_settle(uuid) TO cairn_window;

COMMIT;
