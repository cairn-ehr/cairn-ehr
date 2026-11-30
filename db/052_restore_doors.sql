-- Cairn — the two doors a disaster recovery needs (#554 slice 2d).
--
-- WHY THIS FILE EXISTS. Slice 2c made the backup medium carry the clinical record; nothing
-- gave it back to a node. Reading it back needs two things the floor did not have:
--
--   1. `restore_actor_registry` — a way to reinstate `actor_event`, because EVERY clinical
--      apply door gates on `actor_current`. Without it a restored node refuses its own
--      history, and "restored" means a node with no patients.
--   2. `cairn_quarantine_event` — ONE quarantine pen, callable from both `cairn-sync` (which
--      has always had one, in Rust) and `cairn-node` (which cannot call it: `cairn-sync` is a
--      binary-only crate with no `lib.rs`). The alternative was to copy the INSERT into a
--      second crate, forking the quota and dedupe logic across two implementations of a
--      safety floor. ADR-0001 says where it goes instead: the database.
--
-- Plus one additive column on the pen, so a restore-penned sealed event keeps its key — and,
-- since #578, the custody doors (section 4) that decide when a pen row holding that key may be
-- let go: `cairn_custody_state`, `cairn_custody_landed`, `cairn_release_pen_row`.
--
-- ⚠️ PRIVILEGE. `restore_actor_registry` writes the trust anchor every clinical apply door
-- gates on, and it deliberately bypasses `enroll_actor`'s collision guards (see its own doc
-- below). It is the highest-value new privilege in this slice, so it is granted to
-- `cairn_node` and explicitly NOT to `cairn_agent` — an advisory actor must never be able to
-- re-authorise itself by "restoring" a registry. That grant is a TESTED property
-- (`crates/cairn-node/tests/restore_actor_registry_door.rs`), not a comment: the #430/#431
-- shape is a decoy path around a floor that looks correct at its own site.

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. The actor-registry restore door
-- ---------------------------------------------------------------------------

