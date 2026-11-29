//! SPIKE 2. The REVISED reattribution mechanism, run (#1219; ADR-0118, and
//! `docs/superpowers/specs/2026-11-29-reattribution-design.md`, "Spike 2").
//!
//! # Why a second spike
//!
//! The first spike (`reattribution_premises.rs`) ran the mechanism the design first proposed and
//! found three of its premises false: reprojection bypasses the dispatcher (finding 1), removing a
//! moved WINNER leaves a hole instead of the value it displaced (finding 2), and a name or an
//! address cannot be found by the event that asserted it (finding 3). The design was revised for
//! them, and this file runs the revision; ADR-0118 rests on what it shows.
//!
//! # The revised mechanism, as installed here by hand
//!
//! - **One function, "this event as it is to be projected"** (`pg_temp.spike_as_projected`): the
//!   `event_log` row with `patient_id` replaced by the chart a standing overlay files it under.
//!   ALL THREE sites that invoke projection functions are rewritten to call it: the trigger
//!   dispatcher and the per-event heal runner (db/005) and `cairn_reproject` (db/039). The rewrite
//!   is textual and refuses to run unless its anchor appears exactly once, so a changed site
//!   stops the spike rather than being silently skipped.
//! - **A move re-folds both charts' affected streams** (`pg_temp.spike_move`). It records the
//!   overlay, takes the CLOSURE of projection tables the moved types write (every applier that
//!   writes one of those tables, and every table that applier writes, until nothing is added),
//!   deletes both charts' rows from them, and dispatches again every replay-eligible event of a
//!   type feeding the closure that now reads under either chart (only the appliers that write it). A table with no `patient_id` is cleaned by the content address of those
//!   events instead; a table with neither column cannot be cleaned and is returned.
//!
//! # What "correct" means here
//!
//! The requirement is CONVERGENCE: after a move, the projection tables must be exactly what a
//! heal reprojection, a per-event heal and a rebuild OF EACH PREFIX produce from the log plus the
//! overlays (a full `cairn_reproject('', true)` is NOT run: ADR-0118 owes it to the build);
//! and moving the same events back must give exactly the tables from before the first move. A
//! table is compared as a multiset of its rows, with the columns whose DEFAULT is volatile (a
//! sequence, a clock) and IDENTITY columns left out. Each test also reads the clinical result a clinician would see.
//!
//! # Cleaning up, and when this file retires
//!
//! As in the first spike: the overlay table and both spike functions are TEMPORARY; the three
//! rewritten functions are put back by a forced schema replay: [`remove_spike`] does it and
//! asserts each body is back; if a test panics, the next test's `test_serial_guard` replays (and
//! asserts nothing). Every test here
//! runs the SPIKE's mechanism, never the product's: delete this file, or turn it into tests of
//! the real mechanism, when slice 2 lands.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

mod common;
#[path = "common/medication_kit.rs"]
mod medication_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;

use cairn_event::SigningKey;
use cairn_node::db;
use cairn_node::patient::demographic::{assert_demographics, DemographicFact};
use common::{cs, db_msg, note_setup, submit_registration};
use tokio_postgres::Client;
use uuid::Uuid;

/// The three sites that invoke projection functions, each with the one piece of text the spike
/// rewrites to route the row through `pg_temp.spike_as_projected` (design finding 1).
const SITES: [(&str, &str, &str); 3] = [
    (
        "cairn_projection_dispatch()",
        "USING NEW;",
        "USING pg_temp.spike_as_projected(NEW);",
    ),
    (
        "cairn_projection_dispatch_heal_safe(event_log)",
        "USING e;",
        "USING pg_temp.spike_as_projected(e);",
    ),
    (
        "cairn_reproject(text,boolean,text)",
        "SELECT %I(el) FROM",
        "SELECT %I(pg_temp.spike_as_projected(el)) FROM",
    ),
];

/// The live body of `func` (a `regprocedure` spelling).
async fn body_of(c: &Client, func: &str) -> String {
    c.query_one(
        "SELECT prosrc FROM pg_proc WHERE oid = $1::text::regprocedure",
        &[&func],
    )
    .await
    .unwrap()
    .get(0)
}

/// Install the revised mechanism. Returns the three original bodies, for [`remove_spike`].
async fn install_spike(c: &Client) -> Vec<String> {
    let mut originals = Vec::new();
    for (func, anchor, routed) in SITES {
        originals.push(body_of(c, func).await);
        let def: String = c
            .query_one(
                "SELECT pg_get_functiondef($1::text::regprocedure)",
                &[&func],
            )
            .await
            .unwrap()
            .get(0);
        assert_eq!(
            def.matches(anchor).count(),
            1,
            "{func} no longer has exactly one `{anchor}`: the spike's rewrite of it is stale"
        );
        c.batch_execute(&def.replacen(anchor, routed, 1))
            .await
            .unwrap_or_else(|e| panic!("{func} rewrites: {}", db_msg(&e)));
        assert!(
            body_of(c, func).await.contains(routed),
            "{func} is not routed"
        );
    }
    c.batch_execute(SPIKE_SQL)
        .await
        .expect("the spike installs");
    originals
}

