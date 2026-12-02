//! A STAT dose moves with its line (#1219; slice 4b; ADR-0118 decisions 1, 8 and 9). The only
//! given dose the product authors today is a stat order's: a stop ("stat dose given") and a give
//! that `completes` it, signed in one transaction (db/082 §1). Striking that give as entered in
//! error also voids its stop (db/082 §2), so the line reads current again. These tests move such
//! a line, and so exercise what no other suite does: the move's re-fold replaying the stop, the
//! give that completes it, and a strike that voids the stop, on both charts.
//!
//! * a given stat dose moves only with `dose_received_by: destination` and a countersign
//!   (db/096 section 5; db/094's tier), and then reads stopped and given on the destination;
//! * a struck stat dose was never given, so the line moves alone, and reads current there;
//! * both converge (heal, per-event heal, rebuild, full rebuild) and move back unchanged.
//!
//! Every event is signed by the mover's human key (the stat order, the stop, the give and the
//! strike), so only the given dose asks for a second person.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG` (a skipped run prints `skipped:`), serialized via
//! `db::test_serial_guard`.

mod common;
#[path = "common/convergence_kit.rs"]
mod convergence_kit;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/given_kit.rs"]
mod given_kit;
#[path = "common/medication_kit.rs"]
mod medication_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;
#[macro_use]
#[path = "common/countersign_door_kit.rs"]
mod countersign_door_kit;

use cairn_event::reattribution::DoseReceivedBy;
use cairn_medication_view::MedicationStatus;
use cairn_node::chart_link::Reviewer;
use cairn_node::db;
use cairn_node::medication::read::list_patient_medications;
use cairn_node::medication::stat_read::{read_stat_orders, StatOrder};
use cairn_node::reattribution::move_statement;
use cairn_node::reattribution_followup::countersign_move;
use convergence_kit::{assert_converged, assert_same, settle, snapshot};
use countersign_door_kit::holder;
use countersign_kit::{admit, case, peer_move_of, Case};
use reattribution_kit::{note_move, World};
use tokio_postgres::Client;
use uuid::Uuid;

const ORIGIN: &str = "test-node";
const MEDS: [&str; 1] = ["clinical.medication"];

/// A stat line on A whose dose was given, every event signed by the mover.
struct Stat {
    thread: Uuid,
    stop: Uuid,
    give: Uuid,
    /// The whole line: the order, the stop and the give (and the strike, once struck), sorted.
    set: Vec<Uuid>,
}

/// A stat order on A, given with `given_kit::give_stat` (the stop and the give that completes it,
/// in one transaction).
async fn given_stat(c: &Client, w: &World) -> Stat {
    let thread = given_kit::line(c, &w.human_sk, &w.human_kid, w.a, true).await;
    let (stop, give) = given_kit::give_stat(c, &w.human_sk, &w.human_kid, w.a, thread)
        .await
        .expect("the stat dose is given");
    let mut set = vec![order_event(c, thread).await, stop, give];
    set.sort();
    assert_eq!(
        statement_of(c, give).await,
        set,
        "the stat line's statement"
    );
    Stat {
        thread,
        stop,
        give,
        set,
    }
}

/// [`given_stat`], then the give struck as entered in error, voiding its stop.
async fn struck_stat(c: &Client, w: &World) -> Stat {
    let mut s = given_stat(c, w).await;
    let body = given_kit::retraction(c, &w.human_kid, w.a, s.thread, s.give, Some(s.stop)).await;
    let strike = given_kit::submit(c, &w.human_sk, body)
        .await
        .expect("the give is struck");
    s.set.push(strike);
    s.set.sort();
    assert_eq!(
        statement_of(c, s.give).await,
        s.set,
        "the struck line's statement"
    );
    s
}

/// The `clinical.medication.asserted` event that began thread `med`.
async fn order_event(c: &Client, med: Uuid) -> Uuid {
    c.query_one(
        "SELECT el.event_id::text FROM event_log el \
          WHERE el.event_type = 'clinical.medication.asserted' \
            AND cairn_clear_payload(el) ->> 'medication_id' = $1",
        &[&med.to_string()],
    )
    .await
    .unwrap()
    .get::<_, String>(0)
    .parse()
    .unwrap()
}

/// `cairn_statement_of(event)` (db/095), sorted.
async fn statement_of(c: &Client, event: Uuid) -> Vec<Uuid> {
    c.query_one(
        "SELECT array(SELECT x::text FROM unnest(cairn_statement_of($1::text::uuid)) x ORDER BY x)",
        &[&event.to_string()],
    )
    .await
    .unwrap()
    .get::<_, Vec<String>>(0)
    .iter()
    .map(|s| s.parse().unwrap())
    .collect()
}

