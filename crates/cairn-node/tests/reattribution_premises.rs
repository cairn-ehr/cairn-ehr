//! SPIKE. The premises of the reattribution design, RUN (#1219;
//! `docs/superpowers/specs/2026-11-29-reattribution-design.md`, "Premises to run first").
//!
//! # What this file is, and is not
//!
//! Reattribution (§5.5) is designed and not built. Its design rests on claims about how the
//! projections behave that were READ in the SQL. ADR-0114 was accepted on a claim that was read
//! and never run, and withdrawn the same day; so before an ADR is written for this one, each
//! claim is run here against real signed events.
//!
//! Nothing in this file is product code. It installs the PROPOSED mechanism into the test
//! database by hand ([`install_spike`]): a standing table of moved events, a dispatcher that
//! hands each projection function the event row with its chart substituted, and a "move" that
//! removes the moved events' rows and dispatches them again. Then it looks at what the real
//! projections and the real reads do. Every test states the premise it runs and reports what
//! it found; a premise that turns out FALSE is asserted as false, with the finding in its doc,
//! so that this file records what is true of the tree and the design is revised to match.
//!
//! # Cleaning up after itself
//!
//! The spike's own objects (the moves table and `spike_move`) are TEMPORARY: they live only as
//! long as the test's connection, so a test that panics leaks nothing into the shared database.
//! The dispatcher cannot be temporary, because the `event_log` trigger names it. It is put back
//! by a FORCED schema replay: [`remove_spike`] at the end of each test, and the next test's
//! `test_serial_guard` if a test panics first. A plain reconnect is not enough, since #726
//! skips the replay when the schema stamp matches. [`remove_spike`] asserts that the real body
//! is back.
//!
//! # When this file retires
//!
//! Every test here runs the SPIKE's dispatcher, never the product's. A correct mechanism landing
//! in slice 2 (the design's slice list) will therefore not turn the "FALSE" tests red: they will
//! keep describing the mechanism the design first proposed. Delete this file, or turn its
//! premises into tests of the real mechanism, when slice 2 lands. [`install_spike`] also refuses
//! to run if db/005's dispatcher has changed, so the spike cannot silently strip a new clause
//! from it.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

mod common;
#[path = "common/medication_kit.rs"]
mod medication_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;

use cairn_event::SigningKey;
use cairn_node::db;
use cairn_node::medication::read::list_patient_medications;
use cairn_node::patient::demographic::{
    assert_demographics, build_demographic_event, DemographicFact,
};
use common::{cs, db_msg, note_setup, submit_registration};
use tokio_postgres::Client;
use uuid::Uuid;

/// db/005's `cairn_projection_dispatch` body, as whitespace-separated words. The spike replaces
/// that function, so it must know exactly what it replaces: if db/005 changes, the spike stops.
const REAL_DISPATCHER: &str = "DECLARE r record; BEGIN FOR r IN SELECT apply_fn FROM \
    cairn_projection_apply WHERE event_type = NEW.event_type ORDER BY run_order, apply_fn LOOP \
    EXECUTE format('SELECT %I($1)', r.apply_fn) USING NEW; END LOOP; RETURN NULL; END;";

