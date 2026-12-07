//! Shared rigging for this crate's DB-gated suites.
//!
//! Deliberately small. `crates/cairn-node/tests/common/` is the real kit; this is the minimum
//! that lets a `cairn-gui` test open a schema-loaded database and sign as a registered actor,
//! and it should stay that way — a second full kit here would be a second set of fixtures to
//! keep true, and they would drift.

// Each test binary in this crate uses a different subset of these helpers, which is normal
// for a `tests/common` module: Cargo compiles it separately into every binary.
#![allow(dead_code)]

use cairn_event::SigningKey;
use tokio_postgres::Client;

/// The connection string for the single-node test database, or `None` when this run has no
/// database. The SAME variable the root tree's suites read, so one export rigs both.
pub fn cs() -> Option<String> {
    std::env::var("CAIRN_TEST_PG").ok()
}

/// Does this environment-variable value mean YES?
///
/// Deliberately narrow, and the narrowness is the point (#450): `CAIRN_ALLOW_DB_SKIP=please`
/// or `=false` must NOT read as permission to skip the suite, or the opt-out becomes a way to
/// turn the gate off by typo.
pub fn is_affirmative(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

/// Open the test database with its schema loaded, holding the cluster-wide advisory lock.
///
/// Returns `(reader, guard)`. The GUARD's only job is to hold `db::test_serial_guard`'s
/// advisory lock (`0x4341524E`, the same key every root-tree DB suite takes) for as long as
/// the test lives — bind it, never `_`, or the lock releases at the end of the statement and
/// this suite can interleave its `TRUNCATE` with a concurrent root-tree run.
///
/// The `reader` is a SECOND connection with the schema replayed. It is separate from the one
/// a `LiveData` will own, deliberately: `LiveData::db` is private and must stay so, and a test
/// that needs to read a row back should open its own connection rather than grow an accessor
/// into production code for a test's convenience.
pub async fn connect(cs: &str) -> (Client, Client) {
    let guard = cairn_node::db::test_serial_guard(cs)
        .await
        .expect("the cluster-wide test lock");
    let reader = cairn_node::db::connect_and_load_schema(cs)
        .await
        .expect("schema-loaded connection");
    (reader, guard)
}

/// The window's kind of connection (#807, #875): open on `cs`, reopened from `reopen_from` when
/// it is lost, and cut off after `NodeConnection::ANSWER_WITHIN`. The schema is loaded by
/// [`connect`]'s reader, never here.
///
/// Both the first connection and every reopen log in as the WINDOW's own role
/// ([`window_login`]), never the owner: the window runs on a least-privilege login (#898), so a
/// test here that ran as the owner would pass over a grant the window lacks. Connected with the
/// NON-loading `connect_with_task`, as the window connects.
pub async fn reopening(cs: &str, reopen_from: String) -> cairn_gui_live::NodeConnection {
    let owner = cairn_node::db::connect(cs)
        .await
        .expect("an owner connection");
    let window = window_login(&owner, cs).await;
    let reopen_from = window_login(&owner, &reopen_from).await;
    let (client, task) = cairn_node::db::connect_with_task(&window)
        .await
        .expect("a connection with its task's handle");
    cairn_gui_live::NodeConnection::reopening(client, task, reopen_from)
        .await
        .expect("the connection's backend")
}

/// A second connection, for the `LiveData` under test to own — logged in as the window's own
/// role ([`window_login`]) and NOT schema-loading, as the window connects. [`connect`]'s reader
/// has already loaded the schema.
pub async fn connect_for_live(cs: &str) -> Client {
    let owner = cairn_node::db::connect(cs)
        .await
        .expect("an owner connection");
    cairn_node::db::connect(&window_login(&owner, cs).await)
        .await
        .expect("the window's own connection for the port")
}

/// A connection string that logs in as the reference window does (#898): a
/// `cairn_window_probe` LOGIN granted db/062's `cairn_window` group role, never the owner.
/// Ensured on `owner` (role creation is owner work). No password: the test clusters use
/// `trust`. Appending `user=` works because tokio-postgres keeps the LAST value of a repeated
/// key (pinned by `node_reads.rs`). The `CREATE ROLE` is guarded like db/004's and tolerates a
/// concurrent creator: a role is cluster-wide, the test lock is per-database.
///
/// DUPLICATED, deliberately, from `crates/cairn-node/tests/common/mod.rs` (a third copy is in
/// `cairn-gui/cairn-gui-tauri/src/enrol_tests.rs`): three test trees
/// cannot share a test module, and a library fn that mints passwordless logins is not something
/// to ship. Keep the copies identical.
pub async fn window_login(owner: &Client, cs: &str) -> String {
    owner
        .batch_execute(
            "DO $$ BEGIN \
               IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'cairn_window_probe') THEN \
                 CREATE ROLE cairn_window_probe LOGIN; \
               END IF; \
             EXCEPTION WHEN duplicate_object THEN NULL; \
             END $$; \
             GRANT cairn_window TO cairn_window_probe;",
        )
        .await
        .expect("the window's probe login");
    format!("{cs} user=cairn_window_probe")
}

/// Clear every per-patient projection, and enrol a signer.
///
/// # Why the table list is DERIVED and not written down
///
/// The first cut of this helper copied the root tree's five-table list and left out
/// `patient_name` — the table db/046 pass 3 actually reads. Nothing failed on a clean
/// database; it failed on the SECOND run, when a chart registered by the previous run was
/// still findable and a test asserting "the fixture starts empty" saw last time's patient.
/// That is #583's shape exactly: a DB-gated suite depending on state a predecessor left.
///
/// A hand-written list cannot be right for long, because a new clinical stream adds a
/// projection and nothing points at this file. So the list is derived, by two rules:
///
/// 1. **every base table in `public` carrying a `patient_id` column** — `event_log` (the source
///    every projection is derived from) and the per-patient projections; and
/// 2. **every table a projection registers** in `cairn_projection_apply.projection_tables`.
///
/// Rule 1 alone was not enough (#658): the identity stream keys its per-chart state on
/// differently-named columns — `patient_link` on `low`/`high`, `chart_identity_state` on
/// `subject`, `reattribution_countersign` on `event_id` — so a link a previous run left
/// survived, and the first suite here to touch identity linking would have inherited #583's
/// shape from its own predecessor run. Rule 2 needs no column-name guessing: a projection must
/// be registered to be rebuilt at all, so a new one cannot miss it. Rule 1 also reaches
/// `registration_request` (db/083), which matters: a request a previous test left pending (its
/// window gone) would otherwise be served by the next test's service, into that test's record.
///
/// Named by hand, because neither rule reaches them:
/// - `actor_event` — keyed on a signer; the enrolment below would otherwise accumulate;
/// - `match_proposal` — the matcher's worklist, keyed on `patient_low`/`patient_high`;
/// - `event_dek`, `event_clear` — keyed on `event_id`, orphaned once `event_log` is cleared;
/// - `t_effective_ceiling_flag` — an advisory flag keyed on an event's content address.
///
/// `recall_overlay` (and the other tables with a foreign key to `event_log`) go by `CASCADE`.
/// `tests/setup_starts_clean.rs` plants a leftover under each kind of key and proves all of
/// this. Configuration and seed tables match neither rule and are left alone — truncating a
/// seed table would break the floor rather than clean it — and `hlc_state` is deliberately
/// spared: a monotonic clock must not be reset. Two event-keyed logs are NOT cleared,
/// `erasure_shred_log` and `hlc_collision_log`: no suite in this tree reads either; name them
/// here the day one does.
///
/// `quote_ident` rather than bare interpolation: the `patient_id` names come from `pg_class`,
/// but the registry's are text in a seeded row, so quoting is what keeps a malformed entry a
/// loud error and never an injection.
pub async fn setup(c: &Client) -> (SigningKey, String) {
    c.batch_execute(
        "DO $$ \
         DECLARE tables text; \
         BEGIN \
           SELECT string_agg(quote_ident(t), ', ') INTO tables FROM ( \
             SELECT c.relname::text AS t \
             FROM pg_class c \
             JOIN pg_namespace n ON n.oid = c.relnamespace \
             JOIN pg_attribute a ON a.attrelid = c.oid AND a.attname = 'patient_id' \
                                AND a.attnum > 0 AND NOT a.attisdropped \
             WHERE n.nspname = 'public' AND c.relkind = 'r' \
             UNION \
             SELECT unnest(projection_tables) FROM cairn_projection_apply \
           ) derived; \
           IF tables IS NULL THEN \
             RAISE EXCEPTION 'no per-patient projection found — has the schema loaded?'; \
           END IF; \
           EXECUTE 'TRUNCATE ' || tables || ', actor_event, match_proposal, event_dek, \
             event_clear, t_effective_ceiling_flag CASCADE'; \
         END $$;",
    )
    .await
    .expect("truncate every per-patient projection");

    let seed: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_mul(11).wrapping_add(3));
    let sk = SigningKey::from_bytes(&seed);
    let kid = hex::encode(sk.verifying_key().to_bytes());
    // Enrol as a `device` with role `registration-desk` — the SAME shape
    // `cairn_node::actor_enrolment::enroll_device_actor` gives, which since #654 is the one
    // enrolment path both surfaces use (`cairn-node init` and `cairn-node enroll-device-actor`
    // call it; nothing on a write path does).
    //
    // The alternative (`agent` with a model/skill-epoch blob, which the root tree's `setup`
    // uses) is what a matcher or an advisory agent is, not a registration desk. db/005's
    // actor-kind gates all key on `kind = 'human'` today, so neither choice takes a different
    // path — but the day registration is role-gated, a fixture standing in for the wrong kind
    // keeps passing while the real window is refused.
    c.execute(
        "SELECT enroll_actor('device', \
         '{\"role\":\"registration-desk\",\"node_key\":\"funnel-port-test\"}', $1)",
        &[&kid],
    )
    .await
    .expect("enrol the test signer");
    (sk, kid)
}