const SPIKE_SQL: &str = r#"
CREATE TEMP TABLE spike_overlay (
    event_id   uuid PRIMARY KEY,
    to_patient uuid NOT NULL
);

-- "This event as it is to be projected": the one function every invocation site calls.
CREATE FUNCTION pg_temp.spike_as_projected(e event_log)
RETURNS event_log LANGUAGE plpgsql AS $$
DECLARE v uuid;
BEGIN
    SELECT o.to_patient INTO v FROM pg_temp.spike_overlay o WHERE o.event_id = e.event_id;
    IF FOUND THEN e.patient_id := v; END IF;
    RETURN e;
END $$;

-- Move p_ids to p_to: record the overlay, then re-fold both charts' affected streams.
CREATE FUNCTION pg_temp.spike_move(p_ids uuid[], p_to uuid)
RETURNS text[] LANGUAGE plpgsql SET search_path = public, pg_temp AS $$
DECLARE
    v_charts  uuid[];
    v_tables  text[];
    v_next    text[];
    t         text;
    e         event_log;
    r         record;
    uncleaned text[] := '{}';
BEGIN
    -- The charts the events read under BEFORE this move, and the destination.
    SELECT array_agg(DISTINCT (pg_temp.spike_as_projected(el)).patient_id) || p_to
      INTO v_charts FROM event_log el WHERE el.event_id = ANY(p_ids);
    INSERT INTO pg_temp.spike_overlay SELECT unnest(p_ids), p_to
    ON CONFLICT (event_id) DO UPDATE SET to_patient = EXCLUDED.to_patient;

    -- The closure of tables: start from what the moved types write, add every table written by
    -- an applier that writes one of them, until nothing is added.
    SELECT array_agg(DISTINCT x) INTO v_tables
      FROM cairn_projection_apply a, unnest(a.projection_tables) x
     WHERE a.event_type IN (SELECT el.event_type FROM event_log el WHERE el.event_id = ANY(p_ids));
    LOOP
        SELECT array_agg(DISTINCT x) INTO v_next
          FROM cairn_projection_apply a, unnest(a.projection_tables) x
         WHERE a.projection_tables && v_tables;
        EXIT WHEN v_next <@ v_tables;
        v_tables := v_next;
    END LOOP;

    FOREACH t IN ARRAY v_tables LOOP
        IF EXISTS (SELECT 1 FROM information_schema.columns c
                    WHERE c.table_schema = 'public' AND c.table_name = t
                      AND c.column_name = 'patient_id') THEN
            EXECUTE format('DELETE FROM %I WHERE patient_id = ANY($1)', t) USING v_charts;
        ELSIF EXISTS (SELECT 1 FROM information_schema.columns c
                       WHERE c.table_schema = 'public' AND c.table_name = t
                         AND c.column_name = 'content_address') THEN
            EXECUTE format(
                'DELETE FROM %I WHERE content_address IN ('
                '  SELECT el.content_address FROM event_log el'
                '   WHERE (pg_temp.spike_as_projected(el)).patient_id = ANY($1))', t)
            USING v_charts;
        ELSE
            uncleaned := uncleaned || t;
        END IF;
    END LOOP;

    FOR e IN SELECT el.* FROM event_log el
              WHERE el.event_type IN (SELECT a.event_type FROM cairn_projection_apply a
                                       WHERE a.projection_tables && v_tables)
                AND cairn_replay_eligible(el)
                AND (pg_temp.spike_as_projected(el)).patient_id = ANY(v_charts)
              ORDER BY el.hlc_wall, el.hlc_counter, el.node_origin, el.event_id LOOP
        FOR r IN SELECT a.apply_fn FROM cairn_projection_apply a
                  WHERE a.event_type = e.event_type AND a.projection_tables && v_tables
                  ORDER BY a.run_order, a.apply_fn LOOP
            EXECUTE format('SELECT %I($1)', r.apply_fn) USING pg_temp.spike_as_projected(e);
        END LOOP;
    END LOOP;
    RETURN uncleaned;
END $$;
"#;

