//! #634 — every `::` cast inside a node door is one somebody has LOOKED at.
//!
//! `node_door_input_guards.rs::no_node_door_casts_to_uuid_bare` stops a bare `::uuid`, the cast
//! #621 was filed about. Its doc claimed to cover "the cast nobody has written yet", and it does
//! not: a future `(v_payload ->> 'expires_at')::timestamptz` or `(v_payload ->> 'weight')::int`
//! on a peer-supplied field raises `22007` / `22P02` exactly as the uuid cast did. Since #621 the
//! puller PENS that instead of freezing the link, so it is no longer an outage — but it is still
//! a valid-looking event held in the pen under a reason that blames its bytes, waiting for a
//! human ack, where a `cairn_*_or_raise` helper would have given a legible, skippable `P0001`.
//!
//! So the rule here is an ALLOWLIST, not a blacklist: each door body may contain only the casts
//! listed in [`KNOWN_CASTS`], each with the reason it cannot fail on a peer's bytes. A cast is
//! identified by its OPERAND as well as its type, and that is the part that matters — `int` must
//! be allowed (the HLC counter), so a type-only list would wave a new `::int` on a payload field
//! straight through.
//!
//! The doors are DERIVED from the catalogue (every function that INSERTs into `node_event`), the
//! rule `substitution_guard_covers_every_writer.rs` set: a door loaded from a file nobody thought
//! to grep is still read. Comments are stripped first with the shared `sql_text` kit, because
//! db/007's own comments quote the casts they explain.
//!
//! **Honest limits.** This reads the `::` spelling and nothing else. The extractor is
//! literal-blind: a `::` inside a string literal is read as a cast, which fails CLOSED (an
//! unknown cast). The SQL-standard `CAST(x AS t)` spelling is refused outright rather than
//! parsed. Four conversions are NOT seen, and each can raise the same `22P02` / `22007`:
//!
//! * an assignment to a typed variable — `v_at timestamptz := v_payload ->> 'expires_at';`
//!   converts through text with no `::` anywhere, and is the most natural way to write it;
//! * the function spelling — `uuid(x)`, `int4(x)`, `timestamptz(x)`;
//! * a cast inside a helper the door calls — that cast is the helper's;
//! * a cast on a line after a `--` that sits inside a string literal — the comment stripper
//!   (`sql_text.rs`) drops the rest of that line.
//!
//! So this guard narrows where an unvouched conversion can hide; it does not close the question
//! (#1448 tracks the unseen spellings). What a door actually raises on a malformed field is
//! `node_door_refusals_are_p0001.rs`'s to prove, field by field.

#[path = "common/sql_text.rs"]
mod sql_text;

use cairn_node::db;
use sql_text::{inserts_into, normalised, public_sql_function_bodies, without_sql_comments};

/// The test database, or `None` when `$CAIRN_TEST_PG` is unset — the repo-wide self-skip,
/// policed by `tests/db_gate_actually_ran.rs`.
fn cs() -> Option<String> {
    std::env::var("CAIRN_TEST_PG").ok()
}

/// The casts a node door may contain: `(operand, type, why it cannot fail on a peer's bytes)`.
///
/// Adding a row is a DECISION, which is the point. If the operand reads anything out of the
/// signed body or its payload, the answer is almost always a `cairn_*_or_raise` helper (db/001)
/// instead of a new row — the helper raises `P0001`, which the puller skips and a later build
/// can still admit.
const KNOWN_CASTS: [(&str, &str, &str); 4] = [
    (
        "(b -> 'hlc' ->> 'wall')",
        "bigint",
        "the HLC wall: cairn_body parses the body through cairn_event::Hlc, which types it i64, \
         so a body that reaches the door always casts \
         (node_door_input_guards.rs::the_hlc_casts_rest_on_cairn_events_types pins that)",
    ),
    (
        "(b -> 'hlc' ->> 'counter')",
        "int",
        "the HLC counter: typed i32 by the same struct, same premise",
    ),
    (
        "(extract(epoch FROM clock_timestamp()) * 1000)",
        "bigint",
        "this node's own clock in milliseconds: no peer bytes in it",
    ),
    (
        "'\\x1220'",
        "bytea",
        "the sha2-256 multihash prefix: a literal",
    ),
];

