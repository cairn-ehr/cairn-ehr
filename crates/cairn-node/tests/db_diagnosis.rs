//! #467 — a database failure in `cairn-node` must name itself.
//!
//! The pure half of the renderer (`compose_db_diagnosis`) is unit-tested inside
//! `src/db_diagnosis.rs` with no database, because a `tokio_postgres::DbError` cannot be
//! constructed by hand. What CANNOT be tested there is the half that matters most: that
//! the three fields are actually pulled off a real server error, and that the schema
//! loader's own wrapping carries them through. Both need a live PostgreSQL, so they live
//! here.
//!
//! The acceptance criterion of #467 is a sentence about a MESSAGE:
//!
//! > A schema-load failure names the migration, the SQLSTATE **and** the server's message
//! > + DETAIL.
//!
//! …so the second test drives the loader's real per-migration door (`db::load_migration`)
//! with a body that is guaranteed to fail, and reads the text a human would have seen.
//!
//! The last two need no database at all and are therefore NOT gated: the arm that renders
//! a failure with no `DbError` to read (a refused socket) needs only a port nothing
//! listens on, and it is the arm the PR #472 review found had regressed — the DB-gated
//! tests below reach `connect` only through `3D000`, which is a server ANSWERING.

use cairn_node::db;
use cairn_node::db_diagnosis::legible_db_error;

fn cs() -> Option<String> {
    std::env::var("CAIRN_TEST_PG").ok()
}

/// A password-shaped canary, DERIVED at runtime — house rule 6.
///
/// Every test below asserts this string is ABSENT from some rendering, so it has to look
/// like a real secret. Writing it as a literal beside a `password=` key is exactly the
/// shape CodeQL's hard-coded-credential queries flag, which blocks the scan until a human
/// dismisses it (issue #146). Deriving keeps the fixture deterministic while presenting no
/// literal to the scanner, and it keeps the query live for production code.
///
/// 16 distinct letters, long and odd enough that it cannot collide with any word the
/// server, `tokio_postgres` or `anyhow` might independently produce.
fn derived_secret() -> String {
    (0..16u8)
        .map(|i| char::from(b'a' + (i.wrapping_mul(7) % 26)))
        .collect()
}

/// The extraction arm: message, SQLSTATE and DETAIL all come off a real server error.
///
/// The mutation this pins is the one the whole issue is about — `e.to_string()` in place
/// of the helper — which renders every one of these as the literal `"db error"`. The
/// statement is a bare `RAISE … USING DETAIL`, which is the exact shape this project's
/// own in-DB doors take when they refuse something (issue #109 puts the reason in DETAIL).
#[tokio::test]
async fn a_server_error_carries_message_sqlstate_and_detail() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    // No schema load and no TRUNCATE: this test touches nothing, so it needs neither the
    // serial guard nor a loaded database — a bare connection is the whole fixture.
    let c = db::connect(&base).await.unwrap();

    let e = c
        .batch_execute(
            "DO $$ BEGIN RAISE EXCEPTION 'submit_event: signer is not enrolled'
                        USING DETAIL = 'cairn_verify_error: unknown key'; END $$;",
        )
        .await
        .expect_err("a bare RAISE always fails");
    let text = legible_db_error(&e);

    assert_ne!(text, "db error", "the entire point of #467: {text}");
    assert!(
        text.contains("signer is not enrolled"),
        "the server's own message must survive: {text}"
    );
    assert!(
        text.contains("[P0001]"),
        "…and the SQLSTATE, which is the part an operator can search for: {text}"
    );
    assert!(
        text.contains("cairn_verify_error: unknown key"),
        "…and the DETAIL, which is where this project's doors put the reason: {text}"
    );
}

