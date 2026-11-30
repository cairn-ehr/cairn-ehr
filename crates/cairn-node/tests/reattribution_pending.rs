//! Reading the moves that wait for a countersignature (#1219; ADR-0118/0119; design
//! `docs/superpowers/specs/2026-11-30-reattribution-slice-3-countersign-design.md` §5):
//! `cairn_reattribution_pending(p_chart)` (db/094).
//!
//! # What is asserted
//!
//! The read lists a move exactly when db/093's ONE rule (`cairn_reattribution_pending_state`)
//! says it is pending: it states `needs` 1 and is neither countersigned nor withdrawn. It lists
//! only moves held AND replay-eligible (a deferred move is not acted on, so it is not shown as
//! waiting either), per chart (as `from` or `to`) or node-wide, Tier 3 first and then oldest
//! first. Its `tier3` is db/094's `cairn_reattribution_tier3`, asked on read.
//!
//! The one-pending-per-note rule holds only at THIS node's door: a peer's pending move of the
//! same note is admitted as stated (ADR-0061 decision 3), so the read lists every pending move,
//! several per note when that happens.
//!
//! # Reading around other suites' moves
//!
//! The suites share one database, and `case` truncates the follow-up tables, so a move another
//! suite countersigned reads as pending here. The node-wide read is therefore narrowed to this
//! test's own moves ([`only`]); a per-chart read of a fresh chart is asserted whole.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

mod common;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;

use cairn_event::{event_address, sign_attestation};
use cairn_node::db;
use cairn_node::medication::sealed_submit::seal_and_sign;
use cairn_node::reattribution::reattribution_body;
use common::{db_msg, submit_registration};
use countersign_kit::*;
use note_vouch_kit::ORIGIN;
use reattribution_kit::{note_move, register_synthetic, REASON};
use tokio_postgres::Client;
use uuid::Uuid;

macro_rules! db_test {
    ($name:ident, |$c:ident| $body:block) => {
        #[tokio::test]
        async fn $name() {
            let Some(base) = common::cs() else {
                eprintln!("skipped: set CAIRN_TEST_PG");
                return;
            };
            let _guard = db::test_serial_guard(&base).await.unwrap();
            #[allow(unused_mut)]
            let mut $c = db::connect_and_load_schema(&base).await.unwrap();
            $body
        }
    };
}

/// One row of the read.
#[derive(Debug, PartialEq)]
struct Pending {
    mv: Uuid,
    from: Uuid,
    to: Uuid,
    mover: String,
    basis: String,
    reason: String,
    events: Vec<Uuid>,
    tier3: bool,
}

const READ: &str =
    "SELECT move::text, from_chart::text, to_chart::text, mover_key, basis, reason, \
                           array(SELECT e::text FROM unnest(events) e), tier3, recorded_at \
                      FROM cairn_reattribution_pending($1::text::uuid)";

/// The read, for `chart` or node-wide, in its own order.
async fn pending(c: &Client, chart: Option<Uuid>) -> Vec<Pending> {
    let chart = chart.map(|u| u.to_string());
    c.query(READ, &[&chart])
        .await
        .unwrap_or_else(|e| panic!("cairn_reattribution_pending: {}", db_msg(&e)))
        .iter()
        .map(|r| Pending {
            mv: r.get::<_, String>(0).parse().unwrap(),
            from: r.get::<_, String>(1).parse().unwrap(),
            to: r.get::<_, String>(2).parse().unwrap(),
            mover: r.get(3),
            basis: r.get(4),
            reason: r.get(5),
            events: r
                .get::<_, Vec<String>>(6)
                .iter()
                .map(|e| e.parse().unwrap())
                .collect(),
            tier3: r.get(7),
        })
        .collect()
}

/// The ids of `rows` that are among `mine`, in the read's order.
fn only(rows: &[Pending], mine: &[Uuid]) -> Vec<Uuid> {
    rows.iter()
        .map(|r| r.mv)
        .filter(|m| mine.contains(m))
        .collect()
}

/// Ids of `rows`, in the read's order.
fn ids(rows: &[Pending]) -> Vec<Uuid> {
    rows.iter().map(|r| r.mv).collect()
}

/// A fresh registered chart.
async fn chart(c: &Client, k: &Case) -> Uuid {
    let id = Uuid::now_v7();
    submit_registration(c, &k.w.node_sk, &k.w.node_kid, id, 0).await;
    id
}

