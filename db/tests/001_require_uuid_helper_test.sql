-- db/tests/001_require_uuid_helper_test.sql — the shared payload-uuid floor check (#115).
--
-- Every structural floor that takes a uuid out of an event payload used to hand-copy the
-- same two-step block: a `jsonb_typeof` test refusing "must be a uuid string", then a
-- `PERFORM (p ->> k)::uuid` inside `EXCEPTION WHEN others` refusing "must be a valid uuid".
-- That block now lives once, in cairn_require_uuid (db/001). This file pins the helper's
-- whole contract so the ~19 call sites can rely on it:
--
--   * the two refusals keep their exact wording, prefixed by the caller's door label;
--   * a missing key and a non-string value are BOTH "must be a uuid string";
--   * the accepted set is Postgres's own uuid parser, not a narrower regex — a brace
--     spelling the old `::uuid` cast accepted must still be accepted, or an event that
--     applied before would now be refused (db/001's cairn_uuid_or_raise note);
--   * the parsed uuid comes back, so a caller may use it instead of re-casting;
--   * the unprivileged runtime role cannot call it (REVOKE convention, #443).
\set ON_ERROR_STOP on
\ir _scratch_database_guard.sql
BEGIN;

DO $$ BEGIN
    IF has_function_privilege('cairn_node', 'cairn_require_uuid(jsonb,text,text)', 'EXECUTE') THEN
        RAISE EXCEPTION 'revoke FAILED: cairn_node holds EXECUTE on cairn_require_uuid';
    END IF;
    RAISE NOTICE 'revoke OK: cairn_require_uuid is not PUBLIC';
END $$;

-- Each refusal, with its exact message. `expect` is the WHOLE message: the helper's
-- wording is what the call sites' existing tests (071, medication_attestation.rs) match.
DO $$
DECLARE
    c record;
BEGIN
    FOR c IN SELECT * FROM (VALUES
        ('missing key',     '{}'::jsonb,                       'door x: k must be a uuid string'),
        ('json null',       '{"k": null}'::jsonb,              'door x: k must be a uuid string'),
        ('number',          '{"k": 42}'::jsonb,                'door x: k must be a uuid string'),
        ('object',          '{"k": {"a": 1}}'::jsonb,          'door x: k must be a uuid string'),
        ('not a uuid',      '{"k": "not-a-uuid"}'::jsonb,      'door x: k must be a valid uuid'),
        ('empty string',    '{"k": ""}'::jsonb,                'door x: k must be a valid uuid'),
        ('one digit short', '{"k": "0000000-0000-0000-0000-000000000000"}'::jsonb,
                                                               'door x: k must be a valid uuid')
    ) AS t(label, payload, expect)
    LOOP
        BEGIN
            PERFORM cairn_require_uuid(c.payload, 'k', 'door x');
            RAISE EXCEPTION 'refusal FAILED (%): % was accepted', c.label, c.payload;
        EXCEPTION WHEN raise_exception THEN
            IF SQLERRM <> c.expect THEN
                RAISE EXCEPTION 'refusal FAILED (%): expected "%", got "%"',
                    c.label, c.expect, SQLERRM;
            END IF;
        END;
    END LOOP;
    RAISE NOTICE 'refusals OK: missing/non-string say "uuid string", malformed says "valid uuid"';
END $$;

-- Acceptance is the uuid parser's: canonical, upper-case, braced and unhyphenated all
-- parse, and the helper hands back the parsed value.
DO $$
DECLARE
    v_want uuid := '1b4e28ba-2fa1-11d2-883f-0016d3cca427';
BEGIN
    IF cairn_require_uuid('{"k": "1b4e28ba-2fa1-11d2-883f-0016d3cca427"}', 'k', 'd') <> v_want
       OR cairn_require_uuid('{"k": "1B4E28BA-2FA1-11D2-883F-0016D3CCA427"}', 'k', 'd') <> v_want
       OR cairn_require_uuid('{"k": "{1b4e28ba-2fa1-11d2-883f-0016d3cca427}"}', 'k', 'd') <> v_want
       OR cairn_require_uuid('{"k": "1b4e28ba2fa111d2883f0016d3cca427"}', 'k', 'd') <> v_want THEN
        RAISE EXCEPTION 'acceptance FAILED: a spelling the uuid parser accepts came back different';
    END IF;
    RAISE NOTICE 'acceptance OK: every spelling ::uuid accepts is accepted and returned';
END $$;

ROLLBACK;
