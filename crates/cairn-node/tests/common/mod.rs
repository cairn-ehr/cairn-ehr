//! Shared scaffolding for cairn-node's integration tests generally. It started as
//! scaffolding for the identity integration tests (#120) and has since grown helpers for
//! other clusters too (`medication_setup`, #288) — the #120 guard below
//! (`identity_scaffolding_shared.rs`) still binds only the identity-cluster helpers, not
//! everything this file publishes.
//!
//! Every identity suite needs the same four things before it can assert anything: a
//! connection string from the environment, a clean database with one enrolled signer, a
//! way to sign-and-submit an event through the real `submit_event` door, and a way to read
//! the resulting projection rows back. Those helpers used to be copy-pasted into each
//! suite — `identity_identify.rs` was the third copy — and the copies had already drifted.
//! They live here once instead.
//!
//! **How Cargo sees this file.** Cargo compiles every top-level `tests/*.rs` as its own
//! test binary, but treats a SUBdirectory like `tests/common/` as an ordinary module
//! directory. So this is not a test binary; each suite pulls it in with `mod common;`.
//! That is the standard Rust idiom for shared integration-test code.
//!
//! **What belongs here.** Only helpers that are generic across identity suites. A suite's
//! own event builders (`submit_link`, `open_dispute`, `mark_pending`, …) stay in the suite,
//! where their canned clinical strings are readable next to the assertions that depend on
//! them. The line is: if two suites would write it identically, it goes here.
//!
//! `tests/identity_scaffolding_shared.rs` enforces adoption — but only of the helpers that
//! are specific to this cluster: `submit_signed`, `submit_registration`, `trust_of`,
//! `person_chart_trust`. It deliberately does NOT bind `cs` / `db_msg` / `setup`, which are
//! project-wide test idioms declared in dozens of this directory's files; see that file's
//! `REPO_WIDE` const for why, and #327 for unifying them. So a suite re-declaring its own
//! `setup` is caught by review, not by the guard.

// Each test binary uses only the subset of helpers it needs, so from the perspective of
// any single binary the rest are dead. Without this, every suite would warn about the
// helpers the OTHER suites use. Scoped to this module, so it never masks dead code in a
// test suite itself.
#![allow(dead_code)]

use cairn_event::demographics::{name_assertion_body, render_name_twin};
use cairn_event::identity::{
    link_assertion_body, render_link_twin, render_unlink_twin, unlink_assertion_body, LinkAssertion,
};
use cairn_event::registration::{
    registration_assertion_body, render_registration_twin, RegistrationAssertion,
    RegistrationClass, SearchAttestationInput, SearchTerms, REGISTRATION_EVENT_TYPE,
    REGISTRATION_SCHEMA_VERSION,
};
use cairn_event::{
    event_address, generate_key, sign, sign_attestation, ClockGrade, EventBody, Hlc, SigningKey,
};
use tokio_postgres::Client;
use uuid::Uuid;

/// The test Postgres connection string, or `None` when the suite should self-skip.
///
/// Every DB-gated test opens with `let Some(base) = cs() else { return };` — absent
/// `$CAIRN_TEST_PG` the suite quietly passes, so a plain `cargo test` on a machine with no
/// database still works. Two things set it so the tests actually run: CI declares it as a
/// workflow-step `env:` entry (`.github/workflows/rust.yml`), and locally
/// `scripts/run-db-gated-tests.sh` bakes it in.
pub fn cs() -> Option<String> {
    std::env::var("CAIRN_TEST_PG").ok()
}

/// The Postgres error message text for a failed statement.
///
/// `tokio_postgres::Error`'s `Display` renders only the literal "db error"; the actual
/// `RAISE EXCEPTION` message from the in-DB floor lives in the `DbError` payload. Every
/// floor-rejection assertion must therefore go through here, or it asserts against a
/// constant string and passes for the wrong reason.
pub fn db_msg(e: &tokio_postgres::Error) -> String {
    e.as_db_error()
        .map(|d| d.message().to_string())
        .unwrap_or_else(|| e.to_string())
}

/// Truncate the clinical tables, truncate the caller's identity-overlay tables, and enroll
/// one agent signer. Returns `(signing key, key id)`.
///
/// `extra_tables` names the projection/overlay tables this suite writes to — e.g.
/// `&["patient_link", "person_member"]` for linkage, `&["chart_dispute"]` for disputes.
/// They are truncated behind a `to_regclass` guard because each is created by a LATER
/// migration than the core clinical tables: the guard keeps one shared `setup()` correct
/// on a database migrated only partway, instead of erroring on a table that does not exist
/// yet. Hand-maintaining that `DO $$` block per copy is exactly the drift #120 is about,
/// so it is generated from the list here.
pub async fn setup(c: &Client, extra_tables: &[&str]) -> (SigningKey, String) {
    c.batch_execute(
        "TRUNCATE event_log, actor_event, patient_chart, patient_identifier, \
         patient_demographic CASCADE",
    )
    .await
    .unwrap();

    if !extra_tables.is_empty() {
        // Table names are interpolated (an identifier cannot be a bind parameter), so they
        // are asserted to be bare lower-case identifiers first. These are compile-time
        // literals from test code rather than input, but the check costs nothing and keeps
        // the generated SQL obviously safe to a reader.
        let mut sql = String::from("DO $$ BEGIN ");
        for t in extra_tables {
            assert!(
                !t.is_empty()
                    && t.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                "extra table name must be a bare lower-case identifier, got {t:?}"
            );
            sql.push_str(&format!(
                "IF to_regclass('public.{t}') IS NOT NULL THEN TRUNCATE {t}; END IF; "
            ));
        }
        sql.push_str("END $$;");
        c.batch_execute(&sql).await.unwrap();
    }

    let (sk, kid) = generate_key().unwrap();
    c.execute(
        "SELECT enroll_actor('agent', '{\"model\":\"reg-stub\",\"version\":\"1\",\"skill_epoch\":\"e\"}', $1)",
        &[&kid],
    )
    .await
    .unwrap();
    (sk, kid)
}

/// The parts of an event that actually vary between identity test cases.
///
/// A named-field struct rather than a long positional argument list: at a call site
/// `event_type: "identity.dispute.asserted"` reads as itself, where the eighth positional
/// `&str` would not. Everything an identity test never varies — the UUIDv7 event id, the
/// single-contributor set, the absent `t_effective`, the empty attachments — is filled in
/// by [`submit_signed`] rather than repeated per call.
pub struct EventSpec<'a> {
    /// The chart this event is "about". Identity assertions use their subject's UUID.
    pub patient: Uuid,
    pub event_type: &'a str,
    pub schema_version: &'a str,
    /// The event body content, which becomes the DB `body`.
    pub payload: serde_json::Value,
    /// The §3.13 legibility twin. `Some` for types with a renderer (identity assertions,
    /// where the in-DB floor requires it); `None` for types where `submit_event` still
    /// derives the honest-degrade skeleton itself (db/015).
    pub plaintext_twin: Option<String>,
    /// HLC wall clock — higher is newer. How a test orders overlays deterministically
    /// without sleeping on a real clock.
    pub wall: i64,
}

/// Build the `EventBody` an [`EventSpec`] describes, with a caller-chosen event id and the
/// single non-bearing "recorded" contributor every generic identity/medication fixture
/// uses. Factored out of [`submit_signed_with_id`] so a caller that needs the SAME body
/// WITHOUT immediately submitting it through `submit_event` — a withdrawal destined for
/// the remote door, e.g. (`claim_authority.rs`) — can build one identically rather than
/// hand-assembling the fields (contributors, `t_effective`, clock grade) that never vary
/// across these fixtures.
///
/// PUBLIC since the #380 arrival-order tests (`claim_authority.rs`): a withdrawal must be
/// able to name its target's content address BEFORE that target has been submitted at
/// all (set-union sync has no ordering), which means signing the target body once to
/// learn its address and only submitting it later. This is the same "build now, submit
/// later" need [`withdrawal_body_with_id`] already has, just for the assertion side.
pub fn body_from_spec(event_id: Uuid, kid: &str, spec: EventSpec<'_>) -> EventBody {
    EventBody {
        event_id: event_id.to_string(),
        patient_id: spec.patient.to_string(),
        event_type: spec.event_type.into(),
        schema_version: spec.schema_version.into(),
        hlc: Hlc {
            wall: spec.wall,
            counter: 0,
            node_origin: "n".into(),
        },
        t_effective: None,
        signer_key_id: kid.into(),
        contributors: serde_json::json!([{"actor_id": kid, "role": "recorded"}]),
        payload: spec.payload,
        attachments: vec![],
        plaintext_twin: spec.plaintext_twin,
        clock_grade: ClockGrade::SelfAsserted,
        safety: None,
    }
}

