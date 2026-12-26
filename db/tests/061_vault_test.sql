\set ON_ERROR_STOP on
\ir _scratch_database_guard.sql
-- db/061 — the in-DB mirror for the clinicians' key vault's PURE checks.
--
-- WHY THIS MIRROR EXISTS: the Rust suite (crates/cairn-node/tests/vault_floor.rs) drives the doors
-- end to end with real sealed blobs and attestation tokens. What it does not pin one by one are the
-- small pure pieces those doors stand on — the staff-ID normalisation, the enrolment address, the
-- back-off schedule — and the table CHECKs and grants a raw-SQL client meets directly. A change to
-- any of them changes every door at once, so each is asserted here at the SQL layer. §11 sweeps
-- the catalog for a route to the wrapped keys that a later file might add.
--
-- Wrapped in a transaction that ROLLS BACK: nothing here commits.

BEGIN;

-- 1. Staff IDs normalise: " JSmith " is "jsmith".
DO $$
BEGIN
    ASSERT cairn_vault_staff_id(' JSmith ') = 'jsmith', 'staff IDs must normalise to lower(btrim(x))';
    ASSERT cairn_vault_staff_id(NULL) IS NULL, 'a NULL staff ID stays NULL (never a fabricated one)';
    -- #907: non-ASCII letters. The function pins COLLATE pg_unicode_fast (db/061, trap 17), so the
    -- answer is the same on every node whatever the cluster's or the caller's collation.
    -- The letters are built with chr(code point) so the assertions stay legible in any editor:
    -- 201 = capital E acute, 233 = small e acute, 304 = capital I with dot above, 775 = combining
    -- dot above (U+0307).
    ASSERT cairn_vault_staff_id(' ' || chr(201) || 'MILE ') = chr(233) || 'mile',
        'a non-ASCII capital lower-cases';
    -- A caller's COLLATE "C" lower-cases ASCII only (it would leave the capital E acute); the
    -- function's own collation must win, or one staff ID would normalise two ways.
    ASSERT cairn_vault_staff_id((chr(201) || 'MILE') COLLATE "C") = chr(233) || 'mile',
        'the function''s pg_unicode_fast must override the caller''s collation';
    -- FULL case mapping (SpecialCasing): capital I with dot above lower-cases to TWO code points,
    -- i + combining dot above. A simple per-letter mapping would give a bare "i".
    ASSERT cairn_vault_staff_id(chr(304)) = 'i' || chr(775), 'full Unicode case mapping is pinned';
END $$;

-- 2. The enrolment address is deterministic, normalises the staff ID, and binds every field.
DO $$
DECLARE
    k   text := repeat('ab', 32);
    a   bytea := cairn_vault_enrol_address('jsmith', repeat('ab', 32), 'clinician');
BEGIN
    ASSERT a = cairn_vault_enrol_address('jsmith', k, 'clinician'), 'the address must be deterministic';
    ASSERT a = cairn_vault_enrol_address(' JSmith ', k, 'clinician'), 'the address normalises the staff ID';
    ASSERT length(a) = 34 AND substring(a FROM 1 FOR 2) = '\x1220'::bytea,
        'the address is a sha2-256 multihash';
    ASSERT a <> cairn_vault_enrol_address('jdoe', k, 'clinician'), 'the staff ID is bound';
    ASSERT a <> cairn_vault_enrol_address('jsmith', repeat('cd', 32), 'clinician'), 'the key is bound';
    ASSERT a <> cairn_vault_enrol_address('jsmith', k, 'superuser'), 'the role is bound';
    ASSERT a = '\x1220'::bytea || sha256(convert_to(
        'cairn-vault-enrol' || E'\n' || 'jsmith' || E'\n' || k || E'\n' || 'clinician', 'UTF8')),
        'the address preimage is the documented one (the Rust twin is built from it)';
END $$;

