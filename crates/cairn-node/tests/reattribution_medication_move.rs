//! A medication LINE moves through this node's own door, and both charts read right (#1219;
//! ADR-0118 decision 1; slice 4b). The door (db/091 section 5) and the re-fold are stream-general:
//! they read `cairn_statement_of`, whose medication branch (db/095 over db/096) is the line, every
//! thread of one restore lineage on the chart with everything that hangs off it. So these tests
//! hold what a clinician sees after the move: the list on each chart (`list_patient_medications`,
//! with its wrong-chart signals), the per-thread doors that ask which chart a thread is on (the
//! #192 guard, db/031, and the attestation door, db/034), and convergence.
//!
//! No test here moves a line holding a STANDING given dose through the local door: the local
//! door refuses one that does not say who received it (Task 3). The convergence test moves its
//! given dose and strike with a PEER's move, which is admitted as stated (ADR-0118 decision 9).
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

use cairn_medication_view::{MedicationStatus, PatientMedicationList};
use cairn_node::db;
use cairn_node::medication::read::list_patient_medications;
use cairn_node::medication::{
    attest_medication_thread, cease_medication, change_dose, withhold_medication, AttestParams,
    CeaseMedicationInput, ChangeDoseInput,
};
use cairn_node::node_key::NodeKey;
use convergence_kit::{assert_converged, assert_same, settle, snapshot};
use countersign_door_kit::refused;
use countersign_kit::{admit, case, peer_move_of};
use medication_line_kit::{
    event_ids_of_thread, given, line, reconcile, restored, strike, try_authored,
};
use reattribution_kit::{mv_set, world, World};
use tokio_postgres::Client;
use uuid::Uuid;

const ORIGIN: &str = "test-node";

/// The window's medication list for `chart`, as the clinician's list reads it.
async fn meds(c: &Client, chart: Uuid) -> PatientMedicationList {
    list_patient_medications(c, chart)
        .await
        .unwrap_or_else(|e| panic!("the medication list of {chart}: {e:#}"))
}

/// The threads every row of `l` holds, sorted.
fn threads(l: &PatientMedicationList) -> Vec<Uuid> {
    let mut v: Vec<Uuid> = l
        .rows
        .iter()
        .flat_map(|r| r.members.iter().map(|m| m.medication_id))
        .collect();
    v.sort();
    v
}

/// The status of the row holding `thread` on `l`.
fn status_of(l: &PatientMedicationList, thread: Uuid) -> MedicationStatus {
    l.rows
        .iter()
        .find(|r| r.members.iter().any(|m| m.medication_id == thread))
        .unwrap_or_else(|| panic!("no row holds thread {thread}"))
        .status
}

/// `ids` without `gone`.
fn without(ids: &[Uuid], gone: &[Uuid]) -> Vec<Uuid> {
    ids.iter()
        .copied()
        .filter(|id| !gone.contains(id))
        .collect()
}

/// The move door's refusal of a set that leaves `id` out.
fn leaves_out(id: Uuid) -> String {
    format!(
        "the move leaves out event {id}, which belongs to the same statement; a statement moves whole"
    )
}

/// A count over `sql`, which binds `$1` as a text array of uuids.
async fn count(c: &Client, sql: &str, ids: &[Uuid]) -> i64 {
    let ids: Vec<String> = ids.iter().map(Uuid::to_string).collect();
    c.query_one(sql, &[&ids]).await.unwrap().get(0)
}

/// No wrong-chart signal for the line on either chart: no row of it raises one, nothing is
/// listed elsewhere or missing, no conflict flag names its threads and no stray-chart row names
/// either chart.
async fn assert_no_wrong_chart_signal(c: &Client, w: &World, line_threads: &[Uuid]) {
    let (a, b) = (meds(c, w.a).await, meds(c, w.b).await);
    for r in &b.rows {
        assert!(
            !r.wrong_chart.patient_conflict,
            "B raises a patient conflict"
        );
        assert!(!r.wrong_chart.outside_set, "B raises outside-set");
    }
    assert!(
        a.elsewhere.is_empty() && b.elsewhere.is_empty(),
        "listed elsewhere"
    );
    assert!(
        a.groups_missing_from_chart.is_empty() && b.groups_missing_from_chart.is_empty(),
        "a group missing from its chart"
    );
    let flags = count(
        c,
        "SELECT count(*) FROM medication_patient_conflict_flag \
          WHERE medication_id = ANY($1::text[]::uuid[])",
        line_threads,
    )
    .await;
    assert_eq!(flags, 0, "the move raised a patient-conflict flag");
    let stray = count(
        c,
        "SELECT count(*) FROM medication_thread_stray_chart \
          WHERE standing_patient = ANY($1::text[]::uuid[]) \
             OR asserted_patient = ANY($1::text[]::uuid[])",
        &[w.a, w.b],
    )
    .await;
    assert_eq!(stray, 0, "the move left a stray-chart row");
}

