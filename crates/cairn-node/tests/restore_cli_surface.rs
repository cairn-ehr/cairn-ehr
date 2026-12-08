//! #572 and #570 — the restore **command**, driven as a real process with **no pseudo-terminal**.
//!
//! # Why this file exists
//!
//! `restore`'s logic is well covered at the library level. Its COMMAND was not covered at all,
//! and the two facts have the same cause: until #572 the recovery-code prompt was read through
//! `rpassword`, which opens `/dev/tty` and fails on any non-tty. A CLI test could not drive it
//! without allocating a pseudo-terminal, so nobody did — `restore_torn_medium_cli.rs`, the only
//! CLI-level restore test that existed, drives a federation-only medium and therefore never
//! enters the clinical block at all. (It asserted `status.success()` when this was written; since
//! #594/ADR-0071 a torn medium exits 3, and that file asserts the 3. The point stands either way:
//! it is the clinical block it never reaches.)
//!
//! Every test here runs with a piped stdout and stderr. That is not incidental: **a piped run
//! is the thing under test.** If any of these ever needs a pty again, #572 has regressed.
//!
//! # Why the headline test reads a body in CLEAR
//!
//! Because it is the only assertion that can distinguish a correct restore from the double-wrap
//! `restore_reads_the_clinical_plane.rs`'s header describes: `apply_remote_event`'s `p_dek` is
//! fed straight into `cairn_wrap_dek(p_dek, v_pub)` — the door wraps what it is handed — so
//! piping an already-wrapped key through leaves every `event_dek` row present, well-formed,
//! exactly the right length, and unwrapping to noise. Counts agree. `verify-backup` is green.
//! The defect surfaces months later when a clinician opens a chart. **A test that counted rows
//! would have shipped it.**
//!
//! # Why the export is assembled through the LIBRARY
//!
//! The fixtures (`tests/common/restore_kit.rs` since #593, which needed the same dead clinic in
//! four more suites) build the source node's medium and its `CAIRNL1` export sibling by calling
//! the same functions the `backup` command calls (`backup::backup_to`, `read_local_state`,
//! `build_export_container`), rather than by spawning `backup` itself. Two reasons: `backup`'s
//! own CLI arm is already covered by `cli_localstate.rs`, and assembling the export directly is
//! what lets the recovery code be **derived at runtime** (house rule 6a) instead of parsed back
//! out of a `init`/`seal-key` banner. The subject of this file is `restore`, and that is the
//! only command spawned.

use cairn_node::restore::recovery_code::a_terminal_can_answer;
use cairn_node::{db, localstate};

mod common;

#[path = "common/restore_kit.rs"]
mod restore_kit;
use restore_kit::{
    a_recovery_code, an_op_passphrase, author_sealed_clinical_event, capture, cs,
    fixture_unwrap_secret, medication_rows, medium_with_export, old_recovery_code_file,
    provisioned_clinic, restore_cli, twin_of, wipe_to_a_fresh_dr_machine, Authored, ExportCustody,
};

// ---------------------------------------------------------------------------

