//! This node's own doors for a reattribution's countersignature, part one (#1219; ADR-0118/0119;
//! db/094, db/091 section 5): the tier (`cairn_reattribution_needs`) and the move door's
//! one-pending-per-note refusal. The follow-up door is `reattribution_countersign_door.rs`'s;
//! the fixture both share is `common/countersign_door_kit.rs`.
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

use cairn_event::note_attestation::{VouchAct, VouchRole};
use cairn_event::reattribution::Basis;
use cairn_event::reattribution_followup::FollowUp;
use cairn_node::db;
use common::{db_msg, submit_registration};
use countersign_door_kit::*;
use countersign_kit::*;
use note_vouch_kit::{address_hex, member, submit_vouch, timer_part, Vouch};
use reattribution_kit::{register_synthetic, signed};
use uuid::Uuid;

// ---------------------------------------------------------------------------------------------
// The tier and the move door
// ---------------------------------------------------------------------------------------------

// Review focus 5: a mover may ask for a countersignature the rules would not demand. The move
// waits, moving nothing, and the mover can take it back.
db_test!(
    stating_one_when_zero_is_computed_is_pending_and_the_mover_can_withdraw_it,
    |c| {
        let k = case(&mut c).await;
        let before = settle(&c).await;
        assert_eq!(
            needs_of(&c, &k, k.w.a, k.w.b, "misfiled").await,
            serde_json::json!({"needs": 0, "tier3": false, "reasons": []})
        );
        let m = by_mover(&c, &k, 1).await;
        ok(&c, &m, "a move stating 1 where 0 is computed").await;
        assert_pending(&c, &k, &m).await;
        assert_same(&snapshot(&c).await, &before, "pending");
        ok(
            &c,
            &by_the_mover(&c, FollowUp::Withdraw, &m, &k).await,
            "the mover's withdraw",
        )
        .await;
        assert_eq!(withdrawal_rows(&c, m.id).await, 1);
        assert_same(&snapshot(&c).await, &before, "withdrawn");
        // Nothing waits any more: a move of the note is taken again.
        ok(&c, &by_mover(&c, &k, 0).await, "a fresh move").await;
        assert_eq!(listed(&c, k.w.b).await, k.parts);
    }
);

