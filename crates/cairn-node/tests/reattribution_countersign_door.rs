//! This node's own doors for a reattribution's countersignature, part two (#1219; ADR-0118/0119;
//! db/094): the local door for a countersign or a withdraw. One test per refusal, each naming
//! what the clinician must hear, plus the design's review focuses (each named so). The tier and
//! the move door are `reattribution_countersign_tier.rs`'s; the fixture both share is
//! `common/countersign_door_kit.rs`.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

mod common;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;
#[macro_use]
#[path = "common/countersign_door_kit.rs"]
mod countersign_door_kit;

use cairn_event::reattribution_followup::FollowUp;
use cairn_node::db;
use common::submit_registration;
use countersign_door_kit::*;
use countersign_kit::*;
use reattribution_kit::signed;
use uuid::Uuid;

// ---------------------------------------------------------------------------------------------
// The follow-up door: what it takes
// ---------------------------------------------------------------------------------------------

// A countersign by a holder takes effect: the tables are those of a `needs` 0 move of the note.
db_test!(
    a_holders_countersign_moves_the_note_as_a_needs_zero_move_would,
    |c| {
        let k = case(&mut c).await;
        settle(&c).await;
        c.batch_execute("BEGIN").await.unwrap();
        ok(&c, &by_mover(&c, &k, 0).await, "a needs 0 move").await;
        let want = notes_of(&converged_state(&c).await);
        c.batch_execute("ROLLBACK").await.unwrap();
        let m = by_mover(&c, &k, 1).await;
        ok(&c, &m, "the pending move").await;
        let rita = holder(&c, "rita", "senior-clinician").await;
        ok(
            &c,
            &by(&c, FollowUp::Countersign, &m, &k, &rita).await,
            "the countersign",
        )
        .await;
        assert_eq!(countersign_rows(&c, m.id).await, 1);
        assert_eq!(listed(&c, k.w.b).await, k.parts);
        assert_same(
            &notes_of(&converged_state(&c).await),
            &want,
            "countersigned",
        );
        assert_converged(&c, &k, "countersigned").await;
    }
);

db_test!(a_holder_declines_by_withdrawing, |c| {
    let k = case(&mut c).await;
    let m = by_mover(&c, &k, 1).await;
    ok(&c, &m, "the pending move").await;
    let rita = holder(&c, "rita", "senior-clinician").await;
    ok(
        &c,
        &by(&c, FollowUp::Withdraw, &m, &k, &rita).await,
        "the holder's withdraw",
    )
    .await;
    assert_eq!(withdrawal_rows(&c, m.id).await, 1);
    assert_pending(&c, &k, &m).await;
    refused(
        submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &rita).await).await,
        &format!(
            "reattribution countersign: move {} has already been withdrawn",
            m.id
        ),
    );
});

// ---------------------------------------------------------------------------------------------
// The follow-up door: each refusal
// ---------------------------------------------------------------------------------------------

db_test!(a_follow_up_naming_a_move_not_held_is_refused, |c| {
    let k = case(&mut c).await;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let never = by_mover(&c, &k, 1).await; // signed, never submitted
    for (kind, label) in [
        (FollowUp::Countersign, "reattribution countersign"),
        (FollowUp::Withdraw, "reattribution withdraw"),
    ] {
        refused(
            submit(&c, &by(&c, kind, &never, &k, &rita).await).await,
            &format!("{label}: move {} is not held on this node", never.id),
        );
    }
});

db_test!(a_follow_up_naming_another_address_is_refused, |c| {
    let k = case(&mut c).await;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let m = by_mover(&c, &k, 1).await;
    ok(&c, &m, "the pending move").await;
    let other = by_mover(&c, &k, 1).await; // another version's address
    for (kind, label) in [
        (FollowUp::Countersign, "reattribution countersign"),
        (FollowUp::Withdraw, "reattribution withdraw"),
    ] {
        let f = followup_as(&c, kind, &m, &other.address, k.w.a, &rita.sk, &rita.kid).await;
        refused(
            submit(&c, &f).await,
            &format!("{label}: the address does not match move {}", m.id),
        );
    }
});