/// **THE PROOF THAT #572 IS CLOSED.** A restore driven with no terminal at all brings the
/// clinical record back, and a sealed body OPENS.
///
/// Before this, piping a recovery code did not merely fail to be read: the read ERRORED, the
/// export never opened, and the restore finished having recovered ZERO PATIENTS while exiting
/// non-zero — #500's own signature, arriving inside the mechanism built to prevent it.
///
/// The final assertion is the point. Not "a row exists" — the body opens, to the exact twin
/// text the dead node held.
#[tokio::test]
async fn a_scripted_restore_brings_the_clinical_record_back() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();

    let op = an_op_passphrase(1);
    let code = a_recovery_code(1);
    let dir = tempfile::tempdir().unwrap();

    let (sk, kid) = provisioned_clinic(&c).await;
    let Authored {
        event_id,
        twin,
        patient,
        ..
    } = author_sealed_clinical_event(&c, &sk, &kid).await;
    let medium = medium_with_export(
        &c,
        &sk,
        &kid,
        dir.path(),
        &op,
        &code,
        ExportCustody::Carried,
    )
    .await;

    wipe_to_a_fresh_dr_machine(&c).await;

    let code_file = old_recovery_code_file(dir.path(), &code);
    let new_key = dir.path().join("restored.key");

    // NO PSEUDO-TERMINAL. stdout and stderr are pipes, which is exactly the shape that used to
    // recover zero patients.
    let out = restore_cli(&base, &new_key, &medium, Some(&code_file));

    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    // The exit status is checked FIRST and is strictly broader than any summary line: `restore`
    // deliberately prints its whole report and only THEN fails, so a refused local-state bundle
    // — meaning the dead node's custody was NOT installed — arrives as a clean-looking clinical
    // line followed by a non-zero exit.
    assert!(
        out.status.success(),
        "a scripted restore must succeed; stdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        stdout.contains("local-state restored"),
        "the export must have been unsealed with the supplied code; stdout:\n{stdout}\n\
         stderr:\n{stderr}"
    );

    // THE ASSERTION THAT MATTERS. Not "a row exists" — the body OPENS.
    assert_eq!(
        twin_of(&c, &event_id).await.as_deref(),
        Some(twin.as_str()),
        "a restored node must be able to READ the chart, not merely hold ciphertext — a \
         double-wrapped DEK row is present, well-formed and exactly the right length — and the \
         restored body must decrypt to what the dead node held"
    );

    // AND THE CLINICIAN CAN FIND IT. `event_clear` holding a readable body is not yet a chart:
    // a projection that silently no-opped under the remote-apply marker would leave every
    // assertion above green with the chart list EMPTY — the zero-patients outcome in its third
    // costume.
    let charted: i64 = c
        .query_one("SELECT count(*) FROM patient_chart", &[])
        .await
        .unwrap()
        .get(0);
    assert!(
        charted > 0,
        "a restored node must have PATIENTS, not merely rows; stdout:\n{stdout}"
    );
    // …and the patient's MEDICATION LIST shows the restored event. `patient_chart` alone is
    // filled by the registration, so it would stay green over a medication projection that
    // no-opped — the class #584 closed at the door (ADR-0070), where the body opened and the
    // list stayed empty.
    assert_eq!(
        medication_rows(&c, patient).await,
        1,
        "the restored medication must be on the chart, not merely decryptable; stdout:\n{stdout}"
    );
}

