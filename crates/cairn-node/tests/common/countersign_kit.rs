//! The reattribution slice-3 suites' fixture (#1219; ADR-0118/0119): a note compound on chart A,
//! a countersigner who is a different actor from the mover, and a peer's move and follow-ups
//! signed and attested for the REMOTE door (this node's own door takes neither a `needs` 1 move
//! nor a follow-up until later tasks build it). Plus the readers the suites compare with: the
//! note tables as sorted multisets, what a chart lists, and the convergence check.
//!
//! Include it with `#[path = "common/countersign_kit.rs"] mod countersign_kit;`. The including
//! binary must ALSO declare `mod common;`, `#[path = "common/note_vouch_kit.rs"] mod
//! note_vouch_kit;` and `#[path = "common/reattribution_kit.rs"] mod reattribution_kit;`. Kept
//! out of `common/mod.rs` so its helpers do not join `identity_scaffolding_shared.rs`'s derived
//! list (the reattribution_kit precedent).
#![allow(dead_code)] // each including suite uses a different subset

use crate::common::{db_msg, enroll_human_with_role};
use crate::reattribution_kit::{compound, note_move, world, World};
use cairn_event::reattribution_followup::{
    reattribution_followup_body, render_followup_twin, FollowUp, ReattributionFollowUp,
};
use cairn_event::{sign, sign_attestation, ClockGrade, EventBody, SigningKey};
use cairn_node::db;
use cairn_node::note::read::list_patient_notes;
use cairn_node::reattribution::reattribution_body;
use tokio_postgres::{Client, GenericClient};
use uuid::Uuid;

pub const NOTES: [&str; 1] = ["clinical.note"];

// ---------------------------------------------------------------------------------------------
// Fixture: a note compound on A, a countersigner, and signed events for the remote door
// ---------------------------------------------------------------------------------------------

/// The world, the note's parts, and a second human (a different actor from the mover).
pub struct Case {
    pub w: World,
    pub root: Uuid,
    /// The parts a chart lists (the root and its addendum), sorted.
    pub parts: Vec<Uuid>,
    /// The note's whole statement (with the vouch), sorted: what a move names.
    pub set: Vec<Uuid>,
    pub cs_sk: SigningKey,
    pub cs_kid: String,
}

pub async fn case(c: &mut Client) -> Case {
    let w = world(c).await;
    c.batch_execute(
        "DO $$ BEGIN IF to_regclass('public.reattribution_countersign') IS NOT NULL THEN \
           TRUNCATE reattribution_countersign, reattribution_withdrawal; END IF; END $$",
    )
    .await
    .unwrap();
    let (root, vouch, addendum) = compound(c, &w, w.a).await;
    let (cs_sk, cs_kid) = enroll_human_with_role(c, "senior-clinician").await;
    let mut parts = vec![root, addendum];
    parts.sort();
    let mut set = vec![root, vouch, addendum];
    set.sort();
    Case {
        w,
        root,
        parts,
        set,
        cs_sk,
        cs_kid,
    }
}

/// A signed event and what the remote door needs to admit it.
pub struct Wire {
    pub id: Uuid,
    pub address: String,
    pub signed: Vec<u8>,
    pub token: Vec<u8>,
    pub vk: Vec<u8>,
}

/// Sign `body` as `kid` and attest it as the same human (a suppressing type's door demands it).
pub fn wire(body: &EventBody, sk: &SigningKey, kid: &str) -> Wire {
    let s = sign(body, sk).unwrap();
    Wire {
        id: body.event_id.parse().unwrap(),
        address: hex::encode(&s.content_address),
        token: sign_attestation(&s.content_address, kid, "attested", sk).unwrap(),
        signed: s.signed_bytes,
        vk: sk.verifying_key().to_bytes().to_vec(),
    }
}

/// Admit `e` through the remote door, as a peer's event arrives (on a client or inside an open
/// transaction).
pub async fn admit(c: &(impl GenericClient + Sync), e: &Wire) {
    try_admit(c, e)
        .await
        .unwrap_or_else(|err| panic!("admitted at the remote door: {}", db_msg(&err)));
}

/// [`admit`], returning the refusal instead (a race test asserts its SQLSTATE).
pub async fn try_admit(
    c: &(impl GenericClient + Sync),
    e: &Wire,
) -> Result<(), tokio_postgres::Error> {
    c.execute(
        "SELECT apply_remote_event($1, $2, $3, NULL)",
        &[&e.signed, &e.token, &e.vk],
    )
    .await
    .map(|_| ())
}

