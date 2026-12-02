-- db/091_reattribution.sql
-- Cairn — §5.5 reattribution, slice 2: a misfiled note moved by its author (#1219, #1226;
-- ADR-0118; plan docs/superpowers/plans/2026-11-29-reattribution-slice-2-notes.md).
--
-- What a reattribution is. A clinician signed something into the wrong chart. `event_log` is
-- append-only, so the event cannot change; instead `identity.reattribute.asserted` records that a
-- closed set of events (a whole statement: a note with its addenda and their vouches) now reads
-- under chart `to`. The overlay it writes (`event_reattribution`, db/005) is read by the ONE
-- function every projection invocation calls (`cairn_event_as_projected`, db/005), so each
-- projection sees the moved chart without being edited.
--
-- What this file adds:
--   1. the event type, classified suppressing (a move removes content from a chart's display, so
--      db/005 forces an enrolled human's attestation, ADR-0010);
--   2. its floor check (structure here; the local door's tier rules in section 5);
--   3. the generic re-fold `cairn_refold_charts`, which rebuilds both charts' rows of every
--      projection table the moved types write (ADR-0118 decision 8);
--   4. the applier, which records the overlay and re-folds;
--   5. the local door's rules (its tier, cairn_reattribution_needs, is db/094's).
--
-- Every statement is idempotent: the loader replays this file on every schema change.

BEGIN;

-- 1. The type. targets_other_author = FALSE as db/025's repudiation: ADR-0043's owner gate takes
--    one `target_event_id` and refuses another author's; a reattribution names a SET, and who may
--    move what is its own check's job (section 5).
INSERT INTO event_type_class (event_type, mode, targets_other_author) VALUES
    ('identity.reattribute.asserted', 'suppressing', FALSE)
ON CONFLICT (event_type) DO NOTHING;

-- 2. The structural floor, run at BOTH doors (a peer's event must be well-formed too): `from` and
--    `to` are different chart uuids, `events` a non-empty array of distinct uuids, `reason` non-empty,
--    `basis` one of the five words, `needs` 0 or 1 (ADR-0119: at most one countersignature, the
--    two-person rule). `dose_received_by` is NOT looked at here: a generation 91-95 node admits
--    any value, so refusing one would pen a peer's event (ADR-0056); this node's own doors judge
--    it (db/096 section 5). The keys are frozen (`cairn_event::reattribution`); section 5's rules
--    are called from here.
CREATE OR REPLACE FUNCTION cairn_check_reattribution_assertion(p_type text, b jsonb)
RETURNS void LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $$
DECLARE
    p      jsonb := b -> 'payload';
    v_from uuid;
    v_to   uuid;
    v_ids  uuid[];
BEGIN
    IF p IS NULL OR jsonb_typeof(p) <> 'object' THEN
        RAISE EXCEPTION 'reattribution: missing payload';
    END IF;
    v_from := cairn_uuid_or_raise('from', p ->> 'from', 'reattribution');
    v_to   := cairn_uuid_or_raise('to', p ->> 'to', 'reattribution');
    IF v_from = v_to THEN
        RAISE EXCEPTION 'reattribution: the destination is the chart the events are on';
    END IF;
    IF (b ->> 'patient_id')::uuid IS DISTINCT FROM v_from THEN
        RAISE EXCEPTION 'reattribution: the event must be filed under its "from" chart';
    END IF;
    IF jsonb_typeof(p -> 'events') IS DISTINCT FROM 'array'
       OR jsonb_array_length(p -> 'events') = 0 THEN
        RAISE EXCEPTION 'reattribution: events must be a non-empty array';
    END IF;
    SELECT array_agg(cairn_uuid_or_raise('events', x, 'reattribution'))
      INTO v_ids FROM jsonb_array_elements_text(p -> 'events') x;
    IF cardinality(v_ids) <> (SELECT count(DISTINCT u) FROM unnest(v_ids) u) THEN
        RAISE EXCEPTION 'reattribution: an event is named twice';
    END IF;
    IF jsonb_typeof(p -> 'reason') IS DISTINCT FROM 'string'
       OR length(btrim(p ->> 'reason')) = 0 THEN
        RAISE EXCEPTION 'reattribution: a reason is required';
    END IF;
    IF (p ->> 'basis') IS NULL OR (p ->> 'basis') NOT IN
           ('misfiled', 'wrong-chart', 'wrong-mark', 'identity-theft', 'other') THEN
        RAISE EXCEPTION 'reattribution: basis must be misfiled, wrong-chart, wrong-mark, identity-theft or other';
    END IF;
    IF jsonb_typeof(p -> 'needs') IS DISTINCT FROM 'number'
       OR (p ->> 'needs') NOT IN ('0', '1') THEN
        RAISE EXCEPTION 'reattribution: needs must be 0 or 1';
    END IF;
    -- A peer's event is admitted as stated (ADR-0118 decision 9; ADR-0061 decision 3's
    -- strict-submit, lenient-apply): only this node's own door judges who may move what.
    IF current_setting('cairn.remote_apply', true) IS DISTINCT FROM 'on' THEN
        PERFORM cairn_check_reattribution_local(b, v_from, v_to, v_ids);
    END IF;
END;
$$;
REVOKE EXECUTE ON FUNCTION cairn_check_reattribution_assertion(text, jsonb) FROM PUBLIC;

INSERT INTO cairn_event_twin_check (event_type, check_fn, twin_required_msg) VALUES
    ('identity.reattribute.asserted', 'cairn_check_reattribution_assertion',
     'a reattribution requires a non-empty authored twin (§5.5)')
ON CONFLICT (event_type) DO UPDATE SET
    check_fn          = EXCLUDED.check_fn,
    twin_required_msg = EXCLUDED.twin_required_msg
WHERE (cairn_event_twin_check.check_fn, cairn_event_twin_check.twin_required_msg)
      IS DISTINCT FROM (EXCLUDED.check_fn, EXCLUDED.twin_required_msg);

-- 2b. A note as a whole statement (ADR-0118 decision 1): the note `p_root`, every addendum to it
--     (transitively: an addendum can be added to), and every vouch naming one of those parts.
--     Called only by db/095's cairn_statement_of (the ONE definition the doors and the CLI read)
--     and by tests. Read from the projections, so a part or a vouch this node cannot read (no
--     key yet) is not in it. Empty for an id that is not a note.
CREATE OR REPLACE FUNCTION cairn_note_statement(p_root uuid)
RETURNS uuid[] LANGUAGE sql STABLE
SET search_path = public, pg_temp
AS $$
    WITH RECURSIVE part(event_id) AS (
        SELECT n.event_id FROM clinical_note n WHERE n.event_id = p_root
        UNION
        SELECT n.event_id FROM clinical_note n JOIN part ON n.refs @> jsonb_build_array(
                   jsonb_build_object('rel', 'addendum-to', 'event', part.event_id::text))
    )
    SELECT COALESCE(array_agg(x ORDER BY x), '{}') FROM (
        SELECT event_id FROM part
        UNION
        SELECT a.event_id FROM clinical_note_attestation a WHERE a.target IN (SELECT event_id FROM part)
    ) s(x)
$$;
REVOKE EXECUTE ON FUNCTION cairn_note_statement(uuid) FROM PUBLIC;

-- 3. The re-fold (ADR-0118 decision 8). After the overlay changes, the projection rows of every
--    affected chart are rebuilt from the log, exactly as a rebuild would build them:
--
--    a. the CLOSURE of tables: every table an applier of `p_types` writes, then every table written
--       by any applier that writes one of those, until nothing is added. An applier writing a
--       closure table is re-run below, so every table it writes must be cleared too, or it would
--       write a second copy (a counter would count twice);
--    b. each closure table loses the charts' rows: by `patient_id`, or, for a table without one, by
--       the content address of every event now reading under one of the charts. A table with
--       neither column cannot be cleared for a chart, so the move is REFUSED, naming it (today only
--       `medication_group_member`; a note never reaches it);
--    c. every replay-eligible event of a type that writes the closure and reads under one of the
--       charts NOW (after the overlay change) is dispatched again, in HLC order, through ONLY the
--       appliers that write the closure.
--
--    It runs in the lenient apply posture, as cairn_reproject does (db/039): it replays events a
--    door already admitted, and the clamp-or-raise helpers must clamp here as they did then. The
--    caller's posture is restored afterwards: a reattribution applied by the STRICT door would
--    otherwise leave `cairn.remote_apply` on for the rest of that door's transaction, turning its
--    later refusals into flags (durable-rules trap 9).
CREATE OR REPLACE FUNCTION cairn_refold_charts(p_charts uuid[], p_types text[])
RETURNS void LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $$
DECLARE
    v_tables text[];
    v_next   text[];
    v_tbl    text;
    v_prev   text := current_setting('cairn.remote_apply', true);
    e        event_log;
    v_fn     text;
BEGIN
    SELECT array_agg(DISTINCT x) INTO v_tables
      FROM cairn_projection_apply a, unnest(a.projection_tables) x
     WHERE a.event_type = ANY (p_types);
    IF v_tables IS NULL THEN
        RETURN;  -- the moved types project nothing here: nothing to re-fold
    END IF;
    LOOP
        SELECT array_agg(DISTINCT x) INTO v_next
          FROM cairn_projection_apply a, unnest(a.projection_tables) x
         WHERE a.projection_tables && v_tables;
        EXIT WHEN v_next <@ v_tables;
        v_tables := v_next;
    END LOOP;

    -- A moved name, sex, date of birth or identifier changes what BOTH charts match, so each
    -- chart this node holds (a patient_chart row; db/056 reads a chart without one as "not held
    -- here") gets a duplicate-check notice, as db/056's cairn_match_enqueue writes one. db/056's
    -- triggers are not enough: they fire on INSERT and UPDATE, and the re-fold below only
    -- deletes the rows of a chart the move left with NO row of a table (A's only name moved
    -- away), so that chart would never be re-checked. It is here, not in the move's applier,
    -- because a withdraw's undo (db/093) calls this function directly. The tables are those of
    -- db/056's trigger list a moved type writes: a new matcher input there belongs here too.
    IF v_tables && ARRAY['patient_name', 'patient_demographic', 'patient_identifier'] THEN
        INSERT INTO match_pending (patient_id, reason)
        SELECT pc.patient_id, 'change' FROM patient_chart pc WHERE pc.patient_id = ANY (p_charts);
        PERFORM pg_notify('cairn_match_pending', '');
    END IF;

    -- No shred may run beside a re-fold, which reads both charts and rewrites their rows as a
    -- reprojection does: the same lock, in the same mode, as cairn_reproject (db/005's
    -- cairn_lock_erasure_heal has both interleavings). Re-entrant inside cairn_reproject.
    PERFORM cairn_lock_erasure_heal(true);
    PERFORM set_config('cairn.remote_apply', 'on', true);
    FOREACH v_tbl IN ARRAY v_tables LOOP
        IF EXISTS (SELECT 1 FROM information_schema.columns c
                    WHERE c.table_schema = 'public' AND c.table_name = v_tbl
                      AND c.column_name = 'patient_id') THEN
            EXECUTE format('DELETE FROM %I WHERE patient_id = ANY ($1)', v_tbl) USING p_charts;
        ELSIF EXISTS (SELECT 1 FROM information_schema.columns c
                       WHERE c.table_schema = 'public' AND c.table_name = v_tbl
                         AND c.column_name = 'content_address') THEN
            EXECUTE format(
                'DELETE FROM %I WHERE content_address IN ('
                '  SELECT el.content_address FROM event_log el'
                '   WHERE (el.patient_id = ANY ($1) OR el.event_id IN ('
                '            SELECT r.event_id FROM event_reattribution r WHERE r.to_patient = ANY ($1)))'
                '     AND (cairn_event_as_projected(el)).patient_id = ANY ($1))', v_tbl)
            USING p_charts;
        ELSE
            RAISE EXCEPTION
                'reattribution: projection table "%" has neither patient_id nor content_address, so its rows cannot be re-folded for a chart; this statement cannot be moved yet',
                v_tbl;
        END IF;
    END LOOP;

    FOR e IN
        SELECT el.* FROM event_log el
         WHERE el.event_type IN (SELECT a.event_type FROM cairn_projection_apply a
                                  WHERE a.projection_tables && v_tables)
           AND cairn_replay_eligible(el)
           -- The index paths first (signed here, or moved here), then the deciding test: without
           -- them a move reads every event of these types on the node (PR #1261 review).
           AND (el.patient_id = ANY (p_charts)
                OR el.event_id IN (SELECT r.event_id FROM event_reattribution r
                                    WHERE r.to_patient = ANY (p_charts)))
           AND (cairn_event_as_projected(el)).patient_id = ANY (p_charts)
         ORDER BY el.hlc_wall, el.hlc_counter, el.node_origin, el.event_id
    LOOP
        FOR v_fn IN
            SELECT a.apply_fn FROM cairn_projection_apply a
             WHERE a.event_type = e.event_type AND a.projection_tables && v_tables
             ORDER BY a.run_order, a.apply_fn
        LOOP
            EXECUTE format('SELECT %I($1)', v_fn) USING cairn_event_as_projected(e);
        END LOOP;
    END LOOP;
    PERFORM set_config('cairn.remote_apply', COALESCE(v_prev, ''), true);
END;
$$;
REVOKE EXECUTE ON FUNCTION cairn_refold_charts(uuid[], text[]) FROM PUBLIC;

-- 4. The applier: record the overlay, then re-fold. The charts re-folded are `from`, `to`, and
--    every chart a named event read under BEFORE this event (a peer's `from` is taken as stated,
--    and the overlay may already have moved an event elsewhere: each such chart loses its row).
--    A named event not yet held still gets its overlay row, so it projects under `to` when it
--    arrives (premise 4). Re-running it is harmless (heal_safe): the upsert keeps the winner and
--    the re-fold rebuilds the same rows.
--
--    It runs only for a move in effect (db/093's cairn_reattribution_in_effect): a `needs` 1 move
--    waits here, writing nothing, until its countersign arrives.
--
--    In a full rebuild (cairn_reproject('', true)) this table is truncated with the others, and
--    the `clinical.*` types replay BEFORE this one (types replay in event_type order), so the notes
--    first land on their signed charts; this applier's re-fold then moves them. That is why the
--    re-fold runs on every application, not only when the overlay changed.
CREATE OR REPLACE FUNCTION event_reattribution_apply(e event_log)
RETURNS void LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $$
DECLARE
    p        jsonb := e.body;
    v_ids    uuid[];
    v_to     uuid;
    v_charts uuid[];
    v_chart  uuid;
    v_types  text[];
BEGIN
    IF e.sealed THEN RETURN; END IF;  -- identity plane is clear; a sealed row is noise (db/025)
    -- The move's own lock (db/093 section 3b), before the rule reads the countersign rows: a
    -- countersign being applied in another session is waited for, then read committed. Taken
    -- BEFORE the chart locks below (the one lock order).
    PERFORM cairn_lock_reattribution(e.event_id);
    -- Slice 3 (db/093): a move that is not in effect (pending its countersignature, or withdrawn)
    -- writes no overlay and re-folds nothing. The countersign's applier calls this again when the
    -- move's turn comes. The rule reads no eligibility: being dispatched is being eligible (R6).
    IF NOT cairn_reattribution_in_effect(e) THEN RETURN; END IF;
    v_to := (p ->> 'to')::uuid;
    SELECT array_agg(x::uuid) INTO v_ids FROM jsonb_array_elements_text(p -> 'events') x;

    SELECT array_agg(DISTINCT c) INTO v_charts FROM (
        SELECT (p ->> 'from')::uuid
        UNION SELECT v_to
        UNION SELECT (cairn_event_as_projected(el)).patient_id
                FROM event_log el WHERE el.event_id = ANY (v_ids)
    ) s(c) WHERE c IS NOT NULL;
    -- Only a movable type re-folds (db/005's cairn_event_type_movable); an overlay row naming any
    -- other held event is not written, and one naming an event not yet held is ignored by every
    -- reader if it turns out not to be movable.
    SELECT array_agg(DISTINCT el.event_type) INTO v_types
      FROM event_log el WHERE el.event_id = ANY (v_ids) AND cairn_event_type_movable(el.event_type);

    INSERT INTO event_reattribution AS r
        (event_id, to_patient, by_event, by_hlc_wall, by_hlc_counter, by_origin, by_address)
    SELECT u, v_to, e.event_id, e.hlc_wall, e.hlc_counter, e.node_origin, e.content_address
      FROM unnest(v_ids) u
     WHERE NOT EXISTS (SELECT 1 FROM event_log el
                        WHERE el.event_id = u AND NOT cairn_event_type_movable(el.event_type))
    ON CONFLICT (event_id) DO UPDATE SET
        to_patient     = EXCLUDED.to_patient,
        by_event       = EXCLUDED.by_event,
        by_hlc_wall    = EXCLUDED.by_hlc_wall,
        by_hlc_counter = EXCLUDED.by_hlc_counter,
        by_origin      = EXCLUDED.by_origin,
        by_address     = EXCLUDED.by_address
    WHERE cairn_hlc_overlay_wins(
        EXCLUDED.by_hlc_wall, EXCLUDED.by_hlc_counter, EXCLUDED.by_origin, EXCLUDED.by_address,
        r.by_hlc_wall, r.by_hlc_counter, r.by_origin, r.by_address);

    -- Every chart the re-fold rewrites, EXCLUSIVE and in order (the local floor already holds
    -- `from` and `to`; a peer's move takes them here).
    FOREACH v_chart IN ARRAY (SELECT array_agg(c ORDER BY c) FROM unnest(v_charts) c) LOOP
        PERFORM cairn_lock_chart(v_chart, true);
    END LOOP;

    IF v_types IS NOT NULL THEN
        PERFORM cairn_refold_charts(v_charts, v_types);
    END IF;
END;
$$;
REVOKE EXECUTE ON FUNCTION event_reattribution_apply(event_log) FROM PUBLIC;

INSERT INTO cairn_projection_apply AS r (event_type, apply_fn, projection_tables, run_order, heal_safe)
VALUES ('identity.reattribute.asserted', 'event_reattribution_apply', ARRAY['event_reattribution'], 10, TRUE)
ON CONFLICT (event_type, apply_fn) DO UPDATE SET
    projection_tables = EXCLUDED.projection_tables,
    run_order         = EXCLUDED.run_order,
    heal_safe         = EXCLUDED.heal_safe
WHERE (r.projection_tables, r.run_order, r.heal_safe)
      IS DISTINCT FROM (EXCLUDED.projection_tables, EXCLUDED.run_order, EXCLUDED.heal_safe);

-- 5. The LOCAL door's rules (ADR-0118 decision 9; ADR-0119), each refusal in words a clinician
--    can act on: who moves, both charts registered, each event held and on `from` now, the set
--    one whole statement (db/095), a medication line's rules (db/096 section 5), no addition
--    still being written to it (section 5b), one pending move per event, then the tier: stating
--    FEWER countersignatures (`needs`) than db/094 computes is refused, naming every reason; more
--    is allowed (a mover may ask a colleague to agree).
--
--    The mover is the event's signer, and must be the one responsibility-bearing contributor (with
--    db/005's #195 binding that makes signer, attester and mover one enrolled human; the
--    suppressing class already forces a human attester).
--
--    The 24-hour window (cairn_reattribution_needs reads it) is measured on this node's own
--    clock: the part's `recorded_at` (its local arrival, stamped by the database) against
--    clock_timestamp(). Never the part's HLC: the HLC may run ahead of the clock (by up to the
--    drift ceiling), so an old part could look young.
--    shortcut: the window is a constant (`cairn_reattribution_window_ms`); when site policy gains
--    a row for it (ADR-0118 calls it a policy value), read that instead.
CREATE OR REPLACE FUNCTION cairn_reattribution_window_ms()
RETURNS bigint LANGUAGE sql IMMUTABLE AS $$ SELECT 86400000::bigint $$;  -- 24 h
REVOKE EXECUTE ON FUNCTION cairn_reattribution_window_ms() FROM PUBLIC;

-- 5a. The two demographic names this node's doors refuse to move, as the refusal (no label), or
--     NULL. ONE test, run where a move is filed (check (c) below) AND where it is countersigned
--     (db/094 check (3)): every move of a demographic entry written by this build's verbs waits
--     for a countersignature, so a name can be struck while its move waits. Bodies are clear; the
--     keys are db/012's, and the callsign's marks are the ones john_doe.rs writes.
--       * A John Doe's callsign ("Unknown-…") is born with the registration and names the CHART,
--         not a person (ADR-0121): moved, it would put a placeholder into the destination's
--         matching input and leave the John Doe chart with no header name.
--       * A name struck as false on `from` (ADR-0118 decision 5; db/025's name_repudiation, keyed
--         by chart and exact value, the plain equality patient_name_current's anti-join uses):
--         the strike stays on `from`, so the name stays with it; moved, B would show and match on
--         a known-false name.
--     Door-internal: no grant (a peer's move is admitted as stated, ADR-0118 decision 9).
CREATE OR REPLACE FUNCTION cairn_reattribution_name_refusal(p_from uuid, p_type text, p_body jsonb)
RETURNS text LANGUAGE sql STABLE
SET search_path = public, pg_temp
AS $$
    SELECT CASE
        WHEN p_type IS DISTINCT FROM 'demographic.field.asserted'
          OR p_body ->> 'field' IS DISTINCT FROM 'name' THEN NULL
        WHEN p_body -> 'facets' ->> 'use' = 'callsign'
         AND p_body ->> 'provenance' = 'system:john-doe-registration'
            THEN 'a callsign names the chart, not the person; it does not move'
        WHEN EXISTS (SELECT 1 FROM name_repudiation r
                      WHERE r.subject = p_from AND r.value = p_body ->> 'value')
            THEN 'this name was struck as false on the chart it is on; it stays there, with the entry that says why'
    END
$$;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_name_refusal(uuid, text, jsonb) FROM PUBLIC;

-- 5b. An addition still being written to the statement `p_ids` (slice 5a, W15), as the refusal
--     (no label), or NULL. An addendum is typed into a DRAFT whose header names the note part it
--     adds to (db/070's note_draft.addendum_to) and keeps the chart it was begun on. Moved, the
--     note would leave that draft adding to a note on another chart: it could never be signed
--     (db/064 rule 6), and the writer's words would be stranded. Nor may the draft follow the
--     note by itself: its writer may believe they are writing about the patient whose chart they
--     have open. So the move waits until the addition is signed (it then joins the statement) or
--     discarded. An open draft is a row in note_draft: a sign or a discard deletes it (db/065).
--     ONE test, run where a move is filed (check (d) below) AND where it is countersigned (db/094
--     check (4)): a draft can be begun while a move waits. A withdraw is never refused by it.
--     db/070's door makes a draft's header only under the chart lock, so a header is made either
--     before a move takes the chart (and this sees it) or after the move commits (and the door
--     then finds no note on that chart). Door-internal: no grant (a peer's move is admitted as
--     stated, ADR-0118 decision 9, so a peer's move can still strand a draft here).
CREATE OR REPLACE FUNCTION cairn_reattribution_open_addition_refusal(p_ids uuid[])
RETURNS text LANGUAGE sql STABLE
SET search_path = public, pg_temp
AS $$
    SELECT 'someone is still adding to this note; it can be moved once that addition is signed or discarded'
     WHERE EXISTS (SELECT 1 FROM note_draft d WHERE d.addendum_to = ANY (p_ids))
$$;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_open_addition_refusal(uuid[]) FROM PUBLIC;

CREATE OR REPLACE FUNCTION cairn_check_reattribution_local(
    b jsonb, p_from uuid, p_to uuid, p_ids uuid[])
RETURNS void LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $$
DECLARE
    p         jsonb  := b -> 'payload';
    v_mover   text   := b ->> 'signer_key_id';
    v_bearing jsonb;
    v_id      uuid;
    v_ev      event_log;
    v_type    text;     -- p_ids[1]'s event type, for (d)'s refusal
    v_refusal text;
    v_whole   uuid[];
    v_other   uuid;
    v_needs   jsonb;
BEGIN
    -- (0) The move's own lock first (db/093 section 3b: the one lock order is move, then charts;
    --     the applier takes it again, re-entrantly). Then both charts EXCLUSIVE, lower uuid first,
    --     before anything below is read (db/005's cairn_lock_chart: no door writes to either chart
    --     until this move commits or aborts).
    PERFORM cairn_lock_reattribution(cairn_uuid_or_raise('event_id', b ->> 'event_id', 'reattribution'));
    PERFORM cairn_lock_chart(LEAST(p_from, p_to), true);
    PERFORM cairn_lock_chart(GREATEST(p_from, p_to), true);

    -- (a) Who moves: the signer, carrying responsibility themselves.
    IF jsonb_typeof(b -> 'contributors') IS DISTINCT FROM 'array'
       OR (SELECT count(*) FROM jsonb_array_elements(b -> 'contributors') c
            WHERE c ? 'responsibility') <> 1 THEN
        RAISE EXCEPTION 'reattribution: exactly one contributor must carry responsibility (the mover)';
    END IF;
    SELECT c INTO v_bearing FROM jsonb_array_elements(b -> 'contributors') c WHERE c ? 'responsibility';
    IF v_bearing ->> 'actor_id' IS DISTINCT FROM v_mover THEN
        RAISE EXCEPTION 'reattribution: the mover must be the event''s signer';
    END IF;

    -- (b) Both charts are charts here.
    IF NOT EXISTS (SELECT 1 FROM patient_registration_current r WHERE r.patient_id = p_from) THEN
        RAISE EXCEPTION 'reattribution: chart % is not registered on this node', p_from;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM patient_registration_current r WHERE r.patient_id = p_to) THEN
        RAISE EXCEPTION 'reattribution: chart % is not registered on this node', p_to;
    END IF;

    -- (c) Each event: held, and on the "from" chart NOW. Whether its type moves at all is (d)'s:
    --     a type this build does not move has no statement.
    FOREACH v_id IN ARRAY p_ids LOOP
        SELECT * INTO v_ev FROM event_log el WHERE el.event_id = v_id;
        IF NOT FOUND THEN
            RAISE EXCEPTION 'reattribution: event % is not held on this node', v_id;
        END IF;
        IF cairn_effective_chart(v_ev) IS DISTINCT FROM p_from THEN
            RAISE EXCEPTION 'reattribution: event % reads under chart %, not %',
                v_id, cairn_effective_chart(v_ev), p_from;
        END IF;
        IF v_ev.event_type = 'clinical.note-discard.asserted' THEN
            RAISE EXCEPTION 'reattribution: event % records a discarded draft, which is not part of any note; moving one is not built yet', v_id;
        END IF;
        -- A callsign, or a name struck as false on `from`: this node's door refuses to move either
        -- (section 5a, which the countersign door, db/094 check (3), runs again).
        v_refusal := cairn_reattribution_name_refusal(p_from, v_ev.event_type, v_ev.body);
        IF v_refusal IS NOT NULL THEN
            RAISE EXCEPTION 'reattribution: %', v_refusal;
        END IF;
        v_type := COALESCE(v_type, v_ev.event_type);  -- the first iteration is p_ids[1]
    END LOOP;

    -- (d) The set is ONE whole statement (decision 1): exactly the statement its first event
    --     belongs to (cairn_statement_of, db/095, the ONE definition: from any member, on that
    --     member's chart only), nothing left out and nothing extra. An empty statement is a type
    --     this build does not move (an identity-plane event, a sensitivity grade, a medication
    --     reconciliation or separation, which is never part of a line), or an event (or what it
    --     hangs off) this node cannot read: fail closed.
    v_whole := cairn_statement_of(p_ids[1]);
    IF cardinality(v_whole) = 0 THEN
        RAISE EXCEPTION 'reattribution: event % (type %) cannot be moved in this build, or it or the statement it belongs to cannot be read on this node',
            p_ids[1], v_type;
    END IF;
    SELECT x INTO v_id FROM unnest(v_whole) x WHERE x <> ALL (p_ids) ORDER BY x LIMIT 1;
    IF FOUND THEN
        RAISE EXCEPTION 'reattribution: the move leaves out event %, which belongs to the same statement; a statement moves whole',
            v_id;
    END IF;
    SELECT x INTO v_id FROM unnest(p_ids) x WHERE x <> ALL (v_whole) ORDER BY x LIMIT 1;
    IF FOUND THEN
        RAISE EXCEPTION 'reattribution: event % is not part of the statement event % belongs to (or cannot be read on this node)',
            v_id, p_ids[1];
    END IF;
    v_refusal := cairn_reattribution_medication_refusal(p_ids, p);  -- db/094 runs it again
    IF v_refusal IS NOT NULL THEN
        RAISE EXCEPTION 'reattribution: %', v_refusal;
    END IF;
    v_refusal := cairn_reattribution_open_addition_refusal(p_ids);  -- section 5b; db/094 too
    IF v_refusal IS NOT NULL THEN
        RAISE EXCEPTION 'reattribution: %', v_refusal;
    END IF;

    -- (e) One pending move per statement (slice 3 design §7): a move naming an event that a
    --     pending move already names is refused, so a countersigner never sees two competing
    --     moves of one statement; to change the destination the mover withdraws the first and
    --     files again. No other move's lock is needed. Two LOCAL moves of one statement serialize
    --     on the chart lock of their shared `from` (each requires its events to read under its
    --     `from` now, (c)). A follow-up committing meanwhile only takes a move OUT of pending,
    --     so reading it as still pending is a refusal the mover can retry, never an admission.
    --     The one thing that puts a move INTO pending unseen is a peer's, which no lock here
    --     could stop: a partition admits it as stated anyway.
    SELECT x::uuid, el.event_id INTO v_id, v_other
      FROM event_log el, jsonb_array_elements_text(el.body -> 'events') x
     WHERE el.event_id = ANY (cairn_reattribution_moves_naming(
                                  (b ->> 'event_id')::uuid, p_ids))  -- db/093 6a
       AND x::uuid = ANY (p_ids)
       AND cairn_reattribution_pending_state(el) = 'pending'
     ORDER BY x::uuid, el.event_id LIMIT 1;
    IF FOUND THEN
        RAISE EXCEPTION 'reattribution: event % is already in a move waiting for a countersignature (move %); withdraw it first (its mover or a countersigner can)',
            v_id, v_other;
    END IF;

    -- (f) The tier: the move may not state fewer countersignatures than it needs (db/094).
    v_needs := cairn_reattribution_needs(b, p_from, p_to, p_ids);
    IF (p ->> 'needs')::int < (v_needs ->> 'needs')::int THEN
        RAISE EXCEPTION 'reattribution: this move needs a countersignature (needs 1), but states needs 0: %',
            (SELECT string_agg(r, '; ' ORDER BY i)
               FROM jsonb_array_elements_text(v_needs -> 'reasons') WITH ORDINALITY t(r, i));
    END IF;
END;
$$;
REVOKE EXECUTE ON FUNCTION cairn_check_reattribution_local(jsonb, uuid, uuid, uuid[]) FROM PUBLIC;

COMMIT;
