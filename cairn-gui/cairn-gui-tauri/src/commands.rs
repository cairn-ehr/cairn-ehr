//! The chart surface's commands (the front door's are in `funnel::commands`): three act on a
//! chart (`med_list`, `sign_off`, `cease`) and four on the terminal's signing state
//! (`lock_state`, `forget_held_key`, `vault_hint`, `terminal_unlock`). Each one is a thin
//! adapter: it resolves state, calls a `cairn-node` function, and maps the result. No clinical logic lives here — that is all in `cairn-medication-view`
//! and `cairn-gui-tab-medications`, under `cargo test`.
//!
//! The three chart commands are one-line `#[tauri::command]` forwarders onto plain
//! `*_impl(&AppState, …)` functions — the same split `funnel::commands` uses — so that the one
//! rule a wrong-chart defect would break (act only on the chart on SCREEN,
//! `AppState::displayed_patient`) is tested against `AppState::mock` with no Tauri runtime.
//! Since R1 that rule covers a SET: a chart linked to others reads as one combined list, and
//! the two writing commands also name the chart set that list was read over and refuse when it
//! changed (ADR-0076 decision 3, `crate::chart_set`).
//!
//! # Two rules every command in this file follows
//!
//! 1. **Return the underlying error text, never a generic string.** An in-DB floor refusal
//!    is legible on purpose (§9.6); "sign-off failed" throws away the one thing the
//!    clinician needs to act on.
//! 2. **Report partial completion, never imply it** (ADR-0060 decision 2). Every report
//!    type here carries what did NOT happen alongside what did, and the renderer shows it.
use crate::chart_set::change::SetChange;
use crate::chart_set::{
    cease_plan, chart_pane, check_displayed_set, linked_members, set_change, signed_across_message,
    ChartPane, ChartSetError,
};
use crate::funnel::view::{ErrorView, Recorded};
use crate::link::judgement_view::{refused, stale};
use crate::signer::Credential;
use crate::state::{AppState, Now};
use crate::write_failure::{
    already_stopped_note, cease_outcome, chart_read_failed, key_locked, name_the_cut,
    node_cannot_write, node_failure, retry_when_nothing_written, sign_off_outcome, UnknownThread,
};
use cairn_gui_tab_medications::view::{missing_report, withheld_report};
use cairn_medication_view::{elsewhere_report, PatientMedicationList};
use cairn_node::node_key::NodeKey;
use std::time::Instant;
use uuid::Uuid;
use zeroize::Zeroizing;

/// Read the chart and build the view model.
///
/// A display never STARTS stale (the reference-shell freshness rule): this always reads
/// fresh from the projections, and nothing on screen is ever replaced without the clinician
/// asking for it.
#[tauri::command]
pub async fn med_list(
    state: tauri::State<'_, AppState>,
    patient_id: String,
    seen_charts: Option<Vec<String>>,
) -> Result<ChartPane, String> {
    med_list_impl(&state, &patient_id, seen_charts).await
}

