//! A moved allergy line is read, corrected, withdrawn and counted on the chart it is on NOW
//! (#1219; ADR-0118; design "Design — 4a" §4). The projections already follow a move (the
//! re-fold rebuilds both charts' rows); these tests hold the readers OUTSIDE them: the two doors
//! that ask "is the target on this chart" (db/074's `correction-of` check, db/075's
//! `cairn_allergy_target_type`) and the window's count of allergy events it cannot read
//! (`cairn_allergy_unreadable_count`, db/095). Without them a moved line could be corrected only
//! on the chart it left, and an unreadable one would be said on the wrong chart.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

#[path = "common/allergy_line_kit.rs"]
mod allergy_line_kit;
mod common;
#[path = "common/convergence_kit.rs"]
mod convergence_kit;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;
#[macro_use]
#[path = "common/countersign_door_kit.rs"]
mod countersign_door_kit;

use allergy_line_kit::{entry, line, none, statement_of, try_entry, try_retraction};
use cairn_node::allergy::read::{list_patient_allergies, PatientAllergies};
use cairn_node::db;
use convergence_kit::{assert_converged, assert_same, settle, snapshot};
use countersign_door_kit::refused;
use countersign_kit::{admit, case, peer_move_of};
use reattribution_kit::{mv_set, world};
use tokio_postgres::Client;
use uuid::Uuid;

/// The window's allergy list for `chart`, as the clinician's strip reads it.
async fn list(c: &Client, chart: Uuid) -> PatientAllergies {
    list_patient_allergies(c, chart)
        .await
        .unwrap_or_else(|e| panic!("the allergy list of {chart}: {e:#}"))
}

/// Every event id the list carries (entries, "none known", de-labels, withdrawals), sorted.
fn listed(l: &PatientAllergies) -> Vec<Uuid> {
    let mut ids: Vec<Uuid> = l.entries.iter().map(|r| r.event_id).collect();
    ids.extend(l.none.iter().map(|r| r.event_id));
    ids.extend(l.challenges.iter().map(|r| r.event_id));
    ids.extend(l.retractions.iter().map(|r| r.event_id));
    ids.sort();
    ids
}

/// The two db/074 / db/075 refusals of a target that is not on the chart the event is filed under.
const NOT_AN_ENTRY_HERE: &str = "is not an allergy entry on this chart";
const NOT_A_TARGET_HERE: &str = "is not an allergy entry, none statement or de-label on this chart";

db_test!(after_the_move_the_line_reads_on_the_new_chart_only, |c| {
    let w = world(&c).await;
    let l = line(&mut c, &w, w.a).await;
    mv_set(&mut c, &w, w.a, w.b, &l.all())
        .await
        .expect("the mover's own whole line moves");
    assert!(
        listed(&list(&c, w.a).await).is_empty(),
        "A lists none of it"
    );
    let b = list(&c, w.b).await;
    assert_eq!(listed(&b), l.all(), "B lists all of it");
    assert_eq!(b.challenges.len(), 1, "the de-label is on B");
    assert_eq!(b.retractions.len(), 2, "both withdrawals are on B");
});

db_test!(
    a_moved_line_is_corrected_and_retracted_where_it_is_now,
    |c| {
        let w = world(&c).await;
        let moved = entry(&mut c, &w, w.a, "penicillin", None).await;
        mv_set(&mut c, &w, w.a, w.b, &[moved])
            .await
            .expect("the entry moves");
        // On the chart it left, both doors refuse: the target is no longer there.
        refused(
            try_entry(&mut c, &w, w.a, "penicillin", Some(moved))
                .await
                .map(drop),
            NOT_AN_ENTRY_HERE,
        );
        refused(
            try_retraction(&mut c, &w, w.a, moved).await.map(drop),
            NOT_A_TARGET_HERE,
        );
        // On the chart it is on now, both are admitted.
        let correction = try_entry(&mut c, &w, w.b, "amoxicillin", Some(moved))
            .await
            .expect("a correction of the moved entry, on B");
        try_retraction(&mut c, &w, w.b, moved)
            .await
            .expect("a withdrawal of the moved entry, on B");
        let b = list(&c, w.b).await;
        assert_eq!(b.entries.len(), 2, "the entry and its correction");
        assert!(b
            .entries
            .iter()
            .any(|r| r.corrects == Some(moved) && r.event_id == correction));
        assert_eq!(b.retractions.len(), 1);
    }
);