/// A wrong code in a file degrades exactly as a wrong TYPED code does, and says so honestly.
///
/// Two things are pinned here. First, the degradation: local-state is OPTIONAL and the events
/// are the load-bearing copy, so a bad code must not kill an otherwise complete restore — it
/// warns, skips, and the process exits 3 (INCOMPLETE, since #594/ADR-0071 — NOT 1: a wrong code
/// is an honest degradation, not a blocked ceremony) AFTER the summary has printed.
///
/// Second, and this is the one a refactor would break: the message must say **one** attempt,
/// not three. `unsealing_failed_cause` takes the RESOLVED count, because re-reading a file
/// cannot change the answer — a line claiming three attempts were spent on a single file read
/// is a message that lies to an operator mid-disaster.
#[tokio::test]
async fn a_wrong_code_in_a_file_degrades_honestly_and_counts_one_attempt() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();

    let op = an_op_passphrase(2);
    let code = a_recovery_code(2);
    let dir = tempfile::tempdir().unwrap();

    let (sk, kid) = provisioned_clinic(&c).await;
    author_sealed_clinical_event(&c, &sk, &kid).await;
    let medium = medium_with_export(
        &c,
        &sk,
        &kid,
        dir.path(),
        &op,
        &code,
        ExportCustody::Carried,
    )
    .await;

    wipe_to_a_fresh_dr_machine(&c).await;

    // A DIFFERENT lineage, so the code is well-formed but wrong — the operator-error case,
    // not a malformed-input case.
    let code_file = old_recovery_code_file(dir.path(), &a_recovery_code(9));
    let new_key = dir.path().join("restored.key");

    let out = restore_cli(&base, &new_key, &medium, Some(&code_file));

    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    // #594/ADR-0071: **3 (INCOMPLETE)**, and a wrong code is NOT the FAILED path — which is
    // worth stating, because it looks like one. `apply_local_state_export` returns `Ok(None)`
    // for a code that does not open the bundle: "an honest degradation the helper already
    // reported". FAILED (1) is reserved for the export that OPENED and then could not be
    // installed. The end state here is the same one the no-registry test below pins: the node
    // IS restored as a federation peer, the charts are still on the medium, and the remedy is a
    // second restore into a fresh database — with the right code this time. Reporting the same
    // state with two different codes because the cause differed is the incoherence #594's
    // widening removed.
    assert_eq!(
        out.status.code(),
        Some(3),
        "a restore that inherited no custody must exit 3 (INCOMPLETE): the charts are still on \
         the medium and a second restore recovers them; stdout:\n{stdout}\nstderr:\n{stderr}"
    );
    // The summary still printed. Losing it would cost the operator their next step at the one
    // moment they need it.
    assert!(
        stdout.contains("restored") || stdout.contains("clinical records"),
        "the summary must print BEFORE the failure; stdout:\n{stdout}\nstderr:\n{stderr}"
    );
    // Principle 4: this node cannot tell a wrong code from a damaged export, and must not
    // pretend otherwise.
    assert!(
        stderr.contains("after 1 attempt.") && !stderr.contains("1 attempts"),
        "the spent-attempts line must report the RESOLVED count, correctly pluralized — a \
         file is read once, so claiming three lies to an operator mid-disaster and \
         \"1 attempts\" is the sentence they read at the worst moment of their year; \
         stderr:\n{stderr}"
    );
}

/// A supplied code with no export beside the medium is INERT, and the operator is told.
///
/// Nothing is wrong with such a restore, so it must not fail — a federation-only medium is a
/// legitimate thing to restore. But a drill script pointed at the wrong medium would otherwise
/// go green while exercising none of the custody path it exists to exercise, and a green run
/// that proves nothing is worse than a red one.
#[tokio::test]
async fn a_supplied_code_with_no_export_warns_that_it_is_inert() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();

    let dir = tempfile::tempdir().unwrap();
    let (sk, kid) = provisioned_clinic(&c).await;

    // A medium with NO export sibling: a capture alone, and nothing beside it.
    let medium = capture(&c, &sk, &kid, dir.path()).await;
    assert!(
        !localstate::localstate_path_for(&medium).exists(),
        "this fixture needs a medium with NO export sibling"
    );

    wipe_to_a_fresh_dr_machine(&c).await;

    let code_file = old_recovery_code_file(dir.path(), &a_recovery_code(3));
    let new_key = dir.path().join("restored.key");

    let out = restore_cli(&base, &new_key, &medium, Some(&code_file));

    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "an inert code must not fail an otherwise fine restore; stdout:\n{stdout}\n\
         stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("no local-state export sits beside"),
        "the operator must be told the code was inert, or a mis-pointed drill goes green \
         while exercising nothing; stderr:\n{stderr}"
    );
}

