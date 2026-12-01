//! A demographic entry moves between charts through this node's own door (#1219; ADR-0118
//! decisions 1 and 5; db/091 section 5, db/095's `cairn_statement_of`). A name, an address, a
//! sex or an identifier is a whole statement on its own. This build's verbs sign one with a node
//! or device key, never a human's, so every move of one needs a countersignature (db/094,
//! unchanged): each move here is countersigned before it takes effect.
//!
//! This node's doors refuse to move two entries, when the move is filed and again when it is
//! countersigned (db/091 section 5a): a John Doe's callsign (it names the chart, not the person)
//! and a name struck as false on the chart it is on (it stays there, beside the strike that says
//! why). A peer's move is admitted as stated (ADR-0118 decision 9). And a move tells the
//! duplicate-patient matcher that both charts changed (db/056's queue), even a chart the move
//! left with no name, and after a withdraw undoes a move (db/091's `cairn_refold_charts`, which
//! db/093's undo calls too).
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

mod common;
#[path = "common/convergence_kit.rs"]
mod convergence_kit;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/demographic_kit.rs"]
mod demographic_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;
#[macro_use]
#[path = "common/countersign_door_kit.rs"]
mod countersign_door_kit;

use cairn_event::demographics::{
    identifier_assertion_body, render_identifier_twin, IdentifierAssertion,
};
use cairn_event::identity::{
    render_repudiate_twin, repudiation_assertion_body, RepudiationAssertion,
};
use cairn_event::reattribution_followup::FollowUp;
use cairn_event::{ClockGrade, EventBody, Hlc};
use cairn_node::db;
use cairn_node::patient::demographic::DemographicFact;
use common::{submit_attested, submit_signed_with_id, EventSpec};
use convergence_kit::{assert_converged, assert_same, settle, snapshot};
use countersign_door_kit::{holder, needs_of_set, ok, refused, stating, submit};
use countersign_kit::{admit, case, countersign, followup_as, peer_move_of, withdraw, Case};
use demographic_kit::{count, fact, standing_sex};
use note_vouch_kit::Member;
use tokio_postgres::Client;
use uuid::Uuid;

const CALLSIGN: &str = "a callsign names the chart, not the person; it does not move";
const STRUCK: &str =
    "this name was struck as false on the chart it is on; it stays there, with the entry that says why";

fn name(v: &str) -> DemographicFact {
    DemographicFact::Name {
        value: v.into(),
        use_: Some("legal".into()),
    }
}

fn sex(v: &str) -> DemographicFact {
    DemographicFact::AdministrativeSex { value: v.into() }
}

/// The mover moves `set` from `from` to `to` (stating needs 1, as every demographic move must),
/// and `cs` countersigns it, filed under `from`: the move takes effect.
async fn moved(c: &Client, k: &Case, cs: &Member, from: Uuid, to: Uuid, set: &[Uuid]) {
    let m = stating(c, k, from, to, set, 1).await;
    ok(c, &m, "the move").await;
    let f = followup_as(
        c,
        FollowUp::Countersign,
        &m,
        &m.address,
        from,
        &cs.sk,
        &cs.kid,
    )
    .await;
    ok(c, &f, "the countersign").await;
}

/// Every chart the duplicate check has been told about since `match_pending` was truncated, with
/// the reason, sorted.
async fn queued(c: &Client) -> Vec<(String, String)> {
    c.query(
        "SELECT DISTINCT patient_id::text, reason FROM match_pending ORDER BY 1, 2",
        &[],
    )
    .await
    .unwrap()
    .iter()
    .map(|r| (r.get(0), r.get(1)))
    .collect()
}

/// `charts`, as [`queued`] reads them after a change.
fn changed(charts: &[Uuid]) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = charts
        .iter()
        .map(|c| (c.to_string(), "change".to_string()))
        .collect();
    v.sort();
    v
}

