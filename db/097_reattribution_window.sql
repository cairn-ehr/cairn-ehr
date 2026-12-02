-- db/097_reattribution_window.sql
-- Cairn — §5.5 reattribution, slice 5a: a misfiled note moved from the window
-- (#1219; ADR-0118; design docs/superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md).
--
-- What this file adds:
--   1. `cairn_reattribution_statement`: the read a move starts from (the event's chart now, its
--      whole statement and its type), callable by the window's role. `move_statement` in
--      crates/cairn-node/src/reattribution.rs reads it, so the CLI and the window move a
--      statement by ONE path.
--
-- Why a new file: these are doors the window calls, and a door the window calls lands in a new
-- file (ADR-0111 decision 2), so the window floor can be raised to the generation that brought
-- it. Their return shapes are final: a window at or above the floor calls them as they are
-- here, so a change is a new function, never an edit of one of these.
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
--    SECURITY DEFINER because the window may execute neither cairn_effective_chart nor
--    cairn_statement_of, which read the overlay and the projections whole. It returns only ids
--    and a type for one event the caller already names.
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

COMMIT;
