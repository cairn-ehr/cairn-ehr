-- db/099_reattribution_sheet.sql
-- Cairn — §5.5 reattribution, slice 5c-2: what a person entered on the wrong chart, for the
-- window's move sheet (#1302; ADR-0127; design
-- docs/superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md, "5c-2: the move
-- sheet").
--
-- On paper: a clinician who finds their sheets in the wrong folder leafs through it and takes out
-- the ones in their own hand. This file is that leafing. `cairn_reattribution_sheet` answers, for
-- the charts of one record, every whole statement (db/095's cairn_statement_of: what one move
-- carries) that holds something of one person's from the last 24 hours, and why each can or cannot
-- move. It decides nothing about what to move: the window ticks, the person presses, and the move
-- door (db/091) judges every move again.
--
-- Why a new file: it is a door the window calls, and such a door lands in a new file (CONTRIBUTING's
-- migration checklist; ADR-0111 decision 2), so the window floor can be raised to the generation
-- that brought it (99). A window at or above the floor calls it as it is here, so its released keys
-- are final: a key may be added (the answer is jsonb for that), and any other change is a new
-- function, never an edit of this one.
--
-- Every statement is idempotent: the loader replays this file on every schema change.

BEGIN;

-- 1. The kinds of event the sheet is about: notes and their signatures, allergies, medications.
--    Not a discarded note's marker, a reconciliation or a separation: none is in any statement, so
--    none can move. Not a demographic entry (#1211): the sheet's last line says those stay.
CREATE OR REPLACE FUNCTION cairn_reattribution_sheet_kind(p_type text)
RETURNS boolean LANGUAGE sql IMMUTABLE AS $$
    SELECT p_type IN ('clinical.note.asserted', 'clinical.note-attestation.asserted')
        OR p_type LIKE 'clinical.allergy%'
        OR (p_type LIKE 'clinical.medication%'
            AND p_type NOT IN ('clinical.medication-reconciliation.asserted',
                               'clinical.medication-separation.asserted'))
$$;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_sheet_kind(text) FROM PUBLIC;

-- 2. Whose hand is in the event `e`, for the person whose signing keys are `p_keys`:
--      wrote   a contributor `authored` or `drafted` with one of their keys. This is the person's
--              own work even when somebody else signed it, or the quarantine timer did (db/067).
--      signed  their key signed it, or they have any other part in it (they vouched for it). True
--              of their own words too, when they signed those themselves.
--      others  the names of every other contributor, sorted; JSON null for a key this node cannot
--              name. A node that only `recorded` the event is nobody.
--    "Wrote it" is a new question: the floor's "signed or vouched for" (which decides the
--    countersignature, db/094) is another one and is not asked here. A contributor set a peer wrote
--    badly (not an array, no key in it) names nobody; it never raises.
CREATE OR REPLACE FUNCTION cairn_reattribution_sheet_hands(e event_log, p_keys text[])
RETURNS TABLE (wrote boolean, signed boolean, others jsonb)
LANGUAGE sql STABLE
SET search_path = public, pg_temp
AS $$
    WITH hand AS (
        SELECT c ->> 'actor_id' AS key, c ->> 'role' AS role
          FROM jsonb_array_elements(CASE WHEN jsonb_typeof(e.contributors) = 'array'
                                         THEN e.contributors ELSE '[]' END) c
         WHERE c ->> 'role' IS DISTINCT FROM 'recorded'
    ), named AS (
        SELECT DISTINCT cairn_note_signer_name(h.key) AS name
          FROM hand h WHERE h.key IS NOT NULL AND NOT h.key = ANY (p_keys)
    )
    SELECT EXISTS (SELECT 1 FROM hand h WHERE h.key = ANY (p_keys) AND h.role IN ('authored', 'drafted')),
           e.signer_key_id = ANY (p_keys)
               OR EXISTS (SELECT 1 FROM hand h WHERE h.key = ANY (p_keys)
                                                 AND h.role NOT IN ('authored', 'drafted')),
           (SELECT COALESCE(jsonb_agg(n.name ORDER BY n.name), '[]') FROM named n)
$$;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_sheet_hands(event_log, text[]) FROM PUBLIC;