/// `seen_charts` (JS key `seenCharts`): on a re-read, the window's HELD set — what it last drew,
/// moved on by the clinician's own Link/Unlink/Confirm using its report's `charts_after`
/// (`chart_stale.js`'s `applyOwnAct`) — so their own change is never announced back to them. `None` on a first read. The pane's
/// `set_change` names what joined or left since (#797, `chart_set::set_change`).
pub async fn med_list_impl(
    state: &AppState,
    patient_id: &str,
    seen_charts: Option<Vec<String>>,
) -> Result<ChartPane, String> {
    // Bound to the chart the webview is showing (`AppState::displayed_patient`): a read for a
    // chart the clerk has since left must not be rendered under the next one's header.
    let patient = state.displayed_patient(patient_id).await?;
    // The node resolves the chart SET itself; `list.charts` is what the view hands the webview
    // to send back with every write.
    // The set-aside versions come from the same snapshot, to show under their lines (slice 2a).
    let (list, versions, stat) = crate::chart_versions::read_chart_and_versions(state, patient)
        .await
        .map_err(|e| format!("{e:#}"))?;
    // NOT `?`: a failed read of the member identities must never hide the medication list
    // itself (availability over consistency). `chart_pane` turns it into a warning instead.
    let members = linked_members(state, &list.charts).await;
    // Likewise the links and their doubts: an unread list is worded in the pane, never a
    // failed open. (`read_record_links` takes the db lock itself; nothing here holds it.)
    let links = crate::link::record_links::read_record_links(state, &list.charts).await;
    // The possible-duplicate banner (R5a); every failure inside it is a worded line.
    let dups = crate::duplicates::duplicate_section(
        state,
        patient,
        &list.charts,
        members.as_deref().unwrap_or(&[]),
    )
    .await;
    // What joined or left the record since the set the window had on screen; never a failed
    // open (an unread departed chart is named by id).
    let change = match set_change(
        state,
        seen_charts.as_deref(),
        patient,
        &list.charts,
        members.as_deref().unwrap_or(&[]),
    )
    .await
    {
        SetChange::Changed(sentence) => Some(sentence),
        SetChange::Unchanged => None,
        // A window fault (#812): the chart still opens and nothing is guessed, but a colleague's
        // change may have gone unsaid, so the operator gets a line. Fixed words and a count
        // only — never the ids the window sent.
        SetChange::NotCompared => {
            eprintln!(
                "the window sent a seen chart set that could not be compared ({} id(s)); \
                 whether the record's charts changed while it was on screen was NOT said",
                seen_charts.as_deref().map_or(0, <[String]>::len)
            );
            None
        }
    };
    // Every current line against the live drug allergies (allergy slice 3). Never a failed open:
    // an unread allergy list is a worded line above the list, an absent or failing drug list
    // leaves lines "not checked".
    let allergy = crate::allergy_check::med_list_check(state, patient, &list).await;
    let mut pane = chart_pane(&list, patient, members, links, dups, change, allergy);
    // NOT `?` either: a failed versions read is worded above the list (`VERSIONS_NOT_READ`).
    match versions {
        Ok(v) => {
            let now = chrono::Local::now();
            crate::chart_versions::attach_versions(
                &mut pane.list.rows,
                &list.rows,
                &v,
                patient,
                &now,
            )
        }
        Err(why) => pane.versions_error = Some(why),
    }
    // Likewise the stat orders (`chart_stat::STAT_NOT_READ`); their words join the lines there.
    match stat {
        Ok(orders) => {
            let now = chrono::Local::now();
            crate::chart_stat::attach_stat(&mut pane.list.rows, &list.rows, &orders, patient, &now)
        }
        Err(why) => pane.stat_error = Some(why),
    }
    // What kind of chart this is, for the band over it (ADR-0115). Read last and never `?`:
    // an unread kind leaves the band the chart was opened with (`ChartPane::band`).
    pane.band = crate::chart_set::read_band(state, patient).await;
    Ok(pane)
}

/// Whether a signing key is held for the next act, and for whom.
#[derive(serde::Serialize)]
pub struct LockState {
    /// The staff ID whose key will sign the next act with no credential typed, while one is
    /// held. The window shows it so a clinician cannot sign believing they are someone else.
    pub held_by: Option<String>,
    /// This terminal's key hold (`--key-hold-seconds`): 0 on a shared terminal, where every act
    /// asks for a staff ID and passphrase.
    pub key_hold_secs: u64,
    /// True in fixture mode, where there is nothing to sign and nothing to write.
    pub mock: bool,
    /// Who the terminal says is at the keyboard (a claim, never authentication).
    pub whos_here: crate::whos_here::ClaimView,
    /// This terminal's idle re-lock (`--idle-lock-minutes`), in seconds, for `idle.js`.
    pub idle_lock_secs: u64,
}