/// The expression the `::` at byte `at` is applied to, with whitespace runs collapsed. **Pure.**
///
/// A cast binds to the primary expression on its left: a parenthesised group (taken with any
/// function name directly in front of it, so `f(x)::t` reads as `f(x)`), or else a single token.
fn operand_before(body: &str, at: usize) -> String {
    let before = body[..at].trim_end();
    let start = if before.ends_with(')') {
        // Walk left to the `(` that balances the closing one.
        let mut depth = 0usize;
        let open = before
            .char_indices()
            .rev()
            .find_map(|(i, c)| {
                match c {
                    ')' => depth += 1,
                    '(' => depth -= 1,
                    _ => {}
                }
                (depth == 0).then_some(i)
            })
            .unwrap_or(0);
        before[..open]
            .trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.')
            .len()
    } else {
        before
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
            .map_or(0, |(i, c)| i + c.len_utf8())
    };
    before[start..]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Every `::` cast in `body`, as `(operand, type)`. **Pure.**
///
/// The type is the identifier after `::`, lowercased; Postgres allows whitespace between. A type
/// this cannot read — a quoted identifier — comes back EMPTY, which is on no allowlist, so an
/// unreadable cast fails closed.
fn casts(body: &str) -> Vec<(String, String)> {
    body.match_indices("::")
        .map(|(at, _)| {
            let ty: String = body[at + 2..]
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            (operand_before(body, at), ty.to_lowercase())
        })
        .collect()
}

#[test]
fn the_extractor_reads_every_spelling_of_a_cast() {
    let cast = |operand: &str, ty: &str| (operand.to_string(), ty.to_string());
    // The four shapes the doors hold today, one of them broken across lines.
    assert_eq!(
        casts(
            "PERFORM f((b -> 'hlc'\n      ->> 'wall')::bigint, (b -> 'hlc' ->> 'counter')::int);"
        ),
        [
            cast("(b -> 'hlc' ->> 'wall')", "bigint"),
            cast("(b -> 'hlc' ->> 'counter')", "int"),
        ]
    );
    assert_eq!(
        casts("IF x > (extract(epoch FROM clock_timestamp()) * 1000)::bigint + d THEN"),
        [cast(
            "(extract(epoch FROM clock_timestamp()) * 1000)",
            "bigint"
        )]
    );
    assert_eq!(
        casts("v_ca := '\\x1220'::bytea || digest(p, 'sha256');"),
        [cast("'\\x1220'", "bytea")]
    );
    // The ones nobody has written yet: a payload field, spaced and cased as Postgres allows, a
    // function call's result, and a type the extractor cannot read (empty, so never allowed).
    assert_eq!(
        casts("v := (v_payload ->> 'expires_at') :: TimestampTZ;"),
        [cast("(v_payload ->> 'expires_at')", "timestamptz")]
    );
    assert_eq!(
        casts("v := v_text::int;"),
        [cast("v_text", "int")],
        "a bare token is its own operand — and `int` being allowed for the HLC counter must \
         not allow THIS"
    );
    assert_eq!(
        casts("v := nullif(v_payload ->> 'n', '')::\"Odd\";"),
        [cast("nullif(v_payload ->> 'n', '')", "")]
    );
    assert!(casts("RAISE EXCEPTION 'door: % is not valid', v;").is_empty());
}

#[tokio::test]
async fn every_cast_in_a_node_door_is_a_known_one() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let rows = c
        .query(public_sql_function_bodies().as_str(), &[])
        .await
        .unwrap();
    let doors: Vec<(String, String)> = rows
        .iter()
        .filter(|r| inserts_into(r.get::<_, &str>(1), "node_event"))
        .map(|r| (r.get(0), without_sql_comments(r.get::<_, &str>(1))))
        .collect();
    // Non-vacuity: a derivation that found no door would pass over anything (#586's lesson).
    // The exact set is pinned in node_door_input_guards.rs; three is today's count.
    assert!(
        doors.len() >= 3,
        "expected at least the three node_event doors, found {:?}",
        doors.iter().map(|(name, _)| name).collect::<Vec<_>>()
    );

    for (door, body) in &doors {
        let found = casts(body);
        // And the extractor must SEE this door's casts: every door reads the clock.
        assert!(
            found.len() >= 2,
            "{door}: found only {found:?} — every node door casts the HLC wall and counter, so \
             the extractor has stopped seeing the code. The guard, not the door, is what to fix."
        );
        let unknown: Vec<&(String, String)> = found
            .iter()
            .filter(|(operand, ty)| {
                !KNOWN_CASTS
                    .iter()
                    .any(|(known_operand, known_ty, _)| operand == known_operand && ty == known_ty)
            })
            .collect();
        assert!(
            unknown.is_empty(),
            "{door} contains a cast nobody has vouched for: {unknown:?} (operand, type). If the \
             operand comes from the signed body or its payload, a value that does not parse \
             raises PostgreSQL's own code — not a verdict — and the event is penned for a human \
             to ack where a P0001 would have been skipped and later admitted (#621, #634). Route \
             it through a cairn_*_or_raise helper (db/001). Only if it truly cannot fail on a \
             peer's bytes, add it to KNOWN_CASTS with the reason."
        );
        let n = normalised(body);
        assert!(
            !n.contains("CAST(") && !n.contains("CAST ("),
            "{door} uses the CAST(x AS t) spelling, which this guard does not parse. Write it \
             as x::t so it is checked against KNOWN_CASTS."
        );
    }
}
