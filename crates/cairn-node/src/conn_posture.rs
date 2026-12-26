//! Is this database connection safe to carry passphrases and signing keys?
//!
//! The vault's console verbs and the reference window both send secrets (a passphrase, a released
//! signing seed) over the node's database connection. Over a Unix socket or loopback that never
//! leaves the machine; over a wire it would travel in clear text. This module answers the question
//! from the connection string alone, before anything connects.
//!
//! It also answers a second question, once connected: does this login have MORE power than a
//! window may have (#898)? The vault's protections (counted guesses, purpose checks) hold only
//! against a connection that cannot read the sealed keys or write around the floor itself, so a
//! release over such a connection is refused before any passphrase is sent ([`over_powered`]).
//!
//! And a third, for the terminal service's start: was this database prepared for exactly this
//! build ([`schema_verdict`])? Its login cannot load the schema itself. (The window instead
//! accepts any generation at or above the database's floor, `crate::window_floor`.)
use crate::db::{
    embedded_schema_hash, embedded_schema_version, replay_can_be_skipped, SchemaStamp, LOADER_BUILD,
};
use crate::db_diagnosis::LocalDbFault;
use anyhow::{anyhow, bail};
use std::net::{IpAddr, ToSocketAddrs};
use tokio_postgres::config::Host;
use tokio_postgres::{Client, Config};

/// Pure: there is at least one address, and every one is loopback.
pub(crate) fn all_loopback(addrs: impl IntoIterator<Item = IpAddr>) -> bool {
    let mut any = false;
    for ip in addrs {
        if !ip.is_loopback() {
            return false;
        }
        any = true;
    }
    any
}

/// True when `host` names this machine: a loopback IP literal, or `localhost` (any case) when
/// every address it resolves to is loopback. tokio-postgres resolves `localhost` like any other
/// name (through the hosts file), so the name alone is not proof; whoever can rewrite that file
/// is root already, but the check costs one lookup. The port is irrelevant to the lookup.
fn is_local_host(host: &str) -> bool {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return ip.is_loopback();
    }
    host.eq_ignore_ascii_case("localhost")
        && (host, 0)
            .to_socket_addrs()
            .is_ok_and(|addrs| all_loopback(addrs.map(|a| a.ip())))
}

/// Pure: what kind of failure tokio-postgres's connection-string parser reported, in words that
/// quote none of the input. Two of its messages quote it: an unknown option's name, and the
/// character met where `=` was expected. In a mistyped string (`password secret`, a stray space
/// inside a password) either can be a piece of the password, so those two lose their quote. The
/// rest name only fixed text (`InvalidValue` takes a `&'static str` option name).
fn parse_failure_kind(msg: &str) -> &str {
    const SAFE: [&str; 3] = [
        "unexpected EOF",
        "unterminated quoted connection parameter value",
        "unterminated parameter",
    ];
    if SAFE.contains(&msg) || msg.starts_with("invalid value for option `") {
        msg
    } else if msg.starts_with("unknown option") {
        "an unknown option"
    } else if msg.starts_with("unexpected character") {
        "an unexpected character"
    } else {
        "the reason is not shown, as it could quote the string"
    }
}

/// Refuse a connection string that reaches a database on another machine.
///
/// A `hostaddr` is what is actually dialled, so when present it wins over `host`. A Unix-socket
/// path is local. No host at all names nothing to dial (tokio-postgres then refuses to connect),
/// so it is not refused here. The error names the offending host but
/// never the connection string, which can carry a password.
pub fn require_local(conn: &str) -> anyhow::Result<()> {
    // The parser's message (its error's source) can quote the input: keep only its kind.
    let cfg: Config = conn.parse().map_err(|e: tokio_postgres::Error| {
        let msg = std::error::Error::source(&e).map(|s| s.to_string());
        anyhow!(
            "the connection string could not be parsed ({})",
            parse_failure_kind(msg.as_deref().unwrap_or(""))
        )
    })?;
    let addrs: Vec<String> = cfg.get_hostaddrs().iter().map(|a| a.to_string()).collect();
    let hosts: Vec<String> = if addrs.is_empty() {
        cfg.get_hosts()
            .iter()
            .filter_map(|h| match h {
                Host::Tcp(name) => Some(name.clone()),
                // `Host::Unix` exists only on unix targets; any other variant is not a wire.
                #[allow(unreachable_patterns)]
                _ => None,
            })
            .collect()
    } else {
        addrs
    };
    if let Some(remote) = hosts.iter().find(|h| !is_local_host(h)) {
        let remote = if remote.eq_ignore_ascii_case("localhost") {
            format!("{remote}, which this machine does not resolve to loopback addresses only")
        } else {
            remote.clone()
        };
        bail!(
            "the node's database is on another machine ({remote}), and this connection would carry \
             passphrases and signing keys in clear text. Run this on the node's own machine (a Unix \
             socket or localhost)."
        );
    }
    Ok(())
}

