//! A move and a write to the chart it moves from, at the same time (slice 2, Task 5; db/005's
//! `cairn_lock_chart`). Two connections: the first holds a move open, uncommitted; the second
//! writes to the source chart and must WAIT, then judge against the committed move. Without a
//! wait the second reads the note still on A, is admitted, and commits after the move: a row on
//! the wrong chart, and a set the move called closed that is not.
//!
//! # Which lock makes it wait
//!
//! Today a node's own authoring ticks the `hlc_state` row (`node_hlc_tick`) inside its
//! transaction before it reaches the door, and the move ticked it first, so a local writer
//! queues on that ROW lock before it ever asks for the chart lock. That serialization is
//! incidental (nothing promises the tick stays in the writer's transaction), so the sign-off test
//! mints its HLC BEFORE the move begins, as a raw-SQL client can, and then the chart lock is the
//! only thing that can make it wait: it asserts an ADVISORY wait. The addendum test goes through
//! `sign_note` as the window does, and asserts only that the writer waited and was refused.
//!
//! # A move and its countersign (slice 3)
//!
//! A peer's `needs` 1 move and its countersign can arrive in two sessions at once. Without a lock
//! the move's applier finds no countersign row (uncommitted) and the countersign's applier finds no
//! move (uncommitted): both commit, and the move never takes effect here while every other node and
//! a rebuild show it. db/093's `cairn_lock_reattribution` serializes both appliers on the move's
//! id, so the second runs after the first commits and reads it. Both orders are forced.
//!
//! # A withdraw and a countersign (slice 3, Task 4)
//!
//! A countersign and a withdraw of one held move can arrive in two sessions at once. A withdraw
//! always wins, whichever commits first: the countersign's applier must wait and then see the
//! withdrawal row, and the withdraw's applier must wait and then see (and undo) the overlay rows
//! the countersign wrote. Both serialize on the move's lock. Both orders are forced.
//!
//! An OLDER move of the same note can also arrive while a withdraw is applied (review round 1,
//! finding I1). The withdraw reads which other moves name its events before it holds the chart
//! locks; the older move, uncommitted then, is not among them. Without a re-check under the
//! locks the withdraw deletes the newer move's rows and re-runs nobody: the note reads on its
//! signed chart while every other node and a rebuild put it on the older move's destination.
//! The withdraw must either see the older move or refuse with 40001 so the sync pass retries it.
//!
//! # A countersign and a write to either chart (slice 3, Task 6)
//!
//! This node's own countersign takes effect inside its transaction: its door locks the move, then
//! both charts EXCLUSIVE. A note part written meanwhile to either chart must wait and then judge
//! against the committed move, so nothing lands on the chart the note left, and nothing is
//! refused on the chart it now reads under.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard`.

mod common;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;

use cairn_event::note_attestation::{VouchAct, VouchRole};
use cairn_event::{event_address, sign_attestation};
use cairn_node::db;
use cairn_node::medication::sealed_submit::seal_and_sign;
use cairn_node::reattribution::submit_move;
use common::cs;
use countersign_kit::{
    admit, assert_same, case, converged_state, countersign, countersign_as, listed, overlay_rows,
    peer_move, reproject, settle, snapshot, table_rows, try_admit, withdraw,
};
use note_vouch_kit::{address_hex, member, vouch_body, Vouch, ORIGIN};
use reattribution_kit::*;
use std::time::Duration;
use tokio_postgres::Client;
use uuid::Uuid;

/// The backend pid of `c`'s session, read before that session is given a statement that blocks.
async fn backend_pid(c: &Client) -> i32 {
    c.query_one("SELECT pg_backend_pid()", &[])
        .await
        .unwrap()
        .get(0)
}

