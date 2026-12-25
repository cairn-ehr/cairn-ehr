//! #621 — the guards that keep the doors' input validation WIRED.
//!
//! `node_door_refusals_are_p0001.rs` proves the behaviour: every malformed field is refused with
//! the code the node puller reads as a verdict. This file guards the two ways that behaviour can
//! be lost while every behavioural test it has stays green:
//!
//! 1. **a helper's declaration moves or is duplicated** — the #198 late-binding trap. cairn-sync
//!    loads a SUBSET of the migrations containing db/001 but not db/007 or db/009, and PL/pgSQL
//!    binds a call at first EXECUTION, so a shared helper declared beside today's callers is a
//!    first-write outage for tomorrow's;
//! 2. **a call site quietly reverts to a bare cast** — one expression, unchanged shape, invisible
//!    in review, and the event is still *refused*: just with `22P02` instead of `P0001`, which is
//!    a permanently frozen sync link rather than a skipped event. No behavioural test outside
//!    the sibling suite would notice, and the sibling suite cannot cover a door nobody thought to
//!    add to it.
//!
//! Both are asked of **`pg_proc`, the catalogue — what actually runs** — rather than of the source
//! text, the rule `late_custody_guards.rs` (#584) and `substitution_guard_covers_every_writer.rs`
//! (#619) established: a door loaded from a file nobody thought to grep is still in the catalogue.
//! Comments are stripped with the shared `sql_text` kit, so PROSE about `::uuid` (this file's own
//! db/007 comment says the words) can never stand in for code, in either direction.
//!
//! The source-level checks are the declaration guard and the cast-and-catch guard (#115), which
//! are questions about FILES.

#[path = "common/sql_text.rs"]
mod sql_text;

use cairn_node::db;
use std::fs;
use std::path::PathBuf;
use tokio_postgres::Client;

fn cs() -> Option<String> {
    std::env::var("CAIRN_TEST_PG").ok()
}

/// The three doors that write `node_event` from caller-supplied signed bytes.
const DOORS: [&str; 3] = [
    "submit_node_event",
    "apply_remote_node_event",
    "restore_node_event",
];

/// Repo-root `db/`. `CARGO_MANIFEST_DIR` is `crates/cairn-node`.
fn db_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../db")
        .canonicalize()
        .expect("db/ dir")
}

/// Every `*.sql` migration directly under `db/`, as (file name, code-with-comments-stripped).
/// Not recursive, so the SQL mirrors under `db/tests/` are correctly excluded. Stripping comments
/// is what makes the declaration guard fail CLOSED: these files discuss the helpers by name in
/// prose, and a quoted example call must never be able to stand in for a real declaration.
fn migrations() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for entry in fs::read_dir(db_dir()).expect("read db/") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("sql") {
            continue;
        }
        let sql = fs::read_to_string(&path).expect("read sql");
        out.push((
            path.file_name().unwrap().to_string_lossy().into_owned(),
            sql_text::without_sql_comments(&sql),
        ));
    }
    out.sort();
    out
}

/// One door's body as the server holds it, with comments stripped.
async fn door_body(c: &Client, door: &str) -> String {
    let src: String = c
        .query_one("SELECT prosrc FROM pg_proc WHERE proname = $1", &[&door])
        .await
        .unwrap_or_else(|e| panic!("{door} must exist in the catalogue: {e}"))
        .get(0);
    sql_text::without_sql_comments(&src)
}

