//! Reattribution slice 5b-2's fixture (#1305): the two ways a `needs` 1 move ends up IN EFFECT
//! here (it holds overlay rows in `event_reattribution`, so its events read on its `to`) while the
//! rule (`cairn_reattribution_pending_state`, db/093) says no countersignature counts. db/093's
//! `cairn_reattribution_in_effect_uncounted` names that state; the marks (db/097, db/098) and the
//! CLI flag it.
//!
//! - [`uncounted_by_old_build`]: an older build applied a peer's `needs` 1 move at once (#1265).
//! - [`uncounted_by_late_link`]: the move took effect on a countersign, and the actor registry
//!   later linked the countersigner's key to the mover's actor (#1267).
//!
//! Include it with `#[path = "common/uncounted_kit.rs"] mod uncounted_kit;`. The including binary
//! must ALSO declare `mod common;` and the `countersign_kit`, `note_vouch_kit` and
//! `reattribution_kit` modules (countersign_kit's own include list). Kept out of `common/mod.rs`
//! for the same reason as countersign_kit.
#![allow(dead_code)] // each including suite uses a different subset

use crate::common::db_msg;
use crate::countersign_kit::{admit, countersign_as, overlay_rows, peer_move, Case, Wire};
use tokio_postgres::Client;

/// #1265's shape: a peer's `needs` 1 move from A to B, admitted (so it waits), plus the overlay
/// rows an older build's applier wrote for it, which applied every move at once. The rows are
/// written as db/091's applier writes them (`event_reattribution_apply`): one per named event,
/// `to_patient` the move's `to`, and the move's own HLC, node origin and content address, under
/// the same HLC-wins upsert; then A and B are re-folded so the note reads on B, as it would there.
/// Written as the database's owner: no door writes an overlay row for a waiting move today.
pub async fn uncounted_by_old_build(c: &Client, k: &Case) -> Wire {
    let m = peer_move(c, k, k.w.a, k.w.b, 1).await;
    admit(c, &m).await;
    old_build_rows(c, &m).await;
    m
}

/// The overlay rows an older build's applier wrote for move `m` (held), and A and B re-folded:
/// [`uncounted_by_old_build`]'s second half, on its own so a suite can put them back after a
/// withdraw removed them (a withdrawn move whose rows still stand).
pub async fn old_build_rows(c: &Client, m: &Wire) {
    c.execute(
        "INSERT INTO event_reattribution AS r \
             (event_id, to_patient, by_event, by_hlc_wall, by_hlc_counter, by_origin, by_address) \
         SELECT x::uuid, (m.body ->> 'to')::uuid, m.event_id, m.hlc_wall, m.hlc_counter, \
                m.node_origin, m.content_address \
           FROM event_log m, jsonb_array_elements_text(m.body -> 'events') x \
          WHERE m.event_id = $1::text::uuid \
         ON CONFLICT (event_id) DO UPDATE SET \
             to_patient = EXCLUDED.to_patient, by_event = EXCLUDED.by_event, \
             by_hlc_wall = EXCLUDED.by_hlc_wall, by_hlc_counter = EXCLUDED.by_hlc_counter, \
             by_origin = EXCLUDED.by_origin, by_address = EXCLUDED.by_address \
         WHERE cairn_hlc_overlay_wins( \
             EXCLUDED.by_hlc_wall, EXCLUDED.by_hlc_counter, EXCLUDED.by_origin, \
             EXCLUDED.by_address, r.by_hlc_wall, r.by_hlc_counter, r.by_origin, r.by_address)",
        &[&m.id.to_string()],
    )
    .await
    .unwrap_or_else(|e| panic!("writing the old build's overlay rows: {}", db_msg(&e)));
    c.execute(
        "SELECT cairn_refold_charts( \
             ARRAY[(m.body ->> 'from')::uuid, (m.body ->> 'to')::uuid], \
             ARRAY(SELECT DISTINCT el.event_type FROM event_log el \
                    WHERE el.event_id IN (SELECT x::uuid \
                                            FROM jsonb_array_elements_text(m.body -> 'events') x) \
                      AND cairn_event_type_movable(el.event_type))) \
           FROM event_log m WHERE m.event_id = $1::text::uuid",
        &[&m.id.to_string()],
    )
    .await
    .unwrap_or_else(|e| panic!("re-folding A and B: {}", db_msg(&e)));
    assert!(overlay_rows(c, m.id).await > 0, "the old build's rows");
}

/// #1267's shape: returns (the move, its countersign). A peer's `needs` 1 move from A to B is
/// countersigned with a key this node's registry does not hold, so the countersign counts and
/// the move takes effect; then the registry enrols that key as another key of the MOVER's actor
/// (a `rotate-key`, as countersign_kit's `rotate` writes it), and the rule now says `pending`
/// while the overlay rows stand.
///
/// No door admits an event signed by a key the registry does not hold (db/020 step 2), and a
/// key the registry holds for another actor can never join the mover's (db/004's #166 check):
/// on a real node the link arrives by a registry restore or a future actor-event sync. So the
/// countersign's row is written here as its applier writes it (db/093 section 5), the way
/// `reattribution_countersign_apply.rs` models an unregistered countersigner; the move is then
/// admitted, and its own applier finds the row and takes effect (the countersign-first order).
/// The link is the registry's own `cairn_actor_append`. After it the countersign event is
/// admitted too (its key now vouches), so it is held as on the node #1267 describes; its
/// applier keeps the row and re-runs the move, which the rule no longer lets write anything.
pub async fn uncounted_by_late_link(c: &Client, k: &Case) -> (Wire, Wire) {
    let m = peer_move(c, k, k.w.a, k.w.b, 1).await;
    let (sk, kid) = cairn_event::generate_key().unwrap();
    let cs = countersign_as(c, &m, &m.address, k.w.a, &sk, &kid).await;
    c.execute(
        "INSERT INTO reattribution_countersign \
             (event_id, reattribution, reattribution_address, signer_key_id, filed_under) \
         VALUES ($1::text::uuid, $2::text::uuid, decode($3, 'hex'), $4, $5::text::uuid)",
        &[
            &cs.id.to_string(),
            &m.id.to_string(),
            &m.address,
            &kid,
            &k.w.a.to_string(),
        ],
    )
    .await
    .unwrap_or_else(|e| panic!("writing the countersign's row: {}", db_msg(&e)));
    admit(c, &m).await;
    assert!(overlay_rows(c, m.id).await > 0, "the countersign counted");
    c.execute(
        "SELECT cairn_actor_append( \
             (SELECT actor_id FROM actor_event WHERE signing_key_id = $1 AND op = 'enroll'), \
             'rotate-key', $2, NULL, NULL)",
        &[&k.w.human_kid, &kid],
    )
    .await
    .unwrap_or_else(|e| panic!("linking the countersigner's key: {}", db_msg(&e)));
    admit(c, &cs).await;
    (m, cs)
}
