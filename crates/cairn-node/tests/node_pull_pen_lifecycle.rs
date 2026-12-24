//! #634 — how a pen row LEAVES the node pen, and what the puller does when the pen is FULL.
//!
//! `node_pull_deterministic_refusal.rs` proves what ENTERS the pen (#621). Three claims about the
//! rest of a row's life were made in `pull_into`'s comments, in ADR-0074 and in db/022. Nothing
//! held the first or the third. The second was held for UNVERIFIABLE pens only
//! (`node_quarantine.rs::a_penned_event_that_now_applies_is_auto_released`), never for a
//! deterministic one, which is the kind whose doc promises it:
//!
//! | the claim | the test | what breaks without it |
//! | --- | --- | --- |
//! | at the per-peer cap the pen refuses and the cursor FREEZES | [`a_full_pen_freezes_the_cursor_and_an_ack_frees_it`] | a peer serving ever-different refused bytes fills this node's disk, or the refusal past the cap is silently lost |
//! | a deterministic pen AUTO-RELEASES when a later build admits the bytes | [`a_deterministic_pen_is_released_when_the_event_later_applies`] | "a wrongly-penned valid event is self-healing" — the argument for penning an unknown SQLSTATE at all — is false |
//! | a later P0001 VERDICT about the same bytes does NOT release it | [`a_later_verdict_does_not_release_a_deterministic_pen`] | the tempting third release path would also delete substitution rows, which must never auto-release (ADR-0073) |
//!
//! All three run through the real `pull_into` over the single-DB mTLS self-pull, with the door
//! failure injected by the `cairn_test_*` trigger from `common/node_plane_kit.rs`.

#[path = "common/node_plane_kit.rs"]
mod node_plane_kit;

use cairn_node::{db, sync};
use node_plane_kit::{
    call, clear_injected_faults, cs, cursor, full_pull, inject_failure, pen_count, poisoned_event,
    remove_injected_failure, self_node, serve_raw, SelfNode,
};

/// The `reason` every filler row carries, so the test can ack one and delete them all by name.
const FILLER_REASON: &str = "cairn-test-634 filler";

/// Put `rows` unacked pen rows under this node's self-pull peer, by direct INSERT.
///
/// Reaching the cap through the puller would need ten thousand served events; the quota is a
/// COUNT over the table, so rows that merely exist are indistinguishable from rows the puller
/// penned. Each row gets a distinct digest (the primary key) and one byte of `signed_bytes`, so
/// the pen stays far below its separate BYTE cap and only the row cap is in play.
async fn fill_pen(n: &SelfNode, rows: i64) {
    n.a.execute(
        "INSERT INTO node_event_quarantine
             (content_digest, signed_bytes, peer, refused_seq, reason)
         SELECT '\\x1220'::bytea || digest(g::text, 'sha256'), '\\x00'::bytea,
                $1::text, 1, $2::text
           FROM generate_series(1, $3::bigint) g",
        &[&n.addr.to_string(), &FILLER_REASON, &rows],
    )
    .await
    .expect("the owner may seed pen rows");
}

/// THE QUOTA. One row below the cap the pen still accepts; AT the cap it refuses, and the puller
/// freezes the cursor below the refused event instead of advancing past bytes nothing holds.
///
/// The first served event is the boundary control: it pens, which proves the freeze on the second
/// is the quota speaking and not a broken fixture. The ack at the end is the remedy the freeze
/// line prints (`inspect + ack, or delete, to release`) — only UNACKED rows count against the
/// cap, so one ack must let the held event in.
#[tokio::test]
async fn a_full_pen_freezes_the_cursor_and_an_ack_frees_it() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let n = self_node(&base, "127.0.0.1:0").await;
    clear_injected_faults(&n).await;
    let cap = sync::MAX_NODE_QUARANTINE_ROWS_PER_PEER;
    fill_pen(&n, cap - 1).await;
    inject_failure(&n, "23514").await;

    let seq_fits = serve_raw(&n.a, &poisoned_event(&n, 7)).await;
    let seq_over = serve_raw(&n.a, &poisoned_event(&n, 8)).await;

    let stats = full_pull(&base, &n).await;
    // ONE assertion over both halves of the boundary, so a quota that is gone (both events pen,
    // nothing freezes) and a quota that is one row too tight (the first event freezes) each fail
    // HERE, under the sentence that states the claim, rather than under half of it.
    assert_eq!(
        (stats.quarantined, stats.frozen),
        (1, Some(seq_over)),
        "one row below the cap the pen must still accept; AT the cap it refuses, and the cursor \
         must freeze below the event it could not hold — advancing would lose the refusal until \
         the next full sweep: {stats:?}"
    );
    assert_eq!(
        pen_count(&n.a).await,
        cap,
        "the pen holds exactly the cap, never one more: a peer's bytes must not grow it"
    );
    let at = cursor(&n).await;
    assert!(
        at.is_some_and(|c| c >= seq_fits && c < seq_over),
        "the cursor advanced past the penned event and stopped below the unheld one: {at:?}"
    );

    // The remedy: ack ONE row. Acked rows are kept (the record of the decision) but stop
    // counting, so the event the pen turned away now fits.
    n.a.execute(
        "UPDATE node_event_quarantine SET acked = TRUE
          WHERE content_digest = (SELECT content_digest FROM node_event_quarantine
                                   WHERE reason = $1 LIMIT 1)",
        &[&FILLER_REASON],
    )
    .await
    .unwrap();
    let stats = full_pull(&base, &n).await;
    assert_eq!(
        stats.frozen, None,
        "an ack must free quota, or 'ack to release' is a remedy that does not work: {stats:?}"
    );
    assert_eq!(
        pen_count(&n.a).await,
        cap + 1,
        "the event that was turned away is now penned, beside the acked row that made room"
    );

    remove_injected_failure(&n).await;
    n.a.execute(
        "DELETE FROM node_event_quarantine WHERE reason = $1",
        &[&FILLER_REASON],
    )
    .await
    .unwrap();
}

