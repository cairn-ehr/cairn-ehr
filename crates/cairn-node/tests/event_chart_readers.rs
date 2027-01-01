//! ADR-0118 "Consequences", pinned: every query that reads `event_log` directly is counted, per
//! file, so a NEW one fails here until someone decides which chart it needs. DB-free.
//!
//! # Why a count
//!
//! A reattribution moves an event to another chart by overlay; `event_log.patient_id` keeps the
//! SIGNED chart forever. Projections are handed the moved chart (db/005's
//! `cairn_event_as_projected`), but a query reading `event_log` itself sees the signed one. Most
//! such reads never look at `patient_id`, and of those that do, some must see the chart the event
//! reads under now (`cairn_effective_chart`: where content is shown, filed or graded) and some the
//! signed one (how the event was admitted: the first-event rule). Which is a decision per query,
//! so each file's count of `FROM`/`JOIN event_log` is pinned with the decisions already made in
//! it. A changed count is a new or removed read: classify it, then update the number.
//!
//! Counted in `db/[0-9]*.sql` with SQL comments removed, and in every shipped Rust source
//! (`sources::production_rust_files`, which includes `cairn-gui`) with `//` lines left out. The note-stream readers
//! that must read the effective chart are routed in slice 2; a reader marked "other streams"
//! reads a stream that cannot move yet, and the slice that moves that stream owes it a look.

#[path = "common/sources.rs"]
mod sources;
#[path = "common/sql_text.rs"]
mod sql_text;

