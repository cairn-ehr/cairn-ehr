//! #173 — the cairn_event_twin registry. DB-gated on $CAIRN_TEST_PG, serialized
//! cluster-wide via db::test_serial_guard (same idiom as medication.rs). Part 1 (this
//! file, Task 1): the registry table's validation trigger fails closed on a check_fn that
//! does not exist with the unified (text, jsonb) signature. Part 2 (Task 3) adds per-type
//! dispatch tests.
use cairn_node::db;

fn cs() -> Option<String> {
    std::env::var("CAIRN_TEST_PG").ok()
}

/// The real RAISE EXCEPTION text (tokio_postgres wraps DB errors as a generic "db error").
fn db_msg(e: &tokio_postgres::Error) -> String {
    e.as_db_error()
        .map(|d| d.message().to_string())
        .unwrap_or_else(|| e.to_string())
}

#[tokio::test]
async fn registry_trigger_rejects_missing_check_fn() {
    let Some(base) = cs() else { return };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();

    // Defensive cleanup: clear any `test.*` residue an earlier interrupted run may have
    // leaked into the shared registry (rows are otherwise deleted per-insert below), so this
    // test and the count assertion in registry_is_seeded_with_the_expected_mapping stay
    // robust regardless of prior-run state.
    c.execute(
        "DELETE FROM cairn_event_twin_check WHERE event_type LIKE 'test.%'",
        &[],
    )
    .await
    .unwrap();

    // A registry row naming a function that does not exist is refused at insert time.
    let err = c
        .execute(
            "INSERT INTO cairn_event_twin_check (event_type, check_fn, twin_required_msg) \
             VALUES ('test.bogus.asserted', 'cairn_check_does_not_exist', 'x')",
            &[],
        )
        .await
        .expect_err("bogus check_fn must be rejected");
    assert!(
        db_msg(&err).contains("does not exist"),
        "unexpected: {}",
        db_msg(&err)
    );

    // A row naming an existing (text, jsonb) check fn is accepted, then cleaned up.
    c.execute(
        "INSERT INTO cairn_event_twin_check (event_type, check_fn, twin_required_msg) \
         VALUES ('test.ok.asserted', 'cairn_check_medication_assertion', 'x')",
        &[],
    )
    .await
    .expect("valid (text,jsonb) check fn must be accepted");
    c.execute(
        "DELETE FROM cairn_event_twin_check WHERE event_type = 'test.ok.asserted'",
        &[],
    )
    .await
    .unwrap();

    // A row with NULL check_fn (twin-required-only, no structural check) is accepted.
    c.execute(
        "INSERT INTO cairn_event_twin_check (event_type, check_fn, twin_required_msg) \
         VALUES ('test.nullfn.asserted', NULL, 'x')",
        &[],
    )
    .await
    .expect("NULL check_fn must be accepted");
    c.execute(
        "DELETE FROM cairn_event_twin_check WHERE event_type = 'test.nullfn.asserted'",
        &[],
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn registry_is_seeded_with_the_expected_mapping() {
    let Some(base) = cs() else { return };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();

    // Robustness: ignore any `test.*` residue a prior interrupted run may have leaked, so the
    // count reflects only the migration-seeded rows.
    c.execute(
        "DELETE FROM cairn_event_twin_check WHERE event_type LIKE 'test.%'",
        &[],
    )
    .await
    .unwrap();

    // Assert the full 40-row mapping is present so a dropped registration is caught.
    let n: i64 = c
        .query_one("SELECT count(*) FROM cairn_event_twin_check", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(n, 40, "expected 40 seeded twin-check rows");

    // Lock the FULL registry contract. This table is now the single source of floor-wiring
    // truth, so assert every (event_type → check_fn, twin_required_msg) mapping byte-for-byte
    // rather than a count + one spot-check: a future slice that mis-points a check_fn or
    // mis-transcribes a twin_required_msg is caught here directly, not merely if the broad
    // behaviour suite happens to exercise that exact negative path. Strings are transcribed
    // verbatim from the seeding migrations (db/005, db/010–042). twin_required_msg is an
    // Option: the #191 suppression rows carry a structural check but NO twin requirement
    // (a suppression keeps the honest ADR-0039 skeleton fallback).
    let mut expected: Vec<(&str, &str, Option<&str>)> = vec![
        (
            "salience.downgrade",
            "cairn_check_suppression_overlay",
            None,
        ),
        (
            "visibility.suppress",
            "cairn_check_suppression_overlay",
            None,
        ),
        (
            "demographic.identifier.asserted",
            "cairn_check_identifier_assertion",
            Some("demographic assertion requires a non-empty authored twin (§4.5)"),
        ),
        (
            "demographic.field.asserted",
            "cairn_check_demographic_field",
            Some("demographic assertion requires a non-empty authored twin (§4.5)"),
        ),
        (
            "erasure.shred.asserted",
            "cairn_check_erasure_shred",
            Some("erasure.shred requires a non-empty authored twin (the tombstone must be legible — ADR-0052)"),
        ),
        (
            "identity.link.asserted",
            "cairn_check_link_assertion",
            Some("identity linkage assertion requires a non-empty authored twin (§5.7)"),
        ),
        (
            "identity.unlink.asserted",
            "cairn_check_link_assertion",
            Some("identity linkage assertion requires a non-empty authored twin (§5.7)"),
        ),
        (
            "identity.dispute.asserted",
            "cairn_check_dispute_assertion",
            Some("identity dispute assertion requires a non-empty authored twin (§5.7)"),
        ),
        (
            "identity.dispute.resolved",
            "cairn_check_dispute_assertion",
            Some("identity dispute assertion requires a non-empty authored twin (§5.7)"),
        ),
        (
            "identity.pending.asserted",
            "cairn_check_identity_state_assertion",
            Some("identity-state assertion requires a non-empty authored twin (§5.7)"),
        ),
        (
            "identity.identify.asserted",
            "cairn_check_identity_state_assertion",
            Some("identity-state assertion requires a non-empty authored twin (§5.7)"),
        ),
        (
            "identity.repudiate.asserted",
            "cairn_check_repudiation_assertion",
            Some("identity repudiation assertion requires a non-empty authored twin (§5.7)"),
        ),
        (
            "identity.reattribute.asserted",
            "cairn_check_reattribution_assertion",
            Some("a reattribution requires a non-empty authored twin (§5.5)"),
        ),
        // db/093 (ADR-0119, reattribution slice 3): a move's countersign and its withdraw.
        (
            "identity.reattribute-countersign.asserted",
            "cairn_check_reattribution_followup",
            Some("a reattribution countersignature requires a non-empty authored twin (§5.5)"),
        ),
        (
            "identity.reattribute-withdraw.asserted",
            "cairn_check_reattribution_followup",
            Some("a reattribution withdrawal requires a non-empty authored twin (§5.5)"),
        ),
        (
            "clinical.medication.asserted",
            "cairn_check_medication_assertion",
            Some("medication assertion requires a non-empty authored twin (§3.13/§3.3)"),
        ),
        (
            "clinical.medication-cessation.asserted",
            "cairn_check_medication_assertion",
            Some("medication assertion requires a non-empty authored twin (§3.13/§3.3)"),
        ),
        (
            "clinical.medication-dose-change.asserted",
            "cairn_check_medication_dose",
            Some("medication dose assertion requires a non-empty authored twin (§3.13/§3.3)"),
        ),
        (
            "clinical.medication-dose-correction.asserted",
            "cairn_check_medication_dose",
            Some("medication dose assertion requires a non-empty authored twin (§3.13/§3.3)"),
        ),
        (
            "clinical.medication-attestation.asserted",
            "cairn_check_medication_attestation",
            Some("medication attestation requires a non-empty authored twin (§3.13/§3.3)"),
        ),
        (
            "clinical.medication-reconciliation.asserted",
            "cairn_check_medication_reconciliation",
            Some("medication reconciliation requires a non-empty authored twin (§3.13/§3.3)"),
        ),
        (
            "clinical.medication-separation.asserted",
            "cairn_check_medication_reconciliation",
            Some("medication reconciliation requires a non-empty authored twin (§3.13/§3.3)"),
        ),
        (
            "clinical.medication-coding.asserted",
            "cairn_check_medication_coding_overlay",
            Some("medication coding requires a non-empty authored twin (§3.13/§3.3)"),
        ),
        (
            "clinical.medication-coding-correction.asserted",
            "cairn_check_medication_coding_overlay",
            Some("medication coding correction requires a non-empty authored twin (§3.13/§3.3)"),
        ),
        // db/045 (#344): the registration floor. §3.13 rather than a §5 reference because
        // the requirement being cited is the legibility twin itself, not the registration
        // prose — the message is transcribed verbatim from db/045's registry INSERT.
        (
            "identity.registration.asserted",
            "cairn_check_registration_assertion",
            Some("registration requires a non-empty authored twin (§3.13)"),
        ),
        // db/048 (#232): the §5.9 sensitivity stream's two verbs.
        (
            "sensitivity.grade.asserted",
            "cairn_check_sensitivity_grade",
            Some("sensitivity assertion requires a non-empty authored twin (a grade must be legible without a schema — principle 11)"),
        ),
        (
            "sensitivity.grade-withdrawal.asserted",
            "cairn_check_sensitivity_withdrawal",
            Some("sensitivity withdrawal requires a non-empty authored twin (the audited why must be legible)"),
        ),
        // db/059 (ADR-0081, #803): the medication withhold ("W") and its release.
        (
            "clinical.medication-withhold.asserted",
            "cairn_check_medication_withhold",
            Some("medication withhold requires a non-empty authored twin (§3.13/§3.3)"),
        ),
        (
            "clinical.medication-withhold-release.asserted",
            "cairn_check_medication_withhold",
            Some("medication withhold release requires a non-empty authored twin (§3.13/§3.3)"),
        ),
        // db/064 (ADR-0041, sign-in slice 3a): the text progress note.
        (
            "clinical.note.asserted",
            "cairn_check_note_assertion",
            Some("note assertion requires a non-empty authored twin (§3.13/§3.19)"),
        ),
        // db/068 (ADR-0089, sign-in slice 3b-2b): the audited discard of a draft note.
        (
            "clinical.note-discard.asserted",
            "cairn_check_note_discard",
            Some("note discard requires a non-empty authored twin (§3.13/§3.19)"),
        ),
        // db/071 (ADR-0092, sign-in slice 3c-2): the later vouch for a note part.
        (
            "clinical.note-attestation.asserted",
            "cairn_check_note_attestation",
            Some("note attestation requires a non-empty authored twin (§3.13/§3.19)"),
        ),
        // db/074 (allergy slice 1): the allergy list's entry and "none known" statement.
        (
            "clinical.allergy.asserted",
            "cairn_check_allergy_assertion",
            Some("allergy assertion requires a non-empty authored twin (§3.13/§3.3)"),
        ),
        (
            "clinical.allergy-none.asserted",
            "cairn_check_allergy_none_assertion",
            Some("allergy-none assertion requires a non-empty authored twin (§3.13/§3.3)"),
        ),
        // db/075 (allergy slice 2): the de-label by challenge and the entered-in-error withdrawal.
        (
            "clinical.allergy-challenge.asserted",
            "cairn_check_allergy_challenge",
            Some("allergy challenge requires a non-empty authored twin (§3.13/§3.3)"),
        ),
        (
            "clinical.allergy-retraction.asserted",
            "cairn_check_allergy_retraction",
            Some("allergy retraction requires a non-empty authored twin (§3.13/§3.3)"),
        ),
        // db/079 (batch charting slice 2a): a version of a drug the clinician set aside.
        (
            "clinical.medication-set-aside.asserted",
            "cairn_check_medication_set_aside",
            Some("medication set-aside requires a non-empty authored twin (§3.13/§3.3)"),
        ),
        // db/080 §2 (batch charting slice 2b): "checked: not current" on a set-aside version.
        (
            "clinical.medication-set-aside-checked.asserted",
            "cairn_check_medication_version_checked",
            Some("medication version-checked requires a non-empty authored twin (§3.13/§3.3)"),
        ),
        // db/082 §1 (charting slice 2): a dose given (a stat order's, or any line's).
        (
            "clinical.medication-given.asserted",
            "cairn_check_medication_given",
            Some("medication given requires a non-empty authored twin (§3.13/§3.3)"),
        ),
        // db/082 §2: "entered in error" for a given dose.
        (
            "clinical.medication-given-retraction.asserted",
            "cairn_check_medication_given_retraction",
            Some("medication given retraction requires a non-empty authored twin (§3.13/§3.3)"),
        ),
    ];
    expected.sort();

    // Sort BOTH sides in Rust (byte-lexicographic) so the comparison never depends on the
    // node's default TEXT collation for ORDER BY. get::<_, String> on check_fn asserts
    // non-null; twin_required_msg is an Option (the #191 suppression rows carry NULL).
    let rows = c
        .query(
            "SELECT event_type, check_fn, twin_required_msg FROM cairn_event_twin_check",
            &[],
        )
        .await
        .unwrap();
    let mut actual: Vec<(String, String, Option<String>)> = rows
        .iter()
        .map(|r| {
            (
                r.get::<_, String>(0),
                r.get::<_, String>(1),
                r.get::<_, Option<String>>(2),
            )
        })
        .collect();
    actual.sort();
    let actual_ref: Vec<(&str, &str, Option<&str>)> = actual
        .iter()
        .map(|(et, cf, msg)| (et.as_str(), cf.as_str(), msg.as_deref()))
        .collect();

    assert_eq!(
        actual_ref, expected,
        "registry mapping drifted from the verbatim seed contract"
    );
}

#[tokio::test]
async fn dispatch_runs_the_registered_structural_check() {
    let Some(base) = cs() else { return };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();

    // Call the dispatcher directly with a structurally-invalid link body (empty payload →
    // no subjects). cairn_check_link_assertion must fire and RAISE — proof the registry
    // dispatched to a check, not the skeleton. (An authored twin is present, so a raise can
    // only come from the structural check running BEFORE the authored-twin return.)
    let body = r#"{"schema_version":"identity.link/1",
                   "patient_id":"00000000-0000-0000-0000-000000000001",
                   "plaintext_twin":"linked","payload":{}}"#;
    // NOTE: cast as $1::text::jsonb, not $1::jsonb — with a bare ::jsonb cast, Postgres's
    // parameter-type inference reports OID jsonb for $1, and tokio-postgres's `ToSql` for
    // `&str` only accepts TEXT/VARCHAR/NAME/UNKNOWN, so binding fails client-side with a
    // `WrongType` error *before* the query ever reaches the server. Because that client-side
    // error also satisfies `.expect_err(...)`, the bare-cast form is a false green: it never
    // proves dispatch reached the check. `$1::text::jsonb` matches the established codebase
    // idiom (see recall_epoch.rs) — parameter type resolves to text, cast to jsonb happens
    // server-side after binding.
    let err = c
        .query_one(
            "SELECT cairn_event_twin('identity.link.asserted', $1::text::jsonb)",
            &[&body],
        )
        .await
        .expect_err("an invalid link body must be refused by the dispatched check");
    let msg = db_msg(&err);
    assert!(!msg.is_empty());
    assert!(
        msg.contains("§5.7") || msg.contains("link assertion"),
        "expected a link-assertion structural-check message, got: {msg}"
    );
}

#[tokio::test]
async fn unregistered_type_gets_skeleton_no_raise() {
    let Some(base) = cs() else { return };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();

    // A type with no registry row and no authored twin returns the mechanical skeleton and
    // does NOT raise (honest degradation, ADR-0039) — matches note.added behaviour today.
    let body = r#"{"schema_version":"note/1",
                   "patient_id":"00000000-0000-0000-0000-000000000001",
                   "payload":{"text":"hi"}}"#;
    // $1::text::jsonb — see the comment in dispatch_runs_the_registered_structural_check for
    // why a bare $1::jsonb cast fails client-side under tokio-postgres.
    let twin: String = c
        .query_one(
            "SELECT cairn_event_twin('note.added', $1::text::jsonb)",
            &[&body],
        )
        .await
        .expect("unregistered type must not raise")
        .get(0);
    assert!(twin.contains("[note.added]"));
}

#[tokio::test]
async fn registered_type_absent_twin_raises_required_msg() {
    let Some(base) = cs() else { return };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();

    // A STRUCTURALLY-VALID link body (distinct valid subjects + non-empty provenance) that
    // passes the dispatched floor check but carries NO authored twin. This isolates the
    // twin-REQUIRED path driven by the registry's twin_required_msg column: the structural
    // check passes, so the only remaining raise is the hard-require branch. Proves the
    // twin-required policy is sourced from the registry row (ADR-0039 hard-require), not from
    // any residual per-type dispatch code — a path the structural-check and skeleton tests
    // above do not exercise.
    let body = r#"{"schema_version":"identity.link/1",
                   "patient_id":"00000000-0000-0000-0000-000000000001",
                   "payload":{"subject_a":"00000000-0000-0000-0000-0000000000aa",
                              "subject_b":"00000000-0000-0000-0000-0000000000bb",
                              "provenance":"test"}}"#;
    // $1::text::jsonb — see dispatch_runs_the_registered_structural_check for why a bare
    // $1::jsonb cast false-greens under tokio-postgres.
    let err = c
        .query_one(
            "SELECT cairn_event_twin('identity.link.asserted', $1::text::jsonb)",
            &[&body],
        )
        .await
        .expect_err("a registered twin-required type with no authored twin must raise");
    let msg = db_msg(&err);
    assert!(
        msg.contains("requires a non-empty authored twin") && msg.contains("§5.7"),
        "expected the registry twin_required_msg for a link assertion, got: {msg}"
    );
}