/// The SHARED helpers must be declared exactly once, and in db/001.
///
/// Not a tidiness rule: cairn-sync replays a subset of the migrations that includes db/001 and
/// not db/007, so a helper declared beside its node-plane callers would let cairn-sync's schema
/// load cleanly and then fail on the first clinical call site that reached for it (#198). Since
/// #626 the clinical sync door (db/020) and the shred floor check (db/037) ARE such call sites,
/// and since #115 every clinical floor check that reads a payload uuid calls cairn_require_uuid.
#[test]
fn the_shared_helpers_are_declared_only_in_db001() {
    for helper in [
        "cairn_uuid_or_raise",
        "cairn_hlc_nonneg_or_raise",
        "cairn_require_uuid",
    ] {
        let needle = format!("CREATE OR REPLACE FUNCTION {helper}(");
        let declaring: Vec<String> = migrations()
            .into_iter()
            .filter(|(_, sql)| sql.contains(&needle))
            .map(|(name, _)| name)
            .collect();
        assert_eq!(
            declaring,
            vec!["001_envelope.sql".to_string()],
            "{helper} must be declared ONLY in db/001 — a subset load that omits the declaring \
             migration turns PL/pgSQL late binding into a first-write outage (#198). Found in: \
             {declaring:?}"
        );
    }
}

/// No migration re-grows the uuid CAST-AND-CATCH (#115).
///
/// The floor checks once each hand-copied `BEGIN PERFORM (p ->> 'k')::uuid; EXCEPTION WHEN others
/// THEN RAISE …; END;` — nineteen copies, which is how a fix to one never reached the rest. They
/// now call `cairn_require_uuid(p, 'k', door)` (db/001), which asks `pg_input_is_valid` instead:
/// the same parser, no subtransaction, and no `WHEN others` to relabel an unrelated internal error
/// as bad input. The copy is recognised by its shape, a statement ending in `::uuid;` followed
/// within a few lines by `EXCEPTION WHEN`. Both spellings count: `PERFORM x::uuid;` and the
/// assignment `v := x::uuid;` (db/064 carried the latter until the #115 review). A question about
/// FILES, like the declaration guard above: a helper's absence from a new file is exactly what the
/// catalogue cannot see.
#[test]
fn no_migration_regrows_the_uuid_cast_and_catch() {
    let offenders: Vec<String> = migrations()
        .into_iter()
        .flat_map(|(name, sql)| {
            uuid_cast_and_catch_lines(&sql)
                .into_iter()
                .map(move |l| format!("{name}: {l}"))
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "a uuid cast-and-catch is back — call cairn_require_uuid(payload, key, door) from db/001 \
         for a payload field, or test pg_input_is_valid(v, 'uuid') for an array element: \
         {offenders:#?}"
    );
}

/// The trimmed `…::uuid;` lines of `sql` that an `EXCEPTION WHEN` follows within the next three
/// non-blank lines — the cast-and-catch shape. Blank lines are skipped because comment
/// stripping leaves them where the comments were.
fn uuid_cast_and_catch_lines(sql: &str) -> Vec<String> {
    let lines: Vec<&str> = sql
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    lines
        .iter()
        .enumerate()
        .filter(|(i, l)| {
            l.ends_with("::uuid;")
                && lines[i + 1..]
                    .iter()
                    .take(3)
                    .any(|n| n.starts_with("EXCEPTION WHEN"))
        })
        .map(|(_, l)| l.to_string())
        .collect()
}

/// The detector above sees both spellings of the copy and passes a cast nobody catches.
#[test]
fn the_cast_and_catch_detector_sees_both_spellings() {
    let performed =
        "BEGIN\n  PERFORM (p ->> 'k')::uuid;\nEXCEPTION WHEN others THEN\n  RAISE 'x';\nEND;";
    let assigned = "BEGIN\n  v := (p ->> 'k')::uuid;\n\nEXCEPTION WHEN others THEN\nEND;";
    let uncaught =
        "IF NOT pg_input_is_valid(x, 'uuid') THEN RAISE 'x'; END IF;\nv := x::uuid;\nRETURN v;";
    assert_eq!(
        uuid_cast_and_catch_lines(performed),
        ["PERFORM (p ->> 'k')::uuid;"]
    );
    assert_eq!(
        uuid_cast_and_catch_lines(assigned),
        ["v := (p ->> 'k')::uuid;"]
    );
    assert!(uuid_cast_and_catch_lines(uncaught).is_empty());
}

/// `DOORS` is every function that writes `node_event` — derived, not believed.
///
/// The catalogue tests below iterate `DOORS`, a hand-written list, so on their own they cover
/// exactly the doors their author knew about; this file's doc used to say a door added in an
/// unfamiliar file was "still covered by the next test" when both tests read the same list
/// (#634). This asks `pg_proc` which functions actually INSERT into `node_event` and requires the
/// list to be those. A fourth door, loaded from a file nobody thought to grep, fails HERE, with a
/// message about input guards — and adding it to `DOORS` puts it under every test that reads it.
#[tokio::test]
async fn the_door_list_is_every_node_event_writer() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let rows = c
        .query(sql_text::public_sql_function_bodies().as_str(), &[])
        .await
        .unwrap();
    let mut writers: Vec<String> = rows
        .iter()
        .filter(|r| sql_text::inserts_into(r.get::<_, &str>(1), "node_event"))
        .map(|r| r.get(0))
        .collect();
    writers.sort();
    let mut doors = DOORS.to_vec();
    doors.sort();
    assert_eq!(
        writers, doors,
        "the functions that write node_event are no longer exactly DOORS. A new writer takes a \
         peer's or a caller's signed bytes, so it needs the same input guards as the others \
         (cairn_uuid_or_raise, cairn_hlc_nonneg_or_raise, cairn_node_role_or_raise — a field \
         that raises PostgreSQL's own code instead of P0001 is penned or frozen rather than \
         skipped, #621). Give it the guards, then add it to DOORS so the tests below read it."
    );
}