/// Sign `spec` and submit it through the real `submit_event` door.
///
/// Returns the raw submit result — NOT unwrapped — because about a third of these tests
/// assert a *rejection* and match on [`db_msg`] of the error. A helper that unwrapped here
/// would make the floor's rejections untestable.
pub async fn submit_signed(
    c: &Client,
    sk: &SigningKey,
    kid: &str,
    spec: EventSpec<'_>,
) -> Result<u64, tokio_postgres::Error> {
    submit_signed_with_id(c, sk, kid, Uuid::now_v7(), spec).await
}

/// As [`submit_signed`], but with the event id CHOSEN by the caller.
///
/// Only needed when a test must name the event afterwards — a recall query over the authoring
/// actor's epoch, say, which selects every event that actor wrote and therefore has to be
/// compared against ids the test knows. Everything else should call [`submit_signed`].
pub async fn submit_signed_with_id(
    c: &Client,
    sk: &SigningKey,
    kid: &str,
    event_id: Uuid,
    spec: EventSpec<'_>,
) -> Result<u64, tokio_postgres::Error> {
    let body = body_from_spec(event_id, kid, spec);
    let signed = sign(&body, sk).unwrap();
    c.execute("SELECT submit_event($1)", &[&signed.signed_bytes])
        .await
}

/// The content address of an already-submitted event. Sensitivity withdrawals name their
/// target by content address, not by event id, so tests need the mapping.
pub async fn content_address_of(c: &Client, event_id: Uuid) -> Vec<u8> {
    c.query_one(
        "SELECT content_address FROM event_log WHERE event_id = $1::text::uuid",
        &[&event_id.to_string()],
    )
    .await
    .unwrap()
    .get(0)
}

/// A standing `sensitivity.grade.asserted` event, chart-wide (`SubjectKind::Patient`),
/// submitted by `sk`/`kid` at HLC wall `wall`, naming `grade`. Returns the assertion's
/// own event id.
///
/// PROMOTED from `claim_authority.rs`'s file-local `assert_grade` (#380 Task 4):
/// `claim_authority_worklist.rs` needs to mint a chart-wide grade in the identical
/// shape — the module header's own rule, "if two suites would write it identically, it
/// goes here". `grade` is now a parameter rather than a hardcoded `"sequestered"`
/// literal, since a shared helper should not bake in one caller's specific choice.
pub async fn assert_chart_grade(
    c: &Client,
    sk: &SigningKey,
    kid: &str,
    patient: Uuid,
    wall: i64,
    grade: &str,
) -> Uuid {
    let a = cairn_event::sensitivity::SensitivityAssertion {
        subject_kind: cairn_event::sensitivity::SubjectKind::Patient,
        subject_id: patient,
        grade,
        source: cairn_event::sensitivity::Provenance::Human,
        rationale: Some("protected witness"),
    };
    let id = Uuid::now_v7();
    submit_signed_with_id(
        c,
        sk,
        kid,
        id,
        EventSpec {
            patient,
            event_type: cairn_event::sensitivity::SENSITIVITY_EVENT_TYPE,
            schema_version: cairn_event::sensitivity::SENSITIVITY_SCHEMA_VERSION,
            payload: cairn_event::sensitivity::sensitivity_assertion_body(&a),
            plaintext_twin: Some(cairn_event::sensitivity::render_sensitivity_twin(&a)),
            wall,
        },
    )
    .await
    .unwrap();
    id
}

/// A withdrawal `EventBody` with a caller-chosen event id and a plain non-bearing
/// "recorded" contributor — what a genuinely UN-ATTESTED withdrawal looks like on the
/// wire (the same shape `sensitivity_ceremony.rs`'s `peer_withdrawal` already uses), so the
/// test can ask the predicate about it afterwards. Because this contributor claims no
/// responsibility, neither door's attestation gate ever engages for it — an attestation
/// token offered alongside it would be silently discarded, never stored — so this shape can
/// only ever grade 'self' or 'unverified', never 'attested'. A caller that needs an
/// attested withdrawal to land needs the OTHER contributor shape (see
/// [`bearing_withdrawal_body`], below).
pub fn withdrawal_body_with_id(
    patient: Uuid,
    event_id: Uuid,
    kid: &str,
    w: &cairn_event::sensitivity::SensitivityWithdrawal,
    wall: i64,
) -> EventBody {
    body_from_spec(
        event_id,
        kid,
        EventSpec {
            patient,
            event_type: cairn_event::sensitivity::WITHDRAWAL_EVENT_TYPE,
            schema_version: cairn_event::sensitivity::WITHDRAWAL_SCHEMA_VERSION,
            payload: cairn_event::sensitivity::sensitivity_withdrawal_body(w),
            plaintext_twin: Some(cairn_event::sensitivity::render_withdrawal_twin(w)),
            wall,
        },
    )
}

/// A withdrawal `EventBody` whose contributor claims RESPONSIBILITY for `attester_kid`
/// rather than for the signer — the ONLY shape either door's attestation gate will
/// validate and STORE. `cairn_responsibility_bound` (db/005, mirrored at db/020) requires
/// the bearing contributor's `actor_id` (and `cairn_check_contributors`'s
/// `responsibility.held_by`) to equal the verified attester's own key, so a device may
/// sign while a human attests, and the token still lands on `event_log.attester_key`.
/// Mirrors production's `sensitivity::withdraw_sensitivity` (`crates/cairn-node/src/
/// sensitivity.rs`), generalised to a different-signer/different-attester pair — passing
/// the SAME `kid` for both arguments reproduces production's own self-signed,
/// self-attested local shape exactly.
///
/// PROMOTED from `claim_authority.rs`'s file-local copy (#380 Task 4):
/// `claim_authority_worklist.rs` needs the identical bearing shape to build an ATTESTED
/// withdrawal (`withdrawal_body_with_id` above can never grade 'attested' — its token is
/// silently discarded by both doors) — two suites writing it identically is exactly the
/// module header's promotion rule.
pub fn bearing_withdrawal_body(
    kid: &str,
    attester_kid: &str,
    patient: Uuid,
    event_id: Uuid,
    w: &cairn_event::sensitivity::SensitivityWithdrawal,
    wall: i64,
) -> EventBody {
    EventBody {
        event_id: event_id.to_string(),
        patient_id: patient.to_string(),
        event_type: cairn_event::sensitivity::WITHDRAWAL_EVENT_TYPE.into(),
        schema_version: cairn_event::sensitivity::WITHDRAWAL_SCHEMA_VERSION.into(),
        hlc: Hlc {
            wall,
            counter: 0,
            node_origin: "peer".into(),
        },
        t_effective: None,
        signer_key_id: kid.into(),
        // "attested" + a responsibility marker naming the ATTESTER (not the signer): the
        // ADR-0051 wire shape both doors' attestation gate demands before it will verify
        // and STORE the token as this event's `attester_key`.
        contributors: serde_json::json!([{"actor_id": attester_kid, "role": "attested",
                                          "responsibility": {"held_by": attester_kid}}]),
        payload: cairn_event::sensitivity::sensitivity_withdrawal_body(w),
        attachments: vec![],
        plaintext_twin: Some(cairn_event::sensitivity::render_withdrawal_twin(w)),
        clock_grade: ClockGrade::SelfAsserted,
        safety: None,
    }
}

