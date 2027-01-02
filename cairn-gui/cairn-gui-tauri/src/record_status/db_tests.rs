//! DB-gated walks of `record_status_impl` on `CAIRN_TEST_PG`, under the window's own login (CI's
//! `test` job runs these, #905; locally, run them with `--nocapture` and read that no `skipped:`
//! line shows). What each item says and how it is graded is `view_tests.rs`'s; these show that the
//! read brings the view what the node holds, and that a read which fails is never green.
//!
//! The fixture is `move_entries_db_tests.rs`'s `world`: Dr Bea's signed note on chart A, who's here
//! naming Dr Sue, and chart B. A move Sue files of Bea's entry waits for a second signature.
use super::view::{ItemView, RecordStatusView};
use super::*;
use crate::allergy_check::db_tests::{drop_minus, window_without};
use crate::countersign_tray::detail::db_tests::{bea_adds_to, bea_records, sue_moves};
use crate::funnel::view::Retry;
use crate::med_list::stat_db_tests::stat_line;
use crate::notes::review::db_tests::{credential, here_as};
use crate::reattribution::move_entries::db_tests::{
    bea_note, john_doe, move_one, open, world, REASON,
};
use crate::signer::Credential;
use crate::source_guard::rust_fn;
use crate::state::Now;
use crate::whos_here::Claim;
use cairn_node::chart_link::{link_charts, unlink_charts, JudgedFrom, Reviewer};
use cairn_node::medication::stat_read::StatOrder;
use tokio_postgres::Client;
use uuid::Uuid;
use zeroize::Zeroizing;

/// Sue's move of the statement `event` belongs to, to chart `to`, in effect here with no
/// countersignature that counts, as an older build left it (#1265: it applied every move at once).
/// The rows are the ones cairn-node's `tests/common/uncounted_kit.rs` writes (db/091's applier's
/// own upsert), with both charts re-folded; written as the database's owner, because no door of
/// this build writes an overlay row for a waiting move. Returns the move's id.
pub(crate) async fn uncounted_arrival(
    owner: &mut Client,
    state: &AppState,
    event: Uuid,
    to: Uuid,
) -> Uuid {
    let moved = sue_moves(owner, state, event, to, None).await;
    assert_eq!(moved.needs, 1, "it waited: {:?}", moved.reasons);
    let id = moved.event_id.to_string();
    let rows = owner
        .execute(
            "INSERT INTO event_reattribution \
                 (event_id, to_patient, by_event, by_hlc_wall, by_hlc_counter, by_origin, \
                  by_address) \
             SELECT x::uuid, (m.body ->> 'to')::uuid, m.event_id, m.hlc_wall, m.hlc_counter, \
                    m.node_origin, m.content_address \
               FROM event_log m, jsonb_array_elements_text(m.body -> 'events') x \
              WHERE m.event_id = $1::text::uuid",
            &[&id],
        )
        .await
        .unwrap();
    assert_eq!(rows as usize, moved.events.len(), "a row for each event");
    owner
        .execute(
            "SELECT cairn_refold_charts( \
                 ARRAY[(m.body ->> 'from')::uuid, (m.body ->> 'to')::uuid], \
                 ARRAY(SELECT DISTINCT el.event_type FROM event_log el \
                        WHERE el.event_id IN (SELECT x::uuid FROM \
                                  jsonb_array_elements_text(m.body -> 'events') x) \
                          AND cairn_event_type_movable(el.event_type))) \
               FROM event_log m WHERE m.event_id = $1::text::uuid",
            &[&id],
        )
        .await
        .unwrap();
    moved.event_id
}

