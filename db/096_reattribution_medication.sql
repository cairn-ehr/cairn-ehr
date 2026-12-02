-- db/096_reattribution_medication.sql
-- Cairn — §5.5 reattribution, slice 4b: a medication line moves as one statement
-- (#1219; ADR-0118 decision 1: a statement moves whole).
--
-- What this file adds:
--   * the medication LINE (sections 1-3), which db/095's `cairn_statement_of` reads as the
--     statement of a medication event. db/095 stays the ONE definition of "the whole statement
--     an event belongs to"; this file only answers "which medication events are one line", and
--     nothing but `cairn_statement_of` (and tests) calls it;
--   * what a standing given dose is (section 4), read by the refusal below and by db/094's tier;
--   * the line's own refusals (section 5): a line reconciled with another stays, a line holding
--     a standing given dose moves only to the patient who received it, and a move may not state
--     who received a dose when none of its events records one that still stands. Run where a
--     move is filed (db/091 section 5) and where it is countersigned (db/094 section 2).
--
-- WHAT A LINE IS. A medication's record is not one event but a THREAD (`medication_id`): the
-- assertion that began it, and every dose change, correction, hold, release, coding, sign-off,
-- given dose, strike and stop that names it. A thread can be REPLACED by a restore (db/080 §1:
-- the old line stopped, a new thread naming a set-aside version in `restores`), and the new
-- thread can be replaced in its turn. Moving the old thread without its replacement would leave
-- the drug's current line on one chart and its history on the other, so a line is every thread
-- CONNECTED by restore edges on the chart (section 2): a version set aside beside thread T and a
-- restore line R naming that version's id join T and R. A set-aside version hangs off the thread
-- it was set aside beside (`alternative_to`), and a check of a version off that version's
-- thread; both belong to the line.
--
-- WHY NOT db/080's LINEAGE. `cairn_medication_restore_lineage` walks UP from its argument, then
-- DOWN from what it found. The two walks agree when every thread has at most one parent: each
-- restore line restores one version, and no `version_id` is shared. A peer can break either
-- condition. It may send two versions sharing one id, each beside its own line (db/080 expects
-- it), so one restore of that id has TWO parents; or two assertions of ONE restore thread that
-- restore two different versions, so that thread has two parents with distinct ids. From the
-- restore the lineage reaches both parents; from one parent it never reaches the other. A
-- statement must be the same set from any member (the doors compare the named set with the
-- statement of its FIRST event only), so this file walks the connected set itself, over
-- undirected edges, to a fixed point: only that two-way walk is the same from every thread.
--
-- WHAT IS NEVER PART OF A LINE. A reconciliation or separation (db/033) names TWO threads, one
-- of which may be on another line, so it is in no line and its statement stays '{}' (the doors
-- refuse to move it). An event this node cannot read (no custody: `cairn_clear_payload` is
-- NULL) cannot be placed on a thread, so it is in no line either: a move that NAMES it is
-- refused, and a local move of the rest of its line LEAVES IT BEHIND on the source chart. No door
-- counts unreadable members a move leaves out; it is the limit slices 2 and 4a state for notes
-- and allergies (ADR-0121 "Not guaranteed").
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
--      - a check of a version: the `alternative_to` of a `medication_set_aside` row with that
--        `version_id`, PREFERRING one on `p_chart` (the lowest, when a peer sent two versions
--        sharing an id). When none is on `p_chart` (a peer moved the version alone to another
--        chart), any held one, lowest `alternative_to` first: the check left behind still hangs
--        off the thread its version was set aside beside, and is in that line's statement on the
--        chart it is on, never '{}'. NULL only when no version with that id is held at all;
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
         WHERE s.version_id = v_version
         ORDER BY s.patient_id = p_chart DESC, s.alternative_to LIMIT 1;
        RETURN v_thread;
    END IF;

    IF pg_input_is_valid(p_payload ->> 'medication_id', 'uuid') THEN
        RETURN (p_payload ->> 'medication_id')::uuid;
    END IF;
    RETURN NULL;
END;
$$;
REVOKE EXECUTE ON FUNCTION cairn_medication_event_thread(text, jsonb, uuid) FROM PUBLIC;

-- 2. The threads of the line `p_thread` is on, on `p_chart`: every thread connected to it by
--    restore edges, and always `p_thread` itself. An edge joins `s.alternative_to` and
--    `r.medication_id` whenever a `medication_set_aside` row s and a `medication_restore` row r
--    share a `version_id` and both are on `p_chart`. The edges are UNDIRECTED, so the set is the
--    same from any thread of the line (file header, "WHY NOT db/080's LINEAGE"); UNION (not
--    UNION ALL) makes the walk stop at a fixed point, even on a cycle a peer's ids could make.
CREATE OR REPLACE FUNCTION cairn_medication_line_threads(p_thread uuid, p_chart uuid)
RETURNS SETOF uuid LANGUAGE sql STABLE
SET search_path = public, pg_temp
AS $$
    WITH RECURSIVE edge(a, b) AS (
        SELECT s.alternative_to, r.medication_id
          FROM medication_set_aside s
          JOIN medication_restore r ON r.version_id = s.version_id AND r.patient_id = p_chart
         WHERE s.patient_id = p_chart
    ), line(thread) AS (
        SELECT p_thread
        UNION
        -- the other end of every edge that touches a thread already in the line
        SELECT CASE WHEN e.a = l.thread THEN e.b ELSE e.a END
          FROM line l JOIN edge e ON l.thread IN (e.a, e.b)
    )
    SELECT thread FROM line;
$$;
REVOKE EXECUTE ON FUNCTION cairn_medication_line_threads(uuid, uuid) FROM PUBLIC;

-- 3. The members of the line `p_event` belongs to on `p_chart`, sorted ascending; '{}' (never
--    NULL) when it belongs to none. These are the members BEFORE `cairn_statement_of`'s own
--    closing steps (the argument must be one of them; keep those reading under the chart now):
--    an event signed under `p_chart` but moved away is still returned here, and that filter
--    drops it.
--
--    FLOW: p_event's thread (section 1) → the line's threads (section 2, on `p_chart`) → the
--    candidates (the medication events signed under `p_chart`, UNION those moved to it) → the
--    members (the candidates whose thread is one of the line's).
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
        SELECT cairn_medication_line_threads(s.thread, p_chart) AS thread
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

-- 4. Is `p_event` a STANDING given dose: a `medication_given` row (db/082) that no
--    `medication_given_retraction` OF THE SAME THREAD (`medication_id`) ON THE SAME CHART names
--    as its `target`? A dose struck as entered in error was never given, so nothing about it
--    binds a patient. The ONE definition: the refusal below and db/094's tier
--    (cairn_reattribution_needs) both read it. Read from the projections, so a given dose this
--    node cannot read is not standing here (it is in no line: a move that names it is refused,
--    and a move of the rest of its line leaves it behind and asks nothing about it, ADR-0122
--    "Not guaranteed"), and a strike it cannot read leaves the dose standing (fails closed: the
--    move must still say who received it).
--    WHY the chart and the thread as well as `target`. The CHART: the chart's read
--    (medication/stat_read.rs) shows a give struck only by a strike read under the same chart,
--    so a strike on ANOTHER chart (a peer's that arrived after the line moved stays on the chart
--    it left) leaves the dose shown as given, and it must stand here too: never "no dose" while
--    the chart shows one. (That strike still voids the stop a stat dose completed: db/082 §2
--    keys the void by thread, not chart.) The THREAD: the strike's own door (db/082 §2) admits
--    one only on the give's thread, so a strike under ANOTHER thread, even another thread of the
--    same line, is a peer's that no door here checked; it does not un-stand the dose. (The
--    chart's read pairs by chart and target only, so it shows THAT dose as struck while this
--    door still asks about it: it fails closed, #1286.) `target` stays the join (joined on the
--    thread alone, one strike would clear every dose of it).
CREATE OR REPLACE FUNCTION cairn_medication_given_standing(p_event uuid)
RETURNS boolean LANGUAGE sql STABLE
SET search_path = public, pg_temp
AS $$
    SELECT EXISTS (SELECT 1 FROM medication_given g
                    WHERE g.event_id = p_event
                      AND NOT EXISTS (SELECT 1 FROM medication_given_retraction r
                                       WHERE r.target = g.event_id
                                         AND r.patient_id = g.patient_id
                                         AND r.medication_id = g.medication_id))
$$;
REVOKE EXECUTE ON FUNCTION cairn_medication_given_standing(uuid) FROM PUBLIC;
-- It is asked of every event every move names, of any stream (the tier and the refusal), so
-- `medication_given` is read by event id; db/082 indexes it by patient and thread only.
CREATE INDEX IF NOT EXISTS medication_given_event_idx ON medication_given (event_id);

-- 5. What this node's doors refuse about moving the events `p_ids` (one whole statement: the
--    callers check that first), stated by the move's payload `p_payload`, as the refusal (no
--    label), or NULL. ONE function, run where a move is filed (db/091 section 5, after check
--    (d)) AND where it is countersigned (db/094 section 2, after check (4)): a line can be
--    reconciled, or given a dose, while its move waits. Both are LOCAL-door rules: a peer's move
--    is admitted as stated (ADR-0118 decision 9). Tested in this order:
--      1. a thread of the moved line shares a reconciliation group (db/033) with a thread NOT
--         in the move: moved alone, one "same drug" group would span two patients. The threads
--         of the named events are every thread of the line (the set is the whole statement); a
--         group whose members are all threads of this line moves whole, so it is no refusal;
--      2. `dose_received_by` is present, not JSON null, and not one of the three words: a
--         number, an object or a fourth word alike (db/091's structural floor does not look at
--         the key, so a peer's move carrying any value is admitted as stated, ADR-0056);
--      3. `dose_received_by` states a word, but the move names NO standing given dose: a
--         statement about nothing, which a tray would show a countersigner as if a dose existed.
--         So a note's, allergy's or demographic's move, or a line with no given dose (or only
--         struck ones, which the move may still name: hence "that still stands"), may not carry
--         the key;
--      4-6. the move names a standing given dose (section 4) and does not say the patient on the
--         DESTINATION chart received it: it says nothing, `source`, or `unknown`. A given dose
--         is a fact about the patient who received it; it must stay visible on that chart.
--    Otherwise NULL. Each `%` is the first match in uuid order. A non-medication event has no
--    thread and no given row, so a note's, allergy's or demographic's move without the key
--    passes untouched; only medication events have their (clear) payload read. Door-internal:
--    no grant.
CREATE OR REPLACE FUNCTION cairn_reattribution_medication_refusal(p_ids uuid[], p_payload jsonb)
RETURNS text LANGUAGE plpgsql STABLE
SET search_path = public, pg_temp
AS $$
DECLARE
    v_kind   text := jsonb_typeof(p_payload -> 'dose_received_by');  -- NULL when absent
    v_word   text := CASE WHEN jsonb_typeof(p_payload -> 'dose_received_by') = 'string'
                          THEN p_payload ->> 'dose_received_by' END;
    v_thread uuid;
    v_group  uuid;
    v_given  uuid;
