//! Issue #936 — `cairn-node status` names the class and age of each plane's OLDEST pen row
//! that is neither acked nor released (`crates/cairn-node/src/pen_pin.rs`, and the db/021–022
//! functions behind it). A pin held for weeks (a stalled holder) must read differently from
//! one three minutes old, without the operator reading the pen row by row.

mod common;

use cairn_node::{db, identity, pen_pin};

fn cs() -> Option<String> {
    std::env::var("CAIRN_TEST_PG").ok()
}

/// Each pen gets rows set up to prove "oldest" means the right row: an even older ACKED row
/// (a recorded human exclusion pins nothing) and a newer unacked row. On the clinical plane,
/// also an even older row whose event `event_log` already holds (resolved, release pending).
#[tokio::test]
async fn status_names_the_oldest_unresolved_pin_on_each_plane() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let db = db::connect_and_load_schema(&base).await.unwrap();
    db.batch_execute("TRUNCATE node_event, local_node, sync_quarantine, node_event_quarantine")
        .await
        .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let key_path = tmp.path().join("node.key");

    // Empty pens: an honest "none", on both planes.
    let st = identity::status(&db, &key_path).await.unwrap();
    assert!(st.pin_node.starts_with("none"), "got: {}", st.pin_node);
    assert!(
        st.pin_clinical.starts_with("none"),
        "got: {}",
        st.pin_clinical
    );

    // Clinical plane: an acked older row, the in-flight overlay that is the oldest unacked
    // one, and a newer unverifiable one. Distinct bytes per row: the pen is keyed by content
    // address.
    let pen_clinical = |digest: u8, age: &'static str, acked: bool, reason: &'static str| {
        let db = &db;
        async move {
            db.execute(
                "INSERT INTO sync_quarantine
                     (content_digest, signed_bytes, peer, reason, first_seen, acked)
                 VALUES ($1, $2, 'peer-a', $3, clock_timestamp() - $4::text::interval, $5)",
                &[&vec![digest; 34], &vec![digest; 8], &reason, &age, &acked],
            )
            .await
            .unwrap();
        }
    };
    pen_clinical(1, "30 days", true, "signature verification failed").await;
    pen_clinical(
        2,
        "2 hours",
        false,
        "refused by this node's floor: apply_remote_event: overlay targets unknown event \
         0193d1a8-0000-7000-8000-000000000001",
    )
    .await;
    pen_clinical(3, "5 minutes", false, "signature verification failed").await;

    // Node plane: an acked older row, the substitution that is the oldest unacked one, and a
    // newer unverifiable one.
    let pen_node = |digest: u8, age: &'static str, acked: bool, reason: &'static str| {
        let db = &db;
        async move {
            db.execute(
                "INSERT INTO node_event_quarantine
                     (content_digest, signed_bytes, peer, refused_seq, reason, first_seen, acked)
                 VALUES ($1, $2, 'peer-b', 7, $3, clock_timestamp() - $4::text::interval, $5)",
                &[&vec![digest; 34], &vec![digest; 8], &reason, &age, &acked],
            )
            .await
            .unwrap();
        }
    };
    pen_node(11, "40 days", true, "signature verification failed").await;
    pen_node(
        12,
        "3 days",
        false,
        "substitution: this node already holds event_id x with different content",
    )
    .await;
    pen_node(13, "1 minute", false, "signature verification failed").await;

    let st = identity::status(&db, &key_path).await.unwrap();
    eprintln!(
        "pins: node {:?} · clinical {:?}",
        st.pin_node, st.pin_clinical
    );
    assert!(
        st.pin_node.starts_with("substitution · held 3 days"),
        "the oldest UNACKED node-plane row is the 3-day substitution, got: {}",
        st.pin_node
    );
    assert!(
        st.pin_clinical.starts_with("ordering-transient · held 02:"),
        "the oldest UNACKED clinical row is the 2-hour in-flight overlay, got: {}",
        st.pin_clinical
    );

    // Release pending is not a pin: a row OLDER than every other whose event `event_log`
    // already holds. Its slot is not held (the clinical floor lives in sync_state), so
    // counting it would show a pin aging for ever over the real one.
    let (sk, kid) = common::setup(&db, &[]).await;
    common::submit_registration(&db, &sk, &kid, uuid::Uuid::now_v7(), 1_000).await;
    let landed: Vec<u8> = db
        .query_one("SELECT signed_bytes FROM event_log LIMIT 1", &[])
        .await
        .unwrap()
        .get(0);
    db.execute(
        "INSERT INTO sync_quarantine (content_digest, signed_bytes, peer, reason, first_seen)
         VALUES ('\\x00'::bytea, $1, 'peer-a', 'refused by this node''s floor: x',
                 clock_timestamp() - interval '60 days')",
        &[&landed],
    )
    .await
    .unwrap();
    let st = identity::status(&db, &key_path).await.unwrap();
    assert!(
        st.pin_clinical.starts_with("ordering-transient"),
        "a pen row whose event event_log holds is release-pending, not a pin, got: {}",
        st.pin_clinical
    );

    db.batch_execute("TRUNCATE sync_quarantine, node_event_quarantine")
        .await
        .unwrap();
}