/// A peer's move of the whole note from `from` to `to`, by the mover, stating `needs`.
pub async fn peer_move(c: &Client, k: &Case, from: Uuid, to: Uuid, needs: u8) -> Wire {
    peer_move_of(c, k, from, to, needs, &k.set).await
}

/// [`peer_move`] naming only `events` (a peer's move is admitted as stated, any subset).
pub async fn peer_move_of(
    c: &Client,
    k: &Case,
    from: Uuid,
    to: Uuid,
    needs: u8,
    events: &[Uuid],
) -> Wire {
    let events: Vec<String> = events.iter().map(Uuid::to_string).collect();
    let hlc = db::next_hlc(c, "peer").await.unwrap();
    let mut body = reattribution_body(
        Uuid::now_v7(),
        from,
        &note_move(k.root, to),
        &events,
        0,
        &k.w.human_kid,
        hlc,
    )
    .unwrap();
    body.payload["needs"] = needs.into();
    wire(&body, &k.w.human_sk, &k.w.human_kid)
}

/// The body of follow-up `f`, signed by `kid` and filed under `from`, as the wire fixes it.
pub async fn followup_body(
    c: &Client,
    f: &ReattributionFollowUp<'_>,
    from: Uuid,
    kid: &str,
) -> EventBody {
    EventBody {
        event_id: Uuid::now_v7().to_string(),
        patient_id: from.to_string(),
        event_type: f.kind.event_type().into(),
        schema_version: format!("{}/1", f.kind.event_type()),
        hlc: db::next_hlc(c, "peer").await.unwrap(),
        t_effective: None,
        signer_key_id: kid.into(),
        contributors: serde_json::json!([
            {"actor_id": kid, "role": "attested", "responsibility": {"held_by": kid}}
        ]),
        plaintext_twin: Some(render_followup_twin(f)),
        payload: reattribution_followup_body(f).unwrap(),
        attachments: vec![],
        clock_grade: ClockGrade::SelfAsserted,
        safety: None,
    }
}

/// A follow-up of kind `kind` to `m` naming `address`, signed by `sk`/`kid`, filed under `from`.
pub async fn followup_as(
    c: &Client,
    kind: FollowUp,
    m: &Wire,
    address: &str,
    from: Uuid,
    sk: &SigningKey,
    kid: &str,
) -> Wire {
    let id = m.id.to_string();
    let f = ReattributionFollowUp {
        kind,
        reattribution: &id,
        reattribution_address: address,
    };
    wire(&followup_body(c, &f, from, kid).await, sk, kid)
}

/// A countersign of `m` naming `address`, signed by `sk`/`kid`, filed under `from`.
pub async fn countersign_as(
    c: &Client,
    m: &Wire,
    address: &str,
    from: Uuid,
    sk: &SigningKey,
    kid: &str,
) -> Wire {
    followup_as(c, FollowUp::Countersign, m, address, from, sk, kid).await
}

/// The mover's withdraw of `m`, naming it correctly, filed under `from` (the move's `from`).
pub async fn withdraw(c: &Client, k: &Case, m: &Wire, from: Uuid) -> Wire {
    followup_as(
        c,
        FollowUp::Withdraw,
        m,
        &m.address,
        from,
        &k.w.human_sk,
        &k.w.human_kid,
    )
    .await
}

/// The countersigner's countersign of `m`, naming it correctly.
pub async fn countersign(c: &Client, k: &Case, m: &Wire) -> Wire {
    countersign_as(c, m, &m.address, k.w.a, &k.cs_sk, &k.cs_kid).await
}

/// A fresh key on the actor `kid` belongs to (a re-key keeps the actor, db/004).
pub async fn rotate(c: &Client, kid: &str) -> (SigningKey, String) {
    let aid: Vec<u8> = c
        .query_one(
            "SELECT actor_id FROM actor_event WHERE signing_key_id = $1 AND op = 'enroll'",
            &[&kid],
        )
        .await
        .unwrap()
        .get(0);
    let (sk, new_kid) = cairn_event::generate_key().unwrap();
    c.execute(
        "SELECT cairn_actor_append($1, 'rotate-key', $2, NULL, NULL)",
        &[&aid, &new_kid],
    )
    .await
    .unwrap();
    (sk, new_kid)
}

// ---------------------------------------------------------------------------------------------
// Reading the result
// ---------------------------------------------------------------------------------------------

