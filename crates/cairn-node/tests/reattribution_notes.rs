//! Reattribution slice 2: a misfiled note moved, whole, by its author (#1219, #1226; ADR-0118;
//! plan `docs/superpowers/plans/2026-11-29-reattribution-slice-2-notes.md`).
//!
//! # What "correct" means
//!
//! CONVERGENCE (ADR-0118, "We would know the bet failed"): after a move, every path that
//! rebuilds projections from the log must produce exactly the tables the move produced: a heal
//! reprojection, a first projection through the per-event heal runner (the path a late key
//! takes), a rebuild of the note prefix, and a FULL rebuild (`cairn_reproject('', true)`), which
//! truncates the overlay itself and replays `clinical.*` before `identity.*` (premise 5). And a
//! move back must give exactly the tables from before the first move.
//!
//! A table is compared as a sorted multiset of its rows, leaving out columns whose default is
//! volatile (a sequence, a clock) and IDENTITY columns. Each test also reads what a clinician
//! would see (`list_patient_notes`), because convergence cannot see a wrong row every path
//! reproduces.
//!
//! These are the product's tests of what spike 2 (`reattribution_mechanism.rs`, retired with
//! this slice) installed by hand.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

mod common;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;

use cairn_node::db;
use cairn_node::note::read::list_patient_notes;
use common::{cs, db_msg};
use note_vouch_kit::timer_part;
use reattribution_kit::{compound, mv, world};
use tokio_postgres::Client;
use uuid::Uuid;

/// Every projection table fed by an event type starting with one of `prefixes`, each as a sorted
/// multiset of its rows, the volatile-default columns left out.
async fn snapshot(c: &Client, prefixes: &[&str]) -> Vec<(String, String)> {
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

/// Assert two snapshots equal, naming the first table that differs.
fn assert_same(got: &[(String, String)], want: &[(String, String)], what: &str) {
    assert_eq!(got.len(), want.len(), "{what}: a different set of tables");
    for ((t, g), (_, w)) in got.iter().zip(want) {
        assert_eq!(g, w, "{what}: {t} differs");
    }
}

const NOTES: [&str; 1] = ["clinical.note"];

/// The baseline: rebuild the note prefix first. Fixtures truncate `event_log` but not every
/// projection table, so rows an earlier suite left can outlive their events.
async fn settle(c: &Client) -> Vec<(String, String)> {
    c.execute("SELECT cairn_reproject('clinical.note', true, 'test')", &[])
        .await
        .unwrap_or_else(|e| panic!("baseline rebuild: {}", db_msg(&e)));
    snapshot(c, &NOTES).await
}

async fn reproject(c: &Client, prefix: &str, rebuild: bool) {
    c.execute(
        "SELECT cairn_reproject($1, $2, 'test')",
        &[&prefix, &rebuild],
    )
    .await
    .unwrap_or_else(|e| panic!("reproject {prefix:?} rebuild={rebuild}: {}", db_msg(&e)));
}

/// The convergence requirement, run after a move.
async fn assert_converged(c: &Client, moved: &[Uuid], what: &str) {
    let after = snapshot(c, &NOTES).await;
    reproject(c, "clinical.note", false).await;
    assert_same(&snapshot(c, &NOTES).await, &after, &format!("{what}, heal"));

    // The per-event heal runner as a LATE KEY uses it: the moved events' rows are deleted, and
    // the runner projects them for the first time (re-healing a row the note appliers already
    // hold would prove nothing: they ignore it).
    let ids: Vec<String> = moved.iter().map(Uuid::to_string).collect();
    for t in [
        "clinical_note",
        "clinical_note_attestation",
        "clinical_note_discard",
    ] {
        c.execute(
            &format!("DELETE FROM {t} WHERE event_id = ANY($1::text[]::uuid[])"),
            &[&ids],
        )
        .await
        .unwrap();
    }
    c.execute(
        "SELECT cairn_projection_dispatch_heal_safe(el) FROM event_log el \
          WHERE el.event_id = ANY($1::text[]::uuid[])",
        &[&ids],
    )
    .await
    .unwrap_or_else(|e| panic!("per-event heal: {}", db_msg(&e)));
    assert_same(
        &snapshot(c, &NOTES).await,
        &after,
        &format!("{what}, per-event heal"),
    );

    reproject(c, "clinical.note", true).await;
    assert_same(
        &snapshot(c, &NOTES).await,
        &after,
        &format!("{what}, prefix rebuild"),
    );

    // Premise 5: the full rebuild truncates the overlay too, and replays the notes before the
    // reattribution that moves them.
    reproject(c, "", true).await;
    assert_same(
        &snapshot(c, &NOTES).await,
        &after,
        &format!("{what}, full rebuild"),
    );
}

/// Ids of the notes a chart lists, sorted.
async fn listed(c: &Client, chart: Uuid) -> Vec<Uuid> {
    let mut v: Vec<Uuid> = list_patient_notes(c, chart)
        .await
        .unwrap()
        .notes
        .iter()
        .map(|n| n.event_id)
        .collect();
    v.sort();
    v
}

/// Premise 5, alone and first: a full rebuild keeps a moved note on its destination.
#[tokio::test]
async fn a_full_rebuild_keeps_a_moved_note_on_its_destination() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let (root, _vouch, addendum) = compound(&mut c, &w, w.a).await;
    mv(&mut c, &w, root, w.b)
        .await
        .expect("the move is admitted");

    reproject(&c, "", true).await;
    let mut want = vec![root, addendum];
    want.sort();
    assert_eq!(listed(&c, w.b).await, want, "B after a full rebuild");
    assert!(listed(&c, w.a).await.is_empty(), "A after a full rebuild");
}

