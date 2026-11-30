//! Reattribution of the OTHER streams, on the product mechanism (#1219; ADR-0118 decisions 7 and
//! 8). Spike 2 installed the mechanism by hand and ran these; slice 2 built it (db/005, db/039,
//! db/091), and these now run the real thing.
//!
//! # Why through a PEER's move
//!
//! Slice 2's local door moves only notes (medication, allergy and demographic statements are
//! slice 4's, and are refused by name). A peer's reattribution is admitted as stated (ADR-0118
//! decision 9), so the remote door is how these streams can be moved on this build, and how a
//! node running a later slice would move them. What is asserted is the re-fold and the routed
//! invocation sites, which do not look at the type.
//!
//! # What "correct" means here
//!
//! CONVERGENCE: after a move, a heal reprojection, a first projection through the per-event heal
//! runner, a rebuild of each prefix and a FULL rebuild leave the projection tables exactly as the
//! move did; and moving the same events back gives exactly the tables from before the first
//! move. A table is compared as a multiset of its rows, with the columns whose DEFAULT is
//! volatile (a sequence, a clock) and IDENTITY columns left out. Each test also reads the
//! clinical result a clinician would see. The note stream's own tests are
//! `reattribution_notes.rs`.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

mod common;
#[path = "common/medication_kit.rs"]
mod medication_kit;

use cairn_event::reattribution::Basis;
use cairn_event::SigningKey;
use cairn_node::db;
use cairn_node::patient::demographic::{assert_demographics, DemographicFact};
use cairn_node::reattribution::{reattribution_body, NoteMove};
use common::{cs, db_msg, note_setup, submit_registration};
use tokio_postgres::Client;
use uuid::Uuid;

/// A peer's move of exactly `ids` from `from` to `to`, signed and attested by the human, through
/// the remote door (the local rules are this node's own door's, so it is admitted as stated).
async fn peer_move(c: &Client, w: &Two, from: Uuid, ids: &[Uuid], to: Uuid) {
    let events: Vec<String> = ids.iter().map(Uuid::to_string).collect();
    let m = NoteMove {
        root: ids[0],
        to,
        reason: "moved on the peer",
        basis: Basis::Misfiled,
    };
    let hlc = db::next_hlc(c, "peer").await.unwrap();
    let body = reattribution_body(Uuid::now_v7(), from, &m, &events, 0, &w.human_kid, hlc).unwrap();
    let signed = cairn_event::sign(&body, &w.human_sk).unwrap().signed_bytes;
    let token = cairn_event::sign_attestation(
        &cairn_event::event_address(&signed),
        &w.human_kid,
        "attested",
        &w.human_sk,
    )
    .unwrap();
    let vk = w.human_sk.verifying_key().to_bytes().to_vec();
    c.execute(
        "SELECT apply_remote_event($1, $2, $3, NULL)",
        &[&signed, &token, &vk],
    )
    .await
    .unwrap_or_else(|e| panic!("the peer's move is admitted: {}", db_msg(&e)));
}

/// Every projection table fed by an event type starting with one of `prefixes`, each as a sorted
/// multiset of its rows, the volatile-default columns left out. Two snapshots are equal exactly
/// when the tables hold the same rows.
async fn snapshot(c: &Client, prefixes: &[&str]) -> Vec<(String, String)> {
    let prefixes: Vec<String> = prefixes.iter().map(|p| p.to_string()).collect();
    let tables: Vec<String> = c
        .query(
            "SELECT DISTINCT x FROM cairn_projection_apply a, unnest(a.projection_tables) x \
              WHERE a.event_type LIKE ANY (SELECT p || '%' FROM unnest($1::text[]) p) ORDER BY x",
            &[&prefixes],
        )
        .await
        .unwrap()
        .iter()
        .map(|r| r.get(0))
        .collect();
    // A renamed prefix would match nothing, and two empty snapshots would compare equal.
    assert!(
        !tables.is_empty(),
        "no projection table is fed by {prefixes:?}"
    );
    let mut out = Vec::new();
    for t in tables {
        let rows: String = c
            .query_one(
                &format!(
                    "SELECT coalesce(jsonb_agg(x ORDER BY x::text), '[]')::text FROM ( \
                       SELECT to_jsonb(t) - (SELECT coalesce(array_agg(column_name::text), '{{}}') \
                           FROM information_schema.columns \
                          WHERE table_schema = 'public' AND table_name = '{t}' \
                            AND (is_identity = 'YES' OR column_default ~* \
                                '(nextval|now\\(\\)|clock_timestamp|gen_random_uuid|current_timestamp)')) \
                         AS x FROM {t} t) s"
                ),
                &[],
            )
            .await
            .unwrap_or_else(|e| panic!("snapshot of {t}: {}", db_msg(&e)))
            .get(0);
        out.push((t, rows));
    }
    out
}

