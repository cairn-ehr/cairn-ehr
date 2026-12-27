//! #977 — db/066's per-draft advisory lock, pinned on more than one connection.
//!
//! db/066's three draft doors — the save, the take ("Continue" at another terminal) and the
//! spend — each take ONE lock first, `'note_draft:' || draft_id`, and only then the draft's
//! header row; `sign_note` holds that lock for its whole transaction. Every other test of those
//! three doors runs on a single connection, where a lock that was dropped or taken too late
//! changes nothing. These tests are the ones that notice. (The later draft doors use the same
//! key — db/069's discard and db/070's addendum save wait on it, db/067's timer commit only
//! tries it — and are not this file's subject.)
//!
//! What the lock prevents. A save that reaches the database while a Sign of the same draft is
//! still uncommitted must WAIT for the Sign and then answer `spent`. Without the lock it reads
//! "not spent" (the Sign's rows are not visible yet), waits on the header row instead, wakes to
//! find the header deleted, and makes a new header and part 1 under an id that is already spent:
//! a zombie draft. A take would answer `gone` where the truth is `spent`.
//!
//! Each test parks the racing call and proves it is parked (`pg_stat_activity`, never a guessed
//! sleep) before it lets the holder go, so both outcomes are deterministic: red with a door's
//! lock removed, green with it in place.
//!
//! DB-gated on `$CAIRN_TEST_PG`, serialized via `db::test_serial_guard` taken BEFORE connecting.
//! Key material is minted at runtime (house rule 6).
mod common;
#[path = "common/late_custody_kit.rs"]
mod late_custody_kit;

use cairn_node::db;
use cairn_node::medication::AuthorParams;
use cairn_node::node_key::NodeKey;
use cairn_node::note::draft::{open_drafts, save_part, take_draft, SaveOutcome, TakeOutcome};
use cairn_node::note::sign::{sign_note, SignNoteInput};
use late_custody_kit::{second_connection, until_finished_or_parked};
use tokio::task::JoinHandle;
use tokio_postgres::Client;
use uuid::Uuid;

const ORIGIN: &str = "note-draft-lock-race-test-node";
const TERMINAL: &str = "ward-3-pc";
/// `note_setup`'s clinician, as the vault names them.
const WRITER: Option<&str> = Some("notewriter");

/// Wait until `task` (running on backend `pid`) is parked on a lock or has finished, then name
/// the lock it waits on: `Some("advisory")` for the draft's lock, another word (`transactionid`,
/// `tuple`) for a row lock, `None` if it finished without waiting.
async fn waited_on<T>(observer: &Client, pid: i32, task: &JoinHandle<T>) -> Option<String> {
    until_finished_or_parked(observer, pid, task).await;
    if task.is_finished() {
        return None;
    }
    observer
        .query_one(
            "SELECT wait_event FROM pg_stat_activity WHERE pid = $1",
            &[&pid],
        )
        .await
        .unwrap()
        .get(0)
}

