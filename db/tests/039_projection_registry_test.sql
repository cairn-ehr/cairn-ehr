\set ON_ERROR_STOP on
\ir _scratch_database_guard.sql
-- #208/ADR-0057 — the cairn_projection_apply structural guards, SQL mirror of
-- crates/cairn-node/tests/projection_registry.rs's same_type_siblings_write_disjoint_tables
-- and dispatcher_is_the_only_event_log_insert_trigger. Run after the schema is loaded. Uses a
-- transaction that ROLLBACKs so it leaves no residue.
--
-- Registry MEMBERSHIP is no longer pinned here (#276). It was a hand-bumped row count every
-- projection slice had to move in two files; projection_registry.rs's
-- registry_is_exactly_what_the_migrations_declare now derives the expected set from the
-- migrations' own INSERTs, which plain SQL cannot read.
BEGIN;

-- 1. Same-type siblings write disjoint tables (ADR-0057): db/039's set-based replay runs one
--    apply fn over ALL events before the next, licensed only because no two fns registered
--    for the SAME event_type share a projection table. A table shared ACROSS types is fine.
--    (That siblings never read each other's output stays a review item.)
DO $$
DECLARE v_overlap text;
BEGIN
    SELECT string_agg(format('%s: %s and %s both write %s', a.event_type, a.apply_fn, b.apply_fn, t.tbl), '; ')
      INTO v_overlap
    FROM cairn_projection_apply a
    JOIN cairn_projection_apply b
      ON b.event_type = a.event_type AND b.apply_fn > a.apply_fn
    CROSS JOIN LATERAL unnest(a.projection_tables) AS t(tbl)
    WHERE t.tbl = ANY (b.projection_tables);
    IF v_overlap IS NOT NULL THEN
        RAISE EXCEPTION 'cairn_projection_apply: same-type apply fns share a projection table: %', v_overlap;
    END IF;
END $$;

-- 2. ADR-0057's rule, enforced structurally: the dispatcher is the ONLY
--    row-level AFTER INSERT trigger on event_log (event_log_no_update is a
--    BEFORE UPDATE OR DELETE guard and must not count).
DO $$
DECLARE n bigint;
BEGIN
    SELECT count(*) INTO n
    FROM pg_trigger t JOIN pg_class cl ON cl.oid = t.tgrelid
    WHERE cl.relname = 'event_log' AND NOT t.tgisinternal
      AND pg_get_triggerdef(t.oid) LIKE '%AFTER INSERT%';
    IF n <> 1 THEN
        RAISE EXCEPTION 'event_log: expected exactly the dispatcher AFTER INSERT trigger, found %', n;
    END IF;
END $$;

-- 3. Registration-time fail-closed still bites (bogus fn refused). Both our own
--    sentinel RAISE and cairn_check_projection_registry_fn's raise are plain
--    RAISE EXCEPTION (default SQLSTATE P0001 / condition raise_exception, db/005),
--    so catch that condition and discriminate by exact message: an exact match on
--    our sentinel means validation wrongly accepted the row (re-raise, fail the
--    test); anything else is the validation trigger's own "does not exist"
--    message — expected, swallowed here.
DO $$
BEGIN
    INSERT INTO cairn_projection_apply (event_type, apply_fn, projection_tables, run_order, heal_safe)
    VALUES ('test.sql.bogus', 'no_such_fn_sql', ARRAY['patient_chart'], 10, true);
    RAISE EXCEPTION 'bogus apply_fn was accepted';
EXCEPTION WHEN raise_exception THEN
    IF SQLERRM = 'bogus apply_fn was accepted' THEN RAISE; END IF;
    -- expected: the validation trigger raised — swallowed, test passes.
END $$;

ROLLBACK;