/// Sign and apply a pre-built body with NO attestation token, through the REMOTE door
/// (`apply_remote_event`) — the shape a cross-node write actually arrives in when its
/// author attested to nobody. This is the ONLY way to land a genuinely un-attested
/// `sensitivity.grade-withdrawal.asserted` event at all: the local door's ceremony (db/048)
/// refuses every un-attested withdrawal unconditionally, but `apply_remote_event` never
/// calls that ceremony (ADR-0062 decision 7 — a door check at apply would fork the event set).
pub async fn apply_remote_raw(
    c: &Client,
    sk: &SigningKey,
    body: EventBody,
) -> Result<u64, tokio_postgres::Error> {
    let signed = sign(&body, sk).unwrap();
    c.execute("SELECT apply_remote_event($1)", &[&signed.signed_bytes])
        .await
}

/// As [`apply_remote_raw`], but WITH a human attestation token — the 3-argument
/// `apply_remote_event` shape, mirroring [`submit_attested`] but through the remote door.
/// The token is validated and STORED only when the body's own contributors claim
/// responsibility for `kid_h` (`cairn_responsibility_bound`'s check, mirrored at both
/// doors) — a body built by [`withdrawal_body_with_id`] never does, so a caller reaching
/// for this needs the bearing contributor shape instead.
pub async fn apply_remote_attested(
    c: &Client,
    sk: &SigningKey,
    body: EventBody,
    sk_h: &SigningKey,
    kid_h: &str,
) -> Result<u64, tokio_postgres::Error> {
    let signed = sign(&body, sk).unwrap();
    let ca = event_address(&signed.signed_bytes);
    let token = sign_attestation(&ca, kid_h, "attested", sk_h).unwrap();
    let vk_h = sk_h.verifying_key().to_bytes().to_vec();
    c.execute(
        "SELECT apply_remote_event($1,$2,$3)",
        &[&signed.signed_bytes, &token, &vk_h],
    )
    .await
}

/// Enroll a SECOND signer as a HUMAN actor, distinct from the agent key `setup` already
/// enrolls. Lifted from `identity_repudiate.rs` (review round 2, #344 N3) so any suite that
/// needs to author a genuine *suppressing*-mode event — one whose db/005 attestation gate
/// always demands a responsibility-bearing human, §5.7 "Human" — can reach for it instead of
/// re-copying the enrollment. Returns `(human sk, human kid)`.
pub async fn enroll_human(c: &Client) -> (SigningKey, String) {
    enroll_human_with_role(c, "records-officer").await
}

/// Enroll a human actor whose PINNED SET carries `role` — the way a suite gets TWO (or more)
/// genuinely DISTINCT human actors.
///
/// Why a caller cannot simply call [`enroll_human`] twice: an actor's `actor_id` is
/// content-addressed from its pinned set (db/004), so two different signing keys pinned to
/// the SAME set resolve to the SAME actor, and `enroll_actor` refuses the second with
/// `cairn_key_actor_id_conflict` — the silent-identity-merge guard from principle 2
/// ("never merge — always link"), pinned by `actor_enroll_collision.rs`. Varying the role
/// varies the pinned set, so each call yields a separate human with its own `actor_id`.
///
/// That distinctness is the whole point for `cairn_claim_authority`'s R2 branch, which asks
/// whether the withdrawer's actor IS the actor that made the claim being withdrawn: testing
/// "a DIFFERENT human may not self-withdraw" is impossible without two of them.
pub async fn enroll_human_with_role(c: &Client, role: &str) -> (SigningKey, String) {
    let (sk_h, kid_h) = generate_key().unwrap();
    c.execute(
        "SELECT enroll_actor('human', jsonb_build_object('role', $2::text), $1)",
        &[&kid_h, &role],
    )
    .await
    .unwrap();
    (sk_h, kid_h)
}

/// Sign `body` with `sk` and submit it WITH a human attestation token from `sk_h`/`kid_h` —
/// the 3-argument `submit_event` shape a *suppressing*-mode event (e.g.
/// `identity.repudiate.asserted`) needs to pass db/005's attestation gate. Also lifted from
/// `identity_repudiate.rs`; kept separate from [`submit_signed`] rather than folded into it
/// because most suites never need an attestation token and [`EventSpec`] has no field for
/// one — a caller that DOES need this builds its own `EventBody` (the suppressing event
/// types' payload shapes are one-off enough that a shared `EventSpec` would not pull its
/// weight for them the way it does for the additive types `submit_signed` serves).
pub async fn submit_attested(
    c: &Client,
    sk: &SigningKey,
    body: EventBody,
    sk_h: &SigningKey,
    kid_h: &str,
) -> Result<u64, tokio_postgres::Error> {
    let signed = sign(&body, sk).unwrap();
    let ca = event_address(&signed.signed_bytes);
    let token = sign_attestation(&ca, kid_h, "attested", sk_h).unwrap();
    let vk_h = sk_h.verifying_key().to_bytes().to_vec();
    c.execute(
        "SELECT submit_event($1,$2,$3)",
        &[&signed.signed_bytes, &token, &vk_h],
    )
    .await
}

/// Submit the §5.3 registration act that brings a chart into being.
///
/// **Call this before any other event for a fresh `patient_id`.** Since #345 the in-DB floor
/// requires the FIRST event carrying a `patient_id` to be a registration (`submit_event`,
/// db/005 step 8b), so this is not a convenience — it is the arrangement step every chart
/// needs, and a suite that skips it gets a legible refusal naming the rule. It also
/// materialises the `patient_chart` row that chart-shaped reads (`person_chart` and the trust
/// reads composed on it, the candidate list's last-activity) join against, which is the job the
/// retired `submit_registration` used to do here.
///
/// Class `standard` with a search that found nothing (`displayed: []`) is the honest fixture:
/// it is the NORMAL case for a genuinely new patient, and it exercises the fuller floor path —
/// the non-standard classes skip db/045's search rules (2d–2g) entirely. The query names the
/// patient's own UUID as its single token so the attestation is well-formed without inventing a
/// name the suite would then have to keep consistent with its own assertions.
///
/// `wall` orders the registration against the suite's own events: pass something BELOW them. A
/// registration is the chart's birth act, and `patient_registration_current` picks the EARLIEST
/// by HLC — a fixture registering above its own events would assert a birth that came after the
/// life. Unwrapped, because this is always setup for the real assertion, never the thing under
/// test.
/// Returns the registration event's own `event_id`, because a chart's birth act is a real event
/// on the log: a recall over the authoring actor's epoch selects it like any other, and a suite
/// asserting an exact recall set has to be able to name it (`recall_epoch.rs`).
pub async fn submit_registration(
    c: &Client,
    sk: &SigningKey,
    kid: &str,
    p: Uuid,
    wall: i64,
) -> Uuid {
    let tokens = [p.to_string()];
    let a = RegistrationAssertion {
        class: RegistrationClass::Standard,
        synthetic: false,
        basis: None,
        search: Some(SearchAttestationInput {
            terms: SearchTerms {
                name_tokens: &tokens,
                birth_date: None,
                identifiers: &[],
            },
            displayed: &[],
            incomplete: false,
        }),
    };
    let event_id = Uuid::now_v7();
    submit_signed_with_id(
        c,
        sk,
        kid,
        event_id,
        EventSpec {
            patient: p,
            event_type: REGISTRATION_EVENT_TYPE,
            schema_version: REGISTRATION_SCHEMA_VERSION,
            payload: registration_assertion_body(&a),
            plaintext_twin: Some(render_registration_twin(&a)),
            wall,
        },
    )
    .await
    .expect("registration accepted");
    event_id
}

