//! Task 10 — `node_event` set-union federation sync over the Task 9 mTLS transport.
//!
//! This is the inter-node path the spec's principle 12 ("uniform core, plural edges")
//! protects: the only thing on the wire is the signed, append-only event core. The
//! protocol ships **raw `signed_bytes`** and the receiver re-derives everything by
//! verifying on apply (the in-DB `apply_remote_node_event` admission gate, §8). There
//! is deliberately no merge logic here — convergence is set-union (idempotent insert
//! keyed by content-address) plus that gate; a node only ever ships bytes, and the
//! receiver verifies and admits-or-rejects. A rejection (deny-all for an un-trusted
//! author) is **normal and non-fatal**: it is logged with the legible DB reason and
//! the pull continues.
//!
//! Wire framing mirrors `cairn-sync`'s length-prefixed frames (`u32` big-endian
//! length + payload) but runs over the `tokio_rustls` stream rather than a bare TCP
//! socket, so every byte is inside the pinned-mTLS session. One request frame (JSON),
//! then a stream of response frames (each a raw `signed_bytes` blob), then EOF.
//!
//! Scope (Task 10): `serve` + `pull_once` + the `serve`/`run` CLI wiring. `status`
//! is Task 11; the full bidirectional two-node convergence E2E is Task 12.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::{Arc, RwLock};

use anyhow::Context;
use cairn_event::{event_address, verify_self_described, SigningKey};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_postgres::Client;
use tokio_rustls::rustls::pki_types::ServerName;
use tokio_rustls::rustls::{ClientConfig, ServerConfig};
use tokio_rustls::{TlsAcceptor, TlsConnector};

use crate::db;
use crate::db_diagnosis::{legible_db_error, operator_chain, refusal_is_deliberate, LocalDbFault};
use crate::transport::{self, TrustStore};

/// Is a refused node event a SUBSTITUTION? (#619, ADR-0073) — see the module's own header.
pub mod substitution;

/// What kind of failure ended a pull cycle? (Issue #474 item 3 and issue #482; issue #469
/// is the same distinction in `cairn-sync`.)
///
/// Each one sends an operator to a different place, so collapsing any two is not a
/// cosmetic loss: `Partition` means *go and look at the link*, and it is what an
/// availability figure is charged against. Calling a failed local `UPDATE` a partition
/// spends an operator's attention on a healthy WAN and understates this node's own uptime
/// at the same time.
///
/// **The vocabulary is deliberately the same three words `cairn-sync` uses**
/// (`integrity` / `local_fault` / `partition`, see its `classify_pull_failure`). Two
/// classes here and three there is how #482 was found: the same failure got two different
/// operator words depending on which plane it happened on, and a monitor keyed on either
/// saw a class the other crate would never emit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullFailureClass {
    /// **This node's own database** failed. The peer and the link were never the problem —
    /// on this path the peer had usually already answered in full.
    LocalFault,
    /// **The peer answered, and its answer or its identity was unusable** (issue #482).
    ///
    /// The link delivered bytes faithfully; what arrived cannot be used. Three shapes
    /// reach here, and all three used to say *go and look at the link*:
    ///
    /// * an **mTLS pin mismatch** — a rotated, revoked or simply wrong peer key. This is
    ///   the sharp one: a peer being deliberately cut off produced a line indistinguishable
    ///   from a satellite outage, and the outage figure was charged for it;
    /// * a response **frame shorter than its own 8-byte seq prefix** — incompatible code;
    /// * a **length prefix over `MAX_FRAME_BYTES`** — an oversized or hostile frame.
    ///
    /// The name matches `cairn-sync`'s `integrity` class, whose definition — *the peer
    /// answered and its DATA is the problem* — this widens by one word to cover identity.
    /// A pinned key IS a claim about the bytes that follow it, so the two belong together.
    Integrity,
    /// The peer did not answer. The default, reached by elimination.
    Partition,
}

/// The peer answered, and its answer was unusable — for a reason that carries no
/// `io::Error` to classify on (issue #482).
///
/// # Why a type rather than another `anyhow::bail!`
///
/// [`pull_failure_class`] recognises a peer-side failure either by this type or by
/// `io::ErrorKind::InvalidData` in the chain. A protocol check has neither to offer: the
/// bytes arrived intact and *this node* read them, then found them self-inconsistent — so
/// there is no io error at all, and a `bail!` produces a `String` error that classifies by
/// elimination as a partition. That is the defect, not a near-miss of it: a peer running
/// incompatible code would be reported as link downtime.
///
/// One site uses it today — [`pull_into`]'s short-frame check. The over-cap length prefix,
/// the other protocol failure on this path, already carries an `InvalidData` io error from
/// `read_frame` and needs no marker.
///
/// Matching on the message text instead was considered and rejected for the obvious
/// reason — the classifier would then be pinned to prose that exists to be reworded.
#[derive(Debug)]
pub struct PeerIntegrityError(String);

impl PeerIntegrityError {
    /// `what` is the operator-facing sentence; it is the whole of `Display`.
    pub fn new(what: impl Into<String>) -> Self {
        Self(what.into())
    }
}

impl std::fmt::Display for PeerIntegrityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PeerIntegrityError {}

/// Classify a failed pull. **Pure**, so the mapping is unit-testable over constructed
/// errors instead of being reachable only by breaking a live database mid-cycle — which is
/// exactly why this defect survived as long as it did in the sibling crate.
///
/// # Why it walks the chain rather than inspecting the outermost error
///
/// Every database call **in [`pull_into`]** is wrapped: [`LocalDbFault`] adds the context
/// an operator needs, and callers may add a `.context()` of their own on top. Note
/// [`pull_once`] is NOT the same path — its own `db::connect` is a `.context()` over an
/// already-rendered `anyhow`, so a *connect* failure there would classify as `Partition`.
/// `run` never takes that route: it connects itself and calls `pull_into` directly. Anyone
/// routing `run` through `pull_once`, or adding a per-cycle reconnect inside `pull_into`,
/// reinstates the defect silently (PR #478 review, I2). A classifier
/// that looked only at the outermost type would call all of those `Partition`, silently,
/// which is the defect this function exists to fix. `anyhow::Error::chain()` walks
/// `source()` to the bottom, so a wrapper anywhere on the path is harmless.
///
/// (`cairn-sync`'s sibling `classify_pull_failure` carries the opposite caveat, because
/// `downcast_ref` on a `dyn Error` does NOT walk the chain. The two crates reach the same
/// answer by different routes, and the difference is worth knowing before porting a change
/// from one to the other.)
///
/// # Why the default is `Partition`, and why it is LAST
///
/// A failure this function does not recognise is, by elimination, one where the peer did
/// not answer. Every failure that IS local or IS the peer's must therefore be claimed
/// explicitly above. The asymmetry is deliberate: an unclaimed failure becomes a partition
/// and misdirects an operator, so the recognised arms are the ones that have to be kept
/// complete — which is why `tests/pull_failure_class.rs` pins the local arm bare, wrapped
/// and doubly-wrapped, pins each of the peer arm's two recognisers, and pins one of those
/// under an added `.context()` layer as well.
///
/// # Why `LocalFault` is checked FIRST (issue #482)
///
/// **The rule is that a TYPE outranks a KIND.** `LocalFault` is recognised by a concrete
/// error type that only this node's database produces; `Integrity`'s second recogniser is an
/// `io::ErrorKind`, which is a much broader net. An arm matching on a kind must never be
/// able to re-label a failure a more specific arm has already claimed — so the specific one
/// is asked first, and a chain carrying both answers `LocalFault`. That is the same rule the
/// sibling crate follows, though its ORDER is the mirror of this one: `classify_pull_failure`
/// matches its typed classes first and reaches its postgres walk LAST, because there the
/// typed class is the specific thing and the walk is the net. Specific-before-broad in both;
/// the literal order differs, and a first draft of this paragraph claimed the orders matched.
///
/// Which shape actually carries both signals at once is worth stating, because a first draft
/// of this paragraph got it wrong and the test built on it could not fail. It said *this
/// node's own database is reached over TLS too*. It is not: `db::connect_and_load_schema`
/// opens `NoTls`, and `db.rs` already says so in as many words (PR #478 review, finding 11).
/// A `tokio_postgres::Error` on this path therefore cannot carry a `rustls`-shaped
/// `InvalidData` today. The ordering is still load-bearing — an `io::Error` wrapping a
/// `LocalDbFault` puts both in one chain, which is what the test now uses — and it is the
/// standing guard for the day `db_conn` points at a remote Postgres, the caveat `run`'s own
/// comment already carries (PR #478 review, I10).
///
/// # What recognises a peer-side failure
///
/// Two things, and neither can be produced by a link that went away:
///
/// * [`PeerIntegrityError`], for a protocol check that read intact bytes and found them
///   self-inconsistent — today the short-frame check in [`pull_into`], which has no io error
///   to carry because nothing about the I/O failed;
/// * `io::ErrorKind::InvalidData` **anywhere in the chain**. `tokio-rustls` maps a
///   `rustls::Error` surfacing out of the handshake to exactly that kind (so a failed pin
///   lands here), and `read_frame` uses it for an over-cap length prefix. Not *every*
///   `rustls::Error`, as a first draft of this line said — a failure constructing the
///   connection itself is `ErrorKind::Other` — but every one that a live peer can cause.
///
/// A dead link produces `ConnectionRefused` / `ConnectionReset` / `UnexpectedEof` /
/// `TimedOut` instead, all of which still fall through to `Partition`. The one accepted
/// blur: a TLS record corrupted in flight also surfaces as `InvalidData`, so a badly lossy
/// link can read as a peer problem. That direction is the safe one — it OVER-counts
/// availability rather than under-counting it, and the remedy (look at the peer, find
/// nothing, look at the link) costs one step; the reverse cost an operator the whole
/// diagnosis.
pub fn pull_failure_class(e: &anyhow::Error) -> PullFailureClass {
    if e.chain().any(|c| c.is::<tokio_postgres::Error>()) {
        return PullFailureClass::LocalFault;
    }
    if e.chain().any(|c| {
        c.is::<PeerIntegrityError>()
            || c.downcast_ref::<std::io::Error>()
                .is_some_and(|io| io.kind() == std::io::ErrorKind::InvalidData)
    }) {
        return PullFailureClass::Integrity;
    }
    PullFailureClass::Partition
}

