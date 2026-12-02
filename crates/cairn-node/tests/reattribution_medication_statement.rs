//! `cairn_statement_of` for a medication event (db/095's branch over db/096; #1219, ADR-0118
//! decision 1). A medication LINE is one statement: every thread of one restore lineage on the
//! chart (the original line and every line restored in its place), every event that hangs off
//! one of those threads (dose changes, holds, releases, sign-offs, givens and their strikes, a
//! stop), every set-aside version beside one of them and every check of such a version. It is
//! the same set from any member, stays inside one chart, and fails closed: a reconciliation or
//! separation (it names two lines), an event this node cannot read, and a peer's event whose
//! payload names no thread are in no line and have no statement.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG` (a skipped run prints `skipped:`), serialized via
//! `db::test_serial_guard`.

#[path = "common/allergy_line_kit.rs"]
mod allergy_line_kit;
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

use allergy_line_kit::statement_of;
use cairn_event::medication::{
    render_version_checked_twin, version_checked_body, VersionChecked, VERSION_CHECKED_EVENT_TYPE,
    VERSION_CHECKED_SCHEMA,
};
use cairn_event::EventBody;
use cairn_node::db;
use countersign_kit::{admit, case, peer_move_of};
use medication_line_kit::{
    authored, event_ids_of_thread, given, line, reconcile, restored, separate, strike,
    version_and_check,
};
use reattribution_kit::{world, World};
use serde_json::{json, Value};
use tokio_postgres::Client;
use uuid::Uuid;

/// The connection string, or `None` after printing `skipped:` (the gate's evidence rule).
fn base() -> Option<String> {
    let cs = common::cs();
    if cs.is_none() {
        eprintln!("skipped: set CAIRN_TEST_PG");
    }
    cs
}

fn sorted(mut v: Vec<Uuid>) -> Vec<Uuid> {
    v.sort();
    v
}

/// `ids` without `gone`.
fn without(ids: &[Uuid], gone: Uuid) -> Vec<Uuid> {
    ids.iter().copied().filter(|id| *id != gone).collect()
}

#[tokio::test]
async fn from_every_event_of_a_line_it_is_the_whole_line() {
    let Some(base) = base() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let l = line(&mut c, &w, w.a).await;
    // The fixture names every event of the thread (so "the whole line" is not just the kit's).
    assert_eq!(event_ids_of_thread(&c, l.thread).await, l.all());
    for id in l.all() {
        assert_eq!(statement_of(&c, id).await, l.all(), "from {id}");
    }
}

// Review Focus 1: a restore replaces a line, and the version, its check, the stop and the restore
// line are one statement with it, from any of them.
#[tokio::test]
async fn a_restored_line_is_one_statement_from_any_event() {
    let Some(base) = base() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let r = restored(&mut c, &w, w.a).await;
    assert_eq!(
        r.all().len(),
        9,
        "five of the original, version, check, stop, restore"
    );
    for id in r.all() {
        assert_eq!(statement_of(&c, id).await, r.all(), "from {id}");
    }
}

// Review F1: a peer may send two versions sharing one version_id (db/080), each beside its own
// line, and one restore of that id then replaces BOTH lines. The three threads are one line, so
// the statement is the same from any of them: a walk that only goes up then down from its
// argument would miss Y when started from X, and a move named from X would leave Y behind.
#[tokio::test]
async fn two_lines_restored_as_one_are_one_statement_from_any_event() {
    let Some(base) = base() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let x = line(&mut c, &w, w.a).await;
    let y = line(&mut c, &w, w.a).await;
    let version = Uuid::now_v7();
    let beside_x =
        set_aside_kit::version_body(&c, &w.node_kid, w.a, version, x.thread, |_| {}).await;
    let vx = authored(&mut c, &w, vec![beside_x]).await[0];
    // The second version reuses the id, so only the remote door admits it.
    let beside_y =
        set_aside_kit::version_body(&c, &w.node_kid, w.a, version, y.thread, |_| {}).await;
    let vy = peer(&c, &w, &beside_y).await;
    // The restore owes a stop for each companion (db/080), all in one transaction.
    let stop_x = med_restore_kit::stop_body(&c, &w.node_kid, w.a, x.thread).await;
    let stop_y = med_restore_kit::stop_body(&c, &w.node_kid, w.a, y.thread).await;
    let r = med_restore_kit::restore_body_on(&c, &w.node_kid, w.a, version, Uuid::now_v7()).await;
    let ids = authored(&mut c, &w, vec![stop_x, stop_y, r]).await;
    let want = sorted([x.all(), y.all(), vec![vx, vy], ids.clone()].concat());
    for (what, id) in [("X", x.statement), ("Y", y.dose_change), ("R", ids[2])] {
        assert_eq!(statement_of(&c, id).await, want, "from an event of {what}");
    }
}