/// Sign + submit one link OR unlink event through the real submit door, and PANIC on
/// refusal (`.expect("link event accepted")`).
///
/// This is setup scaffolding, not the identity-linkage suite's own door test: promoted
/// here (R1 Task 2) for suites that need two charts already linked (or already unlinked)
/// so they can assert something ELSE — the combined-read chart set (`person_charts.rs`),
/// say — and have no interest in the link door's own refusal paths. `identity_linkage.rs`
/// keeps its OWN `submit_link`/`submit_link_prov`, which return the raw `Result` instead of
/// panicking, because that suite's whole job is asserting on specific rejections (an empty
/// provenance, e.g.) — a panicking helper would make those tests impossible to write.
///
/// Fixed provenance `"test:link"` (this helper never varies it — a caller that needs to
/// vary provenance is testing the door itself and belongs in `identity_linkage.rs`, not
/// here). `wall` is the HLC wall clock (higher = newer); `a` is `patient_id` by convention
/// (an identity event is "about" subject_a's linkage), matching `identity_linkage.rs`'s
/// own helper.
pub async fn submit_link_event(
    c: &Client,
    sk: &SigningKey,
    kid: &str,
    a: Uuid,
    b: Uuid,
    wall: i64,
    is_link: bool,
) {
    let a_s = a.to_string();
    let b_s = b.to_string();
    let la = LinkAssertion {
        subject_a: &a_s,
        subject_b: &b_s,
        provenance: "test:link",
        confidence: None,
    };
    let (etype, sver, payload, twin) = if is_link {
        (
            "identity.link.asserted",
            "identity.link/1",
            link_assertion_body(&la),
            render_link_twin(&la),
        )
    } else {
        (
            "identity.unlink.asserted",
            "identity.unlink/1",
            unlink_assertion_body(&la),
            render_unlink_twin(&la),
        )
    };
    submit_signed(
        c,
        sk,
        kid,
        EventSpec {
            patient: a,
            event_type: etype,
            schema_version: sver,
            payload,
            plaintext_twin: Some(twin),
            wall,
        },
    )
    .await
    .expect("link event accepted");
}

/// A link/unlink body at a CHOSEN HLC triple, attested or not — the shape every ADR-0076
/// decision-5 test needs, where the whole question is how an attested and an un-attested
/// assertion of the same pair rank against each other.
///
/// `attested = true` gives the body the responsibility-bearing contributor a human vouch
/// carries (db/005/db/020 then DEMAND a verified human token — submit it with
/// [`submit_attested`] / [`apply_remote_attested`]); `false` gives a plain `recorded`
/// contributor (a matcher or agent writer — submit with `submit_event($1)` /
/// [`apply_remote_raw`]). The caller picks `origin` so two events can collide on the
/// full `(wall, counter, origin)` triple when a test needs that.
#[allow(clippy::too_many_arguments)]
pub fn link_assertion_event(
    kid: &str,
    a: Uuid,
    b: Uuid,
    verb: cairn_node::chart_link::LinkVerb,
    wall: i64,
    counter: i32,
    origin: &str,
    attested: bool,
) -> EventBody {
    let a_s = a.to_string();
    let b_s = b.to_string();
    let la = LinkAssertion {
        subject_a: &a_s,
        subject_b: &b_s,
        provenance: "test:precedence",
        confidence: None,
    };
    // The verb's type and schema version come from the production enum, so a test body and
    // a `chart_link` body can never disagree on either.
    let (payload, twin) = match verb {
        cairn_node::chart_link::LinkVerb::Link => (link_assertion_body(&la), render_link_twin(&la)),
        cairn_node::chart_link::LinkVerb::Unlink => {
            (unlink_assertion_body(&la), render_unlink_twin(&la))
        }
    };
    let (etype, sver) = (verb.event_type(), verb.schema_version());
    let contributors = if attested {
        serde_json::json!([{"actor_id": kid, "role": "attested", "responsibility": {"held_by": kid}}])
    } else {
        serde_json::json!([{"actor_id": kid, "role": "recorded"}])
    };
    EventBody {
        event_id: Uuid::now_v7().to_string(),
        patient_id: a_s.clone(),
        event_type: etype.into(),
        schema_version: sver.into(),
        hlc: Hlc {
            wall,
            counter,
            node_origin: origin.into(),
        },
        t_effective: None,
        signer_key_id: kid.into(),
        contributors,
        payload,
        attachments: vec![],
        plaintext_twin: Some(twin),
        clock_grade: cairn_event::ClockGrade::SelfAsserted,
        safety: None,
    }
}

/// Seed one chart carrying `name` as a legal, patient-stated name assertion. Returns its
/// patient id.
///
/// Promoted here (#636 Task 2) rather than left file-local: the fragment-matching suite and
/// a second suite it grows both need "one chart with one name, nothing else" as setup, and
/// the module header's rule is that identical scaffolding lives here once. `wall` orders the
/// registration below the name assertion for the same reason [`submit_registration`] takes a
/// `wall` at all — the birth act must predate the life.
pub async fn chart_named(c: &Client, sk: &SigningKey, kid: &str, wall: i64, name: &str) -> Uuid {
    let p = Uuid::now_v7();
    submit_registration(c, sk, kid, p, wall).await;
    submit_signed(
        c,
        sk,
        kid,
        EventSpec {
            patient: p,
            event_type: "demographic.field.asserted",
            schema_version: "demographic.field/1",
            payload: name_assertion_body(name, Some("legal"), "patient-stated"),
            plaintext_twin: Some(render_name_twin(name, Some("legal"), "patient-stated")),
            wall: wall + 1,
        },
    )
    .await
    .expect("name assertion accepted");
    p
}

/// Register BOTH charts of a candidate/proposed pair (#345).
///
/// The matching suites (`apply_proposal.rs`, `auto_apply.rs`) seed a `match_proposal` row
/// directly, which is a projection seed rather than an event — so neither chart exists yet, and
/// since the precedence rule landed a link may only be authored between charts that DO. Both
/// wrote this pair of [`submit_registration`] calls identically, which is exactly the drift
/// #120/#327 exist to stop, so it lives here once.
///
/// The registrations are authored by the caller's SEEDER key, never the matcher's: registration
/// is a registrar act, and the matcher never registers anyone — it only ever proposes links
/// between charts other actors created. Wall 1 keeps the birth act below every event these
/// suites author (see [`submit_registration`] on why the wall must be low).
pub async fn register_pair(c: &Client, sk: &SigningKey, kid: &str, low: Uuid, high: Uuid) {
    submit_registration(c, sk, kid, low, 1).await;
    submit_registration(c, sk, kid, high, 1).await;
}

/// Two registered charts whose verified DOBs clash — a hard veto by construction.
///
/// Shared because `link_precedence.rs`'s veto-precedence tests and `chart_link.rs`'s "a
/// human may still link a vetoed pair" tests both need the same fixture (registered pair +
/// two document-verified DOB assertions that clash). `link_veto_floor.rs` still carries its
/// own OLDER copy, built on that suite's `submit_dob` with its own walls; it is equivalent in
/// effect, and was left in place rather than re-basing that suite's eight tests on a new
/// fixture.
pub async fn vetoed_pair(c: &Client, sk: &SigningKey, kid: &str) -> (Uuid, Uuid) {
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    register_pair(c, sk, kid, a, b).await;
    assert_clashing_dobs(c, sk, kid, a, b, (2, 3)).await;
    (a, b)
}