/// Assert two snapshots equal, naming the first table that differs (a whole-snapshot diff is
/// unreadable).
fn assert_same(got: &[(String, String)], want: &[(String, String)], what: &str) {
    assert_eq!(got.len(), want.len(), "{what}: a different set of tables");
    for ((t, g), (_, w)) in got.iter().zip(want) {
        assert_eq!(g, w, "{what}: {t} differs");
    }
}

/// Rebuild each prefix, then snapshot: the baseline. Fixtures truncate `event_log` but not every
/// projection table, so rows left by an earlier suite can outlive their events; a rebuild drops
/// them, and without this the first rebuild below would report that as a difference.
async fn settle(c: &Client, prefixes: &[&str]) -> Vec<(String, String)> {
    for p in prefixes {
        c.execute("SELECT cairn_reproject($1, true, 'test')", &[p])
            .await
            .unwrap_or_else(|e| panic!("baseline rebuild {p}: {}", db_msg(&e)));
    }
    snapshot(c, prefixes).await
}

/// The convergence requirement, run after a move: a heal reprojection, a per-event heal of each
/// moved event, and a full rebuild of each prefix all leave the tables exactly as the move did.
async fn assert_converged(c: &Client, prefixes: &[&str], moved: &[Uuid], what: &str) {
    let after = snapshot(c, prefixes).await;
    for p in prefixes {
        c.execute("SELECT cairn_reproject($1, false, 'test')", &[p])
            .await
            .unwrap_or_else(|e| panic!("heal {p}: {}", db_msg(&e)));
    }
    assert_same(
        &snapshot(c, prefixes).await,
        &after,
        &format!("{what}, heal"),
    );
    // The per-event heal runner as a LATE KEY uses it: the moved events' rows are deleted from
    // every table that has a content address, and the runner projects them for the first time.
    // Re-healing rows already there would prove nothing for an applier that ignores a row it holds
    // (the note appliers). Tables keyed by chart alone (`patient_name`, `patient_address`,
    // `patient_chart`) keep their rows here, so for a moved name or address this step re-applies
    // over a row that is still there; the move's own re-fold is what tests those from empty.
    let ids: Vec<String> = moved.iter().map(Uuid::to_string).collect();
    c.batch_execute(&format!(
        "DO $$ DECLARE t text; BEGIN \
           FOR t IN SELECT DISTINCT x FROM cairn_projection_apply a, unnest(a.projection_tables) x \
                     WHERE a.event_type IN (SELECT event_type FROM event_log \
                                             WHERE event_id = ANY('{{{ids}}}'::uuid[])) \
                       AND EXISTS (SELECT 1 FROM information_schema.columns \
                                    WHERE table_schema = 'public' AND table_name = x \
                                      AND column_name = 'content_address') LOOP \
             EXECUTE format('DELETE FROM %I WHERE content_address IN (SELECT content_address \
                               FROM event_log WHERE event_id = ANY(''{{{ids}}}''::uuid[]))', t); \
           END LOOP; END $$",
        ids = ids.join(",")
    ))
    .await
    .unwrap_or_else(|e| panic!("clearing the moved rows: {}", db_msg(&e)));
    c.execute(
        "SELECT cairn_projection_dispatch_heal_safe(el) FROM event_log el \
          WHERE el.event_id = ANY($1::text[]::uuid[])",
        &[&ids],
    )
    .await
    .unwrap_or_else(|e| panic!("per-event heal: {}", db_msg(&e)));
    assert_same(
        &snapshot(c, prefixes).await,
        &after,
        &format!("{what}, per-event heal"),
    );
    for p in prefixes {
        c.execute("SELECT cairn_reproject($1, true, 'test')", &[p])
            .await
            .unwrap_or_else(|e| panic!("rebuild {p}: {}", db_msg(&e)));
    }
    assert_same(
        &snapshot(c, prefixes).await,
        &after,
        &format!("{what}, rebuild"),
    );
    // Premise 5 for these streams: a full rebuild truncates the overlay too.
    c.execute("SELECT cairn_reproject('', true, 'test')", &[])
        .await
        .unwrap_or_else(|e| panic!("full rebuild: {}", db_msg(&e)));
    assert_same(
        &snapshot(c, prefixes).await,
        &after,
        &format!("{what}, full rebuild"),
    );
}

