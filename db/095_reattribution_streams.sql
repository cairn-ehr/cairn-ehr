-- db/095_reattribution_streams.sql
-- Cairn — §5.5 reattribution, slice 4a: moving allergy and demographic statements, not only notes
-- (#1219; ADR-0118; design docs/superpowers/specs/2026-12-01-reattribution-slice-4-other-streams-design.md).
--
-- What this file adds:
--   1. `cairn_statement_of`: the whole statement an event belongs to (ADR-0118 decision 1: a
--      statement moves whole). The move door, the countersign door and the CLI all read it, so
--      "what moves together" has ONE definition, here.
--   2. `cairn_allergy_unreadable_count`: the window's count of a chart's allergy events it cannot
--      read, on the chart each event is on NOW (design "Design — 4a" §4).
--
-- Every statement is idempotent: the loader replays this file on every schema change.

BEGIN;

-- 1. The whole statement `p_event` belongs to, sorted ascending; '{}' (never NULL) when there is
--    none. It works from ANY member, not only a note's root. Notes, allergies and demographics
--    are read from the projections exactly as db/091's cairn_note_statement is, so a member this
--    node cannot read (no key yet, no row) is not in it. A medication event is placed by its
--    clear payload (db/096), so one this node can read is a member even when no applier projected
--    it; one it cannot read is not.
--
--    Where `p_event` is found decides its members:
--      - a note part (clinical_note), or a vouch of one (start from its target): walk addendum-to
--        up to the part that adds to nothing, and take cairn_note_statement of it;
--      - an allergy entry, or a challenge or retraction that leads to one: every entry joined to it
--        by correction-of in either direction, every challenge of one of those entries, and every
--        retraction of one of those entries or challenges;
--      - a "none known" statement, or a retraction of one: that statement and its retractions;
--      - a demographic.field / demographic.identifier event: that event alone;
--      - any other medication event: its line, every event of one restore lineage on the
--        chart (cairn_medication_line_events, db/096);
--      - anywhere else, or nowhere: none.
--
--    Then only the members that read under the SAME chart as `p_event` NOW are kept (each one's
--    signed chart is `event_log.patient_id`, never a projection's, which a re-fold rewrites). So
--    a part left behind on A after a peer moved the rest is a statement of its own there, and a
--    straddling statement can still be moved back piece by piece.
--
--    Fail closed: an event not held, not readable here (for a demographic one, sealed or
--    deferred), or that belongs to no statement (a reconciliation or separation event, which
--    names two medication lines) has no statement, and the doors refuse it. A retraction whose
--    target is in none of the allergy tables has none either (it must never move without its
--    entry), and so does any event its own branch would leave out (a peer's de-label of a "none
--    known" statement or of another de-label: db/075 types a target only at the authoring door).
CREATE OR REPLACE FUNCTION cairn_statement_of(p_event uuid)
RETURNS uuid[] LANGUAGE plpgsql STABLE
SET search_path = public, pg_temp
AS $$
DECLARE
    v_chart   uuid;     -- the chart p_event reads under now
    v_type    text;
    v_admitted boolean; -- this node's floor read it, and its appliers project it here
    v_part    uuid;     -- a note part to walk up from
    v_roots   uuid[];
    v_target  uuid;     -- a retraction's or challenge's target
    v_entry   uuid;     -- an allergy entry the event leads to
    v_none    uuid;     -- a "none known" statement the event leads to
    v_members uuid[] := '{}';
BEGIN
    SELECT cairn_chart_of(el.event_id, el.patient_id), el.event_type,
           NOT el.sealed AND cairn_replay_eligible(el)
      INTO v_chart, v_type, v_admitted
      FROM event_log el WHERE el.event_id = p_event;
    IF NOT FOUND OR NOT cairn_event_type_movable(v_type) THEN
        RETURN '{}';
    END IF;

    -- A note: a part, or a vouch (whose target is the part it vouches for).
    IF EXISTS (SELECT 1 FROM clinical_note n WHERE n.event_id = p_event) THEN
        v_part := p_event;
    ELSE
        SELECT a.target INTO v_part FROM clinical_note_attestation a WHERE a.event_id = p_event;
    END IF;
    IF v_part IS NOT NULL THEN
        -- Walk addendum-to up to the part that adds to nothing; a parent this node cannot read
        -- ends the walk without a root, and the statement is empty (the old door's "exactly one
        -- part that is not an addendum", failing closed).
        WITH RECURSIVE up(event_id) AS (
            SELECT n.event_id FROM clinical_note n WHERE n.event_id = v_part
            UNION
            SELECT parent.event_id
              FROM up JOIN clinical_note n ON n.event_id = up.event_id
              CROSS JOIN jsonb_array_elements(n.refs) r
              JOIN clinical_note parent ON parent.event_id::text = r ->> 'event'
             WHERE r ->> 'rel' = 'addendum-to'
        )
        SELECT array_agg(n.event_id) INTO v_roots
          FROM up JOIN clinical_note n USING (event_id)
         WHERE NOT n.refs @> '[{"rel": "addendum-to"}]'::jsonb;
        IF cardinality(v_roots) = 1 THEN
            v_members := cairn_note_statement(v_roots[1]);
        END IF;

    -- A demographic entry moves alone. It has no projection row of its own to test, so "this
    -- node can read it" is "not sealed (db/020 admits a sealed one unread, and its appliers skip
    -- it) and not deferred (no applier has run on it)": otherwise none, failing closed.
    ELSIF v_type IN ('demographic.field.asserted', 'demographic.identifier.asserted') THEN
        IF v_admitted THEN
            v_members := ARRAY[p_event];
        END IF;

    -- A medication event: its line (db/096 says which events are one).
    ELSIF v_type LIKE 'clinical.medication%' THEN
        v_members := cairn_medication_line_events(p_event, v_chart);

    -- An allergy: find the entry (or "none known") the event leads to.
    ELSE
        IF EXISTS (SELECT 1 FROM clinical_allergy a WHERE a.event_id = p_event) THEN
            v_entry := p_event;
        ELSIF EXISTS (SELECT 1 FROM clinical_allergy_none x WHERE x.event_id = p_event) THEN
            v_none := p_event;
        ELSIF EXISTS (SELECT 1 FROM clinical_allergy_challenge ch WHERE ch.event_id = p_event) THEN
            -- A challenge belongs to the line of the ENTRY it de-labels. A peer's challenge can name
            -- anything (db/075 types the target only at the authoring door); any other target
            -- leaves both NULL: no statement.
            SELECT a.event_id INTO v_entry
              FROM clinical_allergy_challenge ch JOIN clinical_allergy a ON a.event_id = ch.target
             WHERE ch.event_id = p_event;
        ELSE
            SELECT r.target INTO v_target FROM clinical_allergy_retraction r WHERE r.event_id = p_event;
            IF EXISTS (SELECT 1 FROM clinical_allergy a WHERE a.event_id = v_target) THEN
                v_entry := v_target;
            ELSIF EXISTS (SELECT 1 FROM clinical_allergy_none x WHERE x.event_id = v_target) THEN
                v_none := v_target;
            ELSE
                -- A retraction of a challenge: the challenge leads on to its entry. A target found
                -- nowhere (not held, or unreadable here) leaves both NULL: no statement.
                SELECT a.event_id INTO v_entry
                  FROM clinical_allergy_challenge ch JOIN clinical_allergy a ON a.event_id = ch.target
                 WHERE ch.event_id = v_target;
            END IF;
        END IF;

        IF v_entry IS NOT NULL THEN
            WITH RECURSIVE line(event_id) AS (
                SELECT v_entry
                UNION
                -- an entry correcting a line entry, or the entry a line entry corrects
                SELECT a.event_id
                  FROM line JOIN clinical_allergy m ON m.event_id = line.event_id
                  JOIN clinical_allergy a
                    ON a.refs @> jsonb_build_array(jsonb_build_object(
                           'rel', 'correction-of', 'event', m.event_id::text))
                    OR m.refs @> jsonb_build_array(jsonb_build_object(
                           'rel', 'correction-of', 'event', a.event_id::text))
            ), challenges(event_id) AS (
                SELECT ch.event_id FROM clinical_allergy_challenge ch
                 WHERE ch.target IN (SELECT event_id FROM line)
            )
            SELECT array_agg(x) INTO v_members FROM (
                SELECT event_id FROM line
                UNION SELECT event_id FROM challenges
                UNION SELECT r.event_id FROM clinical_allergy_retraction r
                       WHERE r.target IN (SELECT event_id FROM line UNION SELECT event_id FROM challenges)
            ) s(x);
        ELSIF v_none IS NOT NULL THEN
            SELECT array_agg(x) INTO v_members FROM (
                SELECT v_none
                UNION SELECT r.event_id FROM clinical_allergy_retraction r WHERE r.target = v_none
            ) s(x);
        END IF;
    END IF;

    -- A statement always contains the event it was asked about; any shape that would not (a peer's
    -- event whose reference no door here typed) has none. Before the chart filter or after is the
    -- same: p_event reads under its own chart by definition.
    IF NOT p_event = ANY (v_members) THEN
        RETURN '{}';
    END IF;

    -- Keep only the members on p_event's chart now; sort.
    RETURN (SELECT COALESCE(array_agg(el.event_id ORDER BY el.event_id), '{}')
              FROM unnest(v_members) u(m) JOIN event_log el ON el.event_id = u.m
             WHERE cairn_chart_of(el.event_id, el.patient_id) = v_chart);
END;
$$;
REVOKE EXECUTE ON FUNCTION cairn_statement_of(uuid) FROM PUBLIC;

-- 2. How many allergy events (all four types) read under one of `p_charts` NOW yet have no row in
--    their projection. An applier projects every body it can read (db/074 step 7, db/075 step 8),
--    so a missing row is a body this node cannot read: no custody yet, or shredded (the shred
--    scrubs the row, db/037). The strip says "cannot be read", never "not yet asked"
--    (cairn_node::allergy::read). One exception: an entry, "none known" statement or de-label
--    a counted withdrawal names is not counted, because the withdrawal already says what became
--    of it (#1045, at the test).
--
--    The chart an event is on now is not `event_log.patient_id` once it has been moved, so the
--    count asks cairn_chart_of. It first gathers the candidates: the allergy events signed under
--    one of the charts (`event_log_patient_idx`) or moved to one (the overlay, each joined to its
--    event by primary key). Only those reach the deciding test: never cairn_chart_of over every
--    allergy event on the node. Two arms of a UNION in a MATERIALIZED CTE, not one OR: a sublink
--    inside an OR is never pulled up, and the planner then scans every allergy event; the CTE is
--    a fence, so no plan can move the test ahead of the gathering.
--
--    SECURITY DEFINER: the window (cairn_window) reads this, and it has no grant on the overlay
--    `event_reattribution`. It returns a number, never a row.
CREATE OR REPLACE FUNCTION cairn_allergy_unreadable_count(p_charts uuid[])
RETURNS bigint LANGUAGE sql STABLE
SECURITY DEFINER SET search_path = public, pg_temp
AS $$
    WITH e AS MATERIALIZED (
        SELECT x.event_id, x.patient_id, x.event_type FROM (
            SELECT s.event_id, s.patient_id, s.event_type
              FROM event_log s WHERE s.patient_id = ANY (p_charts)
            UNION
            -- shortcut: no index on event_reattribution.to_patient (one row per moved event,
            -- scanned whole); add one when moves are common.
            SELECT m.event_id, m.patient_id, m.event_type
              FROM event_reattribution r JOIN event_log m ON m.event_id = r.event_id
             WHERE r.to_patient = ANY (p_charts)
        ) x
        WHERE x.event_type IN ('clinical.allergy.asserted', 'clinical.allergy-none.asserted',
                               'clinical.allergy-challenge.asserted', 'clinical.allergy-retraction.asserted')
    )
    SELECT count(*) FROM e
     WHERE cairn_chart_of(e.event_id, e.patient_id) = ANY (p_charts)
       AND ((e.event_type = 'clinical.allergy.asserted'
             AND NOT EXISTS (SELECT 1 FROM clinical_allergy a WHERE a.event_id = e.event_id))
         OR (e.event_type = 'clinical.allergy-none.asserted'
             AND NOT EXISTS (SELECT 1 FROM clinical_allergy_none a WHERE a.event_id = e.event_id))
         OR (e.event_type = 'clinical.allergy-challenge.asserted'
             AND NOT EXISTS (SELECT 1 FROM clinical_allergy_challenge a WHERE a.event_id = e.event_id))
         OR (e.event_type = 'clinical.allergy-retraction.asserted'
             AND NOT EXISTS (SELECT 1 FROM clinical_allergy_retraction a WHERE a.event_id = e.event_id)))
       -- #1045: not when a readable withdrawal explains it. An entry struck as entered in error
       -- and then shredded has no row, but its withdrawal still reads and says it was struck;
       -- counting it would lead the strip with "cannot be read" for good, a warning nothing on
       -- it explains. Only a withdrawal that would COUNT against a target this node cannot read
       -- (cairn_node::allergy::thread::overlay_counts) explains one away: its key is not suspect
       -- (repudiated or doubtful: KeyState::is_suspect). This test adds one more condition of
       -- its own, stricter than the fold (which cannot see an unreadable target's chart): the
       -- withdrawal reads under the same chart now as the event it names. A withdrawal never
       -- explains away another WITHDRAWAL: the fold honours none (the authoring door refuses
       -- one, db/075; only a peer's can arrive), so an unreadable withdrawal stays counted, the
       -- one clue that a de-label or "none known" shown as standing may not be. Anything else
       -- leaves the event counted: over-warning is the safe error. Only events that already
       -- lack a row reach this test (shortcut: no index on a withdrawal's target, so each scans
       -- the withdrawals; #1278 tracks it).
       AND (e.event_type = 'clinical.allergy-retraction.asserted' OR NOT EXISTS (
           SELECT 1 FROM clinical_allergy_retraction w JOIN event_log we ON we.event_id = w.event_id
            WHERE w.target = e.event_id
              AND COALESCE(cairn_key_confirmation(we.signer_key_id), '')
                  NOT IN ('repudiated', 'doubtful')
              AND cairn_chart_of(we.event_id, we.patient_id)
                  = cairn_chart_of(e.event_id, e.patient_id)))
$$;
REVOKE EXECUTE ON FUNCTION cairn_allergy_unreadable_count(uuid[]) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION cairn_allergy_unreadable_count(uuid[]) TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_allergy_unreadable_count(uuid[]) FROM cairn_agent; -- #1129

COMMIT;
