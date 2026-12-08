//! Applying a backup medium's CLINICAL plane — the half of disaster recovery a solo clinic's
//! survival actually depends on (#554 slice 2d).
//!
//! # What this is
//!
//! Slice 2c made `cairn-node backup` write a CAIRNB3 medium carrying every `event_log` row
//! with its wrapped DEK beside it. Nothing read one back: `restore` went through
//! [`crate::backup::node_plane_events`], which returns the federation plane alone on purpose,
//! so a solo clinic backed up nightly, passed `verify-backup`, lost its disk, and restored a
//! node that knew who it had peered with and **zero patients**. This module is the reader.
//!
//! It sits beside [`crate::restore::apply_medium`] (the federation plane's applier) rather than
//! inside it, because the two planes differ in three safety-relevant ways: the clinical
//! plane carries custody, it goes through a different door, and a per-event refusal must not
//! abort the run.
//!
//! # Three decisions that are easy to undo by accident
//!
//! **1. The DEK reaching the door is PLAINTEXT, not the carried wrapped one.**
//! `apply_remote_event`'s `p_dek` parameter is fed straight into `cairn_wrap_dek(p_dek,
//! v_pub)` — **the door wraps what it is handed**. Both carriers (a `MediumRecord`'s
//! `dek_wrapped` and the export's `EpisodeDek`) hold keys that are *already* wrapped to this
//! node's unwrap public key, so piping either through would **double-wrap every key in the
//! clinic's record**. Every test would still pass: the `event_dek` rows exist, the counts
//! agree, `verify-backup` is green — and the defect surfaces months later when a clinician
//! opens a chart on a node that can no longer be re-restored. The door also *needs* the
//! plaintext: `cairn_unseal_body(container, dek, event_id)` takes the DEK itself, and without
//! a clear view there is no twin, no projection, no chart. So the unwrap happens **here**, in
//! Rust, and the door re-wraps to the registered public half. This is not a new idiom —
//! `cairn-sync`'s `do_pull` does exactly the same on every pull, unwrapping at the call site
//! and handing `apply_signed` the plaintext.
//!
//! **2. A per-event refusal skips, counts and PENS — it never aborts.** In the one command
//! that exists for the disaster where re-running the backup is impossible, converting a
//! partial loss into a total one is the wrong trade. Same ruling 2c made for a torn medium.
//! No confirmation dialog: principle 3 rejects those as a safety mechanism.
//!
//! **3. The no-export test is CUSTODY, never SEALEDNESS**, and they are different questions.
//! A body shredded *before* its first capture is sealed and arrives with `dek_wrapped = None`
//! — its ciphertext travels, its key was destroyed (ADR-0005: a shred destroys the key, never
//! the event) — and it must restore custody-less, exactly as it stands on the dead node.
//! Keying off sealedness would pen it forever over a key that does not exist and is not
//! supposed to.
//!
//! # Why this does NOT reuse db/020's lenient missing-key arm
//!
//! That arm downgrades a missing unwrap key to a `WARNING` and admits the event without
//! custody. Correct for a **puller**, which will see the DEK again on a later cycle. For a
//! **restore** it would admit ciphertext into a node that `finalize_identity` then fences,
//! with no second delivery ever. Penning instead keeps both the bytes and the key, so
//! recovering the export later and running `cairn-sync requeue` completes the restore without
//! redoing it.

use std::collections::BTreeMap;

use cairn_event::seal::Secret32;
use cairn_medium::MediumRecord;
use tokio_postgres::Client;

/// The `peer` value a restore-penned row carries.
///
/// An explicit sentinel, not an empty string: `sync_quarantine.peer` is `NOT NULL` and the
/// per-peer quota probes filter on it, so a restore-penned row must be identifiable as one
/// rather than blend into an unnamed link. An operator running `cairn-sync quarantine` after a
/// disaster needs to see at a glance which rows came from their medium.
pub const RESTORE_PEER_SENTINEL: &str = "(restore)";

/// The ordinary per-peer pen quota, mirrored from `cairn-sync` so a restore can SAY when it
/// has exceeded what a sync link would have been allowed — see
/// [`ClinicalRestoreReport::exceeds_ordinary_quota`]. A restore passes NULL to the door
/// (unbounded) and reports
/// instead of enforcing; these are the numbers it reports against.
///
/// ⚠️ A second home for two constants whose first home is `cairn-sync`'s `main.rs`, which is
/// a **binary-only crate this one cannot depend on**. That is the same wall that put the pen
/// itself in the database (db/052). They are used here for a MESSAGE, never for a decision, so
/// a drift costs an inaccurate sentence rather than a wrong verdict — but if `cairn-sync` ever
/// gains a `lib.rs`, these should follow the pen and stop being copied.
pub const ORDINARY_QUOTA_ROWS: usize = 10_000;

/// The byte half of the quota described on [`ORDINARY_QUOTA_ROWS`]. Same origin, same
/// caveat: reported against, never enforced by a restore.
pub const ORDINARY_QUOTA_BYTES: usize = 64 * 1024 * 1024;

