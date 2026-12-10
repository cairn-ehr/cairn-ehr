//! DB-gated: sign-in slice 3c-3c's two person-menu read doors (db/073).
//!
//! The window's login has no grant on `vault_member` or on `actor_event`'s actor columns (db/062),
//! so the menu learns WHO a key or a draft's writer is only through these two definer doors:
//! `cairn_note_people()` (everyone the menu may name, with every key each ever held) and
//! `cairn_note_drafts_by_writer()` (open drafts by the staff id that wrote a non-blank part).
//! Staff are enrolled through the real doors by `common/vault_enroller_kit.rs`.
mod common;
#[path = "common/vault_enroller_kit.rs"]
#[macro_use]
mod kit;
#[path = "common/sql_text.rs"]
mod sql_text;

use kit::*;
use sql_text::FUNCTION_BODY_SQL;
use tokio_postgres::Client;
use uuid::Uuid;

// uuid and timestamps cross the wire as text (the repo's `::text::uuid` idiom): no tokio-postgres feature needed.

/// boss (superuser) plus clinicians jsmith and bwong (enrollers), as the kit's `staff` makes them.
async fn team(c: &Client) {
    staff(c).await;
}

/// One people row, by staff id: (actor hex, display name, keys).
async fn person(c: &Client, staff: &str) -> (String, Option<String>, Vec<String>) {
    let r = c
        .query_one(
            "SELECT actor_id, display_name, keys FROM cairn_note_people() WHERE staff_id = $1",
            &[&staff],
        )
        .await
        .unwrap_or_else(|e| panic!("no people row for {staff}: {e}"));
    (r.get(0), r.get(1), r.get(2))
}

/// Insert an open draft on `chart` with one part per `(seq, writer, narrative)`, directly as the
/// owner (the window's save door is not what is under test). Returns the draft id.
async fn draft(c: &Client, chart: Uuid, parts: &[(i32, Option<&str>, &str)]) -> String {
    let id = Uuid::now_v7().to_string();
    let chart = chart.to_string();
    c.execute(
        "INSERT INTO note_draft (draft_id, patient_id, terminal_id, recording_started, \
                                 last_keystroke) VALUES ($1::text::uuid, $2::text::uuid, 'pc-menu', now(), now())",
        &[&id, &chart],
    )
    .await
    .unwrap();
    for (seq, writer, text) in parts {
        c.execute(
            "INSERT INTO note_draft_part (draft_id, seq, writer, narrative, recording_started, \
                                          last_keystroke) VALUES ($1::text::uuid, $2, $3, $4, now(), now())",
            &[&id, seq, writer, text],
        )
        .await
        .unwrap();
    }
    id
}

#[tokio::test]
async fn people_lists_a_member_with_every_key_it_ever_held() {
    db_gated!();
    let (_g, c, _, _) = fresh().await;
    team(&c).await;
    rekey(
        &c,
        "jsmith",
        "clinician",
        None,
        None,
        JSMITH2,
        "bwong",
        BWONG,
    )
    .await
    .unwrap();
    let rows = c
        .query(
            "SELECT 1 FROM cairn_note_people() WHERE staff_id = 'jsmith'",
            &[],
        )
        .await
        .unwrap();
    assert_eq!(rows.len(), 1, "one row per actor, not per key");
    let (actor, name, keys) = person(&c, "jsmith").await;
    assert_eq!(actor, hex::encode(actor_of(&c, "jsmith").await));
    assert_eq!(name.as_deref(), Some("Dr jsmith"));
    let mut want = vec![kid_of(JSMITH), kid_of(JSMITH2)];
    want.sort();
    assert_eq!(keys, want, "the old key and the new one, sorted");
}