/// The acceptance criterion itself: a failed migration names the MIGRATION and the cause.
///
/// `load_migration` is the loader's real per-migration door — `connect_and_load_schema`
/// calls exactly this for each embedded body — so the composition under test is the one
/// that produced the undiagnosable CI line, not a re-statement of it. The SQL body is
/// synthetic on purpose: forcing a genuine failure inside a real migration would mean
/// planting a decoy object in a shared test database, which is both destructive and
/// coupled to whichever migration happened to trip over it.
/// #1217 — a database that cannot hold UTF-8 is refused BEFORE any migration is replayed,
/// with the remedy, rather than failing inside `005_submit` with
/// `conversion between UTF8 and SQL_ASCII is not supported`.
///
/// It makes its own throwaway database, because an encoding is fixed at creation: `SQL_ASCII`
/// is what `initdb` gives under a `C` locale, which is how the defect was met. `template0` is
/// required (a template of another encoding cannot be copied), and no extension is installed
/// in it on purpose: the refusal must come first, before anything needs `cairn_pgx`.
#[tokio::test]
async fn a_database_that_is_not_utf8_is_refused_before_any_migration() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    // Keyword-form only, as the connect tests below: swap the database name in place.
    if !base.contains("dbname=") {
        eprintln!("skipped: CAIRN_TEST_PG is not in keyword form");
        return;
    }
    let name = format!("cairn_ascii_{}", std::process::id());
    let ascii: String = base
        .split_whitespace()
        .map(|kv| {
            if kv.starts_with("dbname=") {
                format!("dbname={name}")
            } else {
                kv.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let admin = db::connect(&base).await.unwrap();
    admin
        .batch_execute(&format!(
            // LOCALE_PROVIDER libc: a cluster initialised with ICU refuses SQL_ASCII otherwise.
            "CREATE DATABASE {name} ENCODING 'SQL_ASCII' LOCALE_PROVIDER libc \
             LC_COLLATE 'C' LC_CTYPE 'C' TEMPLATE template0"
        ))
        .await
        .unwrap();

    let outcome = db::connect_and_load_schema(&ascii).await;
    // Drop BEFORE asserting, so a failed assertion does not leave the database behind. The
    // loader's own connection is gone by now: it is dropped with the error it returned.
    let rendered = match outcome {
        Ok(_) => String::from("(the schema loaded)"),
        Err(e) => format!("{e:#}"),
    };
    admin
        .batch_execute(&format!("DROP DATABASE {name} WITH (FORCE)"))
        .await
        .unwrap();

    assert!(
        rendered.contains("SQL_ASCII"),
        "names the encoding found: {rendered}"
    );
    assert!(
        rendered.contains("createdb -E UTF8"),
        "names the remedy: {rendered}"
    );
    assert!(
        !rendered.contains("loading 0"),
        "refused before any migration ran: {rendered}"
    );
}

#[tokio::test]
async fn a_failed_migration_names_the_migration_the_message_and_the_sqlstate() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let c = db::connect(&base).await.unwrap();

    let err = db::load_migration(&c, "031_medication", "SELECT no_such_function_here();")
        .await
        .expect_err("the body cannot succeed");
    let text = format!("{err}");

    assert!(
        text.contains("031_medication"),
        "the migration name is what turns a wall of SQL into a place to look: {text}"
    );
    assert!(
        text.contains("[42883]"),
        "undefined_function, the SQLSTATE that says which KIND of failure this was: {text}"
    );
    assert!(
        text.contains("no_such_function_here"),
        "and the server's message, which names the thing that was missing: {text}"
    );
    // PostgreSQL always attaches a HINT to 42883, and it is the most actionable line it
    // sends. The first version of this module dropped HINT entirely (PR #472 review).
    assert!(
        text.contains("HINT:"),
        "the server's own remedy travels too, labelled so it reads as advice: {text}"
    );
    // The regression that filed the issue, stated as an assertion: the whole rendered
    // line used to be "loading 031_medication: db error", and a re-run was the only
    // diagnostic tool available.
    assert!(
        !text.ends_with("db error"),
        "this is the exact CI line #467 was filed for: {text}"
    );
}

/// The connect door: a failure there must name the server's reason, and must NEVER echo
/// the connection string back — it can carry a password.
#[tokio::test]
async fn a_failed_connect_names_the_reason_and_never_the_connection_string() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    // The ` key=value` append below is keyword-form syntax. A URI-form CAIRN_TEST_PG is a
    // legitimate override (`run-db-gated-tests.sh` says user-supplied strings are honored
    // untouched), and appending to one produces a ConfigParse failure instead of the
    // 3D000 this test is about — which would fail for a reason that is not the code's.
    if base.starts_with("postgres://") || base.starts_with("postgresql://") {
        eprintln!("skipped: CAIRN_TEST_PG is URI-form; this test appends keyword-form options");
        return;
    }
    // A database name nothing will ever create, appended to the working base string so
    // host/port/user stay valid and the server itself answers with 3D000.
    let conn = format!("{base} dbname=cairn_no_such_database_467");
    let err = db::connect(&conn)
        .await
        .expect_err("that database does not exist");
    // `termination_text` is what `main` actually prints (#487), and it ALSO shows a source
    // chain if one were ever attached here.
    let text = cairn_node::db_diagnosis::termination_text(&err);

    assert!(
        text.contains("[3D000]"),
        "invalid_catalog_name — the operator needs to know it is the DATABASE, not the \
         credentials or the network: {text}"
    );
    // #880: the code itself survives too, not only its rendering, so a caller can tell a
    // server that REFUSED (only an operator mends it) from one it could not reach.
    assert_eq!(
        err.downcast_ref::<db::ConnectFailed>()
            .and_then(db::ConnectFailed::sqlstate),
        Some("3D000"),
        "{text}"
    );
    // The database NAME appearing is fine and useful — it is the server's own message.
    // What must never appear is the connection string we were handed.
    assert!(
        !text.contains(&conn),
        "the connection string is never echoed back: {text}"
    );
}

