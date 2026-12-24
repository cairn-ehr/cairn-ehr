//! §5.9 part B (ADR-0063) — the read model SURVIVES a crypto-shred, and the
//! prospective/effective anti-drift pins.
//!
//! Two things live here. The first is survival: after a rung-3 shred destroys a sealed
//! body's custody, the safety signal on the envelope still reads. The second is the
//! anti-drift pins: `cairn_prospective_sensitivity` (db/049 section 6) duplicates
//! `cairn_effective_sensitivity`'s arms (db/048 section 11), and these tests pin the two
//! against each other. db/049 names two of them; `safety_emission.rs` points at this file.
//!
//! This is one of three suites that pin the read model's three properties. The other two
//! are `safety_read_totality.rs` (TOTAL over any stored shape) and
//! `safety_read_recoarsening.rs` (re-coarsens by the CURRENT grade). They were one file
//! until #402; the fixtures they share live in `common/safety_read_kit.rs`.
//!
//! Every test here self-skips without `$CAIRN_TEST_PG` (`cs()` returns `None`): it returns
//! early and cargo still prints `ok`, so a local `cargo test` without the variable proves
//! nothing here. `scripts/run-db-gated-tests.sh` bakes the variable in.
mod common;
#[path = "common/safety_read_kit.rs"]
mod safety_read_kit;
use cairn_event::seal::{derive_unwrap_secret, seal_event_payload, seal_stub_twin, unwrap_public};
use cairn_event::sensitivity::SubjectKind;
use common::{cs, setup};
use safety_read_kit::{assert_grade, grade_chart, note_with_safety, OVERLAY_TABLES};
use uuid::Uuid;

#[tokio::test]
async fn the_signal_survives_a_crypto_shred() {
    let Some(base) = cs() else { return };
    // The guard is a Client holding a per-database advisory lock: it must stay BOUND for
    // the whole test, and it is taken BEFORE connect_and_load_schema (every existing suite
    // does this in execution order).
    let _guard = cairn_node::db::test_serial_guard(&base).await.unwrap();
    let c = cairn_node::db::connect_and_load_schema(&base)
        .await
        .unwrap();
    let (sk, kid) = setup(&c, OVERLAY_TABLES).await;
    let patient = Uuid::now_v7();

    // THE BODY IS GENUINELY SEALED, and that is the whole point of the fixture.
    //
    // The obvious cheap version of this test uses an unsealed `note.added` like every
    // other test here. It is worthless: db/020 populates event_clear/event_dek ONLY on
    // the sealed-with-custody arm, so on a plaintext note the rung-3 scrub has nothing
    // to destroy and `cairn_execute_shred` could regress to an empty function body with
    // this test still green. The assertions below therefore establish that custody
    // EXISTED and then that the shred DESTROYED it — otherwise "survives a crypto-shred"
    // is a claim about a shred that never happened.
    //
    // The seal is a payload-level container (`payload.sealed`, db/020 step 7), not a
    // property of the event type, so `note.added` can carry one exactly as a medication
    // verb does — which keeps this fixture free of the medication projections.
    let event_id = Uuid::now_v7().to_string();
    let id: Uuid = event_id.parse().expect("uuid");
    let (container, dek) = seal_event_payload(
        &serde_json::json!({"text": "termination of pregnancy"}),
        "termination of pregnancy",
        &event_id,
    )
    .expect("seals");
    // The node's unwrap key is what lets the apply door wrap this event's DEK into
    // custody. Derived at runtime from the signing key — never a literal (house rule 6).
    let secret = derive_unwrap_secret(&cairn_event::keys::Secret32::from_bytes(sk.to_bytes()));
    c.execute(
        "SELECT cairn_register_unwrap_key($1)",
        &[&unwrap_public(&secret).as_bytes().as_slice()],
    )
    .await
    .expect("unwrap key registered");

    let body = cairn_event::EventBody {
        event_id,
        patient_id: patient.to_string(),
        event_type: "note.added".into(),
        schema_version: "note/1".into(),
        hlc: cairn_event::Hlc {
            wall: 16,
            counter: 0,
            node_origin: "n1".into(),
        },
        t_effective: None,
        signer_key_id: kid.clone(),
        contributors: serde_json::json!([{"actor_id": kid, "role": "recorded"}]),
        payload: container,
        attachments: vec![],
        plaintext_twin: Some(seal_stub_twin("note.added")),
        clock_grade: cairn_event::ClockGrade::SelfAsserted,
        // The clear signal rides on the ENVELOPE, outside the seal — that is the entire
        // §5.9 mechanism: a node with no custody still reads it.
        safety: Some(
            serde_json::json!({"rung": "precise", "class": "rh-sensitizing", "severity": "high"}),
        ),
    };
    let signed = cairn_event::sign(&body, &sk).expect("signs");
    c.execute(
        "SELECT apply_remote_event($1, NULL, NULL, $2)",
        &[&signed.signed_bytes, &dek.as_bytes().as_slice()],
    )
    .await
    .expect("the sealed body is admitted WITH custody");

    // Custody exists BEFORE the shred. Without this the post-shred zero below would also
    // be satisfied by custody that was never created — a test that passes for the wrong
    // reason in precisely the direction this one is about.
    let (clear_before, dek_before) = custody_counts(&c, id).await;
    assert_eq!(clear_before, 1, "the sealed body has a derived clear view");
    assert_eq!(dek_before, 1, "and a wrapped DEK");

    // The rung-3 shred: custody and derived plaintext die; event_log never does.
    c.execute(
        "SELECT cairn_execute_shred($1::text::uuid, $1::text::uuid, 'test')",
        &[&id.to_string()],
    )
    .await
    .expect("shred");

    let (clear_after, dek_after) = custody_counts(&c, id).await;
    assert_eq!(
        clear_after, 0,
        "the shred destroyed the derived plaintext — if this is non-zero the test below \
         is asserting that a signal survived an erasure that never occurred"
    );
    assert_eq!(
        dek_after, 0,
        "and the wrapped DEK: the body is unreadable now"
    );

    let row = c
        .query_one(
            "SELECT rung, class FROM cairn_event_safety($1::text::uuid)",
            &[&id.to_string()],
        )
        .await
        .expect(
            "the safety projection outlives the body it protects — the Rh-after-termination \
             signal must reach a future antenatal clinician even after the episode is erased",
        );
    assert_eq!(row.get::<_, String>(0), "precise");
    assert_eq!(
        row.get::<_, Option<String>>(1).as_deref(),
        Some("rh-sensitizing")
    );
}

