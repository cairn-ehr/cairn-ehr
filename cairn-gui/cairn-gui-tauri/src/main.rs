//! Cairn's reference med-list window (#288) — the first runnable clinical surface.
//!
//! # What this binary is, and what it deliberately is not
//!
//! It is a Tauri 2 window whose front door is the §5.3/§5.8 search-before-create funnel
//! (slice 2c): a clerk browses for an existing chart and opens it, or — only when nothing fits —
//! registers a new patient, answering the prompt the registration search raises. Either way the
//! chart opens under a persistent identity header, because the paper affordance for "am I on
//! the right chart?" is possession, not a dropdown or a confirmation dialog (principle 3).
//! `--patient <uuid>` still opens straight onto one chart — the timing runbook and the
//! accessibility pass launch that way.
//!
//! It talks to Postgres directly rather than through a native API, which is the ADR-0021
//! privilege gradient working as designed, not a shortcut: the safety floor is IN the
//! database, so a client with raw SQL access still cannot break it. When the native API
//! (ADR-0023, Phase 8) lands, this window is expected to move onto it — the read path it
//! calls is already the single mapping both would share.
//!
//! `--mock` runs the whole window against fixtures with no database at all. That is a
//! shipped mode, not a toy: it is what the operator accessibility pass and the timing
//! runbook use on a laptop.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod allergies;
#[cfg(test)]
mod allergies_webview_tests;
mod allergy_check;
mod allergy_overlays;
#[cfg(test)]
mod allergy_overlays_webview_tests;
mod allergy_pane;
mod chart_set;
mod chart_stat;
mod chart_versions;
#[cfg(test)]
mod chart_view_webview_tests;
#[cfg(test)]
mod command_registry_tests;
mod commands;
mod countersign_tray;
#[cfg(test)]
mod countersign_tray_webview_tests;
#[cfg(test)]
mod db_gate_ran_tests;
#[cfg(test)]
mod delabel_webview_tests;
#[cfg(test)]
mod drug_pick_webview_tests;
mod duplicates;
mod enrol;
#[cfg(test)]
mod frame_dashboard_webview_tests;
#[cfg(test)]
mod frame_webview_tests;
mod funnel;
mod hold;
#[cfg(test)]
mod holds_webview_tests;
#[cfg(test)]
mod launch_posture_tests;
#[cfg(test)]
mod leave_chart_webview_tests;
mod link;
mod med_chart;
#[cfg(test)]
mod med_chart_line_webview_tests;
#[cfg(test)]
mod med_chart_webview_tests;
mod med_chart_write;
mod med_line_sign;
mod med_list;
#[cfg(test)]
mod med_list_claim_webview_tests;
mod med_list_delabel;
mod med_list_judge;
mod med_list_restore;
#[cfg(test)]
mod med_list_review_webview_tests;
mod med_list_sign;
#[cfg(test)]
mod med_list_source_webview_tests;
mod med_list_versions;
mod med_list_versions_sign;
#[cfg(test)]
mod med_list_versions_webview_tests;
#[cfg(test)]
mod med_list_webview_tests;
mod med_stat;
#[cfg(test)]
mod med_stat_webview_tests;
mod med_version_check;
#[cfg(test)]
mod med_versions_settle_webview_tests;
#[cfg(test)]
mod node_key_guard_tests;
#[cfg(test)]
mod node_lock_explains_tests;
mod notes;
#[cfg(test)]
mod notes_compound_webview_tests;
#[cfg(test)]
mod notes_discard_webview_tests;
#[cfg(test)]
mod notes_fork_webview_tests;
#[cfg(test)]
mod notes_move_exceptions_webview_tests;
#[cfg(test)]
mod notes_move_webview_tests;
#[cfg(test)]
mod notes_sign_off_webview_tests;
#[cfg(test)]
mod notes_webview_tests;
#[cfg(test)]
mod patient_name_inventory_tests;
mod person_menu;
mod person_menu_view;
#[cfg(test)]
mod person_menu_webview_tests;
#[cfg(test)]
mod read_again_webview_tests;
mod reattribution;
mod rekey;
mod release_fetch;
#[cfg(test)]
mod reread_webview_tests;
mod reseal;
mod signer;
#[cfg(test)]
mod signer_webview_tests;
#[cfg(test)]
mod source_guard;
#[cfg(test)]
mod stale_list_webview_tests;
mod state;
mod superuser_panel;
mod supervision_panel;
mod terminal_id;
mod terminal_launch;
mod update;
#[cfg(test)]
mod update_webview_tests;
#[cfg(test)]
mod waiting_webview_tests;
mod whos_here;
#[cfg(test)]
mod whos_here_webview_tests;
mod worklist;
mod write_failure;

