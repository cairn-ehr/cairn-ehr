//! DB-gated walks of *Sign and move* with several entries (reattribution slice 5c-2, #1302), on
//! `CAIRN_TEST_PG` under the window's own login (CI's `test` job runs these, #905; locally, run them
//! with `--nocapture` and read that no `skipped:` line shows). The fixture and its helpers are
//! `move_entries_db_tests.rs`'s: Dr Bea's signed note on chart A, and chart B, in a list on screen.
use super::db_tests::{entry_of, moves, open, world, REASON};
use super::*;
use crate::allergy_check::db_tests::{drop_minus, window_without};
use crate::countersign_tray::detail::db_tests::{bea_adds_to, bea_records};
use crate::funnel::view::Retry;
use crate::med_list::db_tests::{arg, done, pick, save_as, sign};
use crate::med_list::stat_db_tests::{give, release_mark};
use crate::med_stat::med_stat_give_impl;
use crate::notes::review::db_tests::{credential, here_as};
use crate::reattribution::after_move::{check_after, CheckView, COULD_NOT, WAITS_OUT};
use crate::record_status::db_tests::bea_orders;
use crate::signer::Credential;
use tokio_postgres::Client;

/// Bea charts a medicine typed `term` on `chart`: the event that charted it.
pub(crate) async fn bea_charts(
    owner: &Client,
    state: &AppState,
    chart: Uuid,
    term: &str,
) -> String {
    here_as(state, "bea", "Dr Bea").await;
    let line = arg((term, "500mg twice daily"), pick(term, 0xA11), true);
    let id = line.line_id.clone();
    assert_eq!(save_as(state, chart, line, Some("bea")).await, "saved");
    let signed = sign(state, chart, &[id], credential("bea")).await.unwrap();
    assert_eq!(done(signed).1, 1);
    owner
        .query_one(
            "SELECT event_id::text FROM event_log \
              WHERE event_type = 'clinical.medication.asserted' AND patient_id = $1::text::uuid \
              ORDER BY seq DESC LIMIT 1",
            &[&chart.to_string()],
        )
        .await
        .unwrap()
        .get(0)
}

/// The two draft tables `world` leaves as an earlier walk left them.
async fn no_old_drafts(owner: &Client) {
    owner
        .batch_execute("TRUNCATE medication_draft_line_deleted, medication_draft_from")
        .await
        .unwrap();
}

async fn press(
    state: &AppState,
    (from, to): (Uuid, Uuid),
    entries: &[EntryArg],
    credential: Option<Credential>,
) -> Result<SetReport, MoveRefused> {
    let (from, to) = (from.to_string(), to.to_string());
    move_entries_impl(state, &from, &to, REASON, entries, credential).await
}

/// What reads on `chart` now: how many notes, allergy entries and medication lines.
async fn holds(owner: &Client, chart: Uuid) -> (usize, usize, usize) {
    let notes = cairn_node::note::read::list_patient_notes(owner, chart).await;
    let allergies = cairn_node::allergy::read::list_patient_allergies(owner, chart).await;
    let list = cairn_node::medication::read::list_patient_medications(owner, chart).await;
    (
        notes.unwrap().notes.len(),
        allergies.unwrap().entries.len(),
        list.unwrap().rows.len(),
    )
}

/// The goal of the slice: a note, a corrected allergy and a medicine move with ONE signature, and
/// the window says what now meets on the right chart.
#[tokio::test]
async fn three_kinds_move_with_one_signature() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    no_old_drafts(&owner).await;
    // The medicine first: charted beside its allergy, it would have to answer the warning.
    let drug = bea_charts(&owner, &state, a, "penicillin").await;
    let first = bea_records(&owner, &state, a, None).await;
    bea_records(&owner, &state, a, Some(first)).await;
    let set = [
        entry_of(&state, &note.to_string(), None).await,
        entry_of(&state, &first.to_string(), None).await,
        entry_of(&state, &drug, None).await,
    ];
    assert_eq!(set[1].events.len(), 2, "the allergy and its correction");
    state.forget_held_key().await;
    let released = release_mark(&owner).await;
    let report = press(&state, (a, b), &set, credential("bea"))
        .await
        .unwrap();
    assert_eq!(report.text, "Moved 3 entries.");
    assert!(report.moved && report.waits.is_empty());
    assert_eq!(release_mark(&owner).await, released + 1, "one passphrase");
    assert_eq!(moves(&owner).await, 3, "each its own signed move");
    assert_eq!(holds(&owner, a).await, (0, 0, 0));
    assert_eq!(holds(&owner, b).await, (1, 2, 1));

    // The medicine and the allergy arrived together, and they meet.
    let check = report.check.expect("the check has something to say");
    assert_eq!(check.found.len(), 1, "{check:?}");
    assert_eq!(check.found[0].drug, "penicillin");
    let mark = &check.found[0].warnings[0];
    assert!(
        mark.starts_with("Allergy recorded: penicillin → "),
        "{mark}"
    );
    assert!(check.unchecked.is_empty() && check.notes.is_empty());
}