#[tokio::test]
async fn people_lists_a_supervisor_whose_member_row_is_gone() {
    db_gated!();
    let (_g, c, _, _) = fresh().await;
    team(&c).await;
    // jsmith is linked under bwong, then bwong's member row is dropped (as after a restore).
    acted(&c, "link-supervisor", "jsmith", Some("bwong"), "boss", BOSS).await;
    let a = hex::encode(actor_of(&c, "bwong").await);
    c.batch_execute(
        "DELETE FROM vault_attempt WHERE staff_id = 'bwong'; \
         DELETE FROM vault_member WHERE staff_id = 'bwong'",
    )
    .await
    .unwrap();
    let r = c
        .query_one(
            "SELECT staff_id, display_name FROM cairn_note_people() WHERE actor_id = $1",
            &[&a],
        )
        .await
        .expect("the supervisor stays nameable by the record");
    assert_eq!(
        r.get::<_, Option<String>>(0).as_deref(),
        Some("bwong"),
        "the pinned handle"
    );
    assert_eq!(
        r.get::<_, Option<String>>(1),
        None,
        "no member row, no display name"
    );
}

#[tokio::test]
async fn drafts_by_writer_lists_each_writer_once_and_skips_blank_parts() {
    db_gated!();
    let (_g, c, _, _) = fresh().await;
    team(&c).await;
    let d = draft(
        &c,
        Uuid::now_v7(),
        &[
            (1, Some("jsmith"), "chest pain"),
            (2, Some("jsmith"), "settled"), // same writer twice: still one row
            (3, Some("bwong"), "   "),      // blank: names nobody
            (4, None, "typed by someone unknown"),
        ],
    )
    .await;
    let rows = c
        .query(
            "SELECT writer FROM cairn_note_drafts_by_writer() WHERE draft_id = $1::text::uuid",
            &[&d],
        )
        .await
        .unwrap();
    let writers: Vec<String> = rows.iter().map(|r| r.get(0)).collect();
    assert_eq!(writers, ["jsmith"]);
}

#[tokio::test]
async fn drafts_by_writer_due_agrees_with_the_per_chart_door() {
    db_gated!();
    let (_g, c, _, _) = fresh().await;
    team(&c).await;
    let chart = Uuid::now_v7();
    let chart = &chart.to_string();
    // One draft whose writer holds a vault key, one whose writer has none (so it is stuck).
    let ok = draft(&c, chart.parse().unwrap(), &[(1, Some("jsmith"), "fine")]).await;
    let stuck = draft(&c, chart.parse().unwrap(), &[(1, Some("ghost"), "no key")]).await;
    for (id, want_stuck) in [(&ok, false), (&stuck, true)] {
        let by: (String, bool) = {
            let r = c
                .query_one(
                    "SELECT due::text, stuck FROM cairn_note_drafts_by_writer() \
                      WHERE draft_id = $1::text::uuid",
                    &[&id],
                )
                .await
                .unwrap();
            (r.get(0), r.get(1))
        };
        let per_chart = c
            .query_one(
                "SELECT due::text, stuck FROM cairn_note_drafts_due($1::text::uuid) \
                  WHERE draft_id = $2::text::uuid",
                &[&chart, &id],
            )
            .await
            .unwrap();
        assert_eq!(by.0, per_chart.get::<_, String>(0));
        assert_eq!(by.1, per_chart.get::<_, bool>(1));
        assert_eq!(by.1, want_stuck);
    }
}

#[tokio::test]
async fn the_window_may_call_both_and_public_may_not() {
    db_gated!();
    let (_g, c, _, _) = fresh().await;
    team(&c).await;
    let base = cs().unwrap();
    let window = cairn_node::db::connect(&common::window_login(&c, &base).await)
        .await
        .expect("the window's login connects");
    for call in [
        "SELECT * FROM cairn_note_people()",
        "SELECT * FROM cairn_note_drafts_by_writer()",
    ] {
        window
            .query(call, &[])
            .await
            .unwrap_or_else(|e| panic!("the window must run {call}: {e}"));
    }
    // A role holding no grant at all (not even cairn_window): refused with 42501.
    c.batch_execute(
        "DO $$ BEGIN IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'cairn_menu_nogrant') \
         THEN CREATE ROLE cairn_menu_nogrant NOLOGIN; END IF; END $$; \
         GRANT cairn_menu_nogrant TO CURRENT_USER;",
    )
    .await
    .unwrap();
    for call in [
        "SELECT * FROM cairn_note_people()",
        "SELECT * FROM cairn_note_drafts_by_writer()",
    ] {
        c.batch_execute("SET ROLE cairn_menu_nogrant")
            .await
            .unwrap();
        let r = c.query(call, &[]).await;
        c.batch_execute("RESET ROLE").await.unwrap();
        let e = r.expect_err(call);
        assert_eq!(
            e.code(),
            Some(&tokio_postgres::error::SqlState::INSUFFICIENT_PRIVILEGE),
            "{call}"
        );
    }
}