-- 3. One statement as the sheet needs it. `p_ids` is the whole statement, or, when `p_read` is
--    false, the one event whose statement this node cannot read. Keys (final once released):
--      chart      the chart it reads on now
--      events     each event, oldest first: `id`, `type`, `at` (recorded here), `ended` (when a
--                 note was last typed in, else null: the quarantine timer may commit it hours
--                 later), `given` (when a dose recorded as given was GIVEN, db/082's given_at,
--                 else null: it may have been charted hours after), `completes` (the stop that
--                 giving a stat order signed with the dose, db/082, else null: that stop is part
--                 of the give, not a stop somebody pressed), `fresh` (recorded since `p_since`
--                 AND made at the node `p_node`), `begins`, `adds` (a note that adds to another),
--                 and section 2's `wrote`, `signed`, `others`
--      placed_at  when its beginning was made: a note's when it was STARTED (a note begun on this
--                 chart and signed after coming back belongs to the first visit), anything else's
--                 when it was recorded; with no beginning, its oldest event
--      threads    the medication threads its events are on
--      doses      its standing given doses (db/096), each of which needs "who received it?"
--      cannot     why it cannot move, the first that holds, or null
--
--    BEGINS: a note that adds to nothing, an allergy entry that corrects nothing, a "none known",
--    a medication entry that restores nothing. An event this node cannot read begins nothing.
--    A statement nothing begins is nobody's to take by default: the first event left may be the
--    person's own stop of somebody else's medicine (the window lists it under "stays").
CREATE OR REPLACE FUNCTION cairn_reattribution_sheet_statement(
    p_ids uuid[], p_read boolean, p_keys text[], p_node text, p_since timestamptz)
RETURNS jsonb LANGUAGE sql STABLE
SET search_path = public, pg_temp
AS $$
    WITH ev AS MATERIALIZED (
        SELECT el.event_id AS id, el.event_type AS type, el.recorded_at AS at, c.chart,
               el.recorded_at >= p_since AND el.node_origin = p_node AS fresh,
               n.recording_started, n.recording_ended, g.given_at, g.completes,
               h.wrote, h.signed, h.others,
               cairn_medication_event_thread(el.event_type, cairn_clear_payload(el), c.chart) AS thread,
               CASE el.event_type
                   WHEN 'clinical.note.asserted' THEN
                       COALESCE(NOT n.refs @> '[{"rel": "addendum-to"}]', false)
                   WHEN 'clinical.allergy.asserted' THEN
                       COALESCE(NOT a.refs @> '[{"rel": "correction-of"}]', false)
                   WHEN 'clinical.allergy-none.asserted' THEN p_read
                   WHEN 'clinical.medication.asserted' THEN
                       COALESCE((cairn_clear_payload(el) ->> 'restores') IS NULL
                                AND cairn_clear_payload(el) IS NOT NULL, false)
                   ELSE false END AS begins,
               COALESCE(n.refs @> '[{"rel": "addendum-to"}]', false) AS adds
          FROM event_log el
         CROSS JOIN LATERAL (SELECT cairn_chart_of(el.event_id, el.patient_id) AS chart) c
         CROSS JOIN LATERAL cairn_reattribution_sheet_hands(el, p_keys) h
          LEFT JOIN clinical_note n ON n.event_id = el.event_id
          LEFT JOIN clinical_allergy a ON a.event_id = el.event_id
          LEFT JOIN medication_given g ON g.event_id = el.event_id
         WHERE el.event_id = ANY (p_ids)
    ), dose AS MATERIALIZED (
        SELECT ev.id, ev.at FROM ev WHERE cairn_medication_given_standing(ev.id)
    )
    SELECT jsonb_build_object(
        'chart', min(ev.chart::text),
        'events', jsonb_agg(jsonb_build_object(
            'id', ev.id, 'type', ev.type, 'at', ev.at, 'ended', ev.recording_ended,
            'given', ev.given_at, 'completes', ev.completes, 'fresh', ev.fresh,
            'begins', ev.begins, 'adds', ev.adds, 'wrote', ev.wrote, 'signed', ev.signed,
            'others', ev.others)
            ORDER BY ev.at, ev.id),
        'placed_at', COALESCE(min(ev.recording_started) FILTER (WHERE ev.begins),
                              min(ev.at) FILTER (WHERE ev.begins), min(ev.at)),
        'threads', COALESCE(jsonb_agg(DISTINCT ev.thread) FILTER (WHERE ev.thread IS NOT NULL), '[]'),
        'doses', (SELECT COALESCE(jsonb_agg(d.id ORDER BY d.at, d.id), '[]') FROM dose d),
        -- The first reason that holds. "Uncounted" comes before "waiting", because the rule calls an
        -- uncounted arrival's move pending too, and "it waits to move" would be said of a
        -- statement that has already come. Each asks the function the floor's own doors ask.
        -- shortcut: cairn_reattribution_moves_naming reads every move on the node, once per
        -- statement; index the moves' events when a node holds thousands of moves.
        'cannot', CASE
            WHEN NOT p_read THEN 'unreadable'
            WHEN EXISTS (SELECT 1 FROM event_reattribution r JOIN event_log m ON m.event_id = r.by_event
                          WHERE r.event_id = ANY (p_ids)
                            AND cairn_reattribution_in_effect_uncounted(m)) THEN 'uncounted'
            WHEN EXISTS (SELECT 1 FROM event_log m
                          WHERE m.event_id = ANY (cairn_reattribution_moves_naming(
                                    '00000000-0000-0000-0000-000000000000', p_ids))  -- no move left out
                            AND cairn_reattribution_pending_state(m) = 'pending') THEN 'waiting'
            -- Said with the dose statement the line would carry, so the only refusal left is
            -- "reconciled with another line" (db/096 rule 1).
            WHEN cairn_reattribution_medication_refusal(p_ids, CASE
                     WHEN EXISTS (SELECT 1 FROM dose) THEN '{"dose_received_by": "destination"}'
                     ELSE '{}' END::jsonb) IS NOT NULL THEN 'reconciled'
            WHEN cairn_reattribution_open_addition_refusal(p_ids) IS NOT NULL THEN 'adding'
            END)
      FROM ev