/// What a connection's login can do that a window must not. Read by [`read_posture`], judged by
/// [`over_powered`]; split so the judgement is a pure function tested without a database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PostureFacts {
    /// The login is, or is a member of, a database superuser: every check below is moot for it.
    /// Powers that reach the sealed keys outside every grant count here too: `REPLICATION` (a
    /// base backup or the WAL carries `vault_member`'s rows) and membership of
    /// `pg_read_server_files`, `pg_write_server_files` or `pg_execute_server_program` (read the
    /// data files, or get a superuser to run code that does).
    pub superuser: bool,
    /// The login owns, or is a member of the role that owns, a relation in `public` (any one,
    /// not only the node's: the owner of the node's tables is the usual case). That owner can
    /// read the vault and disable its triggers, whatever was granted.
    pub owns_cairn_table: bool,
    /// The login can shape the schema the vault's doors resolve names in: it owns `public`
    /// (in PG15+ the database owner does, through `pg_database_owner`), may `CREATE` in it, or
    /// owns a function in it. Every vault door is `SECURITY DEFINER` with `search_path = public,
    /// pg_temp` and calls helpers by bare name, so a planted or replaced function runs with the
    /// owner's power over `vault_member` (db/061).
    pub shapes_schema: bool,
    /// The login can `SELECT` (any column) from `vault_member`, the sealed keys themselves, or
    /// from any other table in [`TABLES_A_WINDOW_MAY_NOT_READ`].
    pub reads_vault: bool,
    /// The login can `INSERT` into `event_log` (any column): writes around the validated doors.
    pub inserts_event_log: bool,
    /// The login can run a door a window is not granted: any overload of a function named in
    /// [`DOORS_A_WINDOW_MAY_NOT_RUN`] (a peer's admission door such as `apply_remote_event`, the
    /// `cairn_vault_unseal` primitive that skips the vault's count, an owner-only vault or console
    /// door). Or it can `UPDATE` (so `setval`) one of the sequences tied to `vault_member`, the
    /// per-member guess counters (db/061): resetting one also skips the vault's count.
    pub runs_peer_door: bool,
}

/// Every function in `public` that is `SECURITY DEFINER` (or C, like `cairn_vault_unseal`) and
/// that `cairn_window` may not run, by name: a login that may run any overload of one has more
/// power than a window. Invoker-rights functions are not listed, because they give a caller no
/// power beyond its own grants; trigger functions neither, because nobody can call them directly.
///
/// The routes are named, not discovered (ADR-0084): a list judged against fixed names, not
/// against whatever `cairn_window` happens to be granted on the day, which would bless a
/// mistaken grant to the window itself. What keeps the names from falling behind the schema is
/// the guard `every_door_and_table_a_window_may_not_reach_is_judged` in
/// `tests/conn_posture_db.rs`: it reads the real set from the catalogs and fails naming each
/// one missing here. A new door that a window must not run is added here, in the same change.
///
/// Taking a name OUT of either list (because a later migration grants it to the window), or
/// giving a listed door a new overload the window may run, also needs the window floor raised
/// (db/085) in the same change. An older window build still allowed in has the old list compiled
/// in, so it would judge its own login over-powered and refuse every signature.
pub const DOORS_A_WINDOW_MAY_NOT_RUN: &[&str] = &[
    // The peer's admission and restore doors (cairn_node).
    "apply_remote_event",
    "apply_remote_node_event",
    "submit_node_event",
    "restore_node_event",
    "restore_actor_registry",
    "checkpoint_sync_cursor",
    "cairn_quarantine_event",
    "cairn_register_unwrap_key",
    "cairn_readjudicate_deferred",
    "cairn_execute_shred",
    // The vault: the unseal primitive and the owner-only doors.
    "cairn_vault_unseal",
    "cairn_vault_bootstrap",
    "cairn_vault_bootstrap_rekey",
    "cairn_vault_bootstrap_repudiate",
    "cairn_vault_set_terminal_phc",
    "cairn_vault_set_unconfirmed_expiry",
    // The console's policy doors.
    "cairn_countersigner_console_set",
    "cairn_supervision_console_act",
    "cairn_medication_set_warning_threshold",
    "cairn_note_set_quarantine",
    // The terminal service's and its gateway's doors (db/083, db/084).
    "cairn_note_draft_commit_failed",
    "cairn_registration_claim",
    "cairn_registration_claim_marked",
    "cairn_registration_purge",
    "cairn_registration_settle",
    "cairn_registration_take_turn",
    "cairn_terminal_admit",
    "cairn_terminal_attempt",
    "cairn_terminal_fingerprint",
    "cairn_terminal_lock_one",
    "cairn_terminal_revoke",
    // Helpers the doors above call, never granted to a window.
    "cairn_drug_moiety_matches",
    "cairn_drug_names_available",
    "cairn_med_draft_gate",
];