/// Put the three real bodies back by a FORCED replay (#726 skips a plain reconnect's), and check.
async fn remove_spike(c: &Client, base: &str, originals: &[String]) {
    db::force_schema_replay(c).await.unwrap();
    let fresh = db::connect_and_load_schema(base).await.unwrap();
    for ((func, _, _), original) in SITES.iter().zip(originals) {
        assert_eq!(
            &body_of(&fresh, func).await,
            original,
            "{func} was not restored"
        );
    }
}

async fn spike_move(c: &Client, ids: &[Uuid], to: Uuid) -> Vec<String> {
    let ids: Vec<String> = ids.iter().map(Uuid::to_string).collect();
    c.query_one(
        "SELECT pg_temp.spike_move($1::text[]::uuid[], $2::text::uuid)",
        &[&ids, &to.to_string()],
    )
    .await
    .map(|r| r.get(0))
    .unwrap_or_else(|e| panic!("the move runs: {}", db_msg(&e)))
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
        c.execute("SELECT cairn_reproject($1, true, 'spike 2 baseline')", &[p])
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
        c.execute("SELECT cairn_reproject($1, false, 'spike 2')", &[p])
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
        c.execute("SELECT cairn_reproject($1, true, 'spike 2')", &[p])
            .await
            .unwrap_or_else(|e| panic!("rebuild {p}: {}", db_msg(&e)));
    }
    assert_same(
        &snapshot(c, prefixes).await,
        &after,
        &format!("{what}, rebuild"),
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
// Notes: a compound (root, addendum, sign-off) moved, converged, and moved back
// ---------------------------------------------------------------------------------------------

/// A note compound (an unsigned root, an unsigned addendum to it, and a clinician's sign-off of
/// the root) moved from A to B, onto a chart that has a note of its own; then moved back.
#[tokio::test]
async fn a_moved_note_compound_converges_and_moves_back() {
    use cairn_event::note_attestation::{VouchAct, VouchRole};
    use cairn_node::note::read::list_patient_notes;
    use note_vouch_kit::{address_hex, member, submit_vouch, timer_part, timer_part_to, Vouch};
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c = db::connect_and_load_schema(&base).await.unwrap();
    let w = two_charts(&c).await;
    let zed = member(&c, "zed", "Dr Zed", "registrar").await;
    let root = timer_part(&mut c, &w.node_sk, w.a).await;
    let addendum = timer_part_to(&mut c, &w.node_sk, w.a, Some(root)).await;
    let vouch = submit_vouch(
        &c,
        &Vouch {
            patient: w.a,
            target: root,
            address: address_hex(&c, root).await,
            act: VouchAct::SignOff,
            role: VouchRole::Attested,
            sk: &zed.sk,
            kid: &zed.kid,
        },
    )
    .await
    .expect("the sign-off is admitted");
    let bs_own = timer_part(&mut c, &w.node_sk, w.b).await;
    let originals = install_spike(&c).await;
    let prefixes = ["clinical.note"];
    let before = settle(&c, &prefixes).await;
    let compound = [root, addendum, vouch];

    assert!(spike_move(&c, &compound, w.b).await.is_empty());
    let a = list_patient_notes(&c, w.a).await.unwrap();
    let b = list_patient_notes(&c, w.b).await.unwrap();
    assert!(a.notes.is_empty(), "A still lists a moved part");
    let on_b = |id: Uuid| b.notes.iter().find(|n| n.event_id == id);
    assert!(on_b(bs_own).is_some(), "B lost its own note");
    assert_eq!(
        on_b(root).map(|n| n.vouches.len()),
        Some(1),
        "the root's sign-off on B"
    );
    assert_eq!(
        on_b(addendum).and_then(|n| n.addendum_to),
        Some(root),
        "the addendum still names its root on B"
    );
    assert_converged(&c, &prefixes, &compound, "notes moved to B").await;

    assert!(spike_move(&c, &compound, w.a).await.is_empty());
    assert_same(&snapshot(&c, &prefixes).await, &before, "notes moved back");
    assert_converged(&c, &prefixes, &compound, "notes moved back").await;
    remove_spike(&c, &base, &originals).await;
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
    let originals = install_spike(&c).await;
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

    assert!(spike_move(&c, &moved, w.b).await.is_empty());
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

    assert!(spike_move(&c, &moved, w.a).await.is_empty());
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
    remove_spike(&c, &base, &originals).await;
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
    let originals = install_spike(&c).await;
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

    let uncleaned = spike_move(&c, &moved, w.b).await;
    assert!(uncleaned.is_empty(), "tables left uncleaned: {uncleaned:?}");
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

    assert!(spike_move(&c, &moved, w.a).await.is_empty());
    assert_same(&snapshot(&c, &prefixes).await, &before, "moved back");
    assert_converged(&c, &prefixes, &moved, "medication + allergy moved back").await;
    remove_spike(&c, &base, &originals).await;
}
