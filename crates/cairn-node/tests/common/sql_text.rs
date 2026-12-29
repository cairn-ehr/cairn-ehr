//! SQL function-body text helpers for the catalogue guards — shared so two guards cannot drift.
//!
//! `late_custody_guards.rs` (#584) and `substitution_guard_covers_every_writer.rs` (#619) both read
//! function bodies out of `pg_proc` (see [`FUNCTION_BODY_SQL`]) and ask what the CODE does while
//! ignoring what the comments say. That needs one comment stripper. A stripper written twice is
//! the drift #608 was made of — one invariant spelled in two places, wrong in both at once — so it
//! was moved here, unchanged, the moment a second guard needed it.
//!
//! Include with `#[path = "common/sql_text.rs"] mod sql_text;`.
//!
//! Literal-blind, like the original: a `--` inside a string literal hides the rest of its line, and a
//! `/*` inside one hides everything up to the next `*/`. Nothing an including suite looks for may
//! follow a comment marker inside a literal: check that when you add a suite, or such a literal.
#![allow(dead_code)] // each including suite uses a different subset

/// A function's body as SQL text, for use in a query over `pg_proc p`. A `LANGUAGE sql BEGIN
/// ATOMIC ... END` function (PostgreSQL ≥ 14) keeps its body parsed in `prosqlbody` and leaves
/// `prosrc` EMPTY, so reading `prosrc` alone would hide exactly such a writer from the guards
/// (#622). `pg_get_function_sqlbody` deparses that body (NULL for every other function), and
/// `prosrc` is the body of the rest. NULL in, NULL out, so a LEFT JOIN miss stays NULL.
pub const FUNCTION_BODY_SQL: &str = "COALESCE(pg_get_function_sqlbody(p.oid), p.prosrc)";

/// The query listing every PL/pgSQL or SQL function in `public` as `(proname, body)` — the
/// catalogue both guards scan. C and internal functions have no SQL body to read.
pub fn public_sql_function_bodies() -> String {
    format!(
        "SELECT p.proname, {FUNCTION_BODY_SQL} FROM pg_proc p \
           JOIN pg_namespace n ON n.oid = p.pronamespace \
           JOIN pg_language l ON l.oid = p.prolang \
          WHERE n.nspname = 'public' AND l.lanname IN ('plpgsql', 'sql')"
    )
}

/// The body with its SQL comments removed: `--` line comments and `/* ... */` block comments.
/// **Pure, and literal-blind.**
///
/// One left-to-right pass, because the two comment kinds hide each other and the order matters:
/// a `/*` inside a line comment opens nothing (our own SQL writes `-- ... db/*.sql ...` in
/// function bodies), and a `--` inside a block comment is just comment text. Stripping block
/// comments first and line comments second would get the first case wrong and swallow real code.
///
/// Block comments NEST in Postgres (`/* a /* b */ still comment */`), so a depth counter tracks
/// them; a comment is replaced by one space because it separates tokens exactly as a space does.
/// An unterminated block comment swallows the rest of the body — Postgres would refuse such a
/// body anyway.
///
/// Literal-blind: there is no awareness of string or dollar-quoted literals, so a `--` inside a
/// literal hides the rest of that line and a `/*` inside one hides everything up to its `*/`.
pub fn without_sql_comments(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    // > 0 while inside a block comment; counts how many `/*` are still open.
    let mut block_depth = 0usize;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("/*") {
            // Checked first so a `/*` opens (or nests) a block comment wherever it starts —
            // unless an earlier `--` on this line already skipped it (the branch below).
            block_depth += 1;
            rest = after;
        } else if block_depth > 0 {
            if let Some(after) = rest.strip_prefix("*/") {
                block_depth -= 1;
                if block_depth == 0 {
                    out.push(' ');
                }
                rest = after;
            } else {
                rest = without_first_char(rest);
            }
        } else if let Some(after) = rest.strip_prefix("--") {
            // Skip to the end of the line, keeping the newline itself.
            rest = after.find('\n').map_or("", |at| &after[at..]);
        } else {
            let mut chars = rest.chars();
            if let Some(ch) = chars.next() {
                out.push(ch);
            }
            rest = chars.as_str();
        }
    }
    out
}

/// `text` without its first character (UTF-8 aware, so a multi-byte character such as an em dash
/// in a comment is never split). **Pure.**
fn without_first_char(text: &str) -> &str {
    let mut chars = text.chars();
    chars.next();
    chars.as_str()
}

/// Uppercase with every whitespace run collapsed to one space, so `insert  into\n event_clear`
/// matches. **Pure.**
pub fn normalised(body: &str) -> String {
    without_sql_comments(body)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase()
}

/// Does this body `INSERT` into `table`? **Pure.**
///
/// The table name must be followed by a space or `(`, so `node_event_quarantine` (a pen written
/// from Rust, not a door) never matches `node_event`. A `public.`-qualified write counts too.
/// Asked of the [`normalised`] body, so prose about an INSERT is not one.
///
/// Here rather than in the guard that first needed it because a second guard now derives a
/// writer set from it (`node_door_input_guards.rs`, #634), and two spellings of "writes this
/// table" would be two inventories of the doors.
pub fn inserts_into(body: &str, table: &str) -> bool {
    let n = normalised(body);
    let table = table.to_uppercase();
    [
        format!("INSERT INTO {table} "),
        format!("INSERT INTO {table}("),
        format!("INSERT INTO PUBLIC.{table} "),
        format!("INSERT INTO PUBLIC.{table}("),
    ]
    .iter()
    .any(|needle| n.contains(needle.as_str()))
}