/// Clashing document-verified DOBs on two charts that already exist, at HLC walls `walls` —
/// the hard veto, asserted, then checked. [`vetoed_pair`] asserts them at registration; a test of
/// issue #220's path (a link that synced AHEAD of the clash, so db/018 raised no flag) asserts
/// them after the link.
pub async fn assert_clashing_dobs(
    c: &Client,
    sk: &SigningKey,
    kid: &str,
    a: Uuid,
    b: Uuid,
    walls: (i64, i64),
) {
    use cairn_event::demographics::{dob_assertion_body, render_dob_twin};
    for (p, wall, value) in [(a, walls.0, "1980-07-15"), (b, walls.1, "1975-01-02")] {
        let body = EventBody {
            event_id: Uuid::now_v7().to_string(),
            patient_id: p.to_string(),
            event_type: "demographic.field.asserted".into(),
            schema_version: "demographic.field/1".into(),
            hlc: Hlc {
                wall,
                counter: 0,
                node_origin: "n".into(),
            },
            t_effective: None,
            signer_key_id: kid.into(),
            contributors: serde_json::json!([{"actor_id": kid, "role": "recorded"}]),
            payload: dob_assertion_body(value, "day", Some("document"), "document-verified"),
            attachments: vec![],
            plaintext_twin: Some(render_dob_twin(value, "day", "document-verified")),
            clock_grade: ClockGrade::SelfAsserted,
            safety: None,
        };
        let signed = sign(&body, sk).unwrap();
        c.execute("SELECT submit_event($1)", &[&signed.signed_bytes])
            .await
            .unwrap();
    }
    let vetoed: bool = c
        .query_one(
            "SELECT cairn_has_hard_veto($1::text::uuid, $2::text::uuid)",
            &[&a.to_string(), &b.to_string()],
        )
        .await
        .unwrap()
        .get(0);
    assert!(vetoed, "precondition: the pair must trip the hard veto");
}

/// The effective trust state `chart_trust` reports for a subject, or `None` (== confirmed).
///
/// `chart_trust` is the authoritative pre-sync safety signal: it answers for a chart
/// whether or not that chart has replicated anywhere.
pub async fn trust_of(c: &Client, subject: Uuid) -> Option<String> {
    let s_s = subject.to_string();
    c.query_opt(
        "SELECT trust_state FROM chart_trust WHERE patient_id = $1::text::uuid",
        &[&s_s],
    )
    .await
    .unwrap()
    .map(|r| r.get::<_, String>(0))
}

/// `person_chart_trust.trust_state` for a subject's chart row, or `None`.
///
/// The unified read composed on top of the `person_chart` linkage view — so unlike
/// [`trust_of`] it surfaces a subject only once that subject has a chart. Tests assert
/// against both to pin the difference.
pub async fn person_chart_trust(c: &Client, subject: Uuid) -> Option<String> {
    let s_s = subject.to_string();
    c.query_opt(
        "SELECT trust_state FROM person_chart_trust WHERE patient_id = $1::text::uuid",
        &[&s_s],
    )
    .await
    .unwrap()
    .map(|r| r.get::<_, String>(0))
}

/// Every `medication_*` table DERIVED from the event log: the shared list a test setup that
/// truncates `event_log` should also truncate (#340). None has a foreign key to `event_log`, so a
/// `TRUNCATE event_log … CASCADE` never reaches them, and a row left behind is a stale
/// projection of an event that no longer exists — read by the next test as if it were real.
///
/// A new medication table must go on this list or on [`MEDICATION_TABLES_NOT_TRUNCATED`]:
/// `tests/medication_truncation_list_is_complete.rs` scans `db/*.sql` and fails until it does.
pub const MEDICATION_PROJECTION_TABLES: &[&str] = &[
    "medication_statement",
    "medication_cessation",
    "medication_cessation_reason",
    "medication_withhold",
    "medication_withhold_release",
    "medication_dose_event",
    "medication_dose_correction",
    "medication_reconciliation",
    "medication_group_member",
    "medication_projection_flag",
    "medication_coding",
    "medication_attestation",
    "medication_charting",
    "medication_set_aside",
    "medication_restore",
    "medication_set_aside_checked",
    "medication_given",
    "medication_given_retraction",
    // On no copy of the list before #340: the sync path's advisory worklist (db/031).
    "medication_patient_conflict_flag",
    // Empty outside a transaction (db/080), so truncating it only clears a crashed test's leftovers.
    "medication_restore_pending",
];

/// The `medication_*` tables a test setup deliberately leaves alone, each with its reason.
/// They are not derived from the event log, so truncating the log leaves nothing stale in them.
pub const MEDICATION_TABLES_NOT_TRUNCATED: &[(&str, &str)] = &[
    (
        "medication_coding_system",
        "the seeded drugref-* registry (db/041) must survive every test; \
         medication_coding.rs sweeps only the stand-in systems its tests register",
    ),
    (
        "medication_warning_policy",
        "site policy set at the console (db/081), not the record",
    ),
    (
        "medication_draft_line",
        "the mutable, unsigned draft list (db/078), never part of the log",
    ),
    (
        "medication_draft_line_deleted",
        "the draft list's delete tombstones (db/078)",
    ),
    (
        "medication_draft_from",
        "the draft list's per-writer \"From:\" row (db/078)",
    ),
];

/// The SQL that truncates every [`MEDICATION_PROJECTION_TABLES`] entry except those in `keep`.
///
/// Each table sits behind a `to_regclass` guard because it is created by a later migration than
/// the core clinical tables: the guard keeps the helper correct on a database migrated only
/// partway, instead of erroring on a table that does not exist yet.
///
/// Panics if `keep` names a table that is not on the list: a misspelt opt-out would otherwise
/// silently truncate the very table it meant to keep.
pub fn medication_truncate_sql(keep: &[&str]) -> String {
    for k in keep {
        assert!(
            MEDICATION_PROJECTION_TABLES.contains(k),
            "{k} is not in MEDICATION_PROJECTION_TABLES, so keeping it means nothing"
        );
    }
    let mut sql = String::from("DO $$ BEGIN ");
    for t in MEDICATION_PROJECTION_TABLES
        .iter()
        .filter(|t| !keep.contains(t))
    {
        sql.push_str(&format!(
            "IF to_regclass('public.{t}') IS NOT NULL THEN TRUNCATE {t}; END IF; "
        ));
    }
    sql.push_str("END $$;");
    sql
}

/// Truncate every medication projection except those in `keep` (see [`medication_truncate_sql`]).
/// The four setups #340 named call this instead of their own copies. About 15 other setups still
/// keep their own lists, which the guard does not see (#1423): prefer this in a new setup.
pub async fn truncate_medication_projections(c: &Client, keep: &[&str]) {
    c.batch_execute(&medication_truncate_sql(keep))
        .await
        .expect("truncating the medication projections");
}

/// Truncate the event log, the custody plane and every medication projection, then enroll
/// one DEVICE actor (mints medication threads) and one HUMAN actor (signs and attests).
/// Returns `(device_sk, device_kid, human_sk, human_kid)`.
///
/// The medication tables come from [`truncate_medication_projections`], the shared list (#340).
/// `medication_attestation.rs`'s own `setup` calls it too, but keeps `medication_attestation`:
/// that suite scopes its counts by patient and relies on attestation rows surviving across
/// tests, so it is not a drop-in for this one.
pub async fn medication_setup(c: &Client) -> (SigningKey, String, SigningKey, String) {
    c.batch_execute(
        "TRUNCATE event_log, actor_event, patient_chart, \
         node_unwrap_key, event_dek, event_clear, erasure_shred_log CASCADE",
    )
    .await
    .unwrap();
    truncate_medication_projections(c, &[]).await;
    let (sk_d, kid_d) = generate_key().unwrap();
    let (sk_h, kid_h) = generate_key().unwrap();
    c.execute(
        "SELECT enroll_actor('device', '{\"role\":\"registration-desk\"}', $1)",
        &[&kid_d],
    )
    .await
    .unwrap();
    c.execute(
        "SELECT enroll_actor('human', '{\"role\":\"clinician\"}', $1)",
        &[&kid_h],
    )
    .await
    .unwrap();
    // ADR-0052: register THIS node's unwrap key so the strict door can wrap every sealed
    // event's DEK into custody — attestation events are clinical.* and born-sealed too. A
    // node has exactly ONE unwrap key regardless of who signs individual events; deriving it
    // from the human key would collide on the node_unwrap_key singleton.
    //
    // WHY THIS FIXTURE STILL DERIVES, SINCE ADR-0066 — read before "fixing" it. ADR-0066
    // made a real node's unwrap key an INDEPENDENT X25519 keypair, PROVISIONED by
    // `cairn-node init` / `establish-unwrap-key` rather than derived from the signing seed.
    // This fixture keeps deriving from the device key on purpose, for two reasons:
    //
    //   1. It stands in for PROVISIONING. A DB-only test has no keystore file, so the
    //      fixture needs some deterministic secret to register, and the derivation is the
    //      cheapest one reproducible from a key the test already holds. The door cannot tell
    //      a derived key from a generated one (that is ADR-0066 decision 1's whole point),
    //      so nothing under test is weakened by the choice.
    //   2. Other code DEPENDS on it being the derived one. `submit_medication_with_raw_safety`
    //      and `build_raw_safety_medication` below re-register the same derived key so they
    //      work whether or not this fixture ran first — and `node_unwrap_key`'s registrar is
    //      a singleton that REFUSES a differing key, so a generated key here would break
    //      them. `dr_clinical_guarantee_gap.rs` goes further and re-derives this exact secret
    //      to get hold of the node's custody; it documents the dependency from its side, and
    //      this is the same fact stated from ours.
    //
    // So: derived HERE is a test-fixture convention, never a claim about production. If it
    // ever changes, all four sites change together.
    let secret = cairn_event::seal::derive_unwrap_secret(&cairn_event::keys::Secret32::from_bytes(
        sk_d.to_bytes(),
    ));
    c.execute(
        "SELECT cairn_register_unwrap_key($1)",
        &[&cairn_event::seal::unwrap_public(&secret)
            .as_bytes()
            .as_slice()],
    )
    .await
    .unwrap();
    (sk_d, kid_d, sk_h, kid_h)
}

