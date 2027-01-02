//! The tray's commands: fixture mode (no database), then DB-gated walks on `CAIRN_TEST_PG` under
//! the window's own login (CI's `test` job runs these, #905; locally, run them with `--nocapture`
//! and read that no `skipped:` line shows).
//!
//! The DB fixture is 5a's (`reattribution/move_entries_db_tests.rs`'s `world`): Dr Bea's signed note
//! on chart A, John Doe chart B, who's here naming Dr Sue. A move Sue files of Bea's note waits for
//! a second signature; one Bea files of her own takes effect at once.
use super::*;
use crate::funnel::commands::open_chart_impl;
use crate::funnel::view::tests::sample_candidate;
use crate::notes::review::db_tests::{credential, fixture_node_key};
use crate::reattribution::marks_view::mover_words;
use crate::reattribution::move_entries::db_tests::{move_one, world, REASON};
use crate::reattribution::withdraw::withdraw_impl;
use cairn_patient_search::{CandidateList, SearchQuery};
use uuid::Uuid;

#[tokio::test]
async fn fixture_mode_has_no_waiting_moves() {
    let state = AppState::mock(Some(
        cairn_gui_data::mock::fixtures::FIXTURE_UUID
            .parse()
            .unwrap(),
    ));
    assert_eq!(countersign_tray_count_impl(&state).await.summary, None);
    let list = countersign_tray_list_impl(&state).await;
    assert!(list.groups.is_empty() && list.error.is_none());
}

/// A registered patient, Mary Jones, born 12 March 1972, female at birth, admitted to `shown` as
/// a search would (so a move may name her chart).
async fn mary(owner: &mut tokio_postgres::Client, state: &AppState) -> Uuid {
    let (node_sk, node_kid) = node_key();
    let chart = registered(owner, state, "Mary Jones", false).await;
    let sex = cairn_node::patient::demographic::DemographicFact::SexAtBirth {
        value: "female".into(),
    };
    cairn_node::patient::demographic::assert_demographics(
        owner,
        &node_sk,
        &node_kid,
        &state.node_origin,
        chart,
        &[sex],
        "patient-stated",
    )
    .await
    .unwrap();
    chart
}

fn node_key() -> (cairn_event::SigningKey, String) {
    let node_sk = fixture_node_key();
    let node_kid = hex::encode(node_sk.verifying_key().to_bytes());
    (node_sk, node_kid)
}

/// A patient registered as `name`, born 12 March 1972, real or a training patient
/// (`synthetic`), admitted to `shown` as a search would (so a move may name the chart).
async fn registered(
    owner: &mut tokio_postgres::Client,
    state: &AppState,
    name: &str,
    synthetic: bool,
) -> Uuid {
    let (node_sk, node_kid) = node_key();
    let nobody = CandidateList {
        people: vec![],
        partial: None,
    };
    let query = SearchQuery::new(name, Some("1972-03-12"), &[]);
    let origin = &state.node_origin;
    use cairn_node::patient::register as r;
    let chart = if synthetic {
        r::register_synthetic_patient_returning_event(
            owner,
            &node_sk,
            &node_kid,
            origin,
            Some(name),
            &query,
            &nobody,
        )
        .await
        .unwrap()
        .value
    } else {
        r::register_patient(
            owner,
            &node_sk,
            &node_kid,
            origin,
            Some(name),
            &query,
            &nobody,
        )
        .await
        .unwrap()
    };
    let row = cairn_patient_search::Candidate {
        patient_id: chart,
        kind: if synthetic {
            cairn_patient_search::PatientKind::Synthetic
        } else {
            cairn_patient_search::PatientKind::Real
        },
        ..sample_candidate()
    };
    state.shown.lock().await.insert(chart, row);
    chart
}

/// Sue files a move of Bea's note from `a` to `to`: it waits.
pub(super) async fn sue_files(state: &AppState, a: Uuid, note: Uuid, to: Uuid) {
    let report = move_one(
        state,
        &a.to_string(),
        &note.to_string(),
        &to.to_string(),
        REASON,
        credential("sue"),
    )
    .await
    .unwrap();
    assert!(!report.waits.is_empty(), "{}", report.text);
}

/// The tray is hidden and its list empty: nothing waits.
async fn nothing_waits(state: &AppState) {
    assert_eq!(countersign_tray_count_impl(state).await.summary, None);
    let list = countersign_tray_list_impl(state).await;
    assert_eq!(list.error, None);
    assert!(list.groups.is_empty());
}