-- 3. The back-off: failures 1–3 free, then 1, 2, 4 … seconds, capped at 300, never overflowing.
DO $$
BEGIN
    ASSERT cairn_vault_backoff_seconds(1) IS NULL AND cairn_vault_backoff_seconds(3) IS NULL,
        'failures 1-3 are free';
    ASSERT cairn_vault_backoff_seconds(4) = 1, '4th failure: 1 s';
    ASSERT cairn_vault_backoff_seconds(5) = 2, '5th failure: 2 s';
    ASSERT cairn_vault_backoff_seconds(12) = 256, '12th failure: 256 s';
    ASSERT cairn_vault_backoff_seconds(13) = 300, '13th failure: capped at 300 s';
    ASSERT cairn_vault_backoff_seconds(2147483647) = 300, 'a huge count is capped, never an overflow';
END $$;

-- 4. The table CHECKs a raw-SQL writer meets. Each must be the NAMED constraint, so a refusal
--    says which rule failed.
DO $$
DECLARE c text;
BEGIN
    BEGIN
        INSERT INTO vault_member (staff_id, display_name, role, actor_id, signing_key_id, sealed,
                                  contact_email, enrolled_by)
        VALUES ('JSmith', 'J', 'clinician', '\x00', repeat('ab', 32), '\x00', 'j@x', 'console');
        RAISE EXCEPTION 'an un-normalised staff ID was accepted';
    EXCEPTION WHEN check_violation THEN
        GET STACKED DIAGNOSTICS c = CONSTRAINT_NAME;
        ASSERT c = 'vault_member_staff_id_is_normalised', c;
    END;
    BEGIN
        INSERT INTO vault_member (staff_id, display_name, role, actor_id, signing_key_id, sealed,
                                  contact_email, enrolled_by)
        VALUES ('', 'J', 'clinician', '\x00', repeat('ab', 32), '\x00', 'j@x', 'console');
        RAISE EXCEPTION 'an empty staff ID was accepted';
    EXCEPTION WHEN check_violation THEN
        GET STACKED DIAGNOSTICS c = CONSTRAINT_NAME;
        ASSERT c = 'vault_member_staff_id_is_normalised', c;
    END;
    BEGIN
        INSERT INTO vault_member (staff_id, display_name, role, actor_id, signing_key_id, sealed,
                                  enrolled_by)
        VALUES ('jsmith', 'J', 'clinician', '\x00', repeat('ab', 32), '\x00', 'console');
        RAISE EXCEPTION 'a member nobody can reach was accepted';
    EXCEPTION WHEN check_violation THEN
        GET STACKED DIAGNOSTICS c = CONSTRAINT_NAME;
        ASSERT c = 'vault_member_needs_a_contact', c;
    END;
    BEGIN
        INSERT INTO vault_member (staff_id, display_name, role, actor_id, signing_key_id, sealed,
                                  contact_email, enrolled_by)
        VALUES ('jsmith', 'J', 'clinician', '\x00', 'ABCD', '\x00', 'j@x', 'console');
        RAISE EXCEPTION 'a non-hex signing key id was accepted';
    EXCEPTION WHEN check_violation THEN
        GET STACKED DIAGNOSTICS c = CONSTRAINT_NAME;
        ASSERT c = 'vault_member_signing_key_id_is_hex', c;
    END;
    -- M2b: the enrolment address joins its fields with newlines, so a newline inside a staff ID
    -- or role could make two different requests share one preimage. Control characters are refused.
    BEGIN
        INSERT INTO vault_member (staff_id, display_name, role, actor_id, signing_key_id, sealed,
                                  contact_email, enrolled_by)
        VALUES (E'j\nsmith', 'J', 'clinician', '\x00', repeat('ab', 32), '\x00', 'j@x', 'console');
        RAISE EXCEPTION 'a staff ID with a newline was accepted';
    EXCEPTION WHEN check_violation THEN
        GET STACKED DIAGNOSTICS c = CONSTRAINT_NAME;
        ASSERT c = 'vault_member_has_no_control_characters', c;
    END;
    BEGIN
        INSERT INTO vault_member (staff_id, display_name, role, actor_id, signing_key_id, sealed,
                                  contact_email, enrolled_by)
        VALUES ('jsmith', 'J', E'clinician\nsuperuser', '\x00', repeat('ab', 32), '\x00', 'j@x', 'console');
        RAISE EXCEPTION 'a role with a newline was accepted';
    EXCEPTION WHEN check_violation THEN
        GET STACKED DIAGNOSTICS c = CONSTRAINT_NAME;
        ASSERT c = 'vault_member_has_no_control_characters', c;
    END;
    BEGIN
        INSERT INTO vault_terminal (singleton, unlock_phc) VALUES (false, 'x');
        RAISE EXCEPTION 'a second terminal row was accepted';
    EXCEPTION WHEN check_violation THEN
        NULL;
    END;
