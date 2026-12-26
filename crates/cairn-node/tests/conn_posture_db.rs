//! #898 — no signing key is released over a connection with more power than a window may have.
//!
//! # Why this file exists
//!
//! The vault (db/061) counts every guess and checks every purpose, but those protections hold
//! only against a connection that cannot read the sealed keys or write around the floor. The
//! schema owner, a superuser, a member of the owner role, or the daemon's own `cairn_node` login
//! can do one of those, so `cairn_node::vault::release_for_act` refuses over any of them BEFORE
//! the passphrase is sent (`Release::OverPowered`). The pure judgement is unit-tested in
//! `src/conn_posture_tests.rs`; this file pins the FACTS as the database reports them for real
//! logins, and the three review-focus promises: a member of the owner role is caught (focus 3),
//! a refused guess is never counted (focus 4), and a fixed login is judged again on the same
//! connection, never from a cached verdict (focus 1).
//!
//! DB-gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`. The throwaway
//! logins are roles, and a role is cluster-wide, so each is dropped at the end and any leftover
//! of a crashed run is dropped before it is made again. Passphrases are built at runtime.
mod common;

use cairn_node::conn_posture::{
    over_powered, read_posture, read_posture_beyond, read_posture_of, PostureFacts,
    DOORS_A_WINDOW_MAY_NOT_RUN, TABLES_A_WINDOW_MAY_NOT_READ,
};
use cairn_node::db;
use cairn_node::vault::{bootstrap_superuser, release_for_act, NewMember, Purpose, Release};
use common::{cs, window_login};
use tokio_postgres::Client;

/// A login granted the window's role AND `cairn_node`, the daemon's peer-door role.
const NODE_PROBE: &str = "cairn_window_probe_node";
/// A login granted the window's role AND membership of the schema owner's role (focus 3).
const OWNER_MEMBER_PROBE: &str = "cairn_window_probe_owner_member";
/// Members by a grant `WITH INHERIT FALSE`: no privilege flows, but `SET ROLE` still works.
const NOINHERIT_OWNER_PROBE: &str = "cairn_window_probe_noinherit_owner";
const NOINHERIT_NODE_PROBE: &str = "cairn_window_probe_noinherit_node";
/// A login granted, one object at a time, each power a window must not have.
const DIRECT_GRANTS_PROBE: &str = "cairn_window_probe_direct_grants";
/// A login granted, one object at a time, each door and table the catalogs say a window may not
/// reach (#915).
const ROUTES_PROBE: &str = "cairn_window_probe_routes";
/// A login granted the terminal service's group, judged against that group (#915).
const SERVICE_PROBE: &str = "cairn_window_probe_service_group";

/// The window's own facts: none of the powers.
const NONE: PostureFacts = PostureFacts {
    superuser: false,
    owns_cairn_table: false,
    shapes_schema: false,
    reads_vault: false,
    inserts_event_log: false,
    runs_peer_door: false,
};

/// Serialised, freshly-loaded owner connection with an empty vault.
async fn fresh(base: &str) -> (Client, Client) {
    let guard = db::test_serial_guard(base).await.unwrap();
    let owner = db::connect_and_load_schema(base).await.unwrap();
    owner
        .batch_execute(
            "TRUNCATE vault_attempt, vault_member, vault_terminal, vault_policy, event_log, actor_event, \
             patient_chart, node_unwrap_key, event_dek, event_clear, erasure_shred_log CASCADE",
        )
        .await
        .unwrap();
    (guard, owner)
}

/// Make the throwaway LOGIN `name` (granted `cairn_window`, plus whatever `extra` grants), first
/// dropping a leftover of a crashed run; return its connection string. `name` is one of this
/// file's constants, never input. No password: the test clusters use `trust`.
async fn throwaway_login(owner: &Client, base: &str, name: &str, extra: &str) -> String {
    // A leftover may hold object grants, which block a bare DROP ROLE: DROP OWNED revokes them.
    owner
        .batch_execute(&format!(
            "DO $$ BEGIN \
               IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = '{name}') THEN \
                 EXECUTE 'DROP OWNED BY {name}'; EXECUTE 'DROP ROLE {name}'; \
               END IF; \
             END $$; \
             CREATE ROLE {name} LOGIN; GRANT cairn_window TO {name}; {extra}"
        ))
        .await
        .expect("the throwaway login");
    format!("{base} user={name}")
}