/// What a clinical restore did, in the shape the operator summary needs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClinicalRestoreReport {
    /// Records offered to the apply door that it admitted.
    pub applied: usize,
    /// Records the door accepted as a set-union no-op because this node already held them.
    ///
    /// Counted separately from `applied` because on a RESUMED restore this is most of the
    /// medium, and folding the two together would make a resume indistinguishable from a
    /// first run that silently did nothing.
    pub already_present: usize,
    /// Records refused and penned, by the reason they were refused.
    ///
    /// A map rather than a count, because #536's lesson is that a refusal nobody can name is
    /// a refusal nobody can fix — and the restore path is where an operator has the least
    /// context and the most at stake.
    pub refusals: BTreeMap<String, usize>,
    /// Total `signed_bytes` penned, for the disk-cost line in the summary.
    pub penned_bytes: usize,
    /// Of the penned records, how many the pen reports were ALREADY ACKED.
    ///
    /// An ack is an operator's recorded decision to exclude those bytes, and `do_requeue` does not
    /// put them through the door. Counted apart because every other penned record
    /// carries the promise that `cairn-sync requeue` completes the restore, and for these it
    /// does not — a false remedy written into `sync_quarantine.reason`, read weeks later.
    pub penned_but_acked: usize,
    /// The run declined to offer ANY record, because this node has no actor registry.
    ///
    /// A separate fact from "nothing was refused", and the summary must not read the two the
    /// same way: an all-zero report with this set means the clinical plane is still entirely
    /// on the medium and still restorable, which is the opposite of a completed restore.
    pub skipped_no_registry: bool,
    /// Records this build admitted but cannot CLASSIFY — a newer Cairn's event type (#614).
    ///
    /// `db/020` admits an unclassifiable type *uninterpreted*: in its own words it "yields NO
    /// projection rows and confers NO power", and it returns `Ok`. Custody is orthogonal to
    /// classification, so nothing above this distinguished such a record from one that came
    /// fully back, and it was counted in [`applied`](ClinicalRestoreReport::applied) — which, in
    /// the log, it genuinely is. What was missing is any way for the operator to learn that
    /// those charts will stay empty until the node is upgraded.
    ///
    /// ⚠️ **Deliberately NOT an [`Unrestored`](crate::restore::completeness::Unrestored) cause,
    /// so the exit code does not move.** The record IS in this node's log, which is precisely
    /// what ADR-0071's exit-0 rule claims, and `connect_and_load_schema` re-adjudicates deferred
    /// events — so an upgrade heals this with nothing left behind on the medium and no second
    /// restore. `Unrestored`'s doc asks for a sixth cause to be "a deliberate decision, not a
    /// silent widening"; ADR-0072 is that decision, and it is no. The defect was the SILENCE,
    /// and [`deferred_notice`] ends it.
    pub deferred: usize,
}

impl ClinicalRestoreReport {
    /// How many records were refused and penned.
    pub fn penned(&self) -> usize {
        self.refusals.values().sum()
    }

    /// Whether this restore's pen exceeded what an ordinary sync peer would have been
    /// allowed. **A report, never a gate** — the quota does not apply to a restore (db/052),
    /// and this exists so "unbounded" does not silently mean "unreported". A bound the
    /// operator can see beats a bound that drops the record.
    pub fn exceeds_ordinary_quota(&self) -> bool {
        self.penned() > ORDINARY_QUOTA_ROWS || self.penned_bytes > ORDINARY_QUOTA_BYTES
    }
}

/// Why one record could not be applied, in the vocabulary the pen stores and the summary
/// counts. **Pure.**
///
/// Restore-side refusals carry their OWN text, because since the unwrap moved into Rust
/// (decision 1 above) an unwrap failure never reaches the door and so has no door text to
/// quote. Door refusals carry the door's, prefixed. Both are prefixed identically so a row in
/// `sync_quarantine` says where it came from — an operator reading the pen weeks later cannot
/// otherwise tell a restore refusal from a peer's.
pub fn pen_reason(cause: &RefusalCause) -> String {
    match cause {
        RefusalCause::NoCustodyKey => format!(
            "{PREFIX}: this record carries a wrapped DEK but no custody key was installed, so \
             the key could not be opened and would have been lost. The bytes AND the key are \
             held here: recover the local-state export, then `cairn-sync requeue` to complete \
             the restore without redoing it."
        ),
        RefusalCause::DekWillNotOpen => format!(
            "{PREFIX}: this record's wrapped DEK did not open with the installed custody key. \
             The key held here is the one from the medium; if the wrong export was restored, \
             recover the right one and `cairn-sync requeue`."
        ),
        RefusalCause::Door(text) => format!("{PREFIX}: the apply door refused it — {text}"),
        RefusalCause::CustodyDidNotLand => format!(
            "{PREFIX}: the apply door ADMITTED this record but stored no custody for it. \
             Either the DEK it was handed did not open the sealed body, or this node's \
             unwrap key is not registered. Admitted-without-custody is right for a peer that \
             will re-deliver the key; a restore has no second delivery, so the record is held \
             here instead. The bytes AND the key are kept: fix the cause, then `cairn-sync \
             requeue` to land the key without redoing the restore."
        ),
    }
}

/// The prefix every restore-penned reason carries, so the pen says where a row came from.
const PREFIX: &str = "restore";

