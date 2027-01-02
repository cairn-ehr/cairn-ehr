-- db/093_reattribution_countersign.sql
-- Cairn — §5.5 reattribution, slice 3: a move that waits for one countersignature (#1219;
-- ADR-0118/0119; design docs/superpowers/specs/2026-11-30-reattribution-slice-3-countersign-design.md
-- §3, §4 and §7).
--
-- What this adds. A move (`identity.reattribute.asserted`, db/091) states `needs`: 0 or 1. A move
-- stating 1 is PENDING: it moves nothing until a countersign event names it, by its event id AND
-- its content address, signed by a different actor (the two-person rule, ADR-0119). A pending move
-- can instead be withdrawn. Two follow-up events, both on the identity plane and in the clear:
--   * `identity.reattribute-countersign.asserted`
--   * `identity.reattribute-withdraw.asserted`
-- Both have the payload {reattribution: <the move's id>, reattribution_address: <its content
-- address: the sha2-256 multihash `1220…`, 68 lowercase hex characters>} and are filed under the
-- move's `from`.
--
-- Sections:
--   1. the two types, classified suppressing (a countersign removes content from a chart's
--      display, as the move does, so db/005 forces an enrolled human's attestation, ADR-0010);
--   2. their structural floor, run at BOTH doors;
--   3. the two tables the follow-ups' appliers write, and the per-move lock their appliers and
--      the move's applier take;
--   4. THE rule for whether a move is in effect (`cairn_reattribution_in_effect`), which
--      db/091's move applier asks first;
--   5. the countersign's applier;
--   6. the withdraw's applier (6b, with its helper 6a), which undoes a move a peer had already
--      applied.
-- This node's own door for both follow-ups (who may sign one, and when) is db/094's.
--
-- DETERMINISM (the design's anti-goal 2). Whether a move is in effect is a function of the events
-- held, and of the actor registry through the different-actor test (#1267): no applier here reads a
-- key's repudiation, a capability's current state or the clock. Otherwise an incremental apply and
-- a later rebuild could disagree, which is how ADR-0118 says we would know the overlay bet failed.
-- So a countersign whose key is repudiated LATER keeps its move in effect; the remedy is a reverse
-- move (a stated residual, slice 5 can mark it).
--
-- Every statement is idempotent: the loader replays this file on every schema change.

BEGIN;

-- 1. The types. targets_other_author = FALSE, as the move's: ADR-0043's owner gate takes one
--    `target_event_id`; who may countersign or withdraw is the local door's job (db/094).
INSERT INTO event_type_class (event_type, mode, targets_other_author) VALUES
    ('identity.reattribute-countersign.asserted', 'suppressing', FALSE),
    ('identity.reattribute-withdraw.asserted', 'suppressing', FALSE)
ON CONFLICT (event_type) DO NOTHING;

-- 2. The structural floor, at BOTH doors: a peer's follow-up must be well-formed too. The id is a
--    uuid in its one canonical spelling (lowercase, hyphenated: a second spelling of the same id
--    would let two follow-ups name one move differently), checked with pg_input_is_valid first
--    so a peer's bad body is a legible refusal, not a cast error. The address is the move's
--    `event_log.content_address` as lowercase hex: the sha2-256 multihash, `1220` and 64 hex
--    digits (the only kind event_log admits, db/001). Exactly one contributor carries
--    responsibility, and it is the signer.
--
--    A peer's follow-up is admitted as stated (ADR-0061 decision 3: strict submit, lenient
--    apply). This node's own follow-up then meets the local door (db/094's
--    cairn_check_reattribution_followup_local: its locks and its who-may-sign checks).
CREATE OR REPLACE FUNCTION cairn_check_reattribution_followup(p_type text, b jsonb)
RETURNS void LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $$
DECLARE
    p       jsonb := b -> 'payload';
    v_label text  := CASE p_type
                         WHEN 'identity.reattribute-countersign.asserted' THEN 'reattribution countersign'
                         ELSE 'reattribution withdraw' END;
    v_id    uuid;
BEGIN
    IF p IS NULL OR jsonb_typeof(p) <> 'object' THEN
        RAISE EXCEPTION '%: missing payload', v_label;
    END IF;
    v_id := cairn_uuid_or_raise('reattribution', p ->> 'reattribution', v_label);
    IF (p ->> 'reattribution') <> v_id::text THEN
        RAISE EXCEPTION '%: reattribution must be written as a lowercase hyphenated uuid', v_label;
    END IF;
    IF jsonb_typeof(p -> 'reattribution_address') IS DISTINCT FROM 'string'
       OR (p ->> 'reattribution_address') !~ '^1220[0-9a-f]{64}$' THEN
        RAISE EXCEPTION '%: reattribution_address must be the move''s content address in lowercase hex', v_label;
    END IF;
    IF jsonb_typeof(b -> 'contributors') IS DISTINCT FROM 'array'
       OR (SELECT count(*) FROM jsonb_array_elements(b -> 'contributors') c
            WHERE c ? 'responsibility') <> 1
       OR (SELECT c ->> 'actor_id' FROM jsonb_array_elements(b -> 'contributors') c
            WHERE c ? 'responsibility') IS DISTINCT FROM b ->> 'signer_key_id' THEN
        RAISE EXCEPTION '%: exactly one contributor must carry responsibility, and it must be the signer', v_label;
    END IF;
    IF current_setting('cairn.remote_apply', true) IS DISTINCT FROM 'on' THEN
        PERFORM cairn_check_reattribution_followup_local(b);
    END IF;
END;
$$;
REVOKE EXECUTE ON FUNCTION cairn_check_reattribution_followup(text, jsonb) FROM PUBLIC;

INSERT INTO cairn_event_twin_check (event_type, check_fn, twin_required_msg) VALUES
    ('identity.reattribute-countersign.asserted', 'cairn_check_reattribution_followup',
     'a reattribution countersignature requires a non-empty authored twin (§5.5)'),
    ('identity.reattribute-withdraw.asserted', 'cairn_check_reattribution_followup',
     'a reattribution withdrawal requires a non-empty authored twin (§5.5)')
ON CONFLICT (event_type) DO UPDATE SET
    check_fn          = EXCLUDED.check_fn,
    twin_required_msg = EXCLUDED.twin_required_msg
WHERE (cairn_event_twin_check.check_fn, cairn_event_twin_check.twin_required_msg)
      IS DISTINCT FROM (EXCLUDED.check_fn, EXCLUDED.twin_required_msg);

-- 3. One row per follow-up event, written by its applier: which move it names (id and address),
--    who signed it, and the chart it was filed under (the rule checks that is the move's `from`,
--    so it reads the tables alone). Ordinary truncatable projections: a rebuild refills them from
--    the log. Indexed on the move, which is how the rule below reads them.
--
--    `filed_under` also has a paired ALTER (#207, migration_replay_widening.rs): a database that
--    loaded an earlier build of this file has the table without it. Such a database's old rows
--    read NULL there, which the rule counts for nothing until the next rebuild refills them.
CREATE TABLE IF NOT EXISTS reattribution_countersign (
    event_id              UUID  PRIMARY KEY,  -- the countersign event
    reattribution         UUID  NOT NULL,     -- the move it names (it may not have arrived yet)
    reattribution_address BYTEA NOT NULL,     -- the move's content address, as named
    signer_key_id         TEXT  NOT NULL,     -- the countersigner's key
    filed_under           UUID  NOT NULL      -- the countersign's own patient_id
);
ALTER TABLE reattribution_countersign ADD COLUMN IF NOT EXISTS filed_under UUID;
CREATE INDEX IF NOT EXISTS reattribution_countersign_reattribution_idx
    ON reattribution_countersign (reattribution);

CREATE TABLE IF NOT EXISTS reattribution_withdrawal (
    event_id              UUID  PRIMARY KEY,  -- the withdraw event
    reattribution         UUID  NOT NULL,
    reattribution_address BYTEA NOT NULL,
    signer_key_id         TEXT  NOT NULL,
    filed_under           UUID  NOT NULL
);
ALTER TABLE reattribution_withdrawal ADD COLUMN IF NOT EXISTS filed_under UUID;
CREATE INDEX IF NOT EXISTS reattribution_withdrawal_reattribution_idx
    ON reattribution_withdrawal (reattribution);

-- 3b. One lock per move. A move and its countersign can be applied in two sessions at once (two
--     peers, or a peer and this node). Under READ COMMITTED neither sees the other's uncommitted
--     row: the move's applier finds no countersign, the countersign's applier finds no move, both
--     commit, and the move never takes effect here while every other node and a rebuild show it.
--     So the move's applier (db/091) and every follow-up's applier take this lock on the MOVE's id
--     before they read anything; the second waits, then reads the first's committed rows.
--
--     LOCK ORDER: this lock FIRST, then the charts (cairn_lock_chart, lower uuid first). A
--     follow-up cannot lock a chart first anyway: it does not know `to` until it has read the
--     move. Every door that takes both must take them in this order: the local move door (db/091
--     section 5) takes its own id's lock before the charts, and the follow-ups' local doors must
--     too. Skipped under `cairn.reprojecting`, as the chart lock is: a whole-log replay would take
--     one per move, and it holds cairn_lock_erasure_heal EXCLUSIVE, which the re-fold takes too.
CREATE OR REPLACE FUNCTION cairn_lock_reattribution(p_move uuid)
RETURNS void LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $$
BEGIN
    IF p_move IS NULL OR current_setting('cairn.reprojecting', true) = 'on' THEN
        RETURN;
    END IF;
    PERFORM pg_advisory_xact_lock(hashtextextended('cairn.reattribution:' || p_move::text, 0));
END;
$$;
REVOKE EXECUTE ON FUNCTION cairn_lock_reattribution(uuid) FROM PUBLIC;

-- 4. THE rule: where does the move `m` stand? The one definition, in four words, tested in
--    this order:
--      'needs none'    it states `needs` 0;
--      'withdrawn'     it does not, and a withdrawal row names it;
--      'countersigned' it does not, and a countersign row by a different actor names it;
--      'pending'       it does not, and neither row names it.
--    `cairn_reattribution_in_effect` (db/091's applier asks it first, and writes nothing when the
--    answer is no) is 'needs none' or 'countersigned'; the local doors (db/091 section 5, db/094)
--    ask the state itself. So "in effect" is true when `m` states `needs` 0, or when both hold:
--      * no withdrawal row names `m` (by id AND address) filed under its own chart: over a
--        countersign, a withdraw always wins;
--      * a countersign row names it (id AND address), was filed under the move's own chart (its
--        `from`, which the move's floor makes its patient_id), and is signed by a different
--        ACTOR from the mover (cairn_reattribution_by_other_actor, below).
--    A `needs` 0 move never waited, so there is nothing to withdraw: it is reversed by another
--    move (ADR-0118), and a withdrawal naming it counts for nothing at every door. This node's
--    door refuses to sign one (db/094); a peer's is recorded and changes nothing. `needs` is in
--    the move's own signed body, so every node gives the same answer.
--    An address that is not the move's names some other version of "the move" and counts for
--    nothing. A missing or odd `needs` is not 0, so such a move waits: the safe direction.
--
--    THE TABLES ARE THE AUTHORITY, so no clause here asks whether an event is replay-eligible
--    (Ruling R6). Their rows are written only by the follow-ups' appliers, and no applier runs for
--    a deferred event except at db/043's gate 4, which promotes it: the dispatch trigger never
--    sees one (a deferred type is unclassified, so it has no applier registered), and the heal
--    runners, cairn_reproject and the re-fold all filter on cairn_replay_eligible. A rebuild
--    truncates the tables and replays eligible events only. So being dispatched IS being
--    eligible. Asking again here broke promotion: gate 4 runs the appliers while the marker is
--    still present, so a promoted move (or the countersign that releases it) took no effect until
--    a rebuild, and the incremental state and a rebuild disagreed. The only eligibility checks
--    left are the follow-up appliers' own, on the moves they re-run (sections 5 and 6).
--
--    Reads only events held and their tables, and the actor registry through the
--    different-actor test (#1267) (DETERMINISM, above).
--
--    "Counts" has ONE home per follow-up (#1305): the rule asks the two functions below, and
--    db/097, db/098 and the CLI read which row counted. Both return the rows naming `m` by id and
--    address, filed under its chart; a countersign `counts` when its signer key is neither the
--    mover's key nor another key of the mover's actor (U4; the marks show the rows that do not).
--    None of these, nor 4b's predicate, is window-facing: the definers that read them run as the
--    owner.
--
--    The different-actor test (U4), in one place: `p_signer` is not the mover's key `p_mover`
--    itself (which holds even for a key the actor registry does not hold), nor another key of
--    the mover's actor (cairn_note_keys_share_actor, db/071). The countersign's `counts` and
--    db/098's decline ask it, and so does db/094's door for "who signs" (#1310).
CREATE OR REPLACE FUNCTION cairn_reattribution_by_other_actor(p_signer text, p_mover text)
RETURNS boolean LANGUAGE sql STABLE
SET search_path = public, pg_temp
AS $$
    SELECT p_signer IS DISTINCT FROM p_mover AND NOT cairn_note_keys_share_actor(p_signer, p_mover)
$$;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_by_other_actor(text, text) FROM PUBLIC;

CREATE OR REPLACE FUNCTION cairn_reattribution_counted_withdrawals(m event_log)
RETURNS SETOF reattribution_withdrawal LANGUAGE sql STABLE
SET search_path = public, pg_temp
AS $$
    SELECT w.* FROM reattribution_withdrawal w
     WHERE w.reattribution = m.event_id
       AND w.reattribution_address = m.content_address
       AND w.filed_under = m.patient_id
$$;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_counted_withdrawals(event_log) FROM PUBLIC;

CREATE OR REPLACE FUNCTION cairn_reattribution_naming_countersigns(m event_log)
RETURNS TABLE (event_id uuid, signer_key_id text, counts boolean) LANGUAGE sql STABLE
SET search_path = public, pg_temp
AS $$
    SELECT s.event_id, s.signer_key_id,
           cairn_reattribution_by_other_actor(s.signer_key_id, m.signer_key_id)
      FROM reattribution_countersign s
     WHERE s.reattribution = m.event_id
       AND s.reattribution_address = m.content_address
       AND s.filed_under = m.patient_id
$$;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_naming_countersigns(event_log) FROM PUBLIC;

CREATE OR REPLACE FUNCTION cairn_reattribution_pending_state(m event_log)
RETURNS text LANGUAGE sql STABLE
SET search_path = public, pg_temp
AS $$
    SELECT CASE
        WHEN (m.body ->> 'needs') IS NOT DISTINCT FROM '0'
            THEN 'needs none'  -- checked first: a move that never waited cannot be withdrawn
        WHEN EXISTS (SELECT 1 FROM cairn_reattribution_counted_withdrawals(m))
            THEN 'withdrawn'  -- checked before the countersign: a withdraw always wins
        WHEN EXISTS (SELECT 1 FROM cairn_reattribution_naming_countersigns(m) s WHERE s.counts)
            THEN 'countersigned'
        ELSE 'pending'
    END
$$;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_pending_state(event_log) FROM PUBLIC;

CREATE OR REPLACE FUNCTION cairn_reattribution_in_effect(m event_log)
RETURNS boolean LANGUAGE sql STABLE
SET search_path = public, pg_temp
AS $$
    SELECT cairn_reattribution_pending_state(m) IN ('needs none', 'countersigned')
$$;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_in_effect(event_log) FROM PUBLIC;

-- 4b. In effect here with no countersignature that counts: `m` states `needs` other than 0, the
--     rule says it is not in effect, and it holds overlay rows (`by_event`), so its events read
--     on its `to`: an older build applied it at once (#1265), or a late actor link made its
--     countersigner the mover's own actor (#1267). The one definition, for db/097, db/098 and
--     the CLI. A withdraw undoes such a move (section 6b).
--
--     A ROW NO READER HONOURS IS NOT A MOVE (#1311). db/091 writes a row for a named event this
--     node does not hold yet; if the event then arrives as a type that cannot move,
--     cairn_chart_of (db/005) ignores the row and nothing deletes it. So a row whose event is
--     held as such a type is skipped. A row for an event not held yet still counts: it decides
--     where the event reads the moment it arrives.
CREATE OR REPLACE FUNCTION cairn_reattribution_in_effect_uncounted(m event_log)
RETURNS boolean LANGUAGE sql STABLE
SET search_path = public, pg_temp
AS $$
    SELECT (m.body ->> 'needs') IS DISTINCT FROM '0'
       AND NOT cairn_reattribution_in_effect(m)
       AND EXISTS (SELECT 1 FROM event_reattribution r
                    WHERE r.by_event = m.event_id
                      AND NOT EXISTS (SELECT 1 FROM event_log e
                                       WHERE e.event_id = r.event_id
                                         AND NOT cairn_event_type_movable(e.event_type)))
$$;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_in_effect_uncounted(event_log) FROM PUBLIC;

-- 5. The countersign's applier: record the row, then give the named move its turn. Either
--    arrival order converges:
--      * move first: the move's applier found no countersign and wrote nothing (pending); this
--        applier re-runs it, and now it takes effect;
--      * countersign first (a peer delivered them out of order): the row is recorded and nothing
--        else happens; when the move arrives its own applier finds the row;
--      * a rebuild replays the types in `event_type` order, which is collation-dependent, and
--        either order is one of the two above.
--    The move is re-run only when it is held under exactly the named address, the countersign is
--    filed under its `from`, and it is replay-eligible: a rebuild skips a deferred move, so this
--    path must too, or a countersign arriving for a still-deferred move would apply it early.
--    (This and section 6's are the only eligibility checks in the rule's path, section 4; gate 4
--    promoting the MOVE runs the move's applier itself.) The move's applier then asks the rule
--    above, so a countersign by the mover's own actor still moves nothing.
--    The overlay keeps the MOVE's HLC (db/091), so a stale move countersigned late does not
--    displace a newer move of the same statement (#115). Re-running is harmless (heal_safe).
--
--    The move is passed as it is held: it is identity-plane, which no overlay ever moves
--    (cairn_event_type_movable), so cairn_event_as_projected would return it unchanged
--    (projection_invocation_sites.rs lists this call).
CREATE OR REPLACE FUNCTION reattribution_countersign_apply(e event_log)
RETURNS void LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $$
DECLARE
    v_move    uuid;
    v_address bytea;
    v_held    event_log;
BEGIN
    IF e.sealed THEN RETURN; END IF;  -- identity plane is clear; a sealed row is noise (db/025)
    v_move    := (e.body ->> 'reattribution')::uuid;  -- the floor checked it is one
    v_address := cairn_decode_hex_or_raise('reattribution_address',
                     e.body ->> 'reattribution_address', 'reattribution countersign apply');
    -- Before the row is written or the move read (section 3b): a move being applied in another
    -- session is waited for, and then read committed.
    PERFORM cairn_lock_reattribution(v_move);
    INSERT INTO reattribution_countersign
        (event_id, reattribution, reattribution_address, signer_key_id, filed_under)
    VALUES (e.event_id, v_move, v_address, e.signer_key_id, e.patient_id)
    ON CONFLICT (event_id) DO NOTHING;  -- one event, one row: its content never changes

    SELECT * INTO v_held FROM event_log el
     WHERE el.event_id = v_move
       AND el.event_type = 'identity.reattribute.asserted'
       AND el.content_address = v_address
       AND el.patient_id = e.patient_id;  -- filed under the move's `from`, as the rule requires
    IF FOUND AND cairn_replay_eligible(v_held) THEN
        PERFORM event_reattribution_apply(v_held);
    END IF;
END;
$$;
REVOKE EXECUTE ON FUNCTION reattribution_countersign_apply(event_log) FROM PUBLIC;

INSERT INTO cairn_projection_apply AS r (event_type, apply_fn, projection_tables, run_order, heal_safe)
VALUES ('identity.reattribute-countersign.asserted', 'reattribution_countersign_apply',
        ARRAY['reattribution_countersign'], 10, TRUE)
ON CONFLICT (event_type, apply_fn) DO UPDATE SET
    projection_tables = EXCLUDED.projection_tables,
    run_order         = EXCLUDED.run_order,
    heal_safe         = EXCLUDED.heal_safe
WHERE (r.projection_tables, r.run_order, r.heal_safe)
      IS DISTINCT FROM (EXCLUDED.projection_tables, EXCLUDED.run_order, EXCLUDED.heal_safe);

-- 6a. Every other held, replay-eligible move naming one of `p_ids`, by uuid (the withdraw's lock
--     order). Replay-eligible because a rebuild skips a deferred move, so the undo must too.
--
--     This reads EVERY move row on the node, and two kinds never passed the structural floor:
--     a sealed row (the remote door admits one of any type without reading it, db/020) and a
--     deferred one. Their `events` may be anything. So a sealed row is skipped, and nothing is
--     unnested or cast unchecked: the CASEs fix the order of evaluation, which a plain AND does
--     not. One bad row would otherwise raise a cast error inside every local move (db/091
--     section 5(e) calls this) and every withdraw's undo.
CREATE OR REPLACE FUNCTION cairn_reattribution_moves_naming(p_move uuid, p_ids uuid[])
RETURNS uuid[] LANGUAGE sql STABLE
SET search_path = public, pg_temp
AS $$
    SELECT array_agg(el.event_id ORDER BY el.event_id) FROM event_log el
     WHERE el.event_type = 'identity.reattribute.asserted'
       AND el.event_id <> p_move
       AND NOT el.sealed
       AND CASE WHEN jsonb_typeof(el.body -> 'events') = 'array' THEN
                EXISTS (SELECT 1 FROM jsonb_array_elements_text(el.body -> 'events') x
                         WHERE CASE WHEN pg_input_is_valid(x, 'uuid')
                                    THEN x::uuid = ANY (p_ids) ELSE false END)
                ELSE false END
       AND cairn_replay_eligible(el)
$$;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_moves_naming(uuid, uuid[]) FROM PUBLIC;

-- 6b. The withdraw's applier: record the row, then, if the move had taken effect here, undo it.
--    Over a countersign a withdraw ALWAYS wins. The row alone keeps a `needs` 1 move from ever
--    taking effect later: the rule (section 4) reads it, so a move or countersign arriving after
--    it writes nothing. But across a partition this node may already have applied a countersign,
--    and the move's overlay rows stand. The local door never withdraws a countersigned move (a
--    reverse move is the remedy), so the undo is reached by a peer's withdraw, by a rebuild that
--    replays the withdraw after the move and its countersign, and by a local withdraw of a move
--    that reads 'pending' yet holds overlay rows (an older build applied it at once, #1265; or a
--    late actor link took its countersign away, #1267). The undo makes the move as if it had
--    never applied:
--      1. delete the overlay rows the move holds (`by_event`);
--      2. re-run every OTHER held, replay-eligible move in effect that names one of those events,
--         in HLC order: its HLC-guarded upsert restores whichever overlay now wins (an older move
--         the withdrawn one had displaced takes its events back);
--      3. re-fold every chart involved, from the log, as a rebuild would.
--    The result equals "withdraw only" and a full rebuild (reattribution_withdraw_apply.rs).
--
--    The undo acts only on the move held under exactly the named address, filed under the
--    withdraw's own chart (the move's `from`, as the rule requires), and replay-eligible (as in
--    section 5: a rebuild skips a deferred move). A move holding no overlay row (pending, or one
--    whose every event a newer move won) has nothing to undo. A `needs` 0 move is left alone: a
--    withdrawal of one counts for nothing (section 4), whoever signed it.
--
--    LOCK ORDER (section 3b; Ruling R7: every path takes move locks before chart locks): this
--    move's lock first, then every other move's in uuid order, then the charts EXCLUSIVE in uuid
--    order. The charts: every move's `from` and `to`, and the signed and current chart of every
--    event any of them names, so the re-runs' and the re-fold's own chart locks re-enter.
--
--    A MOVE ARRIVING MEANWHILE. The other moves are read before the chart locks, so a move being
--    applied in another session, uncommitted then, is not among them. If it is older than this
--    one it lost every event to it, and deleting this move's rows without re-running it would
--    leave its events on their signed chart while every other node and a rebuild put them on its
--    `to`. So once the chart locks are held and the rows deleted (the DELETE waits out a move
--    that row-locked one of them, the case of an event not held yet, which no chart lock
--    covers), the set is read again; if it grew, the apply is refused with 40001
--    (serialization_failure). The pull freezes its cursor on that and retries next pass; a
--    withdraw being promoted by db/043's gate 4 has the 40001 recorded in
--    event_deferred.adjudication_error and is retried on gate 4's next pass. Either way the retry
--    finds the newcomer committed and reads it. Loud and self-healing, never silent. A move that
--    arrives after the re-read meets this move's deleted rows (uncommitted) and waits for them,
--    then upserts as on any node.
--
--    DEADLOCKS (#1268). Postgres detects each of these and aborts one side with 40P01, which
--    writes nothing; none is silent:
--      (i)   two withdraws of moves naming overlapping events, each still holding overlay rows:
--            each holds its own move's lock and then wants the other's;
--      (ii)  a withdraw against a peer move being applied: db/091's upsert row-locks an overlay
--            row, then that apply waits on a chart lock this withdraw holds, while this
--            withdraw's DELETE waits on that row lock;
--      (iii) a local follow-up against a peer's follow-up of the same move, through `hlc_state`:
--            the local writer ticks `hlc_state` (node_hlc_tick, a row lock) inside its
--            transaction before it reaches db/094's door and the move's lock; the remote apply
--            takes the move's lock and the charts in its applier, then merges into `hlc_state`
--            last (db/020).
--    A fourth cycle, a local door taking charts before the move's lock against a remote
--    countersign, is closed for a SINGLE follow-up by R7: db/094's door takes the move's lock
--    FIRST, then the charts.
--    A SET of local follow-ups in one transaction (#1302, reattribution_followup_set.rs) takes
--    the next move's lock while it already holds the charts of its earlier moves, so R7's order
--    does not hold across a set. Against a peer's follow-up of one of its later moves being
--    applied, that is the fourth cycle again when the moves share a chart (they usually do),
--    and (iii) otherwise. Two sets, or a set and a single follow-up, that `cairn-node` submits
--    do not stop each other this way: each ticks `hlc_state` before it takes any lock, so the
--    second waits there. The 40P01 writes nothing on the side it stops: if that is the set,
--    none of it is filed; if it is the peer's apply, the pull retries it. Closing this is
--    #1503 (take every move's lock, in id order, before the first follow-up; needs a grant or
--    a definer function).
--    Who retries a 40P01: only the pull loops (they freeze the cursor and retry next pass). The
--    local CLI door does not: the clinician runs it again. db/043's gate 4 records it in
--    event_deferred.adjudication_error as if it were a refusal and retries next pass (#1194).
--
--    Each move re-run is passed as held: identity-plane, which no overlay moves (section 5's note).
CREATE OR REPLACE FUNCTION reattribution_withdraw_apply(e event_log)
RETURNS void LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $$
DECLARE
    v_move    uuid;
    v_address bytea;
    v_held    event_log;
    v_ids     uuid[];  -- the events whose overlay row the move holds
    v_gone    uuid[];  -- the rows the DELETE removed (under every lock)
    v_others  uuid[];  -- every other held, eligible move naming one of them
    v_moves   uuid[];  -- the move and the others
    v_id      uuid;
    v_charts  uuid[];
    v_types   text[];
    v_other   event_log;
BEGIN
    IF e.sealed THEN RETURN; END IF;  -- identity plane is clear; a sealed row is noise (db/025)
    v_move    := (e.body ->> 'reattribution')::uuid;  -- the floor checked it is one
    v_address := cairn_decode_hex_or_raise('reattribution_address',
                     e.body ->> 'reattribution_address', 'reattribution withdraw apply');
    -- Before the row is written or the move read (section 3b): a countersign being applied in
    -- another session is waited for, and then its overlay rows are read committed.
    PERFORM cairn_lock_reattribution(v_move);
    INSERT INTO reattribution_withdrawal
        (event_id, reattribution, reattribution_address, signer_key_id, filed_under)
    VALUES (e.event_id, v_move, v_address, e.signer_key_id, e.patient_id)
    ON CONFLICT (event_id) DO NOTHING;  -- one event, one row: its content never changes

    SELECT * INTO v_held FROM event_log el
     WHERE el.event_id = v_move
       AND el.event_type = 'identity.reattribute.asserted'
       AND el.content_address = v_address
       AND el.patient_id = e.patient_id;  -- filed under the move's `from`, as the rule requires
    IF NOT FOUND OR NOT cairn_replay_eligible(v_held) THEN
        RETURN;
    END IF;
    IF cairn_reattribution_in_effect(v_held) THEN
        RETURN;  -- a `needs` 0 move: the withdrawal counts for nothing (section 4), so no undo
    END IF;
    SELECT array_agg(r.event_id) INTO v_ids FROM event_reattribution r WHERE r.by_event = v_move;
    IF v_ids IS NULL THEN
        RETURN;  -- never in effect here, or every event lost to a newer move: nothing to undo
    END IF;

    v_others := cairn_reattribution_moves_naming(v_move, v_ids);
    FOREACH v_id IN ARRAY coalesce(v_others, '{}') LOOP
        PERFORM cairn_lock_reattribution(v_id);
    END LOOP;
    v_moves := v_move || coalesce(v_others, '{}');

    SELECT array_agg(DISTINCT c ORDER BY c) INTO v_charts FROM (
        SELECT (m.body ->> f)::uuid FROM event_log m, unnest(ARRAY['from', 'to']) f
         WHERE m.event_id = ANY (v_moves)
        UNION SELECT unnest(ARRAY[el.patient_id, (cairn_event_as_projected(el)).patient_id])
                FROM event_log el
               WHERE el.event_id IN (SELECT x::uuid FROM event_log m,
                                            jsonb_array_elements_text(m.body -> 'events') x
                                      WHERE m.event_id = ANY (v_moves))
    ) s(c) WHERE c IS NOT NULL;
    FOREACH v_id IN ARRAY v_charts LOOP
        PERFORM cairn_lock_chart(v_id, true);
    END LOOP;
    SELECT array_agg(DISTINCT el.event_type) INTO v_types
      FROM event_log el WHERE el.event_id = ANY (v_ids) AND cairn_event_type_movable(el.event_type);

    WITH gone AS (DELETE FROM event_reattribution WHERE by_event = v_move RETURNING event_id)
    SELECT array_agg(event_id) INTO v_gone FROM gone;
    IF NOT (coalesce(v_gone, '{}') <@ v_ids
            AND coalesce(cairn_reattribution_moves_naming(v_move, v_ids || coalesce(v_gone, '{}')),
                         '{}') <@ coalesce(v_others, '{}')) THEN
        RAISE EXCEPTION USING ERRCODE = 'serialization_failure', MESSAGE = format(
            'reattribution withdraw: a move naming the same events as move %s arrived while it was being undone; retry the apply',
            v_move);
    END IF;
    FOR v_other IN
        SELECT el.* FROM event_log el
         WHERE el.event_id = ANY (v_others) AND cairn_reattribution_in_effect(el)
         ORDER BY el.hlc_wall, el.hlc_counter, el.node_origin, el.event_id
    LOOP
        PERFORM event_reattribution_apply(v_other);
    END LOOP;
    IF v_types IS NOT NULL THEN
        PERFORM cairn_refold_charts(v_charts, v_types);
    END IF;
END;
$$;
REVOKE EXECUTE ON FUNCTION reattribution_withdraw_apply(event_log) FROM PUBLIC;

INSERT INTO cairn_projection_apply AS r (event_type, apply_fn, projection_tables, run_order, heal_safe)
VALUES ('identity.reattribute-withdraw.asserted', 'reattribution_withdraw_apply',
        ARRAY['reattribution_withdrawal'], 10, TRUE)
ON CONFLICT (event_type, apply_fn) DO UPDATE SET
    projection_tables = EXCLUDED.projection_tables,
    run_order         = EXCLUDED.run_order,
    heal_safe         = EXCLUDED.heal_safe
WHERE (r.projection_tables, r.run_order, r.heal_safe)
      IS DISTINCT FROM (EXCLUDED.projection_tables, EXCLUDED.run_order, EXCLUDED.heal_safe);

COMMIT;