use clap::Parser;
use state::AppState;
use tauri::Manager;

#[derive(Parser)]
#[command(
    name = "cairn-med-list",
    about = "Cairn reference UI — find or register a patient, then their medication chart"
)]
struct Cli {
    /// Open straight onto this chart. Without it the window opens on the patient search.
    #[arg(long)]
    patient: Option<uuid::Uuid>,

    /// PostgreSQL connection string for this node's database.
    // The value can carry a password, so `--help` never prints it.
    #[arg(
        long,
        env = "CAIRN_CONN",
        hide_env_values = true,
        default_value = "host=/tmp dbname=cairn"
    )]
    conn: String,

    /// This terminal's own directory (its key and the node's pin), for a node on ANOTHER machine:
    /// the window then reaches it only through the node's gateway, over the pinned TLS link
    /// (#909 slice B). Left out for a node on this machine.
    #[arg(long)]
    terminal_dir: Option<std::path::PathBuf>,

    /// The node's fingerprint as its operator reads it out from `gateway-setup`, given once, at
    /// this terminal's first launch, to pin the node's key. A stored pin is never replaced by it.
    #[arg(long)]
    node_fingerprint: Option<String>,

    /// How long a clinician's key stays held after an act, so their next act needs no
    /// passphrase (spec §5.4 "key hold"). 0, the default, is a SHARED terminal: every act
    /// carries a staff ID and passphrase. A personal workstation may hold up to 900 s (the
    /// idle timeout). The clinician's key itself comes from the node's vault per act; it is
    /// never a file this window opens. The node seals and holds custody, the
    /// human authors and vouches (ADR-0053).
    #[arg(long, default_value = "0", value_parser = signer::parse_key_hold)]
    key_hold_seconds: std::time::Duration,

    /// After this many minutes with no keystroke, pointer, input or scroll, the terminal re-locks:
    /// the chart leaves the screen, any held key is forgotten and so is who's here (design §3.3).
    /// 1 to 240; 15 by default. A separate setting from the key hold's cap.
    #[arg(long, default_value = "15", value_parser = whos_here::parse_idle_lock_minutes)]
    idle_lock_minutes: std::time::Duration,

    /// This terminal's release folder, shared with its installer (#909 slice C2): the window
    /// stages a newer release from the node in `<dir>/incoming/` and reads the installer's
    /// `<dir>/state/status.json`. Left out, the window fetches nothing.
    #[arg(long)]
    release_dir: Option<std::path::PathBuf>,

    /// Run against fixtures with no database. Clinical writes (sign-off, stopping a drug) are
    /// refused in this mode; registering a patient succeeds into an in-memory population that
    /// vanishes with the window.
    #[arg(long)]
    mock: bool,
}