/// Why one record was refused. Separated from its text so the two cannot drift and so the
/// summary can group without string-matching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefusalCause {
    /// The record carries custody and this node installed no key to open it (design §6's
    /// no-export path). **Keyed on the record's CUSTODY, never on whether the event is
    /// sealed** — see the module header.
    NoCustodyKey,
    /// A key was installed and the record's DEK still did not open under it.
    DekWillNotOpen,
    /// `apply_remote_event` refused, carrying its own legible text.
    Door(String),
    /// The door ADMITTED the record and did not store the custody it was handed — db/020's
    /// two lenient arms (a DEK that did not open the body, an unregistered node unwrap key).
    /// See [`apply_clinical_plane`]'s step 4 for why that is a refusal here and a warning
    /// on the pull path.
    CustodyDidNotLand,
}

/// A short, groupable label for a refusal — what the summary counts by.
///
/// The full [`pen_reason`] text is what the PEN stores (an operator inspecting one row wants
/// the remedy); this is what the SUMMARY groups by (an operator reading a restore wants to
/// know *which kinds* of thing failed, and how many of each, without three thousand lines).
/// Door refusals collapse to one label deliberately: their texts carry event ids and would
/// otherwise make every refusal its own group, which is a list, not a summary.
pub fn refusal_label(cause: &RefusalCause) -> &'static str {
    match cause {
        RefusalCause::NoCustodyKey => "carries custody, no key installed to open it",
        RefusalCause::DekWillNotOpen => "custody key would not open this record's DEK",
        RefusalCause::Door(_) => "refused by the apply door",
        RefusalCause::CustodyDidNotLand => "admitted by the door, but its custody did not land",
    }
}

/// The SQLSTATE Postgres assigns to a bare `RAISE EXCEPTION` in PL/pgSQL.
const SQLSTATE_RAISE_EXCEPTION: &str = "P0001";

/// Did the apply door DELIBERATELY refuse these bytes, or did something on this node break?
/// **Pure.**
///
/// Every refusal in `apply_remote_event` (db/020) is a bare `RAISE EXCEPTION`, which db/048 — in
/// the comment above `cairn_check_sensitivity_withdrawal` — states is a CONTRACT rather than an
/// accident. So `P0001` means the floor decided against this record and will decide the same way
/// on every retry: pen it, and let `cairn-sync requeue` release it once the cause is fixed.
/// Anything else — a lock timeout, a serialization failure, a full disk, a dropped connection —
/// is a verdict about NOTHING, and the very same bytes may well apply on a re-run.
///
/// Getting it backwards is the #480/#489 defect: the restore reports that the safety floor
/// refused the clinic's records, and the operator audits their medium over a fault on their
/// own disk. `None` (no SQLSTATE reached us at all) is never a door verdict.
///
/// ⚠️ A SECOND HOME for a rule whose first home is `cairn-sync`'s `refusal_is_deliberate`,
/// behind the same binary-only-crate wall that put the pen in the database (db/052) and
/// copies [`ORDINARY_QUOTA_ROWS`] here. Unlike those constants this one drives a DECISION, so
/// a drift costs a wrong verdict rather than an inaccurate sentence. Keep the two identical;
/// if `cairn-sync` ever gains a `lib.rs`, delete this and import that one.
fn refusal_is_deliberate(sqlstate: Option<&str>) -> bool {
    sqlstate == Some(SQLSTATE_RAISE_EXCEPTION)
}