/// The issue's scenario, with the real `sign_note`. A "gate" transaction holds the node's HLC
/// row, so the Sign stops at its first clock tick: AFTER it has spent the draft, BEFORE it
/// commits. A save and a take of the same draft arrive while it is stopped there.
#[tokio::test]
async fn a_save_and_a_take_racing_a_sign_wait_and_answer_spent() {
    let Some(base) = common::cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (node_sk, _, human_sk, human_kid, chart) = common::note_setup(&c).await;
    let draft = Uuid::now_v7();
    let saved = save_part(&c, draft, chart, TERMINAL, WRITER, "seen", None, None)
        .await
        .unwrap();
    assert_eq!(saved, SaveOutcome::Saved);

    // The gate. `node_hlc_tick` (db/007) locks this row, and a Sign ticks once per part, after
    // its spend and before its submit. Nothing the save or the take does touches the row.
    let (mut gate, gate_pid) = second_connection(&base).await;
    let gate_tx = gate.transaction().await.unwrap();
    gate_tx
        .execute("SELECT 1 FROM hlc_state WHERE id FOR UPDATE", &[])
        .await
        .unwrap();

    let (mut signer, signer_pid) = second_connection(&base).await;
    let sign = tokio::spawn(async move {
        let author = AuthorParams {
            human_sk: &human_sk,
            human_kid: &human_kid,
        };
        let input = SignNoteInput {
            draft,
            patient: chart,
            terminal: TERMINAL,
            writer: WRITER,
            narrative: "seen",
            stated: None,
            node_origin: ORIGIN,
            addendum_to: None,
            also_vouches: &[],
        };
        sign_note(&mut signer, NodeKey::Full(&node_sk), &input, &author).await
    });
    until_finished_or_parked(&c, signer_pid, &sign).await;
    // The fixture proves itself: the Sign is stopped, and by the gate — so it is past its spend.
    let blockers: Vec<i32> = c
        .query_one("SELECT pg_blocking_pids($1)", &[&signer_pid])
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        blockers,
        [gate_pid],
        "the Sign must be stopped at its HLC tick"
    );

    let (saver, saver_pid) = second_connection(&base).await;
    let save = tokio::spawn(async move {
        save_part(
            &saver,
            draft,
            chart,
            TERMINAL,
            WRITER,
            "seen, and a late keystroke",
            None,
            None,
        )
        .await
    });
    let (taker, taker_pid) = second_connection(&base).await;
    let take = tokio::spawn(async move { take_draft(&taker, draft, chart, "ward-3-laptop").await });
    let save_waited_on = waited_on(&c, saver_pid, &save).await;
    let take_waited_on = waited_on(&c, taker_pid, &take).await;

    // Let the Sign finish. The gate changed nothing, so its commit is only a release.
    gate_tx.commit().await.unwrap();
    sign.await
        .unwrap()
        .unwrap()
        .expect("the Sign is not refused");

    // One assertion for both doors, so one failing run names what each of them answered.
    assert_eq!(
        (save.await.unwrap().unwrap(), take.await.unwrap().unwrap()),
        (SaveOutcome::Spent, TakeOutcome::Spent),
        "A SAVE AND A TAKE RACING A SIGN MUST EACH WAIT AND ANSWER SPENT (#977): a save that \
         answers `Saved` made a zombie draft, a new header under an id that is already spent; \
         a take that answers `Gone` denies a note that was signed"
    );
    let headers: i64 = c
        .query_one(
            "SELECT count(*) FROM note_draft WHERE draft_id = $1::text::uuid",
            &[&draft.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(headers, 0, "no draft header under the spent id");
    // The right answers are not enough: a save that took the header's row lock BEFORE the
    // draft's lock would still answer `spent` here, and could deadlock against a Sign, which
    // takes them in the other order (db/066).
    assert_eq!(
        (save_waited_on.as_deref(), take_waited_on.as_deref()),
        (Some("advisory"), Some("advisory")),
        "(save, take) must each wait on the draft's advisory lock, before any row lock"
    );
}

/// The third door. Inside `sign_note` the spend's lock is already held (the Sign's own save took
/// it), so the test above cannot see it. Here a holder stands where a real door stands — the
/// draft's lock, then the header row — and a RAW spend on another connection must wait for it,
/// on the LOCK. Holding both is what tells the faults apart: a spend with no lock, or one that
/// locks the header row before it takes the lock, would wait on the row instead.
#[tokio::test]
async fn a_raw_spend_waits_for_the_drafts_lock() {
    let Some(base) = common::cs() else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let _guard = db::test_serial_guard(&base).await.unwrap();
    let c = db::connect_and_load_schema(&base).await.unwrap();
    let (_, _, _, _, chart) = common::note_setup(&c).await;
    let draft = Uuid::now_v7();
    let saved = save_part(&c, draft, chart, TERMINAL, WRITER, "seen", None, None)
        .await
        .unwrap();
    assert_eq!(saved, SaveOutcome::Saved);

    let (mut holder, _) = second_connection(&base).await;
    let held = holder.transaction().await.unwrap();
    held.execute(
        "SELECT pg_advisory_xact_lock(hashtextextended('note_draft:' || $1, 0))",
        &[&draft.to_string()],
    )
    .await
    .unwrap();
    held.execute(
        "SELECT 1 FROM note_draft WHERE draft_id = $1::text::uuid FOR UPDATE",
        &[&draft.to_string()],
    )
    .await
    .unwrap();

    let (mut spender, spender_pid) = second_connection(&base).await;
    let spend = tokio::spawn(async move {
        let tx = spender.transaction().await.unwrap();
        let parts = tx
            .query(
                "SELECT seq FROM cairn_note_draft_spend_parts($1::text::uuid, $2::text::uuid)",
                &[&draft.to_string(), &Uuid::now_v7().to_string()],
            )
            .await
            .unwrap()
            .len();
        // Rolled back, deliberately: no note event stands behind this spend, and db/065's
        // commit-time trigger would refuse the COMMIT. Only the door's waiting is under test.
        tx.rollback().await.unwrap();
        parts
    });
    assert_eq!(
        waited_on(&c, spender_pid, &spend).await.as_deref(),
        Some("advisory"),
        "THE SPEND DOOR MUST WAIT ON THE DRAFT'S LOCK, BEFORE THE HEADER ROW (#977)"
    );

    held.commit().await.unwrap();
    assert_eq!(spend.await.unwrap(), 1, "then it runs: one non-blank part");
    assert_eq!(
        open_drafts(&c, chart).await.unwrap().len(),
        1,
        "the spend was rolled back: the draft is still open"
    );
}