/// Is a failed apply attributable to **the EVENT**, rather than to this node's own database?
///
/// **Pure**, so `tests/node_pull_refusal_class.rs` pins it with no database and no peer.
///
/// # Why the question exists (#621)
///
/// [`pull_into`] used to read the non-`P0001` space as one thing — *"transient, retry next
/// cycle"* — and freeze the cursor under it. But a door can fail deterministically without
/// reaching a verdict: a cast on a peer-supplied field (`22P02`), a CHECK constraint (`23514`),
/// an `XX000` out of a pgrx function fed adversarial bytes. Each of those recurs identically on
/// every retry, so the freeze is permanent: the link holds every later event behind the poison
/// one — including that peer's own `peer.revoked` — nothing is penned, and there is no `ack`
/// remedy. That is #228's failure, which was closed for malformed hex and not for the rest.
///
/// db/007's DOORS no longer produce any of the four known deterministic raises — `22P02` on the
/// two `::uuid` casts, `23514` on the two CHECKs — because each is now a P0001 verdict (see
/// `cairn_uuid_or_raise` / `cairn_hlc_nonneg_or_raise` / `cairn_node_role_or_raise`). Read that
/// precisely: the CHECKs themselves STAY and still raise `23514` for a caller who bypasses the
/// doors with raw SQL. That is principle 12's floor, not a leftover
/// (`node_door_input_guards.rs::the_role_check_still_refuses_a_raw_insert` pins it), and this
/// sentence is not a licence to delete them. This classifier is what covers the raises nobody
/// has written yet.
///
/// # Why the CLASS, and why an unknown code is DETERMINISTIC
///
/// The two-character class is the part PostgreSQL documents as stable; individual codes are not.
/// Everything local is claimed EXPLICITLY — the seven classes below, plus `XX001`/`XX002` by
/// FULL code, plus no-SQLSTATE-at-all — and everything else answers `true`, because the two
/// mistakes are not equally expensive:
///
/// * a wrong `true` (calling this node's own trouble the event's fault) **pens** a valid event —
///   which is delayed, loud, durably held, re-offered every sweep and **auto-released** the moment
///   it applies;
/// * a wrong `false` **freezes the link forever**, which is the defect this exists to end.
///
/// So the cheaper mistake is the one that keeps the link moving, and the unknown code takes it.
/// The list and its reasoning are deliberately the same as `cairn-sync`'s `apply_failure_is_local`
/// one plane over, whose `do_pull` (since #626) and `do_requeue` route on it;
/// `sqlstate_classes_agree.rs` fails if the two drift, and merging them into one home is #769.
///
/// `XX000` (internal_error) is NOT local, on purpose: a pgrx function panicking on adversarial
/// bytes raises it, and that is precisely the case that must not be able to wedge a link. Its two
/// siblings in the same class ARE local and are named explicitly below — see there.
pub fn deterministic_apply_failure(sqlstate: Option<&str>) -> bool {
    match sqlstate {
        // No SQLSTATE at all: the statement never reached a verdict — a dropped connection, a
        // client-side decode failure. Nothing about the bytes was decided, so retrying is right.
        None => false,
        // The two corruption codes, claimed BEFORE the class match because they are the exception
        // that makes the `XX` rule safe (PR #627 review, finding 2). A corrupt heap page or index
        // on `node_event` makes EVERY apply raise, while the pen table's own indexes stay healthy
        // — so without this the puller would walk a peer's whole log, pen every valid event it was
        // offered, and write "will fail on these bytes identically every time" onto each durable
        // row: a local catastrophe wearing the peer's name, and the operator's first move would be
        // the wrong machine.
        //
        // WHY ONLY THESE TWO, and the honest limit of that (#632). Anything that breaks
        // `node_event` writes AND `node_event_quarantine` writes — a read-only transaction after
        // a failover, a full disk — fails the pen write too, so `pen_or_freeze` freezes and says
        // so without needing a rule here. Corruption is the case that slips between: it can hit
        // `node_event` alone while the pen table stays healthy. But that argument does NOT cover
        // a defect confined to a DOOR, which touches neither table: `P0004` from an `ASSERT`,
        // `P0002`/`21000` from a `SELECT … INTO STRICT`, `22012` from arithmetic. Each is local,
        // permanent, deterministic for every event the peer offers, and outside the claimed
        // classes — so each pens a peer's whole log under this node's own bug. Tracked as #632;
        // the bytes are held, loud and ack-able throughout, so it is diagnosis damage and quota
        // exhaustion rather than loss, which is why it is an issue and not a blocker.
        Some("XX001") | Some("XX002") => false,
        // `get(..2)` rather than a slice: a code shorter than two characters (or not ASCII)
        // answers `None` here and falls through to `true`, the keep-the-link-moving side.
        Some(code) => !matches!(
            code.get(..2),
            Some(
                "08"    // connection_exception
                    | "40" // transaction_rollback — serialization failure, deadlock
                    // access rule violation — a revoked grant, a missing table. Claimed by CLASS,
                    // which is safe only while `node_event` has no row-level security: `42501` is
                    // also "new row violates row-level security policy", and an RLS rejection is
                    // content-dependent and permanent, so it would freeze this link for ever —
                    // #621 reproduced under a code this list explicitly trusts. There is no
                    // ENABLE/FORCE ROW LEVEL SECURITY anywhere in db/ today, and all three doors
                    // are SECURITY DEFINER (the owner bypasses RLS regardless). If that ever
                    // changes, claim `42` by CODE (`42501` only when it is a grant problem,
                    // `42P01`, `42883`, `42601`, `42704`) instead of by class.
                    | "42"
                    | "53" // insufficient_resources — disk full, out of memory
                    | "55" // object_not_in_prerequisite_state — lock_not_available
                    | "57" // operator_intervention — statement timeout, shutdown
                    | "58" // system_error — an I/O error underneath the database
            )
        ),
    }
}

/// Per-peer bounds on the node-plane quarantine pen (issue #111, mirroring the
/// clinical plane's #110 quota). Identical re-offers dedupe onto one row, so only
/// a peer shipping ever-DIFFERENT bytes that the pen accepts — unverifiable (#111),
/// substitutions (#619), or an apply that fails deterministically (#621) — i.e.
/// corruption or malice, can grow the pen, and remote bytes must never be able to
/// fill this node's disk.
/// At the cap the pen refuses further inserts and the pull FREEZES the cursor
/// rather than growing: delayed, never lost — and loud.
///
/// `pub` so `tests/node_pull_pen_lifecycle.rs` fills the pen to THIS number rather than to a
/// copy of it (#634): a copied cap would fail that test the day the cap moved, for a reason
/// that is the fixture's and not the puller's.
pub const MAX_NODE_QUARANTINE_ROWS_PER_PEER: i64 = 10_000;
const MAX_NODE_QUARANTINE_BYTES_PER_PEER: i64 = 64 * 1024 * 1024;

/// Full-sweep cadence: the puller does an incremental `seq`-cursor pull each cycle and a
/// full sweep (cursor reset to 0) every `FULL_SWEEP_EVERY` cycles. The sweep is the
/// correctness floor (issue #38): it reconciles any event a residual hazard (commit-order
/// race, a rejected-then-later-trusted author, an address remap) caused incremental to
/// skip. `node_event` is low-volume, so a frequent sweep is cheap.
const FULL_SWEEP_EVERY: u64 = 10;

/// Stall bound for any single network step (connect, handshake, one frame, one write).
/// This bounds STALL, not transfer size: a long full sweep is fine as long as frames keep
/// arriving inside the window. Without it a pinned-but-hung peer (compromised,
/// half-crashed, black-holed) parks `pull_into` on a read forever — which in `run` also
/// freezes the per-cycle trust refresh, so a `peer.revoked` never takes effect on the
/// running daemon: a peer you are cutting off could keep itself trusted by stalling your
/// pull (review finding A7b).
const IO_TIMEOUT_SECS: u64 = 30;