/// Apply a medium's clinical records, in the order [`crate::backup::clinical_plane_records`]
/// returns them: ascending `source_seq`. That adapter is thin — see
/// [`cairn_medium::plane_records`] for why each of the derivation's three steps is
/// load-bearing, the sort included.
///
/// **MUST run while the database is still un-enrolled and AFTER custody and the actor
/// registry are installed.** Both halves of that are design §3's reordered ceremony:
/// `apply_remote_event` wraps each DEK to the registered public half (so custody first), every
/// apply door admits its author through `actor_key_vouches` — every key that ever legitimately
/// belonged to an actor, a rotated-away one included (sign-in slice 2) — so the registry first, and
/// `finalize_identity` runs last so a failure here leaves a database that is still restorable
/// from the same medium.
///
/// `unwrap_secret` is `None` when no usable export was applied — no passphrase (every
/// unattended cron run), a corrupt `.lsk`, or an export carrying rows but no key. In that case
/// a record with no custody restores normally and a record that CARRIES custody is refused
/// here, with that custody preserved in the pen.
pub async fn apply_clinical_plane(
    db: &Client,
    records: &[MediumRecord],
    unwrap_secret: Option<&Secret32>,
) -> anyhow::Result<ClinicalRestoreReport> {
    let mut report = ClinicalRestoreReport::default();

    // Step 0 — THE REGISTRY PRECONDITION, checked before a single record is offered.
    //
    // Every apply door admits its author through `actor_key_vouches`, so with no registry the
    // door refuses this node's own history as an unenrolled signer — every record, one at a
    // time, each one penned with its bytes and its key. That pen cannot be drained:
    // `finalize_identity` runs at the end of the restore and closes `restore_actor_registry`'s
    // first fence permanently, so nothing after this point can install a registry and every
    // penned row would fail `requeue` forever on the same unenrolled signer.
    //
    // Applying anyway therefore bought nothing and cost two real things (PR #566 review): the
    // clinic's whole clinical corpus written a SECOND time to disk on a disaster-recovery
    // machine, and a summary that closed by promising `cairn-sync requeue` would finish the
    // job. Declining is the honest answer, and it leaves the database restorable from this
    // same medium once the export is recovered.
    let registry_present: bool = db
        .query_one("SELECT EXISTS(SELECT 1 FROM actor_event)", &[])
        .await
        .map_err(|e| {
            anyhow::anyhow!(
                "reading this node's actor registry failed during a restore ({}). This is a \
                 LOCAL fault: the restore stops rather than guessing at the one precondition \
                 that decides whether any record can be admitted at all.",
                crate::db_diagnosis::legible_db_error(&e)
            )
        })?
        .get(0);
    if !registry_present {
        report.skipped_no_registry = true;
        return Ok(report);
    }

    for record in records {
        // Step 1 — resolve custody, in Rust, before the door is ever called.
        let dek = match (&record.dek_wrapped, unwrap_secret) {
            // No custody on this record. Restores normally with a NULL `p_dek`. This is the
            // arm a body shredded BEFORE its first capture takes: sealed, keyless, and
            // legitimately so. Keying this decision on sealedness instead would pen it
            // forever over a key that was destroyed on purpose.
            (None, _) => None,
            (Some(_), None) => {
                pen(db, record, RefusalCause::NoCustodyKey, &mut report).await?;
                continue;
            }
            (Some(wrapped), Some(secret)) => match cairn_event::seal::unwrap_dek(wrapped, secret) {
                Ok(plain) => Some(plain),
                Err(_) => {
                    // The error is deliberately not quoted: it is a decryption failure whose
                    // text says nothing an operator can act on, and the remedy — recover the
                    // matching export — is the same whichever way it failed.
                    pen(db, record, RefusalCause::DekWillNotOpen, &mut report).await?;
                    continue;
                }
            },
        };

        // Step 2 — the newness probe, for the counts only. The door is idempotent (a re-apply
        // of identical bytes is a set-union no-op), so this never gates admission — it exists
        // so a resumed restore can be told apart from one that did nothing.
        let content_address = cairn_event::event_address(&record.signed_bytes);
        let existed: bool = db
            .query_one(
                "SELECT EXISTS(SELECT 1 FROM event_log WHERE content_address = $1)",
                &[&content_address],
            )
            .await
            .map_err(|e| {
                anyhow::anyhow!(
                    "reading this node's own event_log failed during a restore ({}). This is \
                     a LOCAL fault, not a bad medium: the restore stops rather than penning \
                     every remaining record under a diagnosis that would be wrong.",
                    crate::db_diagnosis::legible_db_error(&e)
                )
            })?
            .get(0);

        // Step 3 — the one door. The DEK is the PLAINTEXT (module header, decision 1).
        //
        // `as_slice()`, never `to_vec()`. `unwrap_dek` returns a `Secret32` whose bytes are
        // wiped on drop; copying them into a plain `Vec` would leave an UNWIPED plaintext DEK
        // on the heap for every sealed record in the clinic's log — thousands of them, on a
        // machine mid-disaster — while the zeroizing original wipes correctly and hides that
        // it happened. `cairn-sync`'s two sibling call sites both borrow, and this must match
        // them (#554 review finding 5). Borrowing also allocates nothing.
        let dek_param: Option<&[u8]> = dek.as_ref().map(|d| d.as_bytes().as_slice());
        match db
            .execute(
                "SELECT apply_remote_event($1, $2, $3, $4)",
                &[
                    &record.signed_bytes,
                    &record.attestation,
                    &record.attester_key,
                    &dek_param,
                ],
            )
            .await
        {
            Ok(_) => {
                // Step 4 — DID THE CUSTODY LAND? A door that returned OK is not yet a record
                // that came back. db/020 has two LENIENT arms that RAISE WARNING and admit
                // WITHOUT custody: a presented DEK that does not open the sealed body (its step 7),
                // and an unregistered node unwrap key (its step 9). Neither writes custody — no
                // `event_dek`, no `event_clear`, no clear twin, no projection — and both return
                // normally.
                //
                // That is right for a PULLER, which sees the DEK again next cycle. For a
                // restore there is no next cycle, and the WARNING is invisible: nothing in
                // this tree polls the connection's message stream, so the door's only signal
                // that it withheld custody goes nowhere. Counting it as `applied` is how a
                // clinic reads "N applied" at exit 0 and finds an empty chart months later —
                // the outcome this whole slice exists to close, arriving one layer down.
                if dek.is_some() && !custody_landed(db, &content_address).await? {
                    pen(db, record, RefusalCause::CustodyDidNotLand, &mut report).await?;
                    continue;
                }
                if existed {
                    report.already_present += 1;
                } else {
                    report.applied += 1;
                }
            }
            Err(e) => {
                // NOT every door error is a verdict about these bytes. A lock timeout, a
                // serialization failure or a full disk is this node's machine, and penning
                // it would file the operator's own fault as a refusal of their medium —
                // then do it again for every record behind it. Same ruling, and the same
                // reasoning, as the newness probe above.
                if !refusal_is_deliberate(e.code().map(|c| c.code())) {
                    return Err(anyhow::anyhow!(
                        "applying a clinical record failed on THIS NODE's database ({}). \
                         This is a LOCAL fault, not a refusal of the medium: the restore \
                         stops here rather than penning this record and every one behind it \
                         under a diagnosis that would send an operator to audit their backup \
                         over a fault on their own machine. Nothing is lost — \
                         `finalize_identity` has not run, so this same medium and export \
                         restore again once the cause is fixed.",
                        crate::db_diagnosis::legible_db_error(&e)
                    ));
                }
                let text = crate::db_diagnosis::legible_db_error(&e);
                pen(db, record, RefusalCause::Door(text), &mut report).await?;
            }
        }
    }

    // Asked ONCE, after the loop — see `deferred_count` for why a table-wide count is the honest
    // answer to a question about THIS medium, and why this is not a probe per record.
    report.deferred = deferred_count(db).await?;

    Ok(report)
}