/// **WITHOUT the flag and with no terminal, a restore that would have to ASK for the old recovery
/// code is refused BEFORE IT SPENDS ANYTHING** (#611) — and says why, in words.
///
/// This is what #572 was filed about, and it is still the anti-vacuity proof for every test
/// above: same medium, same export, same pipes, one flag apart. If this run ever restores the way
/// the headline test does, `--old-recovery-code-file` is not what made the difference.
///
/// What #611 changed is WHERE and HOW it stops. It used to mint the new key and apply the
/// federation plane, fail at the prompt, and then carry on to `finalize_identity` — exiting with
/// `Device not configured (os error 6)`, a raw errno naming neither the cause nor the remedy, and
/// leaving a database that would refuse a second restore. Now the missing answer is noticed in
/// the pre-flight, beside ADR-0069's own code-file read, where stopping still costs nothing. The
/// last assertion is the point: the SAME database takes the corrected re-run.
///
/// Exit stays **1**: the export is present and was not applied, which ADR-0071 already reads as
/// FAILED for this exact path.
#[tokio::test]
async fn without_the_flag_and_no_terminal_a_restore_is_refused_before_it_spends_anything() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    // `restore_cli` does not detach a controlling terminal, so from an interactive shell the
    // binary CAN ask — and would sit waiting for a code nobody types. CI has no terminal.
    if a_terminal_can_answer() {
        eprintln!("skipped: this process has a controlling terminal; the no-tty case needs none");
        return;
    }
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();

    let op = an_op_passphrase(4);
    let code = a_recovery_code(4);
    let dir = tempfile::tempdir().unwrap();

    let (sk, kid) = provisioned_clinic(&c).await;
    let Authored { event_id, twin, .. } = author_sealed_clinical_event(&c, &sk, &kid).await;
    let medium = medium_with_export(
        &c,
        &sk,
        &kid,
        dir.path(),
        &op,
        &code,
        ExportCustody::Carried,
    )
    .await;

    wipe_to_a_fresh_dr_machine(&c).await;
    let new_key = dir.path().join("restored.key");

    let out = restore_cli(&base, &new_key, &medium, None);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    assert_eq!(
        out.status.code(),
        Some(1),
        "an export that cannot be opened is a FAILED restore (ADR-0071); stdout:\n{stdout}\n\
         stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("--old-recovery-code-file"),
        "the refusal must name the flag that fixes it; stderr:\n{stderr}"
    );
    assert!(
        !stderr.contains("os error"),
        "a raw errno is what #611 replaced; stderr:\n{stderr}"
    );
    // NOTHING WAS SPENT. No identity minted, no key written — so the remedy is a plain re-run,
    // not "a DIFFERENT, freshly-created database".
    assert!(
        cairn_node::identity::load_local_opt(&c)
            .await
            .unwrap()
            .is_none(),
        "a pre-flight refusal must leave the database un-enrolled; stdout:\n{stdout}"
    );
    assert!(
        !new_key.exists(),
        "a pre-flight refusal must not mint the new key"
    );
    assert_eq!(
        twin_of(&c, &event_id).await,
        None,
        "nothing was restored, so no body can be read"
    );

    // …and the corrected re-run goes into the SAME database and brings the body back.
    let code_file = old_recovery_code_file(dir.path(), &code);
    let rerun = restore_cli(&base, &new_key, &medium, Some(&code_file));
    assert!(
        rerun.status.success(),
        "the re-run the refusal names must work in the same database; stderr:\n{}",
        String::from_utf8_lossy(&rerun.stderr)
    );
    assert_eq!(
        twin_of(&c, &event_id).await.as_deref(),
        Some(twin.as_str()),
        "the re-run must inherit custody and open the sealed body"
    );
}

/// The #611 pre-flight refuses only a run that would really have to ASK. An export that does not
/// even parse degrades before any prompt (`apply_local_state_export`'s first branch), so with no
/// terminal and no flag it must still be let through to that honest degradation — refusing it
/// would demand a code that could never have been used.
#[tokio::test]
async fn an_unparseable_export_with_no_terminal_is_not_refused_for_want_of_a_code() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    if a_terminal_can_answer() {
        eprintln!("skipped: this process has a controlling terminal; the no-tty case needs none");
        return;
    }
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let dir = tempfile::tempdir().unwrap();

    let (sk, kid) = provisioned_clinic(&c).await;
    author_sealed_clinical_event(&c, &sk, &kid).await;
    let medium = capture(&c, &sk, &kid, dir.path()).await;
    // Bit-rot all the way through: not even the CAIRNL1 frame survives.
    std::fs::write(localstate::localstate_path_for(&medium), b"not a container").unwrap();

    wipe_to_a_fresh_dr_machine(&c).await;
    let new_key = dir.path().join("restored.key");

    let out = restore_cli(&base, &new_key, &medium, None);
    let stderr = String::from_utf8_lossy(&out.stderr);

    assert!(
        !stderr.contains("no controlling terminal"),
        "an export that cannot be parsed needs no code, so its absence must not refuse the run; \
         stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("could not be parsed"),
        "the run must reach the corrupt-export degradation it was let through for; \
         stderr:\n{stderr}"
    );
}