/// `tokio::time::timeout` wrapper that turns an elapsed timer into a legible io::Error,
/// so every caller keeps its existing `?`/`context` error plumbing.
async fn with_io_timeout<T>(
    what: &str,
    fut: impl std::future::Future<Output = std::io::Result<T>>,
) -> std::io::Result<T> {
    match tokio::time::timeout(std::time::Duration::from_secs(IO_TIMEOUT_SECS), fut).await {
        Ok(r) => r,
        Err(_) => Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            format!("{what}: no progress within {IO_TIMEOUT_SECS}s (stalled peer)"),
        )),
    }
}

/// A request on the clinical-federation plane. JSON, one per connection.
#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "op")]
pub enum Request {
    /// Every `node_event` whose serving-node `seq` is strictly greater than
    /// `after_seq`, in `seq` order. `after_seq = 0` returns the full set (the
    /// full-sweep path). `seq` is the server's LOCAL insertion order — the only
    /// ordering where newly-learned events always sort above a puller's cursor, so
    /// incremental can never silently skip (issue #38). This enum is versioned;
    /// future changes are additive (principle 12).
    NodeEventsAfterSeq { after_seq: i64 },
}

/// What one `pull_once` did. `received` = frames read off the wire; `admitted` =
/// events the in-DB gate accepted (new or idempotent re-apply); `rejected` =
/// events the gate refused but that self-heal on a later sweep (deny-all for an
/// un-trusted author, or an event type this node has no code for yet — the normal
/// node-plane case, skipped-and-swept as before); `quarantined` = events penned this cycle —
/// UNVERIFIABLE bytes (issue #111), SUBSTITUTIONS: a verifiable event under an `event_id`
/// this node already holds with different content, which can never apply (#619), and events whose
/// apply failed DETERMINISTICALLY without a verdict (#621); `pending` =
/// this peer's UNACKED pen rows AFTER the cycle — a non-zero value is the LOUD integrity signal
/// `run` logs every cycle until the event applies on a later offer (the only self-release) or a
/// human acks the row.
#[derive(Debug, Default, Clone, Copy)]
pub struct PullStats {
    pub received: u64,
    pub admitted: u64,
    pub rejected: u64,
    pub quarantined: u64,
    pub pending: u64,
    /// The seq the cursor FROZE below, when this cycle hit one of `pull_into`'s four
    /// freeze paths (pen at quota, a failed pen write, a transient fault while applying,
    /// and a failed lookup of what `node_event` holds under a refused event's id — the
    /// substitution question it could not answer, #619).
    ///
    /// `None` on every healthy cycle, which is what makes the loud line in `run` free of
    /// noise. It exists because all four freeze paths `break` and then return `Ok` — so
    /// the cycle is not a failure, `pull_failure_class` never sees it, and without this
    /// field the summary line for a stuck node was indistinguishable from a healthy one
    /// (PR #478 review, finding 6).
    pub frozen: Option<i64>,
}

/// The operator line for a cycle that froze its cursor. **Pure**, so the sentence is
/// pinned by `tests/frozen_cursor_is_loud.rs` with no database and no peer.
///
/// It deliberately does NOT restate the cause: every freeze site prints its own reason
/// immediately before this line runs, and repeating it would either drift from that text
/// or force the reason to be threaded through `PullStats` as prose. Pointing up one line
/// is both accurate and cheaper.
pub fn frozen_cursor_line(peer: &str, seq: i64) -> String {
    format!(
        "run: FROZEN pulling {peer}: the cursor stopped below seq {seq} and will not \
         advance until the cause above this line is fixed — the cycle itself succeeded, \
         so this is the only signal that the node is stuck."
    )
}

/// The REASON line for the local-fault freeze in `pull_into` — the line
/// [`frozen_cursor_line`]'s "the cause above this line" points at. **Pure**, for the same
/// reason that one is: `pull_into` writes to stderr, so the sentence is pinned by
/// `tests/frozen_cursor_is_loud.rs` with no database and no peer (#629).
///
/// `cause` is the already-legible database error (SQLSTATE + message, or the dropped
/// connection). It is the whole point of the line: it alone separates `40001` (retries
/// fine) from `53100` (disk full) from `42501` (a missing grant).
pub fn local_fault_freeze_line(seq: i64, cause: &str) -> String {
    format!(
        "pull: transient/unexpected error applying node_event at seq {seq}: {cause} \
         — freezing (not skipped past)"
    )
}

// ---------------------------------------------------------------------------
// Length-prefixed framing over an async stream — a thin async I/O wrapper over
// the shared cairn_event::framing length discipline (#212; cairn-sync's sync
// wrapper sits over the same core, so the two planes cannot drift on the
// cap-before-alloc / truncation-unreachable rules; only the cap VALUE is
// per-plane policy).
// ---------------------------------------------------------------------------

async fn write_frame<S: AsyncWriteExt + Unpin>(s: &mut S, b: &[u8]) -> std::io::Result<()> {
    // Refuse an over-cap (or > u32) payload at the source instead of silently
    // truncating the prefix; the bulk node_event path pre-checks and skips-loudly
    // before ever reaching here, so this firing means a code path forgot its own
    // bound.
    let prefix = cairn_event::framing::encode_len_prefix(b.len(), MAX_FRAME_BYTES)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    s.write_all(&prefix).await?;
    s.write_all(b).await?;
    s.flush().await
}

/// Read one length-prefixed frame. `Ok(None)` on a clean EOF at a frame boundary
/// (the sender closed after the last frame) — that is the normal stream terminator,
/// not an error.
/// Upper bound on a single wire frame. Node-event envelopes are small; 8 MiB is
/// generous headroom while still capping a hostile/corrupt length prefix.
const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;

async fn read_frame<S: AsyncReadExt + Unpin>(s: &mut S) -> std::io::Result<Option<Vec<u8>>> {
    let mut len = [0u8; 4];
    match s.read_exact(&mut len).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    // Bound the allocation: node-event frames are tiny (a signed envelope is ~hundreds
    // of bytes). Reject an oversized length BEFORE allocating so a malformed or
    // compromised-but-pinned peer cannot force a multi-GiB allocation; the decision
    // is the shared cairn_event::framing core (#212).
    let n = cairn_event::framing::decode_len_prefix(len, MAX_FRAME_BYTES)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    let mut buf = vec![0u8; n];
    s.read_exact(&mut buf).await?;
    Ok(Some(buf))
}

// ---------------------------------------------------------------------------
// TrustStore from the DB (snapshot of the active peer pubkeys).
// ---------------------------------------------------------------------------

/// A LIVE set of this node's currently-active peer pubkeys. The rustls verifier
/// closures hold a clone and read it on every handshake, so mutating it (via
/// [`refresh_trust_set`]) updates an *already-built* `ServerConfig`/`ClientConfig`
/// in place — no rebind, no restart. This is what lets `run` apply
/// `peer.added`/`peer.revoked` to BOTH the inbound serve path and the outbound
/// pull on the next cycle (PR #28 review, finding 1).
pub type TrustSet = Arc<RwLock<HashSet<String>>>;

/// Build a [`TrustStore`] backed by a live [`TrustSet`]. The verifier consults the
/// set on every handshake. A poisoned lock fails CLOSED (peer treated as untrusted)
/// — a panic mid-write can only ever *withhold* trust, never grant it.
pub fn trust_store_from_set(set: TrustSet) -> TrustStore {
    Arc::new(move |pk: &str| set.read().map(|s| s.contains(pk)).unwrap_or(false))
}

/// Replace `set`'s contents with this node's currently-active peer pubkeys
/// (`SELECT peer_pubkey FROM trust_peer WHERE status='active'`). Called once at
/// `run` start and again each cycle so revocations/additions take effect live.
pub async fn refresh_trust_set(db: &Client, set: &TrustSet) -> anyhow::Result<()> {
    // THE RULE FOR THIS WHOLE FILE (issue #474), stated once here because this is the
    // first site a reader meets: every POSTGRES call is wrapped in `LocalDbFault`, never
    // in `.context()`. Two reasons that travel together. `.context()` renders the context
    // and then `tokio_postgres::Error`'s own useless `Display` — the literal string
    // `db error` — so the diagnosis is lost; and `run`'s catch-all needs the error itself
    // still reachable through `source()` to tell a local database failure from a
    // partition (`pull_failure_class`). Transport, TLS, serde and hex calls KEEP
    // `.context()`: they are not database failures, and the classifier must not claim them.
    //
    // ONE database call is exempt, and a reader applying the rule literally would otherwise
    // try and fail: `db::connect` returns `anyhow`, not `tokio_postgres::Error`, with the
    // cause already rendered into a string — so there is nothing left to wrap. Its failures
    // are handled at their own sites and never reach `pull_failure_class`. A `.context()`
    // stacked ON TOP of a `LocalDbFault` is fine too; the classifier walks the chain.
    // (PR #478 review, I1.)
    let rows = db
        .query(
            "SELECT peer_pubkey FROM trust_peer WHERE status='active' AND peer_pubkey IS NOT NULL",
            &[],
        )
        .await
        .map_err(|e| LocalDbFault::new("snapshotting active peer pubkeys for the trust set", e))?;
    let fresh: HashSet<String> = rows.iter().map(|r| r.get::<_, String>(0)).collect();
    *set.write()
        .map_err(|_| anyhow::anyhow!("trust set lock poisoned"))? = fresh;
    Ok(())
}

