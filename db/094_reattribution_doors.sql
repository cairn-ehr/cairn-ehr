-- db/094_reattribution_doors.sql
-- Cairn — §5.5 reattribution, slice 3: this node's own doors for a move's tier and its
-- follow-ups (#1219; ADR-0118/0119; design
-- docs/superpowers/specs/2026-11-30-reattribution-slice-3-countersign-design.md §2, §3, §7).
--
-- What this adds:
--   1. the tier: whether a move needs a countersignature, and why, in a clinician's words
--      (`cairn_reattribution_needs`), with its Tier-3 test (`cairn_reattribution_tier3`, which the
--      pending read asks too). The move door (db/091 section 5) refuses a move stating fewer
--      countersignatures than this computes; the CLI reads it before signing, and the window will
--      (slice 5), which is why it is granted to `cairn_window`;
--   2. the LOCAL door for a countersign or a withdraw (`cairn_check_reattribution_followup_local`),
--      called from db/093's structural floor when the event is this node's own. A peer's
--      follow-up never reaches it: it is admitted as stated (ADR-0061 decision 3).
--   3. the read of the moves waiting for a countersignature (`cairn_reattribution_pending`):
--      the countersigner's tray, and the data slice 5 draws "under review" from on both charts.
--
-- The appliers (db/091, db/093) read only events held and their tables (and the actor registry,
-- through the different-actor test, #1267). THESE doors may read
-- time-varying state (a key's repudiation, the capability now, the clock): they judge an act
-- being made, once, here; they never decide whether a held move is in effect.
--
-- Every statement is idempotent: the loader replays this file on every schema change.

BEGIN;

-- 1a. The Tier-3 conditions (ADR-0118 decision 9), each in the words the mover is told: the move
--     crosses the line between a training chart and a real one (ADR-0115), a dispute is open on
--     either chart, or the basis is identity theft. The ONE list: the tier test below and
--     cairn_reattribution_needs both read it. Empty when the move is not Tier 3.
CREATE OR REPLACE FUNCTION cairn_reattribution_tier3_reasons(p_from uuid, p_to uuid, p_basis text)
RETURNS text[] LANGUAGE sql STABLE
SET search_path = public, pg_temp
AS $$
    SELECT array_remove(ARRAY[
        CASE WHEN cairn_chart_synthetic(p_from) IS DISTINCT FROM cairn_chart_synthetic(p_to)
             THEN 'the move crosses the line between a training chart and a real one' END,
        CASE WHEN EXISTS (SELECT 1 FROM chart_dispute d
                           WHERE d.subject IN (p_from, p_to) AND d.state = 'open')
             THEN 'a dispute is open on one of the charts' END,
        CASE WHEN p_basis IS NOT DISTINCT FROM 'identity-theft'
             THEN 'the basis is identity theft' END], NULL)
$$;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_tier3_reasons(uuid, uuid, text) FROM PUBLIC;
-- The countersigner's tray (slice 5b-1, #1301) reads the reasons, in these words, to show why a
-- waiting move needs particular care. Invoker's rights: it reads only what the window may read.
GRANT EXECUTE ON FUNCTION cairn_reattribution_tier3_reasons(uuid, uuid, text) TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_tier3_reasons(uuid, uuid, text) FROM cairn_agent; -- #1129

-- 1b. Is a move between these charts, on this basis, Tier 3? SECURITY DEFINER from before the
--     window held EXECUTE on the reasons list; it no longer needs to be (the window now holds that
--     grant, 1a, and the pending read below asks this through its own definer), and is kept as it
--     was.
CREATE OR REPLACE FUNCTION cairn_reattribution_tier3(p_from uuid, p_to uuid, p_basis text)
RETURNS boolean LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
    SELECT cardinality(cairn_reattribution_tier3_reasons(p_from, p_to, p_basis)) > 0
$$;

-- 1c. What a move of `p_ids` from `p_from` to `p_to`, signed by `b`'s signer on `b`'s basis,
--     needs: {"needs": 0|1, "tier3": bool, "reasons": [text]}. `needs` is 1 when any reason
--     stands (ADR-0119: at most one countersignature, the two-person rule). The reasons, in
--     order: each event not signed or vouched for by the mover, by a key not since repudiated
--     (ADR-0093: such a signature counts as unsigned); each event recorded before the window
--     (db/091 section 5 says why `recorded_at` against the clock); each standing given dose
--     (db/096 section 4: a second person agrees the patient who received it is the
--     destination's, as the move states); then the Tier-3 reasons.
--     An event not held here is skipped: the move door refuses it by name before asking this.
--
--     "Vouched for" is Rulings R11 and R12: a vouch counts only when it is `attested` AND the part carries
--     no other human's signature. A colleague's sign-off of a part someone else signed is a SECOND
--     signature (`co-signed`, or `attested`, which db/071 admits from a raw client: ADR-0092
--     not-guaranteed (g)); counting it would let one person co-sign a note, then move it alone. A
--     part whose other-human signer was since repudiated stays another's here (fail closed: needs
--     1). A colleague's `attested` sign-off of a part that went in UNSIGNED still counts: #1271.
--     This is the ONE definition: db/091's move door and the CLI read it through this function.
--
--     STABLE, but it reads clock_timestamp(): for doors and window reads only, never an applier
--     or an index.
--     SECURITY DEFINER: the window will ask it before signing (slice 5), and the reads it needs
--     (actor_event, whole event_log rows) are not the window's. It returns only words about events
--     and charts the caller names. With a signer key of the caller's choosing it answers, for any
--     event id the caller knows, "signed or vouched for by key K", "older than 24 hours", "records
--     a dose as given (not struck)" and "a dispute open": accepted, because event ids are v7 uuids
--     (random bits a caller cannot feasibly guess) and the caller is an authenticated window.
CREATE OR REPLACE FUNCTION cairn_reattribution_needs(b jsonb, p_from uuid, p_to uuid, p_ids uuid[])
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
    v_mover   text   := b ->> 'signer_key_id';
    v_basis   text   := b -> 'payload' ->> 'basis';
    v_reasons text[] := '{}';
    v_id      uuid;
    v_ev      event_log;
BEGIN
    FOREACH v_id IN ARRAY p_ids LOOP
        SELECT * INTO v_ev FROM event_log el WHERE el.event_id = v_id;
        CONTINUE WHEN NOT FOUND;
        IF NOT (
            (cairn_note_keys_share_actor(v_ev.signer_key_id, v_mover)
             AND cairn_key_confirmation(v_ev.signer_key_id) IS DISTINCT FROM 'repudiated')
            OR EXISTS (SELECT 1 FROM clinical_note_attestation a
                        WHERE a.target = v_id
                          AND a.target_address = v_ev.content_address  -- it names THIS version (ADR-0092)
                          AND a.role = 'attested'                        -- Rulings R11 and R12
                          AND NOT (cairn_note_key_is_human(v_ev.signer_key_id)  -- no other human
                                   AND NOT cairn_note_keys_share_actor(v_ev.signer_key_id, v_mover))
                          AND cairn_note_keys_share_actor(a.signer_key_id, v_mover)
                          AND cairn_key_confirmation(a.signer_key_id) IS DISTINCT FROM 'repudiated')
        ) THEN
            v_reasons := v_reasons
                || format('event %s was not signed or vouched for by the mover', v_id);
        END IF;
        IF v_ev.recorded_at
           < clock_timestamp() - make_interval(secs => cairn_reattribution_window_ms() / 1000.0) THEN
            v_reasons := v_reasons || format('event %s was recorded more than %s hours ago',
                                             v_id, cairn_reattribution_window_ms() / 3600000);
        END IF;
        IF cairn_medication_given_standing(v_id) THEN
            v_reasons := v_reasons || format('event %s records a dose as given', v_id);
        END IF;
    END LOOP;
    v_reasons := v_reasons || cairn_reattribution_tier3_reasons(p_from, p_to, v_basis);
    RETURN jsonb_build_object(
        'needs',   CASE WHEN cardinality(v_reasons) > 0 THEN 1 ELSE 0 END,
        'tier3',   cairn_reattribution_tier3(p_from, p_to, v_basis),
        'reasons', to_jsonb(v_reasons));
END;
$$;

-- The window (the CLI, and slice 5's screen) reads both; cairn_agent, the advisory-actor role,
-- gets neither (#1129: each window GRANT is paired with a REVOKE from cairn_agent).
REVOKE EXECUTE ON FUNCTION cairn_reattribution_tier3(uuid, uuid, text) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_needs(jsonb, uuid, uuid, uuid[]) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION cairn_reattribution_tier3(uuid, uuid, text) TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_tier3(uuid, uuid, text) FROM cairn_agent; -- #1129
GRANT EXECUTE ON FUNCTION cairn_reattribution_needs(jsonb, uuid, uuid, uuid[]) TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_needs(jsonb, uuid, uuid, uuid[]) FROM cairn_agent; -- #1129

-- 2. The LOCAL door for a countersign or a withdraw of a move (design §3 and §7). Each failing
--    condition is its own refusal, in words a clinician can act on.
--
--    LOCKS (Ruling R7: every path takes move locks before chart locks). The move's lock FIRST
--    (db/093 section 3b), so a peer's countersign or withdraw of the same move being applied in
--    another session is waited for and then read committed; then the move's row, to learn its
--    charts (safe before the chart locks: a held event never changes); then both charts
--    EXCLUSIVE, lower uuid first, as the move door takes them. Only then is anything judged.
--    The follow-up is exempt from db/005's SHARED chart lock for this reason.
--    A SET of follow-ups in one transaction (#1302) asks for the next move's lock while it
--    holds both charts of the earlier ones, so R7's order does not hold across a set. Every
--    follow-up `cairn-node` submits first ticks `hlc_state`, so those do not stop each other
--    this way; a set and a peer's follow-up being applied can, and the database then stops
--    either one (40P01). See db/093's DEADLOCKS note; closing it is #1503.
--
--    Who may sign (the two-person rule, ADR-0119; cairn_countersigner_standing, db/092, holds
--    the capability, not a student, not under `require-cosign`, an enrolled member, key not
--    repudiated; submit_event already requires the signer's key to be current):
--      * a countersign: a holder in good standing who is a different ACTOR from the mover;
--      * a withdraw: the mover, or a holder in good standing (the decline, signed by who refused).
--    The signer is the one responsibility-bearing contributor: db/093's structural floor, which
--    runs before this, already refuses anything else.
--    "Different actor" means a different ROLE-ACTOR (vault_member has one row per role-actor,
--    db/061): a person enrolled under two clinical role-actors, holding the capability on one,
--    passes as a second person when countersigning their own move. Superusers and admins are
--    already refused by the standing. Not guaranteed until #168 makes the person first-class (the
--    residual db/072 names for supervision).
--
--    Stale, grown, an empty statement, a name the move door refuses (db/091 section 5a), a
--    medication line's rules (db/096 section 5) and a mover no longer good refuse a COUNTERSIGN
--    only: they are reasons the move must not take effect here. A withdraw refused for them
--    would leave the move pending for good, and the one-pending rule (db/091 section 5(e))
--    would then refuse every new move of that statement.
CREATE OR REPLACE FUNCTION cairn_check_reattribution_followup_local(b jsonb)
RETURNS void LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $$
DECLARE
    p          jsonb   := b -> 'payload';
    v_cs       boolean := b ->> 'event_type' = 'identity.reattribute-countersign.asserted';
    v_label    text    := CASE WHEN b ->> 'event_type' = 'identity.reattribute-countersign.asserted'
                               THEN 'reattribution countersign' ELSE 'reattribution withdraw' END;
    v_signer   text    := b ->> 'signer_key_id';
    v_move     uuid    := (p ->> 'reattribution')::uuid;  -- db/093's floor checked it is one
    m          event_log;
    v_from     uuid;
    v_to       uuid;
    v_state    text;
    v_is_mover boolean;
    v_standing text;
    v_ids      uuid[];
    v_id       uuid;
    v_ev       event_log;
    v_type     text;     -- v_ids[1]'s event type, for (4)'s refusal
    v_refusal  text;
    v_chart    uuid;
    v_whole    uuid[];
BEGIN
    -- (0) Locks: the move, its row, both charts (above).
    PERFORM cairn_lock_reattribution(v_move);
    -- A sealed row of this type is noise no floor has read (db/020 admits one unread), so it is
    -- not a move this node holds.
    SELECT * INTO m FROM event_log el
     WHERE el.event_id = v_move AND el.event_type = 'identity.reattribute.asserted'
       AND NOT el.sealed;
    IF NOT FOUND THEN
        RAISE EXCEPTION '%: move % is not held on this node', v_label, v_move;
    END IF;
    -- A deferred move has not passed this node's floor: its body is unchecked (so nothing below
    -- may cast it), the tray does not list it, and no applier acts on it until db/043's gate 4
    -- promotes it. A countersign recorded now would be judged against today's chart and take
    -- effect at some later promotion, with nothing re-checking that the statement has not moved
    -- or grown meanwhile. A withdraw loses nothing by waiting: a deferred move is not in effect.
    IF NOT cairn_replay_eligible(m) THEN
        RAISE EXCEPTION '%: move % has not been accepted on this node yet (it is deferred); try again once it has',
            v_label, v_move;
    END IF;
    v_from := (m.body ->> 'from')::uuid;
    v_to   := (m.body ->> 'to')::uuid;
    PERFORM cairn_lock_chart(LEAST(v_from, v_to), true);
    PERFORM cairn_lock_chart(GREATEST(v_from, v_to), true);

    -- (1) It names THIS version of the move, and is filed where the move is (the rule, db/093
    --     section 4, counts a follow-up filed anywhere else for nothing).
    IF encode(m.content_address, 'hex') IS DISTINCT FROM p ->> 'reattribution_address' THEN
        RAISE EXCEPTION '%: the address does not match move %; it names another version of the move',
            v_label, v_move;
    END IF;
    IF (b ->> 'patient_id')::uuid IS DISTINCT FROM m.patient_id THEN
        RAISE EXCEPTION '%: it must be filed under chart %, where move % is filed',
            v_label, m.patient_id, v_move;
    END IF;

    -- (2) The move waits for a countersignature, and still waits: not countersigned, not withdrawn.
    IF m.body ->> 'needs' IS DISTINCT FROM '1' THEN
        RAISE EXCEPTION '%: move % does not wait for a countersignature (needs 0)%', v_label, v_move,
            CASE WHEN v_cs THEN '' ELSE '; a move in effect is reversed by another move, never withdrawn' END;
    END IF;
    v_state := cairn_reattribution_pending_state(m);  -- db/093 section 4: THE rule
    IF v_state = 'countersigned' THEN
        RAISE EXCEPTION '%: move % has already been countersigned%', v_label, v_move,
            CASE WHEN v_cs THEN '' ELSE '; a move in effect is reversed by another move, never withdrawn' END;
    END IF;
    IF v_state = 'withdrawn' THEN
        RAISE EXCEPTION '%: move % has already been withdrawn', v_label, v_move;
    END IF;

    IF v_cs THEN
        SELECT array_agg(x::uuid ORDER BY i) INTO v_ids
          FROM jsonb_array_elements_text(m.body -> 'events') WITH ORDINALITY t(x, i);

        -- (3) Nothing has moved since: every named event still reads under the move's `from`.
        FOREACH v_id IN ARRAY v_ids LOOP
            SELECT * INTO v_ev FROM event_log el WHERE el.event_id = v_id;
            IF NOT FOUND THEN
                RAISE EXCEPTION '%: move % is stale: event % is not held on this node; withdraw it and file a new move',
                    v_label, v_move, v_id;
            END IF;
            v_chart := cairn_effective_chart(v_ev);
            v_type  := COALESCE(v_type, v_ev.event_type);  -- the first iteration is v_ids[1]
            IF v_chart IS DISTINCT FROM v_from THEN
                RAISE EXCEPTION '%: move % is stale: event % now reads under chart %, not %; withdraw it and file a new move',
                    v_label, v_move, v_id, v_chart, v_from;
            END IF;
            -- Reading under `from` is not enough. A later move may have taken the event away and
            -- another brought it back: the overlay row is then held by a move newer than this
            -- one, and this move's own, older HLC would lose db/091's upsert. The countersign
            -- would be recorded, the move would read 'countersigned', and nothing would move.
            IF EXISTS (SELECT 1 FROM event_reattribution r
                        WHERE r.event_id = v_id AND r.by_event <> v_move
                          AND NOT cairn_hlc_overlay_wins(
                                  m.hlc_wall, m.hlc_counter, m.node_origin, m.content_address,
                                  r.by_hlc_wall, r.by_hlc_counter, r.by_origin, r.by_address)) THEN
                RAISE EXCEPTION '%: move % is stale: a later move has since moved event %; withdraw it and file a new move',
                    v_label, v_move, v_id;
            END IF;
            -- A callsign, or a name struck as false on `from` since the move was filed: the move
            -- door's own test (db/091 section 5a), run again, as the move takes effect only now.
            v_refusal := cairn_reattribution_name_refusal(v_from, v_ev.event_type, v_ev.body);
            IF v_refusal IS NOT NULL THEN
                RAISE EXCEPTION '%: %', v_label, v_refusal;
            END IF;
        END LOOP;

        -- (4) Nothing is left out: the whole statement the move's first event belongs to now
        --     (cairn_statement_of, db/095, as the move door reads it) is still the named set.
        --     An EMPTY statement is not stale: this node cannot read the event (or what it hangs
        --     off), or this build does not move its type, and the move may be valid on a node that
        --     can. So it gets its own refusal, with no advice to withdraw (a withdraw would cancel
        --     it fleet-wide). The first set refusal covers two cases in one true sentence: the
        --     statement GREW since the move was filed (an addendum, vouch, correction, de-label or
        --     withdrawal added while it waited, which would be left behind on `from`, pointing at a
        --     statement on `to`), or a peer's move, admitted as stated, NEVER NAMED the whole
        --     statement. The remedy is the same.
        v_whole := cairn_statement_of(v_ids[1]);
        IF cardinality(v_whole) = 0 THEN
            RAISE EXCEPTION '%: move % names event % (type %), which cannot be moved in this build, or it or the statement it belongs to cannot be read on this node; it cannot be countersigned here',
                v_label, v_move, v_ids[1], v_type;
        END IF;
        SELECT x INTO v_id FROM unnest(v_whole) x WHERE x <> ALL (v_ids) ORDER BY x LIMIT 1;
        IF FOUND THEN
            RAISE EXCEPTION '%: move % leaves out event %, which belongs to the same statement now (added since, or never named); withdraw the move and file a new one',
                v_label, v_move, v_id;
        END IF;
        SELECT x INTO v_id FROM unnest(v_ids) x WHERE x <> ALL (v_whole) ORDER BY x LIMIT 1;
        IF FOUND THEN
            RAISE EXCEPTION '%: move % is stale: event % is not part of the statement it names now (or cannot be read on this node); withdraw it and file a new move',
                v_label, v_move, v_id;
        END IF;
        -- A medication line reconciled since the move was filed, or a peer's move admitted as
        -- stated: the move door's own rules (db/096 section 5), run again on the whole statement
        -- (4) just confirmed, as the move takes effect only now. (A dose given or struck since is a
        -- new event of the line: (4) refused it above, as left out.) The medication refusal ends
        -- saying what the holder cannot do, with no advice to withdraw: the move may be valid on
        -- another node, and a line reconciled since can be separated and then countersigned.
        -- The move door's open-addition rule (db/070) is run again too: an addendum draft begun
        -- while the move waited. Its move-door sentence ("it can be moved once ... signed") would
        -- be false of a waiting move, so it has its own (#1294), which carries its own advice and
        -- no "cannot be countersigned" tail.
        v_refusal := cairn_reattribution_medication_refusal(v_ids, m.body);
        IF v_refusal IS NOT NULL THEN
            RAISE EXCEPTION '%: %; it cannot be countersigned here as it stands', v_label, v_refusal;
        END IF;
        v_refusal := cairn_reattribution_open_addition_countersign_refusal(v_ids);
        IF v_refusal IS NOT NULL THEN
            RAISE EXCEPTION '%: %', v_label, v_refusal;
        END IF;

        -- (5) The mover is still good: their key not repudiated (the impostor case), and their
        --     enrolment not revoked. actor_key_vouches (db/004) is "this key still vouches for
        --     what it signed": a key of an actor never revoked, itself never repudiated.
        IF cairn_key_confirmation(m.signer_key_id) = 'repudiated'
           OR NOT EXISTS (SELECT 1 FROM actor_key_vouches v WHERE v.signing_key_id = m.signer_key_id) THEN
            RAISE EXCEPTION '%: the mover''s key has been repudiated or their enrolment revoked since move %, so it cannot be countersigned; a countersigner can withdraw it',
                v_label, v_move;
        END IF;
    END IF;

    -- (6) Who signs (above).
    v_is_mover := NOT cairn_reattribution_by_other_actor(v_signer, m.signer_key_id);  -- db/093: the one test
    v_standing := cairn_countersigner_standing(v_signer);
    IF v_cs AND v_is_mover THEN
        RAISE EXCEPTION '%: the mover cannot countersign their own move; a second person must agree',
            v_label;
    END IF;
    IF v_cs AND v_standing IS NOT NULL THEN
        RAISE EXCEPTION '%: the countersigner %', v_label, v_standing;
    END IF;
    IF NOT v_cs AND NOT v_is_mover AND v_standing IS NOT NULL THEN
        RAISE EXCEPTION '%: only the mover or a countersigner may withdraw move %, and the signer %',
            v_label, v_move, v_standing;
    END IF;
END;
$$;
REVOKE EXECUTE ON FUNCTION cairn_check_reattribution_followup_local(jsonb) FROM PUBLIC;

-- 3. The moves waiting for a countersignature (design §5): every held, replay-eligible move that
--    db/093's ONE rule calls 'pending' (it states `needs` 1, and neither a countersign nor a
--    withdrawal counts for it), touching `p_chart` as its `from` or its `to`, or node-wide when
--    `p_chart` is NULL. Node-wide it is the countersigner's tray and §5.5's Tier-3 adjudication
--    queue, so Tier 3 sorts first, then oldest first (then by id, so the order is total).
--
--    Neither definition is restated: "pending" is cairn_reattribution_pending_state and "Tier 3"
--    is cairn_reattribution_tier3 (section 1b), asked on read from the move's own charts and
--    basis, so a dispute opened while the move waits raises it in the queue.
--    Replay-eligible because a deferred move is not acted on (a rebuild skips it, and so does the
--    countersign's applier, db/093 section 5): a countersign could not release it, so it is not
--    shown as waiting for one.
--
--    SEVERAL PER STATEMENT. The one-pending rule (db/091 section 5(e)) is this node's door's only:
--    a peer's pending move of the same statement is admitted as stated (ADR-0061 decision 3), so
--    every pending move is listed.
--
--    `mover_key` is the move's signer key; the window names the person (slice 5). The charts
--    are uuids only. STABLE, reads only events held and their tables (and the dispute table,
--    through the tier test). SECURITY DEFINER: the rule reads the follow-up tables, which the
--    window cannot; it returns only what the moves themselves say, in the clear (identity plane).
CREATE OR REPLACE FUNCTION cairn_reattribution_pending(p_chart uuid DEFAULT NULL)
RETURNS TABLE(move uuid, from_chart uuid, to_chart uuid, mover_key text, recorded_at timestamptz,
              basis text, reason text, events uuid[], tier3 boolean)
LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
    SELECT q.* FROM (
        SELECT m.event_id, (m.body ->> 'from')::uuid, (m.body ->> 'to')::uuid, m.signer_key_id,
               m.recorded_at, m.body ->> 'basis', m.body ->> 'reason',
               ARRAY(SELECT x::uuid FROM jsonb_array_elements_text(m.body -> 'events')
                                         WITH ORDINALITY t(x, i) ORDER BY i),
               cairn_reattribution_tier3((m.body ->> 'from')::uuid, (m.body ->> 'to')::uuid,
                                         m.body ->> 'basis')
          FROM event_log m
         WHERE m.event_type = 'identity.reattribute.asserted'
           AND NOT m.sealed  -- no floor read a sealed row (db/020): it is not a move to list
           AND cairn_replay_eligible(m)
           AND cairn_reattribution_pending_state(m) = 'pending'
    ) q(move, from_chart, to_chart, mover_key, recorded_at, basis, reason, events, tier3)
     WHERE p_chart IS NULL OR p_chart IN (q.from_chart, q.to_chart)
     ORDER BY q.tier3 DESC, q.recorded_at, q.move
$$;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_pending(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION cairn_reattribution_pending(uuid) TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_pending(uuid) FROM cairn_agent; -- #1129

COMMIT;