/// A peer's move of the whole note from A to `to`, stating `needs`, admitted at the remote door.
async fn admitted(c: &Client, k: &Case, to: Uuid, needs: u8) -> Wire {
    let m = peer_move(c, k, k.w.a, to, needs).await;
    admit(c, &m).await;
    m
}

db_test!(pending_lists_exactly_the_waiting_moves, |c| {
    let k = case(&mut c).await;
    let (c_chart, d_chart, e_chart) = (
        chart(&c, &k).await,
        chart(&c, &k).await,
        chart(&c, &k).await,
    );
    let waiting = admitted(&c, &k, k.w.b, 1).await;
    let signed = admitted(&c, &k, c_chart, 1).await;
    admit(&c, &countersign(&c, &k, &signed).await).await;
    let withdrawn = admitted(&c, &k, d_chart, 1).await;
    admit(&c, &withdraw(&c, &k, &withdrawn, k.w.a).await).await;
    let none = admitted(&c, &k, e_chart, 0).await;
    let mine = [waiting.id, signed.id, withdrawn.id, none.id];

    let all = pending(&c, None).await;
    assert_eq!(only(&all, &mine), vec![waiting.id], "node-wide");
    let row = all.iter().find(|r| r.mv == waiting.id).unwrap();
    assert_eq!(
        row,
        &Pending {
            mv: waiting.id,
            from: k.w.a,
            to: k.w.b,
            mover: k.w.human_kid.clone(),
            basis: "misfiled".into(),
            reason: REASON.into(),
            events: k.set.clone(),
            tier3: false,
        }
    );
    assert_eq!(
        ids(&pending(&c, Some(k.w.a)).await),
        vec![waiting.id],
        "from"
    );
    assert_eq!(ids(&pending(&c, Some(k.w.b)).await), vec![waiting.id], "to");
    for (name, x) in [
        ("countersigned", c_chart),
        ("withdrawn", d_chart),
        ("needs 0", e_chart),
    ] {
        assert!(
            pending(&c, Some(x)).await.is_empty(),
            "the {name} move's chart"
        );
    }
});

db_test!(tier_three_sorts_first, |c| {
    let k = case(&mut c).await;
    let c_chart = chart(&c, &k).await;
    let training = register_synthetic(&c, &k.w).await;
    let older = admitted(&c, &k, k.w.b, 1).await;
    let newer = admitted(&c, &k, c_chart, 1).await;
    let tier3 = admitted(&c, &k, training, 1).await; // crosses the training line: Tier 3
    let want = vec![tier3.id, older.id, newer.id];
    let mine = [older.id, newer.id, tier3.id];

    let all = pending(&c, None).await;
    assert_eq!(
        only(&all, &mine),
        want,
        "node-wide: Tier 3 first, then oldest first"
    );
    let on_a = pending(&c, Some(k.w.a)).await;
    assert_eq!(ids(&on_a), want, "on A");
    let flags: Vec<bool> = on_a.iter().map(|r| r.tier3).collect();
    assert_eq!(flags, vec![true, false, false]);
});

// The one-pending rule is this node's door's: a peer's pending move of the same note arrives as
// stated, beside ours, and both wait.
db_test!(a_peers_pending_move_and_ours_are_both_listed, |c| {
    let k = case(&mut c).await;
    let c_chart = chart(&c, &k).await;
    let events: Vec<String> = k.set.iter().map(Uuid::to_string).collect();
    let mut body = reattribution_body(
        Uuid::now_v7(),
        k.w.a,
        &note_move(k.root, k.w.b),
        &events,
        1,
        &k.w.human_kid,
        db::next_hlc(&c, ORIGIN).await.unwrap(),
    )
    .unwrap();
    body.payload["needs"] = 1.into();
    let ours = wire(&body, &k.w.human_sk, &k.w.human_kid);
    c.execute(
        "SELECT submit_event($1, $2, $3)",
        &[&ours.signed, &ours.token, &ours.vk],
    )
    .await
    .unwrap_or_else(|e| panic!("our pending move was refused: {}", db_msg(&e)));
    let peers = admitted(&c, &k, c_chart, 1).await;

    assert_eq!(
        ids(&pending(&c, Some(k.w.a)).await),
        vec![ours.id, peers.id],
        "both wait, oldest first"
    );
    assert_eq!(ids(&pending(&c, Some(k.w.b)).await), vec![ours.id]);
    assert_eq!(ids(&pending(&c, Some(c_chart)).await), vec![peers.id]);
    assert_eq!(listed(&c, k.w.a).await, k.parts, "neither moved anything");
});