db_test!(each_tier_three_condition_sets_tier3, |c| {
    let k = case(&mut c).await;
    let training = register_synthetic(&c, &k.w).await;
    let n = needs_of(&c, &k, k.w.a, training, "misfiled").await;
    assert_eq!(
        n,
        serde_json::json!({"needs": 1, "tier3": true,
            "reasons": ["the move crosses the line between a training chart and a real one"]})
    );
    let n = needs_of(&c, &k, k.w.a, k.w.b, "identity-theft").await;
    assert_eq!(
        n,
        serde_json::json!({"needs": 1, "tier3": true, "reasons": ["the basis is identity theft"]})
    );
    dispute(&c, &k, k.w.b).await;
    let n = needs_of(&c, &k, k.w.a, k.w.b, "misfiled").await;
    assert_eq!(
        n,
        serde_json::json!({"needs": 1, "tier3": true,
            "reasons": ["a dispute is open on one of the charts"]})
    );
    // The same test, asked on its own (the pending read asks it).
    let t: bool = c
        .query_one(
            "SELECT cairn_reattribution_tier3($1::text::uuid, $2::text::uuid, 'misfiled')",
            &[&k.w.a.to_string(), &k.w.b.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert!(t, "a dispute on B makes a move to B Tier 3");
});

// The window reads the tier before signing; the advisory-actor role reads neither (#1129).
db_test!(the_window_reads_the_tier_and_the_agent_cannot, |c| {
    let k = case(&mut c).await;
    let (a, b) = (k.w.a.to_string(), k.w.b.to_string());
    let ids: Vec<String> = k.set.iter().map(Uuid::to_string).collect();
    let call = "SELECT cairn_reattribution_needs( \
                    jsonb_build_object('signer_key_id', $1::text, 'payload', \
                                       jsonb_build_object('basis', 'misfiled')), \
                    $2::text::uuid, $3::text::uuid, $4::text[]::uuid[]) ->> 'needs', \
                cairn_reattribution_tier3($2::text::uuid, $3::text::uuid, 'misfiled')";
    c.batch_execute("SET ROLE cairn_window").await.unwrap();
    let got = c.query_one(call, &[&k.w.human_kid, &a, &b, &ids]).await;
    c.batch_execute("RESET ROLE").await.unwrap();
    let row = got.unwrap_or_else(|e| panic!("as cairn_window: {}", db_msg(&e)));
    assert_eq!(row.get::<_, String>(0), "0");
    assert!(!row.get::<_, bool>(1));
    c.batch_execute("SET ROLE cairn_agent").await.unwrap();
    let got = c.query_one(call, &[&k.w.human_kid, &a, &b, &ids]).await;
    c.batch_execute("RESET ROLE").await.unwrap();
    let err = got.expect_err("cairn_agent read the tier");
    assert!(
        db_msg(&err).contains("permission denied"),
        "{}",
        db_msg(&err)
    );
});

db_test!(
    a_second_pending_move_is_refused_and_accepted_after_withdraw,
    |c| {
        let k = case(&mut c).await;
        let c_chart = Uuid::now_v7();
        submit_registration(&c, &k.w.node_sk, &k.w.node_kid, c_chart, 0).await;
        let first = by_mover(&c, &k, 1).await;
        ok(&c, &first, "the first pending move").await;
        let want = format!(
            "is already in a move waiting for a countersignature (move {}); withdraw it first (its mover or a countersigner can)",
            first.id
        );
        let elsewhere = |needs| {
            move_as(
                &c,
                &k,
                k.w.a,
                c_chart,
                needs,
                Basis::Misfiled,
                &k.w.human_sk,
                &k.w.human_kid,
            )
        };
        let second = elsewhere(1).await;
        refused(submit(&c, &second).await, &want);
        // A move that would take effect at once is refused too: the note's move is waiting.
        refused(submit(&c, &elsewhere(0).await).await, &want);
        ok(
            &c,
            &by_the_mover(&c, FollowUp::Withdraw, &first, &k).await,
            "the withdraw",
        )
        .await;
        ok(&c, &second, "the second move, once the first is withdrawn").await;
        assert_pending(&c, &k, &second).await;
    }
);

// Rulings R11 and R12: only the mover's OWN signature of a part, or their first signature of a part no
// other human signed, makes it theirs to move alone. Dr M signing off Dr A's signed note is a
// second signature, so Dr M moving it still needs a countersignature: as a co-sign (the node's
// shape), and as an `attested` sign-off, which db/071 admits from a raw client (ADR-0092 (g)).
db_test!(
    a_colleague_who_signed_off_anothers_signed_note_still_needs_a_countersign,
    |c| {
        let k = case(&mut c).await;
        for (staff, role) in [("drm", VouchRole::CoSigned), ("drn", VouchRole::Attested)] {
            let root = signed(&mut c, &k.w, k.w.a, None).await; // the author's own signature
            let colleague = member(&c, staff, "Dr Colleague", "registrar").await;
            let v = Vouch {
                patient: k.w.a,
                target: root,
                address: address_hex(&c, root).await,
                act: VouchAct::SignOff,
                role,
                sk: &colleague.sk,
                kid: &colleague.kid,
            };
            let vouch = submit_vouch(&c, &v)
                .await
                .unwrap_or_else(|e| panic!("{staff}'s {role:?} sign-off was refused: {e}"));
            let mut set = vec![root, vouch];
            set.sort();
            let mv = |needs| {
                move_of(
                    &c,
                    root,
                    &set,
                    k.w.a,
                    k.w.b,
                    needs,
                    Basis::Misfiled,
                    &colleague.sk,
                    &colleague.kid,
                )
            };
            refused(
                submit(&c, &mv(0).await).await,
                &format!(
                    "this move needs a countersignature (needs 1), but states needs 0: event {root} was not signed or vouched for by the mover"
                ),
            );
            let m = mv(1).await;
            ok(&c, &m, "the colleague's move stating 1").await;
            assert_eq!(
                overlay_rows(&c, m.id).await,
                0,
                "a pending move moved something"
            );
        }
    }
);

// RESIDUAL (#1271, ADR-0120 "Not guaranteed"): a colleague's `attested` sign-off of a part that
// went in UNSIGNED (the quarantine timer committed it) still counts as theirs, so they move the
// note alone. db/071 does not ask who drafted a `sign-off`, and the node plans `attested` for
// such a part. Pinned so a ruling on #1271 changes this test on purpose.
db_test!(
    residual_a_colleagues_sign_off_of_an_unsigned_part_lets_them_move_it_alone,
    |c| {
        let k = case(&mut c).await;
        let root = timer_part(&mut c, &k.w.node_sk, k.w.a).await; // the author's, unsigned
        let colleague = member(&c, "drm", "Dr Colleague", "registrar").await;
        let v = Vouch {
            patient: k.w.a,
            target: root,
            address: address_hex(&c, root).await,
            act: VouchAct::SignOff,
            role: VouchRole::Attested,
            sk: &colleague.sk,
            kid: &colleague.kid,
        };
        let vouch = submit_vouch(&c, &v)
            .await
            .expect("the colleague signs it off");
        let mut set = vec![root, vouch];
        set.sort();
        let m = move_of(
            &c,
            root,
            &set,
            k.w.a,
            k.w.b,
            0,
            Basis::Misfiled,
            &colleague.sk,
            &colleague.kid,
        )
        .await;
        ok(&c, &m, "the colleague's needs 0 move").await;
        assert_eq!(listed(&c, k.w.b).await, vec![root]);
    }
);

// Review focus 2: moving a note back is a move like any other. Someone who signed none of it
// needs a countersignature, and once given the tables are as before the first move.
db_test!(
    a_reverse_move_by_another_needs_one_and_once_countersigned_restores_the_tables,
    |c| {
        let k = case(&mut c).await;
        let before = settle(&c).await;
        ok(&c, &by_mover(&c, &k, 0).await, "the first move").await;
        assert_eq!(listed(&c, k.w.b).await, k.parts);
        let zed = member(&c, "zed", "Dr Zed", "registrar").await;
        let back = |needs| {
            move_as(
                &c,
                &k,
                k.w.b,
                k.w.a,
                needs,
                Basis::WrongChart,
                &zed.sk,
                &zed.kid,
            )
        };
        refused(
            submit(&c, &back(0).await).await,
            &format!(
                "this move needs a countersignature (needs 1), but states needs 0: event {} was not signed or vouched for by the mover",
                k.set[0]
            ),
        );
        let m = back(1).await;
        ok(&c, &m, "the reverse move stating 1").await;
        assert_eq!(listed(&c, k.w.b).await, k.parts, "pending: still on B");
        let rita = holder(&c, "rita", "senior-clinician").await;
        let cs = followup_as(
            &c,
            FollowUp::Countersign,
            &m,
            &m.address,
            k.w.b,
            &rita.sk,
            &rita.kid,
        )
        .await;
        ok(&c, &cs, "the countersign").await;
        assert_eq!(listed(&c, k.w.a).await, k.parts);
        assert!(listed(&c, k.w.b).await.is_empty());
        assert_same(&snapshot(&c).await, &before, "moved back");
        assert_converged(&c, &k, "moved back").await;
    }
);

// ---------------------------------------------------------------------------------------------
// Pins for Rulings R11 and R12 (ADR-0120, "Rulings made during the build")
// ---------------------------------------------------------------------------------------------

/// `cairn_reattribution_needs` for a mover key over named events (the helper in the door kit
/// fixes the mover and the note's whole set; these pins need their own).
async fn needs_for(c: &tokio_postgres::Client, mover: &str, k: &Case, ids: &[Uuid]) -> i64 {
    let ids: Vec<String> = ids.iter().map(Uuid::to_string).collect();
    let n: String = c
        .query_one(
            "SELECT cairn_reattribution_needs( \
                 jsonb_build_object('signer_key_id', $1::text, 'payload', \
                                    jsonb_build_object('basis', 'misfiled')), \
                 $2::text::uuid, $3::text::uuid, $4::text[]::uuid[])::text",
            &[&mover, &k.w.a.to_string(), &k.w.b.to_string(), &ids],
        )
        .await
        .unwrap()
        .get(0);
    serde_json::from_str::<serde_json::Value>(&n).unwrap()["needs"]
        .as_i64()
        .unwrap()
}

// Ruling R11: only an `attested` vouch counts. A `co-signed` row on a part no human signed is a
// shape the strict door refuses (db/071: a co-signature is for a part a human signed), but a
// peer can deliver it: the remote door checks structure only. It must not make the part the
// mover's to move alone. Mutation check: delete `a.role = 'attested'` in db/094 and this fails.
db_test!(
    a_peers_cosign_of_an_unsigned_part_does_not_make_it_the_movers,
    |c| {
        let k = case(&mut c).await;
        let colleague = member(&c, "drq", "Dr Colleague", "registrar").await;
        let part = timer_part(&mut c, &k.w.node_sk, k.w.a).await; // node-signed: no human signer
        assert_eq!(
            needs_for(&c, &colleague.kid, &k, &[part]).await,
            1,
            "the premise: an unsigned part is not the colleague's"
        );
        let v = Vouch {
            patient: k.w.a,
            target: part,
            address: address_hex(&c, part).await,
            act: VouchAct::SignOff,
            role: VouchRole::CoSigned,
            sk: &colleague.sk,
            kid: &colleague.kid,
        };
        // The strict door refuses it, which is why only a peer can deliver it.
        assert!(
            submit_vouch(&c, &v).await.is_err(),
            "the strict door admitted a co-sign of an unsigned part"
        );
        let hlc = db::next_hlc(&c, note_vouch_kit::ORIGIN).await.unwrap();
        let body = note_vouch_kit::vouch_body(Uuid::now_v7(), hlc, &v);
        let mut w = wire(&body, &colleague.sk, &colleague.kid);
        w.token = cairn_event::sign_attestation(
            &hex::decode(&w.address).unwrap(),
            &colleague.kid,
            "co-signed",
            &colleague.sk,
        )
        .unwrap();
        admit(&c, &w).await;
        let rows: i64 = c
            .query_one(
                "SELECT count(*) FROM clinical_note_attestation \
              WHERE target = $1::text::uuid AND role = 'co-signed'",
                &[&part.to_string()],
            )
            .await
            .unwrap()
            .get(0);
        assert_eq!(
            rows, 1,
            "the premise: the remote door projected the co-sign"
        );
        assert_eq!(
            needs_for(&c, &colleague.kid, &k, &[part]).await,
            1,
            "a co-sign row made the part the mover's"
        );
    }
);

// Ruling R12: a part another human signed stays another's after that key is repudiated, because
// `cairn_note_key_is_human` reads the append-only enrolment history, not the current key state.
// Mutation check: AND the R12 clause in db/094 with a not-repudiated test and this fails.
db_test!(
    a_vouch_over_a_since_repudiated_humans_part_still_needs_a_countersign,
    |c| {
        let k = case(&mut c).await;
        let root = signed(&mut c, &k.w, k.w.a, None).await; // signed by the world's human
        let colleague = member(&c, "drr", "Dr Colleague", "registrar").await;
        let v = Vouch {
            patient: k.w.a,
            target: root,
            address: address_hex(&c, root).await,
            act: VouchAct::SignOff,
            role: VouchRole::Attested,
            sk: &colleague.sk,
            kid: &colleague.kid,
        };
        submit_vouch(&c, &v).await.expect("the attested sign-off");
        assert_eq!(
            needs_for(&c, &colleague.kid, &k, &[root]).await,
            1,
            "before repudiation"
        );
        // Repudiate the author's key (re-key first, as db/004 orders it).
        let aid: Vec<u8> = c
            .query_one(
                "SELECT actor_id FROM actor_event WHERE signing_key_id = $1 AND op = 'enroll'",
                &[&k.w.human_kid],
            )
            .await
            .unwrap()
            .get(0);
        rotate(&c, &k.w.human_kid).await;
        c.execute(
            "SELECT cairn_actor_append($1, 'repudiate', $2, 'console', NULL)",
            &[&aid, &k.w.human_kid],
        )
        .await
        .unwrap();
        let state: String = c
            .query_one("SELECT cairn_key_confirmation($1)", &[&k.w.human_kid])
            .await
            .unwrap()
            .get(0);
        assert_eq!(state, "repudiated", "the fixture's premise");
        assert_eq!(
            needs_for(&c, &colleague.kid, &k, &[root]).await,
            1,
            "a repudiated signer's part became the vouching colleague's"
        );
    }
);