db_test!(a_follow_up_filed_under_another_chart_is_refused, |c| {
    let k = case(&mut c).await;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let m = by_mover(&c, &k, 1).await;
    ok(&c, &m, "the pending move").await;
    let f = followup_as(
        &c,
        FollowUp::Countersign,
        &m,
        &m.address,
        k.w.b,
        &rita.sk,
        &rita.kid,
    )
    .await;
    refused(
        submit(&c, &f).await,
        &format!(
            "it must be filed under chart {}, where move {} is filed",
            k.w.a, m.id
        ),
    );
});

// db/093's structural floor runs before the local door: the signer is the one contributor
// carrying responsibility.
db_test!(
    a_follow_up_with_two_responsibility_bearers_is_refused,
    |c| {
        let k = case(&mut c).await;
        let rita = holder(&c, "rita", "senior-clinician").await;
        let m = by_mover(&c, &k, 1).await;
        ok(&c, &m, "the pending move").await;
        let id = m.id.to_string();
        let f = cairn_event::reattribution_followup::ReattributionFollowUp {
            kind: FollowUp::Countersign,
            reattribution: &id,
            reattribution_address: &m.address,
        };
        let mut body = followup_body(&c, &f, k.w.a, &rita.kid).await;
        let bearer = body.contributors[0].clone();
        body.contributors = serde_json::json!([bearer.clone(), bearer]);
        refused(
            submit(&c, &wire(&body, &rita.sk, &rita.kid)).await,
            "exactly one contributor must carry responsibility",
        );
    }
);

db_test!(a_needs_zero_move_takes_no_follow_up, |c| {
    let k = case(&mut c).await;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let m = by_mover(&c, &k, 0).await;
    ok(&c, &m, "the needs 0 move").await;
    refused(
        submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &rita).await).await,
        &format!(
            "reattribution countersign: move {} does not wait for a countersignature (needs 0)",
            m.id
        ),
    );
    refused(
        submit(&c, &by_the_mover(&c, FollowUp::Withdraw, &m, &k).await).await,
        "a move in effect is reversed by another move, never withdrawn",
    );
});

db_test!(an_already_countersigned_move_takes_no_follow_up, |c| {
    let k = case(&mut c).await;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let sam = holder(&c, "sam", "senior-clinician").await;
    let m = by_mover(&c, &k, 1).await;
    ok(&c, &m, "the pending move").await;
    ok(
        &c,
        &by(&c, FollowUp::Countersign, &m, &k, &rita).await,
        "the countersign",
    )
    .await;
    refused(
        submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &sam).await).await,
        &format!(
            "reattribution countersign: move {} has already been countersigned",
            m.id
        ),
    );
    refused(
        submit(&c, &by_the_mover(&c, FollowUp::Withdraw, &m, &k).await).await,
        &format!(
            "reattribution withdraw: move {} has already been countersigned",
            m.id
        ),
    );
});

db_test!(an_already_withdrawn_move_takes_no_follow_up, |c| {
    let k = case(&mut c).await;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let m = by_mover(&c, &k, 1).await;
    ok(&c, &m, "the pending move").await;
    ok(
        &c,
        &by_the_mover(&c, FollowUp::Withdraw, &m, &k).await,
        "the withdraw",
    )
    .await;
    refused(
        submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &rita).await).await,
        &format!(
            "reattribution countersign: move {} has already been withdrawn",
            m.id
        ),
    );
    refused(
        submit(&c, &by(&c, FollowUp::Withdraw, &m, &k, &rita).await).await,
        &format!(
            "reattribution withdraw: move {} has already been withdrawn",
            m.id
        ),
    );
});

