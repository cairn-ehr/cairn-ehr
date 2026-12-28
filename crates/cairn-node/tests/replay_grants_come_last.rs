//! #1074 — in a migration, a table's GRANT or REVOKE comes after every statement that locks it.
//!
//! THE FAILURE THIS CLOSES. The schema replay now and then deadlocked with autovacuum (`40P01`):
//! a CI flake, and on a live node an upgrade that would fail at connect.
//!
//!   1. The migration runs `GRANT SELECT ON t`. That rewrites t's `pg_class` row and takes NO
//!      lock on t.
//!   2. Autovacuum starts `ANALYZE t`. It takes its lock on t, then waits for our uncommitted
//!      `pg_class` row, which it must update too.
//!   3. The migration runs `CREATE INDEX IF NOT EXISTS … ON t`. That needs a lock on t (even when
//!      the index exists), which ANALYZE holds. Each now waits for the other.
//!
//! PostgreSQL cancels an autovacuum that merely blocks somebody, but not one in a true deadlock,
//! and our side was the one that failed. With the GRANT last there is no step 2: either the
//! migration already holds a lock that keeps ANALYZE out, or it waits for ANALYZE while ANALYZE
//! waits for nothing of ours.
//!
//! The rule is per transaction (a `COMMIT;` releases both kinds of wait) and per table. It needs
//! no database. NOT covered: a GRANT or a lock built as text and run by plpgsql `EXECUTE`.
#[path = "common/sql_text.rs"]
mod sql_text;

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

/// Every `db/*.sql`, comments removed, in replay order. `db/tests/` is not descended into.
fn migrations() -> Vec<(String, String)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../db");
    let mut out: Vec<(String, String)> = fs::read_dir(dir)
        .expect("read db/")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "sql"))
        .map(|p| {
            let sql = fs::read_to_string(&p).expect("read sql");
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            (name, sql_text::without_sql_comments(&sql))
        })
        .collect();
    out.sort();
    out
}

/// One statement as lower-case words, punctuation dropped and `public.` removed.
fn words(statement: &str) -> Vec<String> {
    statement
        .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase().trim_start_matches("public.").to_string())
        .collect()
}

/// The first word at or after `from` that names one of `tables`, skipping `IF EXISTS`/`ONLY`.
fn table_at(w: &[String], from: usize, tables: &BTreeSet<String>) -> Option<String> {
    w.iter()
        .skip(from)
        .find(|x| !["if", "not", "exists", "only"].contains(&x.as_str()))
        .filter(|x| tables.contains(*x))
        .cloned()
}

/// The tables `CREATE TABLE` makes in this text.
fn created_tables(sql: &str) -> BTreeSet<String> {
    let w = words(sql);
    (0..w.len())
        .filter(|&i| w[i] == "create" && w.get(i + 1).is_some_and(|x| x == "table"))
        .filter_map(|i| {
            w[i + 2..]
                .iter()
                .find(|x| !["if", "not", "exists"].contains(&x.as_str()))
                .cloned()
        })
        .collect()
}

/// The tables whose privileges this statement changes (functions, schemas etc. are not tables).
fn granted(w: &[String], tables: &BTreeSet<String>) -> Vec<String> {
    let Some(start) = w.iter().position(|x| x == "grant" || x == "revoke") else {
        return vec![];
    };
    let Some(on) = w[start..].iter().position(|x| x == "on").map(|p| start + p) else {
        return vec![];
    };
    if ["function", "schema", "sequence", "all", "database"]
        .contains(&w.get(on + 1).map_or("", String::as_str))
    {
        return vec![];
    }
    w[on + 1..]
        .iter()
        .take_while(|x| *x != "to" && *x != "from")
        .filter(|x| tables.contains(*x))
        .cloned()
        .collect()
}

/// The tables this statement takes a lock on that ANALYZE's own lock conflicts with.
fn locked(w: &[String], tables: &BTreeSet<String>) -> Vec<String> {
    let mut out = Vec::new();
    for i in 0..w.len() {
        let next = |n: usize| w.get(i + n).map_or("", String::as_str);
        match w[i].as_str() {
            // ALTER / DROP / LOCK / TRUNCATE TABLE t
            "alter" | "drop" | "lock" | "truncate" if next(1) == "table" => {
                out.extend(table_at(w, i + 2, tables));
            }
            // COMMENT ON TABLE t
            "comment" if next(1) == "on" && next(2) == "table" => {
                out.extend(table_at(w, i + 3, tables));
            }
            // CREATE [UNIQUE] INDEX, CREATE [CONSTRAINT] TRIGGER, DROP TRIGGER, … POLICY: … ON t.
            // `take(3)` spans `CREATE OR REPLACE TRIGGER` without reading into a function body.
            "create" | "drop"
                if w[i + 1..]
                    .iter()
                    .take(3)
                    .any(|x| ["index", "trigger", "policy"].contains(&x.as_str())) =>
            {
                if let Some(on) = w[i..].iter().position(|x| x == "on") {
                    out.extend(table_at(w, i + on + 1, tables));
                }
            }
            // A foreign key locks the table it points at.
            "references" => out.extend(table_at(w, i + 1, tables)),
            _ => {}
        }
    }
    out
}