/// `status` loads no schema, so it can meet a database the new build has not replayed yet.
/// The pin line must then say it does not know, never claim "none". DB-free.
#[test]
fn describe_pin_says_unknown_when_the_reading_is_absent() {
    let absent = pen_pin::describe_pin(false, None);
    assert!(absent.starts_with("unknown"), "got: {absent}");
    assert!(pen_pin::describe_pin(true, None).starts_with("none"));
    assert_eq!(
        pen_pin::describe_pin(true, Some(("refused".into(), "3 days".into(), "t".into()))),
        "refused · held 3 days (since t)"
    );
}

/// The pens store no class, so `cairn_pen_reason_class` (db/021) reads it from the reason
/// each writer stamps. One real reason shape per class.
#[tokio::test]
async fn pen_reason_class_reads_every_writers_reason() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let db = db::connect_and_load_schema(&base).await.unwrap();
    for (reason, class) in [
        ("signing-context mismatch: expected …", "unverifiable"),
        (
            "signature verification failed; apply door said: …",
            "unverifiable",
        ),
        (
            "refused by this node's floor: apply_remote_event: cross-author suppression refused",
            "refused",
        ),
        (
            "refused by this node's floor: apply_remote_event: overlay targets unknown event 01",
            "ordering-transient",
        ),
        (
            "the door did not reach a verdict, and will fail on these bytes identically every \
             time: invalid input syntax (SQLSTATE 22P02)",
            "no-verdict",
        ),
        (
            "substitution: this node already holds event_id …",
            "substitution",
        ),
        (
            "restore: the apply door refused it — overlay targets unknown event 01",
            "restore",
        ),
    ] {
        let got: String = db
            .query_one("SELECT cairn_pen_reason_class($1)", &[&reason])
            .await
            .unwrap()
            .get(0);
        assert_eq!(got, class, "reason {reason:?}");
    }
}

/// The classifier above keys on reason PREFIXES that live in other files. A writer that
/// rewords one would silently move its rows into `unverifiable` (the fallback), so each keyed
/// phrase must still be in the writer that stamps it. DB-free.
#[test]
fn every_phrase_the_pen_classifier_keys_on_is_still_written() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read =
        |p: &str| std::fs::read_to_string(root.join(p)).unwrap_or_else(|e| panic!("{p}: {e}"));
    let classifier = read("db/021_sync_quarantine.sql");
    for (writer, phrase) in [
        (
            "crates/cairn-sync/src/main.rs",
            "refused by this node's floor: ",
        ),
        (
            "db/020_apply_remote_event.sql",
            "overlay targets unknown event",
        ),
        (
            "crates/cairn-sync/src/main.rs",
            "the door did not reach a verdict",
        ),
        (
            "crates/cairn-node/src/sync.rs",
            "the door did not reach a verdict",
        ),
        (
            "crates/cairn-node/src/sync/substitution.rs",
            "\"substitution: ",
        ),
        (
            "crates/cairn-node/src/restore/clinical.rs",
            "PREFIX: &str = \"restore\"",
        ),
    ] {
        assert!(
            read(writer).contains(phrase),
            "{writer} no longer writes {phrase:?}"
        );
    }
    for keyed in [
        "'refused by this node''s floor:%'",
        "'%overlay targets unknown event%'",
        "'the door did not reach a verdict%'",
        "'substitution:%'",
        "'restore:%'",
    ] {
        assert!(
            classifier.contains(keyed),
            "db/021's classifier no longer keys on {keyed}"
        );
    }
}