/// The password half of the promise above, made falsifiable (PR #472 review).
///
/// The sibling test asserts `!text.contains("password=")` against a rig whose
/// `CAIRN_TEST_PG` carries no password, so that assertion cannot fail whatever the code
/// does. This one puts a real secret IN the connection string and fails the connect on it,
/// so the assertion has something to catch.
///
/// The secret is DERIVED at runtime, never written as a literal — house rule 6: a literal
/// secret beside a `password=` key is exactly the shape CodeQL flags, and deriving keeps
/// the fixture deterministic while presenting no hard-coded value to the scanner.
#[tokio::test]
async fn a_failed_connect_never_echoes_the_password_it_was_given() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    if base.starts_with("postgres://") || base.starts_with("postgresql://") {
        eprintln!("skipped: CAIRN_TEST_PG is URI-form; this test appends keyword-form options");
        return;
    }
    let secret = derived_secret();
    // A user that does not exist forces authentication to fail while the password we
    // supplied is in play — the server answers, so this is a DbError, not a transport
    // failure. Whatever it says, our secret must not be in it.
    let conn = format!("{base} user=cairn_no_such_role_472 password={secret}");
    let err = db::connect(&conn)
        .await
        .expect_err("that role does not exist");
    let text = format!("{err:?}");

    assert!(
        !text.contains(&secret),
        "a connect failure must never echo the password it was handed: {text}"
    );
    assert!(
        !text.contains("password="),
        "nor the key that introduces it: {text}"
    );
}