/// Strike `value` as false on `chart`: an identity repudiation signed by the node and attested by
/// the human, as `identity_repudiate.rs` submits one.
async fn strike(c: &Client, k: &Case, chart: Uuid, value: &str) {
    let w = &k.w;
    let s = chart.to_string();
    let r = RepudiationAssertion {
        subject: &s,
        value,
        reason: "confessed fabricated persona",
    };
    let body = EventBody {
        event_id: Uuid::now_v7().to_string(),
        patient_id: s.clone(),
        event_type: "identity.repudiate.asserted".into(),
        schema_version: "identity.repudiate.asserted/1".into(),
        hlc: Hlc {
            wall: 10,
            counter: 0,
            node_origin: "n".into(),
        },
        t_effective: None,
        signer_key_id: w.node_kid.clone(),
        contributors: serde_json::json!([
            {"actor_id": w.human_kid, "role": "attested", "responsibility": {"held_by": w.human_kid}}
        ]),
        payload: repudiation_assertion_body(&r),
        attachments: vec![],
        plaintext_twin: Some(render_repudiate_twin(&r)),
        clock_grade: ClockGrade::SelfAsserted,
        safety: None,
    };
    submit_attested(c, &w.node_sk, body, &w.human_sk, &w.human_kid)
        .await
        .unwrap_or_else(|e| panic!("the strike: {}", common::db_msg(&e)));
}

// ---------------------------------------------------------------------------------------------
// The tier, and the moves
// ---------------------------------------------------------------------------------------------

// No human signed the entry, so nobody can move it as their own, however fresh it is.
db_test!(a_demographic_move_always_needs_a_second_person, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let tess = fact(&mut c, &w.node_sk, &w.node_kid, w.a, name("Tess Training")).await;
    let needs = needs_of_set(&c, &k, w.a, w.b, "misfiled", &tess).await;
    let reason = format!(
        "event {} was not signed or vouched for by the mover",
        tess[0]
    );
    assert_eq!(needs["needs"], 1, "{needs}");
    assert_eq!(needs["reasons"], serde_json::json!([reason]));
    refused(
        submit(&c, &stating(&c, &k, w.a, w.b, &tess, 0).await).await,
        &format!("this move needs a countersignature (needs 1), but states needs 0: {reason}"),
    );
});

// Spike 2's case through the real door: A's sex was "male" then "female"; it also has a name and
// an address. B has a sex ("male", older than A's "female") and a name of its own.
db_test!(a_displaced_sex_returns_and_a_name_and_address_leave, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let (sk, kid) = (&w.node_sk, &w.node_kid);
    fact(&mut c, sk, kid, w.a, sex("male")).await;
    fact(&mut c, sk, kid, w.b, sex("male")).await;
    let female = fact(&mut c, sk, kid, w.a, sex("female")).await;
    let tess = fact(&mut c, sk, kid, w.a, name("Tess Training")).await;
    let address = DemographicFact::Address {
        display: "1 Spike St".into(),
        use_: Some("residential".into()),
    };
    let address = fact(&mut c, sk, kid, w.a, address).await;
    fact(&mut c, sk, kid, w.b, name("Bea Bright")).await;
    assert_eq!(standing_sex(&c, w.a).await.as_deref(), Some("female"));
    let (pn, pa) = ("patient_name", "patient_address");
    let before = (count(&c, pn, w.b).await, count(&c, pa, w.b).await);
    assert_eq!(before, (1, 0), "the premise: B's own");

    for set in [&female, &tess, &address] {
        moved(&c, &k, &rita, w.a, w.b, set).await;
    }
    assert_eq!(
        standing_sex(&c, w.a).await.as_deref(),
        Some("male"),
        "A's earlier sex returns"
    );
    assert_eq!(
        standing_sex(&c, w.b).await.as_deref(),
        Some("female"),
        "the moved, newer sex wins on B"
    );
    assert_eq!(count(&c, pn, w.a).await, 0, "the name left A");
    assert_eq!(count(&c, pa, w.a).await, 0, "the address left A");
    assert_eq!(count(&c, pn, w.b).await, 2, "B holds both names");
    assert_eq!(count(&c, pa, w.b).await, 1, "B holds the address");
});

