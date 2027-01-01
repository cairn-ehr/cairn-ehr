//! The repo's schema generation — the single number both loaders report (issue #188).
//!
//! # Why this lives in `cairn-event` and not beside a loader
//!
//! Two binaries replay `db/*.sql` into a database, and they do **not** replay the same
//! set:
//!
//!   * `cairn-node` (`db::connect_and_load_schema`) embeds the FULL migration list;
//!   * `cairn-sync` (`init` → `load_schema`) embeds a deliberate SUBSET — 15 of the 39
//!     files today, skipping `007`, `009`, `010`–`019`, `022`–`025`, `028`, `030`–`035`.
//!     That subset is a load-bearing guarantee in its own right (issue #198: it must
//!     satisfy both write doors standing alone), so it must stay free to lag.
//!
//! The #188 downgrade guard compares "the generation this binary carries" against the
//! generation recorded in the database. If each loader derived that number from *its own
//! list*, the two binaries would disagree the moment a migration landed in one list only
//! — which is the normal case, since most new migrations are clinical or node-only and
//! never enter cairn-sync's subset. Concretely: a node-only `db/040_*` (a future migration
//! neither loader's subset happens to carry) would make `cairn-node` report 40 and stamp
//! every database it touches at 40, while `cairn-sync` still reports 39 — so `cairn-sync
//! init` refuses every database in the fleet and the federation daemon stops. A downgrade
//! guard that bricks the sync daemon is worse than no guard.
//!
//! So the generation is a property of **the repo build**, not of a loader's subset: one
//! constant, used by both doors. Each loader still replays only its own list; they just
//! agree on which generation of the schema that build came from.
//!
//! # Why a constant, and what keeps it honest
//!
//! It is hand-maintained by exactly one line — and `schema_generation.rs`'s companion
//! guard (`crates/cairn-event/tests/schema_generation.rs`) reads `db/` at test time and
//! fails if this constant is not the newest migration's numeric prefix. Forgetting to
//! bump it when adding the next `db/*.sql` file is therefore a CI failure, not a silent
//! drift. That is the same register-and-guard discipline the twin-check registry uses
//! (ADR-0048): a hand-written value is safe when a test derives the truth independently.
//!
//! This is a node-LOCAL operational number. It never appears in a signed body and never
//! travels the wire core (principle 12) — it lives here only because `cairn-event` is the
//! crate both loaders already depend on.

/// The numeric prefix of the newest migration in `db/`
/// (`db/099_reattribution_sheet.sql` → 99).
///
/// Bump this in the same commit that adds a `db/*.sql` file; the guard test enforces it.
pub const SCHEMA_GENERATION: i32 = 99;

/// The oldest schema generation an older reference-UI window may run against (#909 slice C1).
///
/// A window built at generation G keeps working against a database stamped at any generation
/// whose floor is <= G. Raise it ONLY when a change would make an old window misbehave, and
/// record the raise in [`WINDOW_FLOOR_LEDGER`] in the same commit (the tests enforce this).
pub const WINDOW_FLOOR_GENERATION: i32 = 99;

/// One row of the floor ledger: at `generation`, the floor stood at `floor`, and why.
pub struct FloorEntry {
    pub generation: i32,
    pub floor: i32,
    pub why: &'static str,
    /// Set exactly when this entry RAISES the floor: what an old window would miss.
    pub old_window_misses: Option<&'static str>,
}