/// Bea charts one stat order on `chart` (the node's only medication order), and is who's here from
/// then on: the order, and the event that charted it.
pub(crate) async fn bea_orders(owner: &Client, state: &AppState, chart: Uuid) -> (StatOrder, Uuid) {
    // `world` does not empty these two; a medication walk before this one may have filled them.
    owner
        .batch_execute("TRUNCATE medication_draft_line_deleted, medication_draft_from")
        .await
        .unwrap();
    here_as(state, "bea", "Dr Bea").await;
    let order = stat_line(state, owner, chart).await;
    let event: String = owner
        .query_one(
            "SELECT event_id::text FROM event_log \
              WHERE event_type = 'clinical.medication.asserted'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    (order, event.parse().unwrap())
}

/// The status of `chart`, opened in the window first.
async fn status_of(state: &AppState, chart: Uuid) -> RecordStatusView {
    open(state, chart).await;
    record_status_impl(state, &chart.to_string()).await.unwrap()
}

fn strings(ids: &[Uuid]) -> Vec<String> {
    ids.iter().map(Uuid::to_string).collect()
}

/// The entries `v` tags as maybe another patient's, sorted.
fn tagged(v: &RecordStatusView) -> Vec<String> {
    let mut ids: Vec<String> = v.tags.iter().map(|t| t.id.clone()).collect();
    ids.sort();
    ids
}

fn only(items: &[ItemView]) -> &ItemView {
    assert_eq!(items.len(), 1, "{items:?}");
    &items[0]
}

/// Sue moves Bea's two-part note: on A it is one red item, and both parts carry the tag that
/// opens it.
#[tokio::test]
async fn a_waiting_move_is_red_and_tags_every_part_of_the_note() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    bea_adds_to(&mut owner, &state, a, note).await;
    let before = status_of(&state, a).await;
    assert_eq!((before.state, before.count), ("green", 0), "{before:?}");
    assert!(before.tags.is_empty());

    let moved = sue_moves(&mut owner, &state, note, b, None).await;
    assert_eq!(moved.events.len(), 2, "both parts");
    let v = status_of(&state, a).await;
    assert_eq!((v.state, v.count), ("red", 1), "{v:?}");
    let item = only(&v.attention);
    assert!(
        item.words.starts_with(
            "A note is waiting for a second signature before it moves to another patient's \
             chart. Filed by Dr Sue, recorded here "
        ),
        "{}",
        item.words
    );
    assert_eq!(item.reason.as_deref(), Some(REASON));
    assert_eq!(item.move_id, Some(moved.event_id.to_string()));
    assert!(item.can_withdraw);
    let events = strings(&moved.events); // sorted by the node
    assert!(events.contains(&note.to_string()));
    assert_eq!(tagged(&v), events);
    assert!(v.tags.iter().all(|t| t.item == item.key));
}

/// Bea moves her own note: it takes effect at once, and the chart it left has the slip and stays
/// green. A second note leaves with no countersignature that counts, which is red. The answer
/// holds neither the other chart's id nor either note's, and the other chart's never names A.
#[tokio::test]
async fn the_chart_a_note_left_is_told_nothing_of_where_it_went() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (a_s, b_s) = (a.to_string(), b.to_string());
    let other = bea_note(&mut owner, &state, a).await;
    move_one(
        &state,
        &a_s,
        &note.to_string(),
        &b_s,
        REASON,
        credential("bea"),
    )
    .await
    .unwrap();
    let v = status_of(&state, a).await;
    assert_eq!((v.state, v.count), ("green", 0), "{v:?}");
    assert!(
        only(&v.moved)
            .words
            .starts_with("A note was moved to another patient's chart by Dr Bea, "),
        "{v:?}"
    );

    uncounted_arrival(&mut owner, &state, other, b).await;
    let v = status_of(&state, a).await;
    assert_eq!((v.state, v.count, v.moved.len()), ("red", 1, 1), "{v:?}");
    assert!(v.tags.is_empty(), "nothing here to tag");
    let json = serde_json::to_string(&v).unwrap();
    for hidden in [b_s, note.to_string(), other.to_string()] {
        assert!(!json.contains(&hidden), "{hidden} in {json}");
    }

    let v = status_of(&state, b).await;
    assert_eq!((v.attention.len(), v.moved.len()), (1, 1), "{v:?}");
    let json = serde_json::to_string(&v).unwrap();
    assert!(!json.contains(&a_s), "{json}");
}

/// #1293: a move of something that is not a note is on the list too, on both charts; and an
/// allergy line on its way is said among the alerts of the chart it is to come to.
#[tokio::test]
async fn a_waiting_allergy_line_and_a_waiting_medication_line_are_items_here() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let allergy = bea_records(&owner, &state, a, None).await;
    let (line, order) = bea_orders(&owner, &state, a).await;
    // The medication list knows its row by the line, which is tagged beside the events.
    let mut shown = strings(&[line.medication_id]);
    for entry in [allergy, order] {
        let moved = sue_moves(&mut owner, &state, entry, b, None).await;
        assert!(moved.events.contains(&entry));
        shown.extend(strings(&moved.events));
    }
    shown.sort();

    let v = status_of(&state, a).await;
    assert_eq!((v.state, v.count), ("red", 2), "{v:?}");
    let words: Vec<&str> = v.attention.iter().map(|i| i.words.as_str()).collect();
    assert!(
        words[0].starts_with("A medication line is waiting for a second signature"),
        "the newest first: {words:?}"
    );
    assert!(
        words[1].starts_with("An allergy line is waiting for a second signature"),
        "{words:?}"
    );
    assert_eq!(tagged(&v), shown, "each on its own row");
    assert_eq!(v.allergy_alert, None, "it is still here");

    let v = status_of(&state, b).await;
    assert_eq!((v.state, v.count), ("red", 2), "{v:?}");
    assert!(v.tags.is_empty());
    let alert = v.allergy_alert.as_ref().expect("said among the alerts");
    let opens = v.attention.iter().find(|i| i.key == alert.item);
    let words = &opens.expect("it opens an item of the panel").words;
    assert!(words.starts_with("An allergy line"), "{words}");
    let json = serde_json::to_string(&v).unwrap();
    assert!(!json.contains("penicillin"), "not named: {json}");
}

