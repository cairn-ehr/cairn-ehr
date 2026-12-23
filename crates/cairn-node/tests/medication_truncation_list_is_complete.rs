//! #340 — every `medication_*` table the migrations create is classified for test setup.
//!
//! The test setups that truncate `event_log` must also truncate each medication projection,
//! because none of them has a foreign key to `event_log` and `CASCADE` never reaches them. The
//! four setups #340 named each carried their own hand-kept copy of that list; the copies had
//! drifted apart, and one table (`medication_patient_conflict_flag`) was on none of them. They
//! now share `common::MEDICATION_PROJECTION_TABLES`, and the tables deliberately left alone are
//! named, with reasons, in `common::MEDICATION_TABLES_NOT_TRUNCATED`.
//!
//! This is a SOURCE-LEVEL guard (no DB needed), the idiom of `identity_scaffolding_shared.rs`:
//! it reads `db/*.sql`, so a new medication table fails `cargo test` until someone decides
//! which shared list it belongs on, and a list entry no migration creates fails it too. It does
//! NOT see the setups that still keep their own lists (#1423).

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

/// The names of the tables a SQL file creates: the word after `CREATE TABLE`, past any
/// `IF NOT EXISTS` and `public.` prefix. A plain line scan, which is all the migrations need:
/// each one writes `CREATE TABLE` and its name on one line.
fn created_tables(sql: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in sql.lines() {
        let lower = line.trim_start().to_ascii_lowercase();
        let Some(rest) = lower.strip_prefix("create table ") else {
            continue;
        };
        let rest = rest.trim_start();
        let rest = rest
            .strip_prefix("if not exists ")
            .unwrap_or(rest)
            .trim_start();
        let rest = rest.strip_prefix("public.").unwrap_or(rest);
        let name: String = rest
            .chars()
            .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
            .collect();
        if !name.is_empty() {
            names.push(name);
        }
    }
    names
}

/// Every `medication_*` table created anywhere in the repository's `db/` migrations.
fn migration_medication_tables() -> BTreeSet<String> {
    let db_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../db");
    let mut tables = BTreeSet::new();
    for entry in fs::read_dir(&db_dir).expect("the repository's db/ directory") {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "sql") {
            let sql = fs::read_to_string(&path).unwrap();
            tables.extend(
                created_tables(&sql)
                    .into_iter()
                    .filter(|t| t.starts_with("medication_")),
            );
        }
    }
    tables
}

#[test]
fn every_medication_table_is_classified_exactly_once() {
    let created = migration_medication_tables();
    // Anti-vacuity: a wrong db/ path would otherwise pass with nothing to check.
    assert!(
        created.contains("medication_statement"),
        "the db/ scan found no medication_statement: {created:?}"
    );

    let truncated: BTreeSet<String> = common::MEDICATION_PROJECTION_TABLES
        .iter()
        .map(|t| t.to_string())
        .collect();
    let kept: BTreeSet<String> = common::MEDICATION_TABLES_NOT_TRUNCATED
        .iter()
        .map(|(t, _)| t.to_string())
        .collect();

    let both: Vec<_> = truncated.intersection(&kept).collect();
    assert!(both.is_empty(), "on BOTH lists: {both:?}");

    let unclassified: Vec<_> = created
        .iter()
        .filter(|t| !truncated.contains(*t) && !kept.contains(*t))
        .collect();
    assert!(
        unclassified.is_empty(),
        "medication tables on neither list in tests/common/mod.rs — add each to \
         MEDICATION_PROJECTION_TABLES (derived from the log) or MEDICATION_TABLES_NOT_TRUNCATED \
         (with its reason): {unclassified:?}"
    );

    let stale: Vec<_> = truncated
        .union(&kept)
        .filter(|t| !created.contains(*t))
        .collect();
    assert!(
        stale.is_empty(),
        "listed, but no migration creates: {stale:?}"
    );
}

#[test]
fn created_tables_reads_the_migration_shapes() {
    let sql = "CREATE TABLE IF NOT EXISTS medication_given (\n\
               create table public.medication_x(id int);\n\
               -- CREATE TABLE in a comment is not at the line start\n\
               CREATE TABLE note_draft (";
    assert_eq!(
        created_tables(sql),
        ["medication_given", "medication_x", "note_draft"]
    );
}

#[test]
fn the_truncation_sql_honours_keep_and_guards_every_table() {
    let sql = common::medication_truncate_sql(&["medication_attestation"]);
    assert!(!sql.contains("medication_attestation"), "{sql}");
    for t in common::MEDICATION_PROJECTION_TABLES
        .iter()
        .filter(|t| **t != "medication_attestation")
    {
        assert!(
            sql.contains(&format!(
                "IF to_regclass('public.{t}') IS NOT NULL THEN TRUNCATE {t}; END IF;"
            )),
            "{t} missing or unguarded in {sql}"
        );
    }
}

#[test]
#[should_panic(expected = "is not in MEDICATION_PROJECTION_TABLES")]
fn a_misspelt_keep_is_refused() {
    common::medication_truncate_sql(&["medication_atestation"]);
}
