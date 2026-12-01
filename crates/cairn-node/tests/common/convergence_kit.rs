//! The reattribution convergence check (#1219; ADR-0118 decision 8): a move's projection tables
//! survive a heal, a per-event heal, a rebuild and a full rebuild unchanged, and a move back gives
//! the tables from before. Moved verbatim out of `reattribution_other_streams.rs` so the slice-4a
//! suites share one copy (`reattribution_notes.rs` keeps its own).
//!
//! Include it with `#[path = "common/convergence_kit.rs"] mod convergence_kit;`; the including
//! binary must ALSO declare `mod common;`. Kept out of `common/mod.rs` so its helpers do not join
//! `identity_scaffolding_shared.rs`'s derived list (the reattribution_kit precedent).
#![allow(dead_code)] // each including suite uses a different subset

use crate::common::db_msg;
use tokio_postgres::Client;
use uuid::Uuid;

/// Every projection table fed by an event type starting with one of `prefixes`, each as a sorted
/// multiset of its rows, the volatile-default columns left out. Two snapshots are equal exactly
/// when the tables hold the same rows.
pub async fn snapshot(c: &Client, prefixes: &[&str]) -> Vec<(String, String)> {
    let prefixes: Vec<String> = prefixes.iter().map(|p| p.to_string()).collect();
    let tables: Vec<String> = c
        .query(
            "SELECT DISTINCT x FROM cairn_projection_apply a, unnest(a.projection_tables) x \
              WHERE a.event_type LIKE ANY (SELECT p || '%' FROM unnest($1::text[]) p) ORDER BY x",
            &[&prefixes],
        )
        .await
        .unwrap()
        .iter()
        .map(|r| r.get(0))
        .collect();
    // A renamed prefix would match nothing, and two empty snapshots would compare equal.
    assert!(
        !tables.is_empty(),
        "no projection table is fed by {prefixes:?}"
    );
    let mut out = Vec::new();
    for t in tables {
        let rows: String = c
            .query_one(
                &format!(
                    "SELECT coalesce(jsonb_agg(x ORDER BY x::text), '[]')::text FROM ( \
                       SELECT to_jsonb(t) - (SELECT coalesce(array_agg(column_name::text), '{{}}') \
                           FROM information_schema.columns \
                          WHERE table_schema = 'public' AND table_name = '{t}' \
                            AND (is_identity = 'YES' OR column_default ~* \
                                '(nextval|now\\(\\)|clock_timestamp|gen_random_uuid|current_timestamp)')) \
                         AS x FROM {t} t) s"
                ),
                &[],
            )
            .await
            .unwrap_or_else(|e| panic!("snapshot of {t}: {}", db_msg(&e)))
            .get(0);
        out.push((t, rows));
    }
    out
}

/// Assert two snapshots equal, naming the first table that differs (a whole-snapshot diff is
/// unreadable).
pub fn assert_same(got: &[(String, String)], want: &[(String, String)], what: &str) {
    assert_eq!(got.len(), want.len(), "{what}: a different set of tables");
    for ((t, g), (_, w)) in got.iter().zip(want) {
        assert_eq!(g, w, "{what}: {t} differs");
    }
}

/// Rebuild each prefix, then snapshot: the baseline. Fixtures truncate `event_log` but not every
/// projection table, so rows left by an earlier suite can outlive their events; a rebuild drops
/// them, and without this the first rebuild below would report that as a difference.
pub async fn settle(c: &Client, prefixes: &[&str]) -> Vec<(String, String)> {
    for p in prefixes {
        c.execute("SELECT cairn_reproject($1, true, 'test')", &[p])
            .await
            .unwrap_or_else(|e| panic!("baseline rebuild {p}: {}", db_msg(&e)));
    }
    snapshot(c, prefixes).await
}

/// The convergence requirement, run after a move: a heal reprojection, a per-event heal of each
/// moved event, and a full rebuild of each prefix all leave the tables exactly as the move did.
pub async fn assert_converged(c: &Client, prefixes: &[&str], moved: &[Uuid], what: &str) {
    let after = snapshot(c, prefixes).await;
    for p in prefixes {
        c.execute("SELECT cairn_reproject($1, false, 'test')", &[p])
            .await
            .unwrap_or_else(|e| panic!("heal {p}: {}", db_msg(&e)));
    }
    assert_same(
        &snapshot(c, prefixes).await,
        &after,
        &format!("{what}, heal"),
    );
    // The per-event heal runner as a LATE KEY uses it: the moved events' rows are deleted from
    // every table that has a content address, and the runner projects them for the first time.
    // Re-healing rows already there would prove nothing for an applier that ignores a row it holds
    // (the note appliers). Tables keyed by chart alone (`patient_name`, `patient_address`,
    // `patient_chart`) keep their rows here, so for a moved name or address this step re-applies
    // over a row that is still there; the move's own re-fold is what tests those from empty.
    let ids: Vec<String> = moved.iter().map(Uuid::to_string).collect();
    c.batch_execute(&format!(
        "DO $$ DECLARE t text; BEGIN \
           FOR t IN SELECT DISTINCT x FROM cairn_projection_apply a, unnest(a.projection_tables) x \
                     WHERE a.event_type IN (SELECT event_type FROM event_log \
                                             WHERE event_id = ANY('{{{ids}}}'::uuid[])) \
                       AND EXISTS (SELECT 1 FROM information_schema.columns \
                                    WHERE table_schema = 'public' AND table_name = x \
                                      AND column_name = 'content_address') LOOP \
             EXECUTE format('DELETE FROM %I WHERE content_address IN (SELECT content_address \
                               FROM event_log WHERE event_id = ANY(''{{{ids}}}''::uuid[]))', t); \
           END LOOP; END $$",
        ids = ids.join(",")
    ))
    .await
    .unwrap_or_else(|e| panic!("clearing the moved rows: {}", db_msg(&e)));
    c.execute(
        "SELECT cairn_projection_dispatch_heal_safe(el) FROM event_log el \
          WHERE el.event_id = ANY($1::text[]::uuid[])",
        &[&ids],
    )
    .await
    .unwrap_or_else(|e| panic!("per-event heal: {}", db_msg(&e)));
    assert_same(
        &snapshot(c, prefixes).await,
        &after,
        &format!("{what}, per-event heal"),
    );
    for p in prefixes {
        c.execute("SELECT cairn_reproject($1, true, 'test')", &[p])
            .await
            .unwrap_or_else(|e| panic!("rebuild {p}: {}", db_msg(&e)));
    }
    assert_same(
        &snapshot(c, prefixes).await,
        &after,
        &format!("{what}, rebuild"),
    );
    // Premise 5 for these streams: a full rebuild truncates the overlay too.
    c.execute("SELECT cairn_reproject('', true, 'test')", &[])
        .await
        .unwrap_or_else(|e| panic!("full rebuild: {}", db_msg(&e)));
    assert_same(
        &snapshot(c, prefixes).await,
        &after,
        &format!("{what}, full rebuild"),
    );
}