/// #1311 ruling 3: Withdraw on an uncounted arrival is for whoever moved it. Nobody named is not
/// the mover.
#[tokio::test]
async fn an_uncounted_arrival_offers_withdraw_to_its_mover_only() {
    let Some((_guard, mut owner, state, _a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let move_id = uncounted_arrival(&mut owner, &state, note, b).await;
    let named = |staff_id: &str| Claim::Named {
        staff_id: staff_id.into(),
        display_name: "as picked".into(),
    };
    open(&state, b).await;
    for (claim, offered) in [
        (named("sue"), true),
        (named("zed"), false),
        (named("nobody-here"), false),
        (Claim::NotAsked, false),
        (Claim::Unknown, false),
    ] {
        state.whos_here.lock().await.pick(claim.clone());
        let v = record_status_impl(&state, &b.to_string()).await.unwrap();
        assert_eq!((v.state, v.count), ("red", 1), "{claim:?}: {v:?}");
        let item = only(&v.attention);
        assert_eq!(item.move_id, Some(move_id.to_string()));
        assert_eq!(item.can_withdraw, offered, "{claim:?}");
        assert_eq!(item.settle.is_none(), offered, "{claim:?}");
        assert_eq!(tagged(&v), [note.to_string()], "{claim:?}");
    }
}

/// Sue forgot her passphrase and has a new key since. The move is signed with the old one; she is
/// still the person who made it.
#[tokio::test]
async fn a_mover_who_has_a_new_key_is_still_the_mover() {
    let Some((_guard, mut owner, state, _a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    uncounted_arrival(&mut owner, &state, note, b).await;
    let sue_kid = async |c: Option<Credential>| {
        state.forget_held_key().await;
        state.signer_for_act(c, Now::read()).await.unwrap().1
    };
    let old = sue_kid(credential("sue")).await;
    // Built at runtime (house rule 6: no credential literal in a test).
    let fresh = || Zeroizing::new(["another", "review", "battery"].join("-"));
    let form = crate::rekey::RekeyForm {
        staff_id: "sue".into(),
        role: String::new(),
        display_name: String::new(),
        phone: String::new(),
        email: String::new(),
        passphrase: fresh(),
        passphrase_again: fresh(),
        hint: String::new(),
    };
    crate::rekey::rekey_member_impl(&state, credential("boss").unwrap(), form)
        .await
        .unwrap();
    let new = sue_kid(Some(Credential {
        staff_id: "sue".into(),
        passphrase: fresh(),
    }))
    .await;
    assert_ne!(old, new, "control: she signs with another key now");

    let v = status_of(&state, b).await;
    assert!(only(&v.attention).can_withdraw, "{v:?}");
}

/// While a link of the record is in doubt, the linked chart may be a stranger's: the status is
/// unknown, never green, and nothing of that chart is listed or tagged.
#[tokio::test]
async fn a_doubted_link_is_unknown_and_tags_nothing_of_the_linked_chart() {
    let Some((_guard, mut owner, state, a, _note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let c = john_doe(&mut owner, &state, "found wandering").await;
    let d = john_doe(&mut owner, &state, "brought by police").await;
    let c_note = bea_note(&mut owner, &state, c).await;
    sue_moves(&mut owner, &state, c_note, b, None).await;
    let (sk, kid) = state
        .signer_for_act(credential("sue"), Now::read())
        .await
        .unwrap();
    let sue = Reviewer {
        human_sk: &sk,
        human_kid: &kid,
    };
    let origin = state.node_origin.clone();
    for (x, y) in [(a, c), (a, d), (d, c)] {
        link_charts(&mut owner, x, y, &sue, &origin).await.unwrap();
    }
    let v = status_of(&state, a).await;
    assert_eq!((v.state, v.count), ("red", 1), "control, linked: {v:?}");
    assert_eq!(tagged(&v), [c_note.to_string()]);

    // An attested unlink of A and C while D still joins them: a doubted link in the set.
    unlink_charts(&mut owner, a, c, Some(JudgedFrom(a)), &sue, &origin)
        .await
        .unwrap();
    let v = status_of(&state, a).await;
    assert_eq!((v.state, v.count), ("unknown", 0), "{v:?}");
    assert!(v.doubt.is_some());
    let json = serde_json::to_string(&v).unwrap();
    assert!(!json.contains(&c_note.to_string()), "{json}");
}

/// Either marks read refused: an error the window can say, never an answer. The seam
/// (`allergy_check_db_tests.rs`'s) is the window's connection swapped for a role holding every
/// grant the window holds but one.
#[tokio::test]
async fn a_node_that_refuses_the_marks_is_an_error_never_green() {
    let Some((_guard, owner, mut state, a, _note, _b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    assert_eq!(status_of(&state, a).await.state, "green", "control");
    for refused in [
        "cairn_reattribution_marks",
        "cairn_reattribution_exception_marks",
    ] {
        window_without(&owner, &mut state, refused).await;
        let answer = record_status_impl(&state, &a.to_string()).await;
        drop_minus(&owner).await;
        let why = answer.expect_err("no status without its marks");
        assert!(
            why.text
                .contains(&format!("permission denied for function {refused}")),
            "only that grant is missing: {}",
            why.text
        );
        assert_eq!(why.retry, Retry::Now, "nothing was decided");
    }
}

/// For the notes pane, a marks read that is SLOW must end like a refused one: given up before the
/// window's watchdog cuts the connection, which would lose the notes already read, and leaving a
/// transaction that still ends well. Made slow by a lock on a table the marks are read from.
#[tokio::test]
async fn a_slow_marks_read_is_given_up_and_the_snapshot_still_ends_well() {
    let Some((_guard, mut owner, _state, a, _note, _b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let cs = std::env::var("CAIRN_TEST_PG").unwrap();
    let mut reader = cairn_node::db::connect(&cs).await.unwrap();
    let lock = owner.transaction().await.unwrap();
    lock.batch_execute("LOCK TABLE event_reattribution IN ACCESS EXCLUSIVE MODE")
        .await
        .unwrap();
    let read = in_snapshot(&mut reader, async |tx| {
        Ok(held_events(tx, a).await.expect_err("the table is locked"))
    });
    let limit = std::time::Duration::from_secs(12);
    let why = tokio::time::timeout(limit, read)
        .await
        .expect("given up well before the watchdog's 15 s")
        .expect("the snapshot ends well, so what was read before is kept");
    assert!(format!("{why:#}").contains("statement timeout"), "{why:#}");
}

/// A read made beside the snapshot, on the connection itself, could miss a move declined between
/// the two, and the light would be green. No walk can time that, so the source is read: every wait
/// in the closure is for a call on `tx`, and outside it only the chart on screen, who's here, the
/// connection and the snapshot itself are waited for.
#[test]
fn every_read_of_the_status_is_in_its_one_snapshot() {
    let body: String = rust_fn(include_str!("mod.rs"), "record_status_impl")
        .split_whitespace()
        .collect();
    let (before, rest) = body
        .split_once("in_snapshot(&mutdb,async|tx|{")
        .expect("one snapshot");
    let (inside, after) = rest.split_once("})}).await").expect("the closure ends");
    let waits = |part: &str| part.matches(".await").count();
    let on_tx = inside.matches("(tx,").count() + inside.matches("tx.query").count();
    assert!(on_tx > 0, "{inside}");
    assert_eq!(waits(inside), on_tx, "a read not on the snapshot: {inside}");
    for waited in [
        "state.displayed_patient(patient_id).await",
        "state.whos_here.lock().await",
        "db.lock().await",
    ] {
        assert_eq!(before.matches(waited).count(), 1, "{waited}: {before}");
    }
    assert_eq!(waits(before), 3, "a read before the snapshot: {before}");
    assert_eq!(waits(after), 0, "a read after the snapshot: {after}");
}

/// Fixture mode has no node to ask: nothing is outstanding on sample data. Another chart's id is
/// refused there as on a node.
#[tokio::test]
async fn fixture_mode_is_green_with_no_items() {
    let chart = Uuid::from_u128(7);
    let state = AppState::mock(Some(chart));
    let v = record_status_impl(&state, &chart.to_string())
        .await
        .unwrap();
    assert_eq!((v.state, v.count, v.doubt), ("green", 0, None));
    assert!(v.attention.is_empty() && v.moved.is_empty() && v.tags.is_empty());
    let other = Uuid::from_u128(8).to_string();
    assert!(record_status_impl(&state, &other).await.is_err());
}
