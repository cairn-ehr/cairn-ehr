//! What this node's doors refuse when a medication LINE moves (#1219; ADR-0118 decisions 1 and 9;
//! slice 4b). A line carries two judgements a note does not, and db/096's
//! `cairn_reattribution_medication_refusal` holds both, run where a move is filed (db/091 section
//! 5) AND where it is countersigned (db/094 section 2), from one function:
//!
//! * a line RECONCILED with another line (db/033: "the same drug") stays until the two are
//!   separated: moved alone it would leave one golden medication spread over two patients;
//! * a STANDING given dose (a `medication_given` row no strike names) is a fact about the patient
//!   who received it. The move must say who that was (`dose_received_by`), and only
//!   `destination` lets the line go; it also needs a countersignature (db/094's tier). A move
//!   that says who received a dose when none of its events records one standing is refused.
//!
//! `dose_received_by` (its words and its JSON type alike) and the line rules are this node's own
//! doors' only: the remote door does not look at the key, so a peer's move is admitted as stated
//! (ADR-0118 decision 9; ADR-0056). At the countersign door every one of these refusals ends
//! [`AS_IT_STANDS`].
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG` (a skipped run prints `skipped:`), serialized via
//! `db::test_serial_guard`.

mod common;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/given_kit.rs"]
mod given_kit;
#[path = "common/med_restore_kit.rs"]
mod med_restore_kit;
#[path = "common/medication_kit.rs"]
mod medication_kit;
#[path = "common/medication_line_kit.rs"]
mod medication_line_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;
#[allow(unused_macros)] // this suite builds its own world, not set_aside_kit's `rig!`
#[macro_use]
#[path = "common/set_aside_kit.rs"]
mod set_aside_kit;
#[macro_use]
#[path = "common/countersign_door_kit.rs"]
mod countersign_door_kit;

use cairn_event::reattribution::DoseReceivedBy;
use cairn_event::reattribution_followup::FollowUp;
use cairn_event::EventBody;
use cairn_node::db;
use cairn_node::medication::read::list_patient_medications;
use cairn_node::reattribution::{reattribution_body, submit_move};
use countersign_door_kit::{follow, holder, needs_of_set, ok, refused, submit};
use countersign_kit::{admit, case, peer_move_of, try_admit, wire, Case, Wire};
use medication_line_kit::{given, line, reconcile, restored, separate, strike, Line};
use reattribution_kit::note_move;
use serde_json::{json, Value};
use tokio_postgres::Client;
use uuid::Uuid;

/// The local door's refusal of a line holding a standing given dose, by what the move states.
fn no_statement(given: Uuid) -> String {
    format!("reattribution: event {given} records a dose as given; the move must state who received it (dose_received_by)")
}
fn stays_source(given: Uuid) -> String {
    format!("reattribution: event {given} records a dose as given, and the move states that the patient on the source chart received it; the line stays on that chart, where the dose was given (stop it there if it is still current, and chart it afresh on the other chart)")
}
fn stays_unknown(given: Uuid) -> String {
    format!("reattribution: event {given} records a dose as given, and the move states that it is not known who received it; the line stays on the source chart, where the dose must stay visible (stop it there if it is still current, and chart it afresh on the other chart)")
}
const WORDS: &str = "reattribution: dose_received_by must be destination, source or unknown";
/// The refusal (no label) of a move that states who received a dose no event of it records.
const STATES_NO_DOSE: &str = "the move states who received a dose (dose_received_by), but none of its events records a dose as given that still stands (a dose struck as entered in error is not one)";
/// The countersign door's fixed ending of every medication refusal (db/094 section 2).
const AS_IT_STANDS: &str = "; it cannot be countersigned here as it stands";

/// `set` with `more`, sorted: a line with the events added to it.
fn with(set: &[Uuid], more: &[Uuid]) -> Vec<Uuid> {
    let mut v = [set, more].concat();
    v.sort();
    v
}

/// The body of the mover's move of exactly `set` from A to B, stating `needs` and `dose`, as
/// production's builder makes it; `origin` stamps the HLC ("peer" for the remote door).
async fn body_of(
    c: &Client,
    k: &Case,
    set: &[Uuid],
    needs: u8,
    dose: Option<DoseReceivedBy>,
    origin: &str,
) -> EventBody {
    let events: Vec<String> = set.iter().map(Uuid::to_string).collect();
    let mut m = note_move(set[0], k.w.b);
    m.dose_received_by = dose;
    let hlc = db::next_hlc(c, origin).await.unwrap();
    let mut body = reattribution_body(Uuid::now_v7(), k.w.a, &m, &events, 0, &k.w.human_kid, hlc)
        .expect("the move's body");
    body.payload["needs"] = needs.into();
    body
}

/// [`body_of`], signed for the strict door.
async fn moving(
    c: &Client,
    k: &Case,
    set: &[Uuid],
    needs: u8,
    dose: Option<DoseReceivedBy>,
) -> Wire {
    let body = body_of(c, k, set, needs, dose, "test-node").await;
    wire(&body, &k.w.human_sk, &k.w.human_kid)
}

/// A move of `set` whose `dose_received_by` is the raw JSON `v` (no builder writes one), signed
/// for the strict door, or for the remote door when `origin` is "peer".
async fn raw(c: &Client, k: &Case, set: &[Uuid], v: Value, origin: &str) -> Wire {
    let mut body = body_of(c, k, set, 0, None, origin).await;
    body.payload["dose_received_by"] = v;
    wire(&body, &k.w.human_sk, &k.w.human_kid)
}

/// The reconciliation group the thread `thread` is a member of, as db/033 projects it.
async fn group_of(c: &Client, thread: Uuid) -> Uuid {
    c.query_one(
        "SELECT group_id::text FROM medication_group_member WHERE medication_id = $1::text::uuid",
        &[&thread.to_string()],
    )
    .await
    .unwrap()
    .get::<_, String>(0)
    .parse()
    .unwrap()
}

/// Sentence 1, under `label`, followed by `end`.
fn reconciled(label: &str, thread: Uuid, group: Uuid, end: &str) -> String {
    format!("{label}: medication line {thread} is reconciled with another line (group {group}); they must be separated before it can move{end}")
}

/// The threads `chart`'s medication list holds, sorted.
async fn listed_threads(c: &Client, chart: Uuid) -> Vec<Uuid> {
    let l = list_patient_medications(c, chart).await.unwrap();
    let mut v: Vec<Uuid> = l
        .rows
        .iter()
        .flat_map(|r| r.members.iter().map(|m| m.medication_id))
        .collect();
    v.sort();
    v
}

/// The chart the given dose `given` reads under in `medication_given`.
async fn given_on(c: &Client, given: Uuid) -> Uuid {
    c.query_one(
        "SELECT patient_id::text FROM medication_given WHERE event_id = $1::text::uuid",
        &[&given.to_string()],
    )
    .await
    .unwrap()
    .get::<_, String>(0)
    .parse()
    .unwrap()
}

/// A line on A with a standing given dose: (the line, the dose, the whole set).
async fn dosed(c: &mut Client, k: &Case) -> (Line, Uuid, Vec<Uuid>) {
    let l = line(c, &k.w, k.w.a).await;
    let g = given(c, &k.w, k.w.a, l.thread).await;
    let set = with(&l.all(), &[g]);
    (l, g, set)
}

// ---------------------------------------------------------------------------------------------
// A reconciled line
// ---------------------------------------------------------------------------------------------

db_test!(a_reconciled_line_is_refused_and_moves_once_separated, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let (x, y) = (line(&mut c, w, w.a).await, line(&mut c, w, w.a).await);
    reconcile(&mut c, w, w.a, x.thread, y.thread).await;
    let group = group_of(&c, x.thread).await;
    refused(
        submit(&c, &moving(&c, &k, &x.all(), 0, None).await).await,
        &reconciled("reattribution", x.thread, group, ""),
    );
    separate(&mut c, w, w.a, x.thread, y.thread).await;
    ok(
        &c,
        &moving(&c, &k, &x.all(), 0, None).await,
        "the separated line's move",
    )
    .await;
    assert_eq!(listed_threads(&c, w.b).await, vec![x.thread]);
});

// A group whose threads are ALL threads of the moved line (a restore reconciled with the line it
// replaced) moves whole with it: it is not "another line", so nothing is refused.
db_test!(a_group_within_the_line_moves_with_it, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let r = restored(&mut c, w, w.a).await;
    reconcile(&mut c, w, w.a, r.original.thread, r.restore_thread).await;
    ok(
        &c,
        &moving(&c, &k, &r.all(), 0, None).await,
        "the line's move",
    )
    .await;
    let mut both = vec![r.original.thread, r.restore_thread];
    both.sort();
    assert_eq!(listed_threads(&c, w.b).await, both);
});

// Review Focus 3: the line is reconciled while its move waits. The countersign door runs the move
// door's test again; a withdraw is still admitted.
db_test!(
    a_line_reconciled_while_its_move_waits_is_not_countersigned,
    |c| {
        let k = case(&mut c).await;
        let w = &k.w;
        let rita = holder(&c, "rita", "senior-clinician").await;
        let (x, y) = (line(&mut c, w, w.a).await, line(&mut c, w, w.a).await);
        let m = moving(&c, &k, &x.all(), 1, None).await;
        ok(&c, &m, "the pending move").await;
        reconcile(&mut c, w, w.a, x.thread, y.thread).await;
        let group = group_of(&c, x.thread).await;
        let cs = follow(&c, FollowUp::Countersign, &m, &k, &rita.sk, &rita.kid).await;
        refused(
            submit(&c, &cs).await,
            &reconciled("reattribution countersign", x.thread, group, AS_IT_STANDS),
        );
        let wd = follow(&c, FollowUp::Withdraw, &m, &k, &w.human_sk, &w.human_kid).await;
        ok(&c, &wd, "the mover's withdraw").await;
    }
);

// A peer's move is admitted as stated: the line reads on B, and db/033's cross-patient view
// flags the group now spread over two charts.
db_test!(
    a_peers_move_of_a_reconciled_line_is_admitted_and_flagged,
    |c| {
        let k = case(&mut c).await;
        let w = &k.w;
        let (x, y) = (line(&mut c, w, w.a).await, line(&mut c, w, w.a).await);
        reconcile(&mut c, w, w.a, x.thread, y.thread).await;
        let group = group_of(&c, x.thread).await;
        admit(&c, &peer_move_of(&c, &k, w.a, w.b, 0, &x.all()).await).await;
        assert_eq!(listed_threads(&c, w.b).await, vec![x.thread]);
        let flagged: i64 = c
        .query_one(
            "SELECT count(*) FROM medication_group_cross_patient WHERE group_id = $1::text::uuid",
            &[&group.to_string()],
        )
        .await
        .unwrap()
        .get(0);
        assert_eq!(
            flagged, 1,
            "the group spread over two charts is not flagged"
        );
    }
);

// ---------------------------------------------------------------------------------------------
// A given dose
// ---------------------------------------------------------------------------------------------

db_test!(a_line_with_a_given_dose_needs_a_second_person, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let (_, g, set) = dosed(&mut c, &k).await;
    let needs = needs_of_set(&c, &k, w.a, w.b, "misfiled", &set).await;
    let reason = format!("event {g} records a dose as given");
    assert_eq!(needs["needs"], 1, "{needs}");
    assert_eq!(needs["reasons"], json!([reason]));
    refused(
        submit(
            &c,
            &moving(&c, &k, &set, 0, Some(DoseReceivedBy::Destination)).await,
        )
        .await,
        &format!("this move needs a countersignature (needs 1), but states needs 0: {reason}"),
    );
});

db_test!(a_given_dose_without_the_statement_is_refused, |c| {
    let k = case(&mut c).await;
    let (_, g, set) = dosed(&mut c, &k).await;
    refused(
        submit(&c, &moving(&c, &k, &set, 1, None).await).await,
        &no_statement(g),
    );
    // An explicit JSON null states nothing either.
    let mut body = body_of(&c, &k, &set, 1, None, "test-node").await;
    body.payload["dose_received_by"] = Value::Null;
    let null = wire(&body, &k.w.human_sk, &k.w.human_kid);
    refused(submit(&c, &null).await, &no_statement(g));
});

db_test!(source_and_unknown_are_refused_with_the_remedy, |c| {
    let k = case(&mut c).await;
    let (_, g, set) = dosed(&mut c, &k).await;
    let source = moving(&c, &k, &set, 1, Some(DoseReceivedBy::Source)).await;
    refused(submit(&c, &source).await, &stays_source(g));
    let unknown = moving(&c, &k, &set, 1, Some(DoseReceivedBy::Unknown)).await;
    refused(submit(&c, &unknown).await, &stays_unknown(g));
});

db_test!(destination_moves_once_countersigned, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let (l, g, set) = dosed(&mut c, &k).await;
    let m = moving(&c, &k, &set, 1, Some(DoseReceivedBy::Destination)).await;
    ok(&c, &m, "the pending move").await;
    assert_eq!(
        listed_threads(&c, w.a).await,
        vec![l.thread],
        "it moved before the countersign"
    );
    let cs = follow(&c, FollowUp::Countersign, &m, &k, &rita.sk, &rita.kid).await;
    ok(&c, &cs, "the holder's countersign").await;
    assert_eq!(listed_threads(&c, w.b).await, vec![l.thread]);
    assert!(listed_threads(&c, w.a).await.is_empty(), "A lists the line");
    assert_eq!(given_on(&c, g).await, w.b, "the given dose reads under B");
});

// Review Focus 2: a dose struck as entered in error was never given, so nothing asks who
// received it, and the line is the mover's own to move alone.
db_test!(a_struck_given_dose_does_not_ask, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let (l, g, set) = dosed(&mut c, &k).await;
    let s = strike(&mut c, w, w.a, l.thread, g).await;
    let set = with(&set, &[s]);
    let needs = needs_of_set(&c, &k, w.a, w.b, "misfiled", &set).await;
    assert_eq!(needs["needs"], 0, "{needs}");
    ok(&c, &moving(&c, &k, &set, 0, None).await, "the move").await;
    assert_eq!(listed_threads(&c, w.b).await, vec![l.thread]);
});

// Two given doses on one line, one struck: the strike un-stands only the dose it names
// (db/096 section 4 joins the strike on its `target`), so the other still asks who received it.
db_test!(a_strike_un_stands_only_the_dose_it_names, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let (l, unstruck, set) = dosed(&mut c, &k).await;
    let struck = given(&mut c, w, w.a, l.thread).await;
    let s = strike(&mut c, w, w.a, l.thread, struck).await;
    let set = with(&set, &[struck, s]);
    let needs = needs_of_set(&c, &k, w.a, w.b, "misfiled", &set).await;
    assert_eq!(needs["needs"], 1, "{needs}");
    let reason = format!("event {unstruck} records a dose as given");
    assert_eq!(
        needs["reasons"],
        json!([reason]),
        "only the unstruck dose is a reason"
    );
    refused(
        submit(&c, &moving(&c, &k, &set, 1, None).await).await,
        &no_statement(unstruck),
    );
});

// Rules 4-6 reach the countersign door only through a PEER's pending move (admitted as stated):
// the local door would have refused it. A holder's countersign is refused; a withdraw is not.
db_test!(
    a_peers_move_of_a_given_dose_that_does_not_say_who_received_it_is_not_countersigned_here,
    |c| {
        let k = case(&mut c).await;
        let w = &k.w;
        let rita = holder(&c, "rita", "senior-clinician").await;
        let (_, g, set) = dosed(&mut c, &k).await;
        let m = peer_move_of(&c, &k, w.a, w.b, 1, &set).await;
        admit(&c, &m).await;
        let cs = follow(&c, FollowUp::Countersign, &m, &k, &rita.sk, &rita.kid).await;
        refused(
            submit(&c, &cs).await,
            &format!("reattribution countersign: event {g} records a dose as given; the move must state who received it (dose_received_by){AS_IT_STANDS}"),
        );
        let wd = follow(&c, FollowUp::Withdraw, &m, &k, &rita.sk, &rita.kid).await;
        ok(&c, &wd, "the holder's withdraw").await;
    }
);

db_test!(a_word_outside_the_three_is_refused, |c| {
    let k = case(&mut c).await;
    let l = line(&mut c, &k.w, k.w.a).await;
    let set = l.all();
    refused(
        submit(&c, &raw(&c, &k, &set, json!("maybe"), "test-node").await).await,
        WORDS,
    );
    // A JSON number is "present, not null, not one of the three words": the same refusal.
    refused(
        submit(&c, &raw(&c, &k, &set, json!(1), "test-node").await).await,
        WORDS,
    );
    // The remote door does not look at the key at all (a generation 91-95 node admits any
    // value, ADR-0056): a peer's number and a peer's fourth word are both admitted as stated.
    let number = raw(&c, &k, &set, json!(1), "peer").await;
    try_admit(&c, &number)
        .await
        .unwrap_or_else(|e| panic!("the peer's number is admitted: {}", common::db_msg(&e)));
    assert_eq!(
        listed_threads(&c, k.w.b).await,
        vec![l.thread],
        "the peer's move took effect"
    );
    admit(&c, &raw(&c, &k, &set, json!("maybe"), "peer").await).await;
    assert_eq!(
        listed_threads(&c, k.w.b).await,
        vec![l.thread],
        "the peer's move took effect"
    );
});

// A statement about who received a dose that no event records as given is a statement about
// nothing: this node's door refuses it, so no tray shows a countersigner a dose that does not
// exist. A peer's such move is admitted as stated, and not countersigned here.
db_test!(the_key_is_refused_when_no_dose_was_given, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let rita = holder(&c, "rita", "senior-clinician").await;
    let no_dose = format!("reattribution: {STATES_NO_DOSE}");
    // A line with no given dose, through the real builder and `submit_move`.
    let l = line(&mut c, w, w.a).await;
    let ids: Vec<String> = l.all().iter().map(Uuid::to_string).collect();
    let mut m = note_move(l.statement, w.b);
    m.dose_received_by = Some(DoseReceivedBy::Source);
    let tx = c.transaction().await.unwrap();
    let got = submit_move(&tx, &w.mover(), "test-node", w.a, w.b, &m, &ids).await;
    tx.rollback().await.unwrap();
    refused(got.map(|_| ()).map_err(|e| format!("{e:#}")), &no_dose);
    // A line whose only given dose was struck.
    let (d, g, set) = dosed(&mut c, &k).await;
    let set = with(&set, &[strike(&mut c, w, w.a, d.thread, g).await]);
    let dest = Some(DoseReceivedBy::Destination);
    refused(
        submit(&c, &moving(&c, &k, &set, 0, dest).await).await,
        &no_dose,
    );
    // A note.
    let needs = needs_of_set(&c, &k, w.a, w.b, "misfiled", &k.set).await["needs"]
        .as_u64()
        .unwrap() as u8;
    refused(
        submit(&c, &moving(&c, &k, &k.set, needs, dest).await).await,
        &no_dose,
    );
    // A peer's note move carrying it waits as stated; the countersign here is refused, the
    // withdraw is not.
    let body = body_of(&c, &k, &k.set, 1, dest, "peer").await;
    let peer = wire(&body, &w.human_sk, &w.human_kid);
    try_admit(&c, &peer)
        .await
        .expect("the peer's move is admitted");
    let cs = follow(&c, FollowUp::Countersign, &peer, &k, &rita.sk, &rita.kid).await;
    refused(
        submit(&c, &cs).await,
        &format!("reattribution countersign: {STATES_NO_DOSE}{AS_IT_STANDS}"),
    );
    let wd = follow(&c, FollowUp::Withdraw, &peer, &k, &rita.sk, &rita.kid).await;
    ok(&c, &wd, "the holder's withdraw").await;
});

// A dose given while the move waits is a new event of the line: the countersign door's
// left-out check (db/094 check (4)) catches it before the given-dose rule is asked.
db_test!(
    a_dose_given_while_the_move_waits_is_caught_as_left_out,
    |c| {
        let k = case(&mut c).await;
        let w = &k.w;
        let rita = holder(&c, "rita", "senior-clinician").await;
        let l = line(&mut c, w, w.a).await;
        let m = moving(&c, &k, &l.all(), 1, None).await;
        ok(&c, &m, "the pending move").await;
        let g = given(&mut c, w, w.a, l.thread).await;
        let cs = follow(&c, FollowUp::Countersign, &m, &k, &rita.sk, &rita.kid).await;
        refused(
            submit(&c, &cs).await,
            &format!("leaves out event {g}, which belongs to the same statement now"),
        );
    }
);
