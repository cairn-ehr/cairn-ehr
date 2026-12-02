//! The reattribution slice-4b suites' medication fixture (#1219; ADR-0118 decision 1): a
//! medication LINE (a thread's assertion, a dose change, a hold and its release, and a sign-off),
//! the same line replaced by a restore (a set-aside version beside it, a check of that version,
//! the line's stop and the restore line), a given dose and its strike, and a reconciliation or
//! separation of two lines. `cairn_statement_of` is read with `allergy_line_kit::statement_of`.
//!
//! Every event is signed by the world's human (`World::author`), who is also the mover, as
//! ADR-0053 authorship signs it: the orchestrators that take an `AuthorParams` are given
//! `w.author()`, the sign-off is signed by the same human (`AttestParams`), and the events no
//! orchestrator here signs with an author (the set-aside version, the restore's stop and line, a
//! given and its strike) go through [`authored`]: production's own authoring rewrite
//! (`sealed_submit::apply_author`) and seal (`seal_and_sign`), then the strict door. So no event
//! of a line is signed with the node's key.
//!
//! Every role of [`Line`] and [`Restored`] is built exactly as named; no door refused any of them
//! (a sign-off after a released hold, and a check of a version before it is restored, are both
//! admitted).
//!
//! The structs hold EVENT ids, except `thread` and `restore_thread` (a `medication_id`) and
//! `version` (a set-aside `version_id`).
//!
//! Include it with `#[path = "common/medication_line_kit.rs"] mod medication_line_kit;`. The
//! including binary must ALSO declare `mod common;`, `#[path = "common/reattribution_kit.rs"] mod
//! reattribution_kit;` (with `note_vouch_kit`), `medication_kit`, `given_kit`, `set_aside_kit` and
//! `med_restore_kit`. Kept out of `common/mod.rs` so its helpers do not join
//! `identity_scaffolding_shared.rs`'s derived list (the reattribution_kit precedent).
#![allow(dead_code)] // each including suite uses a different subset

use crate::common::db_msg;
use crate::medication_kit::{sample_input, until_reviewed};
use crate::reattribution_kit::World;
use cairn_event::EventBody;
use cairn_node::medication::sealed_submit::{apply_author, seal_and_sign};
use cairn_node::medication::version_settle::{check_version, VersionCheck};
use cairn_node::medication::{
    assert_medication_returning_event, attest_medication_thread, change_dose,
    reconcile_medications, release_medication_holds, separate_medications, withhold_medication,
    AttestParams, ChangeDoseInput, ReconcileInput,
};
use cairn_node::node_key::NodeKey;
use tokio_postgres::Client;
use uuid::Uuid;

const ORIGIN: &str = "test-node";

/// One medication line's events, by role.
pub struct Line {
    /// The thread (`medication_id`) every other event hangs off.
    pub thread: Uuid,
    /// The `clinical.medication.asserted` event that began the thread.
    pub statement: Uuid,
    pub dose_change: Uuid,
    /// A hold "until reviewed".
    pub hold: Uuid,
    /// The release of `hold`.
    pub release: Uuid,
    /// The human's sign-off (`clinical.medication-attestation.asserted`) of the whole thread.
    pub sign_off: Uuid,
}

impl Line {
    /// The five event ids, sorted: what `cairn_statement_of` returns for any of them.
    pub fn all(&self) -> Vec<Uuid> {
        let mut v = vec![
            self.statement,
            self.dose_change,
            self.hold,
            self.release,
            self.sign_off,
        ];
        v.sort();
        v
    }
}

/// A line replaced by a restore: the original, a version set aside beside it, a check of that
/// version, and the restore (the original's stop and a new thread naming the version).
pub struct Restored {
    pub original: Line,
    /// The set-aside `version_id` (not an event).
    pub version: Uuid,
    /// The `clinical.medication-set-aside.asserted` event.
    pub version_event: Uuid,
    /// The `clinical.medication-set-aside-checked.asserted` event of `version`.
    pub checked: Uuid,
    /// The original's stop, signed with the restore.
    pub stop: Uuid,
    /// The restore line's thread (`medication_id`).
    pub restore_thread: Uuid,
    /// The restore line's `clinical.medication.asserted` event (it carries `restores`).
    pub restore_event: Uuid,
}

