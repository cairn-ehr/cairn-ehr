\set ON_ERROR_STOP on
\ir _scratch_database_guard.sql
-- #173 — twin-check registry mechanism, SQL mirror of crates/cairn-node/tests/twin_registry.rs.
-- Run after the schema is loaded. Uses a transaction that ROLLBACKs so it leaves no residue.
BEGIN;

-- 1. Fail-closed: a bogus check_fn is refused at registration.
DO $$
BEGIN
    INSERT INTO cairn_event_twin_check (event_type, check_fn, twin_required_msg)
        VALUES ('test.bogus', 'cairn_check_nope', 'x');
    RAISE EXCEPTION 'FAIL: bogus check_fn was accepted';
EXCEPTION WHEN others THEN
    IF position('does not exist' in SQLERRM) = 0 THEN
        RAISE EXCEPTION 'FAIL: wrong error: %', SQLERRM;
    END IF;
END $$;

-- 2. The registry carries the full 26-row mapping (15 at #173 + the db/034 slice-4
--    medication-attestation registration + the two #191 suppression-overlay rows,
--    salience.downgrade / visibility.suppress, whose twin_required_msg is NULL) +
--    the db/037 ADR-0052 erasure.shred.asserted registration + the two db/042 ADR-0059
--    coding-overlay verbs + the db/045 (#344) identity.registration.asserted floor +
--    the two db/048 (#232) §5.9 sensitivity-stream verbs
--    (24 = 18 + 1 (ADR-0052 erasure.shred) + 2 (ADR-0059 coding overlays)
--        + 1 (#344 registration) + 2 (#232 sensitivity grade/withdrawal))
--    + the two db/059 (ADR-0081, #803) medication withhold/release verbs = 26
--    + db/064's clinical.note.asserted (ADR-0041, sign-in slice 3a) = 27
--    + db/068's clinical.note-discard.asserted (ADR-0089, sign-in slice 3b-2b) = 28
--    + db/071's clinical.note-attestation.asserted (ADR-0092, sign-in slice 3c-2) = 29
--    + db/074's clinical.allergy.asserted and clinical.allergy-none.asserted (allergy slice 1) = 31
--    + db/075's clinical.allergy-challenge.asserted and clinical.allergy-retraction.asserted
--      (allergy slice 2) = 33
--    + db/079's clinical.medication-set-aside.asserted (batch charting slice 2a) = 34
--    + db/080 §2's clinical.medication-set-aside-checked.asserted (batch charting slice 2b) = 35
--    + db/082's clinical.medication-given.asserted (charting slice 2) = 36
--    + db/082 §2's clinical.medication-given-retraction.asserted = 37
--    + db/091's identity.reattribute.asserted (ADR-0118, reattribution slice 2) = 38
--    + db/093's identity.reattribute-countersign.asserted and identity.reattribute-withdraw.asserted
--      (ADR-0119, reattribution slice 3) = 40.
--    Kept in lockstep with the Rust mirror
--    (twin_registry.rs::registry_is_seeded_with_the_expected_mapping, which asserts 40).
DO $$
DECLARE n int;
BEGIN
    SELECT count(*) INTO n FROM cairn_event_twin_check;
    IF n <> 40 THEN RAISE EXCEPTION 'FAIL: expected 40 twin-check rows, got %', n; END IF;
END $$;

-- 3. Dispatch runs the registered check: a self-link raises via the dispatcher.
DO $$
BEGIN
    PERFORM cairn_event_twin('identity.link.asserted', jsonb_build_object(
        'schema_version','identity.link/1',
        'patient_id','00000000-0000-0000-0000-000000000001',
        'plaintext_twin','linked',
        'payload', jsonb_build_object(
            'subject_a','00000000-0000-0000-0000-0000000000aa',
            'subject_b','00000000-0000-0000-0000-0000000000aa',
            'provenance','test')));
    RAISE EXCEPTION 'FAIL: self-link was not refused';
EXCEPTION WHEN others THEN
    IF position('FAIL:' in SQLERRM) = 1 THEN RAISE; END IF;  -- re-raise our own failure
    -- The raise must come from the dispatched link check, not a spurious error (e.g. a
    -- broken/missing dispatcher would raise "function does not exist" — which is NOT proof
    -- that the check ran). Assert the caught message names the link check, so this block
    -- cannot false-green on any-old-error the way a bare `WHEN others` swallow would.
    IF position('link assertion' in SQLERRM) = 0 THEN
        RAISE EXCEPTION 'FAIL: dispatch did not reach the link check; got: %', SQLERRM;
    END IF;
END $$;

ROLLBACK;