/// How many records this node holds that it cannot yet interpret (#614).
///
/// **One aggregate query, not a probe per record.** A per-record probe would double the
/// round-trips on the path whose §1.2 budget was measured at 1.17 ms/event over 100 003 events
/// (`crates/cairn-node/results/2026-09-10-macos-m3max.md`); this is O(1) and cannot move it.
///
/// **Why it is not simply `count(*)` over the table.** `event_deferred`'s membership is broader
/// than the sentence [`deferred_notice`] prints. `db/020` writes a row when the type is
/// unclassified — that is this case — but `db/043`'s re-adjudication, which runs on EVERY
/// `connect_and_load_schema`, **leaves the row in place with an `adjudication_error`** when the
/// type is now classified and some other gate still fails (its own example: an overlay whose
/// target has not arrived yet). Such a row has a type this build CAN classify, and *"upgrade this
/// node"* is the wrong remedy for it. The `NOT EXISTS` is what keeps the count meaning what the
/// notice claims; `cairn-node deferred` is the surface that shows both kinds with their reasons.
///
/// **On scope.** `restore` runs against an un-enrolled database (`main.rs` bails if
/// `load_local_opt` finds a genesis) and nothing else writes in that window, so in the ordinary
/// case every row counted came from this medium — including on a RESUMED restore, where the rows
/// an earlier attempt left are this same medium's. ⚠️ **Un-enrolled is not empty**: a restore that
/// aborted before `finalize_identity` — the registry-missing path the operator is told to recover
/// from — leaves rows behind, so a restore of a DIFFERENT medium into that same database would
/// count them here. The honest fix for that is a fresh database, which is what every abort path
/// already instructs; this count does not try to detect it.
async fn deferred_count(db: &Client) -> anyhow::Result<usize> {
    let n: i64 = db
        .query_one(
            "SELECT count(*) FROM event_deferred d \
             WHERE NOT EXISTS (SELECT 1 FROM event_type_class c WHERE c.event_type = d.event_type)",
            &[],
        )
        .await
        .map_err(|e| {
            anyhow::anyhow!(
                "counting the records this build cannot classify ({}). The restore itself has \
                 already applied them; this count is what the summary reports about them.",
                crate::db_diagnosis::legible_db_error(&e)
            )
        })?
        .get(0);
    Ok(n as usize)
}

/// The operator's line about records that came back but cannot be read yet (#614). **Pure.**
///
/// Pure so its wording is testable without a database — the same discipline as
/// [`Unrestored::notice`](crate::restore::completeness::Unrestored::notice), for the same reason:
/// this text is the entire difference between an operator who knows and one who does not.
///
/// It says four things, and each is load-bearing:
/// * the **count**, which is the fact an operator checks the chart against;
/// * that the records **ARE in the log**, so the medium is not short and exit 0 is honest;
/// * that the remedy is an **upgrade and not a second restore** — without this, an operator
///   reading the note will reasonably re-run the whole ceremony hunting records already here;
/// * the **command** that lists them, because a problem named without a way to look at it is
///   barely better than the silence it replaced.
pub fn deferred_notice(deferred: usize) -> Option<String> {
    if deferred == 0 {
        return None;
    }
    // ⚠️ "N of them" had no valid antecedent. The line above this one reads
    // "{applied} applied, {already_present} already present, …", and `applied` counts only records
    // this run newly admitted — so on a RESUMED restore over the same medium it is 0 and every
    // record lands in `already_present`. The operator then read "0 applied" followed by
    // "3 of them …", where the nearest antecedent was the zero. Name the denominator instead: the
    // records are in the LOG, which is the claim that is true on a first run and a resume alike.
    Some(format!(
        "  · {deferred} record(s) now in this node's log carry an event type this build cannot \
         classify. They ARE in the log and will project once this node is upgraded — no second \
         restore is needed, and nothing is left on the medium. List them with \
         `cairn-node deferred`."
    ))
}