/// Undo [`throwaway_login`]: revoke what it was given (its role memberships go with the role,
/// its object grants with DROP OWNED), then drop it.
async fn drop_login(owner: &Client, name: &str) {
    owner
        .batch_execute(&format!(
            "REVOKE cairn_window FROM {name}; DROP OWNED BY {name}; DROP ROLE {name};"
        ))
        .await
        .expect("dropping the throwaway login");
}

/// The facts a throwaway login granted `extra` reads for ITSELF; the login is gone afterwards.
async fn facts_of(owner: &Client, base: &str, name: &str, extra: &str) -> PostureFacts {
    let login = throwaway_login(owner, base, name, extra).await;
    let conn = db::connect(&login).await.unwrap();
    let facts = read_posture(&conn).await.unwrap();
    drop(conn);
    drop_login(owner, name).await;
    facts
}

/// The sequences' view of `staff_id`'s guesses: (failures since the last success, epoch-ms of
/// the last checked guess). Both live in sequences, which no rollback undoes (db/061).
async fn attempts(owner: &Client, staff_id: &str) -> (i64, Option<i64>) {
    let row = owner
        .query_one(
            "SELECT failures, last_attempt_ms FROM cairn_vault_attempt_state($1)",
            &[&staff_id],
        )
        .await
        .unwrap();
    (row.get(0), row.get(1))
}

fn pass(word: &str) -> String {
    [word, "staple", "battery"].join("-")
}

/// Enrol the vault's first member, `boss`, whose passphrase is `right`. Enrolment also creates
/// the member's two attempt sequences (db/061's trigger).
async fn enrol_boss(owner: &Client, right: &str) {
    bootstrap_superuser(
        owner,
        &NewMember {
            staff_id: "boss",
            display_name: "Test Person",
            role: "superuser",
            phone: None,
            email: Some("t@example.org"),
            passphrase: right,
            hint: None,
        },
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn the_owner_connection_is_over_powered() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (_g, owner) = fresh(&base).await;
    let facts = read_posture(&owner).await.unwrap();
    assert!(facts.owns_cairn_table, "{facts:?}");
    assert!(over_powered(&facts).is_some(), "{facts:?}");
}

#[tokio::test]
async fn the_window_login_has_none_of_the_powers() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (_g, owner) = fresh(&base).await;
    let window = db::connect(&window_login(&owner, &base).await)
        .await
        .unwrap();
    let facts = read_posture(&window).await.unwrap();
    assert_eq!(facts, NONE);
    assert_eq!(over_powered(&facts), None);
}

/// The daemon's own role can admit a peer's events: a window running on it is over-powered.
#[tokio::test]
async fn a_login_granted_cairn_node_is_over_powered() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (_g, owner) = fresh(&base).await;
    let grant = format!("GRANT cairn_node TO {NODE_PROBE};");
    let facts = facts_of(&owner, &base, NODE_PROBE, &grant).await;
    assert!(facts.runs_peer_door, "{facts:?}");
    assert!(over_powered(&facts).is_some(), "{facts:?}");
}

/// A grant `WITH INHERIT FALSE` passes no privilege on, so a check of the login's OWN
/// privileges sees nothing. But the login can still `SET ROLE` into the role (PG16+ keeps the
/// SET option by default) and then has all of it. So every fact is judged over every role the
/// login is a member of.
#[tokio::test]
async fn a_membership_that_does_not_inherit_still_counts() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (_g, owner) = fresh(&base).await;
    let owner_grant = format!(
        "DO $$ BEGIN EXECUTE format('GRANT %I TO {NOINHERIT_OWNER_PROBE} WITH INHERIT FALSE', \
         current_user); END $$;"
    );
    let facts = facts_of(&owner, &base, NOINHERIT_OWNER_PROBE, &owner_grant).await;
    assert!(facts.owns_cairn_table, "{facts:?}");
    assert!(over_powered(&facts).is_some(), "{facts:?}");

    let node_grant = format!("GRANT cairn_node TO {NOINHERIT_NODE_PROBE} WITH INHERIT FALSE;");
    let facts = facts_of(&owner, &base, NOINHERIT_NODE_PROBE, &node_grant).await;
    assert!(facts.runs_peer_door, "{facts:?}");
    assert!(over_powered(&facts).is_some(), "{facts:?}");

    // Neither inherit nor SET: the membership still counts (ADR-0084). Over-cautious on purpose: a
    // membership is one ALTER of its options away from being either.
    let bare_grant =
        format!("GRANT cairn_node TO {NOINHERIT_NODE_PROBE} WITH INHERIT FALSE, SET FALSE;");
    let facts = facts_of(&owner, &base, NOINHERIT_NODE_PROBE, &bare_grant).await;
    assert!(facts.runs_peer_door, "{facts:?}");
}

