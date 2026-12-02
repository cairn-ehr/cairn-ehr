//! The move door and the countersign door take any whole statement, not only a note (#1219;
//! ADR-0118 decision 1; db/091 section 5 (d), db/094 check (4)). Both read the ONE definition of a
//! whole statement, `cairn_statement_of` (db/095): an allergy line moves whole, a "none known"
//! statement moves with its withdrawal, a part left behind by a peer's move is a statement of its
//! own on the chart it was left on, and a medication reconciliation (it names two lines) or an
//! allergy this node cannot read is refused by name. The tier (`cairn_reattribution_needs`, db/094)
//! is unchanged: a line a colleague withdrew needs their countersignature.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

#[path = "common/allergy_line_kit.rs"]
mod allergy_line_kit;
mod common;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/medication_kit.rs"]
mod medication_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;
#[macro_use]
#[path = "common/countersign_door_kit.rs"]
mod countersign_door_kit;

use allergy_line_kit::{entry, line, none_with_retraction};
use cairn_event::allergy_overlay::AllergyRetraction;
use cairn_event::reattribution_followup::FollowUp;
use cairn_node::allergy::sign::sign_allergy_retraction;
use cairn_node::db;
use cairn_node::node_key::NodeKey;
use countersign_door_kit::{
    by_the_mover, follow, holder, needs_of_set, ok, refused, stating, submit,
};
use countersign_kit::{admit, case, listed, peer_move_of};
use note_vouch_kit::Member;
use reattribution_kit::{mv_set, world, World};
use tokio_postgres::Client;
use uuid::Uuid;

/// The move door's refusal of a set that leaves `id` out.
fn leaves_out(id: Uuid) -> String {
    format!("the move leaves out event {id}, which belongs to the same statement; a statement moves whole")
}

/// The move door's refusal of a set whose first event has no statement.
fn cannot_move(id: Uuid, event_type: &str) -> String {
    format!(
        "event {id} (type {event_type}) cannot be moved in this build, or it or the statement it belongs to cannot be read on this node"
    )
}

