\set ON_ERROR_STOP on
\ir _scratch_database_guard.sql
-- Issue #500 slice 2c — the in-DB mirror for the clinical capture's source of truth.
--
-- WHY THIS MIRROR EXISTS: `cairn_clinical_page` and `event_custody_surviving` are the ONE
-- definition of "a shredded body's key must not travel". Three callers select from them
-- (the serve door, the local-state export, the backup capture), so a change here is a
-- change to all three at once — which is the point, and the reason it deserves a test at
-- the SQL layer rather than only through whichever Rust caller happens to cover it.

BEGIN;

-- A sealed event with surviving custody, and a second one whose body has been shredded.
--
-- event_type is 'note.added', NOT a clinical.medication.* type: note.added's projection
-- (patient_chart_apply, db/002) is a self-contained upsert that reads nothing out of the
-- body, so this fixture stays about CUSTODY rather than also having to satisfy a clinical
-- projection's own NOT NULL columns (medication_statement_apply, for one, would try to
-- INSERT a NULL medication_id from an empty body and fail for a reason unrelated to this
-- test). body/contributors/signer_key_id/plaintext_twin are NOT NULL on event_log with no
-- default (db/001), and content_address must satisfy the event_content_addressed CHECK
-- (the multihash of signed_bytes) — the values below carry no meaning beyond "a legal row".
INSERT INTO event_log (event_id, patient_id, event_type, schema_version, hlc_wall,
                       hlc_counter, node_origin, signed_bytes, content_address,
                       body, contributors, signer_key_id, plaintext_twin)
VALUES ('11111111-1111-7111-8111-111111111111', gen_random_uuid(), 'note.added',
        '1', 1, 1, 'n1', '\xaa'::bytea,
        '\x1220'::bytea || digest('\xaa'::bytea, 'sha256'),
        '{}'::jsonb, '[]'::jsonb, 'deadbeef', 'mirror fixture'),
       ('22222222-2222-7222-8222-222222222222', gen_random_uuid(), 'note.added',
        '1', 2, 1, 'n1', '\xbb'::bytea,
        '\x1220'::bytea || digest('\xbb'::bytea, 'sha256'),
        '{}'::jsonb, '[]'::jsonb, 'deadbeef', 'mirror fixture');

INSERT INTO event_dek (event_id, dek_wrapped) VALUES
    ('11111111-1111-7111-8111-111111111111', '\xdeadbeef'::bytea),
    ('22222222-2222-7222-8222-222222222222', '\xfeedface'::bytea);

-- shred_event_id and basis are NOT NULL with no default (db/037): a real shred carries its
-- own erasure.shred.asserted event id and an audited basis (ADR-0005 rung 3). Neither is
-- under test here, so shred_event_id is a fresh uuid and basis is a plain fixture label.
INSERT INTO erasure_shred_log (target_event_id, shred_event_id, basis) VALUES
    ('22222222-2222-7222-8222-222222222222', gen_random_uuid(), 'mirror fixture shred');

-- 1. The view hides the shredded row and only that row.
DO $$
DECLARE n INT;
BEGIN
    SELECT count(*) INTO n FROM event_custody_surviving
     WHERE event_id = '22222222-2222-7222-8222-222222222222';
    ASSERT n = 0, 'a shredded body''s custody must not survive in the view';
    SELECT count(*) INTO n FROM event_custody_surviving
     WHERE event_id = '11111111-1111-7111-8111-111111111111';
    ASSERT n = 1, 'an unshredded body''s custody must survive — otherwise the test above is vacuous';
END $$;