END $$;

-- 5. The grants: the runtime role reads nothing and reaches only its doors.
DO $$
BEGIN
    ASSERT NOT has_table_privilege('cairn_agent', 'vault_member', 'SELECT'),
        'cairn_agent must never read vault_member (the wrapped keys)';
    ASSERT NOT has_table_privilege('cairn_agent', 'vault_attempt', 'UPDATE'),
        'cairn_agent must never reset its own back-off';
    ASSERT NOT has_function_privilege('cairn_agent', 'cairn_vault_unseal(bytea, text)', 'EXECUTE'),
        'cairn_vault_release must be the only door to the unthrottled primitive';
    ASSERT NOT has_function_privilege('cairn_agent',
        'cairn_vault_bootstrap(text, text, jsonb, text, bytea, text, text, text)', 'EXECUTE'),
        'bootstrap is the console''s alone';
    ASSERT NOT has_function_privilege('cairn_agent', 'cairn_vault_set_terminal_phc(text)', 'EXECUTE'),
        'setting the terminal passphrase is the console''s alone';
    ASSERT has_function_privilege('cairn_window', 'cairn_vault_release(text, text, text)', 'EXECUTE'),
        'the window must reach the release door';
    ASSERT NOT has_function_privilege('cairn_agent', 'cairn_vault_release(text, text, text)', 'EXECUTE'),
        'the advisory role must never release a human''s key (#1129, ADR-0108)';
END $$;

-- 5b. #907: the same rule for EVERY vault table, every runtime role the schema creates, and every
--     table privilege. db/061 says no table has a grant to anyone but the owner; the doors are the
--     only way in. has_any_column_privilege catches a COLUMN grant (`GRANT SELECT (sealed) …`),
--     which has_table_privilege does not see.
DO $$
DECLARE
    t text;
    r text;
    p text;
BEGIN
    FOREACH t IN ARRAY ARRAY['vault_member', 'vault_attempt', 'vault_terminal', 'vault_policy'] LOOP
        FOREACH r IN ARRAY ARRAY['cairn_agent', 'cairn_window', 'cairn_node', 'cairn_matcher',
                                 'cairn_terminal_service'] LOOP
            -- MAINTAIN (PG17+) allows LOCK TABLE: on vault_attempt, a stall of every release.
            FOREACH p IN ARRAY ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE', 'TRUNCATE',
                                     'REFERENCES', 'TRIGGER', 'MAINTAIN'] LOOP
                ASSERT NOT has_table_privilege(r, t, p), format('%s must not hold %s on %s', r, p, t);
            END LOOP;
            ASSERT NOT has_any_column_privilege(r, t, 'SELECT, INSERT, UPDATE, REFERENCES'),
                format('%s must not hold a column grant on %s', r, t);
        END LOOP;
    END LOOP;
END $$;

-- 6. Every member, even one inserted by hand, gets its attempt row and two sequences at birth,
--    and the runtime role can touch neither sequence (it could otherwise reset its own back-off).
DO $$
DECLARE
    v_series uuid;
    f bigint;
    l bigint;
BEGIN
    INSERT INTO vault_member (staff_id, display_name, role, actor_id, signing_key_id, sealed,
                              contact_email, enrolled_by)
    VALUES ('mirror-member', 'M', 'clinician', '\x00', repeat('ef', 32), '\x00', 'm@x', 'console')
    RETURNING attempt_series_id INTO v_series;
    ASSERT EXISTS (SELECT 1 FROM vault_attempt WHERE staff_id = 'mirror-member'),
        'a new member must get its attempt row';
    ASSERT to_regclass('public.' || cairn_vault_sequence_name(v_series, 'attempts')) IS NOT NULL
       AND to_regclass('public.' || cairn_vault_sequence_name(v_series, 'clock')) IS NOT NULL,
        'a new member must get both attempt sequences';
    ASSERT NOT has_sequence_privilege('cairn_agent',
        'public.' || cairn_vault_sequence_name(v_series, 'clock'), 'UPDATE'),
        'cairn_agent must never setval a member''s attempt clock';
    ASSERT NOT has_sequence_privilege('cairn_agent',
        'public.' || cairn_vault_sequence_name(v_series, 'attempts'), 'UPDATE,USAGE'),
        'cairn_agent must never touch a member''s attempt counter';
    SELECT failures, last_attempt_ms INTO f, l FROM cairn_vault_attempt_state('Mirror-Member ');
    ASSERT f = 0 AND l IS NULL, format('a fresh member has no failures and no last attempt (%s, %s)', f, l);