/// Every table or view in `public` of which `cairn_window` may read no column, by name: a login
/// that may read any column of one has more power than a window. Kept complete by the same guard
/// as [`DOORS_A_WINDOW_MAY_NOT_RUN`], and under its window-floor rule. Not judged: a table the
/// window may read SOME columns of (`node_unwrap_key`, `actor_event`, `name_repudiation`), where
/// a grant of a further column would pass unseen.
pub const TABLES_A_WINDOW_MAY_NOT_READ: &[&str] = &[
    // The vault (db/061): the sealed keys and their siblings.
    "vault_member",
    "vault_attempt",
    "vault_terminal",
    "vault_policy",
    // Everything else, alphabetical: the body keys, the node's sync and trust state, the
    // terminal service's queues, drafts and the doors' own bookkeeping.
    "blob_chunk",
    "blob_store",
    "cairn_event_twin_check",
    "cairn_projection_apply",
    "contributor_role",
    "erasure_shred_log",
    "event_attestation_unvouched",
    "event_custody_surviving",
    "event_deferred",
    "event_dek",
    "event_reattribution",
    "event_type_class",
    "hlc_collision_log",
    "hlc_state",
    "john_doe_local_ordinal",
    "medication_draft_from",
    "medication_draft_line",
    "medication_draft_line_deleted",
    "medication_restore_pending",
    "medication_warning_policy",
    "node_current",
    "node_event",
    "node_event_quarantine",
    "node_lineage",
    "note_draft",
    "note_draft_commit_failure",
    "note_draft_part",
    "note_draft_revision",
    "note_draft_spent",
    "note_policy",
    "reattribution_countersign",
    "reattribution_withdrawal",
    "recall_overlay",
    "registration_request",
    "registration_turn",
    "release_artifact",
    "release_bundle",
    "release_incident",
    "release_root",
    "reproject_log",
    "sync_cursor",
    "sync_quarantine",
    "sync_state",
    "terminal_gateway",
    "terminal_trust",
    "trust_peer",
];

/// Pure: the first reason this connection has more power than a window may have, in plain words,
/// or `None` when it has none of them. The order is the order of [`PostureFacts`]' fields.
pub fn over_powered(f: &PostureFacts) -> Option<&'static str> {
    [
        (
            f.superuser,
            "the login is a database superuser, or can read the server's files or WAL.",
        ),
        (
            f.owns_cairn_table,
            "the login owns tables in the node's schema, or is a member of the role that does.",
        ),
        (
            f.shapes_schema,
            "the login can create or replace objects in the node's schema.",
        ),
        (
            f.reads_vault,
            "the login can read the vault's sealed keys, or another table a window may not read.",
        ),
        (
            f.inserts_event_log,
            "the login can write the event log directly, around the floor.",
        ),
        (
            f.runs_peer_door,
            "the login can run a door a window is not granted (a peer's admission door, an \
             owner-only vault door, the unseal primitive) or reset the vault's guess count.",
        ),
    ]
    .into_iter()
    .find_map(|(has, why)| has.then_some(why))
}