#[tokio::test]
async fn medication_registry_rows_heal_to_migration_text_on_replay() {
    // #214 — the medication registry rows' error strings carried a spec mislabel
    // (§3.15/§3.16; medication prose lives at data-model §3.3). Because every loader
    // replays db/*.sql on connect, fixing the string in the migration is only real if
    // the replay CONVERGES an existing row to the migration text: the medication
    // registrations use ON CONFLICT DO UPDATE (not DO NOTHING), so a stale or tampered
    // twin_required_msg/check_fn is healed on the next connect. Pin that here by
    // tampering one row as the (privileged) test connection, replaying via a fresh
    // connect_and_load_schema, and asserting the migration text is back.
    let Some(base) = cs() else { return };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();

    // Tamper BOTH converged columns. check_fn must be tampered to an EXISTING
    // (text, jsonb) function — the db/005 validate trigger fail-closes on a
    // nonexistent one — which is also the realistic drift shape (a wrong-but-real
    // check wired to the wrong type).
    c.execute(
        "UPDATE cairn_event_twin_check \
         SET twin_required_msg = 'tampered', \
             check_fn          = 'cairn_check_medication_dose' \
         WHERE event_type = 'clinical.medication.asserted'",
        &[],
    )
    .await
    .unwrap();
    // The fix in the migration text arrives as a schema change, so the reconnect replays
    // (ADR-0080: an unchanged schema is not replayed, and would leave a hand edit standing).
    db::force_schema_replay(&c).await.unwrap();
    drop(c);

    // A fresh connection replays every migration; the DO UPDATE arm must restore the row.
    let c2 = db::connect_and_load_schema(&base).await.unwrap();
    let row = c2
        .query_one(
            "SELECT twin_required_msg, check_fn FROM cairn_event_twin_check \
             WHERE event_type = 'clinical.medication.asserted'",
            &[],
        )
        .await
        .unwrap();
    let msg: String = row.get(0);
    let check_fn: String = row.get(1);
    assert_eq!(
        msg, "medication assertion requires a non-empty authored twin (§3.13/§3.3)",
        "replay did not heal the tampered registry row to the migration text"
    );
    assert_eq!(
        check_fn, "cairn_check_medication_assertion",
        "replay did not heal the tampered check_fn to the migration value"
    );
}