// A peer moved the note elsewhere while this move waited: it is stale. It can still be
// withdrawn, or it would wait for good and block every new move of the note.
db_test!(a_move_whose_note_moved_since_is_stale, |c| {
    let k = case(&mut c).await;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let c_chart = Uuid::now_v7();
    submit_registration(&c, &k.w.node_sk, &k.w.node_kid, c_chart, 0).await;
    let m = by_mover(&c, &k, 1).await;
    ok(&c, &m, "the pending move").await;
    admit(&c, &peer_move(&c, &k, k.w.a, c_chart, 0).await).await;
    assert_eq!(
        listed(&c, c_chart).await,
        k.parts,
        "the peer's move took the note to C"
    );
    refused(
        submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &rita).await).await,
        &format!(
            "reattribution countersign: move {} is stale: event {} now reads under chart {c_chart}, not {}",
            m.id, k.set[0], k.w.a
        ),
    );
    ok(
        &c,
        &by_the_mover(&c, FollowUp::Withdraw, &m, &k).await,
        "withdrawing a stale move",
    )
    .await;
});

// The note reads under A again, but two later moves took it to C and back: the newer of them
// holds the overlay rows, and the pending move's own, older HLC would lose every one. A
// countersign would be recorded and move nothing, so the door refuses the move as stale.
db_test!(
    a_move_a_later_move_took_away_and_brought_back_is_stale,
    |c| {
        let k = case(&mut c).await;
        let rita = holder(&c, "rita", "senior-clinician").await;
        let c_chart = Uuid::now_v7();
        submit_registration(&c, &k.w.node_sk, &k.w.node_kid, c_chart, 0).await;
        let m = by_mover(&c, &k, 1).await;
        ok(&c, &m, "the pending move").await;
        admit(&c, &peer_move(&c, &k, k.w.a, c_chart, 0).await).await;
        admit(&c, &peer_move(&c, &k, c_chart, k.w.a, 0).await).await;
        assert_eq!(listed(&c, k.w.a).await, k.parts, "the premise: back on A");
        refused(
            submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &rita).await).await,
            &format!(
                "reattribution countersign: move {} is stale: a later move has since moved event {}",
                m.id, k.set[0]
            ),
        );
        assert_eq!(countersign_rows(&c, m.id).await, 0);
        ok(
            &c,
            &by_the_mover(&c, FollowUp::Withdraw, &m, &k).await,
            "withdrawing a stale move",
        )
        .await;
    }
);

// A peer's `needs` 1 move is admitted as stated, whatever it names, so this door is the only
// thing between a local countersigner and a move of part of a note, or of one note plus a part
// of another. Either would split a note across two charts. The part-of-a-note move is refused
// for leaving out the part it never named, in the same words as a note grown since its move.
db_test!(a_peers_move_of_less_or_more_than_one_note_is_refused, |c| {
    let k = case(&mut c).await;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let rootless: Vec<Uuid> = k.set.iter().copied().filter(|e| *e != k.root).collect();
    let part = peer_move_of(&c, &k, k.w.a, k.w.b, 1, &rootless).await;
    admit(&c, &part).await;
    refused(
        submit(&c, &by(&c, FollowUp::Countersign, &part, &k, &rita).await).await,
        &format!(
            "reattribution countersign: move {} leaves out event {}, which belongs to the same statement now (added since, or never named); withdraw the move and file a new one",
            part.id, k.root
        ),
    );
    let other = signed(&mut c, &k.w, k.w.a, None).await;
    let foreign = signed(&mut c, &k.w, k.w.a, Some(other)).await;
    let mut wide = k.set.clone();
    wide.push(foreign);
    let over = peer_move_of(&c, &k, k.w.a, k.w.b, 1, &wide).await;
    admit(&c, &over).await;
    refused(
        submit(&c, &by(&c, FollowUp::Countersign, &over, &k, &rita).await).await,
        &format!(
            "reattribution countersign: move {} is stale: event {foreign} is no longer part of the statement it names (or cannot be read on this node); withdraw it and file a new move",
            over.id
        ),
    );
    assert_eq!(
        listed(&c, k.w.a).await.len(),
        k.parts.len() + 2,
        "nothing moved"
    );
});