/// Every door still CALLS each guard.
///
/// The mirror-image failure of the guard above, and the one a refactor actually causes: a call
/// site reverts to `(b ->> 'event_id')::uuid` and nothing goes red, because the malformed event
/// is still refused — under the SQLSTATE that freezes the link. Asked of the catalogue, so the
/// body read is the one that runs; WHICH doors are read is `DOORS`, and the test above this one
/// is what keeps that list equal to the doors that exist.
#[tokio::test]
async fn every_node_door_calls_every_input_guard() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    for door in DOORS {
        let body = door_body(&c, door).await;
        for helper in [
            "cairn_uuid_or_raise(",
            "cairn_hlc_nonneg_or_raise(",
            "cairn_node_role_or_raise(",
        ] {
            assert!(
                body.contains(helper),
                "{door} no longer calls {helper} — the field it validated is back to raising \
                 PostgreSQL's own code, which freezes that peer's pull cursor permanently (#621). \
                 If the door genuinely stopped writing that column, delete it from this list \
                 deliberately; never let the call vanish silently."
            );
        }
    }
}

/// No BARE `::uuid` cast survives in any door body.
///
/// This is the rule for the cast #621 was filed about — the reason #228 stayed open for casts
/// after it closed for hex. A new field read out of a signed body is exactly the moment a bare
/// cast gets typed, and the author has no reason to suspect the SQLSTATE matters. It covers
/// `::uuid` ONLY; a `::` cast to any other type is `node_door_casts_are_known.rs`'s allowlist
/// (#634), whose doc lists the conversions neither guard can see. This one is kept beside it for
/// its message, which names the helper to use.
///
/// Comments are stripped first, which is load-bearing in BOTH directions here: db/007's own
/// comment explains why a bare `::uuid` is wrong and therefore contains the words, and a guard
/// that counted them would be red on correct code; a guard that did not strip could also be
/// GREEN on a body whose only `::uuid` had moved into a comment. The kit is shared with the other
/// catalogue guards so there is one stripper, never two (#608's shape).
#[tokio::test]
async fn no_node_door_casts_to_uuid_bare() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    for door in DOORS {
        let body = door_body(&c, door).await;
        assert!(
            !body.contains("::uuid"),
            "{door} contains a bare ::uuid cast. On caller-supplied bytes that raises 22P02, \
             which the node puller cannot tell from a deadlock — so it freezes that peer's \
             cursor below the event, forever, with nothing penned and no ack remedy (#621). \
             Route it through cairn_uuid_or_raise, which gates on pg_input_is_valid and so \
             accepts exactly what the cast would."
        );
    }
}