/// (file, count, what its reads decide). Sorted by path.
const READERS: &[(&str, usize, &str)] = &[
    ("cairn-gui/cairn-gui-tauri/src/allergy_overlays_tests.rs", 1, "test module"),
    ("cairn-gui/cairn-gui-tauri/src/countersign_tray/mod.rs", 1, "the countersigner's tray reads each waiting move's named events by id for their types only (the kind's words), never patient_id"),
    ("cairn-gui/cairn-gui-tauri/src/link/unlink_db_tests.rs", 1, "test module"),
    ("cairn-gui/cairn-gui-tauri/src/med_list_db_tests.rs", 1, "test module"),
    ("cairn-gui/cairn-gui-tauri/src/med_stat_db_tests.rs", 2, "test module"),
    ("cairn-gui/cairn-gui-tauri/src/reattribution/after_move.rs", 1, "the medication line each of some events is on, reached by event id (what a moved line is known by after the move, and a tag on the list), never patient_id"),
    ("cairn-gui/cairn-gui-tauri/src/reattribution/move_entries_db_tests.rs", 1, "test module"),
    ("cairn-gui/cairn-gui-tauri/src/reattribution/move_set_db_tests.rs", 1, "test module"),
    ("cairn-gui/cairn-gui-tauri/src/reattribution/withdraw.rs", 1, "the threads the arrived events began, reached by event id (what an unsigned line may refer to), never patient_id"),
    ("cairn-gui/cairn-gui-tauri/src/reattribution/withdraw_unsigned_db_tests.rs", 1, "test module"),
    ("cairn-gui/cairn-gui-tauri/src/record_status/db_tests.rs", 4, "test module"),
    ("crates/cairn-node/src/allergy/read.rs", 4, "each list joins its event by id for the signer key and filters on the projection's patient_id: already effective (the unreadable count is db/095's)"),
    ("crates/cairn-node/src/event_lookup.rs", 1, "`cairn-node event` names the SIGNED chart (did my write land)"),
    ("crates/cairn-node/src/localstate_read.rs", 1, "no patient_id"),
    ("crates/cairn-node/src/medication/stat_read.rs", 3, "no patient_id"),
    ("crates/cairn-node/src/medication/version_settle_read.rs", 2, "no patient_id"),
    ("crates/cairn-node/src/note/read.rs", 3, "filters on the projection's patient_id: already effective"),
    ("crates/cairn-node/src/note/vouch.rs", 1, "no patient_id"),
    ("crates/cairn-node/src/patient/candidate_read.rs", 1, "a chart's latest photo (identity.evidence never moves): signed"),
    ("crates/cairn-node/src/reattribution_followup.rs", 4, "a move read by id for its body `from`/`to`, address and `dose_received_by` (the pending list's too), and the pending list's moves by id for the uncounted predicate (the CLI's flag), never patient_id (a move is identity-plane and never itself moves)"),
    ("crates/cairn-node/src/restore/clinical.rs", 1, "no patient_id"),
    ("crates/cairn-node/src/sensitivity/readback.rs", 1, "no patient_id"),
    ("crates/cairn-node/src/sensitivity/report.rs", 2, "no patient_id"),
    ("crates/cairn-node/src/shred.rs", 1, "the tombstone's chart: cairn_effective_chart"),
    ("crates/cairn-sync/src/main.rs", 23, "wire shipping, fingerprints, requeue's deferred-marker probe and the quarantine listing's is-it-held probe (no patient_id), the bench's note.added chart: signed"),
    ("db/001_envelope.sql", 1, "the first-event rule (#345): signed"),
    ("db/005_submit.sql", 11, "no patient_id, plus cairn_event_charts (the signed chart and every reattribution's destination) and cairn_chart_of's type check"),
    ("db/006_recall.sql", 1, "no patient_id"),
    ("db/015_globalise_twin.sql", 1, "no patient_id"),
    ("db/020_apply_remote_event.sql", 2, "no patient_id"),
    ("db/021_sync_quarantine.sql", 1, "the oldest-pin reading's is-it-held probe (#936): no patient_id"),
    ("db/030_john_doe_local_ordinal.sql", 1, "a registration-born callsign: signed"),
    ("db/034_medication_attestation.sql", 3, "no patient_id, plus the sign-off's signed chart against the chart it reads under: a sign-off given on another chart is stale"),
    ("db/037_born_sealed.sql", 3, "no patient_id; the re-fold after a shred dispatches through the heal runner"),
    ("db/039_projection_registry.sql", 1, "the rebuild scan: routed (projection_invocation_sites.rs)"),
    ("db/043_deferred_readjudication.sql", 3, "deferred sensitivity per chart: a sensitivity event never moves, signed"),
    ("db/048_sensitivity_stream.sql", 8, "effective-sensitivity: effective chart, event grades follow the event; ceremony: effective; worklist presence: signed; sealed medication count: effective"),
    ("db/049_safety_projection.sql", 2, "prospective mirror of db/048; the chart's safety list: effective"),
    ("db/050_attachment_reference_flag.sql", 3, "the chart's attachment flags: effective"),
    ("db/051_clinical_capture_source.sql", 1, "wire paging: signed bytes"),
    ("db/052_restore_doors.sql", 1, "no patient_id"),
    ("db/055_link_precedence_refold.sql", 2, "link events never move"),
    ("db/064_clinical_note.sql", 4, "rule 6a: an addendum's note on this chart, effective; cairn_note_unshown_counts gathers its candidates (signed under the charts by patient_id, moved to them by id) and counts those whose chart NOW (cairn_chart_of) is one of them: effective (#959)"),
    ("db/065_note_draft.sql", 3, "a draft's spent event, same transaction: signed"),
    ("db/066_note_draft_parts.sql", 1, "does the chart exist: signed (registration never moves)"),
    ("db/071_clinical_note_attestation.sql", 1, "a vouch filed under its part's chart: effective"),
    ("db/074_clinical_allergy.sql", 1, "a correction's target on this chart: effective (cairn_chart_of)"),
    ("db/075_allergy_overlays.sql", 1, "an overlay's target on this chart: effective (cairn_chart_of)"),
    ("db/078_medication_draft_list.sql", 2, "does the chart exist: signed (registration never moves)"),
    ("db/080_medication_version_settle.sql", 1, "no patient_id"),
    ("db/082_medication_given.sql", 2, "the stop a give completes, signed in the same transaction as the give: signed is effective"),
    ("db/087_note_vouched_attesters.sql", 1, "no patient_id"),
    ("db/089_matcher_role.sql", 1, "no patient_id"),
    ("db/091_reattribution.sql", 7, "the move itself: every read goes through cairn_event_as_projected / cairn_effective_chart; the door's one-pending read finds other moves by id (identity-plane, no patient_id)"),
    ("db/093_reattribution_countersign.sql", 9, "a follow-up's move by its signed chart, which is its effective chart (a move is identity-plane and never itself moves); the withdraw's undo re-folds each named event's signed AND effective chart; the uncounted predicate reads an overlay row's event by id for its TYPE only (a row whose event cannot move is no move, #1311); the rest no patient_id"),
    ("db/094_reattribution_doors.sql", 4, "the tier reads a part's signer and recorded_at, no chart; the follow-up door reads its move by id, and each named event by id for its chart NOW (cairn_effective_chart: a countersign is stale if it moved) and a name's clear body (the struck-name and callsign test); the pending read filters on a move's body `from`/`to`, never patient_id (a move is identity-plane and never itself moves)"),
    ("db/095_reattribution_streams.sql", 5, "cairn_statement_of reads the event and each member by id, and keeps the members whose chart NOW (cairn_chart_of over the signed patient_id) is the event's; cairn_allergy_unreadable_count gathers its candidates (signed under the charts by patient_id, moved to them by id) and counts those whose chart NOW (cairn_chart_of) is one of them: effective; a withdrawal that explains one away is read by id for its signer key and its chart NOW (cairn_chart_of, compared with its target's, #1045)"),
    ("db/096_reattribution_medication.sql", 4, "cairn_medication_line_events reads the event by id, then gathers its candidates (medication events signed under the chart by patient_id, UNION moved to it by id) and reads each by id: the chart NOW is decided by cairn_statement_of's filter over them (cairn_chart_of), so the signed patient_id here only gathers; cairn_reattribution_medication_refusal reads each named event by id and places its thread on the chart it reads under now (cairn_chart_of)"),
    ("db/097_reattribution_window.sql", 5, "cairn_reattribution_statement reads the event by id and answers the chart it reads under now (cairn_chart_of over the signed patient_id), for move_statement on the CLI and the window alike; cairn_reattribution_marks reads every move by its body `from`/`to` (identity-plane, never patient_id), then each named event by id: its chart NOW (cairn_chart_of) against its signed patient_id, which is exactly what `arrived` means (signed outside, reads inside), a waiting move's held events by id for their types only, and a countersigned move's counting countersign by id for its recorded_at only (when this node recorded it; no chart)"),
    ("db/098_reattribution_exception_marks.sql", 8, "cairn_reattribution_exception_marks reaches each move a withdrawal row names by id and reads its body `from`/`to` (identity-plane, never patient_id); the countersign and withdrawal it names by id for their recorded_at only (when this node recorded them; no chart); the move's named events by id for their types, and, for 'taken-back' alone, their chart NOW (cairn_chart_of over the signed patient_id); and every newer move naming them by id for its HLC only (the lifetime); and (the uncounted group) each move an overlay row names, by id, for the same body keys and the uncounted predicate, its countersign by id for its recorded_at, and the move's named events its own overlay rows hold, by id, for their types and, for 'arrived-uncounted' alone, their chart NOW"),
    ("db/099_reattribution_sheet.sql", 9, "the move sheet of a record: each statement's events by id, with the chart they read under NOW (cairn_chart_of over the signed patient_id); the moves naming them, or holding their overlay rows, by id for their state (no chart); the entry pressed by name, by id or by its medication entry's address, admitted only when its chart NOW is one of those asked for; the candidates, signed under one of the charts UNION moved to one, each kept only when its chart NOW is one of them; and, for `gone`, the events SIGNED under one of the charts whose chart NOW is not, from which only a time is answered"),
];