/// The lock as it stands, read WITHOUT counting as activity (`AppState::key_status`).
pub(crate) async fn lock_state_impl(state: &AppState) -> LockState {
    let (whos_here, idle_lock_secs) = {
        let here = state.whos_here.lock().await;
        (
            crate::whos_here::claim_view(here.claim()),
            here.idle_lock.as_secs(),
        )
    };
    LockState {
        held_by: state.key_status(Now::read()).await,
        key_hold_secs: state.key_hold.as_secs(),
        mock: state.is_mock(),
        whos_here,
        idle_lock_secs,
    }
}

/// Report whether a key is still held.
///
/// The frontend polls this, so the window SHOWS the lock rather than the clinician
/// discovering it when a sign-off is refused — the same "state is ambient, never modal"
/// rule the shell design follows.
///
/// It goes through `key_status`, NOT `signer_for_act`, and that distinction is the whole
/// reason the two exist. This runs on a 10-second timer with nobody at the keyboard; treating
/// it as activity meant the window kept resetting its own idle clock and the key never
/// re-locked at all. See the `state` module doc.
#[tauri::command]
pub async fn lock_state(state: tauri::State<'_, AppState>) -> Result<LockState, String> {
    Ok(lock_state_impl(&state).await)
}

/// The explicit Lock: wipe the held key now, and report the lock as it then stands.
#[tauri::command]
pub async fn forget_held_key(state: tauri::State<'_, AppState>) -> Result<LockState, String> {
    state.forget_held_key().await;
    Ok(lock_state_impl(&state).await)
}

/// The clinician's own passphrase hint, shown once their staff ID is typed (design §5.4). `None`
/// when there is none, nobody has that ID, or in fixture mode. A failed read is a worded
/// refusal; its detail goes to stderr.
#[tauri::command]
pub async fn vault_hint(
    state: tauri::State<'_, AppState>,
    staff_id: String,
) -> Result<Option<String>, String> {
    vault_hint_impl(&state, &staff_id).await
}

pub async fn vault_hint_impl(state: &AppState, staff_id: &str) -> Result<Option<String>, String> {
    let Some(db) = state.db.as_ref() else {
        return Ok(None);
    };
    let read = match db.lock().await {
        Err(lost) => Err(anyhow::Error::from(lost)),
        Ok(db) => db
            .query_one("SELECT cairn_vault_hint($1)", &[&staff_id])
            .await
            .map(|row| row.get::<_, Option<String>>(0))
            .map_err(|e| db.explain(e.into())),
    };
    read.map_err(|e| {
        eprintln!("the passphrase hint could not be read: {e:#}");
        "The passphrase hint could not be read.".to_string()
    })
}

/// The strip's expiry warning (design §5.5): "Not yet confirmed by a superuser. {staff ID}'s
/// passphrase is refused from {date}." when the vault starts refusing `staff_id`'s unconfirmed
/// key within a week under the site's optional expiry, else `None`. Asked when a staff ID is typed (before the act), or
/// after a held-key act with none typed (`signer.js`): at most one read per sign. A failed read
/// is only a missing warning — an expired key's refusal still says why at the press — so it is
/// `None` on screen and the detail goes to stderr.
#[tauri::command]
pub async fn expiry_notice(
    state: tauri::State<'_, AppState>,
    staff_id: String,
) -> Result<Option<String>, String> {
    Ok(expiry_notice_impl(&state, &staff_id).await)
}

pub async fn expiry_notice_impl(state: &AppState, staff_id: &str) -> Option<String> {
    let db = state.db.as_ref()?;
    let read = match db.lock().await {
        Err(lost) => Err(anyhow::Error::from(lost)),
        Ok(db) => cairn_node::vault_admin::unconfirmed_expires_at(&db, staff_id)
            .await
            .map_err(|e| db.explain(e)),
    };
    match read {
        Ok(at) => crate::signer::expiry_notice(staff_id, at.as_deref(), &chrono::Local::now()),
        Err(e) => {
            eprintln!("the unconfirmed-key expiry could not be read: {e:#}");
            None
        }
    }
}

