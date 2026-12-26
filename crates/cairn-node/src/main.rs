use anyhow::Context;
use cairn_node::node_key::NodeKey;
use clap::{Parser, Subcommand};
use std::io::IsTerminal;
use std::net::SocketAddr;
use std::path::PathBuf;
use uuid::Uuid;
use zeroize::Zeroizing;

/// The single prompt string + no-echo behaviour for the operational passphrase,
/// shared by every command that reads the secret interactively. One copy so the
/// wording and echo policy can never drift between `init`/`seal-key` and the runtime.
///
/// Returns a `Zeroizing<String>` so the secret is wiped from heap memory on drop
/// (issue #46): `rpassword` flushes its own internal buffer, but the copy we hold and
/// pass on to the KDF would otherwise linger in freed memory.
fn prompt_passphrase() -> anyhow::Result<Zeroizing<String>> {
    Ok(Zeroizing::new(rpassword::prompt_password(
        "operational passphrase: ",
    )?))
}

/// Resolve the operational passphrase: from `--passphrase` (which clap also fills from
/// the CAIRN_KEY_PASSPHRASE env var), else an interactive no-echo prompt. Errors if none
/// is available — we never write an unsealed key implicitly (use --insecure-plaintext).
///
/// The result is `Zeroizing<String>` and stays wrapped all the way to the Argon2 call,
/// so the passphrase is zeroed on drop wherever the short-lived CLI arm ends (issue #46).
fn resolve_passphrase(flag: Option<String>) -> anyhow::Result<Zeroizing<String>> {
    if let Some(p) = flag.filter(|s| !s.is_empty()) {
        return Ok(Zeroizing::new(p));
    }
    let p = prompt_passphrase()?;
    if p.is_empty() {
        anyhow::bail!("no passphrase provided (or use --insecure-plaintext)");
    }
    Ok(p)
}

/// A NEW vault passphrase: from the verb's flag/env or prompted twice, no echo. Refuses an empty
/// one, one of only spaces, or two entries that differ; never echoes either in the error.
fn resolve_new_vault_passphrase(flag: Option<String>) -> anyhow::Result<Zeroizing<String>> {
    if let Some(p) = flag.filter(|s| !s.is_empty()) {
        let p = Zeroizing::new(p);
        confirm_new_passphrase(&p, &p)?;
        return Ok(p);
    }
    let first = Zeroizing::new(rpassword::prompt_password("new passphrase: ")?);
    let again = Zeroizing::new(rpassword::prompt_password("again: ")?);
    confirm_new_passphrase(&first, &again)?;
    Ok(first)
}

/// Pure: a new passphrase must be usable (not empty, not only spaces: the window would never send
/// it) and typed identically twice. The error names neither.
fn confirm_new_passphrase(first: &str, again: &str) -> anyhow::Result<()> {
    if !cairn_node::vault::passphrase_is_usable(first) {
        anyhow::bail!("no passphrase provided (spaces alone are not one)");
    }
    if first != again {
        anyhow::bail!("the two entries differ; nothing was changed");
    }
    Ok(())
}

/// Load the signing key for a command. Uses CAIRN_KEY_PASSPHRASE; a plaintext key
/// needs no secret. We attempt the load ONCE and react only to the typed `Sealed`
/// error — there is no separate `key_at_rest_state` read that could race the load
/// (a transient unreadable-file blip would otherwise misclassify and skip the prompt).
///
/// `allow_prompt` decides the sealed-but-no-env-secret case:
///   - interactive commands (`pair-*`, `unpeer`) prompt no-echo on the tty;
///   - the UNATTENDED daemon (`run`/`serve`) must NEVER prompt — it fails fast with a
///     legible error instead, so a headless start can't block forever on a tty that
///     has no human (the availability floor: a stuck daemon serves nothing).
fn load_signing_key(
    path: &std::path::Path,
    allow_prompt: bool,
) -> anyhow::Result<cairn_event::SigningKey> {
    use cairn_node::keystore::{load, KeystoreError};
    // Hold the env-provided secret as Zeroizing too, so the copy we lifted out of the
    // environment is wiped on drop (issue #46). We can't scrub the OS env store itself.
    let env_secret = std::env::var("CAIRN_KEY_PASSPHRASE")
        .ok()
        .filter(|s| !s.is_empty())
        .map(Zeroizing::new);
    match load(path, env_secret.as_ref().map(|s| s.as_str())) {
        Ok(sk) => Ok(sk),
        Err(KeystoreError::Sealed) => {
            if !allow_prompt {
                anyhow::bail!(
                    "signing key is sealed but CAIRN_KEY_PASSPHRASE is not set; set it for \
                     unattended `run`/`serve` (the key was sealed at `init`; \
                     re-provision with --insecure-plaintext only for throwaway test nodes)"
                );
            }
            let p = prompt_passphrase()?;
            Ok(load(path, Some(p.as_str()))?)
        }
        Err(e) => Err(e.into()),
    }
}

/// The body of both `provision-*-role` verbs: they differ only in the group role, the password
/// variable and the wording, all carried by [`cairn_node::window_access::LoginGroup`]. Every
/// refusal (the password, a remote database, a trusting cluster, the role) comes before the
/// first mutation; `tests/provision_window_role.rs` pins that source order for this function.
async fn provision_login_verb(
    conn: &str,
    role: &str,
    group: cairn_node::window_access::LoginGroup,
) -> anyhow::Result<()> {
    use cairn_node::window_access as wa;
    // Order matters: the role name first, so an unsafe one is refused before any password is
    // asked for (#916); then the cluster, BEFORE anything is mutated (the schema load is a
    // mutation). An existing role is judged after the load, inside provision_login, still
    // before any of ITS DDL.
    wa::check_role_name(role, group)?;
    let (env, label) = (group.password_env(), group.label());
    let unchanged = format!("the {label} login was not created or changed");
    let given = match std::env::var(env) {
        Err(std::env::VarError::NotPresent) => None,
        Err(std::env::VarError::NotUnicode(_)) => {
            anyhow::bail!("{env} is not valid text; {unchanged}")
        }
        // Set but empty is a mistake (a failed `$(cat file)`), never "keep the old one".
        Ok(p) if p.trim().is_empty() => anyhow::bail!(
            "{env} is set but empty; give the password, or unset it \
             (a new login is then asked for one, an existing login keeps its own); \
             {unchanged}"
        ),
        Ok(p) => Some(Zeroizing::new(p)),
    };
    cairn_node::conn_posture::require_local(conn)?;
    let owner = cairn_node::db::connect(conn).await?;
    let rules = wa::read_hba_rules(&owner).await?;
    wa::hba_freshness(wa::hba_file_is_stale(&owner).await?).map_err(|e| anyhow::anyhow!(e))?;
    for w in wa::hba_verdict(&rules).map_err(|e| anyhow::anyhow!(e))? {
        eprintln!("warning: {w}");
    }
    drop(owner);
    let db = cairn_node::db::connect_and_load_schema(conn).await?;
    let password = match given {
        Some(p) => Some(p),
        None if !wa::role_exists(&db, role).await? => {
            // Twice: a typo here makes a login nobody can use, and a re-run would not ask.
            let first = Zeroizing::new(rpassword::prompt_password(format!(
                "password for {role}: "
            ))?);
            let again = Zeroizing::new(rpassword::prompt_password("again: ")?);
            if first != again {
                anyhow::bail!(
                    "the two entries differ; the {label} login was not created or changed"
                );
            }
            Some(first)
        }
        None => None,
    };
    if password.as_ref().is_some_and(|p| p.trim().is_empty()) {
        anyhow::bail!("no password provided (spaces alone are not one)");
    }
    wa::provision_login(&db, role, password.as_ref().map(|p| p.as_str()), group).await?;
    let how = if password.is_some() {
        "password set"
    } else {
        "password unchanged"
    };
    match group {
        wa::LoginGroup::Window => println!(
            "window login '{role}' provisioned and granted cairn_window ({how})\n\
             start the window with CAIRN_CONN=\"<this connection> user={role} password=…\" \
             in its environment, not --conn: a command-line argument is visible to every \
             account on this machine"
        ),
        wa::LoginGroup::TerminalService => println!(
            "terminal-service login '{role}' provisioned and granted cairn_terminal_service ({how})\n\
             start the service with CAIRN_CONN=\"<this connection> user={role} password=…\" \
             in its environment, not --conn: a command-line argument is visible to every \
             account on this machine:  cairn-node terminal-service"
        ),
    }
    Ok(())
}

/// clap's parser for `--basis`: the wire word, or a refusal that lists the five.
fn parse_basis(word: &str) -> Result<cairn_event::reattribution::Basis, String> {
    use cairn_event::reattribution::Basis;
    Basis::from_wire(word).ok_or_else(|| {
        let all: Vec<&str> = Basis::ALL.iter().map(|b| b.wire()).collect();
        format!("must be one of {}", all.join(", "))
    })
}

/// clap's parser for `--dose-received-by`: the wire word, or a refusal that lists the three.
fn parse_dose_received_by(
    word: &str,
) -> Result<cairn_event::reattribution::DoseReceivedBy, String> {
    use cairn_event::reattribution::DoseReceivedBy;
    DoseReceivedBy::from_wire(word).ok_or_else(|| {
        let all: Vec<&str> = DoseReceivedBy::ALL.iter().map(|d| d.wire()).collect();
        format!("must be one of {}", all.join(", "))
    })
}

/// Load a human attester key — for every human-attested verb (`identify-patient --link`,
/// `link-charts`, `unlink-charts`, …). Mirrors `load_signing_key` but keyed on the SEPARATE
/// attester passphrase (flag / CAIRN_ATTESTER_PASSPHRASE / prompt) so the attester key is
/// distinct from the node's own operational key.
fn load_attester_key(
    path: &std::path::Path,
    passphrase: Option<String>,
) -> anyhow::Result<cairn_event::SigningKey> {
    use cairn_node::keystore::{load, KeystoreError};
    // Hold the secret in Zeroizing so it is wiped on drop (issue #46).
    let secret = passphrase.filter(|s| !s.is_empty()).map(Zeroizing::new);
    match load(path, secret.as_ref().map(|s| s.as_str())) {
        Ok(sk) => Ok(sk),
        Err(KeystoreError::Sealed) => {
            let p = prompt_passphrase()?;
            Ok(load(path, Some(p.as_str()))?)
        }
        Err(e) => Err(e.into()),
    }
}

/// The line the tray and the countersigner print for a move that states who received a dose
/// recorded as given. "A dose", not "the dose": a peer's move, admitted as stated, can carry the
/// key when none of its events records one. `word` is the stored text as read: a peer may send a
/// word this build does not know (or a JSON number, read as its text), and it is shown as it is,
/// never parsed and dropped.
fn dose_statement(word: &str) -> String {
    format!("the mover states who received a dose recorded as given: {word}")
}

/// `reattribution-countersign` / `reattribution-withdraw`: unseal the signer's key, print the move
/// being acted on, then submit the follow-up. The database door decides; its refusal is not reworded.
async fn reattribution_follow_up(
    conn: &str,
    countersign: bool,
    move_id: Uuid,
    attester_key: &std::path::Path,
    attester_passphrase: Option<String>,
) -> anyhow::Result<()> {
    let human_sk = load_attester_key(attester_key, attester_passphrase)?;
    let human_kid = hex::encode(human_sk.verifying_key().to_bytes());
    let mut db = cairn_node::db::connect(conn).await?;
    if !cairn_node::identify::attester_is_enrolled_human(&db, &human_kid).await? {
        anyhow::bail!("--attester-key is not an enrolled human actor; run `enroll-human` first");
    }
    let id = cairn_node::identity::load_local(&db).await?;
    let signer = cairn_node::chart_link::Reviewer {
        human_sk: &human_sk,
        human_kid: &human_kid,
    };
    // Show what is being acted on BEFORE submitting, so a refusal still shows what was
    // refused. The database, not this verb, decides whether the act is allowed.
    let m = cairn_node::reattribution_followup::read_move(&db, move_id).await?;
    println!(
        "move {move_id}: chart {} to chart {} by key {}\n  basis {}: {}",
        m.from, m.to, m.mover_key, m.basis, m.reason
    );
    for e in &m.events {
        println!("  {e}");
    }
    if let Some(word) = &m.dose_received_by {
        println!("  {}", dose_statement(word));
    }
    let (done, ev) = if countersign {
        let ev = cairn_node::reattribution_followup::countersign_move(
            &mut db,
            &signer,
            &id.node_id_hex,
            move_id,
        )
        .await?;
        ("countersigned", ev)
    } else {
        let ev = cairn_node::reattribution_followup::withdraw_move(
            &mut db,
            &signer,
            &id.node_id_hex,
            move_id,
        )
        .await?;
        ("withdrawn", ev)
    };
    println!("move {move_id} {done} (event {ev})");
    Ok(())
}

/// `link-charts` / `unlink-charts`: unseal the human's key, make the judgement, and say
/// what the chart now is. No node key is loaded — the event is the human's, signed and
/// attested by them (ADR-0053); the node contributes only its HLC origin. `opened` is
/// `unlink-charts --from` (the chart judged from; #699 (a)) — always `None` for a link.
#[allow(clippy::too_many_arguments)]
async fn run_chart_judgement(
    conn: &str,
    verb: cairn_node::chart_link::LinkVerb,
    a: Uuid,
    b: Uuid,
    opened: Option<Uuid>,
    attester_key: &std::path::Path,
    attester_passphrase: Option<String>,
) -> anyhow::Result<()> {
    use cairn_node::chart_link::{link_charts, unlink_charts, JudgedFrom, LinkVerb, Reviewer};
    let sk = load_attester_key(attester_key, attester_passphrase)?;
    let kid = hex::encode(sk.verifying_key().to_bytes());
    let mut db = cairn_node::db::connect(conn).await?;
    let origin = cairn_node::identity::load_local(&db).await?.node_id_hex;
    let reviewer = Reviewer {
        human_sk: &sk,
        human_kid: &kid,
    };
    let out = match verb {
        LinkVerb::Link => link_charts(&mut db, a, b, &reviewer, &origin).await?,
        LinkVerb::Unlink => {
            let from = opened.map(JudgedFrom);
            unlink_charts(&mut db, a, b, from, &reviewer, &origin).await?
        }
    };
    for line in chart_judgement_report(verb, a, b, &out) {
        println!("{line}");
    }
    Ok(())
}

/// What `link-charts` / `unlink-charts` print. **Pure**, so what the operator is told is
/// unit-tested apart from the database.
///
/// Only [`LinkEffect::TookEffect`] reads as a plain success. The other two must not:
/// - an unlink that could not split the record because the charts are still joined THROUGH
///   another link (A–C–B) — saying "unlinked" and then listing all three charts as one
///   record would contradict itself. Which other link to undo is the operator's call (the
///   machine never picks — principle 2);
/// - a judgement another, later judgement about the SAME pair outranks. It is recorded, but
///   the record reads the other way; "linked" or "unlinked" would be false, and so would
///   "unlink that other link too" (there is none).
///
/// [`LinkEffect::TookEffect`]: cairn_node::chart_link::LinkEffect::TookEffect
fn chart_judgement_report(
    verb: cairn_node::chart_link::LinkVerb,
    a: Uuid,
    b: Uuid,
    out: &cairn_node::chart_link::LinkOutcome,
) -> Vec<String> {
    use cairn_node::chart_link::{LinkEffect, LinkVerb};
    let said = match verb {
        LinkVerb::Link => "the same person",
        LinkVerb::Unlink => "different people",
    };
    let first = match (verb, out.effect) {
        (LinkVerb::Link, LinkEffect::TookEffect) => format!("{a} and {b} linked (same person)"),
        (LinkVerb::Unlink, LinkEffect::TookEffect) => {
            format!("{a} and {b} unlinked (not the same person)")
        }
        (_, LinkEffect::Outranked) => format!(
            "recorded that {a} and {b} are {said} — but a later judgement about this same \
             pair outranks it, so the record still reads the other way; a human must settle \
             the disagreement"
        ),
        (_, LinkEffect::StillJoined) => format!(
            "recorded that {a} and {b} are different people — but they still read as one \
             record through other links; unlink the link that is wrong"
        ),
    };
    let mut lines = vec![format!("{first}; event {}", out.event_id)];
    if out.proposal_resolved {
        lines.push("the open duplicate proposal for this pair is resolved".into());
    }
    let members: Vec<String> = out.charts.members().iter().map(Uuid::to_string).collect();
    lines.push(format!(
        "chart {} now reads as: {}",
        out.record_of,
        members.join(", ")
    ));
    // Judged from one chart while a held subject carries the filing (a third `--from` chart, or
    // `--from` naming the other subject): say where the event lives, so an operator looking for
    // it in a chart's stream looks in the right one. (A #699 (a) filing under the open chart
    // never prints this: there the two are the same chart.)
    if out.record_of != out.filed_under.chart() {
        lines.push(format!(
            "the judgement is filed under chart {}",
            out.filed_under.chart()
        ));
    }
    lines
}

/// The two charts and the human key of a `link-charts` / `unlink-charts` judgement.
#[derive(clap::Args, Clone, Debug)]
struct ChartPairArgs {
    /// One chart of the pair (the order does not matter). The output shows the record of the
    /// chart judged from (`unlink-charts --from`), else of the chart the judgement is filed
    /// under (which is always one held on this node).
    a: Uuid,
    /// The other chart of the pair.
    b: Uuid,
    /// The human signing key that makes the judgement (required — never the node key).
    #[arg(long)]
    attester_key: PathBuf,
    /// Passphrase to unseal --attester-key (else CAIRN_ATTESTER_PASSPHRASE, else prompt).
    #[arg(long, env = "CAIRN_ATTESTER_PASSPHRASE", hide_env_values = true)]
    attester_passphrase: Option<String>,
}

/// `unlink-charts`: the pair, plus the chart the judgement is made from.
#[derive(clap::Args, Clone, Debug)]
struct UnlinkArgs {
    #[command(flatten)]
    pair: ChartPairArgs,
    /// The chart you are judging FROM. When it is a third chart (neither of the pair) it must be
    /// held here with both charts in its record (checked; refused otherwise); naming one of the
    /// pair needs no further check. Needed only when neither chart is held on this node
    /// (#699 (a)); the judgement is then filed under this chart. The output shows the record
    /// of this chart (else of the chart the judgement is filed under) and names the
    /// filed-under chart when they differ.
    #[arg(long)]
    from: Option<Uuid>,
}

/// Which judgement a command makes, about which charts, and from which open chart (`--from`,
/// unlink only). **Pure**, and the ONLY place the command → verb mapping is written: the
/// dispatch calls it, and a test pins it — a swapped arm would otherwise record "different
/// people" for `link-charts` with every other test green.
fn chart_judgement(
    cmd: &Cmd,
) -> Option<(
    cairn_node::chart_link::LinkVerb,
    &ChartPairArgs,
    Option<Uuid>,
)> {
    use cairn_node::chart_link::LinkVerb;
    match cmd {
        Cmd::LinkCharts(args) => Some((LinkVerb::Link, args, None)),
        Cmd::UnlinkCharts(args) => Some((LinkVerb::Unlink, &args.pair, args.from)),
        _ => None,
    }
}

/// The `--attest-as` flag set, shared by every medication verb (author-time
/// convenience) and the standalone `medication-attest` command (post-hoc sign-off).
/// `--attest-as` present ⇒ a human vouches for the affected thread(s); absent ⇒ the
/// event stays device-additive (no vouch) — the slice-4 responsibility overlay is
/// opt-in everywhere except `medication-attest` itself, where a vouch is the whole
/// point (see `resolve_attester`'s caller-side `.ok_or_else` on that command).
#[derive(clap::Args, Clone)]
struct AttestFlags {
    /// Take clinical responsibility for the affected thread(s): a human key that
    /// signs+attests the attestation. Absent ⇒ device-additive (no vouch). Requires
    /// the affected thread(s) to be present locally — you can only vouch for content
    /// you can see, so if a thread has no local content events the whole verb is
    /// refused and rolled back (offline-first still applies to the plain, un-attested
    /// verb; re-run without --attest-as, or attest post-hoc once the thread has synced).
    #[arg(long)]
    attest_as: Option<std::path::PathBuf>,
    /// Passphrase to unseal --attest-as (else CAIRN_ATTESTER_PASSPHRASE, else prompt).
    /// Shares the env var with `identify-patient --attester-key`: both unseal a human
    /// attester key under the same operator convention.
    #[arg(long, env = "CAIRN_ATTESTER_PASSPHRASE", hide_env_values = true)]
    attest_passphrase: Option<String>,
    /// Optional context recorded on the vouch (e.g. "admission reconciliation").
    #[arg(long)]
    basis: Option<String>,
    /// Optional free-text note on the vouch.
    #[arg(long)]
    note: Option<String>,
}

/// The first 8 characters of a key id, for a display line that has no room for 64.
///
/// Takes CHARACTERS, not bytes. A kid is `hex::encode` output today, so `&kid[..8]` would
/// be equivalent — but a byte slice panics the moment anything non-ASCII reaches it, and a
/// display helper is exactly where an unvalidated string eventually arrives. Truncating on
/// a char boundary cannot panic, whatever it is handed (#338 review finding 6).
///
/// This is an ABBREVIATION for reading, never an identifier to act on: two attesters
/// sharing a prefix would render alike. Anything that must distinguish attesters uses the
/// full kid.
fn short_kid(kid: &str) -> String {
    kid.chars().take(8).collect()
}

/// True when attest CONTEXT flags were given but there is no key to attest with —
/// the "nothing to attest" case. Deliberately ignores the passphrase: it carries an
/// `env` fallback and may be set without intent (see `resolve_attester`).
fn attest_context_without_key(has_attest_as: bool, has_basis: bool, has_note: bool) -> bool {
    !has_attest_as && (has_basis || has_note)
}

/// Resolve `--attest-as` into a loaded human key + verified kid, or `None` when the
/// flag is absent. Runs the `attester_is_enrolled_human` legibility pre-check (the
/// db/005 gate is the real enforcement — this only gives a clean error before any
/// event is authored). Errors if a basis/note is given with no key (nothing to
/// attest — refuse loudly, mirroring `identify-patient`'s cross-flag check for
/// --link/--attester-key). `attest_passphrase` is deliberately EXCLUDED from this
/// guard: it carries `env = "CAIRN_ATTESTER_PASSPHRASE"` (see `AttestFlags`), so it
/// can be `Some` purely from a session-wide exported env var with no intent to
/// attest at all — gating on it would break every plain device-additive verb call
/// (e.g. `medication-assert` with no `--attest-as`) whenever that env var happens to
/// be set. `identify-patient`'s own cross-flag check never gates on its passphrase
/// field either, for the same reason.
async fn resolve_attester(
    client: &tokio_postgres::Client,
    flags: &AttestFlags,
) -> anyhow::Result<Option<(cairn_event::SigningKey, String)>> {
    match &flags.attest_as {
        None => {
            if attest_context_without_key(false, flags.basis.is_some(), flags.note.is_some()) {
                anyhow::bail!("--basis/--note require --attest-as: nothing to attest");
            }
            Ok(None)
        }
        Some(path) => {
            let sk = load_attester_key(path, flags.attest_passphrase.clone())?;
            let kid = hex::encode(sk.verifying_key().to_bytes());
            if !cairn_node::identify::attester_is_enrolled_human(client, &kid).await? {
                anyhow::bail!(
                    "--attest-as key is not an enrolled human actor; run `enroll-human` first"
                );
            }
            Ok(Some((sk, kid)))
        }
    }
}

/// Borrow a resolved attester (from `resolve_attester`) plus its context flags into
/// the `AttestParams` the medication orchestrators take, or `None` when no `--attest-as`
/// was given (device-additive). Extracted so the six verb handlers below share one
/// construction instead of repeating the same borrow dance — `AttestParams` borrows
/// from BOTH `resolved` and `flags`, so both must outlive the returned value.
fn attest_params<'a>(
    resolved: &'a Option<(cairn_event::SigningKey, String)>,
    flags: &'a AttestFlags,
) -> Option<cairn_node::medication::AttestParams<'a>> {
    resolved
        .as_ref()
        .map(|(sk, kid)| cairn_node::medication::AttestParams {
            human_sk: sk,
            human_kid: kid,
            basis: flags.basis.as_deref(),
            note: flags.note.as_deref(),
        })
}

/// The `--author-as` flag set (#204 / ADR-0053): the human who AUTHORS the clinical
/// event. Present ⇒ the human's key signs the sealed content event and rides as an
/// `authored` contributor (session ≠ author); absent ⇒ device-additive (the node
/// signs, `recorded`-only), unchanged. Distinct from `--attest-as` (which layers the
/// separate ADR-0049 responsibility overlay); the two compose.
#[derive(clap::Args, Clone)]
struct AuthorFlags {
    /// Author this clinical event as a specific enrolled human: their key signs the
    /// event. Absent ⇒ device-additive (the node signs, no human author).
    #[arg(long)]
    author_as: Option<std::path::PathBuf>,
    /// Passphrase to unseal --author-as (else CAIRN_AUTHOR_PASSPHRASE, else prompt).
    #[arg(long, env = "CAIRN_AUTHOR_PASSPHRASE", hide_env_values = true)]
    author_passphrase: Option<String>,
}

/// Resolve `--author-as` into a loaded human key + verified kid, or `None` when the
/// flag is absent. Runs the same enrolled-human pre-check as `resolve_attester` (the
/// db/005 authorship binding is the real enforcement — this only gives a clean error
/// before any event is authored).
async fn resolve_author(
    client: &tokio_postgres::Client,
    flags: &AuthorFlags,
) -> anyhow::Result<Option<(cairn_event::SigningKey, String)>> {
    match &flags.author_as {
        None => Ok(None),
        Some(path) => {
            let sk = load_attester_key(path, flags.author_passphrase.clone())?;
            let kid = hex::encode(sk.verifying_key().to_bytes());
            if !cairn_node::identify::attester_is_enrolled_human(client, &kid).await? {
                anyhow::bail!(
                    "--author-as key is not an enrolled human actor; run `enroll-human` first"
                );
            }
            Ok(Some((sk, kid)))
        }
    }
}

/// Borrow a resolved author into `AuthorParams`, or `None` (device-additive).
fn author_params<'a>(
    resolved: &'a Option<(cairn_event::SigningKey, String)>,
) -> Option<cairn_node::medication::AuthorParams<'a>> {
    resolved
        .as_ref()
        .map(|(sk, kid)| cairn_node::medication::AuthorParams {
            human_sk: sk,
            human_kid: kid,
        })
}

#[cfg(test)]
mod attest_context_tests {
    use super::attest_context_without_key;

    /// --basis with no --attest-as is a genuine "nothing to attest" refusal.
    #[test]
    fn basis_without_key_is_refused() {
        assert!(attest_context_without_key(false, true, false));
    }

    /// --note with no --attest-as is a genuine "nothing to attest" refusal.
    #[test]
    fn note_without_key_is_refused() {
        assert!(attest_context_without_key(false, false, true));
    }

    /// No --attest-as, no --basis, no --note: this is the case where ONLY
    /// CAIRN_ATTESTER_PASSPHRASE happens to be exported in the environment (a
    /// documented operator convention) — the predicate deliberately does not see
    /// the passphrase at all, so a plain device-additive verb call must be allowed.
    #[test]
    fn env_passphrase_alone_is_allowed() {
        assert!(!attest_context_without_key(false, false, false));
    }

    /// --attest-as present with basis and note: a real attestation, never refused.
    #[test]
    fn key_present_is_never_refused() {
        assert!(!attest_context_without_key(true, true, true));
    }
}

/// Print `medication-list`'s combined-read header (ADR-0076 decision 1): the charts the list
/// covers, then one identity-state line per member — or nothing at all on a never-linked
/// chart, whose text output gains not one character (`combined_list_header` returns `None`).
///
/// The member states are read here, not by the list read, and a failure to read them is a
/// printed warning, never an error: the medication list must still reach the operator
/// (availability over consistency — the window's `chart_pane` makes the same choice). The
/// warning says the identity states are unknown, because a member `under-review` is exactly
/// what that line would have shown.
async fn print_combined_header(
    db: &tokio_postgres::Client,
    charts: &cairn_medication_view::ChartSet,
) {
    let Some(header) = cairn_node::medication::list_text::combined_list_header(charts) else {
        return;
    };
    println!("{header}");
    match cairn_node::patient::person::chart_identities(db, charts).await {
        Ok(members) => {
            for line in cairn_node::medication::list_text::member_lines(&members) {
                println!("{line}");
            }
        }
        Err(e) => println!(
            "! the linked charts' identity states could not be read — whether any of them is \
             under review is unknown: {e:#}"
        ),
    }
}

/// Print a freshly-minted recovery code exactly once, with the honest loss warning.
fn print_recovery_code(code: &str) {
    eprintln!();
    eprintln!("=== RECOVERY CODE — shown ONCE. Write it down; store it OFF-SITE. ===");
    eprintln!("    {code}");
    eprintln!("=== This is the only off-node way to recover this node's signing key. ===");
    eprintln!("=== Lose BOTH this code and the passphrase and the node is permanently ===");
    eprintln!("=== lost — recoverable only by re-provisioning a new identity. ===");
    eprintln!();
}

/// What `status` was able to establish about the custody key FILE on disk versus the public
/// half REGISTERED in this node's database (ADR-0066).
///
/// WHY A FOURTH ANSWER EXISTS. `keystore::key_at_rest_state` only asks whether the file
/// PARSES. A file that parses perfectly but holds the WRONG key therefore rendered exactly
/// like a healthy node — which is how a bogus custody key could sit on disk unnoticed until
/// the day somebody needed it. Comparing the file's public half against the registered one
/// is the only thing that tells those apart.
///
/// And where the comparison cannot be made, [`Self::Unverified`] says so rather than
/// implying a match: `status` never prompts for a secret (it must stay scriptable), so a
/// SEALED custody file can only be opened when the operator supplies the passphrase. Under
/// principle 4, an acknowledged "I did not check" beats a confident untruth.
#[derive(Debug, PartialEq, Eq)]
enum CustodyRegistration {
    /// No `node_unwrap_key` row: this node has registered nothing.
    NotRegistered,
    /// Registered, and the file on disk demonstrably holds that exact key.
    ConfirmedMatch,
    /// Registered, and the file on disk holds a DIFFERENT key. A distinct disaster.
    Mismatch,
    /// Registered, but the file could not be opened to compare — it is sealed and no
    /// passphrase was supplied, or there is no usable file at all.
    Unverified,
}

/// Classify the custody file at `unwrap_path` against the `registered` public half.
///
/// `passphrase` is optional and never prompted for: with it, a sealed file can be opened and
/// the comparison actually made; without it, the honest answer is
/// [`CustodyRegistration::Unverified`]. Impure only in that it reads one file, so the
/// rendering in [`unwrap_key_status_line`] stays pure and exhaustively unit-testable.
///
/// **Why `registered` is a byte slice and not a `PublicKey32`.**
/// `registered` stays a raw `&[u8]` rather than a `PublicKey32`, deliberately, and the reason
/// is the same one #511 exists for. It is the `node_unwrap_key.unwrap_pub` COLUMN, whose length
/// no Rust type guarantees. Converting it here with `PublicKey32::from_slice` would turn a
/// corrupt-length registration into `None` — indistinguishable from "nothing is registered" —
/// and this function would then answer `NotRegistered`, the reassuring direction, about a node
/// whose custody registration is damaged. A byte comparison cannot make that mistake: a
/// wrong-length value simply is not equal to the public half, so it reports `Mismatch`, which
/// is the honest answer. Same reasoning applies to `resolve_or_adopt_unwrap_secret` below.
fn classify_custody_registration(
    unwrap_path: &std::path::Path,
    registered: Option<&[u8]>,
    passphrase: Option<&str>,
) -> CustodyRegistration {
    let Some(registered) = registered else {
        return CustodyRegistration::NotRegistered;
    };
    // Any load failure — sealed with no secret, wrong secret, absent, corrupt — is the same
    // answer here: we did not compare. The FILE's own posture is reported separately by
    // `key_at_rest_state`, so nothing is lost by not restating it.
    match cairn_node::keystore::load_unwrap_secret(unwrap_path, passphrase) {
        Ok(secret) => {
            if cairn_event::seal::unwrap_public(&secret).as_bytes() == registered {
                CustodyRegistration::ConfirmedMatch
            } else {
                CustodyRegistration::Mismatch
            }
        }
        Err(_) => CustodyRegistration::Unverified,
    }
}

/// Render the `status` line for this node's custody key (ADR-0066). Pure — takes the
/// already-inspected file posture and the already-read registration flag — so every
/// combination can be unit-tested without a database or a keystore on disk.
///
/// WHY EVERY COMBINATION EARNS DIFFERENT WORDS. The file and the registration are two
/// independent facts, and every pairing but one is a distinct problem:
///
/// - file present + registered + CONFIRMED the same key → healthy; the node can write
///   sealed bodies and open them.
/// - file present + registered + could not compare → healthy *as far as we looked*. Said
///   that way on purpose (principle 4): `status` never prompts, so a sealed file it cannot
///   open must not be reported as a confirmed match.
/// - file present + registered + a DIFFERENT key → the node keeps writing sealed bodies
///   (the door only checks that *a* key is registered) that THIS file will never open, and
///   the obvious next command forecloses the fix permanently. Its own state, its own words.
/// - file present + NOT registered → the node cannot write at all: `ensure_unwrap_key`
///   refuses every sealed write. Recoverable, and the remedy is one command.
/// - file MISSING/CORRUPT + registered → the worst state there is. The node keeps writing
///   happily while nothing it writes can ever be opened or crypto-shredded again. This must
///   SHOUT, not read as a footnote.
/// - file MISSING/CORRUPT + NOT registered → simply unprovisioned; ordinary and expected
///   before `init`/`establish-unwrap-key`.
fn unwrap_key_status_line(
    state: &cairn_node::keystore::KeyAtRest,
    registration: &CustodyRegistration,
    path: &std::path::Path,
) -> String {
    use cairn_node::keystore::KeyAtRest;
    let (posture, have_file) = match state {
        KeyAtRest::Sealed { dual_recipient } => (
            format!(
                "SEALED (argon2id + xchacha20poly1305{})",
                if *dual_recipient {
                    "; dual-recipient"
                } else {
                    ""
                }
            ),
            true,
        ),
        KeyAtRest::Plaintext => ("PLAINTEXT (0600; test nodes only)".to_string(), true),
        KeyAtRest::Missing => ("MISSING".to_string(), false),
        KeyAtRest::Corrupt => ("CORRUPT (unparseable unwrap-key file)".to_string(), false),
    };
    let note = match (have_file, registration) {
        (true, CustodyRegistration::ConfirmedMatch) => {
            "registered (this file confirmed to hold the registered key)".to_string()
        }
        // Not dressed up as health: we did not look inside the file. The line names the one
        // thing that would let us look, so an operator who wants certainty can get it.
        (true, CustodyRegistration::Unverified) => {
            "registered (file present but NOT opened — set CAIRN_KEY_PASSPHRASE, or pass \
             --passphrase, to have `status` confirm it holds the registered key)"
                .to_string()
        }
        (true, CustodyRegistration::Mismatch) => format!(
            "MISMATCH — the key in {} is NOT the key registered in this database. This node \
             can still WRITE sealed bodies (the door only checks that a key is registered) \
             that this file will never open or crypto-shred. Do NOT run `cairn-node \
             establish-unwrap-key`: `node_unwrap_key` is a singleton whose registrar refuses \
             a differing key, so registering anything else forecloses the real one \
             permanently. Restore the custody file that matches the registration — it rides \
             the sealed local-state export beside a backup medium (ADR-0066 decision 3).",
            path.display()
        ),
        (true, CustodyRegistration::NotRegistered) => {
            "NOT REGISTERED — this node cannot write clinical events; run \
             `cairn-node establish-unwrap-key`"
                .to_string()
        }
        // No usable file, so there was nothing to compare: any registered state collapses
        // to the same disaster, and an unregistered one to the ordinary pre-`init` state.
        (false, CustodyRegistration::NotRegistered) => {
            "not provisioned — run `cairn-node init` or `cairn-node establish-unwrap-key`"
                .to_string()
        }
        (false, _) => format!(
            "REGISTERED BUT NO USABLE KEY FILE at {} — this node can still WRITE sealed \
             bodies it will never be able to open or crypto-shred; restore the file before \
             authoring anything further",
            path.display()
        ),
    };
    format!("{posture} ({note})")
}

/// Answer "is there a file at `path`?" in a way that FAILS CLOSED.
///
/// WHY NOT `Path::exists()` — read this before simplifying it back. `Path::exists()` is
/// literally `fs::metadata(path).is_ok()`, so it collapses every reason a `stat()` can fail
/// into a single `false`. ENOENT ("genuinely not there") is only one of them: EIO on a
/// failing disk, ESTALE on a NAS-mounted key directory whose NFS handle went stale, ELOOP on
/// a symlink cycle and ENOTDIR on a broken path all answer `false` too.
///
/// Every caller of this helper uses the answer to decide whether to **write a custody key**.
/// There, `false` means "go ahead and write" — so an unreadable path turns into a licence to
/// overwrite the very file the check exists to protect, and that loss is unrecoverable:
/// every `event_dek` row wrapped to the replaced key is orphaned permanently (ADR-0066).
///
/// So `NotFound` is the ONLY genuinely-absent case, exactly the rule
/// [`cairn_node::keystore::key_at_rest_state`] and [`read_optional_sibling`] already follow
/// for the same reason. Anything else is an UNANSWERED question, and an unanswered question
/// must stop the command rather than be read as permission.
fn custody_file_exists(path: &std::path::Path) -> anyhow::Result<bool> {
    match std::fs::metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(anyhow::anyhow!(
            "cannot tell whether a custody key exists at {} ({e}) — refusing to continue. \
             This is NOT the same as 'there is no key there': an I/O error, a stale network \
             mount, a symlink loop or a broken path all fail this way, and treating any of \
             them as absence is how a live custody key gets overwritten and every sealed \
             clinical body under it orphaned (ADR-0066). Fix the read error and re-run.",
            path.display()
        )),
    }
}

/// Refuse to overwrite an unwrap key that already exists at `path`.
///
/// `init` overwrites the signing key without ceremony, and that is survivable: a lost
/// signing identity is re-provisioned, and ADR-0026 re-mints one on every restore anyway.
/// A lost UNWRAP key is not survivable — every `event_dek` row wrapped to it is orphaned
/// permanently, which is the whole failure ADR-0066 exists to prevent. So a re-run of
/// `init` beside an existing `<key>.unwrap` stops here, before anything is written, rather
/// than minting a replacement and only failing later at the registrar.
///
/// Pure and path-only so the refusal can be tested without a database.
fn refuse_to_replace_existing_unwrap_key(path: &std::path::Path) -> anyhow::Result<()> {
    anyhow::ensure!(
        !custody_file_exists(path)?,
        "an unwrap key already exists at {} — refusing to replace it. Overwriting it would \
         permanently orphan every sealed clinical body already written under it (ADR-0066). \
         If you are re-registering an existing key after recreating the database, run \
         `cairn-node establish-unwrap-key`, which is idempotent. If this node really is new, \
         move that file aside first.",
        path.display()
    );
    Ok(())
}

/// Refuse an `init` that would mint a custody key over a database which ALREADY registered
/// one — the third member of this family, and the gap review finding I2 named.
///
/// `refuse_to_replace_existing_unwrap_key` above guards the FILE; this guards the
/// REGISTRATION, and the two are not the same question. The uncovered state is a node whose
/// `<key>.unwrap` has been lost while its database still holds the key every one of its
/// `event_dek` rows is wrapped to. There the file check passes (the file really is gone), so
/// `init` went on to overwrite the signing key, mint a FRESH unwrap key, write it, and only
/// then fail at `cairn_register_unwrap_key`'s singleton refusal — with both files already
/// replaced and nothing un-writable.
///
/// That is the same hazard [`resolve_or_adopt_unwrap_secret`] carries its `registered_public`
/// comparison for (review finding I1), and it belongs on both commands or on neither. The
/// asymmetry was the defect: an operator reaching for `init` after losing a keystore is in
/// exactly the state where the guard matters most.
///
/// Note the difference in what each command can check. `establish-unwrap-key` ADOPTS a
/// derived secret, so it can compare the key it is about to write against the registered one
/// and permit a match. `init` GENERATES from the CSPRNG, so a match is a 2^-256 event: any
/// registration at all is a contradiction, and the honest check is existence, not equality.
///
/// Pure, so the refusal is testable without a database.
fn refuse_init_over_a_registered_custody_key(
    registered: Option<&[u8]>,
    unwrap_path: &std::path::Path,
) -> anyhow::Result<()> {
    let Some(registered) = registered else {
        return Ok(());
    };
    anyhow::bail!(
        "this database already has a custody key registered ({}), but there is no unwrap key \
         at {} — refusing to `init` over it. `init` MINTS a fresh key, which cannot be the \
         registered one, so every sealed clinical body already written under that \
         registration would be orphaned permanently and `cairn_register_unwrap_key` would \
         refuse the new key a moment later anyway — with this node's signing key already \
         overwritten by then (ADR-0066). What you almost certainly want instead: restore the \
         real custody file (it rides the sealed local-state export written beside every \
         backup medium, ADR-0066 decision 3) and run `cairn-node establish-unwrap-key`, which \
         is idempotent. If this really is a brand-new node, point `--conn` at a brand-new \
         database.",
        hex::encode(registered),
        unwrap_path.display()
    );
}

/// Refuse a `restore` that would clobber a LIVE node's unwrap key — the restore-arm twin of
/// [`refuse_to_replace_existing_unwrap_key`], and it must be its own function because the
/// remedy it prints is different.
///
/// THE SCENARIO THIS CATCHES, because it is not exotic. A machine already runs a live node.
/// An operator restores a DIFFERENT node on it with the default `--key` but a fresh
/// `--conn`. Step 3's "target database already has an enrolled node" fence does not fire —
/// the database really is fresh. Step 4 then overwrites the live signing key, which is
/// survivable (an identity is re-provisioned, and restore re-mints one anyway). Step 6 would
/// overwrite the live `<key>.unwrap`, which is NOT survivable: every `event_dek` row wrapped
/// to it is orphaned permanently. That asymmetry is stated at
/// [`refuse_to_replace_existing_unwrap_key`] and it applies here word for word.
///
/// WHY NOT COMPARE CONTENTS INSTEAD. A legitimate retry — the first attempt failed, the
/// operator points a second one at a fresh database — genuinely re-encounters this file,
/// written by the FIRST attempt: sealed under that attempt's recovery code, which this run does
/// not have, or in plaintext under `--insecure-plaintext` (#596). So there is no content check
/// that separates "my own half-finished attempt" from "another node's live custody", and a
/// check that guessed would be worse than none. Existence is the honest question; the
/// operator, who knows which case they are in, answers it with one `mv`.
///
/// Called at the TOP of the restore arm, before the medium is even read, so the refusal
/// costs nothing and lands before a single byte is written.
///
/// Pure and path-only so the refusal can be tested without a database.
fn refuse_restore_beside_a_live_unwrap_key(path: &std::path::Path) -> anyhow::Result<()> {
    anyhow::ensure!(
        !custody_file_exists(path)?,
        "an unwrap key already exists at {} — refusing to restore over it. If this machine \
         already runs a node, that file is THAT node's custody key, and replacing it would \
         permanently orphan every sealed clinical body it holds (ADR-0066): restore with a \
         different `--key` path instead. If it is the leftover of an earlier attempt at THIS \
         restore, move it aside — keep it, do not delete it — and re-run: when the export \
         beside the medium opens, the re-run installs the same custody key again.",
        path.display()
    );
    Ok(())
}

/// Add the one step a retry needs to a clinical-apply failure: move the custody key this
/// attempt installed aside (#596).
///
/// The clinical apply's LOCAL-fault message says the same medium and export "restore again once
/// the cause is fixed" — true of the database, but the retry is refused by
/// [`refuse_restore_beside_a_live_unwrap_key`] while `<key>.unwrap` exists. That message lives in
/// `restore::clinical`, which does not know the key path, so the restore arm adds it here.
///
/// Three answers, three messages:
/// * **present** — it can only be THIS attempt's key: the pre-flight refused to start beside any
///   earlier one. Name it, and say to keep it: until a re-run's export opens, it is a copy of the
///   dead node's custody key.
/// * **absent** — custody was never installed; the error passes through unchanged rather than
///   naming a file that is not there.
/// * **unknown** (the existence check itself failed — likely on the same failing machine) — say
///   so with the check's own error, and make the move conditional, rather than claim a key this
///   attempt may never have written.
fn name_leftover_unwrap_key(e: anyhow::Error, unwrap_path: &std::path::Path) -> anyhow::Error {
    let path = unwrap_path.display();
    let step = match custody_file_exists(unwrap_path) {
        Ok(false) => return e,
        Ok(true) => format!(
            "Before re-running, move aside {path} — the custody key this attempt installed. Keep \
             it, do not delete it: the re-run refuses to start while it is there, and installs \
             the same key again when the export beside the medium opens."
        ),
        Err(check) => format!(
            "Whether this attempt installed a custody key at {path} could not be checked \
             ({check:#}). If it did, move that file aside (keep it) before re-running: the \
             re-run refuses to start while it is there."
        ),
    };
    anyhow::anyhow!("{e:#}\n\n{step}")
}

/// Resolve this node's unwrap secret for `establish-unwrap-key`: load the existing file if
/// there is one, otherwise ADOPT the pre-ADR-0066 derived secret and write it.
///
/// **The `custody_file_exists(unwrap_path)?` branch is the whole safety property, which is why this is a
/// function and not four inline lines.** The write happens BEFORE
/// `cairn_register_unwrap_key` is ever called, so the registrar cannot be the backstop: a
/// regression that inverted this condition would overwrite a live custody key first and
/// only then fail at the registrar, with the file already gone — precisely the
/// unrecoverable state this command exists to avoid. Only the branch condition can prevent
/// that, so only a test of the branch condition can prove it prevented.
///
/// Extracted with no database and no CLI in its signature so both directions are covered by
/// plain tempdir tests (see `an_existing_unwrap_key_is_loaded_not_replaced` and
/// `a_missing_unwrap_key_is_adopted_and_written`).
///
/// - EXISTING file ⇒ loaded, never replaced, and checked for the `cp node.key` file-swap.
///   Replacing it would mint a key that opens nothing already written, and the registrar
///   would then REFUSE the differing key — leaving the node unable to unwrap its own
///   custody with no way back. The common re-run case is a recreated database beside an
///   intact key file.
/// - NO file ⇒ ADR-0066 decision 5: adopt the secret this node's `event_dek` rows are
///   ALREADY wrapped to, so every existing sealed body stays openable with no rewrap and no
///   custody migration. This works only while the node still holds its original signing
///   seed — which is why the migration is cheap today and never cheaper.
///
/// `op` is `None` only for a node whose SIGNING key is itself unsealed
/// (`--insecure-plaintext`); the custody key then follows that posture rather than being
/// unwritable.
///
/// `registered_public` is what the database already has in `node_unwrap_key`, read by the
/// caller BEFORE anything is written, and it is the backstop the registrar cannot be for the
/// ADOPT direction (review finding I1). The hazard is a node provisioned AFTER ADR-0066 —
/// whose registered key is GENERATED, independent of the seed — that has LOST its
/// `<key>.unwrap` file. `unwrap_path` does not exist, so the adopt branch fires, mints the
/// DERIVED secret, prints a fresh recovery code and writes the file; only then does
/// `cairn_register_unwrap_key` refuse the differing key. The refusal does not un-write the
/// file, and the bogus file left behind is worse than the missing one it replaced: it makes
/// `status` look healthy, and if that database is ever recreated a re-run loads it and
/// registers the derived key, foreclosing the real one forever. So the comparison happens
/// here, on this side of the write. `None` means nothing is registered — a recreated
/// database, or a node that never got that far — which contradicts nothing and refuses
/// nothing.
fn resolve_or_adopt_unwrap_secret(
    unwrap_path: &std::path::Path,
    key_path: &std::path::Path,
    op: Option<&str>,
    sk: &cairn_event::SigningKey,
    registered_public: Option<&[u8]>,
) -> anyhow::Result<cairn_event::keys::Secret32> {
    if custody_file_exists(unwrap_path)? {
        return load_unwrap_secret_or_refuse_swapped_file(unwrap_path, key_path, op, sk);
    }

    let adopted = cairn_node::keystore::adopt_derived_unwrap_secret(sk);

    // THE PRE-WRITE COMPARISON. Everything below this point either prints a one-time
    // recovery code or writes a file, and neither can be taken back — see this function's
    // doc for why the registrar downstream is not a backstop for the adopt direction.
    if let Some(registered) = registered_public {
        let adopted_public = cairn_event::seal::unwrap_public(&adopted);
        anyhow::ensure!(
            registered == adopted_public.as_bytes(),
            "there is no unwrap key at {}, but this database ALREADY REGISTERED a different \
             one ({}) from the key this node would adopt ({}). That means the custody file \
             this node was provisioned with is MISSING — not absent-by-history — so adopting \
             the derived secret here would write a key that opens none of this node's sealed \
             clinical bodies, and `cairn_register_unwrap_key` would refuse it a moment later \
             with the bogus file already on disk. Restore the real custody file: it rides the \
             sealed local-state export written beside every backup medium (ADR-0066 decision \
             3). If the registered key is genuinely unrecoverable, every sealed body already \
             written under it is unopenable and no command here can change that — do not \
             paper over it by registering a new key.",
            unwrap_path.display(),
            hex::encode(registered),
            hex::encode(adopted_public.as_bytes())
        );
    }

    match op {
        Some(op) => {
            // A FRESH recovery code for the unwrap file. It cannot reuse the signing key's:
            // that code is OFF-NODE by design and this command never sees it. So a migrated
            // node ends up holding TWO codes — ADR-0066 decision 1's "one operator
            // ceremony" holds for a node provisioned by `init`, but the migration path
            // cannot reach it without prompting for a secret the operator may not have to
            // hand. Say so explicitly rather than letting the shared banner (which talks
            // about the SIGNING key) imply the wrong thing.
            let code = Zeroizing::new(cairn_node::seal::generate_recovery_code());
            eprintln!(
                "The code below is for the UNWRAP key at {} — it is SEPARATE from the \
                 recovery code for the signing key at {}. Keep both.",
                unwrap_path.display(),
                key_path.display()
            );
            // Printed BEFORE the write, for the same reason `init` prints first: a crash
            // between persist and print would seal the key under a code no human ever saw,
            // silently destroying the escrow.
            print_recovery_code(&code);
            cairn_node::keystore::write_unwrap_sealed(unwrap_path, &adopted, op, &code)?;
        }
        None => {
            eprintln!(
                "WARNING: the signing key at {} is UNSEALED, so the unwrap key is written \
                 UNSEALED too (test use only)",
                key_path.display()
            );
            cairn_node::keystore::write_unwrap_plaintext(unwrap_path, &adopted)?;
        }
    }
    Ok(adopted)
}

/// Load this node's unwrap secret from `unwrap_path`, REFUSING if the file turns out to
/// be a copy of the signing key at `key_path`.
///
/// WHY (a junior reader should read this before touching it). `node.key` and
/// `node.key.unwrap` are byte-format INDISTINGUISHABLE: same `CAIRNK1` magic, same
/// dual-recipient escrow, no purpose tag anywhere in the bundle. So a fat-fingered restore,
/// a path bug, or an rsync of the wrong sibling — `cp node.key node.key.unwrap` — produces
/// a file that unseals **successfully** and hands back the node's Ed25519 **signing seed**
/// as though it were the custody secret. Every DEK from that moment would be wrapped to a
/// key derived from the signing seed: precisely the identity↔custody coupling ADR-0066
/// exists to break, reintroduced by accident, with every surface reporting success. Worse
/// here than the original defect, because the registered public half would match nothing
/// the node had already written.
///
/// `keystore::unwrap_secret_is_the_signing_seed` is the pure predicate; this is the one
/// place it is wired, because this is the one command that holds both this node's signing
/// key and this node's unwrap secret at the same time. It cannot false-positive: a
/// generated secret is CSPRNG output independent of the seed, and an ADOPTED secret is the
/// HKDF *derivation* of the seed, never the seed itself.
fn load_unwrap_secret_or_refuse_swapped_file(
    unwrap_path: &std::path::Path,
    key_path: &std::path::Path,
    secret: Option<&str>,
    sk: &cairn_event::SigningKey,
) -> anyhow::Result<cairn_event::keys::Secret32> {
    let unwrap = cairn_node::keystore::load_unwrap_secret(unwrap_path, secret)?;
    anyhow::ensure!(
        !cairn_node::keystore::unwrap_secret_is_the_signing_seed(&unwrap, sk),
        "the unwrap key at {} IS this node's signing key — the file is almost certainly a \
         copy of {} (the two formats are indistinguishable, so a bad `cp`/rsync/restore \
         unseals cleanly and looks fine). Registering it would wrap every future clinical \
         body's key to the signing seed, the exact coupling ADR-0066 removed. Delete or \
         move the bad file aside, then restore the node's real unwrap key — or, if this \
         node has never written a sealed body, re-run `cairn-node establish-unwrap-key` \
         with no `.unwrap` file present to mint one.",
        unwrap_path.display(),
        key_path.display()
    );
    Ok(unwrap)
}

/// Write the `.lsk` sidecar (the day-one local-state escrow, ADR-0026 slice D). Mints +
/// dual-wraps a long-lived local-state DEK and atomically writes it 0600 beside the key.
///
/// `overwrite` selects the pre-existing-escrow policy:
///   - `false` — the explicit `establish-local-state-key` verb: REFUSE if a sidecar already
///     exists, so an operator can never silently clobber a working escrow.
///   - `true` — the key-minting / re-sealing paths (`init`, `seal-key`, `restore`): the key's
///     escrow secrets were just (re)minted here, so the LSK MUST travel with them. Replace any
///     stale sidecar so the `.lsk` and the signing key always share one coherent secret set.
///     Without this, `seal-key` on a node that already has a `.lsk` (e.g. from a prior
///     `establish-local-state-key` on a still-plaintext key) would reseal the key under a fresh
///     recovery code, then BAIL on the existing sidecar — leaving the LSK wrapped under the OLD
///     code, desynced, with the command erroring after the key is already resealed. Existing
///     exports stay recoverable regardless: every `CAIRNL1` container is self-contained (carries
///     its own wraps), so the old recovery code still unseals already-written exports; only
///     FUTURE exports use the new sidecar.
fn establish_local_state_escrow(
    key_path: &std::path::Path,
    op_pass: &str,
    recovery_code: &str,
    overwrite: bool,
) -> anyhow::Result<()> {
    use cairn_node::localstate::{establish_lsk, lsk_sidecar_path_for, serialize_sidecar};
    let sidecar = lsk_sidecar_path_for(key_path);
    // The two policies ask the filesystem different questions, so they fail differently
    // (#509). The REFUSING verb must fail closed: `Path::exists()` reads an unstattable
    // sidecar (EIO, a stale NFS handle, ENOTDIR) as absent, which would let the verb write a
    // new escrow over the one the operator's written-down recovery code opens.
    // The REPLACING paths write the sidecar regardless — they have already resealed the key,
    // and stopping here is the desync described above — so for them the answer only chooses
    // the wording of the line below, and an unanswered stat must not abort them.
    let replacing = if overwrite {
        std::fs::metadata(&sidecar).is_ok()
    } else {
        if custody_file_exists(&sidecar)? {
            anyhow::bail!("local-state escrow already exists at {}", sidecar.display());
        }
        false
    };
    let wraps = establish_lsk(op_pass, recovery_code)?;
    cairn_node::fsio::atomic_write(&sidecar, &serialize_sidecar(&wraps), Some(0o600))?;
    eprintln!(
        "local-state escrow {} at {}",
        if replacing {
            "re-established (replaced stale sidecar)"
        } else {
            "established"
        },
        sidecar.display()
    );
    Ok(())
}

/// The three genuinely different answers to "is there a file at this custody sibling path?"
/// — #502 items 1 and 3.
///
/// WHY A TYPE RATHER THAN `if let Ok(bytes) = std::fs::read(…)`. That idiom collapses two
/// answers an operator must be able to tell apart. **Absent** is a legitimate, supported
/// outcome. **A present file we could not read** — wrong permissions, an I/O error, a mount
/// that vanished — is a potential loss of this node's entire custody key, and it rendered
/// IDENTICALLY to absence.
///
/// TWO sites need exactly this split, which is why it is one shared type rather than two
/// look-alikes, and both are custody-critical:
///
/// - `restore` reading the sealed local-state **export** beside the medium (#502 item 1).
///   The restore door fences closed behind the operator: `finalize_identity` has already
///   written `local_node`, and restore refuses to run into an enrolled database. There is no
///   free second attempt to notice the mistake on.
/// - `backup` reading the **`.lsk` escrow sidecar** beside the key (#502 item 3). A sidecar
///   that is present but unreadable used to be diagnosed as "absent", with a remedy
///   (`establish-local-state-key`) that then REFUSES precisely because the file exists — so a
///   node with a bit-rotted sidecar backs up nightly, `verify-backup` passes, and its custody
///   key never leaves the machine.
///
/// `NotFound` is the ONLY kind treated as absence — the same rule
/// `keystore::key_at_rest_state` and [`custody_file_exists`] follow for the same reason.
enum SiblingRead {
    /// No file at the path. Legitimate; the caller continues without it.
    Absent,
    /// The file's bytes, ready to parse.
    Present(Vec<u8>),
    /// A file is (or may be) there, but reading it failed. Must be reported, never skipped.
    Unreadable(std::io::Error),
}

/// Hand-written rather than derived so `{:?}` prints the file's SIZE, not its bytes. A
/// derived `Debug` would dump a whole sealed container into a panic message or a log line.
/// Those bytes are ciphertext, so this is legibility rather than a leak — an unreadable wall
/// of numbers tells a reader nothing the length does not — but the convention in this
/// codebase is that key-adjacent types say what they print, and this one now does.
impl std::fmt::Debug for SiblingRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Absent => write!(f, "Absent"),
            Self::Present(bytes) => write!(f, "Present({} bytes)", bytes.len()),
            Self::Unreadable(e) => write!(f, "Unreadable({e})"),
        }
    }
}

/// Classify a custody sibling file at `path`. See [`SiblingRead`] for why the three-way
/// split is load-bearing rather than tidy.
fn read_optional_sibling(path: &std::path::Path) -> SiblingRead {
    match std::fs::read(path) {
        Ok(bytes) => SiblingRead::Present(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => SiblingRead::Absent,
        Err(e) => SiblingRead::Unreadable(e),
    }
}

/// The sentence `backup`'s UNSIGNED-capture warning uses to say WHY this medium is still
/// unsigned, and so what the operator should do about it — #502 item 4. **Pure.**
///
/// `backup` loads the key non-interactively and degrades to an unsigned capture when it
/// cannot (an unsigned marker is a declared limitation, never a reason to fail the nightly
/// backup). It used to drop the load error with `.ok()`, so every cause got the one remedy
/// that fits only the first of these:
/// - `Some(KeystoreError::Sealed)`: a sealed key and no secret supplied. Supplying one IS
///   the remedy.
/// - `Some(any other error)`: a wrong or rotated passphrase, a missing key file, a corrupt
///   keystore, or an I/O error. Name the error and the file. A corrupt keystore is a far
///   bigger emergency than the unsigned marker this warning is about.
/// - `None`: the key DID load. The marker judges the whole medium, and a run that appends
///   nothing signs nothing, so an operator who has just set the passphrase over an unchanged
///   log still sees UNSIGNED. Telling them to set it again would be this defect over again.
fn unsigned_capture_cause(
    load_err: Option<&cairn_node::keystore::KeystoreError>,
    key_path: &std::path::Path,
) -> String {
    use cairn_node::keystore::KeystoreError;
    const NEXT: &str = "the next capture that has something to append will sign its segment";
    match load_err {
        None => format!(
            "The signing key DID load this run, but this run appended nothing, so it signed \
             nothing; {NEXT}"
        ),
        Some(KeystoreError::Sealed) => format!(
            "The signing key is sealed and no passphrase was supplied: set \
             CAIRN_KEY_PASSPHRASE / --passphrase (or use a plaintext key), and {NEXT}"
        ),
        Some(other) => format!(
            "The signing key at {} could NOT be loaded ({other}). If a passphrase was \
             supplied, check that it is the CURRENT one (a rotated or mistyped passphrase \
             fails exactly like this); either way, check that the key file is present and \
             intact, because a missing or corrupt keystore is a far larger emergency than \
             this unsigned marker. Once the key loads, {NEXT}",
            key_path.display()
        ),
    }
}

/// The three answers `backup` must tell apart about the `.lsk` **escrow sidecar** — #502
/// item 3, and the reason [`SiblingRead`]'s split has a second consumer.
///
/// It merges "could not read the file" and "read it but it is not a `CAIRNX1` sidecar" into
/// ONE operator-facing class, deliberately: the remedy is identical for both (move the file
/// aside, re-establish, re-run `backup`), and — the part that made the old code wrong — for
/// both of them the remedy the "absent" branch names, `establish-local-state-key`, REFUSES
/// while the file is still there.
enum EscrowRead {
    /// No sidecar. Legitimate: a node that never ran `establish-local-state-key`.
    Absent,
    /// A parsed, usable escrow.
    Ready(cairn_node::localstate::LskWraps),
    /// A sidecar IS (or may be) there and cannot be used. Carries the reason, because
    /// "unreadable" and "unparseable" send the operator to different diagnostics even
    /// though they share a remedy.
    Unusable(String),
}

/// Classify the `.lsk` escrow sidecar at `path`. Extracted from the `backup` arm so the
/// three-way split can be tested without writing a backup medium.
fn read_escrow_sidecar(path: &std::path::Path) -> EscrowRead {
    match read_optional_sibling(path) {
        SiblingRead::Absent => EscrowRead::Absent,
        SiblingRead::Unreadable(e) => EscrowRead::Unusable(format!("could not be read: {e}")),
        SiblingRead::Present(bytes) => match cairn_node::localstate::parse_sidecar(&bytes) {
            Ok(wraps) => EscrowRead::Ready(wraps),
            Err(e) => EscrowRead::Unusable(format!("is not a readable CAIRNX1 sidecar: {e}")),
        },
    }
}

/// What `verify-backup` was able to establish about the sealed local-state export sitting
/// beside a medium (review finding I5).
///
/// **Why `verify-backup` has to say anything about it at all.** The `backup` arm degrades
/// honestly on three separate paths — no `.lsk` escrow, an unusable `.lsk`, or an unwrap key
/// it could not load — and every one of them warns to stderr and then exits **0**, on purpose:
/// the event medium is the load-bearing copy and a nightly backup must not be failed over an
/// optional export. That reasoning is right and is not changed here.
///
/// What was wrong is what happened NEXT. `verify-backup` — the command whose whole job is to
/// be the cron health check — read the events, printed *"backup OK"*, and never looked at the
/// export. So a node whose custody key had stopped leaving the machine reported a clean
/// backup every night, which is the failure the `backup` arm's own comment names ("backs up
/// nightly, passes `verify-backup`, and never lets its custody key leave") and which the
/// warning rewording alone did not fix: nobody reads stderr from a cron job.
///
/// **And the honest limit.** This command holds no key and no database — that is what lets it
/// run anywhere, on any copy of a medium, which is worth keeping. The export is SEALED, so
/// whether it carries an unwrap secret cannot be known here without the recovery code. So the
/// verdict names what it checked and declares what it did not, rather than implying the
/// export is good because it is present (principle 4).
#[derive(Debug, PartialEq, Eq)]
enum ExportPresence {
    /// A parseable `CAIRNL1` container. Its CONTENTS are unverified — sealed.
    Framed,
    /// No export beside the medium. Legitimate for a node with no local-state escrow, and a
    /// silent total loss of custody for one that should have had it.
    Absent,
    /// Present and not usable: unreadable, or not a `CAIRNL1` container.
    Damaged(String),
}

/// Classify the export sibling of `medium`, without a key or a database.
fn classify_export_beside_medium(medium: &std::path::Path) -> ExportPresence {
    let path = cairn_node::localstate::localstate_path_for(medium);
    match read_optional_sibling(&path) {
        SiblingRead::Absent => ExportPresence::Absent,
        SiblingRead::Unreadable(e) => ExportPresence::Damaged(format!("could not be read: {e}")),
        SiblingRead::Present(bytes) => match cairn_node::localstate::parse_container(&bytes) {
            Ok(_) => ExportPresence::Framed,
            Err(e) => ExportPresence::Damaged(format!("is not a readable CAIRNL1 container: {e}")),
        },
    }
}

/// Render `verify-backup`'s local-state line. Pure, so every verdict is unit-testable
/// without writing a medium.
///
/// Returns the line plus whether it is FATAL. Damage is fatal — a present-but-broken export
/// is unambiguous, and a health check must see it. Absence is not: a node that never ran
/// `establish-local-state-key` legitimately has no export, and this command cannot tell that
/// node from one that lost its custody channel. So absence shouts and still exits 0, which is
/// the same trichotomy [`SiblingRead`] draws everywhere else on this path.
fn export_verdict_line(presence: &ExportPresence, medium: &std::path::Path) -> (String, bool) {
    let path = cairn_node::localstate::localstate_path_for(medium);
    match presence {
        ExportPresence::Framed => (
            format!(
                "local-state: sealed export present at {} (framing verified; its CONTENTS are \
                 sealed and NOT checked here — this command holds no recovery code, so it \
                 cannot confirm the export carries this node's custody key)",
                path.display()
            ),
            false,
        ),
        ExportPresence::Absent => (
            format!(
                "local-state: NO export beside this medium ({} absent). A restore from it \
                 would recover events only — NO custody key, so no sealed clinical body it \
                 inherits could ever be opened or crypto-shredded (ADR-0066). Expected only \
                 for a node that has never run `cairn-node establish-local-state-key`; on any \
                 other node this means the nightly `backup` has been degrading and saying so \
                 only on stderr.",
                path.display()
            ),
            false,
        ),
        ExportPresence::Damaged(why) => (
            format!(
                "local-state: the export at {} {why}. This is NOT 'no export was written': \
                 that file may hold this node's only custody key, and `restore` will refuse \
                 to run against it.",
                path.display()
            ),
            true,
        ),
    }
}

// The retry budget for the dead node's recovery code used to be a `const` here. #572 moved it
// to `cairn_node::restore::recovery_code::RECOVERY_CODE_ATTEMPTS`, so that
// `recovery_code_attempts` — which chooses between it and ONE, because a code read from a FILE
// cannot change on a second read — is testable without spawning this binary. There is exactly
// one definition, and `apply_local_state_export` now takes the RESOLVED count rather than the
// constant: a message saying "did not open after 3 attempts" when the file was read once lies
// to an operator mid-disaster.

/// Print the warning that EVERY "this node ended up with no custody key" outcome owes the
/// operator, whatever route reached it.
///
/// WHY ONE FUNCTION (review finding I2). Three degrade-and-continue exits land in the
/// IDENTICAL end state — no custody key installed, none registered — and only one of them
/// had been given the ADR-0066 treatment. The other two still said *"skipping local-state;
/// node restores from events alone"*, which was true and harmless back when local-state
/// carried nothing, and now describes a node that can neither open an inherited sealed body
/// nor author a new one. Sharing the substance is what keeps them from drifting apart again.
///
/// `cause` is the one line that differs — WHY this node has no key — because the three
/// routes point at different diagnostics even though the consequence and the trap are the
/// same. `remedy` is what this particular operator can still do about it.
fn warn_no_custody_key_installed(cause: &str, remedy: &str) {
    eprintln!(
        "WARNING: {cause}\n\
         \x20        This node has NO custody key. It cannot open any sealed clinical body \
         it inherits, and it cannot author a new sealed clinical event either — the in-DB \
         door refuses every sealed write while `node_unwrap_key` is empty.\n\
         \x20        Do NOT run `cairn-node establish-unwrap-key` while there is any chance \
         of recovering an export that carries the real key. On a restored node that command \
         adopts a secret derived from the NEW signing seed, and `node_unwrap_key` is a \
         singleton whose registrar would then refuse the real key PERMANENTLY.\n\
         \x20        {remedy}"
    );
}

/// Ask for the dead node's recovery code and unseal `sealed` with it, re-prompting up to
/// `attempts` times.
///
/// WHY THE RETRY EXISTS AT ALL. This prompt is past the point of no return: a failed unseal
/// does not stop the run, which goes on to `finalize_identity` and fences the restore door
/// (`local_node` written, a second restore into this database refused — since #554 slice 2d
/// the fence comes LAST, but it still comes). A single mistyped character therefore used to
/// cost the node its custody key outright, with the only remaining option — restore again
/// from the same medium into a DIFFERENT fresh database, accepting a second superseding
/// identity — stated nowhere.
///
/// `ask` is injected rather than calling `rpassword` directly for one reason: so the retry
/// BUDGET is testable without a tty. It takes the 1-based attempt number so a caller can
/// word the second prompt differently from the first.
///
/// The three outcomes are deliberately distinct:
/// - `Ok(Some(plaintext))` — a code worked; the loop stops immediately.
/// - `Ok(None)` — the budget is spent. Every code was wrong; the export itself is fine.
/// - `Err(..)` — the PROMPT could not be read at all. Not a wrong guess, so it propagates at
///   once: re-asking a prompt nothing can answer would spin the same error three times and
///   tell the operator nothing new. (A run with NO terminal never gets here since #611 — the
///   restore pre-flight refuses it first; this arm is what is left for a terminal that opened
///   and then could not be read.)
fn unseal_local_state_with_retries(
    sealed: &cairn_node::localstate::SealedLocalState,
    attempts: usize,
    mut ask: impl FnMut(usize) -> anyhow::Result<Zeroizing<String>>,
) -> anyhow::Result<Option<Zeroizing<Vec<u8>>>> {
    for attempt in 1..=attempts {
        let code = ask(attempt)?;
        if let Some(plaintext) = cairn_node::localstate::unseal_local_state_rec(sealed, &code) {
            return Ok(Some(plaintext));
        }
        if attempt < attempts {
            eprintln!(
                "that code did not unseal the export — {} attempt(s) left",
                attempts - attempt
            );
        }
    }
    Ok(None)
}

/// Why a local-state export did not open after every recovery-code attempt was spent —
/// and, deliberately, WHICH OF TWO CAUSES IT WAS IS NOT STATED, because this code cannot
/// know (review finding C1).
///
/// The line that stood here used to end *"The export itself is intact; the code is what
/// failed."* That is a claim `restore` is not entitled to make.
/// [`cairn_node::localstate::parse_container`] validates the `CAIRNL1` magic and the CBOR
/// framing and **nothing else** — `payload_ct` is an opaque byte string inside that frame.
/// So corruption *within* the sealed body sails through the parse and surfaces only when
/// the AEAD tag fails, as `unseal_local_state_rec` returning `None`: **bit-for-bit the same
/// answer a mistyped recovery code produces.** A bit-rotted off-site medium — precisely the
/// failure the parse branch above says it exists to handle — therefore produced an
/// authoritative *"the export is fine"*, sent the operator hunting a code they had already
/// typed correctly, and then on to spend a second superseding identity for nothing.
///
/// Naming both causes is principle 4 applied where it costs the most: an acknowledged
/// *"we cannot tell which"* beats a precise untruth in the reassuring direction, at the one
/// moment the operator has no second attempt. `tests/localstate.rs`'s
/// `ciphertext_damage_is_indistinguishable_from_a_wrong_recovery_code` is the evidence.
///
/// Pure, so the honesty of the wording is unit-testable without a database or a tty.
fn unsealing_failed_cause(export_path: &std::path::Path, attempts: usize) -> String {
    // Pluralized because #572 made the count VARIABLE: a code read from a file is tried once,
    // and "did not open after 1 attempts" is the kind of sentence an operator reads at the
    // worst moment of their year. `attempts` is never 0 — `recovery_code_attempts` returns 1
    // or RECOVERY_CODE_ATTEMPTS — so there is no third case to word.
    let tries = if attempts == 1 { "attempt" } else { "attempts" };
    format!(
        "the local-state export at {} did not open after {attempts} {tries}. TWO CAUSES \
         LOOK IDENTICAL HERE and this node cannot tell them apart: either every recovery \
         code entered was wrong, or the export's sealed body is DAMAGED (off-site media \
         bit-rot). The container's frame parsed, but that check covers only the CAIRNL1 \
         magic and the CBOR envelope — never the sealed bytes inside it, whose only \
         integrity check is the one that just failed.",
        export_path.display()
    )
}

/// Unseal a present local-state export and apply it — the whole ADR-0026 slice D / ADR-0066
/// decision 4 ceremony, extracted out of the `restore` arm.
///
/// **WHY IT IS A FUNCTION.** Inline, this ceremony contained three separate `?`s, and every
/// one of them exited the restore arm *past* the summary block — so the operator lost their
/// `new node` / `supersedes` / `re-peer with pair-offer` lines and got a non-zero exit on a
/// node that was in fact fully restored, with the restore door already fenced closed behind
/// them (`finalize_identity` has written `local_node`, and a second restore into an enrolled
/// database is refused). None of the three was exotic: `prompt_password` fails on any
/// non-tty, i.e. every scripted restore; `from_cbor` refuses a bundle written by a NEWER
/// node; `apply_local_state` refuses a slot this build cannot apply. Returning a `Result` the
/// caller captures ONCE fixes all three together, and makes the ceremony testable.
///
/// The two return shapes are different answers, not degrees of the same one:
/// - `Ok(None)` — an honest degradation already reported to the operator. A corrupt or
///   bit-rotted export, or a wrong recovery code. Local-state is OPTIONAL and the events are
///   the load-bearing copy, so **the restore stands and is not treated as a failure**. It does
///   NOT follow that the process exits 0: without the export there is usually no actor registry
///   either, so the clinical plane is never offered and the run ends **3 (INCOMPLETE)** under
///   ADR-0071 — records still on the medium, recoverable by a second restore with the right
///   code. The distinction this arm draws is **3-not-1**, not 0-not-1.
///   ⚠️ *Usually* 3, not always: the registry only matters if there is something to admit, so a
///   medium carrying NO clinical records leaves nothing behind, every `Unrestored` field is zero,
///   and such a run exits **0** having installed no custody key — after which it refuses its own
///   first sealed write. Correct by ADR-0071's rule (it is a claim about RECORDS) and filed as
///   #613; `restore --help` states the limit rather than over-promising.
/// - `Err` — either recovered key material we could not INSTALL, or a bundle we could not
///   DECODE (`from_cbor` refuses a bundle written by a newer node, and that refusal is loud
///   on purpose — silently dropping an unknown slot would drop key material). Both are
///   reported, and the process exits non-zero *after* the summary has printed. The two are
///   named separately because they are different problems: one is a local install failure,
///   the other says this build is too old to read the export it was handed.
async fn apply_local_state_export(
    db: &tokio_postgres::Client,
    bytes: &[u8],
    export_path: &std::path::Path,
    unwrap_path: &std::path::Path,
    supplied_code: Option<&Zeroizing<String>>,
    new_secrets: Option<&(Zeroizing<String>, Zeroizing<String>)>,
) -> anyhow::Result<Option<cairn_node::localstate::AppliedLocalState>> {
    // A corrupt/bit-rotted export sibling must NOT fail the restore: by this point the node
    // is already fully restored, and off-site media bit-rot is a likely failure.
    let Ok(sealed) = cairn_node::localstate::parse_container(bytes) else {
        warn_no_custody_key_installed(
            &format!(
                "the local-state export at {} is present but could not be parsed \
                 (corrupt/bit-rotted?), so nothing was installed from it.",
                export_path.display()
            ),
            "If another copy of that medium exists — a second off-site rotation, an earlier \
             one — restore from THAT instead: this node is already restored, so re-running \
             into a fresh database costs only a second superseding identity, which is \
             auditable and expected.",
        );
        return Ok(None);
    };

    // #572 / ADR-0069: the code may already be in hand, read from a file during the pre-flight.
    // Only the ASK differs. The loop, the degradation and every message below are SHARED, so a
    // scripted restore and an attended one cannot drift apart — which is the whole reason a
    // drill is worth running.
    let attempts =
        cairn_node::restore::recovery_code::recovery_code_attempts(supplied_code.is_some());
    if supplied_code.is_some() {
        eprintln!(
            "Local-state export found. Using the OLD node's recovery code from the file given."
        );
    } else {
        eprintln!("Local-state export found. Enter the OLD node's recovery code to unseal it:");
    }
    // Bounded re-prompt, because this prompt is past the point of no return — see
    // `unseal_local_state_with_retries`. A wrong code still degrades the same way in the end
    // (warn + skip): a bad guess at the OPTIONAL local-state must not kill an otherwise
    // complete restore. A SUPPLIED code gets exactly one attempt: re-reading the same file
    // cannot change the answer.
    let plaintext =
        unseal_local_state_with_retries(&sealed, attempts, |attempt| match supplied_code {
            Some(code) => Ok(code.clone()),
            None => Ok(Zeroizing::new(rpassword::prompt_password(
                if attempt == 1 {
                    "old recovery code: "
                } else {
                    "old recovery code (try again): "
                },
            )?)),
        })?;
    let Some(plaintext) = plaintext else {
        warn_no_custody_key_installed(
            // The RESOLVED count, never the constant: "did not open after 3 attempts" when the
            // file was read once is a message that lies to an operator mid-disaster.
            &unsealing_failed_cause(export_path, attempts),
            "Find the OLD node's recovery code (it is the one printed at that node's `init` \
             or `seal-key`, stored off-site) and run `restore` again from the SAME medium \
             into a DIFFERENT, freshly-created database — this database is now enrolled and \
             will refuse a second restore. Doing so supersedes this node's identity a second \
             time, which is auditable and expected; there is no way to re-open the prompt on \
             this node. If a second copy of the medium exists, prefer THAT one: it rules out \
             the damage case without costing another identity.",
        );
        return Ok(None);
    };

    // The unsealed bundle contains the dead node's RAW unwrap secret (ADR-0066 decision 3),
    // so this plaintext is key material and must not be dropped unwiped — the restore-side
    // twin of the wrap in `build_export_container`. `LocalState`'s own `Drop` wipes the
    // decoded copy; the buffer it was decoded from is wiped by the `Zeroizing` that
    // `unseal_local_state_rec` now returns, rather than by a re-wrap here that every future
    // caller would have had to remember to write.
    let bundle = cairn_node::localstate::from_cbor(&plaintext)?;

    // The inherited key follows the RESTORED node's at-rest posture, exactly as `init` makes
    // the custody key follow the signing key's: sealed beside a sealed key, plaintext beside
    // an `--insecure-plaintext` one.
    let destination = match new_secrets {
        Some((op, code)) => cairn_node::localstate::CustodyKeyDestination::Sealed {
            path: unwrap_path,
            op_pass: op,
            recovery_code: code,
        },
        None => cairn_node::localstate::CustodyKeyDestination::Plaintext { path: unwrap_path },
    };
    Ok(Some(
        cairn_node::localstate::apply_local_state(db, &bundle, &destination).await?,
    ))
}

/// Seal the node's local-state bundle and write the `CAIRNL1` export sibling beside `medium`
/// (ADR-0026 slice D). Returns the export path on success. Kept separate from the `backup`
/// arm so the caller can treat EVERY failure here as a warn-and-continue degradation: the
/// export is OPTIONAL and the event medium is already written (the load-bearing copy), so a
/// missing passphrase (unattended run), a wrong passphrase, or an I/O error must never abort
/// backup. The error says WHERE it failed ([`ExportFailure`]), because the warning owed for
/// a file that never landed is not the one owed for a file that landed corrupt.
///
/// **What this ceremony now carries (#495 / ADR-0066 decision 3).** The bundle holds this
/// node's surviving `event_dek` custody and the INDEPENDENT X25519 unwrap secret that opens
/// it, so a restored solo clinic inherits both halves of the pair. It used to seal an empty
/// bundle and report success on a node holding real custody — the SUCCESS path was the lie,
/// while every failure path was honest. That is closed.
///
/// The one degradation left is the unwrap key: if it cannot be loaded, the export still goes
/// out with the custody rows and a warning, because the export is OPTIONAL and the event
/// medium (the load-bearing copy) is already written. An operator who is not told here would
/// find out during a restore instead.
///
/// ⚠️ Still NOT true end-to-end: nothing RESTORES a clinical event (#500). The medium has
/// carried the clinical plane since DR slice 2c, and the restore side does install what this
/// writes (ADR-0066 decision 4 — `localstate::apply_local_state`) — but it lands the unwrap
/// key only, and `restore` still applies the federation plane alone, so the carried custody
/// rows wait for the events they belong to. A reader arriving at "why did my restore have no
/// clinical records" should read #500 before concluding this function is at fault.
async fn seal_and_write_local_state_export(
    db: &tokio_postgres::Client,
    wraps: &cairn_node::localstate::LskWraps,
    passphrase: Option<String>,
    medium: &std::path::Path,
    key_path: &std::path::Path,
) -> Result<PathBuf, ExportFailure> {
    // Each `?` below names the STAGE it failed at — see `ExportFailure` for why that is
    // carried rather than flattened into one "skipped".
    // The op-pass unwraps the LSK.
    let op = resolve_passphrase(passphrase).map_err(ExportFailure::not_sealed)?;

    // The unwrap secret comes from the KEYSTORE FILE, never the database: a DB backup that
    // could reconstruct a DEK would defeat the custody plane entirely. The same operator
    // passphrase that unwraps the LSK unseals it (ADR-0066 decision 1 — one ceremony, one
    // passphrase, one recovery code).
    let unwrap_path = cairn_node::keystore::unwrap_key_path_for(key_path);
    let unwrap = match cairn_node::keystore::load_unwrap_secret(&unwrap_path, Some(&op)) {
        Ok(s) => Some(s),
        Err(e) => {
            eprintln!(
                "WARNING: could not load the unwrap key at {} ({e}) — the export will carry \
                 custody rows but no key to open them; a restore from it cannot read sealed \
                 bodies. Run `cairn-node establish-unwrap-key`.",
                unwrap_path.display()
            );
            None
        }
    };

    // The bundle and the clinical seq it may honestly claim to cover, read together (#560).
    // `covers_seq` is a promise that every clinical event up to it has its key in THIS bundle,
    // and `seq` order is not commit order — so the reader waits out the writes still in flight
    // below the high-water mark before reading custody. If they outlast the wait, `covers_seq`
    // is `None`: the export is still written, but its coverage does not move. See
    // `read_local_state_with_coverage` for why one snapshot would not have been enough.
    let (covers_seq, bundle) = cairn_node::localstate::read_local_state_with_coverage(
        db,
        unwrap.as_ref(),
        cairn_node::localstate::COVERAGE_SETTLE_WAIT,
    )
    .await
    .map_err(ExportFailure::not_written)?;
    if covers_seq.is_none() {
        eprintln!(
            "WARNING: a clinical write was still in flight after {}s, so this export's coverage \
             could not be settled — the export is written, but its coverage figure is left where \
             the last export put it. A later backup settles it once that transaction ends; if \
             this repeats, look for a long-open transaction writing event_log \
             (pg_stat_activity, state 'idle in transaction').",
            cairn_node::localstate::COVERAGE_SETTLE_WAIT.as_secs()
        );
    }
    // In practice this fails only when the op-pass cannot unwrap the LSK — so this one, like
    // the passphrase prompt above, is the passphrase remedy's case. (Its other failures, the
    // AEAD or the OS random source, are not; they are rare enough to share the wording, and
    // the error text printed with it names them.)
    let container = cairn_node::localstate::build_export_container(wraps, &op, &bundle)
        .map_err(ExportFailure::not_sealed)?;
    let export_path = cairn_node::localstate::localstate_path_for(medium);
    cairn_node::fsio::atomic_write(&export_path, &container, Some(0o600))
        .with_context(|| format!("writing {}", export_path.display()))
        .map_err(ExportFailure::not_written)?;

    // The file is on disk from here on: nothing below may be reported as "skipped".
    //
    // WHETHER THIS RUN MAY MOVE THE COVERAGE FIGURE AT ALL (#500 slice 2c final review,
    // Critical 2). `Written` used to be recorded unconditionally, so the warn-and-continue
    // path above — `<key>.unwrap` unloadable, export goes out with custody rows and NO key —
    // advanced coverage for an artifact that opens nothing. `verify-backup` then returned
    // `Restorable` at exit 0 over a kit whose every sealed body restores as ciphertext.
    // `export_outcome_for_write` is the predicate that was missing; `ExportOutcome::Skipped`
    // already named this case in its own doc.
    let outcome = cairn_node::backup::export_outcome_for_write(unwrap.is_some(), covers_seq);
    confirm_and_record_export(&container, &export_path, &op, key_path, outcome)?;
    Ok(export_path)
}

/// Where the export ceremony failed — which decides what the operator is told (#559 items
/// 1 and 3).
///
/// WHY A TYPE. The caller used to hold one `anyhow::Error` and print one sentence for all of
/// it: *"local-state export skipped … set CAIRN_KEY_PASSPHRASE"*. That is true before the
/// file is written and false after. A read-after-write failure means the export IS on disk,
/// the passphrase WAS right (the seal succeeded), and the file beside the medium is corrupt
/// now — on a dying USB stick the operator was sent to chase a passphrase, night after night.
/// The same goes one step earlier: a write that fails for want of space is not a passphrase
/// problem either. The four variants are the four remedies.
#[derive(Debug)]
enum ExportFailure {
    /// The bundle could not be SEALED: no passphrase was supplied, or the one supplied does
    /// not unwrap the escrow. The only stage whose remedy is the passphrase.
    NotSealed(anyhow::Error),
    /// Sealing was not reached, or was not the problem, and the export still did not land
    /// safely: reading this node's custody from the database failed (that read runs before
    /// the seal), or the write itself did. A write that fails late (after its rename) can
    /// leave a file behind, so this does NOT promise the path is empty — only that nothing
    /// there may be relied on.
    NotWritten(anyhow::Error),
    /// The export was written and then failed its read-after-write check. The file at
    /// `export_path` is suspect, and so is the device it sits on.
    WrittenUnverified {
        export_path: PathBuf,
        why: anyhow::Error,
    },
    /// The export was written and read back intact; only recording what it covers, in the
    /// backup health beside the signing key, failed.
    CoverageNotRecorded {
        export_path: PathBuf,
        why: anyhow::Error,
    },
}

impl ExportFailure {
    /// For `map_err` on the two sealing steps, whose error types differ.
    fn not_sealed(e: impl Into<anyhow::Error>) -> Self {
        Self::NotSealed(e.into())
    }

    /// For `map_err` on the database read and the write, whose error types differ.
    fn not_written(e: impl Into<anyhow::Error>) -> Self {
        Self::NotWritten(e.into())
    }
}

/// The warning `backup` prints for a failed export ceremony. Pure, so each remedy is
/// unit-testable without a database or a medium.
///
/// Every variant is a WARNING, never an error exit: the event medium and its health are
/// already written, and an optional export must not fail a backup that succeeded.
fn export_failure_warning(failure: &ExportFailure) -> String {
    match failure {
        // The "load-bearing copy" reassurance that used to end this line was removed by the
        // DR audit, not softened: "backed up events only" says what happened and promises
        // nothing about what a restore from them can open.
        ExportFailure::NotSealed(e) => format!(
            "WARNING: local-state export skipped: {e:#}. Backed up events only; set \
             CAIRN_KEY_PASSPHRASE or pass --passphrase to write the sealed export."
        ),
        // No passphrase remedy: the passphrase is not what failed here. And not "NOT
        // written" either — a write that fails after its rename has left a file.
        ExportFailure::NotWritten(e) => format!(
            "WARNING: local-state export FAILED before it was safely written: {e:#}. Backed \
             up events only. Fix the fault named here and re-run `backup`; do not rely on \
             any export file this run may have left behind."
        ),
        ExportFailure::WrittenUnverified { export_path, why } => format!(
            "WARNING: the local-state export was WRITTEN to {} and then failed its \
             read-after-write check: {why:#}. This is NOT a passphrase problem — the seal \
             succeeded. Treat that file as CORRUPT and do not rely on it for a restore; the \
             usual cause is a failing device. Its coverage was not recorded. `verify-backup` \
             checks only that file's framing, so it may still pass it. Re-run `backup`; if \
             this repeats, replace the device.",
            export_path.display()
        ),
        // Deliberately silent on WHICH verdict `verify-backup` will reach: that depends on
        // why the record failed (an unreadable sidecar, an absent one, a failed write), and
        // a guessed verdict is the kind of sentence this function exists to stop printing.
        // "Read back intact" is all that was checked — an export sealed without the unwrap
        // key (warned about earlier in the run) reads back intact and still opens nothing.
        ExportFailure::CoverageNotRecorded { export_path, why } => format!(
            "WARNING: the local-state export was written to {} and read back intact, but \
             recording what it covers failed: {why:#}. `verify-backup` may not credit this \
             export until a later `backup` records its coverage; run `verify-backup` to see \
             where the kit stands now.",
            export_path.display()
        ),
    }
}

/// The export ceremony AFTER the file is on disk: read it back, then record what it covers.
///
/// Split from [`seal_and_write_local_state_export`] at the write, and synchronous, so the
/// two post-write failures can be driven by a test with nothing but a directory — and so
/// neither can be reported as "skipped" by a stray `?`.
fn confirm_and_record_export(
    container: &[u8],
    export_path: &std::path::Path,
    op: &str,
    key_path: &std::path::Path,
    outcome: cairn_node::backup::ExportOutcome,
) -> Result<(), ExportFailure> {
    let unverified = |why: anyhow::Error| ExportFailure::WrittenUnverified {
        export_path: export_path.to_path_buf(),
        why,
    };
    let unrecorded = |why: anyhow::Error| ExportFailure::CoverageNotRecorded {
        export_path: export_path.to_path_buf(),
        why,
    };

    // READ-AFTER-WRITE (#500 slice 2c Task 12). `backup_to` has re-read and re-verified its
    // own bytes since slice B (`refuse_unsound`, called on the freshly-written medium before
    // health is ever recorded) — the export never has, until now. A torn write, a filesystem
    // that lied about `atomic_write`'s rename, or a disk that silently corrupts on read-back
    // would otherwise sail through as "exported" and only be discovered at the disaster, when
    // `restore` tries to parse this exact file. This is the ONE artifact carrying this node's
    // custody key off the machine, so it gets the same treatment the medium already has —
    // and stronger: `confirm_export_readback` (fix round 1, Minor 2) does not stop at
    // "parses" (a bit flipped inside `payload_ct` still parses as valid CBOR and would have
    // sailed through the original check) — it also insists the readback is byte-identical to
    // what was written AND actually unseals under this SAME op-pass, which framing alone
    // cannot prove.
    let readback = std::fs::read(export_path)
        .context("reading the just-written export back to verify it")
        .map_err(unverified)?;
    cairn_node::localstate::confirm_export_readback(container, &readback, op)
        .map_err(|e| unverified(e.into()))?;

    // Nothing to record: an export that carries no custody key, or whose coverage did not
    // settle, moves no figure (`export_coverage_after` hands back what was there). Stopping
    // here keeps a sidecar fault on such a run from printing "a later `backup` records its
    // coverage" — it would not; the blocker is the one that run already warned about.
    if outcome == cairn_node::backup::ExportOutcome::Skipped {
        return Ok(());
    }

    // `backup_to` already wrote a fresh `BackupHealth` for THIS run (with `export_covers_seq`
    // preserved via `ExportOutcome::Skipped`, since from its own point of view no export ran
    // — see that function's doc) moments before this function was called. Re-read it and
    // advance only the one field this ceremony owns, via the SAME pure ratchet
    // `export_coverage_after` backup_to itself uses, so the two call sites can never drift
    // onto different ideas of when coverage may move.
    //
    // The read is CLASSIFIED (#559 item 3). `read_health` answers `None` for a permissions
    // change, an I/O error and a truncated write alike, and all three used to be reported
    // as "an ordering bug" — which is what an absent file means, and only that.
    let health_path = cairn_node::backup::health_path_for(key_path);
    let mut health = match cairn_node::backup::read_health_classified(&health_path) {
        cairn_node::backup::HealthRead::Present(health) => health,
        cairn_node::backup::HealthRead::Absent => {
            return Err(unrecorded(anyhow::anyhow!(
                "there is no backup health at {} — `backup_to` writes it moments before this \
                 ceremony runs, so its absence here is an ordering bug",
                health_path.display()
            )))
        }
        cairn_node::backup::HealthRead::Unreadable(why) => {
            return Err(unrecorded(anyhow::anyhow!(
                "the backup health at {} {why} — `backup_to` wrote it moments ago, so look at \
                 that file's permissions and at the device holding the signing key",
                health_path.display()
            )))
        }
    };
    health.export_covers_seq =
        cairn_node::backup::export_coverage_after(health.export_covers_seq, outcome);
    cairn_node::backup::write_health(&health_path, &health)
        .with_context(|| {
            format!(
                "recording export coverage in the backup health at {}",
                health_path.display()
            )
        })
        .map_err(unrecorded)?;
    Ok(())
}

#[derive(Parser)]
#[command(name = "cairn-node", about = "A Cairn federation node")]
struct Cli {
    /// PostgreSQL connection string. `init` needs DDL privileges (it loads the
    /// schema and creates the `cairn_node` role); the RUNTIME commands
    /// (`serve`/`run`/`peers`/…) should connect as an UNPRIVILEGED role so the
    /// in-DB submit/admission gate is unbypassable — create a login role and
    /// `GRANT cairn_node TO <that role>`, then point `--conn`/`CAIRN_CONN` at it.
    /// `status` reports whether the gate actually binds the connected role
    /// (`db_floor ENFORCED` vs `BYPASSABLE`). See `db/007_node_federation.sql`.
    // The value can carry a password, so `--help` never prints it.
    #[arg(long, env = "CAIRN_CONN", hide_env_values = true)]
    conn: String,
    #[arg(long, default_value = "node.key")]
    key: PathBuf,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Provision this node: mint a keypair (SEALED by default) and append genesis.
    Init {
        #[arg(long)]
        name: String,
        #[arg(long)]
        address: String,
        /// Operational passphrase (else CAIRN_KEY_PASSPHRASE, else prompt).
        #[arg(long, env = "CAIRN_KEY_PASSPHRASE", hide_env_values = true)]
        passphrase: Option<String>,
        /// Write the key UNSEALED (test nodes only — no recovery escrow).
        #[arg(long)]
        insecure_plaintext: bool,
    },
    /// Seal an existing plaintext key file and mint a fresh recovery code.
    SealKey {
        #[arg(long, env = "CAIRN_KEY_PASSPHRASE", hide_env_values = true)]
        passphrase: Option<String>,
    },
    /// Establish the local-state escrow (`.lsk`) for a node provisioned before slice D.
    /// Prompts for the op passphrase AND the recovery code (both needed once). Errors if
    /// an escrow already exists.
    EstablishLocalStateKey {
        #[arg(long, env = "CAIRN_KEY_PASSPHRASE", hide_env_values = true)]
        passphrase: Option<String>,
    },
    /// Establish this node's INDEPENDENT unwrap key (ADR-0066) and register its public
    /// half, adopting the previously derived one if this node predates the split.
    /// IDEMPOTENT: an existing `<key>.unwrap` file is loaded and re-registered, never
    /// replaced. Run it on a node provisioned before ADR-0066, or after recreating a
    /// database beside an existing key file.
    EstablishUnwrapKey {
        #[arg(long, env = "CAIRN_KEY_PASSPHRASE", hide_env_values = true)]
        passphrase: Option<String>,
    },
    /// Enrol this node's signing key as a `device` actor, so it may author clinical events.
    /// IDEMPOTENT, and a one-time act. `init` already does this, so an ordinary node never
    /// needs it; a node restored without its actor registry does, and a write command on an
    /// UNPROVISIONED node refuses naming this one (#654). A key whose actor was revoked, or
    /// which maps to more than one actor, is a different state that this command cannot fix —
    /// those refusals say so themselves.
    EnrollDeviceActor,
    /// Print this node's identity (node_id, pubkey, fingerprint, address).
    Identity,
    /// Generate a signed pairing offer (base64) for out-of-band exchange.
    PairOffer {
        #[arg(long, default_value = "cairn")]
        nonce: String,
    },
    /// Accept a peer's pairing offer (base64).  Prints the peer fingerprint and
    /// requires a typed YES confirmation before authoring the peer.added event.
    PairAccept {
        offer: String,
        #[arg(long)]
        role: Option<String>,
    },
    /// List all peers (active and revoked).
    Peers,
    /// Revoke trust for a peer node.
    Unpeer { node_id: String },
    /// Provision the unprivileged runtime login role and grant it `cairn_node`, so
    /// the daemon can connect as a role the in-DB floor actually binds (run this once
    /// with DDL privileges, then point `--conn`/`CAIRN_CONN` at `user=<role>`).
    ProvisionRuntimeRole {
        #[arg(long, default_value = "cairn_runtime")]
        role: String,
    },
    /// Install or upgrade the reference window's own database login (#898/#899): refuses a
    /// server whose pg_hba.conf lets anyone in with no password, loads/upgrades the schema,
    /// then creates or refreshes a LOGIN role granted `cairn_window`. Run with the OWNER's
    /// connection (a database superuser: it reads pg_hba_file_rules). The password comes from
    /// `CAIRN_WINDOW_DB_PASSWORD`, or for a NEW login a prompt (an existing login keeps its own
    /// when none is given), and reaches the server only as a SCRAM verifier.
    ProvisionWindowRole {
        #[arg(long, default_value = "cairn_window_login")]
        role: String,
    },
    /// Install or upgrade the terminal service's own database login (#909): the same refusals
    /// and order as `provision-window-role`, granted `cairn_terminal_service`. The password comes
    /// from `CAIRN_TERMINAL_SERVICE_DB_PASSWORD`, or for a NEW login a prompt.
    ProvisionTerminalServiceRole {
        #[arg(long, default_value = "cairn_terminal_service_login")]
        role: String,
    },
    /// Check that this node's Postgres access rules make the terminal gateway's route safe
    /// (SCRAM end to end, no peer/ident/trust shortcut), record the route, and print the node's
    /// fingerprint for the terminal ceremony (#909). Run as the OWNER (a superuser: it reads
    /// pg_hba_file_rules). Never changes or reloads Postgres.
    GatewaySetup {
        /// `127.0.0.1:5432`, `[::1]:5432`, or `/path/.s.PGSQL.5432`.
        #[arg(long)]
        upstream: String,
    },
    /// Approve a terminal that has tried to connect, by the fingerprint shown at the terminal
    /// (any letter case, dashes optional), giving it a label (#909). Owner only.
    AdmitTerminal {
        fingerprint: String,
        #[arg(long)]
        label: String,
    },
    /// Revoke a terminal for good: its open sessions close within 2 s (#909). Owner only.
    RevokeTerminal { fingerprint: String },
    /// List every terminal that has tried to connect, newest first, with its status (#909).
    ListTerminals,
    /// Verify a steward-signed release bundle and store it so terminals can fetch it (#909).
    /// `--genesis-root` is the channel's first trust file, taken in while the node holds no trust
    /// root; once one is held, the same file is accepted again and a different one refused. Owner
    /// only.
    ReleaseIntake {
        bundle: PathBuf,
        #[arg(long)]
        genesis_root: Option<PathBuf>,
    },
    /// Say which release channel this node follows and what it holds (#909). Owner only.
    ReleaseStatus,
    /// Run the node-side service that registers patients for, and commits overdue note drafts
    /// of, the reference window (#909). Unattended: needs `CAIRN_KEY_PASSPHRASE` for a sealed
    /// key, never prompts. Connect as the login `provision-terminal-service-role` made.
    TerminalService {
        /// Also run the terminal gateway on this `addr:port` (e.g. `0.0.0.0:5433`), through
        /// which remote windows reach this node's Postgres over pinned mutual TLS (#909). Needs
        /// the route `gateway-setup` records. No default: without it, no gateway runs.
        #[arg(long)]
        gateway_listen: Option<std::net::SocketAddr>,
    },
    /// Print this node's honest assembly state (peers, keystore health, DR escrow stub).
    Status {
        /// Operational passphrase (else `CAIRN_KEY_PASSPHRASE`). OPTIONAL, and never
        /// prompted for — `status` must stay scriptable. With it, `status` opens the sealed
        /// `<key>.unwrap` and can say whether the file on disk really IS the key registered
        /// in the database; without it that one line reads `NOT opened` rather than
        /// claiming a match it never checked.
        #[arg(long, env = "CAIRN_KEY_PASSPHRASE", hide_env_values = true)]
        passphrase: Option<String>,
    },
    /// Back up this node's signed event set to a local cold-peer medium (ADR-0026 slice
    /// B). Reads `node_event`, writes a self-verifying medium, re-reads + verifies it,
    /// then records backup health beside the key. No signing key needed — the events are
    /// already signed; confidentiality at rest is the medium volume's job.
    Backup {
        /// Path of the backup medium to write (e.g. a mounted encrypted volume).
        #[arg(long)]
        to: PathBuf,
        /// Operational passphrase to seal the local-state export (else CAIRN_KEY_PASSPHRASE,
        /// else prompt). Only used when a local-state escrow (`.lsk`) exists.
        #[arg(long, env = "CAIRN_KEY_PASSPHRASE", hide_env_values = true)]
        passphrase: Option<String>,
    },
    /// Verify a backup medium WITHOUT applying it: every record's signature and the chain must
    /// check. Exits non-zero on any tamper/bit-rot, so a cron job can detect a rotted backup.
    ///
    /// Offline: never connects to a DB (`--conn`/`CAIRN_CONN` must still be given, and is
    /// ignored), and reads no key MATERIAL. It does read `backup-status.json`
    /// beside the `--key` path (default `node.key` in the working directory) — the evidence
    /// for the export-coverage check and for `backup SHORT`. Run it from cron with the same
    /// `cairn-node --key <path>` that `backup` uses. Without that file this command has no
    /// evidence to compare against, and it cannot tell a wrong `--key` path from a node that
    /// has never run `backup`.
    VerifyBackup {
        /// Path of the backup medium to verify.
        #[arg(long)]
        from: PathBuf,
    },
    /// Restore a node from a cold-peer backup medium into a FRESH, un-enrolled
    /// database (ADR-0026 slice C). Verifies the medium, mints a NEW sealed keypair
    /// (the old signing key is never backed up), rehydrates the old event history
    /// through the self-trusting restore door, authors a new genesis, and records a
    /// supersede linking the dead node to the new one. The node then re-peers from
    /// empty.
    ///
    /// EXIT STATUS (ADR-0071, amended by ADR-0072) — printed after the full
    /// summary, never instead of it:
    ///   exit 0 = every record the medium carried reached this node's log, and
    ///            none of the five causes below holds. ONE KNOWN LIMIT, named
    ///            rather than implied: it is a claim about RECORDS, not
    ///            provisioning — a restore whose local-state export degraded
    ///            still exits 0 on a medium carrying no clinical records,
    ///            having installed no custody key (#613).
    ///            A record this build cannot CLASSIFY is in the log and
    ///            counted, and projects into no chart until this node is
    ///            upgraded — that is no longer a SILENCE of exit 0: the
    ///            summary names how many, and `cairn-node deferred` lists
    ///            them. Nothing is left on the medium and no second restore
    ///            is needed (#614, ADR-0072).
    ///   exit 3 = INCOMPLETE: the ceremony finished and records did NOT come back.
    ///            Five causes, each named on stderr with its own remedy — a torn
    ///            tail; records past a mid-file chain break; records in a plane this
    ///            build cannot route; records held in the quarantine pen (`cairn-sync
    ///            requeue` finishes those, except any already acked); or no actor
    ///            registry, so the clinical plane was never offered. The node IS
    ///            restored; this is not a failure.
    ///   exit 1 = FAILED: the ceremony was BLOCKED — the recovery code could not be
    ///            READ at all (no --old-recovery-code-file and no terminal), the
    ///            export could not be DECODED, recovered key material could not be
    ///            INSTALLED, or a database fault. Checked first, so it outranks 3.
    ///            A WRONG recovery code and a CORRUPT export are NOT this: they
    ///            degrade honestly and exit 3 (or 0, if the medium carried no
    ///            clinical records to leave behind).
    /// `cairn-sync requeue` uses the same 3 and finishes such a restore.
    // `verbatim_doc_comment` because clap otherwise reflows the EXIT STATUS block above into one
    // dense paragraph, and a status table a cron-wrapper author has to parse out of running prose
    // is one they will not read (PR #612 review, finding 3).
    //
    // ⚠️ IT APPLIES TO THE WHOLE DOC COMMENT, opening paragraph included — clap reflowed that
    // paragraph before, and now prints every line EXACTLY as written, here AND in the subcommand
    // list of `cairn-node --help`. So every line above is hand-wrapped to fit 80 columns; one
    // over-long line wraps into a two-word orphan that breaks the status table's alignment for
    // the cron-wrapper author this block exists to serve (PR #612 review round 3).
    #[command(verbatim_doc_comment)]
    Restore {
        /// Path of the backup medium to restore (as written by `backup`).
        #[arg(long)]
        from: PathBuf,
        /// For a federated medium with multiple enrolls: the dead node-id (hex) to
        /// supersede — must name an enroll present on the medium. Optional for a solo
        /// node (auto-detected from the sole enroll).
        #[arg(long)]
        superseded_node: Option<String>,
        /// Operational passphrase for the NEW sealed key (else CAIRN_KEY_PASSPHRASE, else prompt).
        #[arg(long, env = "CAIRN_KEY_PASSPHRASE", hide_env_values = true)]
        passphrase: Option<String>,
        /// Read the OLD node's recovery code from this file instead of prompting for it, so a
        /// disaster-recovery drill can be scripted (#572, ADR-0069). The file's contents are
        /// the code; a trailing newline is fine, and `/dev/stdin` or a named pipe works.
        /// Without it, a run with no terminal over a medium that has an export beside it is
        /// refused before anything is restored (#611).
        ///
        /// A path rather than a flag value or an environment variable, deliberately: this is
        /// the one RETAINED off-node secret, and a path keeps it off the process table, out of
        /// shell history and out of the environment.
        ///
        /// NOT to be confused with the NEW recovery code this command mints and prints —
        /// hence "old". That ambiguity is why the flag is named this way.
        #[arg(long)]
        old_recovery_code_file: Option<PathBuf>,
        /// Write the new key UNSEALED (test nodes only — no recovery escrow).
        #[arg(long)]
        insecure_plaintext: bool,
    },
    /// Serve this node's `node_event` log to pinned-mTLS peers (federation sync).
    Serve {
        #[arg(long, default_value = "0.0.0.0:7843")]
        listen: SocketAddr,
    },
    /// Unattended: serve in the background and pull from `peer` on an interval,
    /// surviving link drops (availability over consistency).
    Run {
        #[arg(long, default_value = "0.0.0.0:7843")]
        listen: SocketAddr,
        #[arg(long)]
        peer: SocketAddr,
        #[arg(long, default_value_t = 5)]
        interval_secs: u64,
    },
    /// List the durable node-event quarantine (issues #111, #619, #621): every pulled
    /// node_event this node penned — UNVERIFIABLE bytes, a SUBSTITUTION (a second,
    /// different event under an event_id this node already holds), or an apply that failed
    /// DETERMINISTICALLY without the door reaching a verdict — with its reason, re-offer
    /// floor seq, and ack state. One JSON object per line. An unacked row makes the pull
    /// loud every cycle until it is acked, or until the event itself APPLIES on a later
    /// offer (which is the only thing that releases a row by itself): a substitution never
    /// can, because the id it reuses is taken, and a fix that turns a deterministic failure
    /// into a refusal leaves the row for the ack.
    Quarantine,
    /// License a permanent exclusion for one quarantined node_event: mark it acked so
    /// it no longer pins the re-offer floor or makes the pull loud. Takes the hex
    /// content digest from `quarantine`.
    AckQuarantine {
        /// The hex `digest` shown by `cairn-node quarantine`.
        digest: String,
    },

    /// Auto-apply every pending `auto_candidate` match proposal (§5.2/§5.7 C2b) as a
    /// matcher-authored, un-attested, recallable identity link. OWNER ceremony: point
    /// `--conn` at a role that may run `enroll_actor` (the per-epoch matcher actor is
    /// enrolled on first sight), NOT the unprivileged runtime role. Re-checks the db/016
    /// veto per pair; a since-vetoed pair is kicked to human `review` instead of linked.
    ApplyAutoCandidates {
        /// Operational passphrase to seal the per-epoch matcher keys (else
        /// CAIRN_KEY_PASSPHRASE, else prompt). Matcher keys are regenerable, so there is no
        /// separate recovery escrow — but they SIGN identity links, so seal them by default
        /// exactly like the node key.
        #[arg(long, env = "CAIRN_KEY_PASSPHRASE", hide_env_values = true)]
        passphrase: Option<String>,
        /// Write matcher keys UNSEALED (throwaway/test nodes only — no at-rest protection).
        #[arg(long)]
        insecure_plaintext: bool,
    },

    /// Register an unidentified ("John Doe") patient (§5.4): mint a UUID, author a
    /// system-generated callsign name + the identity-pending marker so the chart renders
    /// *unconfirmed*. Care can proceed against the printed UUID immediately. REQUIRES the
    /// node key to be an enrolled actor already — since #654 no write command provisions one;
    /// run `cairn-node enroll-device-actor` if the refusal names it (a real clinical UI would
    /// attach the operating clerk's human actor instead).
    RegisterJohnDoe {
        /// Care context for the callsign (e.g. ED, ward).
        #[arg(long, default_value = "ED")]
        class: String,
        /// Registering-site label for the callsign (defaults to this node's id).
        #[arg(long)]
        site: Option<String>,
        /// Why the chart is identity-pending — §4.1 value-open.
        #[arg(long, default_value = "unidentified patient, no ID")]
        basis: String,
        /// Register an INVENTED unidentified patient, for training or testing (ADR-0115).
        /// The chart is marked synthetic for its whole life: this cannot be changed, and it
        /// can never be linked to a real patient's chart. Never use it for a real person.
        #[arg(long)]
        synthetic: bool,
    },

    /// Search this node's charts before creating one (§5.8 item 1). Advisory: it ranks
    /// nothing and decides nothing — it shows a human what exists.
    PatientSearch {
        /// Name as typed. Word order does not matter. Each whitespace-separated word
        /// searches BOTH as a whole (edge punctuation trimmed, so "O'Brien-Smith" stays
        /// one token) AND as its alphanumeric parts ("brien", "smith").
        #[arg(long, default_value = "")]
        name: String,
        /// ISO YYYY-MM-DD (or YYYY / YYYY-MM — an exact match on the value as stored).
        #[arg(long)]
        birth_date: Option<String>,
        /// Repeatable `system=value`, e.g. --identifier mrn=12345
        #[arg(long = "identifier")]
        identifiers: Vec<String>,
    },

    /// Register a standard patient, recording the search that preceded it (§5.8).
    ///
    /// The search runs HERE, immediately before the write, and its result is what gets
    /// attested — so the attestation always describes a real search this command ran,
    /// never one an operator retyped.
    PatientRegister {
        /// Name as typed. Searched exactly as `patient-search --name` searches it, and
        /// recorded VERBATIM on the new chart — never re-ordered or re-punctuated.
        #[arg(long, default_value = "")]
        name: String,
        /// ISO YYYY-MM-DD, or YYYY / YYYY-MM when only that much is known — the declared
        /// precision follows the shape you type and is never rounded up.
        #[arg(long)]
        birth_date: Option<String>,
        /// Repeatable `system=value`, e.g. --identifier mrn=12345. Searched AND recorded
        /// on the new chart, so the chart is findable by this identifier afterwards.
        #[arg(long = "identifier")]
        identifiers: Vec<String>,
        /// Proceed even though candidates were displayed. Without it the command STOPS and
        /// prints them: a funnel that auto-proceeds past near-matches is not a funnel.
        #[arg(long)]
        confirm_new: bool,
        /// Register an INVENTED patient: a training or test chart, not a real person
        /// (ADR-0115). The chart is marked for its whole life and the mark CANNOT be
        /// changed afterwards; it can never be linked to a chart of a real person. Never
        /// use this for a real patient, however little is known about them (that is
        /// `register-john-doe`).
        #[arg(long)]
        synthetic: bool,
        // The registrar, optionally (#359, ADR-0061 decision 4): `--author-as` signs the
        // registration act as theirs, so it grades `Attested`. Absent, the node signs and the
        // registrar is unattributed (`Device`) — never refused.
        #[command(flatten)]
        author: AuthorFlags,
    },

    /// Record demographics a registration does not: the patient's sex, gender, ethnicity,
    /// address, or a further name with its use (#1211, #1224). Each fact is one additive event
    /// on an EXISTING chart; nothing is edited, so a new address or a corrected sex is simply
    /// recorded again and the chart shows the one that stands.
    ///
    /// Everything is recorded as typed. Sex and gender are open text (intersex, unknown and
    /// declined are all recordable), and an address is one readable line.
    PatientDemographics {
        /// The chart to record on (printed by `patient-register` and `patient-search`).
        patient: Uuid,
        /// Where these facts came from: patient-stated, document-verified,
        /// third-party-stated, clinician-observed, imported or unknown, spelt exactly (a case,
        /// spacing or punctuation variant such as "Patient-stated" is refused). Required,
        /// because no default is honest for every caller. One value covers every fact in the
        /// call. What it decides differs by fact: a sex keeps its strongest source, a gender
        /// identity shows the newest, and an ethnicity the patient stated is never displaced
        /// by another source. So record a patient's own ethnicity answer in a call of its
        /// own, as patient-stated.
        #[arg(long)]
        provenance: String,
        /// A further name, recorded verbatim.
        #[arg(long)]
        name: Option<String>,
        /// What --name is used for (legal, maiden, alias, preferred, …).
        #[arg(long)]
        name_use: Option<String>,
        /// The sex on documents and forms.
        #[arg(long)]
        administrative_sex: Option<String>,
        /// The sex recorded at birth.
        #[arg(long)]
        sex_at_birth: Option<String>,
        /// The gender the patient states.
        #[arg(long)]
        gender_identity: Option<String>,
        /// The patient's ethnicity, as their whole answer in their own words: several
        /// ethnicities go in one answer ("Aboriginal and Torres Strait Islander; Greek"), and
        /// "Declined to say" is an answer. A patient-stated answer is never displaced by
        /// another source (#1224).
        #[arg(long)]
        ethnicity: Option<String>,
        /// A coding of --ethnicity as system|code|display, from whatever list the site uses;
        /// repeat it for each ethnicity in the answer. A rule that keys on ethnicity reads these.
        #[arg(long = "ethnicity-coding")]
        ethnicity_coding: Vec<String>,
        /// The whole address as one line, e.g. "197 Kurrajong Place, SOLDIERS HILL VIC 3350".
        #[arg(long)]
        address: Option<String>,
        /// What --address is used for (residential, postal, work, …).
        #[arg(long)]
        address_use: Option<String>,
    },

    /// Assert a §5.9 confidentiality grade over an event, a medication thread, or a whole
    /// chart (`sensitivity.grade.asserted`). Raising is deliberately cheap for an event or a
    /// thread — no rationale required. A whole-chart grade DOES require `--rationale`: it
    /// coarsens every signal on that chart, and the person who later has to unwind it needs
    /// something to read (db/048's ceremony refuses a rationale-less chart-wide raise; this
    /// command does not relax that, it only builds and submits the event).
    SensitivityAssert {
        /// The chart this grade applies to.
        #[arg(long)]
        patient: Uuid,
        /// What is being graded.
        //  #387: the accepted values are DERIVED from `SubjectKind`, never re-typed here —
        //  INCLUDING in the doc line above, which clap prints in the same `--help` block as
        //  `[possible values: ...]`. Enumerating them there (as this comment's first draft
        //  did) put a fourth hand-maintained copy directly beside the generated one, where
        //  a drift would render as a help page contradicting itself.
        #[arg(long, value_parser = cairn_event::sensitivity::SubjectKind::ALL
            .iter().map(|k| k.as_str()).collect::<Vec<_>>())]
        subject_kind: String,
        /// The event id, medication thread id, or patient id named by --subject-kind. With
        /// --subject-kind patient this MUST equal --patient: two hand-typed UUIDs that do not
        /// match would coarsen this chart while leaving the chart you meant to seal reading
        /// "routine", so db/048's ceremony refuses the mismatch rather than half-applying it.
        #[arg(long)]
        subject_id: Uuid,
        /// Open vocabulary — today's ladder is routine < sensitive < restricted <
        /// sequestered; an unrecognised value is admitted but ranks MAXIMUM (coarsen, never
        /// silently expose).
        #[arg(long)]
        grade: String,
        /// Why. REQUIRED when --subject-kind patient (see above); optional otherwise.
        #[arg(long)]
        rationale: Option<String>,
    },
    /// Withdraw a standing §5.9 grade (`sensitivity.grade-withdrawal.asserted`). The
    /// withdrawn assertion is NOT erased — it stays on the record, readable and
    /// re-assertable; only the standing set changes. Removing protection is accountable
    /// (ADR-0053), so this always needs a bound human author: --attester-key must name an
    /// enrolled `kind='human'` actor (run `enroll-human` first), and db/048's ceremony
    /// refuses the event otherwise.
    ///
    /// Reports back what the withdrawal ACHIEVED, not merely that it was written: a claim
    /// below ADR-0064's authority bar lands and converges while removing no protection at
    /// all, so "withdrew" alone would be true of an act that changed nothing.
    SensitivityWithdraw {
        /// The chart the withdrawn assertion belongs to.
        #[arg(long)]
        patient: Uuid,
        /// Hex content_address of the assertion being withdrawn, as `patient-sensitivity`
        /// prints it.
        #[arg(long)]
        withdraws: String,
        /// The audited why — clear text forever, and it replicates. A rationale naming the
        /// condition leaks exactly what the grade protected; word it accordingly.
        #[arg(long)]
        rationale: String,
        /// Human signing key that attests the withdrawal (must already be enrolled via
        /// `enroll-human`).
        #[arg(long)]
        attester_key: PathBuf,
        /// Passphrase to unseal --attester-key (else CAIRN_ATTESTER_PASSPHRASE, else prompt).
        #[arg(long, env = "CAIRN_ATTESTER_PASSPHRASE", hide_env_values = true)]
        attester_passphrase: Option<String>,
    },
    /// Report a chart's current §5.9 sensitivity grades: the chart-wide reading plus one
    /// line per medication thread, each naming WHICH subject actually won (chart-wide /
    /// this thread / this event / none) — never just the grade, because a grade with no
    /// named source cannot be fixed.
    ///
    /// Also reports what would otherwise be invisible: withdrawals on the worklist (with
    /// the reason, the rationale and the accountable actor, and stating for each group
    /// whether it took effect), sensitivity events this node admitted but cannot apply,
    /// recorded safety overclaims, standing assertions on a chart whose threads this node
    /// cannot project, and how many sealed medication events it holds without the custody
    /// to open them. It closes by DECLARING what it cannot contain — an empty list here is
    /// never a clean bill of health.
    ///
    /// REPORTS ONLY: this slice withholds no content. Enforcement needs custody narrowing
    /// (#232 part C), a later, separate slice — a projection-layer filter with no floor
    /// beneath it is theatre a raw-SQL reader walks straight past.
    PatientSensitivity {
        #[arg(long)]
        patient: Uuid,
    },

    /// Report a chart's §5.9 de-identified safety signals: one line per graded clinical
    /// event, each already coarsened by the sensitivity grade standing on this node. It
    /// NAMES NOTHING beyond what the rung licenses — no agent, no diagnosis, no scope key.
    /// REPORTS ONLY: this slice withholds no content (enforcement is #232 part C).
    PatientSafety {
        #[arg(long)]
        patient: Uuid,
    },

    /// Enroll a clinician's signing key as a `kind='human'` actor so it may sign+attest an
    /// `identify-patient --link` (and any future human-attested surface). An OWNER ceremony —
    /// point `--conn` at a role that may run `enroll_actor`. The pinned determinant set carries
    /// a person-distinguishing field (`--registration-id` and/or `--handle`, ADR-0044) and NEVER
    /// the key (so `rotate-key` keeps the actor_id stable). `--role` is ALSO part of the actor's
    /// identity: the actor is the (entity, role) pair, so one clinician may hold several
    /// role-actors (e.g. clinician + registrar), each a distinct actor_id linked as one person by
    /// their shared `--registration-id`. Keep `--role` consistent for a given role — a differing
    /// or mistyped role mints a SEPARATE (still linkable) actor, never a silent merge (issue #168).
    /// If `--key` does not exist it is minted: sealed under a shown-once recovery code, or unsealed
    /// with `--insecure-plaintext` (test nodes only). No local-state `.lsk` escrow is attached — a
    /// personal key has none.
    EnrollHuman {
        /// A professional licence/registration number (preferred person-distinguishing determinant).
        #[arg(long)]
        registration_id: Option<String>,
        /// A node-local human-chosen handle (use when there is no registration number).
        #[arg(long)]
        handle: Option<String>,
        /// The actor's role tag — part of the (entity, role) actor identity, not just a label
        /// (one person holds one role-actor per role; keep it consistent, issue #168).
        #[arg(long, default_value = "clinician")]
        role: String,
        /// Passphrase to seal a newly-minted key (else CAIRN_KEY_PASSPHRASE, else prompt).
        #[arg(long, env = "CAIRN_KEY_PASSPHRASE", hide_env_values = true)]
        passphrase: Option<String>,
        /// Mint the key UNSEALED if it does not exist (test nodes only).
        #[arg(long)]
        insecure_plaintext: bool,
    },

    /// Console-only: enrol the site's FIRST (or a locked-out last) superuser into the key vault
    /// (db/061). Needs the database OWNER connection. The passphrase is prompted twice, no echo
    /// (or taken from CAIRN_VAULT_PASSPHRASE for scripted tests).
    VaultBootstrapSuperuser {
        /// The staff ID they will sign in with (compared case/space-insensitively).
        #[arg(long)]
        staff_id: String,
        #[arg(long)]
        display_name: String,
        #[arg(long)]
        phone: Option<String>,
        #[arg(long)]
        email: Option<String>,
        /// A reminder shown at sign-in; never the passphrase itself.
        #[arg(long)]
        hint: Option<String>,
        #[arg(long, env = "CAIRN_VAULT_PASSPHRASE", hide_env_values = true)]
        passphrase: Option<String>,
    },

    /// Console-only: give a superuser a NEW key with nobody to approve it (a locked-out superuser,
    /// or the first one back after a restore, db/063). Owner connection; confirmed at once. The
    /// passphrase is prompted twice, no echo (or CAIRN_VAULT_PASSPHRASE for scripted tests).
    VaultRekeySuperuser {
        #[arg(long)]
        staff_id: String,
        /// Needed after a restore (no member row left to keep it from).
        #[arg(long)]
        display_name: Option<String>,
        #[arg(long)]
        phone: Option<String>,
        #[arg(long)]
        email: Option<String>,
        #[arg(long)]
        hint: Option<String>,
        #[arg(long, env = "CAIRN_VAULT_PASSPHRASE", hide_env_values = true)]
        passphrase: Option<String>,
    },

    /// Console-only: repudiate a superuser's current key (a stolen or misused one). The window
    /// never repudiates a superuser's key (db/063, ADR-0086); give them a new one afterwards with
    /// `vault-rekey-superuser`. Owner connection.
    VaultRepudiateSuperuserKey {
        #[arg(long)]
        staff_id: String,
    },

    /// Console-only: set the shared terminal-unlock passphrase (stored only as an Argon2id hash).
    /// Prompted twice, no echo (or CAIRN_TERMINAL_PASSPHRASE). Deliberately NOT the superuser's
    /// variable: one variable exported for both would make the shared passphrase the superuser's.
    VaultSetTerminalPassphrase {
        #[arg(long, env = "CAIRN_TERMINAL_PASSPHRASE", hide_env_values = true)]
        passphrase: Option<String>,
    },

    /// Console-only: after how many days the vault stops releasing a key no superuser has
    /// confirmed (`--days N`), or never (`--none`, the default); a key a terminal already holds
    /// still signs until dropped. The window warns its holder a week ahead.
    VaultSetUnconfirmedExpiry {
        /// Whole days from the key's approval, 1 to 36500.
        #[arg(
            long,
            required_unless_present = "none",
            conflicts_with = "none",
            value_parser = clap::value_parser!(i32).range(1..=36500)
        )]
        days: Option<i32>,
        /// No expiry: unconfirmed keys sign until confirmed or repudiated.
        #[arg(long)]
        none: bool,
    },

    /// Move a statement that was signed into the wrong chart, whole, to the right one (§5.5
    /// reattribution; ADR-0118). Name ANY event of it: a note moves with every addendum to it and
    /// every signature on them; an allergy line with its corrections, challenges and withdrawals;
    /// a "no known allergies" statement with its withdrawal; a medication line with every event of
    /// it and every line it was restored from or as; a demographic entry. One event, which you sign
    /// and attest, moves them all; nothing is deleted, and the chart it leaves keeps a record of
    /// the move. Moving it back is another move.
    ///
    /// Your own note, allergy line or medication line (every event of it yours), recorded in the
    /// last 24 hours, between two charts on the same side of the training line, with no dispute
    /// open on either, on a basis other than identity theft, moves at once (a medication line only
    /// when it has no dose recorded as given and not struck). Anything beyond that WAITS for a
    /// countersignature from someone holding the countersigner right (a records officer or senior
    /// clinician; the two-person rule, ADR-0119): nothing moves until they give it, and you can
    /// withdraw the move meanwhile (`reattribution-withdraw`). `reattribution-pending` lists what
    /// waits. A demographic entry this build wrote always waits (a device or node key signs one,
    /// never a person's, so it is no one's own). The window does not yet mark a moved statement.
    ///
    /// A medication line reconciled with another line (the same drug) must be separated from it
    /// first. A medication line with a dose recorded as given (and not struck) needs
    /// `--dose-received-by` and a countersignature, and moves only with `destination` (the patient
    /// on the destination chart received the dose); with `source` or `unknown` the move is refused
    /// and the line stays on the chart it is on.
    ///
    /// Moving a statement shows it to everyone who can read the destination chart, and it takes
    /// that chart's chart-wide sensitivity grade in place of the one it leaves. `note-reattribute
    /// --note <id>` is the older spelling for a note.
    #[command(alias = "note-reattribute")]
    Reattribute {
        /// Any event of the statement to move.
        #[arg(required_unless_present = "note")]
        event: Option<Uuid>,
        /// The note to move, as `note-reattribute` took it (same as the positional event).
        #[arg(long, conflicts_with = "event")]
        note: Option<Uuid>,
        /// The chart it belongs to.
        #[arg(long)]
        to: Uuid,
        /// Why, in your words. Kept in the record, in clear text, and it replicates.
        #[arg(long)]
        reason: String,
        /// misfiled | wrong-chart | wrong-mark | identity-theft | other.
        #[arg(long, default_value = "misfiled", value_parser = parse_basis)]
        basis: cairn_event::reattribution::Basis,
        /// destination | source | unknown: who received the dose a medication line records as
        /// given. Give it only when the line records a dose as given (and not struck): on any
        /// other move it is refused.
        #[arg(long, value_parser = parse_dose_received_by)]
        dose_received_by: Option<cairn_event::reattribution::DoseReceivedBy>,
        /// Your signing key (enrolled via `enroll-human`): you sign and attest the move.
        #[arg(long)]
        attester_key: PathBuf,
        /// Passphrase to unseal --attester-key (else CAIRN_ATTESTER_PASSPHRASE, else prompt).
        #[arg(long, env = "CAIRN_ATTESTER_PASSPHRASE", hide_env_values = true)]
        attester_passphrase: Option<String>,
    },

    /// Countersign a move that is waiting for it (§5.5; ADR-0119). You must hold the countersigner
    /// right and be a different person from the one who moved the statement. The move, and what
    /// it moves, is printed first; the move then takes effect. The database refuses anything
    /// unsafe, in its own words.
    ReattributionCountersign {
        /// The waiting move (as `reattribution-pending` or `reattribute` printed it).
        #[arg(long = "move")]
        move_id: Uuid,
        /// Your signing key (enrolled via `enroll-human`): you sign and attest.
        #[arg(long)]
        attester_key: PathBuf,
        /// Passphrase to unseal --attester-key (else CAIRN_ATTESTER_PASSPHRASE, else prompt).
        #[arg(long, env = "CAIRN_ATTESTER_PASSPHRASE", hide_env_values = true)]
        attester_passphrase: Option<String>,
    },

    /// Withdraw a move that is waiting for a countersignature; nothing moves (the mover, or a
    /// countersigner who declines). A withdrawn move can be filed again as a new move.
    ReattributionWithdraw {
        /// The waiting move.
        #[arg(long = "move")]
        move_id: Uuid,
        /// Your signing key (enrolled via `enroll-human`): you sign and attest.
        #[arg(long)]
        attester_key: PathBuf,
        /// Passphrase to unseal --attester-key (else CAIRN_ATTESTER_PASSPHRASE, else prompt).
        #[arg(long, env = "CAIRN_ATTESTER_PASSPHRASE", hide_env_values = true)]
        attester_passphrase: Option<String>,
    },

    /// List the moves waiting for a countersignature, Tier-3 ones first (a move across the
    /// training line, with a dispute open on either chart, or for identity theft); `--chart`
    /// keeps only those leaving or entering that chart.
    ReattributionPending {
        #[arg(long)]
        chart: Option<Uuid>,
    },

    /// Console-only: how long a note draft nobody types into waits before it goes into the record
    /// unsigned (`--minutes N`), or back to the default of 180 minutes (`--default`). Exactly one.
    NoteSetQuarantine {
        /// Whole minutes without typing, 1 to 43200 (30 days).
        #[arg(
            long,
            required_unless_present = "default",
            conflicts_with = "default",
            value_parser = clap::value_parser!(i32).range(1..=43200)
        )]
        minutes: Option<i32>,
        /// Back to the default, 180 minutes.
        #[arg(long)]
        default: bool,
    },

    /// Console-only: which findings count as a WARNING when a medication is charted (db/081,
    /// ADR-0104). `allergy-hit` (the default) warns on an allergy hit only; `adverse-effect`
    /// warns on a previous adverse effect too. No level switches allergy warnings off. Not in
    /// any backup: after a restore the default is back, so set it again.
    MedicationSetWarningThreshold {
        /// The lowest finding that warns: allergy-hit or adverse-effect.
        #[arg(
            long,
            required_unless_present = "default",
            conflicts_with = "default",
            value_parser = clap::builder::PossibleValuesParser::new(["allergy-hit", "adverse-effect"])
        )]
        level: Option<String>,
        /// Back to the default, allergy-hit.
        #[arg(long)]
        default: bool,
    },

    /// Console-only: record a supervision act with nobody to approve it (`--op` is one of
    /// link-supervisor, unlink-supervisor, require-cosign, lift-cosign, grant-assigner,
    /// withdraw-assigner). `--supervisor` is required for the two link ops and refused otherwise.
    SupervisionSet {
        #[arg(long, value_parser = clap::builder::PossibleValuesParser::new([
            "link-supervisor", "unlink-supervisor", "require-cosign", "lift-cosign",
            "grant-assigner", "withdraw-assigner",
        ]))]
        op: String,
        /// The person acted on (the supervisee, for a link).
        #[arg(long)]
        staff_id: String,
        /// The supervisor, for link-supervisor / unlink-supervisor only.
        #[arg(long)]
        supervisor: Option<String>,
    },

    /// Console-only: list every non-superuser member with their supervision state, one line each.
    SupervisionList,

    /// Console-only: grant or withdraw the countersigner right (db/092), with nobody to approve it.
    /// The holder may countersign a statement's move to another chart (reattribution). Who
    /// qualifies is site policy (the intent: a records officer and the senior clinicians).
    /// Superusers and admins cannot hold it: those roles never sign a clinical act.
    CountersignerSet {
        /// The member to grant the right to, or withdraw it from.
        #[arg(long)]
        staff_id: String,
        /// Grant the right.
        #[arg(
            long,
            conflicts_with = "withdraw",
            required_unless_present = "withdraw"
        )]
        grant: bool,
        /// Withdraw the right.
        #[arg(long)]
        withdraw: bool,
    },

    /// Console-only: list every member who may hold the countersigner right (everyone but
    /// superusers and admins), one line each, marking those who hold it now.
    CountersignerList,

    /// Record clinician-observed identity evidence on an existing chart (§5.4): an
    /// estimated age (-> a year-range dob) and/or an observed sex (-> administrative-sex),
    /// both provenance `clinician-observed`. Supply at least one of --age / --sex.
    AssertObservedEvidence {
        /// The patient UUID to record evidence on.
        patient: Uuid,
        /// Estimated age in years (apparent age).
        #[arg(long)]
        age: Option<u32>,
        /// ± tolerance in years around the estimated age (default 5).
        #[arg(long, default_value_t = 5)]
        tol: u32,
        /// How the age was estimated (required when --age is given).
        #[arg(long)]
        age_basis: Option<String>,
        /// Observed (apparent) sex — an open string.
        #[arg(long)]
        sex: Option<String>,
        /// How the sex was observed (optional).
        #[arg(long)]
        sex_basis: Option<String>,
        /// The year the age was observed (defaults to the node's current year). Lets a
        /// clinician record evidence about a PAST observation. Bounded 1900..=current year.
        #[arg(long)]
        observed_year: Option<i32>,
    },

    /// Record clinician-observed §5.4 identity evidence on an existing chart. One command for
    /// every evidence kind:
    ///   * `--kind photo` — a content-addressed photograph; requires `--file`, `--media-type`,
    ///     and `--descriptor`. The photo becomes a locally-stored (present + self-verified) blob
    ///     referenced by an `identity.evidence.asserted` event.
    ///   * `--kind mark|belongings|ems-context` — a free-text observation; requires
    ///     `--description`. Non-attachment: the observation is the text in the payload.
    ///
    /// The photo and text flags are mutually exclusive (photo flags iff `--kind photo`).
    /// REQUIRES the node key to be an enrolled actor already — since #654 no write command
    /// provisions one; run `cairn-node enroll-device-actor` if the refusal names it (a real UI
    /// attaches the operating clerk's *human* actor).
    AssertIdentityEvidence {
        /// The patient UUID to record evidence on.
        patient: Uuid,
        /// The evidence kind: photo | mark | belongings | ems-context (closed set; typo-rejected).
        #[arg(long)]
        kind: String,
        /// Free-text observation for a text kind (mark/belongings/ems-context): required for
        /// those, rejected for `--kind photo`. Non-empty (principle 4).
        #[arg(long)]
        description: Option<String>,
        /// Path to the image file on disk; required for `--kind photo`, rejected otherwise.
        #[arg(long)]
        file: Option<std::path::PathBuf>,
        /// MIME media type of `--file` (e.g. image/jpeg). Caller-supplied — no sniffing. Photo only.
        #[arg(long = "media-type")]
        media_type: Option<String>,
        /// Honest human description of the photo; required for `--kind photo`, rejected otherwise.
        /// Non-empty (principle 4).
        #[arg(long)]
        descriptor: Option<String>,
        /// How/why it was observed; for ems-context, note the relayed source here (optional).
        #[arg(long)]
        basis: Option<String>,
    },

    /// Resolve a John-Doe chart (§5.4 finisher 3): record WHO the patient is
    /// (`identity.identify.asserted`, flipping the chart to *confirmed*) and OPTIONALLY
    /// link it to a prior chart so their history joins. The identify is device-additive
    /// (node key). The link MERGES charts — a human attribution — so it requires a
    /// separate human `--attester-key` that signs+attests it; identify + link are atomic.
    IdentifyPatient {
        /// The John-Doe patient UUID being identified.
        patient: Uuid,
        /// §5.7 "method recorded": how identity was established (non-empty).
        #[arg(long)]
        method: String,
        /// Optional prior chart UUID to link this now-identified chart to.
        #[arg(long)]
        link: Option<Uuid>,
        /// Human signing key that vouches for the link. Required when --link is given.
        #[arg(long)]
        attester_key: Option<PathBuf>,
        /// Passphrase to unseal --attester-key (else CAIRN_ATTESTER_PASSPHRASE, else prompt).
        #[arg(long, env = "CAIRN_ATTESTER_PASSPHRASE", hide_env_values = true)]
        attester_passphrase: Option<String>,
    },

    /// "Same person": link two charts as a human's attested judgement (ADR-0076 decision
    /// 5 — on an upgraded node no machine assertion about this pair can then undo it). Both
    /// charts must be held here. Resolves an open match_proposal for the pair.
    LinkCharts(ChartPairArgs),
    /// "Not the same person": record a human's attested judgement that two charts are two
    /// people — splits a directly linked pair, and on a pair never linked no machine link
    /// between these two charts can then join them (ADR-0076 decisions 4–5; a join through
    /// a THIRD chart is still possible, and is reported). If the two are joined only through
    /// another chart, the judgement is recorded and the output says the record is still
    /// one. One chart may be a member not held here, if it reads as part of the other's; if
    /// NEITHER is held here, name the chart you are judging from with --from (#699 (a)).
    UnlinkCharts(UnlinkArgs),

    /// Record a medication the patient takes/took (clinical.medication.asserted).
    /// Mints a medication thread id. Only --term is required; it may be vague
    /// ("little white pill"). Everything else is an honest unknown when omitted.
    ///
    /// Not a clinical surface: there is no allergy check, so no warning is shown and no
    /// override is asked for or signed, even against a recorded allergy (#1136). Chart for a
    /// patient in the window, whose Sign checks the line (ADR-0099, ADR-0100).
    MedicationAssert {
        /// The patient UUID this medication is recorded against.
        patient: Uuid,
        /// As-asserted substance term (required, may be vague).
        #[arg(long)]
        term: String,
        /// Drug-identity coding system — `drugref-moiety` today (ADR-0059).
        /// Supply all three --coding-* flags together, or none at all.
        #[arg(long)]
        coding_system: Option<String>,
        /// The immortal drug identifier (a drugref moiety_uuid).
        #[arg(long)]
        coding_code: Option<String>,
        /// The INN-preferred label as it reads at coding time.
        #[arg(long)]
        coding_display: Option<String>,
        /// Formulation (tablet, capsule, liquid, patch, …).
        #[arg(long)]
        formulation: Option<String>,
        /// Dose magnitude (decimal, e.g. "40").
        #[arg(long)]
        dose_amount: Option<String>,
        /// Dose unit (mg, mcg, g, mL, units, puffs, drops, %, or a free-text long-tail).
        #[arg(long)]
        dose_unit: Option<String>,
        /// Free-text directions ("one BD", "PRN").
        #[arg(long)]
        sig: Option<String>,
        /// Who the claim came from: patient-reported | clinician-observed | external-record | unknown.
        #[arg(long, default_value = "unknown")]
        info_source: String,
        /// When the patient began taking it (value, e.g. "2024" or a "2020/2024" range).
        #[arg(long)]
        started: Option<String>,
        /// Precision token for --started (year|month|day|year-range).
        #[arg(long)]
        started_precision: Option<String>,
        #[command(flatten)]
        attest: AttestFlags,
        #[command(flatten)]
        author: AuthorFlags,
    },
    /// Cease a medication thread (clinical.medication-cessation.asserted) — makes it
    /// past. Offline-first: does not require the assert to be present locally.
    MedicationCease {
        /// The patient UUID the thread belongs to.
        patient: Uuid,
        /// The medication thread id (printed by `medication-assert`).
        medication_id: Uuid,
        /// When it was stopped (value).
        #[arg(long)]
        stopped: Option<String>,
        /// Precision token for --stopped.
        #[arg(long)]
        stopped_precision: Option<String>,
        /// Optional free-text reason.
        #[arg(long)]
        reason: Option<String>,
        #[command(flatten)]
        attest: AttestFlags,
        #[command(flatten)]
        author: AuthorFlags,
    },
    /// Withhold a medication thread (clinical.medication-withhold.asserted) — the paper
    /// chart's "W": a time-bounded hold, not a cessation. The line stays current and
    /// signable. Instants need an explicit UTC offset (e.g. 2026-10-22T08:00:00+10:00).
    MedicationWithhold {
        /// The patient UUID the thread belongs to.
        patient: Uuid,
        /// The medication thread id (printed by `medication-assert`).
        medication_id: Uuid,
        /// Why it is being held (required).
        #[arg(long)]
        reason: String,
        /// Until when: an instant, or the word `reviewed` for an open-ended hold.
        #[arg(long)]
        until: String,
        /// When the hold starts (default: now).
        #[arg(long)]
        from: Option<String>,
        #[command(flatten)]
        author: AuthorFlags,
    },
    /// End named holds early (clinical.medication-withhold-release.asserted).
    MedicationRelease {
        /// The patient UUID the thread belongs to.
        patient: Uuid,
        /// The thread the withholds were written on (`medication-list` prints it beside each
        /// hold; on a reconciled line it can differ from the line's id).
        medication_id: Uuid,
        /// Event id(s) of the withhold(s) to end (printed by `medication-withhold` and
        /// `medication-list`).
        #[arg(long = "withhold", required = true)]
        withhold: Vec<Uuid>,
        /// Optional free-text reason.
        #[arg(long)]
        reason: Option<String>,
        #[command(flatten)]
        author: AuthorFlags,
    },
    /// Record a dose change on an existing medication thread
    /// (clinical.medication-dose-change.asserted). Additive — the prior dose stays in
    /// the history. Offline-first: does not require the thread to be present locally.
    MedicationChangeDose {
        /// The patient UUID the thread belongs to.
        patient: Uuid,
        /// The medication thread id (printed by `medication-assert`).
        medication_id: Uuid,
        /// New dose magnitude (decimal). Omit if unknown ("upped it, dunno to what").
        #[arg(long)]
        dose_amount: Option<String>,
        /// New dose unit (mg, mcg, mL, …, or free-text).
        #[arg(long)]
        dose_unit: Option<String>,
        /// When the dose changed (value, e.g. "2025-06").
        #[arg(long)]
        effective: Option<String>,
        /// Precision token for --effective (year|month|day|year-range).
        #[arg(long)]
        effective_precision: Option<String>,
        /// Who the claim came from: patient-reported | clinician-observed | external-record | unknown.
        #[arg(long, default_value = "unknown")]
        info_source: String,
        /// Optional free-text reason ("titration", "renal dosing").
        #[arg(long)]
        reason: Option<String>,
        #[command(flatten)]
        attest: AttestFlags,
        #[command(flatten)]
        author: AuthorFlags,
    },
    /// Correct a wrongly-recorded dose (clinical.medication-dose-correction.asserted).
    /// The prior value stays in the record (audit); this only wins the current dose.
    MedicationCorrectDose {
        /// The patient UUID the thread belongs to.
        patient: Uuid,
        /// The medication thread id.
        medication_id: Uuid,
        /// The dose event to correct. Defaults to the current dose point of the thread.
        #[arg(long)]
        target: Option<Uuid>,
        /// Set the corrected dose magnitude (with --dose-unit). Omit to leave the dose
        /// unchanged; use --strike dose to set it unknown.
        #[arg(long)]
        dose_amount: Option<String>,
        /// Set the corrected dose unit.
        #[arg(long)]
        dose_unit: Option<String>,
        /// Set the corrected effective date (e.g. 2024-01). Omit to leave it unchanged;
        /// use --strike effective to set it unknown.
        #[arg(long)]
        effective: Option<String>,
        /// Precision token for --effective (year|month|day|year-range).
        #[arg(long)]
        effective_precision: Option<String>,
        /// Set the corrected clinical reason for the dose (e.g. "titration"). Omit to
        /// leave it unchanged; use --strike reason to set it unknown.
        #[arg(long)]
        reason: Option<String>,
        /// Group(s) to set unknown: dose | effective | reason (repeatable).
        #[arg(long)]
        strike: Vec<String>,
        /// Why this correction was made (audit note, e.g. "mis-keyed the date").
        // Named `correction_note`/--correction-note rather than `note`/--note: the
        // flattened AttestFlags below already owns --note (the vouch note on
        // --attest-as), and clap requires unique argument ids within one command.
        #[arg(long)]
        correction_note: Option<String>,
        /// Optional provenance of the correction claim.
        #[arg(long)]
        info_source: Option<String>,
        #[command(flatten)]
        attest: AttestFlags,
        #[command(flatten)]
        author: AuthorFlags,
    },
    /// Code an existing medication thread (clinical.medication-coding.asserted).
    /// Coding is optional and separately authored (ADR-0059 decision 3) — a pharmacist or
    /// coder may code a medication a clinician recorded uncoded, without touching the
    /// clinical claim. Offline-first: does not require the thread to be present locally.
    //
    // Carries --author-as (ADR-0053: a coder's coding must be THEIRS) but deliberately no
    // --attest-as: attestation is clinical responsibility for a thread's CONTENT
    // (ADR-0049), and coding a drug identity is not a sign-off of the medication list.
    MedicationCode {
        /// The patient UUID this medication belongs to.
        patient: Uuid,
        /// The medication thread being coded (printed by `medication-assert`).
        medication_id: Uuid,
        /// Drug-identity coding system — `drugref-moiety` today (ADR-0059).
        /// All three --coding-* flags are required together.
        #[arg(long)]
        coding_system: Option<String>,
        /// The immortal drug identifier (a drugref moiety_uuid).
        #[arg(long)]
        coding_code: Option<String>,
        /// The INN-preferred label as it reads at coding time.
        #[arg(long)]
        coding_display: Option<String>,
        #[command(flatten)]
        author: AuthorFlags,
    },
    /// Correct a medication's coding — replace it, or --strike it back to honest
    /// not-yet-coded (clinical.medication-coding-correction.asserted). Additive: the
    /// corrected claim stays in the record; this only wins the current coding.
    MedicationCodeCorrect {
        /// The patient UUID this medication belongs to.
        patient: Uuid,
        /// The medication thread whose coding is being corrected.
        medication_id: Uuid,
        /// The event whose coding claim this fixes (a prior coding overlay, or the
        /// assertion itself when the coding was inline). Not required to be present
        /// locally — it may replicate later, or never.
        #[arg(long)]
        corrects: Uuid,
        /// The replacement coding system (all three --coding-* flags together).
        #[arg(long)]
        coding_system: Option<String>,
        /// The replacement immortal drug identifier.
        #[arg(long)]
        coding_code: Option<String>,
        /// The replacement INN-preferred label.
        #[arg(long)]
        coding_display: Option<String>,
        /// Strike the coding back to honest not-yet-coded — for when a reviewer
        /// establishes the coding is wrong but cannot say what the substance is.
        /// Mutually exclusive with the --coding-* flags.
        #[arg(long)]
        strike: bool,
        /// Why this correction was made (audit note, e.g. "misread the brand").
        #[arg(long)]
        note: Option<String>,
        #[command(flatten)]
        author: AuthorFlags,
    },
    /// Reconcile two medication threads as the same real drug
    /// (clinical.medication-reconciliation.asserted). Symmetric, reversible, additive —
    /// both threads' histories are preserved; the current list collapses to one row.
    /// Offline-first: neither thread need be present locally.
    MedicationReconcile {
        /// The patient UUID both threads belong to.
        patient: Uuid,
        /// The first medication thread id.
        thread_a: Uuid,
        /// The second medication thread id (must differ from thread_a).
        thread_b: Uuid,
        /// Provenance of the judgment (§4.1). Defaults to "clinician-judgment".
        #[arg(long, default_value = "clinician-judgment")]
        provenance: String,
        /// Optional free-text reason ("brand vs generic", "duplicate on transfer").
        #[arg(long)]
        reason: Option<String>,
        #[command(flatten)]
        attest: AttestFlags,
        #[command(flatten)]
        author: AuthorFlags,
    },
    /// Separate two previously-reconciled threads — "actually two different drugs"
    /// (clinical.medication-separation.asserted). The never-erase reversal.
    MedicationSeparate {
        /// The patient UUID both threads belong to.
        patient: Uuid,
        /// The first medication thread id.
        thread_a: Uuid,
        /// The second medication thread id (must differ from thread_a).
        thread_b: Uuid,
        /// Provenance of the judgment (§4.1). Defaults to "clinician-judgment".
        #[arg(long, default_value = "clinician-judgment")]
        provenance: String,
        /// Optional free-text reason.
        #[arg(long)]
        reason: Option<String>,
        #[command(flatten)]
        attest: AttestFlags,
        #[command(flatten)]
        author: AuthorFlags,
    },

    /// Take clinical responsibility for an existing medication thread (post-hoc med-rec
    /// sign-off): a human vouches for the thread's CURRENT content-event set without
    /// authoring a new clinical event. Records who vouched and pins the reviewed
    /// commitment, so a later content change (assert/cease/dose-change/dose-correction)
    /// flags the vouch as `stale` — a re-attest clears it. Complements the author-time
    /// `--attest-as` convenience on the six verb subcommands above (same orchestrator
    /// seam, `cairn_node::medication::attestation`).
    MedicationAttest {
        /// The medication_id thread to vouch for.
        medication_id: Uuid,
        /// Patient UUID (the chart the thread belongs to).
        #[arg(long)]
        patient: Uuid,
        #[command(flatten)]
        attest: AttestFlags,
    },

    /// Read a patient's medication list — current drugs and ceased ones, each with the
    /// clinician whose signature it carries. The read path the reference UI uses; a
    /// future native API (ADR-0023) is expected to wrap the same function.
    ///
    /// Not a clinical surface: there is no allergy check, so no line carries an allergy mark
    /// (#1136). Read a patient's list in the window, which marks each line.
    MedicationList {
        /// The patient UUID whose chart to read.
        patient: Uuid,
        /// Emit JSON instead of the human-readable table.
        #[arg(long)]
        json: bool,
    },
    /// Sign off the whole medication list in ONE gesture (#288): attests every thread
    /// whose vouch is absent or stale, in one transaction. Threads already carrying a
    /// current signature keep it — a drug line carries the signature of the person
    /// responsible for that drug.
    MedicationSignOff {
        /// The patient UUID whose chart is being signed off.
        patient: Uuid,
        #[command(flatten)]
        attest: AttestFlags,
    },

    /// Rung-3 audited crypto-shred (ADR-0005 / ADR-0052): irreversibly destroy an
    /// event's custody + derived plaintext, leaving behind a signed, LEGIBLE tombstone
    /// ("existed -> destroyed, basis Z") that outlives every key. Device-additive by
    /// default; `--attest-as` makes a human personally responsible for the erasure
    /// DECISION itself — the tombstone is then authored and signed by that human, not
    /// the node (mirrors `identify-patient --link`'s human-attributed shape).
    Shred {
        /// The event to destroy.
        event: Uuid,
        /// Why (the audited "why" — non-empty; the db/037 floor requires it).
        #[arg(long)]
        basis: String,
        /// Take personal responsibility for this erasure decision: a human key that
        /// authors, signs, and attests the tombstone itself. Absent -> device-additive
        /// (the node signs; no vouch demanded).
        #[arg(long)]
        attest_as: Option<PathBuf>,
        /// Passphrase to unseal --attest-as (else CAIRN_ATTESTER_PASSPHRASE, else prompt).
        #[arg(long, env = "CAIRN_ATTESTER_PASSPHRASE", hide_env_values = true)]
        attest_passphrase: Option<String>,
    },

    /// Replay event_log through the registered projection apply fns (#208 /
    /// ADR-0057): heal a projection after a logic fix, or rebuild after a
    /// wrote-garbage defect. Needs an owner-privileged --conn (like `init`) —
    /// the runtime role deliberately cannot execute it.
    Reproject {
        /// Event-type prefix to replay ('' = everything).
        #[arg(long, default_value = "")]
        prefix: String,
        /// TRUNCATE the in-scope projection tables first (refuses if a table
        /// is also fed by out-of-prefix types). Default is heal (no deletes).
        #[arg(long)]
        rebuild: bool,
    },

    /// Report the commit-time duplicate check (repair path R4): whether the matcher worker is
    /// current, catching up, stalled, or has never run — and, with --patient, whether that chart
    /// has been checked since its identity details last changed. The worker itself is
    /// `cairn-matcher watch` (matcher/); this command only reads. It does not load the schema, so
    /// it fails loudly on a node without db/056.
    DuplicateCheck {
        /// Also report this chart's own state.
        #[arg(long)]
        patient: Option<Uuid>,
    },

    /// Say whether this node holds an event, and if so its type, chart and when it arrived here
    /// (#822). The check a write whose commit got no ordinary answer asks for: if the event is
    /// here, the write took effect and running the command again would record it twice. "Not
    /// here" holds only as of the check. Only reads.
    Event {
        /// The event id the failure named.
        id: Uuid,
    },

    /// List events this node admitted UNINTERPRETED (ADR-0056 decision 1 / #265):
    /// stored verbatim and re-propagated, but holding NO power because this node
    /// has no code classifying their type. A row carrying a reason has since been
    /// re-adjudicated and REFUSED — it stays powerless until that reason resolves
    /// (a missing overlay target arriving, for instance). A healthy node whose code
    /// covers everything it has received lists nothing.
    Deferred,
}

/// The CLI's entry point: [`run`], with its failure printed much as a `Result`-returning `main`
/// would (`Error: …`, exit status 1), but through `db_diagnosis::termination_text`, which says
/// each layer once where `anyhow`'s `{e:?}` said a database failure twice (#487) — plus, for a
/// stale refusal or an unknown commit outcome, the one remedy line the node's sentence leaves to
/// its caller (`db_diagnosis::cli_remedy`, #797 review, #822). With `RUST_BACKTRACE` set, the
/// stack `{e:?}` used to print still comes last, under the same `Stack backtrace:` heading.
#[tokio::main]
async fn main() -> std::process::ExitCode {
    match run().await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Error: {}", cairn_node::db_diagnosis::termination_text(&e));
            if let Some(remedy) = cairn_node::db_diagnosis::cli_remedy(&e) {
                eprintln!("\n{remedy}");
            }
            let stack = e.backtrace();
            if stack.status() == std::backtrace::BacktraceStatus::Captured {
                eprintln!("\nStack backtrace:\n{stack}");
            }
            std::process::ExitCode::FAILURE
        }
    }
}

/// Every command: parse the arguments, then do what was asked.
async fn run() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Init {
            name,
            address,
            passphrase,
            insecure_plaintext,
        } => {
            let db = cairn_node::db::connect_and_load_schema(&cli.conn).await?;
            // ADR-0066: the node's INDEPENDENT unwrap key is minted HERE, beside the
            // signing key, and its public half registered below. Custody is a provisioned
            // fact about the node — it must never depend on who happens to sign the first
            // clinical event (decision 6), and it must survive a disaster the identity
            // deliberately does not (decision 1). Each branch mints it at the SAME at-rest
            // posture as the signing key it sits next to, and hands back the public half.
            let unwrap_path = cairn_node::keystore::unwrap_key_path_for(&cli.key);
            refuse_to_replace_existing_unwrap_key(&unwrap_path)?;
            // ...and the registration half of the same question (review finding I2). Read
            // BEFORE anything is minted, printed or written: everything below this line is
            // irreversible, and the registrar downstream cannot be the backstop because by
            // the time it refuses, the signing key and the new unwrap file are already on
            // disk. `query_opt`: no row is the ordinary pre-`init` state, not an error.
            let registered_custody: Option<Vec<u8>> = db
                .query_opt("SELECT unwrap_pub FROM node_unwrap_key", &[])
                .await?
                .map(|row| row.get::<_, Vec<u8>>(0));
            refuse_init_over_a_registered_custody_key(registered_custody.as_deref(), &unwrap_path)?;
            let ((sk, kid), unwrap_pub) = if insecure_plaintext {
                eprintln!(
                    "WARNING: --insecure-plaintext: signing key written UNSEALED (test use only)"
                );
                let kp = cairn_node::keystore::generate_plaintext(&cli.key)?;
                // Unsealed too: there is no operator passphrase and no recovery code on
                // this path to seal anything under. Skipping it instead would leave the
                // throwaway node unable to write a single clinical event, since every
                // sealed body's DEK is wrapped to this key.
                eprintln!(
                    "WARNING: --insecure-plaintext: unwrap key written UNSEALED (test use only)"
                );
                let pubkey = cairn_node::keystore::generate_unwrap_plaintext(&unwrap_path)?;
                (kp, pubkey)
            } else {
                let op = resolve_passphrase(passphrase)?;
                // The recovery code is a key-recovering secret too — hold it Zeroizing so
                // it is wiped on drop once sealed/printed (issue #46).
                let code = Zeroizing::new(cairn_node::seal::generate_recovery_code());
                // Show the recovery code BEFORE the key is persisted. If a crash struck
                // between persist and print, the key would be sealed under a code no
                // human ever saw — silently destroying the off-node escrow. Printing
                // first means the worst case is a shown code for an unwritten key (init
                // simply re-runs and mints a fresh one), never a lost escrow.
                print_recovery_code(&code);
                let kp = cairn_node::keystore::generate_sealed(&cli.key, &op, &code)?;
                // Establish the day-one local-state escrow (ADR-0026 slice D): a long-lived
                // local-state DEK dual-wrapped under the SAME two secrets. Must happen here,
                // while both are in hand — it cannot be retrofitted onto state accrued later.
                // `overwrite=true`: the key was just minted, so any stale sidecar belongs to a
                // dead key and must be replaced under these fresh secrets.
                establish_local_state_escrow(&cli.key, &op, &code, true)?;
                // Sealed under the SAME two secrets as the signing key (ADR-0066 decision
                // 1): one operator ceremony, one printed code, one safe — the property
                // ADR-0052's derivation was chosen to preserve, kept without the coupling.
                let pubkey =
                    cairn_node::keystore::generate_unwrap_sealed(&unwrap_path, &op, &code)?;
                (kp, pubkey)
            };
            // Register the PUBLIC half only; the secret never enters the database, so a DB
            // backup alone can never unwrap a DEK. `cairn_register_unwrap_key` refuses a
            // DIFFERENT key, so this loudly fails if `init` is re-run against a database
            // that already holds another node's custody — which is the correct answer.
            db.execute(
                "SELECT cairn_register_unwrap_key($1)",
                &[&unwrap_pub.as_bytes().as_slice()],
            )
            .await?;
            eprintln!("unwrap key established at {}", unwrap_path.display());
            let node_id = cairn_node::identity::provision(&db, &sk, &kid, &name, &address).await?;
            // Provision the authoring actor HERE, while this is unambiguously an owner
            // ceremony and the key is already in hand. Doing it here is what keeps the
            // paper-parity count at M = 0 for an ordinary operator (#654): an initialised
            // node can author immediately, and NO write path has to provision to make that
            // true. A node that never ran `init` — one restored without its actor registry —
            // uses `cairn-node enroll-device-actor`, which every write refusal names.
            //
            // ⚠️ DELIBERATELY NOT `?`, and this is the whole reason the block exists.
            // Everything above this line is IRREVERSIBLE: the signing key and the unwrap key
            // are on disk (plus a local-state escrow on the sealed branch — the
            // `--insecure-plaintext` branch mints no escrow), `cairn_register_unwrap_key` has
            // run, and the node identity is provisioned. A `?` here would exit non-zero and never print
            // `provisioned node …`, so an operator would read "init failed" for a node that is
            // in fact fully provisioned — and their reasonable next move, re-running `init`,
            // is REFUSED by `refuse_to_replace_existing_unwrap_key` and
            // `refuse_init_over_a_registered_custody_key`, neither of which mentions the actual
            // state. They would then be one short command away from a working node with nothing
            // on screen saying so. That is the dead-end-remedy shape this release closed one
            // subsystem over (`ActorStanding::Retired`), and it must not be reintroduced by an
            // error-propagation reflex. (PR #661 review; found independently twice.) Pinned by
            // `init_survives_a_failed_enrolment_and_says_so_on_both_streams` (#667).
            if let Err(e) = cairn_node::actor_enrolment::enroll_device_actor(&db, &kid).await {
                eprintln!(
                    "WARNING: this node IS provisioned, but enrolling its device actor failed: \
                     {e:#}\nThe node is usable and nothing needs undoing — run `cairn-node \
                     enroll-device-actor` to finish. Do NOT re-run `init`: it will refuse over \
                     the unwrap key this run just wrote (and, failing that, over the custody \
                     key it registered), and neither refusal describes this state."
                );
                // ⚠️ AND ON STDOUT, because the warning above is not enough on its own.
                //
                // The exit status is deliberately 0 — see the block above for why a `?` here
                // strands the operator worse. But that means the only signal was a line on
                // STDERR, and `cairn-node init > provision.log` is the ordinary idiom: it keeps
                // the reassuring `provisioned node …` and discards the warning entirely. A
                // wrapper, installer or `init && …` chain then records an unqualified success
                // for a node that cannot author, and the next signal is a clinical write
                // refusing at a desk.
                //
                // One greppable line on the same stream as the success line closes that,
                // without reintroducing the dead end a non-zero exit would create. Machine
                // visibility is what was missing, not loudness (PR #661 review; a distinct
                // exit code is the other answer and is a contract change — #1343).
                println!("device actor: NOT ENROLLED — run `cairn-node enroll-device-actor`");
            }
            println!(
                "provisioned node {node_id}\nfingerprint {}",
                cairn_event::short_fingerprint(&kid)?
            );
        }
        Cmd::SealKey { passphrase } => {
            use cairn_node::keystore::{key_at_rest_state, KeyAtRest};
            // Validate the file is a sealable plaintext key BEFORE minting or printing a
            // recovery code, so we never show an operator a code for an operation that
            // will then be rejected (which would look like a usable escrow but isn't).
            match key_at_rest_state(&cli.key) {
                KeyAtRest::Plaintext => {}
                KeyAtRest::Sealed { .. } => {
                    anyhow::bail!("key at {} is already sealed", cli.key.display())
                }
                KeyAtRest::Missing => anyhow::bail!(
                    "no key file at {} (run `cairn-node init` first)",
                    cli.key.display()
                ),
                KeyAtRest::Corrupt => anyhow::bail!(
                    "key at {} is neither a plaintext seed nor a sealed bundle; \
                                   refusing to seal",
                    cli.key.display()
                ),
            }
            let op = resolve_passphrase(passphrase)?;
            let code = Zeroizing::new(cairn_node::seal::generate_recovery_code());
            // Show the code BEFORE the in-place overwrite: a crash mid-write must not be
            // able to leave the sole key sealed under a code that was never displayed
            // (silent escrow loss). The shown-once code is the critical output.
            print_recovery_code(&code);
            cairn_node::keystore::seal_existing(&cli.key, &op, &code)?;
            // `overwrite=true`: sealing mints a FRESH recovery code, so the LSK must be
            // re-wrapped under it. A pre-existing `.lsk` (e.g. from an earlier
            // establish-local-state-key on the still-plaintext key) would otherwise stay
            // wrapped under the old code and desync from the just-resealed signing key.
            establish_local_state_escrow(&cli.key, &op, &code, true)?;
            println!("key at {} sealed.", cli.key.display());
        }
        Cmd::EstablishLocalStateKey { passphrase } => {
            let op = resolve_passphrase(passphrase)?;
            // The recovery code is the OFF-NODE secret; the node never stored it, so the
            // operator must type the one shown at `init`/`seal-key`.
            let code = Zeroizing::new(rpassword::prompt_password(
                "recovery code (from init/seal-key): ",
            )?);
            // Reject whitespace-only input, not just empty: `normalize_recovery_code`
            // (inside `establish_lsk`) strips ALL spacing, so a code of "   " would
            // normalize to empty and wrap the LSK under an effectively-empty recovery
            // secret. Trim only for the guard — pass the ORIGINAL `code` on, since
            // normalization already handles spacing/case during the wrap.
            if code.trim().is_empty() {
                anyhow::bail!("no recovery code provided");
            }
            // `overwrite=false`: this is the explicit "set up the escrow" verb, so refuse to
            // silently clobber a working escrow that protects already-written exports.
            establish_local_state_escrow(&cli.key, &op, &code, false)?;
            println!("local-state escrow established.");
        }
        Cmd::EnrollDeviceActor => {
            // An OWNER ceremony, so the same interactive key load every write command uses:
            // the runtime `cairn_agent` role deliberately cannot call `enroll_actor`.
            let sk = load_signing_key(&cli.key, true)?;
            let kid = hex::encode(sk.verifying_key().to_bytes());
            // `connect_and_load_schema`, not `connect`, for the same reason
            // `EstablishUnwrapKey` below gives: this is a provisioning command, and one of
            // the states it exists to repair is a database that does not yet carry the
            // function it is about to call.
            let db = cairn_node::db::connect_and_load_schema(&cli.conn).await?;
            if cairn_node::actor_enrolment::enroll_device_actor(&db, &kid).await? {
                println!("enrolled this node's key {kid} as a device actor");
            } else {
                println!("this node's key {kid} is already an enrolled actor — nothing to do");
            }
        }
        Cmd::EstablishUnwrapKey { passphrase } => {
            use cairn_node::keystore::{key_at_rest_state, KeyAtRest};
            // `connect_and_load_schema`, not `connect`: one of this command's two stated
            // uses is "after recreating a database beside an existing key file", and a
            // recreated database has no `cairn_register_unwrap_key` to call. Loading the
            // schema is idempotent (every migration re-runs on connect), so this costs a
            // node whose schema is already current nothing but the replay.
            let db = cairn_node::db::connect_and_load_schema(&cli.conn).await?;
            let unwrap_path = cairn_node::keystore::unwrap_key_path_for(&cli.key);

            // The custody key follows the SIGNING key's at-rest posture, so a node
            // provisioned with `--insecure-plaintext` (no passphrase, no recovery code in
            // existence) can still be migrated. Classify once, and only ask for a secret
            // when there is actually something sealed to open.
            let op: Option<Zeroizing<String>> = match key_at_rest_state(&cli.key) {
                KeyAtRest::Sealed { .. } => Some(resolve_passphrase(passphrase)?),
                KeyAtRest::Plaintext => None,
                KeyAtRest::Missing => anyhow::bail!(
                    "no key file at {} (run `cairn-node init` first)",
                    cli.key.display()
                ),
                KeyAtRest::Corrupt => anyhow::bail!(
                    "key at {} is neither a plaintext seed nor a sealed bundle; refusing to \
                     establish an unwrap key beside a key file we cannot classify",
                    cli.key.display()
                ),
            };
            let op_str: Option<&str> = op.as_deref().map(|s| s.as_str());
            let sk = cairn_node::keystore::load(&cli.key, op_str)?;

            // Read the registration BEFORE anything is written. `resolve_or_adopt_unwrap_secret`
            // writes the adopted key to disk, and the registrar below cannot un-write it —
            // see that function's doc for the full scenario (review finding I1).
            // `query_opt`: no row is a legitimate "nothing claimed", not an error.
            let registered: Option<Vec<u8>> = db
                .query_opt("SELECT unwrap_pub FROM node_unwrap_key", &[])
                .await?
                .map(|row| row.get::<_, Vec<u8>>(0));

            let secret = resolve_or_adopt_unwrap_secret(
                &unwrap_path,
                &cli.key,
                op_str,
                &sk,
                registered.as_deref(),
            )?;

            // Registering the public half is the whole point of the command: after this the
            // sealed-write path's `ensure_unwrap_key` check passes. Idempotent when the same
            // key is already registered; a LOUD refusal if a different one is.
            let public = cairn_event::seal::unwrap_public(&secret);
            db.execute(
                "SELECT cairn_register_unwrap_key($1)",
                &[&public.as_bytes().as_slice()],
            )
            .await?;
            println!("unwrap key established at {}", unwrap_path.display());
        }
        Cmd::Identity => {
            let db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            println!(
                "node_id     {}\npubkey      {}\nfingerprint {}\naddress     {}",
                id.node_id_hex, id.pubkey_hex, id.fingerprint, id.address
            );
        }
        Cmd::PairOffer { nonce } => {
            let sk = load_signing_key(&cli.key, true)?; // interactive: may prompt
            let db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            let offer = cairn_node::pairing::make_offer(&id, &sk, &nonce)?;
            println!("{offer}");
        }
        Cmd::PairAccept { offer, role } => {
            let bundle = cairn_node::pairing::read_offer(&offer)?;
            eprintln!(
                "Peer fingerprint: {}\nConfirm it matches what the peer displays, then type YES:",
                bundle.fingerprint
            );
            let mut line = String::new();
            std::io::stdin().read_line(&mut line)?;
            if line.trim() != "YES" {
                anyhow::bail!("pairing aborted: fingerprint not confirmed");
            }
            let sk = load_signing_key(&cli.key, true)?; // interactive: may prompt
            let db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            // Stamp signer_key_id with the key we actually sign with (the keystore),
            // not the DB row; on key/DB drift the door then gives a legible rejection.
            let kid = hex::encode(sk.verifying_key().to_bytes());
            cairn_node::identity::author_peer(
                &db,
                &sk,
                &kid,
                &id.node_id_hex,
                &bundle,
                role.as_deref(),
            )
            .await?;
            println!("peered with {}", bundle.node_id_hex);
        }
        Cmd::Peers => {
            let db = cairn_node::db::connect(&cli.conn).await?;
            let peers = cairn_node::identity::list_peers(&db).await?;
            if peers.is_empty() {
                println!("no peers");
            } else {
                for p in &peers {
                    println!(
                        "{} fp={} role={} status={}",
                        p.peer_node_id_hex,
                        p.fingerprint,
                        p.role.as_deref().unwrap_or("-"),
                        p.status,
                    );
                }
            }
        }
        Cmd::Unpeer { node_id } => {
            let sk = load_signing_key(&cli.key, true)?; // interactive: may prompt
            let db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            let kid = hex::encode(sk.verifying_key().to_bytes());
            cairn_node::identity::author_unpeer(&db, &sk, &kid, &id.node_id_hex, &node_id).await?;
            println!("unpeered {node_id}");
        }
        Cmd::ProvisionRuntimeRole { role } => {
            // DDL: connect with the privileges that loaded the schema (owner/superuser),
            // not the unprivileged runtime role we are about to create.
            let db = cairn_node::db::connect(&cli.conn).await?;
            cairn_node::db::provision_runtime_role(&db, &role).await?;
            println!(
                "runtime role '{role}' provisioned and granted cairn_node\n\
                 point the daemon at it, e.g. CAIRN_CONN=\"… user={role}\" cairn-node … run …\n\
                 (set a password with `ALTER ROLE {role} PASSWORD …` for a networked deployment)"
            );
        }
        Cmd::ProvisionWindowRole { role } => {
            use cairn_node::window_access as wa;
            provision_login_verb(&cli.conn, &role, wa::LoginGroup::Window).await?
        }
        Cmd::ProvisionTerminalServiceRole { role } => {
            use cairn_node::window_access as wa;
            provision_login_verb(&cli.conn, &role, wa::LoginGroup::TerminalService).await?
        }
        Cmd::GatewaySetup { upstream } => {
            use cairn_node::terminal_service::gateway::upstream as gw;
            let up = gw::parse(&upstream).map_err(|e| anyhow::anyhow!(e))?;
            cairn_node::conn_posture::require_local(&cli.conn)?;
            let db = cairn_node::db::connect(&cli.conn).await?;
            println!("{}", gw::gateway_setup(&db, &up).await?);
        }
        Cmd::AdmitTerminal { fingerprint, label } => {
            cairn_node::conn_posture::require_local(&cli.conn)?;
            let db = cairn_node::db::connect(&cli.conn).await?;
            println!(
                "{}",
                cairn_node::terminal_service::terminals::admit(&db, &fingerprint, &label).await?
            );
        }
        Cmd::RevokeTerminal { fingerprint } => {
            cairn_node::conn_posture::require_local(&cli.conn)?;
            let db = cairn_node::db::connect(&cli.conn).await?;
            println!(
                "{}",
                cairn_node::terminal_service::terminals::revoke(&db, &fingerprint).await?
            );
        }
        Cmd::ListTerminals => {
            use cairn_node::terminal_service::terminals as t;
            cairn_node::conn_posture::require_local(&cli.conn)?;
            let db = cairn_node::db::connect(&cli.conn).await?;
            println!("{}", t::render(&t::list(&db).await?));
        }
        Cmd::ReleaseIntake {
            bundle,
            genesis_root,
        } => {
            cairn_node::conn_posture::require_local(&cli.conn)?;
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            println!(
                "{}",
                cairn_node::release_intake::run_intake(&mut db, &bundle, genesis_root.as_deref())
                    .await?
            );
        }
        Cmd::ReleaseStatus => {
            cairn_node::conn_posture::require_local(&cli.conn)?;
            let db = cairn_node::db::connect(&cli.conn).await?;
            println!("{}", cairn_node::release_intake::status(&db).await?);
        }
        Cmd::TerminalService { gateway_listen } => {
            // Refuse a remote database BEFORE any connection; then the key (never prompt: an
            // unattended process), then the schema stamp (this login cannot replay DDL).
            cairn_node::conn_posture::require_local(&cli.conn)?;
            let sk = load_signing_key(&cli.key, false)?;
            let db = cairn_node::db::connect(&cli.conn).await?;
            use cairn_node::terminal_service::run as svc;
            svc::stamp_at_startup(svc::stamp_still_ours(&db).await)?;
            // Then the login can claim requests and the key is the node's own (final review F4).
            let origin = cairn_node::terminal_service::startup::check(&db, &sk).await?;
            if gateway_listen.is_some() {
                cairn_node::terminal_service::startup::check_gateway(&db).await?;
            }
            drop(db);
            eprintln!(
                "terminal service running (it exits with status 75 when the node's schema \
                 changes: run it under a supervisor that restarts it)"
            );
            if let Err(e) = svc::run(&cli.conn, &sk, &origin, gateway_listen).await {
                if let Some(changed) = e.downcast_ref::<svc::StampChanged>() {
                    eprintln!(
                        "the node's schema changed ({changed}); exiting so the supervisor \
                         restarts this service with the new build"
                    );
                    std::process::exit(svc::SCHEMA_CHANGED_EXIT);
                }
                return Err(e);
            }
        }
        Cmd::Status { passphrase } => {
            let db = cairn_node::db::connect(&cli.conn).await?;
            let st = cairn_node::identity::status(&db, &cli.key).await?;
            println!("node_id       {}", st.node_id_hex);
            if !st.initialized {
                println!(
                    "              (not provisioned — run `cairn-node init` to enroll this node)"
                );
            }
            println!("peers_active  {}", st.peers_active);
            println!("peers_revoked {}", st.peers_revoked);
            println!("keystore_ok   {}", st.keystore_ok);
            if !st.keystore_ok {
                println!("              (cannot author: keystore unreadable)");
            }
            println!("key_at_rest   {}", st.key_at_rest);
            // ADR-0066: custody is now its own key with its own lifecycle, so `status`
            // reports it separately from the signing key — and reports BOTH halves, the
            // file and the registration, because each half failing alone is a DIFFERENT
            // silent disaster and they are not interchangeable.
            //
            // The registered PUBLIC HALF, not merely "is a row there": a file that parses
            // but holds a DIFFERENT key used to render exactly like a healthy node. See
            // `CustodyRegistration`.
            let unwrap_path = cairn_node::keystore::unwrap_key_path_for(&cli.key);
            let registered: Option<Vec<u8>> = db
                .query_opt("SELECT unwrap_pub FROM node_unwrap_key", &[])
                .await?
                .map(|row| row.get::<_, Vec<u8>>(0));
            let unwrap_state = cairn_node::keystore::key_at_rest_state(&unwrap_path);
            let registration = classify_custody_registration(
                &unwrap_path,
                registered.as_deref(),
                passphrase.as_deref(),
            );
            println!(
                "unwrap_key    {}",
                unwrap_key_status_line(&unwrap_state, &registration, &unwrap_path)
            );
            println!("runtime_role  {}", st.runtime_role);
            if st.db_floor_enforced {
                println!("db_floor      ENFORCED (connected role cannot raw-INSERT node_event)");
            } else {
                println!(
                    "db_floor      BYPASSABLE — '{}' can raw-INSERT node_event; \
                     run runtime as the cairn_node role to enforce the gate",
                    st.runtime_role
                );
            }
            println!("dr_escrow     {}", st.dr_escrow);
            println!("recovery_esc  {}", st.recovery_escrow);
            println!("last_backup   {}", st.last_backup);
            println!("local_state   {}", st.local_state);
            println!("clock         {}", st.clock_health);
            println!("pin_node      {}", st.pin_node);
            println!("pin_clinical  {}", st.pin_clinical);
            if let Some(old) = &st.supersedes {
                println!("supersedes    {old}");
            }
        }
        Cmd::Backup { to, passphrase } => {
            // Captures BOTH event planes (#500 slice 2c) — `node_event` and, since Task 9,
            // `event_log` with its per-record custody — onto one append-only CAIRNB3 medium.
            // Any role with the ordinary runtime grants works: `SELECT ON node_event` plus
            // `EXECUTE ON cairn_clinical_page` (db/051), no signing key and no validated door.
            // Health is recorded only after the medium re-reads and re-assesses (see
            // backup_to), so it never over-claims.
            let db = cairn_node::db::connect(&cli.conn).await?;
            let now_unix = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let health_path = cairn_node::backup::health_path_for(&cli.key);

            // Load the signing key NON-INTERACTIVELY (flag/env passphrase, or a plaintext key)
            // so this capture's segments can carry a signed attestation (tamper-evident, and
            // the only thing that lets the medium identify its own node on restore). We never
            // PROMPT here: an unattended/cron backup must not block on a tty, and an unsigned
            // capture is a declared limitation of the format — never a reason to fail the
            // backup (§1.2: the operator's one nightly act must stay one). A wrong/absent
            // secret yields no key, but the load ERROR is kept: the UNSIGNED warning below
            // names it, because "set the passphrase" is the remedy for only one of the
            // causes (#502 item 4, `unsigned_capture_cause`).
            let key_secret: Option<Zeroizing<String>> = passphrase
                .clone()
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    std::env::var("CAIRN_KEY_PASSPHRASE")
                        .ok()
                        .filter(|s| !s.is_empty())
                })
                .map(Zeroizing::new);
            let (signing, key_load_err) = match cairn_node::keystore::load(
                &cli.key,
                key_secret.as_deref().map(|s| s.as_str()),
            ) {
                Ok(sk) => (Some((hex::encode(sk.verifying_key().to_bytes()), sk)), None),
                Err(e) => (None, Some(e)),
            };
            let marker_key = signing.as_ref().map(|(kid, sk)| (sk, kid.as_str()));

            let report =
                cairn_node::backup::backup_to(&db, &to, &health_path, now_unix, marker_key).await?;
            // WHICH FILE IS CURRENT. Said BEFORE the counts, because when it fires it is the
            // most important line on the screen: a CAIRNB3 segment cannot be appended to a
            // CAIRNB1/CAIRNB2 container, so the first backup after this build starts a NEW
            // medium in place of the legacy one. It is safe (the first capture of a fresh
            // medium sweeps both planes from the beginning, so the successor is a superset),
            // but an operator with rotated copies has to know which artifact is which.
            if let cairn_node::backup::MediumOrigin::SucceededLegacy = report.origin {
                println!(
                    "NOTE: {} held an older-revision (CAIRNB1/CAIRNB2) medium and has been \
                     REPLACED by a new append-only CAIRNB3 medium (a CAIRNB3 segment cannot \
                     be appended to a legacy container). Nothing was lost: this first capture \
                     swept both planes from the beginning, so the new file holds everything \
                     the old one did AND the clinical record it could never carry. That is \
                     checked, not assumed — a legacy medium naming another node, or one \
                     holding more federation events than this capture found, is REFUSED with \
                     the old file left untouched rather than replaced. Archived copies stay \
                     usable either way; `restore` and `verify-backup` read both revisions.",
                    to.display()
                );
            }
            // PER PLANE, never as one total. A single scope-free count is exactly how #500
            // stayed invisible for months while every surface reported it truly, so the line
            // that an operator reads every night names what it is counting.
            println!(
                "backed up {} node event(s) + {} clinical event(s) on the medium \
                 (+{} / +{} appended this run, {} bytes) to {}",
                report.node_events,
                report.clinical_events,
                report.node_appended,
                report.clinical_appended,
                report.medium_bytes,
                to.display()
            );
            // HOLES BELOW THE WATERMARK (#557). A NOTE, not a WARNING: on a federating node
            // most are burned seqs, not lost events (#549 tells them apart) — but unsaid, the
            // count line above reads as "complete", which is #500's shape.
            if report.node_unfilled_gaps + report.clinical_unfilled_gaps > 0 {
                println!(
                    "NOTE: the medium is missing {} node / {} clinical seq range(s) below its \
                     newest record. On a node that syncs, most are sequence numbers burned \
                     by duplicate deliveries, not lost events; each backup re-checks up to \
                     {} of them per plane against the database (the newest every time, the \
                     rest a random share) and captures any that turn up.",
                    report.node_unfilled_gaps,
                    report.clinical_unfilled_gaps,
                    cairn_node::capture::MAX_GAP_PROBES_PER_CAPTURE
                );
            }
            // A REPAIR changes the file's size without appending anything, so a nightly run
            // can legitimately print `+0 / +0` beside a medium that shrank. Unexplained, that
            // reads as corruption; explained, it is the interrupted-append recovery working.
            if report.repaired_torn_tail {
                println!(
                    "NOTE: the medium's last section was TORN (a previous backup was \
                     interrupted mid-append). It has been cut back to the last complete, \
                     verified section before this run appended — which is why the file size \
                     may have changed even if nothing was appended above. Nothing verified \
                     was lost: the watermark never advanced past the torn section, so its \
                     records were re-captured by this run if they are still in the database."
                );
            }
            // A medium that would restore nothing is not an error (a genuinely new node must
            // be able to write its first one — #502 item 2), but reporting plain success over
            // it is a green light on an empty file whose only other refusal comes at the
            // disaster. `verify-backup` already bails on this; `backup` must at least say it.
            if report.carries_nothing {
                eprintln!(
                    "WARNING: this medium carries NO records in any plane — it is internally \
                     consistent and it would restore NOTHING. If this node really is new, \
                     there is nothing to back up yet and this is expected; otherwise the \
                     database this backup read is not the one holding your records. \
                     `verify-backup` will refuse this medium (#502 item 2)."
                );
            }
            // How well does this medium identify its own node? A SIGNED capture is UNFORGEABLE
            // (the private key never leaves the node) and each segment is bound to its
            // contents, plane, position and predecessor; on a sole-enroll medium that is fully
            // tamper-evident, and on a federated medium restore asks for confirmation (a
            // converged peer's medium could be spliced — see crate::medium /
            // restore::Provenance). Store any medium with care.
            match report.marker {
                cairn_node::backup::WrittenMarker::Signed => {
                    println!("self-marker  SIGNED (unforgeable; identity confirmed on restore)")
                }
                // Operator-error-safe but not tamper-evident — the same standing this
                // wording has always described, and it holds on CAIRNB3 only because
                // `self_marker_source` falls back to the untrusted plaintext segment id when
                // no attestation can supply one (#550). Without that fallback this line would
                // be an over-claim: restore would have had nothing at all to check against.
                cairn_node::backup::WrittenMarker::Unsigned => eprintln!(
                    "WARNING: this capture was UNSIGNED — no segment on this medium carries an \
                     attestation, so the medium names this node only in untrusted plaintext: \
                     operator-error-safe (restore still refuses a --superseded-node naming a \
                     different node here) but NOT tamper-evident. The backup itself is \
                     complete and every event still verifies individually. {}. One signed \
                     segment is enough to identify the medium unforgeably. Note that a \
                     capture over an unchanged log appends nothing at \
                     all (by design), so a re-run alone will not sign this medium. Store and \
                     handle this medium with extra care.",
                    unsigned_capture_cause(key_load_err.as_ref(), &cli.key)
                ),
                cairn_node::backup::WrittenMarker::None => {
                    println!("self-marker  none (node not yet enrolled — nothing to attest)")
                }
            }
            println!("backup health recorded at {}", health_path.display());
            // ADR-0026 slice D: co-locate the sealed local-state export beside the medium,
            // IF the local-state escrow exists. Degrades honestly (warn, never fail the
            // event backup) when the escrow is absent — the events are the load-bearing copy.
            //
            // THREE-WAY, not two (#502 item 3, review finding I4). `std::fs::read(..).ok()
            // .and_then(|b| parse_sidecar(&b).ok())` used to collapse unreadable / corrupt /
            // absent into one branch that asserted "absent" and named
            // `establish-local-state-key` — a remedy that REFUSES while the file exists. Since
            // ADR-0066 that costs more than an empty export: the sealed export is the only
            // vehicle carrying this node's custody KEY off the machine, so a node with a
            // bit-rotted `.lsk` backs up nightly, passes `verify-backup`, and never lets its
            // custody key leave.
            let sidecar = cairn_node::localstate::lsk_sidecar_path_for(&cli.key);
            match read_escrow_sidecar(&sidecar) {
                EscrowRead::Ready(wraps) => {
                    // The sealed export is OPTIONAL — the event medium + health are ALREADY
                    // written (the load-bearing copy). So ANY failure here (a passphrase an
                    // unattended/cron run cannot supply, a wrong passphrase, an I/O error)
                    // degrades honestly: warn and carry on, exactly like the absent-escrow
                    // branch below. It must NEVER abort an already-complete event backup with a
                    // non-zero exit — that would page an operator over a backup that succeeded.
                    // WHICH warning depends on where it failed (`ExportFailure`, #559): only
                    // a failure to seal may say "skipped … set the passphrase".
                    // `&cli.key` too: the unwrap secret the export must carry lives in that
                    // key's `<key>.unwrap` sibling, not in the database (ADR-0066).
                    match seal_and_write_local_state_export(&db, &wraps, passphrase, &to, &cli.key)
                        .await
                    {
                        Ok(export_path) => {
                            println!("local-state exported to {}", export_path.display())
                        }
                        Err(failure) => eprintln!("{}", export_failure_warning(&failure)),
                    }
                }
                // PRESENT but unusable. Deliberately worded so it can never be mistaken for
                // the absent case below: the diagnosis differs, and so does the remedy —
                // `establish-local-state-key` refuses while the file is there, so the operator
                // has to move it aside FIRST or they will bounce between two refusals.
                EscrowRead::Unusable(why) => eprintln!(
                    "WARNING: the local-state escrow at {} {why}. This is NOT 'no escrow': no \
                     sealed export was written, so this node's custody key (ADR-0066) did not \
                     leave the machine and a restore from this medium would recover events \
                     only.\n\
                     \x20        `cairn-node establish-local-state-key` REFUSES while that \
                     file exists — move it aside first, run it, then re-run `backup`. Exports \
                     already written stay recoverable under the OLD recovery code (every \
                     CAIRNL1 container carries its own wraps); only future ones use the new.",
                    sidecar.display()
                ),
                EscrowRead::Absent => eprintln!(
                    "WARNING: no local-state escrow ({} absent) — backed up events only; \
                     run `cairn-node establish-local-state-key` to enable the sealed export",
                    sidecar.display()
                ),
            }
        }
        Cmd::VerifyBackup { from } => {
            // Offline, no DB, no key material: read the medium and check every signature. A
            // tampered/bit-rotted event fails the SAME check that catches a hostile peer. (The
            // one thing read from beside `--key` is its plaintext `backup-status.json` sidecar;
            // see the variant's help.)
            //
            // Reads via `parse_any` + `node_plane_events` (Erratum E2, #500 slice 2c): once
            // `backup` starts writing CAIRNB3, this command must keep reading it rather than
            // refuse a perfectly good medium as "not a backup medium" — the exact regression
            // this task exists to prevent. The federation-plane COUNT (`federation-plane events
            // OK: N/N`) stays scoped to the NODE (federation) plane; see `node_plane_events`'s
            // doc. The clinical line printed after it is `clinical_verdict`'s.
            //
            // THE CLINICAL PLANE IS ASKED ABOUT EXPLICITLY (#567). Since #554 slice 2d `restore`
            // applies both planes, so a green here that described only the federation plane
            // said nothing about the half a solo clinic depends on. After the federation line
            // below, `clinical_verdict` prints what the clinical half of a restore would bring
            // back, and fails `backup SHORT` ONLY ON EVIDENCE — this node's own sidecar
            // describes this path and records a newer clinical seq, or more clinical records,
            // than the medium holds (maintainer decision, 2026-09-13; the record-count axis from
            // PR #588's final review, 2026-09-14). Three things it deliberately does NOT do:
            //   - warn about records past the last verified chain link. Such a medium is not
            //     sound, so `refuse_unsound_medium` below has already failed it; `cairn-medium`'s
            //     `a_medium_that_gates_records_out_is_never_sound` pins why, and says to wire
            //     `untrusted_clinical_notice` here if that ever stops holding;
            //   - report holes in the `source_seq` run — burned IDENTITY values make them routine
            //     on a federating node (#549);
            //   - say whether the clinical segments were captured WITHOUT a signing key. ADR-0068
            //     routes that residual here: an unsigned medium is the weaker artifact, whose
            //     omissions nothing on the medium can reveal (#590).
            //
            // INTEGRITY is a different question and is NOT so scoped — `refuse_unsound_medium`
            // below runs `medium::assess`, which verifies every record on the medium, clinical
            // included, and a corrupt clinical record bails this command. That is deliberate
            // (final review, Important 2) and it is the stricter direction: what is narrow is
            // what this command CLAIMS, not what it checks.
            let bytes = std::fs::read(&from)
                .with_context(|| format!("reading backup medium {}", from.display()))?;
            let image = cairn_node::medium::parse_any(&bytes)?;
            // The parsed image owns copies of everything it needs, so the raw file is dead
            // weight from here on. Dropping it saves ONE medium-sized allocation — it does not
            // make this arm cheap: the node-plane events and the clinical accounting below each
            // clone their plane, and `assess` clones record bytes while it verifies, so the peak
            // is still roughly three mediums. On a cron path a Pi/Android node legitimately
            // runs, one fewer is still worth having (#552).
            drop(bytes);
            // #500 slice 2c review, Important 1: a torn CAIRNB3 tail must fail this check
            // exactly as a truncated CAIRNB1/B2 frame already does (`parse_container` bails
            // with `Damaged` at parse time). Checked BEFORE any "OK" can be printed — a
            // nightly backup killed mid-append must never read back as sound.
            if let Some(why) = cairn_node::backup::torn_tail_notice(&image, &from) {
                anyhow::bail!(
                    "backup TORN: {why} Run `backup` again to close the gap (if this was an \
                     interrupted append, that recaptures exactly what is missing — see \
                     above for how to tell), or locate a different, complete copy of this \
                     medium. (`restore`, unlike this cron health check, does NOT refuse a \
                     torn medium — it recovers the intact prefix loudly rather than \
                     refusing outright, since restoring what verifies is never worse than \
                     refusing all of it; this command's job is different: saying plainly \
                     that this is not yet a complete backup.)"
                );
            }
            // THE COMPOSED VERDICT (#500 slice 2c final review, Important 2). Everything
            // below this point is a NARROWER predicate: `verify_events` checks the federation
            // plane's signatures and nothing else — not the chain, not the clinical plane's
            // records, not a spliced or reordered segment. This command was computing
            // `assess()` anyway (inside `clinical_watermark_of`, further down) and throwing
            // the verdict away, so a medium `backup` REFUSED to append to could still print
            // `federation-plane events OK` here and exit 0. `cairn-medium`'s `health` module
            // exists to make exactly that impossible: it is the entry point precisely so that
            // nobody concludes a whole-medium all-clear from a fragment.
            //
            // WHY HERE, between the torn-tail notice and everything else. The torn-tail check
            // stays first because a tear is not un-soundness — it has its own, milder remedy
            // ("run `backup` again"), and `sound()` folds a torn tail in with tampering, so
            // running this first would answer a mild, actionable situation with the wrong
            // advice. Everything AFTER this line either prints an all-clear or reasons about
            // coverage, and neither is meaningful over a medium that is not sound — so this
            // is the last point at which a refusal is still cheap and unambiguous. The
            // export/coverage checks keep their existing position below, unchanged.
            cairn_node::backup::refuse_unsound_medium(
                &image,
                &format!("backup UNSOUND: the medium {}", from.display()),
                "Nothing on this medium can be trusted as a complete backup, whatever the \
                 per-plane counts below would have said. Locate another copy; if this node \
                 still holds the events, run `backup --to` a NEW path to write a complete \
                 medium. Keep this file for diagnosis.",
            )?;
            let events = cairn_node::backup::node_plane_events(&image)?;
            let counts = cairn_node::backup::plane_counts(&image);
            let report = cairn_node::backup::verify_events(&events);
            if !report.all_intact() {
                // Non-zero exit (bail) so a cron/health check detects a bad backup.
                anyhow::bail!(
                    "backup FAILED self-verification: {}/{} federation-plane event(s) \
                     intact, first bad at index {:?}",
                    report.intact,
                    report.total,
                    report.first_bad
                );
            }
            // #502 item 2, the same false all-clear one case over: `all_intact()` is
            // VACUOUSLY true at 0/0, so `backup` against a fresh un-`init`ed database wrote a
            // medium and this command reported `backup OK: 0/0` over an artifact that restores
            // nothing — a green cron check on an empty file, whose only other refusal is in
            // `restore`, i.e. at the disaster, after the disk is gone.
            //
            // Checked HERE and not in `all_intact()` deliberately: `backup_to`'s
            // verify-before-write calls the same predicate, and a node that genuinely holds no
            // events yet must still be able to write its first medium. "Is this medium
            // internally consistent" and "is this medium worth anything" are different
            // questions, and only the second belongs to the health check.
            if report.total == 0 {
                // #500 slice 2c review, Important 3: a CAIRNB3 medium can hold zero
                // federation events and STILL carry clinical content — "there is nothing to
                // back up yet" would be false for it, so it does not share the truly-empty
                // message. Kept as a composed list rather than a bare `if` so a second kind
                // of content, should one ever be added, joins the same sentence instead of
                // being misreported as if it held only the first checked.
                //
                // The unknown-plane half of this message is gone, not forgotten: since the
                // composed-verdict check above, a medium carrying an unrecognised plane has
                // already been refused with the "upgrade this node" remedy, so a branch here
                // could only ever be dead code claiming to handle a case it never sees.
                let mut other_content = Vec::new();
                if counts.clinical > 0 {
                    other_content.push(format!("{} clinical event(s)", counts.clinical));
                }
                if !other_content.is_empty() {
                    anyhow::bail!(
                        "backup INCOMPLETE: {} carries zero federation-plane events but \
                         {}. This is NOT the '#502 item 2: nothing to back up yet' case — \
                         the medium holds content, but restore cannot establish a \
                         federation identity from it (no genesis to resolve self \
                         against), so it is unusable as a backup as it stands.",
                        from.display(),
                        other_content.join(" and ")
                    );
                }
                anyhow::bail!(
                    "backup EMPTY: {} carries zero federation-plane events and nothing in \
                     any other plane either. It is internally consistent — which is why \
                     the integrity check passes — and it would restore nothing at all. A \
                     medium written from a database with no federation events is not a \
                     backup (#502 item 2); if this node really is new, there is nothing to \
                     back up yet.",
                    from.display()
                );
            }
            // "events verified" is now stated as exactly that, not as "backup OK" — because
            // the events are only half of what a restore needs since ADR-0066, and the older
            // wording was an affirmative all-clear over a medium whose custody key may never
            // have left the machine (review finding I5). "federation-plane" is named
            // explicitly (#500 slice 2c): on a CAIRNB3 medium this count no longer describes
            // everything the file holds, and an unqualified "events OK" would be exactly the
            // kind of honest-surface-over-a-dishonest-composite this programme keeps finding.
            println!(
                "federation-plane events OK: {}/{} verified",
                report.intact, report.total
            );
            // #567 — the clinical plane. The sidecar is read ONCE, here, and shared with the
            // kit verdict further down. Checked BEFORE the export: over a short medium the
            // export looks AHEAD and `kit_verdict` would call the kit restorable, so the
            // shortfall is the more fundamental finding and its remedy comes first.
            let health_path = cairn_node::backup::health_path_for(&cli.key);
            // #559 item 2. A sidecar that is THERE and cannot be read is not "no sidecar".
            // Read as `None` it switched `backup SHORT` off for want of evidence, and then
            // either fell through to `ExportMissing` ("no export has EVER recorded coverage",
            // with a remedy that refuses) or, over an empty clinical plane, exited 0. So it
            // is refused here, by path, before either verdict below can speak for it.
            let health = match cairn_node::backup::read_health_classified(&health_path) {
                cairn_node::backup::HealthRead::Present(health) => Some(health),
                cairn_node::backup::HealthRead::Absent => None,
                cairn_node::backup::HealthRead::Unreadable(why) => anyhow::bail!(
                    "backup COVERAGE-UNKNOWN: the backup health at {} {why}. This is NOT 'no \
                     backup has run': that file is this node's only record of what its last \
                     backup held and what its export covered, so without it this command \
                     cannot say whether {} is short or its export current. Remedy: fix what \
                     the error above names (permissions, a failing disk) and re-run. If the \
                     file itself is damaged, run `backup --to` this medium with \
                     CAIRN_KEY_PASSPHRASE set (or --passphrase): `backup` rewrites that file \
                     whole, with its export-coverage figure starting again from nothing, \
                     and that run's export records a fresh one if it carries this node's \
                     custody key and its coverage settles. Then run `verify-backup` again.",
                    health_path.display(),
                    from.display()
                ),
            };
            let clinical_plane = cairn_node::backup::clinical_plane_accounting(&image)?;
            let clinical = cairn_node::backup::clinical_verdict::clinical_plane_verdict(
                &cairn_node::backup::clinical_verdict::ClinicalPlaneFacts {
                    accounting: &clinical_plane,
                    // The RAW count `plane_counts` already took above — the same arithmetic
                    // `backup` recorded as the sidecar's `clinical_events`, so the two compare
                    // directly. Reused rather than recounted, so the INCOMPLETE message above
                    // and this comparison can never disagree about what the medium holds.
                    medium_clinical_records: counts.clinical,
                    legacy: matches!(image, cairn_node::medium::MediumImage::Legacy(_)),
                    evidence: cairn_node::backup::clinical_verdict::last_backup_evidence_for(
                        health.as_ref(),
                        &from,
                    ),
                },
            );
            println!("{}", clinical.summary);
            if let Some(advisory) = &clinical.advisory {
                eprintln!("{advisory}");
            }
            if let Some(refusal) = clinical.refusal {
                anyhow::bail!("{refusal}");
            }
            // A WARNING about unrecognised planes used to sit here (#500 slice 2c review,
            // Important 4). It has moved UP, into `refuse_unsound_medium`'s first arm, and
            // became a refusal — because it is now unreachable from here: an unknown plane
            // is a chain fault, so `assess()` cannot call such a medium sound and the check
            // above returns first. The remedy it carried is unchanged and travels with it
            // ("upgrade this node", never "damaged"/"fetch another copy"); what changed is
            // the exit code, and deliberately: a cron health check that exits 0 over a
            // medium it cannot fully read is the same composite untruth this programme keeps
            // finding, one surface over.
            let (line, fatal) = export_verdict_line(&classify_export_beside_medium(&from), &from);
            println!("{line}");
            if fatal {
                anyhow::bail!(
                    "backup INCOMPLETE: the federation-plane events verified, but the \
                     local-state export beside this medium is unusable — see the line above"
                );
            }
            // #500 slice 2c Task 12: framing alone never said whether a present, readable
            // export actually COVERS what is on the medium TODAY. A well-framed export
            // sealed weeks ago beside a medium backed up every night since prints "sealed
            // export present" forever under the check above — that is the realistic
            // disaster this task exists to make visible (tonight's medium beside a
            // weeks-old export), so it is now checked explicitly, in addition to framing,
            // never instead of it. `kit_verdict` is a pure function (`backup.rs`) precisely
            // so this decision needed no medium, no database and no CLI to unit-test.
            //
            // `medium_seq` is read straight off the bytes `--from` already named above (the
            // medium's own newest clinical seq) — never off a sidecar that could describe a
            // DIFFERENT backup run than the file actually under test. `export_seq` has no
            // other honest source: the export is SEALED, so what it covers can only be read
            // from the plaintext `backup-status.json` `backup` itself writes beside the
            // signing key. This command uses `cli.key` only for that: its PATH locates the
            // sidecar, which is read once, above, and shared with the clinical-plane check —
            // never any cryptographic material, which is exactly what the variant's help says
            // ("reads no key MATERIAL").
            //
            // ONE verdict, ONE match, below — every non-`Restorable` outcome (including the
            // path-mismatch case fix round 1 adds next) shares the same exit-code policy,
            // rather than an early `bail!` for one case and a `match` for the rest.
            let medium_seq = cairn_node::backup::clinical_watermark_of(&image);
            let verdict = match &health {
                // #500 slice 2c Task 12 fix round 1, Important 1 — REFINED in fix round 2
                // (new Important finding). `backup-status.json` is NODE-GLOBAL (one file
                // beside the signing key), but `export_covers_seq` is a claim about ONE
                // specific export — the most recent successful one, for whichever medium
                // THAT run targeted. A two-drive rotation (or any cron pointed at a fresh
                // path) can leave a sidecar whose coverage figure describes a DIFFERENT
                // medium than the one `--from` names. That is not "unknown" the way an
                // absent sidecar is — it POSITIVELY describes something else — so
                // `kit_verdict` (which knows only two seq numbers, never paths) must not
                // even be consulted here: the caller builds `CoverageUnknown` directly,
                // before comparing anything.
                //
                // `medium_seq.is_some()` is ADDITIONALLY required, and the ordering here
                // looks arbitrary without this note: without it, a medium with a federation
                // genesis but NO clinical events yet (reachable — the earlier `report.total
                // == 0` bail is scoped to the FEDERATION plane only) would fail as
                // `CoverageUnknown` merely because the node-global sidecar happens to name
                // another path, even though this medium has NOTHING for an export to cover.
                // That directly contradicts `kit_verdict`'s own policy (a genuinely-empty
                // medium is `Restorable`, never flagged — see its doc) and is pure alarm
                // fatigue on an early/rotating deployment. The guard can never introduce a
                // false GREEN by requiring `medium_seq.is_some()`: a medium with nothing
                // clinical on it has nothing an export could fail to cover, whichever
                // sidecar happens to be sitting beside the signing key.
                Some(h)
                    if medium_seq.is_some()
                        && !cairn_node::backup::health_describes_medium(&h.medium_path, &from) =>
                {
                    cairn_node::backup::KitVerdict::CoverageUnknown(format!(
                        "the backup health at {} describes a DIFFERENT medium ({}) than the \
                         one named by --from ({}) — this can happen on a rotation between \
                         multiple media/drives sharing one signing key. This command cannot \
                         establish whether THIS kit's export is current, so it refuses \
                         rather than risk reading a coverage figure that belongs to a \
                         different artifact. Remedy: verify this kit on the node right after \
                         IT most recently wrote `backup --to` this exact medium, or run \
                         `backup --to` this medium with a passphrase now so a matching, \
                         current export is sealed beside it.",
                        health_path.display(),
                        h.medium_path,
                        from.display()
                    ))
                }
                _ => cairn_node::backup::kit_verdict(
                    medium_seq,
                    health.and_then(|h| h.export_covers_seq),
                ),
            };
            // RESIDUAL, filed as #551 rather than fixed here: even with matching paths, the
            // coverage figure still lives in a NODE-global file rather than in the kit
            // itself, so a medium copied to a different machine carries no self-describing
            // coverage at all (this command then falls back to `ExportMissing`/`Restorable`
            // on `export_seq = None`, which is honest but uninformative). Giving the kit a
            // self-describing coverage figure — a plaintext field in the `CAIRNL1` framing,
            // or a plaintext sibling — is a format decision tracked by #551.
            match verdict {
                cairn_node::backup::KitVerdict::Restorable => {}
                // Behind, not absent: an export exists and has worked before — the fix is
                // simply to run it again. Deliberately a DIFFERENT remedy from
                // `ExportMissing`'s below (the #502 lesson): telling an operator to
                // re-establish an escrow that already works would be wrong advice here.
                cairn_node::backup::KitVerdict::ExportStale {
                    medium_seq,
                    export_seq,
                } => {
                    // `export_seq` is a plain `i64` (final review, I14): it used to be an
                    // `Option` that `kit_verdict` could never set to `None`, and the dead
                    // arm here printed the literal words "none (unexpected)" to an operator.
                    // The type now says what the constructor always guaranteed.
                    let last_covered = export_seq;
                    anyhow::bail!(
                        "backup STALE: the medium holds clinical events up to seq \
                         {medium_seq}, but the local-state export beside it last covered \
                         seq {last_covered} — any sealed body written since restores as \
                         ciphertext unless its medium-borne DEK opens it (ADR-0066). The \
                         escrow already works and does NOT need re-establishing. Remedy: \
                         run `backup` again with CAIRN_KEY_PASSPHRASE set (or --passphrase) \
                         so a fresh export catches up."
                    );
                }
                cairn_node::backup::KitVerdict::ExportMissing(why) => {
                    anyhow::bail!("backup INCOMPLETE: {why}");
                }
                cairn_node::backup::KitVerdict::CoverageUnknown(why) => {
                    anyhow::bail!("backup COVERAGE-UNKNOWN: {why}");
                }
            }
        }
        Cmd::Restore {
            from,
            superseded_node,
            passphrase,
            old_recovery_code_file,
            insecure_plaintext,
        } => {
            // 0. PRE-FLIGHT, before a single byte is minted or written. Both checks below
            //    have to live here rather than beside the code they protect, because by the
            //    time that code runs `finalize_identity` has fenced the restore door closed
            //    (it writes `local_node`, and restore refuses to run into an enrolled
            //    database) — there is no free second attempt to notice a problem on.
            let unwrap_path = cairn_node::keystore::unwrap_key_path_for(&cli.key);
            refuse_restore_beside_a_live_unwrap_key(&unwrap_path)?;
            //    #502 item 1. An export that is ABSENT is a legitimate, supported outcome
            //    (restore from events alone). One that is PRESENT BUT UNREADABLE may be this
            //    node's entire custody key behind a permissions error, an I/O error or a
            //    vanished mount — so it stops the restore HERE, while stopping still costs
            //    nothing, instead of warning about it after the door has shut.
            let export_path = cairn_node::localstate::localstate_path_for(&from);
            let export_bytes = match read_optional_sibling(&export_path) {
                SiblingRead::Absent => None,
                SiblingRead::Present(bytes) => Some(bytes),
                SiblingRead::Unreadable(e) => anyhow::bail!(
                    "a local-state export exists at {} but could not be read ({e}) — refusing \
                     to restore. This is NOT the same as 'no export was written': that file \
                     may hold this node's only custody key, and a restore that skipped it \
                     would finish, fence the door closed, and leave every sealed clinical \
                     body permanently unopenable. Fix the read error (permissions? a mount \
                     that went away?) and run restore again. If you are certain no export \
                     was ever written there, move the file aside.",
                    export_path.display()
                ),
            };
            //    #572 / ADR-0069. A supplied recovery code is read HERE, in the pre-flight, for
            //    exactly the reason the two checks above live here: by the time the unseal
            //    actually runs, `finalize_identity` has fenced the restore door closed and
            //    there is no free second attempt. A drill script pointed at a path that does
            //    not exist should cost nothing — before this, the equivalent mistake cost an
            //    identity and a database.
            let supplied_code = match &old_recovery_code_file {
                Some(path) => Some(cairn_node::restore::recovery_code::read_recovery_code_file(
                    path,
                )?),
                None => None,
            };
            //    #611. With a parseable export present and no code file, the unseal will have to
            //    ASK — and whether anyone can answer is known now, for free. Asked late, an
            //    unanswerable prompt did not stop the run: it went on to mint an identity and
            //    fence the database, with a raw errno (`Device not configured (os error 6)`) for
            //    its only explanation. An export that does not PARSE is left alone: it degrades
            //    before any prompt (see `apply_local_state_export`), so nothing needs asking.
            let export_will_prompt = export_bytes
                .as_deref()
                .is_some_and(|b| cairn_node::localstate::parse_container(b).is_ok());
            if export_will_prompt
                && supplied_code.is_none()
                && !cairn_node::restore::recovery_code::a_terminal_can_answer()
            {
                anyhow::bail!(
                    "{}",
                    cairn_node::restore::recovery_code::no_terminal_refusal(&export_path)
                );
            }
            //    A supplied code with NO export beside the medium is inert. Warn rather than
            //    fail: nothing is wrong with such a restore, and refusing one would break the
            //    legitimate case of a drill script pointed at a federation-only medium. But a
            //    green run that silently exercised none of the custody path it exists to
            //    exercise is worse than a red one, so say so.
            if supplied_code.is_some() && export_bytes.is_none() {
                eprintln!(
                    "WARNING: --old-recovery-code-file was given, but no local-state export \
                     sits beside {}. Nothing will be unsealed and NO CUSTODY WILL BE \
                     INHERITED, so any sealed clinical body this medium carries will stay \
                     unopenable. If this is a drill, it is not exercising the path you think \
                     it is.",
                    from.display()
                );
            }

            // 1. Read + verify the medium offline (no DB needed yet). Bail on tamper.
            //
            // Reads via `parse_any` + `node_plane_events` (Erratum E2, #500 slice 2c): once
            // `backup` starts writing CAIRNB3, a `restore` still on the legacy parser would
            // refuse an operator's only copy at the exact moment they need it. THIS read is
            // the NODE (federation) plane only. The clinical plane is read separately at step
            // 7 below, through `clinical_plane_accounting` — a sibling reader, never a
            // widening of this one, so a federation record's fate never depends on a clinical
            // segment's chain (`node_plane_events`'s doc has the full reasoning).
            let bytes = std::fs::read(&from)
                .with_context(|| format!("reading backup medium {}", from.display()))?;
            let image = cairn_node::medium::parse_any(&bytes)?;
            let events = cairn_node::backup::node_plane_events(&image)?;
            // #500 slice 2c review round 2 — CONTROLLER RULING, deliberately NOT the same
            // as `verify-backup`'s: a torn tail must not refuse `restore`. `parse_any`'s V3
            // arm already discards the torn remnant from `MediumV3::segments` (only
            // COMPLETE sections are kept — see `truncated_tail`'s doc), so `events` above
            // already IS the intact, fully-verified prefix. Refusing outright would turn a
            // recoverable partial loss into TOTAL loss at exactly the moment — a disaster —
            // when "run backup again on the dead source node" is usually impossible, and
            // "use a different complete copy" may not exist either: this project ranks
            // data loss as the most catastrophic outcome after falsification, so the
            // DEFAULT here recovers the prefix. No confirmation dialog (principle 3
            // rejects those as a safety mechanism) — a loud warning with honest counts
            // instead. `verify-backup`, the cron health check whose job IS to say "this is
            // not a complete backup", keeps refusing.
            //
            // Round 3 correction, principle 4: proceeding does NOT rest on "at most one
            // increment is missing" — `torn_tail_notice`'s doc explains why that claim is
            // an overclaim (a torn tail is equally consistent with a truncated COPY, where
            // far more could be missing). The real justification needs no such certainty:
            // a torn tail can only ever cost what comes AFTER the intact prefix, never
            // what is IN it, so restoring the prefix is strictly better than refusing
            // outright regardless of how much is actually missing. Kept in ONE variable so
            // the end-of-run summary can repeat it (below) rather than only the WARNING an
            // operator reading just the tail of a long restore might miss.
            let torn_notice = cairn_node::backup::torn_tail_notice(&image, &from);
            if let Some(why) = &torn_notice {
                eprintln!(
                    "WARNING: this medium was TORN. {why}\n\
                     Restoring the {} complete, verified federation event(s) below anyway: \
                     whatever the true extent of the loss, restoring the intact prefix is \
                     never worse than refusing it outright, which would cost all of it.",
                    events.len()
                );
            }
            // `resolve_dead_node`/`apply_medium` below both take a `Container` — CAIRNB2's
            // shape (a self-marker plus an event list). A CAIRNB3 medium has no
            // container-level marker at all (that concept is CAIRNB2-only and frozen; see
            // `cairn_medium`'s crate docs) — its analogue is the per-SEGMENT attestation.
            // `backup::self_marker_source` derives the equivalent marker for either revision
            // AND how it was derived (see its doc for the full #53 cross-check reasoning);
            // pinned end-to-end by `v3_medium_self_marker_still_rejects_a_named_peer` in
            // `tests/restore.rs`, which calls this SAME function rather than replicating its
            // logic. The SOURCE is needed one screen down: on a CAIRNB3 medium both an
            // unforgeable attested id and an untrusted plaintext one arrive in the same
            // `SelfMarker::Unsigned` variant, so `Provenance` alone cannot tell an operator
            // which of the two they have.
            let derived = cairn_node::backup::self_marker_source(&image);
            let marker_source = derived.as_ref().map(|(_, source)| *source);
            let container = cairn_node::medium::Container {
                self_marker: derived.map(|(marker, _)| marker),
                events,
            };
            let report = cairn_node::backup::verify_events(&container.events);
            if !report.all_intact() {
                anyhow::bail!(
                    "refusing to restore a medium whose federation-plane events fail \
                     self-verification: {}/{} intact, first bad at index {:?}",
                    report.intact,
                    report.total,
                    report.first_bad
                );
            }
            // 2. Resolve this node's OWN genesis on the medium (the dead node to supersede),
            //    from the medium's container-level self-marker — the events alone cannot say
            //    which enroll is self (set-union convergence; issue #53). A SIGNED marker on a
            //    sole-enroll medium is authoritative + tamper-evident; on a federated/converged
            //    (multi-enroll) medium it resolves self but carries a residual peer-medium splice
            //    risk (confirm below); UNSIGNED / no marker is flagged for confirmation too. An
            //    explicit --superseded-node is validated against the marker and rejected
            //    fail-closed if it names a peer or an off-medium id.
            let dead =
                cairn_node::restore::resolve_dead_node(&container, superseded_node.as_deref())?;
            use cairn_node::restore::Provenance;
            match dead.provenance {
                Provenance::Signed =>
                    println!("self-identity confirmed by a signed self-marker (tamper-evident)"),
                Provenance::SignedFederated => eprintln!(
                    "WARNING: this is a FEDERATED medium (carries peers' genesis too). The signed \
                     self-marker resolves self, but a converged peer's medium holds a byte-identical \
                     event set, so a peer's genuine marker could be spliced here — the signature \
                     alone cannot rule that out. Confirm the restored node's name/address printed \
                     below match THIS node before relying on it."),
                // SPLIT BY DERIVATION, not by variant. `self_marker_for` wraps a CAIRNB3
                // medium's ATTESTED id in `SelfMarker::Unsigned` for a wire-shape reason
                // (see its doc), so `resolve_dead_node` reports `Provenance::Unsigned` for a
                // fully tamper-evident medium. Printing the unsigned warning there is a false
                // statement to a human at the exact moment they decide whether to trust a
                // restore — under-claiming, but still false.
                Provenance::Unsigned
                    if marker_source == Some(cairn_node::backup::MarkerSource::V3Attested) =>
                {
                    println!(
                        "self-identity confirmed by a signed SEGMENT ATTESTATION \
                         (tamper-evident): the node id came from a verified attestation bound \
                         to a genesis on this same medium and signed by the same key, which \
                         no one without this node's private key could produce."
                    );
                    // The CAIRNB2 `SignedFederated` caveat, stated unconditionally rather
                    // than gated on an enroll count this arm does not have — and honestly
                    // scoped: `cairn-medium`'s crate docs record that the converged-peer
                    // splice is NARROWER on CAIRNB3 (segment commitments bind per-record
                    // `source_seq`, which converged peers do not share) but is not proven
                    // impossible.
                    eprintln!(
                        "NOTE: if this medium carries more than one node's genesis, confirm \
                         the name/address printed below match THIS node. A converged peer's \
                         medium is a narrower risk on CAIRNB3 than on CAIRNB2, not a ruled-out \
                         one."
                    );
                }
                Provenance::Unsigned => eprintln!(
                    "WARNING: this medium's self-marker is UNSIGNED (not tamper-evident) — {}. \
                     It still pins self and still refuses a --superseded-node naming a \
                     different node on this medium, but anyone who could write the file could \
                     have written the id. Confirm the restored node's name/address printed \
                     below match THIS node before relying on it.",
                    match marker_source {
                        Some(cairn_node::backup::MarkerSource::V3Plaintext) =>
                            "this medium's capture was unsigned, so the id is the untrusted \
                             plaintext one each segment names itself with",
                        _ => "a CAIRNB1/CAIRNB2 medium written without the node's signing key",
                    }
                ),
                Provenance::NoMarker => eprintln!(
                    "WARNING: this medium carries NO usable self-marker. Either a \
                     legacy CAIRNB1 or pre-enrollment CAIRNB2 backup (no marker was ever \
                     written), \
                     or a CAIRNB3 medium whose chain could not attest an id (no signed \
                     segment binds to a genesis also on the medium — e.g. an entirely \
                     unsigned capture); restore DOES consult per-segment \
                     self-identification for CAIRNB3 (#500), this is what it found when \
                     that came up empty. Self identity was taken from --superseded-node / \
                     a sole enroll — UNCHECKED against any cross-reference — so confirm \
                     the name/address below match THIS node."),
            }
            let (name, address) =
                cairn_node::restore::old_genesis_meta(&container.events, &dead.node_id_hex)
                    .ok_or_else(|| {
                        anyhow::anyhow!(
                        "internal: resolved dead node {} has no enroll on the medium (unreachable)",
                        dead.node_id_hex
                    )
                    })?;

            // 3. Connect to the FRESH db and load the schema (DDL: owner privileges, like init).
            let mut db = cairn_node::db::connect_and_load_schema(&cli.conn).await?;
            if cairn_node::identity::load_local_opt(&db).await?.is_some() {
                anyhow::bail!(
                    "target database already has an enrolled node; restore is only into a \
                     fresh, un-enrolled database (the restore door is fenced closed otherwise)"
                );
            }

            // 4. Mint the NEW key (the old signing key was never backed up).
            //
            // The two freshly-minted secrets are kept alive past this block (`new_secrets`)
            // because the inherited unwrap key is re-sealed under THEM in step 6 — ADR-0066
            // decision 4's whole point is that the operator carries one passphrase and one
            // recovery code forward from this ceremony, never the dead disk's. `None` is the
            // `--insecure-plaintext` case, where neither secret exists at all.
            let (sk, kid, new_secrets) = if insecure_plaintext {
                eprintln!(
                    "WARNING: --insecure-plaintext: new key written UNSEALED (test use only)"
                );
                let (sk, kid) = cairn_node::keystore::generate_plaintext(&cli.key)?;
                (sk, kid, None)
            } else {
                let op = resolve_passphrase(passphrase)?;
                let code = Zeroizing::new(cairn_node::seal::generate_recovery_code());
                // Show the recovery code BEFORE the key is persisted — same rationale as
                // `init`: a crash between persist and print would seal the disaster-recovery
                // node under a code no human ever saw, silently destroying the new escrow.
                // Printing first means the worst case is a shown code for an unwritten key
                // (restore simply re-runs), never a permanently sealed, unrecoverable node.
                print_recovery_code(&code);
                // #572 / ADR-0069. A restore can now run with no human at the terminal, and
                // the code just printed is the only off-node way to recover this node's key.
                //
                // Keyed on the STREAM rather than on which flags were passed, because that is
                // the honest question — and because the exposure is OLDER AND WIDER than the
                // flag this slice adds: a medium with no local-state export sibling never
                // reaches the recovery-code prompt at all, so a sealed restore of one has
                // always been able to run unattended and print a code into a log. That is why
                // #527/#562's triage note ("no cron-run command reaches print_recovery_code")
                // is CORRECTED by ADR-0069 rather than broken by it.
                //
                // This REPORTS the exposure. It does not prevent it, and the wording must
                // never suggest otherwise — the real fix is tracked separately.
                if !std::io::stderr().is_terminal() {
                    eprintln!(
                        "{}",
                        cairn_node::restore::recovery_code::minted_code_exposure_warning()
                    );
                }
                let (sk, kid) = cairn_node::keystore::generate_sealed(&cli.key, &op, &code)?;
                // The restored node gets its OWN day-one local-state escrow under its NEW
                // secrets (ADR-0026 slice D) — the old `.lsk` was on the dead disk.
                // `overwrite=true`: the key was just minted; replace any stale sidecar.
                establish_local_state_escrow(&cli.key, &op, &code, true)?;
                (sk, kid, Some((op, code)))
            };

            // 5. Apply the FEDERATION plane through the self-trusting door (db still
            //    un-enrolled).
            let applied = cairn_node::restore::apply_medium(&db, &container.events).await?;

            // 6. ADR-0026 slice D + ADR-0066 decision 4: apply the local-state export, if
            // one sits beside the medium. Applying it INSTALLS the dead node's independent
            // unwrap secret into this node's keystore — re-sealed under the NEW secrets
            // minted in step 4 — and registers its public half, so the restored node's
            // custody IS the dead node's custody. It must ADOPT rather than mint:
            // `node_unwrap_key` is a singleton whose registrar refuses a differing key, so a
            // minted key here could never be corrected. Since #554 slice 2d it also INSTALLS
            // the carried actor registry, because every clinical apply door resolves its
            // author through `actor_current`.
            //
            // The ceremony itself lives in `apply_local_state_export`; read its doc for why
            // its `Result` is captured here rather than propagated with `?`.
            //
            // ⇒ THE ORDER OF STEPS 5–8 IS LOAD-BEARING, and it changed in #554 slice 2d
            // (design §3). It reads: apply the node plane → install custody + the registry →
            // apply the CLINICAL plane → `finalize_identity` LAST.
            //
            //   * Custody before the clinical apply, because `apply_remote_event` wraps each
            //     event's DEK to the REGISTERED public half. This block used to run AFTER
            //     `finalize_identity`, correct only while no clinical event was applied here,
            //     and its own comment said so and named this slice.
            //   * The registry before the clinical apply, for a different reason: without it
            //     the door refuses this node's own history with "signer … is not an enrolled,
            //     non-revoked actor" — the zero-patients outcome in a different costume.
            //   * `finalize_identity` LAST, so the WHOLE restore runs inside the un-enrolled
            //     fence. A clinical apply that fails catastrophically then leaves a database
            //     with no genesis written — still legitimately restorable, from the same
            //     medium, into the same database. Under the minimal reordering (finalize
            //     where it was, clinical after it) the same failure leaves a node already
            //     identity-minted and already fenced, whose only recovery is a fresh
            //     database. That is only true because `restore_actor_registry` is set-shaped
            //     and RESUMABLE — a door refusing on "any registry row present" would turn
            //     away the very re-run this ordering exists to enable.
            //
            // Two preconditions, verified rather than assumed, and PINNED by
            // `tests/restore_ceremony_order.rs` so a future migration cannot break them
            // silently: `cairn_register_unwrap_key` (db/037) never reads `local_node`, and
            // `db/020_apply_remote_event.sql` contains zero `local_node` references.
            //
            // The failure is held across the summary block rather than propagated, because
            // the node is by then substantially restored and a local-state failure must not
            // cost the operator the `new node` / `supersedes` / `re-peer with …` lines —
            // those are their next step. So: report it, finish telling them what happened,
            // and THEN exit non-zero.
            let mut local_state_failure: Option<anyhow::Error> = None;
            if let Some(bytes) = export_bytes {
                match apply_local_state_export(
                    &db,
                    &bytes,
                    &export_path,
                    &unwrap_path,
                    supplied_code.as_ref(),
                    new_secrets.as_ref(),
                )
                .await
                {
                    Ok(Some(report)) => {
                        println!("local-state restored from {}", export_path.display());
                        match report.unwrap_key_installed() {
                            Some(path) => println!(
                                "custody inherited: unwrap key installed at {} and registered \
                                 ({} episode DEK(s) carried)",
                                path.display(),
                                report.episode_deks_carried()
                            ),
                            // Not a footnote: with no `node_unwrap_key` row this node cannot
                            // even AUTHOR a sealed body — `submit_event` raises, and its error
                            // text sends the operator to `establish-unwrap-key`, which is
                            // exactly the trap the shared warning names.
                            //
                            // The cause names the LIVE possibility first (review finding M5).
                            // "Does it predate ADR-0066?" was the only cause offered, but on a
                            // current node the likelier one is this branch's own backup-side
                            // degradation: `seal_and_write_local_state_export` warns and
                            // exports the custody rows WITHOUT a key when `<key>.unwrap`
                            // cannot be loaded. An operator sent looking for an ancient node
                            // would never find the recent backup run that actually did this.
                            None => warn_no_custody_key_installed(
                                &format!(
                                    "the local-state export at {} carries custody rows but NO \
                                     unwrap key. Either the `backup` that wrote it could not \
                                     load the old node's `<key>.unwrap` (it warns and exports \
                                     the rows anyway — check that node's backup log), or the \
                                     export predates ADR-0066.",
                                    export_path.display()
                                ),
                                "If the old node or its keystore still exists anywhere, fix \
                                 the unwrap key there, run `backup` again, and restore from \
                                 THAT medium into a fresh database.",
                            ),
                        }
                        // The actor registry, which since #554 slice 2d is INSTALLED rather
                        // than merely carried. Both numbers, never one: they differ on a
                        // RESUMED restore, where the export carries the whole registry and
                        // this run inserts only the remainder. "N carried" alone hides that a
                        // resume happened; "0 restored" alone reads as data loss.
                        if report.actor_registry_carried() > 0 {
                            println!(
                                "{}",
                                cairn_node::localstate::actor_registry_line(
                                    report.actor_registry_restored(),
                                    report.actor_registry_carried()
                                )
                            );
                            // THE AEAD CAVEAT, printed rather than left in a design doc.
                            // These rows are the ONE part of a restore that is not
                            // verify-on-apply: the clinical events around them are each
                            // individually signature-verified by the apply door, and the
                            // registry is not — it is authenticated by the export
                            // container's AEAD and nothing else. Accepted deliberately
                            // (ADR-0067) because whoever holds the export AND its passphrase
                            // already controls this node completely. Said out loud because a
                            // limitation living only in a design doc is one nobody finds.
                            println!(
                                "note: those registry rows were authenticated by the export \
                                 container's seal alone, NOT by a per-row signature — the \
                                 one part of a restore that is not verify-on-apply. Anyone \
                                 who could produce a valid export could have written them."
                            );
                        }
                        // The custody rows the export carries are still not inserted HERE,
                        // and that is a placement decision rather than a gap: the clinical
                        // apply below unwraps each record's DEK and hands the PLAINTEXT to
                        // the door, which re-wraps it. Piping the export's already-wrapped
                        // copy in would double-wrap it. The count is reported because the
                        // export is the fallback carrier when a medium's copy is missing.
                        if report.episode_deks_carried() > 0 {
                            println!(
                                "note: the export also carries {} custody row(s); the \
                                 clinical restore below uses the medium's own copy, which is \
                                 co-fresh with the events it opens",
                                report.episode_deks_carried()
                            );
                        }
                    }
                    // An honest degradation the helper already reported to the operator.
                    Ok(None) => {}
                    Err(e) => {
                        eprintln!("ERROR: the local-state export could not be applied: {e:#}");
                        eprintln!(
                            "       The node itself IS restored (details below), but it did \
                             NOT inherit the dead node's custody key."
                        );
                        local_state_failure = Some(e);
                    }
                }
            }

            // 7. THE CLINICAL PLANE (#554 slice 2d) — the half a solo clinic's survival
            //    depends on. Custody and the registry are installed above; identity is minted
            //    below. See the ordering note at step 6 for why those three positions are
            //    load-bearing rather than incidental.
            //
            //    The unwrap secret is read back from the keystore the step above just wrote,
            //    rather than threaded out of `apply_local_state_export`: the file is the
            //    authority on what this node's custody actually is, and reading it proves the
            //    install genuinely landed before a single DEK is opened against it.
            //    ⚠️ READ THE FILE, NOT THE FAILURE. An earlier version gated this on
            //    `local_state_failure` being `None`, which was wrong in a way that produced a
            //    confidently WRONG diagnosis: `apply_local_state` installs and registers the
            //    custody key FIRST and installs the actor registry SECOND, so a
            //    registry-only failure leaves a perfectly good key on disk while the error is
            //    set — and every record would then be penned as "no key installed", with a
            //    remedy that sends the operator after custody they already have. The keystore
            //    file is the authority on what this node's custody actually is; ask it.
            //    ⚠️ ABSENT AND UNREADABLE ARE DIFFERENT ANSWERS. An `.ok()` here collapsed
            //    them, and the warning printed below then told an operator whose export had
            //    applied perfectly that no custody key was installed — sending them after
            //    something they already have while the fault that ate the file went unnamed
            //    (#502 items 1 and 3, one command over).
            let restore_secret = match cairn_node::keystore::load_unwrap_secret(
                &unwrap_path,
                new_secrets.as_ref().map(|(op, _)| op.as_str()),
            ) {
                Ok(secret) => Some(secret),
                Err(e) => {
                    if let Some(notice) = unreadable_custody_notice(&e, &unwrap_path) {
                        eprintln!("{notice}");
                    }
                    None
                }
            };
            //    The registry is a SEPARATE precondition with a separate failure, and it is
            //    NOT asked here: `apply_clinical_plane` asks the database itself (whether this
            //    run put the rows there, a previous interrupted one did, or they were never
            //    carried) and reports its answer as `skipped_no_registry`. One query, one
            //    answer — a second copy here once let the WARNING and the admission decision
            //    read the same fact twice, and its failure reached the operator undiagnosed
            //    (#617).

            // The accounting, not just the records: `restore` reports BOTH how many records
            // this medium could not be trusted for AND how many were merely duplicates, and
            // conflating them is a false tampering diagnosis (PR #566 review, important 1).
            let clinical_plane = cairn_node::backup::clinical_plane_accounting(&image)?;
            let clinical_records = &clinical_plane.records;
            let counts = cairn_node::backup::plane_counts(&image);
            //    THE SILENT-DROP WARNING (#554 review finding 1). The reader stops at
            //    `verified_through`, which is right, but a mid-file chain break is not a torn
            //    tail — nothing else in this command mentions it, and the summary below counts
            //    against the medium's FULL clinical total. With the break in segment 0 that
            //    reads "0 applied … of N on the medium" at exit 0: #500's own signature.
            let untrusted_notice = cairn_node::backup::untrusted_clinical_notice(&clinical_plane);
            if let Some(notice) = &untrusted_notice {
                eprintln!("{notice}");
            }
            let clinical = if clinical_records.is_empty() {
                Default::default()
            } else {
                cairn_node::restore::clinical::apply_clinical_plane(
                    &db,
                    clinical_records,
                    restore_secret.as_ref(),
                )
                .await
                .map_err(|e| name_leftover_unwrap_key(e, &unwrap_path))?
            };
            //    And a re-capture that straddled a custody change leaves two DIFFERENT
            //    records at one position. The derivation leaves those visible for a caller to
            //    name; the serving path refuses such a page, and this path — where refusing
            //    would lose data — says so instead of passing over them in silence.
            //    AFTER the apply, never before (#597): it used to print first and claim "All of
            //    them were applied", while the door was about to refuse a substituted body.
            //    Skipped when no record was offered at all — the registry WARNING below says
            //    that, and the next restore from this same medium prints this notice then.
            if !clinical.skipped_no_registry {
                if let Some(notice) =
                    cairn_node::backup::straddled_duplicate_notice(clinical_records)
                {
                    eprintln!("{notice}");
                }
            }
            //    TWO preconditions, TWO remedies, and they are not the same remedy — which is
            //    the whole of #554 review finding 4. Custody alone can be recovered later: the
            //    bytes and the key are both held in the pen, so a `requeue` genuinely completes
            //    the restore. The REGISTRY cannot: `finalize_identity` runs a few lines below
            //    and writes `local_node`, which closes `restore_actor_registry`'s first fence
            //    permanently, so nothing after this point can ever install it. Printing the
            //    custody remedy for a missing registry is a false promise made to someone
            //    mid-disaster. Both are printed BEFORE `finalize_identity`, while they are true.
            if clinical.skipped_no_registry {
                eprintln!(
                    "WARNING: this node has NO actor registry, so not one clinical record was \
                     offered to the apply door — each would have been refused as authored by \
                     an unenrolled signer. The registry rides the local-state export beside \
                     the medium.\n\
                     \x20   `cairn-sync requeue` will NOT fix this: `finalize_identity` runs at \
                     the end of this restore and permanently closes the registry door. Recover \
                     the export and RESTORE AGAIN, from this same medium, into a \
                     FRESHLY CREATED database. A second superseding identity is auditable and \
                     expected."
                );
            } else if !clinical_records.is_empty() && restore_secret.is_none() {
                eprintln!(
                    "WARNING: no custody key is installed, so every clinical record that \
                     carries one was PENNED rather than admitted — with its key kept beside it. \
                     Recover the local-state export and run `cairn-sync requeue --key <this \
                     node's key>` to complete the restore without redoing it."
                );
            }

            // 8. Mint the NEW identity — LAST, so everything above ran inside the un-enrolled
            //    fence and a failure there left a database that is still restorable.
            let outcome = cairn_node::restore::finalize_identity(
                &mut db,
                &sk,
                &kid,
                &name,
                &address,
                &dead.node_id_hex,
            )
            .await?;

            println!("restored {applied} event(s) from {}", from.display());
            // #500 slice 2c review round 3: repeat the tear here, not only in the early
            // WARNING above — an operator reading just the tail of a long restore's output
            // must still see that this medium was incomplete, not a clean summary that
            // reads as if nothing was wrong.
            if torn_notice.is_some() {
                println!(
                    "NOTE: this medium was TORN (see the WARNING above) — only the \
                     {applied} intact, verified event(s) counted above were restored. If \
                     the source node is still reachable, compare its \
                     `backup-status.json` before assuming nothing more is missing."
                );
            }
            // Honesty about scope (#500 slice 2c): a CAIRNB3 medium can carry clinical
            // records — and, from a newer Cairn, records under a plane this build cannot
            // even name — that `restore` deliberately did not touch (`node_plane_events`'s
            // doc). Without this, "restored N event(s)" reads as "everything the medium
            // held", which is exactly the kind of true-but-incomplete line this whole
            // programme keeps finding — say what was left behind, not just what was moved.
            // THE CLINICAL SCOPE (#554 slice 2d). Three distinct outcomes, each named
            // separately, because "restored" covering all three is exactly the
            // true-in-part sentence this whole programme keeps finding.
            if counts.clinical > 0 {
                // The block's wording and conditions live in one pure, unit-tested function
                // (#599) — including the §6.2 disk-cost note, which no binary-level test can
                // reach without a pen past the sync quota (10 000 records or 64 MiB).
                for line in cairn_node::restore::clinical::restore_summary_lines(
                    &clinical,
                    counts.clinical,
                    clinical_plane.gated_out,
                ) {
                    println!("{line}");
                }
            } else if matches!(image, cairn_node::medium::MediumImage::Legacy(_)) {
                // A LEGACY medium, named rather than reported as a silent zero. Same bytes
                // recovered either way; the difference is whether a solo clinic reads
                // "restored" and believes it has its charts back.
                println!(
                    "note: this is a CAIRNB1/CAIRNB2 medium — it predates the clinical plane \
                     and carries no patient data at all. The federation plane was restored, \
                     and there are no clinical events ON THIS MEDIUM to restore. If this node \
                     held charts, they are NOT on this medium: find a newer capture."
                );
            } else {
                // A CAIRNB3 medium with an EMPTY clinical plane fell through both arms and
                // said nothing at all (PR #566 review) — the restore printed "restored N
                // event(s)" and not one word about patients. That is reachable exactly when
                // the clinical capture failed, was scoped out, or wrote an empty segment:
                // the states most likely to accompany a bad backup, and #500's own signature.
                println!(
                    "note: this CAIRNB3 medium carries NO clinical records. The federation \
                     plane was restored. If this node held charts, they are NOT on this \
                     medium — check the capture that wrote it and find a medium that has them."
                );
            }
            // #500 slice 2c review, Important 4: mirror the clinical note for a plane this
            // build cannot even name (a newer Cairn's) — never let it sit invisibly inside
            // an otherwise-successful restore summary.
            if counts.unknown > 0 {
                println!(
                    "note: this CAIRNB3 medium also carries {} record(s) in a plane this \
                     build does not recognise — upgrade this node; those records were NOT \
                     restored either",
                    counts.unknown
                );
            }
            // Always echo the adopted identity (name/address) so any self-mis-identification is
            // visible to the operator, whatever the marker provenance — paper-parity.
            println!("restored identity '{name}' ({address})");
            println!("new node {}", outcome.new_node_id_hex);
            println!("supersedes {}", outcome.superseded_node_id_hex);
            println!(
                "re-peer with `cairn-node pair-offer` / `pair-accept` (trust resets on restore)"
            );
            // Only NOW may the process report anything but success: the operator has been
            // told what happened and what to do next, and the `new node` / `supersedes` /
            // `re-peer with …` lines above are their next step — they must never be lost to
            // an early exit.
            //
            // TWO verdicts, and the ORDER between them is the contract (#594, ADR-0071):
            //
            //   1. FAILED (exit 1) — the ceremony was BLOCKED: the recovery code could not be
            //      READ at all (a terminal that failed mid-read — NO terminal is refused in the
            //      pre-flight since #611), the bundle could not be DECODED, or recovered
            //      key material could not be INSTALLED. ⚠️ NOT a wrong code and NOT a corrupt
            //      export — `apply_local_state_export` returns `Ok(None)` for those, and they
            //      land on 3 (or on 0, if the medium carried no clinical records to leave
            //      behind — #613). Scripts must see this as a failure, and it OUTRANKS
            //      INCOMPLETE: such a run also pens every sealed record, so checking the
            //      verdict first would report a blocked ceremony as a completed-but-partial
            //      one and send the operator to `requeue` instead of to their recovery code.
            //   2. INCOMPLETE (exit 3) — the restore did everything it safely could and
            //      records the medium carried are still not usable in this node's log.
            //
            // ⚠️ This ORDER is the only precedence there is. The OTHER exit-1 paths — a
            // database fault, a clinical apply that dies — are a `?` far above here and never
            // reach either verdict; they also lose the summary these lines exist to protect,
            // which is #616 and not a property anyone chose.
            if let Some(e) = local_state_failure {
                return Err(e);
            }
            // The whole of the second verdict, delegated to one pure rule so that "what counts
            // as incomplete" is readable in one screen and falsifiable without a database
            // (`restore::completeness`, and `tests/restore_exit_vocabulary.rs` over it). Each
            // field is read from the variable that already drove this run's own notices, so
            // the status can never disagree with the text above it.
            let unrestored = cairn_node::restore::completeness::Unrestored {
                // The gated-out count, NOT the medium's clinical total and NOT a subtraction:
                // `gated_out` is what the reader stopped short of at `verified_through`, and the
                // comment on `untrusted_clinical_notice`'s first body line (in the BODY, not the
                // rustdoc — a reader who opens the docs will not find it) explains why
                // `on_medium - trusted` is wrong here: it folds in the re-capture duplicates
                // `plane_records` collapses, which are expected data, not a fault. Reading the SAME field that notice reads
                // is what makes the status and the warning one cause: the notice is `Some`
                // exactly when this is non-zero, so they cannot disagree.
                past_chain_break: clinical_plane.gated_out,
                unknown_plane: counts.unknown,
                torn_tail: torn_notice.is_some(),
                penned: clinical.penned(),
                no_registry: clinical.skipped_no_registry,
            };
            if let Some(notice) = unrestored.notice() {
                eprintln!("{notice}");
                // `process::exit` skips destructors, so stdout is flushed by hand — the same
                // idiom, for the same reason, as `cairn-sync`'s requeue arm. An `Err` will not
                // do here: `main`'s `Termination` reports every one of them as exit 1, which is
                // precisely the conflation this verdict exists to end.
                use std::io::Write as _;
                std::io::stdout().flush()?;
                std::process::exit(cairn_node::restore::completeness::EXIT_INCOMPLETE);
            }
        }
        Cmd::Serve { listen } => {
            use cairn_node::sync;
            let sk = load_signing_key(&cli.key, false)?; // unattended: never prompt, fail fast
            let db = cairn_node::db::connect(&cli.conn).await?;
            let trust = sync::trust_store_from_db(&db).await?;
            let (addr, serve_cfg) = sync::bind_serve(listen, &cli.conn, &sk, trust).await?;
            eprintln!("serving node_event sync on {addr}");
            sync::serve(serve_cfg).await?;
        }
        Cmd::Run {
            listen,
            peer,
            interval_secs,
        } => {
            use cairn_node::sync;
            let sk = load_signing_key(&cli.key, false)?; // unattended: never prompt, fail fast
            sync::run(listen, peer, &cli.conn, &sk, interval_secs).await?;
        }
        Cmd::Quarantine => {
            // Read-only inspection: no signing key needed.
            let db = cairn_node::db::connect(&cli.conn).await?;
            let rows = cairn_node::sync::list_node_quarantine(&db).await?;
            if rows.is_empty() {
                println!("no quarantined node_events");
            } else {
                for r in &rows {
                    println!("{r}");
                }
            }
        }
        Cmd::AckQuarantine { digest } => {
            let db = cairn_node::db::connect(&cli.conn).await?;
            let n = cairn_node::sync::ack_node_quarantine(&db, &digest).await?;
            if n == 0 {
                anyhow::bail!(
                    "no quarantined node_event has digest {digest} \
                     (list them with `cairn-node quarantine`)"
                );
            }
            println!("acked node_event {digest} ({n} row) — it no longer pins the floor or fails the pull");
        }
        Cmd::ApplyAutoCandidates {
            passphrase,
            insecure_plaintext,
        } => {
            // Owner connection (needs enroll_actor for the per-epoch matcher actor).
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            // Fail fast (legibly) if the DB predates the db/018 identity floor.
            let has_floor: bool = db
                .query_one("SELECT to_regclass('public.patient_link') IS NOT NULL", &[])
                .await?
                .get(0);
            if !has_floor {
                anyhow::bail!(
                    "this database predates db/018 (no patient_link) — run `cairn-node init` \
                     to load the identity floor"
                );
            }
            // The matcher keystore lives beside the node key. Seal the per-epoch matcher
            // keys under the SAME policy as the node key: sealed by default (passphrase from
            // --passphrase / CAIRN_KEY_PASSPHRASE / interactive prompt), plaintext ONLY on an
            // explicit --insecure-plaintext. Reading the secret from the env var alone would
            // silently write plaintext matcher keys beside a node key sealed via --passphrase
            // or a prompt — a silent at-rest downgrade for keys that author identity links.
            let keystore_dir = cli
                .key
                .parent()
                .unwrap_or_else(|| std::path::Path::new("."))
                .join("matcher-keys");
            let secret: Option<Zeroizing<String>> = if insecure_plaintext {
                None
            } else {
                Some(resolve_passphrase(passphrase)?)
            };
            let node_origin = cairn_node::identity::load_local(&db).await?.node_id_hex;
            let s = cairn_node::auto_apply::apply_auto_candidates(
                &mut db,
                &keystore_dir,
                secret.as_ref().map(|z| z.as_str()),
                &node_origin,
            )
            .await?;
            println!(
                "auto-apply: applied {}  vetoed->review {}  disputed->review {}  \
                 human-judged (left pending) {}  awaiting re-check (left pending) {}  \
                 skipped {}  errored {}  outcome unknown {}  not attempted {}{}",
                s.applied,
                s.vetoed_to_review,
                s.disputed_to_review,
                s.human_judged,
                s.awaiting_recheck,
                s.skipped,
                s.errored,
                usize::from(s.outcome_unknown.is_some()),
                s.not_attempted,
                if s.connection_lost {
                    "  (connection lost)"
                } else {
                    ""
                }
            );
            // Non-zero exit when anything errored, an outcome is unknown, or the connection failed
            // and the run stopped, so none can pass as a healthy quiet run in a cron/pipeline (the
            // summary line is still printed above). The two stops' lines say a re-run is safe
            // (#823).
            if let Some(verdict) = cairn_node::auto_apply::run_verdict(&s) {
                anyhow::bail!("{verdict}");
            }
        }
        Cmd::RegisterJohnDoe {
            class,
            site,
            basis,
            synthetic,
        } => {
            // Fail cheap, before any key I/O or DB round trip — the same discipline
            // `patient-register` applies to `--birth-date`, and the SAME function the
            // orchestrator below calls internally, so the CLI edge and the library call
            // cannot drift into different opinions of "stated". Without it, `--basis ""`
            // unsealed a key, opened a connection, minted a patient UUID and burned three
            // HLC ticks before the db/045 floor refused the first submit.
            cairn_node::john_doe::validate_basis(&basis)?;
            let sk = load_signing_key(&cli.key, true)?; // interactive: may prompt to unseal
            let kid = hex::encode(sk.verifying_key().to_bytes());
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            // The callsign's site defaults to this node's id; its date comes from the node's
            // own DB clock (no date dependency — the DB is the integration substrate).
            let site = site.unwrap_or_else(|| id.node_id_hex.clone());
            let date: String = db.query_one("SELECT current_date::text", &[]).await?.get(0);
            // The node's key must ALREADY be an enrolled actor to author these events.
            // This does not enrol it — nothing on a write path does, since #654. `init`
            // provisions; `cairn-node enroll-device-actor` is the remedy the refusal names.
            cairn_node::actor_enrolment::require_device_actor(&db, &kid).await?;
            // Two named functions, never one with a flag passed through: see
            // `register_synthetic_john_doe_returning_event` for why.
            let recorded = if synthetic {
                cairn_node::john_doe::register_synthetic_john_doe_returning_event(
                    &mut db,
                    &sk,
                    &kid,
                    &id.node_id_hex,
                    &class,
                    &site,
                    &date,
                    &basis,
                )
                .await?
            } else {
                cairn_node::john_doe::register_john_doe_returning_event(
                    &mut db,
                    &sk,
                    &kid,
                    &id.node_id_hex,
                    &class,
                    &site,
                    &date,
                    &basis,
                )
                .await?
            };
            let (pid, call, ordinal) = recorded.value;
            let lines = if synthetic {
                cairn_node::john_doe::registered_synthetic_john_doe_lines
            } else {
                cairn_node::john_doe::registered_john_doe_lines
            };
            println!("{}", lines(pid, recorded.event_id, &call));
            // NOT `?`: the chart is committed; a failed display read must not read as a
            // failed registration, or the retry mints a second chart (#817 review).
            match ordinal {
                Ok(n) => println!("local ref: John Doe #{n} (this node)"),
                Err(e) => eprintln!(
                    "local ref unavailable — the chart above IS registered, do not register \
                     again: {}",
                    cairn_node::db_diagnosis::operator_chain(&e)
                ),
            }
        }
        Cmd::PatientSearch {
            name,
            birth_date,
            identifiers,
        } => {
            // Malformed input is refused before any I/O — same discipline as EnrollHuman's
            // pre-mint check: fail cheaply before spending a round trip on a query we'd have
            // to explain was built from a silently-mangled identifier.
            let identifiers = parse_identifier_pairs(&identifiers)?;
            let query =
                cairn_patient_search::SearchQuery::new(&name, birth_date.as_deref(), &identifiers);
            let db = cairn_node::db::connect(&cli.conn).await?;
            // The John-Doe precedent: today's date comes from the node's own DB clock, never
            // the operator's wall clock, so the offline-first age math the shared crate does
            // is anchored the same way everywhere it runs.
            let today: String = db.query_one("SELECT current_date::text", &[]).await?.get(0);
            let list = cairn_node::patient::search::search_patients(&db, &query, &today).await?;
            print_candidates(&list);
        }
        Cmd::PatientRegister {
            name,
            birth_date,
            identifiers,
            confirm_new,
            synthetic,
            author,
        } => {
            let identifiers = parse_identifier_pairs(&identifiers)?;
            // Fail cheap, before any I/O (same discipline as `parse_identifier_pairs` above,
            // review round 1 #350 Important 1): a malformed `--birth-date` must never reach
            // the search/write path only to be discovered deep inside `register_patient`'s
            // own transaction. Reuses the EXACT function `register_patient` calls internally
            // — one function, so the CLI edge and the library call can never silently drift
            // into two different opinions of "a valid shape".
            if let Some(bd) = birth_date.as_deref() {
                cairn_node::patient::register::dob_precision(bd)?;
            }
            let query =
                cairn_patient_search::SearchQuery::new(&name, birth_date.as_deref(), &identifiers);
            // Fail cheap on "nothing to search on" too — the same pre-I/O discipline as the
            // two checks above, and the `validate_basis` fix on `register-john-doe`. Without
            // this, a bare `patient-register` unseals the key, enrolls the actor and ticks an
            // HLC before the db/045 floor refuses the term-less search inside the
            // transaction. `is_empty` is the already-tested pure rule the search
            // short-circuit and the floor both key off; this only moves the refusal to the
            // cheapest point. (A STANDARD registration with no searchable terms cannot
            // exist — that is what `register-john-doe` is for.)
            if query.is_empty() {
                anyhow::bail!(
                    "nothing to search on — a standard registration must record the search \
                     that preceded it (§5.8), so provide at least one of --name, \
                     --birth-date, or --identifier (an unidentified patient is \
                     `register-john-doe`)"
                );
            }

            let sk = load_signing_key(&cli.key, true)?; // interactive: may prompt to unseal
            let kid = hex::encode(sk.verifying_key().to_bytes());
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            let today: String = db.query_one("SELECT current_date::text", &[]).await?.get(0);
            // The node's key must ALREADY be an enrolled actor to author this event. This
            // does not enrol it — nothing on a write path does, since #654 — and the refusal
            // names `cairn-node enroll-device-actor`. Mirrors RegisterJohnDoe.
            cairn_node::actor_enrolment::require_device_actor(&db, &kid).await?;
            // Before the search, so a wrong key is refused before candidates are printed.
            let registrar = resolve_author(&db, &author).await?;

            // THE SEARCH RUNS HERE, immediately before the write, over THIS process's own DB
            // connection — never a result an operator retyped from an earlier `patient-search`
            // run. `register_patient` (below) attests exactly this `list`, so what gets signed
            // into the permanent record is provably the search a human actually saw on THIS
            // screen a moment ago, not a claim about a search that may never have happened.
            let list = cairn_node::patient::search::search_patients(&db, &query, &today).await?;
            print_candidates(&list);

            if !list.people.is_empty() && !confirm_new {
                // STOP HERE. This is NOT a confirmation dialog — principle 3 explicitly
                // forbids those as a safety mechanism, because a dialog habituates a busy
                // clerk to click through without reading. This is instead the PAPER
                // affordance: a clerk working a physical card index sees the existing cards
                // before they can pull a fresh blank one — the index itself is the barrier,
                // not a prompt asking "are you sure?". Exiting non-zero with the candidates
                // already printed above reproduces that same physical fact for a CLI: nothing
                // is registered, and the only way past is the explicit `--confirm-new` a
                // clerk types after having looked. If a future change turns this into an
                // auto-proceed-past-candidates default, it quietly deletes the funnel this
                // whole task exists to build — please don't "simplify" it away.
                anyhow::bail!(
                    "{} candidate(s) already on file for this search (printed above) — \
                     re-run with --confirm-new to register a new chart anyway, or use one of \
                     the patient_ids shown instead",
                    list.charts().count()
                );
            }

            // The raw typed name — NOT `query.name_tokens` (`SearchQuery` retains only
            // normalised search tokens, never the raw string; see
            // `patient::register`'s module doc, "signature problem", for why). Passed through
            // unconditionally: the orchestrator itself treats a blank/empty string the same
            // as `None` (principle 4 — an empty `--name` default must never assert an
            // empty-string name), so no pre-filtering is needed here.
            // Two named functions and no shared `bool` argument: see
            // `register_synthetic_patient_returning_event` for why the mark is not a flag here.
            use cairn_node::patient::register as reg;
            let registrar = author_params(&registrar);
            if synthetic {
                let recorded = reg::register_synthetic_patient_returning_event_by(
                    &mut db,
                    &sk,
                    &kid,
                    &id.node_id_hex,
                    registrar.as_ref(),
                    Some(name.as_str()),
                    &query,
                    &list,
                )
                .await?;
                println!(
                    "{}",
                    reg::registered_synthetic_patient_lines(recorded.value, recorded.event_id)
                );
            } else {
                let recorded = reg::register_patient_returning_event_by(
                    &mut db,
                    &sk,
                    &kid,
                    &id.node_id_hex,
                    registrar.as_ref(),
                    Some(name.as_str()),
                    &query,
                    &list,
                )
                .await?;
                println!(
                    "{}",
                    reg::registered_patient_lines(recorded.value, recorded.event_id)
                );
            }
        }
        Cmd::PatientDemographics {
            patient,
            provenance,
            name,
            name_use,
            administrative_sex,
            sex_at_birth,
            gender_identity,
            ethnicity,
            ethnicity_coding,
            address,
            address_use,
        } => {
            use cairn_node::patient::demographic;
            // Everything that can be refused without a database is refused first, so a slip
            // on the command line costs no key prompt and no connection.
            let facts = demographic::facts_from(demographic::Stated {
                name,
                name_use,
                administrative_sex,
                sex_at_birth,
                gender_identity,
                ethnicity,
                ethnicity_codings: ethnicity_coding,
                address,
                address_use,
            })
            .map_err(anyhow::Error::msg)?;
            if let Some(why) = demographic::refusal(&facts, &provenance) {
                anyhow::bail!(why);
            }
            let sk = load_signing_key(&cli.key, true)?; // interactive: may prompt to unseal
            let kid = hex::encode(sk.verifying_key().to_bytes());
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            cairn_node::actor_enrolment::require_device_actor(&db, &kid).await?;
            let event_ids = demographic::assert_demographics(
                &mut db,
                &sk,
                &kid,
                &id.node_id_hex,
                patient,
                &facts,
                &provenance,
            )
            .await?;
            println!(
                "{}",
                demographic::recorded_lines(patient, &facts, &event_ids)
            );
        }
        Cmd::SensitivityAssert {
            patient,
            subject_kind,
            subject_id,
            grade,
            rationale,
        } => {
            // #387: ONE parse, shared with the `--help` list above. clap's value_parser
            // has already restricted the input, so this cannot fail in practice — but it
            // now degrades to the enum's own error naming the accepted values, instead of
            // a hand-written `unreachable` bail that a fourth subject kind would have made
            // reachable and wrong.
            let kind = cairn_event::sensitivity::SubjectKind::try_from(subject_kind.as_str())
                .map_err(anyhow::Error::msg)?;
            // Raising is device-additive — no human attester needed (db/048 section 12
            // reserves the ceremony for a chart-wide raise's two rules — it must name THIS
            // chart, and it must state why — and for every withdrawal, never for a plain
            // event- or thread-scoped raise).
            let sk = load_signing_key(&cli.key, true)?; // interactive: may prompt to unseal
            let kid = hex::encode(sk.verifying_key().to_bytes());
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            cairn_node::actor_enrolment::require_device_actor(&db, &kid).await?;
            let event_id = cairn_node::sensitivity::assert_sensitivity(
                &mut db,
                &sk,
                &kid,
                &id.node_id_hex,
                patient,
                kind,
                subject_id,
                &grade,
                rationale.as_deref(),
            )
            .await?;
            // `kind.as_str()`, not the raw `subject_kind` argument: they are identical
            // today only because clap validated first, and the wire word is what actually
            // went into the signed body.
            println!(
                "asserted sensitivity grade {grade:?} over {} {subject_id} on \
                 chart {patient} (event {event_id})",
                kind.as_str()
            );
            // #388 part 4: never echo the typed grade as though it were the outcome. Both
            // §5.9 orchestrators mint a local Uuid and return it without reading anything
            // back, so an assertion outranked by a standing chart-wide grade looked
            // identical to one that took effect. Re-read and report BOTH facts — the
            // assertion may be correctly outranked, which the operator needs to see rather
            // than infer. The withdraw arm below carries its own read-back for the same
            // reason (#435) — until it did, this comment named "both orchestrators" while
            // only one of them had the fix.
            //
            // RESOLVED AGAINST THE SUBJECT ACTUALLY ASSERTED. `chart_sensitivity` resolves
            // the chart-wide reading off the chart's REGISTRATION event, and neither a
            // thread-scoped nor an event-scoped assertion can ever apply to that event. An
            // earlier draft reported the chart-wide grade for all three subject kinds, so a
            // thread-scoped `restricted` on a routine chart read back as "routine now
            // stands" — indistinguishable from "your assertion did nothing" for an
            // assertion that fully took effect, and the natural remedy (re-assert
            // chart-wide) is the blunt instrument db/048 warns against.
            //
            // NOT `?`. The event is already committed and its success line already printed.
            // A read-back is decoration on a completed write; letting it set the exit code
            // means a landed, signed, replicated assertion reports as a failure, and a
            // retry appends a permanent duplicate. Same reasoning as `safety.rs`'s
            // `advisory_or_least`: an advisory read may never fail a clinical write.
            match cairn_node::sensitivity::subject_reading(&mut db, patient, kind, subject_id).await
            {
                Ok(r) => println!(
                    "{}",
                    cairn_node::sensitivity::render::render_assert_readback(
                        &grade,
                        &r.grade,
                        r.winning_subject,
                        r.scope,
                    )
                ),
                Err(e) => eprintln!(
                    "WARNING: the assertion LANDED (event {event_id}) but reading back what \
                     now stands failed, so the effective grade is unknown from here — run \
                     `cairn-node patient-sensitivity {patient}`: {e:#}"
                ),
            }
        }
        Cmd::SensitivityWithdraw {
            patient,
            withdraws,
            rationale,
            attester_key,
            attester_passphrase,
        } => {
            // Withdrawing costs: db/048's ceremony refuses a withdrawal with no bound human
            // author, so this verb loads a HUMAN attester key (never the node's own device
            // key) and pre-checks it is actually enrolled as `kind='human'` — the same
            // legible pre-check `resolve_attester` runs before `medication-attest`, giving
            // a clean error before any event is authored rather than a bare floor refusal.
            let human_sk = load_attester_key(&attester_key, attester_passphrase)?;
            let human_kid = hex::encode(human_sk.verifying_key().to_bytes());
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            if !cairn_node::identify::attester_is_enrolled_human(&db, &human_kid).await? {
                anyhow::bail!(
                    "--attester-key is not an enrolled human actor; run `enroll-human` first"
                );
            }
            let id = cairn_node::identity::load_local(&db).await?;
            let event_id = cairn_node::sensitivity::withdraw_sensitivity(
                &mut db,
                &human_sk,
                &human_kid,
                &id.node_id_hex,
                patient,
                &withdraws,
                &rationale,
            )
            .await?;
            println!(
                "withdrew sensitivity assertion {withdraws} on chart {patient} (event {event_id})"
            );
            // #435: never let "withdrew" stand alone. ADR-0064 gates EFFECT, not admission
            // — a withdrawal below the authority bar LANDS, converges and stays
            // re-assertable while removing no protection at all — so the line above is
            // equally true of an act that changed nothing, and an inert withdrawal is the
            // headline subject of this whole subsystem. The read-back reports the
            // accountability fact and the effect fact SEPARATELY: db/048's worklist is a
            // union whose two arms mean OPPOSITE things, and `stranger-attested` is a
            // COMPLETED removal of protection that must never be worded as a failure (see
            // `sensitivity::readback`).
            //
            // NOT `?`, for the same reason as the assert arm above. The event is already
            // committed and its success line already printed; letting a read-back set the
            // exit code makes a landed, signed, replicated withdrawal report as a failure,
            // and the natural retry appends a permanent duplicate.
            match cairn_node::sensitivity::withdraw_readback(&mut db, patient, event_id, &withdraws)
                .await
            {
                Ok(outcome) => {
                    for line in cairn_node::sensitivity::render::render_withdraw_readback(&outcome)
                    {
                        println!("{line}");
                    }
                }
                Err(e) => eprintln!(
                    "WARNING: the withdrawal LANDED (event {event_id}) but reading back what \
                     it achieved failed, so whether it took effect is unknown from here — run \
                     `cairn-node patient-sensitivity {patient}`: {e:#}"
                ),
            }
        }
        Cmd::PatientSensitivity { patient } => {
            // A pure read — no signing key, no HLC tick, nothing authored.
            //
            // connect_and_load_schema, not connect: it re-adjudicates deferred events
            // before returning, so the DEFERRED block below reports what this node can
            // still not apply RIGHT NOW rather than what it could not apply before the last
            // code-plane update. `Cmd::Deferred` already takes this door for the same
            // reason; a confidentiality surface has less excuse than a listing to be stale.
            let mut db = cairn_node::db::connect_and_load_schema(&cli.conn).await?;
            // ADR-0115: say first what kind of chart this is, when it is not a real person's.
            if let Some(banner) = cairn_node::patient::kind::kind_banner(
                cairn_node::patient::kind::chart_kind(&db, patient).await?,
            ) {
                println!("{banner}");
            }
            let report = cairn_node::sensitivity::chart_sensitivity(&mut db, patient).await?;
            // Every line, including all wording, comes from the pure renderer — see
            // sensitivity/render.rs for why the sentences live there and not here. The
            // printed hex content_address is what `sensitivity-withdraw --withdraws` takes,
            // and this is still the one place an operator gets it without raw SQL.
            for line in
                cairn_node::sensitivity::render::render_chart_report(&patient.to_string(), &report)
            {
                println!("{line}");
            }
        }
        Cmd::PatientSafety { patient } => {
            // A pure read — no signing key, no HLC tick, nothing authored.
            let db = cairn_node::db::connect(&cli.conn).await?;
            // ADR-0115: say first what kind of chart this is, when it is not a real person's.
            if let Some(banner) = cairn_node::patient::kind::kind_banner(
                cairn_node::patient::kind::chart_kind(&db, patient).await?,
            ) {
                println!("{banner}");
            }
            let lines = cairn_node::safety::chart_safety(&db, patient).await?;
            if lines.is_empty() {
                // AN EMPTY REPORT IS NOT A CLEAN BILL OF HEALTH (2026-08-14 review).
                // `safety_class_map` SHIPS EMPTY — Cairn ships the lookup, never the drug
                // knowledge (principle 9) — so on every node that has not been configured
                // by its deployment, this branch fires for a chart full of coded,
                // class-bearing drugs. "No safety signals on file" reads to a clinician as
                // "checked, nothing found": a precise untruth where an imprecise
                // near-truth was available (principle 4).
                let configured: i64 = db
                    .query_one("SELECT count(*) FROM safety_class_map", &[])
                    .await?
                    .get(0);
                if configured == 0 {
                    println!(
                        "chart {patient}: NO SAFETY KNOWLEDGE IS CONFIGURED on this node \
                         (safety_class_map is empty) — this is NOT a statement that the \
                         chart carries no risk"
                    );
                } else {
                    println!("chart {patient}: no safety signals on file");
                }
            }
            for l in &lines {
                // `subject_kind_phrase`, not the raw wire word. This line and
                // `patient-sensitivity`'s report state the SAME fact, and until now they
                // worded it differently — `safety` said "winning subject: patient" where
                // the sensitivity report said "chart-wide" — which falsified
                // `sensitivity`'s own module doc ("the one place this mapping lives, so
                // every caller reads the same phrase for the same wire value"). Two
                // wordings for one fact is how an operator learns to distrust both.
                println!(
                    "{}  {}  (grade {}, winning subject: {})",
                    cairn_node::safety::render_safety_line(l),
                    l.event_type,
                    l.grade,
                    cairn_node::sensitivity::subject_kind_phrase(&l.subject_kind)
                );
            }
            println!(
                "(report only — nothing is hidden on the strength of these grades; \
                 enforcement needs custody narrowing, #232 part C / #376)"
            );
        }
        Cmd::EnrollHuman {
            registration_id,
            handle,
            role,
            passphrase,
            insecure_plaintext,
        } => {
            // Validate the determinant BEFORE any key or DB I/O (pre-I/O validation, mirroring
            // identify-patient): refuse an enrollment that would compute a non-distinguishing
            // actor_id, before minting a key or opening a connection.
            let pinned = cairn_node::enroll::build_human_pinned(
                &role,
                registration_id.as_deref(),
                handle.as_deref(),
            )?;

            // Open the DB connection BEFORE any key-minting I/O, so the fresh-key branch below
            // can run a pre-mint collision check (finding 3): without this, a fresh key (and,
            // on the sealed path, its shown-once recovery code) would already be minted before
            // a collision on the determinant could be detected, leaving a stray key + a
            // recovery code for a ceremony that then fails.
            let db = cairn_node::db::connect(&cli.conn).await?;

            // Load the human's personal key, or mint one if the file is absent.
            use cairn_node::keystore::{key_at_rest_state, KeyAtRest};
            let (sk, kid) = match key_at_rest_state(&cli.key) {
                KeyAtRest::Missing => {
                    // Pre-mint collision check. Safe/correct ONLY on this branch: the key is
                    // about to be freshly minted, so it cannot be the same key that is already
                    // bound to this determinant's actor_id — a fresh key can never be the
                    // idempotent case. So if the determinant is already claimed, its actor_id
                    // necessarily belongs to some OTHER (already-enrolled) key, and minting +
                    // sealing a new key here would only be discarded a moment later by
                    // `enroll_human_actor`'s guard 2. Refusing first means that, in the common
                    // (uncontended) case, no key material or recovery code is generated for a
                    // ceremony that cannot succeed. This is a best-effort narrowing, NOT a hard
                    // guarantee: under the accepted TOCTOU (#166) a concurrent enroll can still
                    // slip in between this check and the floor call and fail the ceremony after a
                    // key was minted — recoverable by re-running (the load branch then completes
                    // it idempotently). `enroll_human_actor` remains the real guard for the load
                    // branch below, and re-checks this collision itself as the floor-backed
                    // re-check (legibility, not enforcement — same pattern as guard 2 there).
                    if cairn_node::enroll::determinant_already_claimed(&db, &pinned).await? {
                        anyhow::bail!(
                            "enroll-human: this determinant set is already claimed by an \
                             existing actor — a brand-new key cannot be the idempotent case, so \
                             refusing before minting one. If this is genuinely a new person, add \
                             a distinguishing --registration-id or --handle."
                        );
                    }
                    if insecure_plaintext {
                        eprintln!(
                            "WARNING: --insecure-plaintext: human signing key written UNSEALED \
                             (test use only)"
                        );
                        cairn_node::keystore::generate_plaintext(&cli.key)?
                    } else {
                        let op = resolve_passphrase(passphrase)?;
                        // The recovery code is a key-recovering secret — Zeroizing so it is
                        // wiped on drop (issue #46). Printed BEFORE persist so a crash can never
                        // seal under a code no human saw. No local-state escrow: a personal key
                        // has no node-scoped local state to wrap (design D2).
                        let code = Zeroizing::new(cairn_node::seal::generate_recovery_code());
                        print_recovery_code(&code);
                        cairn_node::keystore::generate_sealed(&cli.key, &op, &code)?
                    }
                }
                _ => {
                    // An existing key file. We must fully load (and, if sealed, UNSEAL) it even
                    // though enrollment binds only the public `kid`: the kid is the ed25519 public
                    // key derived FROM the secret seed, and the sealed-at-rest format stores no
                    // separate cleartext public key to read without unsealing. The unseal doubles
                    // as a possession proof — you cannot enrol a key you cannot open — so it is
                    // not wasted work.
                    let sk = load_signing_key(&cli.key, true)?; // may prompt to unseal
                    let kid = hex::encode(sk.verifying_key().to_bytes());
                    (sk, kid)
                }
            };
            // `sk` is not used again (enrollment binds only the public kid) but was needed to
            // derive it above; drop it explicitly so the secret's lifetime ends here.
            drop(sk);

            match cairn_node::enroll::enroll_human_actor(&db, &kid, &pinned).await? {
                cairn_node::enroll::EnrollHumanOutcome::Enrolled => {
                    println!("enrolled human actor {kid}");
                }
                cairn_node::enroll::EnrollHumanOutcome::AlreadyEnrolled => {
                    println!("human actor {kid} already enrolled (no change)");
                }
            }
        }
        Cmd::VaultBootstrapSuperuser {
            staff_id,
            display_name,
            phone,
            email,
            hint,
            passphrase,
        } => {
            // Before the passphrase prompt and before any connect: these verbs carry a secret.
            cairn_node::conn_posture::require_local(&cli.conn)?;
            let pass = resolve_new_vault_passphrase(passphrase)?;
            let db = cairn_node::db::connect(&cli.conn).await?;
            let kid = cairn_node::vault::bootstrap_superuser(
                &db,
                &cairn_node::vault::NewMember {
                    staff_id: &staff_id,
                    display_name: &display_name,
                    role: "superuser",
                    phone: phone.as_deref(),
                    email: email.as_deref(),
                    passphrase: &pass,
                    hint: hint.as_deref(),
                },
            )
            .await?;
            println!("enrolled superuser {staff_id} (key {kid})");
        }
        Cmd::VaultRekeySuperuser {
            staff_id,
            display_name,
            phone,
            email,
            hint,
            passphrase,
        } => {
            // Before the passphrase prompt and before any connect: these verbs carry a secret.
            cairn_node::conn_posture::require_local(&cli.conn)?;
            let pass = resolve_new_vault_passphrase(passphrase)?;
            let db = cairn_node::db::connect(&cli.conn).await?;
            let kid = cairn_node::vault_admin::rekey_superuser_from_console(
                &db,
                &cairn_node::vault_admin::Rekey {
                    staff_id: &staff_id,
                    role: "superuser",
                    display_name: display_name.as_deref(),
                    phone: phone.as_deref(),
                    email: email.as_deref(),
                    passphrase: &pass,
                    hint: hint.as_deref(),
                },
            )
            .await?;
            println!("re-keyed superuser {staff_id} (key {kid})");
        }
        Cmd::VaultRepudiateSuperuserKey { staff_id } => {
            // An owner act at the node's own console, like its siblings (#899).
            cairn_node::conn_posture::require_local(&cli.conn)?;
            let db = cairn_node::db::connect(&cli.conn).await?;
            let kid =
                cairn_node::vault_admin::repudiate_superuser_from_console(&db, &staff_id).await?;
            println!("repudiated superuser {staff_id}'s key {kid}; give them a new one with vault-rekey-superuser");
        }
        Cmd::VaultSetTerminalPassphrase { passphrase } => {
            // Before the passphrase prompt and before any connect: these verbs carry a secret.
            cairn_node::conn_posture::require_local(&cli.conn)?;
            let pass = resolve_new_vault_passphrase(passphrase)?;
            let phc = cairn_node::vault::terminal_phc(&pass)?;
            let db = cairn_node::db::connect(&cli.conn).await?;
            db.execute("SELECT cairn_vault_set_terminal_phc($1)", &[&phc])
                .await?;
            println!("terminal-unlock passphrase set");
        }
        Cmd::VaultSetUnconfirmedExpiry { days, none: _ } => {
            // The site's policy is set at its own console, like its siblings (#899).
            cairn_node::conn_posture::require_local(&cli.conn)?;
            let db = cairn_node::db::connect(&cli.conn).await?;
            db.execute("SELECT cairn_vault_set_unconfirmed_expiry($1)", &[&days])
                .await?;
            match days {
                Some(n) => {
                    println!("the vault stops releasing unconfirmed keys {n} days after approval")
                }
                None => println!("unconfirmed keys never expire"),
            }
        }
        Cmd::Reattribute {
            event,
            note,
            to,
            reason,
            basis,
            dose_received_by,
            attester_key,
            attester_passphrase,
        } => {
            // The mover signs AND attests: a human key, pre-checked as enrolled so the refusal is
            // legible before anything is signed (the floor refuses a non-human attester too).
            let human_sk = load_attester_key(&attester_key, attester_passphrase)?;
            let human_kid = hex::encode(human_sk.verifying_key().to_bytes());
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            if !cairn_node::identify::attester_is_enrolled_human(&db, &human_kid).await? {
                anyhow::bail!(
                    "--attester-key is not an enrolled human actor; run `enroll-human` first"
                );
            }
            let id = cairn_node::identity::load_local(&db).await?;
            // clap guarantees exactly one of the two spellings.
            let target = event.or(note).expect("clap requires event or --note");
            let moved = cairn_node::reattribution::move_statement(
                &mut db,
                &cairn_node::chart_link::Reviewer {
                    human_sk: &human_sk,
                    human_kid: &human_kid,
                },
                &id.node_id_hex,
                &cairn_node::reattribution::StatementMove {
                    event: target,
                    to,
                    reason: &reason,
                    basis,
                    dose_received_by,
                },
            )
            .await?;
            // Named by what the event is, whichever spelling was typed: a note part moves its
            // note; any other event, the whole statement it belongs to.
            let subject = if moved.event_type == "clinical.note.asserted" {
                format!("note {target}")
            } else {
                format!("the statement of event {target}")
            };
            if moved.needs == 1 {
                // Nothing moved: say so, why, and the one command that finishes it.
                println!(
                    "move {} of {subject} from chart {} to chart {to} is pending: it waits for a \
                     countersignature from someone holding the countersigner right (a records \
                     officer or senior clinician); nothing has moved yet",
                    moved.event_id, moved.from
                );
                for r in &moved.reasons {
                    println!("  because {r}");
                }
                println!(
                    "  to countersign: cairn-node reattribution-countersign --move {} --attester-key <key>\n  to withdraw:    cairn-node reattribution-withdraw --move {} --attester-key <key>",
                    moved.event_id, moved.event_id
                );
            } else {
                println!(
                    "moved {subject} from chart {} to chart {to} (event {}): {} event{}",
                    moved.from,
                    moved.event_id,
                    moved.events.len(),
                    if moved.events.len() == 1 { "" } else { "s" }
                );
            }
            for e in &moved.events {
                println!("  {e}");
            }
        }
        Cmd::ReattributionCountersign {
            move_id,
            attester_key,
            attester_passphrase,
        } => {
            reattribution_follow_up(&cli.conn, true, move_id, &attester_key, attester_passphrase)
                .await?
        }
        Cmd::ReattributionWithdraw {
            move_id,
            attester_key,
            attester_passphrase,
        } => {
            reattribution_follow_up(
                &cli.conn,
                false,
                move_id,
                &attester_key,
                attester_passphrase,
            )
            .await?
        }
        Cmd::ReattributionPending { chart } => {
            let db = cairn_node::db::connect(&cli.conn).await?;
            let rows = cairn_node::reattribution_followup::pending(&db, chart).await?;
            // The rows that are in effect here already, though the rule lists them as waiting.
            // Read before anything is printed: a login that may not ask (only the owner may)
            // fails here, and must not have been told "no move is waiting" first.
            let ids: Vec<Uuid> = rows.iter().map(|p| p.move_id).collect();
            let uncounted = cairn_node::reattribution_followup::uncounted(&db, &ids).await?;
            if rows.is_empty() {
                println!("no move is waiting for a countersignature");
            }
            for p in rows {
                println!(
                    "{} chart {} to chart {} by key {} at {} {}{}: {} ({} event{})",
                    p.move_id,
                    p.from,
                    p.to,
                    p.mover_key,
                    p.recorded_at,
                    p.basis,
                    if p.tier3 { " [tier 3]" } else { "" },
                    p.reason,
                    p.events.len(),
                    if p.events.len() == 1 { "" } else { "s" }
                );
                if let Some(&named) = uncounted.get(&p.move_id) {
                    println!(
                        "  IN EFFECT ON THIS NODE with no countersignature that counts{}",
                        if named {
                            " (countersigned with a key of the mover's own)"
                        } else {
                            ""
                        }
                    );
                }
                if let Some(word) = &p.dose_received_by {
                    println!("  {}", dose_statement(word));
                }
            }
        }
        Cmd::NoteSetQuarantine {
            minutes,
            default: _,
        } => {
            // A site's policy is set at its own console, like the vault's (#899).
            cairn_node::conn_posture::require_local(&cli.conn)?;
            let db = cairn_node::db::connect(&cli.conn).await?;
            // NULL = the default (db/067).
            db.execute("SELECT cairn_note_set_quarantine($1)", &[&minutes])
                .await?;
            // Read back what is now in force, so the line never states a default it assumed.
            let n: i32 = db
                .query_one("SELECT cairn_note_quarantine_minutes()", &[])
                .await?
                .get(0);
            let default = if minutes.is_none() {
                " (the default)"
            } else {
                ""
            };
            println!(
                "a draft left untouched for {n} minutes{default} goes into the record unsigned"
            );
        }
        Cmd::MedicationSetWarningThreshold { level, default: _ } => {
            // A site's policy is set at its own console, like the quarantine's (#899).
            cairn_node::conn_posture::require_local(&cli.conn)?;
            let db = cairn_node::db::connect(&cli.conn).await?;
            // NULL = the default (db/081).
            db.execute(
                "SELECT cairn_medication_set_warning_threshold($1)",
                &[&level],
            )
            .await?;
            // Read back what is now in force, so the line never states a level it assumed.
            let now: String = db
                .query_one("SELECT cairn_medication_warning_threshold()", &[])
                .await?
                .get(0);
            let default = if level.is_none() {
                " (the default)"
            } else {
                ""
            };
            // Read the word as the window does, so the console never understates what it applies.
            use cairn_node::allergy::check::WarningThreshold;
            match WarningThreshold::parse(&now) {
                WarningThreshold::AdverseEffect => println!(
                    "allergy hits and previous adverse effects now count as warnings when charting{default}"
                ),
                WarningThreshold::AllergyHit => {
                    println!("only allergy hits count as warnings when charting{default}")
                }
            }
        }
        Cmd::SupervisionSet {
            op,
            staff_id,
            supervisor,
        } => {
            use cairn_node::supervision_admin::{check_supervisor_arg, console_act, SupervisionOp};
            // Argument rules are checked before any connection, like the verbs around it.
            let op = SupervisionOp::from_cli(&op).expect("clap admits only the six words");
            check_supervisor_arg(op, supervisor.as_deref()).map_err(|e| anyhow::anyhow!(e))?;
            cairn_node::conn_posture::require_local(&cli.conn)?;
            let db = cairn_node::db::connect(&cli.conn).await?;
            console_act(&db, op, &staff_id, supervisor.as_deref()).await?;
            println!("{} recorded for {staff_id}", op.as_sql());
        }
        Cmd::SupervisionList => {
            cairn_node::conn_posture::require_local(&cli.conn)?;
            let db = cairn_node::db::connect(&cli.conn).await?;
            for m in cairn_node::supervision_admin::staff(&db).await? {
                let mut line = format!("{}  {}  {}", m.staff_id, m.display_name, m.role);
                if m.needs_cosigning {
                    line.push_str("  needs co-signing");
                }
                if m.assigner {
                    line.push_str("  assigner");
                }
                // "No supervisor" only matters for someone whose notes need co-signing.
                if !m.supervisors.is_empty() {
                    line.push_str(&format!("  supervised by {}", m.supervisors.join(", ")));
                } else if m.needs_cosigning {
                    line.push_str("  no supervisor recorded");
                }
                println!("{line}");
            }
        }
        Cmd::CountersignerSet {
            staff_id,
            grant,
            withdraw: _,
        } => {
            cairn_node::conn_posture::require_local(&cli.conn)?;
            let db = cairn_node::db::connect(&cli.conn).await?;
            cairn_node::vault_admin::countersigner_console_set(&db, &staff_id, grant).await?;
            let done = if grant {
                "granted to"
            } else {
                "withdrawn from"
            };
            println!("the countersigner right is {done} {staff_id}");
        }
        Cmd::CountersignerList => {
            cairn_node::conn_posture::require_local(&cli.conn)?;
            let db = cairn_node::db::connect(&cli.conn).await?;
            for m in cairn_node::vault_admin::countersigner_list(&db).await? {
                let mark = if m.holds { "  countersigner" } else { "" };
                println!("{}  {}  {}{mark}", m.staff_id, m.display_name, m.role);
            }
        }
        Cmd::AssertObservedEvidence {
            patient,
            age,
            tol,
            age_basis,
            sex,
            sex_basis,
            observed_year,
        } => {
            let sk = load_signing_key(&cli.key, true)?;
            let kid = hex::encode(sk.verifying_key().to_bytes());
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            // Default the observation year to the node's own DB clock (the DB is the
            // clock), but let --observed-year override it for a past observation. The
            // pure validator rejects a future or absurdly-historical year (principle 4).
            let current_year: i32 = db
                .query_one("SELECT extract(year FROM current_date)::int", &[])
                .await?
                .get(0);
            let observed_year =
                cairn_node::evidence::resolve_observed_year(observed_year, current_year)?;
            cairn_node::actor_enrolment::require_device_actor(&db, &kid).await?;

            // Clinical sanity bound on the human-entered estimate: a real apparent age and
            // its tolerance are both well under a human lifespan. Rejecting absurd input here
            // (honest reject, principle 4 — never fabricate a range) also keeps the downstream
            // `u32 -> i32` age arithmetic in `birth_year_range_from_age` far from any overflow.
            const MAX_OBSERVED_AGE_YEARS: u32 = 150;
            let age_obs = match (age, age_basis) {
                (Some(age_years), Some(_)) if age_years > MAX_OBSERVED_AGE_YEARS || tol > MAX_OBSERVED_AGE_YEARS =>
                    anyhow::bail!("--age and --tol must each be <= {MAX_OBSERVED_AGE_YEARS} years (implausible estimate)"),
                (Some(age_years), Some(basis)) =>
                    Some(cairn_node::evidence::AgeObservation { age_years, tolerance_years: tol, basis }),
                (Some(_), None) => anyhow::bail!("--age requires --age-basis (§5.4: estimated age WITH basis)"),
                (None, _) => None,
            };
            let sex_obs = sex.map(|value| cairn_node::evidence::SexObservation {
                value,
                basis: sex_basis,
            });
            let ev = cairn_node::evidence::ObservedEvidence {
                age: age_obs,
                sex: sex_obs,
            };

            let event_ids = cairn_node::evidence::assert_observed_evidence(
                &mut db,
                &sk,
                &kid,
                &id.node_id_hex,
                patient,
                &ev,
                observed_year,
            )
            .await?;
            // #826: name the events, as every other evidence verb does — a lost commit names one.
            println!(
                "{}",
                cairn_node::evidence::observed_evidence_line(patient, &ev, &event_ids)
            );
        }
        Cmd::AssertIdentityEvidence {
            patient,
            kind,
            description,
            file,
            media_type,
            descriptor,
            basis,
        } => {
            use cairn_node::identity_evidence::EvidenceRoute;
            // Resolve the flag combination to ONE evidence shape (pure, tested) before any
            // keystore/DB/file I/O — the single "--file iff --kind photo" gate. The libraries
            // then re-check content (non-empty descriptor/description) as the principle-4 floor.
            let route = cairn_node::identity_evidence::route_identity_evidence(
                &kind,
                file,
                media_type,
                descriptor,
                description,
                basis,
            )?;
            let sk = load_signing_key(&cli.key, true)?;
            let kid = hex::encode(sk.verifying_key().to_bytes());
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            cairn_node::actor_enrolment::require_device_actor(&db, &kid).await?;

            match route {
                EvidenceRoute::Photo {
                    file,
                    media_type,
                    descriptor,
                    basis,
                } => {
                    // Fast-fail on an empty descriptor before reading the file — same rule the
                    // library re-checks (single source of truth: validate_photo_descriptor).
                    cairn_node::photo_evidence::validate_photo_descriptor(&descriptor)?;
                    let bytes = std::fs::read(&file)
                        .map_err(|e| anyhow::anyhow!("reading {}: {e}", file.display()))?;
                    let event_id = cairn_node::photo_evidence::assert_photo_evidence(
                        &mut db,
                        &sk,
                        &kid,
                        &id.node_id_hex,
                        patient,
                        &bytes,
                        &media_type,
                        &descriptor,
                        basis.as_deref(),
                    )
                    .await?;
                    println!("attached photo evidence {event_id} to {patient}");
                }
                EvidenceRoute::Text {
                    kind,
                    description,
                    basis,
                } => {
                    let event_id = cairn_node::identity_evidence::assert_text_evidence(
                        &db,
                        &sk,
                        &kid,
                        &id.node_id_hex,
                        patient,
                        kind,
                        &description,
                        basis.as_deref(),
                    )
                    .await?;
                    println!("recorded {kind} identity evidence {event_id} on {patient}");
                }
            }
        }
        Cmd::IdentifyPatient {
            patient,
            method,
            link,
            attester_key,
            attester_passphrase,
        } => {
            // §5.7 requires a recorded identification method; the db/024 floor rejects an
            // empty `method` too, but validate here (before any I/O) so a blank `--method`
            // gets the same clean, pre-authoring message as the cross-flag checks below —
            // not a floor error after the node key has been unsealed and the DB opened.
            cairn_node::identify::validate_identify_method(&method)?;

            // Cross-flag validation (clap cannot express "attester-key iff link"). Reject
            // both mismatches loudly — an attester with nothing to attest is a mistake worth
            // surfacing, not silently ignoring. After this block the only surviving states
            // are (link, attester_key) = (Some, Some) or (None, None) — the matches below
            // rely on that invariant, so their `_ => None` arm is only ever the (None, None) case.
            match (&link, &attester_key) {
                (Some(_), None) => anyhow::bail!(
                    "--link requires --attester-key: linking to a prior chart is a human \
                     attribution that must be attested"
                ),
                (None, Some(_)) => {
                    anyhow::bail!("--attester-key was given without --link: nothing to attest")
                }
                _ => {}
            }

            let node_sk = load_signing_key(&cli.key, true)?; // may prompt to unseal
            let node_kid = hex::encode(node_sk.verifying_key().to_bytes());
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            // The node key must ALREADY be an enrolled actor to author the additive identify.
            // This does not enrol it — nothing on a write path does, since #654.
            cairn_node::actor_enrolment::require_device_actor(&db, &node_kid).await?;

            // Load the human attester key + pre-check human-ness (legibility; the db/005 gate
            // is the real enforcement). Held so the borrows live across identify_patient.
            let attester = match (&link, &attester_key) {
                (Some(_), Some(path)) => {
                    let sk = load_attester_key(path, attester_passphrase)?;
                    let kid = hex::encode(sk.verifying_key().to_bytes());
                    if !cairn_node::identify::attester_is_enrolled_human(&db, &kid).await? {
                        anyhow::bail!(
                            "--attester-key ({kid}) is not an enrolled human actor; a link \
                             must be attested by a human (enroll the clinician first)"
                        );
                    }
                    Some((sk, kid))
                }
                _ => None,
            };
            let link_params = match (&link, &attester) {
                (Some(prior), Some((sk, kid))) => Some(cairn_node::identify::LinkParams {
                    prior: *prior,
                    human_sk: sk,
                    human_kid: kid,
                }),
                _ => None,
            };

            let out = cairn_node::identify::identify_patient(
                &mut db,
                &node_sk,
                &node_kid,
                &id.node_id_hex,
                patient,
                &method,
                link_params,
            )
            .await?;
            println!(
                "identified {patient} (chart now confirmed); event {}",
                out.identify_event_id
            );
            if let (Some(prior), Some(link_eid)) = (link, out.link_event_id) {
                println!("linked to {prior}; link event {link_eid}");
            }
        }
        Cmd::LinkCharts(_) | Cmd::UnlinkCharts(_) => {
            let (verb, args, opened) =
                chart_judgement(&cli.cmd).expect("this arm matched a chart-judgement command");
            run_chart_judgement(
                &cli.conn,
                verb,
                args.a,
                args.b,
                opened,
                &args.attester_key,
                args.attester_passphrase.clone(),
            )
            .await?;
        }
        Cmd::MedicationAssert {
            patient,
            term,
            coding_system,
            coding_code,
            coding_display,
            formulation,
            dose_amount,
            dose_unit,
            sig,
            info_source,
            started,
            started_precision,
            attest,
            author,
        } => {
            cairn_node::medication::validate_term(&term)?;
            let node_sk = load_signing_key(&cli.key, true)?;
            let node_kid = hex::encode(node_sk.verifying_key().to_bytes());
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            cairn_node::actor_enrolment::require_device_actor(&db, &node_kid).await?;
            let input = cairn_node::medication::AssertMedicationInput {
                term: &term,
                coding: cairn_node::medication::coding_from_parts(
                    coding_system.as_deref(),
                    coding_code.as_deref(),
                    coding_display.as_deref(),
                )?,
                formulation: formulation.as_deref(),
                dose_amount: dose_amount.as_deref(),
                dose_unit: dose_unit.as_deref(),
                sig: sig.as_deref(),
                info_source: &info_source,
                started: started.as_deref(),
                started_precision: started_precision.as_deref(),
                source_note: None,
            };
            let resolved = resolve_attester(&db, &attest).await?;
            let params = attest_params(&resolved, &attest);
            let resolved_author = resolve_author(&db, &author).await?;
            let a_params = author_params(&resolved_author);
            let recorded = cairn_node::medication::assert_medication_returning_event(
                &mut db,
                &node_sk,
                &node_kid,
                &id.node_id_hex,
                patient,
                &input,
                a_params.as_ref(),
                params.as_ref(),
            )
            .await?;
            println!(
                "{}",
                cairn_node::medication::recorded_medication_line(
                    patient,
                    recorded.value,
                    recorded.event_id
                )
            );
        }
        Cmd::MedicationCease {
            patient,
            medication_id,
            stopped,
            stopped_precision,
            reason,
            attest,
            author,
        } => {
            let node_sk = load_signing_key(&cli.key, true)?;
            let node_kid = hex::encode(node_sk.verifying_key().to_bytes());
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            cairn_node::actor_enrolment::require_device_actor(&db, &node_kid).await?;
            let input = cairn_node::medication::CeaseMedicationInput {
                stopped: stopped.as_deref(),
                stopped_precision: stopped_precision.as_deref(),
                reason: reason.as_deref(),
            };
            let resolved = resolve_attester(&db, &attest).await?;
            let params = attest_params(&resolved, &attest);
            let resolved_author = resolve_author(&db, &author).await?;
            let a_params = author_params(&resolved_author);
            // #854: read the line BEFORE ceasing, so a stop of a drug already stopped says so.
            // Display-only: a failed read becomes a sentence and never blocks the stop.
            // One snapshot for the whole read (#864), as for every list read.
            let note = match cairn_node::medication::snapshot::in_snapshot(&mut db, async |tx| {
                cairn_node::medication::already_stopped_note(tx, patient, medication_id).await
            })
            .await
            {
                Ok(note) => note,
                Err(e) => Some(cairn_node::medication::not_known_whether_stopped(&e)),
            };
            let event_id = cairn_node::medication::cease_medication(
                &mut db,
                NodeKey::Full(&node_sk),
                &node_kid,
                &id.node_id_hex,
                patient,
                medication_id,
                &input,
                a_params.as_ref(),
                params.as_ref(),
            )
            .await?;
            println!("ceased medication thread {medication_id}; event {event_id}");
            // #859: this verb stops ONE thread; re-read the line, and say so if it still reads
            // current. Display-only like the note above: the stop is already written.
            let current = match cairn_node::medication::snapshot::in_snapshot(&mut db, async |tx| {
                cairn_node::medication::still_current_note(tx, patient, medication_id).await
            })
            .await
            {
                Ok(current) => current,
                Err(e) => Some(cairn_node::medication::not_known_whether_current(&e)),
            };
            // On stderr, beside the CLI's other warnings (#848): stdout stays the success line.
            for note in note.into_iter().chain(current) {
                eprintln!("warning: {note}");
            }
        }
        Cmd::MedicationWithhold {
            patient,
            medication_id,
            reason,
            until,
            from,
            author,
        } => {
            let node_sk = load_signing_key(&cli.key, true)?;
            let node_kid = hex::encode(node_sk.verifying_key().to_bytes());
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            cairn_node::actor_enrolment::require_device_actor(&db, &node_kid).await?;
            let input = cairn_node::medication::WithholdMedicationInput {
                reason: &reason,
                from: from.as_deref(),
                until: if until == "reviewed" {
                    cairn_event::medication::HoldUntil::Reviewed
                } else {
                    cairn_event::medication::HoldUntil::At(&until)
                },
            };
            let resolved_author = resolve_author(&db, &author).await?;
            let a_params = author_params(&resolved_author);
            let event_id = cairn_node::medication::withhold_medication(
                &mut db,
                NodeKey::Full(&node_sk),
                &node_kid,
                &id.node_id_hex,
                patient,
                medication_id,
                &input,
                a_params.as_ref(),
            )
            .await?;
            println!(
                "{}",
                cairn_node::medication::hold_text::withheld_line(event_id, medication_id)
            );
        }
        Cmd::MedicationRelease {
            patient,
            medication_id,
            withhold,
            reason,
            author,
        } => {
            let node_sk = load_signing_key(&cli.key, true)?;
            let node_kid = hex::encode(node_sk.verifying_key().to_bytes());
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            cairn_node::actor_enrolment::require_device_actor(&db, &node_kid).await?;
            let resolved_author = resolve_author(&db, &author).await?;
            let a_params = author_params(&resolved_author);
            let event_id = cairn_node::medication::release_medication_holds(
                &mut db,
                NodeKey::Full(&node_sk),
                &node_kid,
                &id.node_id_hex,
                patient,
                medication_id,
                &withhold,
                reason.as_deref(),
                a_params.as_ref(),
            )
            .await?;
            println!(
                "{}",
                cairn_node::medication::hold_text::released_line(
                    event_id,
                    medication_id,
                    cairn_node::medication::distinct_holds(&withhold).len()
                )
            );
        }
        Cmd::MedicationChangeDose {
            patient,
            medication_id,
            dose_amount,
            dose_unit,
            effective,
            effective_precision,
            info_source,
            reason,
            attest,
            author,
        } => {
            let node_sk = load_signing_key(&cli.key, true)?;
            let node_kid = hex::encode(node_sk.verifying_key().to_bytes());
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            cairn_node::actor_enrolment::require_device_actor(&db, &node_kid).await?;
            let input = cairn_node::medication::ChangeDoseInput {
                dose_amount: dose_amount.as_deref(),
                dose_unit: dose_unit.as_deref(),
                effective: effective.as_deref(),
                effective_precision: effective_precision.as_deref(),
                info_source: &info_source,
                reason: reason.as_deref(),
            };
            let resolved = resolve_attester(&db, &attest).await?;
            let params = attest_params(&resolved, &attest);
            let resolved_author = resolve_author(&db, &author).await?;
            let a_params = author_params(&resolved_author);
            let event_id = cairn_node::medication::change_dose(
                &mut db,
                &node_sk,
                &node_kid,
                &id.node_id_hex,
                patient,
                medication_id,
                &input,
                a_params.as_ref(),
                params.as_ref(),
            )
            .await?;
            println!("dose change recorded for thread {medication_id}; event {event_id}");
        }
        Cmd::MedicationCorrectDose {
            patient,
            medication_id,
            target,
            dose_amount,
            dose_unit,
            effective,
            effective_precision,
            reason,
            strike,
            correction_note,
            info_source,
            attest,
            author,
        } => {
            let node_sk = load_signing_key(&cli.key, true)?;
            let node_kid = hex::encode(node_sk.verifying_key().to_bytes());
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            cairn_node::actor_enrolment::require_device_actor(&db, &node_kid).await?;
            let corrects =
                cairn_node::medication::resolve_correction_target(&db, medication_id, target)
                    .await?;
            let strike_refs: Vec<&str> = strike.iter().map(String::as_str).collect();
            let input = cairn_node::medication::CorrectDoseInput {
                dose_amount: dose_amount.as_deref(),
                dose_unit: dose_unit.as_deref(),
                effective: effective.as_deref(),
                effective_precision: effective_precision.as_deref(),
                reason: reason.as_deref(),
                strike: &strike_refs,
                note: correction_note.as_deref(),
                info_source: info_source.as_deref(),
            };
            let resolved = resolve_attester(&db, &attest).await?;
            let params = attest_params(&resolved, &attest);
            let resolved_author = resolve_author(&db, &author).await?;
            let a_params = author_params(&resolved_author);
            let event_id = cairn_node::medication::correct_dose(
                &mut db,
                &node_sk,
                &node_kid,
                &id.node_id_hex,
                patient,
                medication_id,
                corrects,
                &input,
                a_params.as_ref(),
                params.as_ref(),
            )
            .await?;
            println!("dose correction recorded for thread {medication_id} (target {corrects}); event {event_id}");
        }
        Cmd::MedicationCode {
            patient,
            medication_id,
            coding_system,
            coding_code,
            coding_display,
            author,
        } => {
            let node_sk = load_signing_key(&cli.key, true)?;
            let node_kid = hex::encode(node_sk.verifying_key().to_bytes());
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            cairn_node::actor_enrolment::require_device_actor(&db, &node_kid).await?;
            // coding_from_parts is all-or-nothing; None means no --coding-* flag was
            // given at all, which for THIS verb is the caller having asked to code
            // nothing — refuse it here rather than at the DB floor.
            let coding = cairn_node::medication::coding_from_parts(
                coding_system.as_deref(),
                coding_code.as_deref(),
                coding_display.as_deref(),
            )?
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "coding a medication needs all three --coding-system/--coding-code/--coding-display flags"
                )
            })?;
            let resolved_author = resolve_author(&db, &author).await?;
            let a_params = author_params(&resolved_author);
            let event_id = cairn_node::medication::code_medication(
                &mut db,
                &node_sk,
                &node_kid,
                &id.node_id_hex,
                patient,
                medication_id,
                &cairn_node::medication::CodeMedicationInput { coding },
                a_params.as_ref(),
                None,
            )
            .await?;
            println!("coded thread {medication_id}; event {event_id}");
        }
        Cmd::MedicationCodeCorrect {
            patient,
            medication_id,
            corrects,
            coding_system,
            coding_code,
            coding_display,
            strike,
            note,
            author,
        } => {
            let node_sk = load_signing_key(&cli.key, true)?;
            let node_kid = hex::encode(node_sk.verifying_key().to_bytes());
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            cairn_node::actor_enrolment::require_device_actor(&db, &node_kid).await?;
            // None here is exactly what a --strike wants. A command line can still spell
            // both or neither, so this is where those are refused — coding_claim_from_parts
            // collapses the two independent switches into the ONE claim a correction is
            // allowed to make, and nothing downstream can represent anything else.
            let coding = cairn_node::medication::coding_from_parts(
                coding_system.as_deref(),
                coding_code.as_deref(),
                coding_display.as_deref(),
            )?;
            let claim = cairn_node::medication::coding_claim_from_parts(coding, strike)?;
            let resolved_author = resolve_author(&db, &author).await?;
            let a_params = author_params(&resolved_author);
            let event_id = cairn_node::medication::correct_medication_coding(
                &mut db,
                &node_sk,
                &node_kid,
                &id.node_id_hex,
                patient,
                medication_id,
                &cairn_node::medication::CorrectCodingInput {
                    corrects,
                    claim,
                    note: note.as_deref(),
                },
                a_params.as_ref(),
                None,
            )
            .await?;
            println!("corrected coding on thread {medication_id}; event {event_id}");
        }
        Cmd::MedicationReconcile {
            patient,
            thread_a,
            thread_b,
            provenance,
            reason,
            attest,
            author,
        } => {
            cairn_node::medication::validate_distinct_subjects(thread_a, thread_b)?;
            let node_sk = load_signing_key(&cli.key, true)?;
            let node_kid = hex::encode(node_sk.verifying_key().to_bytes());
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            cairn_node::actor_enrolment::require_device_actor(&db, &node_kid).await?;
            let input = cairn_node::medication::ReconcileInput {
                provenance: &provenance,
                reason: reason.as_deref(),
            };
            let resolved = resolve_attester(&db, &attest).await?;
            let params = attest_params(&resolved, &attest);
            let resolved_author = resolve_author(&db, &author).await?;
            let a_params = author_params(&resolved_author);
            let event_id = cairn_node::medication::reconcile_medications(
                &mut db,
                &node_sk,
                &node_kid,
                &id.node_id_hex,
                patient,
                thread_a,
                thread_b,
                &input,
                a_params.as_ref(),
                params.as_ref(),
            )
            .await?;
            println!("reconciled threads {thread_a} + {thread_b}; event {event_id}");
        }
        Cmd::MedicationSeparate {
            patient,
            thread_a,
            thread_b,
            provenance,
            reason,
            attest,
            author,
        } => {
            cairn_node::medication::validate_distinct_subjects(thread_a, thread_b)?;
            let node_sk = load_signing_key(&cli.key, true)?;
            let node_kid = hex::encode(node_sk.verifying_key().to_bytes());
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            cairn_node::actor_enrolment::require_device_actor(&db, &node_kid).await?;
            let input = cairn_node::medication::ReconcileInput {
                provenance: &provenance,
                reason: reason.as_deref(),
            };
            let resolved = resolve_attester(&db, &attest).await?;
            let params = attest_params(&resolved, &attest);
            let resolved_author = resolve_author(&db, &author).await?;
            let a_params = author_params(&resolved_author);
            let event_id = cairn_node::medication::separate_medications(
                &mut db,
                &node_sk,
                &node_kid,
                &id.node_id_hex,
                patient,
                thread_a,
                thread_b,
                &input,
                a_params.as_ref(),
                params.as_ref(),
            )
            .await?;
            println!("separated threads {thread_a} + {thread_b}; event {event_id}");
        }
        Cmd::MedicationAttest {
            medication_id,
            patient,
            attest,
        } => {
            // Post-hoc sign-off authors no clinical content EVENT of its own, but the
            // attestation event IS clinical.* and born-sealed (ADR-0052), so its DEK must be
            // wrapped into node custody. Since ADR-0066 decision 6 the node key no longer
            // REGISTERS that custody key (provisioning does; the write path only verifies),
            // so unsealing it here is now purely the operator ceremony: authoring on the
            // node's behalf still requires holding the node's own key. No registration-ACTOR
            // ceremony is needed — this key authors no additive content event.
            let node_sk = load_signing_key(&cli.key, true)?;
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            let (human_sk, human_kid) = resolve_attester(&db, &attest).await?.ok_or_else(|| {
                anyhow::anyhow!(
                    "medication-attest requires --attest-as: a vouch needs a responsible human"
                )
            })?;
            let params = cairn_node::medication::AttestParams {
                human_sk: &human_sk,
                human_kid: &human_kid,
                basis: attest.basis.as_deref(),
                note: attest.note.as_deref(),
            };
            let event_id = cairn_node::medication::attest_medication_thread(
                &mut db,
                &node_sk,
                &id.node_id_hex,
                &params,
                patient,
                medication_id,
            )
            .await?;
            println!("attested medication thread {medication_id} (event {event_id})");
        }
        Cmd::MedicationList { patient, json } => {
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            // ADR-0115: say first what kind of chart this is, when it is not a real person's.
            // On STDERR under --json, as this command's other warnings are, so stdout stays
            // one parseable document; and IN the JSON too, as `.patient_kind` (below), because
            // a machine reader never looks at stderr (the gap #848 closed for `.elsewhere`).
            let kind = cairn_node::patient::kind::chart_kind(&db, patient).await?;
            if let Some(banner) = cairn_node::patient::kind::kind_banner(kind) {
                if json {
                    eprintln!("warning: {banner}");
                } else {
                    println!("{banner}");
                }
            }
            let list = cairn_node::medication::snapshot::in_snapshot(&mut db, async |tx| {
                cairn_node::medication::read::list_patient_medications(tx, patient).await
            })
            .await?;
            if json {
                // The payload is the WHOLE `PatientMedicationList`, not a bare row array. A
                // machine reader must be able to see the incompleteness signal in-band: a
                // script that pipes stdout to `jq` and never reads stderr would otherwise
                // consume a chart the node knows is missing a drug, with a zero exit code
                // and no marker at all. Serializing the struct itself (rather than
                // hand-picking fields into a `json!`) means a field added to the read model
                // reaches machine readers automatically instead of being silently dropped
                // here — the same "surface the uncertainty" rule the Rust return type
                // follows (principle 4).
                // …plus `.patient_kind`, added beside the model's own fields (ADR-0115).
                let payload = cairn_node::patient::kind::with_patient_kind(
                    serde_json::to_value(&list)?,
                    kind,
                );
                println!("{}", serde_json::to_string_pretty(&payload)?);
                if !list.groups_missing_from_chart.is_empty() {
                    eprintln!(
                        "warning: {} medication group(s) with locally-known content for this \
                         patient are missing from this chart; .separation_targets lists their \
                         threads. {}",
                        list.groups_missing_from_chart.len(),
                        cairn_node::medication::read::MISSING_GROUP_INSTRUCTION
                    );
                }
                // In-band in `.elsewhere`, and said on stderr too, as the missing groups are: a
                // `jq '.rows'` pipeline would otherwise drop it without a word (#848).
                if let Some(report) =
                    cairn_node::medication::read::elsewhere_report(&list.elsewhere)
                {
                    eprintln!("warning: {report}");
                }
            } else if list.rows.is_empty() {
                // Deliberately explicit: an empty chart is a real clinical state, and
                // silence would read as "the query failed" (issue #331 covers recording
                // "nil medications, reviewed" as an act — not attempted here).
                //
                // The combined-read header (ADR-0076 decision 1) applies here too, before
                // any row-naming logic: an empty list read across linked charts is still a
                // combined read, and "no medications recorded" alone would read as a
                // single, unlinked chart when it may be several.
                print_combined_header(&db, &list.charts).await;
                println!("no medications recorded for {patient}");
                if !list.groups_missing_from_chart.is_empty() {
                    // "no medications recorded" would otherwise be a straightforward LIE when
                    // the node holds content for this patient it did not display. Since
                    // ADR-0076 a cross-patient group is SHOWN (flagged), so this now means a
                    // group re-keyed mid-read or a projection defect — see
                    // `MISSING_GROUP_INSTRUCTION`. Never let the plain empty-chart message
                    // stand alone when it is true.
                    println!(
                        "! but {} medication group(s) with locally-known content for this \
                         patient are missing from this chart entirely — this is NOT the same \
                         as \"no medications\". {}\n    {}",
                        list.groups_missing_from_chart.len(),
                        cairn_node::medication::read::MISSING_GROUP_INSTRUCTION,
                        cairn_node::medication::read::format_hazard_groups(
                            &list.groups_missing_from_chart,
                            &list.separation_targets
                        )
                    );
                }
                print_elsewhere(&list, "! but ");
            } else {
                // ADR-0076 decision 1: a combined list must SAY it is combined, not just
                // carry the chart set silently in `--json`'s `charts` field. Printed once,
                // before the rows, and ONLY when the read actually crossed more than one
                // chart — see `print_combined_header`.
                print_combined_header(&db, &list.charts).await;
                for row in &list.rows {
                    let name = row.display_name();
                    let dose = match (&row.dose_amount, &row.dose_unit) {
                        (Some(a), Some(u)) => format!(" {a} {u}"),
                        (Some(a), None) => format!(" {a}"),
                        _ => String::new(),
                    };
                    let status = match row.status {
                        cairn_medication_view::MedicationStatus::Active => "current",
                        cairn_medication_view::MedicationStatus::Ceased => "ceased",
                    };
                    // One line per MEMBER THREAD's signature state, not a row-level
                    // summary: a reconciled group can hold several threads at different
                    // signature states, and a summary is exactly what would hide that.
                    let vouches: Vec<String> = row
                        .members
                        .iter()
                        .map(|m| match &m.vouch {
                            cairn_medication_view::VouchState::Absent => "unsigned".to_string(),
                            cairn_medication_view::VouchState::Fresh { by } => {
                                format!("signed by {}", short_kid(by))
                            }
                            cairn_medication_view::VouchState::Stale { by } => {
                                format!("signed by {} (out of date)", short_kid(by))
                            }
                            // ADR-0093's words (#1230): the signature stands overlaid, not erased.
                            cairn_medication_view::VouchState::Repudiated { by } => format!(
                                "signed by {} (key had been repudiated) — counts as unsigned",
                                short_kid(by)
                            ),
                        })
                        .collect();
                    // ADR-0076 decision 1: name the chart(s) this line was recorded on
                    // WHENEVER the read is combined — the fix this arm exists for is exactly the case where
                    // an operator sees a drug on a linked chart with no clue it lives
                    // elsewhere, then gets a baffling refusal from a later command that
                    // targets the wrong chart. `row_source_suffix` returns `None` (an empty
                    // suffix) on a never-linked list, so nothing changes there.
                    let source_suffix = cairn_node::medication::list_text::row_source_suffix(
                        &row.source_charts,
                        list.charts.is_linked(),
                    )
                    .unwrap_or_default();
                    println!(
                        "{name}{dose} [{status}] — {}{source_suffix}",
                        vouches.join("; ")
                    );
                    if row.reconciliation_flagged {
                        println!("    ! possible un-reconciled duplicate");
                    }
                    if row.coding_conflict {
                        println!("    ! two different drug anchors in this group");
                    }
                    // One warning per reason the line is a wrong-chart hazard, then the group's
                    // member threads — worded in `list_text` (#697). The outside-set warning
                    // carries its remedy; a doubted-link warning points at the note below only
                    // when sign-off withholds the line. Nothing printed for an ordinary line.
                    for line in cairn_node::medication::list_text::row_hazard_lines(
                        row,
                        &list.separation_targets,
                    ) {
                        println!("{line}");
                    }
                    // #803/#857/#861: the row's "W" lines and every stop reason it carries.
                    for line in cairn_node::medication::hold_text::row_hold_and_stop_lines(row) {
                        println!("{line}");
                    }
                }
                // The doubted-link remedy, ONCE for the whole list: each withheld row above
                // points here rather than repeating it (`list_text::doubted_link_note`).
                if let Some(note) = cairn_node::medication::list_text::doubted_link_note(&list.rows)
                {
                    println!("{note}");
                }
                if !list.groups_missing_from_chart.is_empty() {
                    println!(
                        "! {} medication group(s) with locally-known content for this patient \
                         are missing from this chart entirely — this list is INCOMPLETE. {}\n    {}",
                        list.groups_missing_from_chart.len(),
                        cairn_node::medication::read::MISSING_GROUP_INSTRUCTION,
                        cairn_node::medication::read::format_hazard_groups(
                            &list.groups_missing_from_chart,
                            &list.separation_targets
                        )
                    );
                }
                print_elsewhere(&list, "! ");
            }
        }
        Cmd::MedicationSignOff { patient, attest } => {
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            // A sign-off IS the human vouch (it takes clinical responsibility for the
            // whole list) — there is no device-additive form of it, unlike every other
            // medication verb where --attest-as is an optional overlay. Refuse loudly
            // rather than silently proceeding node-signed-only.
            //
            // Resolved BEFORE the node key is unsealed (#338 review finding 6): unsealing
            // prompts for a passphrase, and an operator who simply forgot `--attest-as`
            // should not be made to type one only to be refused straight afterwards. A
            // wasted step is a paper-parity step (§1.2).
            let (human_sk, human_kid) = resolve_attester(&db, &attest).await?.ok_or_else(|| {
                anyhow::anyhow!(
                    "medication-sign-off requires --attest-as: a sign-off IS the human vouch"
                )
            })?;
            let node_sk = load_signing_key(&cli.key, true)?;
            let id = cairn_node::identity::load_local(&db).await?;
            let params = cairn_node::medication::AttestParams {
                human_sk: &human_sk,
                human_kid: &human_kid,
                basis: attest.basis.as_deref(),
                note: attest.note.as_deref(),
            };

            let out = cairn_node::medication::signoff::sign_off_medication_list(
                &mut db,
                NodeKey::Full(&node_sk),
                &id.node_id_hex,
                &params,
                patient,
                // The CLI shows no list before this verb runs, so there is no displayed
                // chart set to hold the gesture to (ADR-0076 decision 3): it signs the set it
                // finds, and says below which set that was.
                cairn_node::medication::signoff::ChartsShown::NoListShown,
            )
            .await?;
            // Every field named, none behind `..` (#820): a field added to the outcome breaks
            // this build, so a new fact cannot be dropped from the report by default.
            let cairn_node::medication::signoff::SignOffOutcome {
                attested,
                event_ids,
                // Read by `nothing_attested_sentence`, handed the whole outcome; it names every
                // field too.
                total_rows: _,
                active_rows: _,
                withheld,
                separation_targets,
                groups_missing_from_chart,
                elsewhere,
                failed,
                interrupted,
                charts,
            } = &out;

            if attested.is_empty() {
                println!("{}", nothing_attested_sentence(&out, patient));
            } else {
                println!(
                    "signed off {} medication thread(s) for {patient}",
                    attested.len()
                );
                for (thread, event) in attested.iter().zip(event_ids) {
                    println!("  {thread} -> attestation {event}");
                }
            }
            if charts.is_linked() {
                // A combined list (ADR-0076): the gesture READ every chart linked to
                // {patient} regardless of whether anything above ended up attested — a
                // chart that turned out to need no signature (or whose only outstanding
                // lines were withheld) was still read as this wider set, and the operator
                // must be told so even when `attested` is empty. Any line signed above
                // was signed on the chart it was recorded on, not necessarily {patient}, so
                // the operator does not read "for {patient}" as "recorded on {patient}".
                // Printed unconditionally on `is_linked()` rather than only when something
                // was attested.
                let charts: Vec<String> = charts.members().iter().map(Uuid::to_string).collect();
                println!(
                    "  this gesture read across {} linked charts ({}); any line signed above \
                     was signed on the chart it was recorded on",
                    charts.len(),
                    charts.join(", ")
                );
            }
            // Printed in EVERY outcome, never folded into the success line. "Signed off
            // 11 medication thread(s)" on a chart with a twelfth outstanding line reads
            // as a finished chart; the whole point of withholding rather than refusing
            // is that the clinician is told precisely which line they still own. Worded
            // per reason, each with its own remedy and the member threads, in `list_text`.
            for line in cairn_node::medication::list_text::withheld_signoff_lines(
                withheld,
                separation_targets,
            ) {
                println!("{line}");
            }
            if !groups_missing_from_chart.is_empty() {
                // Also printed in EVERY outcome, success included (#339). Sign-off no
                // longer refuses over an incomplete chart — a defect on one line must not
                // block another — so this report is now the ONLY thing standing between the
                // clinician and a chart that looks finished while the node knows it is not.
                println!(
                    "! {} medication group(s) with locally-known content for this patient \
                     could NOT be displayed on this chart and were therefore NOT signed — \
                     whatever was signed above, this list is INCOMPLETE. {}",
                    groups_missing_from_chart.len(),
                    cairn_node::medication::read::MISSING_GROUP_INSTRUCTION
                );
                println!(
                    "    {}",
                    cairn_node::medication::read::format_hazard_groups(
                        groups_missing_from_chart,
                        separation_targets
                    )
                );
            }
            // In EVERY outcome too (#849): this patient's entries on another chart's line were
            // on no list here, so nothing above signed them, and an empty chart must not read
            // as one with nothing recorded.
            if let Some(report) = cairn_node::medication::read::elsewhere_report(elsewhere) {
                println!("! {report}");
            }
            if !failed.is_empty() {
                // Distinct from `withheld` and `groups_missing_from_chart`, which are
                // reported, actionable, normal-operation states. A failed line is an
                // ATTEMPTED WRITE THAT ERRORED, so it is the one outstanding-work category
                // that also earns a non-zero exit: a script must not read "sign-off
                // succeeded" from a run where a signature the clinician asked for did not
                // land. Each line rolled back alone (ADR-0060), so the lines signed above are
                // committed; a stop (#818, below) names the lines that were never tried.
                eprintln!(
                    "! {} medication line(s) could NOT be signed. Each rolled back on its own \
                     — every line signed above is committed and unaffected.",
                    failed.len()
                );
                for line in failed {
                    eprintln!("    {} — {}", line.medication_id, line.error);
                }
            }
            if let Some(stopped) = interrupted {
                // #818: the gesture stopped early. Whatever was signed above stays signed; this
                // names the line it stopped at and the lines it never tried.
                use cairn_node::medication::signoff::StoppedLine;
                match stopped.line {
                    StoppedLine::MayBeSigned { event } => eprintln!(
                        "! whether {} was signed is NOT known: no ordinary answer came back while \
                         event {event} was being saved ({}). Check the chart, or run \
                         `cairn-node --conn <the same> event {event}`, before signing it again.",
                        stopped.medication_id, stopped.cause
                    ),
                    StoppedLine::NotSigned => eprintln!(
                        "! the sign-off stopped at {}, which was NOT signed: {}",
                        stopped.medication_id, stopped.cause
                    ),
                }
                if !stopped.not_attempted.is_empty() {
                    eprintln!(
                        "! {} line(s) after it were not tried and are still unsigned:",
                        stopped.not_attempted.len()
                    );
                    for thread in &stopped.not_attempted {
                        eprintln!("    {thread}");
                    }
                }
            }
            if !failed.is_empty() || interrupted.is_some() {
                std::process::exit(1);
            }
        }
        Cmd::Shred {
            event,
            basis,
            attest_as,
            attest_passphrase,
        } => {
            // Pre-authoring validation before any key is unsealed or connection opened —
            // same discipline as validate_term/validate_identify_method.
            cairn_node::shred::validate_basis(&basis)?;
            let node_sk = load_signing_key(&cli.key, true)?;
            let node_kid = hex::encode(node_sk.verifying_key().to_bytes());
            let mut db = cairn_node::db::connect(&cli.conn).await?;
            let id = cairn_node::identity::load_local(&db).await?;
            // The node key must ALREADY be an enrolled actor to author the device-additive
            // tombstone. This does not enrol it — nothing on a write path does, since #654.
            // Harmless even on the attested path, where the human — not the node — ends
            // up as the tombstone's signer.
            cairn_node::actor_enrolment::require_device_actor(&db, &node_kid).await?;
            // Build a throwaway AttestFlags value purely to reuse the existing
            // resolve_attester/attest_params machinery verbatim (same functions every
            // medication verb uses): `basis`/`note` are hardcoded absent because a
            // shred's own required --basis already IS the vouch's "why" — a SEPARATE
            // AttestFlags --basis on this command would collide with it (clap forbids
            // two args with the same id) and would double up on meaning besides.
            let flags = AttestFlags {
                attest_as,
                attest_passphrase,
                basis: None,
                note: None,
            };
            let resolved = resolve_attester(&db, &flags).await?;
            let params = attest_params(&resolved, &flags);
            let shred_event_id = cairn_node::shred::shred_event(
                &mut db,
                &node_sk,
                &node_kid,
                &id.node_id_hex,
                event,
                &basis,
                params.as_ref(),
            )
            .await?;
            println!("shredded {event}; tombstone event {shred_event_id}");
        }
        Cmd::DuplicateCheck { patient } => {
            use cairn_node::duplicate_check as dc;
            // A plain connect, like `identity`: this command only reads, and the runbook runs it
            // from cron. The schema replay would re-run every db/*.sql, including the
            // every-connect `ALTER TABLE … IF NOT EXISTS` statements that take ACCESS EXCLUSIVE
            // locks (#726) — once a minute, during a drain, a stall for every clinical write.
            let db = cairn_node::db::connect(&cli.conn).await?;
            let snap = dc::read_snapshot(&db).await?;
            println!(
                "{}",
                dc::status_line(&dc::classify(&snap, dc::STALLED_AFTER_SECS))
            );
            if let Some(p) = patient {
                // ADR-0115: a duplicate check on a synthetic chart is a check on an invented
                // patient, and the operator reading its state should know that first.
                if let Some(banner) = cairn_node::patient::kind::kind_banner(
                    cairn_node::patient::kind::chart_kind(&db, p).await?,
                ) {
                    println!("{banner}");
                }
                println!("{}", dc::chart_line(dc::chart_check_pending(&db, p).await?));
            }
        }
        Cmd::Event { id } => {
            // A plain connect: this only reads, and a schema replay takes locks (#726).
            let db = cairn_node::db::connect(&cli.conn).await?;
            let found = cairn_node::event_lookup::recorded_event(&db, id).await?;
            println!("{}", cairn_node::event_lookup::describe(id, found.as_ref()));
        }
        Cmd::Reproject { prefix, rebuild } => {
            let db = cairn_node::db::connect_and_load_schema(&cli.conn).await?;
            let rows = db
                .query(
                    "SELECT event_type, events_replayed FROM cairn_reproject($1, $2, 'cli')",
                    &[&prefix, &rebuild],
                )
                .await?;
            let mut total: i64 = 0;
            for r in &rows {
                let ty: String = r.get(0);
                let n: i64 = r.get(1);
                total += n;
                println!("{ty:<55} {n:>10}");
            }
            let log = db
                .query_one(
                    "SELECT elapsed_ms, skipped_fns FROM reproject_log ORDER BY id DESC LIMIT 1",
                    &[],
                )
                .await?;
            let ms: i64 = log.get(0);
            let skipped: Vec<String> = log.get(1);
            println!("replayed {total} events in {ms} ms");
            if !skipped.is_empty() {
                println!("skipped (heal_safe = false — rebuild to heal these): {skipped:?}");
            }
        }
        Cmd::Deferred => {
            // connect_and_load_schema itself re-adjudicates before returning, so this
            // listing already reflects the freshest verdict the node can reach — an
            // operator running it right after a code-plane update sees the post-upgrade
            // state, not the stale one.
            let db = cairn_node::db::connect_and_load_schema(&cli.conn).await?;
            // admitted_at is cast in SQL rather than formatted in Rust: TIMESTAMPTZ::text
            // renders ISO-8601 with the session offset and costs no new dependency.
            let rows = db
                .query(
                    "SELECT event_id::text, event_type, admitted_at::text, \
                            COALESCE(adjudication_error, '(not yet re-adjudicated)') \
                       FROM event_deferred ORDER BY admitted_at",
                    &[],
                )
                .await?;
            if rows.is_empty() {
                println!("no deferred events — every event this node holds has a classified type");
            }
            for r in &rows {
                let id: String = r.get(0);
                let ty: String = r.get(1);
                let at: String = r.get(2);
                let reason: String = r.get(3);
                println!("{id}  {ty:<40}  {at}  {reason}");
            }
        }
    }
    Ok(())
}

/// Parse the repeatable `--identifier system=value` flag shared by `patient-search` and
/// `patient-register`. Pure (no I/O) so it is directly unit-testable — see the `tests`
/// module below.
///
/// STRICT ON PURPOSE. A silently-skipped malformed pair is worse than a loud error here: the
/// caller feeds the result straight into a `SearchQuery` that `patient-register` also signs
/// into a permanent attestation, so a pair this function quietly dropped would let that
/// attestation claim a search was run against an identifier it never actually searched for.
/// Splitting on only the FIRST `=` (not `split('=')`) deliberately allows a value that itself
/// contains `=` (e.g. a base64-ish fragment) — only the separator between `system` and
/// `value` is special.
///
/// **The blank check is `trim().is_empty()`, matching the persistence side (final review,
/// N2/N3).** It used to be a bare `.is_empty()`, which let `--identifier "mrn=   "` (a
/// whitespace-only value) past the CLI, into a `SearchQuery` that gets SIGNED into the
/// permanent attestation — and then silently dropped by
/// `cairn_node::patient::register::supplied_identifiers`'s own `trim().is_empty()` filter,
/// never persisted. That is the "attested but not persisted" shape this whole slice exists to
/// close, one edge later than the fix that closed the rest of it: refusing loudly here, before
/// anything is signed, is strictly better than a downstream silent drop.
fn parse_identifier_pairs(raw: &[String]) -> anyhow::Result<Vec<(String, String)>> {
    raw.iter()
        .map(|s| {
            let (system, value) = s.split_once('=').ok_or_else(|| {
                anyhow::anyhow!(
                    "malformed --identifier {s:?}: expected `system=value`, e.g. \
                     --identifier mrn=12345"
                )
            })?;
            if system.trim().is_empty() || value.trim().is_empty() {
                anyhow::bail!(
                    "malformed --identifier {s:?}: both `system` and `value` must be \
                     non-empty (expected `system=value`, e.g. --identifier mrn=12345)"
                );
            }
            Ok((system.to_string(), value.to_string()))
        })
        .collect()
}

/// Render a `CandidateList` the way `patient-search` and `patient-register` both show it: one
/// line per candidate, in the exact order the list carries them (`patient-register` attests
/// this same order — see `register::build_registration_body`'s doc — so the print order and
/// the attested order must never be allowed to drift apart).
///
/// The `incomplete` reason is printed LAST and on its own line, deliberately AFTER every
/// candidate row rather than as a header above them (ADR-0060 decision 2: partial completion
/// must be reported, never implied). A reason printed first can scroll off the top of a
/// terminal behind a long candidate list and never be seen; printed last, it is the last thing
/// on screen no matter how many rows precede it.
fn print_candidates(list: &cairn_patient_search::CandidateList) {
    // The text itself is built by the pure, golden-tested `candidate_lines` (reason LAST).
    for line in cairn_node::patient::candidate_text::candidate_lines(list) {
        println!("{line}");
    }
}

/// `medication-list`'s report of this patient's entries on OTHER charts' lines (#848), after the
/// rows or after "no medications recorded": the drug has no line here to carry the warning, so
/// an empty list must not stand alone when this is non-empty. Printed nothing when it is empty.
/// `lead` is "! but " after "no medications recorded", which would otherwise stand as an absence
/// claim beside it.
fn print_elsewhere(list: &cairn_node::medication::read::PatientMedicationList, lead: &str) {
    if let Some(report) = cairn_node::medication::read::elsewhere_report(&list.elsewhere) {
        println!("{lead}{report}");
    }
}

/// The `sign-off` verb's first line when nothing was attested. **Pure.**
///
/// FIX 4 (#288 review) + #338 review finding 2: several clinical states all produce an empty
/// `attested`, and each earns a different sentence. Saying "everything is signed" for any of the
/// others is a precise untruth — exactly what principle 4 forbids — about the one question the
/// clinician is asking.
fn nothing_attested_sentence(
    out: &cairn_node::medication::signoff::SignOffOutcome,
    patient: Uuid,
) -> String {
    // Every field named, none behind `..` (#820): this is the branch that once ignored `failed`,
    // so a field added to the outcome must break the build here too.
    let cairn_node::medication::signoff::SignOffOutcome {
        attested: _,
        event_ids: _,
        total_rows,
        active_rows,
        withheld,
        separation_targets: _,
        groups_missing_from_chart,
        elsewhere,
        failed,
        interrupted,
        // Only how many lines needed a signature decides this sentence, not which charts.
        charts: _,
    } = out;
    if *total_rows == 0 && groups_missing_from_chart.is_empty() && elsewhere.is_empty() {
        format!(
            "no medications are recorded for {patient}; nothing was signed. Recording \
             \"nil medications, reviewed\" as an act has no home yet (issue #331)."
        )
    } else if *total_rows == 0 {
        // Guarded on the missing set: "no medications are recorded" is a straightforward LIE
        // when the node holds content for this patient it simply cannot display — or holds it
        // on another chart's line (#849). The detail follows in the block the caller prints
        // below.
        format!(
            "nothing could be signed for {patient}: this chart displays no medications, but \
             that is NOT the same as having none — see below."
        )
    } else if *active_rows == 0 {
        // A chart of nothing but struck lines. Those lines may well carry NO signature at all —
        // a ceased drug is never re-signed — so "everything already signed" would be false.
        // "On this chart", and a pointer, when something recorded for this patient sits on
        // another chart's line (#849): alone, the sentence would read as "this patient takes
        // nothing".
        let elsewhere_note = if elsewhere.is_empty() {
            ""
        } else {
            " Something recorded for this patient sits on another chart's line — see below."
        };
        format!(
            "no CURRENT medications for {patient} on this chart ({} ceased line(s)); nothing \
             needed a signature. A struck line is never re-signed, signed or not.{elsewhere_note}",
            total_rows
        )
    } else if withheld.is_empty()
        && failed.is_empty()
        && interrupted.is_none()
        && elsewhere.is_empty()
    {
        // Also guarded on `failed`/`interrupted` (#818): a gesture whose lines failed or were
        // cut off has lines that still need a signature. And on `elsewhere` (#849): a drug of
        // this patient's on another chart's line is on no list here, so it is not signed.
        format!(
            "nothing to sign off for {patient}: every current drug already carries a current \
             signature"
        )
    } else if interrupted.as_ref().is_some_and(|stopped| {
        matches!(
            stopped.line,
            cairn_node::medication::signoff::StoppedLine::MayBeSigned { .. }
        )
    }) {
        // #818: the line it stopped at MAY be signed, so "nothing was signed" would be the false
        // count the window's "Signed 0" rule drops. The stop itself is named below, on stderr.
        format!("whether anything was signed off for {patient} is NOT known — see below.")
    } else {
        // Guard on `withheld`: without it this would claim every drug is signed while the ONLY
        // outstanding lines were ones the node refused to sign (or, #849, lines elsewhere).
        format!("nothing was signed off for {patient}.")
    }
}

/// Is this custody-load failure a PRESENT file we could not read, and if so what must the
/// operator be told? **Pure.**
///
/// `None` means the file is simply absent, which is a legitimate, supported outcome with its
/// own warning: an unattended restore with no passphrase, or an export that carried rows but
/// no key. Anything else means the bytes are there and this node could not open them, which is
/// a different fault with a different remedy — and folding the two together sends someone who
/// already recovered their export back out to recover it again (PR #566 review).
fn unreadable_custody_notice(
    e: &cairn_node::keystore::KeystoreError,
    path: &std::path::Path,
) -> Option<String> {
    if let cairn_node::keystore::KeystoreError::Io(io) = e {
        if io.kind() == std::io::ErrorKind::NotFound {
            return None;
        }
    }
    Some(format!(
        "WARNING: the custody key at {} is PRESENT but could not be read ({e}). This is NOT \
         the same as having no export: the key may be on that disk and unreadable only \
         because of this fault. Every clinical record carrying custody will be penned WITH \
         its key. Fix the cause — permissions, a failing mount, the wrong passphrase — and \
         run `cairn-sync requeue --key <this node\'s key>`; do NOT conclude the export was \
         missing.",
        path.display()
    ))
}

#[cfg(test)]
mod tests {
    /// Run `f` on a thread with the 8 MiB stack the binary's main thread has. clap's derived
    /// parser for this many subcommands builds one very large debug frame, which a default 2 MiB
    /// test thread cannot hold; the binary itself parses on the 8 MiB main thread.
    fn on_main_sized_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
        std::thread::Builder::new()
            .stack_size(8 << 20)
            .spawn(f)
            .unwrap()
            .join()
            .unwrap()
    }

    /// `reattribute --help` names every self-service condition the tier (db/094) checks,
    /// identity theft included: a clinician who reads "moves at once" must not be surprised.
    #[test]
    fn reattribute_help_names_the_identity_theft_condition() {
        on_main_sized_stack(|| {
            use clap::CommandFactory;
            let mut cli = super::Cli::command();
            let help = cli
                .find_subcommand_mut("note-reattribute")
                .expect("the subcommand exists")
                .render_long_help()
                .to_string()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            assert!(
                help.contains("on a basis other than identity theft, moves at once"),
                "{help}"
            );
            // Slice 4b: a medication line moves, under its two rules (db/096 section 5).
            for want in [
                "must be separated from it first",
                "needs `--dose-received-by` and a countersignature, and moves only with `destination`",
                "with `source` or `unknown` the move is refused",
            ] {
                assert!(help.contains(want), "{want:?} missing from {help}");
            }
            assert!(!help.contains("cannot be moved yet"), "{help}");
        })
    }

    /// `--help` prints `[env: NAME=<value>]` for a set variable unless `hide_env_values` is on, so a
    /// passphrase exported in the shell would be echoed to the terminal. Every passphrase arg, at
    /// any subcommand depth, must hide it — a future arg without it fails here.
    #[test]
    fn every_passphrase_env_arg_hides_its_value_in_help() {
        on_main_sized_stack(|| {
            use clap::CommandFactory;
            fn walk(cmd: &clap::Command, bad: &mut Vec<String>) {
                for a in cmd.get_arguments() {
                    let is_pass = a
                        .get_env()
                        .map(|e| e.to_string_lossy().contains("PASSPHRASE"))
                        .unwrap_or(false);
                    if is_pass && !a.is_hide_env_values_set() {
                        bad.push(format!("{} --{}", cmd.get_name(), a.get_id()));
                    }
                }
                for sub in cmd.get_subcommands() {
                    walk(sub, bad);
                }
            }
            let mut bad = Vec::new();
            walk(&super::Cli::command(), &mut bad);
            assert!(
                bad.is_empty(),
                "passphrase args echo their env value in --help: {bad:?}"
            );
        });
    }

    #[test]
    fn confirm_new_passphrase_cases() {
        assert!(super::confirm_new_passphrase("a b", "a b").is_ok());
        for blank in ["", "   "] {
            let e = super::confirm_new_passphrase(blank, blank)
                .unwrap_err()
                .to_string();
            assert!(e.contains("no passphrase"), "{blank:?}: {e}");
        }
        let e = super::confirm_new_passphrase("secret1", "secret2")
            .unwrap_err()
            .to_string();
        assert!(e.contains("differ") && !e.contains("secret"));
    }

    /// A passphrase of spaces given by flag or env is refused, not used: the window would never
    /// send it to the vault, so the member could never sign (PR #897 review).
    #[test]
    fn a_new_passphrase_of_spaces_from_the_flag_is_refused() {
        let e = super::resolve_new_vault_passphrase(Some("   ".into())).unwrap_err();
        assert!(e.to_string().contains("no passphrase"), "{e}");
    }

    /// The superuser's personal passphrase and the shared terminal passphrase come from
    /// DIFFERENT variables. One variable for both, exported for a script, made every staff
    /// member told the terminal passphrase able to enrol staff, and put a hash of the
    /// superuser's passphrase within reach of every window (PR #897 review).
    #[test]
    fn the_two_vault_passphrases_never_share_an_env_variable() {
        on_main_sized_stack(|| {
            use clap::CommandFactory;
            let cli = super::Cli::command();
            let env_of = |verb: &str| {
                cli.find_subcommand(verb)
                    .and_then(|c| c.get_arguments().find(|a| a.get_id() == "passphrase"))
                    .and_then(|a| a.get_env())
                    .map(|v| v.to_string_lossy().into_owned())
                    .unwrap_or_else(|| panic!("{verb} reads its passphrase from an env variable"))
            };
            assert_eq!(
                env_of("vault-bootstrap-superuser"),
                "CAIRN_VAULT_PASSPHRASE"
            );
            assert_eq!(
                env_of("vault-set-terminal-passphrase"),
                "CAIRN_TERMINAL_PASSPHRASE"
            );
        });
    }

    /// #818 review: a sign-off that signed nothing, stopped at a line whose COMMIT got no
    /// ordinary answer, must not print "nothing was signed off" — that line MAY be signed, the
    /// same false count the window's "Signed 0" rule drops (`write_failure::sign_off_outcome`).
    /// A stop at a line that wrote nothing is still "nothing was signed off": that is true.
    #[test]
    fn a_sign_off_whose_only_tried_line_may_be_signed_never_says_nothing_was_signed() {
        use cairn_node::medication::signoff::{SignOffInterrupted, SignOffOutcome, StoppedLine};
        let t = uuid::Uuid::from_u128;
        let stopped = |line| SignOffOutcome {
            attested: vec![],
            event_ids: vec![],
            total_rows: 2,
            active_rows: 2,
            withheld: vec![],
            separation_targets: Default::default(),
            groups_missing_from_chart: vec![],
            elsewhere: vec![],
            failed: vec![],
            interrupted: Some(SignOffInterrupted {
                medication_id: t(1),
                line,
                cause: "connection closed".into(),
                not_attempted: vec![t(2)],
            }),
            charts: cairn_medication_view::ChartSet::single(t(9)),
        };

        let may_be = super::nothing_attested_sentence(
            &stopped(StoppedLine::MayBeSigned { event: t(5) }),
            t(9),
        );
        assert!(!may_be.contains("nothing was signed"), "{may_be}");
        assert!(may_be.contains("NOT known"), "{may_be}");

        let not_signed = super::nothing_attested_sentence(&stopped(StoppedLine::NotSigned), t(9));
        assert_eq!(not_signed, format!("nothing was signed off for {}.", t(9)));
    }

    /// #849: a chart whose only drug sits on another chart's line has nothing to sign, and
    /// "no medications are recorded" beside the elsewhere report would be an absence claim.
    #[test]
    fn an_empty_chart_with_a_drug_elsewhere_makes_no_absence_claim() {
        use cairn_node::medication::signoff::SignOffOutcome;
        let t = uuid::Uuid::from_u128;
        let out = SignOffOutcome {
            attested: vec![],
            event_ids: vec![],
            total_rows: 0,
            active_rows: 0,
            withheld: vec![],
            separation_targets: Default::default(),
            groups_missing_from_chart: vec![],
            elsewhere: vec![cairn_medication_view::ElsewhereLine {
                group_id: t(1),
                name: Some("apixaban".into()),
                status: Some(cairn_medication_view::MedicationStatus::Active),
                charts: vec![t(2)],
            }],
            failed: vec![],
            interrupted: None,
            charts: cairn_medication_view::ChartSet::single(t(9)),
        };
        let sentence = super::nothing_attested_sentence(&out, t(9));
        assert!(
            !sentence.contains("no medications are recorded"),
            "{sentence}"
        );
        assert!(
            sentence.contains("NOT the same as having none"),
            "{sentence}"
        );
    }

    /// #849 (PR review): the all-stopped and all-signed sentences are absence claims too. Beside
    /// something recorded for this patient on another chart's line, "nothing needed a signature"
    /// must point at it, and "every current drug already carries a current signature" must not
    /// be said.
    #[test]
    fn a_stopped_or_signed_chart_with_a_drug_elsewhere_points_at_it() {
        use cairn_node::medication::signoff::SignOffOutcome;
        let t = uuid::Uuid::from_u128;
        let outcome = |total_rows, active_rows| SignOffOutcome {
            attested: vec![],
            event_ids: vec![],
            total_rows,
            active_rows,
            withheld: vec![],
            separation_targets: Default::default(),
            groups_missing_from_chart: vec![],
            elsewhere: vec![cairn_medication_view::ElsewhereLine {
                group_id: t(1),
                name: Some("apixaban".into()),
                status: Some(cairn_medication_view::MedicationStatus::Active),
                charts: vec![t(2)],
            }],
            failed: vec![],
            interrupted: None,
            charts: cairn_medication_view::ChartSet::single(t(9)),
        };
        let stopped = super::nothing_attested_sentence(&outcome(1, 0), t(9));
        assert!(stopped.contains("on this chart"), "{stopped}");
        assert!(stopped.contains("another chart's line"), "{stopped}");
        let signed = super::nothing_attested_sentence(&outcome(1, 1), t(9));
        assert!(!signed.contains("already carries"), "{signed}");
    }

    /// **ABSENT AND UNREADABLE ARE DIFFERENT ANSWERS** (PR #566 review).
    ///
    /// The restore reads back the custody key it just wrote, and an `.ok()` there collapsed
    /// three outcomes into two. Absence is a legitimate, supported state — every unattended
    /// cron run restores without a passphrase — and the warning written for it tells the
    /// operator to recover the export and run `requeue`. A file that is PRESENT and could not
    /// be read is a potential loss of this node's entire custody key, and it rendered
    /// IDENTICALLY to absence: the operator is sent after an export they already recovered
    /// successfully, while the fault that ate the file goes unnamed. Same defect #502 items 1
    /// and 3 named one command over.
    #[test]
    fn a_present_but_unreadable_custody_file_is_not_reported_as_absent() {
        use std::io::ErrorKind;
        let path = std::path::Path::new("/media/usb/restored.key.unwrap");

        assert_eq!(
            super::unreadable_custody_notice(
                &cairn_node::keystore::KeystoreError::Io(ErrorKind::NotFound.into()),
                path
            ),
            None,
            "no file is the ordinary no-export path, and it already has its own warning"
        );

        let notice = super::unreadable_custody_notice(
            &cairn_node::keystore::KeystoreError::Io(ErrorKind::PermissionDenied.into()),
            path,
        )
        .expect("a file we could not read must be NAMED, never rendered as absence");
        assert!(
            notice.contains("restored.key.unwrap"),
            "an operator needs the path to act on: {notice}"
        );

        assert!(
            super::unreadable_custody_notice(
                &cairn_node::keystore::KeystoreError::Key("truncated".into()),
                path
            )
            .is_some(),
            "corrupt key material is a present-but-unreadable file, not an absent one"
        );
    }

    use super::*;

    #[test]
    fn resolve_passphrase_from_flag_is_zeroizing() {
        // The flag (also clap-filled from CAIRN_KEY_PASSPHRASE) must come back wrapped in
        // `Zeroizing` so the secret is wiped from heap memory on drop (issue #46). The type
        // annotation IS the assertion: this fails to compile if the secret is a bare String.
        let secret: zeroize::Zeroizing<String> =
            resolve_passphrase(Some("op-pass".to_string())).unwrap();
        assert_eq!(
            secret.as_str(),
            "op-pass",
            "a non-empty flag is returned verbatim"
        );
    }

    #[test]
    fn a_well_formed_identifier_pair_parses() {
        let out = parse_identifier_pairs(&["mrn=12345".to_string()]).unwrap();
        assert_eq!(out, vec![("mrn".to_string(), "12345".to_string())]);
    }

    #[test]
    fn several_identifier_pairs_parse_in_order() {
        let raw = vec!["mrn=12345".to_string(), "nhi-nz=ABC1234".to_string()];
        let out = parse_identifier_pairs(&raw).unwrap();
        assert_eq!(
            out,
            vec![
                ("mrn".to_string(), "12345".to_string()),
                ("nhi-nz".to_string(), "ABC1234".to_string()),
            ]
        );
    }

    #[test]
    fn a_value_may_itself_contain_an_equals_sign() {
        // Only the FIRST `=` is the system/value separator — a base64-ish value carrying its
        // own `=` must survive intact rather than being truncated or rejected.
        let out = parse_identifier_pairs(&["TOKEN=abc=def=".to_string()]).unwrap();
        assert_eq!(out, vec![("TOKEN".to_string(), "abc=def=".to_string())]);
    }

    #[test]
    fn a_pair_with_no_equals_sign_is_rejected_not_dropped() {
        // The load-bearing case (#344 brief): a malformed pair must be a loud, legible error
        // naming the expected form — never silently skipped. A silent skip would let
        // `patient-register` attest a search that never actually ran against this identifier.
        let err = parse_identifier_pairs(&["MRN12345".to_string()]).unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("MRN12345") && msg.contains("system=value"),
            "error must name the offending input and the expected form: {msg}"
        );
    }

    #[test]
    fn an_empty_system_is_rejected() {
        let err = parse_identifier_pairs(&["=12345".to_string()]).unwrap_err();
        assert!(err.to_string().contains("system=value"));
    }

    #[test]
    fn an_empty_value_is_rejected() {
        let err = parse_identifier_pairs(&["mrn=".to_string()]).unwrap_err();
        assert!(err.to_string().contains("system=value"));
    }

    #[test]
    fn a_whitespace_only_value_is_rejected_at_the_cli_edge() {
        // The N2 regression: a bare `.is_empty()` check let `--identifier "mrn=   "` (no
        // real value, only spaces) past the CLI and into a `SearchQuery` that gets SIGNED
        // into the permanent attestation, only to be silently dropped later by
        // `supplied_identifiers`'s own `trim().is_empty()` filter — attested but never
        // persisted. Refusing here, loudly, before anything is signed, is the fix.
        let err = parse_identifier_pairs(&["mrn=   ".to_string()]).unwrap_err();
        assert!(err.to_string().contains("system=value"));
    }

    #[test]
    fn a_whitespace_only_system_is_rejected_at_the_cli_edge() {
        let err = parse_identifier_pairs(&["   =12345".to_string()]).unwrap_err();
        assert!(err.to_string().contains("system=value"));
    }

    #[test]
    fn one_malformed_pair_among_valid_ones_fails_the_whole_parse() {
        // Strict, not best-effort: a single bad pair must not let the OTHER, well-formed
        // pairs quietly proceed while it is dropped — the whole command refuses instead.
        let raw = vec!["mrn=12345".to_string(), "bad-pair".to_string()];
        assert!(parse_identifier_pairs(&raw).is_err());
    }

    #[test]
    fn an_empty_list_of_identifiers_parses_to_empty() {
        assert_eq!(parse_identifier_pairs(&[]).unwrap(), Vec::new());
    }

    // --- ADR-0066: `status` must tell the two custody half-failures apart ---

    #[test]
    fn a_healthy_custody_key_reads_as_registered() {
        let line = unwrap_key_status_line(
            &cairn_node::keystore::KeyAtRest::Sealed {
                dual_recipient: true,
            },
            &CustodyRegistration::ConfirmedMatch,
            std::path::Path::new("/nodes/a/node.key.unwrap"),
        );
        assert!(line.contains("SEALED") && line.contains("dual-recipient"));
        assert!(line.contains("registered"));
    }

    #[test]
    fn a_key_file_with_no_registration_names_the_command_that_fixes_it() {
        let line = unwrap_key_status_line(
            &cairn_node::keystore::KeyAtRest::Sealed {
                dual_recipient: true,
            },
            &CustodyRegistration::NotRegistered,
            std::path::Path::new("/nodes/a/node.key.unwrap"),
        );
        assert!(
            line.contains("establish-unwrap-key"),
            "a state the operator can fix must name the command: {line}"
        );
    }

    #[test]
    fn a_registration_with_no_key_file_is_reported_as_the_disaster_it_is() {
        // The state that must never read as a footnote: the node keeps writing sealed
        // bodies (the door only checks the PUBLIC half is registered) that nothing will
        // ever open or crypto-shred again.
        let path = std::path::Path::new("/nodes/a/node.key.unwrap");
        for state in [
            cairn_node::keystore::KeyAtRest::Missing,
            cairn_node::keystore::KeyAtRest::Corrupt,
        ] {
            // No usable file means there was nothing to compare, so the classifier's
            // honest answer for a registered node is `Unverified` — and it must still land
            // in the disaster branch, because the FILE is what is missing.
            let line = unwrap_key_status_line(&state, &CustodyRegistration::Unverified, path);
            assert!(
                line.contains("REGISTERED BUT NO USABLE KEY FILE"),
                "an unopenable-custody node must say so loudly: {line}"
            );
            assert!(
                line.contains(&path.display().to_string()),
                "and must name the file the operator has to restore: {line}"
            );
        }
    }

    #[test]
    fn an_unprovisioned_node_reads_as_unprovisioned_not_as_a_disaster() {
        let line = unwrap_key_status_line(
            &cairn_node::keystore::KeyAtRest::Missing,
            &CustodyRegistration::NotRegistered,
            std::path::Path::new("/nodes/a/node.key.unwrap"),
        );
        assert!(line.contains("not provisioned"));
        assert!(
            !line.contains("REGISTERED BUT"),
            "the ordinary pre-init state must not be dressed up as data loss: {line}"
        );
    }

    #[test]
    fn an_unverified_custody_file_does_not_read_as_confirmed() {
        // The one rendering arm none of the tests above cover: file present, registered,
        // but not opened (sealed, no passphrase supplied). `status` never prompts for a
        // secret, so this arm's entire job is to say "I did not check" rather than imply a
        // match. A regression that collapsed this arm into `ConfirmedMatch`'s wording would
        // pass the rest of this suite untouched while silently restoring the exact defect
        // this branch fixed — a node that cannot open anything it holds, reporting healthy.
        // Both directions matter: asserting only the first substring below would still pass
        // if the two arms were merged onto the "NOT opened" wording alone.
        let path = std::path::Path::new("/nodes/a/node.key.unwrap");
        let line = unwrap_key_status_line(
            &cairn_node::keystore::KeyAtRest::Sealed {
                dual_recipient: true,
            },
            &CustodyRegistration::Unverified,
            path,
        );
        assert!(
            line.contains("NOT opened"),
            "an unverified custody file must say plainly that `status` did not look inside \
             it: {line}"
        );
        assert!(
            !line.contains("confirmed to hold"),
            "and must never borrow the confirmed-match wording, which would imply a check \
             that never happened: {line}"
        );
    }

    // --- ADR-0066: `init` must never silently replace an existing custody key ---

    #[test]
    fn init_refuses_to_replace_an_existing_unwrap_key() {
        let dir = tempfile::tempdir().unwrap();
        let unwrap = dir.path().join("node.key.unwrap");
        // Content is irrelevant — the refusal is on EXISTENCE, before anything is read,
        // because by the time we could parse it we would already have decided to write.
        std::fs::write(&unwrap, b"whatever is already here").unwrap();

        let err = refuse_to_replace_existing_unwrap_key(&unwrap)
            .expect_err("replacing a live custody key orphans every sealed body under it");
        let msg = format!("{err:#}");
        assert!(
            msg.contains("establish-unwrap-key"),
            "the refusal must point at the idempotent command that does what the operator \
             probably meant: {msg}"
        );
    }

    #[test]
    fn init_proceeds_when_no_unwrap_key_exists_yet() {
        // Positive control: the refusal must not block the ordinary first `init`.
        let dir = tempfile::tempdir().unwrap();
        refuse_to_replace_existing_unwrap_key(&dir.path().join("node.key.unwrap"))
            .expect("a node with no unwrap key yet is exactly what `init` is for");
    }

    // --- ADR-0066: `establish-unwrap-key` must never REPLACE a live custody key ---
    //
    // The destructive direction has no backstop below it. `resolve_or_adopt_unwrap_secret`
    // writes the file BEFORE `cairn_register_unwrap_key` is called, so the registrar cannot
    // catch an inverted branch condition — by the time it refuses, the old file is already
    // overwritten and every `event_dek` row wrapped to it is orphaned. Only the branch
    // condition prevents that, so it is the branch condition these two tests pin.

    #[test]
    fn an_existing_unwrap_key_is_loaded_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("node.key");
        let unwrap = cairn_node::keystore::unwrap_key_path_for(&key);

        cairn_node::keystore::generate_sealed(&key, OP_PASS, REC_CODE).unwrap();
        let public = cairn_node::keystore::generate_unwrap_sealed(&unwrap, OP_PASS, REC_CODE)
            .expect("provision the node's custody key");
        let sk = cairn_node::keystore::load(&key, Some(OP_PASS)).unwrap();
        // The exact bytes on disk BEFORE the call. Comparing the whole sealed bundle (not
        // just the recovered secret) is deliberate: a re-seal under a fresh salt/nonce would
        // recover the same secret while still having rewritten the operator's file, and the
        // recovery code they wrote down would no longer be the one it is sealed under.
        let before = std::fs::read(&unwrap).unwrap();

        // `None` for the registration: this branch never writes, so it does not need the
        // pre-write comparison — the registrar downstream IS an adequate backstop when
        // nothing has been put on disk yet.
        let secret = resolve_or_adopt_unwrap_secret(&unwrap, &key, Some(OP_PASS), &sk, None)
            .expect("an existing custody key must be loaded, not replaced");

        assert_eq!(
            cairn_event::seal::unwrap_public(&secret),
            public,
            "the secret returned must be the one already on disk — anything else would be a \
             key that opens none of this node's existing event_dek rows"
        );
        assert_eq!(
            std::fs::read(&unwrap).unwrap(),
            before,
            "the file must be byte-identical afterwards: this command is IDEMPOTENT, and a \
             rewrite here is unrecoverable data loss the registrar cannot catch (it is only \
             consulted after the write)"
        );
    }

    #[test]
    fn a_missing_unwrap_key_is_adopted_and_written() {
        // The other direction — the ADR-0066 decision-5 migration. Without this, the test
        // above would pass just as well against a function that never wrote anything.
        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("node.key");
        let unwrap = cairn_node::keystore::unwrap_key_path_for(&key);

        cairn_node::keystore::generate_sealed(&key, OP_PASS, REC_CODE).unwrap();
        let sk = cairn_node::keystore::load(&key, Some(OP_PASS)).unwrap();
        assert!(
            !unwrap.exists(),
            "precondition: a node that predates ADR-0066"
        );

        // `None`: a pre-ADR-0066 node has registered nothing this adoption could contradict.
        let secret = resolve_or_adopt_unwrap_secret(&unwrap, &key, Some(OP_PASS), &sk, None)
            .expect("a node with no custody key must adopt its derived one");

        assert!(unwrap.exists(), "the adopted secret must be persisted");
        assert_eq!(
            secret,
            cairn_node::keystore::adopt_derived_unwrap_secret(&sk),
            "it must adopt the secret this node's existing event_dek rows are ALREADY \
             wrapped to — minting a fresh one here would orphan every sealed body it has"
        );
        // And it must be readable back under the operator's secret, or the node could not
        // open its own custody after a restart.
        assert_eq!(
            cairn_node::keystore::load_unwrap_secret(&unwrap, Some(OP_PASS)).unwrap(),
            secret
        );
    }

    // --- ADR-0066: `cp node.key node.key.unwrap` must be refused, not registered ---
    //
    // The two files are byte-format indistinguishable, so a swapped one unseals cleanly
    // and every surface reports success while the node's custody key silently becomes its
    // signing seed. These three tests pin the refusal AND both legitimate cases, because a
    // check that refused everything would look identical to a working one on the first
    // test alone. House rule 6 throughout: every byte of key material here is computed at
    // runtime, never a literal.

    /// A key file's operator secrets, derived at runtime. Not cryptographic material
    /// itself (they are passphrases feeding Argon2), but kept in one place so each test
    /// reads as "seal under the node's two secrets" rather than restating them.
    const OP_PASS: &str = "op-passphrase-for-the-test-node";
    const REC_CODE: &str = "recovery-code-for-the-test-node";

    #[test]
    fn a_copy_of_the_signing_key_is_refused_as_an_unwrap_key() {
        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("node.key");
        let unwrap = cairn_node::keystore::unwrap_key_path_for(&key);

        // A real sealed signing key, then the accident: the same file copied to the
        // sibling path the unwrap key lives at.
        cairn_node::keystore::generate_sealed(&key, OP_PASS, REC_CODE).unwrap();
        std::fs::copy(&key, &unwrap).unwrap();
        let sk = cairn_node::keystore::load(&key, Some(OP_PASS)).unwrap();

        let err = load_unwrap_secret_or_refuse_swapped_file(&unwrap, &key, Some(OP_PASS), &sk)
            .expect_err(
                "a copy of the signing key unseals cleanly — the whole hazard — so it must \
                 be caught by comparison, not by the unseal failing",
            );
        let msg = format!("{err:#}");
        assert!(
            msg.contains("IS this node's signing key"),
            "the refusal must name the likely cause, not just fail: {msg}"
        );
        assert!(
            msg.contains(&unwrap.display().to_string()),
            "the refusal must name the offending file so the operator can act on it: {msg}"
        );
    }

    #[test]
    fn a_freshly_generated_unwrap_key_is_accepted() {
        // Positive control 1: the `init` shape. Without this the refusal above would pass
        // just as happily against a predicate that rejected every unwrap key in existence.
        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("node.key");
        let unwrap = cairn_node::keystore::unwrap_key_path_for(&key);

        cairn_node::keystore::generate_sealed(&key, OP_PASS, REC_CODE).unwrap();
        cairn_node::keystore::generate_unwrap_sealed(&unwrap, OP_PASS, REC_CODE).unwrap();
        let sk = cairn_node::keystore::load(&key, Some(OP_PASS)).unwrap();

        load_unwrap_secret_or_refuse_swapped_file(&unwrap, &key, Some(OP_PASS), &sk)
            .expect("a generated unwrap key is independent of the seed and must be accepted");
    }

    #[test]
    fn an_adopted_pre_adr0066_unwrap_key_is_accepted() {
        // Positive control 2, and the one that could actually go wrong: the ADR-0066
        // decision-5 migration writes the HKDF *derivation* of the signing seed. It is
        // derived FROM the seed but is never equal to it, so it must pass — a check that
        // rejected it would make every pre-ADR-0066 node unmigratable, which is the
        // false-positive with real consequences.
        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("node.key");
        let unwrap = cairn_node::keystore::unwrap_key_path_for(&key);

        cairn_node::keystore::generate_sealed(&key, OP_PASS, REC_CODE).unwrap();
        let sk = cairn_node::keystore::load(&key, Some(OP_PASS)).unwrap();
        let adopted = cairn_node::keystore::adopt_derived_unwrap_secret(&sk);
        cairn_node::keystore::write_unwrap_sealed(&unwrap, &adopted, OP_PASS, REC_CODE).unwrap();

        let loaded = load_unwrap_secret_or_refuse_swapped_file(&unwrap, &key, Some(OP_PASS), &sk)
            .expect("the adoption migration's own output must not read as a swapped file");
        assert_eq!(
            loaded, adopted,
            "the loader must hand back the adopted secret unchanged — a rewrap here would \
             orphan every existing event_dek row"
        );
    }

    // --- restore must not clobber a LIVE node's custody key (review finding I2) ---
    //
    // The scenario is a machine already running a node, and an operator restoring a
    // DIFFERENT node on it with the default `--key` but a fresh `--conn`. The enrolled-DB
    // fence does not fire (the database really is fresh), so only this check stands between
    // that operator and permanently orphaning a live clinic's entire sealed record.

    #[test]
    fn restore_refuses_to_overwrite_a_live_nodes_unwrap_key() {
        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("node.key");
        let unwrap = cairn_node::keystore::unwrap_key_path_for(&key);
        // A REAL live custody key, written by the production provisioning path.
        cairn_node::keystore::generate_unwrap_sealed(&unwrap, OP_PASS, REC_CODE).unwrap();

        let msg = refuse_restore_beside_a_live_unwrap_key(&unwrap)
            .expect_err("restoring over a live custody key is unrecoverable data loss")
            .to_string();
        assert!(
            msg.contains(&unwrap.display().to_string()),
            "the refusal must name the file, or the operator cannot act on it: {msg}"
        );
        assert!(
            msg.contains("--key"),
            "and must name the remedy — a different --key path: {msg}"
        );
        assert!(
            unwrap.exists(),
            "the check must not have touched the file it is protecting"
        );
    }

    #[test]
    fn the_leftover_remedy_claims_no_sealing_it_cannot_know_about() {
        // #596: under `--insecure-plaintext` the leftover is NOT sealed and no recovery code was
        // printed, so a refusal saying it is sealed under "the recovery code that attempt printed"
        // is false for every scripted drill. The remedy must hold in both modes.
        let dir = tempfile::tempdir().unwrap();
        let unwrap = cairn_node::keystore::unwrap_key_path_for(&dir.path().join("node.key"));
        cairn_node::keystore::generate_unwrap_plaintext(&unwrap).unwrap();
        let msg = refuse_restore_beside_a_live_unwrap_key(&unwrap)
            .expect_err("a leftover still blocks the restore")
            .to_string();
        assert!(
            msg.contains("leftover of an earlier attempt") && msg.contains("move it aside"),
            "the leftover case and its remedy are still named: {msg}"
        );
        assert!(
            !msg.contains("sealed under") && !msg.contains("recovery code"),
            "no claim about how the leftover was written — it may be plaintext: {msg}"
        );
    }

    #[test]
    fn a_clinical_fault_names_the_custody_key_a_retry_must_move_aside() {
        // #596: attempt 1 installed `<key>.unwrap` before the clinical apply failed, and the
        // retry's pre-flight refuses to run beside it. "Restore again" alone is a detour.
        let dir = tempfile::tempdir().unwrap();
        let unwrap = cairn_node::keystore::unwrap_key_path_for(&dir.path().join("node.key"));
        cairn_node::keystore::generate_unwrap_plaintext(&unwrap).unwrap();
        let msg = format!(
            "{:#}",
            name_leftover_unwrap_key(anyhow::anyhow!("the disk filled"), &unwrap)
        );
        assert!(msg.contains("the disk filled"), "the cause is kept: {msg}");
        assert!(
            msg.contains(&unwrap.display().to_string()) && msg.contains("move"),
            "the leftover is named with its remedy: {msg}"
        );
    }

    #[test]
    fn a_clinical_fault_before_custody_was_installed_names_no_file() {
        // Positive control: when no key was installed there is nothing to move, and naming a file
        // that is not there would send the operator hunting for it.
        let dir = tempfile::tempdir().unwrap();
        let unwrap = dir.path().join("node.key.unwrap");
        let msg = format!(
            "{:#}",
            name_leftover_unwrap_key(anyhow::anyhow!("the disk filled"), &unwrap)
        );
        assert_eq!(msg, "the disk filled");
    }

    #[test]
    fn a_clinical_fault_whose_key_check_fails_claims_no_installed_key() {
        // The existence check can itself fail on the same failing machine. Then the message must
        // not assert "the custody key this attempt installed" — it may never have been written —
        // and must carry the check's own error. A path UNDER a regular file fails with ENOTDIR.
        let dir = tempfile::tempdir().unwrap();
        let not_a_dir = dir.path().join("plain-file");
        std::fs::write(&not_a_dir, b"x").unwrap();
        let unwrap = not_a_dir.join("node.key.unwrap");
        let msg = format!(
            "{:#}",
            name_leftover_unwrap_key(anyhow::anyhow!("the disk filled"), &unwrap)
        );
        assert!(msg.contains("the disk filled"), "the cause is kept: {msg}");
        assert!(
            msg.contains(&unwrap.display().to_string()) && msg.contains("could not be checked"),
            "the uncertainty is stated, naming the path: {msg}"
        );
        assert!(
            !msg.contains("this attempt installed."),
            "no claim that a key was installed: {msg}"
        );
    }

    #[test]
    fn restore_proceeds_on_a_machine_with_no_unwrap_key() {
        // Positive control: the ordinary disaster-recovery case is a bare machine. Without
        // this, a check that refused unconditionally would look identical to a working one.
        let dir = tempfile::tempdir().unwrap();
        refuse_restore_beside_a_live_unwrap_key(&dir.path().join("node.key.unwrap"))
            .expect("a bare machine is exactly what restore is for");
    }

    // --- #502 item 1: a present-but-unreadable export must not render as "no export" ---
    //
    // The restore door fences closed behind the operator (`finalize_identity` writes
    // `local_node`, and a second restore into an enrolled database is refused), so there is
    // no free second attempt. A permissions error, an I/O error or a vanished mount that
    // renders identically to "no export was written" therefore costs the operator their
    // custody permanently, silently, at the worst possible moment.

    #[test]
    fn an_absent_export_is_silent_because_absence_is_legitimate() {
        // The positive control, and it must come first: restoring from events alone is a
        // supported outcome (a node that never ran `backup` with an escrow). If this
        // classified as a warning, every honest restore would cry wolf.
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(
            read_optional_sibling(&dir.path().join("cairn.medium.localstate")),
            SiblingRead::Absent
        ));
    }

    #[test]
    fn a_readable_export_comes_back_whole() {
        // The other positive control: the classifier must still deliver the bytes, or the
        // silence/warning split above would be the only thing it ever got right.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cairn.medium.localstate");
        let contents = b"CAIRNL1\n-not-really-a-container-but-these-bytes-must-arrive".to_vec();
        std::fs::write(&path, &contents).unwrap();
        match read_optional_sibling(&path) {
            SiblingRead::Present(bytes) => assert_eq!(bytes, contents),
            other => panic!("a readable file must be Present, got {other:?}"),
        }
    }

    #[test]
    fn a_present_but_unreadable_export_is_reported_not_swallowed() {
        // A directory at the export path is a portable stand-in for "present, but the read
        // fails": every platform we build on refuses to `read` a directory, and unlike a
        // chmod-based fixture it does not silently become readable when the suite runs as
        // root (in CI, or in a container).
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cairn.medium.localstate");
        std::fs::create_dir(&path).unwrap();
        match read_optional_sibling(&path) {
            SiblingRead::Unreadable(e) => assert_ne!(
                e.kind(),
                std::io::ErrorKind::NotFound,
                "only a genuine NotFound may be treated as absence"
            ),
            other => panic!(
                "a present-but-unreadable export must be distinguishable from an absent \
                 one — that indistinguishability IS #502 item 1; got {other:?}"
            ),
        }
    }
    // --- I5: a custody-file existence check must FAIL CLOSED on an unreadable path ---
    //
    // `Path::exists()` is `fs::metadata(..).is_ok()`, so it answers `false` for EIO, ESTALE
    // (a stale NFS handle on a NAS-mounted key directory), ELOOP and ENOTDIR — not only for
    // ENOENT. Every custody caller uses that `false` as permission to WRITE, so an
    // unreadable path becomes a licence to overwrite the very file the check protects. This
    // is the same rule `keystore::key_at_rest_state` and `read_optional_sibling`
    // already follow: "cannot read" is not "absent".

    /// A path guaranteed to fail `stat()` with something OTHER than `NotFound`: a child of
    /// a REGULAR FILE, which every platform we build on rejects with ENOTDIR. Portable, and
    /// unlike a `chmod` fixture it does not quietly become readable when the suite runs as
    /// root (CI, containers).
    fn a_path_that_cannot_be_stated(dir: &std::path::Path) -> std::path::PathBuf {
        let file = dir.join("a-regular-file");
        std::fs::write(&file, b"not a directory").unwrap();
        file.join("node.key.unwrap")
    }

    #[test]
    fn an_unstattable_custody_path_is_an_error_never_an_absence() {
        let dir = tempfile::tempdir().unwrap();
        let path = a_path_that_cannot_be_stated(dir.path());
        assert!(
            !path.exists(),
            "precondition: `Path::exists()` fails OPEN here — it reports the same `false` it \
             reports for a genuinely absent file, which IS the defect"
        );
        assert!(
            custody_file_exists(&path).is_err(),
            "a path we cannot stat must be an error, not a licence to write a custody key"
        );
    }

    #[test]
    fn custody_file_exists_still_answers_the_two_ordinary_questions() {
        // Positive controls: a checker that erred on everything would satisfy the test
        // above while breaking every real `init` and every real `restore`.
        let dir = tempfile::tempdir().unwrap();
        let present = dir.path().join("node.key.unwrap");
        std::fs::write(&present, b"anything at all").unwrap();
        assert!(custody_file_exists(&present).unwrap(), "a real file exists");
        assert!(
            !custody_file_exists(&dir.path().join("nope")).unwrap(),
            "and a genuinely absent one does not"
        );
    }

    #[test]
    fn establish_local_state_key_refuses_an_unstattable_sidecar_rather_than_writing_over_it() {
        // #509. The explicit `establish-local-state-key` verb (`overwrite = false`) promises
        // the operator it will never clobber a working escrow. With `Path::exists()` an
        // unstattable sidecar (EIO, a stale NFS handle, ENOTDIR) read as "absent", so the
        // verb went on to mint a new LSK under a new recovery code and write it over the
        // one the operator has written down. The refusal must come from the EXISTENCE
        // check — naming the unanswered question — not from a later write failing by luck.
        let dir = tempfile::tempdir().unwrap();
        let key_path = a_path_that_cannot_be_stated(dir.path());
        let msg = format!(
            "{:#}",
            establish_local_state_escrow(&key_path, "op-pass", "recovery", false)
                .expect_err("an unanswerable existence question must stop the verb")
        );
        assert!(
            msg.contains("cannot tell whether"),
            "the refusal must name the unanswered question, not a downstream write error: {msg}"
        );
    }

    #[test]
    fn establish_local_state_key_still_refuses_a_present_sidecar_and_leaves_it_untouched() {
        // Positive control for the test above: the ordinary "an escrow is already here"
        // refusal must survive the fail-closed rewrite, byte-for-byte on disk.
        let dir = tempfile::tempdir().unwrap();
        let key_path = dir.path().join("node.key");
        let sidecar = cairn_node::localstate::lsk_sidecar_path_for(&key_path);
        std::fs::write(&sidecar, b"an escrow the operator relies on").unwrap();
        let msg = format!(
            "{:#}",
            establish_local_state_escrow(&key_path, "op-pass", "recovery", false)
                .expect_err("a present sidecar must be refused")
        );
        assert!(msg.contains("already exists"), "{msg}");
        assert_eq!(
            std::fs::read(&sidecar).unwrap(),
            b"an escrow the operator relies on",
            "the refused verb must not have written anything"
        );
    }

    #[test]
    fn the_restore_refusal_fails_closed_on_an_unstattable_path() {
        // The restore arm is the site where failing open costs a LIVE clinic its custody:
        // `Path::exists()` says `false`, restore proceeds, and step 6 writes over the
        // running node's `<key>.unwrap`.
        let dir = tempfile::tempdir().unwrap();
        let path = a_path_that_cannot_be_stated(dir.path());
        let msg = format!(
            "{:#}",
            refuse_restore_beside_a_live_unwrap_key(&path)
                .expect_err("an unanswerable question must stop the restore, not wave it through")
        );
        assert!(
            msg.contains("cannot tell whether"),
            "the refusal must name the UNANSWERED question rather than pretend absence: {msg}"
        );
    }

    #[test]
    fn the_init_refusal_fails_closed_on_an_unstattable_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = a_path_that_cannot_be_stated(dir.path());
        let msg = format!(
            "{:#}",
            refuse_to_replace_existing_unwrap_key(&path)
                .expect_err("`init` must not mint a replacement key over a path it cannot read")
        );
        assert!(
            msg.contains("cannot tell whether"),
            "the refusal must name the UNANSWERED question rather than pretend absence: {msg}"
        );
    }

    // --- #502 item 3 / I4: a corrupt `.lsk` must not be diagnosed as an absent one ---
    //
    // The two need different words because they need different REMEDIES: the absent branch
    // names `establish-local-state-key`, and that command refuses while a file is there. An
    // operator told "absent" therefore bounces between two refusals while every nightly
    // backup leaves this node's custody key at home.

    #[test]
    fn an_absent_escrow_sidecar_is_absent() {
        // Positive control first: a node that never ran `establish-local-state-key` is an
        // ordinary, supported state, and must not be dressed up as corruption.
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(
            read_escrow_sidecar(&dir.path().join("node.key.lsk")),
            EscrowRead::Absent
        ));
    }

    #[test]
    fn a_good_escrow_sidecar_parses() {
        // The other positive control: without it, a classifier that called everything
        // unusable would satisfy the corruption test below and break every real backup.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("node.key.lsk");
        let wraps = cairn_node::localstate::establish_lsk(OP_PASS, REC_CODE).unwrap();
        std::fs::write(&path, cairn_node::localstate::serialize_sidecar(&wraps)).unwrap();
        assert!(matches!(read_escrow_sidecar(&path), EscrowRead::Ready(_)));
    }

    #[test]
    fn a_bit_rotted_escrow_sidecar_is_unusable_not_absent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("node.key.lsk");
        std::fs::write(&path, b"CAIRNX1 but the rest of me is noise").unwrap();
        match read_escrow_sidecar(&path) {
            EscrowRead::Unusable(why) => assert!(
                !why.is_empty(),
                "the class must carry WHY: 'unreadable' and 'unparseable' send the operator \
                 to different diagnostics even though they share a remedy"
            ),
            other => panic!(
                "a present-but-corrupt sidecar reported as anything else sends the operator \
                 to a remedy that refuses; got {}",
                match other {
                    EscrowRead::Absent => "Absent",
                    EscrowRead::Ready(_) => "Ready",
                    EscrowRead::Unusable(_) => unreachable!(),
                }
            ),
        }
    }

    #[test]
    fn an_unreadable_escrow_sidecar_is_unusable_not_absent() {
        // A directory at the sidecar path: the same portable "present but the read fails"
        // stand-in the export classifier uses, and root-proof.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("node.key.lsk");
        std::fs::create_dir(&path).unwrap();
        assert!(matches!(
            read_escrow_sidecar(&path),
            EscrowRead::Unusable(_)
        ));
    }

    // --- #502 item 4: an unsigned capture must say WHY the key did not load ---
    //
    // `backup` used to load the key with `.ok()`, so every failure became one `None` and one
    // remedy: "set CAIRN_KEY_PASSPHRASE". That is the right advice for exactly ONE cause (a
    // sealed key and no secret) and wrong for every other: an operator whose passphrase was
    // rotated has already set it, and a corrupt keystore is a far larger emergency than an
    // unsigned marker. Each test loads a REAL key file so the errors are the ones `backup`
    // actually meets, not hand-built stand-ins.

    #[test]
    fn a_sealed_key_with_no_secret_is_told_to_supply_one() {
        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("node.key");
        cairn_node::keystore::generate_sealed(&key, OP_PASS, REC_CODE).unwrap();
        let err = cairn_node::keystore::load(&key, None).unwrap_err();
        let cause = unsigned_capture_cause(Some(&err), &key);
        assert!(
            cause.contains("no passphrase was supplied") && cause.contains("CAIRN_KEY_PASSPHRASE"),
            "the one cause whose remedy IS 'set the passphrase' must still name it: {cause}"
        );
    }

    #[test]
    fn a_wrong_passphrase_is_not_told_to_set_one() {
        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("node.key");
        cairn_node::keystore::generate_sealed(&key, OP_PASS, REC_CODE).unwrap();
        let err = cairn_node::keystore::load(&key, Some("a-rotated-or-mistyped-one")).unwrap_err();
        let cause = unsigned_capture_cause(Some(&err), &key);
        assert!(
            cause.contains("could NOT be loaded") && cause.contains("wrong passphrase"),
            "a supplied-but-failing secret must name the load error itself: {cause}"
        );
        assert!(
            !cause.contains("no passphrase was supplied"),
            "the operator DID supply one; telling them to set it is the #502 defect: {cause}"
        );
        assert!(
            cause.contains(&key.display().to_string()),
            "and name which key file failed: {cause}"
        );
    }

    #[test]
    fn a_missing_key_file_is_named_as_missing_not_as_a_passphrase_problem() {
        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("node.key");
        let err = cairn_node::keystore::load(&key, None).unwrap_err();
        let cause = unsigned_capture_cause(Some(&err), &key);
        assert!(
            cause.contains("could NOT be loaded") && !cause.contains("no passphrase was supplied"),
            "a missing keystore is not a missing passphrase: {cause}"
        );
    }

    #[test]
    fn a_loaded_key_over_an_unchanged_log_is_not_told_to_set_the_passphrase() {
        // `None` = the key LOADED. The marker judges the whole medium, so a run that appended
        // nothing leaves an earlier unsigned medium unsigned. The operator who just set the
        // passphrase correctly must not be told to set it again (pre-PR review finding).
        let cause = unsigned_capture_cause(None, std::path::Path::new("node.key"));
        assert!(
            cause.contains("DID load") && cause.contains("appended nothing"),
            "{cause}"
        );
        assert!(!cause.contains("CAIRN_KEY_PASSPHRASE"), "{cause}");
    }

    // --- I1: adoption must not WRITE a key the registrar is going to refuse ---
    //
    // The adopt branch mints the pre-ADR-0066 DERIVED secret and writes it, and the write
    // happens BEFORE `cairn_register_unwrap_key` is ever called. On a node provisioned
    // AFTER ADR-0066 — whose registered key is GENERATED, independent of the seed — the
    // derived secret is simply the wrong key, and a registrar refusing it afterwards does
    // not un-write the file. The bogus file then makes `status` read healthy (it only
    // checks parseability), and a later database recreation lets a re-run register the
    // derived key for good, foreclosing the real one forever. So the comparison has to
    // happen on THIS side of the write — the same asymmetry the replace direction already
    // reasons about.

    #[test]
    fn adoption_refuses_a_key_that_contradicts_the_registration_before_writing() {
        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("node.key");
        let unwrap = cairn_node::keystore::unwrap_key_path_for(&key);
        cairn_node::keystore::generate_sealed(&key, OP_PASS, REC_CODE).unwrap();
        let sk = cairn_node::keystore::load(&key, Some(OP_PASS)).unwrap();

        // A node provisioned AFTER ADR-0066: its registered key is GENERATED, independent
        // of the signing seed. Mint one exactly as `init` does — into a scratch path, then
        // forget that file. That is the disaster state this test is about: the registered
        // key is alive in the database and the custody file is gone from the disk.
        let scratch = dir.path().join("the-real-custody-key");
        let registered =
            cairn_node::keystore::generate_unwrap_sealed(&scratch, OP_PASS, REC_CODE).unwrap();
        assert!(!unwrap.exists(), "precondition: the custody file is gone");

        let err = resolve_or_adopt_unwrap_secret(
            &unwrap,
            &key,
            Some(OP_PASS),
            &sk,
            Some(registered.as_bytes()),
        )
        .expect_err(
            "adopting the DERIVED secret here writes a key that opens none of this \
                     node's event_dek rows, and the registrar refuses it only afterwards",
        );

        assert!(
            !unwrap.exists(),
            "the refusal must land BEFORE the write — a bogus file on disk makes `status` \
             read healthy and lets a later database recreation register it permanently"
        );
        let msg = format!("{err:#}");
        assert!(
            msg.contains(&unwrap.display().to_string()),
            "the operator must be told which file is missing: {msg}"
        );
        assert!(
            msg.contains("ALREADY REGISTERED"),
            "and what it is being measured against: {msg}"
        );
        assert!(
            msg.contains(&hex::encode(registered.as_bytes())),
            "the registered key must be named, so the operator can recognise which custody \
             file they are hunting for: {msg}"
        );
    }

    #[test]
    fn adoption_proceeds_when_the_registered_key_is_the_derived_one() {
        // The ADR-0066 decision-5 migration itself: a pre-ADR-0066 node whose registered
        // key IS the HKDF derivation of its signing seed. This is the case the whole adopt
        // branch exists for, so a comparison that blocked it would be worse than none.
        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("node.key");
        let unwrap = cairn_node::keystore::unwrap_key_path_for(&key);
        cairn_node::keystore::generate_sealed(&key, OP_PASS, REC_CODE).unwrap();
        let sk = cairn_node::keystore::load(&key, Some(OP_PASS)).unwrap();
        let derived_public = cairn_event::seal::unwrap_public(
            &cairn_node::keystore::adopt_derived_unwrap_secret(&sk),
        );

        resolve_or_adopt_unwrap_secret(
            &unwrap,
            &key,
            Some(OP_PASS),
            &sk,
            Some(derived_public.as_bytes()),
        )
        .expect("a pre-ADR-0066 node must still be able to adopt its own derived key");
        assert!(unwrap.exists(), "and the adopted secret must be persisted");
    }

    #[test]
    fn adoption_proceeds_when_nothing_is_registered_yet() {
        // The other legitimate shape, and the one the command's own doc names: a recreated
        // database beside a node that has not registered anything. Nothing to contradict,
        // so nothing to refuse.
        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("node.key");
        let unwrap = cairn_node::keystore::unwrap_key_path_for(&key);
        cairn_node::keystore::generate_sealed(&key, OP_PASS, REC_CODE).unwrap();
        let sk = cairn_node::keystore::load(&key, Some(OP_PASS)).unwrap();

        resolve_or_adopt_unwrap_secret(&unwrap, &key, Some(OP_PASS), &sk, None)
            .expect("an empty registrar contradicts nothing");
        assert!(unwrap.exists());
    }

    // --- I1 (second half): `status` must not call a MISMATCHED custody file healthy ---
    //
    // `key_at_rest_state` only asks whether the file PARSES, so a file holding the wrong
    // key reported as "registered" is indistinguishable from a healthy node — which is what
    // let the bogus adopted file above hide. Comparing the file's public half against the
    // registered one is the only thing that tells them apart, and where `status` cannot do
    // the comparison it must say so rather than imply a match it never checked.

    #[test]
    fn a_plaintext_custody_file_is_confirmed_against_the_registration() {
        let dir = tempfile::tempdir().unwrap();
        let unwrap = dir.path().join("node.key.unwrap");
        let public = cairn_node::keystore::generate_unwrap_plaintext(&unwrap).unwrap();
        assert_eq!(
            classify_custody_registration(&unwrap, Some(public.as_bytes()), None),
            CustodyRegistration::ConfirmedMatch
        );
    }

    #[test]
    fn a_custody_file_holding_a_different_key_classifies_as_a_mismatch() {
        let dir = tempfile::tempdir().unwrap();
        let unwrap = dir.path().join("node.key.unwrap");
        cairn_node::keystore::generate_unwrap_plaintext(&unwrap).unwrap();
        // A DIFFERENT key is registered — the state `establish-unwrap-key` used to be able
        // to create, and one a restore from the wrong medium can still reach.
        let other =
            cairn_node::keystore::generate_unwrap_plaintext(&dir.path().join("other")).unwrap();
        assert_eq!(
            classify_custody_registration(&unwrap, Some(other.as_bytes()), None),
            CustodyRegistration::Mismatch
        );
    }

    #[test]
    fn a_sealed_custody_file_without_the_passphrase_is_unverified_not_confirmed() {
        let dir = tempfile::tempdir().unwrap();
        let unwrap = dir.path().join("node.key.unwrap");
        let public =
            cairn_node::keystore::generate_unwrap_sealed(&unwrap, OP_PASS, REC_CODE).unwrap();
        assert_eq!(
            classify_custody_registration(&unwrap, Some(public.as_bytes()), None),
            CustodyRegistration::Unverified,
            "`status` never prompts, so a sealed file it cannot open must say `unverified` \
             rather than claim a match it did not check"
        );
        assert_eq!(
            classify_custody_registration(&unwrap, Some(public.as_bytes()), Some(OP_PASS)),
            CustodyRegistration::ConfirmedMatch,
            "…and with the passphrase in hand it CAN check, so it must"
        );
    }

    #[test]
    fn an_empty_registrar_classifies_as_not_registered() {
        let dir = tempfile::tempdir().unwrap();
        let unwrap = dir.path().join("node.key.unwrap");
        cairn_node::keystore::generate_unwrap_plaintext(&unwrap).unwrap();
        assert_eq!(
            classify_custody_registration(&unwrap, None, None),
            CustodyRegistration::NotRegistered
        );
    }

    #[test]
    fn a_mismatched_custody_file_does_not_read_as_healthy() {
        let path = std::path::Path::new("/nodes/a/node.key.unwrap");
        let line = unwrap_key_status_line(
            &cairn_node::keystore::KeyAtRest::Sealed {
                dual_recipient: true,
            },
            &CustodyRegistration::Mismatch,
            path,
        );
        assert!(
            line.contains("MISMATCH"),
            "a file that is not the registered key is a distinct disaster and must say so: \
             {line}"
        );
        assert!(
            line.contains(&path.display().to_string()),
            "and must name the file: {line}"
        );
        assert!(
            line.contains("Do NOT run"),
            "and must warn off `establish-unwrap-key`, which would foreclose the real key \
             permanently on a singleton registrar: {line}"
        );
    }

    /// Review finding C1 — the spent-attempts line must NOT claim the export is intact.
    ///
    /// `parse_container` checks the `CAIRNL1` magic and the CBOR frame and stops there, so a
    /// damaged sealed body and a mistyped recovery code produce the identical `None` (proved
    /// in `tests/localstate.rs::ciphertext_damage_is_indistinguishable_from_a_wrong_recovery_code`).
    /// A line that picks one of the two sends an operator hunting a code they typed correctly
    /// and then spending a second superseding identity for nothing.
    #[test]
    fn the_spent_attempts_line_names_both_causes_and_claims_neither() {
        // The budget lives in the library since #572; imported here rather than at module
        // scope because this test module is its only consumer inside the binary.
        use cairn_node::restore::recovery_code::RECOVERY_CODE_ATTEMPTS;

        let path = std::path::Path::new("/var/lib/cairn/medium.cairnl1");
        let msg = unsealing_failed_cause(path, RECOVERY_CODE_ATTEMPTS);

        assert!(
            msg.contains(&path.display().to_string()),
            "must name the export: {msg}"
        );
        assert!(
            msg.contains(&RECOVERY_CODE_ATTEMPTS.to_string()),
            "must say how many attempts were spent: {msg}"
        );
        // THE POINT. The old wording asserted one cause as fact; both must now be offered.
        assert!(
            msg.contains("wrong"),
            "must offer the wrong-code cause: {msg}"
        );
        assert!(
            msg.contains("DAMAGED"),
            "must offer the damaged-export cause: {msg}"
        );
        assert!(
            !msg.contains("export itself is intact"),
            "must NOT claim the export is intact — this code cannot know that: {msg}"
        );
    }

    /// Review finding I2 — `init` must refuse a database that already registered custody,
    /// BEFORE it mints anything.
    ///
    /// The uncovered state: the `<key>.unwrap` file is gone but the database still holds the
    /// key every `event_dek` row is wrapped to. `refuse_to_replace_existing_unwrap_key` passes
    /// (the file really is absent), so without this second guard `init` overwrote the signing
    /// key, minted a fresh custody key, wrote it, and only then failed at the singleton
    /// registrar — with both files already replaced.
    #[test]
    fn init_refuses_when_a_custody_key_is_already_registered() {
        let unwrap_path = std::path::Path::new("/var/lib/cairn/node.key.unwrap");
        // House rule 6: derived at runtime, never a literal. Stands in for a registered
        // public half; its VALUE is irrelevant here — only its presence is.
        let registered: [u8; 32] =
            std::array::from_fn(|i| (i as u8).wrapping_mul(5).wrapping_add(2));

        let err = refuse_init_over_a_registered_custody_key(Some(&registered), unwrap_path)
            .expect_err("a registered custody key must stop `init` before it mints anything");
        let msg = format!("{err:#}");
        assert!(
            msg.contains(&hex::encode(registered)),
            "the refusal must name the key that is registered: {msg}"
        );
        assert!(
            msg.contains("establish-unwrap-key"),
            "and must name the command that is idempotent and correct here: {msg}"
        );

        // The ordinary pre-`init` state must pass, or `init` could never run at all — the
        // positive control without which the refusal above would be indistinguishable from
        // a function that refuses everything.
        refuse_init_over_a_registered_custody_key(None, unwrap_path)
            .expect("nothing registered is the ordinary pre-`init` state and must be allowed");
    }

    // --- I5: `verify-backup` may not report an all-clear it did not establish ---

    /// A present, well-framed export is reported WITHOUT implying its contents are good.
    ///
    /// This is the assertion that keeps the fix honest in the other direction: `verify-backup`
    /// holds no recovery code, so it cannot know whether the sealed body carries a custody
    /// key. Saying "export present ✓" would trade one false all-clear for a narrower one.
    #[test]
    fn a_framed_export_is_reported_without_claiming_its_contents() {
        let medium = std::path::Path::new("/mnt/backup/medium.cairnm1");
        let (line, fatal) = export_verdict_line(&ExportPresence::Framed, medium);
        assert!(!fatal, "a well-framed export is not a health-check failure");
        assert!(
            line.contains("NOT checked"),
            "must declare what it did not verify: {line}"
        );
        assert!(
            line.contains("no recovery code"),
            "and WHY it could not: {line}"
        );
    }

    /// An ABSENT export shouts but does not fail the check — a node that never ran
    /// `establish-local-state-key` legitimately has none, and this command cannot tell the two
    /// apart. What it must not do is stay silent, which is how a nightly backup degraded for
    /// months while `verify-backup` printed an all-clear.
    #[test]
    fn an_absent_export_is_loud_but_not_fatal() {
        let medium = std::path::Path::new("/mnt/backup/medium.cairnm1");
        let (line, fatal) = export_verdict_line(&ExportPresence::Absent, medium);
        assert!(
            !fatal,
            "absence is legitimate for a node with no escrow — it must not fail the check"
        );
        assert!(
            line.contains("NO export"),
            "but it must be unmissable: {line}"
        );
        assert!(
            line.contains("crypto-shredded") || line.contains("custody key"),
            "and must say what is actually lost, not merely that a file is missing: {line}"
        );
    }

    /// A present-but-broken export IS fatal: unambiguous damage, and `restore` will refuse to
    /// run against it, so a health check has to see it now rather than at the disaster.
    #[test]
    fn a_damaged_export_fails_the_check() {
        let medium = std::path::Path::new("/mnt/backup/medium.cairnm1");
        let (line, fatal) = export_verdict_line(
            &ExportPresence::Damaged("could not be read: permission denied".into()),
            medium,
        );
        assert!(fatal, "damage must fail the health check");
        assert!(
            line.contains("NOT 'no export was written'"),
            "and must not be mistakable for the absent case, whose remedy differs: {line}"
        );
    }

    /// The classifier's three answers over real files, so the rendering tests above are not
    /// pinning a shape nothing produces.
    #[test]
    fn classify_export_beside_medium_tells_the_three_states_apart() {
        let dir = tempfile::tempdir().unwrap();
        let medium = dir.path().join("medium.cairnm1");
        std::fs::write(&medium, b"not read by this classifier").unwrap();

        assert_eq!(
            classify_export_beside_medium(&medium),
            ExportPresence::Absent,
            "no sibling written yet"
        );

        let export = cairn_node::localstate::localstate_path_for(&medium);
        std::fs::write(&export, b"CAIRNL1 but not valid cbor").unwrap();
        assert!(
            matches!(
                classify_export_beside_medium(&medium),
                ExportPresence::Damaged(_)
            ),
            "a present, unparseable sibling is damage — never absence"
        );

        // A REAL container, built by the production sealer. House rule 6: the secrets are
        // Argon2 inputs derived here, not key material.
        let wraps = cairn_node::localstate::establish_lsk("op-pass", "REC-CODE").unwrap();
        let bytes = cairn_node::localstate::build_export_container(
            &wraps,
            "op-pass",
            &cairn_node::localstate::LocalState::empty(),
        )
        .unwrap();
        std::fs::write(&export, &bytes).unwrap();
        assert_eq!(
            classify_export_beside_medium(&medium),
            ExportPresence::Framed,
            "a genuine CAIRNL1 container must be recognised"
        );
    }

    // --- #559 items 1 and 3: an export failure is worded by WHERE it failed ---------------
    //
    // One sentence used to cover all of it: "local-state export skipped … set
    // CAIRN_KEY_PASSPHRASE". After the write that sentence is false twice over — the file is
    // on disk and the passphrase was right.

    /// A written export beside `<dir>/medium.cairnm1`, and the `<dir>/node.key` path whose
    /// sibling `backup-status.json` the ceremony updates. House rule 6: the two secrets are
    /// Argon2 inputs spelled here, not key material.
    fn a_written_export(dir: &std::path::Path) -> (Vec<u8>, PathBuf, PathBuf) {
        let wraps = cairn_node::localstate::establish_lsk("op-pass", "REC-CODE").unwrap();
        let container = cairn_node::localstate::build_export_container(
            &wraps,
            "op-pass",
            &cairn_node::localstate::LocalState::empty(),
        )
        .unwrap();
        let export_path = cairn_node::localstate::localstate_path_for(&dir.join("medium.cairnm1"));
        std::fs::write(&export_path, &container).unwrap();
        (container, export_path, dir.join("node.key"))
    }

    /// The backup health `backup_to` leaves behind, with no export coverage yet.
    fn health_before_the_export() -> cairn_node::backup::BackupHealth {
        cairn_node::backup::BackupHealth {
            version: 2,
            last_backup_unix: 1,
            medium_path: "/mnt/backup/medium.cairnm1".into(),
            medium_bytes: 1,
            node_events: 1,
            clinical_events: 1,
            clinical_watermark: Some(7),
            export_covers_seq: None,
            extra: Default::default(),
        }
    }

    /// The happy path, first: the control for the three failures below.
    #[test]
    fn a_verified_export_records_its_coverage() {
        let dir = tempfile::tempdir().unwrap();
        let (container, export_path, key) = a_written_export(dir.path());
        let health_path = cairn_node::backup::health_path_for(&key);
        cairn_node::backup::write_health(&health_path, &health_before_the_export()).unwrap();

        confirm_and_record_export(
            &container,
            &export_path,
            "op-pass",
            &key,
            cairn_node::backup::ExportOutcome::Written(7),
        )
        .expect("a sound export beside a sound sidecar must be recorded");
        assert_eq!(
            cairn_node::backup::read_health(&health_path)
                .unwrap()
                .export_covers_seq,
            Some(7)
        );
    }

    /// Item 1's worst case, a dying USB stick: what reads back is not what was written.
    #[test]
    fn a_corrupt_readback_is_reported_as_written_and_suspect_never_as_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let (container, export_path, key) = a_written_export(dir.path());
        let health_path = cairn_node::backup::health_path_for(&key);
        cairn_node::backup::write_health(&health_path, &health_before_the_export()).unwrap();
        // One flipped bit ON DISK, after the write — the device, not the sealer.
        let mut on_disk = container.clone();
        let last = on_disk.len() - 1;
        on_disk[last] ^= 0x01;
        std::fs::write(&export_path, &on_disk).unwrap();

        let failure = confirm_and_record_export(
            &container,
            &export_path,
            "op-pass",
            &key,
            cairn_node::backup::ExportOutcome::Written(7),
        )
        .expect_err("a readback that differs from what was written must fail");
        assert!(
            matches!(failure, ExportFailure::WrittenUnverified { .. }),
            "{failure:?}"
        );
        let warning = export_failure_warning(&failure);
        assert!(
            warning.contains("WRITTEN")
                && warning.contains(&export_path.display().to_string())
                && warning.contains("read-after-write"),
            "it must say the file is on disk, where, and what failed: {warning}"
        );
        assert!(
            !warning.contains("skipped") && !warning.contains("set CAIRN_KEY_PASSPHRASE"),
            "and must not send the operator after a passphrase that worked: {warning}"
        );
        assert_eq!(
            cairn_node::backup::read_health(&health_path)
                .unwrap()
                .export_covers_seq,
            None,
            "a corrupt export must not move the coverage figure"
        );
    }

    /// Item 3: a sidecar that is there and unreadable is not "an ordering bug", and the
    /// export — read back intact a moment earlier — was not "skipped".
    #[test]
    fn an_unreadable_health_sidecar_is_named_and_the_export_is_not_called_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let (container, export_path, key) = a_written_export(dir.path());
        let health_path = cairn_node::backup::health_path_for(&key);
        std::fs::write(&health_path, b"{ truncated").unwrap();

        let failure = confirm_and_record_export(
            &container,
            &export_path,
            "op-pass",
            &key,
            cairn_node::backup::ExportOutcome::Written(7),
        )
        .expect_err("coverage cannot be recorded in a sidecar that does not parse");
        assert!(
            matches!(failure, ExportFailure::CoverageNotRecorded { .. }),
            "{failure:?}"
        );
        let warning = export_failure_warning(&failure);
        assert!(
            warning.contains(&health_path.display().to_string())
                && warning.contains("is not readable backup-health JSON"),
            "it must name the sidecar and what is wrong with it: {warning}"
        );
        assert!(
            warning.contains("read back intact"),
            "and say what WAS established about the export: {warning}"
        );
        assert!(
            !warning.contains("STALE") && !warning.contains("INCOMPLETE"),
            "and must not guess a `verify-backup` verdict — over this sidecar it is neither: \
             {warning}"
        );
        assert!(
            !warning.contains("ordering bug")
                && !warning.contains("skipped")
                && !warning.contains("set CAIRN_KEY_PASSPHRASE"),
            "none of the three old diagnoses is true here: {warning}"
        );
    }

    /// "An ordering bug" is still said where it is true: no sidecar at all.
    #[test]
    fn an_absent_health_sidecar_is_still_called_an_ordering_bug() {
        let dir = tempfile::tempdir().unwrap();
        let (container, export_path, key) = a_written_export(dir.path());

        let failure = confirm_and_record_export(
            &container,
            &export_path,
            "op-pass",
            &key,
            cairn_node::backup::ExportOutcome::Written(7),
        )
        .expect_err("there is no sidecar to record coverage in");
        let warning = export_failure_warning(&failure);
        assert!(
            matches!(failure, ExportFailure::CoverageNotRecorded { .. })
                && warning.contains("ordering bug"),
            "{warning}"
        );
    }

    /// A failure to SEAL keeps the wording the CLI tests and operators know: it is the one
    /// stage where the passphrase is the remedy.
    #[test]
    fn a_failure_to_seal_is_still_export_skipped() {
        let warning =
            export_failure_warning(&ExportFailure::not_sealed(anyhow::anyhow!("no passphrase")));
        assert!(
            warning.contains("local-state export skipped: no passphrase")
                && warning.contains("set CAIRN_KEY_PASSPHRASE"),
            "{warning}"
        );
    }

    /// Item 1's scenario one step earlier: the device fails on the WRITE (no space, an I/O
    /// error). Nothing was sealed wrongly, so the passphrase is not the remedy here either.
    ///
    /// This pins the WARNING's text only. Which stage maps to which variant is the four
    /// `map_err`s in `seal_and_write_local_state_export`, which need a database to drive.
    #[test]
    fn the_not_written_warning_offers_no_passphrase_remedy() {
        let warning = export_failure_warning(&ExportFailure::not_written(anyhow::anyhow!(
            "writing /mnt/usb/medium.localstate: No space left on device"
        )));
        assert!(
            warning.contains("FAILED before it was safely written")
                && warning.contains("No space left on device"),
            "it must say the export cannot be relied on, and why: {warning}"
        );
        assert!(
            !warning.contains("NOT written"),
            "but not that nothing landed — a write failing after its rename leaves a file: \
             {warning}"
        );
        assert!(
            !warning.contains("CAIRN_KEY_PASSPHRASE") && !warning.contains("--passphrase"),
            "and must not offer the passphrase as the fix: {warning}"
        );
    }

    /// An export that moves no coverage figure (no custody key carried, or coverage not
    /// settled) has nothing to record, so a sidecar fault is not this run's to report — and
    /// must not print a promise that a later `backup` will credit this export.
    #[test]
    fn an_export_that_owes_no_coverage_does_not_touch_the_sidecar() {
        let dir = tempfile::tempdir().unwrap();
        let (container, export_path, key) = a_written_export(dir.path());
        let health_path = cairn_node::backup::health_path_for(&key);
        std::fs::write(&health_path, b"{ truncated").unwrap();

        confirm_and_record_export(
            &container,
            &export_path,
            "op-pass",
            &key,
            cairn_node::backup::ExportOutcome::Skipped,
        )
        .expect("with nothing to record, the sidecar is not read");
        assert_eq!(
            std::fs::read(&health_path).unwrap(),
            b"{ truncated",
            "and it is left exactly as it was"
        );
    }

    // --- I2: the old node's recovery code gets more than one keystroke's worth of chance ---
    //
    // The prompt lands AFTER `finalize_identity` has fenced the restore door, so a single
    // mistyped character used to cost the custody key outright — with the only remaining
    // option (restore again into a different fresh database, taking a second superseding
    // identity) stated nowhere.

    /// A real sealed `CAIRNL1` export the retry tests can try codes against. Every secret is
    /// derived at runtime (house rule 6); the bundle is the zero value, because these tests
    /// are about the PROMPT BUDGET, not the payload.
    fn a_sealed_export(op: &str, code: &str) -> cairn_node::localstate::SealedLocalState {
        let wraps = cairn_node::localstate::establish_lsk(op, code).unwrap();
        let bytes = cairn_node::localstate::build_export_container(
            &wraps,
            op,
            &cairn_node::localstate::LocalState::empty(),
        )
        .unwrap();
        cairn_node::localstate::parse_container(&bytes).unwrap()
    }

    #[test]
    fn a_mistyped_recovery_code_gets_another_attempt() {
        let sealed = a_sealed_export(OP_PASS, REC_CODE);
        let mut asked = 0;
        let out = unseal_local_state_with_retries(&sealed, 3, |_| {
            asked += 1;
            Ok(Zeroizing::new(if asked == 1 {
                "definitely-not-the-code".to_string()
            } else {
                REC_CODE.to_string()
            }))
        })
        .unwrap();
        assert!(
            out.is_some(),
            "one mistyped character must not cost a restored clinic its custody key"
        );
        assert_eq!(asked, 2, "and the loop must stop the moment a code works");
    }

    #[test]
    fn the_recovery_code_prompt_is_bounded() {
        // Bounded, not infinite: an unattended restore must not hang forever on a prompt,
        // and an operator who does not have the code needs to be told what they have lost
        // rather than asked a fourth time.
        let sealed = a_sealed_export(OP_PASS, REC_CODE);
        let mut asked = 0;
        let out = unseal_local_state_with_retries(&sealed, 3, |_| {
            asked += 1;
            Ok(Zeroizing::new("still not the code".to_string()))
        })
        .unwrap();
        assert!(out.is_none(), "three wrong codes is a failure, not a hang");
        assert_eq!(asked, 3, "and exactly the budget it was given, no more");
    }

    #[test]
    fn a_prompt_that_cannot_be_read_stops_immediately() {
        // The scripted-restore shape: `rpassword::prompt_password` fails on any non-tty.
        // Retrying a prompt that cannot be READ would spin the same error three times and
        // tell the operator nothing new, so an `Err` from `ask` propagates at once.
        let sealed = a_sealed_export(OP_PASS, REC_CODE);
        let mut asked = 0;
        let err = unseal_local_state_with_retries(&sealed, 3, |_| {
            asked += 1;
            Err(anyhow::anyhow!("not a tty"))
        })
        .expect_err("an unreadable prompt is an error, not a wrong guess");
        assert_eq!(asked, 1, "no point re-asking a prompt that cannot be read");
        assert!(format!("{err:#}").contains("not a tty"));
    }

    /// Only a judgement that took effect reads as a plain success. An unlink that leaves the
    /// charts joined through a third chart must not print "unlinked"; a judgement a later
    /// one outranks must print neither verb nor the (false) "unlink that link too".
    #[test]
    fn link_and_unlink_report_says_what_the_judgement_did() {
        use cairn_node::chart_link::{LinkEffect, LinkOutcome, LinkVerb};
        let id = |n: u128| Uuid::from_u128(n);
        let (a, b, c) = (id(1), id(2), id(3));
        // Filed under `b`; `record_of` is the chart judged from — `b` itself unless a test
        // says otherwise.
        let judged_from = |record_of: Uuid, members: Vec<Uuid>, effect, resolved| LinkOutcome {
            event_id: id(9),
            proposal_resolved: resolved,
            filed_under: cairn_node::chart_link::FiledUnder::Subject(b),
            record_of,
            charts: cairn_medication_view::ChartSet::new(members).unwrap(),
            effect,
        };
        let outcome = |members, effect, resolved| judged_from(b, members, effect, resolved);
        let filed_line = format!("the judgement is filed under chart {b}");

        // Judged from a THIRD chart `c` (#699 (a)): the record shown is `c`'s, and a further
        // line says where the event is filed.
        let joined = super::chart_judgement_report(
            LinkVerb::Unlink,
            a,
            b,
            &judged_from(c, vec![a, b, c], LinkEffect::StillJoined, false),
        );
        assert!(!joined[0].contains("unlinked"), "{joined:?}");
        assert!(joined[0].contains("still read as one record"), "{joined:?}");
        assert!(
            joined[0].contains("through other links; unlink the link that is wrong"),
            "a cycle can hold several links: {joined:?}"
        );
        assert!(
            joined[0].contains(&a.to_string()) && joined[0].contains(&b.to_string()),
            "names both subjects: {joined:?}"
        );
        let shown = joined
            .iter()
            .find(|l| l.contains("now reads as"))
            .expect("the record line");
        assert!(
            shown.starts_with(&format!("chart {c} ")),
            "names the chart whose record it is (record_of), not the filed-under one: {joined:?}"
        );
        assert!(shown.contains(&a.to_string()), "lists the set");
        assert_eq!(
            joined.last(),
            Some(&filed_line),
            "record_of != filed_under: names where the event is filed"
        );

        let split = super::chart_judgement_report(
            LinkVerb::Unlink,
            a,
            b,
            &outcome(vec![b], LinkEffect::TookEffect, false),
        );
        assert!(
            split[0].contains("unlinked (not the same person)"),
            "{split:?}"
        );
        assert!(
            split.last().unwrap().starts_with(&format!("chart {b} ")),
            "{split:?}"
        );
        assert!(
            !split.contains(&filed_line),
            "record_of == filed_under: no separate filing line: {split:?}"
        );

        let linked = super::chart_judgement_report(
            LinkVerb::Link,
            a,
            b,
            &outcome(vec![a, b], LinkEffect::TookEffect, true),
        );
        assert!(linked[0].contains("linked (same person)"), "{linked:?}");
        assert!(
            linked
                .iter()
                .any(|l| l.contains("proposal for this pair is resolved")),
            "{linked:?}"
        );

        for verb in [LinkVerb::Link, LinkVerb::Unlink] {
            let lost = super::chart_judgement_report(
                verb,
                a,
                b,
                &outcome(vec![a, b], LinkEffect::Outranked, false),
            );
            assert!(lost[0].contains("outranks it"), "{verb:?}: {lost:?}");
            assert!(
                !lost[0].contains(" linked (") && !lost[0].contains("unlinked ("),
                "{verb:?}: claims no effect: {lost:?}"
            );
            assert!(
                !lost[0].contains("unlink that link too"),
                "{verb:?}: {lost:?}"
            );
        }
    }

    /// Each command makes ITS judgement about the charts named, in the order named — the
    /// mapping the dispatch uses, pinned (a swapped arm would record the opposite verdict).
    #[test]
    fn each_chart_command_makes_its_own_judgement() {
        on_main_sized_stack(|| {
            use cairn_node::chart_link::LinkVerb;
            use clap::Parser;
            let (a, b) = (
                "0190a000-0000-7000-8000-000000000001",
                "0190a000-0000-7000-8000-000000000002",
            );
            for (verb_arg, expected) in [
                ("link-charts", LinkVerb::Link),
                ("unlink-charts", LinkVerb::Unlink),
            ] {
                let cli = super::Cli::try_parse_from([
                    "cairn-node",
                    "--conn",
                    "host=localhost",
                    verb_arg,
                    a,
                    b,
                    "--attester-key",
                    "/k",
                ])
                .unwrap();
                let (verb, args, opened) = super::chart_judgement(&cli.cmd).expect(verb_arg);
                assert_eq!(verb, expected, "{verb_arg}");
                assert_eq!(
                    (args.a.to_string(), args.b.to_string()),
                    (a.to_string(), b.to_string()),
                    "{verb_arg}: the charts, in the order named"
                );
                assert_eq!(opened, None, "{verb_arg}: no --from, no open chart");
            }

            // `unlink-charts --from` names the chart judged from (#699 (a)) …
            let from = "0190a000-0000-7000-8000-000000000003";
            let cli = super::Cli::try_parse_from([
                "cairn-node",
                "--conn",
                "host=localhost",
                "unlink-charts",
                a,
                b,
                "--from",
                from,
                "--attester-key",
                "/k",
            ])
            .unwrap();
            let (verb, _, opened) = super::chart_judgement(&cli.cmd).expect("unlink-charts --from");
            assert_eq!(verb, LinkVerb::Unlink);
            assert_eq!(opened.map(|o| o.to_string()), Some(from.to_string()));
            // … and a link has no such flag: it is never filed under a third chart.
            assert!(
                super::Cli::try_parse_from([
                    "cairn-node",
                    "--conn",
                    "host=localhost",
                    "link-charts",
                    a,
                    b,
                    "--from",
                    from,
                    "--attester-key",
                    "/k",
                ])
                .is_err(),
                "link-charts --from is a parse error"
            );
        });
    }

    /// The two judgement verbs parse, and a missing attester key is a parse error rather
    /// than a run-time fallback to the node key: an identity judgement is a human's.
    ///
    /// `--conn` is a required top-level flag (no default, and `CAIRN_CONN` may not be set in
    /// the test process), so both branches supply it explicitly — without it every
    /// `try_parse_from` here would fail on the missing connection string rather than on
    /// what this test is actually about: the presence or absence of `--attester-key`.
    #[test]
    fn link_and_unlink_charts_parse_and_demand_an_attester_key() {
        on_main_sized_stack(|| {
            use clap::Parser;
            let (a, b) = (
                "0190a000-0000-7000-8000-000000000001",
                "0190a000-0000-7000-8000-000000000002",
            );
            for verb in ["link-charts", "unlink-charts"] {
                assert!(
                    super::Cli::try_parse_from([
                        "cairn-node",
                        "--conn",
                        "host=localhost",
                        verb,
                        a,
                        b,
                        "--attester-key",
                        "/k"
                    ])
                    .is_ok(),
                    "{verb} parses"
                );
                assert!(
                    super::Cli::try_parse_from([
                        "cairn-node",
                        "--conn",
                        "host=localhost",
                        verb,
                        a,
                        b
                    ])
                    .is_err(),
                    "{verb} without --attester-key must not parse"
                );
            }
        });
    }
}