/// **#594/ADR-0071 PRECEDENCE PIN: FAILED (1) outranks INCOMPLETE (3), end to end.**
///
/// Until #611 this pin rode the no-tty run above, whose prompt could not be read deep inside the
/// ceremony. That run now stops in the pre-flight and never reaches the verdict, so the pin needs
/// another route to the same `local_state_failure`: an export whose sealed bundle is from a
/// NEWER node. The correct code opens it, and `from_cbor` then refuses it — loudly, on purpose,
/// because silently dropping an unknown slot could drop key material. That is ADR-0071's
/// *"bundle could not be applied"* row, exit 1.
///
/// This run ALSO has INCOMPLETE causes — no registry was installed, so every clinical record is
/// left on the medium — which is what makes the ORDER of the two verdicts observable. Mutation M7
/// (the verdict block moved above the `local_state_failure` check) turns this into a 3.
#[tokio::test]
async fn an_export_from_a_newer_node_fails_and_failed_outranks_incomplete() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();

    let op = an_op_passphrase(7);
    let code = a_recovery_code(7);
    let dir = tempfile::tempdir().unwrap();

    let (sk, kid) = provisioned_clinic(&c).await;
    let Authored { event_id, .. } = author_sealed_clinical_event(&c, &sk, &kid).await;
    let medium = capture(&c, &sk, &kid, dir.path()).await;
    write_newer_format_export_beside(&c, &sk, &medium, &op, &code).await;

    wipe_to_a_fresh_dr_machine(&c).await;
    let new_key = dir.path().join("restored.key");
    let code_file = old_recovery_code_file(dir.path(), &code);

    let out = restore_cli(&base, &new_key, &medium, Some(&code_file));
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    assert_eq!(
        out.status.code(),
        Some(1),
        "a bundle that opened and could not be applied must exit 1 (FAILED), not 3: FAILED \
         outranks INCOMPLETE; stdout:\n{stdout}\nstderr:\n{stderr}"
    );
    // The route is the one claimed, not some other exit-1 `?`.
    assert!(
        stderr.contains("exceeds supported"),
        "the failure must be the newer-bundle refusal; stderr:\n{stderr}"
    );
    // ANTI-VACUITY (PR #612 review): the `Some(1)` above pins an ORDER only if this run really
    // has an INCOMPLETE cause for FAILED to outrank.
    assert!(
        stderr.contains("NO actor registry"),
        "anti-vacuity: this run must also leave every clinical record behind; stderr:\n{stderr}"
    );
    assert_eq!(
        twin_of(&c, &event_id).await,
        None,
        "the custody never arrived, so the body cannot open"
    );
}

/// Seal, beside `medium`, a local-state export that the correct `code` OPENS but whose bundle
/// claims a format version newer than this build supports.
///
/// Built from this node's real bundle with only `version` bumped, through the same
/// `establish_lsk` / `seal_local_state` / `serialize_container` the `backup` path uses — so the
/// ONLY thing wrong with it is the one thing under test.
async fn write_newer_format_export_beside(
    c: &tokio_postgres::Client,
    sk: &cairn_event::SigningKey,
    medium: &std::path::Path,
    op: &str,
    code: &str,
) {
    let secret = fixture_unwrap_secret(sk);
    let bundle = localstate::read_local_state(c, Some(&secret))
        .await
        .unwrap();
    let mut value: ciborium::Value =
        ciborium::from_reader(localstate::to_cbor(&bundle).as_slice()).unwrap();
    let fields = value
        .as_map_mut()
        .expect("a LocalState bundle is a CBOR map");
    let version = fields
        .iter_mut()
        .find(|(k, _)| k.as_text() == Some("version"))
        .map(|(_, v)| v)
        .expect("every bundle carries a version");
    *version = ciborium::Value::from(localstate::SUPPORTED_LOCAL_STATE_VERSION + 1);
    let mut newer = Vec::new();
    ciborium::into_writer(&value, &mut newer).unwrap();

    let wraps = localstate::establish_lsk(op, code).unwrap();
    let sealed = localstate::seal_local_state(&wraps, op, &newer).unwrap();
    std::fs::write(
        localstate::localstate_path_for(medium),
        localstate::serialize_container(&sealed),
    )
    .unwrap();
}