/// The node identity a `LiveData` is built with, carrying `origin` as its `node_id_hex` and
/// `kid` (hex of the node's verifying key) as its `pubkey_hex`, the key the window names (#909:
/// it holds no secret key, only this).
///
/// `LiveData::new` takes the whole `Identity` precisely so a caller cannot hand it
/// `fingerprint` or `address` by mistake (see its doc), which means a test needs one too. The
/// two unused fields are blank rather than plausible: nothing in this crate reads them, and
/// a blank is honest where a fabricated hex string would invite someone to assert on it.
pub fn identity(origin: &str, kid: &str) -> cairn_node::identity::Identity {
    cairn_node::identity::Identity {
        node_id_hex: origin.to_string(),
        pubkey_hex: kid.to_string(),
        fingerprint: String::new(),
        address: String::new(),
    }
}

/// A login granted db/083's `cairn_terminal_service`, the role the node's terminal service
/// holds (#909). DUPLICATED from `crates/cairn-node/tests/common/mod.rs`'s `service_login`, for
/// the reason [`window_login`] gives; keep the copies identical.
pub async fn service_login(owner: &Client, cs: &str) -> String {
    owner
        .batch_execute(
            "DO $$ BEGIN \
               IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'cairn_terminal_service_probe') THEN \
                 CREATE ROLE cairn_terminal_service_probe LOGIN; \
               END IF; \
             EXCEPTION WHEN duplicate_object THEN NULL; \
             END $$; \
             GRANT cairn_terminal_service TO cairn_terminal_service_probe;",
        )
        .await
        .expect("the terminal service's probe login");
    format!("{cs} user=cairn_terminal_service_probe")
}