/// **The arm the PR #472 review found regressed.** A connect that never reaches a server
/// has no `DbError` to read, and must still say WHY — not just which layer failed.
///
/// Needs no database: port 1 is privileged and nothing listens on it, so the kernel
/// refuses immediately. This is the failure an operator actually hits (postgres down,
/// wrong port, wrong host), and the DB-gated tests above cannot reach it — they all end
/// in a server ANSWERING.
#[tokio::test]
async fn a_refused_socket_names_the_errno_not_just_the_layer() {
    let err = db::connect("host=127.0.0.1 port=1 user=nobody dbname=nothing")
        .await
        .expect_err("nothing listens on port 1");
    let text = format!("{err:?}");

    assert!(
        text.contains("connecting to the database"),
        "the door names itself: {text}"
    );
    // `Display` alone gives "error connecting to server" for a refused socket, an
    // unresolvable host and a TLS timeout alike — a category, not a diagnosis. The errno
    // lives in `source()`, which is why `legible_db_error` walks it.
    let lower = text.to_lowercase();
    assert!(
        lower.contains("refused") || lower.contains("os error"),
        "the errno is the diagnosis here, and it is only in source(): {text}"
    );
    assert!(
        !text.ends_with("error connecting to server"),
        "naming the layer and stopping is the same silent failure #467 was filed for, \
         one kind over: {text}"
    );
    // #880: no server answered, so there is no code to read: an outage, never a refusal.
    let failed = err
        .downcast_ref::<db::ConnectFailed>()
        .expect("db::connect fails with its own type");
    assert_eq!(failed.sqlstate(), None, "{text}");
    assert!(
        !failed.refused_by_client(),
        "an outage, not a refusal: {text}"
    );
}

/// A node that answers a connect by asking for an authentication the client cannot give (#884):
/// it reads the startup packet, then sends one `AuthenticationRequest` carrying `ask` (3: a
/// cleartext password; 7: GSSAPI), or with `None` hangs up instead, as a restarting server
/// does. Returns a connection string naming it, with no password.
///
/// A fake rather than a scram cluster: what is pinned is how the CLIENT library words its own
/// refusal, and that needs only the server's first message.
async fn node_asking_for(ask: Option<i32>) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a free port");
    let port = listener.local_addr().expect("a bound port").port();
    tokio::spawn(async move {
        let Ok((mut socket, _)) = listener.accept().await else {
            return;
        };
        // The startup packet: its length (which counts itself), then the rest.
        let len = socket.read_i32().await.expect("a startup packet");
        let mut rest = vec![0; usize::try_from(len - 4).expect("a sane length")];
        socket.read_exact(&mut rest).await.expect("its body");
        let Some(code) = ask else {
            return;
        };
        // 'R', the length of what follows it (8, itself included), then the code.
        let mut ask = vec![b'R'];
        ask.extend_from_slice(&8i32.to_be_bytes());
        ask.extend_from_slice(&code.to_be_bytes());
        socket
            .write_all(&ask)
            .await
            .expect("the ask reaches the client");
        // Stay open until the client gives up, so its error is its own, not an EOF.
        let _ = socket.read(&mut [0; 1]).await;
    });
    format!("host=127.0.0.1 port={port} user=nobody dbname=nowhere")
}

/// #884: a refusal tokio-postgres raises ITSELF carries no SQLSTATE, so without this flag the
/// window read it as an outage and offered "press again" forever. The documented path: a role
/// given a password and `pg_hba` moved to scram, while the window's connection string has none.
/// tokio-postgres's error kind is private, so the flag reads its rendered category; driving the
/// real library here is what pins that wording against an upgrade.
#[tokio::test]
async fn a_refusal_the_client_raises_itself_is_marked_as_one() {
    for (code, says) in [
        (3, "password missing"),
        (7, "unsupported authentication method"),
    ] {
        let err = db::connect(&node_asking_for(Some(code)).await)
            .await
            .expect_err("the node asks for what the client cannot give");
        let text = format!("{err:#}");
        assert!(text.contains(says), "the cause reaches the text: {text}");
        let failed = err
            .downcast_ref::<db::ConnectFailed>()
            .expect("db::connect fails with its own type");
        assert_eq!(failed.sqlstate(), None, "no server error to read: {text}");
        assert!(
            failed.refused_by_client(),
            "a refusal, not an outage: {text}"
        );
    }
    // The third category: a string the library cannot parse fails every try the same way.
    let err = db::connect("port=not_a_number")
        .await
        .expect_err("no parse");
    let failed = err
        .downcast_ref::<db::ConnectFailed>()
        .expect("its own type");
    assert!(failed.refused_by_client(), "{err:#}");
}