-- 2. The page function carries the event but NULLs the shredded DEK. Both halves matter:
--    dropping the EVENT would fork the event set (the #342 trap); carrying the DEK would
--    defeat the shred.
DO $$
DECLARE r RECORD;
BEGIN
    SELECT * INTO r FROM cairn_clinical_page(0, NULL)
     WHERE seq = (SELECT seq FROM event_log WHERE event_id = '22222222-2222-7222-8222-222222222222');
    ASSERT r.signed_bytes = '\xbb'::bytea, 'the shredded event itself must still travel';
    ASSERT r.dek_wrapped IS NULL, 'the shredded event''s DEK must NOT travel';
END $$;

-- 3. page_limit NULL means "no limit" (the unpaginated serve path is the SAME statement).
DO $$
DECLARE n INT;
BEGIN
    SELECT count(*) INTO n FROM cairn_clinical_page(0, NULL);
    ASSERT n >= 2, 'a NULL page_limit must not limit';
    SELECT count(*) INTO n FROM cairn_clinical_page(0, 1);
    ASSERT n = 1, 'a page_limit of 1 must return exactly one row';
END $$;

-- 4. after_seq is STRICTLY greater — the puller's cursor semantics (#196).
DO $$
DECLARE n INT; first_seq BIGINT;
BEGIN
    SELECT min(seq) INTO first_seq FROM event_log;
    SELECT count(*) INTO n FROM cairn_clinical_page(first_seq, NULL) WHERE seq = first_seq;
    ASSERT n = 0, 'after_seq must be exclusive';
END $$;

-- 5. Rows come back in ASCENDING seq order, and a limited page holds the LOWEST seqs after
--    the cursor — not whichever rows the scan reached first (#561). Both capture loops page
--    by "after my cursor, lowest first", and `fill_range` (capture/plane.rs) concludes that
--    a range is permanently absent from the page that ends its walk: an unordered page under
--    a LIMIT could hand back a high row first, and the rows below it would be skipped for
--    the life of the medium.
--
--    The fixture rows above were written in seq order, so a scan with no ORDER BY would
--    return them sorted by accident. These two are not: the first takes an explicit seq far
--    above the sequence, the second takes the sequence's next value — a LOWER seq, written
--    LATER.
INSERT INTO event_log (seq, event_id, patient_id, event_type, schema_version, hlc_wall,
                       hlc_counter, node_origin, signed_bytes, content_address,
                       body, contributors, signer_key_id, plaintext_twin)
OVERRIDING SYSTEM VALUE
VALUES ((SELECT max(seq) + 100 FROM event_log),
        '33333333-3333-7333-8333-333333333333', gen_random_uuid(), 'note.added',
        '1', 3, 1, 'n1', '\xcc'::bytea,
        '\x1220'::bytea || digest('\xcc'::bytea, 'sha256'),
        '{}'::jsonb, '[]'::jsonb, 'deadbeef', 'mirror fixture');
INSERT INTO event_log (event_id, patient_id, event_type, schema_version, hlc_wall,
                       hlc_counter, node_origin, signed_bytes, content_address,
                       body, contributors, signer_key_id, plaintext_twin)
VALUES ('44444444-4444-7444-8444-444444444444', gen_random_uuid(), 'note.added',
        '1', 4, 1, 'n1', '\xdd'::bytea,
        '\x1220'::bytea || digest('\xdd'::bytea, 'sha256'),
        '{}'::jsonb, '[]'::jsonb, 'deadbeef', 'mirror fixture');

DO $$
DECLARE n INT; high_seq BIGINT; late_seq BIGINT; first_after BIGINT;
BEGIN
    SELECT seq INTO high_seq FROM event_log
     WHERE event_id = '33333333-3333-7333-8333-333333333333';
    SELECT seq INTO late_seq FROM event_log
     WHERE event_id = '44444444-4444-7444-8444-444444444444';
    ASSERT late_seq < high_seq,
        'fixture: the row written LATER must carry the LOWER seq, or this block proves nothing';

    -- WITH ORDINALITY numbers the rows in the order the function returned them.
    SELECT count(*) INTO n FROM (
        SELECT seq, lag(seq) OVER (ORDER BY ordinality) AS prev
          FROM cairn_clinical_page(0, NULL) WITH ORDINALITY
    ) page WHERE prev IS NOT NULL AND seq <= prev;
    ASSERT n = 0, 'the page must come back in ascending seq order';

    SELECT seq INTO first_after FROM cairn_clinical_page(late_seq - 1, 1);
    ASSERT first_after = late_seq,
        'a limited page must hold the LOWEST seq after the cursor, not the first row scanned';
END $$;

ROLLBACK;