/// One-shot snapshot into a [`TrustStore`], for callers that do not refresh (the
/// `serve` CLI command and tests). The returned store is frozen for its lifetime —
/// correct for a single short session; the refreshing path is `run`, which builds
/// the store from a [`TrustSet`] it re-snapshots each cycle. (It reuses the
/// [`TrustSet`] plumbing for DRY; the internal `RwLock` is just never written
/// again — no caller holds the set — so the snapshot is effectively immutable.)
pub async fn trust_store_from_db(db: &Client) -> anyhow::Result<TrustStore> {
    let set: TrustSet = Arc::new(RwLock::new(HashSet::new()));
    refresh_trust_set(db, &set).await?;
    Ok(trust_store_from_set(set))
}

// ---------------------------------------------------------------------------
// serve
// ---------------------------------------------------------------------------

/// Everything one `serve` accept-loop needs: the bound listener, the pinned-mTLS
/// server config, and the Postgres connection string (a fresh DB connection is
/// opened per accepted session, so a slow/poisoned handler never holds a shared
/// client).
pub struct ServeConfig {
    listener: TcpListener,
    tls: Arc<ServerConfig>,
    db_conn: String,
}

/// Bind a `serve` listener and build its pinned-mTLS server config. Returns the
/// **actually-bound** address (so a `127.0.0.1:0` ephemeral bind can be read back
/// for a peer to connect to) alongside the `ServeConfig` to hand to [`serve`].
pub async fn bind_serve(
    listen: SocketAddr,
    db_conn: &str,
    sk: &SigningKey,
    trust: TrustStore,
) -> anyhow::Result<(SocketAddr, ServeConfig)> {
    let listener = TcpListener::bind(listen)
        .await
        .context("binding serve listener")?;
    let addr = listener
        .local_addr()
        .context("reading bound serve address")?;
    let tls = transport::server_config(sk, trust)?;
    Ok((
        addr,
        ServeConfig {
            listener,
            tls,
            db_conn: db_conn.to_string(),
        },
    ))
}

/// Accept pinned-mTLS sessions forever, serving each in its own task. An unpinned
/// client is rejected by the Task 9 `ClientCertVerifier` during the handshake; a
/// per-connection handler error (a dropped link, a malformed request) is logged and
/// never takes the loop down.
///
/// Whether a revocation takes effect mid-serve depends on how the trust was built:
/// a config from [`trust_store_from_set`] (the `run` path) honours live updates on
/// the next handshake; a frozen [`trust_store_from_db`] snapshot (the one-shot
/// `serve` CLI command) is restart-scoped.
/// Cap on concurrent serve sessions. Without it an UNAUTHENTICATED client can open
/// connections and stall mid-handshake, each parking a task + FD indefinitely
/// (slowloris); with the cap + the handshake timeout in `serve_conn`, a stalled
/// session is bounded in both number and lifetime (review finding A7b).
const MAX_SERVE_SESSIONS: usize = 64;

pub async fn serve(cfg: ServeConfig) -> anyhow::Result<()> {
    let acceptor = TlsAcceptor::from(cfg.tls);
    let sessions = Arc::new(tokio::sync::Semaphore::new(MAX_SERVE_SESSIONS));
    loop {
        let (tcp, peer) = match cfg.listener.accept().await {
            Ok(v) => v,
            // NOT a database error (an `io::Error` from `accept`), and named so — the
            // `db_errors_stay_legible` guard's predicate is name-based because a source
            // scan cannot type-check, and a name that says what the value IS leaves the
            // source more informative than `e` was.
            Err(accept_err) => {
                eprintln!("serve: accept error: {accept_err}");
                continue;
            }
        };
        // At capacity: shed the newest connection rather than queueing unbounded work.
        // Legitimate peers simply retry next pull cycle; a flood is bounded here.
        let Ok(permit) = sessions.clone().try_acquire_owned() else {
            eprintln!("serve: at {MAX_SERVE_SESSIONS}-session capacity, dropping {peer}");
            continue;
        };
        let acceptor = acceptor.clone();
        let db_conn = cfg.db_conn.clone();
        tokio::spawn(async move {
            // Spans TLS, framing AND the database, so the layer that failed is not
            // knowable here — which is why the line renders the whole chain. A plain
            // `{session_err}` printed only the OUTERMOST layer, so a local database
            // outage logged `serve: session with <peer> ended: serve: connecting to DB`
            // once per inbound session for the whole outage, with the SQLSTATE that
            // `db::connect` had already rendered discarded one line before it was
            // printed (PR #478 review, finding 1 — #467's own species, inside the sweep
            // that closed it).
            let _permit = permit; // held for the session's lifetime
            if let Err(session_err) = serve_conn(acceptor, tcp, &db_conn).await {
                eprintln!(
                    "serve: session with {peer} ended: {}",
                    operator_chain(&session_err)
                );
            }
        });
    }
}

/// Handle one accepted connection: complete the mTLS handshake (which pins the
/// client), read one request frame, and stream the requested `node_event` bytes.
async fn serve_conn(acceptor: TlsAcceptor, tcp: TcpStream, db_conn: &str) -> anyhow::Result<()> {
    // Both the handshake and the request read are stall-bounded: an unauthenticated
    // client that connects and goes silent is disconnected, not parked forever.
    let mut tls = with_io_timeout("serve handshake", acceptor.accept(tcp))
        .await
        .context("mTLS handshake (client pin)")?;

    let req_bytes = match with_io_timeout("serve request read", read_frame(&mut tls)).await? {
        Some(b) => b,
        None => return Ok(()), // client connected and hung up without a request
    };
    let req: Request = serde_json::from_slice(&req_bytes).context("decoding request frame")?;

    let db = db::connect(db_conn)
        .await
        .context("serve: connecting to DB")?;
    match req {
        Request::NodeEventsAfterSeq { after_seq } => {
            stream_node_events(&mut tls, &db, after_seq).await?;
        }
    }
    // Closing the stream is the EOF the puller reads as "no more frames".
    tls.shutdown().await.ok();
    Ok(())
}

