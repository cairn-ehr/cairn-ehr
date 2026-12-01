//! Demographic facts for the reattribution suites (#1219): writing one fact on a chart, and the
//! two readers the suites check a move with. Moved out of `reattribution_other_streams.rs` so the
//! peer's-move suite and this node's own door suite (`reattribution_demographic_move.rs`) share
//! one copy.
//!
//! Include it with `#[path = "common/demographic_kit.rs"] mod demographic_kit;`. Kept out of
//! `common/mod.rs` so its helpers do not join `identity_scaffolding_shared.rs`'s derived list
//! (the reattribution_kit precedent).
#![allow(dead_code)] // each including suite uses a different subset

use cairn_event::SigningKey;
use cairn_node::patient::demographic::{assert_demographics, DemographicFact};
use tokio_postgres::Client;
use uuid::Uuid;

/// Assert one demographic fact on `chart`, signed by `sk`/`kid` (the node's key: no human signs
/// a demographic entry, which is why every demographic move needs a countersignature). Returns
/// the event ids. One call per fact, so each is its own event, in HLC order.
pub async fn fact(
    c: &mut Client,
    sk: &SigningKey,
    kid: &str,
    chart: Uuid,
    fact: DemographicFact,
) -> Vec<Uuid> {
    assert_demographics(c, sk, kid, "test-node", chart, &[fact], "patient-stated")
        .await
        .unwrap()
}

/// The administrative sex `chart` reads now (its winner), if any.
pub async fn standing_sex(c: &Client, chart: Uuid) -> Option<String> {
    c.query_opt(
        "SELECT value FROM patient_demographic \
          WHERE patient_id = $1::text::uuid AND field = 'administrative-sex'",
        &[&chart.to_string()],
    )
    .await
    .unwrap()
    .map(|r| r.get(0))
}

/// How many rows `table` holds for `chart`.
pub async fn count(c: &Client, table: &str, chart: Uuid) -> i64 {
    c.query_one(
        &format!("SELECT count(*) FROM {table} WHERE patient_id = $1::text::uuid"),
        &[&chart.to_string()],
    )
    .await
    .unwrap()
    .get(0)
}