// Review Focus 4: a correction written on the destination joins the line there, and the whole
// line (with it) moves back.
db_test!(moved_back_after_a_correction_on_the_destination, |c| {
    let w = world(&c).await;
    let first = entry(&mut c, &w, w.a, "penicillin", None).await;
    mv_set(&mut c, &w, w.a, w.b, &[first])
        .await
        .expect("the entry moves");
    let correction = entry(&mut c, &w, w.b, "amoxicillin", Some(first)).await;
    let mut both = vec![first, correction];
    both.sort();
    assert_eq!(
        statement_of(&c, first).await,
        both,
        "the correction joined the line"
    );
    mv_set(&mut c, &w, w.b, w.a, &both)
        .await
        .expect("the corrected line moves back");
    assert_eq!(
        listed(&list(&c, w.a).await),
        both,
        "A lists the corrected line"
    );
    assert!(listed(&list(&c, w.b).await).is_empty(), "B lists nothing");
});

// Review Focus 3: a chart that says "no known drug allergies" can receive an allergy; the strip
// lists both and the view shows the clash, as on paper (no door refuses it, no read fails).
db_test!(moved_onto_a_chart_that_says_no_known_allergies, |c| {
    let w = world(&c).await;
    let nkda = none(&mut c, &w, w.b).await;
    let e = entry(&mut c, &w, w.a, "penicillin", None).await;
    mv_set(&mut c, &w, w.a, w.b, &[e])
        .await
        .expect("an allergy moves onto a chart that says none known");
    let b = list(&c, w.b).await;
    assert_eq!(
        b.entries.iter().map(|r| r.event_id).collect::<Vec<_>>(),
        vec![e]
    );
    assert_eq!(
        b.none.iter().map(|r| r.event_id).collect::<Vec<_>>(),
        vec![nkda]
    );
});

// The count is read with the window's own rights: `cairn_window` holds no grant on the overlay
// table `event_reattribution`, which the count must read to find an event moved to the chart.
db_test!(
    an_unreadable_moved_allergy_is_counted_on_the_destination,
    |c| {
        let k = case(&mut c).await;
        let w = &k.w;
        let e = entry(&mut c, w, w.a, "penicillin", None).await;
        admit(&c, &peer_move_of(&c, &k, w.a, w.b, 0, &[e]).await).await;
        // This node "cannot read" the entry: its projection row is gone (no custody, or shredded).
        c.execute(
            "DELETE FROM clinical_allergy WHERE event_id = $1::text::uuid",
            &[&e.to_string()],
        )
        .await
        .unwrap();
        // Its own statement, never batched with anything (SET; BEGIN in one batch is a trap).
        c.batch_execute("SET ROLE cairn_window").await.unwrap();
        let role: String = c
            .query_one("SELECT current_user::text", &[])
            .await
            .unwrap()
            .get(0);
        let (on_b, on_a) = (
            list_patient_allergies(&c, w.b).await,
            list_patient_allergies(&c, w.a).await,
        );
        c.batch_execute("RESET ROLE").await.unwrap();
        assert_eq!(role, "cairn_window");
        let on_b = on_b.unwrap_or_else(|e| panic!("B's list as cairn_window: {e:#}"));
        let on_a = on_a.unwrap_or_else(|e| panic!("A's list as cairn_window: {e:#}"));
        assert_eq!(on_b.unreadable, 1, "counted on the chart it is on now");
        assert_eq!(on_a.unreadable, 0, "not on the chart it left");
    }
);

db_test!(the_move_converges_and_moves_back, |c| {
    let w = world(&c).await;
    let l = line(&mut c, &w, w.a).await;
    let prefixes = ["clinical.allergy"];
    let before = settle(&c, &prefixes).await;
    mv_set(&mut c, &w, w.a, w.b, &l.all())
        .await
        .expect("the line moves");
    assert_converged(&c, &prefixes, &l.all(), "an allergy line moved to B").await;
    mv_set(&mut c, &w, w.b, w.a, &l.all())
        .await
        .unwrap_or_else(|e| panic!("the line moves back: {e}"));
    assert_same(&snapshot(&c, &prefixes).await, &before, "moved back");
});