/// PROVISION this node's custody key, as `cairn-node init` does (ADR-0066 decision 6).
///
/// Registering it used to be a side effect of the first sealed write — `ensure_unwrap_key`
/// did it silently — so fixtures never had to. Decision 6 removed exactly that implicit
/// behaviour: the write path now VERIFIES a key is registered and refuses an unprovisioned
/// node. So a fixture that TRUNCATEs `node_unwrap_key` (wiping the singleton on every test)
/// and then drives an orchestrator write must call this, not leave it to a submit helper —
/// the orchestrator-driven tests never go through one.
///
/// FRESHLY GENERATED, never derived from the signing seed: that derivation is the coupling
/// ADR-0066 removed, and no caller ever unwraps a DEK, so the secret is dropped. House rule 6
/// — computed at runtime, never a literal. A fixture that DOES need the derived key
/// (`medication_setup` above, and the helpers that re-register it) keeps its own block: the
/// singleton refuses a differing key, so the two must never be mixed on one node.
pub async fn provision_unwrap_key(c: &Client) {
    let unwrap = cairn_event::seal::generate_unwrap_secret().unwrap();
    c.execute(
        "SELECT cairn_register_unwrap_key($1)",
        &[&cairn_event::seal::unwrap_public(&unwrap)
            .as_bytes()
            .as_slice()],
    )
    .await
    .unwrap();
}

/// Build, seal, sign and submit a `clinical.medication.asserted` event whose CLEAR
/// `safety` field is set to `safety` VERBATIM — bypassing `apply_safety_rung`'s
/// grade-driven coarsening entirely. That bypass IS the scenario: a hostile client with
/// direct DB access (or an ordinary older client that never ran the daemon's coarsening
/// step) can sign and submit any shape it likes; #405 part 2 is the door-side record of
/// that fact, never a refusal (ADR-0060, ADR-0064).
///
/// Modelled on `crates/cairn-node/src/medication/sealed_submit.rs`'s `seal_sign_submit`
/// path, minus the ONE call (`apply_safety_rung`) that chooses the rung from the chart's
/// standing grade — everything else (seal, register the unwrap key, sign, submit through
/// the strict door with the DEK as the 4th argument) is the same pipeline production uses.
///
/// Signs with the HUMAN key and takes ADR-0053 authorship (`with_human_author`) — the
/// shape every real medication assert in this slice carries — while `sk`/`kid` (the
/// device/node key) re-registers the node's unwrap key. Since ADR-0066 decision 6 the real
/// pipeline no longer registers on write (`ensure_unwrap_key` only VERIFIES), so this
/// re-registration stands in for PROVISIONING, keeping the helper independent of whether
/// `medication_setup` ran first: registering the same key twice is a no-op (idempotent —
/// see `cairn_register_unwrap_key`'s own doc), and it must be the same DERIVED key that
/// fixture registers, because the singleton refuses a differing one.
///
/// Returns the submitted event's content address (`event_log.content_address`), or the
/// door's rejection — NOT unwrapped, so a caller asserting ADMISSION can still say why a
/// rejection is a test failure, and a caller proving the shape floor still refuses
/// something malformed can match on it.
#[allow(clippy::too_many_arguments)] // one parameter per wire value, mirroring assert_medication's own allow
pub async fn submit_medication_with_raw_safety(
    c: &Client,
    sk: &SigningKey,
    kid: &str,
    sk_h: &SigningKey,
    kid_h: &str,
    patient: Uuid,
    wall: i64,
    safety: serde_json::Value,
) -> Result<Vec<u8>, tokio_postgres::Error> {
    // Provision the node's unwrap key from the DEVICE key — custody is always the NODE's
    // regardless of who signs (born-sealed erasability, ADR-0052). Since ADR-0066 decision
    // 6 the write path only VERIFIES a key is registered, so this is the PROVISIONING step
    // rather than a mirror of what `ensure_unwrap_key` does. Idempotent: a second
    // registration of the same key is a no-op.
    //
    // `.expect()`, deliberately NOT `?` (2026-08-15 review, Important #3): this function's
    // `Result` is the caller's proxy for "did the DOOR admit or refuse this write" —
    // `safety_overclaim.rs` reads an `Err` here as ADR-0060/ADR-0063 evidence about
    // `submit_event`'s own behaviour. A `?` on this SETUP statement would let an
    // unrelated infrastructure failure (this call has never been observed to fail; it
    // exists only for parity with the real pipeline) surface as an indistinguishable
    // `Err`, misreporting an environment problem as a clinical-write cancellation in the
    // one suite whose entire purpose is attributing a failure to the right cause.
    let secret = cairn_event::seal::derive_unwrap_secret(&cairn_event::keys::Secret32::from_bytes(
        sk.to_bytes(),
    ));
    c.execute(
        "SELECT cairn_register_unwrap_key($1)",
        &[&cairn_event::seal::unwrap_public(&secret).as_bytes().as_slice()],
    )
    .await
    .expect("submit_medication_with_raw_safety: registering the node's unwrap key failed — an environment/setup problem, not the door behaviour this helper exists to exercise");

    let event_id = Uuid::now_v7();
    let medication_id = Uuid::now_v7();
    let hlc = Hlc {
        wall,
        counter: 0,
        node_origin: "hostile-probe".into(),
    };
    let input = cairn_node::medication::AssertMedicationInput {
        term: "raw-safety-probe",
        coding: None,
        formulation: None,
        dose_amount: None,
        dose_unit: None,
        sig: None,
        info_source: "clinician-observed",
        started: None,
        started_precision: None,
        source_note: None,
    };
    // `safety: None` — no PRECISE claim under the seal. Irrelevant to this scenario:
    // `cairn_check_safety_signal` and the new overclaim check both read only the CLEAR
    // top-level `safety` field this helper sets directly, below.
    let body = cairn_node::medication::build_assert_body(
        event_id,
        medication_id,
        patient,
        &input,
        kid,
        hlc,
        None,
    );
    // ADR-0053: the human takes authorship and becomes the signer.
    let mut body = cairn_event::contributor::with_human_author(body, kid_h);

    // THE BYPASS. Production's `seal_sign_submit` would call `apply_safety_rung` here,
    // which looks up the chart's standing grade and coarsens `payload.safety` (absent
    // above) down to a licensed rung. This helper skips that call entirely and writes the
    // caller's value straight onto the envelope — exactly what a peer signing raw bytes,
    // honest or hostile, would produce.
    body.safety = Some(safety);

    let clear_twin = body
        .plaintext_twin
        .take()
        .expect("build_assert_body always sets a plaintext twin");
    let (container, dek) =
        cairn_event::seal::seal_event_payload(&body.payload, &clear_twin, &body.event_id)
            .expect("seal a well-formed medication payload");
    body.payload = container;
    body.plaintext_twin = Some(cairn_event::seal::seal_stub_twin(&body.event_type));

    let signed = sign(&body, sk_h).expect("sign the sealed medication body");
    let ca = signed.content_address.clone();
    c.execute(
        "SELECT submit_event($1, NULL, NULL, $2)",
        &[&signed.signed_bytes, &dek.as_bytes().as_slice()],
    )
    .await?;
    Ok(ca)
}