/// **#570 item 1, the loudest bail: a restore that could not offer ONE record must exit
/// 3 (INCOMPLETE).** Written as "non-zero" before #594/ADR-0071 gave the command a third
/// status; it is the 3 that is pinned now, and 1 would be wrong — the charts are still on the
/// medium and a second restore recovers them. And #570 item 2 for the "NO actor registry"
/// warning, whose reachability a source-text grep cannot establish.
///
/// A medium carrying charts, with no export beside it, is the most incomplete of the three
/// outcomes: without the registry every record would be refused as authored by an unenrolled
/// signer, so the door is never offered any of them. It pens nothing, which is exactly why it
/// is checked separately from the pen — a `penned() > 0` test alone hands a monitoring script
/// exit 0 for a restore that recovered no charts at all.
///
/// The remedy in the message is the load-bearing part. `cairn-sync requeue` will NOT fix this,
/// because `finalize_identity` runs at the end of this restore and permanently closes the
/// registry door — printing the custody remedy here would be a false promise to someone
/// mid-disaster.
#[tokio::test]
async fn a_restore_that_offered_no_record_exits_incomplete_and_names_the_real_remedy() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();

    let dir = tempfile::tempdir().unwrap();
    let (sk, kid) = provisioned_clinic(&c).await;
    let Authored { event_id, .. } = author_sealed_clinical_event(&c, &sk, &kid).await;

    // Charts on the medium, and NO export sibling — so no actor registry travels.
    let medium = capture(&c, &sk, &kid, dir.path()).await;

    wipe_to_a_fresh_dr_machine(&c).await;
    let new_key = dir.path().join("restored.key");

    let out = restore_cli(&base, &new_key, &medium, None);

    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    // #594/ADR-0071: **3 (INCOMPLETE)**, not 1. Until #594 this was 1, and its own message said
    // "this exit code says the restore is INCOMPLETE, not that it failed" — an apology for a
    // vocabulary the command did not have. Now it has one: the node IS restored as a federation
    // peer, and a second restore with the export recovers the charts. A script must be able to
    // tell that from the blocked ceremony two tests above, which is still 1.
    assert_eq!(
        out.status.code(),
        Some(3),
        "a restore that offered NOT ONE record to the door must exit 3 (INCOMPLETE) — a \
         monitoring script reading exit 0 files an incomplete restore as clean, and one reading \
         exit 1 files a recoverable one as a failure; stdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        stderr.contains("restore: INCOMPLETE"),
        "the verdict must be on stderr in words too, naming the cause — the exit status alone \
         serves the cron wrapper, not the human reading the log it wrote; stderr:\n{stderr}"
    );
    // Reachability, which the text-grepping guard cannot establish: gate this block behind
    // `if false` and that guard stays green while this test goes red.
    assert!(
        stderr.contains("NO actor registry"),
        "the operator must be warned that no registry travelled; stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("`cairn-sync requeue` will NOT fix this"),
        "the warning must say requeue cannot fix this — finalize_identity closes the registry \
         door permanently, so the custody remedy would be a false promise; stderr:\n{stderr}"
    );
    assert!(
        stdout.contains("NOT ONE record was offered"),
        "the summary must say the plane was never offered, not merely report zeroes — an \
         all-zero clinical line is indistinguishable from a medium that held nothing, and the \
         two have opposite remedies; stdout:\n{stdout}"
    );
    // The charts really are still unrecovered, so the non-zero exit is telling the truth.
    assert_eq!(
        twin_of(&c, &event_id).await,
        None,
        "no chart can have been recovered here"
    );
}