/// A waiting move lists with both patients identified from `patient_demographic`, and both its
/// charts can then be opened from the tray.
#[tokio::test]
async fn a_waiting_note_move_lists_with_both_patients() {
    let Some((_guard, mut owner, state, a, note, _b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let mary = mary(&mut owner, &state).await;
    sue_files(&state, a, note, mary).await;
    state.shown.lock().await.clear();

    assert_eq!(
        countersign_tray_count_impl(&state).await.summary.as_deref(),
        Some("Moves waiting for a second signature (1)")
    );
    let list = countersign_tray_list_impl(&state).await;
    assert_eq!(list.error, None);
    assert_eq!(list.groups.len(), 1);
    let row = &list.groups[0];
    assert!(row.single);
    assert_eq!(row.moves[0].kind_words, "A note");
    assert!(
        row.summary.starts_with("A note \u{b7} moved by Dr Sue"),
        "{}",
        row.summary
    );
    assert_eq!(row.reason.as_deref(), Some(REASON));
    assert_eq!(row.moves[0].dose, None);
    assert_eq!(row.basis, "Filed in the wrong chart");
    assert!(row.care_mark.is_none());
    assert!(!row.moves[0].filed.is_empty());

    // A, the John Doe: named by its callsign, nothing recorded of its birth.
    assert_eq!(row.from.patient_id, a.to_string());
    assert!(!row.from.name.is_empty());
    assert_eq!(row.from.born, "not recorded");
    assert_eq!(row.from.sex, "not recorded");
    // Mary, as registered and asserted.
    assert_eq!(row.to.patient_id, mary.to_string());
    assert!(row.to.name.contains("Mary"), "{}", row.to.name);
    assert_eq!(row.to.born, "1972-03-12");
    assert_eq!(row.to.sex, "female");
    assert!(row.to.age.ends_with(" y"), "{}", row.to.age);
    assert_eq!(row.to.kind, "");

    // Both charts are on a list on screen, so Open opens each (opening one empties `shown`;
    // the tray's next read admits them again).
    let shown: Vec<Uuid> = state.shown.lock().await.keys().copied().collect();
    assert!(shown.contains(&a) && shown.contains(&mary), "{shown:?}");
    open_chart_impl(&state, &a.to_string()).await.unwrap();
    countersign_tray_list_impl(&state).await;
    open_chart_impl(&state, &mary.to_string()).await.unwrap();
}

/// Bea moves her own note: it needs no second signature, takes effect, and never lists.
#[tokio::test]
async fn a_move_needing_no_second_signature_does_not_list() {
    let Some((_guard, _owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let report = move_one(
        &state,
        &a.to_string(),
        &note.to_string(),
        &b.to_string(),
        REASON,
        credential("bea"),
    )
    .await
    .unwrap();
    assert!(report.waits.is_empty(), "{}", report.text);
    nothing_waits(&state).await;
}

/// A waiting move the filer withdraws no longer lists.
#[tokio::test]
async fn a_withdrawn_move_does_not_list() {
    let Some((_guard, _owner, state, a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    sue_files(&state, a, note, b).await;
    let move_id = countersign_tray_list_impl(&state).await.groups[0].moves[0]
        .move_id
        .clone();
    withdraw_impl(&state, &a.to_string(), &move_id, credential("sue"))
        .await
        .unwrap();
    nothing_waits(&state).await;
}

/// A move signed by a key no vault member here holds lists, its mover worded as 5a words one.
#[tokio::test]
async fn a_mover_not_enrolled_here_is_not_named() {
    let Some((_guard, mut owner, state, _a, note, b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (sk, kid) = cairn_event::generate_key().unwrap();
    owner
        .execute(
            "SELECT enroll_actor('human', '{\"role\":\"clinician\"}', $1)",
            &[&kid],
        )
        .await
        .unwrap();
    let stranger = cairn_node::chart_link::Reviewer {
        human_sk: &sk,
        human_kid: &kid,
    };
    let the_move = cairn_node::reattribution::StatementMove {
        event: note,
        to: b,
        reason: REASON,
        basis: cairn_event::reattribution::Basis::Misfiled,
        dose_received_by: None,
    };
    cairn_node::reattribution::move_statement(&mut owner, &stranger, &state.node_origin, &the_move)
        .await
        .unwrap();
    let list = countersign_tray_list_impl(&state).await;
    assert_eq!(list.error, None);
    assert_eq!(list.groups.len(), 1);
    let expected = format!("moved by {}", mover_words(None));
    let summary = &list.groups[0].summary;
    assert!(summary.contains(&expected), "{summary}");
}

/// A move between a training chart and a real one needs particular care: its group is marked.
#[tokio::test]
async fn a_move_across_the_training_line_is_marked() {
    let Some((_guard, mut owner, state, a, note, _b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let trainee = registered(&mut owner, &state, "Test Trainee", true).await;
    sue_files(&state, a, note, trainee).await;
    let list = countersign_tray_list_impl(&state).await;
    assert_eq!(list.error, None);
    let row = &list.groups[0];
    assert_eq!(row.care_mark, Some("needs particular care"));
    assert!(row.to.name.starts_with("[SYNTHETIC] "), "{}", row.to.name);
}

/// Interim guard for #1306: the tray never reads a legibility twin. A twin is never checked
/// against its event's body (#1233), so a peer can sign a move whose twin says one thing and whose
/// body another; the tray draws from bodies through the panes' own reads (`detail.rs`'s module
/// doc). No DB test plants a twin that disagrees with its body (#1306), so a twin read would pass
/// every walk while the two agree. Until one does, the tray's source must never name `twin` or
/// `event_clear` (where a twin is stored, beside its body) outside a comment. Its limit: it reads
/// the tray's own files, not the `cairn_node` readers they call (`list_patient_notes`, the allergy
/// reads), which are the panes' own and draw from bodies.
#[test]
fn the_tray_reads_no_twin() {
    let mut files = vec![];
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/countersign_tray");
    crate::source_guard::sources(std::path::Path::new(dir), &mut files);
    assert!(files.len() >= 4, "the walk found the tray's sources");
    for (name, src) in files {
        let code: String = src
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
            .to_lowercase();
        for word in ["twin", "event_clear"] {
            assert!(!code.contains(word), "{name} names `{word}`");
        }
    }
}
