-- db/090 — the window registers a TRAINING patient (ADR-0115, #1219 plan Task 4).
--
-- WHAT THIS FILE IS. db/083 gives the window one way to ask for a registration,
-- `cairn_registration_submit`, and it cannot say "this patient is invented". This file adds a
-- second door beside it that does, and carries the mark from that door to the terminal service
-- that signs the registration.
--
-- WHY A SECOND DOOR AND NOT A NEW ARGUMENT (ADR-0111). A door the window calls is never changed
-- in place: a window already installed goes on calling the old one with the old arguments, and
-- must go on registering real patients exactly as before. So:
--
--   1. registration_request.synthetic            the mark, on the queued request (default false)
--   2. cairn_registration_submit_synthetic(...)  the window's new door: db/083's, plus the mark
--   3. cairn_registration_claim()                re-declared: NEVER returns a training request
--   4. cairn_registration_claim_marked()         the service's claim from this build on
--
-- WHY (3). The mark is fixed for the chart's life and cannot yet be repaired (reattribution is
-- not built). A terminal service built before this file calls `cairn_registration_claim()` and
-- registers what it returns as a real patient, because it has never heard of the mark. Nothing
-- stops such a binary from being run against a database this file has reached. So the claim it
-- makes is narrowed to ordinary requests: a training request it cannot honour is left to
-- expire, and the window tells the clerk nothing was registered. A refusal, never a wrong mark.
--
-- THE ONE THING db/083's OWN DOOR STILL DOES. `cairn_registration_submit` is not re-declared, so
-- it compares only what it always compared. Called with the id of a request the TRAINING door
-- already wrote, and the same inputs, it answers with that request's status. Nothing is
-- registered twice and the mark does not change (it was set by the first submit, and the chart
-- that results says what it is). The window generates a fresh id per press, so only a
-- non-conforming client meets this. The reverse, an ordinary request re-sent through the
-- training door, IS refused below.
--
-- REPLAY-SAFE: ADD COLUMN IF NOT EXISTS, CREATE OR REPLACE. db/083 replays first and re-creates
-- its claim; this file then narrows it again, the arrangement db/088 has over db/016.
BEGIN;

-- 1. The mark on the queued request. Existing rows, and every row db/083's door writes, are
--    ordinary requests.
ALTER TABLE registration_request
    ADD COLUMN IF NOT EXISTS synthetic boolean NOT NULL DEFAULT false;

-- 2. The window asks for the registration of an INVENTED patient: a training or test chart,
--    never a real person. db/083's submit in every other respect, including its 10-second
--    deadline (register_request.rs pins both against DEADLINE) and its rule that one id is one
--    request. The mark is part of "the same inputs": an id that an ordinary request already
--    took is refused here, so no request changes kind after it was written.
CREATE OR REPLACE FUNCTION cairn_registration_submit_synthetic(
    p_request uuid, p_name text, p_query jsonb, p_displayed jsonb, p_today text)
RETURNS text LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
    r registration_request%ROWTYPE;
BEGIN
    IF p_request IS NULL OR p_query IS NULL OR p_displayed IS NULL OR p_today IS NULL THEN
        RAISE EXCEPTION 'cairn_registration_submit_synthetic needs a request id, a query, the displayed candidates and today';
    END IF;
    INSERT INTO registration_request
        (request_id, name, query, displayed, today, deadline, status, synthetic)
    VALUES (p_request, p_name, p_query, p_displayed, p_today,
            now() + interval '10 seconds', 'pending', true)
    ON CONFLICT (request_id) DO NOTHING;
    SELECT * INTO r FROM registration_request q WHERE q.request_id = p_request;
    IF (r.name, r.query, r.displayed, r.today, r.synthetic)
       IS DISTINCT FROM (p_name, p_query, p_displayed, p_today, true) THEN
        RAISE EXCEPTION 'cairn_registration_submit_synthetic: request % was already submitted with different inputs; a changed registration needs a new request id', p_request;
    END IF;
    RETURN r.status;
END;
$$;

-- 3. The claim a service built before this file makes (supersedes db/083's on replay): db/083's
--    body, unchanged, plus the last predicate of its WHERE. See "WHY (3)" above.
CREATE OR REPLACE FUNCTION cairn_registration_claim()
RETURNS SETOF registration_request
LANGUAGE sql SECURITY DEFINER SET search_path = public, pg_temp AS $$
    SELECT * FROM registration_request q
     WHERE q.status = 'pending' AND q.deadline > clock_timestamp() AND NOT q.synthetic
     ORDER BY q.submitted_at, q.request_id
     LIMIT 1
       FOR UPDATE SKIP LOCKED;
$$;

-- 4. The service's claim from this build on: db/083's claim over EVERY pending request, of
--    either kind, oldest first. The caller reads `synthetic` from the row and registers
--    accordingly. Same lock, same transaction-scoped claim as db/083's.
CREATE OR REPLACE FUNCTION cairn_registration_claim_marked()
RETURNS SETOF registration_request
LANGUAGE sql SECURITY DEFINER SET search_path = public, pg_temp AS $$
    SELECT * FROM registration_request q
     WHERE q.status = 'pending' AND q.deadline > clock_timestamp()
     ORDER BY q.submitted_at, q.request_id
     LIMIT 1
       FOR UPDATE SKIP LOCKED;
$$;

-- Grants, in db/083's manner: revoked from PUBLIC, then granted to the one role that calls it.
REVOKE EXECUTE ON FUNCTION
    cairn_registration_submit_synthetic(uuid, text, jsonb, jsonb, text),
    cairn_registration_claim_marked() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION cairn_registration_submit_synthetic(uuid, text, jsonb, jsonb, text)
    TO cairn_window;
GRANT EXECUTE ON FUNCTION cairn_registration_claim_marked() TO cairn_terminal_service;

COMMIT;
