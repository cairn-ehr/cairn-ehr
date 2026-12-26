use super::{over_powered, require_local, schema_verdict, PostureFacts};
use crate::db::{embedded_schema_hash, embedded_schema_version, SchemaStamp, LOADER_BUILD};

#[test]
fn local_forms_pass() {
    for c in [
        "host=/tmp dbname=x",
        "host=localhost",
        "host=127.0.0.1",
        "host=127.4.5.6",
        "host=::1",
        "dbname=x",
    ] {
        assert!(require_local(c).is_ok(), "{c} should be local");
    }
}

#[test]
fn remote_forms_refuse() {
    for (c, host) in [
        ("host=10.0.0.3", "10.0.0.3"),
        ("host=db.example", "db.example"),
        ("host=localhost,10.0.0.3", "10.0.0.3"),
    ] {
        let e = require_local(c).unwrap_err().to_string();
        assert!(e.contains(host) && e.contains("another machine"));
    }
}

#[test]
fn hostaddr_wins() {
    assert!(require_local("host=localhost hostaddr=10.0.0.3").is_err());
    assert!(require_local("host=db.example hostaddr=127.0.0.1").is_ok());
}

#[test]
fn password_never_echoed() {
    let e = require_local("host=10.0.0.3 password=s3cret").unwrap_err();
    assert!(!e.to_string().contains("s3cret"));
}

#[test]
fn unparsable_is_refused() {
    assert!(require_local("port=notanumber").is_err());
}

/// #916 item 1: the parse refusal says what kind of failure it was, but only in words that quote
/// none of the input. tokio-postgres's own messages for an unknown option and for an unexpected
/// character DO quote it, and in a mistyped string that quote can be a piece of the password.
#[test]
fn a_parse_refusal_names_its_kind_without_quoting_the_input() {
    for (conn, kind) in [
        ("port=notanumber", "invalid value for option `port`"),
        ("host=/tmp password", "unexpected EOF"),
        (
            "password='s3cret",
            "unterminated quoted connection parameter value",
        ),
    ] {
        let e = require_local(conn).unwrap_err().to_string();
        assert!(
            e.contains("could not be parsed") && e.contains(kind),
            "{conn}: {e}"
        );
    }
    // A missing `=` makes the parser quote the character it met, the first of the password; a
    // stray space makes it quote what follows as an option name.
    for (conn, secret, kind) in [
        ("password Zecret", "`Z`", "an unexpected character"),
        ("password=ab Qd3fg=1", "Qd3fg", "an unknown option"),
    ] {
        let e = require_local(conn).unwrap_err().to_string();
        assert!(e.contains(kind), "{conn}: {e}");
        assert!(!e.contains(secret), "{conn} quoted its input: {e}");
    }
}

/// #916 item 6: `localhost` is local only if EVERY address it resolves to is loopback (a rewritten
/// hosts file could point it elsewhere); nothing resolved is not local either. Only this pure
/// judgement is tested. Proving that `is_local_host` calls it would need a rewritten hosts file,
/// which no test may do.
#[test]
fn a_resolved_name_is_local_only_when_every_address_is_loopback() {
    use super::all_loopback;
    let ip = |s: &str| s.parse::<std::net::IpAddr>().unwrap();
    assert!(all_loopback([ip("127.0.0.1"), ip("::1")]));
    assert!(!all_loopback([ip("127.0.0.1"), ip("10.0.0.3")]));
    assert!(!all_loopback([]));
}

/// The window's own login: none of the six powers.
fn window() -> PostureFacts {
    PostureFacts {
        superuser: false,
        owns_cairn_table: false,
        shapes_schema: false,
        reads_vault: false,
        inserts_event_log: false,
        runs_peer_door: false,
    }
}

#[test]
fn a_window_connection_is_not_over_powered() {
    assert_eq!(over_powered(&window()), None);
}