/// What the terminal lock screen is told (the words are `signer.js`'s contract).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TerminalUnlock {
    Unlocked,
    Wrong,
    /// No terminal passphrase is enrolled yet: the screen says so rather than leaving an
    /// installer locked out with no explanation.
    NotSet,
    /// The node could not be asked (lost connection, failed read). NOT a wrong passphrase: the
    /// operator must not conclude they forgot one they typed correctly.
    Fault,
}

/// Pure: the verdict for a PHC read that may have failed. A failure is `Fault`, never `Wrong`.
pub fn terminal_read_verdict<E>(
    read: Result<Option<String>, E>,
    passphrase: &str,
) -> TerminalUnlock {
    match read {
        Ok(phc) => terminal_verdict(phc.as_deref(), passphrase),
        Err(_) => TerminalUnlock::Fault,
    }
}

/// The verdict for `passphrase` against the node's terminal PHC, if one is set. A PHC that
/// cannot be checked is `Fault` (detail to stderr), never `Wrong`.
pub fn terminal_verdict(phc: Option<&str>, passphrase: &str) -> TerminalUnlock {
    let Some(phc) = phc else {
        return TerminalUnlock::NotSet;
    };
    match cairn_node::vault::terminal_unlock_ok(phc, passphrase) {
        Ok(true) => TerminalUnlock::Unlocked,
        Ok(false) => TerminalUnlock::Wrong,
        Err(e) => {
            eprintln!("the terminal passphrase could not be checked: {e:#}");
            TerminalUnlock::Fault
        }
    }
}

/// Does `passphrase` open this terminal (the shared staff passphrase, shown once when a live
/// window opens, design §5.4)? The lock screen itself is the webview's; this only answers. `Wrong` in fixture mode;
/// `Fault` when the PHC cannot be read (detail to stderr); `NotSet` when none is enrolled.
#[tauri::command]
pub async fn terminal_unlock(
    state: tauri::State<'_, AppState>,
    passphrase: String,
) -> Result<TerminalUnlock, String> {
    Ok(terminal_unlock_impl(&state, Zeroizing::new(passphrase)).await)
}

pub async fn terminal_unlock_impl(
    state: &AppState,
    passphrase: Zeroizing<String>,
) -> TerminalUnlock {
    let Some(db) = state.db.as_ref() else {
        return TerminalUnlock::Wrong;
    };
    let phc = match db.lock().await {
        Err(lost) => Err(anyhow::Error::from(lost)),
        Ok(db) => db
            .query_one("SELECT cairn_vault_terminal_phc()", &[])
            .await
            .map(|row| row.get::<_, Option<String>>(0))
            .map_err(|e| db.explain(e.into())),
    };
    if let Err(e) = &phc {
        eprintln!("the terminal passphrase could not be read: {e:#}");
    }
    terminal_read_verdict(phc, &passphrase)
}

/// What one sign-off gesture did — and, just as important, what it did not do.
#[derive(Debug, serde::Serialize)]
pub struct SignOffReport {
    /// Kept on the payload beside `text` (as `CeaseReport` keeps its counts); the webview says
    /// `text`, which already carries these.
    pub signed: usize,
    /// Lines whose own write failed. ADR-0060 decision 7: each attestation commits in its
    /// own transaction, so a failure here means THIS line was not signed and the lines signed
    /// beside it stay signed. Lines a stopped gesture never tried (#818) are not here: `text`
    /// names them.
    pub failed: Vec<String>,
    /// The outcome line the webview says (`write_failure::sign_off_outcome`): signed, NOT signed,
    /// where the gesture stopped early if it did (#818), and the chart's own reports — lines
    /// withheld, groups it could not display, lines elsewhere (#849), the linked charts it read across.
    pub text: String,
    /// `Unknown` when the line it stopped at may be signed: the list on screen may be behind the
    /// record, so the webview's re-read marks it "may be out of date" if it fails (#811).
    pub behind_the_record: Option<Recorded>,
}

/// Sign off every unsigned or stale drug on the chart — the ONE gesture (#288).
#[tauri::command]
pub async fn sign_off(
    state: tauri::State<'_, AppState>,
    patient_id: String,
    charts: Vec<String>,
    credential: Option<Credential>,
) -> Result<SignOffReport, ErrorView> {
    sign_off_impl(&state, &patient_id, charts, credential).await
}

