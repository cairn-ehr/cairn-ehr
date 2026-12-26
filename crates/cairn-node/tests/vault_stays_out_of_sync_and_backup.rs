//! #907: the clinicians' key vault never rides the sync plane or the backup medium.
//!
//! The vault (db/061) is key CUSTODY, not the record: each member's seed sits in
//! `vault_member.sealed`, wrapped under their passphrase. db/061 promise 1 is that the wrapped
//! key never leaves the database, because a blob that leaves is an OFFLINE brute-force target,
//! where no back-off can reach the guesser. The SQL mirror pins that no runtime role can read the
//! column by grant (db/tests/061 §5b), through any view, or through any door its source scan can
//! see (§11 — a tripwire, not a proof). The other way out is the node's own code: a sync or
//! backup path that learned to copy a `vault_*` table would carry every wrapped key to a peer or
//! onto a removable medium.
//!
//! So this guard keeps the text `vault_` out of every source file on those two planes. Today none
//! mentions it. A path that genuinely needed the vault would have to be argued for in review,
//! and would remove its file from this list with that argument beside it.

#[path = "common/sources.rs"]
mod sources;

use sources::{read_source, repo_root, source_files};
use std::path::PathBuf;

/// The sync and backup planes, as repository paths: the clinical sync crate, the backup-medium
/// crate, and cairn-node's federation-sync, backup and restore modules (each a `.rs` file plus,
/// where it has one, a directory of submodules). `capture` is on the list because `backup.rs`
/// only orchestrates: the queries that choose which rows reach the medium live there.
const PLANE_DIRS: &[&str] = &[
    "crates/cairn-sync/src",
    "crates/cairn-medium/src",
    "crates/cairn-node/src/sync",
    "crates/cairn-node/src/backup",
    "crates/cairn-node/src/capture",
    "crates/cairn-node/src/restore",
];
const PLANE_FILES: &[&str] = &[
    "crates/cairn-node/src/sync.rs",
    "crates/cairn-node/src/backup.rs",
    "crates/cairn-node/src/restore.rs",
];

/// Does this source text name a vault table or door? Every vault table (`vault_member`,
/// `vault_attempt`, `vault_terminal`, `vault_policy`) and every vault function
/// (`cairn_vault_…`) contains `vault_`. Pure, so the recogniser is tested on its own below.
fn names_the_vault(text: &str) -> bool {
    text.contains("vault_")
}

/// Every `.rs` file on the two planes. Loud on a missing path: a guard that silently scans less
/// than its list reports the same green as one that scanned it all.
fn plane_sources() -> Vec<PathBuf> {
    let root = repo_root();
    let dirs: Vec<PathBuf> = PLANE_DIRS.iter().map(|d| root.join(d)).collect();
    for d in &dirs {
        assert!(
            d.is_dir(),
            "a listed plane directory is gone: {}",
            d.display()
        );
    }
    let mut out = source_files(&dirs, &["target"], &["rs"]);
    for f in PLANE_FILES {
        let p = root.join(f);
        assert!(p.is_file(), "a listed plane file is gone: {}", p.display());
        out.push(p);
    }
    out
}

#[test]
fn the_recogniser_sees_a_vault_table_and_a_vault_door() {
    assert!(names_the_vault("SELECT sealed FROM vault_member"));
    assert!(names_the_vault(
        "client.query(\"SELECT cairn_vault_release($1, $2, $3)\")"
    ));
    assert!(!names_the_vault("a vault-free sync of event_log rows"));
}

#[test]
fn the_scan_reads_every_plane() {
    let sources = plane_sources();
    let root = repo_root();
    for d in PLANE_DIRS {
        let dir = root.join(d);
        assert!(
            sources.iter().any(|p| p.starts_with(&dir)),
            "the scan found no .rs file under {d}"
        );
    }
}

#[test]
fn no_sync_or_backup_source_names_the_vault() {
    let offenders: Vec<String> = plane_sources()
        .into_iter()
        .filter(|p| names_the_vault(&read_source(p)))
        .map(|p| p.display().to_string())
        .collect();
    assert!(
        offenders.is_empty(),
        "the vault is key custody, never synced or backed up (db/061 promise 1), but these \
         sync/backup sources name it: {offenders:?}"
    );
}