/// The node's terminal service, standing in for `cairn-node terminal-service` (#909): since the
/// window holds no node key, a registration through the port goes in only while one runs.
/// Started by [`serve`]; stop it with [`Service::stop`].
pub struct Service {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    task: tokio::task::JoinHandle<()>,
}

/// Start a terminal service that signs with `sk` (stamping `origin` on its clocks): a task that
/// calls `serve_one` in a loop, on its own connection as [`service_login`]'s login, until
/// stopped. An idle or failed turn sleeps briefly, so the loop never spins.
pub async fn serve(owner: &Client, cs: &str, sk: SigningKey, origin: &str) -> Service {
    use cairn_node::terminal_service::registration::{serve_one, Served};
    use std::sync::atomic::Ordering;
    let mut client = cairn_node::db::connect(&service_login(owner, cs).await)
        .await
        .expect("the terminal service's connection");
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (flag, origin) = (stop.clone(), origin.to_string());
    let task = tokio::spawn(async move {
        while !flag.load(Ordering::Relaxed) {
            if !matches!(
                serve_one(&mut client, &sk, &origin).await,
                Ok(Served::Registered { .. } | Served::Refused { .. })
            ) {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        }
    });
    Service { stop, task }
}

impl Service {
    /// Stop the loop after its current turn, and wait for it.
    pub async fn stop(self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        self.task.await.expect("the terminal service task");
    }
}

/// An empty candidate list — what a browse search returns before anyone is registered.
///
/// Shared because both suites need exactly this value and two copies of a fixture are two
/// things to keep true.
pub fn nothing_found() -> cairn_patient_search::CandidateList {
    cairn_patient_search::CandidateList {
        people: vec![],
        partial: None,
    }
}

/// Read the RAW `search.displayed` array back out of the stored event body, in order.
///
/// A query against `event_log.body`, NOT the `patient_registration` projection: the projection
/// stores only `displayed_count` (deliberately — db/045's own comment on why two
/// representations of one number is a lie waiting to happen), so the signed body is the only
/// place the actual LIST can be read back from.
///
/// Goes through `::text` + `serde_json` because this tree does not enable tokio-postgres's
/// `with-serde_json-1` feature — the project-wide convention. Copied from
/// `crates/cairn-node/tests/patient_register.rs`, which is the AUTHORITY on the stored shape:
/// the elements are uuid STRINGS, not native uuids, so they are parsed rather than bound.
pub async fn stored_displayed(c: &Client, patient: uuid::Uuid) -> Vec<uuid::Uuid> {
    let row = c
        .query_one(
            "SELECT (body -> 'search' -> 'displayed')::text AS displayed \
             FROM event_log \
             WHERE patient_id::text = $1 AND event_type = 'identity.registration.asserted'",
            &[&patient.to_string()],
        )
        .await
        .expect("the registration event");
    let raw: String = row.get(0);
    let ids: Vec<String> = serde_json::from_str(&raw).expect("displayed is a JSON array");
    ids.iter()
        .map(|s| uuid::Uuid::parse_str(s).expect("each element is a uuid string"))
        .collect()
}

/// Read the stored attestation's `incomplete` flag back — whether the signed body says the
/// SEARCH was partial.
///
/// # Why this is not a detail
///
/// `displayed` says WHICH candidates were on screen; `incomplete` says whether the search
/// behind them read every chart it matched (ADR-0061's meaning). Since ADR-0075 (#671) a
/// prompt being CUT to `PROMPT_CAP` is not that — it is counted on screen and never signed —
/// so a registration made off an overflowing prompt over a whole search must store `false`.
/// Reading the flag back is what proves the port signed the bounded list's own flag and did
/// not re-derive one from the list's length.
pub async fn stored_incomplete(c: &Client, patient: uuid::Uuid) -> bool {
    let row = c
        .query_one(
            "SELECT (body -> 'search' ->> 'incomplete')::boolean \
             FROM event_log \
             WHERE patient_id::text = $1 AND event_type = 'identity.registration.asserted'",
            &[&patient.to_string()],
        )
        .await
        .expect("the registration event");
    row.get(0)
}

/// Read the stored attestation's QUERY back — the name tokens and the birth date the
/// registration swears it searched on.
///
/// The other half of ADR-0061's pair. `stored_displayed` proves the port reported the right
/// candidates; without this, a port that attested the right LIST against somebody else's
/// QUERY would pass every assertion in this crate. The two travel together inside one
/// `AttestedSearch` precisely so they cannot disagree — this is what checks that the value
/// reaching the signed body is still that pair.
pub async fn stored_query(c: &Client, patient: uuid::Uuid) -> (Vec<String>, Option<String>) {
    let row = c
        .query_one(
            "SELECT (body -> 'search' -> 'query' -> 'name_tokens')::text, \
                    body -> 'search' -> 'query' ->> 'birth_date' \
             FROM event_log \
             WHERE patient_id::text = $1 AND event_type = 'identity.registration.asserted'",
            &[&patient.to_string()],
        )
        .await
        .expect("the registration event");
    let tokens: String = row.get(0);
    let birth_date: Option<String> = row.get(1);
    (
        serde_json::from_str(&tokens).expect("name_tokens is a JSON array of strings"),
        birth_date,
    )
}