/// The node, a human author, and two registered charts that are NOT linked.
struct Two {
    node_sk: SigningKey,
    node_kid: String,
    human_sk: SigningKey,
    human_kid: String,
    a: Uuid,
    b: Uuid,
}

async fn two_charts(c: &Client) -> Two {
    let (node_sk, node_kid, human_sk, human_kid, a) = note_setup(c).await;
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
        human_sk,
        human_kid,
        a,
        b,
    }
}

// ---------------------------------------------------------------------------------------------
// Demographics: a winner, a name and an address moved (findings 2 and 3 as requirements)
// ---------------------------------------------------------------------------------------------

/// A's sex was asserted "male" then "female"; it also has a name and an address. B has a name and
/// a sex ("male", asserted before A's "female") of its own. The later sex, the name and the
/// address move to B: A reads "male" again and holds no moved name or address; B reads "female"
/// (the moved, newer winner displaces B's own) and both names. Then they move back, and B's own
/// displaced winner returns.
#[tokio::test]
async fn moved_demographics_converge_and_the_source_keeps_its_own() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = two_charts(&c).await;
    let sex = |v: &str| DemographicFact::AdministrativeSex { value: v.into() };
    let name = |v: &str| DemographicFact::Name {
        value: v.into(),
        use_: Some("legal".into()),
    };
    // One call per assertion, so each is its own event, in HLC order: "female" wins on recency.
    fact(&mut c, &w, w.a, sex("male")).await;
    fact(&mut c, &w, w.b, sex("male")).await;
    let female = fact(&mut c, &w, w.a, sex("female")).await;
    let tess = fact(&mut c, &w, w.a, name("Tess Training")).await;
    let address = fact(
        &mut c,
        &w,
        w.a,
        DemographicFact::Address {
            display: "1 Spike St".into(),
            use_: Some("residential".into()),
        },
    )
    .await;
    fact(&mut c, &w, w.b, name("Bea Bright")).await;
    let prefixes = ["demographic."];
    let before = settle(&c, &prefixes).await;
    // Without this, finding 2 could pass with no winner moved at all.
    assert_eq!(
        standing_sex(&c, w.a).await.as_deref(),
        Some("female"),
        "A's winner before the move"
    );
    assert_eq!(standing_sex(&c, w.b).await.as_deref(), Some("male"));
    let moved: Vec<Uuid> = [female, tess, address].concat();

    peer_move(&c, &w, w.a, &moved, w.b).await;
    assert_eq!(
        standing_sex(&c, w.a).await.as_deref(),
        Some("male"),
        "finding 2"
    );
    assert_eq!(standing_sex(&c, w.b).await.as_deref(), Some("female"));
    assert_eq!(
        count(&c, "patient_name", w.a).await,
        0,
        "finding 3: name left A"
    );
    assert_eq!(
        count(&c, "patient_name", w.b).await,
        2,
        "B holds both names"
    );
    assert_eq!(
        count(&c, "patient_address", w.a).await,
        0,
        "the address left A"
    );
    assert_eq!(count(&c, "patient_address", w.b).await, 1);
    assert_converged(&c, &prefixes, &moved, "demographics moved to B").await;

    peer_move(&c, &w, w.b, &moved, w.a).await;
    assert_same(
        &snapshot(&c, &prefixes).await,
        &before,
        "demographics moved back",
    );
    assert_eq!(
        standing_sex(&c, w.b).await.as_deref(),
        Some("male"),
        "B's own displaced winner returns"
    );
    assert_converged(&c, &prefixes, &moved, "demographics moved back").await;
}