fn main() -> anyhow::Result<()> {
    // `--print-schema-generation` (`update::PRINT_FLAG`): print this program's schema generation
    // and hash, then exit, connecting to nothing — what a running OLDER window asks of the program
    // installed here before it restarts into it. Answered from the raw arguments BEFORE clap, so
    // no argument this build requires or refuses can stop an older window's question (ADR-0111).
    if update::asks_for_generation_line(std::env::args_os()) {
        use cairn_node::db::{embedded_schema_hash, embedded_schema_version};
        println!(
            "{}",
            update::generation_line(embedded_schema_version(), embedded_schema_hash())
        );
        return Ok(());
    }
    // `--print-release-version` (`update::RELEASE_FLAG`): the signed release this build carries,
    // answered the same way, before clap (#909 slice C2).
    if update::asks_for_release_line(std::env::args_os()) {
        println!("{}", update::release_line(update::release_version()));
        return Ok(());
    }
    let cli = Cli::parse();

    // A tokio runtime built by hand rather than by `#[tokio::main]`, because Tauri owns the
    // main thread for the event loop.
    //
    // THIS BINDING IS LOAD-BEARING — do not inline it into the `block_on` below. Commands do
    // NOT run on it (Tauri drives those on its own `tauri::async_runtime`); what it hosts is
    // the `tokio::spawn`ed tokio_postgres connection task of the window's working connection
    // (`connect_with_task` in `build_live_state`; the schema check's connection is dropped
    // once read). Drop this runtime and that task stops being polled, so every query for the rest
    // of the session hangs or fails. Keeping it alive until `main` returns is the point.
    // (A connection REOPENED after a loss, #807, spawns its task on Tauri's runtime instead,
    // because the reopen runs inside a command; that runtime lives as long as the app.)
    let runtime = tokio::runtime::Runtime::new()?;

    let app_state = if cli.mock {
        // Fixture mode carries NO connection and NO node key — not a flag that says so. The
        // one constructor that builds it is `AppState::mock`, so the two cannot drift apart.
        let mut state = AppState::mock(cli.patient);
        state.whos_here.get_mut().idle_lock = cli.idle_lock_minutes;
        state
    } else {
        runtime.block_on(build_live_state(&cli))?
    };

    tauri::Builder::default()
        // Managed at builder time, so no command can meet unmanaged state: Tauri 2 creates the
        // config-declared window BEFORE the setup hook runs (`tauri` 2.13.1 `src/app.rs:2932-2940`).
        .manage(app_state)
        // Only the terminal id waits for setup, which alone can name the config directory. A
        // note write served before it is filled refuses (`notes::terminal_of`).
        .setup(|app| {
            let id = terminal_id_or_ephemeral(app.path().app_config_dir());
            // `set` fails only if already set, and nothing else sets it.
            let _ = app.state::<AppState>().terminal_id.set(id);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::med_list,
            commands::lock_state,
            commands::vault_hint,
            commands::expiry_notice,
            commands::terminal_unlock,
            commands::forget_held_key,
            commands::sign_off,
            commands::cease,
            allergies::allergy_list,
            allergies::allergy_record,
            allergies::allergy_none,
            allergy_check::drug_search,
            med_chart::med_line_read,
            med_chart::med_drug_search,
            med_chart::med_line_check,
            med_list::med_list_read,
            med_list::med_list_save,
            med_list::med_list_delete,
            med_list::med_list_take,
            med_list_sign::med_list_sign,
            med_list_versions::med_list_from_save,
            med_list_restore::med_list_restore_open,
            med_version_check::med_version_check,
            med_stat::med_stat_give,
            med_stat::med_stat_strike,
            allergy_overlays::allergy_challenge,
            allergy_overlays::allergy_retract,
            notes::note_list,
            notes::note_draft_save,
            notes::note_sign,
            notes::sign_off::note_sign_off,
            notes::review::note_review_cosign,
            notes::discard::note_discard,
            notes::note_draft_take,
            reattribution::destinations::move_destinations,
            reattribution::move_note::move_note,
            reattribution::move_note::withdraw_note_move,
            whos_here::whos_here_directory,
            whos_here::whos_here_pick,
            whos_here::relock,
            person_menu::person_menu,
            person_menu::person_menu_open,
            person_menu::whos_here_counts,
            enrol::enrol_member,
            rekey::rekey_member,
            superuser_panel::list_unconfirmed,
            superuser_panel::list_enrollers,
            superuser_panel::set_enroller,
            superuser_panel::set_countersigner,
            superuser_panel::judge_key,
            supervision_panel::list_supervision,
            supervision_panel::list_my_supervisees,
            supervision_panel::supervision_act,
            reseal::change_passphrase,
            hold::withhold,
            hold::release,
            funnel::commands::funnel_status,
            funnel::commands::form_edited,
            funnel::commands::browse,
            funnel::commands::prompt_search,
            funnel::commands::register,
            funnel::commands::register_training,
            funnel::commands::open_chart,
            funnel::commands::close_chart,
            link::same_person::compare_records,
            link::same_person::link_records,
            link::unlink::compare_linked,
            link::unlink::unlink_records,
            link::confirm::confirm_link,
            link::search::link_search,
            duplicates::record_different_people,
            duplicates::duplicate_banner,
            worklist::duplicate_tray_count,
            worklist::duplicate_worklist,
            countersign_tray::countersign_tray_count,
            countersign_tray::countersign_tray_list,
            countersign_tray::detail::countersign_move_detail,
            countersign_tray::act::countersign_waiting_move,
            countersign_tray::act::decline_waiting_move,
            update::update_state,
            update::installed_program,
            update::restart_window,
        ])
        .run(tauri::generate_context!())
        .map_err(|e| anyhow::anyhow!("the window could not start: {e}"))
}

