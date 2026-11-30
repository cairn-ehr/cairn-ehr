\set ON_ERROR_STOP on
\ir _scratch_database_guard.sql
-- #208/ADR-0057 — the cairn_projection_apply structural guards, SQL mirror of
-- crates/cairn-node/tests/projection_registry.rs's dispatcher_is_the_only_event_log_insert_trigger
-- and registry_row_count_is_pinned. Run after the schema is loaded. Uses a
-- transaction that ROLLBACKs so it leaves no residue.
BEGIN;

-- 1. Registry membership pinned. The throwaway DB this script builds loads
--    every migration in numeric order (scripts/run-db-sql-tests.sh), including
--    the spike-only db/008 the product loaders deliberately skip (issue #67) —
--    so the expected count here is the product count 46 + db/008's 2 = 48.
--    (27 = 25 + db/048's two #232 sensitivity rows: `sensitivity.grade.asserted`
--    → `sensitivity_assertion_apply` and `sensitivity.grade-withdrawal.asserted`
--    → `sensitivity_withdrawal_apply`; 29 = 27 + db/059's two ADR-0081 rows,
--    `medication_withhold_apply` and `medication_withhold_release_apply`; 30 = 29 + db/060's
--    #857 row, `medication_cessation_reason_apply`; 31 = 30 + db/064's ADR-0041 row,
--    `clinical_note_apply`; 32 = 31 + db/068's ADR-0089 row, `clinical_note_discard_apply`; 33 = 32 + db/071's
--    ADR-0092 row, `clinical_note_attestation_apply`; 35 = 33 + db/074's two allergy rows,
--    `clinical_allergy_apply` and `clinical_allergy_none_apply`; 37 = 35 + db/075's two
--    allergy-overlay rows, `clinical_allergy_challenge_apply` and `clinical_allergy_retraction_apply`; 38 = 37 + db/077's
--    charting row, `medication_charting_apply`; 39 = 38 + db/079's set-aside row,
--    `medication_set_aside_apply`; 40 = 39 + db/080's restore row, `medication_restore_apply`; 41 = 40 + db/080 §2's check row,
--    `medication_set_aside_checked_apply`; 42 = 41 + db/082's given row, `medication_given_apply`;
--    43 = 42 + db/082 §2's strike row, `medication_given_retraction_apply`; 44 = 43 + db/091's
--    reattribution row, `event_reattribution_apply`; 45 = 44 + db/093's countersign row,
--    `reattribution_countersign_apply`; 46 = 45 + db/093's withdraw row,
--    `reattribution_withdraw_apply`.)
--
--    #345 left the PRODUCT count unchanged at 25 and dropped db/008's from 3 to 2:
--    retiring `patient.created` removed one product row (its patient_chart_apply
--    registration in db/005) and one spike row (its surrogate_project_apply
--    registration in db/008), while db/047 added exactly one product row back —
--    `identity.registration.asserted` → patient_chart_apply, the chart-birth
--    projection registration took over.
--    Kept in lockstep with the Rust mirror
--    (projection_registry.rs::registry_row_count_is_pinned, which asserts 46 on
--    the product-loader DB that never loads db/008).
DO $$
DECLARE n bigint;
BEGIN
    SELECT count(*) INTO n FROM cairn_projection_apply;
    IF n <> 48 THEN
        RAISE EXCEPTION 'cairn_projection_apply: expected 48 rows on the sqltest DB, found %', n;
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