/// The clinical block of `cairn-node restore`'s stdout summary, one entry per printed line.
/// **Pure.** `main.rs` prints these verbatim, so what the operator reads is testable without
/// a database or a medium big enough to trip the quota (#599).
///
/// Three distinct outcomes (applied / already present / refused), each named separately,
/// because "restored" covering all three is exactly the true-in-part sentence this whole
/// programme keeps finding (#554 slice 2d). Every NOTE after the first line is conditional.
///
/// - `on_medium` — the medium's clinical record total (`plane_counts(..).clinical`).
/// - `gated_out` — records past the last verified chain link (`PlaneRecords::gated_out`): the
///   same field `backup::untrusted_clinical_notice` reads, so the tail note here prints exactly
///   when that early WARNING did.
pub fn restore_summary_lines(
    report: &ClinicalRestoreReport,
    on_medium: usize,
    gated_out: usize,
) -> Vec<String> {
    let mut lines = vec![format!(
        "clinical records: {} applied, {} already present, {} refused (of {on_medium} on the \
         medium)",
        report.applied,
        report.already_present,
        report.penned(),
    )];
    for (reason, n) in &report.refusals {
        lines.push(format!("  refused — {reason}: {n}"));
    }
    // #614 — a record this build cannot CLASSIFY is IN the log and is counted above as
    // `applied`, which it honestly is. Saying only that left an operator reading "N applied" at
    // exit 0 and finding those charts empty months later. See ADR-0072.
    lines.extend(deferred_notice(report.deferred));
    // An acked row is an operator's recorded decision that those bytes will never enter the
    // record, and `do_requeue` skips them — so the pen's usual "requeue completes the restore"
    // promise below is not true of these, and saying so here is cheaper than letting someone
    // discover it at the pen.
    if report.penned_but_acked > 0 {
        lines.push(format!(
            "  NOTE: {} of those held record(s) were ALREADY ACKED in this pen — a recorded \
             decision that they will never enter the record. `cairn-sync requeue` deliberately \
             skips them; un-ack them first if that decision no longer stands.",
            report.penned_but_acked
        ));
    }
    // An all-zero clinical line is otherwise indistinguishable from a medium that held
    // nothing, and the two have opposite remedies.
    if report.skipped_no_registry {
        lines.push(
            "  NOTE: NOT ONE record was offered to the apply door — this node has no actor \
             registry, so every one would have been refused as authored by an unenrolled signer \
             (see the WARNING above). The clinical plane is still entirely on this medium and \
             still restorable: recover the local-state export and restore again, from this same \
             medium, into a FRESHLY CREATED database."
                .into(),
        );
    }
    // Repeated here, not only in the early WARNING: an operator reading just the tail of a long
    // restore must still see that part of this medium could not be trusted, rather than a clean
    // summary whose numbers quietly disagree. Same discipline as the torn-tail note.
    if gated_out > 0 {
        lines.push(format!(
            "  NOTE: {gated_out} of those {on_medium} were past this medium's last verified chain \
             link and were never offered to the door (see the WARNING above)"
        ));
    }
    if report.penned() > 0 {
        lines.push(format!(
            "  those {} record(s) are HELD in the quarantine pen with their custody ({} KiB): \
             inspect with `cairn-sync quarantine`, and once the cause is fixed `cairn-sync \
             requeue` completes the restore without redoing it — exiting 3, and naming the \
             cause, for any record it still could not release",
            report.penned(),
            report.penned_bytes / 1024
        ));
        // "Unbounded" must not mean "unreported" (design §6.2). The per-peer quota does not
        // apply to a restore (db/052) — it bounds a hostile peer and a restore has none — so
        // the operator gets the disk cost instead of a silent drop.
        if report.exceeds_ordinary_quota() {
            lines.push(
                "  NOTE: that pen is larger than the per-peer quota a sync link would have been \
                 allowed. That is deliberate — a restore is not bounded, because the bytes it \
                 would refuse are bytes this node is about to lose permanently — but the disk \
                 is really spent."
                    .into(),
            );
        }
    }
    lines
}

/// Did the custody this restore presented actually land for `content_address`?
///
/// Asked of the DATABASE rather than inferred from the door's return, because the door
/// returns `OK` on both of db/020's lenient arms — see [`apply_clinical_plane`]'s step 4.
///
/// **The predicate itself lives in `db/052_restore_doors.sql`, not here (#578).** It used to be
/// inlined at this call site, which was fine while this restore was the only caller. It is not:
/// `cairn-sync`'s `requeue` and `pull` must ask the identical question before they delete a pen
/// row, and they cannot call this function — `cairn-node` is the higher layer and the two crates
/// use different Postgres clients. The door's own comment carries the reasoning that must not
/// fork, in particular that **a logged shred counts as landed** (ADR-0005's anti-resurrection rule:
/// the key was destroyed on purpose, so waiting for it is waiting forever) and so does a plaintext
/// event (there is no body a DEK could open, so a record carrying one is not refused for it).
///
/// What stays here is the ERROR wording, which is this caller's and not the door's: a restore
/// that cannot verify custody stops rather than reporting custody it did not confirm.
async fn custody_landed(db: &Client, content_address: &[u8]) -> anyhow::Result<bool> {
    let landed: bool = db
        .query_one("SELECT cairn_custody_landed($1)", &[&content_address])
        .await
        .map_err(|e| {
            anyhow::anyhow!(
                "checking whether a restored record's custody landed failed ({}). This is a \
                 LOCAL fault, not a bad medium: the restore stops rather than reporting \
                 custody it could not verify.",
                crate::db_diagnosis::legible_db_error(&e)
            )
        })?
        .get(0);
    Ok(landed)
}