/// `(event_clear rows, event_dek rows)` for one event — the two things a rung-3 shred is
/// required to destroy (db/037 section 7). Read as counts rather than existence flags so a
/// failure message says how many rows were actually there.
async fn custody_counts(c: &tokio_postgres::Client, event: Uuid) -> (i64, i64) {
    let row = c
        .query_one(
            "SELECT (SELECT count(*) FROM event_clear WHERE event_id = $1::text::uuid), \
                    (SELECT count(*) FROM event_dek   WHERE event_id = $1::text::uuid)",
            &[&event.to_string()],
        )
        .await
        .expect("custody counts");
    (row.get(0), row.get(1))
}

#[tokio::test]
async fn prospective_matches_effective_given_the_same_chart_and_thread() {
    let Some(base) = cs() else { return };
    // The guard is a Client holding a per-database advisory lock: it must stay BOUND for
    // the whole test, and it is taken BEFORE connect_and_load_schema (every existing suite
    // does this in execution order).
    let _guard = cairn_node::db::test_serial_guard(&base).await.unwrap();
    let c = cairn_node::db::connect_and_load_schema(&base)
        .await
        .unwrap();
    let (sk, kid) = setup(&c, OVERLAY_TABLES).await;
    let patient = Uuid::now_v7();

    // The anti-drift pin. cairn_prospective_sensitivity duplicates cairn_effective_
    // sensitivity's arms minus the event arm, because at emission time the event does not
    // exist yet. If the two ever disagree for an event carrying no event-scoped assertion,
    // one of them has drifted.
    //
    // It compares the two FUNCTIONS against each other rather than either against a
    // hardcoded grade, because the drift this guards against would move BOTH away from a
    // literal at once (a new grade interposed in db/048's ladder, say). The trailing
    // literal assertion is a sanity check that the fixture is exercising something at all
    // — a green "routine == routine" would otherwise be indistinguishable from a pass.
    grade_chart(&c, &sk, &kid, patient, 20, "restricted").await;
    let id = note_with_safety(
        &c,
        &sk,
        &kid,
        patient,
        21,
        serde_json::json!({"rung": "existence"}),
    )
    .await;

    let eff: String = c
        .query_one(
            "SELECT grade FROM cairn_effective_sensitivity($1::text::uuid)",
            &[&id.to_string()],
        )
        .await
        .expect("effective")
        .get(0);
    let pro: String = c
        .query_one(
            "SELECT grade FROM cairn_prospective_sensitivity($1::text::uuid, NULL)",
            &[&patient.to_string()],
        )
        .await
        .expect("prospective")
        .get(0);
    assert_eq!(
        pro, eff,
        "prospective and effective must agree when no event-scoped assertion stands"
    );
    assert_eq!(pro, "restricted");
}