/// The history of the floor, oldest first; the last entry is the current generation.
pub const WINDOW_FLOOR_LEDGER: &[FloorEntry] = &[
    FloorEntry {
        generation: 85,
        floor: 85,
        why: "the first generation that records a floor; older windows know only the exact check",
        old_window_misses: Some("this node's update notices"),
    },
    FloorEntry {
        generation: 86,
        floor: 85,
        why: "adds the release store and its read-only doors; no window renders a new state",
        old_window_misses: None,
    },
    FloorEntry {
        generation: 87,
        floor: 85,
        why: "adds a set-returning attester door for the note reads; db/065's one-event door stays",
        old_window_misses: None,
    },
    FloorEntry {
        generation: 88,
        floor: 85,
        why: "adds the synthetic-patient mark and its reads (ADR-0115). No window shows the mark \
              yet, so the floor stays: raising it now would lock every terminal out with no \
              newer window to move to. It is OWED a raise by the slice that gives the window \
              the band, because an older window shows a training patient as a real one",
        old_window_misses: None,
    },
    FloorEntry {
        generation: 89,
        floor: 89,
        why: "moves the matcher's table writes off cairn_agent to cairn_matcher (#1227); a window \
              settles a match proposal only through db/089's doors, and an older window, which \
              updates the table directly, would have every link judgement refused. Generation \
              88's owed raise (the synthetic band) is NOT paid by this one: no window shows the \
              band yet",
        old_window_misses: Some("recording a link or a \"different people\" judgement"),
    },
    FloorEntry {
        generation: 90,
        floor: 90,
        why: "the raise generation 88 owed (ADR-0115). The window now shows a synthetic \
              patient's band and marks, and can register a training patient through db/090's \
              door. A window built before this shows a training patient as a real person, \
              with nothing on screen to say otherwise, so it is told to take its update \
              before it opens another chart",
        old_window_misses: Some("which patients are synthetic"),
    },
    FloorEntry {
        generation: 91,
        floor: 90,
        why: "not raised: db/091 (reattribution, ADR-0118) adds an event, its floor and an \
              overlay the projections read, and no door or view the window calls changes. A \
              window built before it shows a moved note on the chart it was moved to, because \
              the window reads the projections. The raise is owed when the window draws the \
              moved-note marks (slice 5)",
        old_window_misses: None,
    },
    FloorEntry {
        generation: 92,
        floor: 90,
        why: "not raised: db/092 (the countersigner right, ADR-0119) only ADDS doors — a token \
              door and the prior it signs over, which no window calls yet (the superuser panel's \
              toggle is slice 5) — and widens the registry's op list. Nothing an older window \
              calls changes",
        old_window_misses: None,
    },
    FloorEntry {
        generation: 93,
        floor: 90,
        why: "not raised: db/093 (a move that waits for its countersign) adds two event types, \
              their tables and two appliers (countersign, withdraw), and makes db/091's applier \
              wait for a `needs` 1 move. It adds no door and changes none an older window calls",
        old_window_misses: None,
    },
    FloorEntry {
        generation: 94,
        floor: 90,
        why: "not raised: db/094 (this node's doors for a move's tier and its follow-ups) adds \
              three window reads (cairn_reattribution_needs, cairn_reattribution_tier3, \
              cairn_reattribution_pending) and replaces refusals inside submit_event. It \
              removes no door an older window calls",
        old_window_misses: None,
    },
    FloorEntry {
        generation: 95,
        floor: 90,
        why: "not raised: db/095 adds no column or door an older window calls. A window \
              older than 95 still counts the allergy events it cannot read by the chart each \
              was signed under: a moved unreadable allergy event is counted on the chart it \
              left, and not on the chart it is on now",
        old_window_misses: None,
    },
    FloorEntry {
        generation: 96,
        floor: 90,
        why: "not raised: db/096 adds no column or door an older window calls. A window \
              older than 96 reads a moved line's old sign-off as stale and its \
              sealed-medication count on the chart each event is on now, both from the \
              database",
        old_window_misses: None,
    },
    FloorEntry {
        generation: 97,
        floor: 97,
        why: "raised: the window draws a moved note's marks from db/097. A window older than 97 \
              shows a note moved to a chart with nothing saying it came from another, and \
              nothing on the chart it left",
        old_window_misses: Some("that a note was moved from or to another patient's chart"),
    },
    FloorEntry {
        generation: 98,
        floor: 98,
        why: "raised: the window draws who countersigned a move and since when, a declined or \
              taken-back move, and a move in effect with no countersignature that counts, from \
              db/097's new keys and db/098. A window older than 98 names only the filer and the \
              filing time and shows nothing for the rest",
        old_window_misses: Some(
            "who countersigned a move and since when it has been in effect, that a move was \
             declined or taken back, and that a move is in effect with no countersignature that \
             counts",
        ),
    },
    FloorEntry {
        generation: 99,
        floor: 99,
        why: "raised: the window's move sheet reads db/099, and a window calls no door older than \
              its floor. A window older than 99 moves one note at a time and cannot move an \
              allergy or a medication line at all",
        old_window_misses: Some(
            "moving allergies and medications entered on the wrong chart, and moving several \
             entries with one signature",
        ),
    },
];