// Review F3(a): a check hangs off the version with its version_id on ITS OWN chart, even when
// another chart holds a version with the same id beside a lower thread.
#[tokio::test]
async fn a_check_hangs_off_the_version_on_its_own_chart() {
    let Some(base) = base() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let r = restored(&mut c, &w, w.a).await;
    let elsewhere =
        set_aside_kit::version_body(&c, &w.node_kid, w.b, r.version, Uuid::from_u128(1), |_| {})
            .await;
    peer(&c, &w, &elsewhere).await;
    // Without the second row the chart preference below is never exercised.
    let versions: i64 = c
        .query_one(
            "SELECT count(*) FROM medication_set_aside WHERE version_id = $1::text::uuid",
            &[&r.version.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(versions, 2, "both versions sharing the id are projected");
    assert_eq!(statement_of(&c, r.checked).await, r.all());
}

// Review F3(b): a peer's move took the version alone to B. Its check, left on A, still finds the
// version (on another chart now) and so the thread it was set aside beside: it stays in that
// line's statement on A, never '{}'. The version on B is a statement of its own there.
#[tokio::test]
async fn a_check_left_behind_by_its_version_is_a_statement_of_its_own() {
    let Some(base) = base() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let k = case(&mut c).await;
    let l = line(&mut c, &k.w, k.w.a).await;
    let (_, version_event, checked) = version_and_check(&mut c, &k.w, k.w.a, l.thread).await;
    admit(
        &c,
        &peer_move_of(&c, &k, k.w.a, k.w.b, 0, &[version_event]).await,
    )
    .await;
    let on_a = sorted([l.all(), vec![checked]].concat());
    assert_eq!(statement_of(&c, checked).await, on_a, "the check, on A");
    assert_eq!(
        statement_of(&c, version_event).await,
        vec![version_event],
        "the version, on B"
    );
}

// Not guaranteed (ADR-0122, #1289): a restore edge needs the set-aside version AND the restore
// on the same chart, as db/080's lineage does for the chart's read. A peer's move that takes
// the version alone leaves the stopped original and its replacement as two statements on A.
// Pinned as it stands, so a change to either chart test in db/096's edge is a decision.
#[tokio::test]
async fn a_version_a_peer_moved_alone_cuts_a_restored_line_in_two() {
    let Some(base) = base() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let k = case(&mut c).await;
    let r = restored(&mut c, &k.w, k.w.a).await;
    assert_eq!(statement_of(&c, r.restore_event).await, r.all(), "whole");
    admit(
        &c,
        &peer_move_of(&c, &k, k.w.a, k.w.b, 0, &[r.version_event]).await,
    )
    .await;
    assert_eq!(
        statement_of(&c, r.restore_event).await,
        vec![r.restore_event],
        "the replacement, alone"
    );
    // The check still hangs off the original's thread (its version is held, on B).
    let original = sorted([r.original.all(), vec![r.checked, r.stop]].concat());
    assert_eq!(statement_of(&c, r.original.statement).await, original);
}

#[tokio::test]
async fn a_second_line_on_the_chart_is_not_part_of_it() {
    let Some(base) = base() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let first = line(&mut c, &w, w.a).await;
    let second = line(&mut c, &w, w.a).await;
    assert_eq!(statement_of(&c, first.statement).await, first.all());
    assert_eq!(statement_of(&c, second.dose_change).await, second.all());
}

#[tokio::test]
async fn a_given_dose_and_its_strike_are_part_of_the_line() {
    let Some(base) = base() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let l = line(&mut c, &w, w.a).await;
    let g = given(&mut c, &w, w.a, l.thread).await;
    let s = strike(&mut c, &w, w.a, l.thread, g).await;
    let want = sorted([l.all(), vec![g, s]].concat());
    for id in &want {
        assert_eq!(statement_of(&c, *id).await, want, "from {id}");
    }
}

// A reconciliation or separation names two lines; moving it with either would take the other's
// claim along. It is in no line and has no statement.
#[tokio::test]
async fn a_reconciliation_event_has_no_statement_and_is_in_no_line() {
    let Some(base) = base() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let x = line(&mut c, &w, w.a).await;
    let y = line(&mut c, &w, w.a).await;
    let joined = reconcile(&mut c, &w, w.a, x.thread, y.thread).await;
    let parted = separate(&mut c, &w, w.a, x.thread, y.thread).await;
    // db/033's floor admits extra payload keys, so a peer's reconciliation can also carry a
    // `medication_id` naming one of the lines: still in no line (db/096 excludes it by type).
    let (xs, ys) = (x.thread.to_string(), y.thread.to_string());
    let payload = json!({"subject_a": xs, "subject_b": ys, "provenance": "clinician-judgment",
                         "reason": null, "medication_id": xs});
    let body = peer_body(
        &c,
        &w,
        "clinical.medication-reconciliation.asserted",
        "clinical.medication-reconciliation/1",
        payload,
        "reconciled".into(),
    )
    .await;
    let named = peer(&c, &w, &body).await;
    for (what, id) in [
        ("the reconciliation", joined),
        ("the separation", parted),
        ("a peer's reconciliation naming a thread", named),
    ] {
        assert_eq!(statement_of(&c, id).await, Vec::<Uuid>::new(), "{what}");
    }
    assert_eq!(statement_of(&c, x.statement).await, x.all());
    assert_eq!(statement_of(&c, y.statement).await, y.all());
}

// A peer's version whose companion thread is not held here (an orphan, db/079 §2) hangs off a
// thread with nothing else on it: a statement of its own.
#[tokio::test]
async fn an_orphan_version_is_a_statement_of_its_own() {
    let Some(base) = base() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let body =
        set_aside_kit::version_body(&c, &w.node_kid, w.a, Uuid::now_v7(), Uuid::now_v7(), |_| {})
            .await;
    let version_event = peer(&c, &w, &body).await;
    assert_eq!(statement_of(&c, version_event).await, vec![version_event]);
}

// A peer's check of a version not held here leads to no thread: no statement.
#[tokio::test]
async fn a_checked_event_of_an_unknown_version_has_no_statement() {
    let Some(base) = base() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let v = Uuid::now_v7().to_string();
    let k = VersionChecked {
        version_id: &v,
        info_source: "external-record",
        source_note: None,
    };
    let body = peer_body(
        &c,
        &w,
        VERSION_CHECKED_EVENT_TYPE,
        VERSION_CHECKED_SCHEMA,
        version_checked_body(&k),
        render_version_checked_twin(&k),
    )
    .await;
    let checked = peer(&c, &w, &body).await;
    assert_eq!(statement_of(&c, checked).await, Vec::<Uuid>::new());
}

// An event whose body this node cannot read (no custody: its clear row is gone) cannot be placed
// on a thread. It is in no line, and has no statement of its own.
#[tokio::test]
async fn an_unreadable_event_is_in_no_line() {
    let Some(base) = base() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let l = line(&mut c, &w, w.a).await;
    let gone = c
        .execute(
            "DELETE FROM event_clear WHERE event_id = $1::text::uuid",
            &[&l.dose_change.to_string()],
        )
        .await
        .unwrap();
    assert_eq!(gone, 1, "the dose change was sealed and readable");
    let rest = without(&l.all(), l.dose_change);
    assert_eq!(statement_of(&c, l.statement).await, rest);
    assert_eq!(statement_of(&c, l.dose_change).await, Vec::<Uuid>::new());
}

// Review Focus 4: a peer's event of a medication type this build does not know is admitted
// deferred, never floor-checked, so its `medication_id` may be anything. Reading a line on the
// same chart must neither raise on it nor take it in.
#[tokio::test]
async fn a_malformed_peer_payload_raises_nothing() {
    let Some(base) = base() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let l = line(&mut c, &w, w.a).await;
    let body = peer_body(
        &c,
        &w,
        "clinical.medication-x.asserted",
        "clinical.medication-x/1",
        json!({"medication_id": "not-a-uuid"}),
        "a future medication event".into(),
    )
    .await;
    let odd = peer(&c, &w, &body).await;
    let deferred: bool = c
        .query_one(
            "SELECT EXISTS (SELECT 1 FROM event_deferred WHERE event_id = $1::text::uuid)",
            &[&odd.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert!(deferred, "the unknown type is admitted deferred");
    assert_eq!(statement_of(&c, l.statement).await, l.all());
    assert_eq!(statement_of(&c, odd).await, Vec::<Uuid>::new());
}

// ADR-0122 decision 3: an event of a medication type this build does not know hangs off its
// `medication_id` like any other, so a newer peer's event moves with its line instead of
// staying on the wrong patient's chart. It is admitted deferred, and still a member.
#[tokio::test]
async fn a_peers_event_of_an_unknown_type_is_in_its_line() {
    let Some(base) = base() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let l = line(&mut c, &w, w.a).await;
    let body = peer_body(
        &c,
        &w,
        "clinical.medication-x.asserted",
        "clinical.medication-x/1",
        json!({"medication_id": l.thread.to_string()}),
        "a future medication event".into(),
    )
    .await;
    let odd = peer(&c, &w, &body).await;
    let want = sorted([l.all(), vec![odd]].concat());
    assert_eq!(statement_of(&c, l.statement).await, want, "from the line");
    assert_eq!(statement_of(&c, odd).await, want, "from the unknown event");
}

#[tokio::test]
async fn a_line_is_scoped_to_its_chart() {
    let Some(base) = base() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    // `case` is `world` plus a note on A and a countersigner, which a peer's move builder needs.
    let k = case(&mut c).await;
    let l = line(&mut c, &k.w, k.w.a).await;
    // A peer moved the dose change to B (admitted as stated: the remote door does not judge it).
    admit(
        &c,
        &peer_move_of(&c, &k, k.w.a, k.w.b, 0, &[l.dose_change]).await,
    )
    .await;
    assert_eq!(
        statement_of(&c, l.dose_change).await,
        vec![l.dose_change],
        "on B"
    );
    let rest = without(&l.all(), l.dose_change);
    for id in &rest {
        assert_eq!(statement_of(&c, *id).await, rest, "from {id}, on A");
    }
}

/// A CLEAR body of `event_type` on chart A, as a peer would send it.
async fn peer_body(
    c: &Client,
    w: &World,
    event_type: &str,
    schema: &str,
    payload: Value,
    twin: String,
) -> EventBody {
    EventBody {
        event_id: Uuid::now_v7().to_string(),
        patient_id: w.a.to_string(),
        event_type: event_type.into(),
        schema_version: schema.into(),
        hlc: db::next_hlc(c, "test-node").await.unwrap(),
        t_effective: None,
        signer_key_id: w.node_kid.clone(),
        contributors: json!([{"actor_id": w.node_kid, "role": "recorded"}]),
        payload,
        attachments: vec![],
        plaintext_twin: Some(twin),
        clock_grade: cairn_event::ClockGrade::SelfAsserted,
        safety: None,
    }
}

/// Admit `body` through the sync door (`apply_remote_event`); its event id.
async fn peer(c: &Client, w: &World, body: &EventBody) -> Uuid {
    medication_kit::apply_remote(c, &w.node_sk, body)
        .await
        .unwrap_or_else(|e| panic!("admitted at the remote door: {}", common::db_msg(&e)));
    body.event_id.parse().unwrap()
}