/// The stat orders `chart` reads (the chart's own read, stat_read.rs).
async fn stat_orders(c: &Client, chart: Uuid) -> Vec<StatOrder> {
    read_stat_orders(c, &[chart])
        .await
        .unwrap_or_else(|e| panic!("the stat orders of {chart}: {e:#}"))
}

/// The status of thread `med` on `chart`'s medication list, or `None` when it is not listed.
async fn status_on(c: &Client, chart: Uuid, med: Uuid) -> Option<MedicationStatus> {
    list_patient_medications(c, chart)
        .await
        .unwrap()
        .rows
        .iter()
        .find(|r| r.members.iter().any(|m| m.medication_id == med))
        .map(|r| r.status)
}

db_test!(
    a_given_stat_dose_moves_with_destination_and_a_countersign,
    |c| {
        let k: Case = case(&mut c).await;
        let w = &k.w;
        let rita = holder(&c, "rita", "senior-clinician").await;
        let Stat {
            thread: med,
            give,
            set,
            ..
        } = given_stat(&c, w).await;
        let mut m = note_move(give, w.b);
        m.dose_received_by = Some(DoseReceivedBy::Destination);
        let moved = move_statement(&mut c, &w.mover(), ORIGIN, &m)
            .await
            .unwrap_or_else(|e| panic!("the move is filed: {e:#}"));
        assert_eq!(moved.events, set, "the move names the whole stat line");
        assert_eq!(moved.needs, 1, "{:?}", moved.reasons);
        assert_eq!(
            moved.reasons,
            vec![format!("event {give} records a dose as given")]
        );
        assert_eq!(
            status_on(&c, w.a, med).await,
            Some(MedicationStatus::Ceased)
        );
        let holder_signs = Reviewer {
            human_sk: &rita.sk,
            human_kid: &rita.kid,
        };
        countersign_move(&mut c, &holder_signs, ORIGIN, moved.event_id)
            .await
            .unwrap_or_else(|e| panic!("the holder countersigns: {e:#}"));
        assert_eq!(status_on(&c, w.a, med).await, None, "A lists the line");
        assert!(
            stat_orders(&c, w.a).await.is_empty(),
            "A reads a stat order"
        );
        assert_eq!(
            status_on(&c, w.b, med).await,
            Some(MedicationStatus::Ceased)
        );
        let on_b = stat_orders(&c, w.b).await;
        assert_eq!(on_b.len(), 1, "B reads one stat order");
        assert_eq!(on_b[0].medication_id, med);
        assert!(
            !on_b[0].waiting(),
            "B reads the stat order as still waiting"
        );
        let gives: Vec<(Uuid, bool, bool)> = on_b[0]
            .gives
            .iter()
            .map(|g| (g.event_id, g.completes, g.struck.is_some()))
            .collect();
        assert_eq!(
            gives,
            vec![(give, true, false)],
            "B reads the dose as given"
        );
    }
);

db_test!(a_struck_stat_dose_moves_alone_and_reads_current, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let Stat {
        thread: med, set, ..
    } = struck_stat(&c, w).await;
    assert_eq!(
        status_on(&c, w.a, med).await,
        Some(MedicationStatus::Active)
    );
    let moved = move_statement(&mut c, &w.mover(), ORIGIN, &note_move(set[0], w.b))
        .await
        .unwrap_or_else(|e| panic!("the move is filed: {e:#}"));
    assert_eq!(moved.events, set, "the move names the whole stat line");
    assert_eq!(moved.needs, 0, "{:?}", moved.reasons);
    assert_eq!(status_on(&c, w.a, med).await, None, "A lists the line");
    assert_eq!(
        status_on(&c, w.b, med).await,
        Some(MedicationStatus::Active),
        "B does not read the struck line current"
    );
    let on_b = stat_orders(&c, w.b).await;
    assert_eq!(on_b.len(), 1, "B reads one stat order");
    assert!(on_b[0].waiting(), "B reads the struck dose as given");
});

// The re-fold replays a stop, the give completing it, and a strike voiding it, on both charts;
// the tables survive every heal and rebuild, and moving both lines back restores them exactly.
db_test!(a_stat_line_converges_and_moves_back, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let given_set = given_stat(&c, w).await.set;
    let struck_set = struck_stat(&c, w).await.set;
    let before = settle(&c, &MEDS).await;
    admit(&c, &peer_move_of(&c, &k, w.a, w.b, 0, &given_set).await).await;
    assert_converged(&c, &MEDS, &given_set, "a given stat line moved to B").await;
    admit(&c, &peer_move_of(&c, &k, w.a, w.b, 0, &struck_set).await).await;
    assert_converged(&c, &MEDS, &struck_set, "a struck stat line moved to B").await;
    admit(&c, &peer_move_of(&c, &k, w.b, w.a, 0, &given_set).await).await;
    admit(&c, &peer_move_of(&c, &k, w.b, w.a, 0, &struck_set).await).await;
    assert_same(&snapshot(&c, &MEDS).await, &before, "moved back");
});