/// A dose somebody else gave makes its line wait; nothing else is held up, and the check says it
/// did not look at what waits.
#[tokio::test]
async fn a_line_with_anothers_dose_waits_alone() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (order, ordered) = bea_orders(&owner, &state, a).await;
    let drug = ordered.to_string();
    let (chart, thread) = (a.to_string(), order.medication_id.to_string());
    let charts = vec![chart.clone()];
    med_stat_give_impl(&state, &chart, charts, &thread, None, credential("sue"))
        .await
        .expect("Sue gives the dose Bea ordered");
    let allergy = bea_records(&owner, &state, a, None).await;
    let set = [
        entry_of(&state, &drug, Some("destination")).await,
        entry_of(&state, &allergy.to_string(), None).await,
        entry_of(&state, &note.to_string(), None).await,
    ];
    let report = press(&state, (a, b), &set, credential("bea"))
        .await
        .unwrap();
    assert_eq!(
        report.text,
        "Moved 2 entries. 1 waits for a second person's signature:"
    );
    assert_eq!(report.waits.len(), 1);
    assert_eq!(report.waits[0].entry, 0);
    assert!(!report.waits[0].reasons.is_empty());
    assert_eq!(holds(&owner, a).await, (0, 0, 1));
    assert_eq!(holds(&owner, b).await, (1, 1, 0));
    assert_eq!(
        report.check,
        Some(CheckView {
            notes: vec![WAITS_OUT],
            ..Default::default()
        })
    );
}

/// An entry that grew since the sheet was drawn: nothing is filed, the passphrase (a wrong one) is
/// never looked at, and the refusal says which entry.
#[tokio::test]
async fn a_changed_entry_is_refused_before_the_key() {
    let Some((_guard, mut owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let allergy = bea_records(&owner, &state, a, None).await;
    let set = [
        entry_of(&state, &allergy.to_string(), None).await,
        entry_of(&state, &note.to_string(), None).await,
    ];
    bea_adds_to(&mut owner, &state, a, note).await;
    state.forget_held_key().await;
    // Someone else's passphrase under Bea's name: wrong, and no credential literal (house rule 6).
    let wrong = credential("bea")
        .zip(credential("sue"))
        .map(|(bea, sue)| Credential {
            passphrase: sue.passphrase,
            ..bea
        });
    let refusal = press(&state, (a, b), &set, wrong).await.unwrap_err();
    assert_eq!(refusal.error.text, CHANGED);
    assert_eq!(refusal.error.retry, Retry::AfterReread(Recorded::No));
    assert_eq!(refusal.entry, Some(1));
    assert_eq!(moves(&owner).await, 0);
}

/// The floor refuses one: none is filed, its own words are said, and the entry is named.
#[tokio::test]
async fn one_refused_by_the_floor_leaves_them_all() {
    let Some((_guard, owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (order, ordered) = bea_orders(&owner, &state, a).await;
    give(&state, a, &[a], order.medication_id, None)
        .await
        .unwrap();
    let set = [
        entry_of(&state, &note.to_string(), None).await,
        // Nobody said who received the dose.
        entry_of(&state, &ordered.to_string(), None).await,
    ];
    let refusal = press(&state, (a, b), &set, credential("bea"))
        .await
        .unwrap_err();
    assert_eq!(refusal.entry, Some(1));
    let text = &refusal.error.text;
    assert!(text.starts_with("Not moved: "), "{text}");
    assert!(
        text.contains("the move must state who received it"),
        "{text}"
    );
    assert_eq!(moves(&owner).await, 0);
    assert_eq!(holds(&owner, a).await, (1, 0, 1));
}

/// Both ways round, and a check that cannot be made: the move still stands.
#[tokio::test]
async fn the_right_chart_is_checked_after() {
    let Some((_guard, owner, mut state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    no_old_drafts(&owner).await;
    // A medicine is already on B; the allergy to it moves there.
    open(&state, b).await;
    bea_charts(&owner, &state, b, "penicillin").await;
    bea_charts(&owner, &state, b, "metformin").await;
    open(&state, a).await;
    let allergy = bea_records(&owner, &state, a, None).await;
    super::db_tests::admit(&state, b).await;
    let set = [entry_of(&state, &allergy.to_string(), None).await];
    let report = press(&state, (a, b), &set, credential("bea"))
        .await
        .unwrap();
    assert_eq!(report.text, "Moved 1 entry.");
    let check = report.check.unwrap();
    let found: Vec<&str> = check.found.iter().map(|f| f.drug.as_str()).collect();
    assert_eq!(found, ["penicillin"]);
    // No drug list here: metformin cannot be told from the allergen, and silence would say so.
    assert_eq!(check.unchecked, ["metformin"]);

    // The allergies there cannot be read: said, with what waits (the move is in the record).
    window_without(&owner, &mut state, "clinical_allergy").await;
    let check = check_after(&state, b, &[allergy], &[note], COULD_NOT).await;
    // Nothing moved, so nothing there is to be looked at.
    let only_waits = check_after(&state, b, &[], &[allergy], COULD_NOT).await;
    // A note warns of nothing, whatever can be read.
    let of_a_note = check_after(&state, b, &[note], &[], COULD_NOT).await;
    drop_minus(&owner).await;
    assert_eq!(check.unwrap().notes, [COULD_NOT, WAITS_OUT]);
    assert_eq!(only_waits.unwrap().notes, [WAITS_OUT]);
    assert_eq!(of_a_note, None);
}
