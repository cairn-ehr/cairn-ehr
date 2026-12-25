//! DB-gated test for `set_change`'s one read (on `CAIRN_TEST_PG`; CI's `test` job runs these,
//! #905): the identity of a chart that LEFT the record, read by id from the node (#809).
//!
//! The sentence itself is pure and covered in `change_tests.rs`, and the failed read is covered
//! there too (`DepartedLine::Unread`). What no pure test can reach is the arm in between: the
//! read SUCCEEDS over the window's own login, and its line — not an "unread" placeholder — is
//! what the sentence names. It reuses "Co-sign as reviewed"'s fixture for its one held chart.
use super::*;
use crate::notes::review::db_tests::supervised_note;

/// The window showed a record of two charts; a colleague's unlink left only the one on screen.
/// The chart that left is named by its own identity line, as the node holds it.
///
/// No assert echoes the line's text (it is built from an identity: house rule, CodeQL's
/// rust/cleartext-logging), so each compares whole and says only which comparison failed.
#[tokio::test]
async fn a_departed_chart_is_named_by_the_identity_the_node_holds() {
    let Some((_guard, _owner, state, departed, _part)) = supervised_note().await else {
        eprintln!("skipped: set CAIRN_TEST_PG");
        return;
    };
    // The chart still on screen. `set_change` never reads it (its line would come from the
    // pane's `members`), so any id that is not the departed chart's will do.
    let opened = Uuid::now_v7();
    let seen = [opened.to_string(), departed.to_string()];
    let now = ChartSet::single(opened);

    // What the node says of the departed chart, read the way `set_change` reads it.
    let lines = chart_identities(&state, &[departed])
        .await
        .expect("the window's login reads a chart's identity by id");
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].patient_id, departed.to_string());
    assert!(lines[0].held, "the fixture registered this chart here");

    // Whole-sentence equality: the `Err` arm would name the chart by id as unread and add why,
    // so a read that failed inside `set_change` cannot pass as this one.
    let said = set_change(&state, Some(&seen), opened, &now, &[]).await;
    let expected = format!(
        "This record changed while it was on screen. No longer part of it: {}.",
        lines[0].text
    );
    assert!(
        said.as_deref() == Some(expected.as_str()),
        "the departed chart is not named by its own line"
    );
}
