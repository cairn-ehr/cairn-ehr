-- Cairn — the vault's slice-2 doors: enrollers, re-key, judging a key, change of passphrase
-- (GUI sign-in slice 2; design:
-- docs/superpowers/specs/2026-11-01-sign-in-slice-2-rekey-and-local-enrolment-design.md).
--
-- WHY THIS FILE EXISTS. Slice 1 (db/061) let only a superuser enrol, and had no way to give a
-- clinician a new key at all. In a real ED that sends the newcomer back to paper or onto someone
-- else's login (design §1). So:
--   * an ENROLLER — a clinician or admin member a superuser granted the role — may enrol and
--     re-key in person (§5.1–§5.3). What an enroller issues is UNCONFIRMED until a superuser
--     confirms it; it signs meanwhile (unconfirmed never blocks signing by itself, §5.5);
--   * a RE-KEY keeps the person's ACTOR and writes a `rotate-key` row (db/004), so the old key
--     signs nothing new while everything it signed stays theirs (§5.3, §5.6);
--   * a superuser CONFIRMS or REPUDIATES a key (§5.5); repudiation is final for that key;
--   * a member may RESEAL their own key under a new passphrase (§5.4);
--   * after a restore the vault is empty but the registry is not: the re-key door re-creates the
--     member row on the existing actor (§5.8);
--   * a site MAY make the vault stop releasing an unconfirmed key after a set number of days
--     (§5.5, off by default): the console sets it, the window reads the date to warn days ahead.
--
-- THE TRUST BOUNDARY. Every door below is reachable by cairn_window (the window) — so by any
-- raw-SQL client holding it. None may act without a SIGNED approval verified HERE:
--   * the approver rule lives in ONE function, cairn_vault_approver_ok, which every door calls;
--   * each act is signed over its own ADDRESS (a sha2-256 multihash, domain-separated by a
--     leading tag, like db/061's cairn_vault_enrol_address), so a token for one act can never be
--     replayed as another, and a clinician-enroller's key, released for 'enrol', can never be
--     tricked into signing a clinical event (design §5.1);
--   * every approval lands APPEND-ONLY in actor_event (approved_by + approval, db/004), never
--     only on the member row a re-key overwrites — the cascade (§5.5) must know who approved
--     every key there ever was.
--
-- db/061's four promises still hold for everything here: no door returns vault_member.sealed
-- (the reseal address returns a hash built from digests, nothing more); the passphrase never
-- reaches these doors at all (a reseal's passphrase check goes through the counted release
-- door, purpose 'reseal'); refusals never echo a token or a blob; every door is SECURITY
-- DEFINER with `SET search_path = public, pg_temp`, revoked from PUBLIC.
--
-- WHAT LIVES IN db/061 INSTEAD. The release and enrol doors (db/061) call the purpose map, the
-- enroller rule, the approver rule and the 'replaced' notice, so those are defined in db/061,
-- AHEAD of the doors: on any replay (an upgrade from 62 included) a door and everything it calls
-- then change in one transaction, and a concurrent sign-in can never meet a door calling a
-- function not yet defined (db/061 promise 2). The same goes for the expiry: its policy table
-- and the expiry rule (cairn_vault_key_expires_at) are db/061's, because the release door reads
-- them. This file holds the doors only the window and the console call.

BEGIN;

-- The addresses each signed act is bound to. All four follow cairn_vault_enrol_address (db/061):
-- '\x1220' || sha256 of newline-joined fields, the first a domain tag, staff IDs normalised. A
-- NULL field makes the address NULL, which no token verifies against. The window asks these for
-- the bytes to sign; the SQL mirror (db/tests/063) restates each formula.

-- A re-key: this staff ID, holding this role, gets this new key. The role is bound so that,
-- with no member row to check it against (after a restore), a token cannot be spent on another
-- {role, handle} actor of the same staff ID. The key is fresh and single-use (db/004 refuses a key
-- any actor ever held), so the token is good once. The first version took no role: dropped, so no
-- stale 2-argument overload survives a replay.
DROP FUNCTION IF EXISTS cairn_vault_rekey_address(text, text);
CREATE OR REPLACE FUNCTION cairn_vault_rekey_address(p_staff_id text, p_role text, p_new_key text)
RETURNS bytea LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$
    SELECT '\x1220'::bytea || sha256(convert_to(
        'cairn-vault-rekey' || E'\n' || cairn_vault_staff_id(p_staff_id) || E'\n' || p_role
        || E'\n' || p_new_key, 'UTF8'));
$$;

-- A grant or withdrawal of the enroller role. p_prior is the `seq` of the member's latest
-- grant/withdraw row (0 if none; cairn_vault_grant_prior): it binds the token to the state it
-- changes, so a grant token replayed after a withdrawal verifies against a different address.
CREATE OR REPLACE FUNCTION cairn_vault_grant_address(p_staff_id text, p_grant boolean, p_prior bigint)
RETURNS bytea LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$
    SELECT '\x1220'::bytea || sha256(convert_to(
        'cairn-vault-grant' || E'\n' || cairn_vault_staff_id(p_staff_id) || E'\n'
        || CASE p_grant WHEN true THEN 'grant' WHEN false THEN 'withdraw' END
        || E'\n' || p_prior::text, 'UTF8'));
$$;

-- A confirmation or repudiation of one key. Each happens at most once per key (a second confirm
-- or any act after a repudiation is refused), so a replay changes nothing.
CREATE OR REPLACE FUNCTION cairn_vault_judge_address(p_signing_key_id text, p_confirm boolean)
RETURNS bytea LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$
    SELECT '\x1220'::bytea || sha256(convert_to(
        'cairn-vault-judge' || E'\n' || p_signing_key_id || E'\n'
        || CASE p_confirm WHEN true THEN 'confirm' WHEN false THEN 'repudiate' END, 'UTF8'));
$$;

-- A reseal: replace THIS stored blob by THAT one. It binds the digest of the blob being replaced,
-- so a proof is good for one change only. A definer because it reads the stored blob; it returns
-- only the address — a hash over digests — never the blob or its digest on its own. NULL for an
-- unknown staff ID.
CREATE OR REPLACE FUNCTION cairn_vault_reseal_address(p_staff_id text, p_new_sealed bytea)
RETURNS bytea LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
    SELECT '\x1220'::bytea || sha256(convert_to(
        'cairn-vault-reseal' || E'\n' || m.staff_id || E'\n' || encode(sha256(m.sealed), 'hex')
        || E'\n' || encode(sha256(p_new_sealed), 'hex'), 'UTF8'))
      FROM vault_member m WHERE m.staff_id = cairn_vault_staff_id(p_staff_id);
$$;

-- The p_prior the window must sign a grant/withdraw over (see cairn_vault_grant_address). The
-- window cannot read actor_event, so it asks this. 0 for no grant history or no such member.
CREATE OR REPLACE FUNCTION cairn_vault_grant_prior(p_staff_id text)
RETURNS bigint LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
    SELECT COALESCE((SELECT g.seq FROM vault_member m, cairn_vault_latest_grant(m.actor_id) g
                      WHERE m.staff_id = cairn_vault_staff_id(p_staff_id)), 0);
$$;

-- The member row's custody columns, rewritten (a re-key or a reseal). Like db/061's
-- cairn_vault_insert_member, its one job beyond the UPDATE is to re-raise a violated constraint
-- by NAME only: Postgres's own error DETAIL ("Failing row contains (…)") would print the sealed
-- blob. Invoker rights, revoked from PUBLIC.
CREATE OR REPLACE FUNCTION cairn_vault_update_custody(
    p_staff_id text, p_signing_key_id text, p_sealed bytea, p_hint text, p_display_name text,
    p_phone text, p_email text)
RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    UPDATE vault_member m
       SET signing_key_id = p_signing_key_id, sealed = p_sealed, hint = p_hint,
           display_name = p_display_name, contact_phone = p_phone, contact_email = p_email
     WHERE m.staff_id = p_staff_id;
EXCEPTION WHEN check_violation OR not_null_violation OR unique_violation THEN
    RAISE EXCEPTION 'vault update refused: %', SQLERRM;
END;
$$;

-- The shared body of both re-key doors, AFTER the approval was checked: give the person a new key
-- on their EXISTING actor, in one transaction.
--   * With a member row: the role must be the stored one (a re-key never changes the role: that
--     would be another actor); NULL display name / phone / email keep the stored ones; key, blob
--     and hint are replaced; the failure count is reset (success_mark moves up to every attempt
--     consumed so far — the counters are sequences, db/061 promise 4, so they never go back).
--   * With NO member row (after a restore, §5.8): only a superuser or the console (p_confirm)
--     may approve; the actor {role, handle = staff ID} must be in the registry and be a PERSON
--     (kind 'human'); a display name is required, and the table's CHECK requires a contact.
-- Either way a `rotate-key` row carries the new key and the approval (db/004 refuses a revoked or
-- superseded actor and any key ever held before), plus a `confirm` row when p_confirm (approved
-- by a superuser or the console). Invoker rights, revoked from PUBLIC.
CREATE OR REPLACE FUNCTION cairn_vault_install_key(
    p_staff_id text, p_role text, p_display_name text, p_phone text, p_email text,
    p_new_key text, p_sealed bytea, p_hint text,
    p_approved_by text, p_approval bytea, p_confirm boolean, p_enrolled_by text)
RETURNS bytea LANGUAGE plpgsql AS $$
DECLARE
    v_staff    text := cairn_vault_staff_id(p_staff_id);
    v_found    boolean;
    v_role     text;
    v_actor    bytea;
    v_name     text;
    v_phone    text;
    v_email    text;
    v_mark     bigint;
    v_failures bigint;
BEGIN
    SELECT m.role, m.actor_id, m.display_name, m.contact_phone, m.contact_email
      INTO v_role, v_actor, v_name, v_phone, v_email
      FROM vault_member m WHERE m.staff_id = v_staff FOR UPDATE;
    v_found := FOUND;
    IF v_found THEN
        IF v_role IS DISTINCT FROM p_role THEN
            RAISE EXCEPTION 'vault re-key refused: % is enrolled as %, not % — a re-key never changes the role',
                v_staff, v_role, COALESCE(p_role, 'NULL');
        END IF;
    ELSE
        -- Nothing but the {role, handle} shape ties this staff ID to the actor, and a CLI-enrolled
        -- person (enroll.rs) carries the same shape — so only a superuser (or the console; both
        -- confirm at once, hence p_confirm) may take this branch, never an enroller.
        IF NOT p_confirm THEN
            RAISE EXCEPTION 'vault re-key refused: % has no member row (as after a restore) — only a superuser may re-create one on an existing actor; ask a superuser', v_staff;
        END IF;
        IF NULLIF(btrim(p_display_name), '') IS NULL THEN
            RAISE EXCEPTION 'vault re-key refused: % has no member row (as after a restore), so a display name is required to re-create it', v_staff;
        END IF;
        v_actor := cairn_actor_id(jsonb_build_object('role', p_role, 'handle', v_staff));
        IF NOT EXISTS (SELECT 1 FROM actor_event e WHERE e.actor_id = v_actor AND e.op = 'enroll') THEN
            RAISE EXCEPTION 'vault re-key refused: no % actor with the handle % is in the registry — a person never enrolled here needs an enrolment, not a re-key',
                COALESCE(p_role, 'NULL'), v_staff;
        END IF;
        IF NOT EXISTS (SELECT 1 FROM actor_event e WHERE e.actor_id = v_actor AND e.op = 'enroll'
                       AND e.kind = 'human') THEN
            RAISE EXCEPTION 'vault re-key refused: the % actor with the handle % is not a person — only a person''s actor is re-keyed into the vault',
                COALESCE(p_role, 'NULL'), v_staff;
        END IF;
    END IF;

    PERFORM cairn_actor_append(v_actor, 'rotate-key', p_new_key, p_approved_by, p_approval);
    IF p_confirm THEN
        PERFORM cairn_actor_append(v_actor, 'confirm', p_new_key, p_approved_by, p_approval);
    END IF;

    IF NOT v_found THEN
        PERFORM cairn_vault_insert_member(v_staff, p_display_name, p_role, v_actor, p_new_key,
                                          p_sealed, p_hint, p_phone, p_email, p_enrolled_by, NULL);
    ELSE
        PERFORM cairn_vault_update_custody(v_staff, p_new_key, p_sealed, p_hint,
                                           COALESCE(p_display_name, v_name),
                                           COALESCE(p_phone, v_phone), COALESCE(p_email, v_email));
        -- Under the attempt row's lock, as the release door counts (db/061 step 2).
        SELECT a.success_mark INTO v_mark FROM vault_attempt a WHERE a.staff_id = v_staff FOR UPDATE;
        SELECT s.failures INTO v_failures FROM cairn_vault_attempt_state(v_staff) s;
        UPDATE vault_attempt a SET success_mark = v_mark + v_failures WHERE a.staff_id = v_staff;
    END IF;
    RETURN v_actor;
END;
$$;

-- Re-key in person (§5.3, §5.8): approved by a superuser (confirmed at once) or an enroller
-- (unconfirmed). Returns the actor_id — the SAME one the member always had. Refuses any
-- `superuser` target (a locked-out superuser is the console's, cairn_vault_bootstrap_rekey) and,
-- for an enroller, an `admin` target. p_role is checked against the member row when one exists,
-- so the limits apply to the role the person really holds.
-- An enroller also may not re-key a member whose current key a superuser REPUDIATED (#926,
-- ADR-0086): repudiation is a superuser's judgement, and an enroller's fresh key a minute later
-- would undo it (the impostor case). The check runs under the actor lock cairn_vault_judge_key
-- takes (and in cairn_actor_append's key-then-actor order), so a repudiation landing at the same
-- moment is either seen here or refused there as "not the current key". The member ROW is locked
-- before both, as a superuser's re-key locks it (cairn_vault_install_key's FOR UPDATE, then the
-- rotate-key's key and actor locks): taken the other way round, the two deadlock on one person.
CREATE OR REPLACE FUNCTION cairn_vault_rekey(
    p_staff_id text, p_role text, p_display_name text, p_phone text, p_email text,
    p_new_key text, p_sealed bytea, p_hint text, p_approver_staff_id text, p_token bytea)
RETURNS bytea LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
    v_kind  text;
    v_key   text;
    v_actor bytea;
BEGIN
    IF p_role = 'superuser' THEN
        RAISE EXCEPTION 'cairn_vault_rekey: a superuser is re-keyed only at the node''s console (vault-rekey-superuser), never by another member';
    END IF;
    v_kind := cairn_vault_approver_ok(p_approver_staff_id,
                                      cairn_vault_rekey_address(p_staff_id, p_role, p_new_key), p_token, true);
    IF v_kind = 'enroller' AND p_role = 'admin' THEN
        RAISE EXCEPTION 'cairn_vault_rekey: an enroller may not re-key a superuser or an admin — ask a superuser';
    END IF;
    IF v_kind = 'enroller' THEN
        SELECT m.actor_id INTO v_actor FROM vault_member m
         WHERE m.staff_id = cairn_vault_staff_id(p_staff_id) FOR UPDATE;
        IF FOUND THEN
            PERFORM pg_advisory_xact_lock(hashtextextended(p_new_key, 1));
            PERFORM pg_advisory_xact_lock(hashtextextended(encode(v_actor, 'hex'), 0));
            IF cairn_key_confirmation((SELECT m.signing_key_id FROM vault_member m
                                        WHERE m.actor_id = v_actor)) = 'repudiated' THEN
                RAISE EXCEPTION 'cairn_vault_rekey: a superuser repudiated the current key of %, so only a superuser may give them a new one — ask a superuser',
                    cairn_vault_staff_id(p_staff_id);
            END IF;
        END IF;
    END IF;
    SELECT m.signing_key_id INTO v_key
      FROM vault_member m WHERE m.staff_id = cairn_vault_staff_id(p_approver_staff_id);
    RETURN cairn_vault_install_key(p_staff_id, p_role, p_display_name, p_phone, p_email,
                                   p_new_key, p_sealed, p_hint, v_key, p_token,
                                   v_kind = 'superuser', cairn_vault_staff_id(p_approver_staff_id));
END;
$$;

-- Owner only (the node's console): re-key a SUPERUSER with nobody to approve it — the restore
-- case (§5.8: the first superuser back after a disk loss), or a locked-out superuser. The console
-- is the approver ('console', no token) and the key is confirmed at once. No grant: being able
-- to run this IS the authority, as for cairn_vault_bootstrap.
CREATE OR REPLACE FUNCTION cairn_vault_bootstrap_rekey(
    p_staff_id text, p_display_name text, p_new_key text, p_sealed bytea, p_hint text,
    p_phone text, p_email text)
RETURNS bytea LANGUAGE sql SECURITY DEFINER SET search_path = public, pg_temp AS $$
    SELECT cairn_vault_install_key(p_staff_id, 'superuser', p_display_name, p_phone, p_email,
                                   p_new_key, p_sealed, p_hint, 'console', NULL, true, 'console');
$$;

-- Owner only (the node's console): repudiate a SUPERUSER's current key (#926, ADR-0086) — the one
-- judgement the window may not make (cairn_vault_judge_key). Approved by 'console', no token, as
-- cairn_vault_bootstrap_rekey; the remedy afterwards is that same console re-key. Returns the key
-- it repudiated. The actor lock is the one a rotate-key and a judgement take, so a re-key cannot
-- land between reading the current key and the row. No grant: running it IS the authority.
CREATE OR REPLACE FUNCTION cairn_vault_bootstrap_repudiate(p_staff_id text)
RETURNS text LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
    v_staff text  := cairn_vault_staff_id(p_staff_id);
    v_actor bytea := cairn_actor_id(jsonb_build_object('role', 'superuser', 'handle', v_staff));
    v_key   text;
BEGIN
    PERFORM pg_advisory_xact_lock(hashtextextended(encode(v_actor, 'hex'), 0));
    SELECT a.signing_key_id INTO v_key FROM actor_current a WHERE a.actor_id = v_actor;
    IF v_key IS NULL THEN
        RAISE EXCEPTION 'cairn_vault_bootstrap_repudiate: the staff ID % has no current key as a superuser (never enrolled as one, or already repudiated)', v_staff;
    END IF;
    PERFORM cairn_actor_append(v_actor, 'repudiate', v_key, 'console', NULL);
    RETURN v_key;
END;
$$;

-- Grant or withdraw the enroller role (§5.1) — superuser only, signed over the member's CURRENT
-- grant state (cairn_vault_grant_address). The member row is locked first, so two acts on one
-- person cannot both read the same prior state. A superuser cannot hold the grant (they already
-- have every enroller power), and a no-op (granting a grant, withdrawing nothing) is refused.
CREATE OR REPLACE FUNCTION cairn_vault_set_enroller(p_staff_id text, p_grant boolean,
                                                    p_superuser_staff_id text, p_token bytea)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
    v_staff   text := cairn_vault_staff_id(p_staff_id);
    v_role    text;
    v_actor   bytea;
    v_prior   bigint;
    v_granted boolean;
    v_su_key  text;
BEGIN
    SELECT m.role, m.actor_id INTO v_role, v_actor FROM vault_member m WHERE m.staff_id = v_staff FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'cairn_vault_set_enroller: % is not an enrolled member', v_staff;
    END IF;
    IF v_role = 'superuser' THEN
        RAISE EXCEPTION 'cairn_vault_set_enroller: % is a superuser, who already holds every enroller power', v_staff;
    END IF;
    SELECT g.seq, g.granted INTO v_prior, v_granted FROM cairn_vault_latest_grant(v_actor) g;
    PERFORM cairn_vault_approver_ok(p_superuser_staff_id,
                                    cairn_vault_grant_address(v_staff, p_grant, COALESCE(v_prior, 0)),
                                    p_token, false);
    IF COALESCE(v_granted, false) = p_grant THEN
        RAISE EXCEPTION 'cairn_vault_set_enroller: % already % the enroller grant', v_staff,
            CASE WHEN p_grant THEN 'holds' ELSE 'does not hold' END;
    END IF;
    SELECT m.signing_key_id INTO v_su_key
      FROM vault_member m WHERE m.staff_id = cairn_vault_staff_id(p_superuser_staff_id);
    PERFORM cairn_actor_append(v_actor, CASE WHEN p_grant THEN 'grant-enroller' ELSE 'withdraw-enroller' END,
                               NULL, v_su_key, p_token);
END;
$$;

-- Confirm or repudiate one human key (§5.5) — superuser only, and only the key the person signs
-- with NOW. Confirm: only a key awaiting it ('unconfirmed' or 'doubtful'). Repudiate: any current
-- key not already repudiated — a confirmed one included (an impostor found later). Repudiation is
-- FINAL for that key: nothing confirms it again; the remedy is a new re-key.
-- Why "current": the superuser's panel reads its lists once, so a re-key in between leaves a row
-- naming the OLD key; judging it would repudiate the genuine person's rotated-away key and leave
-- the new one (an impostor's, in the case Repudiate exists for) live. No path judges a prior key
-- (#922). Two locks: the key lock (enroll_actor's, same seed) serialises two judgements of one
-- key, so a confirm and a repudiate cannot both read the status first; the actor lock (the one a
-- rotate-key takes, db/004) means a re-key cannot land between the "current" check and the row.
-- A SUPERUSER's key is never repudiated here, their own included (#926, ADR-0086): one stolen
-- superuser key could otherwise strip every other superuser. That is the console's act,
-- cairn_vault_bootstrap_repudiate. (Confirming one is refused anyway: only an unconfirmed or doubtful
-- key is confirmed, and a superuser's key is neither — the vault confirms it as it issues it.)
CREATE OR REPLACE FUNCTION cairn_vault_judge_key(p_signing_key_id text, p_confirm boolean,
                                                 p_superuser_staff_id text, p_token bytea)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
    v_actor  bytea;
    v_role   text;
    v_status text;
    v_su_key text;
BEGIN
    PERFORM cairn_vault_approver_ok(p_superuser_staff_id,
                                    cairn_vault_judge_address(p_signing_key_id, p_confirm), p_token, false);
    PERFORM pg_advisory_xact_lock(hashtextextended(p_signing_key_id, 1));
    SELECT e.actor_id, e.pinned ->> 'role' INTO v_actor, v_role FROM actor_event e
     WHERE e.signing_key_id = p_signing_key_id AND e.op IN ('enroll', 'rotate-key') AND e.kind = 'human'
     LIMIT 1;
    IF v_actor IS NULL THEN
        RAISE EXCEPTION 'cairn_vault_judge_key: no person''s actor holds or held key %', p_signing_key_id;
    END IF;
    IF NOT p_confirm AND v_role = 'superuser' THEN
        RAISE EXCEPTION 'cairn_vault_judge_key: key % is a superuser''s — a superuser''s key is repudiated only at the node''s console (vault-repudiate-superuser-key), never from the window', p_signing_key_id;
    END IF;
    PERFORM pg_advisory_xact_lock(hashtextextended(encode(v_actor, 'hex'), 0));
    v_status := cairn_key_confirmation(p_signing_key_id);
    IF v_status = 'repudiated' THEN
        RAISE EXCEPTION 'cairn_vault_judge_key: key % is repudiated, which is final — the remedy is a new re-key', p_signing_key_id;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM actor_current a WHERE a.signing_key_id = p_signing_key_id) THEN
        RAISE EXCEPTION 'cairn_vault_judge_key: key % is not the current key of its person (rotated away, or the actor retired) — read the lists again', p_signing_key_id;
    END IF;
    IF p_confirm AND v_status NOT IN ('unconfirmed', 'doubtful') THEN
        RAISE EXCEPTION 'cairn_vault_judge_key: key % is %, not awaiting confirmation', p_signing_key_id, v_status;
    END IF;
    SELECT m.signing_key_id INTO v_su_key
      FROM vault_member m WHERE m.staff_id = cairn_vault_staff_id(p_superuser_staff_id);
    PERFORM cairn_actor_append(v_actor, CASE WHEN p_confirm THEN 'confirm' ELSE 'repudiate' END,
                               p_signing_key_id, v_su_key, p_token);
END;
$$;

-- Change my passphrase (§5.4): replace the member's sealed blob (and hint) with one the member
-- sealed themselves. p_proof is the member's OWN attestation over
-- cairn_vault_reseal_address(staff ID, p_new_sealed), checked against their key — so only someone
-- who just had the key released (purpose 'reseal', through the counted door) can make it, and only
-- for this exact change. The key does not change; no registry row is written. NULL p_hint clears
-- the hint (the form always sends what it shows). A caller who seals the WRONG seed only locks
-- themselves out, and the release door's key-id check (vault.rs, release_from_row) catches it.
CREATE OR REPLACE FUNCTION cairn_vault_reseal(p_staff_id text, p_new_sealed bytea, p_hint text,
                                              p_proof bytea)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
    v_staff text := cairn_vault_staff_id(p_staff_id);
    v_key   text;
    v_name  text;
    v_phone text;
    v_email text;
BEGIN
    SELECT m.signing_key_id, m.display_name, m.contact_phone, m.contact_email
      INTO v_key, v_name, v_phone, v_email
      FROM vault_member m WHERE m.staff_id = v_staff FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'cairn_vault_reseal: % is not an enrolled member', v_staff;
    END IF;
    IF cairn_attestation_ok(p_proof, cairn_vault_reseal_address(v_staff, p_new_sealed),
                            decode(v_key, 'hex')) IS NOT TRUE THEN
        RAISE EXCEPTION 'cairn_vault_reseal: the proof is not this member''s own attestation over this exact change';
    END IF;
    PERFORM cairn_vault_update_custody(v_staff, v_key, p_new_sealed, p_hint, v_name, v_phone, v_email);
END;
$$;

-- The superuser's worklist (§5.5): every CURRENT key still unconfirmed or doubtful, who approved
-- it and when. A key whose member row is gone (after a restore) is still listed, by its handle.
CREATE OR REPLACE FUNCTION cairn_vault_unconfirmed()
RETURNS TABLE(staff_id text, display_name text, signing_key_id text, approver_staff_id text,
              approved_at timestamptz, doubtful boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
    SELECT COALESCE(m.staff_id, a.pinned ->> 'handle'), m.display_name, a.signing_key_id,
           (SELECT h.staff_id FROM cairn_vault_key_holder(i.approved_by) h LIMIT 1),
           i.recorded_at, cairn_key_confirmation(a.signing_key_id) = 'doubtful'
      FROM actor_current a
      LEFT JOIN vault_member m ON m.actor_id = a.actor_id
      CROSS JOIN LATERAL (
          SELECT e.approved_by, e.recorded_at FROM actor_event e
           WHERE e.signing_key_id = a.signing_key_id AND e.op IN ('enroll', 'rotate-key')
             AND e.approved_by IS NOT NULL
           ORDER BY e.recorded_at DESC, e.seq DESC LIMIT 1) i
     WHERE cairn_key_confirmation(a.signing_key_id) IN ('unconfirmed', 'doubtful')
     ORDER BY i.recorded_at, 1;
$$;

-- The superuser's grant panel: every member who may hold the grant (everyone but superusers) and
-- whether they hold it NOW — the grant state, not cairn_vault_is_enroller (a granted member whose
-- key awaits confirmation still holds the grant; the panel must not offer to grant it again).
CREATE OR REPLACE FUNCTION cairn_vault_enrollers()
RETURNS TABLE(staff_id text, display_name text, enroller boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
    SELECT m.staff_id, m.display_name,
           COALESCE((SELECT g.granted FROM cairn_vault_latest_grant(m.actor_id) g), false)
      FROM vault_member m WHERE m.role <> 'superuser' ORDER BY m.staff_id;
$$;

-- A member's CURRENT signing key, for the grant panel's Repudiate (§5.5): a superuser must be able
-- to repudiate a key that is no longer waiting — an impostor found after it was confirmed, or an
-- enroller whose approvals should turn doubtful (the cascade). The worklist above lists only keys
-- still waiting, so it cannot reach those. Returns the public key id only, as
-- cairn_vault_unconfirmed already does; NULL for no such member.
CREATE OR REPLACE FUNCTION cairn_vault_member_key(p_staff_id text)
RETURNS text LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
    SELECT m.signing_key_id FROM vault_member m WHERE m.staff_id = cairn_vault_staff_id(p_staff_id);
$$;

-- A member's role, for the re-key form (#925): a re-key never changes the role (see
-- cairn_vault_install_key), so the window files it under the role on record rather than asking
-- the approver to pick one the vault already knows. Any member's, a superuser's included, unlike
-- cairn_vault_enrollers. NULL for no such member (after a restore): only then is the role asked.
CREATE OR REPLACE FUNCTION cairn_vault_member_role(p_staff_id text)
RETURNS text LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
    SELECT m.role FROM vault_member m WHERE m.staff_id = cairn_vault_staff_id(p_staff_id);
$$;

-- Whether a key the window already HOLDS may still sign (#1138 item 1): the release door's two
-- admission checks (db/061: current in actor_current; not past the site's expiry for an unconfirmed
-- key), asked with no passphrase, plus `kind = 'human'` of its own (every vault member is one, so
-- it only narrows). A re-key, a repudiation or an expiry at another terminal leaves a held key in
-- this window's memory; asked on each use, the window wipes it and asks for the passphrase instead
-- of signing what the floor (or, for the expiry, only the release door) would refuse. Reveals only
-- yes or no for a key id.
CREATE OR REPLACE FUNCTION cairn_vault_key_may_sign(p_key text)
RETURNS boolean LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
    SELECT EXISTS (SELECT 1 FROM actor_current a WHERE a.signing_key_id = p_key AND a.kind = 'human')
       AND NOT COALESCE(cairn_vault_key_expires_at(p_key) <= now(), false);
$$;

-- Owner only (the node's console, `cairn-node vault-set-unconfirmed-expiry`): after how many days
-- the vault stops releasing an unconfirmed key (§5.5), or NULL for no expiry — the reference
-- default. Hard policy, the site's to choose; Cairn ships the mechanism (principle 9). No grant:
-- being able to run this IS the authority, as for cairn_vault_set_terminal_phc. The table's CHECK
-- bounds it too; this says it in words first.
CREATE OR REPLACE FUNCTION cairn_vault_set_unconfirmed_expiry(p_days int)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
BEGIN
    IF p_days NOT BETWEEN 1 AND 36500 THEN
        RAISE EXCEPTION 'cairn_vault_set_unconfirmed_expiry: the limit must be at least one day and at most 36500 days; NULL means no expiry';
    END IF;
    INSERT INTO vault_policy (singleton, unconfirmed_expiry_days) VALUES (true, p_days)
    ON CONFLICT (singleton) DO UPDATE SET unconfirmed_expiry_days = EXCLUDED.unconfirmed_expiry_days;
END;
$$;

-- When this member's signing stops because their key is still unconfirmed (§5.5), or NULL when
-- it never will (no limit set, or the key is confirmed — db/061's cairn_vault_key_expires_at).
-- The window asks when a staff ID is typed (and after an act signed with a held key, none typed),
-- to warn days ahead: never a surprise at the moment of signing. Reveals one date per staff ID,
-- as cairn_vault_replaced_notice does.
CREATE OR REPLACE FUNCTION cairn_vault_unconfirmed_expires_at(p_staff_id text)
RETURNS timestamptz LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
    SELECT cairn_vault_key_expires_at(m.signing_key_id)
      FROM vault_member m WHERE m.staff_id = cairn_vault_staff_id(p_staff_id);
$$;

-- Grants. Every definer and internal helper is first revoked from PUBLIC; the window (cairn_window,
-- db/062) gets exactly the doors it calls, and cairn_agent, the advisory-actor role, none of them
-- (#1129; each GRANT is paired with a REVOKE for a node built before then). The pure address and
-- purpose functions keep PUBLIC EXECUTE, as cairn_vault_enrol_address does: they read nothing.
-- cairn_vault_bootstrap_rekey, cairn_vault_bootstrap_repudiate and
-- cairn_vault_set_unconfirmed_expiry have NO grant: the console's alone.
REVOKE EXECUTE ON FUNCTION cairn_vault_reseal_address(text, bytea) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_vault_grant_prior(text) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_vault_update_custody(text, text, bytea, text, text, text, text) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_vault_install_key(text, text, text, text, text, text, bytea, text, text, bytea, boolean, text) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_vault_rekey(text, text, text, text, text, text, bytea, text, text, bytea) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_vault_bootstrap_rekey(text, text, text, bytea, text, text, text) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_vault_bootstrap_repudiate(text) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_vault_set_enroller(text, boolean, text, bytea) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_vault_judge_key(text, boolean, text, bytea) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_vault_reseal(text, bytea, text, bytea) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_vault_unconfirmed() FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_vault_enrollers() FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_vault_member_key(text) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_vault_member_role(text) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_vault_key_may_sign(text) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_vault_set_unconfirmed_expiry(int) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_vault_unconfirmed_expires_at(text) FROM PUBLIC;

GRANT EXECUTE ON FUNCTION cairn_vault_reseal_address(text, bytea) TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_vault_reseal_address(text, bytea) FROM cairn_agent; -- #1129
GRANT EXECUTE ON FUNCTION cairn_vault_grant_prior(text) TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_vault_grant_prior(text) FROM cairn_agent; -- #1129
GRANT EXECUTE ON FUNCTION cairn_vault_rekey(text, text, text, text, text, text, bytea, text, text, bytea) TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_vault_rekey(text, text, text, text, text, text, bytea, text, text, bytea) FROM cairn_agent; -- #1129
GRANT EXECUTE ON FUNCTION cairn_vault_set_enroller(text, boolean, text, bytea) TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_vault_set_enroller(text, boolean, text, bytea) FROM cairn_agent; -- #1129
GRANT EXECUTE ON FUNCTION cairn_vault_judge_key(text, boolean, text, bytea) TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_vault_judge_key(text, boolean, text, bytea) FROM cairn_agent; -- #1129
GRANT EXECUTE ON FUNCTION cairn_vault_reseal(text, bytea, text, bytea) TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_vault_reseal(text, bytea, text, bytea) FROM cairn_agent; -- #1129
GRANT EXECUTE ON FUNCTION cairn_vault_unconfirmed() TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_vault_unconfirmed() FROM cairn_agent; -- #1129
GRANT EXECUTE ON FUNCTION cairn_vault_enrollers() TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_vault_enrollers() FROM cairn_agent; -- #1129
GRANT EXECUTE ON FUNCTION cairn_vault_member_key(text) TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_vault_member_key(text) FROM cairn_agent; -- #1129
GRANT EXECUTE ON FUNCTION cairn_vault_member_role(text) TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_vault_member_role(text) FROM cairn_agent; -- #1129
GRANT EXECUTE ON FUNCTION cairn_vault_key_may_sign(text) TO cairn_window;
GRANT EXECUTE ON FUNCTION cairn_vault_unconfirmed_expires_at(text) TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_vault_unconfirmed_expires_at(text) FROM cairn_agent; -- #1129

COMMIT;