END $$;

-- 7. M7: the terminal passphrase is stored only as an Argon2id PHC string, never as plaintext.
DO $$
BEGIN
    BEGIN
        PERFORM cairn_vault_set_terminal_phc('hunter2');
        RAISE EXCEPTION 'a non-PHC terminal passphrase was accepted';
    EXCEPTION WHEN raise_exception THEN
        ASSERT SQLERRM LIKE 'cairn_vault_set_terminal_phc:%', SQLERRM;
        ASSERT SQLERRM NOT LIKE '%hunter2%', 'the refusal must not echo the value';
    END;
    PERFORM cairn_vault_set_terminal_phc('$argon2id$v=19$m=19456,t=2,p=1$AAAA$BBBB');
    ASSERT cairn_vault_terminal_phc() LIKE '$argon2id$%', 'a PHC string is accepted';
END $$;

-- 8. An unknown staff ID is an answer, not an error.
DO $$
DECLARE o text;
BEGIN
    SELECT outcome INTO o FROM cairn_vault_release('nobody-here', 'x', 'clinical');
    ASSERT o = 'unknown', o;
END $$;

-- 9. R11: the "already enrolled?" predicate normalises like every other door.
DO $$
BEGIN
    ASSERT cairn_vault_staff_id_taken(' MIRROR-member '), 'the predicate normalises case and spaces';
    ASSERT NOT cairn_vault_staff_id_taken('nobody-here'), 'an unknown ID is not taken';
END $$;

-- 10. Final review item 2: the doors accept only the pinned set the floor builds — `{role,
--     handle}` with the NORMALISED staff ID as the handle — so a case variant of a staff ID can
--     never mint a second actor for one person. Bootstrap refuses before it touches the registry,
--     so the key and blob here need not be real. (The Rust suite pins the accepted set and the
--     enrol door: vault_floor.rs, both_doors_refuse_a_pinned_set_they_did_not_build.)
DO $$
DECLARE wrong jsonb;
BEGIN
    FOREACH wrong IN ARRAY ARRAY[
        '{"role":"superuser","handle":"someone-else"}'::jsonb,               -- another handle
        '{"role":"superuser","handle":"boss","registration_id":"M"}'::jsonb, -- an extra determinant
        '{"role":"superuser","handle":" Boss "}'::jsonb,                     -- typed, not normalised
        '{"role":"clinician","handle":"boss"}'::jsonb                        -- not a superuser
    ] LOOP
        BEGIN
            PERFORM cairn_vault_bootstrap(' Boss ', 'B', wrong, repeat('cd', 32), '\x00', NULL,
                                          NULL, 'b@x');
            RAISE EXCEPTION 'bootstrap accepted the pinned set %', wrong;
        EXCEPTION WHEN raise_exception THEN
            ASSERT SQLERRM LIKE 'cairn_vault_bootstrap: the pinned set must be exactly%', SQLERRM;
        END;
    END LOOP;
END $$;