/// Wait until the session `waiter` is waiting on a lock (`advisory` for the chart lock alone, else
/// any), or give up after five seconds: a writer that never waits is the defect, and the test's
/// assertions then say so.
///
/// The pid filter is what makes the wait mean anything. `db::test_serial_guard` is a session
/// advisory lock, so every sibling test of this binary queued on it is an ungranted `advisory`
/// row in `pg_locks`; counting those, the first poll returned true and the first session
/// committed before the second had met it.
async fn until_a_writer_waits(watch: &Client, waiter: i32, advisory_only: bool) -> bool {
    for _ in 0..100 {
        let n: i64 = watch
            .query_one(
                "SELECT count(*) FROM pg_locks \
                  WHERE NOT granted AND pid = $2 AND (NOT $1 OR locktype = 'advisory')",
                &[&advisory_only, &waiter],
            )
            .await
            .unwrap()
            .get(0);
        if n > 0 {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

/// [`until_a_writer_waits`], narrowed to ONE lock: the session `waiter` is waiting on the chart
/// lock of `chart` (db/005's `cairn_lock_chart`), not on any other advisory lock it might meet.
///
/// The chart lock is `pg_advisory_xact_lock(_shared)` on the bigint key
/// `hashtextextended('cairn.chart:' || chart, 0)`. `pg_locks` shows a one-bigint advisory key split
/// in two: `classid` is its high 32 bits, `objid` its low 32 bits, and `objsubid` is 1 (2 would be
/// the two-int4 form). So the key is rebuilt from the two halves and compared with the chart's.
async fn until_waiting_on_chart(watch: &Client, waiter: i32, chart: Uuid) -> bool {
    for _ in 0..100 {
        let n: i64 = watch
            .query_one(
                "SELECT count(*) FROM pg_locks l \
                  WHERE NOT l.granted AND l.pid = $1 AND l.locktype = 'advisory' \
                    AND l.objsubid = 1 \
                    AND ((l.classid::bigint << 32) | l.objid::bigint) \
                        = hashtextextended('cairn.chart:' || $2::text, 0)",
                &[&waiter, &chart.to_string()],
            )
            .await
            .unwrap()
            .get(0);
        if n > 0 {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

/// `note_vouch_kit::submit_vouch`, with an HLC the caller minted earlier.
async fn submit_vouch_at(c: &Client, v: &Vouch<'_>, hlc: cairn_event::Hlc) -> Result<Uuid, String> {
    let id = Uuid::now_v7();
    let (signed, dek) = seal_and_sign(vouch_body(id, hlc, v), v.sk).unwrap();
    let token = sign_attestation(&event_address(&signed), v.kid, v.role.as_wire(), v.sk).unwrap();
    let vk = v.sk.verifying_key().to_bytes().to_vec();
    c.execute(
        "SELECT submit_event($1, $2, $3, $4)",
        &[&signed, &Some(token), &Some(vk), &dek.as_bytes().as_slice()],
    )
    .await
    .map(|_| id)
    .map_err(|e| common::db_msg(&e))
}

/// The note's whole statement, as the move would name it.
async fn statement(c: &Client, root: Uuid) -> Vec<String> {
    c.query_one(
        "SELECT array(SELECT x::text FROM unnest(cairn_note_statement($1::text::uuid)) x)",
        &[&root.to_string()],
    )
    .await
    .unwrap()
    .get(0)
}

#[tokio::test]
async fn an_addendum_signed_while_its_note_moves_waits_and_is_refused() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c1 = db::connect_and_load_schema(&base).await.unwrap();
    let mut c2 = db::connect(&base).await.unwrap();
    let waiter = backend_pid(&c2).await;
    let watch = db::connect(&base).await.unwrap();
    let w = world(&c1).await;
    let (root, _, _) = compound(&mut c1, &w, w.a).await;
    let set = statement(&c1, root).await;

    let tx = c1.transaction().await.unwrap();
    submit_move(
        &tx,
        &w.mover(),
        ORIGIN,
        w.a,
        w.b,
        &note_move(root, w.b),
        &set,
    )
    .await
    .expect("the move is admitted");
    let writer = try_signed(&mut c2, &w, w.a, Some(root));
    let mover = async {
        let waited = until_a_writer_waits(&watch, waiter, false).await;
        tx.commit().await.unwrap();
        waited
    };
    let (late, waited) = tokio::join!(writer, mover);

    assert!(waited, "the addendum did not wait for the move");
    assert!(
        late.is_err(),
        "an addendum on A to a note that moved to B was admitted: {late:?}"
    );
    let on_a = cairn_node::note::read::list_patient_notes(&watch, w.a)
        .await
        .unwrap();
    assert!(on_a.notes.is_empty(), "a part is left on A");
}

/// An addendum DRAFT begun while its note is being moved (slice 5a, W15). db/070's door makes the
/// draft's header only under the chart lock (SHARED), so it waits for the move and then answers
/// `no-such-note`: the note is no longer on A. Without the wait it reads the note still on A and
/// makes a header the move's own check (db/070's open-addition rule) never saw: a draft on A
/// adding to a note on B, which can never be signed. The watch names the lock: chart A's.
#[tokio::test]
async fn an_addendum_draft_begun_while_its_note_moves_waits_and_finds_no_note() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c1 = db::connect_and_load_schema(&base).await.unwrap();
    let c2 = db::connect(&base).await.unwrap();
    let waiter = backend_pid(&c2).await;
    let watch = db::connect(&base).await.unwrap();
    let w = world(&c1).await;
    let (root, _, _) = compound(&mut c1, &w, w.a).await;
    let set = statement(&c1, root).await;
    let draft = Uuid::now_v7();

    let tx = c1.transaction().await.unwrap();
    submit_move(
        &tx,
        &w.mover(),
        ORIGIN,
        w.a,
        w.b,
        &note_move(root, w.b),
        &set,
    )
    .await
    .expect("the move is admitted");
    let writer = cairn_node::note::draft::save_part(
        &c2,
        draft,
        w.a,
        "ward-3-pc",
        Some("notewriter"),
        "and the family has been told",
        None,
        Some(root),
    );
    let mover = async {
        let waited = until_waiting_on_chart(&watch, waiter, w.a).await;
        tx.commit().await.unwrap();
        waited
    };
    let (late, waited) = tokio::join!(writer, mover);

    assert!(waited, "the addendum draft did not wait on chart A's lock");
    assert_eq!(
        late.unwrap(),
        cairn_node::note::draft::SaveOutcome::NoSuchNote,
        "a draft on A adding to a note that moved to B"
    );
    let header: i64 = watch
        .query_one(
            "SELECT count(*) FROM note_draft WHERE draft_id = $1::text::uuid",
            &[&draft.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(header, 0, "a draft header was made for a note that left A");
}

#[tokio::test]
async fn a_sign_off_filed_while_its_part_moves_waits_and_is_refused() {
    let Some(base) = cs() else { return };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c1 = db::connect_and_load_schema(&base).await.unwrap();
    let c2 = db::connect(&base).await.unwrap();
    let waiter = backend_pid(&c2).await;
    let watch = db::connect(&base).await.unwrap();
    let w = world(&c1).await;
    let (root, _, _) = compound(&mut c1, &w, w.a).await;
    let zed = member(&c1, "zed", "Dr Zed", "registrar").await;
    let address = address_hex(&c1, root).await;
    let set = statement(&c1, root).await;
    // Minted before the move takes the hlc_state row, so the door's chart lock is all it meets.
    let hlc = db::next_hlc(&c1, ORIGIN).await.unwrap();

    let tx = c1.transaction().await.unwrap();
    submit_move(
        &tx,
        &w.mover(),
        ORIGIN,
        w.a,
        w.b,
        &note_move(root, w.b),
        &set,
    )
    .await
    .expect("the move is admitted");
    let sign_off = Vouch {
        patient: w.a,
        target: root,
        address,
        act: VouchAct::SignOff,
        role: VouchRole::Attested,
        sk: &zed.sk,
        kid: &zed.kid,
    };
    let writer = submit_vouch_at(&c2, &sign_off, hlc);
    let mover = async {
        let waited = until_a_writer_waits(&watch, waiter, true).await;
        tx.commit().await.unwrap();
        waited
    };
    let (late, waited) = tokio::join!(writer, mover);

    assert!(waited, "the sign-off did not wait on the chart lock");
    assert!(
        late.as_ref()
            .is_err_and(|e| e.contains(&format!("lives on chart {}", w.b))),
        "a sign-off filed under A for a part that moved to B: {late:?}"
    );
    let stray: i64 = watch
        .query_one(
            "SELECT count(*) FROM clinical_note_attestation WHERE patient_id = $1::text::uuid",
            &[&w.a.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(stray, 0, "a vouch row on the chart the part left");
}

/// Hold `move_first`'s first event open on one connection, admit the other on a second, commit
/// both: the move must take effect, and a full rebuild must agree.
async fn a_move_and_its_countersign_in_two_sessions(move_first: bool) {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c1 = db::connect_and_load_schema(&base).await.unwrap();
    let c2 = db::connect(&base).await.unwrap();
    let waiter = backend_pid(&c2).await;
    let watch = db::connect(&base).await.unwrap();
    let k = case(&mut c1).await;
    settle(&c1).await;
    let m = peer_move(&c1, &k, k.w.a, k.w.b, 1).await;
    let s = countersign(&c1, &k, &m).await;
    let (one, two) = if move_first { (&m, &s) } else { (&s, &m) };

    let tx = c1.transaction().await.unwrap();
    admit(&tx, one).await;
    let second = admit(&c2, two);
    let first = async {
        let waited = until_a_writer_waits(&watch, waiter, false).await;
        tx.commit().await.unwrap();
        waited
    };
    let ((), waited) = tokio::join!(second, first);

    assert!(waited, "the second session never met the first");
    assert_eq!(
        listed(&watch, k.w.b).await,
        k.parts,
        "the countersigned move did not take effect"
    );
    let overlay: i64 = watch
        .query_one(
            "SELECT count(*) FROM event_reattribution WHERE by_event = $1::text::uuid",
            &[&m.id.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(overlay as usize, k.set.len(), "the overlay rows");
    let mut after = snapshot(&watch).await;
    after.push((
        "event_reattribution".into(),
        table_rows(&watch, "event_reattribution").await,
    ));
    reproject(&watch, "", true).await;
    let mut rebuilt = snapshot(&watch).await;
    rebuilt.push((
        "event_reattribution".into(),
        table_rows(&watch, "event_reattribution").await,
    ));
    assert_same(&rebuilt, &after, "after the race, full rebuild");
}

#[tokio::test]
async fn a_move_held_open_while_its_countersign_arrives_takes_effect() {
    a_move_and_its_countersign_in_two_sessions(true).await;
}

#[tokio::test]
async fn a_countersign_held_open_while_its_move_arrives_takes_effect() {
    a_move_and_its_countersign_in_two_sessions(false).await;
}

/// Admit a held move, then hold `withdraw_first`'s follow-up open on one connection while the
/// other arrives on a second: whichever commits first, the move must end withdrawn, and a full
/// rebuild must agree.
async fn a_withdraw_and_a_countersign_in_two_sessions(withdraw_first: bool) {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c1 = db::connect_and_load_schema(&base).await.unwrap();
    let c2 = db::connect(&base).await.unwrap();
    let waiter = backend_pid(&c2).await;
    let watch = db::connect(&base).await.unwrap();
    let k = case(&mut c1).await;
    let before = settle(&c1).await;
    let m = peer_move(&c1, &k, k.w.a, k.w.b, 1).await;
    admit(&c1, &m).await;
    let s = countersign(&c1, &k, &m).await;
    let w = withdraw(&c1, &k, &m, k.w.a).await;
    let (one, two) = if withdraw_first { (&w, &s) } else { (&s, &w) };

    let tx = c1.transaction().await.unwrap();
    admit(&tx, one).await;
    let second = admit(&c2, two);
    let first = async {
        let waited = until_a_writer_waits(&watch, waiter, false).await;
        tx.commit().await.unwrap();
        waited
    };
    let ((), waited) = tokio::join!(second, first);

    assert!(waited, "the second session never met the first");
    assert_eq!(
        listed(&watch, k.w.a).await,
        k.parts,
        "a withdrawn move took effect"
    );
    assert_eq!(overlay_rows(&watch, m.id).await, 0, "the overlay rows");
    assert_same(&snapshot(&watch).await, &before, "after the race");
    let after = converged_state(&watch).await;
    reproject(&watch, "", true).await;
    assert_same(
        &converged_state(&watch).await,
        &after,
        "after the race, full rebuild",
    );
}

#[tokio::test]
async fn a_withdraw_and_a_countersign_racing_end_withdrawn() {
    a_withdraw_and_a_countersign_in_two_sessions(true).await;
    a_withdraw_and_a_countersign_in_two_sessions(false).await;
}

#[tokio::test]
async fn a_withdraw_racing_an_older_moves_arrival_restores_it_or_is_retried() {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c1 = db::connect_and_load_schema(&base).await.unwrap();
    let c2 = db::connect(&base).await.unwrap();
    let waiter = backend_pid(&c2).await;
    let watch = db::connect(&base).await.unwrap();
    let k = case(&mut c1).await;
    settle(&c1).await;
    let chart_c = Uuid::now_v7();
    common::submit_registration(&c1, &k.w.node_sk, &k.w.node_kid, chart_c, 0).await;
    // Minted first, so older by HLC: when it arrives it loses every event to `newer`.
    let older = peer_move(&c1, &k, k.w.a, chart_c, 0).await;
    // `needs` 1 and countersigned: only such a move can be withdrawn.
    let newer = peer_move(&c1, &k, k.w.a, k.w.b, 1).await;
    admit(&c1, &newer).await;
    admit(&c1, &countersign(&c1, &k, &newer).await).await;
    let w = withdraw(&c1, &k, &newer, k.w.a).await;

    let tx = c1.transaction().await.unwrap();
    admit(&tx, &older).await;
    let second = try_admit(&c2, &w);
    let first = async {
        let waited = until_a_writer_waits(&watch, waiter, false).await;
        tx.commit().await.unwrap();
        waited
    };
    let (res, waited) = tokio::join!(second, first);

    assert!(waited, "the withdraw never met the older move");
    if let Err(e) = res {
        assert_eq!(
            e.code(),
            Some(&tokio_postgres::error::SqlState::T_R_SERIALIZATION_FAILURE),
            "the withdraw failed otherwise: {}",
            common::db_msg(&e)
        );
        eprintln!("the withdraw refused with 40001: {}", common::db_msg(&e));
        admit(&c2, &w).await; // the sync pass's retry
    }
    assert_eq!(
        listed(&watch, chart_c).await,
        k.parts,
        "the withdraw lost the older move"
    );
    let after = converged_state(&watch).await;
    reproject(&watch, "", true).await;
    assert_same(
        &converged_state(&watch).await,
        &after,
        "after the race, full rebuild",
    );
}

/// Hold this node's own countersign of a pending move open on one connection while a sign-off
/// of the note's root, filed under `chart` (the move's `from` or its `to`), arrives on a second.
/// The countersign's door takes the move's lock and then both charts EXCLUSIVE (db/094), so the
/// sign-off's SHARED chart lock (db/005) must wait, and then judge against the committed move:
/// refused on A, which the note left; admitted on B, where it now is. Without the wait the
/// sign-off reads the note still on A: admitted there (a row on the chart the note leaves) or
/// refused on B. Its HLC is minted before the countersign begins, as in the slice-2 sign-off
/// test, so the chart lock is the only thing that can make it wait (an ADVISORY wait).
async fn a_countersign_and_a_sign_off_on(to_side: bool) {
    let Some(base) = cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _g = db::test_serial_guard(&base).await.unwrap();
    let mut c1 = db::connect_and_load_schema(&base).await.unwrap();
    let c2 = db::connect(&base).await.unwrap();
    let waiter = backend_pid(&c2).await;
    let watch = db::connect(&base).await.unwrap();
    let k = case(&mut c1).await;
    settle(&c1).await;
    let rita = member(&c1, "rita", "Dr Rita", "senior-clinician").await;
    c1.execute("SELECT cairn_countersigner_console_set('rita', true)", &[])
        .await
        .unwrap();
    let zed = member(&c1, "zed", "Dr Zed", "registrar").await;
    let m = peer_move(&c1, &k, k.w.a, k.w.b, 1).await;
    admit(&c1, &m).await;
    let s = countersign_as(&c1, &m, &m.address, k.w.a, &rita.sk, &rita.kid).await;
    let chart = if to_side { k.w.b } else { k.w.a };
    let address = address_hex(&c1, k.root).await;
    let hlc = db::next_hlc(&c1, ORIGIN).await.unwrap();

    let tx = c1.transaction().await.unwrap();
    tx.execute(
        "SELECT submit_event($1, $2, $3)",
        &[&s.signed, &s.token, &s.vk],
    )
    .await
    .unwrap_or_else(|e| panic!("the countersign was refused: {}", common::db_msg(&e)));
    let sign_off = Vouch {
        patient: chart,
        target: k.root,
        address,
        act: VouchAct::SignOff,
        role: VouchRole::Attested,
        sk: &zed.sk,
        kid: &zed.kid,
    };
    let writer = submit_vouch_at(&c2, &sign_off, hlc);
    let signer = async {
        let waited = until_a_writer_waits(&watch, waiter, true).await;
        tx.commit().await.unwrap();
        waited
    };
    let (late, waited) = tokio::join!(writer, signer);

    assert!(waited, "the sign-off did not wait on the chart lock");
    assert_eq!(listed(&watch, k.w.b).await, k.parts, "the note is on B");
    assert!(
        listed(&watch, k.w.a).await.is_empty(),
        "a part is left on A"
    );
    if to_side {
        late.expect("a sign-off on B, where the note now is, was refused");
    } else {
        assert!(
            late.as_ref()
                .is_err_and(|e| e.contains(&format!("lives on chart {}", k.w.b))),
            "a sign-off filed under A for a note that moved to B: {late:?}"
        );
    }
    let stray: i64 = watch
        .query_one(
            "SELECT count(*) FROM clinical_note_attestation \
              WHERE target = $1::text::uuid AND patient_id <> $2::text::uuid",
            &[&k.root.to_string(), &k.w.b.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        stray, 0,
        "a vouch of the note on a chart it does not read under"
    );
    let after = converged_state(&watch).await;
    reproject(&watch, "", true).await;
    assert_same(
        &converged_state(&watch).await,
        &after,
        "after the race, full rebuild",
    );
}

#[tokio::test]
async fn a_countersign_and_a_write_to_either_chart_serialize() {
    a_countersign_and_a_sign_off_on(false).await;
    a_countersign_and_a_sign_off_on(true).await;
}