/// Read this connection's [`PostureFacts`] as its own login (`session_user`): the login's name,
/// then every fact in one query ([`read_posture_of`]).
///
/// `session_user`, not `current_user`: the current role is whatever the session last `SET ROLE`
/// to, and a connection string can start it there (`options='-c role=cairn_window'`, or an
/// `ALTER ROLE … SET role`), so the owner's login could present the window's empty powers and
/// `SET ROLE NONE` back after the key is released. `session_user` is the login that authenticated;
/// a startup `-c session_authorization=` is ignored by the server. Every role the login could
/// `SET ROLE` into is already in its MEMBER set below, and a superuser is caught by `rolsuper`.
///
/// Every fact is judged over EVERY role the login is a member of, itself included
/// (`pg_has_role(…, 'MEMBER')`), not over the login's own privileges alone. A member can take a
/// role's whole power with `SET ROLE` even when the grant passes nothing on (`WITH INHERIT
/// FALSE`; PG16+ keeps the SET option by default), so a member of the owner role, of a superuser
/// or of `cairn_node` is as over-powered as that role. The tables are given as `public.`-qualified
/// text, so a missing one is an error (no key released), never a silent "no", and no
/// `search_path` can point a check at a decoy. The doors are matched by name in `public` over
/// `pg_proc`, so every overload counts; a listed name that matches nothing would be a silent
/// "no", which is why the guard test also fails on a name the schema does not have. (The login is
/// always a member of itself, so the set is never empty; were it empty, `coalesce(…, true)` would
/// refuse rather than pass.)
pub async fn read_posture(db: &Client) -> anyhow::Result<PostureFacts> {
    let me: String = db
        .query_one("SELECT session_user::text", &[])
        .await
        .map_err(|e| LocalDbFault::new("reading this connection's login", e))?
        .get(0);
    read_posture_of(db, &me).await
}

/// The same [`PostureFacts`] for a NAMED role, read from any connection that can see the catalogs.
/// The terminal gateway judges a window's login with it. [`read_posture`] calls this, so the two
/// share one query and cannot drift.
pub async fn read_posture_of(db: &Client, role: &str) -> anyhow::Result<PostureFacts> {
    read_facts(db, role, None).await
}

/// [`read_posture_of`], except that a listed door or table the group role `group` itself may use
/// is not held against `role`. `provision-window-role` and its terminal-service twin use it to
/// refuse reusing an existing role that has more than a login of `group`: the terminal service is
/// granted some of the listed routes on purpose (its registration queue, its gateway's doors), so
/// its own login must not be refused for holding them. Never used to judge a window at launch:
/// there the routes are judged whatever the window's group was granted.
pub async fn read_posture_beyond(
    db: &Client,
    role: &str,
    group: &str,
) -> anyhow::Result<PostureFacts> {
    read_facts(db, role, Some(group)).await
}