/// Pen one refused record, preserving its custody, and record it in the report.
///
/// **The quota is passed as NULL (unbounded), and that is a deliberate carve-out** — db/052's
/// header carries the full argument. In short: the quota bounds a hostile peer and a restore
/// has none; the bytes it would refuse are bytes the node is about to lose permanently; and
/// its own promise ("the watermark freezes instead — delayed, never lost") needs a cursor and
/// a re-serving peer, neither of which a restore has.
///
/// **No `quarantine_floor_seq` is pinned.** The floor exists so a peer keeps re-offering a
/// refused slot; no peer re-offers a medium. A floor pinned by a restore would make the
/// restored node's first real pull re-fetch from a position no peer will ever resolve, wedging
/// federation over an event that has nothing to do with any peer. `cairn-sync requeue` is the
/// release mechanism for a restore-penned row, and it reads the pen directly.
async fn pen(
    db: &Client,
    record: &MediumRecord,
    cause: RefusalCause,
    report: &mut ClinicalRestoreReport,
) -> anyhow::Result<()> {
    let digest = cairn_event::event_address(&record.signed_bytes);
    let reason = pen_reason(&cause);
    // The door's RETURN is read, not discarded: db/052 documents it as TRUE when the bytes
    // are already ACKED — an operator's recorded decision to exclude them. `do_requeue` does not
    // put an acked row through the door (issue #581), so counting them with the rest would attach
    // the pen's standard "requeue completes the restore" promise to rows requeue will not touch.
    //
    // ⚠️ Until #581 that rationale described a behaviour that existed nowhere: `do_requeue` had no
    // `acked` check at all. It was made true rather than weakened, because `db/021` is explicit that
    // `acked` records "a recorded human decision, never an automatic one". Note it is NOT `do_pull`'s
    // behaviour — pull re-offers acked bytes and only silences their refusals — and that difference
    // is deliberate; `requeue.rs` in `cairn-sync` carries the argument.
    let already_acked: bool = db
        .query_one(
            "SELECT cairn_quarantine_event($1, $2, $3, $4, $5, $6, $7, $8, NULL, NULL)",
            &[
                &digest,
                &record.signed_bytes,
                &record.attestation,
                &record.attester_key,
                &RESTORE_PEER_SENTINEL,
                &record.source_seq,
                &reason,
                &record.dek_wrapped,
            ],
        )
        .await
        .map_err(|e| {
            anyhow::anyhow!(
                "a refused clinical record could not be penned ({}). The restore stops here \
             rather than continuing: penning is what preserves the bytes AND the key for a \
             later `cairn-sync requeue`, so a restore that could not pen would be silently \
             discarding the clinic's record one event at a time.",
                crate::db_diagnosis::legible_db_error(&e)
            )
        })?
        .get(0);

    if already_acked {
        report.penned_but_acked += 1;
    }
    *report
        .refusals
        .entry(refusal_label(&cause).into())
        .or_default() += 1;
    report.penned_bytes += record.signed_bytes.len();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two restore-side causes carry their OWN text, because since the unwrap moved into
    /// Rust neither ever reaches the door — so neither has a door text to quote. Both name
    /// the remedy, and every reason names the restore as its origin so a pen row read weeks
    /// later is not mistaken for a peer's refusal.
    #[test]
    fn every_pen_reason_names_its_origin_and_a_remedy() {
        for cause in [
            RefusalCause::NoCustodyKey,
            RefusalCause::DekWillNotOpen,
            RefusalCause::CustodyDidNotLand,
            RefusalCause::Door("apply_remote_event: overlay targets unknown event".into()),
        ] {
            let text = pen_reason(&cause);
            assert!(
                text.starts_with("restore:"),
                "a pen row must say where it came from: {text}"
            );
            assert!(
                text.contains("requeue") || text.contains("apply door"),
                "a refusal an operator cannot act on is #536's shape: {text}"
            );
        }
        assert!(
            pen_reason(&RefusalCause::Door("targets unknown event".into()))
                .contains("targets unknown event"),
            "a door refusal must carry the DOOR's text — that is the only place the actual \
             cause exists"
        );
    }

    /// Door refusals group under ONE label. Their texts carry event ids, so grouping by text
    /// would make every refusal its own group — a list, not a summary, at the moment an
    /// operator is least able to read one.
    #[test]
    fn door_refusals_collapse_to_one_summary_label() {
        assert_eq!(
            refusal_label(&RefusalCause::Door("event 1 is bad".into())),
            refusal_label(&RefusalCause::Door("event 2 is bad".into()))
        );
        assert_ne!(
            refusal_label(&RefusalCause::NoCustodyKey),
            refusal_label(&RefusalCause::DekWillNotOpen),
            "the two custody failures have DIFFERENT remedies and must not be folded together"
        );
        assert_ne!(
            refusal_label(&RefusalCause::CustodyDidNotLand),
            refusal_label(&RefusalCause::Door(String::new())),
            "a door that ADMITTED the record and dropped its custody is a different fact \
             from a door that refused it, and only one of them is visible in `event_log`"
        );
    }

    /// `exceeds_ordinary_quota` reports, and it reports on EITHER bound.
    ///
    /// The row cap alone would miss a restore that penned a few hundred very large events;
    /// the byte cap alone would miss a clinic-scale log of small ones — the 100 000-event
    /// scale this slice benchmarks against (design §6.2; #512 sets the ten-minute budget,
    /// not the event count). The quota it
    /// compares against is not enforced here — it is what a sync peer would have been allowed
    /// — so this is the sentence that keeps "unbounded" from meaning "unreported".
    #[test]
    fn the_quota_notice_fires_on_either_bound() {
        let mut r = ClinicalRestoreReport::default();
        assert!(
            !r.exceeds_ordinary_quota(),
            "an empty pen is under any bound"
        );

        r.refusals.insert("x".into(), ORDINARY_QUOTA_ROWS + 1);
        assert!(r.exceeds_ordinary_quota(), "the row bound must fire");

        let mut r = ClinicalRestoreReport::default();
        r.refusals.insert("x".into(), 1);
        r.penned_bytes = ORDINARY_QUOTA_BYTES + 1;
        assert!(
            r.exceeds_ordinary_quota(),
            "the byte bound must fire independently — a few hundred large events reach it \
             long before the row cap"
        );
    }

    /// The §6.2 disk-cost note PRINTS iff `exceeds_ordinary_quota()` (#599). Its sibling above
    /// pins the predicate; this pins that the operator is actually told. Deleting the note,
    /// or gating it on anything else, reddens here — driving the binary would need a medium
    /// with more than 10 000 penned records.
    #[test]
    fn the_disk_cost_note_prints_iff_the_pen_exceeds_the_ordinary_quota() {
        let has_note = |r: &ClinicalRestoreReport| {
            restore_summary_lines(r, r.penned(), 0)
                .iter()
                .any(|l| l.contains("larger than the per-peer quota"))
        };
        let mut at_bound = ClinicalRestoreReport::default();
        at_bound.refusals.insert("x".into(), ORDINARY_QUOTA_ROWS);
        at_bound.penned_bytes = ORDINARY_QUOTA_BYTES;
        assert!(!at_bound.exceeds_ordinary_quota(), "premise: AT the bound");
        assert!(
            !has_note(&at_bound),
            "a pen at the quota is not over it — no note"
        );

        let mut rows = at_bound.clone();
        rows.refusals.insert("x".into(), ORDINARY_QUOTA_ROWS + 1);
        let mut bytes = at_bound.clone();
        bytes.penned_bytes = ORDINARY_QUOTA_BYTES + 1;
        for (label, r) in [("row", rows), ("byte", bytes)] {
            assert!(
                r.exceeds_ordinary_quota(),
                "premise: over the {label} bound"
            );
            assert!(
                has_note(&r),
                "the {label} bound must print the disk-cost note"
            );
        }
    }

    /// The summary's other conditional lines, each present iff its cause is (#599): one
    /// source for the wording that `restore_cli_*` tests otherwise match against the binary.
    #[test]
    fn each_conditional_summary_line_prints_iff_its_cause_holds() {
        let has = |r: &ClinicalRestoreReport, gated: usize, needle: &str| {
            restore_summary_lines(r, 7, gated)
                .iter()
                .any(|l| l.contains(needle))
        };
        let clean = ClinicalRestoreReport {
            applied: 7,
            ..Default::default()
        };
        let lines = restore_summary_lines(&clean, 7, 0);
        assert_eq!(
            lines,
            vec!["clinical records: 7 applied, 0 already present, 0 refused (of 7 on the medium)"],
            "a clean restore is ONE line — every NOTE below is conditional"
        );

        let mut penned = clean.clone();
        penned.refusals.insert("bad".into(), 2);
        penned.penned_but_acked = 1;
        penned.penned_bytes = 4096;
        assert!(has(&penned, 0, "  refused — bad: 2"));
        assert!(has(
            &penned,
            0,
            "HELD in the quarantine pen with their custody (4 KiB)"
        ));
        assert!(has(
            &penned,
            0,
            "1 of those held record(s) were ALREADY ACKED"
        ));
        assert!(has(
            &clean,
            3,
            "3 of those 7 were past this medium's last verified"
        ));
        let skipped = ClinicalRestoreReport {
            skipped_no_registry: true,
            ..Default::default()
        };
        assert!(has(&skipped, 0, "NOT ONE record was offered"));
        let deferred = ClinicalRestoreReport {
            deferred: 2,
            ..Default::default()
        };
        assert!(has(&deferred, 0, "2 record(s) now in this node's log"));
    }

    /// `penned` counts across every reason, not just the first.
    #[test]
    fn penned_sums_every_refusal_group() {
        let mut r = ClinicalRestoreReport::default();
        r.refusals.insert("a".into(), 2);
        r.refusals.insert("b".into(), 3);
        assert_eq!(r.penned(), 5);
    }

    /// A door error is a VERDICT about these bytes only when the floor deliberately raised.
    /// Everything else is THIS NODE'S MACHINE, and penning it files the operator's own disk
    /// fault as a refusal of their medium — #480/#489's shape, arriving in the one command
    /// where a misdiagnosis is least recoverable and the operator has the least context.
    ///
    /// The newness probe four statements earlier already draws this line and says why; this
    /// test exists because the door call did not, and a future "simplification" that folds
    /// the two arms back together must redden with a reason rather than in production.
    #[test]
    fn only_a_deliberate_raise_is_a_door_verdict() {
        assert!(
            refusal_is_deliberate(Some(SQLSTATE_RAISE_EXCEPTION)),
            "a bare RAISE EXCEPTION is how every db/020 refusal reaches us"
        );
        for local in [
            "40001", "40P01", "57014", "53100", "55P03", "25P02", "53300", "08006",
        ] {
            assert!(
                !refusal_is_deliberate(Some(local)),
                "SQLSTATE {local} is this node's machine, not a verdict about the record"
            );
        }
        assert!(
            !refusal_is_deliberate(None),
            "no SQLSTATE at all (a dropped connection) is never a door verdict"
        );
    }
}