db_test!(an_identifier_moves, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let id = IdentifierAssertion {
        value: "4021 55555 1",
        system: "medicare-au",
        provenance: "document-verified",
        normalized: None,
        profile: None,
        use_: None,
    };
    let event = Uuid::now_v7();
    submit_signed_with_id(
        &c,
        &w.node_sk,
        &w.node_kid,
        event,
        EventSpec {
            patient: w.a,
            event_type: "demographic.identifier.asserted",
            schema_version: "demographic.identifier/1",
            payload: identifier_assertion_body(&id),
            plaintext_twin: Some(render_identifier_twin(&id)),
            wall: 7,
        },
    )
    .await
    .unwrap_or_else(|e| panic!("the identifier: {}", common::db_msg(&e)));
    assert_eq!(count(&c, "patient_identifier", w.a).await, 1, "the premise");
    moved(&c, &k, &rita, w.a, w.b, &[event]).await;
    assert_eq!(count(&c, "patient_identifier", w.a).await, 0, "left on A");
    assert_eq!(count(&c, "patient_identifier", w.b).await, 1, "on B");
});

// ---------------------------------------------------------------------------------------------
// What this node's doors refuse to move
// ---------------------------------------------------------------------------------------------

// The strike is about A (a person who gave A a false name); moving the name would leave the
// strike behind on A and put a known-false name into B's matching.
db_test!(a_struck_name_is_refused, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let john = fact(&mut c, &w.node_sk, &w.node_kid, w.a, name("John DOE")).await;
    strike(&c, &k, w.a, "John DOE").await;
    refused(
        submit(&c, &stating(&c, &k, w.a, w.b, &john, 1).await).await,
        STRUCK,
    );
    assert_eq!(count(&c, "patient_name", w.a).await, 1, "the name is on A");
});

db_test!(a_john_doe_callsign_is_refused, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let (doe, call, _) = cairn_node::john_doe::register_john_doe(
        &mut c,
        &w.node_sk,
        &w.node_kid,
        "test-node",
        "ED",
        "site",
        "2026-12-01",
        "no ID",
    )
    .await
    .unwrap();
    let callsign: Vec<Uuid> = c
        .query(
            "SELECT event_id::text FROM event_log WHERE patient_id = $1::text::uuid \
               AND event_type = 'demographic.field.asserted' AND body ->> 'value' = $2",
            &[&doe.to_string(), &call],
        )
        .await
        .unwrap()
        .iter()
        .map(|r| r.get::<_, String>(0).parse().unwrap())
        .collect();
    assert_eq!(callsign.len(), 1, "the premise: one callsign event");
    refused(
        submit(&c, &stating(&c, &k, doe, w.b, &callsign, 1).await).await,
        CALLSIGN,
    );
});

// Only a John Doe's registration-born callsign names the chart: a name merely typed with use
// `callsign` is a name like any other, and its move is filed (it waits, as every one does).
db_test!(a_name_typed_with_use_callsign_is_not_refused, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let typed = DemographicFact::Name {
        value: "Bluey".into(),
        use_: Some("callsign".into()),
    };
    let typed = fact(&mut c, &w.node_sk, &w.node_kid, w.a, typed).await;
    ok(&c, &stating(&c, &k, w.a, w.b, &typed, 1).await, "the move").await;
});

// Final review I2: every demographic move waits for a countersignature, so a name can be struck
// while its move waits. The countersign door runs the move door's test again: the countersign
// is refused, the name stays on A beside its strike, and the mover can still withdraw the move.
db_test!(
    a_name_struck_while_its_move_waits_is_not_countersigned,
    |c| {
        let k = case(&mut c).await;
        let w = &k.w;
        let rita = holder(&c, "rita", "senior-clinician").await;
        let john = fact(&mut c, &w.node_sk, &w.node_kid, w.a, name("John DOE")).await;
        let m = stating(&c, &k, w.a, w.b, &john, 1).await;
        ok(&c, &m, "the pending move").await;
        strike(&c, &k, w.a, "John DOE").await;
        let (cs, kid) = (&rita.sk, &rita.kid);
        let countersign =
            followup_as(&c, FollowUp::Countersign, &m, &m.address, w.a, cs, kid).await;
        refused(
            submit(&c, &countersign).await,
            &format!("reattribution countersign: {STRUCK}"),
        );
        assert_eq!(count(&c, "patient_name", w.a).await, 1, "the name is on A");
        assert_eq!(count(&c, "patient_name", w.b).await, 0, "nothing on B");
        let (sk, kid) = (&w.human_sk, &w.human_kid);
        let withdraw = followup_as(&c, FollowUp::Withdraw, &m, &m.address, w.a, sk, kid).await;
        ok(&c, &withdraw, "the mover's withdraw").await;
    }
);

