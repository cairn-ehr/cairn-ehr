//! DB-gated: `common::setup` really does start every suite in this crate from an empty record —
//! including the identity stream's per-chart state, which is NOT keyed on `patient_id` (#658).
//!
//! The shape this guards against is #583's: a suite that passes on a clean database and fails on
//! the second run, because a chart, link or proposal a PREVIOUS run left is still there. So the
//! test plants exactly that kind of leftover — one row under each differently-named key
//! (`low`/`high`, `subject`, `patient_low`/`patient_high`, `event_id`) — runs `setup`, and then
//! checks every registered projection and every side table is empty, not just the four it
//! planted.
//!
//! Skips (green) without `$CAIRN_TEST_PG`; `db_gate_ran.rs` is what fails closed when nobody
//! declared that skip.
mod common;

/// Tables `setup` names by hand because neither of its derived rules reaches them: no
/// `patient_id` column, and not a registered projection in `cairn_projection_apply`. Kept in
/// step with the hand-named list in `common::setup`, less `actor_event`, which `setup` refills
/// with its own enrolment the moment it has cleared it. `recall_overlay` is here (not there)
/// because it is reached by `CASCADE` through its foreign key to `event_log`, and this test is
/// what proves that.
const SIDE_TABLES: [&str; 5] = [
    "match_proposal",
    "event_dek",
    "event_clear",
    "t_effective_ceiling_flag",
    "recall_overlay",
];

#[tokio::test]
async fn setup_clears_the_identity_streams_per_chart_state_too() {
    let Some(cs) = common::cs() else { return };
    let (reader, _guard) = common::connect(&cs).await;

    // A previous run's leftovers, one per differently-named key. Written as the owner, straight
    // into the projections: this is not a legal way to make a link, it is a stand-in for one a
    // predecessor run made legally and left behind. Random uuids, so a re-run never collides.
    // `content_address` is NOT NULL on a freshly built schema (only a pre-#115 database has it
    // nullable), so it is filled — with a digest of a random value, never a literal.
    reader
        .batch_execute(
            "WITH p AS (SELECT gen_random_uuid() AS a, gen_random_uuid() AS b) \
             INSERT INTO patient_link (low, high, state, hlc_wall, hlc_counter, origin, \
                                       provenance, content_address, updated_at, attested) \
             SELECT least(a, b), greatest(a, b), 'link', 1, 0, 'setup-test', 'manual', \
                    sha256(convert_to(a::text, 'UTF8')), now(), false FROM p; \
             INSERT INTO chart_identity_state (subject, state, hlc_wall, hlc_counter, origin, \
                                               content_address, updated_at) \
             SELECT s, 'pending', 1, 0, 'setup-test', sha256(convert_to(s::text, 'UTF8')), \
                    now() FROM gen_random_uuid() AS s; \
             WITH p AS (SELECT gen_random_uuid() AS a, gen_random_uuid() AS b) \
             INSERT INTO match_proposal (patient_low, patient_high, score_total, band, \
                                         veto_findings, evidence, matcher_version, status, \
                                         created_at, updated_at) \
             SELECT least(a, b), greatest(a, b), 0.5, 'review', '[]', '{}', 'setup-test', \
                    'pending', now(), now() FROM p; \
             INSERT INTO event_dek (event_id, dek_wrapped, wrapped_at) \
             VALUES (gen_random_uuid(), convert_to('placeholder', 'UTF8'), now());",
        )
        .await
        .expect("plant a previous run's per-chart leftovers");

    common::setup(&reader).await;

    // Every registered projection, plus the side tables: the set a suite in this tree may read.
    let mut tables: Vec<String> = reader
        .query(
            "SELECT DISTINCT unnest(projection_tables) FROM cairn_projection_apply",
            &[],
        )
        .await
        .expect("the projection registry")
        .iter()
        .map(|r| r.get(0))
        .collect();
    assert!(
        tables.iter().any(|t| t == "patient_link"),
        "the registry should list the identity stream's projections, got {tables:?}"
    );
    tables.extend(SIDE_TABLES.iter().map(|t| t.to_string()));

    let mut left_over = Vec::new();
    for t in &tables {
        let n: i64 = reader
            .query_one(&format!("SELECT count(*) FROM {t}"), &[])
            .await
            .unwrap_or_else(|e| panic!("count {t}: {e}"))
            .get(0);
        if n != 0 {
            left_over.push(format!("{t} ({n})"));
        }
    }
    assert!(
        left_over.is_empty(),
        "setup left a previous run's rows behind in: {}",
        left_over.join(", ")
    );
}