#[tokio::test]
async fn a_dangling_event_scoped_assertion_coarsens_prospectively_too() {
    let Some(base) = cs() else { return };
    // The guard is a Client holding a per-database advisory lock: it must stay BOUND for
    // the whole test, and it is taken BEFORE connect_and_load_schema (every existing suite
    // does this in execution order).
    let _guard = cairn_node::db::test_serial_guard(&base).await.unwrap();
    let c = cairn_node::db::connect_and_load_schema(&base)
        .await
        .unwrap();
    let (sk, kid) = setup(&c, OVERLAY_TABLES).await;
    let patient = Uuid::now_v7();

    // The second half of the anti-drift pin, and the one that is easy to get wrong.
    //
    // "Minus the event arm" means minus the PRECISELY-TARGETED event arm — an event that
    // does not exist yet cannot be named by an assertion. It does NOT mean minus the
    // CATCH-ALL's event clause: db/048 section 11 reads an event-scoped assertion whose
    // target is not on this chart (a wrong chart, a dangling id, or — most often — an
    // event that has simply not replicated here yet) as coarsening the WHOLE chart. That
    // condition is fully computable before the new event exists.
    //
    // Were it dropped from the prospective grade, emission would compute 'routine' and
    // publish a PRECISE class in the clear on the wire, while every read of that same
    // event on this same node said 'existence'. The bytes cannot be recalled; the read
    // model cannot un-publish them. So the prospective grade must carry this arm.
    let never_replicated = Uuid::now_v7();
    assert_grade(
        &c,
        &sk,
        &kid,
        patient,
        22,
        SubjectKind::Event,
        never_replicated,
        "sequestered",
    )
    .await;
    let id = note_with_safety(
        &c,
        &sk,
        &kid,
        patient,
        23,
        serde_json::json!({"rung": "precise", "class": "rh-sensitizing", "severity": "high"}),
    )
    .await;

    let eff = c
        .query_one(
            "SELECT grade, subject_kind FROM cairn_effective_sensitivity($1::text::uuid)",
            &[&id.to_string()],
        )
        .await
        .expect("effective");
    let pro = c
        .query_one(
            "SELECT grade, subject_kind FROM cairn_prospective_sensitivity($1::text::uuid, NULL)",
            &[&patient.to_string()],
        )
        .await
        .expect("prospective");
    assert_eq!(
        (pro.get::<_, String>(0), pro.get::<_, String>(1)),
        (eff.get::<_, String>(0), eff.get::<_, String>(1)),
        "a dangling event-scoped assertion coarsens chart-wide at READ; it must coarsen \
         identically at EMISSION, or this node publishes what it will then refuse to show"
    );
    assert_eq!(eff.get::<_, String>(0), "sequestered");
    assert_eq!(
        eff.get::<_, String>(1),
        "coarsened",
        "'coarsened' — something applies chart-wide that we could not match to a subject"
    );

    // And the read side does its half: the peer's precise rung is pulled down.
    let read = c
        .query_one(
            "SELECT rung, class FROM cairn_event_safety($1::text::uuid)",
            &[&id.to_string()],
        )
        .await
        .expect("read model");
    assert_eq!(read.get::<_, String>(0), "existence");
    assert!(read.get::<_, Option<String>>(1).is_none());
}