/// Every power the check judges, granted ALONE, flips exactly its own fact: so no fact is a
/// constant `false` that a test of the owner (who has everything) could never tell apart, and no
/// term of the query can be deleted or mistyped without a failing row here. The vault grant is
/// column-level on purpose: one column of the sealed table is already too much. The one grant
/// that flips two facts is `pg_write_all_data`, which also carries `UPDATE` on every sequence, so
/// it can reset the vault's guess counters as well as write the event log.
///
/// A member is enrolled first, so the guess-counter sequences exist (#915). Each door and table
/// the check names is also seen alone, in `every_door_and_table_a_window_may_not_reach_is_judged`.
///
/// Not here: ownership of the schema `public` (in PG15+ the database owner's, via
/// `pg_database_owner`). On the shared test database a crashed run's cleanup (`DROP OWNED`) would
/// drop `public` itself, so `owning_the_schema_alone_is_seen` tests it on a scratch database.
#[tokio::test]
async fn each_power_alone_is_seen() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (_g, owner) = fresh(&base).await;
    enrol_boss(&owner, &pass("boss")).await;
    // (the grant, with `{p}` for the probe login; the fact it must turn on)
    type Row = (&'static str, fn(&mut PostureFacts));
    let rows: [Row; 18] = [
        ("GRANT SELECT (staff_id) ON vault_member TO {p}", |f| f.reads_vault = true),
        ("GRANT pg_read_all_data TO {p}", |f| f.reads_vault = true),
        ("GRANT INSERT ON event_log TO {p}", |f| f.inserts_event_log = true),
        ("GRANT pg_write_all_data TO {p}", |f| {
            f.inserts_event_log = true;
            f.runs_peer_door = true;
        }),
        // A sibling of the sealed table: its name is judged too, not only `vault_member`'s.
        ("GRANT SELECT ON vault_policy TO {p}", |f| f.reads_vault = true),
        // A later overload of a peer door is judged by its name, not by one signature. Revoked
        // from PUBLIC at once, so a crashed run's leftover is never a window's power.
        (
            "CREATE OR REPLACE FUNCTION public.apply_remote_event(int) RETURNS int \
               LANGUAGE sql AS 'SELECT 1'; \
             REVOKE EXECUTE ON FUNCTION public.apply_remote_event(int) FROM PUBLIC; \
             GRANT EXECUTE ON FUNCTION public.apply_remote_event(int) TO {p}",
            |f| f.runs_peer_door = true,
        ),
        // `setval` on a guess counter resets the vault's back-off: one sequence, then the
        // convenience grant that would hand every window all of them.
        (
            "DO $$ BEGIN EXECUTE (SELECT format('GRANT UPDATE ON SEQUENCE public.%I TO {p}', \
               cairn_vault_sequence_name(attempt_series_id, 'attempts')) \
               FROM vault_member WHERE staff_id = 'boss'); END $$",
            |f| f.runs_peer_door = true,
        ),
        ("GRANT UPDATE ON ALL SEQUENCES IN SCHEMA public TO {p}", |f| f.runs_peer_door = true),
        (
            "GRANT EXECUTE ON FUNCTION cairn_vault_unseal(bytea, text) TO {p}",
            |f| f.runs_peer_door = true,
        ),
        (
            "GRANT EXECUTE ON FUNCTION apply_remote_event(bytea, bytea, bytea, bytea) TO {p}",
            |f| f.runs_peer_door = true,
        ),
        (
            "GRANT EXECUTE ON FUNCTION submit_node_event(bytea) TO {p}",
            |f| f.runs_peer_door = true,
        ),
        // Reading the data files, or writing/executing on the server to the same end, or taking a
        // base backup / streaming the WAL: no grant on `vault_member` needed. The superuser fact.
        ("GRANT pg_read_server_files TO {p}", |f| f.superuser = true),
        ("GRANT pg_write_server_files TO {p}", |f| f.superuser = true),
        ("GRANT pg_execute_server_program TO {p}", |f| f.superuser = true),
        ("ALTER ROLE {p} REPLICATION", |f| f.superuser = true),
        // Planting an object the vault's definers resolve, or replacing one of its functions.
        ("GRANT CREATE ON SCHEMA public TO {p}", |f| f.shapes_schema = true),
        (
            "CREATE FUNCTION public.cairn_probe_owned_fn() RETURNS int LANGUAGE sql AS 'SELECT 1'; \
             ALTER FUNCTION public.cairn_probe_owned_fn() OWNER TO {p}",
            |f| f.shapes_schema = true,
        ),
        // A table the login owns is the owner fact even when it is not one of the node's.
        (
            "CREATE TABLE public.cairn_probe_owned_table (); \
             ALTER TABLE public.cairn_probe_owned_table OWNER TO {p}",
            |f| f.owns_cairn_table = true,
        ),
    ];
    for (grant, set) in rows {
        let grant = grant.replace("{p}", DIRECT_GRANTS_PROBE);
        let facts = facts_of(&owner, &base, DIRECT_GRANTS_PROBE, &format!("{grant};")).await;
        let mut expected = NONE;
        set(&mut expected);
        assert_eq!(facts, expected, "{grant}");
        assert!(over_powered(&facts).is_some(), "{grant}");
    }
    owner
        .batch_execute("DROP FUNCTION public.apply_remote_event(int)")
        .await
        .unwrap();
}

