//! `cairn_statement_of` (db/095; #1219, ADR-0118 decision 1): the ONE definition of the whole
//! statement an event belongs to, which the move door, the countersign door and the CLI all read.
//! It must work from ANY member (not only a note's root), stay inside one chart, and fail closed:
//! an event that is not held, cannot be read here, or belongs to no statement has an empty
//! statement. (A medication line's own suite is `reattribution_medication_statement.rs`.)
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

use allergy_line_kit::{challenge, entry, line, none_with_retraction, statement_of};
use cairn_node::db;
use cairn_node::medication::{reconcile_medications, ReconcileInput};
use cairn_node::patient::demographic::{assert_demographics, DemographicFact};
use common::cs;
use countersign_kit::{admit, case, peer_move_of};
use reattribution_kit::{compound, world};
use uuid::Uuid;

#[tokio::test]
async fn from_every_member_of_an_allergy_line_it_is_the_whole_line() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let l = line(&mut c, &w, w.a).await;
    for id in l.all() {
        assert_eq!(statement_of(&c, id).await, l.all(), "from {id}");
    }
}

#[tokio::test]
async fn a_second_line_on_the_chart_is_not_part_of_it() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let l = line(&mut c, &w, w.a).await;
    let latex = entry(&mut c, &w, w.a, "latex", None).await;
    assert_eq!(statement_of(&c, latex).await, vec![latex]);
    assert_eq!(statement_of(&c, l.entry).await, l.all());
}

#[tokio::test]
async fn a_none_statement_carries_its_retraction() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let (none, retraction) = none_with_retraction(&mut c, &w, w.a).await;
    let mut both = vec![none, retraction];
    both.sort();
    assert_eq!(statement_of(&c, none).await, both);
    assert_eq!(statement_of(&c, retraction).await, both);
}

#[tokio::test]
async fn a_note_from_any_part() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let (root, vouch, addendum) = compound(&mut c, &w, w.a).await;
    let want: Vec<String> = c
        .query_one(
            "SELECT cairn_note_statement($1::text::uuid)::text[]",
            &[&root.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    let want: Vec<Uuid> = want.iter().map(|s| s.parse().unwrap()).collect();
    assert_eq!(want.len(), 3, "the compound is three events");
    for id in [root, vouch, addendum] {
        assert_eq!(statement_of(&c, id).await, want, "from {id}");
    }
}

#[tokio::test]
async fn a_demographic_event_is_alone() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let ids = assert_demographics(
        &mut c,
        &w.node_sk,
        &w.node_kid,
        "test-node",
        w.a,
        &[DemographicFact::AdministrativeSex {
            value: "female".into(),
        }],
        "patient-stated",
    )
    .await
    .unwrap();
    assert_eq!(ids.len(), 1);
    assert_eq!(statement_of(&c, ids[0]).await, ids);
}

// Final review M2: a demographic event this node's floor has not admitted (deferred: no applier
// has projected it) has no statement, as an allergy without a projection row has none. Marked
// inside a transaction rolled back, so no deferred marker outlives the test. (A sealed one, which
// db/020 admits as noise, is not pinned: no kit builds a peer's sealed demographic body.)
#[tokio::test]
async fn a_deferred_demographic_event_has_no_statement() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let sex = DemographicFact::AdministrativeSex {
        value: "female".into(),
    };
    let ids = assert_demographics(
        &mut c,
        &w.node_sk,
        &w.node_kid,
        "test-node",
        w.a,
        &[sex],
        "patient-stated",
    )
    .await
    .unwrap();
    c.batch_execute("BEGIN").await.unwrap();
    c.execute(
        "INSERT INTO event_deferred (event_id, event_type) \
         VALUES ($1::text::uuid, 'demographic.field.asserted')",
        &[&ids[0].to_string()],
    )
    .await
    .unwrap();
    let got = statement_of(&c, ids[0]).await;
    c.batch_execute("ROLLBACK").await.unwrap();
    assert_eq!(got, Vec::<Uuid>::new());
}

#[tokio::test]
async fn nothing_for_what_cannot_move() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    // A reconciliation names two medication lines, so it is part of neither (slice 4b). The
    // EVENT, held here, so the case does not only re-test "not held".
    let x = medication_kit::add_med(&mut c, &w.node_sk, &w.node_kid, w.a).await;
    let y = medication_kit::add_med(&mut c, &w.node_sk, &w.node_kid, w.a).await;
    let pairing = ReconcileInput {
        provenance: "clinician-judgment",
        reason: None,
    };
    let reconciled = reconcile_medications(
        &mut c,
        &w.node_sk,
        &w.node_kid,
        "test-node",
        w.a,
        x,
        y,
        &pairing,
        None,
        None,
    )
    .await
    .expect("the reconciliation is signed");
    let held: bool = c
        .query_one(
            "SELECT EXISTS (SELECT 1 FROM event_log WHERE event_id = $1::text::uuid)",
            &[&reconciled.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert!(held, "the reconciliation case must name a held event");
    let registration: Uuid = c
        .query_one(
            "SELECT event_id::text FROM event_log WHERE patient_id = $1::text::uuid \
               AND event_type = 'identity.registration.asserted'",
            &[&w.a.to_string()],
        )
        .await
        .unwrap()
        .get::<_, String>(0)
        .parse()
        .unwrap();
    for (what, id) in [
        ("a medication reconciliation", reconciled),
        ("a registration", registration),
        ("an event not held", Uuid::now_v7()),
    ] {
        assert_eq!(statement_of(&c, id).await, Vec::<Uuid>::new(), "{what}");
    }
}

// Review Focus 2: a withdrawal whose target cannot be read here (no projection row) must not
// become a statement of its own, or a move could take the withdrawal and leave its entry behind.
#[tokio::test]
async fn a_retraction_of_something_unreadable_has_no_statement() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let l = line(&mut c, &w, w.a).await;
    // The unreadable case: the entry's event is held, but no projection row was written for it.
    c.execute(
        "DELETE FROM clinical_allergy WHERE event_id = $1::text::uuid",
        &[&l.correction.to_string()],
    )
    .await
    .unwrap();
    assert_eq!(statement_of(&c, l.retract_entry).await, Vec::<Uuid>::new());
    assert_eq!(statement_of(&c, l.correction).await, Vec::<Uuid>::new());
}

