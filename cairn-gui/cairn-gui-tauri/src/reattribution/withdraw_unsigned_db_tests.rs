//! DB-gated walks of `withdraw.rs` on `CAIRN_TEST_PG`, on `withdraw_db_tests.rs`'s fixture: work
//! nobody has signed yet that refers to the entry a Withdraw would send back. An addition to a note
//! and a medication line keep the chart they were begun on, so they would be left there, referring
//! to something on another patient's chart. CI's `test` job runs these (#905); locally, run them
//! with `--nocapture` and read that no `skipped:` line shows.
use super::db_tests::{notes_on, refused_there, sue_withdraws, withdraws};
use super::*;
use crate::allergy_check::db_tests::{drop_minus, window_without};
use crate::countersign_tray::detail::db_tests::{bea_adds_to, sue_moves};
use crate::funnel::view::Retry;
use crate::med_list::db_tests::{arg, done, pick, save_as, sign};
use crate::med_list::med_list_delete_impl;
use crate::med_list::restore_db_tests::{allergies_known, charted_with_versions, restore};
use crate::med_list::versions_db_tests::METOPROLOL;
use crate::notes::discard::note_discard_impl;
use crate::notes::review::db_tests::{credential, here_as};
use crate::notes::terminal_of;
use crate::reattribution::move_entries::db_tests::{john_doe, open, world};
use crate::record_status::db_tests::{bea_orders, uncounted_arrival};
use cairn_node::chart_link::{link_charts, unlink_charts, JudgedFrom};
use cairn_node::medication::stat_read::read_stat_orders;
use cairn_node::note::draft::{save_part, SaveOutcome};
use tokio_postgres::Client;

const TYPED: &str = "and the nurse is still typing this";

/// Bea types an addition to the note `to` on `chart`, at this terminal, and does not sign it.
async fn bea_begins_adding(owner: &Client, state: &AppState, chart: Uuid, to: Uuid) -> Uuid {
    let draft = Uuid::now_v7();
    let terminal = terminal_of(state).unwrap();
    let saved = save_part(
        owner,
        draft,
        chart,
        terminal,
        Some("bea"),
        TYPED,
        None,
        Some(to),
    )
    .await
    .unwrap();
    assert_eq!(saved, SaveOutcome::Saved);
    draft
}