/// A login granted the ownership of `public` on a scratch database (#916 item 8).
const SCHEMA_OWNER_PROBE: &str = "cairn_window_probe_schema_owner";
/// That scratch database. A fixed name, so a crashed run's leftover is dropped before reuse.
const SCHEMA_OWNER_DB: &str = "cairn_posture_schema_owner";

/// #916 item 8: owning the schema `public` ALONE is the `shapes_schema` fact. Owning it lets a
/// login plant or replace what the vault's definers resolve by bare name, whatever was granted.
///
/// Its own database, because the schema's owner is a property of the database: changing it on the
/// shared one is what a crashed run must never leave behind. The schema is loaded there (the check
/// names the node's tables, so it errors on a bare database), and the database is dropped BEFORE
/// asserting, so a failed assertion leaves nothing behind either.
#[tokio::test]
async fn owning_the_schema_alone_is_seen() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    if !base.contains("dbname=") {
        eprintln!("skipped: CAIRN_TEST_PG is not in keyword form");
        return;
    }
    // Serialised (per database) with this file's other tests, which make and drop roles too.
    let admin = db::test_serial_guard(&base).await.unwrap();
    let scratch: String = base
        .split_whitespace()
        .map(|kv| {
            if kv.starts_with("dbname=") {
                format!("dbname={SCHEMA_OWNER_DB}")
            } else {
                kv.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    // One statement per call: a multi-statement batch is one transaction, which `CREATE` and
    // `DROP DATABASE` refuse. A leftover database goes first, because the probe owns its
    // `public`, so the role cannot be dropped before it.
    for sql in [
        format!("DROP DATABASE IF EXISTS {SCHEMA_OWNER_DB} WITH (FORCE)"),
        format!("DROP ROLE IF EXISTS {SCHEMA_OWNER_PROBE}"),
        format!("CREATE DATABASE {SCHEMA_OWNER_DB}"),
        format!("CREATE ROLE {SCHEMA_OWNER_PROBE} LOGIN"),
    ] {
        admin.batch_execute(&sql).await.unwrap();
    }
    let judged = async {
        // The loader expects the extension already made (scripts/run-db-sql-tests.sh does the same).
        db::connect(&scratch)
            .await?
            .batch_execute("CREATE EXTENSION cairn_pgx")
            .await?;
        let owner = db::connect_and_load_schema(&scratch).await?;
        let before = read_posture_of(&owner, SCHEMA_OWNER_PROBE).await?;
        // The new owner is also given CREATE by the schema's ACL, which is a fact of its own:
        // revoked, so only the ownership can turn the fact on.
        owner
            .batch_execute(&format!(
                "ALTER SCHEMA public OWNER TO {SCHEMA_OWNER_PROBE}; \
                 REVOKE CREATE ON SCHEMA public FROM {SCHEMA_OWNER_PROBE}"
            ))
            .await?;
        let can_create: bool = owner
            .query_one(
                "SELECT has_schema_privilege($1::text::name, 'public', 'CREATE')",
                &[&SCHEMA_OWNER_PROBE],
            )
            .await?
            .get(0);
        anyhow::ensure!(!can_create, "the owner kept CREATE on public");
        let after = read_posture_of(&owner, SCHEMA_OWNER_PROBE).await?;
        anyhow::Ok((before, after))
    }
    .await;
    for sql in [
        format!("DROP DATABASE {SCHEMA_OWNER_DB} WITH (FORCE)"),
        format!("DROP ROLE {SCHEMA_OWNER_PROBE}"),
    ] {
        admin.batch_execute(&sql).await.unwrap();
    }
    let (before, after) = judged.unwrap();
    assert_eq!(before, NONE, "a bare login has none of the powers");
    assert_eq!(
        after,
        PostureFacts {
            shapes_schema: true,
            ..NONE
        }
    );
    assert!(over_powered(&after).is_some());
}

/// #915 — the check's named routes cannot fall behind the schema. ADR-0084 judges fixed names
/// ([`DOORS_A_WINDOW_MAY_NOT_RUN`], [`TABLES_A_WINDOW_MAY_NOT_READ`]); this test reads from the
/// catalogs every route a window may not take and fails, naming each one, when the check does
/// not see it:
///
/// - every `SECURITY DEFINER` or C function in `public` that `cairn_window` may not run, trigger
///   functions aside (nobody can call one directly), and so are another extension's (a developer's
///   cluster may carry `pg_stat_statements` in `public`; only `cairn_pgx` is the node's);
/// - every table or view in `public` of which `cairn_window` may read no column.
///
/// "Sees it" is behaviour, not a name match: a probe login holding `cairn_window` plus that ONE
/// object must be judged over-powered by exactly the matching fact. Then every listed name must
/// exist, because a door name that matches nothing in `pg_proc` would be a silent "no".
/// The fix for a failure is to add the name to the list in `src/conn_posture.rs`, unless the new
/// object should in fact be granted to the window. Taking a name out of a list needs the window
/// floor raised too (see the list's doc).
#[tokio::test]
async fn every_door_and_table_a_window_may_not_reach_is_judged() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (_g, owner) = fresh(&base).await;
    let doors = names(
        &owner,
        "SELECT p.oid::regprocedure::text FROM pg_proc p \
           JOIN pg_namespace n ON n.oid = p.pronamespace \
           JOIN pg_language l ON l.oid = p.prolang \
          WHERE n.nspname = 'public' AND (p.prosecdef OR l.lanname = 'c') \
            AND p.prorettype NOT IN ('trigger'::regtype, 'event_trigger'::regtype) \
            AND NOT has_function_privilege('cairn_window', p.oid, 'EXECUTE') \
            AND NOT EXISTS (SELECT 1 FROM pg_depend d JOIN pg_extension e ON e.oid = d.refobjid \
                             WHERE d.classid = 'pg_proc'::regclass AND d.objid = p.oid \
                               AND d.deptype = 'e' AND e.extname <> 'cairn_pgx') \
          ORDER BY 1",
    )
    .await;
    let tables = names(
        &owner,
        "SELECT c.oid::regclass::text FROM pg_class c \
           JOIN pg_namespace n ON n.oid = c.relnamespace \
          WHERE n.nspname = 'public' AND c.relkind IN ('r', 'p', 'v', 'm', 'f') \
            AND NOT has_any_column_privilege('cairn_window', c.oid, 'SELECT') \
          ORDER BY 1",
    )
    .await;
    // The catalog reads are not vacuous: they find routes the check has always judged.
    assert!(
        doors.iter().any(|d| d.starts_with("apply_remote_event(")),
        "{doors:?}"
    );
    assert!(tables.iter().any(|t| t == "vault_member"), "{tables:?}");

    throwaway_login(&owner, &base, ROUTES_PROBE, "").await;
    let mut unjudged = Vec::new();
    // (the privilege granted and then revoked again, the fact it must turn on)
    type Probe = (String, fn(&mut PostureFacts));
    let probes = doors
        .iter()
        .map(|d| -> Probe {
            (format!("EXECUTE ON FUNCTION {d}"), |f| {
                f.runs_peer_door = true
            })
        })
        .chain(
            tables
                .iter()
                .map(|t| -> Probe { (format!("SELECT ON {t}"), |f| f.reads_vault = true) }),
        );
    for (what, set) in probes {
        owner
            .batch_execute(&format!("GRANT {what} TO {ROUTES_PROBE}"))
            .await
            .unwrap();
        let facts = read_posture_of(&owner, ROUTES_PROBE).await.unwrap();
        owner
            .batch_execute(&format!("REVOKE {what} FROM {ROUTES_PROBE}"))
            .await
            .unwrap();
        let mut expected = NONE;
        set(&mut expected);
        if facts != expected {
            unjudged.push(what);
        }
    }
    drop_login(&owner, ROUTES_PROBE).await;

    // The other direction: every listed name is one of the routes found above. A door name that
    // matches nothing would be judged a silent "no" for ever.
    let stale: Vec<&str> = DOORS_A_WINDOW_MAY_NOT_RUN
        .iter()
        .filter(|d| !doors.iter().any(|x| x.split('(').next() == Some(**d)))
        .chain(
            TABLES_A_WINDOW_MAY_NOT_READ
                .iter()
                .filter(|t| !tables.iter().any(|x| x == **t)),
        )
        .copied()
        .collect();
    assert!(
        unjudged.is_empty() && stale.is_empty(),
        "the over-power check does not see these routes (add each name to \
         DOORS_A_WINDOW_MAY_NOT_RUN or TABLES_A_WINDOW_MAY_NOT_READ in src/conn_posture.rs): \
         {unjudged:#?}\nand it lists these, which are not such routes (absent from the schema, \
         or not a definer/C function or table the window lacks): {stale:?}"
    );
}

/// #915 — the terminal service is granted some listed routes on purpose (its registration queue,
/// its gateway's doors), so re-provisioning its own login judges it with `read_posture_beyond`,
/// which excuses what the group holds. It excuses nothing else: a grant the group lacks still
/// counts. Judged plainly, as a window would be at launch, the service login is over-powered.
#[tokio::test]
async fn only_the_groups_own_routes_are_excused() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (_g, owner) = fresh(&base).await;
    let service = format!("GRANT cairn_terminal_service TO {SERVICE_PROBE};");
    throwaway_login(&owner, &base, SERVICE_PROBE, &service).await;
    let group = "cairn_terminal_service";

    let plain = read_posture_of(&owner, SERVICE_PROBE).await.unwrap();
    let beyond = read_posture_beyond(&owner, SERVICE_PROBE, group)
        .await
        .unwrap();
    // A table and a door the group lacks: each still counts.
    owner
        .batch_execute(&format!(
            "GRANT SELECT (staff_id) ON vault_member TO {SERVICE_PROBE}; \
             GRANT EXECUTE ON FUNCTION cairn_vault_unseal(bytea, text) TO {SERVICE_PROBE}"
        ))
        .await
        .unwrap();
    let extra = read_posture_beyond(&owner, SERVICE_PROBE, group)
        .await
        .unwrap();
    // Dropped before any assert, so a failure leaves no login in the shared cluster.
    drop_login(&owner, SERVICE_PROBE).await;

    assert!(over_powered(&plain).is_some(), "{plain:?}");
    assert_eq!(beyond, NONE);
    assert_eq!(
        extra,
        PostureFacts {
            reads_vault: true,
            runs_peer_door: true,
            ..NONE
        }
    );
}

