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

/// One registry row: `(event_type, check_fn, twin_required_msg)`.
type RegistryRow = (String, Option<String>, Option<String>);

/// Every registry row, ordered by event type, so a before/after pair compares with one
/// `assert_eq!`.
async fn registry_snapshot(c: &tokio_postgres::Client) -> Vec<RegistryRow> {
    c.query(
        "SELECT event_type, check_fn, twin_required_msg FROM cairn_event_twin_check \
         ORDER BY event_type COLLATE \"C\"",
        &[],
    )
    .await
    .unwrap()
    .iter()
    .map(|r| (r.get(0), r.get(1), r.get(2)))
    .collect()
}

#[tokio::test]
async fn every_registry_row_heals_to_migration_text_on_replay() {
    // #214 / #254. Every loader replays db/*.sql on connect, so fixing a registry string
    // in a migration only counts if the replay CONVERGES an existing row to the
    // migration text. Under ON CONFLICT DO NOTHING a fixed string reaches fresh CI
    // databases and never reaches a standing rig: the split-brain #214 hit for the
    // medication rows. Every registration now uses the guarded DO UPDATE arm. This test
    // pins that for EVERY row, so a future registration that brings back DO NOTHING
    // fails here: tamper all rows, force a replay, and require the table to be back.
    let Some(base) = cs() else { return };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    // A killed earlier run of the sibling tests can leave a `test.%` row. No migration
    // owns it, so replay would never heal it; clear it first, as those siblings do.
    c.execute(
        "DELETE FROM cairn_event_twin_check WHERE event_type LIKE 'test.%'",
        &[],
    )
    .await
    .unwrap();
    let converged = registry_snapshot(&c).await;
    assert!(
        converged.len() > 1,
        "registry unexpectedly empty, so the heal check below would be vacuous"
    );

    // Tamper BOTH converged columns on every row. check_fn must be tampered to an
    // EXISTING (text, jsonb) function, because the db/005 validate trigger fails closed
    // on a nonexistent one. That is also the realistic drift shape: a wrong-but-real
    // check wired to the wrong type. db/005's NULL twin_required_msg rows become
    // non-NULL, which checks that IS DISTINCT FROM heals a value back to NULL.
    c.execute(
        "UPDATE cairn_event_twin_check \
         SET twin_required_msg = 'tampered', \
             check_fn          = 'cairn_check_medication_dose'",
        &[],
    )
    .await
    .unwrap();
    // The fix in the migration text arrives as a schema change, so the reconnect replays
    // (ADR-0080: an unchanged schema is not replayed, and would leave a hand edit standing).
    db::force_schema_replay(&c).await.unwrap();
    drop(c);

    // A fresh connection replays every migration; the DO UPDATE arms must restore every row.
    let c2 = db::connect_and_load_schema(&base).await.unwrap();
    assert_eq!(
        registry_snapshot(&c2).await,
        converged,
        "replay did not heal every tampered registry row to its migration text \
         (a registration still on ON CONFLICT DO NOTHING?)"
    );
}

#[tokio::test]
async fn steady_state_replay_leaves_registry_rows_untouched() {
    // The DO UPDATE arm exists to CONVERGE a divergent row (test above). When a row
    // already matches the migration text, replay must not rewrite it: an unconditional
    // DO UPDATE writes a new row version (dead tuple + validate-trigger fire) for every
    // registry row on EVERY replay (since ADR-0080, every schema change). The
    // WHERE ... IS DISTINCT FROM guard keeps the steady-state replay write-free. Pin that
    // via xmin (the row version's inserting/updating txid), which only changes if the
    // row is actually rewritten, for EVERY row.
    let Some(base) = cs() else { return };
    let _guard = db::test_serial_guard(&base).await.unwrap();

    // First connect converges every row (whatever state the shared DB was in).
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let xmin_before = registry_xmins(&c).await;
    // FORCE the second replay: since ADR-0080 a connect with an unchanged schema skips the
    // replay entirely, so without this the xmin comparison below would pass vacuously. A
    // replay still runs on every real schema change, which is when this guard matters.
    db::force_schema_replay(&c).await.unwrap();
    drop(c);

    // Second connect replays over already-converged rows: no write may occur.
    let c2 = db::connect_and_load_schema(&base).await.unwrap();
    assert_eq!(
        xmin_before,
        registry_xmins(&c2).await,
        "steady-state replay rewrote an already-converged registry row \
         (every ON CONFLICT DO UPDATE arm must be guarded by IS DISTINCT FROM)"
    );
}

/// Every registry row's `(event_type, xmin)`, ordered by event type. xmin changes only
/// when the row is actually rewritten.
async fn registry_xmins(c: &tokio_postgres::Client) -> Vec<(String, String)> {
    c.query(
        "SELECT event_type, xmin::text FROM cairn_event_twin_check \
         ORDER BY event_type COLLATE \"C\"",
        &[],
    )
    .await
    .unwrap()
    .iter()
    .map(|r| (r.get(0), r.get(1)))
    .collect()
}

/// Repo-root `db/` directory. `CARGO_MANIFEST_DIR` is `crates/cairn-node`; `db/` is two
/// levels up.
fn db_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../db")
        .canonicalize()
        .expect("db/ dir")
}

/// Each `INSERT INTO cairn_event_twin_check ... ;` statement in `sql`, from the INSERT
/// keyword to its terminating semicolon. `--` line comments are stripped first, because
/// several registrations carry a `;` inside the comment above their ON CONFLICT arm. No
/// registration holds `--` or `;` inside a string literal, so after stripping, the next
/// `;` ends the statement.
fn registry_inserts(sql: &str) -> Vec<String> {
    let code: String = sql
        .lines()
        .map(|line| line.split("--").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    code.match_indices("INSERT INTO cairn_event_twin_check")
        .map(|(start, _)| {
            let len = code[start..]
                .find(';')
                .expect("unterminated registry INSERT");
            code[start..start + len].to_string()
        })
        .collect()
}

#[test]
fn every_registry_insert_uses_the_guarded_do_update_arm() {
    // DB-free twin of the two replay tests above (#254). Those need $CAIRN_TEST_PG; this
    // one fails on any machine. Every registration must CONVERGE on replay (DO UPDATE,
    // never DO NOTHING) and stay write-free once converged (IS DISTINCT FROM guard).
    let mut checked = 0;
    let mut offenders = Vec::new();
    for entry in std::fs::read_dir(db_dir()).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("sql") {
            continue;
        }
        let sql = std::fs::read_to_string(&path).unwrap();
        for stmt in registry_inserts(&sql) {
            checked += 1;
            if !(stmt.contains("ON CONFLICT (event_type) DO UPDATE SET")
                && stmt.contains("IS DISTINCT FROM"))
            {
                offenders.push(path.file_name().unwrap().to_string_lossy().into_owned());
            }
        }
    }
    assert!(checked > 1, "found no registry INSERTs; the scan is broken");
    assert!(
        offenders.is_empty(),
        "registry INSERTs without the guarded ON CONFLICT DO UPDATE arm: {offenders:?}"
    );
}