-- 11. #907: the sealed column never leaves (db/061 promise 1). §5b shows no runtime role can read
--     vault_member itself; this sweeps the catalog for a ROUTE to its `sealed` column that a
--     future file might add — a "roster" definer returning it, a view over it. Three kinds:
--       * a function any runtime role may execute whose source names vault_member AND the word
--         `sealed` (`m.sealed`, not `p_sealed`), unless it is on the allow-list below with why;
--       * a function any runtime role may execute that returns the vault_member row type
--         (`SETOF vault_member` names no column at all);
--       * ANY view whose rewrite rule depends on the `sealed` column, granted or not. pg_depend
--         records the columns a view reads, so `SELECT *` is caught too. No view is allowed.
--     A source scan is a tripwire, not a proof. Three routes pass it, and review still owns them:
--     a door that calls an owner-only helper returning the blob; a whole-row expression
--     (`SELECT jsonb_agg(m) FROM vault_member m`, `row_to_json(m)`, `m::text`), which names
--     neither the column nor the row type; and a SQL-standard `BEGIN ATOMIC` body, whose
--     `prosrc` is empty (none exists in this schema today). This catches the plain mistake.
--     The sweep is a pg_temp function so the bait below can show it is not vacuous.
CREATE FUNCTION pg_temp.vault_sealed_routes()
RETURNS text LANGUAGE sql STABLE AS $$
    WITH runtime(role) AS (
        VALUES ('cairn_agent'), ('cairn_window'), ('cairn_node'), ('cairn_matcher'),
               ('cairn_terminal_service')
    ), allowed(proname) AS (
        VALUES
            -- Reads `sealed` to unseal it, and returns the seed for one act — never the blob.
            ('cairn_vault_release'),
            -- Returns a hash address over sha256(sealed), never the blob or its digest alone.
            ('cairn_vault_reseal_address')
    ), reachable AS (
        SELECT DISTINCT p.oid, p.proname, p.prosrc, p.prorettype, p.proallargtypes
          FROM pg_proc p CROSS JOIN runtime r
         WHERE p.pronamespace NOT IN ('pg_catalog'::regnamespace,
                                      'information_schema'::regnamespace)
           AND p.pronamespace <> pg_my_temp_schema()
           AND has_function_privilege(r.role, p.oid, 'EXECUTE')
    )
    SELECT string_agg(route, '; ' ORDER BY route) FROM (
        SELECT 'function ' || f.oid::regprocedure::text || ' names vault_member.sealed' AS route
          FROM reachable f
         WHERE strpos(f.prosrc, 'vault_member') > 0 AND f.prosrc ~ '[[:<:]]sealed[[:>:]]'
           AND f.proname NOT IN (SELECT proname FROM allowed)
        UNION ALL
        SELECT 'function ' || f.oid::regprocedure::text || ' returns the vault_member row'
          FROM reachable f
         WHERE 'vault_member'::regtype::oid = ANY (f.prorettype || coalesce(f.proallargtypes, '{}'))
        UNION ALL
        SELECT DISTINCT 'view ' || rw.ev_class::regclass::text || ' reads vault_member.sealed'
          FROM pg_depend d
          JOIN pg_rewrite rw ON rw.oid = d.objid
          JOIN pg_attribute a ON a.attrelid = d.refobjid AND a.attnum = d.refobjsubid
         WHERE d.classid = 'pg_rewrite'::regclass
           AND d.refclassid = 'pg_class'::regclass
           AND d.refobjid = 'vault_member'::regclass
           AND a.attname = 'sealed'
    ) routes;
$$;

DO $$
DECLARE found text := pg_temp.vault_sealed_routes();
BEGIN
    ASSERT found IS NULL, 'a route to the wrapped keys: ' || found;
END $$;

-- The bait: one of each kind, created in this rolled-back transaction. Functions default to
-- PUBLIC EXECUTE, so the two functions are reachable by every runtime role with no GRANT — the
-- exact slip the sweep exists for.
CREATE FUNCTION public.cairn_vault_bait_907_blob() RETURNS SETOF bytea
    LANGUAGE sql STABLE SECURITY DEFINER AS $bait$ SELECT m.sealed FROM vault_member m $bait$;
CREATE FUNCTION public.cairn_vault_bait_907_rows() RETURNS SETOF vault_member
    LANGUAGE sql STABLE SECURITY DEFINER AS $bait$ SELECT * FROM vault_member $bait$;
CREATE VIEW public.cairn_vault_bait_907_view AS SELECT * FROM vault_member;
DO $$
DECLARE found text := coalesce(pg_temp.vault_sealed_routes(), '(nothing)');
BEGIN
    ASSERT found LIKE '%function cairn_vault_bait_907_blob() names vault_member.sealed%', found;
    ASSERT found LIKE '%function cairn_vault_bait_907_rows() returns the vault_member row%', found;
    ASSERT found LIKE '%view cairn_vault_bait_907_view reads vault_member.sealed%', found;
END $$;

ROLLBACK;