/// What an old window misses because of the raise that set today's floor: the
/// `old_window_misses` of the FIRST ledger entry whose floor equals [`WINDOW_FLOOR_GENERATION`].
pub fn latest_floor_reason() -> Option<&'static str> {
    WINDOW_FLOOR_LEDGER
        .iter()
        .find(|e| e.floor == WINDOW_FLOOR_GENERATION)
        .and_then(|e| e.old_window_misses)
}

/// Advisory-lock key (ASCII `"CARNLOAD"`) serializing a loader's whole
/// check→replay→stamp sequence against every other loader on the same database.
///
/// Without it the #188 downgrade guard is check-then-act: an old and a new binary
/// connecting together can interleave so the old one reads a stale generation,
/// passes the check, and still `CREATE OR REPLACE`s the newer safety floor away
/// while (or after) the new one loads. Both loaders take this SESSION-level lock
/// (blocking — a concurrent loader waits its turn, then re-reads the now-current
/// record) before the guard check and release it after the stamp; an error path
/// releases it when the session closes. Distinct from the test-only `"CARN"`
/// serialization key, which belongs to the test harness, not the product path.
pub const SCHEMA_LOAD_LOCK: i64 = 0x4341_524E_4C4F_4144;

/// The numeric prefix of a migration name — `"038_node_schema"` → `Some(38)`.
///
/// Pure and total: anything that does not begin with a run of digits followed by `_`
/// yields `None` rather than panicking, so callers scanning a directory can skip
/// unrelated files instead of aborting the process.
pub fn migration_prefix(name: &str) -> Option<i32> {
    let (prefix, _rest) = name.split_once('_')?;
    prefix.parse().ok()
}

/// The newest (highest) migration prefix in a list of migration names.
///
/// `None` for an empty list or one containing no recognizable prefixes. Used by the
/// loader-completeness guards, never by the downgrade guard itself — see the module
/// docs for why a loader must not derive its generation from its own list.
pub fn newest_migration_prefix<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<i32> {
    names.into_iter().filter_map(migration_prefix).max()
}