#[test]
fn each_power_alone_is_over_powered() {
    let each: [fn(&mut PostureFacts); 6] = [
        |f| f.superuser = true,
        |f| f.owns_cairn_table = true,
        |f| f.shapes_schema = true,
        |f| f.reads_vault = true,
        |f| f.inserts_event_log = true,
        |f| f.runs_peer_door = true,
    ];
    for (i, set) in each.iter().enumerate() {
        let mut f = window();
        set(&mut f);
        let why = over_powered(&f).unwrap_or_else(|| panic!("power {i} alone was let through"));
        assert!(why.ends_with('.') && !why.is_empty(), "{why}");
    }
}

fn stamp(version: i32, loader: &str, hash: Option<Vec<u8>>) -> SchemaStamp {
    SchemaStamp {
        version,
        loader_build: loader.into(),
        schema_hash: hash,
        window_floor: None,
    }
}

/// The terminal service's check, the one caller left of the exact match (the window has a floor).
fn service_verdict(stamp: Option<&SchemaStamp>) -> Result<(), String> {
    schema_verdict(stamp, "terminal service", "provision-terminal-service-role")
}

#[test]
fn a_matching_stamp_lets_the_service_start() {
    let s = stamp(
        embedded_schema_version(),
        LOADER_BUILD,
        Some(embedded_schema_hash().to_vec()),
    );
    assert!(service_verdict(Some(&s)).is_ok());
}

#[test]
fn a_newer_database_says_the_service_is_older() {
    let s = stamp(
        embedded_schema_version() + 1,
        LOADER_BUILD,
        Some(embedded_schema_hash().to_vec()),
    );
    assert!(service_verdict(Some(&s))
        .unwrap_err()
        .contains("older than"));
}

#[test]
fn every_other_mismatch_sends_the_operator_to_the_owner_step() {
    let v = embedded_schema_version();
    let h = embedded_schema_hash().to_vec();
    let cases = [
        None,
        Some(stamp(v - 1, LOADER_BUILD, Some(h.clone()))),
        Some(stamp(v, LOADER_BUILD, None)),
        Some(stamp(v, "cairn-sync 0.0.0", Some(h))),
    ];
    for c in cases {
        let e = service_verdict(c.as_ref()).unwrap_err();
        assert!(e.contains("provision-terminal-service-role"));
        assert!(!e.contains("older than"));
    }
}

/// At the SAME generation the database was prepared by a different build (another hash or
/// loader): only the cairn-node built with this service can stamp what it expects, so say so.
#[test]
fn a_same_generation_mismatch_names_the_cairn_node_built_with_this_service() {
    let v = embedded_schema_version();
    let h = embedded_schema_hash().to_vec();
    for s in [
        stamp(v, LOADER_BUILD, None),
        stamp(v, LOADER_BUILD, Some(vec![0; h.len()])),
        stamp(v, "cairn-sync 0.0.0", Some(h.clone())),
    ] {
        let e = service_verdict(Some(&s)).unwrap_err();
        assert!(
            e.contains("the cairn-node built with this terminal service"),
            "{e}"
        );
    }
    let older = service_verdict(Some(&stamp(v - 1, LOADER_BUILD, Some(h)))).unwrap_err();
    assert!(!older.contains("built with this"), "{older}");
}

/// The terminal service's refusal names ITS verb and itself, never the window's: for an
/// unprepared database, one stamped by another build, and one NEWER than the service.
#[test]
fn the_service_refusal_names_the_service_verb() {
    let e =
        schema_verdict(None, "terminal service", "provision-terminal-service-role").unwrap_err();
    assert!(e.contains("provision-terminal-service-role") && e.contains("this terminal service"));
    let v = embedded_schema_version();
    let h = embedded_schema_hash().to_vec();
    let same = stamp(v, LOADER_BUILD, None);
    let newer = stamp(v + 1, LOADER_BUILD, Some(h));
    let mut said = vec![e];
    for s in [&same, &newer] {
        said.push(
            schema_verdict(
                Some(s),
                "terminal service",
                "provision-terminal-service-role",
            )
            .unwrap_err(),
        );
    }
    assert!(
        said[2].contains("This terminal service is older"),
        "{}",
        said[2]
    );
    for e in said {
        assert!(
            !e.contains("window") && !e.contains("provision-window-role"),
            "{e}"
        );
    }
}