/// The event that charted `thread`, a medication on the node.
async fn charted_by(owner: &Client, thread: Uuid) -> Uuid {
    let event: String = owner
        .query_one(
            "SELECT e.event_id::text FROM event_log e \
               JOIN medication_statement m ON m.content_address = e.content_address \
              WHERE m.medication_id = $1::text::uuid",
            &[&thread.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    event.parse().unwrap()
}

/// Withdrawn, the note would leave Bea's words on chart B, adding to a note that is not there:
/// they could never be signed (db/064 rule 6a). To the note itself, and to an addition of it.
/// Once the addition is discarded, the withdraw goes ahead.
#[tokio::test]
async fn an_open_addition_refuses_before_the_key_until_it_is_discarded() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    bea_adds_to(&mut owner, &state, a, note).await;
    let moved = sue_moves_uncounted(&mut owner, &state, note, b).await;
    let parts = moved.1;
    assert_eq!(parts.len(), 2, "the note and its addition");
    let patient = b.to_string();
    for part in parts {
        let draft = bea_begins_adding(&owner, &state, b, part).await;
        let refusal = refused_there(&state, b, moved.0).await;
        assert_eq!(refusal.text, BEING_ADDED_TO);
        assert_eq!(refusal.retry, Retry::Never);
        assert_eq!(withdraws(&owner).await, 0);
        assert_eq!(notes_on(&owner, b).await, 2, "nothing went back");
        note_discard_impl(
            &state,
            &patient,
            &draft.to_string(),
            TYPED,
            None,
            Some("bea"),
            credential("bea"),
            Some(&part.to_string()),
        )
        .await
        .unwrap();
    }
    assert_eq!(
        sue_withdraws(&state, b, moved.0).await,
        "The move was withdrawn. A note has gone back to the other chart."
    );
    assert_eq!(notes_on(&owner, a).await, 2);
}

/// [`uncounted_arrival`] of the note `note` belongs to: the move, and the events it named.
async fn sue_moves_uncounted(
    owner: &mut Client,
    state: &AppState,
    note: Uuid,
    to: Uuid,
) -> (Uuid, Vec<Uuid>) {
    let moved = uncounted_arrival(owner, state, note, to).await;
    let events = exception_marks(&*owner, to).await.unwrap().remove(0).events;
    (moved, events)
}

/// The list and the panel hold a linked chart's entries too: a note that arrived on C, and what is
/// being added to it there, are looked at from B's window.
#[tokio::test]
async fn an_open_addition_on_a_linked_chart_refuses_too() {
    let Some((_guard, mut owner, state, _a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let c = john_doe(&mut owner, &state, "found wandering").await;
    let (sk, kid) = state
        .signer_for_act(credential("sue"), Now::read())
        .await
        .unwrap();
    let sue = Reviewer {
        human_sk: &sk,
        human_kid: &kid,
    };
    let origin = state.node_origin.clone();
    link_charts(&mut owner, b, c, &sue, &origin).await.unwrap();
    let moved = uncounted_arrival(&mut owner, &state, note, c).await;
    bea_begins_adding(&owner, &state, c, note).await;
    assert_eq!(refused_there(&state, b, moved).await.text, BEING_ADDED_TO);
    assert_eq!(withdraws(&owner).await, 0);
}

/// The medication list is the whole person's, so a line being written on C can refer to one that
/// arrived on B. It still refuses while a link is in doubt: the doubt hides C's entries from the
/// panel, and the line on C would be stranded all the same.
#[tokio::test]
async fn an_unsigned_medication_line_on_a_linked_chart_refuses_too_even_in_doubt() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let c = john_doe(&mut owner, &state, "found wandering").await;
    let d = john_doe(&mut owner, &state, "brought by police").await;
    let (order, event) = bea_orders(&owner, &state, a).await;
    let moved = uncounted_arrival(&mut owner, &state, event, b).await;
    let (sk, kid) = state
        .signer_for_act(credential("sue"), Now::read())
        .await
        .unwrap();
    let sue = Reviewer {
        human_sk: &sk,
        human_kid: &kid,
    };
    let origin = state.node_origin.clone();
    for (x, y) in [(b, c), (b, d), (d, c)] {
        link_charts(&mut owner, x, y, &sue, &origin).await.unwrap();
    }
    open(&state, c).await;
    let mut version = arg(("ceftriaxone", "2g iv"), pick("ceftriaxone", 7), false);
    version.set_aside_of = Some(format!("med:{}", order.medication_id));
    assert_eq!(save_as(&state, c, version, Some("bea")).await, "saved");
    assert_eq!(refused_there(&state, b, moved).await.text, LINE_REFERS);

    // An attested unlink of B and C while D still joins them: a doubted link in the set.
    unlink_charts(&mut owner, b, c, Some(JudgedFrom(b)), &sue, &origin)
        .await
        .unwrap();
    assert_eq!(
        refused_there(&state, b, moved).await.text,
        LINE_REFERS,
        "in doubt"
    );
    assert_eq!(withdraws(&owner).await, 0);
}

/// Whether anybody is writing could not be read: nothing is withdrawn on a guess, and no key is
/// asked for. The seam is `record_status`'s: the window's login less one grant.
#[tokio::test]
async fn unsigned_work_that_cannot_be_read_refuses() {
    let Some((_guard, mut owner, mut state, _a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let moved = uncounted_arrival(&mut owner, &state, note, b).await;
    for door in [
        "cairn_note_draft_parts",
        "cairn_med_drafts_by_writer",
        "cairn_med_draft_lines",
    ] {
        window_without(&owner, &mut state, door).await;
        let refusal = refused_there(&state, b, moved).await;
        drop_minus(&owner).await;
        assert!(
            refusal.text.starts_with("Not withdrawn: ")
                && refusal
                    .text
                    .contains(&format!("permission denied for function {door}")),
            "{}",
            refusal.text
        );
        assert_eq!(withdraws(&owner).await, 0);
    }
}

/// A medication line not signed yet can name a charted one in two ways: it is a version of it (set
/// aside beside it), or it restores a version of it. Left behind, neither could be signed. Whoever
/// wrote it, "not known" included; a line that names neither refuses nothing.
#[tokio::test]
async fn an_unsigned_medication_line_that_refers_to_it_refuses_until_it_is_removed() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    owner
        .batch_execute("TRUNCATE medication_draft_line_deleted, medication_draft_from")
        .await
        .unwrap();
    here_as(&state, "bea", "Dr Bea").await;
    let (thread, versions) = charted_with_versions(&state, &owner, a, &["25mg bd"]).await;
    let event = charted_by(&owner, thread).await;
    let moved = uncounted_arrival(&mut owner, &state, event, b).await;
    open(&state, b).await;

    let line = |set_aside_of: Option<String>| {
        let mut l = arg(("metoprolol", "100mg bd"), pick("metoprolol", 7), false);
        l.set_aside_of = set_aside_of;
        l
    };
    let other = Uuid::now_v7();
    for unrelated in [None, Some(format!("med:{other}"))] {
        assert_eq!(
            save_as(&state, b, line(unrelated), Some("bea")).await,
            "saved"
        );
    }
    let patient = b.to_string();
    for (case, writer) in [
        ("a version, Bea's", Some("bea")),
        ("a version, writer not known", None),
        ("a restore", Some("bea")),
    ] {
        let id = if case == "a restore" {
            let opened = restore(&state, b, &[b], versions[0]).await.unwrap();
            opened.line_id
        } else {
            let l = line(Some(format!("med:{thread}")));
            let id = l.line_id.clone();
            assert_eq!(save_as(&state, b, l, writer).await, "saved", "{case}");
            id
        };
        let refusal = refused_there(&state, b, moved).await;
        assert_eq!(refusal.text, LINE_REFERS, "{case}");
        assert_eq!(refusal.retry, Retry::Never, "{case}");
        assert_eq!(withdraws(&owner).await, 0, "{case}");
        let gone = med_list_delete_impl(&state, &patient, &id, writer)
            .await
            .unwrap();
        assert_eq!(gone.answer, "deleted", "{case}");
    }
    assert_eq!(
        sue_withdraws(&state, b, moved).await,
        "The move was withdrawn. A medication line has gone back to the other chart."
    );
}

/// The refusals say that once the work is signed the move cannot be withdrawn here: it is then part
/// of the statement ([`grown`]). Each case the check refuses; for an addition to the note itself,
/// `an_addition_since_it_arrived_refuses_before_the_key` shows it.
#[tokio::test]
async fn once_it_is_signed_the_move_cannot_be_withdrawn_here() {
    for case in ["an addition to its addition", "a version", "a restore"] {
        let Some((_guard, mut owner, state, a, note, b)) = world().await else {
            eprintln!("skipped: set CAIRN_TEST_PG");
            return;
        };
        let moved = if case == "an addition to its addition" {
            bea_adds_to(&mut owner, &state, a, note).await;
            let (moved, parts) = sue_moves_uncounted(&mut owner, &state, note, b).await;
            let addition = parts.into_iter().find(|p| *p != note).unwrap();
            bea_adds_to(&mut owner, &state, b, addition).await;
            moved
        } else {
            owner
                .batch_execute("TRUNCATE medication_draft_line_deleted, medication_draft_from")
                .await
                .unwrap();
            here_as(&state, "bea", "Dr Bea").await;
            let (thread, versions) =
                charted_with_versions(&state, &owner, a, &["25mg tab bd"]).await;
            let event = charted_by(&owner, thread).await;
            let moved = uncounted_arrival(&mut owner, &state, event, b).await;
            open(&state, b).await;
            allergies_known(&state, b).await;
            // A version beside a charted line signs with no tick of its own.
            let mut ticked = vec![];
            if case == "a restore" {
                let opened = restore(&state, b, &[b], versions[0]).await.unwrap();
                ticked.push(opened.line_id);
            } else {
                let drug = pick("metoprolol", METOPROLOL);
                let mut version = arg(("metoprolol", "100mg bd"), drug, false);
                version.set_aside_of = Some(format!("med:{thread}"));
                assert_eq!(save_as(&state, b, version, Some("bea")).await, "saved");
            }
            assert_eq!(refused_there(&state, b, moved).await.text, LINE_REFERS);
            let signed = done(sign(&state, b, &ticked, credential("bea")).await.unwrap());
            assert!(signed.3.is_empty() && signed.4.is_empty(), "{}", signed.0);
            moved
        };
        let refusal = refused_there(&state, b, moved).await;
        assert_eq!(refusal.text, ADDED_SINCE, "{case}");
        assert_eq!(withdraws(&owner).await, 0, "{case}");
    }
}

/// Withdrawing a move that only waits moves nothing, so nothing is stranded: the unsigned work, what
/// was signed since and the entry stay on one chart. Never refused for it.
#[tokio::test]
async fn a_waiting_move_is_withdrawn_whatever_is_being_written() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (order, event) = bea_orders(&owner, &state, a).await;
    let note_move = sue_moves(&mut owner, &state, note, b, None).await.event_id;
    let order_move = sue_moves(&mut owner, &state, event, b, None).await.event_id;
    bea_adds_to(&mut owner, &state, a, note).await;
    bea_begins_adding(&owner, &state, a, note).await;
    open(&state, a).await;
    let mut version = arg(("ceftriaxone", "2g iv"), pick("ceftriaxone", 7), false);
    version.set_aside_of = Some(format!("med:{}", order.medication_id));
    assert_eq!(save_as(&state, a, version, Some("bea")).await, "saved");

    assert_eq!(
        sue_withdraws(&state, a, note_move).await,
        "The move was withdrawn. A note stays on this chart."
    );
    assert_eq!(
        sue_withdraws(&state, a, order_move).await,
        "The move was withdrawn. A medication line stays on this chart."
    );
    assert_eq!(notes_on(&owner, a).await, 2, "the note and its addition");
    assert_eq!(read_stat_orders(&owner, &[a]).await.unwrap().len(), 1);
}
