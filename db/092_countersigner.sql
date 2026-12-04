-- Cairn — the countersigner right (reattribution slice 3; design
-- docs/superpowers/specs/2026-11-30-reattribution-slice-3-countersign-design.md §1, ADR-0119).
--
-- WHY THIS FILE EXISTS. A note filed on the wrong chart moves to the right one with ONE
-- countersignature from a records officer or a senior clinician (ADR-0119 decision 4). The node
-- must know who may give it WITHOUT reading the vault's free-text `role`: a typo there ("Senior
-- clinican") would silently switch the safeguard off, or on for the wrong person. So the right is
-- GRANTED, by a superuser, as an actor_event row — `grant-countersigner` / `withdraw-countersigner`
-- (db/004), keyless with approved_by, exactly the enroller grant's shape (db/063). Who should hold
-- it is site policy; the floor neither knows nor cares what their titles are.
--
-- WHAT IS HERE.
--   * cairn_countersigner_holds(actor): is the latest grant/withdraw row a grant?
--   * cairn_countersigner_standing(key): THE question the countersign door asks — NULL when this
--     key may countersign now, else the reason in words.
--   * two doors, as supervision has (db/072): the window's token door,
--     cairn_vault_set_countersigner (superuser only, signed), and the owner's console door,
--     cairn_countersigner_console_set (approved_by 'console'). Both run ONE body,
--     cairn_countersigner_apply, so they cannot disagree about who may hold the right.
--   * the window's helpers (the prior to sign over, the address, the list of members and who holds
--     the right: the superuser panel's and the countersigner's tray's, #1301) and the console's list.
--
-- THE TRUST BOUNDARY. cairn_window (so any raw-SQL client holding it) reaches the token door. It
-- acts only on a superuser's signature over cairn_vault_countersigner_address, which binds the
-- staff ID, the direction and the family's prior row (`seq`): a token is good for one change of
-- one state, and a replay after the state moved verifies against a different address. The
-- address has its own domain tag, so an enroller-grant token (cairn_vault_grant_address, same
-- fields) can never verify here.

BEGIN;

-- The address a superuser signs to grant or withdraw the right. Same formula as db/063's
-- cairn_vault_grant_address but a different leading tag: 'cairn-vault-countersigner'. p_prior is
-- the seq of the member's latest grant/withdraw-countersigner row, 0 if none
-- (cairn_vault_countersigner_prior). Pure: keeps PUBLIC EXECUTE, as every address function does.
CREATE OR REPLACE FUNCTION cairn_vault_countersigner_address(p_staff_id text, p_grant boolean,
                                                             p_prior bigint)
RETURNS bytea LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$
    SELECT '\x1220'::bytea || sha256(convert_to(
        'cairn-vault-countersigner' || E'\n' || cairn_vault_staff_id(p_staff_id) || E'\n'
        || CASE p_grant WHEN true THEN 'grant' WHEN false THEN 'withdraw' END
        || E'\n' || p_prior::text, 'UTF8'));
$$;