/// The ingredient only a copy of each definition would read, as a Postgres regex over a function
/// body, with the one function allowed to read it. A list of doors to check would miss a NEW door
/// that copies the expression (#1149: `cairn_note_draft_discard` was missed exactly that way), so
/// the guard scans every function in the catalogue instead.
/// - due: the quarantine length, however the interval is spelt (`make_interval(mins => …)` or
///   `interval '1 minute' * …`).
/// - stuck: "this writer has (or has no) vault key", with the argument allowed one level of nested
///   brackets (`cairn_vault_member_key(cairn_vault_staff_id(w)) IS NOT NULL`). The discard door
///   also reads the key, but compares it (`IS DISTINCT FROM`), which is a different question.
/// - spent word: the timer-vs-Sign branch.
///
/// Each pattern catches one spelling of a copy, not every possible one (a stuck test written as
/// `COALESCE(…) = ''` would pass); it is a tripwire for the likely copy, not a proof. The named
/// doors keep their stricter per-door checks too, so the scan only ever adds coverage.
const ONE_DEFINITION: [(&str, &str); 3] = [
    (
        r"cairn_note_quarantine_minutes\s*\(",
        "cairn_note_draft_due",
    ),
    (
        r"cairn_vault_member_key\s*\((?:[^()]|\([^()]*\))*\)\s+IS\s+(?:NOT\s+)?NULL",
        "cairn_note_draft_stuck",
    ),
    (r"by_timer\s+THEN", "cairn_note_draft_spent_word"),
];

/// Every function in the catalogue whose body matches `pattern` (case-insensitive), sorted in Rust
/// so the order never depends on the database's collation. The body is [`FUNCTION_BODY_SQL`], so
/// a `BEGIN ATOMIC` copy (empty `prosrc`) is read too.
async fn bodies_matching(c: &Client, pattern: &str) -> Vec<String> {
    let mut names: Vec<String> = c
        .query(
            &format!("SELECT p.proname::text FROM pg_proc p WHERE {FUNCTION_BODY_SQL} ~* $1"),
            &[&pattern],
        )
        .await
        .unwrap()
        .iter()
        .map(|r| r.get(0))
        .collect();
    names.sort();
    names
}

/// #1138 item 7: "due", "stuck" and the spent word each have ONE definition. The menu used to copy
/// db/067's expressions and the four save/take/discard doors repeated one CASE; a change to one
/// copy would make the menu and the chart (or two doors) disagree. Read from the catalogue, so it
/// checks what the database runs, not what a file says.
#[tokio::test]
async fn due_stuck_and_the_spent_word_each_have_one_definition() {
    db_gated!();
    let (_g, c, _, _) = fresh().await;
    let body = |name: &'static str| {
        let c = &c;
        async move {
            c.query_one("SELECT prosrc FROM pg_proc WHERE proname = $1", &[&name])
                .await
                .unwrap_or_else(|e| panic!("{name}: {e}"))
                .get::<_, String>(0)
        }
    };
    for door in [
        "cairn_note_drafts_overdue",
        "cairn_note_drafts_due",
        "cairn_note_draft_commit_overdue",
        "cairn_note_drafts_by_writer",
    ] {
        let src = body(door).await;
        assert!(
            src.contains("cairn_note_draft_due("),
            "{door} must read the due helper"
        );
        assert!(
            !src.contains("make_interval"),
            "{door} copies the due expression"
        );
    }
    for door in ["cairn_note_drafts_due", "cairn_note_drafts_by_writer"] {
        let src = body(door).await;
        assert!(
            src.contains("cairn_note_draft_stuck("),
            "{door} must read the stuck helper"
        );
        assert!(
            !src.contains("cairn_vault_member_key"),
            "{door} copies the stuck test"
        );
    }
    for door in [
        "cairn_note_draft_part_save",
        "cairn_note_draft_take",
        "cairn_note_draft_addendum_part_save",
        "cairn_note_draft_discard",
    ] {
        let src = body(door).await;
        assert!(
            src.contains("cairn_note_draft_spent_word("),
            "{door} must read the spent word"
        );
        assert!(
            !src.contains("by_timer THEN"),
            "{door} copies the spent CASE"
        );
    }
    // No other function anywhere, listed above or not, reads what a copy would read.
    for (pattern, helper) in ONE_DEFINITION {
        assert_eq!(
            bodies_matching(&c, pattern).await,
            [helper],
            "only {helper} may define what /{pattern}/ reads"
        );
    }
}