/// A fingerprint of EXACTLY the migration texts a loader replays, in replay order (#726).
///
/// # Why it exists
///
/// `cairn-node` used to replay every `db/*.sql` on every connect. Each replay is idempotent,
/// but idempotent is not lock-free: `CREATE OR REPLACE VIEW`, `DROP TRIGGER IF EXISTS` +
/// `CREATE TRIGGER`, `ALTER TABLE … ADD COLUMN IF NOT EXISTS` and `CREATE INDEX IF NOT EXISTS`
/// all take strong table locks even when they change nothing (measured: ACCESS EXCLUSIVE on
/// `event_log` and 20 other tables, plus 34 views). Each such lock waits behind any open
/// reader, and every clinical write then queues behind the waiting lock. So the loader records
/// this hash after a successful replay and skips the replay on a later connect whose hash
/// matches: nothing changed, so there is nothing to lock.
///
/// # Why a content hash and not the generation number
///
/// [`SCHEMA_GENERATION`] changes only when a NEW file lands. An in-place edit of an existing
/// function body (a floor fix to `db/005`, say) leaves it alone, so a generation-gated replay
/// would never deliver that fix to an existing database. A hash of the bytes sees every edit.
///
/// # The encoding
///
/// Each entry contributes its name and its body, each preceded by its length as a u64
/// little-endian, so no two different lists can produce the same byte stream by moving a
/// boundary (`("ab","c")` vs `("a","bc")`). Order is part of the input: the loader replays in
/// list order, so a reordered list is a different schema. Pure: no I/O, no clock.
pub fn schema_content_hash<'a>(entries: impl IntoIterator<Item = (&'a str, &'a str)>) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for (name, body) in entries {
        for part in [name, body] {
            h.update((part.len() as u64).to_le_bytes());
            h.update(part.as_bytes());
        }
    }
    h.finalize().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_prefix_reads_the_leading_number() {
        assert_eq!(migration_prefix("038_node_schema"), Some(38));
        assert_eq!(migration_prefix("001_envelope"), Some(1));
    }

    #[test]
    fn migration_prefix_is_total_on_unrecognized_names() {
        // A directory scan must be able to skip these, not panic.
        assert_eq!(migration_prefix("README"), None);
        assert_eq!(migration_prefix("notes_about_007"), None);
        assert_eq!(migration_prefix(""), None);
    }

    // ----- schema_content_hash (#726) -----

    #[test]
    fn schema_content_hash_is_deterministic() {
        let list = [
            ("001_a", "CREATE TABLE a();"),
            ("002_b", "CREATE TABLE b();"),
        ];
        assert_eq!(schema_content_hash(list), schema_content_hash(list));
    }

    #[test]
    fn schema_content_hash_changes_on_any_byte_of_any_body() {
        // The whole point (#726): an IN-PLACE edit of an existing function body changes no
        // generation number, so the hash is the only thing that can see it.
        let before = [("005_submit", "CREATE FUNCTION f() ... RAISE;")];
        let after = [("005_submit", "CREATE FUNCTION f() ... RAISE; ")];
        assert_ne!(schema_content_hash(before), schema_content_hash(after));
    }

    #[test]
    fn schema_content_hash_changes_on_rename_reorder_and_addition() {
        let base = [("001_a", "x"), ("002_b", "y")];
        let renamed = [("001_a", "x"), ("002_c", "y")];
        let reordered = [("002_b", "y"), ("001_a", "x")];
        let added = [("001_a", "x"), ("002_b", "y"), ("003_c", "")];
        let h = schema_content_hash(base);
        assert_ne!(
            h,
            schema_content_hash(renamed),
            "a rename is a different schema"
        );
        assert_ne!(
            h,
            schema_content_hash(reordered),
            "replay order is part of the schema"
        );
        assert_ne!(
            h,
            schema_content_hash(added),
            "even an empty new file counts"
        );
    }

    #[test]
    fn schema_content_hash_cannot_be_fooled_by_moving_a_boundary() {
        // Length-prefixing makes the encoding unambiguous: without it, ("ab","c") and
        // ("a","bc") would hash the same concatenated bytes.
        assert_ne!(
            schema_content_hash([("001_x", "ab"), ("002_y", "c")]),
            schema_content_hash([("001_x", "a"), ("002_y", "bc")])
        );
        assert_ne!(
            schema_content_hash([("001_xa", "b")]),
            schema_content_hash([("001_x", "ab")])
        );
    }

    #[test]
    fn newest_migration_prefix_takes_the_maximum_not_the_last() {
        // Deliberately unsorted: the newest generation is the highest prefix, which is
        // NOT the same as "whatever entry happens to sit last in the list".
        let names = ["020_apply_remote_event", "037_born_sealed", "001_envelope"];
        assert_eq!(newest_migration_prefix(names), Some(37));
        assert_eq!(newest_migration_prefix([]), None);
    }

    // ----- the window floor ledger (#909 slice C1) -----

    #[test]
    fn ledger_ends_at_the_current_generation() {
        assert_eq!(
            WINDOW_FLOOR_LEDGER.last().unwrap().generation,
            SCHEMA_GENERATION
        );
    }

    #[test]
    fn ledger_floor_is_the_constant() {
        assert_eq!(
            WINDOW_FLOOR_LEDGER.last().unwrap().floor,
            WINDOW_FLOOR_GENERATION
        );
    }

    #[test]
    fn ledger_is_ordered_and_floors_never_fall() {
        for pair in WINDOW_FLOOR_LEDGER.windows(2) {
            assert!(
                pair[0].generation < pair[1].generation,
                "generations strictly increase"
            );
            assert!(pair[0].floor <= pair[1].floor, "a floor never falls");
        }
        for e in WINDOW_FLOOR_LEDGER {
            assert!(
                e.floor <= e.generation,
                "a floor cannot exceed its generation"
            );
        }
    }

    #[test]
    fn a_raise_names_what_an_old_window_misses() {
        let mut prev: Option<i32> = None;
        for e in WINDOW_FLOOR_LEDGER {
            let raised = prev.is_none_or(|p| e.floor > p);
            assert_eq!(
                e.old_window_misses.is_some(),
                raised,
                "generation {}",
                e.generation
            );
            prev = Some(e.floor);
        }
    }

    #[test]
    fn every_entry_says_why() {
        for e in WINDOW_FLOOR_LEDGER {
            assert!(!e.why.trim().is_empty(), "generation {}", e.generation);
        }
    }

    #[test]
    fn the_latest_floor_reason_is_the_raise_that_set_todays_floor() {
        assert_eq!(
            latest_floor_reason(),
            Some(
                "who countersigned a move and since when it has been in effect, that a move was \
                 declined or taken back, and that a move is in effect with no countersignature \
                 that counts"
            )
        );
    }
}