/// The live dispatcher's body, whitespace-normalised for comparison with [`REAL_DISPATCHER`].
async fn dispatcher_body(c: &Client) -> String {
    let src: String = c
        .query_one(
            "SELECT prosrc FROM pg_proc WHERE oid = 'cairn_projection_dispatch()'::regprocedure",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    src.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Install the proposed mechanism, by hand, in this test database.
///
/// - `spike_reattribution(event_id, to_patient)`: the standing table (temporary).
/// - `cairn_projection_dispatch`: the real dispatcher, with one change: the row handed to each
///   projection function carries the effective chart (a lookup in the moves table).
/// - `pg_temp.spike_move(ids, to)`: record the move; remove the moved events' rows from every
///   projection table of their types that carries a `content_address`; dispatch them again in
///   HLC order. Returns the projection tables it could NOT clean because they carry no
///   `content_address` (the finding of [`names_and_addresses_cannot_be_removed_by_content_address`]).
///   A registered projection table that does not exist is an error, not a finding.
async fn install_spike(c: &Client) {
    assert_eq!(
        dispatcher_body(c).await,
        REAL_DISPATCHER,
        "db/005's dispatcher has changed: update REAL_DISPATCHER and the spike's copy of it"
    );
    c.batch_execute(
        r#"
        CREATE TEMP TABLE spike_reattribution (
            event_id   uuid PRIMARY KEY,
            to_patient uuid NOT NULL
        );

        CREATE OR REPLACE FUNCTION cairn_projection_dispatch()
        RETURNS trigger LANGUAGE plpgsql SET search_path = public, pg_temp AS $$
        DECLARE r record; eff event_log;
        BEGIN
            eff := NEW;
            SELECT s.to_patient INTO eff.patient_id
              FROM spike_reattribution s WHERE s.event_id = NEW.event_id;
            IF NOT FOUND THEN eff.patient_id := NEW.patient_id; END IF;
            FOR r IN SELECT apply_fn FROM cairn_projection_apply
                      WHERE event_type = NEW.event_type ORDER BY run_order, apply_fn
            LOOP
                EXECUTE format('SELECT %I($1)', r.apply_fn) USING eff;
            END LOOP;
            RETURN NULL;
        END $$;

        CREATE FUNCTION pg_temp.spike_move(p_ids uuid[], p_to uuid)
        RETURNS text[] LANGUAGE plpgsql SET search_path = public, pg_temp AS $$
        DECLARE e event_log; eff event_log; t text; r record; uncleaned text[] := '{}';
        BEGIN
            INSERT INTO spike_reattribution
            SELECT unnest(p_ids), p_to
            ON CONFLICT (event_id) DO UPDATE SET to_patient = EXCLUDED.to_patient;

            FOR e IN SELECT * FROM event_log WHERE event_id = ANY(p_ids) LOOP
                FOR t IN SELECT DISTINCT unnest(projection_tables)
                           FROM cairn_projection_apply WHERE event_type = e.event_type LOOP
                    IF to_regclass(t) IS NULL THEN
                        RAISE EXCEPTION 'spike: registered projection table % does not exist', t;
                    END IF;
                    IF EXISTS (SELECT 1 FROM information_schema.columns
                                WHERE table_schema = 'public' AND table_name = t
                                  AND column_name = 'content_address') THEN
                        EXECUTE format('DELETE FROM %I WHERE content_address = $1', t)
                          USING e.content_address;
                    ELSIF NOT (t = ANY(uncleaned)) THEN
                        uncleaned := uncleaned || t;
                    END IF;
                END LOOP;
            END LOOP;

            FOR e IN SELECT * FROM event_log WHERE event_id = ANY(p_ids)
                      ORDER BY hlc_wall, hlc_counter, node_origin, event_id LOOP
                eff := e;
                eff.patient_id := p_to;
                FOR r IN SELECT apply_fn FROM cairn_projection_apply
                          WHERE event_type = e.event_type ORDER BY run_order, apply_fn LOOP
                    EXECUTE format('SELECT %I($1)', r.apply_fn) USING eff;
                END LOOP;
            END LOOP;
            RETURN uncleaned;
        END $$;
        "#,
    )
    .await
    .expect("the spike installs");
}

/// Put the real dispatcher back, and check that it is back. The replay must be FORCED: the
/// stamp still matches, so a plain reconnect would replay nothing. The spike's temporary
/// objects go with the test's connection.
async fn remove_spike(c: &Client, base: &str) {
    db::force_schema_replay(c).await.unwrap();
    let fresh = db::connect_and_load_schema(base).await.unwrap();
    assert_eq!(
        dispatcher_body(&fresh).await,
        REAL_DISPATCHER,
        "the real dispatcher was not restored"
    );
}

/// The node and two registered charts that are NOT linked.
struct Two {
    node_sk: SigningKey,
    node_kid: String,
    a: Uuid,
    b: Uuid,
}

async fn two_charts(c: &Client) -> Two {
    let (node_sk, node_kid, _human_sk, _human_kid, a) = note_setup(c).await;
    c.batch_execute(
        "TRUNCATE patient_demographic, patient_name, patient_address, patient_identifier, \
         name_repudiation, medication_patient_conflict_flag CASCADE",
    )
    .await
    .unwrap();
    let b = Uuid::now_v7();
    submit_registration(c, &node_sk, &node_kid, b, 0).await;
    Two {
        node_sk,
        node_kid,
        a,
        b,
    }
}

/// Every event id filed under `chart` of a type starting with `prefix`.
async fn events_of(c: &Client, chart: Uuid, prefix: &str) -> Vec<Uuid> {
    c.query(
        "SELECT event_id::text FROM event_log \
          WHERE patient_id = $1::text::uuid AND event_type LIKE $2 || '%' \
          ORDER BY hlc_wall, hlc_counter",
        &[&chart.to_string(), &prefix],
    )
    .await
    .unwrap()
    .iter()
    .map(|r| r.get::<_, String>(0).parse().unwrap())
    .collect()
}

async fn spike_move(c: &Client, ids: &[Uuid], to: Uuid) -> Result<Vec<String>, String> {
    let ids: Vec<String> = ids.iter().map(Uuid::to_string).collect();
    c.query_one(
        "SELECT pg_temp.spike_move($1::text[]::uuid[], $2::text::uuid)",
        &[&ids, &to.to_string()],
    )
    .await
    .map(|r| r.get(0))
    .map_err(|e| db_msg(&e))
}

/// Every projection table registered for the types of `ids` that files rows by chart.
async fn charted_tables(c: &Client, ids: &[Uuid]) -> Vec<String> {
    let ids: Vec<String> = ids.iter().map(Uuid::to_string).collect();
    c.query(
        "SELECT DISTINCT t FROM cairn_projection_apply a, unnest(a.projection_tables) t \
          WHERE a.event_type IN (SELECT event_type FROM event_log \
                                  WHERE event_id = ANY($1::text[]::uuid[])) \
            AND EXISTS (SELECT 1 FROM information_schema.columns \
                         WHERE table_schema = 'public' AND table_name = t \
                           AND column_name = 'patient_id') \
          ORDER BY t",
        &[&ids],
    )
    .await
    .unwrap()
    .iter()
    .map(|r| r.get(0))
    .collect()
}

/// How many rows of `table` are filed under `chart`.
async fn rows_on(c: &Client, table: &str, chart: Uuid) -> i64 {
    c.query_one(
        &format!("SELECT count(*) FROM {table} WHERE patient_id = $1::text::uuid"),
        &[&chart.to_string()],
    )
    .await
    .unwrap()
    .get(0)
}

// ---------------------------------------------------------------------------------------------
// P1, P2, P7 — a medication thread moved whole
// ---------------------------------------------------------------------------------------------

/// **P1 / P2 / P7.** A medication thread (its statement and a hold) moved whole from A to B:
/// every projection row follows, neither chart's list raises a wrong-chart signal, and A no
/// longer lists it.
///
/// The move runs in the ordinary (local) posture: the medication guard does not refuse it.
/// (In the remote-apply posture the guard flags instead of refusing; that posture is not used.)
#[tokio::test]
async fn a_medication_thread_moved_whole_reads_on_the_destination_only() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = two_charts(&c).await;
    let med = medication_kit::add_med(&mut c, &w.node_sk, &w.node_kid, w.a).await;
    medication_kit::withhold(&mut c, &w.node_sk, &w.node_kid, w.a, med, "held for review").await;
    install_spike(&c).await;

    let thread = events_of(&c, w.a, "clinical.medication").await;
    assert!(
        thread.len() >= 2,
        "a statement and a hold: {}",
        thread.len()
    );
    let before_a = list_patient_medications(&c, w.a).await.unwrap();
    assert_eq!(before_a.rows.len(), 1);

    // P1: the move runs in the LOCAL posture.
    let uncleaned = spike_move(&c, &thread, w.b)
        .await
        .expect("P1: the move runs in the local posture");
    assert!(
        uncleaned.is_empty(),
        "every medication projection table of these types carries a content address: {uncleaned:?}"
    );

    // P2: nothing of the thread is left under A in ANY projection of its types that has a chart.
    let tables = charted_tables(&c, &thread).await;
    assert!(
        tables.contains(&"medication_statement".to_string()),
        "{tables:?}"
    );
    for table in &tables {
        assert_eq!(
            rows_on(&c, table, w.a).await,
            0,
            "{table} still holds A's row"
        );
    }
    for table in ["medication_statement", "medication_withhold"] {
        assert_eq!(
            rows_on(&c, table, w.b).await,
            1,
            "{table} has no row under B"
        );
    }

    // P7: the reads. A lists nothing; B lists the line, withheld, with no wrong-chart signal.
    let a = list_patient_medications(&c, w.a).await.unwrap();
    let b = list_patient_medications(&c, w.b).await.unwrap();
    assert!(a.rows.is_empty(), "A still lists the moved line");
    assert_eq!(b.rows.len(), 1, "B lists the moved line");
    assert!(
        !b.rows[0].holds.is_empty(),
        "B lists the moved line as withheld"
    );
    assert!(
        !b.rows[0].wrong_chart.patient_conflict,
        "B raises a patient conflict"
    );
    assert!(!b.rows[0].wrong_chart.outside_set, "B raises outside-set");
    assert!(a.elsewhere.is_empty(), "A lists the line elsewhere");
    assert!(b.elsewhere.is_empty(), "B lists the line elsewhere");
    assert!(
        a.groups_missing_from_chart.is_empty(),
        "A has a group missing from its chart"
    );
    assert!(
        b.groups_missing_from_chart.is_empty(),
        "B has a group missing from its chart"
    );
    // two_charts truncated the flag table, so any row here is this move's.
    let flags: i64 = c
        .query_one("SELECT count(*) FROM medication_patient_conflict_flag", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(flags, 0, "the move raised a patient-conflict flag");
    // The stray-chart view is not truncatable; count only rows that name A or B.
    let stray: i64 = c
        .query_one(
            "SELECT count(*) FROM medication_thread_stray_chart \
              WHERE standing_patient IN ($1::text::uuid, $2::text::uuid) \
                 OR asserted_patient IN ($1::text::uuid, $2::text::uuid)",
            &[&w.a.to_string(), &w.b.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(stray, 0, "the move left a stray-chart row");
    remove_spike(&c, &base).await;
}

// ---------------------------------------------------------------------------------------------
// P3 — order of arrival, and reprojection
// ---------------------------------------------------------------------------------------------

/// **P3, overlay first, through the door.** The move is on record before the event it names
/// arrives. The event, signed under A, projects straight onto B and never touches A.
#[tokio::test]
async fn an_event_that_arrives_after_its_move_projects_on_the_destination() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let w = two_charts(&c).await;
    install_spike(&c).await;

    // The event's id is chosen here, so its move can be recorded BEFORE it is submitted.
    let id = Uuid::now_v7();
    c.execute(
        "INSERT INTO spike_reattribution VALUES ($1::text::uuid, $2::text::uuid)",
        &[&id.to_string(), &w.b.to_string()],
    )
    .await
    .unwrap();
    let hlc = db::next_hlc(&c, "test-node").await.unwrap();
    let body = build_demographic_event(
        id,
        w.a,
        &DemographicFact::AdministrativeSex {
            value: "female".into(),
        },
        "patient-stated",
        &w.node_kid,
        hlc,
    );
    let signed = cairn_event::sign(&body, &w.node_sk).unwrap().signed_bytes;
    c.execute("SELECT submit_event($1)", &[&signed])
        .await
        .expect("the strict door admits it under A, its signed chart");

    assert_eq!(rows_on(&c, "patient_demographic", w.a).await, 0);
    assert_eq!(rows_on(&c, "patient_demographic", w.b).await, 1);
    // The log still says A: the signed chart never changes.
    let filed: String = c
        .query_one(
            "SELECT patient_id::text FROM event_log WHERE event_id = $1::text::uuid",
            &[&id.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(filed, w.a.to_string());
    remove_spike(&c, &base).await;
}

/// **P3, reprojection: the premise is FALSE as the design stated it.** The design said
/// reprojection "goes through the same dispatcher". It does not. `cairn_reproject` (db/039)
/// calls the projection functions in a loop of its own, and so does the per-event heal runner
/// (db/005, used by re-adjudication, by a key that arrives late, and by the shred re-fold in
/// db/037). A substitution made only in the dispatcher is therefore UNDONE by the next
/// reprojection. Heal mode re-applies the row on A and leaves B's copy (a duplicate); rebuild
/// truncates first and puts it back on A alone. Only the first loop is run here.
#[tokio::test]
async fn reprojection_bypasses_the_dispatcher_and_puts_a_moved_row_back() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = two_charts(&c).await;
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
    install_spike(&c).await;
    spike_move(&c, &ids, w.b).await.unwrap();
    assert_eq!(rows_on(&c, "patient_demographic", w.a).await, 0);
    assert_eq!(rows_on(&c, "patient_demographic", w.b).await, 1);

    for (rebuild, mode) in [(false, "heal"), (true, "rebuild")] {
        c.execute(
            "SELECT cairn_reproject('demographic.field', $1, 'reattribution spike')",
            &[&rebuild],
        )
        .await
        .expect("reprojection runs");
        let (on_a, on_b) = (
            rows_on(&c, "patient_demographic", w.a).await,
            rows_on(&c, "patient_demographic", w.b).await,
        );
        assert_eq!(
            on_a, 1,
            "FINDING ({mode}): reprojection re-applies the event under its SIGNED chart"
        );
        assert_eq!(
            on_b,
            if rebuild { 0 } else { 1 },
            "FINDING ({mode}): heal leaves B's copy, rebuild clears it"
        );
    }
    remove_spike(&c, &base).await;
}

// ---------------------------------------------------------------------------------------------
// P6 — a note and its sign-off
// ---------------------------------------------------------------------------------------------

/// **P6.** A note part the timer committed unsigned, later signed off by a clinician (a vouch
/// event of its own). Moved together, the part reads on B and its sign-off still counts there.
/// Moved ALONE, the part reads on B with no sign-off: the vouch is still filed under A, and
/// the read counts a vouch only on the part's own chart. That is why the unit is the compound.
#[tokio::test]
async fn a_note_keeps_its_sign_off_only_when_its_vouch_moves_with_it() {
    use cairn_event::note_attestation::{VouchAct, VouchRole};
    use cairn_node::note::read::list_patient_notes;
    use note_vouch_kit::{address_hex, member, submit_vouch, timer_part, Vouch};
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = two_charts(&c).await;
    let zed = member(&c, "zed", "Dr Zed", "registrar").await;

    // Two unsigned parts on A, each signed off by Dr Zed.
    let mut parts = Vec::new();
    for _ in 0..2 {
        let part = timer_part(&mut c, &w.node_sk, w.a).await;
        let vouch = submit_vouch(
            &c,
            &Vouch {
                patient: w.a,
                target: part,
                address: address_hex(&c, part).await,
                act: VouchAct::SignOff,
                role: VouchRole::Attested,
                sk: &zed.sk,
                kid: &zed.kid,
            },
        )
        .await
        .expect("the sign-off is admitted");
        parts.push((part, vouch));
    }
    install_spike(&c).await;
    let vouches_on = |notes: &cairn_node::note::read::PatientNoteList, part: Uuid| {
        notes
            .notes
            .iter()
            .find(|n| n.event_id == part)
            .map(|n| n.vouches.len())
    };
    let before = list_patient_notes(&c, w.a).await.unwrap();
    assert_eq!(vouches_on(&before, parts[0].0), Some(1));

    // The first part WITH its vouch; the second part ALONE.
    for ids in [&[parts[0].0, parts[0].1][..], &[parts[1].0][..]] {
        let uncleaned = spike_move(&c, ids, w.b).await.expect("the move runs");
        assert!(
            uncleaned.is_empty(),
            "note tables left uncleaned: {uncleaned:?}"
        );
    }

    let a = list_patient_notes(&c, w.a).await.unwrap();
    let b = list_patient_notes(&c, w.b).await.unwrap();
    assert!(a.notes.is_empty(), "A still lists a moved part");
    assert_eq!(b.notes.len(), 2);
    assert_eq!(
        vouches_on(&b, parts[0].0),
        Some(1),
        "moved with its vouch, the part is still signed off on B"
    );
    assert_eq!(
        vouches_on(&b, parts[1].0),
        Some(0),
        "FINDING: moved alone, the part has lost its sign-off on B"
    );
    remove_spike(&c, &base).await;
}

// ---------------------------------------------------------------------------------------------
// P8 — demographics
// ---------------------------------------------------------------------------------------------

/// **P8, and a finding against "no special case".** `patient_name` and `patient_address`
/// carry no `content_address`, so one event's rows in them cannot be found, and "remove by
/// content address" leaves a moved NAME standing on the chart it left.
#[tokio::test]
async fn names_and_addresses_cannot_be_removed_by_content_address() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = two_charts(&c).await;
    let ids = assert_demographics(
        &mut c,
        &w.node_sk,
        &w.node_kid,
        "test-node",
        w.a,
        &[DemographicFact::Name {
            value: "Tess Training".into(),
            use_: Some("legal".into()),
        }],
        "patient-stated",
    )
    .await
    .unwrap();
    install_spike(&c).await;
    assert_eq!(rows_on(&c, "patient_name", w.a).await, 1);

    let uncleaned = spike_move(&c, &ids, w.b).await.unwrap();
    assert!(
        uncleaned.contains(&"patient_name".to_string()),
        "the spike reports the table it could not clean: {uncleaned:?}"
    );
    // The name arrives on B...
    assert_eq!(rows_on(&c, "patient_name", w.b).await, 1);
    // ...and is STILL on A. This is the premise failing: the design must remove a moved name
    // some other way (a content address on these two tables, or a re-fold of the source chart).
    assert_eq!(
        rows_on(&c, "patient_name", w.a).await,
        1,
        "FINDING: a moved name stays on the source chart under remove-by-content-address"
    );
    remove_spike(&c, &base).await;
}

/// **A second finding the design did not have.** Where a projection keeps only the WINNING
/// assertion per field, moving the winner away must bring the next one back. Remove-and-
/// redispatch of the moved event alone does not: the loser's row was overwritten when the
/// winner landed, and nothing re-applies it.
#[tokio::test]
async fn moving_the_winning_assertion_does_not_restore_the_one_it_displaced() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = two_charts(&c).await;
    let first = assert_demographics(
        &mut c,
        &w.node_sk,
        &w.node_kid,
        "test-node",
        w.a,
        &[DemographicFact::AdministrativeSex {
            value: "male".into(),
        }],
        "patient-stated",
    )
    .await
    .unwrap();
    // A later assertion of the same field, same provenance: it wins on recency.
    let second = assert_demographics(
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
    assert_eq!(first.len(), 1);
    install_spike(&c).await;
    assert_eq!(standing(&c, w.a).await.as_deref(), Some("female"));

    spike_move(&c, &second, w.b).await.unwrap();
    assert_eq!(standing(&c, w.b).await.as_deref(), Some("female"));
    // What a clinician needs: A reads "male" again (the assertion that is still A's).
    // What the naive mechanism leaves: nothing at all.
    assert_eq!(
        standing(&c, w.a).await,
        None,
        "FINDING: the displaced assertion is not restored; the source chart must be re-folded"
    );

    // The repair the design needs: re-dispatch what is STILL A's. NARROWER than the revision:
    // the ids are picked by hand here. The real re-fold must select A's events and EXCLUDE the
    // moved ones, because event_log still files `second` under A (its signed chart); a naive
    // "every event of A" would put "female" back.
    let still_a: Vec<String> = first.iter().map(Uuid::to_string).collect();
    c.batch_execute(&format!(
        "SET spike.ids = '{}'; \
         DO $$ DECLARE e event_log; r record; BEGIN \
           FOR e IN SELECT * FROM event_log WHERE event_id = ANY(string_to_array(current_setting('spike.ids'), ',')::uuid[]) LOOP \
             FOR r IN SELECT apply_fn FROM cairn_projection_apply WHERE event_type = e.event_type ORDER BY run_order, apply_fn LOOP \
               EXECUTE format('SELECT %I($1)', r.apply_fn) USING e; \
             END LOOP; \
           END LOOP; END $$;",
        still_a.join(",")
    ))
    .await
    .expect("re-folding the source chart's remaining assertions runs");
    assert_eq!(
        standing(&c, w.a).await.as_deref(),
        Some("male"),
        "re-folding what is still A's restores A's own standing value"
    );
    remove_spike(&c, &base).await;
}

/// The standing administrative sex on `chart`, or `None` when the projection holds none.
async fn standing(c: &Client, chart: Uuid) -> Option<String> {
    c.query_opt(
        "SELECT value FROM patient_demographic \
          WHERE patient_id = $1::text::uuid AND field = 'administrative-sex'",
        &[&chart.to_string()],
    )
    .await
    .unwrap()
    .map(|r| r.get(0))
}