/// The scan is not vacuous: NEW functions holding differently-spelt copies of "due" and "stuck"
/// (the stuck one negated, with a nested argument) are caught. Planted in this session's pg_temp,
/// so they vanish with the connection.
#[tokio::test]
async fn the_one_definition_scan_catches_a_new_copy() {
    db_gated!();
    let (_g, c, _, _) = fresh().await;
    c.batch_execute(
        "CREATE FUNCTION pg_temp.copied_due(t timestamptz) RETURNS timestamptz LANGUAGE sql AS \
         $$ SELECT t + interval '1 minute' * cairn_note_quarantine_minutes() $$; \
         CREATE FUNCTION pg_temp.copied_stuck(w text) RETURNS boolean LANGUAGE sql AS \
         $$ SELECT cairn_vault_member_key(cairn_vault_staff_id(w)) IS NOT NULL $$",
    )
    .await
    .unwrap();
    let mut found = Vec::new();
    for (pattern, _) in &ONE_DEFINITION[..2] {
        found.push(bodies_matching(&c, pattern).await);
    }
    // Dropped before asserting: a closing connection's pg_temp can outlive this test's lock.
    c.batch_execute(
        "DROP FUNCTION pg_temp.copied_due(timestamptz); DROP FUNCTION pg_temp.copied_stuck(text)",
    )
    .await
    .unwrap();
    assert_eq!(
        found,
        [
            ["cairn_note_draft_due", "copied_due"],
            ["cairn_note_draft_stuck", "copied_stuck"],
        ],
        "each planted copy must be found"
    );
}

/// The spent word's four states, pinned by behaviour: swapping two words in the one helper would
/// otherwise pass every test, because the doors only pass the word through. Rows go into
/// note_draft_spent inside a transaction that is rolled back: its backing-event trigger is deferred
/// to COMMIT, which never comes.
#[tokio::test]
async fn the_spent_word_names_each_way_a_draft_ends() {
    db_gated!();
    let (_g, c, _, _) = fresh().await;
    let word = |draft: Uuid| {
        let c = &c;
        async move {
            c.query_one(
                "SELECT cairn_note_draft_spent_word($1::text::uuid)",
                &[&draft.to_string()],
            )
            .await
            .unwrap()
            .get::<_, Option<String>>(0)
        }
    };
    assert_eq!(word(Uuid::now_v7()).await, None, "an open draft");
    c.batch_execute("BEGIN").await.unwrap();
    for (by_timer, discarded_by, want) in [
        (false, Some("some-key"), "discarded"),
        (true, None, "committed"),
        (false, None, "spent"),
    ] {
        let d = Uuid::now_v7();
        c.execute(
            "INSERT INTO note_draft_spent (draft_id, patient_id, event_id, by_timer, discarded_by) \
             VALUES ($1::text::uuid, $2::text::uuid, $3::text::uuid, $4, $5)",
            &[
                &d.to_string(),
                &Uuid::now_v7().to_string(),
                &Uuid::now_v7().to_string(),
                &by_timer,
                &discarded_by,
            ],
        )
        .await
        .unwrap();
        assert_eq!(word(d).await.as_deref(), Some(want));
    }
    c.batch_execute("ROLLBACK").await.unwrap();
}
