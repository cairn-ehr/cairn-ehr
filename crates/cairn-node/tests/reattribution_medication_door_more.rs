//! More of what this node's doors refuse when a medication LINE moves (#1219; slice 4b), split
//! from `reattribution_medication_door.rs` to keep each file under ~500 lines.
//!
//! * A strike clears a given dose only when it is a strike of the SAME line on the SAME chart
//!   (db/096 section 4, `cairn_medication_given_standing`). The chart: the chart's read
//!   (`stat_read.rs`) shows a give struck only by a strike on the same chart. The line: the
//!   strike's own door (db/082) admits one only on the give's line. A strike left on another
//!   chart by a peer's move, or a peer's strike filed under another line, leaves the dose
//!   standing, so the door still asks who received it (it fails closed, never open).
//! * What changes while a move waits: a strike is a new event of the line (the countersign
//!   door's left-out check catches it), and a line reconciled meanwhile is countersigned once it
//!   is separated again, with the same countersign.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG` (a skipped run prints `skipped:`), serialized via
//! `db::test_serial_guard`.

mod common;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/given_kit.rs"]
mod given_kit;
#[path = "common/med_restore_kit.rs"]
mod med_restore_kit;
#[path = "common/medication_kit.rs"]
mod medication_kit;
#[path = "common/medication_line_kit.rs"]
mod medication_line_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;
#[allow(unused_macros)] // this suite builds its own world, not set_aside_kit's `rig!`
#[macro_use]
#[path = "common/set_aside_kit.rs"]
mod set_aside_kit;
#[macro_use]
#[path = "common/countersign_door_kit.rs"]
mod countersign_door_kit;

use cairn_event::reattribution::DoseReceivedBy;
use cairn_event::reattribution_followup::FollowUp;
use cairn_node::db;
use cairn_node::medication::read::list_patient_medications;
use cairn_node::reattribution::reattribution_body;
use countersign_door_kit::{follow, holder, needs_of_set, ok, refused, stating, submit};
use countersign_kit::{admit, case, peer_move_of, wire, Case, Wire};
use medication_line_kit::{given, line, reconcile, separate, strike, Line};
use reattribution_kit::note_move;
use serde_json::json;
use tokio_postgres::Client;
use uuid::Uuid;

/// The local door's refusal of a line holding a standing given dose that the move does not say
/// who received.
fn no_statement(given: Uuid) -> String {
    format!("reattribution: event {given} records a dose as given; the move must state who received it (dose_received_by)")
}

/// The countersign door's fixed ending of every medication refusal (db/094 section 2).
const AS_IT_STANDS: &str = "; it cannot be countersigned here as it stands";

/// A line on A with a standing given dose: (the line, the dose, the whole set, sorted).
async fn dosed(c: &mut Client, k: &Case) -> (Line, Uuid, Vec<Uuid>) {
    let l = line(c, &k.w, k.w.a).await;
    let g = given(c, &k.w, k.w.a, l.thread).await;
    let mut set = l.all();
    set.push(g);
    set.sort();
    (l, g, set)
}

/// The mover's move of exactly `set` from A to B, stating `needs` and `dose`, as production's
/// builder makes it, signed for the strict door.
async fn moving(
    c: &Client,
    k: &Case,
    set: &[Uuid],
    needs: u8,
    dose: Option<DoseReceivedBy>,
) -> Wire {
    let events: Vec<String> = set.iter().map(Uuid::to_string).collect();
    let mut m = note_move(set[0], k.w.b);
    m.dose_received_by = dose;
    let hlc = db::next_hlc(c, "test-node").await.unwrap();
    let mut body = reattribution_body(Uuid::now_v7(), k.w.a, &m, &events, 0, &k.w.human_kid, hlc)
        .expect("the move's body");
    body.payload["needs"] = needs.into();
    wire(&body, &k.w.human_sk, &k.w.human_kid)
}

/// The threads `chart`'s medication list holds, sorted.
async fn listed_threads(c: &Client, chart: Uuid) -> Vec<Uuid> {
    let l = list_patient_medications(c, chart).await.unwrap();
    let mut v: Vec<Uuid> = l
        .rows
        .iter()
        .flat_map(|r| r.members.iter().map(|m| m.medication_id))
        .collect();
    v.sort();
    v
}

/// How many strikes name `given` as their target, on any chart or line.
async fn strikes_of(c: &Client, given: Uuid) -> i64 {
    c.query_one(
        "SELECT count(*) FROM medication_given_retraction WHERE target = $1::text::uuid",
        &[&given.to_string()],
    )
    .await
    .unwrap()
    .get(0)
}

// ---------------------------------------------------------------------------------------------
// A. A strike clears only a dose of its own line on its own chart
// ---------------------------------------------------------------------------------------------

