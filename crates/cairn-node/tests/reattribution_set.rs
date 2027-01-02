//! Reattribution slice 5c-2, Task 2 (#1302): several statements move with one signature, all or
//! none (`cairn_node::reattribution_set`; ADR-0127).
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`; the set is
//! moved on the window's own login.

#[path = "common/allergy_line_kit.rs"]
mod allergy_line_kit;
mod common;
#[macro_use]
#[path = "common/exception_marks_kit.rs"]
mod exception_marks_kit;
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
#[allow(unused_macros)]
#[macro_use]
#[path = "common/set_aside_kit.rs"]
mod set_aside_kit;
#[path = "common/sheet_kit.rs"]
mod sheet_kit;

use allergy_line_kit::{entry, statement_of};
use cairn_event::reattribution::DoseReceivedBy;
use cairn_medication_view::ChartSet;
use cairn_node::note::draft::save_part;
use cairn_node::reattribution_set::{move_set, SetEntry, SetFailure, SetMoved};
use common::submit_registration;
use medication_line_kit::{given, line};
use reattribution_kit::{signed, world, World, REASON};
use sheet_kit::hands_of;
use tokio_postgres::Client;
use uuid::Uuid;

/// The whole statement `event` belongs to, as the sheet would have drawn it.
async fn drawn(c: &Client, event: Uuid, dose: Option<DoseReceivedBy>) -> SetEntry {
    SetEntry {
        events: statement_of(c, event).await,
        dose_received_by: dose,
    }
}

async fn go(
    window: &mut Client,
    w: &World,
    charts: &[Uuid],
    entries: &[SetEntry],
) -> Result<Vec<SetMoved>, SetFailure> {
    let charts = ChartSet::new(charts.iter().copied()).unwrap();
    move_set(
        window,
        &w.mover(),
        "set-node",
        &charts,
        w.b,
        REASON,
        entries,
    )
    .await
}

/// The chart each event reads on now.
async fn charts_of(c: &Client, events: &[Uuid]) -> Vec<Uuid> {
    let mut out = vec![];
    for e in events {
        let chart: String = c
            .query_one(
                "SELECT cairn_chart_of(event_id, patient_id)::text FROM event_log \
                  WHERE event_id = $1::text::uuid",
                &[&e.to_string()],
            )
            .await
            .unwrap()
            .get(0);
        out.push(chart.parse().unwrap());
    }
    out
}

async fn moves(c: &Client) -> i64 {
    c.query_one(
        "SELECT count(*) FROM event_log WHERE event_type = 'identity.reattribute.asserted'",
        &[],
    )
    .await
    .unwrap()
    .get(0)
}

db_test!(
    a_note_an_allergy_and_a_line_move_with_one_press,
    |owner, window| {
        let w = world(&owner).await;
        let note = signed(&mut owner, &w, w.a, None).await;
        let first = entry(&mut owner, &w, w.a, "penicillin", None).await;
        let fixed = entry(&mut owner, &w, w.a, "penicillin", Some(first)).await;
        let l = line(&mut owner, &w, w.a).await;
        let set = [
            drawn(&owner, l.hold, None).await,
            drawn(&owner, note, None).await,
            drawn(&owner, first, None).await,
        ];
        let done = go(&mut window, &w, &[w.a], &set).await.unwrap();
        assert_eq!(done.len(), 3);
        assert!(done.iter().all(|m| m.needs == 0 && m.reasons.is_empty()));
        assert_eq!(
            charts_of(&owner, &[note, first, fixed, l.statement, l.sign_off]).await,
            vec![w.b; 5]
        );
        // Each result is its own entry's, in the order given.
        for (m, e) in done.iter().zip(&set) {
            let by: Vec<String> = owner
                .query_one(
                    "SELECT array(SELECT event_id::text FROM event_reattribution \
                                   WHERE by_event = $1::text::uuid ORDER BY event_id)",
                    &[&m.move_id.to_string()],
                )
                .await
                .unwrap()
                .get(0);
            let want: Vec<String> = e.events.iter().map(Uuid::to_string).collect();
            assert_eq!(by, want);
        }
    }
);

// All or none: somebody is adding to the last one, so the floor refuses it.
db_test!(one_refused_leaves_all_where_they_were, |owner, window| {
    let w = world(&owner).await;
    hands_of(&owner, &w, "nia", "Nurse Nia").await;
    let allergy = entry(&mut owner, &w, w.a, "penicillin", None).await;
    let free = signed(&mut owner, &w, w.a, None).await;
    let held = signed(&mut owner, &w, w.a, None).await;
    let set = [
        drawn(&owner, allergy, None).await,
        drawn(&owner, free, None).await,
        drawn(&owner, held, None).await,
    ];
    save_part(
        &owner,
        Uuid::now_v7(),
        w.a,
        "bed-4",
        Some("nia"),
        "half a sentence",
        None,
        Some(held),
    )
    .await
    .unwrap();
    match go(&mut window, &w, &[w.a], &set).await {
        Err(SetFailure::Refused(2, e)) => {
            assert!(format!("{e:#}").contains("still adding"), "{e:#}")
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(moves(&owner).await, 0);
    assert_eq!(
        charts_of(&owner, &[allergy, free, held]).await,
        vec![w.a; 3]
    );
});

// What the person signs for is what they saw: a statement that has grown, one that has left the
// record, and one on a chart that is not this record's file nothing.
db_test!(a_changed_entry_files_nothing, |owner, window| {
    let w = world(&owner).await;
    let free = signed(&mut owner, &w, w.a, None).await;
    let grew = signed(&mut owner, &w, w.a, None).await;
    let set = [
        drawn(&owner, free, None).await,
        drawn(&owner, grew, None).await,
    ];
    signed(&mut owner, &w, w.a, Some(grew)).await;
    let got = go(&mut window, &w, &[w.a], &set).await;
    assert!(matches!(got, Err(SetFailure::Changed(1))), "{got:?}");

    let got = go(&mut window, &w, &[Uuid::now_v7()], &set[..1]).await;
    assert!(matches!(got, Err(SetFailure::Changed(0))), "{got:?}");
    let unheld = SetEntry {
        events: vec![Uuid::now_v7()],
        dose_received_by: None,
    };
    let got = go(&mut window, &w, &[w.a], &[set[0].clone(), unheld]).await;
    assert!(matches!(got, Err(SetFailure::Changed(1))), "{got:?}");
    assert!(go(&mut window, &w, &[w.a], &[]).await.is_err());
    assert_eq!(moves(&owner).await, 0);

    // The one that did not change still can.
    go(&mut window, &w, &[w.a], &set[..1]).await.unwrap();
    let got = go(&mut window, &w, &[w.a], &set[..1]).await;
    assert!(
        matches!(got, Err(SetFailure::Changed(0))),
        "it has left: {got:?}"
    );
});

// Review Focus 3: a record of two linked charts. Each statement moves from the chart it is on.
db_test!(entries_on_two_charts_move_together, |owner, window| {
    let w = world(&owner).await;
    let linked = Uuid::now_v7();
    submit_registration(&owner, &w.node_sk, &w.node_kid, linked, 0).await;
    let here = signed(&mut owner, &w, w.a, None).await;
    let there = signed(&mut owner, &w, linked, None).await;
    let set = [
        drawn(&owner, there, None).await,
        drawn(&owner, here, None).await,
    ];
    let done = go(&mut window, &w, &[w.a, linked], &set).await.unwrap();
    assert_eq!(charts_of(&owner, &[here, there]).await, vec![w.b; 2]);
    for (m, from) in done.iter().zip([linked, w.a]) {
        let filed: String = owner
            .query_one(
                "SELECT patient_id::text FROM event_log WHERE event_id = $1::text::uuid",
                &[&m.move_id.to_string()],
            )
            .await
            .unwrap()
            .get(0);
        assert_eq!(filed, from.to_string(), "the slip is on the chart it left");
    }
});

// A line a dose was given of waits for a second person; the rest does not wait for it.
db_test!(one_that_waits_holds_nothing_up, |owner, window| {
    let w = world(&owner).await;
    let nurse = hands_of(&owner, &w, "nia", "Nurse Nia").await;
    let l = line(&mut owner, &w, w.a).await;
    given(&mut owner, &nurse, w.a, l.thread).await;
    let allergy = entry(&mut owner, &w, w.a, "penicillin", None).await;
    let set = [
        drawn(&owner, l.statement, Some(DoseReceivedBy::Destination)).await,
        drawn(&owner, allergy, None).await,
    ];
    let done = go(&mut window, &w, &[w.a], &set).await.unwrap();
    assert_eq!((done[0].needs, done[1].needs), (1, 0));
    assert!(!done[0].reasons.is_empty());
    assert_eq!(
        charts_of(&owner, &[l.statement, allergy]).await,
        vec![w.a, w.b]
    );
});