/// The one query behind [`read_posture_of`] and [`read_posture_beyond`]. `excused_by`, when set,
/// names a role whose own grants on the listed doors and tables are not counted.
async fn read_facts(
    db: &Client,
    role: &str,
    excused_by: Option<&str>,
) -> anyhow::Result<PostureFacts> {
    // The sequence test sits in a CASE because `vault_member`'s toast table depends on it too,
    // and the planner may call `has_sequence_privilege` (which errors on a non-sequence) before
    // it applies a plain `relkind = 'S'` filter.
    let row = db
        .query_one(
            "SELECT coalesce(bool_or(r.rolsuper OR r.rolreplication OR r.rolname IN ( \
                        'pg_read_server_files', 'pg_write_server_files', \
                        'pg_execute_server_program')), true), \
                    coalesce(bool_or(EXISTS ( \
                        SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
                         WHERE n.nspname = 'public' AND c.relowner = r.oid)), true), \
                    coalesce(bool_or(has_schema_privilege(r.oid, 'public', 'CREATE') \
                        OR EXISTS (SELECT 1 FROM pg_namespace n \
                                    WHERE n.nspname = 'public' AND n.nspowner = r.oid) \
                        OR EXISTS (SELECT 1 FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace \
                                    WHERE n.nspname = 'public' AND p.proowner = r.oid)), true), \
                    coalesce(bool_or(EXISTS (SELECT 1 FROM unnest($2::text[]) t \
                        WHERE has_any_column_privilege(r.oid, 'public.' || t, 'SELECT') \
                          AND ($4::text IS NULL \
                               OR NOT has_any_column_privilege($4::text::name, 'public.' || t, 'SELECT')))), true), \
                    coalesce(bool_or(has_any_column_privilege(r.oid, 'public.event_log', 'INSERT')), true), \
                    coalesce(bool_or( \
                        EXISTS (SELECT 1 FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace \
                                 WHERE n.nspname = 'public' AND p.proname::text = ANY($3::text[]) \
                                   AND has_function_privilege(r.oid, p.oid, 'EXECUTE') \
                                   AND ($4::text IS NULL \
                                        OR NOT has_function_privilege($4::text::name, p.oid, 'EXECUTE'))) \
                        OR EXISTS (SELECT 1 FROM pg_depend d JOIN pg_class s ON s.oid = d.objid \
                                    WHERE d.classid = 'pg_class'::regclass \
                                      AND d.refclassid = 'pg_class'::regclass \
                                      AND d.refobjid = 'public.vault_member'::regclass \
                                      AND CASE WHEN s.relkind = 'S' \
                                          THEN has_sequence_privilege(r.oid, s.oid, 'UPDATE') END)), true) \
               FROM pg_roles r WHERE pg_has_role($1::text::name, r.oid, 'MEMBER')",
            &[
                &role,
                &TABLES_A_WINDOW_MAY_NOT_READ,
                &DOORS_A_WINDOW_MAY_NOT_RUN,
                &excused_by,
            ],
        )
        .await
        // A `LocalDbFault`, not `anyhow!`: the window classifies a failed release by the
        // SQLSTATE in the chain (`cairn_gui_live::data_error_from`), which `anyhow!` would empty.
        .map_err(|e| LocalDbFault::new("reading what this role may do", e))?;
    Ok(PostureFacts {
        superuser: row.get(0),
        owns_cairn_table: row.get(1),
        shapes_schema: row.get(2),
        reads_vault: row.get(3),
        inserts_event_log: row.get(4),
        runs_peer_door: row.get(5),
    })
}

/// May a process that cannot replay DDL start against this database's schema stamp? **Pure.**
///
/// Its login cannot replay DDL (db/062), so it never loads the schema; it only checks that the
/// owner's install/upgrade step left a stamp for exactly this build. `Ok` iff the loader's own skip
/// test would pass. A database newer than this process is told apart from one not yet prepared,
/// because the remedies differ (install a newer build vs. run the owner step). `who` is what it is
/// called in the refusal ("terminal service"), `verb` the owner step that prepares the database.
pub fn schema_verdict(stamp: Option<&SchemaStamp>, who: &str, verb: &str) -> Result<(), String> {
    let ours = embedded_schema_version();
    if replay_can_be_skipped(stamp, ours, LOADER_BUILD, &embedded_schema_hash()) {
        return Ok(());
    }
    match stamp {
        Some(s) if s.version > ours => Err(format!(
            "This {who} is older than the node's database (generation {} against {ours}). \
             Install the {who} that matches the node.",
            s.version
        )),
        // Same generation, different build (hash or loader): any other cairn-node would stamp
        // its own build again, so only the one built with this window can satisfy it.
        Some(s) if s.version == ours => Err(different_build_message(ours, who, verb)),
        _ => Err(not_prepared_message(
            stamp.map(|s| s.version),
            ours,
            who,
            verb,
        )),
    }
}

/// The refusal for a database stamped by another build at this generation. Shared with
/// [`crate::window_floor::window_verdict`] so the two cannot drift.
pub(crate) fn different_build_message(ours: i32, who: &str, verb: &str) -> String {
    format!(
        "The node's database was prepared by a different build (generation {ours}, but not \
         this {who}'s build). At the node, run {verb} with the cairn-node \
         built with this {who} and the owner's connection, then start this {who} again."
    )
}

/// The refusal for a database with no stamp, or one older than this process.
pub(crate) fn not_prepared_message(db: Option<i32>, ours: i32, who: &str, verb: &str) -> String {
    let db = db.map_or("none".to_string(), |v| v.to_string());
    format!(
        "The node's database has not been prepared for this {who} (generation {db} \
         against {ours}). At the node, run cairn-node {verb} with the \
         owner's connection, then start this {who} again."
    )
}

#[cfg(test)]
#[path = "conn_posture_tests.rs"]
mod tests;