$$;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_sheet_statement(uuid[], boolean, text[], text, timestamptz) FROM PUBLIC;

-- 4. The sheet of the record whose charts are `p_charts`, for the person `p_staff` (a vault staff
--    id; NULL when nobody is named, and then only `p_named` is answered), at the node `p_node` (the
--    window's own node origin: no file may read db/007's local_node, db/048).
--    `p_named` is the entry the person pressed *Move* on, or NULL: an event id, or, because a
--    medication row names its thread and no event, a medication_id. Its statement is answered
--    whoever made it and whenever, if it reads on one of p_charts; otherwise nothing is said of it.
--
--    Keys: `now` (this node's clock), `statements` (section 3, each with `named`), `gone` (every
--    time this person worked here in the window on what reads on another chart now, a note's start
--    and last keystroke included, and when they signed it, but not when the timer committed it:
--    times and nothing else, because a reader of this chart must not learn what moved where),
--    `unread`
--    (the allergy and medication events on these charts this node cannot read, so part of a moved
--    statement may stay behind).
--
--    A CANDIDATE was written or signed by the person, in the last 24 h (the floor's own window,
--    db/091), made at this node, and reads on one of p_charts now. Made at this node: a peer's old
--    entry that arrives today was recorded here today, and is not something they just entered.
--
--    CANDIDATES FIRST: signed under one of the charts UNION moved to one, in a MATERIALIZED CTE
--    (the fence), then cairn_chart_of on those alone (db/095's shape).
--
--    STABLE, reads only. SECURITY DEFINER: the window may read neither the overlay, the follow-ups
--    nor db/095's functions. It answers nothing of a chart outside p_charts.
CREATE OR REPLACE FUNCTION cairn_reattribution_sheet(
    p_charts uuid[], p_staff text, p_node text, p_named uuid)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
    v_now   timestamptz := clock_timestamp();
    v_since timestamptz := v_now - cairn_reattribution_window_ms() * interval '1 millisecond';
    v_keys  text[];
    v_named uuid;
    v_seen  uuid[] := '{}';  -- every event already answered in a statement
    v_ids   uuid[];
    v_out   jsonb := '[]';
    v_gone  jsonb;
    r       record;
BEGIN
    -- Every key this person has had here: one they have replaced since still wrote what it wrote.
    SELECT COALESCE(array_agg(DISTINCT ae.signing_key_id), '{}') INTO v_keys
      FROM actor_event ae
     WHERE ae.actor_id = decode(cairn_note_staff_actor(p_staff), 'hex')
       AND cairn_note_key_actor(ae.signing_key_id) = cairn_note_staff_actor(p_staff);

    SELECT el.event_id INTO v_named FROM event_log el WHERE el.event_id = p_named;
    IF NOT FOUND THEN
        SELECT el.event_id INTO v_named
          FROM medication_statement ms JOIN event_log el ON el.content_address = ms.content_address
         WHERE ms.medication_id = p_named;
    END IF;
    PERFORM 1 FROM event_log el
      WHERE el.event_id = v_named AND cairn_reattribution_sheet_kind(el.event_type)
        AND cairn_chart_of(el.event_id, el.patient_id) = ANY (p_charts);
    IF NOT FOUND THEN
        v_named := NULL;
    END IF;

    FOR r IN
        WITH here AS MATERIALIZED (
            SELECT s.event_id FROM event_log s WHERE s.patient_id = ANY (p_charts)
            UNION
            SELECT m.event_id FROM event_reattribution m WHERE m.to_patient = ANY (p_charts)
        )
        SELECT el.event_id AS id, el.recorded_at AS at
          FROM here JOIN event_log el USING (event_id)
         CROSS JOIN LATERAL cairn_reattribution_sheet_hands(el, v_keys) h
         WHERE cairn_reattribution_sheet_kind(el.event_type)
           AND el.recorded_at >= v_since AND el.node_origin = p_node
           AND (h.wrote OR h.signed)
           AND cairn_chart_of(el.event_id, el.patient_id) = ANY (p_charts)
        UNION ALL
        SELECT v_named, '-infinity' WHERE v_named IS NOT NULL
        ORDER BY at, id
    LOOP
        CONTINUE WHEN r.id = ANY (v_seen);
        v_ids := cairn_statement_of(r.id);
        v_seen := v_seen || v_ids || r.id;
        v_out := v_out || jsonb_build_array(
            cairn_reattribution_sheet_statement(
                CASE WHEN cardinality(v_ids) > 0 THEN v_ids ELSE ARRAY[r.id] END,
                cardinality(v_ids) > 0, v_keys, p_node, v_since)
            || jsonb_build_object('named', r.id IS NOT DISTINCT FROM v_named));
    END LOOP;

    SELECT COALESCE(jsonb_agg(t.at ORDER BY t.at), '[]') INTO v_gone
      FROM event_log el
     CROSS JOIN LATERAL cairn_reattribution_sheet_hands(el, v_keys) h
      LEFT JOIN clinical_note n ON n.event_id = el.event_id
     -- Not the quarantine timer's commit of their words: that is no time they worked here
     -- (section 3's `ended`; the window leaves it out by the same rule, sheet_view.rs).
     CROSS JOIN LATERAL unnest(ARRAY[n.recording_started, n.recording_ended,
                                     CASE WHEN h.signed OR n.recording_ended IS NULL
                                          THEN el.recorded_at END]) AS t(at)
     WHERE el.patient_id = ANY (p_charts) AND cairn_reattribution_sheet_kind(el.event_type)
       AND el.recorded_at >= v_since AND el.node_origin = p_node AND (h.wrote OR h.signed)
       AND NOT cairn_chart_of(el.event_id, el.patient_id) = ANY (p_charts)
       AND t.at IS NOT NULL;

    RETURN jsonb_build_object(
        'now', v_now, 'statements', v_out, 'gone', v_gone,
        'unread', cairn_allergy_unreadable_count(p_charts)
            + (SELECT COALESCE(sum(cairn_patient_sealed_medication_without_custody(c)), 0)::bigint
                 FROM unnest(p_charts) c));
END;
$$;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_sheet(uuid[], text, text, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION cairn_reattribution_sheet(uuid[], text, text, uuid) TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_sheet(uuid[], text, text, uuid) FROM cairn_agent; -- #1129

COMMIT;