BEGIN
    -- 1. Reconciled with another line. Each event's thread is read on the chart it reads under
    --    now (cairn_chart_of), as cairn_statement_of placed it.
    WITH threads AS MATERIALIZED (
        SELECT DISTINCT cairn_medication_event_thread(
                   el.event_type, cairn_clear_payload(el),
                   cairn_chart_of(el.event_id, el.patient_id)) AS thread
          FROM event_log el
         WHERE el.event_id = ANY (p_ids) AND el.event_type LIKE 'clinical.medication%'
    )
    SELECT gm.medication_id, gm.group_id INTO v_thread, v_group
      FROM threads t JOIN medication_group_member gm ON gm.medication_id = t.thread
     WHERE EXISTS (SELECT 1 FROM medication_group_member o
                    WHERE o.group_id = gm.group_id
                      AND NOT EXISTS (SELECT 1 FROM threads t2 WHERE t2.thread = o.medication_id))
     ORDER BY gm.medication_id LIMIT 1;
    IF FOUND THEN
        RETURN format('medication line %s is reconciled with another line (group %s); they must be separated before it can move',
                      v_thread, v_group);
    END IF;

    -- 2. A word outside the three.
    IF COALESCE(v_kind, 'null') <> 'null'
       AND (v_word IS NULL OR v_word NOT IN ('destination', 'source', 'unknown')) THEN
        RETURN 'dose_received_by must be destination, source or unknown';
    END IF;

    SELECT x INTO v_given FROM unnest(p_ids) x
     WHERE cairn_medication_given_standing(x) ORDER BY x LIMIT 1;
    -- 3. A word (one of the three, after 2) about a dose no named event records as given.
    IF NOT FOUND THEN
        IF v_word IS NOT NULL THEN
            RETURN 'the move states who received a dose (dose_received_by), but none of its events records a dose as given that still stands (a dose struck as entered in error is not one)';
        END IF;
        RETURN NULL;
    END IF;

    -- 4-6. A standing given dose the move does not send to the patient who received it.
    IF v_word = 'destination' THEN
        RETURN NULL;
    END IF;
    IF v_word = 'source' THEN
        RETURN format('event %s records a dose as given, and the move states that the patient on the source chart received it; the line stays on that chart, where the dose was given (stop it there if it is still current, and chart it afresh on the other chart)',
                      v_given);
    END IF;
    IF v_word = 'unknown' THEN
        RETURN format('event %s records a dose as given, and the move states that it is not known who received it; the line stays on the source chart, where the dose must stay visible (stop it there if it is still current, and chart it afresh on the other chart)',
                      v_given);
    END IF;
    RETURN format('event %s records a dose as given; the move must state who received it (dose_received_by)',
                  v_given);
END;
$$;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_medication_refusal(uuid[], jsonb) FROM PUBLIC;

COMMIT;
