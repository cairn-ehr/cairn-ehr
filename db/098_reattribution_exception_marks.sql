-- db/098_reattribution_exception_marks.sql
-- Cairn — §5.5 reattribution, slice 5b-2: what the charts' readers see of a move the rule does
-- not call in effect, that someone acted on all the same (#1305, #1270; ADR-0124; design
-- docs/superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md, "Design — 5b-2",
-- section 1(c)).
--
-- What this file adds:
--   `cairn_reattribution_exception_marks`: per move, the marks db/097's read does not give (a
--   move that was declined, or countersigned and then withdrawn), callable by the window's
--   role. crates/cairn-node/src/reattribution_exception_marks.rs reads it for the notes pane.
--
-- Why a new file: it is a door the window calls, and a door the window calls lands in a new file
-- (CONTRIBUTING's migration checklist; the reason is ADR-0111 decision 2), so the window floor
-- can be raised to the generation that brought it (98). Why not db/097's read: that one answers
-- a per-event question (where does each event read now, and which move took it there); this one
-- a per-move one (which moves were acted on although they never took effect, or no longer do).
-- A window at or above the floor calls it as it is here, so its kinds and every released key are
-- final: a key may be added (the objects are jsonb for that), and any other change is a new
-- function, never an edit of this one.
--
-- Every statement is idempotent: the loader replays this file on every schema change.

BEGIN;

-- The exception marks of the charts `p_charts` (one person's record, as the notes pane shows
-- it), one jsonb object per (move, kind), ordered by the move's `recorded_at`, then `move`.
--
-- A CANDIDATE is a held, clear (not sealed), replay-eligible move with exactly one of its `from`
-- and `to` in p_charts (db/097's guarded casts: a chart that is not a uuid crosses nothing),
-- that db/093's rule calls 'withdrawn' (so it states `needs` other than 0) and that is NOT in
-- effect here uncounted (cairn_reattribution_in_effect_uncounted): a withdrawn move whose
-- overlay rows still stand, because a deferred withdraw has not removed them yet, is still in
-- effect here, and is not one of these kinds.
--
-- `kind` is one of:
--   'declined'   on `from`: no countersign names the move, and a counted withdrawal is signed by
--                another ACTOR than the mover's (a mover's own withdrawal leaves no mark: 5a's
--                rule, the mover changed their mind and knows);
--   'returned'   on `from`: a countersign names the move, counted or not (a countersign signed
--                with another key of the mover's actor is #1267's trace after its undo), whoever
--                withdrew it;
--   'taken-back' on `to`: the same move, seen from the chart it may have been read on.
-- (db/093's rule: over a countersign, a withdraw always wins. 'returned' and 'taken-back' mean
-- the two were signed at two nodes that had not met, or by a peer that skipped its own door.)
--
-- KEYS. Every object: `move`, `kind`, `mover_key`, `mover_name` (cairn_note_signer_name: NULL
-- when this node cannot name the key), `recorded_at` (the move's arrival here), `basis`,
-- `reason`, `event_types` (the sorted types of the move's named events held here),
-- `withdrawn_by_key`, `withdrawn_by_name`, `withdrawn_at`. When a countersign names the move:
-- `countersigner_key`, `countersigner_name`, `countersigned_at`, `countersign_counts`.
-- 'declined' and 'returned' add `events`, the move's named events in its own order.
-- 'taken-back' has no `events` key and no chart id anywhere (5a's rule: chart B's reader must not
-- learn which statement moved, nor from which chart).
--
-- WHICH ROW NAMES THE PERSON. Every `…_at` is when THIS NODE recorded that row's event
-- (`event_log.recorded_at`), the only time it can vouch for; never when it was signed.
--   The withdrawal: for 'declined', the counted withdrawal by another actor recorded first; for
--   the other two, the counted withdrawal recorded first (then the lowest event id).
--   The countersign: a counting row before one that does not count, then the one recorded first
--   (then the lowest event id).
-- "Counted" and "counts" are db/093's one definition each (cairn_reattribution_counted_withdrawals,
-- cairn_reattribution_naming_countersigns), never restated here. "Another actor than the
-- mover's" is the different-actor test those rows' `counts` uses (db/094 check 6, U4): not the
-- mover's key itself, nor another key of the mover's actor (cairn_note_keys_share_actor).
--
-- LIFETIME (the maintainer's choice 2). 'declined' and 'returned' are returned only while no
-- other held, clear, replay-eligible move naming any of the same events
-- (cairn_reattribution_moves_naming) is newer than this one in the overlay's own order
-- (cairn_hlc_overlay_wins: hlc_wall, hlc_counter, node_origin in byte order, content_address),
-- whatever that newer move's state: filing again, or any later move, replaces the mark.
-- 'taken-back' follows the slip's own rule (db/097's 'left') instead: it is returned while none
-- of the move's named events held here reads inside p_charts (cairn_chart_of). A later move that
-- brings the statement here after all shows its own 'arrived' mark; a later move to a third
-- chart does not remove it, since this chart's readers may have read the statement here.
--
-- CANDIDATES FIRST. It starts from reattribution_withdrawal's rows (one per withdraw ever
-- signed; no chart index, and none is added) and reaches each move by event_log's key, never
-- from every move; the candidates are gathered in a MATERIALIZED CTE (the fence), and only their
-- named events are asked cairn_chart_of. No overlay sub-select sits inside an OR.
--
-- A READER OF PEERS' ROWS. It skips a sealed move (the remote door admits one of any type unread,
-- db/020, so its body may hold anything) and a deferred one (not acted on), and casts nothing
-- unchecked: each uuid cast sits inside a CASE, so a malformed body reads as no chart or no
-- event, never a cast error inside the window's read. A withdrawal whose move is not held here
-- yet joins no move and marks nothing.
--
-- STABLE, reads only events held and their tables. SECURITY DEFINER: db/093's functions read the
-- follow-up tables, the overlay and event_deferred, which the window cannot. It returns ids of
-- moves and (for 'declined' and 'returned') of the events that stayed on these charts, words,
-- names and times, never a chart id.
CREATE OR REPLACE FUNCTION cairn_reattribution_exception_marks(p_charts uuid[])
RETURNS SETOF jsonb
LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
    WITH candidate AS MATERIALIZED (
        SELECT m.event_id AS move, m.hlc_wall, m.hlc_counter, m.node_origin, m.content_address,
               m.signer_key_id, m.recorded_at, m.body ->> 'basis' AS basis,
               m.body ->> 'reason' AS reason, m.body -> 'events' AS named, s.from_in, s.to_in,
               cs.countersigner_key, cs.countersigned_at, cs.countersign_counts,
               wd.withdrawn_by_key, wd.withdrawn_at,
               CASE WHEN cs.countersigner_key IS NOT NULL
                    THEN CASE WHEN s.from_in THEN 'returned' ELSE 'taken-back' END
                    WHEN s.from_in THEN 'declined' END AS kind  -- NULL: no mark (a decline's `to`)
          FROM (SELECT DISTINCT w.reattribution FROM reattribution_withdrawal w) named_move
          JOIN event_log m ON m.event_id = named_move.reattribution
         CROSS JOIN LATERAL (SELECT
               CASE WHEN pg_input_is_valid(m.body ->> 'from', 'uuid')
                    THEN (m.body ->> 'from')::uuid END = ANY (p_charts),
               CASE WHEN pg_input_is_valid(m.body ->> 'to', 'uuid')
                    THEN (m.body ->> 'to')::uuid END = ANY (p_charts)) s(from_in, to_in)
          LEFT JOIN LATERAL (
               -- The countersign that names the move: counting first, then recorded here first.
               SELECT n.signer_key_id, e.recorded_at, n.counts
                 FROM cairn_reattribution_naming_countersigns(m) n
                 JOIN event_log e ON e.event_id = n.event_id
                ORDER BY n.counts DESC, e.recorded_at, n.event_id
                LIMIT 1) cs(countersigner_key, countersigned_at, countersign_counts) ON true
          LEFT JOIN LATERAL (
               -- The withdrawal named: recorded here first, by another actor for a decline.
               SELECT w.signer_key_id, e.recorded_at
                 FROM cairn_reattribution_counted_withdrawals(m) w
                 JOIN event_log e ON e.event_id = w.event_id
                WHERE cs.countersigner_key IS NOT NULL
                   OR (w.signer_key_id IS DISTINCT FROM m.signer_key_id
                       AND NOT cairn_note_keys_share_actor(w.signer_key_id, m.signer_key_id))
                ORDER BY e.recorded_at, w.event_id
                LIMIT 1) wd(withdrawn_by_key, withdrawn_at) ON true
         WHERE m.event_type = 'identity.reattribute.asserted'
           AND NOT m.sealed  -- no floor read a sealed row (db/020): it is not a move
           AND cairn_replay_eligible(m)
           AND s.from_in <> s.to_in  -- NULL (a chart that is not a uuid) crosses nothing
           AND cairn_reattribution_pending_state(m) = 'withdrawn'
           AND NOT cairn_reattribution_in_effect_uncounted(m)
           AND wd.withdrawn_by_key IS NOT NULL  -- a mover's own withdrawal alone: no mark
    ),
    listed AS MATERIALIZED (
        -- Each marked candidate's events, in its own order; an element that is not a uuid is none.
        SELECT c.move, c.kind, x.event_id, x.i
          FROM candidate c
         CROSS JOIN LATERAL (
               SELECT CASE WHEN pg_input_is_valid(t, 'uuid') THEN t::uuid END, u.i
                 FROM jsonb_array_elements_text(CASE WHEN jsonb_typeof(c.named) = 'array'
                                                     THEN c.named ELSE '[]'::jsonb END)
                      WITH ORDINALITY u(t, i)) x(event_id, i)
         WHERE c.kind IS NOT NULL
           AND x.event_id IS NOT NULL
    ),
    per_move AS (
        -- The events named, the types of those held here, and (for 'taken-back' alone) whether
        -- any of them reads inside p_charts now.
        SELECT l.move, array_agg(l.event_id ORDER BY l.i) AS events,
               COALESCE(array_agg(DISTINCT el.event_type ORDER BY el.event_type)
                            FILTER (WHERE el.event_type IS NOT NULL), '{}') AS event_types,
               COALESCE(bool_or(CASE WHEN l.kind = 'taken-back' AND el.event_id IS NOT NULL
                                     THEN cairn_chart_of(el.event_id, el.patient_id) = ANY (p_charts)
                                END), false) AS reads_here
          FROM listed l
          LEFT JOIN event_log el ON el.event_id = l.event_id
         GROUP BY l.move
    )
    SELECT jsonb_build_object(
               'move', c.move, 'kind', c.kind, 'mover_key', c.signer_key_id,
               'mover_name', cairn_note_signer_name(c.signer_key_id),
               'recorded_at', c.recorded_at, 'basis', c.basis, 'reason', c.reason,
               'event_types', to_jsonb(p.event_types),
               'withdrawn_by_key', c.withdrawn_by_key,
               'withdrawn_by_name', cairn_note_signer_name(c.withdrawn_by_key),
               'withdrawn_at', c.withdrawn_at)
           || CASE WHEN c.kind IN ('declined', 'returned')
                   THEN jsonb_build_object('events', to_jsonb(p.events))
                   ELSE '{}'::jsonb END  -- the chart a statement was taken back from names none
           || CASE WHEN c.countersigner_key IS NOT NULL
                   THEN jsonb_build_object(
                            'countersigner_key', c.countersigner_key,
                            'countersigner_name', cairn_note_signer_name(c.countersigner_key),
                            'countersigned_at', c.countersigned_at,
                            'countersign_counts', c.countersign_counts)
                   ELSE '{}'::jsonb END
      FROM candidate c
      JOIN per_move p ON p.move = c.move
     WHERE CASE WHEN c.kind = 'taken-back'
                THEN NOT p.reads_here
                -- 'declined', 'returned': no newer move of any of the same events.
                ELSE NOT EXISTS (
                         SELECT 1 FROM event_log o
                          WHERE o.event_id = ANY (cairn_reattribution_moves_naming(c.move, p.events))
                            AND cairn_hlc_overlay_wins(o.hlc_wall, o.hlc_counter, o.node_origin,
                                                       o.content_address, c.hlc_wall,
                                                       c.hlc_counter, c.node_origin,
                                                       c.content_address)) END
     ORDER BY c.recorded_at, c.move
$$;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_exception_marks(uuid[]) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION cairn_reattribution_exception_marks(uuid[]) TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_exception_marks(uuid[]) FROM cairn_agent; -- #1129

COMMIT;