/// #884 review: the tempting wrong fix, pinned without a database. A node that hangs up mid-
/// startup (a restart) is an outage the next press may get past; were `client_refusal` to
/// match its `Closed` or `Io` words, the window would send for an operator over a restart.
#[tokio::test]
async fn a_node_that_hangs_up_is_an_outage_not_a_refusal() {
    let err = db::connect(&node_asking_for(None).await)
        .await
        .expect_err("the node hung up");
    let failed = err
        .downcast_ref::<db::ConnectFailed>()
        .expect("db::connect fails with its own type");
    assert!(!failed.refused_by_client(), "{err:#}");
}

/// The label a dying connection names itself by (issue #474 item 4). Pure: no database, no
/// network, no gating.
///
/// The connection task is the only place a mid-session death is ever reported, and a node
/// routinely holds several connections at once — the boot connection, one per pull cycle,
/// one per served session. "the connection died" is not enough; WHICH one? The label
/// answers that from the connection string, and the one thing it must never do is echo the
/// string itself: it can carry a password, and an error line is exactly the text that gets
/// pasted into an issue.
#[test]
fn a_connection_label_names_the_database_and_never_the_password() {
    let secret = derived_secret();
    let label = db::connection_label(&format!(
        "host=db.example port=5544 dbname=cairn user=n password={secret}"
    ));
    assert!(
        label.contains("cairn"),
        "the database must be named: {label}"
    );
    assert!(
        label.contains("db.example"),
        "\u{2026}and the host: {label}"
    );
    // The port is the discriminator on this project's own rigs (Mac :5532/:5432, DGX
    // :5444), so a label without it does not do the job the label exists for. Without
    // this assertion, dropping `:{port}` from the format string passed (PR #478 review).
    assert!(label.contains("5544"), "\u{2026}and the port: {label}");
    assert!(
        !label.contains(&secret) && !label.contains("password"),
        "a label is spliced into a log line; it must never carry the secret: {label}"
    );
}

/// The sentence a dying connection leaves behind (issue #474 item 4; PR #478 review,
/// finding 11 — the behaviour had a pure helper but no test of the LINE, so reverting the
/// arm to `let _ = connection.await;` left the whole workspace green).
///
/// Pure: no database, no network, no gating.
#[test]
fn a_dying_connection_names_which_connection_and_why() {
    let pg = "host=localhost port=not-a-number"
        .parse::<tokio_postgres::Config>()
        .expect_err("a non-numeric port is not a parseable connection string");
    let line = db::connection_ended_line("cairn@db.example:5544", &pg);

    assert!(
        line.contains("cairn@db.example:5544"),
        "a node holds several connections at once — WHICH one died is half the line: {line}"
    );
    assert!(
        line.contains("port"),
        "…and the reason is the other half, rendered rather than left as a kind: {line}"
    );
    assert_ne!(line, "db error", "#467's species, one kind over: {line}");
    assert!(
        !line.contains('\n'),
        "one line per event, like every other rendering here: {line}"
    );
}

/// An unparseable connection string must still produce a usable label rather than
/// panicking or falling back to the raw string — this runs on an error path, where the
/// input is by definition the suspect thing.
#[test]
fn an_unparseable_connection_string_degrades_to_an_honest_label() {
    let secret = derived_secret();
    let label = db::connection_label(&format!(
        "host=localhost port=not-a-number password={secret}"
    ));
    assert!(
        !label.contains(&secret),
        "never the secret, least of all on the degrade path: {label}"
    );
    assert!(
        label.contains("unparseable"),
        "a degrade must SAY it degraded, or the label silently means something else; \
         asserting only non-emptiness let a label of `x` pass (PR #478 review): {label}"
    );
}