/// Every allergy event (entry, "none known", de-label, withdrawal) a chart's projections hold
/// under `chart`, sorted: what moved, as the clinician's list reads it.
async fn allergy_on(c: &Client, chart: Uuid) -> Vec<Uuid> {
    let ids: Vec<String> = c
        .query_one(
            "SELECT array(SELECT event_id::text FROM ( \
                 SELECT event_id, patient_id FROM clinical_allergy \
                 UNION ALL SELECT event_id, patient_id FROM clinical_allergy_none \
                 UNION ALL SELECT event_id, patient_id FROM clinical_allergy_challenge \
                 UNION ALL SELECT event_id, patient_id FROM clinical_allergy_retraction) t \
               WHERE patient_id = $1::text::uuid ORDER BY event_id)",
            &[&chart.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    ids.iter().map(|s| s.parse().unwrap()).collect()
}

/// Whether every one of `set` reads under `chart` in the allergy projections.
async fn all_on(c: &Client, chart: Uuid, set: &[Uuid]) -> bool {
    let held = allergy_on(c, chart).await;
    set.iter().all(|id| held.contains(id))
}

/// `ids`, sorted.
fn sorted(mut ids: Vec<Uuid>) -> Vec<Uuid> {
    ids.sort();
    ids
}

/// A withdrawal of `target` on chart A, signed by `who` (a colleague, not the mover).
async fn colleagues_retraction(c: &mut Client, w: &World, who: &Member, target: Uuid) -> Uuid {
    let t = target.to_string();
    let r = AllergyRetraction {
        target: &t,
        text: Some("entered in error"),
    };
    sign_allergy_retraction(
        c,
        NodeKey::Full(&w.node_sk),
        &w.node_kid,
        "n",
        w.a,
        &r,
        &who.author(),
    )
    .await
    .expect("the colleague's withdrawal is signed")
}

// ---------------------------------------------------------------------------------------------
// The move door: an allergy line, whole or not at all
// ---------------------------------------------------------------------------------------------

db_test!(an_allergy_line_moves_whole, |c| {
    let w = world(&c).await;
    let l = line(&mut c, &w, w.a).await;
    mv_set(&mut c, &w, w.a, w.b, &l.all())
        .await
        .expect("the mover's own whole line moves");
    assert_eq!(allergy_on(&c, w.b).await, l.all(), "the line is on B");
    assert!(allergy_on(&c, w.a).await.is_empty(), "nothing is left on A");
});

db_test!(leaving_out_any_member_is_refused_by_name, |c| {
    let w = world(&c).await;
    let l = line(&mut c, &w, w.a).await;
    for id in l.all() {
        let rest: Vec<Uuid> = l.all().into_iter().filter(|e| *e != id).collect();
        refused(
            mv_set(&mut c, &w, w.a, w.b, &rest).await.map(drop),
            &leaves_out(id),
        );
    }
    assert_eq!(allergy_on(&c, w.a).await, l.all(), "nothing moved");
});

db_test!(an_extra_event_is_refused, |c| {
    let w = world(&c).await;
    let l = line(&mut c, &w, w.a).await;
    let extra = entry(&mut c, &w, w.a, "latex", None).await;
    let mut set = l.all();
    set.push(extra);
    refused(
        mv_set(&mut c, &w, w.a, w.b, &set).await.map(drop),
        &format!(
            "event {extra} is not part of the statement event {} belongs to (or cannot be read on this node)",
            set[0]
        ),
    );
});

// A reconciliation names two medication lines, so it belongs to no statement (slice 4b).
db_test!(a_reconciliation_event_is_refused, |c| {
    let w = world(&c).await;
    let rec = medication_kit::reconciliation_event(&mut c, &w.node_sk, &w.node_kid, w.a).await;
    refused(
        mv_set(&mut c, &w, w.a, w.b, &[rec]).await.map(drop),
        &cannot_move(rec, "clinical.medication-reconciliation.asserted"),
    );
});

// Review Focus 1: an allergy this node cannot read (its projection row absent) has no
// statement, and the door says so rather than "this build cannot move allergies".
db_test!(an_unreadable_allergy_is_refused, |c| {
    let w = world(&c).await;
    let e = entry(&mut c, &w, w.a, "penicillin", None).await;
    c.execute(
        "DELETE FROM clinical_allergy WHERE event_id = $1::text::uuid",
        &[&e.to_string()],
    )
    .await
    .unwrap();
    refused(
        mv_set(&mut c, &w, w.a, w.b, &[e]).await.map(drop),
        &cannot_move(e, "clinical.allergy.asserted"),
    );
});

db_test!(a_none_statement_moves_with_its_retraction, |c| {
    let w = world(&c).await;
    let (none, retraction) = none_with_retraction(&mut c, &w, w.a).await;
    refused(
        mv_set(&mut c, &w, w.a, w.b, &[none]).await.map(drop),
        &leaves_out(retraction),
    );
    let both = sorted(vec![none, retraction]);
    mv_set(&mut c, &w, w.a, w.b, &both)
        .await
        .expect("the statement and its withdrawal move together");
    assert_eq!(allergy_on(&c, w.b).await, both);
    assert!(allergy_on(&c, w.a).await.is_empty());
});

// A peer's move is admitted as stated, so it can leave part of a statement behind. That part is
// a statement of its own on A (db/095 keeps a statement inside one chart): the mover can send it
// after the rest, and then move the whole thing back.
db_test!(
    a_part_left_behind_is_sent_after_its_line_and_the_move_reversed,
    |c| {
        let k = case(&mut c).await;
        let w = &k.w;
        let l = line(&mut c, w, w.a).await;
        let rest: Vec<Uuid> = l.all().into_iter().filter(|e| *e != l.challenge).collect();
        admit(&c, &peer_move_of(&c, &k, w.a, w.b, 0, &rest).await).await;
        assert_eq!(allergy_on(&c, w.a).await, vec![l.challenge], "the premise");
        mv_set(&mut c, w, w.a, w.b, &[l.challenge])
            .await
            .expect("the de-label left behind follows its line");
        assert_eq!(allergy_on(&c, w.b).await, l.all());
        mv_set(&mut c, w, w.b, w.a, &l.all())
            .await
            .expect("the whole line moves back");
        assert_eq!(allergy_on(&c, w.a).await, l.all(), "A lists the line again");
        assert!(allergy_on(&c, w.b).await.is_empty());

        // The same for a note: the peer took the root and its vouch, not the addendum.
        let addendum = *k.parts.iter().find(|p| **p != k.root).unwrap();
        let taken: Vec<Uuid> = k.set.iter().copied().filter(|e| *e != addendum).collect();
        admit(&c, &peer_move_of(&c, &k, w.a, w.b, 0, &taken).await).await;
        assert_eq!(listed(&c, w.a).await, vec![addendum], "the premise");
        mv_set(&mut c, w, w.a, w.b, &[addendum])
            .await
            .expect("the addendum left behind follows its note");
        mv_set(&mut c, w, w.b, w.a, &k.set)
            .await
            .expect("the whole note moves back");
        assert_eq!(listed(&c, w.a).await, k.parts, "A lists the note again");
        assert!(listed(&c, w.b).await.is_empty());
    }
);

// ---------------------------------------------------------------------------------------------
// The tier and the countersign door
// ---------------------------------------------------------------------------------------------

// A colleague withdrew the mover's entry: the line is not wholly the mover's own, so the move
// needs that colleague's (or another holder's) countersignature. Countersigned it moves;
// withdrawn it stays.
db_test!(a_line_a_colleague_retracted_needs_one, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let rita = holder(&c, "rita", "senior-clinician").await;
    for countersigned in [true, false] {
        let e = entry(&mut c, w, w.a, "penicillin", None).await;
        let r = colleagues_retraction(&mut c, w, &rita, e).await;
        let set = sorted(vec![e, r]);
        let needs = needs_of_set(&c, &k, w.a, w.b, "misfiled", &set).await;
        let reason = format!("event {r} was not signed or vouched for by the mover");
        assert_eq!(needs["needs"], 1);
        assert_eq!(needs["reasons"], serde_json::json!([reason]));
        refused(
            submit(&c, &stating(&c, &k, w.a, w.b, &set, 0).await).await,
            &format!("this move needs a countersignature (needs 1), but states needs 0: {reason}"),
        );
        let m = stating(&c, &k, w.a, w.b, &set, 1).await;
        ok(&c, &m, "the move stating needs 1").await;
        assert!(
            all_on(&c, w.a, &set).await,
            "a pending move moved something"
        );
        if countersigned {
            ok(
                &c,
                &follow(&c, FollowUp::Countersign, &m, &k, &rita.sk, &rita.kid).await,
                "the holder's countersign",
            )
            .await;
            assert!(
                all_on(&c, w.b, &set).await,
                "the countersigned line is on B"
            );
        } else {
            ok(
                &c,
                &by_the_mover(&c, FollowUp::Withdraw, &m, &k).await,
                "the mover's withdraw",
            )
            .await;
        }
        assert!(
            all_on(&c, w.a, &set).await != countersigned,
            "the line reads where it should"
        );
    }
});

// A correction written while the move waited would be left behind on A, correcting an entry on
// B: the countersign is refused naming it.
db_test!(a_countersign_after_a_new_correction_is_refused, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let e = entry(&mut c, w, w.a, "latex", None).await;
    let m = stating(&c, &k, w.a, w.b, &[e], 1).await;
    ok(&c, &m, "the pending move").await;
    let correction = entry(&mut c, w, w.a, "latex", Some(e)).await;
    refused(
        submit(&c, &follow(&c, FollowUp::Countersign, &m, &k, &rita.sk, &rita.kid).await).await,
        &format!(
            "reattribution countersign: move {} leaves out event {correction}, which belongs to the same statement now (added since, or never named); withdraw the move and file a new one",
            m.id
        ),
    );
});