impl Restored {
    /// Every event of the restore lineage, sorted.
    pub fn all(&self) -> Vec<Uuid> {
        let mut v = self.original.all();
        v.extend([
            self.version_event,
            self.checked,
            self.stop,
            self.restore_event,
        ]);
        v.sort();
        v
    }
}

/// Build a whole medication line on `chart` (see [`Line`] for the roles).
pub async fn line(c: &mut Client, w: &World, chart: Uuid) -> Line {
    let author = w.author();
    let asserted = assert_medication_returning_event(
        c,
        &w.node_sk,
        &w.node_kid,
        ORIGIN,
        chart,
        &sample_input(),
        Some(&author),
        None,
    )
    .await
    .expect("the line is asserted");
    let thread = asserted.value;
    let dose = ChangeDoseInput {
        dose_amount: Some("50"),
        dose_unit: Some("mg"),
        effective: None,
        effective_precision: None,
        info_source: "clinician-observed",
        reason: Some("rate control"),
    };
    let dose_change = change_dose(
        c,
        &w.node_sk,
        &w.node_kid,
        ORIGIN,
        chart,
        thread,
        &dose,
        Some(&author),
        None,
    )
    .await
    .expect("the dose change is signed");
    let node = || NodeKey::Full(&w.node_sk);
    let hold = withhold_medication(
        c,
        node(),
        &w.node_kid,
        ORIGIN,
        chart,
        thread,
        &until_reviewed("bradycardic"),
        Some(&author),
    )
    .await
    .expect("the hold is signed");
    let release = release_medication_holds(
        c,
        node(),
        &w.node_kid,
        ORIGIN,
        chart,
        thread,
        &[hold],
        None,
        Some(&author),
    )
    .await
    .expect("the release is signed");
    let attest = AttestParams {
        human_sk: &w.human_sk,
        human_kid: &w.human_kid,
        basis: None,
        note: None,
    };
    let sign_off = attest_medication_thread(c, &w.node_sk, ORIGIN, &attest, chart, thread)
        .await
        .expect("the sign-off is signed");
    Line {
        thread,
        statement: asserted.event_id,
        dose_change,
        hold,
        release,
        sign_off,
    }
}

/// Build a line on `chart` and replace it by a restore (see [`Restored`] for the roles).
pub async fn restored(c: &mut Client, w: &World, chart: Uuid) -> Restored {
    let original = line(c, w, chart).await;
    let (version, version_event, checked) = version_and_check(c, w, chart, original.thread).await;
    // The restore: the original's stop, then the new thread naming the version, in ONE
    // transaction (db/080's pairing is checked at COMMIT).
    let restore_thread = Uuid::now_v7();
    let stop = crate::med_restore_kit::stop_body(c, &w.node_kid, chart, original.thread).await;
    let line_body =
        crate::med_restore_kit::restore_body_on(c, &w.node_kid, chart, version, restore_thread)
            .await;
    let ids = authored(c, w, vec![stop, line_body]).await;
    Restored {
        original,
        version,
        version_event,
        checked,
        stop: ids[0],
        restore_thread,
        restore_event: ids[1],
    }
}

/// A version set aside beside `thread` on `chart`, and a check of it ("checked: not current").
/// Returns (version_id, the version event, the check event).
pub async fn version_and_check(
    c: &mut Client,
    w: &World,
    chart: Uuid,
    thread: Uuid,
) -> (Uuid, Uuid, Uuid) {
    let version = Uuid::now_v7();
    let body =
        crate::set_aside_kit::version_body(c, &w.node_kid, chart, version, thread, |_| {}).await;
    let version_event = authored(c, w, vec![body]).await[0];
    let check = VersionCheck {
        version_id: version,
        info_source: "external-record",
        source_note: None,
    };
    let checked = check_version(
        c,
        NodeKey::Full(&w.node_sk),
        &w.node_kid,
        ORIGIN,
        chart,
        &check,
        &w.author(),
    )
    .await
    .expect("the check is signed")
    .event_id;
    (version, version_event, checked)
}