/// How many times does `needle` appear in `haystack`? Non-overlapping.
///
/// A local copy of the helper `db_diagnosis`'s own unit tests use: those live inside the
/// module and cannot be reached from here, and the count is the whole assertion below —
/// "the diagnosis appears" is satisfied by a line that says it twice.
fn occurrences(haystack: &str, needle: &str) -> usize {
    haystack.matches(needle).count()
}

/// A REAL SERVER ERROR must be rendered ONCE by `operator_chain` — the `Kind::Db` arm.
///
/// # Why this needed a database, and why its absence hid a defect
///
/// `operator_chain`'s unit tests build their fixture from an unparseable connection
/// string, which is `Kind::ConfigParse`. That arm renders through `kind_and_causes`, which
/// **already walks `source()`** — so the rendered text ends with the cause's own text, the
/// suffix rule drops the next chain layer, and the dedupe appears to work.
///
/// `Kind::Db` behaves differently and is the arm every in-DB refusal takes.
/// `legible_db_error` renders it as `message [SQLSTATE] — DETAIL — HINT`, while
/// `Error::source()` hands back the `DbError` underneath, whose own `Display` is
/// `severity: message` + `\nDETAIL:` + `\nHINT:`. Neither is a suffix of the other, so the
/// suffix rule does not fire and the server's message is printed twice on one line — the
/// exact duplication the function's own header rejects `{e:#}` for.
///
/// A `DbError` cannot be constructed by hand, so this end-to-end check needs a live server.
/// The stop rule itself no longer does. Since #491 it is a pure fold, `join_layers`, and
/// the unit test `the_agreed_chain_shape_is_exactly_this` pins it with plain strings. That
/// is the same split as `compose_db_diagnosis`, which is tested separately from the
/// extraction that feeds it.
#[tokio::test]
async fn a_server_error_is_rendered_once_through_the_whole_chain() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let c = db::connect(&base).await.unwrap();

    // A bare RAISE, so the message, DETAIL and HINT are all ours and all distinctive —
    // a substring that could occur incidentally would make the count meaningless.
    let pg = c
        .batch_execute(
            "DO $$ BEGIN RAISE EXCEPTION 'the medication list refused' \
             USING ERRCODE = 'P0001', DETAIL = 'a distinctive detail', \
             HINT = 'a distinctive hint'; END $$;",
        )
        .await
        .expect_err("the DO block always raises");

    // The shape `sync.rs` actually builds: a rendered local fault, with a caller's layer
    // on top. Both are the sites PR #478 converted.
    let chained = anyhow::Error::from(cairn_node::db_diagnosis::LocalDbFault::new(
        "reading the medication list",
        pg,
    ))
    .context("pull cycle 7");

    let line = cairn_node::db_diagnosis::operator_chain(&chained);

    assert!(
        line.starts_with("pull cycle 7: "),
        "the layer leads: {line}"
    );
    assert!(
        line.contains("reading the medication list"),
        "…and the operation is named: {line}"
    );
    assert!(line.contains("[P0001]"), "the SQLSTATE survives: {line}");
    assert_eq!(
        occurrences(&line, "the medication list refused"),
        1,
        "the server's message appears EXACTLY once — twice is `{{e:#}}`'s defect, which \
         this function exists to avoid: {line}"
    );
    assert_eq!(
        occurrences(&line, "a distinctive detail"),
        1,
        "so does the DETAIL: {line}"
    );
    assert_eq!(
        occurrences(&line, "a distinctive hint"),
        1,
        "so does the HINT: {line}"
    );
    assert!(!line.contains('\n'), "still one line: {line}");
}

