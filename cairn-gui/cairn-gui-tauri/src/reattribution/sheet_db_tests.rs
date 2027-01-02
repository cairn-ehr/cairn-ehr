//! The move sheet read for real, on `CAIRN_TEST_PG` under the window's own login (CI's `test` job
//! runs these, #905; locally, run them with `--nocapture` and read that no `skipped:` line shows).
//!
//! What the pure tests cannot show: that a real pane's lines are found for a real statement, and
//! that this sitting's openings meet the node's times. The fixture is 5a's (`world`): Dr Bea's
//! signed note on chart A, and chart B.
use super::*;
use crate::countersign_tray::detail::db_tests::bea_records;
use crate::funnel::commands::close_chart_impl;
use crate::med_list::stat_db_tests::give;
use crate::notes::review::db_tests::here_as;
use crate::reattribution::move_entries::db_tests::{open, world};
use crate::reattribution::sheet_view::{EntryView, NOBODY, NOT_ON_IT, NOT_SIGNED};
use crate::record_status::db_tests::bea_orders;

fn heads(entries: &[EntryView]) -> Vec<&str> {
    // The kind, without the time it was made.
    let kind = |e: &'static str, head: &str| head.starts_with(e).then_some(e);
    let kinds = ["Note", "Allergy list entry", "Medication"];
    entries
        .iter()
        .map(|e| kinds.iter().find_map(|k| kind(k, &e.head)).unwrap())
        .collect()
}

