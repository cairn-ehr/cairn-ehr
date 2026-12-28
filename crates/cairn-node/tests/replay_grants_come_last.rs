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
//! and our side was the one that failed. With the GRANT last there is no step 3: after it the
//! migration asks for no further lock on t, so ANALYZE may wait for our COMMIT but we never wait
//! for ANALYZE.
//!
//! The rule is per table and per transaction: a `COMMIT;` ends our `pg_class` row update and
//! drops our locks. Every loader sends one file as one batch, so a transaction never spans two
//! files (the matcher's test fixture commits per file to keep that true). It needs no database.
//!
//! NOT covered, none of them in `db/` today: a GRANT or a lock built as text and run by plpgsql
//! `EXECUTE`; `LOCK t` / `TRUNCATE t` without the word `TABLE`; the second and later names of
//! `DROP TABLE a, b`; `ALTER TRIGGER` / `ALTER POLICY … ON t`; `CREATE RULE`; `CREATE STATISTICS`;
//! a table made by anything but `CREATE TABLE [IF NOT EXISTS]`.
#[path = "common/sql_text.rs"]
mod sql_text;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

/// Every `db/*.sql`, comments removed, in replay order. `db/tests/` is not descended into. The
/// comment stripper is literal-blind: a `--` inside a string hides the rest of that line (today
/// two RAISE messages in db/048, and no statement).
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

/// One statement as lower-case words: punctuation dropped (`_` and `.` are kept, so `t.c` stays
/// one word) and a leading `public.` removed.
fn words(statement: &str) -> Vec<String> {
    statement
        .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase().trim_start_matches("public.").to_string())
        .collect()
}

/// Words that may stand between a statement's keyword and the name it acts on.
const FILLER: [&str; 5] = ["if", "not", "exists", "only", "concurrently"];

/// The word at `from`, after any `IF [NOT] EXISTS` / `ONLY`, when it names one of `tables`. It
/// does NOT search further along: a later table name belongs to some other clause.
fn table_at(w: &[String], from: usize, tables: &BTreeSet<String>) -> Option<String> {
    w.iter()
        .skip(from)
        .find(|x| !FILLER.contains(&x.as_str()))
        .filter(|x| tables.contains(*x))
        .cloned()
}

/// Each index's table, from `CREATE [UNIQUE] INDEX [IF NOT EXISTS] i ON t`. `DROP INDEX i` names
/// no table, so the reader needs this to know which table it locks.
fn index_tables(sql: &str, tables: &BTreeSet<String>) -> BTreeMap<String, String> {
    let w = words(sql);
    let mut out = BTreeMap::new();
    for i in 1..w.len() {
        let created =
            w[i - 1] == "create" || (w[i - 1] == "unique" && i > 1 && w[i - 2] == "create");
        if w[i] != "index" || !created {
            continue;
        }
        let rest: Vec<&String> = w[i + 1..]
            .iter()
            .filter(|x| !FILLER.contains(&x.as_str()))
            .take(3)
            .collect();
        match rest[..] {
            [name, on, table] if on == "on" && tables.contains(table) => {
                out.insert(name.clone(), table.clone());
            }
            _ => {}
        }
    }
    out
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
    let after = |n: usize| w.get(on + n).map_or("", String::as_str);
    // `ON ALL TABLES IN SCHEMA` rewrites every table's row: the widest form of the hazard.
    if after(1) == "all" && after(2) == "tables" {
        return tables.iter().cloned().collect();
    }
    if ["function", "schema", "sequence", "all", "database"].contains(&after(1)) {
        return vec![];
    }
    w[on + 1..]
        .iter()
        .take_while(|x| *x != "to" && *x != "from")
        .filter(|x| tables.contains(*x))
        .cloned()
        .collect()
}