/// THE SELF-HEALING HALF. A deterministic pen is released the moment the same bytes APPLY — which
/// is what happens when a later build stops raising on them.
///
/// The event is submitted through the real local door FIRST, so this node genuinely holds it
/// under its own `event_id`; only then is the failure injected on its re-offer. That order is the
/// point. A row planted by `serve_raw` could never apply at all: its bytes already sit in
/// `node_event` under a different id, so with the fault removed the retry meets `23505` on
/// `content_address` and is penned again — the test would pass or fail on a fixture artifact.
/// A held event re-applies idempotently (`ON CONFLICT (node_event_id) DO NOTHING`), which is
/// exactly the "it applies now" a release must follow.
#[tokio::test]
async fn a_deterministic_pen_is_released_when_the_event_later_applies() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let n = self_node(&base, "127.0.0.1:0").await;
    clear_injected_faults(&n).await;

    let held = poisoned_event(&n, 9);
    call(&n.a, "submit_node_event", &held)
        .await
        .expect("the local door admits this node's own peer.added");
    // A BEFORE INSERT trigger fires ahead of the ON CONFLICT check, so the re-offer of a held
    // event still reaches it.
    inject_failure(&n, "23514").await;

    let stats = full_pull(&base, &n).await;
    assert_eq!(
        stats.quarantined, 1,
        "non-vacuity: the event must be PENNED first, or the release below measures nothing: \
         {stats:?}"
    );
    assert_eq!(pen_count(&n.a).await, 1);

    // "A later build admits the bytes": the door stops raising on them.
    remove_injected_failure(&n).await;
    let stats = full_pull(&base, &n).await;
    assert_eq!(
        pen_count(&n.a).await,
        0,
        "the event applied, so its pen row must be gone. This is the claim the whole 'a wrong \
         pen is self-healing' argument rests on (deterministic_apply_failure's doc): without \
         the release, penning an unknown SQLSTATE asks a human to ack a VALID event: {stats:?}"
    );
    assert_eq!(stats.pending, 0, "and the pull is quiet again: {stats:?}");
    assert_eq!(stats.frozen, None, "{stats:?}");
}

/// THE DELIBERATE NEGATIVE. The door later reaching a P0001 VERDICT about the same bytes does NOT
/// release the row — it stays penned and the pull stays loud until a human acks it.
///
/// Read "the row stays penned after the cause is fixed" as a bug, add a release to the deny-all
/// arm, and this fails. That release would be wrong twice over (ADR-0074, and the `HOW A ROW OF
/// THIS KIND LEAVES THE PEN` block in `pull_into`): the deny-all arm cannot tell which KIND of
/// pen row it would be deleting without classifying on the reason TEXT, and a substitution row
/// must never auto-release (ADR-0073).
#[tokio::test]
async fn a_later_verdict_does_not_release_a_deterministic_pen() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let n = self_node(&base, "127.0.0.1:0").await;
    clear_injected_faults(&n).await;
    inject_failure(&n, "23514").await;
    serve_raw(&n.a, &poisoned_event(&n, 10)).await;

    let stats = full_pull(&base, &n).await;
    assert_eq!(stats.quarantined, 1, "penned first: {stats:?}");

    // The upgrade that turns the raise into a verdict — what db/007 did for the four known ones.
    // P0001 is what a bare `RAISE EXCEPTION` carries.
    inject_failure(&n, "P0001").await;
    let stats = full_pull(&base, &n).await;
    assert!(
        stats.rejected >= 1,
        "non-vacuity: the door must have reached a VERDICT about the bytes this time, taking \
         the skip-and-advance arm: {stats:?}"
    );
    assert_eq!(
        stats.quarantined, 0,
        "a verdict is skipped, not penned again: {stats:?}"
    );
    assert_eq!(
        pen_count(&n.a).await,
        1,
        "the row penned under the earlier no-verdict failure is STILL THERE: a verdict is not \
         an apply, and only an apply or an ack releases a row"
    );
    assert!(
        stats.pending >= 1,
        "and the pull stays loud about it until a human acks: {stats:?}"
    );
    assert_eq!(stats.frozen, None, "{stats:?}");
    remove_injected_failure(&n).await;
}