/// **#570 item 1, the pen bail — and the AEAD caveat's reachability (#570 item 2). This is DR
/// slice 2d's design test 23** ("the AEAD caveat is printed at restore time").
///
/// An export written by a node whose `.unwrap` keystore file could not be loaded carries the
/// actor registry and the custody ROWS, but no key to open them. That is not a contrived
/// fixture: `seal_and_write_local_state_export` warns and writes exactly that, because the
/// export is optional and the medium is the load-bearing copy.
///
/// So the registry lands, the door accepts the signers, and every record carrying custody is
/// PENNED **with its key beside it** — recoverable later by `cairn-sync requeue`, which is the
/// remedy the message must name here and must NOT have named in the test above.
#[tokio::test]
async fn a_penned_clinical_restore_exits_incomplete_and_prints_the_aead_caveat() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();

    let op = an_op_passphrase(5);
    let code = a_recovery_code(5);
    let dir = tempfile::tempdir().unwrap();

    let (sk, kid) = provisioned_clinic(&c).await;
    let Authored { event_id, .. } = author_sealed_clinical_event(&c, &sk, &kid).await;
    let medium = medium_with_export(
        &c,
        &sk,
        &kid,
        dir.path(),
        &op,
        &code,
        ExportCustody::Missing,
    )
    .await;

    wipe_to_a_fresh_dr_machine(&c).await;
    let code_file = old_recovery_code_file(dir.path(), &code);
    let new_key = dir.path().join("restored.key");

    let out = restore_cli(&base, &new_key, &medium, Some(&code_file));

    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    // #594/ADR-0071: **3 (INCOMPLETE)**, not 1. This is the MOST recoverable of the five causes
    // — `cairn-sync requeue` empties the pen without redoing the restore — so reporting it with
    // the same status as a database fault was the inversion #594's widening fixed.
    assert_eq!(
        out.status.code(),
        Some(3),
        "a restore holding records in the pen is INCOMPLETE (3), not FAILED (1), and a script \
         must see the difference: requeue finishes this one; stdout:\n{stdout}\n\
         stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("restore: INCOMPLETE") && stderr.contains("cairn-sync requeue"),
        "the verdict must name the pen's remedy on stderr — a cron log that kept stderr and \
         dropped stdout is otherwise told the run is incomplete and not what to run; \
         stderr:\n{stderr}"
    );
    // THE AEAD CAVEAT. Reachable only when a registry actually restores, which is why it is
    // asserted here rather than guessed at from the source.
    assert!(
        stdout.contains("NOT by a per-row signature"),
        "the one part of a restore that is not verify-on-apply must be said out loud — a \
         limitation living only in a design doc is one nobody finds; stdout:\n{stdout}"
    );
    // The pen's remedy IS true here, unlike the registry case above: the bytes and the key are
    // both held, so a requeue genuinely completes the restore.
    assert!(
        stdout.contains("quarantine pen with their custody"),
        "the operator must be told the records are held WITH their key; stdout:\n{stdout}"
    );
    // ...and must NOT be sent looking for a line that can no longer be printed. Since ADR-0070
    // (#584) the door projects a late key itself, so `requeue` never names a chart heal; this
    // summary used to promise one ("a chart heal it names is not repeated by a later run"),
    // which the #601 review found still standing after the sweep that retired `reproject_owed`.
    for gone in ["chart heal", "reproject"] {
        assert!(
            !stdout.contains(gone),
            "the pen summary promises {gone:?}, which requeue no longer reports (ADR-0070); \
             stdout:\n{stdout}"
        );
    }
    // The body is not readable yet, and that is correct — it is penned, not lost.
    assert_eq!(
        twin_of(&c, &event_id).await,
        None,
        "a penned record is held, not admitted — if this is readable the pen did not engage"
    );
}