// A deferred move is not acted on (a rebuild skips it), so it is not shown as waiting either:
// the read asks cairn_replay_eligible, as the countersign's applier does.
db_test!(a_deferred_move_is_not_listed, |c| {
    let k = case(&mut c).await;
    let m = admitted(&c, &k, k.w.b, 1).await;
    assert_eq!(ids(&pending(&c, Some(k.w.b)).await), vec![m.id]);
    defer(&c, m.id, "identity.reattribute.asserted").await;
    assert!(
        pending(&c, Some(k.w.b)).await.is_empty(),
        "a deferred move is listed as waiting"
    );
    assert!(
        only(&pending(&c, None).await, &[m.id]).is_empty(),
        "node-wide"
    );
});

// The window reads the list (the countersigner's tray, slice 5's under-review); the
// advisory-actor role does not (#1129).
db_test!(the_window_reads_pending_moves_and_the_agent_cannot, |c| {
    let k = case(&mut c).await;
    let m = admitted(&c, &k, k.w.b, 1).await;
    let chart = Some(k.w.b.to_string());
    c.batch_execute("SET ROLE cairn_window").await.unwrap();
    let got = c.query(READ, &[&chart]).await;
    c.batch_execute("RESET ROLE").await.unwrap();
    let rows = got.unwrap_or_else(|e| panic!("as cairn_window: {}", db_msg(&e)));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].get::<_, String>(0), m.id.to_string());
    c.batch_execute("SET ROLE cairn_agent").await.unwrap();
    let got = c.query(READ, &[&chart]).await;
    c.batch_execute("RESET ROLE").await.unwrap();
    let err = got.expect_err("cairn_agent read the pending moves");
    assert!(
        db_msg(&err).contains("permission denied"),
        "{}",
        db_msg(&err)
    );
});

// The remote door admits a sealed row of any type unread when it has no key (db/020), so a
// sealed `identity.reattribute.asserted` row can sit in the log although no floor ever read it.
// It is not a move: the tray does not list it and the reader of every move skips it.
db_test!(a_sealed_row_of_the_moves_type_is_not_a_move, |c| {
    let k = case(&mut c).await;
    let events: Vec<String> = k.set.iter().map(Uuid::to_string).collect();
    let hlc = db::next_hlc(&c, "peer").await.unwrap();
    let body = reattribution_body(
        Uuid::now_v7(),
        k.w.a,
        &note_move(k.root, k.w.b),
        &events,
        1,
        &k.w.human_kid,
        hlc,
    )
    .unwrap();
    let id: Uuid = body.event_id.parse().unwrap();
    let (signed, _dek) = seal_and_sign(body, &k.w.human_sk).unwrap();
    let address = event_address(&signed);
    let row = Wire {
        id,
        address: hex::encode(&address),
        token: sign_attestation(&address, &k.w.human_kid, "attested", &k.w.human_sk).unwrap(),
        signed,
        vk: k.w.human_sk.verifying_key().to_bytes().to_vec(),
    };
    admit(&c, &row).await;
    let sealed: bool = c
        .query_one(
            "SELECT sealed FROM event_log WHERE event_id = $1::text::uuid",
            &[&id.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert!(sealed, "the premise: the row is held, sealed");

    assert!(
        only(&pending(&c, None).await, &[id]).is_empty(),
        "the tray lists a sealed row"
    );
    assert!(pending(&c, Some(k.w.a)).await.is_empty());
    let naming: Option<Vec<String>> = c
        .query_one(
            "SELECT (SELECT array_agg(m::text) FROM unnest( \
                         cairn_reattribution_moves_naming($1::text::uuid, $2::text[]::uuid[])) m)",
            &[&Uuid::now_v7().to_string(), &events],
        )
        .await
        .unwrap_or_else(|e| panic!("cairn_reattribution_moves_naming: {}", db_msg(&e)))
        .get(0);
    assert!(
        !naming.unwrap_or_default().contains(&id.to_string()),
        "a sealed row is read as a move naming the note"
    );
});