/// Every `(table, statement)` where a table is locked after its privileges changed in the same
/// transaction. **Pure.**
fn hazards(sql: &str, tables: &BTreeSet<String>) -> Vec<(String, String)> {
    let mut changed: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::new();
    // Splitting on `;` also splits plpgsql bodies, which is wanted: a DO block's ALTER TABLE
    // takes the same lock as a bare one.
    for statement in sql.split(';') {
        let w = words(statement);
        if w == ["commit"] {
            changed.clear();
            continue;
        }
        for t in locked(&w, tables) {
            if changed.contains(&t) {
                out.push((t, w.iter().take(8).cloned().collect::<Vec<_>>().join(" ")));
            }
        }
        changed.extend(granted(&w, tables));
    }
    out
}

#[test]
fn no_migration_locks_a_table_after_changing_its_privileges() {
    let files = migrations();
    let tables: BTreeSet<String> = files.iter().flat_map(|(_, s)| created_tables(s)).collect();
    // Anti-vacuity: the walk found the schema, and the reader sees its grants and its locks.
    assert!(files.len() > 90 && tables.len() > 90, "db/ was not read");
    let (mut grants, mut locks) = (0, 0);
    for (_, sql) in &files {
        for s in sql.split(';') {
            grants += granted(&words(s), &tables).len();
            locks += locked(&words(s), &tables).len();
        }
    }
    assert!(grants > 60 && locks > 100, "{grants} grants, {locks} locks");

    let offenders: Vec<String> = files
        .iter()
        .flat_map(|(name, sql)| {
            hazards(sql, &tables)
                .into_iter()
                .map(move |(t, s)| format!("db/{name}: `{t}` is locked by `{s} …`"))
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "these statements lock a table AFTER a GRANT or REVOKE on it in the same transaction, \
         which can deadlock with autovacuum (#1074). Move the GRANT/REVOKE below the table's \
         last index, trigger or ALTER:\n  {}",
        offenders.join("\n  ")
    );
}

/// The reader itself: each shape it must catch, and each it must leave alone.
#[test]
fn the_reader_tells_the_hazard_from_its_neighbours() {
    let tables: BTreeSet<String> = ["t", "u"].map(String::from).into();
    let count = |sql: &str| hazards(sql, &tables).len();
    for bad in [
        "GRANT SELECT ON t TO r; CREATE INDEX IF NOT EXISTS i ON t (a);",
        "GRANT SELECT ON public.t TO r; CREATE UNIQUE INDEX i ON public.t (a);",
        "REVOKE ALL ON u, t FROM PUBLIC; ALTER TABLE t ADD COLUMN IF NOT EXISTS b int;",
        "GRANT SELECT ON t TO r; DO $$ BEGIN IF x THEN ALTER TABLE ONLY t DROP COLUMN b; END IF; END $$;",
        "GRANT SELECT ON t TO r; DROP TRIGGER IF EXISTS g ON t;",
        "GRANT SELECT ON t TO r; CREATE CONSTRAINT TRIGGER g AFTER INSERT ON t EXECUTE FUNCTION f();",
        "GRANT SELECT ON t TO r; COMMENT ON TABLE t IS 'x';",
        "GRANT SELECT ON t TO r; CREATE TABLE u (a int REFERENCES t);",
    ] {
        assert_eq!(count(bad), 1, "must be caught: {bad}");
    }
    for good in [
        "CREATE INDEX i ON t (a); GRANT SELECT ON t TO r;",
        "GRANT SELECT ON u TO r; CREATE INDEX i ON t (a);",
        "GRANT SELECT ON t TO r; COMMIT; BEGIN; CREATE INDEX i ON t (a);",
        "REVOKE EXECUTE ON FUNCTION f(t) FROM PUBLIC; CREATE INDEX i ON t (a);",
        "GRANT SELECT ON t TO r; CREATE OR REPLACE VIEW v AS SELECT * FROM t;",
    ] {
        assert_eq!(count(good), 0, "must be left alone: {good}");
    }
}