db_test!(a_line_moves_whole, |c| {
    let w = world(&c).await;
    let l = line(&mut c, &w, w.a).await;
    mv_set(&mut c, &w, w.a, w.b, &l.all())
        .await
        .expect("the mover's own whole line moves");
    assert!(meds(&c, w.a).await.rows.is_empty(), "A lists the line");
    let b = meds(&c, w.b).await;
    assert_eq!(b.rows.len(), 1, "B lists the line once");
    assert_eq!(threads(&b), vec![l.thread]);
    assert_eq!(
        (
            b.rows[0].dose_amount.as_deref(),
            b.rows[0].dose_unit.as_deref()
        ),
        (Some("50"), Some("mg")),
        "B reads the changed dose"
    );
    assert_no_wrong_chart_signal(&c, &w, &[l.thread]).await;
});

db_test!(leaving_out_any_event_is_refused_by_name, |c| {
    let w = world(&c).await;
    let l = line(&mut c, &w, w.a).await;
    for id in l.all() {
        refused(
            mv_set(&mut c, &w, w.a, w.b, &without(&l.all(), &[id]))
                .await
                .map(drop),
            &leaves_out(id),
        );
    }
});

// Review Focus 1: the restore line and the line it replaced are one statement.
db_test!(a_restored_line_moves_with_its_replacement, |c| {
    let w = world(&c).await;
    let r = restored(&mut c, &w, w.a).await;
    let restore_events = event_ids_of_thread(&c, r.restore_thread).await;
    assert_eq!(restore_events, vec![r.restore_event]);
    // Leaving out ANY event of the lineage is refused by name (the restore thread's one event
    // among them).
    for id in r.all() {
        refused(
            mv_set(&mut c, &w, w.a, w.b, &without(&r.all(), &[id]))
                .await
                .map(drop),
            &leaves_out(id),
        );
    }
    mv_set(&mut c, &w, w.a, w.b, &r.all())
        .await
        .expect("the restored line moves with its replacement");
    assert!(meds(&c, w.a).await.rows.is_empty(), "A lists either line");
    let b = meds(&c, w.b).await;
    let mut both = vec![r.original.thread, r.restore_thread];
    both.sort();
    assert_eq!(threads(&b), both, "B lists both lines");
    assert_eq!(status_of(&b, r.original.thread), MedicationStatus::Ceased);
    assert_eq!(status_of(&b, r.restore_thread), MedicationStatus::Active);
    let version_on: String = c
        .query_one(
            "SELECT patient_id::text FROM medication_set_aside WHERE version_id = $1::text::uuid",
            &[&r.version.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        version_on,
        w.b.to_string(),
        "the version reads beside its thread"
    );
    assert_no_wrong_chart_signal(&c, &w, &both).await;
});

/// `got` is a refusal naming the chart it was filed under and the thread.
fn refused_under(got: anyhow::Result<Uuid>, chart: Uuid, thread: Uuid, what: &str) {
    match got {
        Ok(_) => panic!("{what} filed under the chart it left was admitted"),
        Err(e) => {
            let e = format!("{e:#}");
            assert!(
                e.contains(&chart.to_string()) && e.contains(&thread.to_string()),
                "{what}: the refusal names neither the chart nor the thread: {e}"
            );
        }
    }
}

/// A dose change, a hold, a sign-off and a stop of `thread`, each filed under `chart`, as the
/// orchestrators write them (the world's human authors each). Returns the four results in that
/// order.
async fn four_writes(
    c: &mut Client,
    w: &World,
    chart: Uuid,
    thread: Uuid,
) -> [(anyhow::Result<Uuid>, &'static str); 4] {
    let author = w.author();
    let dose = ChangeDoseInput {
        dose_amount: Some("75"),
        dose_unit: Some("mg"),
        effective: None,
        effective_precision: None,
        info_source: "clinician-observed",
        reason: None,
    };
    let d = change_dose(
        c,
        &w.node_sk,
        &w.node_kid,
        ORIGIN,
        chart,
        thread,
        &dose,
        Some(&author),
        None,
    )
    .await;
    let h = withhold_medication(
        c,
        NodeKey::Full(&w.node_sk),
        &w.node_kid,
        ORIGIN,
        chart,
        thread,
        &medication_kit::until_reviewed("nil by mouth"),
        Some(&author),
    )
    .await;
    let attest = AttestParams {
        human_sk: &w.human_sk,
        human_kid: &w.human_kid,
        basis: None,
        note: None,
    };
    let s = attest_medication_thread(c, &w.node_sk, ORIGIN, &attest, chart, thread).await;
    let stop = CeaseMedicationInput {
        stopped: None,
        stopped_precision: None,
        reason: Some("no longer indicated"),
    };
    let x = cease_medication(
        c,
        NodeKey::Full(&w.node_sk),
        &w.node_kid,
        ORIGIN,
        chart,
        thread,
        &stop,
        Some(&author),
        None,
    )
    .await;
    [
        (d, "a dose change"),
        (h, "a hold"),
        (s, "a sign-off"),
        (x, "a stop"),
    ]
}

db_test!(the_moved_line_is_written_to_where_it_is_now, |c| {
    let w = world(&c).await;
    let l = line(&mut c, &w, w.a).await;
    mv_set(&mut c, &w, w.a, w.b, &l.all())
        .await
        .expect("the line moves");
    // Under the chart it left, every per-thread door refuses: the thread is on B now. The #192
    // guard (db/031) refuses all but the sign-off (db/034's door), and says how a line moves.
    for (got, what) in four_writes(&mut c, &w, w.a, l.thread).await {
        if what != "a sign-off" {
            let e = got.as_ref().map_err(|e| format!("{e:#}")).err();
            assert!(
                e.as_deref()
                    .is_some_and(|e| e.contains("only a reattribution moves a line")),
                "{what}: the #192 refusal does not say how a line moves: {e:?}"
            );
        }
        refused_under(got, w.a, l.thread, what);
    }
    // Under the chart it is on now, all four are admitted.
    for (got, what) in four_writes(&mut c, &w, w.b, l.thread).await {
        got.unwrap_or_else(|e| panic!("{what} on B: {e:#}"));
    }
    // A given dose and a strike of it (db/082's doors): each is refused under the chart the line
    // left, in its door's own words (the given's names the line; the strike's names the dose it
    // strikes, a given of this line only on B), and admitted under B.
    let on_a = given_kit::given(&c, &w.node_kid, w.a, l.thread, None).await;
    let e = try_authored(&mut c, &w, vec![on_a])
        .await
        .expect_err("a given dose filed under the chart it left was admitted");
    assert!(
        e.contains(&format!(
            "medication_id {} is not a medication on this chart",
            l.thread
        )),
        "a given dose: the refusal does not name the line: {e}"
    );
    let dose = given(&mut c, &w, w.b, l.thread).await;
    let strike_on_a = given_kit::retraction(&c, &w.node_kid, w.a, l.thread, dose, None).await;
    let e = try_authored(&mut c, &w, vec![strike_on_a])
        .await
        .expect_err("a strike filed under the chart the line left was admitted");
    assert!(
        e.contains(&format!(
            "target {dose} is not a given dose of this line on this chart"
        )),
        "a strike: the refusal does not name the dose: {e}"
    );
    strike(&mut c, &w, w.b, l.thread, dose).await;
    let b = meds(&c, w.b).await;
    assert_eq!(status_of(&b, l.thread), MedicationStatus::Ceased);
    assert!(meds(&c, w.a).await.rows.is_empty(), "A lists the line");
    assert_no_wrong_chart_signal(&c, &w, &[l.thread]).await;
});

db_test!(a_reconciliation_event_cannot_be_named, |c| {
    let w = world(&c).await;
    let (x, y) = (line(&mut c, &w, w.a).await, line(&mut c, &w, w.a).await);
    let rec = reconcile(&mut c, &w, w.a, x.thread, y.thread).await;
    refused(
        mv_set(&mut c, &w, w.a, w.b, &[rec]).await.map(drop),
        "cannot be moved in this build",
    );
});

// The set holding a given dose moves by a PEER's move (admitted as stated), never through the
// local door (see the module header).
db_test!(the_move_converges_and_moves_back, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let r = restored(&mut c, w, w.a).await;
    let dose = given(&mut c, w, w.a, r.restore_thread).await;
    let struck = strike(&mut c, w, w.a, r.restore_thread, dose).await;
    let mut set = r.all();
    set.extend([dose, struck]);
    set.sort();
    let prefixes = ["clinical.medication"];
    let before = settle(&c, &prefixes).await;
    admit(&c, &peer_move_of(&c, &k, w.a, w.b, 0, &set).await).await;
    assert!(meds(&c, w.a).await.rows.is_empty(), "A lists the line");
    assert_eq!(meds(&c, w.b).await.rows.len(), 2, "B lists both lines");
    assert_converged(&c, &prefixes, &set, "a restored line moved to B").await;
    admit(&c, &peer_move_of(&c, &k, w.b, w.a, 0, &set).await).await;
    assert_same(&snapshot(&c, &prefixes).await, &before, "moved back");
});