/// #487: the same server error, as `main` prints it when a command fails. Before, `main`
/// printed `{e:?}`, which said the server's message on the top line, then again under
/// `Caused by:` beneath a useless `0: db error`. The `Kind::Db` arm needs a live server for
/// the reason given above.
#[tokio::test]
async fn a_server_error_ends_the_cli_said_once() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let c = db::connect(&base).await.unwrap();
    let pg = c
        .batch_execute(
            "DO $$ BEGIN RAISE EXCEPTION 'the medication list refused' \
             USING ERRCODE = 'P0001', DETAIL = 'a distinctive detail', \
             HINT = 'a distinctive hint'; END $$;",
        )
        .await
        .expect_err("the DO block always raises");
    let e = anyhow::Error::from(cairn_node::db_diagnosis::LocalDbFault::new(
        "taking the auto-apply advisory lock",
        pg,
    ));

    let text = cairn_node::db_diagnosis::termination_text(&e);
    assert!(
        text.starts_with("taking the auto-apply advisory lock: "),
        "{text}"
    );
    assert!(text.contains("[P0001]"), "the SQLSTATE survives: {text}");
    for once in [
        "the medication list refused",
        "a distinctive detail",
        "a distinctive hint",
    ] {
        assert_eq!(occurrences(&text, once), 1, "{once:?} once: {text}");
    }
    assert!(
        !text.contains("Caused by:") && !text.contains("db error"),
        "{text}"
    );
}

/// #676: the CLERK's rendering of the same chain is the server's sentence and its DETAIL, and
/// nothing an operator reads it for — no bracketed SQLSTATE, no context layers, no HINT.
///
/// Needs a live server for the same reason as the test above: a `DbError` cannot be built by
/// hand, and the server-error arm is the one every floor refusal takes.
#[tokio::test]
async fn a_server_error_reaches_the_clerk_as_its_sentence_alone() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let c = db::connect(&base).await.unwrap();
    let pg = c
        .batch_execute(
            "DO $$ BEGIN RAISE EXCEPTION 'the registration was refused' \
             USING DETAIL = 'the reason lives here', HINT = 'an operator hint'; END $$;",
        )
        .await
        .expect_err("the DO block always raises");
    let chained = anyhow::Error::from(cairn_node::db_diagnosis::LocalDbFault::new(
        "submitting the registration",
        pg,
    ))
    .context("registering the patient");

    assert_eq!(
        cairn_node::db_diagnosis::clerk_text(&chained),
        "the registration was refused \u{2014} the reason lives here",
        "message and DETAIL (where this project's doors put the reason, #109), with no \
         `[P0001]`, no context layer and no HINT"
    );
}