/// #626 — the same rule on the CLINICAL sync door, and on the one floor check it runs that reads
/// a uuid out of a peer's payload (the shred target). These are not in `DOORS` because the other
/// two node-plane helpers (hlc, role) do not apply to them; only the bare-cast rule does. A bare
/// `::uuid` there raises 22P02, and cairn-sync's puller freezes that peer's whole clinical stream
/// on any non-P0001 failure of a verifiable event — the cast fails identically every cycle, so
/// the freeze is permanent. `a_malformed_uuid_field_is_a_p0001_refusal_never_a_cast_error`
/// (tests/apply_remote_event.rs) pins today's three fields by behaviour; this pins the next one.
#[tokio::test]
async fn the_clinical_sync_door_casts_no_uuid_bare() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    for func in ["apply_remote_event", "cairn_check_erasure_shred"] {
        let body = door_body(&c, func).await;
        // Anti-vacuity: the body really is the one that validates through the helper.
        assert!(
            body.contains("cairn_uuid_or_raise("),
            "{func} no longer calls cairn_uuid_or_raise — was a uuid field reverted to a raw cast?"
        );
        assert!(
            !body.contains("::uuid"),
            "{func} contains a bare ::uuid cast. On a peer's bytes that raises 22P02, which \
             freezes that peer's clinical pull permanently (#626). Route it through \
             cairn_uuid_or_raise (db/001)."
        );
    }
}

/// The premise the doors' REMAINING casts rest on: `cairn_event::Hlc` types the clock.
///
/// `(b -> 'hlc' ->> 'wall')::bigint` and `… 'counter')::int` survive in all three doors, and they
/// are safe only because a body that cannot produce an `i64`/`i32` fails verification in Rust and
/// never reaches the cast — `Hlc`'s fields carry no `serde(default)`, so a missing or non-numeric
/// clock is a decode error, not a SQL one. That is a guarantee in ANOTHER CRATE than the one the
/// SQL lives in, which is precisely the kind of premise that rots silently (PR #627 review,
/// finding 2).
///
/// This is a COMPILE-TIME pin on BOTH halves of the premise, which is the part the first version
/// of this test got wrong (PR #627 review, second pass). Pinning `Hlc`'s field types alone is not
/// enough: the load-bearing half is that `EventBody.hlc` IS an `Hlc` at all, i.e. that `cairn_body`
/// parses the body through a typed struct. Swapping `EventBody.hlc` to a `serde_json::Value` for
/// forward-compatibility — an entirely live theme here (ADR-0012 additive evolution, ADR-0056
/// admit-uninterpreted) — would make those casts bare casts on peer-supplied text again while
/// leaving `Hlc` untouched and this test green.
///
/// So both are pinned: loosening either field to `Option`, to a `serde_json::Value`, or to a wider
/// integer stops this building, AND so does re-typing `EventBody.hlc`. Whoever fixes it is standing
/// in the file that tells them db/007 and db/009 now need `cairn_*_or_raise` on those casts too.
#[test]
fn the_hlc_casts_rest_on_cairn_events_types() {
    // Half one: the field types the casts assume.
    let _pin: fn(i64, i32, String) -> cairn_event::Hlc =
        |wall, counter, node_origin| cairn_event::Hlc {
            wall,
            counter,
            node_origin,
        };
    // Half two: the body reaches the door TYPED, so those fields exist and are those types.
    // `cairn_body` decodes an `EventBody`; if `hlc` stops being an `Hlc`, this stops compiling.
    let _typed: fn(&cairn_event::EventBody) -> (i64, i32) = |b| (b.hlc.wall, b.hlc.counter);
}