/// `charts` is the chart SET the webview displayed (`MedListView::charts`, sent back as-is).
/// `credential` is the signer strip's staff ID and passphrase, if typed (`crate::signer`).
pub async fn sign_off_impl(
    state: &AppState,
    patient_id: &str,
    charts: Vec<String>,
    credential: Option<Credential>,
) -> Result<SignOffReport, ErrorView> {
    // FIRST: the chart the clinician was LOOKING AT when they pressed the button, and only if
    // it is still the open one — never "whatever is open now" (see
    // `AppState::displayed_patient`). First so that no other refusal can mask this one, and so
    // it is testable in fixture mode.
    let patient = state.displayed_patient(patient_id).await.map_err(refused)?;
    // SECOND: the set that chart reads over must still be the set whose list was on screen
    // (ADR-0076 decision 3). Also ahead of fixture mode's refusal, so a changed set is reported
    // as exactly that everywhere. This is the window's early snapshot; the orchestrator below
    // compares again against its own first read, and that one is authoritative.
    let read_set = read_chart_of(state, patient)
        .await
        .map_err(chart_read_failed)?
        .charts;
    // A CHANGED set is `Retry::AfterReread` (the screen is behind the record); an unreadable
    // list is a window fault and stays a plain refusal — `ChartSetError::into_view`.
    let shown = check_displayed_set(&read_set, &charts).map_err(ChartSetError::into_view)?;
    if state.is_mock() {
        return Err(refused(
            "fixture mode: this window is showing mock data and cannot write",
        ));
    }
    // ONE key for the whole list: one press, one credential (#288). A refusal is not a failure
    // to hide: the clinician needs to know nothing signed, and why.
    let (human_sk, human_kid) = state
        .signer_for_act(credential, Now::read())
        .await
        .map_err(|r| key_locked(&r))?;
    let node_kid = state
        .node_kid
        .as_deref()
        .ok_or_else(|| node_cannot_write("no node key"))?;

    // Timed around the WRITE only. The clinician's reading time is measured by the operator
    // runbook, not here: capturing it would mean timing how long someone spent thinking.
    let started = Instant::now();
    let outcome = {
        let mut db = state
            .db
            .as_ref()
            .ok_or_else(|| node_cannot_write("no database connection"))?
            .lock()
            .await?;
        let params = cairn_node::medication::AttestParams {
            human_sk: &human_sk,
            human_kid: &human_kid,
            basis: None,
            note: None,
        };
        let mut outcome = cairn_node::medication::signoff::sign_off_medication_list(
            &mut db,
            NodeKey::Public(node_kid),
            &state.node_origin,
            &params,
            patient,
            // What the webview displayed — the orchestrator re-compares it against its own
            // first read, so the authoritative check is against the screen itself.
            cairn_node::medication::signoff::ChartsShown::Displayed(&shown),
        )
        .await
        .map_err(|e| node_failure(&db.explain(e)))?;
        name_the_cut(
            outcome.interrupted.as_mut(),
            &mut outcome.failed,
            db.cut_off(),
        );
        outcome
    };
    let elapsed_ms = started.elapsed().as_millis().min(i32::MAX as u128) as i32;
    // Every field named, none behind `..` (#820): a field added to the outcome breaks this
    // build, so a new fact cannot be dropped from the report by default.
    let cairn_node::medication::signoff::SignOffOutcome {
        attested,
        // The window reports counts and names lines, not attestation ids.
        event_ids: _,
        // The window states no "nothing on this chart" sentence; the chart on screen shows it.
        total_rows: _,
        active_rows: _,
        withheld,
        separation_targets,
        groups_missing_from_chart,
        elsewhere,
        failed,
        interrupted,
        charts,
    } = outcome;

    // A gesture that stopped early (#818) is not a sample of what signing off costs, and its
    // connection is likely dead, so recording it would only log a false "succeeded".
    if interrupted.is_none() {
        record_timing(state, "signoff", attested.len(), elapsed_ms).await;
    }

    // Rendered by the SAME two functions the chart itself uses, so the promise made before the
    // gesture and the report made after it cannot word the same fact differently. The ids come
    // from the outcome — what the orchestrator actually did — not from a fresh read that might
    // already disagree.
    let notes = [
        withheld_report(&withheld, &separation_targets),
        missing_report(&groups_missing_from_chart, &separation_targets),
        elsewhere_report(&elsewhere),
        signed_across_message(&charts),
    ];
    let failed: Vec<String> = failed
        .iter()
        .map(|f| format!("thread {}: {}", f.medication_id, f.error))
        .collect();
    let (text, behind_the_record) =
        sign_off_outcome(attested.len(), &failed, interrupted.as_ref(), &notes);
    Ok(SignOffReport {
        signed: attested.len(),
        failed,
        text,
        behind_the_record,
    })
}

