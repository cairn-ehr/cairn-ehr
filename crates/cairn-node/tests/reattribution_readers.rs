//! The readers of an event's chart outside the projections, after a reattribution (slice 2,
//! Task 7; ADR-0118 "Consequences"). Each reads the chart a note reads under NOW, except where a
//! sensitivity grade names the note itself: that grade follows the note (it was filed on the
//! chart the note sat on when it was graded, and a move must never strip it).
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

mod common;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;

use cairn_event::note_attestation::{VouchAct, VouchRole};
use cairn_event::sensitivity::SubjectKind;
use cairn_node::db;
use cairn_node::sensitivity::assert_sensitivity;
use common::cs;
use note_vouch_kit::{address_hex, member, submit_vouch, Vouch, ORIGIN};
use reattribution_kit::*;
use tokio_postgres::Client;
use uuid::Uuid;

/// The grade a reader is shown for `event`.
async fn grade_of(c: &Client, event: Uuid) -> String {
    c.query_one(
        "SELECT grade FROM cairn_effective_sensitivity($1::text::uuid)",
        &[&event.to_string()],
    )
    .await
    .unwrap()
    .get(0)
}

async fn grade(c: &mut Client, w: &World, chart: Uuid, kind: SubjectKind, subject: Uuid, g: &str) {
    assert_sensitivity(
        c,
        &w.node_sk,
        &w.node_kid,
        ORIGIN,
        chart,
        kind,
        subject,
        g,
        Some("fixture"),
    )
    .await
    .unwrap_or_else(|e| panic!("the grade is admitted: {e:#}"));
}

/// After a move, an addendum to the moved note is written on the chart it was moved to, and
/// refused on the chart it left (db/064 rule 6a reads the effective chart).
#[tokio::test]
async fn an_addendum_to_a_moved_note_belongs_to_its_new_chart() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let root = signed(&mut c, &w, w.a, None).await;
    mv(&mut c, &w, root, w.b)
        .await
        .expect("the move is admitted");

    let on_b = signed(&mut c, &w, w.b, Some(root)).await;
    let listed = cairn_node::note::read::list_patient_notes(&c, w.b)
        .await
        .unwrap();
    assert!(
        listed
            .notes
            .iter()
            .any(|n| n.event_id == on_b && n.addendum_to == Some(root)),
        "the addendum reads on B under its root"
    );
    let on_a = try_signed(&mut c, &w, w.a, Some(root)).await;
    assert!(
        on_a.is_err(),
        "an addendum to the moved note is refused on the chart it left: {on_a:?}"
    );
}

/// A moved part is signed off on its new chart (db/071's filing rule reads the effective chart),
/// and a sign-off filed under the chart it left is refused.
#[tokio::test]
async fn a_moved_part_is_signed_off_on_its_new_chart() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let (root, _vouch, _addendum) = compound(&mut c, &w, w.a).await;
    mv(&mut c, &w, root, w.b)
        .await
        .expect("the move is admitted");
    let zed = member(&c, "zed", "Dr Zed", "registrar").await;
    let address = address_hex(&c, root).await;
    let sign_off = |chart: Uuid| Vouch {
        patient: chart,
        target: root,
        address: address.clone(),
        act: VouchAct::SignOff,
        role: VouchRole::Attested,
        sk: &zed.sk,
        kid: &zed.kid,
    };
    let on_a = submit_vouch(&c, &sign_off(w.a)).await;
    assert!(
        on_a.as_ref()
            .is_err_and(|e| e.contains(&format!("lives on chart {}", w.b))),
        "a sign-off filed under the chart the part left: {on_a:?}"
    );
    let on_b = submit_vouch(&c, &sign_off(w.b))
        .await
        .expect("signed off on B");
    let b = cairn_node::note::read::list_patient_notes(&c, w.b)
        .await
        .unwrap();
    let root_on_b = b
        .notes
        .iter()
        .find(|n| n.event_id == root)
        .expect("root on B");
    assert_eq!(
        root_on_b.vouches.len(),
        2,
        "the author's signature and Zed's ({on_b})"
    );
}

/// Chart-wide grades follow the chart the note reads under; a grade naming the note follows the
/// note; and the chart it left is not coarsened by that grade.
#[tokio::test]
async fn grades_follow_the_chart_except_a_grade_that_names_the_note() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let graded = signed(&mut c, &w, w.a, None).await;
    let plain = signed(&mut c, &w, w.a, None).await;
    let stays = signed(&mut c, &w, w.a, None).await;
    grade(&mut c, &w, w.a, SubjectKind::Event, graded, "restricted").await;
    grade(&mut c, &w, w.a, SubjectKind::Patient, w.a, "sequestered").await;
    grade(&mut c, &w, w.b, SubjectKind::Patient, w.b, "restricted").await;
    assert_eq!(
        grade_of(&c, plain).await,
        "sequestered",
        "A's chart-wide grade before"
    );

    mv(&mut c, &w, graded, w.b)
        .await
        .expect("the graded note moves");
    mv(&mut c, &w, plain, w.b)
        .await
        .expect("the plain note moves");

    assert_eq!(
        grade_of(&c, plain).await,
        "restricted",
        "a moved note takes its new chart's chart-wide grade and loses the old one's (ADR-0118)"
    );
    assert_eq!(
        grade_of(&c, graded).await,
        "restricted",
        "the grade naming the note follows it"
    );
    assert_eq!(
        grade_of(&c, stays).await,
        "sequestered",
        "A keeps its own chart-wide grade"
    );
}

/// A grade naming a note follows it even when the chart it was filed on has no other grade:
/// without `followed`, the moved note would read `routine` on its new chart.
#[tokio::test]
async fn an_event_grade_is_not_stripped_by_a_move() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let graded = signed(&mut c, &w, w.a, None).await;
    let stays = signed(&mut c, &w, w.a, None).await;
    grade(&mut c, &w, w.a, SubjectKind::Event, graded, "sequestered").await;
    mv(&mut c, &w, graded, w.b)
        .await
        .expect("the graded note moves");
    assert_eq!(
        grade_of(&c, graded).await,
        "sequestered",
        "the note keeps its grade on B"
    );
    assert_eq!(
        grade_of(&c, stays).await,
        "routine",
        "the chart it left is not coarsened by a grade whose note moved away"
    );
    // Moved back, it still has it.
    mv(&mut c, &w, graded, w.a)
        .await
        .expect("the note moves back");
    assert_eq!(grade_of(&c, graded).await, "sequestered");
}