/// The peer-role vocabulary has ONE source, and the table's CHECK reads it.
///
/// Re-inlining the list into the constraint is the tidy-up this exists to stop: the CHECK and the
/// door would then hold two lists, and the day one is widened without the other, an older node
/// meets `23514` — a frozen link — where it should have seen a legible P0001 it could skip until
/// its own upgrade. Asked of the LIVE constraint definition, not the source text, because an
/// existing database keeps the constraint it was created with unless the paired ALTER ran.
#[tokio::test]
async fn the_role_check_reads_the_one_vocabulary() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let def: String = c
        .query_one(
            "SELECT pg_get_constraintdef(oid) FROM pg_constraint
              WHERE conrelid = 'node_event'::regclass AND conname = 'node_event_role_check'",
            &[],
        )
        .await
        .expect("node_event_role_check must still exist — it is the floor under the door")
        .get(0);
    assert!(
        def.contains("cairn_node_roles()"),
        "node_event_role_check must read the vocabulary function, not a list of its own: {def}"
    );
}

/// The role CHECK is `NOT VALID`, and that word is a startup guarantee.
///
/// `connect_and_load_schema` replays every migration on every schema change (ADR-0080; once,
/// every connect), so a VALIDATING `ADD CONSTRAINT` re-scans `node_event` each time. The inline CHECK it replaced never
/// re-validated anything after `CREATE TABLE`, so validating here would give the table a property
/// it never had: one stored row outside today's vocabulary — exactly what a downgrade after a
/// vocabulary widening leaves behind — makes the statement raise, db/007 abort, and **the node
/// refuse to start**, on an append-only table whose trigger blocks DELETE as well as UPDATE. There
/// is no repair short of an owner disabling the trigger and deleting a signed event.
///
/// New rows are still checked, which is the whole reason the constraint is kept (the sibling test
/// below proves that). (PR #627 review, finding 4.)
#[tokio::test]
async fn the_role_check_declines_to_re_litigate_history() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let validated: bool = c
        .query_one(
            "SELECT convalidated FROM pg_constraint
              WHERE conrelid = 'node_event'::regclass AND conname = 'node_event_role_check'",
            &[],
        )
        .await
        .expect("node_event_role_check must still exist")
        .get(0);
    assert!(
        !validated,
        "node_event_role_check must be NOT VALID: a validating constraint re-scans node_event on \
         every connect, so one row left by a downgrade after a vocabulary widening would stop this \
         node STARTING before an operator can reach the database to widen the vocabulary again \
         or drop the constraint (#627 review, finding 4)"
    );
}

/// The CHECK is still a FLOOR, not a formality.
///
/// The door's refusal is the legible, skippable one; the constraint is what still holds for a
/// caller with raw SQL — principle 12's gradient (the door is a privilege, the floor is the
/// guarantee). A reader of the guard above could reasonably conclude the CHECK is now decorative,
/// so this says otherwise in the only way that cannot rot.
#[tokio::test]
async fn the_role_check_still_refuses_a_raw_insert() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let e = c
        .execute(
            "INSERT INTO node_event
                 (node_event_id, op, author_node_id, subject_node_id, signer_key_id, role,
                  hlc_wall, hlc_counter, node_origin, signed_bytes, content_address)
             VALUES (gen_random_uuid(), 'peer', '\\x00', '\\x00', 'k', 'overlord', 1, 0, 'n',
                     '\\x01'::bytea, '\\x1220'::bytea || digest('\\x01'::bytea, 'sha256'))",
            &[],
        )
        .await
        .expect_err("the table's own CHECK must still refuse an unknown role");
    let code = e.as_db_error().map(|d| d.code().code().to_string());
    assert_eq!(
        code.as_deref(),
        Some("23514"),
        "a raw INSERT bypassing the door must still meet the CHECK: {e}"
    );
}
