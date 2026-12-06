-- db/097_reattribution_window.sql
-- Cairn — §5.5 reattribution, slice 5a: a misfiled note moved from the window
-- (#1219; ADR-0118; design docs/superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md).
--
-- What this file adds:
--   1. `cairn_reattribution_statement`: the read a move starts from (the event's chart now, its
--      whole statement and its type), callable by the window's role. `move_statement` in
--      crates/cairn-node/src/reattribution.rs reads it, so the CLI and the window move a
--      statement by ONE path.
--   2. `cairn_reattribution_marks`: the marks moves leave on a set of charts (the slip on the
--      chart a statement left, "moved here" on the chart it reached, and the two "waiting for a
--      second signature" lines), callable by the window's role.
--      crates/cairn-node/src/reattribution_marks.rs reads it for the notes pane.
--
-- Why a new file: these are doors the window calls, and a door the window calls lands in a new
-- file (CONTRIBUTING's migration checklist; the reason is ADR-0111 decision 2), so the window
-- floor can be raised to the generation that brought it. A window at or above the floor calls
-- them as they are here, so their columns, the four kinds of the marks and every released key
-- are final: a key may be added (the marks are jsonb for that, section 2), and any other change
-- is a new function, never an edit of one of these.
--
-- Every statement is idempotent: the loader replays this file on every schema change.

BEGIN;

-- 1. The statement `p_event` belongs to, as the move reads it before signing: the chart the event
--    reads under NOW (after any earlier move: cairn_chart_of over the signed patient_id), its
--    whole statement (db/095's cairn_statement_of, the definition the move door checks the set
--    against, so the two cannot disagree), and the event's type (the caller says what moved).
--
--    No row when the event is not held here. `events` is '{}' (never NULL) when the event
--    belongs to no statement this node can move or read; the door refuses such a move too, so
--    this read only lets the caller say why before signing anything.
--
--    SECURITY DEFINER because the window may not execute cairn_statement_of, which reads the
--    projections whole, nor read event_log whole. It answers for any
--    event id the caller names, and what it returns is ids and a type only.
CREATE OR REPLACE FUNCTION cairn_reattribution_statement(p_event uuid)
RETURNS TABLE(chart uuid, events uuid[], event_type text)
LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
    SELECT cairn_chart_of(el.event_id, el.patient_id), cairn_statement_of(el.event_id),
           el.event_type
      FROM event_log el
     WHERE el.event_id = p_event
$$;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_statement(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION cairn_reattribution_statement(uuid) TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_statement(uuid) FROM cairn_agent; -- #1129

-- 2. The marks moves leave on the charts `p_charts` (one person's record, as the notes pane
--    shows it), one jsonb object per (move, kind), ordered by `recorded_at`, then `move`. jsonb
--    because a function's return type cannot change in place, and a later slice adds keys; a key,
--    once released, keeps its meaning. Every object has `move`, `kind`, `mover_key`, `mover_name`
--    (cairn_note_signer_name: NULL when this node cannot name the key), `recorded_at` (the move's
--    arrival here), `basis`, `reason` and `event_types` (the types of the events the mark is
--    about, sorted). `kind` is one of four:
--      'arrived'           events read under p_charts now, signed under a chart outside them;
--      'left'              events that read outside p_charts now, taken out by a move in effect;
--      'waiting-here'      a pending move (db/093's rule) from p_charts to a chart outside them;
--      'waiting-to-arrive' a pending move to p_charts from a chart outside them.
--    'arrived' and 'waiting-here' also carry `events` (in the move's own order). 'left' and
--    'waiting-to-arrive' carry no `events` key and no chart id anywhere: chart A's reader must not
--    learn which chart B a statement went to or came from, nor which events moved.
--
--    WHICH MOVE MARKS AN EVENT. Not the overlay's winning move: that may be a later move that
--    never crossed these charts' edge (signed under B, moved to A, then to A′ of A's linked
--    record). For each event the mark is the LATEST move in effect that names it and crosses the
--    edge the way the event reads now: `from` outside and `to` inside for 'arrived', `from`
--    inside and `to` outside for 'left'. An event reads either inside or outside, so it gets one
--    mark at most (A→B→A→C leaves one slip on A, not two). "Latest" is the overlay's own order
--    (db/091's upsert, cairn_hlc_overlay_wins): the move's (hlc_wall, hlc_counter, node_origin
--    in byte order, content_address), so a mark agrees with the overlay about which of two
--    simultaneous moves won. A move with both charts in p_charts (a move inside one linked
--    record) crosses no edge and marks nothing: the record reads as one.
--
--    "In effect" and "pending" are db/093's one rule (cairn_reattribution_in_effect,
--    cairn_reattribution_pending_state), not restated here.
--
--    WHO COUNTERSIGNED, AND SINCE WHEN (#1305, slice 5b-2). When the rule says a move is
--    'countersigned' (it waited, and a countersign put it in effect), its 'arrived' and 'left'
--    objects add `countersigner_key`, `countersigner_name` (cairn_note_signer_name, NULL when this
--    node cannot name the key) and `in_effect_at`. The countersign is the counting row of
--    db/093's cairn_reattribution_naming_countersigns whose event this node recorded first (then
--    the lowest event id): the one that made the move take effect here. `in_effect_at` is the
--    later of the move's and that countersign's `recorded_at`: either may arrive first, and the
--    move took effect when the later one was recorded, the only time this node can vouch for. A
--    `needs` 0 move's object (and a waiting one's) has none of the three keys.
--
--    A MOVE IN EFFECT WITH NO COUNTERSIGNATURE THAT COUNTS (db/093's
--    cairn_reattribution_in_effect_uncounted: an older build's #1265, a late actor link's #1267)
--    is not returned as 'waiting-here' or 'waiting-to-arrive', though the rule says 'pending':
--    its statement is not waiting to move, it has moved. db/098 marks it.
--
--    A READER OF EVERY MOVE. It skips a sealed row (the remote door admits one of any type
--    unread, db/020, so its body may hold anything) and a deferred one (not acted on, so not a
--    move to show), and casts nothing unchecked: each uuid cast sits inside a CASE, so a peer's
--    malformed body reads as no chart or no event, never a cast error inside the window's read.
--
--    CANDIDATES FIRST (db/095's rule for events on these charts now). The events a mark can be
--    about are exactly those the crossing moves name, so those are gathered first, in a
--    MATERIALIZED CTE (the fence), and only they are asked cairn_chart_of: never the overlay
--    over every event on the node, and no overlay sub-select inside an OR. An event signed under
--    these charts and named by no crossing move has no mark, so it is never a candidate.
--
--    STABLE, reads only events held and their tables. SECURITY DEFINER: the rule reads the
--    follow-up tables, the overlay and event_deferred, which the window cannot. It returns ids of
--    moves and of the events that arrived or wait here, words, names and times, never a chart id.
CREATE OR REPLACE FUNCTION cairn_reattribution_marks(p_charts uuid[])
RETURNS SETOF jsonb
LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
    WITH crossing AS MATERIALIZED (
        -- Every held, clear, replay-eligible move with exactly one chart in p_charts.
        SELECT m.event_id AS move, m.hlc_wall, m.hlc_counter, m.node_origin, m.content_address,
               m.signer_key_id, m.recorded_at, m.body ->> 'basis' AS basis,
               m.body ->> 'reason' AS reason, m.body -> 'events' AS named, s.from_in, s.to_in,
               cs.countersigner_key, cs.in_effect_at,
               cairn_reattribution_in_effect(m) AS in_effect,
               -- Pending by the rule, and not already in effect here uncounted (U10).
               cairn_reattribution_pending_state(m) = 'pending'
                   AND NOT cairn_reattribution_in_effect_uncounted(m) AS waiting
          FROM event_log m
         CROSS JOIN LATERAL (SELECT
               CASE WHEN pg_input_is_valid(m.body ->> 'from', 'uuid')
                    THEN (m.body ->> 'from')::uuid END = ANY (p_charts),
               CASE WHEN pg_input_is_valid(m.body ->> 'to', 'uuid')
                    THEN (m.body ->> 'to')::uuid END = ANY (p_charts)) s(from_in, to_in)
          LEFT JOIN LATERAL (
               -- A countersigned move's countersign: the counting row recorded here first.
               SELECT n.signer_key_id, GREATEST(m.recorded_at, e.recorded_at)
                 FROM cairn_reattribution_naming_countersigns(m) n
                 JOIN event_log e ON e.event_id = n.event_id
                WHERE n.counts AND cairn_reattribution_pending_state(m) = 'countersigned'
                ORDER BY e.recorded_at, n.event_id
                LIMIT 1) cs(countersigner_key, in_effect_at) ON true
         WHERE m.event_type = 'identity.reattribute.asserted'
           AND NOT m.sealed  -- no floor read a sealed row (db/020): it is not a move
           AND cairn_replay_eligible(m)
           AND s.from_in <> s.to_in  -- NULL (a chart that is not a uuid) crosses nothing
    ),
    listed AS MATERIALIZED (
        -- Each crossing move's events, in its own order; an element that is not a uuid is none.
        SELECT c.*, x.event_id, x.i
          FROM crossing c
         CROSS JOIN LATERAL (
               SELECT CASE WHEN pg_input_is_valid(t, 'uuid') THEN t::uuid END, u.i
                 FROM jsonb_array_elements_text(CASE WHEN jsonb_typeof(c.named) = 'array'
                                                     THEN c.named ELSE '[]'::jsonb END)
                      WITH ORDINALITY u(t, i)) x(event_id, i)
         WHERE x.event_id IS NOT NULL
    ),
    marked AS (
        -- Per held event, the latest move in effect across these charts, and only if it took the
        -- event the way it reads now. LATEST FIRST, THEN THE DIRECTION (#1310): after a round
        -- trip an older move goes the way the event reads when an uncounted move has taken it
        -- there again, and it is not the move that put it there. db/098 marks that one.
        SELECT k.move, k.to_in, k.event_id, k.i, k.event_type
          FROM (SELECT DISTINCT ON (l.event_id)
                       l.move, l.to_in, l.event_id, l.i, el.event_type, el.patient_id
                  FROM listed l
                  JOIN event_log el ON el.event_id = l.event_id
                 WHERE l.in_effect
                 ORDER BY l.event_id, l.hlc_wall DESC, l.hlc_counter DESC,
                          l.node_origin COLLATE "C" DESC, l.content_address DESC) k
         WHERE CASE WHEN k.to_in
                    THEN cairn_chart_of(k.event_id, k.patient_id) = ANY (p_charts)
                         AND NOT k.patient_id = ANY (p_charts)
                    ELSE NOT cairn_chart_of(k.event_id, k.patient_id) = ANY (p_charts) END
    ),
    per_move AS (
        SELECT k.move, CASE WHEN k.to_in THEN 'arrived' ELSE 'left' END AS kind,
               array_agg(k.event_id ORDER BY k.i) AS events,
               array_agg(DISTINCT k.event_type ORDER BY k.event_type) AS event_types
          FROM marked k
         GROUP BY k.move, k.to_in
        UNION ALL
        -- A pending move names what WOULD move; the types are those of the events held here.
        SELECT l.move, CASE WHEN l.from_in THEN 'waiting-here' ELSE 'waiting-to-arrive' END,
               array_agg(l.event_id ORDER BY l.i),
               COALESCE(array_agg(DISTINCT el.event_type ORDER BY el.event_type)
                            FILTER (WHERE el.event_type IS NOT NULL), '{}')
          FROM listed l
          LEFT JOIN event_log el ON el.event_id = l.event_id
         WHERE l.waiting
         GROUP BY l.move, l.from_in
    )
    SELECT jsonb_build_object(
               'move', c.move, 'kind', p.kind, 'mover_key', c.signer_key_id,
               'mover_name', cairn_note_signer_name(c.signer_key_id),
               'recorded_at', c.recorded_at, 'basis', c.basis, 'reason', c.reason,
               'event_types', to_jsonb(p.event_types))
           || CASE WHEN p.kind IN ('arrived', 'waiting-here')
                   THEN jsonb_build_object('events', to_jsonb(p.events))
                   ELSE '{}'::jsonb END  -- a slip and a line waiting to arrive name no event
           -- Only a countersigned move has a countersigner, and it is in effect, so its kinds
           -- are 'arrived' and 'left' alone.
           || CASE WHEN c.countersigner_key IS NOT NULL
                   THEN jsonb_build_object(
                            'countersigner_key', c.countersigner_key,
                            'countersigner_name', cairn_note_signer_name(c.countersigner_key),
                            'in_effect_at', c.in_effect_at)
                   ELSE '{}'::jsonb END
      FROM per_move p
      JOIN crossing c ON c.move = p.move
     ORDER BY c.recorded_at, c.move
$$;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_marks(uuid[]) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION cairn_reattribution_marks(uuid[]) TO cairn_window;
REVOKE EXECUTE ON FUNCTION cairn_reattribution_marks(uuid[]) FROM cairn_agent; -- #1129

COMMIT;