/// The first column of every row `sql` returns, as text.
async fn names(owner: &Client, sql: &str) -> Vec<String> {
    let rows = owner.query(sql, &[]).await.unwrap();
    rows.iter().map(|r| r.get(0)).collect()
}

/// Focus 3 and focus 1 on one login. A MEMBER of the owner role is not itself a superuser and
/// owns nothing by `relowner`, so a check of the login's own row alone would miss it; judging
/// the roles it is a member of catches it. Then the operator
/// revokes the membership while the window's connection stays open (#807), and the SAME client's
/// next release is judged again: it reaches the vault (no one is enrolled, so `Unknown`).
#[tokio::test]
async fn a_member_of_the_owner_role_is_refused_until_the_membership_is_revoked() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (_g, owner) = fresh(&base).await;
    // `current_user` on the owner connection is the role that owns every `public` table.
    let grant_owner = format!(
        "DO $$ BEGIN EXECUTE format('GRANT %I TO {OWNER_MEMBER_PROBE}', current_user); END $$;"
    );
    let login = throwaway_login(&owner, &base, OWNER_MEMBER_PROBE, &grant_owner).await;
    let conn = db::connect(&login).await.unwrap();

    let facts = read_posture(&conn).await.unwrap();
    let own_rolsuper: bool = conn
        .query_one(
            "SELECT rolsuper FROM pg_roles WHERE rolname = current_user",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert!(
        !own_rolsuper,
        "membership must not make the login itself rolsuper"
    );
    assert!(facts.owns_cairn_table, "{facts:?}");
    let first = release_for_act(&conn, "nobody", &pass("x"), Purpose::Clinical)
        .await
        .unwrap();
    assert!(matches!(first, Release::OverPowered { .. }), "{first:?}");

    owner
        .batch_execute(&format!(
            "DO $$ BEGIN EXECUTE format('REVOKE %I FROM {OWNER_MEMBER_PROBE}', current_user); END $$;"
        ))
        .await
        .unwrap();
    let second = release_for_act(&conn, "nobody", &pass("x"), Purpose::Clinical)
        .await
        .unwrap();
    drop(conn);
    drop_login(&owner, OWNER_MEMBER_PROBE).await;
    assert!(matches!(second, Release::Unknown), "{second:?}");
}