/// The same overclaiming, raw-safety medication event as
/// [`submit_medication_with_raw_safety`] — landed through the REMOTE door
/// (`apply_remote_event`) instead of the local one (`submit_event`).
///
/// Exists to pin ADR-0064 decision 7's LOCAL-DOOR-ONLY asymmetry: the safety-overclaim
/// ledger is written at the local door and NOWHERE ELSE, deliberately. db/049 and the ADR
/// both warn in capitals that the asymmetry reads as an oversight and that a reviewer WILL
/// tidy it into symmetry — and nothing anywhere paired the ledger with the remote door, so
/// that tidy-up would have kept every test green (#410 review finding I3).
///
/// The two helpers are deliberately near-identical in construction and differ ONLY in the
/// door they call, because that is precisely the variable under test: same bytes, same
/// chart, same overclaim, different door, different outcome.
#[allow(clippy::too_many_arguments)] // mirrors its local-door twin
pub async fn apply_remote_medication_with_raw_safety(
    c: &Client,
    sk: &SigningKey,
    kid: &str,
    sk_h: &SigningKey,
    kid_h: &str,
    patient: Uuid,
    wall: i64,
    safety: serde_json::Value,
) -> Result<Vec<u8>, tokio_postgres::Error> {
    let (signed_bytes, ca, dek) =
        build_raw_safety_medication(c, sk, kid, sk_h, kid_h, patient, wall, safety).await;
    c.execute(
        "SELECT apply_remote_event($1, NULL, NULL, $2)",
        &[&signed_bytes, &dek.as_slice()],
    )
    .await?;
    Ok(ca)
}

/// Build (and seal, and sign) the raw-safety medication event both door helpers submit.
///
/// Private on purpose: it returns unsubmitted wire bytes, which is only ever useful to the
/// two helpers above. Factored out so the two doors provably receive the SAME event — if
/// this were copy-pasted, a drift between the copies would silently turn the local-vs-remote
/// comparison into a comparison of two different events.
#[allow(clippy::too_many_arguments)]
async fn build_raw_safety_medication(
    c: &Client,
    sk: &SigningKey,
    kid: &str,
    sk_h: &SigningKey,
    kid_h: &str,
    patient: Uuid,
    wall: i64,
    safety: serde_json::Value,
) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    // Same unwrap-key parity as the local-door helper, and `.expect` for the same reason:
    // a setup failure must never be mistaken for door behaviour.
    let secret = cairn_event::seal::derive_unwrap_secret(&cairn_event::keys::Secret32::from_bytes(
        sk.to_bytes(),
    ));
    c.execute(
        "SELECT cairn_register_unwrap_key($1)",
        &[&cairn_event::seal::unwrap_public(&secret).as_bytes().as_slice()],
    )
    .await
    .expect("build_raw_safety_medication: registering the node's unwrap key failed — an environment/setup problem, not door behaviour");

    let event_id = Uuid::now_v7();
    let medication_id = Uuid::now_v7();
    let hlc = Hlc {
        wall,
        counter: 0,
        node_origin: "hostile-probe".into(),
    };
    let input = cairn_node::medication::AssertMedicationInput {
        term: "raw-safety-probe",
        coding: None,
        formulation: None,
        dose_amount: None,
        dose_unit: None,
        sig: None,
        info_source: "clinician-observed",
        started: None,
        started_precision: None,
        source_note: None,
    };
    let body = cairn_node::medication::build_assert_body(
        event_id,
        medication_id,
        patient,
        &input,
        kid,
        hlc,
        None,
    );
    let mut body = cairn_event::contributor::with_human_author(body, kid_h);
    // THE BYPASS — see the local-door helper's own note.
    body.safety = Some(safety);

    let clear_twin = body
        .plaintext_twin
        .take()
        .expect("build_assert_body always sets a plaintext twin");
    let (container, dek) =
        cairn_event::seal::seal_event_payload(&body.payload, &clear_twin, &body.event_id)
            .expect("seal a well-formed medication payload");
    body.payload = container;
    body.plaintext_twin = Some(cairn_event::seal::seal_stub_twin(&body.event_type));

    let signed = sign(&body, sk_h).expect("sign the sealed medication body");
    // `dek` is a `Secret32`; copied out here because the caller binds it as a query
    // parameter, which outlives the guard. Test-only — production never widens a DEK's
    // lifetime this way.
    (
        signed.signed_bytes,
        signed.content_address,
        dek.as_bytes().to_vec(),
    )
}

/// How many attestation rows a medication thread carries.
///
/// Shared by the two #288 medication suites (`medication_read.rs`, `medication_signoff.rs`),
/// which both need to assert "this thread was / was not vouched" — the line this module's
/// header draws ("if two suites would write it identically, it goes here").
///
/// UUID BINDING: `cairn-node` does not enable tokio-postgres's `with-uuid-1` feature (see
/// `medication/read.rs`'s "UUID BINDING" module comment), so `thread` is bound as text and
/// cast in SQL rather than passed as a `Uuid` parameter directly.
pub async fn attestation_count(c: &Client, thread: Uuid) -> i64 {
    c.query_one(
        "SELECT count(*) FROM medication_attestation WHERE medication_id = $1::text::uuid",
        &[&thread.to_string()],
    )
    .await
    .unwrap()
    .get(0)
}

// ---------------------------------------------------------------------------------
// Catalogue predicates: "which functions is this repo answerable for?"
//
// Every repo-wide guard written over `pg_proc` needs the same two filters, and they are
// security-relevant: getting either wrong makes the guard pass by seeing less. They live
// here once, because a filter copied into two suites is the hand-maintained mirror pair
// this project keeps being bitten by (#404) — and here the divergence would be SILENT,
// since a narrowed filter reports "no offenders", not an error.
//
// They are SQL fragments rather than a whole query on purpose: each guard selects
// different columns and applies its own extra conditions. `p` is the `pg_proc` alias and
// `n` the `pg_namespace` alias the caller must use.
// ---------------------------------------------------------------------------------

/// Schemas the repo is answerable for: everything a migration could create a function in.
///
/// NOT pinned to `public`, deliberately. A migration that introduces its own schema would be
/// invisible to a `nspname = 'public'` filter AND would not lower any guard's row count, so
/// neither the floor guards nor the offender lists would notice — silent under-coverage of
/// exactly the kind these guards exist to prevent. System schemas are Postgres's own.
pub const REPO_SCHEMAS: &str = "n.nspname NOT IN ('pg_catalog','information_schema','pg_toast')
       AND n.nspname NOT LIKE 'pg_temp%' AND n.nspname NOT LIKE 'pg_toast_temp%'";

/// Extension-owned objects: `cairn_pgx` and `pgcrypto` install into `public` too, and this
/// repo's invariants are not theirs to satisfy.
///
/// `classid` is constrained because `pg_depend.objid` is unique only WITHIN a catalog — an
/// unrelated object carrying an extension dependency whose OID happened to equal a function's
/// would otherwise drop that function silently out of every guard.
pub const NOT_EXTENSION_OWNED: &str = "NOT EXISTS (SELECT 1 FROM pg_depend d
                        WHERE d.objid = p.oid AND d.classid = 'pg_proc'::regclass
                          AND d.deptype = 'e')";