/// What one cease gesture did to a group's member threads.
#[derive(Debug, serde::Serialize)]
pub struct CeaseReport {
    pub ceased: usize,
    /// Member threads this gesture did NOT stop, named individually: those whose cessation
    /// failed, and those deliberately held back on a wrong-chart hazard line
    /// (`chart_set::cease_plan`). ADR-0060 again: one member failing must not un-stop the
    /// others, and it must never pass in silence.
    pub failed: Vec<String>,
    /// The outcome line the webview says: stopped, NOT stopped, and — for a thread whose commit
    /// got no ordinary answer (#814) — NOT known (`write_failure::cease_outcome`).
    pub text: String,
    /// `Unknown` when any thread's outcome is unknown: the list on screen may be behind the
    /// record, so the webview's re-read marks it "may be out of date" if it fails (#811).
    pub behind_the_record: Option<Recorded>,
}

/// Stop a drug — every member thread of the displayed line (on a wrong-chart hazard line,
/// every thread on the opened chart; see `chart_set::cease_plan`).
///
/// # Why this surface demands a reason and an author when the CLI verb does not
///
/// ADR-0060's generating framing: an order may be cancelled only by somebody TAKING
/// OWNERSHIP of the cancellation and GIVING A RATIONALE. `medication-cease` accepts neither
/// today (issue #342), which is a gap in a shipped verb's contract that this slice does not
/// reopen. But the fix #342 records is deliberately **local-authoring only** — a door-level
/// NOT NULL would fork the event set the moment a peer replicated a rationale-less
/// cessation — and this window IS a local-authoring surface. So it supplies both: the
/// signing clinician is the author (ADR-0053), and the reason is required here. The verb
/// stays unchanged; the window simply never walks the path #342 is about.
#[tauri::command]
pub async fn cease(
    state: tauri::State<'_, AppState>,
    group_id: String,
    reason: String,
    patient_id: String,
    charts: Vec<String>,
    credential: Option<Credential>,
) -> Result<CeaseReport, ErrorView> {
    cease_impl(&state, &patient_id, charts, &group_id, &reason, credential).await
}

