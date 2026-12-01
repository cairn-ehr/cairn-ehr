-- db/096_reattribution_medication.sql
-- Cairn — §5.5 reattribution, slice 4b: a medication line moves as one statement
-- (#1219; ADR-0118 decision 1: a statement moves whole).
--
-- What this file adds: the medication LINE, which db/095's `cairn_statement_of` reads as the
-- statement of a medication event. db/095 stays the ONE definition of "the whole statement an
-- event belongs to"; this file only answers "which medication events are one line", and
-- nothing but `cairn_statement_of` (and tests) calls it.
--
-- WHAT A LINE IS. A medication's record is not one event but a THREAD (`medication_id`): the
-- assertion that began it, and every dose change, correction, hold, release, coding, sign-off,
-- given dose, strike and stop that names it. A thread can be REPLACED by a restore (db/080 §1:
-- the old line stopped, a new thread naming a set-aside version in `restores`), and the new
-- thread can be replaced in its turn. Moving the old thread without its replacement would leave
-- the drug's current line on one chart and its history on the other, so a line is every thread
-- of ONE RESTORE LINEAGE (db/080's `cairn_medication_restore_lineage`, rooted: the same tree
-- from any thread in it). A set-aside version hangs off the thread it was set aside beside
-- (`alternative_to`), and a check of a version off that version's thread; both belong to the
-- line.
--
-- WHAT IS NEVER PART OF A LINE. A reconciliation or separation (db/033) names TWO threads, one
-- of which may be on another line, so it is in no line and its statement stays '{}' (the doors
-- refuse to move it). An event this node cannot read (no custody: `cairn_clear_payload` is
-- NULL) cannot be placed on a thread, so it is in no line either; the doors then refuse a move
-- that names it, or that leaves out what they cannot see, as they do for an unreadable allergy.
--
-- NEVER CAST AN UNCHECKED PAYLOAD. A candidate may be a peer's event that no floor here has
-- checked (deferred: a type this build does not know; or admitted under the remote door's
-- structural tier only). A `medication_id` that is not a uuid must make that event no member,
-- never raise inside every statement read on the chart. So every uuid is read behind
-- `pg_input_is_valid`, in plpgsql IF statements (SQL does not fix the order of two ANDed tests,
-- and a CASE over a constant can be folded at planning time).
--
-- Every statement is idempotent: the loader replays this file on every schema change.

BEGIN;

-- 1. The thread a medication event hangs off, or NULL when it hangs off none. A pure function
--    of the event's type and its CLEAR payload, plus (for a check) the version it names on
--    `p_chart`:
--      - no payload (not readable here), a type that is not a medication's, or a
--        reconciliation / separation: NULL;
--      - a set-aside version: the thread it was set aside beside (`alternative_to`);
--      - a check of a version: the `alternative_to` of the `medication_set_aside` row with that
--        `version_id` on `p_chart` (the lowest, when a peer sent two versions sharing an id);
--        NULL when no such version is held there;
--      - any other medication type, present or future: its `medication_id`.
CREATE OR REPLACE FUNCTION cairn_medication_event_thread(p_type text, p_payload jsonb, p_chart uuid)
RETURNS uuid LANGUAGE plpgsql STABLE
SET search_path = public, pg_temp
AS $$
DECLARE
    v_version uuid;
    v_thread  uuid;
BEGIN
    IF p_payload IS NULL OR p_type IS NULL OR p_type NOT LIKE 'clinical.medication%'
       OR p_type IN ('clinical.medication-reconciliation.asserted',
                     'clinical.medication-separation.asserted') THEN
        RETURN NULL;
    END IF;

    IF p_type = 'clinical.medication-set-aside.asserted' THEN
        IF pg_input_is_valid(p_payload ->> 'alternative_to', 'uuid') THEN
            RETURN (p_payload ->> 'alternative_to')::uuid;
        END IF;
        RETURN NULL;
    END IF;

    IF p_type = 'clinical.medication-set-aside-checked.asserted' THEN
        IF NOT pg_input_is_valid(p_payload ->> 'version_id', 'uuid') THEN
            RETURN NULL;
        END IF;
        v_version := (p_payload ->> 'version_id')::uuid;
        SELECT s.alternative_to INTO v_thread
          FROM medication_set_aside s
         WHERE s.version_id = v_version AND s.patient_id = p_chart
         ORDER BY s.alternative_to LIMIT 1;
        RETURN v_thread;
    END IF;

    IF pg_input_is_valid(p_payload ->> 'medication_id', 'uuid') THEN
        RETURN (p_payload ->> 'medication_id')::uuid;
    END IF;
    RETURN NULL;
END;
$$;
REVOKE EXECUTE ON FUNCTION cairn_medication_event_thread(text, jsonb, uuid) FROM PUBLIC;

-- 2. The members of the line `p_event` belongs to on `p_chart`, sorted ascending; '{}' (never
--    NULL) when it belongs to none. These are the members BEFORE `cairn_statement_of`'s own
--    closing steps (the argument must be one of them; keep those reading under the chart now):
--    an event signed under `p_chart` but moved away is still returned here, and that filter
--    drops it.
--
--    FLOW: p_event's thread (section 1) → the line's threads (the whole restore lineage on
--    `p_chart`) → the candidates (the medication events signed under `p_chart`, UNION those
--    moved to it) → the members (the candidates whose thread is one of the line's).
--
--    The candidates are gathered FIRST, in a MATERIALIZED CTE of two UNION arms, and only then
--    is any payload read (db/095's `cairn_allergy_unreadable_count` and its comment: a sublink
--    inside an OR is never pulled up, and the CTE is a fence no plan can see through). So a
--    statement read costs the chart's medication events, never every one on the node.
CREATE OR REPLACE FUNCTION cairn_medication_line_events(p_event uuid, p_chart uuid)
RETURNS uuid[] LANGUAGE sql STABLE
SET search_path = public, pg_temp
AS $$
    WITH threads AS MATERIALIZED (
        SELECT cairn_medication_restore_lineage(s.thread, p_chart) AS thread
          FROM (SELECT cairn_medication_event_thread(el.event_type, cairn_clear_payload(el),
                                                     p_chart) AS thread
                  FROM event_log el WHERE el.event_id = p_event) s
         WHERE s.thread IS NOT NULL
    ), candidates AS MATERIALIZED (
        SELECT s.event_id FROM event_log s
         WHERE s.patient_id = p_chart AND s.event_type LIKE 'clinical.medication%'
        UNION
        -- shortcut: no index on event_reattribution.to_patient (db/095's note); add one when
        -- moves are common.
        SELECT r.event_id FROM event_reattribution r WHERE r.to_patient = p_chart
    )
    SELECT COALESCE(array_agg(el.event_id ORDER BY el.event_id), '{}')
      FROM candidates x JOIN event_log el ON el.event_id = x.event_id
     WHERE el.event_type LIKE 'clinical.medication%'
       AND cairn_medication_event_thread(el.event_type, cairn_clear_payload(el), p_chart)
           IN (SELECT t.thread FROM threads t);
$$;
REVOKE EXECUTE ON FUNCTION cairn_medication_line_events(uuid, uuid) FROM PUBLIC;

COMMIT;