/// #814: `commit_failure`'s one question — did the server ANSWER the commit? — asked of real
/// `tokio_postgres` errors, which no unit test can build.
///
/// - A server that answered with an error (here a raise, which is what a refused commit looks
///   like on the wire) rolled the transaction back: nothing was written, so the failure is NOT
///   marked, and its SQLSTATE stays reachable for the floor-refusal classification.
/// - A connection that died under the client (here terminated by a second connection, and the
///   client waited until it saw the close) never answered: the write may have landed, so the
///   failure IS marked outcome-unknown. This is the arm a COMMIT lost mid-flight takes.
#[tokio::test]
async fn an_answered_commit_failure_is_not_marked_and_a_dead_connection_is() {
    use cairn_node::db_diagnosis::{commit_failure, commit_outcome_unknown_event, LocalDbFault};
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let id = uuid::Uuid::from_u128(814);

    let c = db::connect(&base).await.unwrap();
    let answered = c
        .batch_execute("DO $$ BEGIN RAISE EXCEPTION 'refused' USING ERRCODE = 'P0001'; END $$;")
        .await
        .expect_err("the DO block always raises");
    let e = commit_failure(id, LocalDbFault::new("committing", answered).into());
    assert_eq!(commit_outcome_unknown_event(&e), None, "answered: {e:#}");
    assert_eq!(
        sqlstate_on_chain(&e).as_deref(),
        Some("P0001"),
        "the SQLSTATE survives"
    );

    let pid: i32 = c
        .query_one("SELECT pg_backend_pid()", &[])
        .await
        .unwrap()
        .get(0);
    let killer = db::connect(&base).await.unwrap();
    killer
        .execute("SELECT pg_terminate_backend($1)", &[&pid])
        .await
        .unwrap();
    // Wait for the client to SEE the close, so the next call is refused locally — the no-answer
    // arm, not the FATAL-answer arm `a_fatal_answer_is_marked_outcome_unknown` covers. Bounded
    // at 10 s (terminate returns once signalled, not once the backend is gone); breaks early.
    for _ in 0..1000 {
        if c.is_closed() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(c.is_closed(), "the terminated connection closed");
    let dead = c
        .batch_execute("SELECT 1")
        .await
        .expect_err("a closed connection fails");
    let e = commit_failure(id, dead.into());
    assert_eq!(
        commit_outcome_unknown_event(&e),
        Some(id),
        "unanswered: {e:#}"
    );
}

/// #816 review: only an ERROR-severity answer proves a rollback. A FATAL (and a PANIC, which no
/// test can provoke) is a server answer too, but one that can follow a commit that landed — a
/// PANIC raised while flushing the commit's WAL is replayed by crash recovery — so it is marked
/// outcome-unknown, erring towards "unknown" as `commit_failure` always does. A backend that
/// terminates ITSELF answers its own statement with a real FATAL (57P01): the case under test.
#[tokio::test]
async fn a_fatal_answer_is_marked_outcome_unknown() {
    use cairn_node::db_diagnosis::{commit_failure, commit_outcome_unknown_event};
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let id = uuid::Uuid::from_u128(816);
    let c = db::connect(&base).await.unwrap();
    let fatal = c
        .batch_execute("SELECT pg_terminate_backend(pg_backend_pid())")
        .await
        .expect_err("a terminated backend cannot answer its statement normally");
    assert_eq!(
        fatal.as_db_error().map(|db| db.severity().to_string()),
        Some("FATAL".to_string()),
        "the precondition: the server ANSWERED, with a FATAL: {fatal}"
    );
    let e = commit_failure(id, fatal.into());
    assert_eq!(commit_outcome_unknown_event(&e), Some(id), "FATAL: {e:#}");
}

/// The SQLSTATE on `e`'s chain, read as `cairn-gui-live`'s `sqlstate_of` reads it (that crate is
/// not a dependency of this one).
fn sqlstate_on_chain(e: &anyhow::Error) -> Option<String> {
    e.chain().find_map(|cause| {
        cause
            .downcast_ref::<tokio_postgres::Error>()
            .and_then(|pg| pg.as_db_error())
            .map(|db| db.code().code().to_string())
    })
}

/// #585: a `RAISE WARNING` from the floor must not vanish. `apply_remote_event` (db/020)
/// admits a sealed event WITHOUT custody, raises a WARNING and returns OK; with nobody
/// reading notices that admission printed nothing and counted nothing. The connection task
/// [`db::connect`] spawns is now the reader, so a WARNING raised on ANY connection it opened
/// must be counted (and logged) before the statement that raised it returns.
///
/// The counter is process-wide and other tests in this binary may raise warnings
/// concurrently, so the check is "went up", never "went up by exactly one": a dropped reader
/// never counts at all, which is the mutation this pins.
#[tokio::test]
async fn a_warning_the_floor_raises_is_counted_not_dropped() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let c = db::connect(&base).await.unwrap();
    let before = db::warnings_seen();

    c.batch_execute("DO $$ BEGIN RAISE WARNING 'cairn #585 probe'; END $$;")
        .await
        .expect("a WARNING is not an error: the statement succeeds");

    assert!(
        db::warnings_seen() > before,
        "the WARNING reached nobody: the connection task is not reading notices"
    );
}