-- Reinstate a dead node's append-only actor registry from its sealed local-state export.
--
-- IT TAKES THE WHOLE SET IN ONE CALL, not one row per call. That is what makes it a
-- transaction boundary, and it is what makes the RESUME path expressible at all: a per-row
-- door cannot tell a partial prior attempt from a foreign registry, because a single row
-- carries no evidence about the set it belongs to. It returns the number of rows it actually
-- inserted, so a resumed restore reports honestly rather than re-claiming the whole set.
--
-- FENCED TWICE, and the two fences fail for different reasons — an operator must be told
-- which:
--
--   1. `local_node` must be EMPTY. A live node is never a restore target; this is
--      `restore_node_event`'s fence and it fails closed on any enrolled node, forever.
--   2. `actor_event` must hold no row whose `actor_event_id` is absent from `p_rows`.
--
-- Fence 2 is the set-shaped form of "an empty table", and it is strictly better than it. It
-- is still structurally unable to inject into a populated registry — one foreign actor row
-- and the whole call is refused — but a registry that is a SUBSET of what is being restored
-- is the signature of an interrupted restore, and this door completes it instead of refusing
-- it. So: a fresh database gets everything; an interrupted restore re-run gets only the
-- missing rows and is told how many; a half-provisioned node that enrolled its own actor is
-- refused, because that row is not in `p_rows`.
--
-- That resumability is not a convenience. Design §3 moves `finalize_identity` to LAST so the
-- whole restore runs inside the un-enrolled fence, which means a clinical apply that fails
-- catastrophically leaves a database with no genesis — still legitimately restorable, from
-- the same medium, into the same database. But the registry is installed BEFORE that apply,
-- so the failed attempt leaves `local_node` empty and `actor_event` POPULATED. A door that
-- refused on "any row present" would turn away the very re-run the ordering exists to
-- enable, and the only recovery would be a fresh database — the outcome it was avoiding.
--
-- WHY NOT A BLANKET `TRUNCATE actor_event` ON THE UN-ENROLLED FENCE. Because `enroll_actor`
-- contains ZERO `local_node` references: a populated `actor_event` on an un-enrolled database
-- is not provably the residue of a failed restore. It could be a half-provisioned node that
-- enrolled an actor before minting identity, and truncating would destroy its registry.
--
-- ORDERING. Rows are inserted in ascending source-`seq` order and `seq BIGINT GENERATED
-- ALWAYS AS IDENTITY` assigns FRESH values. The restored relative order is therefore exact,
-- without `OVERRIDING SYSTEM VALUE` (which db/004's own comment asks to keep loud in review)
-- and without leaving the identity counter behind the restored maximum — the bug an
-- explicit-`seq` restore would plant for the NEXT `enroll_actor`, which would then collide.
-- A resumed call inserts its remainder after the rows already present, so relative order
-- survives the interruption too.
--
-- `recorded_at` IS CARRIED VERBATIM AND IS REQUIRED. It is not an audit detail: `actor_current`
-- resolves the trust anchor with `ORDER BY ae.actor_id, ae.recorded_at DESC, ae.seq DESC` and
-- compares revocations with `(r.recorded_at, r.seq) >= (ae.recorded_at, ae.seq)`, so
-- `recorded_at` is the PRIMARY ordering key deciding who may author. A row whose timestamp
-- defaulted to `clock_timestamp()` would outrank a genuine older `revoke` and silently
-- re-authorise a recalled actor — arriving through the door built to restore the registry.
--
-- A SUPERVISION ROW'S HLC STAMP (`hlc_wall`, `hlc_counter`, #1014 / ADR-0107) IS CARRIED TOO, both
-- or neither, and the node's HLC is MERGED FORWARD past each one (`cairn_node_hlc_merge`). The note
-- read judges a part against the supervision record on that clock; a fresh node's HLC starts behind
-- the restored stamps, so without the merge a part signed after the restore could sort BEFORE a
-- restored `require-cosign` and escape it. An UNSTAMPED supervision row (exported before #1014) is
-- merged past the stamp the read gives it, `(recorded_at floored to the ms, 0)` (#1125). A stamp —
-- carried or so derived — past now + db/001's drift ceiling is refused: no honest node minted one,
-- and merging it would park this node's clock in the future for good. A stamp on any of the other
-- ops is refused too: only the six supervision ops are ever stamped.
--
-- IT DELIBERATELY BYPASSES `enroll_actor`'s COLLISION GUARDS (#152 / #166), and this is the
-- one thing about it that needs saying out loud. Those guards refuse a FRESH enroll that
-- would silently merge two actors (`cairn_actor_id_key_conflict`) or resurrect a retired one
-- (its NULL-key case). A restore is replaying a history that already passed them on the dead
-- node; re-running them would refuse this node's own legitimate `revoke` and `supersede`
-- rows — every one of which trips the actor-id/key conflict guard by construction, because
-- prior registration history is exactly what they are. So this door validates SHAPE and
-- replays; it does not re-adjudicate.
--
-- WHAT AUTHENTICATES THESE ROWS: nothing per-row. They arrive inside the `CAIRNL1` export,
-- authenticated by that container's AEAD and nothing else — THE ONE PART OF A RESTORE THAT IS
-- NOT VERIFY-ON-APPLY. The clinical events around them are each individually
-- signature-verified by `apply_remote_event`; the registry is not. Accepted deliberately:
-- whoever holds the export AND its passphrase or recovery code already controls the restored
-- node completely, so refusing here costs the record and buys nothing. It is recorded in
-- ADR-0067 and PRINTED TO THE OPERATOR at restore time, because a limitation that lives only
-- in a design doc is a limitation nobody will find.
CREATE OR REPLACE FUNCTION restore_actor_registry(p_rows JSONB)
RETURNS INTEGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
    v_row       JSONB;
    v_inserted  INTEGER := 0;
    v_hit       INTEGER;
    v_foreign   TEXT;
    v_op        TEXT;
    v_recorded  TEXT;
    v_id        UUID;
    v_actor     BYTEA;
    v_kind      TEXT;
    v_pinned    JSONB;
    v_key       TEXT;
    v_succ      BYTEA;
    v_by        TEXT;
    v_appr      BYTEA;
    v_related   BYTEA;
    v_at        TIMESTAMPTZ;
    v_hwall     BIGINT;
    v_hcount    INTEGER;
    v_mwall     BIGINT;
    v_mcount    INTEGER;
    v_superv    BOOLEAN;
    v_present   actor_event%ROWTYPE;
    v_differs   TEXT;
BEGIN
    -- Fence 1.
    IF EXISTS (SELECT 1 FROM local_node) THEN
        RAISE EXCEPTION 'restore_actor_registry: this database already has an enrolled node — '
            'a live node is never a restore target. Restore into a fresh, un-enrolled database.';
    END IF;

    IF p_rows IS NULL OR jsonb_typeof(p_rows) <> 'array' THEN
        RAISE EXCEPTION 'restore_actor_registry: p_rows must be a JSON array of registry rows, got %',
            COALESCE(jsonb_typeof(p_rows), 'NULL');
    END IF;

    -- The two fields the door relies on BEFORE it reads a row's content are checked first,
    -- each refusal naming its field (#569). `actor_event_id` is the identity fence 2 and the
    -- resume path compare on, and a bare `::UUID` cast named neither row nor field. `seq` is
    -- the replay ORDER: the loop below sorts on it, so a missing one sorted NULLS LAST and
    -- silently reordered the registry, and a non-integer one raised a bare cast error from
    -- the ORDER BY — before any per-row check could name it.
    FOR v_row IN SELECT r FROM jsonb_array_elements(p_rows) r LOOP
        PERFORM cairn_uuid_or_raise('actor_event_id', v_row ->> 'actor_event_id',
                                    'restore_actor_registry');
        IF jsonb_typeof(v_row -> 'seq') IS DISTINCT FROM 'number'
           -- At most 18 digits, so every value that passes also fits the BIGINT the ORDER BY
           -- below casts it to; a longer one would raise a bare cast error there instead.
           OR (v_row ->> 'seq') !~ '^[0-9]{1,18}$' THEN
            RAISE EXCEPTION 'restore_actor_registry: row % carries seq %, not a non-negative '
                'integer of at most 18 digits. seq is the replay order, and a missing or '
                'malformed one would silently reorder the registry actor_current reads.',
                v_row ->> 'actor_event_id', COALESCE(v_row -> 'seq', 'null'::jsonb);
        END IF;
    END LOOP;

    -- Fence 2. Named, never counted: an operator seeing "a foreign row is present" cannot
    -- act on it, and the id is what tells a half-provisioned node from a partial restore.
    SELECT ae.actor_event_id::text INTO v_foreign
      FROM actor_event ae
     WHERE NOT EXISTS (
             SELECT 1 FROM jsonb_array_elements(p_rows) r
              WHERE r ->> 'actor_event_id' = ae.actor_event_id::text)
     LIMIT 1;
    IF v_foreign IS NOT NULL THEN
        RAISE EXCEPTION 'restore_actor_registry: actor_event already holds row % which is not in '
            'the registry being restored. That is a half-provisioned node (one that enrolled its '
            'own actor), not the residue of an interrupted restore — completing it would merge '
            'two nodes'' trust anchors. Restore into a fresh database.', v_foreign;
    END IF;

    FOR v_row IN
        SELECT r FROM jsonb_array_elements(p_rows) r ORDER BY (r ->> 'seq')::BIGINT
    LOOP
        -- SHAPE validation only (see the header: this door replays, it does not
        -- re-adjudicate). Each check names its field, because a restore mid-disaster is the
        -- worst possible moment for an illegible refusal.
        v_op := v_row ->> 'op';
        IF v_op IS NULL OR v_op NOT IN ('enroll', 'supersede', 'revoke', 'rotate-key', 'confirm',
                                       'repudiate', 'grant-enroller', 'withdraw-enroller',
                                       'link-supervisor', 'unlink-supervisor', 'require-cosign',
                                       'lift-cosign', 'grant-assigner', 'withdraw-assigner',
                                       'grant-countersigner', 'withdraw-countersigner') THEN
            RAISE EXCEPTION 'restore_actor_registry: row % carries op %, not one of '
                'enroll/supersede/revoke/rotate-key/confirm/repudiate/grant-enroller/'
                'withdraw-enroller/link-supervisor/unlink-supervisor/require-cosign/lift-cosign/'
                'grant-assigner/withdraw-assigner/grant-countersigner/withdraw-countersigner (the '
                'closed actor-event algebra, ADR-0011 + sign-in slices 2 and 3c-3a + '
                'reattribution slice 3)',
                COALESCE(v_row ->> 'actor_event_id', '(no actor_event_id)'),
                COALESCE(v_op, 'NULL');
        END IF;

        -- REQUIRED, never defaulted — see the header for the resurrection hazard.
        v_recorded := v_row ->> 'recorded_at';
        IF v_recorded IS NULL OR v_recorded = '' THEN
            RAISE EXCEPTION 'restore_actor_registry: row % carries no recorded_at. It is '
                'actor_current''s PRIMARY ordering key, so defaulting it here could outrank a '
                'genuine older revoke and silently re-authorise a recalled actor.',
                COALESCE(v_row ->> 'actor_event_id', '(no actor_event_id)');
        END IF;

        -- Decode once, so the INSERT and the conflict comparison below read the SAME values.
        v_id     := (v_row ->> 'actor_event_id')::UUID;  -- shape already checked above
        v_actor  := cairn_decode_hex_or_raise('actor_id', v_row ->> 'actor_id',
                                              'restore_actor_registry');
        v_kind   := v_row ->> 'kind';
        v_pinned := CASE WHEN v_row ->> 'pinned' IS NULL THEN NULL
                         ELSE (v_row ->> 'pinned')::JSONB END;
        v_key    := v_row ->> 'signing_key_id';
        v_succ   := CASE WHEN v_row ->> 'superseded_by' IS NULL THEN NULL
                         ELSE cairn_decode_hex_or_raise('superseded_by', v_row ->> 'superseded_by',
                                                        'restore_actor_registry') END;
        v_by     := v_row ->> 'approved_by';
        v_appr   := CASE WHEN v_row ->> 'approval' IS NULL THEN NULL
                         ELSE cairn_decode_hex_or_raise('approval', v_row ->> 'approval',
                                                        'restore_actor_registry') END;
        v_related := CASE WHEN v_row ->> 'related_actor' IS NULL THEN NULL
                          ELSE cairn_decode_hex_or_raise('related_actor', v_row ->> 'related_actor',
                                                         'restore_actor_registry') END;
        v_at     := v_recorded::TIMESTAMPTZ;

        -- The HLC stamp (#1014): both or neither, JSON numbers that are non-negative integers,
        -- within the drift ceiling. Checked before any cast, so a malformed one is refused naming
        -- both fields rather than raising a bare cast error.
        -- (A JSON null is absent, as for every optional field here: `->>` reads it as NULL.)
        IF ((v_row ->> 'hlc_wall') IS NULL) <> ((v_row ->> 'hlc_counter') IS NULL)
           OR ((v_row ->> 'hlc_wall') IS NOT NULL
               AND (jsonb_typeof(v_row -> 'hlc_wall') <> 'number'
                    OR jsonb_typeof(v_row -> 'hlc_counter') <> 'number'
                    OR (v_row ->> 'hlc_wall') !~ '^[0-9]{1,18}$'
                    OR (v_row ->> 'hlc_counter') !~ '^[0-9]{1,9}$')) THEN
            RAISE EXCEPTION 'restore_actor_registry: row % carries hlc_wall % and hlc_counter %. '
                'They are one HLC stamp: both or neither, each a non-negative integer.',
                v_id, COALESCE(v_row -> 'hlc_wall', 'null'::jsonb),
                COALESCE(v_row -> 'hlc_counter', 'null'::jsonb);
        END IF;
        v_hwall  := (v_row ->> 'hlc_wall')::BIGINT;
        v_hcount := (v_row ->> 'hlc_counter')::INTEGER;

        -- The six supervision ops: the ones cairn_actor_append stamps (db/004) and
        -- cairn_supervision_record() reads (db/072). Keep all three lists in step (#1125).
        v_superv := v_op IN ('link-supervisor', 'unlink-supervisor', 'require-cosign',
                             'lift-cosign', 'grant-assigner', 'withdraw-assigner');

        -- Only those ops are ever stamped (cairn_actor_append, #1125): a stamp on any other op is
        -- a shape no live door writes.
        IF v_hwall IS NOT NULL AND NOT v_superv THEN
            RAISE EXCEPTION 'restore_actor_registry: row % is a % row carrying hlc_wall % and '
                'hlc_counter %. Only the six supervision ops are stamped on the node''s HLC '
                '(ADR-0107); no live door writes a stamp on a % row.',
                v_id, v_op, v_hwall, v_hcount, v_op;
        END IF;

        -- The stamp the note read judges this row at, which the merge below must pass: its own, or
        -- for an UNSTAMPED (pre-#1014) supervision row cairn_supervision_record()'s fallback,
        -- (recorded_at floored to the ms, 0) — db/072, keep the two in step (#1125). Without it a
        -- machine whose clock runs behind the source's starts its HLC below that fallback, and a
        -- part signed after the restore escapes a restored require-cosign. NULL for the other ops,
        -- which nothing compares to an HLC.
        IF v_hwall IS NULL AND v_superv THEN
            v_mwall  := floor(extract(epoch FROM v_at) * 1000)::bigint;
            v_mcount := 0;
        ELSE
            v_mwall  := v_hwall;
            v_mcount := v_hcount;
        END IF;
        IF v_mwall > (extract(epoch FROM clock_timestamp()) * 1000)::bigint + cairn_max_hlc_drift_ms() THEN
            RAISE EXCEPTION 'restore_actor_registry: row % is judged at HLC wall % (its hlc_wall, or '
                'its recorded_at if it has none), beyond this machine''s clock plus the drift '
                'ceiling. No honest node minted it, and merging it would park this node''s HLC in '
                'the future. Check this machine''s clock, then retry.',
                v_id, v_mwall;
        END IF;

        INSERT INTO actor_event
            (actor_event_id, actor_id, op, kind, pinned, signing_key_id, superseded_by,
             approved_by, approval, related_actor, recorded_at, hlc_wall, hlc_counter)
        VALUES (v_id, v_actor, v_op, v_kind, v_pinned, v_key, v_succ, v_by, v_appr, v_related, v_at,
                v_hwall, v_hcount)
        -- Idempotent by row identity, which is what makes a resume safe to re-run any number
        -- of times. Fence 2 has already established that every row present belongs to this
        -- set BY ID; whether it is the SAME row is checked just below.
        ON CONFLICT (actor_event_id) DO NOTHING;

        GET DIAGNOSTICS v_hit = ROW_COUNT;

        -- A row already present must be THIS row, field for field (#569). Fence 2 compares
        -- ids only, so without this a present row whose content differs — a different op,
        -- recorded_at or key — was silently kept and counted as "already present — a resumed
        -- restore". That is the hazard this file's header spends its recorded_at argument on,
        -- by a second route: the carried version (say, a `revoke`) never lands and a recalled
        -- actor stays authorised. `actor_event` is append-only, so there is no reconciling
        -- the two versions here; the only honest verdict is to refuse and name the field.
        IF v_hit = 0 THEN
            SELECT * INTO v_present FROM actor_event WHERE actor_event_id = v_id;
            v_differs := CASE
                WHEN v_present.actor_id       IS DISTINCT FROM v_actor  THEN 'actor_id'
                WHEN v_present.op             IS DISTINCT FROM v_op     THEN 'op'
                WHEN v_present.kind           IS DISTINCT FROM v_kind   THEN 'kind'
                WHEN v_present.pinned         IS DISTINCT FROM v_pinned THEN 'pinned'
                WHEN v_present.signing_key_id IS DISTINCT FROM v_key    THEN 'signing_key_id'
                WHEN v_present.superseded_by  IS DISTINCT FROM v_succ   THEN 'superseded_by'
                WHEN v_present.approved_by    IS DISTINCT FROM v_by     THEN 'approved_by'
                WHEN v_present.approval       IS DISTINCT FROM v_appr   THEN 'approval'
                WHEN v_present.related_actor  IS DISTINCT FROM v_related THEN 'related_actor'
                WHEN v_present.recorded_at    IS DISTINCT FROM v_at     THEN 'recorded_at'
                WHEN v_present.hlc_wall       IS DISTINCT FROM v_hwall  THEN 'hlc_wall'
                WHEN v_present.hlc_counter    IS DISTINCT FROM v_hcount THEN 'hlc_counter'
            END;
            IF v_differs IS NOT NULL THEN
                RAISE EXCEPTION 'restore_actor_registry: row % is already present with a different '
                    '% than the registry being restored carries. That is not the residue of an '
                    'interrupted restore of this registry, and keeping either version silently could '
                    'leave a recalled actor authorised. Restore into a fresh database.',
                    v_id, v_differs;
            END IF;
        END IF;

        -- Monotone, so a resumed restore that merges a stamp again moves nothing.
        IF v_mwall IS NOT NULL THEN
            PERFORM cairn_node_hlc_merge(v_mwall, v_mcount);
        END IF;

        v_inserted := v_inserted + v_hit;
    END LOOP;

    RETURN v_inserted;
END;
$$;

REVOKE EXECUTE ON FUNCTION restore_actor_registry(JSONB) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION restore_actor_registry(JSONB) TO cairn_node;

-- ---------------------------------------------------------------------------
-- 2. The shared quarantine pen
-- ---------------------------------------------------------------------------

-- The pen's additive custody column (#554 design §2.2).
--
-- `sync_quarantine` stored `signed_bytes`, `attestation`, `attester_key` — never a DEK — and
-- the requeue path passed `None` on the stated reasoning that "a re-queued sealed event is
-- admitted structurally without custody; its DEK rides a later normal pull once the peer
-- serves it."
--
-- THAT REASONING IS SOUND FOR SYNC AND FALSE FOR RESTORE. A restored solo node has no peer.
-- The medium is the only carrier of that key, and `finalize_identity` fences the restore door
-- behind the operator. Penning a sealed clinical event as-is would preserve the bytes,
-- silently drop the key, and a later requeue would admit permanently-unopenable ciphertext at
-- exit 0 — #500's own shape one layer down, inside the slice built to end it.
--
-- This strictly improves the SYNC path too: a penned sealed event whose peer is later
-- decommissioned becomes recoverable instead of lost. Nullable, because an unsealed event —
-- and every row penned before this migration — legitimately has none.
--
-- ADDITIVE HERE, NOT WIDENED IN db/021 (issue #207): `connect_and_load_schema` re-runs every
-- db/*.sql on every connect, so a widened `CREATE TABLE` in db/021 plus this ALTER would be
-- two spellings of one column. If a later tidy-up widens it, that pair owes an entry in
-- `crates/cairn-node/tests/migration_replay_widening.rs`.
ALTER TABLE sync_quarantine ADD COLUMN IF NOT EXISTS dek_wrapped BYTEA;

COMMENT ON COLUMN sync_quarantine.dek_wrapped IS
    'The refused event''s wrapped DEK, preserved so a requeue can restore custody. NULL for '
    'an unsealed event and for every row penned before db/052. Load-bearing on the RESTORE '
    'path, which has no peer to re-serve the key (#554).';

-- Pen one refused event. THE one implementation, called by `cairn-sync` (the pull and requeue
-- loops) and by `cairn-node` (a restore).
--
-- Lifted out of `cairn-sync`'s Rust in #554 slice 2d, verbatim in behaviour, for a reason that
-- is not tidiness: `cairn-sync` is a BINARY-ONLY crate (no `lib.rs`, no `[lib]` target) and
-- `cairn-node` does not depend on it, so a restore had no implementation available to it and
-- the obvious repair — copy the INSERT — forks the quota and dedupe logic across two crates.
-- ADR-0001's direction (fat Postgres, thin daemons) applied to a floor that is already about
-- refusing things safely.
--
-- Returns TRUE if the bytes are already ACKED — an operator's recorded decision to exclude
-- them — so the caller can distinguish "penned" from "penned and already excluded".
--
-- THE QUOTA IS CALLER-SUPPLIED POLICY, and NULL on either parameter means UNBOUNDED. That is
-- a deliberate carve-out, not a loosening, and it is what the restore path passes:
--
--   * The quota exists to stop a HOSTILE OR BROKEN PEER from filling local disk with refused
--     bytes. A restore's input is the operator's own medium, already on local disk, already
--     `verify-backup`-checked. There is no adversary to bound and no unbounded stream — the
--     medium is finite and known.
--   * The bytes it would refuse are bytes the node is ABOUT TO LOSE PERMANENTLY. A resource
--     budget that trades a clinic's record for disk it has already spent is the wrong trade,
--     and it is the exact trade this project rejects for torn media.
--   * Its own refusal text promises "the watermark freezes instead (delayed, never lost)".
--     That is a SYNC-PATH guarantee: it needs a cursor to freeze and a peer that will
--     re-serve. A restore has neither — it pins no floor by design, there is no peer, and
--     `finalize_identity` fences the node immediately afterwards. Inheriting it unexamined
--     would LOSE those events and their custody at exit.
--
-- "Unbounded" must not mean "unreported": the restore caller reports the pen's row count and
-- byte total in its operator summary and says so explicitly when it exceeds the ordinary
-- per-peer quota. A bound the operator can see beats a bound that silently drops the record.
--
-- `p_peer` is NOT NULL upstream and the per-peer quota probes filter on it, so a restore
-- passes the explicit sentinel `(restore)` rather than an empty string: a restore-penned row
-- must be identifiable as one rather than blend into an unnamed link.
-- Both quota parameters are BIGINT, matching the callers' own constants. A DROP of the
-- earlier in-branch INTEGER shape rides along so a developer database that loaded it does not
-- end up carrying BOTH overloads — `CREATE OR REPLACE` with a different argument list creates
-- a sibling, it does not replace (db/020's lesson, and db/005's before it). Idempotent across
-- replays, and a no-op on every database that never saw the earlier shape.
DROP FUNCTION IF EXISTS cairn_quarantine_event(BYTEA, BYTEA, BYTEA, BYTEA, TEXT, BIGINT,
                                              TEXT, BYTEA, INTEGER, BIGINT);

CREATE OR REPLACE FUNCTION cairn_quarantine_event(
    p_digest       BYTEA,
    p_signed       BYTEA,
    p_attestation  BYTEA,
    p_attester_key BYTEA,
    p_peer         TEXT,
    p_refused_seq  BIGINT,
    p_reason       TEXT,
    p_dek_wrapped  BYTEA    DEFAULT NULL,
    p_max_rows     BIGINT   DEFAULT NULL,
    p_max_bytes    BIGINT   DEFAULT NULL
) RETURNS BOOLEAN
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
    v_acked    BOOLEAN;
    v_inserted INTEGER;
BEGIN
    -- Dedupe FIRST: a re-offer of known bytes always succeeds (it does not grow the pen),
    -- even when the peer is over quota. `reason` is never overwritten — it is the
    -- verify-time forensics, and a later refusal goes to `last_requeue_error` so a transient
    -- fault during requeue can never destroy the original diagnosis. A token once seen is
    -- never dropped (COALESCE), and neither is custody: a re-offer that carries a DEK a
    -- previous offer lacked enriches the row.
    UPDATE sync_quarantine
       SET last_seen    = clock_timestamp(),
           seen_count   = seen_count + 1,
           attestation  = COALESCE(attestation, p_attestation),
           attester_key = COALESCE(attester_key, p_attester_key),
           dek_wrapped  = COALESCE(dek_wrapped, p_dek_wrapped)
     WHERE content_digest = p_digest
    RETURNING acked INTO v_acked;
    IF FOUND THEN
        RETURN v_acked;
    END IF;

    -- New bytes: admit within the caller's quota, INCLUDING this event's own size so one
    -- huge frame cannot overshoot the byte budget. The aggregate probes ride the same
    -- statement so the check and the insert cannot disagree; a concurrent writer can still
    -- overshoot by one row — a resource budget, not an exact invariant. Only UNACKED rows
    -- count (#197): an acked row is a resolved human decision, retained as the record of it
    -- and never auto-deleted — if it still consumed quota, "ack the held rows" (this
    -- function's own documented remedy) could never free the pen.
    --
    -- A NULL cap is UNBOUNDED, expressed as `p_max_rows IS NULL OR …` rather than a
    -- sentinel value: a very large number would still be a bound, and a bound nobody chose
    -- is how the sync quota came to apply to a restore in the first place.
    INSERT INTO sync_quarantine
        (content_digest, signed_bytes, attestation, attester_key, peer, refused_seq, reason,
         dek_wrapped)
    SELECT p_digest, p_signed, p_attestation, p_attester_key, p_peer, p_refused_seq, p_reason,
           p_dek_wrapped
     WHERE (p_max_rows IS NULL
            OR (SELECT count(*) FROM sync_quarantine WHERE peer = p_peer AND NOT acked) < p_max_rows)
       AND (p_max_bytes IS NULL
            OR (SELECT COALESCE(sum(octet_length(signed_bytes)), 0) FROM sync_quarantine
                 WHERE peer = p_peer AND NOT acked) + octet_length(p_signed) <= p_max_bytes)
    ON CONFLICT (content_digest) DO NOTHING;

    GET DIAGNOSTICS v_inserted = ROW_COUNT;
    IF v_inserted > 0 THEN
        RETURN FALSE;
    END IF;

    -- Zero rows means EITHER over-quota OR a concurrent writer penned the same bytes first
    -- (ON CONFLICT DO NOTHING). Distinguish them — a false "quota" diagnosis on the safety
    -- path would send an operator chasing a condition that does not exist.
    SELECT acked INTO v_acked FROM sync_quarantine WHERE content_digest = p_digest;
    IF FOUND THEN
        RETURN v_acked;  -- lost a benign race: the trace exists
    END IF;

    RAISE EXCEPTION 'quarantine pen for peer ''%'' is at its quota of unacked rows '
        '(% rows / % bytes) — refusing to grow it; the watermark freezes instead (delayed, '
        'never lost). Inspect with `cairn-sync quarantine` and fix or ack the held rows.',
        p_peer, COALESCE(p_max_rows::TEXT, 'unbounded'), COALESCE(p_max_bytes::TEXT, 'unbounded');
END;
$$;

REVOKE EXECUTE ON FUNCTION cairn_quarantine_event(BYTEA, BYTEA, BYTEA, BYTEA, TEXT, BIGINT,
                                                  TEXT, BYTEA, BIGINT, BIGINT) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION cairn_quarantine_event(BYTEA, BYTEA, BYTEA, BYTEA, TEXT, BIGINT,
                                                 TEXT, BYTEA, BIGINT, BIGINT) TO cairn_node;

-- ---------------------------------------------------------------------------
-- 4. Custody: did it land, and may a pen row holding a key be let go? (issue #578)
-- ---------------------------------------------------------------------------

-- WHY THESE ARE DOORS AND NOT A LINE OF SQL IN EACH CALLER. `apply_remote_event` (db/020)
-- returns normally — admitting a sealed event WITHOUT custody: no `event_dek`, no
-- `event_clear`, no clear twin, and so no projection — on more paths than its OK suggests:
--
--   * step 7: a DEK was presented and did NOT open the sealed body (`RAISE WARNING`);
--   * step 9: a DEK opened it but no `node_unwrap_key` is registered to re-wrap it to
--     (`RAISE WARNING`);
--   * no DEK was presented at all (`p_dek` NULL) — silently, no warning;
--   * the target is already shredded (step 9's anti-resurrection check) — silently.
--
-- Nothing in this tree reads a connection's WARNING stream, so a caller that trusts the
-- door's OK cannot tell a recovered record from an unopenable one. THREE call sites must
-- ask, in two crates that cannot call each other's Rust (`cairn-node` is the higher layer,
-- and the two use different Postgres clients):
--
--   * `cairn-node`'s restore (`restore::clinical`) — before it counts a record as applied,
--     and pens it as `CustodyDidNotLand` when the answer is no. (It asked inline until #578.)
--   * `cairn-sync`'s `requeue` — before it deletes a pen row. It never asked, and on a
--     restored solo node the row it deleted was the LAST copy of the key (#578).
--   * `cairn-sync`'s `pull` auto-release — which also deleted a pen row on the door's OK, and
--     could delete a restore-penned row's key when a peer re-served that event without
--     custody (#578 review).
--
-- ⚠️ THREE STATES ARE SETTLED, AND TWO OF THEM HOLD NO KEY. That is not a loophole:
--
--   * `shredded` — db/020 step 9 refuses custody outright for an already-shredded target,
--     ADR-0005's anti-resurrection rule, arrival-order independent by design: set-union may
--     re-deliver the row forever and custody never comes back. A caller that read this as
--     "not landed" would hold the record forever waiting for a key destroyed on purpose — and
--     would keep a copy of that key in the pen while it waited.
--   * `plaintext` — the event has no sealed body, so there is nothing a DEK could open. A
--     DEK riding beside one is meaningless, and holding its pen row strands a readable record.
--
-- INVOKER RIGHTS, deliberately — unlike `cairn_quarantine_event` above, which writes. These
-- read `event_log`, `event_dek` and `erasure_shred_log`, all of which `cairn_node` may
-- already SELECT (db/020, db/037), and the release deletes from `sync_quarantine`, which it
-- may already DELETE (db/021). `SECURITY DEFINER` would buy no privilege anyone lacks, and it
-- is the only thing that makes a hijacked `search_path` dangerous. The mirror
-- (`db/tests/052_restore_doors_test.sql`, arm 9) runs every question AS `cairn_node`, so a
-- grant that goes missing is a failing test rather than a production `requeue` that stops at
-- its first keyed row.
--
-- `pg_temp` is still pinned last (#426): an invoker can only fool itself with a temp-table
-- decoy, but a pinned path is what `crates/cairn-node/tests/search_path_pg_temp.rs` asks of
-- every function that sets one, and it keeps these answers identical in every session.

-- The custody state of the event at `p_content_address`, one of:
--   'absent'    — no such event in this node's log;
--   'shredded'  — erasure is logged for it (settled: the key was destroyed on purpose);
--   'held'      — this node holds a wrapped DEK for it (settled: custody landed);
--   'plaintext' — not a sealed event (settled: there is no body to open);
--   'withheld'  — a sealed event holding neither a DEK nor a shred: the #578 state.
--
-- A NAMED state, not a boolean, because callers do more than decide: `requeue` counts a
-- shredded release apart from a recovered one (a monitor must not read three destroyed keys as
-- three recovered charts). `requeue` reads this state AFTER the door, to decide whether a penned
-- row may be released. Nothing compares it before and after: a record whose custody arrived
-- AFTER its event was admitted is brought to the chart by the door that lands the key
-- (`cairn_project_late_custody`, ADR-0070), so no caller has a heal left to detect.
--
-- Precedence: `shredded` before `held`, so a logged shred is reported as what it is even if a
-- custody row survived it; `plaintext` after both, since neither can apply to one.
CREATE OR REPLACE FUNCTION cairn_custody_state(p_content_address BYTEA)
RETURNS TEXT
LANGUAGE sql
STABLE
SET search_path = public, pg_temp
AS $$
    SELECT CASE
        WHEN el.event_id IS NULL THEN 'absent'
        WHEN EXISTS (SELECT 1 FROM erasure_shred_log s
                      WHERE s.target_event_id = el.event_id) THEN 'shredded'
        WHEN EXISTS (SELECT 1 FROM event_dek d
                      WHERE d.event_id = el.event_id) THEN 'held'
        WHEN NOT el.sealed THEN 'plaintext'
        ELSE 'withheld'
    END
    FROM (SELECT 1) AS one
    LEFT JOIN event_log el ON el.content_address = p_content_address;
$$;

COMMENT ON FUNCTION cairn_custody_state(BYTEA) IS
    'The custody state of an event: absent | shredded | held | plaintext | withheld. The first '
    'is unknown, the middle three are SETTLED, withheld is a sealed event this node cannot open. '
    'Shared by cairn-node''s restore and cairn-sync''s requeue and pull (issue #578).';

-- Is custody SETTLED for this event — safe to stop holding a key for it?
--
-- The single predicate every caller shares, stated over `cairn_custody_state` so the two can
-- never disagree about which states count.
CREATE OR REPLACE FUNCTION cairn_custody_landed(p_content_address BYTEA)
RETURNS BOOLEAN
LANGUAGE sql
STABLE
SET search_path = public, pg_temp
AS $$
    SELECT cairn_custody_state(p_content_address) IN ('held', 'shredded', 'plaintext');
$$;

COMMENT ON FUNCTION cairn_custody_landed(BYTEA) IS
    'Is custody settled for this event? TRUE when held, shredded (ADR-0005: the key was '
    'destroyed on purpose) or plaintext (nothing to open); FALSE when withheld or absent.';

-- Release (DELETE) a pen row whose event this node now stands holding — UNLESS the row carries
-- a wrapped DEK and custody for its event is not settled. Returns whether a row was deleted.
--
-- THE RULE, IN THE DATABASE. `requeue` decides this in Rust first, because it has to explain
-- every retention to an operator; this is the floor under that decision and the whole of the
-- decision for `pull`, whose auto-release never asked. A keyed row whose custody did not land
-- stays, whoever asks: that row may be the only copy of the key in the world.
--
-- CUSTODY IS ASKED ABOUT THE EVENT THE ROW'S BYTES ADDRESS, derived here exactly as db/001's
-- CHECK derives `content_address` — never about `p_digest`. The pen door stores whatever digest
-- its caller supplies, so a row filed under one address can hold another event's bytes and key;
-- trusting the filing address would release that key the moment the WRONG event's custody landed.
-- A floor exists precisely for the caller that did not check.
--
-- FALSE covers two situations a caller should not confuse, and `requeue` does not: the row was
-- already gone (a concurrent pull or requeue took it — ordinary in a recovery session), or it
-- was kept by the guard. `requeue` tells them apart by looking.
CREATE OR REPLACE FUNCTION cairn_release_pen_row(p_digest BYTEA)
RETURNS BOOLEAN
LANGUAGE sql
VOLATILE
SET search_path = public, pg_temp
AS $$
    WITH released AS (
        DELETE FROM sync_quarantine q
         WHERE q.content_digest = p_digest
           AND (q.dek_wrapped IS NULL
                OR cairn_custody_landed('\x1220'::bytea || digest(q.signed_bytes, 'sha256')))
        RETURNING 1
    )
    SELECT EXISTS (SELECT 1 FROM released);
$$;

COMMENT ON FUNCTION cairn_release_pen_row(BYTEA) IS
    'Delete a pen row, unless it carries a wrapped DEK whose custody has not landed. TRUE when a '
    'row was deleted. Used by cairn-sync requeue and pull (issue #578).';

-- They read and delete custody state, so they follow the file's posture rather than the
-- default: PUBLIC gets nothing and the node role gets the answer.
REVOKE EXECUTE ON FUNCTION cairn_custody_state(BYTEA) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION cairn_custody_state(BYTEA) TO cairn_node;
REVOKE EXECUTE ON FUNCTION cairn_custody_landed(BYTEA) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION cairn_custody_landed(BYTEA) TO cairn_node;
REVOKE EXECUTE ON FUNCTION cairn_release_pen_row(BYTEA) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION cairn_release_pen_row(BYTEA) TO cairn_node;

COMMIT;