/// `charts` and `credential` are exactly as for [`sign_off_impl`].
pub async fn cease_impl(
    state: &AppState,
    patient_id: &str,
    charts: Vec<String>,
    group_id: &str,
    reason: &str,
    credential: Option<Credential>,
) -> Result<CeaseReport, ErrorView> {
    // Asked ONCE, and FIRST, for the whole gesture — and only if it is the chart the clinician
    // was looking at (`AppState::displayed_patient`).
    let patient = state.displayed_patient(patient_id).await.map_err(refused)?;
    // Which threads make up this displayed line. Read rather than trusted from the caller:
    // the webview knows only the group id it was rendered with, and a reconciled group's
    // membership is a clinical fact the node owns. Read BEFORE the other refusals so the set
    // check (ADR-0076 decision 3) comes second, as it does for sign-off.
    let chart = read_chart_of(state, patient)
        .await
        .map_err(chart_read_failed)?;
    // The ONLY set check a cease gets: unlike sign-off, `cease_medication` takes one thread
    // and knows nothing of chart sets, so there is no orchestrator-side second compare. What
    // keeps a cease on the right chart regardless is decision 2 below — each thread is
    // written on the chart its own statement is on, read from this same `chart`.
    check_displayed_set(&chart.charts, &charts).map_err(ChartSetError::into_view)?;
    if state.is_mock() {
        return Err(refused(
            "fixture mode: this window is showing mock data and cannot write",
        ));
    }
    let reason = reason.trim().to_string();
    if reason.is_empty() {
        return Err(refused(
            "stopping a drug needs a reason — the record must say who stopped it \
                    and why (ADR-0060)",
        ));
    }
    let group: Uuid = group_id
        .parse()
        .map_err(|_| refused("not a medication id"))?;
    // Each member thread paired with the chart it LIVES on — a cessation is written to its
    // thread's own chart, never to the chart that happened to be opened (ADR-0076 decision
    // 2) — and, on a line withheld as a wrong-chart hazard, only the opened chart's threads
    // (see `cease_plan`). Held-back threads are reported with the failures: both are threads
    // this gesture did NOT stop, and the report must name every one.
    let row = chart
        .rows
        .iter()
        .find(|row| row.group_id == group)
        .ok_or_else(|| stale("that drug is no longer on this chart — nothing was done"))?;
    let plan = cease_plan(row, patient);
    // Nothing this chart may write: said now, before the key, as a release does — a passphrase
    // that writes nothing is a step paper never has — and not timed. On a hazard line the window
    // draws Stop only where `cease_plan` writes (#841), and an ordinary line has a thread unless
    // its read raced a reconcile — so a press reaching here means the list on screen is behind
    // the record: say so, so a failed re-read marks it out of date.
    if plan.write.is_empty() {
        return Ok(CeaseReport {
            ceased: 0,
            text: cease_outcome(0, &plan.held_back, &[]),
            failed: plan.held_back,
            behind_the_record: Some(Recorded::No),
        });
    }
    let (human_sk, human_kid) = state
        .signer_for_act(credential, Now::read())
        .await
        .map_err(|r| key_locked(&r))?;
    let node_kid = state
        .node_kid
        .as_deref()
        .ok_or_else(|| node_cannot_write("no node key"))?;

    let started = Instant::now();
    let mut ceased = 0usize;
    let mut failed = plan.held_back;
    // Each ordinary failure's class, for the refusal below when nothing was stopped (#840).
    let mut retries = Vec::new();
    let mut unknown = Vec::new();
    for (medication_id, thread_chart) in plan.write {
        // One member per call, and `cease_medication` opens its own transaction — so a
        // failure on one thread of a reconciled pair leaves the other one stopped rather
        // than rolling both back (ADR-0060 decision 7).
        let db = state
            .db
            .as_ref()
            .ok_or_else(|| node_cannot_write("no database connection"))?;
        let input = cairn_node::medication::CeaseMedicationInput {
            stopped: None,
            stopped_precision: None,
            reason: Some(reason.as_str()),
        };
        let author = cairn_node::medication::AuthorParams {
            human_sk: &human_sk,
            human_kid: &human_kid,
        };
        // A lost connection fails THIS thread only: an earlier one may already be written, so
        // it is reported with the others, never as "nothing was done" (#876).
        let result = match db.lock().await {
            Err(lost) => Err(anyhow::Error::from(lost)),
            Ok(mut db) => cairn_node::medication::cease_medication(
                &mut db,
                NodeKey::Public(node_kid),
                node_kid,
                &state.node_origin,
                thread_chart,
                medication_id,
                &input,
                Some(&author),
                None,
            )
            .await
            .map_err(|e| db.explain(e)),
        };
        match result {
            Ok(_) => ceased += 1,
            // A commit lost mid-flight may have stopped it (#814): not a failure, not a success.
            Err(e) => match cairn_node::db_diagnosis::commit_outcome_unknown_event(&e) {
                Some(event) => unknown.push(UnknownThread {
                    thread: medication_id,
                    event,
                    cause: cairn_gui_live::cause_of(&e),
                }),
                None => {
                    retries.push(node_failure(&e).retry);
                    failed.push(format!("thread {medication_id}: {e:#}"))
                }
            },
        }
    }
    // Every write failed and none is unknown: nothing was stopped, so this is a refusal, not a
    // report (#840) — as a report it dropped the failure's class, so a stale refusal left the
    // list unmarked if the re-read after it failed. Not timed: no gesture was made.
    if let Some(retry) = retry_when_nothing_written(ceased, &unknown, &retries) {
        return Err(ErrorView {
            text: cease_outcome(0, &failed, &[]),
            retry,
        });
    }
    let elapsed_ms = started.elapsed().as_millis().min(i32::MAX as u128) as i32;
    // As for a sign-off: a gesture with an unknown outcome is no timing sample (#818 review).
    // `ceased > 0` is belt and braces: a cease that stopped nothing has returned above.
    if unknown.is_empty() && ceased > 0 {
        record_timing(state, "cease", 1, elapsed_ms).await;
    }

    let text = cease_outcome(ceased, &failed, &unknown);
    // Said only when every thread of this press stopped for certain (see `already_stopped_note`).
    let landed_in_full = ceased > 0 && failed.is_empty() && unknown.is_empty();
    let text = match already_stopped_note(row, landed_in_full) {
        Some(note) => format!("{text} {note}"),
        None => text,
    };
    Ok(CeaseReport {
        ceased,
        failed,
        text,
        behind_the_record: (!unknown.is_empty()).then_some(Recorded::Unknown),
    })
}