/// Every note table, each as a sorted multiset of its rows, the volatile-default columns left
/// out (`reattribution_notes.rs`'s helper, kept per suite as the others do).
pub async fn snapshot(c: &Client) -> Vec<(String, String)> {
    let prefixes: Vec<String> = NOTES.iter().map(|p| p.to_string()).collect();
    let tables: Vec<String> = c
        .query(
            "SELECT DISTINCT x FROM cairn_projection_apply a, unnest(a.projection_tables) x \
              WHERE a.event_type LIKE ANY (SELECT p || '%' FROM unnest($1::text[]) p) ORDER BY x",
            &[&prefixes],
        )
        .await
        .unwrap()
        .iter()
        .map(|r| r.get(0))
        .collect();
    assert!(
        !tables.is_empty(),
        "no projection table is fed by {prefixes:?}"
    );
    let mut out = Vec::new();
    for t in tables {
        let rows = table_rows(c, &t).await;
        out.push((t, rows));
    }
    out
}

/// One table as a sorted multiset of its rows, the volatile-default columns left out.
pub async fn table_rows(c: &Client, t: &str) -> String {
    c.query_one(
        &format!(
            "SELECT coalesce(jsonb_agg(x ORDER BY x::text), '[]')::text FROM ( \
               SELECT to_jsonb(t) - (SELECT coalesce(array_agg(column_name::text), '{{}}') \
                   FROM information_schema.columns \
                  WHERE table_schema = 'public' AND table_name = '{t}' \
                    AND (is_identity = 'YES' OR column_default ~* \
                        '(nextval|now\\(\\)|clock_timestamp|gen_random_uuid|current_timestamp)')) \
                 AS x FROM {t} t) s"
        ),
        &[],
    )
    .await
    .unwrap_or_else(|e| panic!("snapshot of {t}: {}", db_msg(&e)))
    .get(0)
}

/// The note tables plus the reattribution overlay and the follow-ups' rows: what a rebuild
/// must reproduce after a move took effect (or was withdrawn).
pub async fn converged_state(c: &Client) -> Vec<(String, String)> {
    let mut s = snapshot(c).await;
    for t in ["event_reattribution"].iter().chain(FOLLOWUPS.iter()) {
        s.push((t.to_string(), table_rows(c, t).await));
    }
    s
}

/// The follow-up tables: two event sets that differ only in their follow-ups differ here by
/// construction, so [`moved`] leaves them out to compare where the notes read.
pub const FOLLOWUPS: [&str; 2] = ["reattribution_countersign", "reattribution_withdrawal"];

/// `state` without the follow-up tables: the note tables and the overlay.
pub fn moved(state: &[(String, String)]) -> Vec<(String, String)> {
    without(state, &FOLLOWUPS)
}

/// `state`'s note tables alone: for two different moves of one note, whose overlay rows differ
/// in `by_event` by construction.
pub fn notes_of(state: &[(String, String)]) -> Vec<(String, String)> {
    without(&moved(state), &["event_reattribution"])
}

fn without(state: &[(String, String)], tables: &[&str]) -> Vec<(String, String)> {
    state
        .iter()
        .filter(|(t, _)| !tables.contains(&t.as_str()))
        .cloned()
        .collect()
}

/// Assert two snapshots equal, naming the first table that differs.
pub fn assert_same(got: &[(String, String)], want: &[(String, String)], what: &str) {
    assert_eq!(got.len(), want.len(), "{what}: a different set of tables");
    for ((t, g), (_, w)) in got.iter().zip(want) {
        assert_eq!(g, w, "{what}: {t} differs");
    }
}

pub async fn reproject(c: &Client, prefix: &str, rebuild: bool) {
    c.execute(
        "SELECT cairn_reproject($1, $2, 'test')",
        &[&prefix, &rebuild],
    )
    .await
    .unwrap_or_else(|e| panic!("reproject {prefix:?} rebuild={rebuild}: {}", db_msg(&e)));
}

/// The baseline: the note prefix rebuilt first (rows an earlier suite left can outlive events).
pub async fn settle(c: &Client) -> Vec<(String, String)> {
    reproject(c, "clinical.note", true).await;
    snapshot(c).await
}

/// Ids of the notes a chart lists, sorted.
pub async fn listed(c: &Client, chart: Uuid) -> Vec<Uuid> {
    let mut v: Vec<Uuid> = list_patient_notes(c, chart)
        .await
        .unwrap()
        .notes
        .iter()
        .map(|n| n.event_id)
        .collect();
    v.sort();
    v
}