/// Bea wrote a note, came back to the chart by mistake, and charted an allergy and a medicine and
/// gave its dose: those two are ticked in the panes' own words, the note is listed unticked, and
/// her unsigned line is named as staying.
#[tokio::test]
async fn the_sheet_ticks_what_was_entered_in_the_last_opening() {
    let Some((_guard, owner, state, a, note, _b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    here_as(&state, "bea", "Dr Bea").await;
    open(&state, a).await;
    let allergy = bea_records(&owner, &state, a, None).await;
    let (order, ordered) = bea_orders(&owner, &state, a).await;
    // Given three hours before it is charted: the sheet must name the dose by the time GIVEN,
    // which is the one the medication list shows.
    let gave = (chrono::Local::now() - chrono::Duration::hours(3))
        .format("%Y-%m-%dT%H:%M")
        .to_string();
    give(&state, a, &[a], order.medication_id, Some(gave.clone()))
        .await
        .unwrap();
    let draft = cairn_node::note::draft::save_part(
        &owner,
        Uuid::now_v7(),
        a,
        "fixture-terminal",
        Some("bea"),
        "chest clear",
        None,
        None,
    );
    draft.await.unwrap();

    let v = move_sheet_impl(&state, &a.to_string(), None).await.unwrap();
    assert_eq!(v.groups.len(), 2, "{v:#?}");
    let latest = &v.groups[0];
    let lead = "Entered by Dr Bea when this chart was open from ";
    assert!(latest.heading.starts_with(lead), "{}", latest.heading);
    assert_eq!(heads(&latest.entries), ["Allergy list entry", "Medication"]);
    assert!(latest
        .entries
        .iter()
        .all(|e| e.ticked && !latest.tick_these));
    let [line, drug] = &latest.entries[..] else {
        unreachable!()
    };
    assert_eq!(line.events, [allergy.to_string()]);
    assert!(line.lines[0].contains("penicillin"), "{line:?}");
    assert!(line.doses.is_none() && line.also.is_empty(), "{line:?}");
    assert!(drug.lines[0].starts_with("ceftriaxone"), "{drug:?}");
    assert!(drug.events.contains(&ordered.to_string()), "{drug:?}");
    let asked = &drug
        .doses
        .as_ref()
        .expect("its dose is asked about")
        .question;
    let gave = crate::med_stat::given_time(Some(&gave), Utc::now()).unwrap();
    let today = chrono::Local::now().date_naive();
    let said = cairn_node::note::view::instant(gave, &chrono::Local, today);
    assert_eq!(
        asked,
        &format!("Who received the dose recorded as given {said}?")
    );
    // One press of Given: her stop of the stat order is not a second thing she did to it.
    assert!(drug.also.is_empty(), "{drug:?}");

    let earlier = &v.groups[1];
    assert_eq!(heads(&earlier.entries), ["Note"]);
    assert_eq!(earlier.entries[0].events, [note.to_string()]);
    assert_eq!(earlier.entries[0].lines, ["obs stable"]);
    assert!(!earlier.entries[0].ticked);
    assert_eq!(v.stays.len(), 1, "{:?}", v.stays);
    assert_eq!(v.stays[0].lines, ["chest clear"]);
    assert_eq!(v.stays[0].why, NOT_SIGNED);
    assert!(v.notices.is_empty(), "{:?}", v.notices);

    // Closed and opened again: the chart was opened now only to put it right.
    close_chart_impl(&state).await;
    open(&state, a).await;
    let v = move_sheet_impl(&state, &a.to_string(), None).await.unwrap();
    assert!(v.groups[0].entries.iter().all(|e| e.ticked), "{v:#?}");
    assert_eq!(
        heads(&v.groups[0].entries),
        ["Allergy list entry", "Medication"]
    );

    // Somebody else at the keyboard has entered nothing here, and these are not their openings.
    here_as(&state, "zed", "Dr Zed").await;
    let v = move_sheet_impl(&state, &a.to_string(), None).await.unwrap();
    assert!(v.groups.is_empty() && v.stays.is_empty(), "{v:#?}");
}

/// *Move* on one entry: a medication row is pressed by its thread, and moves whoever is named. It
/// leads the sheet, ticked alone. An entry no longer on the chart is said.
#[tokio::test]
async fn the_entry_pressed_leads_the_sheet() {
    let Some((_guard, owner, state, a, _note, _b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let (order, ordered) = bea_orders(&owner, &state, a).await;
    state.whos_here.lock().await.pick(Claim::Unknown);
    open(&state, a).await;
    let (a, thread) = (a.to_string(), order.medication_id.to_string());
    let v = move_sheet_impl(&state, &a, Some(&thread)).await.unwrap();
    assert_eq!(v.groups.len(), 1, "{v:#?}");
    assert_eq!(v.groups[0].heading, "The entry you chose");
    let e = &v.groups[0].entries[0];
    assert!(e.ticked && e.events.contains(&ordered.to_string()), "{e:?}");
    assert!(e.also[0].starts_with("the entry itself ") && e.also[0].ends_with(", Dr Bea"));
    assert_eq!(v.notices, [NOBODY]);

    let gone = Uuid::now_v7().to_string();
    let v = move_sheet_impl(&state, &a, Some(&gone)).await.unwrap();
    assert!(v.groups.is_empty());
    assert_eq!(v.notices, [NOT_ON_IT, NOBODY]);
}

/// The refusals before any read.
#[tokio::test]
async fn what_the_sheet_refuses() {
    let chart = Uuid::now_v7();
    let state = AppState::mock(Some(chart));
    let refusal = move_sheet_impl(&state, &chart.to_string(), None).await;
    assert_eq!(refusal.unwrap_err().text, FIXTURE);
    let elsewhere = Uuid::now_v7().to_string();
    assert!(move_sheet_impl(&state, &elsewhere, None).await.is_err());

    let Some((_guard, _owner, state, a, _note, _b)) = world().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    let refusal = move_sheet_impl(&state, &a.to_string(), Some("x")).await;
    assert_eq!(refusal.unwrap_err().text, "not an entry's id");
}

/// A draft counts when it was last typed in, not when it was started: opening the chart puts it
/// back in the editor, so a mistaken visit may hold nothing but a few more words in it.
#[test]
fn an_unsigned_note_counts_when_it_was_last_typed_in() {
    let t = |s: &str| s.parse::<DateTime<Utc>>().unwrap();
    let (started, typed) = (t("2027-01-01T09:05:00Z"), t("2027-01-01T09:32:00Z"));
    let part = |writer: &str, narrative: &str| cairn_node::note::draft::DraftPart {
        seq: 1,
        writer: Some(writer.into()),
        writer_name: None,
        narrative: narrative.into(),
        stated_time: None,
        recording_started: started,
        last_keystroke: typed,
    };
    let draft = NoteDraft {
        draft_id: Uuid::nil(),
        terminal_id: "t".into(),
        recording_started: started,
        last_keystroke: typed,
        parts: vec![
            part("bea", "chest"),
            part("sue", "theirs"),
            part("bea", " "),
        ],
        addendum_to: None,
        due: typed,
        overdue: false,
        stuck: false,
    };
    let mine = unsigned_notes(&[draft], "bea");
    let read: Vec<_> = mine.iter().map(|u| (u.at, u.text.as_str())).collect();
    assert_eq!(read, [(typed, "chest")]);
}

/// The database writes a draft line's time in its own words; a zone with minutes reads too. One
/// that cannot be read is said to be unread, so the caller takes the node's now and never this
/// machine's clock.
#[test]
fn a_saved_time_is_read() {
    let t = |s: &str| s.parse::<DateTime<Utc>>().ok();
    assert_eq!(
        saved("2027-01-01 10:00:00.25+10"),
        t("2027-01-01T00:00:00.250Z")
    );
    assert_eq!(
        saved("2027-01-01 09:30:00+09:30"),
        t("2027-01-01T00:00:00Z")
    );
    assert_eq!(saved("yesterday"), None);
    assert_eq!(saved("01/01/2027 10:00:00 AEST"), None); // a DateStyle that is not ISO
}