// Final review I1: a peer's pending move of an entry this node cannot read. Nothing is stale, so
// the countersign is refused in words that say what is true, and a withdraw stays open (the
// refusal is the countersign's only: the move may be valid where the line can be read).
db_test!(
    an_unreadable_entry_cannot_be_countersigned_but_can_be_withdrawn,
    |c| {
        let k = case(&mut c).await;
        let w = &k.w;
        let rita = holder(&c, "rita", "senior-clinician").await;
        let e = entry(&mut c, w, w.a, "penicillin", None).await;
        let m = peer_move_of(&c, &k, w.a, w.b, 1, &[e]).await;
        admit(&c, &m).await;
        c.execute(
            "DELETE FROM clinical_allergy WHERE event_id = $1::text::uuid",
            &[&e.to_string()],
        )
        .await
        .unwrap();
        refused(
            submit(&c, &follow(&c, FollowUp::Countersign, &m, &k, &rita.sk, &rita.kid).await).await,
            &format!(
                "reattribution countersign: move {} names event {e} (type clinical.allergy.asserted), which cannot be moved in this build, or it or the statement it belongs to cannot be read on this node; it cannot be countersigned here",
                m.id
            ),
        );
        ok(
            &c,
            &by_the_mover(&c, FollowUp::Withdraw, &m, &k).await,
            "the mover's withdraw",
        )
        .await;
    }
);
