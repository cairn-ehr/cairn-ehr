//! Tests for `destinations.rs`: against `AppState::mock` (fixture charts, no database) the list's
//! rules — the open record's own charts left out, every row admitted to `shown`, the sentence for
//! an empty sitting, a registered chart joining it, the clock words — and one DB-gated walk on
//! `CAIRN_TEST_PG` (CI's `test` job runs it, #905) where a LINKED chart is the open record's own.
use super::*;
use crate::funnel::commands::{open_chart_impl, prompt_search_impl, register_impl};
use crate::funnel::view::tests::sample_candidate;
use cairn_gui_data::mock::fixtures::starting_population;
use uuid::Uuid;

/// The fixture population's `i`th chart.
fn fixture(i: usize) -> Uuid {
    starting_population()[i].uuid
}

/// Open `chart` as the clinician would: a list shows it, then it is opened (which empties
/// `shown`). The row's text is a stand-in; the destinations are read afresh.
async fn open(state: &AppState, chart: Uuid) {
    let row = cairn_patient_search::Candidate {
        patient_id: chart,
        ..sample_candidate()
    };
    state.shown.lock().await.insert(chart, row);
    open_chart_impl(state, &chart.to_string()).await.unwrap();
}

/// The chart ids a destinations answer lists, in order.
fn ids(view: &DestinationsView) -> Vec<String> {
    view.rows.iter().map(|d| d.row.patient_id.clone()).collect()
}

#[tokio::test]
async fn the_open_records_own_charts_are_left_out() {
    let state = AppState::mock(None);
    open(&state, fixture(0)).await;
    open(&state, fixture(1)).await;
    let view = move_destinations_impl(&state, &fixture(1).to_string())
        .await
        .unwrap();
    assert_eq!(ids(&view), [fixture(0).to_string()]);
    assert_eq!(view.rows[0].row.name, starting_population()[0].display_name);
    assert!(
        view.rows[0].opened.starts_with("opened here "),
        "{:?}",
        view.rows[0].opened
    );
    assert_eq!(view.sentence, None);
}

/// Opening the record emptied `shown`; a destination is a list on screen, so it is admitted again
/// and `open_chart` (and the later move) will take it.
#[tokio::test]
async fn every_row_is_admitted_to_shown() {
    let state = AppState::mock(None);
    open(&state, fixture(0)).await;
    open(&state, fixture(1)).await;
    assert!(
        state.shown.lock().await.is_empty(),
        "opening a chart empties it"
    );
    move_destinations_impl(&state, &fixture(1).to_string())
        .await
        .unwrap();
    let header = open_chart_impl(&state, &fixture(0).to_string())
        .await
        .unwrap();
    assert_eq!(header.patient_id, fixture(0).to_string());
}

#[tokio::test]
async fn an_empty_sitting_says_to_search() {
    let state = AppState::mock(None);
    open(&state, fixture(0)).await;
    let view = move_destinations_impl(&state, &fixture(0).to_string())
        .await
        .unwrap();
    assert!(view.rows.is_empty());
    assert_eq!(
        view.sentence.as_deref(),
        Some("No other chart was opened at this terminal in this sitting. Search for the patient.")
    );
}

#[tokio::test]
async fn a_registered_chart_joins_the_sitting() {
    let state = AppState::mock(None);
    let form = cairn_gui_funnel::FormSnapshot {
        revision: 1,
        raw_name: "Zebedee Quixote".into(),
        birth_date: "1990-05-05".into(),
    };
    let token = prompt_search_impl(&state, form, true)
        .await
        .unwrap()
        .token
        .expect("a searched form mints a token");
    let header = register_impl(&state, token).await.unwrap();
    let here = state.whos_here.lock().await;
    assert_eq!(
        here.sitting().first().map(|(c, _)| c.to_string()),
        Some(header.patient_id)
    );
}

/// A chart whose registration this node does not hold is never offered: the floor refuses every
/// move to it (db/091 check (b)), so offering it would cost the clinician a key press for nothing.
#[test]
fn a_chart_not_registered_here_is_not_offered() {
    let at = chrono::DateTime::parse_from_rfc3339("2026-12-02T03:55:41Z")
        .unwrap()
        .to_utc();
    let (real, unknown) = (Uuid::from_u128(1), Uuid::from_u128(2));
    let found = [
        Candidate {
            patient_id: real,
            ..sample_candidate()
        },
        Candidate {
            patient_id: unknown,
            kind: cairn_patient_search::PatientKind::Unknown,
            ..sample_candidate()
        },
    ];
    let view = destinations_view(&[(unknown, at), (real, at)], &found, &chrono::Utc);
    assert_eq!(ids(&view), [real.to_string()]);
    let only_unknown = destinations_view(&[(unknown, at)], &found, &chrono::Utc);
    assert_eq!(only_unknown.sentence.as_deref(), Some(NO_DESTINATION));
}

/// The time is the terminal's wall clock, minutes only, as the notes read theirs.
#[test]
fn opened_reads_the_terminal_clock() {
    let at = chrono::DateTime::parse_from_rfc3339("2026-12-02T03:55:41Z")
        .unwrap()
        .to_utc();
    let tz = chrono::FixedOffset::east_opt(10 * 3600).unwrap();
    assert_eq!(opened_words(at, &tz), "opened here 13:55");
}

/// Live: the open record combines two linked charts, and neither is offered; the third chart
/// opened this sitting is, under the name the node holds now (not the row it was opened from),
/// and it opens.
#[tokio::test]
async fn live_linked_charts_are_left_out_and_the_rest_open() {
    let Some((_guard, mut owner, state, chart, _part)) =
        crate::notes::review::db_tests::supervised_note().await
    else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let node_sk = crate::notes::review::db_tests::fixture_node_key();
    let node_kid = hex::encode(node_sk.verifying_key().to_bytes());
    let mut john_doe = async |story: &str| {
        cairn_node::john_doe::register_john_doe(
            &mut owner,
            &node_sk,
            &node_kid,
            &state.node_origin,
            "ED",
            "test-site",
            "2026-12-02",
            story,
        )
        .await
        .unwrap()
        .0
    };
    let linked = john_doe("found wandering").await;
    let third = john_doe("brought by ambulance").await;
    let (sue_sk, sue_kid) = state
        .signer_for_act(
            crate::notes::review::db_tests::credential("sue"),
            crate::state::Now::read(),
        )
        .await
        .unwrap();
    let reviewer = cairn_node::chart_link::Reviewer {
        human_sk: &sue_sk,
        human_kid: &sue_kid,
    };
    cairn_node::chart_link::link_charts(&mut owner, chart, linked, &reviewer, &state.node_origin)
        .await
        .unwrap();

    for c in [third, linked, chart] {
        open(&state, c).await;
    }
    let view = move_destinations_impl(&state, &chart.to_string())
        .await
        .unwrap();
    assert_eq!(ids(&view), [third.to_string()]);
    assert_ne!(
        view.rows[0].row.name,
        sample_candidate().display_name,
        "read afresh from the node"
    );
    open_chart_impl(&state, &third.to_string()).await.unwrap();
}