/// Assert one demographic fact on `chart` as the node; returns the event ids.
async fn fact(c: &mut Client, w: &Two, chart: Uuid, fact: DemographicFact) -> Vec<Uuid> {
    assert_demographics(
        c,
        &w.node_sk,
        &w.node_kid,
        "test-node",
        chart,
        &[fact],
        "patient-stated",
    )
    .await
    .unwrap()
}

async fn standing_sex(c: &Client, chart: Uuid) -> Option<String> {
    c.query_opt(
        "SELECT value FROM patient_demographic \
          WHERE patient_id = $1::text::uuid AND field = 'administrative-sex'",
        &[&chart.to_string()],
    )
    .await
    .unwrap()
    .map(|r| r.get(0))
}

async fn count(c: &Client, table: &str, chart: Uuid) -> i64 {
    c.query_one(
        &format!("SELECT count(*) FROM {table} WHERE patient_id = $1::text::uuid"),
        &[&chart.to_string()],
    )
    .await
    .unwrap()
    .get(0)
}

// ---------------------------------------------------------------------------------------------
// A medication thread and an allergy line moved together
// ---------------------------------------------------------------------------------------------

/// A medication thread (statement + hold) and an allergy line on A move to B, then back.
#[tokio::test]
async fn a_moved_medication_thread_and_allergy_converge_and_move_back() {
    use cairn_event::allergy::{
        AllergenKind, AllergyEntry, EntryKind, Onset, ReactionCategory, Source,
    };
    use cairn_node::allergy::read::list_patient_allergies;
    use cairn_node::allergy::sign::sign_allergy;
    use cairn_node::medication::read::list_patient_medications;
    use cairn_node::medication::AuthorParams;
    use cairn_node::node_key::NodeKey;
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = two_charts(&c).await;
    let med = medication_kit::add_med(&mut c, &w.node_sk, &w.node_kid, w.a).await;
    medication_kit::withhold(&mut c, &w.node_sk, &w.node_kid, w.a, med, "held").await;
    let allergy = sign_allergy(
        &mut c,
        NodeKey::Full(&w.node_sk),
        &w.node_kid,
        "n",
        w.a,
        &AllergyEntry {
            allergen_kind: AllergenKind::Drug,
            term: "penicillin",
            kind: EntryKind::Allergy,
            category: ReactionCategory::Anaphylaxis,
            reaction_text: None,
            onset: Onset::Year("2019".into()),
            source: Source::PatientStated,
            corrects: None,
            coding: None,
        },
        &AuthorParams {
            human_sk: &w.human_sk,
            human_kid: &w.human_kid,
        },
    )
    .await
    .unwrap();
    let prefixes = ["clinical.medication", "clinical.allergy"];
    let before = settle(&c, &prefixes).await;
    let moved: Vec<Uuid> = c
        .query(
            "SELECT event_id::text FROM event_log WHERE patient_id = $1::text::uuid \
               AND (event_type LIKE 'clinical.medication%' OR event_id = $2::text::uuid)",
            &[&w.a.to_string(), &allergy.to_string()],
        )
        .await
        .unwrap()
        .iter()
        .map(|r| r.get::<_, String>(0).parse().unwrap())
        .collect();
    assert!(
        moved.len() >= 3,
        "a statement, a hold, an allergy: {}",
        moved.len()
    );

    peer_move(&c, &w, w.a, &moved, w.b).await;
    assert!(list_patient_medications(&c, w.a)
        .await
        .unwrap()
        .rows
        .is_empty());
    assert_eq!(
        list_patient_medications(&c, w.b).await.unwrap().rows.len(),
        1
    );
    assert!(list_patient_allergies(&c, w.a)
        .await
        .unwrap()
        .entries
        .is_empty());
    assert_eq!(
        list_patient_allergies(&c, w.b).await.unwrap().entries.len(),
        1
    );
    // Convergence cannot see a wrong row every path reproduces: read the wrong-chart signals.
    let a = list_patient_medications(&c, w.a).await.unwrap();
    let b = list_patient_medications(&c, w.b).await.unwrap();
    assert!(
        !b.rows[0].wrong_chart.patient_conflict,
        "B raises a patient conflict"
    );
    assert!(!b.rows[0].wrong_chart.outside_set, "B raises outside-set");
    assert!(
        a.elsewhere.is_empty() && b.elsewhere.is_empty(),
        "listed elsewhere"
    );
    assert!(
        a.groups_missing_from_chart.is_empty() && b.groups_missing_from_chart.is_empty(),
        "a group missing from its chart"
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
    assert_converged(&c, &prefixes, &moved, "medication + allergy moved to B").await;

    peer_move(&c, &w, w.b, &moved, w.a).await;
    assert_same(&snapshot(&c, &prefixes).await, &before, "moved back");
    assert_converged(&c, &prefixes, &moved, "medication + allergy moved back").await;
}

/// Only the statement streams move (db/005's `cairn_event_type_movable`; ADR-0118 decision 5). A
/// peer's move naming a chart-wide sensitivity grade and the chart's registration is admitted as
/// stated, and moves nothing: the grade still grades A and not B (moving it would strip A's
/// protection: the disclosure direction), A is still registered, and no overlay row is written.
#[tokio::test]
async fn a_peers_move_of_a_grade_or_a_registration_moves_nothing() {
    use cairn_event::sensitivity::SubjectKind;
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = two_charts(&c).await;
    c.batch_execute("TRUNCATE event_reattribution")
        .await
        .unwrap();
    let grade = cairn_node::sensitivity::assert_sensitivity(
        &mut c,
        &w.node_sk,
        &w.node_kid,
        "test-node",
        w.a,
        SubjectKind::Patient,
        w.a,
        "sequestered",
        Some("fixture"),
    )
    .await
    .unwrap();
    let registration = |chart: Uuid| {
        let c = &c;
        async move {
            c.query_one(
                "SELECT event_id::text FROM event_log WHERE patient_id = $1::text::uuid \
                   AND event_type = 'identity.registration.asserted'",
                &[&chart.to_string()],
            )
            .await
            .unwrap()
            .get::<_, String>(0)
            .parse::<Uuid>()
            .unwrap()
        }
    };
    let (reg_a, reg_b) = (registration(w.a).await, registration(w.b).await);
    let grade_of = |event: Uuid| {
        let c = &c;
        async move {
            c.query_one(
                "SELECT grade FROM cairn_effective_sensitivity($1::text::uuid)",
                &[&event.to_string()],
            )
            .await
            .unwrap()
            .get::<_, String>(0)
        }
    };
    assert_eq!(grade_of(reg_a).await, "sequestered");

    peer_move(&c, &w, w.a, &[grade, reg_a], w.b).await;

    assert_eq!(grade_of(reg_a).await, "sequestered", "A lost its grade");
    assert_eq!(grade_of(reg_b).await, "routine", "B took A's grade");
    let reads_on: String = c
        .query_one(
            "SELECT cairn_chart_of($1::text::uuid, $2::text::uuid)::text",
            &[&reg_a.to_string(), &w.a.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(reads_on, w.a.to_string(), "the registration moved");
    let overlay: i64 = c
        .query_one("SELECT count(*) FROM event_reattribution", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(overlay, 0, "an overlay row for an event that never moves");
}