/// An ordinary given dose of `thread` on `chart` (no stop completed); the given event's id.
pub async fn given(c: &mut Client, w: &World, chart: Uuid, thread: Uuid) -> Uuid {
    let body = crate::given_kit::given(c, &w.node_kid, chart, thread, None).await;
    authored(c, w, vec![body]).await[0]
}

/// "Entered in error" on the given dose `given` of `thread` (it voids no stop); the strike's id.
pub async fn strike(c: &mut Client, w: &World, chart: Uuid, thread: Uuid, given: Uuid) -> Uuid {
    let body = crate::given_kit::retraction(c, &w.node_kid, chart, thread, given, None).await;
    authored(c, w, vec![body]).await[0]
}

/// "Threads `x` and `y` are the same drug" on `chart`; the reconciliation event's id.
pub async fn reconcile(c: &mut Client, w: &World, chart: Uuid, x: Uuid, y: Uuid) -> Uuid {
    reconcile_medications(
        c,
        &w.node_sk,
        &w.node_kid,
        ORIGIN,
        chart,
        x,
        y,
        &pairing(),
        Some(&w.author()),
        None,
    )
    .await
    .expect("the reconciliation is signed")
}

/// "Threads `x` and `y` are two drugs after all" on `chart`; the separation event's id.
pub async fn separate(c: &mut Client, w: &World, chart: Uuid, x: Uuid, y: Uuid) -> Uuid {
    separate_medications(
        c,
        &w.node_sk,
        &w.node_kid,
        ORIGIN,
        chart,
        x,
        y,
        &pairing(),
        Some(&w.author()),
        None,
    )
    .await
    .expect("the separation is signed")
}

fn pairing() -> ReconcileInput<'static> {
    ReconcileInput {
        provenance: "clinician-judgment",
        reason: None,
    }
}

/// Every medication event this node can read whose `medication_id` is `thread`, sorted.
pub async fn event_ids_of_thread(c: &Client, thread: Uuid) -> Vec<Uuid> {
    c.query(
        "SELECT el.event_id::text FROM event_log el \
          WHERE el.event_type LIKE 'clinical.medication%' \
            AND cairn_clear_payload(el) ->> 'medication_id' = $1 ORDER BY el.event_id",
        &[&thread.to_string()],
    )
    .await
    .unwrap_or_else(|e| panic!("reading thread {thread}: {}", db_msg(&e)))
    .iter()
    .map(|r| r.get::<_, String>(0).parse().unwrap())
    .collect()
}

/// Sign `bodies` (each built device-shaped, as an orchestrator builds it) as the world's human,
/// with production's authoring rewrite and seal, and submit them through the strict door in ONE
/// transaction. Returns their event ids, in order.
pub async fn authored(c: &mut Client, w: &World, bodies: Vec<EventBody>) -> Vec<Uuid> {
    try_authored(c, w, bodies)
        .await
        .unwrap_or_else(|e| panic!("the authored events are admitted: {e}"))
}

/// [`authored`], returning the door's refusal instead (the transaction is rolled back).
pub async fn try_authored(
    c: &mut Client,
    w: &World,
    bodies: Vec<EventBody>,
) -> Result<Vec<Uuid>, String> {
    let author = w.author();
    let tx = c.transaction().await.unwrap();
    let mut ids = Vec::with_capacity(bodies.len());
    for body in bodies {
        ids.push(body.event_id.parse().unwrap());
        let (body, signer) = apply_author(body, Some(&author), NodeKey::Full(&w.node_sk)).unwrap();
        let (bytes, dek) = seal_and_sign(body, signer).unwrap();
        tx.execute(
            "SELECT submit_event($1, NULL, NULL, $2)",
            &[&bytes, &dek.as_bytes().as_slice()],
        )
        .await
        .map_err(|e| db_msg(&e))?;
    }
    tx.commit().await.map_err(|e| db_msg(&e))?;
    Ok(ids)
}