-- An actor's latest grant-countersigner / withdraw-countersigner row: its seq, and whether it is
-- a grant. Ordered (recorded_at, seq) like every registry reader (db/004's note on clocks).
-- Invoker, owner only.
CREATE OR REPLACE FUNCTION cairn_countersigner_latest(p_actor bytea)
RETURNS TABLE(seq bigint, granted boolean) LANGUAGE sql STABLE AS $$
    SELECT e.seq, e.op = 'grant-countersigner' FROM actor_event e
     WHERE e.actor_id = p_actor AND e.op IN ('grant-countersigner', 'withdraw-countersigner')
     ORDER BY e.recorded_at DESC, e.seq DESC LIMIT 1;
$$;

-- Does this actor hold the right NOW? False when there is no row at all. Owner only.
CREATE OR REPLACE FUNCTION cairn_countersigner_holds(p_actor bytea)
RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT COALESCE((SELECT l.granted FROM cairn_countersigner_latest(p_actor) l), false);
$$;

-- May the person signing with this key countersign a move NOW? NULL when they may; otherwise the
-- reason, which the countersign door puts in its refusal. Checked in this order, first match wins:
--   1. the key is not a vault member's CURRENT key (vault_member.signing_key_id) — a stranger, or
--      a key rotated away;
--   2. the key is repudiated (an impostor's, found out) — even if the grant still stands;
--   3. the member is a student (the floor's own word for it, db/072) — their own notes need
--      co-signing, so they countersign nobody's move;
--   4. the member's latest require-cosign / lift-cosign row is require-cosign (db/072): someone
--      under supervision cannot vouch for someone else's;
--   5. the member does not hold the right — and a superuser or an admin never does, whatever the
--      registry says: the doors refuse them as holders, but the restore door replays rows by shape
--      only (db/052), so a grant row on such an actor can still arrive and must confer nothing.
-- Invoker, owner only: the countersign door is a SECURITY DEFINER that calls it.
CREATE OR REPLACE FUNCTION cairn_countersigner_standing(p_signer_key text)
RETURNS text LANGUAGE sql STABLE AS $$
    SELECT CASE
        WHEN m.staff_id IS NULL THEN 'is not an enrolled member'
        WHEN cairn_key_confirmation(p_signer_key) = 'repudiated' THEN 'has a repudiated key'
        WHEN m.role = 'student' THEN 'is a student'
        WHEN COALESCE((SELECT l.op FROM cairn_supervision_latest(m.actor_id, 'require-cosign', NULL) l)
                      = 'require-cosign', false)
            THEN 'is under supervision (their own notes need co-signing)'
        WHEN m.role IN ('superuser', 'admin') OR NOT cairn_countersigner_holds(m.actor_id)
            THEN 'does not hold the countersigner right'
    END
      FROM (SELECT 1) one LEFT JOIN vault_member m ON m.signing_key_id = p_signer_key;
$$;

-- The one body both doors run. p_console true: the owner's console act, approved_by 'console'
-- and no token. Otherwise the superuser p_su_staff must have signed this change's address.
-- In order: the member row is locked (two acts on one person cannot both read the same prior);
-- a superuser or an admin is refused as holder — those roles never sign a clinical act (the
-- vault's purpose map), so they would hold a right nobody can use; the approval is checked
-- against the CURRENT prior; a no-op (granting a grant, withdrawing nothing) is refused.
-- p_door names the caller in every refusal. Owner only.
CREATE OR REPLACE FUNCTION cairn_countersigner_apply(p_staff_id text, p_grant boolean,
                                                     p_su_staff text, p_token bytea,
                                                     p_console boolean, p_door text)
RETURNS void LANGUAGE plpgsql AS $$
DECLARE
    v_staff   text := cairn_vault_staff_id(p_staff_id);
    v_role    text;
    v_actor   bytea;
    v_prior   bigint;
    v_granted boolean;
    v_by      text := 'console';
BEGIN
    IF p_grant IS NULL THEN
        RAISE EXCEPTION '%: say whether to grant or to withdraw', p_door;
    END IF;
    SELECT m.role, m.actor_id INTO v_role, v_actor
      FROM vault_member m WHERE m.staff_id = v_staff FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION '%: % is not an enrolled member', p_door, v_staff;
    END IF;
    IF v_role IN ('superuser', 'admin') THEN
        RAISE EXCEPTION '%: % holds the % role, which never signs a clinical act, so cannot hold the countersigner right',
            p_door, v_staff, v_role;
    END IF;
    SELECT l.seq, l.granted INTO v_prior, v_granted FROM cairn_countersigner_latest(v_actor) l;
    IF NOT p_console THEN
        PERFORM cairn_vault_approver_ok(p_su_staff,
                                        cairn_vault_countersigner_address(v_staff, p_grant,
                                                                          COALESCE(v_prior, 0)),
                                        p_token, false);
        SELECT m.signing_key_id INTO v_by
          FROM vault_member m WHERE m.staff_id = cairn_vault_staff_id(p_su_staff);
    END IF;
    IF COALESCE(v_granted, false) = p_grant THEN
        RAISE EXCEPTION '%: % already % the countersigner right', p_door, v_staff,
            CASE WHEN p_grant THEN 'holds' ELSE 'does not hold' END;
    END IF;
    PERFORM cairn_actor_append(v_actor,
                               CASE WHEN p_grant THEN 'grant-countersigner' ELSE 'withdraw-countersigner' END,
                               NULL, v_by, CASE WHEN p_console THEN NULL ELSE p_token END);
END;
$$;

-- The window's door: grant or withdraw, signed by a superuser.
CREATE OR REPLACE FUNCTION cairn_vault_set_countersigner(p_staff_id text, p_grant boolean,
                                                         p_superuser_staff_id text, p_token bytea)
RETURNS void LANGUAGE sql SECURITY DEFINER SET search_path = public, pg_temp AS $$
    SELECT cairn_countersigner_apply(p_staff_id, p_grant, p_superuser_staff_id, p_token, false,
                                     'cairn_vault_set_countersigner');
$$;

-- The owner's console door (`cairn-node countersigner-set`): the same act approved by 'console',
-- no token. No grant: running it IS the authority, as for cairn_supervision_console_act. It is
-- how a site with no window yet grants the right.
CREATE OR REPLACE FUNCTION cairn_countersigner_console_set(p_staff_id text, p_grant boolean)
RETURNS void LANGUAGE sql SECURITY DEFINER SET search_path = public, pg_temp AS $$
    SELECT cairn_countersigner_apply(p_staff_id, p_grant, NULL, NULL, true,
                                     'cairn_countersigner_console_set');
$$;

-- The p_prior the window signs over (see the address above). The window cannot read actor_event,
-- so it asks this. 0 for no history or no such member.
CREATE OR REPLACE FUNCTION cairn_vault_countersigner_prior(p_staff_id text)
RETURNS bigint LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
    SELECT COALESCE((SELECT l.seq FROM vault_member m, cairn_countersigner_latest(m.actor_id) l
                      WHERE m.staff_id = cairn_vault_staff_id(p_staff_id)), 0);
$$;

-- The console's list (`cairn-node countersigner-list`): every member who may hold the right
-- (everyone but superusers and admins) and whether they hold it now. The window reads it too
-- (the superuser panel and the countersigner's tray, #1301); cairn_agent does not.
CREATE OR REPLACE FUNCTION cairn_countersigner_staff()
RETURNS TABLE(staff_id text, display_name text, role text, holds boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
    SELECT m.staff_id, m.display_name, m.role, cairn_countersigner_holds(m.actor_id)
      FROM vault_member m WHERE m.role NOT IN ('superuser', 'admin') ORDER BY m.staff_id;
$$;

-- Grants. Everything is revoked from PUBLIC but the pure address. The window gets exactly the
-- token door, the prior it signs over and the list (cairn_countersigner_staff); cairn_agent, the
-- advisory-actor role, gets nothing (#1129: each window GRANT is paired with a REVOKE from
-- cairn_agent). The console door and the predicates the countersign door calls are the owner's alone.
REVOKE EXECUTE ON FUNCTION cairn_countersigner_latest(bytea) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_countersigner_holds(bytea) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_countersigner_standing(text) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_countersigner_apply(text, boolean, text, bytea, boolean, text) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_vault_set_countersigner(text, boolean, text, bytea) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_countersigner_console_set(text, boolean) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_vault_countersigner_prior(text) FROM PUBLIC;
REVOKE EXECUTE ON FUNCTION cairn_countersigner_staff() FROM PUBLIC;

GRANT EXECUTE ON FUNCTION cairn_vault_set_countersigner(text, boolean, text, bytea) TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_vault_set_countersigner(text, boolean, text, bytea) FROM cairn_agent; -- #1129
GRANT EXECUTE ON FUNCTION cairn_vault_countersigner_prior(text) TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_vault_countersigner_prior(text) FROM cairn_agent; -- #1129
GRANT EXECUTE ON FUNCTION cairn_countersigner_staff() TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_countersigner_staff() FROM cairn_agent; -- #1129

COMMIT;