// Review finding (fix round 1): a de-label's target is typed only at the authoring door
// (db/075), so a peer's de-label can name a "none known" statement or another de-label. Neither
// is a line the de-label belongs to: its statement is empty, never a set without it.
#[tokio::test]
async fn a_challenge_of_something_that_is_not_an_entry_has_no_statement() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let l = line(&mut c, &w, w.a).await;
    let (none, _) = none_with_retraction(&mut c, &w, w.a).await;
    let second = challenge(&mut c, &w, w.a, l.correction).await;
    // Rewritten by hand into what a peer could deliver, as the unreadable test deletes a row.
    let retarget = |id: Uuid, target: Uuid| {
        let c = &c;
        async move {
            c.execute(
                "UPDATE clinical_allergy_challenge SET target = $2::text::uuid \
                  WHERE event_id = $1::text::uuid",
                &[&id.to_string(), &target.to_string()],
            )
            .await
            .unwrap()
        }
    };
    retarget(second, l.challenge).await;
    assert_eq!(
        statement_of(&c, second).await,
        Vec::<Uuid>::new(),
        "a de-label of a de-label"
    );
    retarget(second, none).await;
    assert_eq!(
        statement_of(&c, second).await,
        Vec::<Uuid>::new(),
        "a de-label of a none-known statement"
    );
}

// The same for a withdrawal a peer aimed at another withdrawal (db/075 types a target only at
// the authoring door): it leads to no entry, so it has no statement.
#[tokio::test]
async fn a_retraction_of_a_retraction_has_no_statement() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let l = line(&mut c, &w, w.a).await;
    c.execute(
        "UPDATE clinical_allergy_retraction SET target = $2::text::uuid \
          WHERE event_id = $1::text::uuid",
        &[
            &l.retract_entry.to_string(),
            &l.retract_challenge.to_string(),
        ],
    )
    .await
    .unwrap();
    assert_eq!(statement_of(&c, l.retract_entry).await, Vec::<Uuid>::new());
}

// Final review M1: a note part whose root this node cannot read (no projection row) walks up to
// no root, so neither the addendum nor the vouch has a statement: neither moves without its note.
#[tokio::test]
async fn a_part_whose_note_root_is_unreadable_has_no_statement() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = world(&c).await;
    let (root, vouch, addendum) = compound(&mut c, &w, w.a).await;
    c.execute(
        "DELETE FROM clinical_note WHERE event_id = $1::text::uuid",
        &[&root.to_string()],
    )
    .await
    .unwrap();
    for id in [addendum, vouch] {
        assert_eq!(statement_of(&c, id).await, Vec::<Uuid>::new(), "from {id}");
    }
}

#[tokio::test]
async fn a_statement_is_scoped_to_its_chart() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    // `case` is `world` plus a note on A and a countersigner, which a peer's move builder needs.
    let k = case(&mut c).await;
    let l = line(&mut c, &k.w, k.w.a).await;
    let member = l.challenge;
    // A peer moved one member to B (admitted as stated: the remote door does not judge the set).
    let m = peer_move_of(&c, &k, k.w.a, k.w.b, 0, &[member]).await;
    admit(&c, &m).await;
    assert_eq!(statement_of(&c, member).await, vec![member], "on B");
    let rest: Vec<Uuid> = l.all().into_iter().filter(|id| *id != member).collect();
    for id in &rest {
        assert_eq!(statement_of(&c, *id).await, rest, "from {id}, on A");
    }
}

// A line split across a `correction-of` edge by a peer's move: each side is the members on its
// own chart. The guard for a later fix of the walk's whole-table scans (final review M4): a walk
// confined to one chart would stop at the edge, and the second line shows the case where that
// changes the answer (the entry on A reaches its de-label and withdrawals on A only through the
// correction on B).
#[tokio::test]
async fn a_line_split_across_a_correction_is_two_statements() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let k = case(&mut c).await;
    let (w, ab) = (&k.w, |l: &[Uuid], gone: Uuid| -> Vec<Uuid> {
        l.iter().copied().filter(|id| *id != gone).collect()
    });
    let l = line(&mut c, w, w.a).await;
    admit(&c, &peer_move_of(&c, &k, w.a, w.b, 0, &[l.entry]).await).await;
    assert_eq!(
        statement_of(&c, l.correction).await,
        ab(&l.all(), l.entry),
        "on A"
    );
    assert_eq!(statement_of(&c, l.entry).await, vec![l.entry], "on B");
    let l = line(&mut c, w, w.a).await;
    admit(
        &c,
        &peer_move_of(&c, &k, w.a, w.b, 0, &[l.correction]).await,
    )
    .await;
    assert_eq!(
        statement_of(&c, l.entry).await,
        ab(&l.all(), l.correction),
        "on A"
    );
    assert_eq!(
        statement_of(&c, l.correction).await,
        vec![l.correction],
        "on B"
    );
}