/// After a move took effect (or was undone): a heal, a per-event heal of the moved parts, a rebuild of the
/// reattribution prefix (every type, collation's order) and a full rebuild all leave the note
/// tables, the overlay and the follow-ups' rows as they are.
pub async fn assert_converged(c: &Client, k: &Case, what: &str) {
    let after = converged_state(c).await;
    reproject(c, "", false).await;
    assert_same(&converged_state(c).await, &after, &format!("{what}, heal"));
    let ids: Vec<String> = k.set.iter().map(Uuid::to_string).collect();
    for t in ["clinical_note", "clinical_note_attestation"] {
        c.execute(
            &format!("DELETE FROM {t} WHERE event_id = ANY($1::text[]::uuid[])"),
            &[&ids],
        )
        .await
        .unwrap();
    }
    c.execute(
        "SELECT cairn_projection_dispatch_heal_safe(el) FROM event_log el \
          WHERE el.event_id = ANY($1::text[]::uuid[])",
        &[&ids],
    )
    .await
    .unwrap_or_else(|e| panic!("per-event heal: {}", db_msg(&e)));
    assert_same(
        &converged_state(c).await,
        &after,
        &format!("{what}, per-event heal"),
    );
    reproject(c, "identity.reattribute", true).await;
    assert_same(
        &converged_state(c).await,
        &after,
        &format!("{what}, reattribution rebuild"),
    );
    reproject(c, "", true).await;
    assert_same(
        &converged_state(c).await,
        &after,
        &format!("{what}, full rebuild"),
    );
}

/// Apply `events` in order inside a transaction that is rolled back; return the
/// [`converged_state`] (note tables, overlay, follow-up rows) and what B lists as they stood
/// before the rollback.
pub async fn twin(c: &Client, k: &Case, events: &[&Wire]) -> (Vec<(String, String)>, Vec<Uuid>) {
    c.batch_execute("BEGIN").await.unwrap();
    for e in events {
        admit(c, e).await;
    }
    let out = (converged_state(c).await, listed(c, k.w.b).await);
    c.batch_execute("ROLLBACK").await.unwrap();
    out
}

pub async fn countersign_rows(c: &Client, move_id: Uuid) -> i64 {
    c.query_one(
        "SELECT count(*) FROM reattribution_countersign WHERE reattribution = $1::text::uuid",
        &[&move_id.to_string()],
    )
    .await
    .unwrap_or_else(|e| panic!("reading reattribution_countersign: {}", db_msg(&e)))
    .get(0)
}

pub async fn withdrawal_rows(c: &Client, move_id: Uuid) -> i64 {
    c.query_one(
        "SELECT count(*) FROM reattribution_withdrawal WHERE reattribution = $1::text::uuid",
        &[&move_id.to_string()],
    )
    .await
    .unwrap_or_else(|e| panic!("reading reattribution_withdrawal: {}", db_msg(&e)))
    .get(0)
}

/// How many overlay rows move `move_id` holds.
pub async fn overlay_rows(c: &Client, move_id: Uuid) -> i64 {
    c.query_one(
        "SELECT count(*) FROM event_reattribution WHERE by_event = $1::text::uuid",
        &[&move_id.to_string()],
    )
    .await
    .unwrap_or_else(|e| panic!("reading event_reattribution: {}", db_msg(&e)))
    .get(0)
}

/// Mark `id` as admitted uninterpreted (db/020's marker) and rebuild, so the tables hold what a
/// node that deferred it would hold: nothing from it.
pub async fn defer(c: &Client, id: Uuid, event_type: &str) {
    c.execute(
        "INSERT INTO event_deferred (event_id, event_type) VALUES ($1::text::uuid, $2)",
        &[&id.to_string(), &event_type],
    )
    .await
    .unwrap();
    reproject(c, "", true).await;
}

/// Promote every deferred event through db/043 (gate 4 runs its heal-safe appliers while its
/// marker is still present), as cairn-sync's pass does: no heal follows.
pub async fn promote(c: &Client) {
    let n = c
        .query("SELECT * FROM cairn_readjudicate_deferred()", &[])
        .await
        .unwrap_or_else(|e| panic!("re-adjudication: {}", db_msg(&e)))
        .len();
    assert_eq!(n, 1, "one type promoted");
}