// A peer's move takes the line and its given dose to B but leaves the strike of that dose on A
// (a peer's move is admitted as stated, any subset). On B the chart shows the dose as given
// (stat_read pairs a strike with a give only on one chart), so the door must still ask who
// received it.
db_test!(
    a_strike_left_on_another_chart_does_not_clear_the_dose,
    |c| {
        let k = case(&mut c).await;
        let w = &k.w;
        let (l, g, set) = dosed(&mut c, &k).await;
        let s = strike(&mut c, w, w.a, l.thread, g).await;
        admit(&c, &peer_move_of(&c, &k, w.a, w.b, 0, &set).await).await;
        assert_eq!(
            listed_threads(&c, w.b).await,
            vec![l.thread],
            "the line is on B"
        );
        let on_a: String = c
            .query_one(
                "SELECT patient_id::text FROM medication_given_retraction WHERE event_id = $1::text::uuid",
                &[&s.to_string()],
            )
            .await
            .unwrap()
            .get(0);
        assert_eq!(on_a, w.a.to_string(), "the strike stayed on A");
        let needs = needs_of_set(&c, &k, w.b, w.a, "misfiled", &set).await;
        assert_eq!(
            needs["reasons"],
            json!([format!("event {g} records a dose as given")]),
            "{needs}"
        );
        refused(
            submit(&c, &stating(&c, &k, w.b, w.a, &set, 1).await).await,
            &no_statement(g),
        );
    }
);

// A peer's strike whose `target` is the dose but whose `medication_id` is another line's: the
// strike's own door would refuse it here. It clears nothing at the move door (the chart's read,
// which pairs by chart and target only, does show the dose struck: #1286).
db_test!(
    a_strike_filed_under_another_line_does_not_clear_the_dose,
    |c| {
        let k = case(&mut c).await;
        let w = &k.w;
        let (_, g, set) = dosed(&mut c, &k).await;
        let other = line(&mut c, w, w.a).await;
        let mut body = given_kit::retraction(&c, &w.node_kid, w.a, other.thread, g, None).await;
        body.hlc = db::next_hlc(&c, "peer").await.unwrap();
        medication_kit::apply_remote(&c, &w.node_sk, &body)
            .await
            .unwrap_or_else(|e| panic!("the peer's strike is admitted: {}", common::db_msg(&e)));
        assert_eq!(strikes_of(&c, g).await, 1, "the peer's strike is held");
        let needs = needs_of_set(&c, &k, w.a, w.b, "misfiled", &set).await;
        assert_eq!(
            needs["reasons"],
            json!([format!("event {g} records a dose as given")]),
            "{needs}"
        );
        refused(
            submit(&c, &moving(&c, &k, &set, 1, None).await).await,
            &no_statement(g),
        );
    }
);

// ---------------------------------------------------------------------------------------------
// What changes while a move waits
// ---------------------------------------------------------------------------------------------

// A strike is a new event of the line: the countersign door's left-out check (db/094 check (4))
// refuses before the given-dose rule is asked.
db_test!(
    a_dose_struck_while_its_move_waits_is_caught_as_left_out,
    |c| {
        let k = case(&mut c).await;
        let w = &k.w;
        let rita = holder(&c, "rita", "senior-clinician").await;
        let (l, g, set) = dosed(&mut c, &k).await;
        let m = moving(&c, &k, &set, 1, Some(DoseReceivedBy::Destination)).await;
        ok(&c, &m, "the pending move").await;
        let s = strike(&mut c, w, w.a, l.thread, g).await;
        let cs = follow(&c, FollowUp::Countersign, &m, &k, &rita.sk, &rita.kid).await;
        refused(
            submit(&c, &cs).await,
            &format!("leaves out event {s}, which belongs to the same statement now"),
        );
    }
);

// A line reconciled while its move waits is not countersigned as it stands; separated again, the
// SAME countersign is admitted and the line moves (the sentence's "as it stands" is true).
db_test!(
    a_line_reconciled_while_its_move_waits_moves_once_separated,
    |c| {
        let k = case(&mut c).await;
        let w = &k.w;
        let rita = holder(&c, "rita", "senior-clinician").await;
        let (x, y) = (line(&mut c, w, w.a).await, line(&mut c, w, w.a).await);
        let m = moving(&c, &k, &x.all(), 1, None).await;
        ok(&c, &m, "the pending move").await;
        reconcile(&mut c, w, w.a, x.thread, y.thread).await;
        let group: String = c
            .query_one(
                "SELECT group_id::text FROM medication_group_member WHERE medication_id = $1::text::uuid",
                &[&x.thread.to_string()],
            )
            .await
            .unwrap()
            .get(0);
        let cs = follow(&c, FollowUp::Countersign, &m, &k, &rita.sk, &rita.kid).await;
        refused(
            submit(&c, &cs).await,
            &format!(
                "reattribution countersign: medication line {} is reconciled with another line (group {group}); they must be separated before it can move{AS_IT_STANDS}",
                x.thread
            ),
        );
        separate(&mut c, w, w.a, x.thread, y.thread).await;
        ok(&c, &cs, "the same countersign, once separated").await;
        assert_eq!(listed_threads(&c, w.b).await, vec![x.thread]);
        assert_eq!(listed_threads(&c, w.a).await, vec![y.thread]);
    }
);