/// Read one named chart, from the node or from fixtures. Callers resolve WHICH chart first —
/// `AppState::displayed_patient` for the open chart, `AppState::shown` for one being compared
/// (`link::same_person::compare_impl`); this only reads.
///
/// The error stays an `anyhow::Error`, not text: a write gesture starts with this read, so it
/// is where a dead connection is reopened, and a reopen the server refused must keep its class
/// for `chart_read_failed` (#880). A reader that only shows the error renders it with `{e:#}`.
pub(crate) async fn read_chart_of(
    state: &AppState,
    patient: Uuid,
) -> anyhow::Result<PatientMedicationList> {
    let Some(db) = state.db.as_ref() else {
        use cairn_gui_data::port::ClinicalData;
        return cairn_gui_data::mock::MockData::with_fixtures()
            .medications(&patient.to_string())
            .map_err(|e| anyhow::anyhow!("{e:?}"));
    };
    let mut db = db.lock().await?;
    // One snapshot for the whole read (#864): no line stopped without its reason.
    cairn_node::medication::snapshot::in_snapshot(&mut db, async |tx| {
        cairn_node::medication::read::list_patient_medications(tx, patient).await
    })
    .await
    .map_err(|e| db.explain(e))
}

/// Record what a gesture cost, and never let that recording fail the gesture.
///
/// Timing is observability. A metric that can turn a successful clinical act into a
/// reported failure is a metric that has been allowed to matter more than the act — so the
/// error goes to stderr and the caller is never told.
pub(crate) async fn record_timing(state: &AppState, kind: &str, items: usize, elapsed_ms: i32) {
    let Some(db) = state.db.as_ref() else { return };
    // Never reopens: a reopen here would spend the attempt the act's own re-read needs (#876).
    let Some(db) = db.lock_if_open().await else {
        eprintln!("gesture timing not recorded: the connection is closed");
        return;
    };
    if let Err(e) = cairn_node::ui_timing::record_gesture(&*db, kind, items, elapsed_ms).await {
        // Not "the act succeeded": a gesture whose every line failed is timed too, and its
        // connection may be the very thing that failed it. The act reports its own outcome.
        eprintln!("gesture timing not recorded (the act reports its own outcome): {e:#}");
    }
}

#[cfg(test)]
#[path = "commands_tests.rs"]
pub(crate) mod tests;