#[tokio::test]
async fn steady_state_replay_leaves_registry_rows_untouched() {
    // The DO UPDATE arm exists to CONVERGE a divergent row (test above) — but when
    // the row already matches the migration text, replay must not rewrite it: an
    // unconditional DO UPDATE writes a new row version (dead tuple + validate-trigger
    // fire) for all seven medication rows on EVERY replay (once every connect; since
    // ADR-0080, every schema change). The WHERE ... IS DISTINCT FROM guard makes the
    // steady-state replay write-free; pin that via xmin (the row version's inserting/
    // updating txid), which only changes if the row is actually rewritten.
    let Some(base) = cs() else { return };
    let _guard = db::test_serial_guard(&base).await.unwrap();

    // First connect converges the row (whatever state the shared DB was in).
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let xmin_before: String = c
        .query_one(
            "SELECT xmin::text FROM cairn_event_twin_check \
             WHERE event_type = 'clinical.medication.asserted'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    // FORCE the second replay: since ADR-0080 a connect with an unchanged schema skips the
    // replay entirely, so without this the xmin comparison below would pass vacuously. A
    // replay still runs on every real schema change, which is when this guard matters.
    db::force_schema_replay(&c).await.unwrap();
    drop(c);

    // Second connect replays over an already-converged row: no write may occur.
    let c2 = db::connect_and_load_schema(&base).await.unwrap();
    let xmin_after: String = c2
        .query_one(
            "SELECT xmin::text FROM cairn_event_twin_check \
             WHERE event_type = 'clinical.medication.asserted'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        xmin_before, xmin_after,
        "steady-state replay rewrote an already-converged registry row \
         (the ON CONFLICT DO UPDATE arm must be guarded by IS DISTINCT FROM)"
    );
}
