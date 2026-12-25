//! Fixtures for the ADR-0076 decision-5 suites (an ATTESTED link assertion outranks an
//! UN-ATTESTED one): `link_precedence.rs` (the order itself) and `link_precedence_upgrade.rs`
//! (a node that meets the order late — an upgrade, or an event type it had no code for).
//! Moved out of `link_precedence.rs` (#706) so the two suites share one copy.
//! [`forget_link_type`] came from `link_veto_floor.rs`, which includes this kit for it.
//!
//! Include it with `#[path = "common/link_precedence_kit.rs"] mod link_precedence_kit;`; the
//! including binary must ALSO declare `mod common;`. Kept out of `common/mod.rs` so its
//! helpers do not join `identity_scaffolding_shared.rs`'s derived list (the
//! `convergence_kit.rs` precedent).
#![allow(dead_code)] // each including suite uses a different subset

use crate::common::{
    apply_remote_attested, apply_remote_raw, link_assertion_event, register_pair, submit_attested,
};
use cairn_event::{generate_key, sign, EventBody, SigningKey};
use cairn_node::chart_link::LinkVerb;
use tokio_postgres::Client;
use uuid::Uuid;

/// Empty every identity projection these suites read, then enroll one agent (the machine
/// writer) and one human (the reviewer). Returns (agent_sk, agent_kid, human_sk, human_kid).
pub async fn setup(c: &Client) -> (SigningKey, String, SigningKey, String) {
    c.batch_execute(
        "TRUNCATE event_log, actor_event, patient_chart, patient_identifier, \
         patient_demographic, patient_link, person_member, identity_projection_flag CASCADE",
    )
    .await
    .unwrap();
    c.batch_execute(
        "DO $$ BEGIN \
           IF to_regclass('public.chart_dispute') IS NOT NULL THEN TRUNCATE chart_dispute; END IF; \
           IF to_regclass('public.chart_identity_state') IS NOT NULL THEN TRUNCATE chart_identity_state; END IF; \
           IF to_regclass('public.link_veto_flag') IS NOT NULL THEN TRUNCATE link_veto_flag; END IF; \
           IF to_regclass('public.match_proposal') IS NOT NULL THEN TRUNCATE match_proposal; END IF; \
         END $$;",
    )
    .await
    .unwrap();
    let (sk_a, kid_a) = generate_key().unwrap();
    let (sk_h, kid_h) = generate_key().unwrap();
    c.execute(
        "SELECT enroll_actor('agent', '{\"model\":\"prec-stub\",\"version\":\"1\",\"skill_epoch\":\"e\"}', $1)",
        &[&kid_a],
    )
    .await
    .unwrap();
    c.execute(
        "SELECT enroll_actor('human', '{\"role\":\"records-officer\",\"actor\":\"P\"}', $1)",
        &[&kid_h],
    )
    .await
    .unwrap();
    (sk_a, kid_a, sk_h, kid_h)
}

/// Between arrival orders: empty the log and the projections (event_log is append-only —
/// a DELETE is refused, so TRUNCATE as `overlay_tiebreaker.rs::reset_between_orders` does),
/// keep the enrolled actors (`actor_event` is not truncated), and re-register the pair so
/// the next order starts from the same charts as the first.
pub async fn reset_links(c: &Client, sk_a: &SigningKey, kid_a: &str, a: Uuid, b: Uuid) {
    c.batch_execute(
        "TRUNCATE event_log, patient_chart, patient_link, person_member, link_veto_flag, \
         identity_projection_flag CASCADE",
    )
    .await
    .unwrap();
    register_pair(c, sk_a, kid_a, a, b).await;
}

/// The standing (state, attested) for the canonical pair.
pub async fn standing(c: &Client, a: Uuid, b: Uuid) -> (String, bool) {
    let (lo, hi) = if a < b { (a, b) } else { (b, a) };
    let r = c
        .query_one(
            "SELECT state, attested FROM patient_link WHERE low = $1::text::uuid AND high = $2::text::uuid",
            &[&lo.to_string(), &hi.to_string()],
        )
        .await
        .unwrap();
    (r.get(0), r.get(1))
}

/// Are a and b one person now? (Compare representatives; a missing row is "not linked".)
pub async fn same_person(c: &Client, a: Uuid, b: Uuid) -> bool {
    let r: Option<bool> = c
        .query_one(
            "SELECT (SELECT person_id FROM person_member WHERE patient_id = $1::text::uuid)
                  = (SELECT person_id FROM person_member WHERE patient_id = $2::text::uuid)",
            &[&a.to_string(), &b.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    r.unwrap_or(false)
}

/// One assertion to land: its body, and whether it travels with a human token.
pub struct Landing {
    pub body: EventBody,
    pub attested: bool,
}

/// Build a [`Landing`] — `attested` is stated ONCE and drives both the body (a
/// responsibility-bearing contributor) and the door it lands through (with a human token),
/// so the two can never disagree and quietly exercise a different path than a test names.
#[allow(clippy::too_many_arguments)]
pub fn landing(
    kid: &str,
    a: Uuid,
    b: Uuid,
    verb: LinkVerb,
    wall: i64,
    counter: i32,
    origin: &str,
    attested: bool,
) -> Landing {
    Landing {
        body: link_assertion_event(kid, a, b, verb, wall, counter, origin, attested),
        attested,
    }
}

/// Land `l` through the REMOTE door (apply_remote_event), attested or not.
pub async fn land_remote(
    c: &Client,
    l: &Landing,
    sk_a: &SigningKey,
    sk_h: &SigningKey,
    kid_h: &str,
) {
    if l.attested {
        apply_remote_attested(c, sk_h, l.body.clone(), sk_h, kid_h)
            .await
            .expect("attested lands");
    } else {
        apply_remote_raw(c, sk_a, l.body.clone())
            .await
            .expect("un-attested lands");
    }
}

/// Land `l` through the LOCAL door (submit_event), attested or not.
pub async fn land_local(
    c: &Client,
    l: &Landing,
    sk_a: &SigningKey,
    sk_h: &SigningKey,
    kid_h: &str,
) {
    if l.attested {
        submit_attested(c, sk_h, l.body.clone(), sk_h, kid_h)
            .await
            .expect("attested lands");
    } else {
        let signed = sign(&l.body, sk_a).unwrap();
        c.execute("SELECT submit_event($1)", &[&signed.signed_bytes])
            .await
            .expect("un-attested lands");
    }
}

/// Make this node one that has NO CODE for `identity.link.asserted` yet, the way
/// `deferred_admission.rs` does for `patient.amended`: remove BOTH things the migration
/// provides. Removing only the class row produces a registered-but-unclassified state no real
/// node can reach, and the AFTER-INSERT dispatcher would still fire. A link applied now is
/// admitted uninterpreted (deferred). All three rows come back with the next migration replay
/// — one the test forces with `db::force_schema_replay`, or the next test's
/// (`test_serial_guard` clears the stamp, #726) — so this is self-healing.
pub async fn forget_link_type(c: &Client) {
    for sql in [
        "DELETE FROM cairn_projection_apply WHERE event_type = 'identity.link.asserted'",
        "DELETE FROM cairn_event_twin_check WHERE event_type = 'identity.link.asserted'",
        "DELETE FROM event_type_class WHERE event_type = 'identity.link.asserted'",
    ] {
        c.execute(sql, &[]).await.unwrap();
    }
}

/// How many pairs stand on the #190 veto worklist.
pub async fn flag_count(c: &Client) -> i64 {
    c.query_one("SELECT count(*) FROM link_veto_flag", &[])
        .await
        .unwrap()
        .get(0)
}