/// Focus 4: the refusal comes before the vault is asked, so a WRONG passphrase over the owner's
/// connection leaves the attempt sequences exactly as they were. The same wrong guess over the
/// window's login IS counted, which proves the measurement can see a guess at all.
#[tokio::test]
async fn a_wrong_passphrase_over_an_over_powered_connection_is_never_counted() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (_g, owner) = fresh(&base).await;
    let right = pass("boss");
    enrol_boss(&owner, &right).await;
    let before = attempts(&owner, "boss").await;

    let refused = release_for_act(&owner, "boss", &pass("wrong"), Purpose::Enrol)
        .await
        .unwrap();
    assert!(
        matches!(refused, Release::OverPowered { .. }),
        "{refused:?}"
    );
    assert_eq!(
        attempts(&owner, "boss").await,
        before,
        "a refused guess was counted"
    );

    let window = db::connect(&window_login(&owner, &base).await)
        .await
        .unwrap();
    let counted = release_for_act(&window, "boss", &pass("wrong"), Purpose::Enrol)
        .await
        .unwrap();
    assert!(matches!(counted, Release::Wrong { .. }), "{counted:?}");
    assert_eq!(attempts(&owner, "boss").await.0, before.0 + 1);
}

/// A connection string can change the CURRENT role without changing the login:
/// `options='-c role=cairn_window'` starts the owner's session already `SET ROLE cairn_window`,
/// so a judgement of `current_user` would read the window's empty powers and release a key over
/// a session that `SET ROLE NONE` turns straight back into the owner. The posture is therefore
/// judged on `session_user`, the authenticated login, which no startup option can change.
#[tokio::test]
async fn a_startup_role_option_does_not_hide_the_owner_login() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (_g, _owner) = fresh(&base).await;
    let disguised = db::connect(&format!("{base} options='-c role=cairn_window'"))
        .await
        .unwrap();
    let current: String = disguised
        .query_one("SELECT current_user::text", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(current, "cairn_window", "the startup option took effect");

    let facts = read_posture(&disguised).await.unwrap();
    assert!(over_powered(&facts).is_some(), "{facts:?}");
    let refused = release_for_act(&disguised, "nobody", &pass("x"), Purpose::Clinical)
        .await
        .unwrap();
    assert!(
        matches!(refused, Release::OverPowered { .. }),
        "{refused:?}"
    );
}

/// The other half of the `session_user` argument: a startup `session_authorization` cannot make
/// the owner's login authenticate as someone else. The server sets that parameter itself from the
/// authenticated login, at a priority a client's startup options cannot outrank.
#[tokio::test]
async fn a_startup_session_authorization_does_not_change_the_login() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (_g, owner) = fresh(&base).await;
    let me: String = owner
        .query_one("SELECT session_user::text", &[])
        .await
        .unwrap()
        .get(0);
    let disguised = db::connect(&format!(
        "{base} options='-c session_authorization=cairn_window'"
    ))
    .await
    .unwrap();
    let login: String = disguised
        .query_one("SELECT session_user::text", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(login, me, "the startup option was ignored");
    let refused = release_for_act(&disguised, "nobody", &pass("x"), Purpose::Clinical)
        .await
        .unwrap();
    assert!(
        matches!(refused, Release::OverPowered { .. }),
        "{refused:?}"
    );
}