/// The compound moved to a chart with a note of its own converges, and moving it back restores
/// exactly the tables from before.
#[tokio::test]
async fn a_moved_note_compound_converges_and_moves_back() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let (root, vouch, addendum) = compound(&mut c, &w, w.a).await;
    let bs_own = timer_part(&mut c, &w.node_sk, w.b).await;
    let before = settle(&c).await;

    let moved = mv(&mut c, &w, root, w.b)
        .await
        .expect("the move is admitted");
    let mut set = vec![root, vouch, addendum];
    set.sort();
    assert_eq!(moved.events, set, "the closed set is the whole compound");
    assert_eq!(moved.from, w.a);

    let a = list_patient_notes(&c, w.a).await.unwrap();
    let b = list_patient_notes(&c, w.b).await.unwrap();
    assert!(a.notes.is_empty(), "A still lists a moved part");
    let on_b = |id: Uuid| b.notes.iter().find(|n| n.event_id == id);
    assert!(on_b(bs_own).is_some(), "B lost its own note");
    assert_eq!(
        on_b(root).map(|n| n.vouches.len()),
        Some(1),
        "the root's signature moved with it"
    );
    assert_eq!(
        on_b(addendum).and_then(|n| n.addendum_to),
        Some(root),
        "the addendum still names its root on B"
    );
    assert_converged(&c, &set, "moved to B").await;

    mv(&mut c, &w, root, w.a)
        .await
        .expect("the move back is admitted");
    assert_same(&snapshot(&c, &NOTES).await, &before, "moved back");
    assert_converged(&c, &set, "moved back").await;
}

/// Premise 4, on the product: a PEER's reattribution can name an event this node does not hold
/// yet (sync has no order). The remote door admits it as stated (the local rules are this node's
/// own door's), its applier records the overlay, and when the event arrives it projects straight
/// onto the destination; `event_log` still files it under the chart it was signed under. The
/// event here is a demographic fact, because its id can be chosen before it is signed; the
/// mechanism does not look at the type.
#[tokio::test]
async fn an_event_that_arrives_after_a_peers_move_projects_on_the_destination() {
    use cairn_event::reattribution::Basis;
    use cairn_node::patient::demographic::{build_demographic_event, DemographicFact};
    use cairn_node::reattribution::{reattribution_body, StatementMove};
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    c.batch_execute("TRUNCATE patient_demographic")
        .await
        .unwrap();
    let later = Uuid::now_v7();

    let m = StatementMove {
        event: later,
        to: w.b,
        reason: "moved on the peer",
        basis: Basis::Misfiled,
        dose_received_by: None,
    };
    let hlc = db::next_hlc(&c, "peer").await.unwrap();
    let body = reattribution_body(
        Uuid::now_v7(),
        w.a,
        &m,
        &[later.to_string()],
        0,
        &w.human_kid,
        hlc,
    )
    .unwrap();
    let signed = cairn_event::sign(&body, &w.human_sk).unwrap().signed_bytes;
    let token = cairn_event::sign_attestation(
        &cairn_event::event_address(&signed),
        &w.human_kid,
        "attested",
        &w.human_sk,
    )
    .unwrap();
    let vk = w.human_sk.verifying_key().to_bytes().to_vec();
    c.execute(
        "SELECT apply_remote_event($1, $2, $3, NULL)",
        &[&signed, &token, &vk],
    )
    .await
    .unwrap_or_else(|e| panic!("the peer's move is admitted as stated: {}", db_msg(&e)));

    let hlc = db::next_hlc(&c, "test-node").await.unwrap();
    let fact = build_demographic_event(
        later,
        w.a,
        &DemographicFact::AdministrativeSex {
            value: "female".into(),
        },
        "patient-stated",
        &w.node_kid,
        hlc,
    );
    let fact = cairn_event::sign(&fact, &w.node_sk).unwrap().signed_bytes;
    c.execute("SELECT submit_event($1)", &[&fact])
        .await
        .expect("the strict door admits it under A, its signed chart");

    let on = |chart: Uuid| {
        let c = &c;
        async move {
            c.query_one(
                "SELECT count(*) FROM patient_demographic WHERE patient_id = $1::text::uuid",
                &[&chart.to_string()],
            )
            .await
            .unwrap()
            .get::<_, i64>(0)
        }
    };
    assert_eq!(on(w.a).await, 0, "the late event touched the chart it left");
    assert_eq!(
        on(w.b).await,
        1,
        "the late event projects on the destination"
    );
    let filed: String = c
        .query_one(
            "SELECT patient_id::text FROM event_log WHERE event_id = $1::text::uuid",
            &[&later.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(filed, w.a.to_string(), "the signed chart never changes");
}