// A deferred move has not passed this node's floor and no applier acts on it. A countersign
// recorded now would take effect at some later promotion, unchecked.
db_test!(a_deferred_move_takes_no_follow_up, |c| {
    let k = case(&mut c).await;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let m = peer_move(&c, &k, k.w.a, k.w.b, 1).await;
    admit(&c, &m).await;
    defer(&c, m.id, "identity.reattribute.asserted").await;
    for (kind, label) in [
        (FollowUp::Countersign, "reattribution countersign"),
        (FollowUp::Withdraw, "reattribution withdraw"),
    ] {
        refused(
            submit(&c, &by(&c, kind, &m, &k, &rita).await).await,
            &format!(
                "{label}: move {} has not been accepted on this node yet (it is deferred)",
                m.id
            ),
        );
    }
    c.execute(
        "DELETE FROM event_deferred WHERE event_id = $1::text::uuid",
        &[&m.id.to_string()],
    )
    .await
    .unwrap();
    ok(
        &c,
        &by(&c, FollowUp::Countersign, &m, &k, &rita).await,
        "the countersign, once the move is accepted",
    )
    .await;
    assert_eq!(listed(&c, k.w.b).await, k.parts);
});

// An addendum signed while the move waited would be left behind on A: the countersign is
// refused naming it. The addendum door stays open, and the move can be withdrawn.
db_test!(
    a_note_grown_since_the_move_is_refused_naming_the_new_part,
    |c| {
        let k = case(&mut c).await;
        let rita = holder(&c, "rita", "senior-clinician").await;
        let m = by_mover(&c, &k, 1).await;
        ok(&c, &m, "the pending move").await;
        let late = signed(&mut c, &k.w, k.w.a, Some(k.root)).await;
        refused(
            submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &rita).await).await,
            &format!(
                "reattribution countersign: move {} leaves out event {late}, which belongs to the same statement now (added since, or never named); withdraw the move and file a new one",
                m.id
            ),
        );
        ok(
            &c,
            &by_the_mover(&c, FollowUp::Withdraw, &m, &k).await,
            "withdrawing a grown move",
        )
        .await;
    }
);

// The mover is no longer good: their key repudiated (the impostor case), or their enrolment
// revoked. Each case in its own rolled-back transaction.
db_test!(a_repudiated_or_revoked_mover_cannot_be_countersigned, |c| {
    let k = case(&mut c).await;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let m = by_mover(&c, &k, 1).await;
    ok(&c, &m, "the pending move").await;
    let aid = actor_of(&c, &k.w.human_kid).await;
    let cs = by(&c, FollowUp::Countersign, &m, &k, &rita).await;
    let decline = by(&c, FollowUp::Withdraw, &m, &k, &rita).await;
    let want = "the mover's key has been repudiated or their enrolment revoked since move";
    // Repudiated: re-keyed first, as db/004 orders it. The impostor's move can still be declined
    // by a holder (Ruling R8): only a countersign is refused for a mover no longer good.
    c.batch_execute("BEGIN").await.unwrap();
    rotate(&c, &k.w.human_kid).await;
    c.execute(
        "SELECT cairn_actor_append($1, 'repudiate', $2, 'console', NULL)",
        &[&aid, &k.w.human_kid],
    )
    .await
    .unwrap();
    c.batch_execute("SAVEPOINT countersign").await.unwrap();
    let got = submit(&c, &cs).await;
    c.batch_execute("ROLLBACK TO SAVEPOINT countersign")
        .await
        .unwrap();
    let declined = submit(&c, &decline).await;
    c.batch_execute("ROLLBACK").await.unwrap();
    refused(got, want);
    declined.unwrap_or_else(|e| panic!("a holder's withdraw of an impostor's move: {e}"));
    // Revoked.
    c.batch_execute("BEGIN").await.unwrap();
    c.execute(
        "INSERT INTO actor_event (actor_id, op) VALUES ($1, 'revoke')",
        &[&aid],
    )
    .await
    .unwrap();
    let got = submit(&c, &cs).await;
    c.batch_execute("ROLLBACK").await.unwrap();
    refused(got, want);
    // Neither: the same countersign is taken.
    ok(&c, &cs, "the countersign of a good mover").await;
});