#[tokio::test]
async fn the_prospective_thread_arms_match_coarsen_and_bound() {
    let Some(base) = cs() else { return };
    // The guard is a Client holding a per-database advisory lock: it must stay BOUND for
    // the whole test, and it is taken BEFORE connect_and_load_schema (every existing suite
    // does this in execution order).
    let _guard = cairn_node::db::test_serial_guard(&base).await.unwrap();
    let c = cairn_node::db::connect_and_load_schema(&base)
        .await
        .unwrap();
    let (sk, kid) = setup(&c, OVERLAY_TABLES).await;
    let patient = Uuid::now_v7();

    // The other two arms of cairn_prospective_sensitivity. The anti-drift tests above
    // exercise only the chart and dangling-event arms, because both of their fixtures are
    // `note.added` — a type db/048 section 10b's gate declares thread-free, so the
    // matched-thread arm and the unresolved bound never fire for them and could be deleted
    // with those tests green.
    //
    // WHAT THIS PINS AND WHAT IT DOES NOT. `p_thread` is a PARAMETER, so all three arms are
    // reachable directly and are pinned here. This does NOT pin agreement with db/048
    // section 11 for a thread-BEARING event, which needs a sealed medication verb with
    // read-custody so `cairn_event_thread` resolves. That pin is safety_emission.rs's
    // `prospective_matches_effective_for_a_thread_bearing_event_given_equal_custody` (#399).
    let thread = Uuid::now_v7();
    assert_grade(
        &c,
        &sk,
        &kid,
        patient,
        50,
        SubjectKind::Thread,
        thread,
        "restricted",
    )
    .await;

    let prospective = |arg: Option<Uuid>| {
        let c = &c;
        async move {
            let row = c
                .query_one(
                    "SELECT grade, subject_kind FROM cairn_prospective_sensitivity(\
                     $1::text::uuid, $2::text::uuid)",
                    &[&patient.to_string(), &arg.map(|t| t.to_string())],
                )
                .await
                .expect("prospective");
            (row.get::<_, String>(0), row.get::<_, String>(1))
        }
    };

    // 1. THIS thread — the precisely-targeted arm. The grade applies and names its own kind.
    assert_eq!(
        prospective(Some(thread)).await,
        ("restricted".into(), "thread".into()),
        "an assertion on the thread we are about to write on applies precisely"
    );

    // 2. A DIFFERENT thread, whose subject this node CANNOT RESOLVE — stays silent (#404).
    //
    //    This arm asserted the opposite until #404: that any thread assertion not naming
    //    our thread "coarsens chart-wide, never evaporates", attributed to db/048 section
    //    11. That is NOT section 11's rule for threads, and the misattribution is what let
    //    the bug through. db/048 asks the POSITIVE question — is the named thread known
    //    here AND demonstrably on a DIFFERENT chart — precisely because
    //    `medication_statement` is custody-gated and absent from the cairn-sync subset, so
    //    "not found" is the NORMAL state and carries no information at all. Using the
    //    'event' arm's ABSENCE shape here would coarsen every chart on every custody-less
    //    node, which is what section 10b's type gate exists to prevent.
    //
    //    `thread` above is a bare UUID with no medication_statement row, so
    //    `cairn_thread_patient` cannot resolve it and the arm correctly stays silent.
    //
    //    THE OTHER HALF — a thread that DOES resolve, on ANOTHER chart, which must coarsen
    //    — cannot be built here: no test in this file authors a medication thread, so no
    //    thread ever resolves.
    //    FOR THIS FUNCTION IT IS NOT PINNED ANYWHERE YET (#1440). This comment used to say
    //    safety_emission.rs's
    //    `a_grade_on_another_thread_of_the_same_chart_does_not_coarsen_this_one` pinned it;
    //    that test has real, resolvable threads, but both are on the SAME chart, so the
    //    coarsening clause never fires in it. db/048's copy of the clause IS pinned, by
    //    sensitivity_ladder.rs's
    //    `f2iv_a_thread_assertion_naming_a_thread_on_another_chart_coarsens`, which shows
    //    how to build the case: through the remote door, since the local one refuses it.
    assert_eq!(
        prospective(Some(Uuid::now_v7())).await,
        ("routine".into(), "none".into()),
        "a thread assertion this node cannot resolve carries no information — coarsening \
         on it would blur every chart on every custody-less node (db/048's own argument)"
    );

    // 3. NO thread — decision 9's conservative bound. At emission time an unresolved thread
    //    is the honest reading of "this event MAY be on that thread", and the safe answer to
    //    a maybe is the protected one. A caller passing NULL must not be handed 'routine'.
    assert_eq!(
        prospective(None).await,
        ("restricted".into(), "coarsened".into()),
        "an unknown thread takes the bound — the failure direction here must be \
         over-coarsening, never disclosure"
    );

    // And the floor under all three: a chart with no assertion at all still reads 'routine',
    // so the bound above is a real answer rather than this function coarsening everything.
    let clean = Uuid::now_v7();
    let row = c
        .query_one(
            "SELECT grade, subject_kind FROM cairn_prospective_sensitivity(\
             $1::text::uuid, NULL)",
            &[&clean.to_string()],
        )
        .await
        .expect("prospective");
    assert_eq!(
        (row.get::<_, String>(0), row.get::<_, String>(1)),
        ("routine".to_string(), "none".to_string()),
        "absence is not unknown (principle 4) — no assertion reads routine, never a bound"
    );
}
