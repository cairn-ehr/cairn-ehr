//! A note someone is still adding to is not moved (#1219; slice 5a, W15; db/070).
//!
//! An addendum is typed into a DRAFT (db/065 `note_draft`, its header naming the note it adds to,
//! db/070) and becomes an event only when it is signed. The draft keeps the chart it was begun on.
//! If the note moved to another chart while the draft was open, the draft could never be signed
//! (the floor refuses an addendum to a note on another chart, db/064 rule 6) and the clinician's
//! unsigned words would be stranded. They must not simply follow the note either: the person
//! writing may believe they are writing about the patient whose chart they have open.
//!
//! So this node's doors refuse to move a statement while an open draft adds to any part of it, at
//! filing AND at countersign: one rule, two sentences, the move door's
//! (`cairn_reattribution_open_addition_refusal`) and the countersign door's
//! (`cairn_reattribution_open_addition_countersign_refusal`, #1294). A withdraw is never refused
//! by it, and a peer's move is admitted as stated (ADR-0118 decision
//! 9): that one can still strand a draft here, and a test pins it so.
//!
//! The race (a draft begun while a move is being filed) is `reattribution_open_addition_race.rs`'s.
//!
//! Real Postgres, gated on `$CAIRN_TEST_PG` (a skipped run prints `skipped:`), serialized via
//! `db::test_serial_guard`.

mod common;
#[path = "common/countersign_kit.rs"]
mod countersign_kit;
#[path = "common/note_vouch_kit.rs"]
mod note_vouch_kit;
#[path = "common/reattribution_kit.rs"]
mod reattribution_kit;
#[macro_use]
#[path = "common/countersign_door_kit.rs"]
mod countersign_door_kit;

use cairn_event::reattribution_followup::FollowUp;
use cairn_node::db;
use cairn_node::node_key::NodeKey;
use cairn_node::note::discard::{discard_draft, DiscardOutcome};
use cairn_node::note::draft::{save_part, SaveOutcome};
use cairn_node::note::sign::{sign_note, SignNoteInput};
use countersign_door_kit::{by_mover, follow, holder, ok, submit};
use countersign_kit::{admit, case, listed, peer_move};
use note_vouch_kit::ORIGIN;
use reattribution_kit::{compound, mv, signed, world, World};
use tokio_postgres::Client;
use uuid::Uuid;

/// The move door's refusal, verbatim (the plan's fixed sentence).
const STILL_ADDING: &str = "reattribution: someone is still adding to this note; it can be moved once that addition is signed or discarded";
/// The countersign door's: its own sentence (db/070), true of the WAITING move (#1294): the move
/// door's "it can be moved once..." would be false there, and no "cannot be countersigned" tail.
const STILL_ADDING_AT_COUNTERSIGN: &str = "reattribution countersign: someone is still adding to this note; once that addition is signed the move must be withdrawn and filed again, and once it is discarded it can be countersigned";

/// The draft `draft` the author is typing on `chart`, adding to `target`.
fn adding<'a>(draft: Uuid, chart: Uuid, target: Uuid) -> SignNoteInput<'a> {
    SignNoteInput {
        draft,
        patient: chart,
        terminal: "ward-3-pc",
        writer: Some("notewriter"),
        narrative: "and the family has been told",
        stated: None,
        node_origin: ORIGIN,
        addendum_to: Some(target),
        also_vouches: &[],
    }
}

/// Begin an addendum to `target` on `chart`, as the window's autosave does: an open draft.
async fn begin(c: &Client, chart: Uuid, target: Uuid) -> Uuid {
    let draft = Uuid::now_v7();
    let i = adding(draft, chart, target);
    let saved = save_part(
        c,
        i.draft,
        i.patient,
        i.terminal,
        i.writer,
        i.narrative,
        i.stated,
        i.addendum_to,
    )
    .await
    .unwrap();
    assert_eq!(saved, SaveOutcome::Saved, "the addendum draft is saved");
    draft
}

/// Whether draft `draft` is still open (its header row exists: a sign or discard deletes it).
async fn open(c: &Client, draft: Uuid) -> bool {
    c.query_one(
        "SELECT EXISTS (SELECT 1 FROM note_draft WHERE draft_id = $1::text::uuid)",
        &[&draft.to_string()],
    )
    .await
    .unwrap()
    .get(0)
}

/// The move door's refusal must be exactly the fixed sentence (the error chain ends with it).
fn refused_still_adding(got: Result<impl std::fmt::Debug, String>) {
    match got {
        Ok(v) => panic!("moved ({v:?}); wanted {STILL_ADDING:?}"),
        Err(e) => assert!(
            e.ends_with(STILL_ADDING),
            "refusal {e:?} is not {STILL_ADDING:?}"
        ),
    }
}

/// Sign draft `draft` (adding to `target` on `chart`) as the author. Its first event, or the
/// refusal in words.
async fn sign(
    c: &mut Client,
    w: &World,
    draft: Uuid,
    chart: Uuid,
    target: Uuid,
) -> Result<Uuid, String> {
    match sign_note(
        c,
        NodeKey::Full(&w.node_sk),
        &adding(draft, chart, target),
        &w.author(),
    )
    .await
    {
        Ok(Ok(done)) => Ok(done.event_id),
        Ok(Err(refusal)) => Err(format!("{refusal:?}")),
        Err(e) => Err(format!("{e:#}")),
    }
}