db_test!(the_mover_cannot_countersign_their_own_move, |c| {
    let k = case(&mut c).await;
    let m = by_mover(&c, &k, 1).await;
    ok(&c, &m, "the pending move").await;
    let want = "reattribution countersign: the mover cannot countersign their own move";
    refused(
        submit(&c, &by_the_mover(&c, FollowUp::Countersign, &m, &k).await).await,
        want,
    );
    // Nor with another key of theirs (the same actor, re-keyed).
    let (sk, kid) = rotate(&c, &k.w.human_kid).await;
    refused(
        submit(
            &c,
            &follow(&c, FollowUp::Countersign, &m, &k, &sk, &kid).await,
        )
        .await,
        want,
    );
});

// The countersigner's standing (db/092), quoted: not a member, a student, under supervision.
db_test!(
    a_countersigner_without_standing_is_refused_quoting_it,
    |c| {
        let k = case(&mut c).await;
        let m = by_mover(&c, &k, 1).await;
        ok(&c, &m, "the pending move").await;
        let cs = follow(&c, FollowUp::Countersign, &m, &k, &k.cs_sk, &k.cs_kid).await;
        refused(
            submit(&c, &cs).await,
            "reattribution countersign: the countersigner is not an enrolled member",
        );
        let stu = holder(&c, "stu", "student").await;
        refused(
            submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &stu).await).await,
            "reattribution countersign: the countersigner is a student",
        );
        let nurse = holder(&c, "anurse", "nurse").await;
        c.execute(
            "SELECT cairn_supervision_console_act('require-cosign', 'anurse', NULL)",
            &[],
        )
        .await
        .unwrap();
        refused(
            submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &nurse).await).await,
            "reattribution countersign: the countersigner is under supervision (their own notes need co-signing)",
        );
    }
);

// Review focus 3: the capability is read NOW, at the countersign, not when the move was made.
db_test!(
    the_capability_withdrawn_after_the_move_refuses_the_countersign,
    |c| {
        let k = case(&mut c).await;
        let rita = holder(&c, "rita", "senior-clinician").await;
        let m = by_mover(&c, &k, 1).await;
        ok(&c, &m, "the pending move").await;
        c.execute("SELECT cairn_countersigner_console_set('rita', false)", &[])
            .await
            .unwrap();
        refused(
            submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &rita).await).await,
            "reattribution countersign: the countersigner does not hold the countersigner right",
        );
    }
);

// Review focus 4: a superuser never countersigns, even one who held the right before becoming
// one.
db_test!(a_superuser_key_cannot_countersign, |c| {
    let k = case(&mut c).await;
    let boss = holder(&c, "boss", "senior-clinician").await;
    c.execute(
        "UPDATE vault_member SET role = 'superuser' WHERE staff_id = 'boss'",
        &[],
    )
    .await
    .unwrap();
    let m = by_mover(&c, &k, 1).await;
    ok(&c, &m, "the pending move").await;
    refused(
        submit(&c, &by(&c, FollowUp::Countersign, &m, &k, &boss).await).await,
        "reattribution countersign: the countersigner does not hold the countersigner right",
    );
});

// A withdraw is the mover's, or a holder's in good standing (the decline).
db_test!(
    a_withdraw_by_a_stranger_or_a_supervised_holder_is_refused,
    |c| {
        let k = case(&mut c).await;
        let m = by_mover(&c, &k, 1).await;
        ok(&c, &m, "the pending move").await;
        let want = format!("reattribution withdraw: only the mover or a countersigner may withdraw move {}, and the signer", m.id);
        let stranger = follow(&c, FollowUp::Withdraw, &m, &k, &k.cs_sk, &k.cs_kid).await;
        refused(
            submit(&c, &stranger).await,
            &format!("{want} is not an enrolled member"),
        );
        let nurse = holder(&c, "anurse", "nurse").await;
        c.execute(
            "SELECT cairn_supervision_console_act('require-cosign', 'anurse', NULL)",
            &[],
        )
        .await
        .unwrap();
        refused(
            submit(&c, &by(&c, FollowUp::Withdraw, &m, &k, &nurse).await).await,
            &format!("{want} is under supervision"),
        );
        assert_pending(&c, &k, &m).await;
    }
);