/// Stream every `node_event` with `seq > after_seq`, ordered by `seq` (the serving
/// node's local insertion order). Each frame is `[8-byte big-endian seq][signed_bytes]`
/// so the puller can checkpoint its per-peer cursor. The seq prefix is transport
/// metadata only; the signed_bytes are the untouched signed core (principle 12).
/// `after_seq = 0` selects everything (the full-sweep path).
async fn stream_node_events<S: AsyncWriteExt + Unpin>(
    tls: &mut S,
    db: &Client,
    after_seq: i64,
) -> anyhow::Result<()> {
    let rows = db
        .query(
            "SELECT seq, signed_bytes FROM node_event WHERE seq > $1 ORDER BY seq",
            &[&after_seq],
        )
        .await
        .map_err(|e| LocalDbFault::new("selecting node_event bytes to stream", e))?;
    for row in &rows {
        let seq: i64 = row.get(0);
        let bytes: Vec<u8> = row.get(1);
        // Write-side counterpart of the read-side MAX_FRAME_BYTES cap (review finding
        // A7a): an oversized stored event would be REFUSED by every puller's read cap,
        // and because the puller aborts mid-stream without checkpointing, one such event
        // would wedge the link at this seq forever. The DB doors now reject oversized
        // events at admission, so this fires only for a legacy/hand-inserted row — skip
        // it LOUDLY rather than poisoning the stream for everything after it.
        if 8 + bytes.len() > MAX_FRAME_BYTES {
            eprintln!(
                "serve: node_event seq {seq} is {} bytes, over the {MAX_FRAME_BYTES}-byte \
                 frame cap — skipping (unreplicable; investigate how it was admitted)",
                bytes.len()
            );
            continue;
        }
        // Frame payload = 8-byte BE seq ++ signed_bytes.
        let mut framed = Vec::with_capacity(8 + bytes.len());
        framed.extend_from_slice(&seq.to_be_bytes());
        framed.extend_from_slice(&bytes);
        with_io_timeout("node_event frame write", write_frame(tls, &framed))
            .await
            .context("writing a node_event frame")?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// pull_once
// ---------------------------------------------------------------------------

/// A built client side of a pull: the pinned-mTLS client config plus the DB conn
/// string the admitted events are applied into.
pub struct PullConfig {
    tls: Arc<ClientConfig>,
    db_conn: String,
}

/// Build the pinned-mTLS client config for a pull and bind it to the DB the
/// admitted events land in.
pub async fn client_config(
    db_conn: &str,
    sk: &SigningKey,
    trust: TrustStore,
) -> anyhow::Result<PullConfig> {
    let tls = transport::client_config(sk, trust)?;
    Ok(PullConfig {
        tls,
        db_conn: db_conn.to_string(),
    })
}

/// Connect to `peer` over pinned mTLS, request node events after this node's cursor for
/// `peer` (or the full set when `full_sweep`), and apply each via the in-DB gate. Opens
/// its own short-lived DB connection; `run` uses [`pull_into`] with its cycle connection.
pub async fn pull_once(
    peer: SocketAddr,
    cfg: PullConfig,
    full_sweep: bool,
) -> anyhow::Result<PullStats> {
    let db = db::connect(&cfg.db_conn)
        .await
        .context("pull: connecting to DB")?;
    pull_into(peer, cfg.tls, &db, full_sweep).await
}

/// Pen a refused node_event durably: UNVERIFIABLE bytes (issue #111), or a SUBSTITUTION
/// under an id this node already holds (#619). Content-addressed dedupe:
/// a re-offer of the same bytes bumps `seen_count`/`last_seen` on the one row
/// rather than duplicating it. A genuinely-new digest is inserted only if this
/// peer is under BOTH the row-count and byte-sum quota — at the cap the insert is
/// refused (`Ok(false)`) so the caller can freeze the cursor instead of letting a
/// hostile/corrupt peer grow the pen without bound. Returns `Ok(true)` when the
/// bytes are (now) held here, `Ok(false)` when the quota refused a new row.
async fn quarantine_node_event(
    db: &Client,
    peer: &str,
    signed: &[u8],
    digest: &[u8],
    refused_seq: i64,
    reason: &str,
) -> anyhow::Result<bool> {
    // Dedupe-first: an existing row for these bytes just gets its re-offer bookkeeping
    // bumped (the original reason/refused_seq/first_seen are the forensics — untouched).
    let bumped = db
        .execute(
            "UPDATE node_event_quarantine
                SET seen_count = seen_count + 1, last_seen = clock_timestamp()
              WHERE content_digest = $1",
            &[&digest],
        )
        .await
        .map_err(|e| LocalDbFault::new("bumping an existing node quarantine row", e))?;
    if bumped > 0 {
        return Ok(true);
    }
    // New bytes: insert only if this peer is under quota. The INSERT ... SELECT ... WHERE
    // gates on the current row count AND byte sum for the peer. Only UNACKED rows count:
    // an acked row is a resolved human decision (retained as the record of it, never
    // auto-deleted), so it must NOT consume quota — otherwise acking, the documented
    // remedy, could not free the pen and a peer that floods then gets acked would wedge
    // the cursor with a SILENT alarm (pending counts only unacked too). Under READ
    // COMMITTED this bounds the pen in the single-loop steady state; two concurrent
    // writers can overshoot by a bounded amount (not a hard cap — acceptable here).
    let inserted = db
        .execute(
            "INSERT INTO node_event_quarantine
                 (content_digest, signed_bytes, peer, refused_seq, reason)
             SELECT $1::bytea, $2::bytea, $3::text, $4::bigint, $5::text
              WHERE (SELECT count(*) FROM node_event_quarantine
                       WHERE peer = $3::text AND NOT acked)
                        < $6::bigint
                AND (SELECT coalesce(sum(octet_length(signed_bytes)), 0)
                       FROM node_event_quarantine WHERE peer = $3::text AND NOT acked)
                        + octet_length($2::bytea) <= $7::bigint
             ON CONFLICT (content_digest) DO NOTHING",
            &[
                &digest,
                &signed.to_vec(),
                &peer,
                &refused_seq,
                &reason,
                &MAX_NODE_QUARANTINE_ROWS_PER_PEER,
                &MAX_NODE_QUARANTINE_BYTES_PER_PEER,
            ],
        )
        .await
        .map_err(|e| LocalDbFault::new("penning a new node quarantine row", e))?;
    if inserted > 0 {
        return Ok(true);
    }
    // Zero rows inserted: either a benign ON CONFLICT race (another cycle penned the
    // same bytes first — still "held here") or the quota refused it. Disambiguate.
    let exists: bool = db
        .query_one(
            "SELECT EXISTS (SELECT 1 FROM node_event_quarantine WHERE content_digest = $1)",
            &[&digest],
        )
        .await
        .map_err(|e| LocalDbFault::new("checking whether the node quarantine row landed", e))?
        .get(0);
    Ok(exists)
}

/// What happened when the pull loop tried to pen one refused event.
enum PenOutcome {
    /// Penned, or its existing row bumped: durably held, so the cursor may advance past it.
    Penned,
    /// Not penned — the pen is at quota, or the write failed. The cursor must FREEZE below it:
    /// advancing past a refusal nothing holds would lose it (delayed, never lost).
    Frozen,
}

/// Pen one refused event, or report that the cursor must freeze — the pen's three outcomes,
/// handled once for all three arms that pen (unverifiable bytes, #111; a substitution, #619;
/// a deterministic failure that reached no verdict, #621).
async fn pen_or_freeze(
    db: &Client,
    peer_key: &str,
    signed: &[u8],
    digest: &[u8],
    seq: i64,
    reason: &str,
) -> PenOutcome {
    match quarantine_node_event(db, peer_key, signed, digest, seq, reason).await {
        Ok(true) => PenOutcome::Penned,
        Ok(false) => {
            // Pen at quota: FREEZE below this seq (delayed, never lost, loud).
            // Acking pen rows genuinely frees quota now (only UNACKED rows count),
            // so "ack to release" is a real remedy.
            eprintln!(
                "pull: node_event_quarantine for {peer_key} at capacity — \
                 freezing the cursor at seq {seq} (inspect + ack, or delete, to release)"
            );
            PenOutcome::Frozen
        }
        Err(qe) => {
            // A pen WRITE error is transient infrastructure trouble; freeze
            // conservatively rather than advancing past an un-penned refusal.
            eprintln!(
                "pull: could not pen node_event at seq {seq}: {} — freezing",
                operator_chain(&qe)
            );
            PenOutcome::Frozen
        }
    }
}

/// Operator inspection surface (issue #111): one JSON value per pen row, oldest
/// first — the durable, legible trace of every node_event this node penned: unverifiable bytes,
/// a substitution (#619), or an apply that failed deterministically without reaching a verdict
/// (#621). The reason says which, and the re-offer floor seq is beside it. Content digest is hex so it can be passed straight to
/// [`ack_node_quarantine`].
pub async fn list_node_quarantine(db: &Client) -> anyhow::Result<Vec<serde_json::Value>> {
    let rows = db
        .query(
            "SELECT encode(content_digest,'hex'), peer, refused_seq, reason,
                    octet_length(signed_bytes), first_seen::text, last_seen::text,
                    seen_count, acked
               FROM node_event_quarantine ORDER BY first_seen",
            &[],
        )
        .await
        .map_err(|e| LocalDbFault::new("listing node_event_quarantine", e))?;
    Ok(rows
        .iter()
        .map(|r| {
            serde_json::json!({
                "digest": r.get::<_, String>(0),
                "peer": r.get::<_, String>(1),
                "refused_seq": r.get::<_, i64>(2),
                "reason": r.get::<_, String>(3),
                "bytes": r.get::<_, i32>(4),
                "first_seen": r.get::<_, String>(5),
                "last_seen": r.get::<_, String>(6),
                "seen_count": r.get::<_, i32>(7),
                "acked": r.get::<_, bool>(8),
            })
        })
        .collect())
}

/// License a permanent exclusion (issue #111): set `acked = TRUE` on the row whose
/// content digest is `digest_hex`. An acked row stops pinning the re-offer floor and
/// stops making the pull loud — the exclusion becomes a recorded human decision.
/// Returns the number of rows updated (0 ⇒ no such digest is quarantined).
pub async fn ack_node_quarantine(db: &Client, digest_hex: &str) -> anyhow::Result<u64> {
    let digest = hex::decode(digest_hex.trim())
        .context("the content digest must be hex (copy it from `cairn-node quarantine`)")?;
    let n = db
        .execute(
            "UPDATE node_event_quarantine SET acked = TRUE WHERE content_digest = $1",
            &[&digest],
        )
        .await
        .map_err(|e| LocalDbFault::new("acking a node quarantine row", e))?;
    Ok(n)
}

/// The pull itself, applying admitted events into an already-open `db`. Reads the
/// per-peer cursor (keyed by the peer ADDRESS — known before connecting, so no protocol
/// round-trip), requests `seq > cursor` (or `> 0` on a full sweep), parses the 8-byte seq
/// prefix from each frame, applies the signed bytes via the unchanged admission gate, and
/// — only at a CLEAN EOF — checkpoints the highest handled seq through the advance-only
/// door. A mid-stream failure returns early WITHOUT checkpointing, so the next cycle
/// re-pulls from the last committed cursor and no event is lost (idempotent apply).
///
/// Classification of a refusal (issue #111), mirroring PR #110 adapted to the node
/// plane's deny-all steady state:
///   * UNVERIFIABLE bytes (signature/context) — never apply without repair — are
///     PENNED durably (`node_event_quarantine`), recording the serving `seq` as a
///     derived re-offer floor; the cursor still advances (the row is durably held)
///     and later pulls fetch from `min(last_seq, MIN(refused_seq))` so the slot keeps
///     being re-offered. While any UNACKED pen exists the pull is loud (`pending`).
///   * A VERIFIABLE event refused with P0001 under an `event_id` this node ALREADY HOLDS with
///     different content — a SUBSTITUTION (#619, ADR-0073) — is PENNED the same way, whichever
///     check raised the P0001: it can never apply (the id is taken), so skipping it would file
///     it under "self-healing". It never auto-releases; a human acks it.
///   * Any OTHER verifiable event refused with P0001 (untrusted author / unknown type) is the
///     normal deny-all case: skip-and-advance as before — a later `peer.added` or code arrival
///     + full sweep admits it (self-healing).
///   * A VERIFIABLE event whose apply failed with a non-P0001 code that is nevertheless
///     DETERMINISTIC — a cast, a CHECK violation, an XX000: attributable to the bytes and
///     identical on every retry (`deterministic_apply_failure`, #621) — is PENNED too. No
///     verdict about it exists, so the pen records the database's own words; it auto-releases
///     if a later build admits it.
///   * The cursor FREEZES (no advance past the event, retried next cycle) on any of four
///     paths: a verifiable event whose apply failed for a reason local to THIS node (a
///     transient DB fault or a dropped connection); a failed lookup of what `node_event` holds
///     under a P0001-refused event's id (the substitution question it could not answer); and,
///     for any arm that pens, a pen at quota or a failed pen write. A transport error
///     mid-stream returns early without checkpointing, which holds the cursor the same way.
///
/// A penned UNVERIFIABLE event whose cause is later fixed re-applies on a sweep and is
/// auto-released (DELETEd) — so no manual requeue command is needed. A penned substitution
/// never re-applies, so only an ack silences it (the row is kept, as the record of the
/// decision).
pub async fn pull_into(
    peer: SocketAddr,
    tls: Arc<ClientConfig>,
    db: &Client,
    full_sweep: bool,
) -> anyhow::Result<PullStats> {
    let peer_key = peer.to_string();
    // The committed cursor for this peer (0 if never pulled). Read even on a full
    // sweep: it tells us whether we are RE-processing already-seen seqs, which gates
    // the (cheap) auto-release delete below.
    let last_seq: i64 = db
        .query_one(
            "SELECT coalesce((SELECT last_seq FROM sync_cursor WHERE peer_addr = $1), 0)",
            &[&peer_key],
        )
        .await
        .map_err(|e| LocalDbFault::new("reading sync cursor", e))?
        .get(0);
    // The DERIVED re-offer floor (issue #111): the lowest serving `seq` at which this
    // peer still has an UNACKED quarantined event. Fetching from BELOW it keeps a penned
    // slot re-offered every cycle (deduping onto its row) even though the cursor advances
    // for valid events. NULL (no unresolved pen) ⇒ no pull-back.
    let floor: Option<i64> = db
        .query_one(
            "SELECT min(refused_seq) FROM node_event_quarantine
              WHERE peer = $1 AND NOT acked",
            &[&peer_key],
        )
        .await
        .map_err(|e| LocalDbFault::new("reading the node quarantine re-offer floor", e))?
        .get(0);
    // Request point: full sweep pulls everything; otherwise from the cursor, pulled back
    // to just BELOW the earliest refused slot when a floor is set. The `- 1` is load-bearing:
    // `serve` streams `seq > after_seq` (STRICT), so fetching from `refused_seq` itself would
    // skip the very event we need re-offered — we must request from `refused_seq - 1`.
    // KNOWN COST (bounded, acceptable): an unresolved pen at the LOWEST seq (refused_seq = 1)
    // pulls after_seq to 0, so each incremental cycle re-streams the whole node_event log until
    // that pen auto-releases or is acked. node_event is low-volume (enroll/peer/revoke), so this
    // is a small, self-limiting cost, not a growth path.
    let after_seq: i64 = if full_sweep {
        0
    } else {
        floor.map_or(last_seq, |f| (f - 1).min(last_seq))
    };

    let connector = TlsConnector::from(tls);
    // Every network step is stall-bounded (review finding A7b): a black-holed address, a
    // peer that accepts TCP then never completes the handshake, or one that goes silent
    // mid-stream all surface as a timeout error — the pull fails LOUDLY (and, in `run`,
    // the loop continues: trust refresh and the next cycle still happen) instead of
    // parking the daemon on a read forever.
    let tcp = with_io_timeout("connect", TcpStream::connect(peer))
        .await
        .with_context(|| format!("connecting to {peer}"))?;
    // The pinned server cert's SAN is "cairn-node" (see transport::node_cert); the
    // ServerName is cosmetic here because the custom verifier pins on the key, not
    // the name, but rustls still requires a syntactically valid name.
    let name = ServerName::try_from("cairn-node").context("building server name")?;
    let mut tls = with_io_timeout("pull handshake", connector.connect(name, tcp))
        .await
        .context("mTLS handshake (server pin)")?;

    let req = Request::NodeEventsAfterSeq { after_seq };
    with_io_timeout(
        "request write",
        write_frame(&mut tls, &serde_json::to_vec(&req)?),
    )
    .await
    .context("sending request")?;

    let mut stats = PullStats::default();
    // Highest seq we have HANDLED (applied, penned, or skip-and-swept). A frozen event
    // (transient error / pen at quota) stops the advance BELOW its seq so the cursor
    // never moves silently past an unresolved refusal.
    let mut max_seq = after_seq;
    while let Some(frame) = with_io_timeout("response frame read", read_frame(&mut tls))
        .await
        .context("reading a response frame")?
    {
        stats.received += 1;
        // Frame = [8-byte BE seq][signed_bytes]. A short frame is a protocol error.
        if frame.len() < 8 {
            // Typed, not `bail!` (issue #482): the bytes arrived intact and this node read
            // them, so there is no io error to classify on and a String error would be
            // reported as link downtime. See `PeerIntegrityError`.
            return Err(PeerIntegrityError::new(format!(
                "pull: response frame is {} byte(s), shorter than the 8-byte seq prefix — \
                 the peer is serving an incompatible wire format",
                frame.len()
            ))
            .into());
        }
        let seq = i64::from_be_bytes(frame[..8].try_into().expect("8 bytes"));
        let signed = &frame[8..];
        match db
            .execute("SELECT apply_remote_node_event($1)", &[&signed])
            .await
        {
            Ok(_) => {
                stats.admitted += 1;
                // Auto-release (issue #111): a re-offered event that now applies is no longer
                // quarantined — drop any stale pen row for these bytes. Gate on `floor.is_some()`
                // (this peer has at least one unresolved pen), NOT on "after_seq < last_seq":
                // when a pen's refused_seq sits ABOVE the committed cursor (a pen written, then a
                // transport error before the EOF checkpoint), the pull STILL re-offers and may
                // re-apply it, and the release must fire — otherwise the resolved row lingers and
                // the pull stays loud forever. With no pen (the common forward path) this is
                // skipped entirely, so a clean full sweep does no per-event DELETE.
                if floor.is_some() {
                    let digest = event_address(signed);
                    db.execute(
                        "DELETE FROM node_event_quarantine WHERE content_digest = $1",
                        &[&digest],
                    )
                    .await
                    .map_err(|e| {
                        LocalDbFault::new(
                            "auto-releasing a node quarantine row on successful apply",
                            e,
                        )
                    })?;
                }
            }
            // Classify the refusal by RE-VERIFYING the bytes ONCE (bind the error for the
            // reason — do not verify twice). Four outcomes: unverifiable → pen; a verifiable
            // P0001 that is a SUBSTITUTION → pen (#619); any other verifiable P0001 (the
            // deliberate deny-all) → skip-and-sweep; anything else → freeze.
            Err(e) => match verify_self_described(signed) {
                Err(ve) => {
                    // UNVERIFIABLE: never applies without repair. Pen it durably and record the
                    // serving seq as the re-offer floor. `ve` is the legible reason (same
                    // vocabulary the DB DETAIL carries, issue #109).
                    let reason = ve.to_string();
                    let digest = event_address(signed);
                    match pen_or_freeze(db, &peer_key, signed, &digest, seq, &reason).await {
                        PenOutcome::Penned => stats.quarantined += 1, // held → cursor may advance
                        PenOutcome::Frozen => {
                            stats.frozen = Some(seq);
                            break;
                        }
                    }
                }
                // Bytes VERIFY, but the door refused. Distinguish a DELIBERATE refusal from a
                // transient DB fault by SQLSTATE: apply_remote_node_event's refusals are all
                // bare `RAISE EXCEPTION` (P0001, db/001's contract). The rule has one home (#652).
                Ok(body) if refusal_is_deliberate(e.code().map(|c| c.code())) => {
                    // #619 / ADR-0073: ONE question before skipping. A P0001 is normally the
                    // self-healing deny-all — but a rival under an id this node already holds can
                    // never apply (the id is taken), so it is penned as evidence instead. Asked of
                    // the TABLE, not of the SQLSTATE or the door's sentence: see sync/substitution.rs.
                    let offered = event_address(signed);
                    let held = match substitution::held_content_address(db, &body.event_id).await {
                        Ok(held) => held,
                        Err(le) => {
                            // Could not tell whether it is a substitution: FREEZE, never advance
                            // past a refusal this loop could not classify.
                            eprintln!(
                                "pull: could not check node_event at seq {seq} for a \
                                 substitution: {} — freezing",
                                operator_chain(&le)
                            );
                            stats.frozen = Some(seq);
                            break;
                        }
                    };
                    match substitution::substitution_reason(
                        &body.event_id,
                        held.as_deref(),
                        &offered,
                    ) {
                        // Deliberately no per-event log line: an ACKED row is still re-offered on
                        // every full sweep, and a per-event line would keep printing after a human
                        // had decided. The loud signal is `run`'s INTEGRITY line, which counts only
                        // UNACKED rows — the unverifiable arm's convention too.
                        Some(reason) => {
                            match pen_or_freeze(db, &peer_key, signed, &offered, seq, &reason).await
                            {
                                PenOutcome::Penned => stats.quarantined += 1,
                                PenOutcome::Frozen => {
                                    stats.frozen = Some(seq);
                                    break;
                                }
                            }
                        }
                        // The normal, self-healing deny-all (un-trusted author / unknown type):
                        // skip-and-advance; re-offered on a later peer.added / code arrival + full
                        // sweep.
                        None => {
                            stats.rejected += 1;
                            // #474 item 1: this is the arm where the door's own `RAISE` text IS
                            // the entire diagnosis — untrusted author? unknown event type? —
                            // and `{e}` printed `db error` in its place. The reason was one
                            // `as_db_error()` away the whole time.
                            eprintln!(
                                "pull: node_event refused (recoverable, non-fatal): {}",
                                legible_db_error(&e)
                            );
                        }
                    }
                }
                // Verifiable, no verdict, but the failure is attributable to THESE BYTES and
                // will recur identically forever (#621): a cast in the 22 class, a CHECK
                // violation, an XX000 out of a function fed adversarial bytes. Freezing here is
                // what wedged a link permanently — the retry meets the same error, and nothing
                // is penned, so there is no ack remedy either. PEN it instead: durably held,
                // loud through `pending`, ack-able, and auto-released the moment a later build
                // admits the event (the `floor.is_some()` delete above).
                //
                // No per-event log line, the substitution arm's convention: an acked row is
                // still re-offered on every full sweep, and a line here would keep printing
                // after a human had decided. The REASON travels on the pen row instead, in the
                // DATABASE's vocabulary (SQLSTATE included) rather than the door's — writing a
                // non-verdict in the door's voice is what #480 was filed about, one plane over.
                // It is peer-influenced text and is NOT counted against the pen's byte quota,
                // which sums `signed_bytes` only. Nothing truncates it, either: a PostgreSQL
                // message that quotes the offending field can be about as large as that field,
                // and DETAIL/HINT ride along. So the reason is bounded by the ROW-count quota,
                // not by the byte quota — adequate today (PostgreSQL truncates each column to
                // 64 chars in a CHECK violation's "Failing row contains" DETAIL, and the door
                // guards catch the casts that would quote a whole field), but the honest
                // statement is that it is unmetered, not that it is bounded at some multiple.
                //
                // HOW A ROW OF THIS KIND LEAVES THE PEN, exactly (PR #627 review, finding 1):
                // by APPLYING (the auto-release above), or by an ack. Releasing it when the door
                // later reaches a P0001 VERDICT about the same bytes would be the tempting third
                // way, and it is wrong twice over: the deny-all arm cannot tell which KIND of pen
                // row it would be deleting without reading the reason TEXT — the one thing this
                // loop never classifies on — and a substitution row must never auto-release
                // (ADR-0073). So the upgrade that converts this raise into a verdict (which is
                // precisely what db/007 did for the four known ones) leaves the row penned and
                // the pull loud until a human acks it. Every operator-facing sentence about the
                // pen says that; do not let one of them drift back to "fix the cause".
                Ok(_) if deterministic_apply_failure(e.code().map(|c| c.code())) => {
                    let digest = event_address(signed);
                    let reason = format!(
                        "the door did not reach a verdict, and will fail on these bytes \
                         identically every time: {}",
                        legible_db_error(&e)
                    );
                    match pen_or_freeze(db, &peer_key, signed, &digest, seq, &reason).await {
                        PenOutcome::Penned => stats.quarantined += 1,
                        PenOutcome::Frozen => {
                            stats.frozen = Some(seq);
                            break;
                        }
                    }
                }
                // Any OTHER error on a verifiable event is THIS NODE'S OWN trouble: a transient
                // DB fault (serialization_failure / deadlock / statement_timeout / disk-full …)
                // or a dropped connection (no db_error object). FREEZE — advancing past it would
                // silently lose a valid event until the next full sweep (the #111 review's A1).
                Ok(_) => {
                    // #474 item 2: the cursor HALTS here, which makes this the most
                    // consequential line in the loop — and `{e}` could not separate
                    // `40001`/`40P01` (retry, self-heals) from `53100` (disk full) from
                    // `42501` (a missing grant) from a dropped connection. That is the
                    // exact list `deterministic_apply_failure` now claims as local.
                    //
                    // WHY STOPPING IS RIGHT HERE, stated carefully, because the obvious reason
                    // is wrong: it is NOT that every one of them is transient. A revoked grant
                    // (`42501`) or a missing table (`42P01`) is as permanent as any poison byte.
                    // It is that the REMEDY IS LOCAL AND AVAILABLE — the operator restores the
                    // grant, fixes the disk, waits out the failover, and the link resumes with
                    // every event intact. #621's wedge was unfixable because the cause lived in
                    // the peer's bytes and nothing was penned, so there was no remedy at all.
                    // Locality of the remedy, not transience, is the line this arm draws.
                    eprintln!("{}", local_fault_freeze_line(seq, &legible_db_error(&e)));
                    stats.frozen = Some(seq);
                    break;
                }
            },
        }
        // Advance over the HANDLED event (applied / penned / skipped); a frozen event `break`s
        // above, so it is never counted as handled. NOTE: with the freeze `break`, correctness
        // relies on `serve` streaming in `seq` order (it does — `ORDER BY seq`): the `break`
        // stops the advance BELOW the frozen seq, and tracking the max keeps the checkpoint at
        // the contiguous handled prefix. (If serve ever streamed out of order, a frozen low seq
        // arriving after a handled higher seq could be checkpointed past — so keep serve ordered.)
        if seq > max_seq {
            max_seq = seq;
        }
    }
    // Clean EOF (or a freeze `break`) reached: checkpoint the handled prefix through the
    // advance-only door. A mid-stream *transport* error returned above without reaching here,
    // so the cursor never moves past an event we did not durably handle.
    if max_seq > after_seq || full_sweep {
        db.execute(
            "SELECT checkpoint_sync_cursor($1,$2)",
            &[&peer_key, &max_seq],
        )
        .await
        .map_err(|e| LocalDbFault::new("checkpointing sync cursor", e))?;
    }
    // The LOUD signal: this peer's unacked pen rows AFTER the cycle. `run` logs a distinct
    // integrity line every cycle while this is non-zero — until the event itself APPLIES on a
    // later offer, which is the only thing that releases a row by itself (unverifiable bytes
    // reach it once the cause is fixed; a deterministic no-verdict failure only if a later build
    // admits the bytes; a substitution never can, the id is taken) — or a human acks the row.
    let pending: i64 = db
        .query_one(
            "SELECT count(*) FROM node_event_quarantine WHERE peer = $1 AND NOT acked",
            &[&peer_key],
        )
        .await
        .map_err(|e| LocalDbFault::new("counting unacked node quarantine rows", e))?
        .get(0);
    stats.pending = pending as u64;
    Ok(stats)
}

// ---------------------------------------------------------------------------
// run — unattended serve + periodic pull (mirrors `cairn-sync run`).
// ---------------------------------------------------------------------------

/// Serve in the background and pull from `peer` every `interval` seconds, surviving
/// connect errors (a sustained outage is logged as a partition and the loop keeps
/// going — availability over consistency). Runs until cancelled.
pub async fn run(
    listen: SocketAddr,
    peer: SocketAddr,
    db_conn: &str,
    sk: &SigningKey,
    interval_secs: u64,
) -> anyhow::Result<()> {
    // ONE live trust set, shared by the inbound serve verifier AND every outbound
    // pull. Re-snapshotting it each cycle (below) makes peer.added / peer.revoked
    // take effect on BOTH paths with no process restart: the rustls verifier
    // closures read this set live, so the already-built serve `ServerConfig` and
    // pull `ClientConfig` honour a revocation on the very next handshake. (Earlier
    // this froze the serve-side set for the process lifetime — PR #28 review,
    // finding 1.)
    let trust_set: TrustSet = Arc::new(RwLock::new(HashSet::new()));
    let boot_db = db::connect(db_conn)
        .await
        .context("run: connecting boot DB")?;
    refresh_trust_set(&boot_db, &trust_set)
        .await
        .context("run: initial trust snapshot")?;

    let (addr, serve_cfg) =
        bind_serve(listen, db_conn, sk, trust_store_from_set(trust_set.clone())).await?;
    eprintln!("run: serving on {addr}, pulling {peer} every {interval_secs}s");
    let serve_handle = tokio::spawn(serve(serve_cfg));

    // The pull side reads the SAME live set, so its TLS config is also built once.
    let client_tls = transport::client_config(sk, trust_store_from_set(trust_set.clone()))?;
    let db_conn = db_conn.to_string();
    let mut ticker = tokio::time::interval(std::time::Duration::from_secs(interval_secs.max(1)));
    let mut cycle: u64 = 0;
    // Snapshot of the trust set as of the previous cycle, to detect peering changes.
    let mut prev_trust: HashSet<String> = trust_set.read().map(|s| s.clone()).unwrap_or_default();
    loop {
        ticker.tick().await;
        cycle += 1;
        // ONE DB connection per cycle, used for BOTH the trust refresh and applying
        // the pull's admitted events (previously this opened two short-lived
        // connections per cycle — PR #28 review follow-up). It is dropped at the end
        // of the iteration, so the loop never accumulates connections and a DB
        // restart is picked up by the next cycle's reconnect.
        let cycle_db = match db::connect(&db_conn).await {
            Ok(c) => c,
            // A database error, and ALREADY legible: `db::connect` renders through
            // `legible_db_error` and returns `anyhow`. The name records that rather than
            // hiding it — there is nothing to fix at this site.
            Err(connect_err) => {
                eprintln!(
                    "run: DB unreachable, serving last-known set, skipping pull: {}",
                    operator_chain(&connect_err)
                );
                if serve_handle.is_finished() {
                    anyhow::bail!("run: serve task exited unexpectedly");
                }
                continue;
            }
        };
        // Re-snapshot the live set so peering changes since the last cycle apply to
        // serve AND pull. A failed refresh is non-fatal: the last-known set stays in
        // force. During a DB outage a pending revocation therefore lands only once
        // the DB is reachable again — the deliberate availability-over-consistency
        // trade (we never halt federation on a transient DB blip); the still-pinned
        // mTLS + in-DB admission gate remain the hard floor regardless.
        // This is the instance of #474 that was actually OBSERVED (the other eleven
        // `.context()`→`LocalDbFault` conversions in the same sweep are the same species):
        // `refresh_trust_set` used `.context()` over a postgres call, so the line printed
        // the context and dropped the cause. It now renders through `LocalDbFault`.
        if let Err(refresh_err) = refresh_trust_set(&cycle_db, &trust_set).await {
            eprintln!(
                "run: trust refresh failed, serving last-known set: {}",
                operator_chain(&refresh_err)
            );
        }
        // Full sweep on cadence OR whenever the active peer set changed this cycle (so a
        // freshly-peered node's backlog is pulled at once, not after FULL_SWEEP_EVERY).
        let now_trust: HashSet<String> = trust_set.read().map(|s| s.clone()).unwrap_or_default();
        let trust_changed = now_trust != prev_trust;
        prev_trust = now_trust;
        // `% == 0` (not `is_multiple_of`, stabilized only in Rust 1.87) keeps this
        // within the workspace MSRV (rust-version = "1.74"); the clippy lint that
        // prefers the newer method is therefore allowed here.
        #[allow(clippy::manual_is_multiple_of)]
        let full_sweep = trust_changed || cycle % FULL_SWEEP_EVERY == 0;

        match pull_into(peer, client_tls.clone(), &cycle_db, full_sweep).await {
            Ok(s) => {
                eprintln!(
                    "run: pull {peer}: full_sweep={full_sweep} received={} admitted={} \
                     rejected={} quarantined={} pending={}",
                    s.received, s.admitted, s.rejected, s.quarantined, s.pending
                );
                // LOUD integrity signal (issue #111): while this peer has unacked
                // quarantined node_events, say so every cycle — the operator must fix the
                // cause (unverifiable bytes then auto-release; a substitution never does, and a
                // deterministic no-verdict failure only does if the event later APPLIES — see the
                // arm that pens it) or ack the row. Not fatal: the loop keeps serving
                // and pulling (availability over consistency).
                // A frozen cursor returns `Ok`, so neither `LOCAL FAULT` nor `PARTITION`
                // can fire for it — this is the only line that says the node is stuck
                // (PR #478 review, finding 6).
                if let Some(seq) = s.frozen {
                    eprintln!("{}", frozen_cursor_line(&peer.to_string(), seq));
                }
                if s.pending > 0 {
                    eprintln!(
                        "run: INTEGRITY: {} unacked quarantined node_event(s) from {peer} — \
                         inspect `cairn-node quarantine` (each row's reason says why: unverifiable \
                         bytes, a substitution under an event_id this node already holds, or an \
                         apply that failed deterministically without reaching a verdict), then fix \
                         the cause or `ack-quarantine`. Only bytes that later APPLY release \
                         themselves; a substitution never does, and a fix that turns a \
                         deterministic failure into a refusal does not either — ack those",
                        s.pending
                    );
                }
            }
            // #474 item 3 / #469: a failed pull is NOT automatically a partition. Every
            // postgres call in `pull_into` talks to THIS node's database — the peer is
            // reached over TLS/TCP — so a `tokio_postgres::Error` anywhere in the chain
            // means the local database failed, whatever the link was doing. (It does not
            // prove the link was healthy, and would not separate the two at all if
            // `db_conn` ever pointed at a remote Postgres — PR #478 review, I10.) Calling that a
            // partition sends an operator to the WAN for a local write failure and charges
            // link downtime for it. Neither class is fatal: the loop keeps serving and
            // pulling (availability over consistency).
            Err(pull_err) => match pull_failure_class(&pull_err) {
                PullFailureClass::LocalFault => eprintln!(
                    "run: LOCAL FAULT pulling {peer} — this node's own DATABASE, not the \
                     peer and not the link: {}. Fix the local database fault; the \
                     next cycle re-offers from wherever the cursor actually is and \
                     re-applies idempotently either way.",
                    operator_chain(&pull_err)
                ),
                // The peer answered and its answer was unusable (issue #482). The
                // non-fatal loop is the same; the operator instruction is not. Naming the
                // pin case explicitly is the point: the class alone would still leave a
                // revoked key and an oversized frame looking identical, and the first of
                // those is a security event.
                //
                // `PEER INTEGRITY`, not the bare `INTEGRITY` a first draft used (PR #493
                // review): the `Ok` arm above already prints `run: INTEGRITY:` for a
                // completely different condition — unacked pen rows, whose remedy is
                // `cairn-node quarantine` — so one search term covered two findings. A
                // monitor keyed on `INTEGRITY` still sees both; one keyed on `PEER
                // INTEGRITY` or on `INTEGRITY:` now sees exactly one.
                //
                // The pin sentence names BOTH directions deliberately. Under TLS 1.3 the
                // client half of the handshake completes before the server has verified the
                // client certificate, so a peer that has revoked US surfaces here too — as
                // an alert on the first frame rather than at `connect` — and sending the
                // operator to run `cairn-node peers` on this node would be sending them to
                // the one machine where nothing is wrong.
                PullFailureClass::Integrity => eprintln!(
                    "run: PEER INTEGRITY pulling {peer} — the peer ANSWERED and its answer \
                     or its identity was unusable; the link is not the place to look: {}. \
                     If this is the mTLS handshake or the first frame after it, a pinned \
                     key no longer matches: check `cairn-node peers` HERE for a rotated or \
                     revoked peer key, and check this node's own key in the peer's trust \
                     set — a peer that has revoked US fails the same way. Otherwise the \
                     peer is serving a wire format this build cannot read.",
                    operator_chain(&pull_err)
                ),
                // A sustained outage = a partition. Logged, never fatal.
                //
                // Rendered as a CHAIN, not as `{pull_err}` (PR #478 review, finding 2):
                // every transport failure on this path is a `.context()` over an
                // `io::Error`, so the plain form printed `connecting to 10.0.0.3:9443`
                // and dropped the errno — and *refused* / *timed out* / *no route* are
                // three different operator actions. It also drops `with_io_timeout`'s
                // `(stalled peer)` text, which is the ONLY thing separating a peer that
                // is silent from one that is gone.
                PullFailureClass::Partition => {
                    eprintln!(
                        "run: PARTITION pulling {peer}: {}",
                        operator_chain(&pull_err)
                    )
                }
            },
        }
        if serve_handle.is_finished() {
            anyhow::bail!("run: serve task exited unexpectedly");
        }
    }
}