/// This terminal's id from the config directory, or — when that cannot be read or written — a
/// fresh one for this session only, said on stderr.
///
/// Never a failed launch: reading a chart needs no terminal id (availability over consistency),
/// and a window that cannot open is worse than one whose drafts, after a restart, read as another
/// terminal's. Those drafts stay visible and readable, just not editable here.
fn terminal_id_or_ephemeral(dir: tauri::Result<std::path::PathBuf>) -> String {
    let kept = dir
        .map_err(|e| std::io::Error::other(e.to_string()))
        .and_then(|dir| terminal_id::load_or_mint_terminal_id(&dir));
    kept.unwrap_or_else(|e| {
        eprintln!(
            "this terminal's id could not be kept ({e}); using one for this session only — \
             drafts started now will read as another terminal's after a restart"
        );
        uuid::Uuid::now_v7().to_string()
    })
}

/// Choose the link (local, or pinned to a remote node's gateway), check (never load) the schema
/// stamp, and read this node's identity — everything a writing window needs before it shows
/// anything.
///
/// The window holds NO node secret key (#909): only the node's public id, read here. What the
/// node itself must sign runs on its terminal service.
///
/// Whether the node may AUTHOR is NOT asked here, and a "no" never fails the launch: reading a
/// chart needs no actor. The front door asks on every `funnel_status` and says, in the chrome,
/// what an operator must do (`FunnelBackend::provisioning`, #654 option 2, #882). Nor is whether
/// this connection is over-powered: the same chrome line says "this window cannot sign" before
/// anyone writes an act (`FunnelBackend::posture`, #914), and signing asks again for itself.
async fn build_live_state(cli: &Cli) -> anyhow::Result<AppState> {
    // Choose the link BEFORE any connect: this window sends passphrases and signing keys over
    // the connection (#899), so a remote database is reached only through the node's gateway
    // over the pinned TLS link, and refused without a terminal directory (#909 slice B).
    let link = cairn_node::terminal_link::prepare(
        &cli.conn,
        cli.terminal_dir.as_deref(),
        cli.node_fingerprint.as_deref(),
    )
    .await?;
    // The window's own login cannot replay DDL (db/062), so it CHECKS the stamp the owner's
    // install/upgrade step left instead of loading the schema (#898). That also means it no
    // longer runs the deferred-event re-adjudication connect_and_load_schema did on every connect;
    // serve/run do not run it either; only one-off loader verbs do (#912).
    let checker =
        terminal_launch::first_connect(&link, &cli.conn, cli.terminal_dir.as_deref()).await?;
    let stamp = cairn_node::db::read_schema_stamp(&checker).await?;
    // Below the floor, or refused, the window opens nothing; an update waiting still opens.
    let verdict = update::launch_verdict(cairn_node::window_floor::window_verdict(
        stamp.as_ref(),
        cairn_node::db::embedded_schema_version(),
    ))
    .map_err(anyhow::Error::msg)?;
    let identity = cairn_node::identity::load_local(&checker).await?;
    drop(checker);
    // ONE connection, shared by the chart commands and the funnel's live port, reopened from
    // the same string through the same link if it is lost (#807), and cut off when a command
    // holds it too long (#875). Opened apart from the check above, which keeps no task handle.
    let (client, task) = link.connect_with_task(&cli.conn).await?;
    let db = std::sync::Arc::new(
        cairn_gui_live::NodeConnection::reopening_via(client, task, cli.conn.clone(), link).await?,
    );
    let live = cairn_gui_live::LiveData::sharing(db.clone(), &identity);
    Ok(AppState {
        db: Some(db),
        node_kid: Some(identity.pubkey_hex.clone()),
        node_origin: identity.node_id_hex,
        chart: tokio::sync::Mutex::new(cli.patient.map(funnel::window::OpenChart::by_id)),
        funnel_backend: funnel::backend::FunnelBackend::Live(live),
        funnel: tokio::sync::Mutex::new(cairn_gui_funnel::FunnelSession::new()),
        shown: tokio::sync::Mutex::new(Default::default()),
        key_hold: cli.key_hold_seconds,
        session: tokio::sync::Mutex::new(Default::default()),
        // Filled in `main`'s setup hook, which alone can name the config directory.
        terminal_id: std::sync::OnceLock::new(),
        whos_here: tokio::sync::Mutex::new(whos_here::Here::new(cli.idle_lock_minutes)),
        verdict: verdict.into(),
        last_stamp: stamp.into(),
        // The path Tauri's restart relaunches; unreadable reads as "nothing installed".
        launched_exe: tauri::process::current_binary(&Default::default())
            .ok()
            .map(update::exe_path),
        release: release_fetch::Courier::new(cli.release_dir.clone()),
    })
}