db_test!(a_note_with_an_open_addition_is_refused, |c| {
    let w = world(&c).await;
    let (root, _, _) = compound(&mut c, &w, w.a).await;
    let draft = begin(&c, w.a, root).await;
    refused_still_adding(mv(&mut c, &w, root, w.b).await);
    // Discarded, the addition is gone (with a signed record of what it said, on A): the note moves.
    let discarded = discard_draft(
        &mut c,
        NodeKey::Full(&w.node_sk),
        &adding(draft, w.a, root),
        &w.author(),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(
        matches!(discarded, DiscardOutcome::Recorded(_)),
        "the discard is recorded: {discarded:?}"
    );
    mv(&mut c, &w, root, w.b)
        .await
        .expect("the note moves once the addition is discarded");
});

db_test!(it_moves_once_the_addition_is_signed, |c| {
    let w = world(&c).await;
    let (root, _, _) = compound(&mut c, &w, w.a).await;
    let draft = begin(&c, w.a, root).await;
    refused_still_adding(mv(&mut c, &w, root, w.b).await);
    let added = sign(&mut c, &w, draft, w.a, root)
        .await
        .expect("the addition is signed");
    let moved = mv(&mut c, &w, root, w.b)
        .await
        .expect("the note moves once the addition is signed");
    assert!(
        moved.events.contains(&added),
        "the move left the signed addition behind: {:?}",
        moved.events
    );
});

// The window adds to the root, but the door takes any part of the note: an addition to a later
// part is an addition to the same statement.
db_test!(an_addition_to_any_part_counts, |c| {
    let w = world(&c).await;
    let (root, _, addendum) = compound(&mut c, &w, w.a).await;
    begin(&c, w.a, addendum).await;
    refused_still_adding(mv(&mut c, &w, root, w.b).await);
});

db_test!(a_draft_adding_to_another_note_does_not_block, |c| {
    let w = world(&c).await;
    let (root, _, _) = compound(&mut c, &w, w.a).await;
    let other = signed(&mut c, &w, w.a, None).await;
    let draft = begin(&c, w.a, other).await;
    mv(&mut c, &w, root, w.b)
        .await
        .expect("a draft adding to another note does not hold this one");
    assert!(open(&c, draft).await, "the other note's draft is untouched");
});

// The move door checked when the move was filed; a draft begun while it waits for its
// countersignature is caught when it would take effect. The mover (or a countersigner) can still
// withdraw it: a withdraw is never refused by this rule.
db_test!(
    an_addition_begun_while_the_move_waits_is_not_countersigned,
    |c| {
        let k = case(&mut c).await;
        let w = &k.w;
        let rita = holder(&c, "rita", "senior-clinician").await;
        let m = by_mover(&c, &k, 1).await;
        ok(&c, &m, "the pending move").await;
        begin(&c, w.a, k.root).await;
        let cs = follow(&c, FollowUp::Countersign, &m, &k, &rita.sk, &rita.kid).await;
        let got = submit(&c, &cs).await;
        assert!(
            got.as_ref()
                .is_err_and(|e| e.ends_with(STILL_ADDING_AT_COUNTERSIGN)),
            "wanted {STILL_ADDING_AT_COUNTERSIGN:?}, got {got:?}"
        );
        let wd = follow(&c, FollowUp::Withdraw, &m, &k, &w.human_sk, &w.human_kid).await;
        ok(&c, &wd, "the mover's withdraw").await;
    }
);

// The sentence's promise (#1294): discard the draft and the waiting move can be countersigned.
db_test!(
    a_discarded_addition_lets_the_waiting_move_be_countersigned,
    |c| {
        let k = case(&mut c).await;
        let w = &k.w;
        let rita = holder(&c, "rita", "senior-clinician").await;
        let m = by_mover(&c, &k, 1).await;
        ok(&c, &m, "the pending move").await;
        let draft = begin(&c, w.a, k.root).await;
        let cs = follow(&c, FollowUp::Countersign, &m, &k, &rita.sk, &rita.kid).await;
        assert!(submit(&c, &cs).await.is_err(), "refused while it is open");
        discard_draft(
            &mut c,
            NodeKey::Full(&w.node_sk),
            &adding(draft, w.a, k.root),
            &w.author(),
        )
        .await
        .unwrap()
        .unwrap();
        ok(&c, &cs, "the countersign once the addition is discarded").await;
        assert_eq!(listed(&c, w.b).await, k.parts, "the note reads under `to`");
    }
);

// NOT GUARANTEED, pinned on purpose: a peer's move is admitted as stated (ADR-0118 decision 9),
// so it can strand a draft open here. Do not "fix" this at the remote door: the peer signed the
// move without seeing this node's drafts, and refusing it would pen a valid event here forever
// while every other node shows the note moved (the fleet would disagree about which chart the
// note is on). The draft stays (its words are not lost); it just can no longer be signed on A.
db_test!(a_peers_move_is_admitted_and_strands_the_draft, |c| {
    let k = case(&mut c).await;
    let w = &k.w;
    let draft = begin(&c, w.a, k.root).await;
    admit(&c, &peer_move(&c, &k, w.a, w.b, 0).await).await;
    assert_eq!(
        listed(&c, w.b).await,
        k.parts,
        "the peer's move took effect"
    );
    let got = sign(&mut c, w, draft, w.a, k.root).await;
    assert!(
        got.as_ref()
            .is_err_and(|e| e.contains("an addendum-to target must be a note on this chart")),
        "the stranded draft was signed on A: {got:?}"
    );
    assert!(open(&c, draft).await, "the stranded draft's words are gone");
});