/// The tables this statement takes a lock on that ANALYZE's own lock conflicts with, for the
/// statement shapes below (the module doc lists the ones it does not read). `indexes` is
/// [`index_tables`] over the whole schema.
fn locked(
    w: &[String],
    tables: &BTreeSet<String>,
    indexes: &BTreeMap<String, String>,
) -> Vec<String> {
    let mut out = Vec::new();
    for i in 0..w.len() {
        let next = |n: usize| w.get(i + n).map_or("", String::as_str);
        match w[i].as_str() {
            // ALTER / DROP / LOCK / TRUNCATE TABLE t
            "alter" | "drop" | "lock" | "truncate" if next(1) == "table" => {
                out.extend(table_at(w, i + 2, tables));
            }
            // COMMENT ON TABLE t, COMMENT ON COLUMN t.c
            "comment" if next(1) == "on" && (next(2) == "table" || next(2) == "column") => {
                let name = next(3);
                let table = match name.rsplit_once('.') {
                    Some((table, _column)) if next(2) == "column" => table,
                    _ => name,
                };
                out.extend(tables.get(table).cloned());
            }
            // DROP INDEX i, j: names no table, so each index is looked up. One that no file
            // creates any more (a retired index) could be on any table, so it counts as all.
            "drop" if next(1) == "index" => {
                for name in w[i + 2..].iter().filter(|x| !FILLER.contains(&x.as_str())) {
                    match indexes.get(name) {
                        Some(table) => out.push(table.clone()),
                        None if ["cascade", "restrict"].contains(&name.as_str()) => {}
                        None => out.extend(tables.iter().cloned()),
                    }
                }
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
fn hazards(
    sql: &str,
    tables: &BTreeSet<String>,
    indexes: &BTreeMap<String, String>,
) -> Vec<(String, String)> {
    let mut changed: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::new();
    // Splitting on `;` also splits plpgsql bodies, which is wanted: a DO block's ALTER TABLE
    // takes the same lock as a bare one. It splits `CREATE FUNCTION` bodies too, which do not
    // run at replay: that can only report too much, never too little.
    for statement in sql.split(';') {
        let w = words(statement);
        if w == ["commit"] {
            changed.clear();
            continue;
        }
        for t in locked(&w, tables, indexes) {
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
    let indexes: BTreeMap<String, String> = files
        .iter()
        .flat_map(|(_, s)| index_tables(s, &tables))
        .collect();
    // Anti-vacuity: the walk found the schema, and the reader sees its grants and its locks.
    // One retired `DROP INDEX` counts as every table, so `locks` must clear well over that.
    assert!(files.len() > 90 && tables.len() > 90, "db/ was not read");
    assert!(indexes.len() > 60, "{} indexes", indexes.len());
    let (mut grants, mut locks) = (0, 0);
    for (_, sql) in &files {
        for s in sql.split(';') {
            grants += granted(&words(s), &tables).len();
            locks += locked(&words(s), &tables, &indexes).len();
        }
    }
    assert!(
        grants > 60 && locks > tables.len() + 150,
        "{grants} grants, {locks} locks"
    );

    let offenders: Vec<String> = files
        .iter()
        .flat_map(|(name, sql)| {
            hazards(sql, &tables, &indexes)
                .into_iter()
                .map(move |(t, s)| format!("db/{name}: `{t}` is locked by `{s} …`"))
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "these statements lock a table AFTER a GRANT or REVOKE on it in the same transaction, \
         which can deadlock with autovacuum (#1074). Move the GRANT/REVOKE below the last \
         statement that locks the table (an index, a trigger, an ALTER, a later table's \
         REFERENCES):\n  {}",
        offenders.join("\n  ")
    );
}

/// The reader itself: each shape it must catch, and each it must leave alone.
#[test]
fn the_reader_tells_the_hazard_from_its_neighbours() {
    let tables: BTreeSet<String> = ["t", "u"].map(String::from).into();
    let indexes = index_tables(
        "CREATE UNIQUE INDEX IF NOT EXISTS i ON public.t (a);",
        &tables,
    );
    assert_eq!(indexes.get("i").map(String::as_str), Some("t"));
    let count = |sql: &str| hazards(sql, &tables, &indexes).len();
    for bad in [
        "GRANT SELECT ON t TO r; CREATE INDEX IF NOT EXISTS i ON t (a);",
        "GRANT SELECT ON public.t TO r; CREATE UNIQUE INDEX i ON public.t (a);",
        "REVOKE ALL ON u, t FROM PUBLIC; ALTER TABLE t ADD COLUMN IF NOT EXISTS b int;",
        "GRANT SELECT ON t TO r; DO $$ BEGIN IF x THEN ALTER TABLE ONLY t DROP COLUMN b; END IF; END $$;",
        "GRANT SELECT ON t TO r; DROP TRIGGER IF EXISTS g ON t;",
        "GRANT SELECT ON t TO r; CREATE CONSTRAINT TRIGGER g AFTER INSERT ON t EXECUTE FUNCTION f();",
        "GRANT SELECT ON t TO r; COMMENT ON TABLE t IS 'x';",
        "GRANT SELECT ON t TO r; CREATE TABLE u (a int REFERENCES t);",
        "GRANT SELECT ON t TO r; CREATE OR REPLACE TRIGGER g BEFORE INSERT ON t EXECUTE FUNCTION f();",
        "GRANT SELECT ON t TO r; COMMENT ON COLUMN public.t.a IS 'x';",
        "GRANT SELECT ON t TO r; DROP INDEX IF EXISTS i;",
        "GRANT SELECT ON t TO r; DROP INDEX an_index_no_file_creates;",
        "GRANT SELECT ON ALL TABLES IN SCHEMA public TO r; CREATE INDEX i ON t (a);",
    ] {
        assert_eq!(count(bad), 1, "must be caught: {bad}");
    }
    for good in [
        "CREATE INDEX i ON t (a); GRANT SELECT ON t TO r;",
        "GRANT SELECT ON u TO r; CREATE INDEX i ON t (a);",
        "GRANT SELECT ON t TO r; COMMIT; BEGIN; CREATE INDEX i ON t (a);",
        "REVOKE EXECUTE ON FUNCTION f(t) FROM PUBLIC; CREATE INDEX i ON t (a);",
        "GRANT SELECT ON t TO r; CREATE OR REPLACE VIEW v AS SELECT * FROM t;",
        "GRANT SELECT ON u TO r; COMMENT ON COLUMN t.a IS 'x';",
        "GRANT SELECT ON u TO r; DROP INDEX i;",
        "GRANT EXECUTE ON ALL FUNCTIONS IN SCHEMA public TO r; CREATE INDEX i ON t (a);",
    ] {
        assert_eq!(count(good), 0, "must be left alone: {good}");
    }
}