// ---------------------------------------------------------------------------------------------
// The duplicate check's queue
// ---------------------------------------------------------------------------------------------

// A loses its only name: no row of patient_name is written for A, so no table trigger queues it.
db_test!(both_charts_are_queued_even_one_left_with_no_name, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let tess = fact(&mut c, &w.node_sk, &w.node_kid, w.a, name("Tess Training")).await;
    c.batch_execute("TRUNCATE match_pending").await.unwrap();
    moved(&c, &k, &rita, w.a, w.b, &tess).await;
    assert_eq!(count(&c, "patient_name", w.a).await, 0, "A has no name");
    assert_eq!(queued(&c).await, changed(&[w.a, w.b]));
});

// A peer's move took effect here; its withdraw arrives after, and the undo re-folds both charts.
// B, which held only the moved name, is left with none.
db_test!(a_withdraw_that_undoes_an_effect_queues_both, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let tess = fact(&mut c, &w.node_sk, &w.node_kid, w.a, name("Tess Training")).await;
    let m = peer_move_of(&c, &k, w.a, w.b, 1, &tess).await;
    admit(&c, &m).await;
    admit(&c, &countersign(&c, &k, &m).await).await;
    assert_eq!(count(&c, "patient_name", w.b).await, 1, "the premise: on B");
    c.batch_execute("TRUNCATE match_pending").await.unwrap();
    admit(&c, &withdraw(&c, &k, &m, w.a).await).await;
    assert_eq!(count(&c, "patient_name", w.b).await, 0, "the undo");
    assert_eq!(queued(&c).await, changed(&[w.a, w.b]));
});

// Review Focus 5: a chart this node does not hold is never queued (db/056's
// cairn_chart_check_pending reads "no patient_chart row" as "not held here", not as checked).
db_test!(an_unregistered_chart_is_not_queued, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    c.batch_execute("TRUNCATE match_pending").await.unwrap();
    let stranger = Uuid::now_v7().to_string();
    c.execute(
        "SELECT cairn_refold_charts(ARRAY[$1::text::uuid, $2::text::uuid], \
                                    ARRAY['demographic.field.asserted'])",
        &[&w.a.to_string(), &stranger],
    )
    .await
    .unwrap_or_else(|e| panic!("the re-fold: {}", common::db_msg(&e)));
    assert_eq!(queued(&c).await, changed(&[w.a]));
});

// ---------------------------------------------------------------------------------------------
// Convergence
// ---------------------------------------------------------------------------------------------

db_test!(the_move_converges_and_moves_back, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let (sk, kid) = (&w.node_sk, &w.node_kid);
    fact(&mut c, sk, kid, w.a, sex("male")).await;
    let female = fact(&mut c, sk, kid, w.a, sex("female")).await;
    fact(&mut c, sk, kid, w.b, name("Bea Bright")).await;
    let prefixes = ["demographic"];
    let before = settle(&c, &prefixes).await;

    moved(&c, &k, &rita, w.a, w.b, &female).await;
    assert_eq!(standing_sex(&c, w.b).await.as_deref(), Some("female"));
    assert_converged(&c, &prefixes, &female, "the sex moved to B").await;

    moved(&c, &k, &rita, w.b, w.a, &female).await;
    assert_same(&snapshot(&c, &prefixes).await, &before, "moved back");
    assert_eq!(standing_sex(&c, w.a).await.as_deref(), Some("female"));
    assert_converged(&c, &prefixes, &female, "the sex moved back").await;
});