/// How many times `text` reads the table `event_log` (`FROM`/`JOIN`, optionally `public.`).
/// Token-based, so a line break between the keyword and the table still counts, and
/// `event_log_type_idx` or `event_log el` are told apart by the table token alone.
fn event_log_reads(text: &str) -> usize {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    tokens
        .windows(2)
        .filter(|w| {
            let kw: String = w[0]
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_alphabetic())
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            let table: String = w[1]
                .trim_start_matches("public.")
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            (kw.eq_ignore_ascii_case("FROM") || kw.eq_ignore_ascii_case("JOIN"))
                && table == "event_log"
        })
        .count()
}

#[test]
fn the_counter_reads_what_it_claims() {
    assert_eq!(
        event_log_reads("SELECT 1 FROM event_log el JOIN\n public.event_log x"),
        2
    );
    assert_eq!(
        event_log_reads("FROM event_log_type_idx; FROM event_logs"),
        0
    );
    assert_eq!(event_log_reads("\"SELECT x FROM event_log WHERE"), 1);
    assert_eq!(event_log_reads("(SELECT 1 FROM event_log)"), 1);
}

/// Every file's measured count, as the table above is written.
fn measured() -> Vec<(String, usize)> {
    let root = sources::repo_root();
    let mut out = Vec::new();
    for entry in std::fs::read_dir(root.join("db")).expect("db/ is readable") {
        let p = entry.expect("a db/ entry").path();
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        if !name.ends_with(".sql") || !name.starts_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        let n = event_log_reads(&sql_text::without_sql_comments(&sources::read_source(&p)));
        if n > 0 {
            out.push((format!("db/{name}"), n));
        }
    }
    let mut rust = 0;
    for p in sources::production_rust_files(&root) {
        rust += 1;
        // `//` lines are prose (a comment saying "from event_log columns" is not a read).
        let code: String = sources::read_source(&p)
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let n = event_log_reads(&code);
        if n > 0 {
            let rel = p
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            out.push((rel, n));
        }
    }
    assert!(rust > 200, "the Rust sweep collapsed: {rust} files");
    out.sort();
    out
}

#[test]
fn every_direct_event_log_reader_is_classified() {
    let got = measured();
    let want: Vec<(String, usize)> = READERS
        .iter()
        .map(|(f, n, _)| (f.to_string(), *n))
        .collect();
    if got != want {
        let table: Vec<String> = got
            .iter()
            .map(|(f, n)| format!("(\"{f}\", {n}, …)"))
            .collect();
        panic!(
            "the direct readers of event_log changed. Each NEW read decides, for a reattributed \
             event, whether it needs the chart the event reads under now (cairn_effective_chart) \
             or the signed one; say which in READERS, then update the count. Measured:\n{}",
            table.join("\n")
        );
    }
}