/// Seed a proposal row as its writers leave it: an `applied`/`auto_applied` row carries
/// the event that applied it (db/019: `applied_event_id IS NOT NULL` ⇔ applied), every
/// other status carries none. A fixture that broke that invariant could not catch a
/// regression that breaks it.
pub async fn seed_proposal(c: &Client, a: Uuid, b: Uuid, status: &str) {
    let (lo, hi) = if a < b { (a, b) } else { (b, a) };
    let applied: Option<String> =
        matches!(status, "applied" | "auto_applied").then(|| Uuid::now_v7().to_string());
    c.execute(
        "INSERT INTO match_proposal \
           (patient_low, patient_high, score_total, band, veto_findings, evidence, matcher_version, \
            status, applied_event_id) \
         VALUES ($1::text::uuid, $2::text::uuid, 0.91, 'review', '[]'::jsonb, '[]'::jsonb, 'cfg@test', \
                 $3, $4::text::uuid)",
        &[&lo.to_string(), &hi.to_string(), &status.to_string(), &applied],
    )
    .await
    .unwrap();
}

/// A connection string that logs in as the reference window does (#898): a
/// `cairn_window_probe` LOGIN granted db/062's `cairn_window` group role, never the owner.
///
/// Why it exists: every suite connects as the schema OWNER, so no test showed which grants
/// the window's own role lacks — a missing one would fail only in production. A suite runs
/// its setup on `owner` (a schema-loaded connection) and the entry point under test on
/// `cairn_node::db::connect(&window_login(&owner, &base).await)`. Never load the schema on it.
///
/// No password: the test clusters use `trust`. Appending `user=` works because
/// tokio-postgres keeps the LAST value of a repeated key (pinned in `window_role_grants.rs`).
/// The `CREATE ROLE` is guarded like db/004's and also tolerates a concurrent creator: a role
/// is cluster-wide, while `test_serial_guard`'s lock is per-database.
///
/// DUPLICATED, deliberately, in `cairn-gui/cairn-gui-live/tests/common/mod.rs` and
/// `cairn-gui/cairn-gui-tauri/src/enrol_tests.rs`: three test trees cannot share a test module, and a library fn
/// that mints passwordless logins is not something to ship. Keep the copies identical.
pub async fn window_login(owner: &Client, cs: &str) -> String {
    owner
        .batch_execute(
            "DO $$ BEGIN \
               IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'cairn_window_probe') THEN \
                 CREATE ROLE cairn_window_probe LOGIN; \
               END IF; \
             EXCEPTION WHEN duplicate_object THEN NULL; \
             END $$; \
             GRANT cairn_window TO cairn_window_probe;",
        )
        .await
        .expect("the window's probe login");
    format!("{cs} user=cairn_window_probe")
}

/// Fail if `result` is a privilege refusal. Any other outcome — success or an ordinary floor
/// refusal — is fine here; the caller asserts more where the walk depends on success.
///
/// Two checks, because not every `cairn_node` path keeps the `tokio_postgres::Error` in its
/// chain: some render the database's message into a string (`db_text`, `legible_db_error`),
/// which drops the SQLSTATE. Postgres words every 42501 "permission denied for …", so the
/// text check catches those. The message names only `entry` — never the error, which can carry
/// identity-built or credential-adjacent text. To see the object, rerun with `-- --nocapture`
/// after adding an `eprintln!` locally, or `SET ROLE cairn_window` in psql and run the SQL.
pub fn assert_not_denied<T>(entry: &str, result: &anyhow::Result<T>) {
    let Err(e) = result else { return };
    let code = e.chain().find_map(|cause| {
        cause
            .downcast_ref::<tokio_postgres::Error>()
            .and_then(|pg| pg.code().cloned())
    });
    assert_ne!(
        code,
        Some(tokio_postgres::error::SqlState::INSUFFICIENT_PRIVILEGE),
        "{entry}: the window's role lacks a grant this command needs (SQLSTATE 42501)"
    );
    assert!(
        !format!("{e:#}").contains("permission denied"),
        "{entry}: the window's role lacks a grant this command needs (permission denied)"
    );
}

/// [`assert_not_denied`], and then the call must have SUCCEEDED. A read that fails after its
/// first statement would skip the statements after it, and hide any grant they need; so every
/// read on a fixture that should satisfy it goes through here, not through the bare check.
pub fn expect_as_window<T>(entry: &str, result: anyhow::Result<T>) -> T {
    assert_not_denied(entry, &result);
    match result {
        Ok(value) => value,
        Err(_) => panic!("{entry}: failed on the window's login (not a privilege refusal)"),
    }
}

/// The owner connection (schema loaded, setup runs here) and the window's own connection,
/// opened with the NON-loading `cairn_node::db::connect` exactly as the window opens it.
pub async fn owner_and_window(base: &str) -> (Client, Client) {
    let owner = cairn_node::db::connect_and_load_schema(base).await.unwrap();
    let window = cairn_node::db::connect(&window_login(&owner, base).await)
        .await
        .expect("the window's login connects");
    (owner, window)
}

/// A login granted `cairn_terminal_service` (#909), the way [`window_login`] makes the window's:
/// for a suite that runs a door or `terminal_service::registration::serve_one` as the role the
/// node's terminal service really holds. Promoted from `terminal_service_doors.rs` when
/// `terminal_service_registration.rs` needed it too. Guarded like `window_login`'s: a role is
/// cluster-wide, while the serial guard's lock is per-database.
pub async fn service_login(owner: &Client, cs: &str) -> String {
    owner
        .batch_execute(
            "DO $$ BEGIN \
               IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'cairn_terminal_service_probe') THEN \
                 CREATE ROLE cairn_terminal_service_probe LOGIN; \
               END IF; \
             EXCEPTION WHEN duplicate_object THEN NULL; \
             END $$; \
             GRANT cairn_terminal_service TO cairn_terminal_service_probe;",
        )
        .await
        .expect("the terminal service's probe login");
    format!("{cs} user=cairn_terminal_service_probe")
}

/// The display name [`note_setup`] gives its human author — what a signed note's grade must
/// read back as ("signed by …").
pub const NOTE_AUTHOR: &str = "Dr Ada Notewriter";

/// The note suites' fixture (sign-in slice 3a): empty note, draft, quarantine-policy, link and
/// vault tables; the medication keys ([`medication_setup`]); the human author named
/// [`NOTE_AUTHOR`] the way the vault names a member; and one registered chart (#345: a chart's first event is its
/// registration). Returns `(node sk, node kid, human sk, human kid, chart)`.
///
/// The vault row is written directly rather than through `vault::enrol_member`: the note read
/// only asks `cairn_note_signer_name` who a key stands for, and a real enrolment would cost a
/// superuser bootstrap and two Argon2id releases to answer that one question. Its `sealed` blob
/// is a placeholder no test ever releases.
pub async fn note_setup(c: &Client) -> (SigningKey, String, SigningKey, String, Uuid) {
    c.batch_execute(
        "TRUNCATE clinical_note, clinical_note_discard, clinical_note_attestation, note_draft, note_draft_spent, note_policy, vault_member, \
         medication_draft_line, medication_draft_from, patient_link, person_member, link_veto_flag CASCADE",
    )
    .await
    .unwrap();
    let (node_sk, node_kid, human_sk, human_kid) = medication_setup(c).await;
    c.execute(
        "INSERT INTO vault_member (staff_id, display_name, role, actor_id, signing_key_id, \
                                   sealed, enrolled_by, contact_email) \
         SELECT 'notewriter', $2, 'clinician', actor_id, $1, '\\x00'::bytea, 'console', \
                'notes@example.org' \
           FROM actor_event WHERE signing_key_id = $1 AND op = 'enroll' LIMIT 1",
        &[&human_kid, &NOTE_AUTHOR],
    )
    .await
    .unwrap();
    let chart = Uuid::now_v7();
    submit_registration(c, &node_sk, &node_kid, chart, 0).await;
    (node_sk, node_kid, human_sk, human_kid, chart)
}
