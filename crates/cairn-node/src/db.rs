use crate::db_diagnosis::legible_db_error;
use std::task::Poll;
use tokio_postgres::{AsyncMessage, Client, NoTls};

// A slice (not a fixed-size array) so appending a migration is a one-line change
// — the hand-counted length annotation bought nothing and taxed every migration.
/// The product loader's migrations, `(name, sql)`, in load order. Public so guard tests
/// derive what the schema declares from the very list the node loads (#276).
pub const SCHEMA: &[(&str, &str)] = &[
    ("001_envelope", include_str!("../../../db/001_envelope.sql")),
    (
        "002_projection",
        include_str!("../../../db/002_projection.sql"),
    ),
    ("003_blobs", include_str!("../../../db/003_blobs.sql")),
    ("004_actors", include_str!("../../../db/004_actors.sql")),
    ("005_submit", include_str!("../../../db/005_submit.sql")),
    ("006_recall", include_str!("../../../db/006_recall.sql")),
    (
        "007_node_federation",
        include_str!("../../../db/007_node_federation.sql"),
    ),
    // NOTE: db/008_surrogate_projection.sql is INTENTIONALLY not loaded here. It is a
    // spike artefact (the ADR-0031 dense-bigint surrogate-key measurement, exercised on
    // Bet B), not part of the node's runtime schema — hence the 007 -> 009 jump. Leave
    // the gap; do not "fix" it by inserting 008. (Confirmed spike-only; see issue #67.)
    (
        "009_node_supersede_and_restore",
        include_str!("../../../db/009_node_supersede_and_restore.sql"),
    ),
    (
        "010_demographics",
        include_str!("../../../db/010_demographics.sql"),
    ),
    (
        "011_demographics_fields",
        include_str!("../../../db/011_demographics_fields.sql"),
    ),
    (
        "012_demographics_names",
        include_str!("../../../db/012_demographics_names.sql"),
    ),
    (
        "013_demographics_sex_gender",
        include_str!("../../../db/013_demographics_sex_gender.sql"),
    ),
    (
        "014_demographics_address",
        include_str!("../../../db/014_demographics_address.sql"),
    ),
    (
        "015_globalise_twin",
        include_str!("../../../db/015_globalise_twin.sql"),
    ),
    (
        "016_match_veto",
        include_str!("../../../db/016_match_veto.sql"),
    ),
    (
        "017_match_proposal",
        include_str!("../../../db/017_match_proposal.sql"),
    ),
    (
        "018_identity_linkage",
        include_str!("../../../db/018_identity_linkage.sql"),
    ),
    (
        "019_apply_proposal",
        include_str!("../../../db/019_apply_proposal.sql"),
    ),
    (
        "020_apply_remote_event",
        include_str!("../../../db/020_apply_remote_event.sql"),
    ),
    // Durable quarantine + re-offer floor for unverifiable pulled CLINICAL
    // events (issue #108): node-local operational state beside sync_state,
    // granted to cairn_node so the cairn-sync runtime can quarantine/requeue
    // without owner privileges.
    (
        "021_sync_quarantine",
        include_str!("../../../db/021_sync_quarantine.sql"),
    ),
    // The node-plane sibling (issue #111): the same durable-trace + re-offer
    // floor for a node_event the pull loop (sync.rs) refuses as UNVERIFIABLE —
    // or, since #619 (ADR-0073), as a SUBSTITUTION under an id already held.
    // Keyed off the seq-ordered node plane (derived floor = MIN(refused_seq)),
    // and a separate table so a node-plane requeue is unambiguously routed
    // through apply_remote_node_event, never the clinical door.
    (
        "022_node_event_quarantine",
        include_str!("../../../db/022_node_event_quarantine.sql"),
    ),
    // §5.7 identity `dispute` + the chart trust-state projection (C3): two additive
    // dispute event types through the reused submit_event door, a chart_dispute standing
    // overlay, and the chart_trust (confirmed / under-review) projection surfaced on
    // person_chart — the projection-side contract the rest of the §5.7 algebra composes into.
    (
        "023_identity_dispute",
        include_str!("../../../db/023_identity_dispute.sql"),
    ),
    // §5.4/§5.7 identity-pending + `identify` + the *unconfirmed* trust state (C4): two
    // additive event types through the reused submit_event door, a chart_identity_state
    // standing overlay keyed by subject, and the reworked chart_trust projection that
    // composes its sources — under-review (dispute, and since #190 the link-veto flag)
    // ⊔ unconfirmed (pending) — by highest severity, completing the §5.7
    // confirmed/unconfirmed/under-review contract C3 opened. Leaves
    // db/023 untouched (CREATE-OR-REPLACEs the shared twin hook + chart_trust view).
    (
        "024_identity_identify",
        include_str!("../../../db/024_identity_identify.sql"),
    ),
    // §5.5(a)/§5.7 `repudiate` + the known-alias pool (C5): the FIRST *suppressing* identity
    // event. A fabricated-persona name marked known-false is struck from the display winner
    // (patient_name_current anti-joins a new name_repudiation overlay) and surfaced to the
    // matcher as a reusable alias (patient_alias_pool) — a digital strike-through that leaves
    // the assertion event and db/012's retained set untouched. suppressing-mode forces the
    // db/005 human-attestation gate (§5.7 "Human"). Leaves db/010–024 untouched
    // (CREATE-OR-REPLACEs the shared twin hook + patient_name_current, same column contract).
    (
        "025_identity_repudiate",
        include_str!("../../../db/025_identity_repudiate.sql"),
    ),
    // The blob self-verification floor (ADR-0013 point 11): bytes that do not
    // BLAKE3-hash to the blob_address naming them can never sit present = TRUE —
    // in-DB via cairn_blob_verify (cairn_pgx >= 0.3.0), closing the honest gap
    // db/003 recorded (the check was previously an L2 promise in cairn-sync).
    (
        "026_blob_verify_floor",
        include_str!("../../../db/026_blob_verify_floor.sql"),
    ),
    // ADR-0042: the attachment reference nests under a rendition set; both submit (db/005)
    // and remote-apply (db/020) doors now learn a blob reference per rendition through this
    // one shared helper (PL/pgSQL is late-bound, so the doors above may reference it before
    // this migration defines it — all migrations load before any submit).
    (
        "027_attachment_rendition_references",
        include_str!("../../../db/027_attachment_rendition_references.sql"),
    ),
    (
        "028_identity_evidence",
        include_str!("../../../db/028_identity_evidence.sql"),
    ),
    // #157: the Byzantine HLC-triple collision advisory signal. Defines the shared
    // cairn_hlc_triple_collision predicate + the convergent hlc_collision_log + the never-gating
    // recorder; the five overlay triggers (db/002/018/023/024/025) call the recorder. PL/pgSQL is
    // late-bound, so those triggers may reference this file's functions before it loads — all
    // migrations load before any event is applied.
    (
        "029_hlc_collision_log",
        include_str!("../../../db/029_hlc_collision_log.sql"),
    ),
    // §5.4 node-local friendly John-Doe ordinal (display aid): a read-only VIEW ranking
    // each node's own callsign registrations, surfaced as "this node's John Doe #N" at
    // registration. The callsign identity string is untouched (partition-safety unchanged);
    // pure read-side, no floor/wire/event change.
    (
        "030_john_doe_local_ordinal",
        include_str!("../../../db/030_john_doe_local_ordinal.sql"),
    ),
    // §3.3 the first clinical-content surface: medication assert + cessation
    // floor, the medication_statement projection, and the assert-only current view.
    (
        "031_medication",
        include_str!("../../../db/031_medication.sql"),
    ),
    // §3.3 slice 2: medication dose change/correction floor + dose-timeline projection.
    (
        "032_medication_dose",
        include_str!("../../../db/032_medication_dose.sql"),
    ),
    // §3.3 slice 3 part 1: medication reconciliation/separation floor + twin
    // dispatch. Parts 2/3 (projection + view reworks) append to the SAME db/033 file
    // as separate BEGIN;/COMMIT; blocks — this include_str! auto-picks them up too.
    (
        "033_medication_reconciliation",
        include_str!("../../../db/033_medication_reconciliation.sql"),
    ),
    // §3.3 slice 4 part 1: medication attestation floor + set-commitment fn.
    // Part 2 (overlay/projection) is a follow-on task; this include_str! auto-picks
    // it up too once appended to the same db/034 file.
    (
        "034_medication_attestation",
        include_str!("../../../db/034_medication_attestation.sql"),
    ),
    // §3.3 slice 5: dose-correction per-field patch — effective/reason columns,
    // strike-aware floor + trigger, corrected-effective winner selection (ADR-0050).
    (
        "035_medication_dose_effective_correction",
        include_str!("../../../db/035_medication_dose_effective_correction.sql"),
    ),
    // The clinical-plane seq cursor (issue #196): event_log.seq +
    // sync_state.last_seq + sync_quarantine.refused_seq. Loaded here too because a
    // real node holds event_log; without it the clinical column is missing on a node.
    (
        "036_clinical_sync_seq",
        include_str!("../../../db/036_clinical_sync_seq.sql"),
    ),
    // ADR-0052 born-sealed custody plane: node_unwrap_key / event_dek / event_clear /
    // erasure_shred_log + erasure.shred.asserted registration (issues #189/#92).
    (
        "037_born_sealed",
        include_str!("../../../db/037_born_sealed.sql"),
    ),
    // The node's recorded schema generation (issue #188): the table behind the
    // downgrade-refusal guard in connect_and_load_schema below — the first brick of
    // the ADR-0012 code plane. The generation itself is the repo-wide
    // cairn_event::schema_generation::SCHEMA_GENERATION, not a property of this
    // list's tail; the unit test below pins that this FULL list really does carry
    // the repo's newest migration.
    (
        "038_node_schema",
        include_str!("../../../db/038_node_schema.sql"),
    ),
    // #208/ADR-0057: cairn_reproject + reproject_log + the event_type index. In
    // BOTH lists: each loader's gated heal step (generation change) calls it.
    (
        "039_projection_registry",
        include_str!("../../../db/039_projection_registry.sql"),
    ),
    // db/040 (issue #216): the grade-gated ceiling helpers + t_effective_ceiling_flag +
    // born clock-confidence grade. Must land in BOTH lists (this one and cairn-sync's) —
    // this is the full list the SCHEMA_GENERATION guard test below pins against, so a
    // node started fresh at generation 40 without this entry never loads the ceiling
    // helpers Tasks 4/5 depend on.
    (
        "040_clock_confidence_grade",
        include_str!("../../../db/040_clock_confidence_grade.sql"),
    ),
    // db/041 (ADR-0059): the medication coding-system vocabulary registry + the
    // substance.coding floor check db/031's per-type check calls. cairn-sync's list
    // carries no medication files at all and legitimately lags (#284).
    (
        "041_medication_coding",
        include_str!("../../../db/041_medication_coding.sql"),
    ),
    // db/042 (ADR-0059 decision 3): the two coding-OVERLAY event types — their floor,
    // registration, projection and the coder worklist. cairn-sync's list carries no
    // medication files at all and legitimately lags (#284).
    (
        "042_medication_coding_overlay",
        include_str!("../../../db/042_medication_coding_overlay.sql"),
    ),
    // db/043 (ADR-0056 decision 4 / #266): cairn_readjudicate_deferred — the pass that
    // re-runs the classification-gated floor checks before power is granted. Must land in
    // BOTH lists (this one and cairn-sync's), unlike the medication files that legitimately
    // lag: cairn-sync loads db/020, whose door WRITES the event_deferred marker, so a
    // cairn-sync database missing this file would accumulate deferred rows that nothing
    // could ever promote (#284's drift hazard, made concrete).
    //
    // Shipping the file is necessary but not sufficient: the loader in this crate must also
    // CALL cairn_readjudicate_deferred, or the function sits unused and the markers pile up
    // anyway (PR #302 review finding F3).
    (
        "043_deferred_readjudication",
        include_str!("../../../db/043_deferred_readjudication.sql"),
    ),
    // db/044 (#288): node-local, aggregate-only UI gesture timing behind the §1.2
    // paper-parity budget. cairn-sync does not carry it and never should — it is a
    // node-local UI metric with nothing to replicate (#284 documents that the sync
    // subset legitimately lags).
    (
        "044_ui_gesture_timing",
        include_str!("../../../db/044_ui_gesture_timing.sql"),
    ),
    // db/045 (#344, ADR-0061): the `identity.registration.asserted` floor — the act that
    // brings a chart into being, its structural check, and the retained-set projection
    // whose _current view picks the EARLIEST registration (a birth act, not a standing
    // state).
    //
    // cairn-sync's subset lagged here until #345 (#284), as it still does for every
    // identity/demographic projection (db/010-019, 022-025, ...). The precedence rule ended
    // that lag for THIS file: db/005 (which that subset carries) now refuses a first event
    // that is not a registration, so a subset without this classification could never author
    // a chart at all. Both loaders therefore carry db/045 + db/047; everything else about the
    // subset's honest degradation for identity/demographic projections is unchanged (a
    // replicated event of a type it does not classify is ADMITTED and DEFERRED per ADR-0056,
    // and cairn_readjudicate_deferred promotes it once that database gains the file).
    (
        "045_patient_registration",
        include_str!("../../../db/045_patient_registration.sql"),
    ),
    // db/046 (#344, §5.8): the advisory `cairn_search_candidates` three-pass search
    // (shared identifier / exact DOB / shared name token). ADVISORY, NOT A FLOOR
    // (ADR-0014) — adds no event type and no projection, so unlike db/045 it carries no
    // twin-registry row and no cairn_projection_apply row.
    //
    // cairn-sync does NOT carry this file: its subset already omits the demographics
    // migrations (db/010-013) this function reads, so the function would have nothing to
    // query there — same "legitimately lags" discipline as every identity/demographic
    // migration noted above.
    (
        "046_patient_search",
        include_str!("../../../db/046_patient_search.sql"),
    ),
    // db/047 (#345, ADR-0061 decision 3): the other half of the precedence rule — retire the
    // unfloored `patient.created` and hand its `patient_chart` chart-birth projection to
    // `identity.registration.asserted`. The rule itself lives at its door (db/005 step 8b over
    // db/001's `cairn_patient_has_events`), so only the registry work is here.
    //
    // cairn-sync carries this file AND db/045 (its list says why): the precedence rule lives in
    // db/005, which that subset already loads, so a subset without the registration type would
    // be a door carrying a rule nothing could satisfy. The db/045 "legitimately lags" note above
    // was written before the rule existed and no longer applies to these two files.
    (
        "047_registration_precedence",
        include_str!("../../../db/047_registration_precedence.sql"),
    ),
    (
        "048_sensitivity_stream",
        include_str!("../../../db/048_sensitivity_stream.sql"),
    ),
    (
        "049_safety_projection",
        include_str!("../../../db/049_safety_projection.sql"),
    ),
    // db/050 (#460): the attachment-reference ledger + the LENIENT learner db/020 calls, so a
    // malformed rendition reference from a peer is recorded and skipped instead of refusing an
    // already-signed clinical event (which forks the event set and never releases from the pen).
    (
        "050_attachment_reference_flag",
        include_str!("../../../db/050_attachment_reference_flag.sql"),
    ),
    // db/051 (#500 slice 2c): event_custody_surviving + cairn_clinical_page — the ONE
    // definition of the shred predicate. In BOTH lists: cairn-sync's serve door SELECTs
    // from the function, so a node whose loader lags would serve from a function that
    // does not exist.
    (
        "051_clinical_capture_source",
        include_str!("../../../db/051_clinical_capture_source.sql"),
    ),
    // db/052 (#554 slice 2d): restore_actor_registry + cairn_quarantine_event — the doors a
    // disaster recovery needs. In BOTH lists: `cairn-sync`'s pull and requeue loops call the
    // pen door, so a node whose loader lags would pen through a function that does not
    // exist — and the pen is the path a REFUSED event takes, i.e. exactly the path that must
    // not fail a second time.
    (
        "052_restore_doors",
        include_str!("../../../db/052_restore_doors.sql"),
    ),
    // db/053 (#615/#608): cairn_refuse_substitution — the ONE substitution refusal all three
    // write doors share. In BOTH lists: db/005 and db/020 CALL it, and PL/pgSQL binds function
    // names at EXECUTION, not creation, so a loader that omits this file loads cleanly and then
    // fails at the first write — a total write outage, the #198 shape.
    (
        "053_substitution_guard",
        include_str!("../../../db/053_substitution_guard.sql"),
    ),
    // db/054 (ADR-0076 decision 1): cairn_person_charts + cairn_medication_duplicate_groups.
    // NODE-ONLY — cairn-sync's list legitimately lags (#284): no door it loads calls either
    // function, both being read-side helpers for the combined-read surface, not the
    // submit/apply/restore doors cairn-sync's subset exists to keep runnable standalone.
    (
        "054_person_charts",
        include_str!("../../../db/054_person_charts.sql"),
    ),
    // db/055 (ADR-0076 decision 5, R2a): backfills patient_link.attested — and, by being
    // the newest file, moves the generation to 55 so every existing node's loader heal
    // re-applies every link assertion under the attested-first order. Node list only.
    (
        "055_link_precedence_refold",
        include_str!("../../../db/055_link_precedence_refold.sql"),
    ),
    // db/056 (repair path R4, #679, ADR-0076 decision 7): the commit-time duplicate check's
    // append-only notice log, its never-failing hook on the matcher's inputs, the worker's
    // state row, and the two status reads. cairn-sync's list lags legitimately (#284).
    (
        "056_match_pending",
        include_str!("../../../db/056_match_pending.sql"),
    ),
    // db/057 (repair path R5a, #680): `match_proposal_open`, the one "still needs a human"
    // predicate the banner (and R5b's worklist) read. cairn-sync's list lags legitimately (#284).
    (
        "057_match_proposal_open",
        include_str!("../../../db/057_match_proposal_open.sql"),
    ),
    // db/058 (#726): node_schema.schema_hash, the stamp that lets an unchanged schema skip
    // the replay — and with it every DDL lock a connect used to take. Node-only; cairn-sync
    // never reads the column, so its list lags legitimately (#284).
    (
        "058_schema_replay_stamp",
        include_str!("../../../db/058_schema_replay_stamp.sql"),
    ),
    // db/059 (ADR-0081, #803): the medication withhold ("W") and its release — two event
    // types, their floor, per-event projections and local-door refusals. Node-only like every
    // medication file; cairn-sync's list lags legitimately (#284).
    (
        "059_medication_withhold",
        include_str!("../../../db/059_medication_withhold.sql"),
    ),
    // db/060 (#857): one row per stop that gave a reason, so a later stop never hides an
    // earlier stop's reason on the list. Node-only like every medication file (#284).
    (
        "060_medication_cessation_reason",
        include_str!("../../../db/060_medication_cessation_reason.sql"),
    ),
    // db/061 (GUI sign-in slice 1): the clinicians' key vault — each human's sealed seed, released
    // for one act by passphrase, never its wrapping. Node-only: the vault is local key custody,
    // not something cairn-sync serves.
    ("061_vault", include_str!("../../../db/061_vault.sql")),
    // db/062 (#898): the window's own NOLOGIN group role. Node-only, like the vault it fences off.
    (
        "062_window_role",
        include_str!("../../../db/062_window_role.sql"),
    ),
    // db/063 (GUI sign-in slice 2): the vault's enroller, re-key, judge-a-key and reseal doors.
    // Node-only, like the vault itself.
    (
        "063_vault_enrollers",
        include_str!("../../../db/063_vault_enrollers.sql"),
    ),
    // db/064 (sign-in slice 3a, ADR-0041): the text progress note's floor, projection and
    // shred hook (the hook itself lives in db/037's cairn_execute_shred).
    (
        "064_clinical_note",
        include_str!("../../../db/064_clinical_note.sql"),
    ),
    // db/065 (sign-in slice 3a): the progress-note draft store and its doors.
    (
        "065_note_draft",
        include_str!("../../../db/065_note_draft.sql"),
    ),
    // db/066 (sign-in slice 3b-1): a draft becomes a sequence of writers' parts; the move and
    // staff-directory doors. Replaces db/065's three draft doors.
    (
        "066_note_draft_parts",
        include_str!("../../../db/066_note_draft_parts.sql"),
    ),
    // db/067 (sign-in slice 3b-2a): the site's quarantine policy and the door that commits an
    // overdue draft unsigned (db/065 gains note_draft_spent.by_timer in place).
    (
        "067_note_draft_commit",
        include_str!("../../../db/067_note_draft_commit.sql"),
    ),
    // db/068 (sign-in slice 3b-2b, ADR-0089 decision 15): the audited discard of a draft note —
    // its type, floor, projection (read only for the marker) and shred hook (db/037, in place).
    (
        "068_clinical_note_discard",
        include_str!("../../../db/068_clinical_note_discard.sql"),
    ),
    // db/069 (sign-in slice 3b-2b): the discard door, which applies "only your own writing" and
    // consumes the draft (db/065's trigger then ties the spend to an event signed by the
    // discarder's key; db/066's save and take answer 'discarded'; db/044 gains 'note-discard').
    (
        "069_note_draft_discard",
        include_str!("../../../db/069_note_draft_discard.sql"),
    ),
    // db/070 (sign-in slice 3c-1): "Add to this note" — the addendum draft's save door and its
    // target reader (note_draft.addendum_to lives in db/065; the same-chart floor rule in db/064).
    (
        "070_note_addendum",
        include_str!("../../../db/070_note_addendum.sql"),
    ),
    // db/071 (sign-in slice 3c-2): the later vouch for a note part — its floor, projection and
    // the reader doors (db/037 scrubs its rows on a shred; db/044 gains 'note-sign-off').
    (
        "071_clinical_note_attestation",
        include_str!("../../../db/071_clinical_note_attestation.sql"),
    ),
    // db/072 (sign-in slice 3c-3a): staff supervision — the signed act door over the six
    // supervision ops db/004 appends (link/unlink a supervisor, require/lift co-signing,
    // grant/withdraw the assigner right), its console twin, and the record and staff readers.
    (
        "072_supervision",
        include_str!("../../../db/072_supervision.sql"),
    ),
    // db/073 (sign-in slice 3c-3c): the person menu's two read doors — everyone the menu may name
    // (with every key each ever held) and the open drafts by writer.
    (
        "073_person_menu",
        include_str!("../../../db/073_person_menu.sql"),
    ),
    // db/074 (allergy slice 1): the allergy list's two streams — floor, projections and shred
    // hook (the hook itself lives in db/037's cairn_execute_shred).
    (
        "074_clinical_allergy",
        include_str!("../../../db/074_clinical_allergy.sql"),
    ),
    // db/075 (allergy slice 2): the two allergy overlays — a de-label by challenge and an
    // entered-in-error withdrawal — floor, projections (the shred hook lives in db/037). The
    // third overlay, a correction, is db/074's entry with a `correction-of` ref.
    (
        "075_allergy_overlays",
        include_str!("../../../db/075_allergy_overlays.sql"),
    ),
    // db/076 (allergy slice 3): the drug read door — the ONE file that reads the optional,
    // co-resident drugref schema (availability, the pick's search, the medication check's facts).
    // Its functions answer nothing when drugref is absent or unreadable, and the facts door can
    // RAISE over a partly readable drugref: callers map that to "no drug list".
    (
        "076_drug_read_door",
        include_str!("../../../db/076_drug_read_door.sql"),
    ),
    // db/077 (charting slice 1a): the charting keys on a medication assertion — charted_as,
    // route, strength, components, warning_override — and their floor (§1).
    (
        "077_medication_charting",
        include_str!("../../../db/077_medication_charting.sql"),
    ),
    // db/078 (batch charting slice 1): the per-writer medication draft list store.
    (
        "078_medication_draft_list",
        include_str!("../../../db/078_medication_draft_list.sql"),
    ),
    // db/079 (batch charting slice 2a): the floor for a line's source_detail ("From:") and why.
    (
        "079_medication_versions",
        include_str!("../../../db/079_medication_versions.sql"),
    ),
    // db/080 (batch charting slice 2b): settling a set-aside version — the restore's floor.
    (
        "080_medication_version_settle",
        include_str!("../../../db/080_medication_version_settle.sql"),
    ),
    // db/081 (batch charting slice 3): the site's medication warning threshold (console-only).
    (
        "081_medication_warning_policy",
        include_str!("../../../db/081_medication_warning_policy.sql"),
    ),
    // db/082 (charting slice 2): a stat dose given — the given and its "entered in error" strike
    // (floors and projections), the per-stop lock and cairn_medication_cessation_voided.
    (
        "082_medication_given",
        include_str!("../../../db/082_medication_given.sql"),
    ),
    // db/083 (#909 slice A): the terminal service's role, the registration request queue, and
    // the per-draft failed-commit fact.
    (
        "083_terminal_service",
        include_str!("../../../db/083_terminal_service.sql"),
    ),
    // db/084 (#909 slice B): the terminal trust set, the gateway record, and the registration
    // turn (a row lock only the service and the owner can take).
    (
        "084_terminal_gateway",
        include_str!("../../../db/084_terminal_gateway.sql"),
    ),
    // db/085 (#909 slice C1): the window floor, stamped beside the generation.
    (
        "085_window_floor",
        include_str!("../../../db/085_window_floor.sql"),
    ),
    // db/086 (#909 slice C2): the node's release store and the window's three read-only doors.
    (
        "086_release_store",
        include_str!("../../../db/086_release_store.sql"),
    ),
    // db/087 (#1021): the verified attesters of many parts in one call, for the note reads.
    (
        "087_note_vouched_attesters",
        include_str!("../../../db/087_note_vouched_attesters.sql"),
    ),
    // db/088 (#1219, ADR-0115): is a chart of a synthetic patient, and do two charts
    // straddle that line. Re-declares db/016's veto and db/054's chart set to ask it.
    (
        "088_synthetic_patient",
        include_str!("../../../db/088_synthetic_patient.sql"),
    ),
    // db/089 (#1227, ADR-0117): the matcher's table writes are cairn_matcher's, never
    // cairn_agent's (every window login inherits it); the window's proposal doors.
    (
        "089_matcher_role",
        include_str!("../../../db/089_matcher_role.sql"),
    ),
    // db/090 (#1219, ADR-0115): the window's door for registering a TRAINING patient, and the
    // claim that carries its mark to the terminal service. db/083's own claim is narrowed so a
    // service built before the mark never registers a training request as a real patient.
    (
        "090_training_registration",
        include_str!("../../../db/090_training_registration.sql"),
    ),
    // db/091 (#1219, #1226, ADR-0118): reattribution slice 2. The event that moves a whole note
    // to another chart, its floor, the overlay's applier and the generic re-fold. The overlay
    // table and the one function every projection site calls are db/005's.
    (
        "091_reattribution",
        include_str!("../../../db/091_reattribution.sql"),
    ),
    // db/092 (#1219, ADR-0119): reattribution slice 3's countersigner right. A superuser grants
    // it (grant-countersigner / withdraw-countersigner, db/004); the countersign door asks
    // cairn_countersigner_standing. The window's token door and the owner's console door.
    (
        "092_countersigner",
        include_str!("../../../db/092_countersigner.sql"),
    ),
    // db/093 (#1219, ADR-0118/0119): a `needs` 1 move waits for its countersign. The two
    // follow-up types and their floor, their tables, the per-move lock, THE in-effect rule
    // db/091's applier asks, the countersign's applier, and the withdraw's applier, which undoes
    // a move a peer had applied.
    (
        "093_reattribution_countersign",
        include_str!("../../../db/093_reattribution_countersign.sql"),
    ),
    // db/094 (#1219, ADR-0118/0119): this node's own doors for a move's tier and its
    // follow-ups. `cairn_reattribution_needs` (the move door refuses a move stating fewer
    // countersignatures than it computes; the CLI reads it before signing, and the window will,
    // slice 5) and the local door for a countersign or a withdraw.
    (
        "094_reattribution_doors",
        include_str!("../../../db/094_reattribution_doors.sql"),
    ),
    // db/095 (#1219, ADR-0118 decision 1): `cairn_statement_of`, the one definition of the whole
    // statement an event belongs to (a note, an allergy line, a "none known", a demographic
    // entry), which the move door, the countersign door and the CLI read.
    (
        "095_reattribution_streams",
        include_str!("../../../db/095_reattribution_streams.sql"),
    ),
    // db/096 (#1219, ADR-0118 decision 1): the medication LINE (every event of one restore
    // lineage on a chart), which db/095's `cairn_statement_of` reads for a medication event.
    (
        "096_reattribution_medication",
        include_str!("../../../db/096_reattribution_medication.sql"),
    ),
    // db/097 (#1219; a new file by CONTRIBUTING's migration checklist): the window's
    // reattribution doors, first the statement read `move_statement` starts from, so the CLI and
    // the window move by one path.
    (
        "097_reattribution_window",
        include_str!("../../../db/097_reattribution_window.sql"),
    ),
    // db/098 (#1305; a new file by CONTRIBUTING's migration checklist): the window's read of the
    // marks a move leaves when it was declined, or countersigned and then withdrawn, or is in
    // effect here with no countersignature that counts; and the overlay's `by_event` index.
    (
        "098_reattribution_exception_marks",
        include_str!("../../../db/098_reattribution_exception_marks.sql"),
    ),
    // db/099 (#1302; a new file for the same reason as db/098): the window's read of what a person
    // entered on a record's charts in the last 24 h, whole statement by whole statement, and why
    // each can or cannot move.
    (
        "099_reattribution_sheet",
        include_str!("../../../db/099_reattribution_sheet.sql"),
    ),
];

/// Name a database connection for a log line, without ever echoing the connection string.
/// **Pure.**
///
/// The connection task inside [`connect`] is the only place a mid-session connection death
/// is ever reported, and a node routinely holds several connections at once — the boot
/// connection, one per pull cycle, one per served session. A line saying only "the
/// connection died" leaves an operator unable to tell a transient per-cycle reconnect from
/// the daemon's own connection going away.
///
/// What it must NOT do is print the connection string, which can carry a password (the same
/// rule [`connect`]'s own error obeys). So the string is parsed and nothing but the database
/// name plus the first host and port is rendered back. The host and the port come from two
/// independent accessors: `tokio_postgres` enforces their pairing at connect time (one port,
/// or one per host), so `first()`/`first()` pairs correctly for any string that can actually
/// connect — but a string with no explicit `port=` labels as `<no port>` even though the
/// connection really goes to 5432.
///
/// A string that will not parse degrades to a fixed phrase rather than falling back to the
/// raw input. Note the label is built EAGERLY on every SUCCESSFUL connect (so the spawned
/// task owns it and needs no borrow), not lazily on failure — but a connection string that
/// got this far and still will not re-parse is by definition the suspect thing.
///
/// **Known limit, stated rather than hidden:** two concurrent connections to the same
/// database produce the same label. They also say the same true thing, and a serial number
/// would only mean something if opens were logged too — which would put a line in the log
/// for every healthy cycle in order to sharpen one failure line.
pub fn connection_label(conn: &str) -> String {
    match conn.parse::<tokio_postgres::Config>() {
        Ok(cfg) => label_of(&cfg),
        Err(_) => "the database (connection string unparseable)".to_string(),
    }
}

/// [`connection_label`] of an already-parsed config. Pure.
fn label_of(cfg: &tokio_postgres::Config) -> String {
    let db = cfg.get_dbname().unwrap_or("<no dbname>");
    let host = match cfg.get_hosts().first() {
        Some(tokio_postgres::config::Host::Tcp(h)) => h.clone(),
        Some(tokio_postgres::config::Host::Unix(path)) => path.display().to_string(),
        None => "<no host>".to_string(),
    };
    let port = cfg
        .get_ports()
        .first()
        .map(|p| p.to_string())
        .unwrap_or_else(|| "<no port>".to_string());
    format!("{db}@{host}:{port}")
}

/// How many WARNING notices the server has sent this process, on every connection [`open`]
/// opened (#585). Read with [`warnings_seen`].
static WARNINGS_SEEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The number of WARNING notices received since the process started (#585).
///
/// A WARNING from the floor is a success that admitted less than it was asked to — db/020's
/// lenient custody arms admit a sealed event WITHOUT custody, raise one, and return OK — so
/// it can never be seen in a statement's result. Before #585 nothing read notices at all and
/// every one of them went nowhere; this count is the observable half of the fix (the other
/// is the stderr line `report_notice` prints).
pub fn warnings_seen() -> u64 {
    WARNINGS_SEEN.load(std::sync::atomic::Ordering::Relaxed)
}

/// Report one notice a connection received: a WARNING is counted and logged with the
/// connection's label; anything milder is dropped, because the schema replay every connect
/// runs emits a NOTICE per `CREATE … IF NOT EXISTS` it skips, and logging those would bury
/// the WARNINGs that matter: the floor's own (`grep 'RAISE WARNING' db/`). The server raises
/// a few itself too — a `ROLLBACK` with no transaction open, which `replay_wait`'s lock-timeout
/// retry sends, is one — and those are logged and counted as well: rare, and true.
fn report_notice(label: &str, notice: &tokio_postgres::error::DbError) {
    if notice.parsed_severity() != Some(tokio_postgres::error::Severity::Warning) {
        return;
    }
    WARNINGS_SEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    eprintln!("db: {label} raised a WARNING: {}", notice.message());
}

/// The sentence a dying connection leaves behind. **Pure**, so the line an operator reads
/// is pinned by `tests/db_diagnosis.rs` rather than being reachable only by killing a
/// backend mid-session (PR #478 review, finding 11: the behaviour shipped with a tested
/// label and an untested LINE, so reverting the arm below to `let _ = connection.await;`
/// left the whole workspace green).
pub fn connection_ended_line(label: &str, e: &tokio_postgres::Error) -> String {
    format!(
        "db: the connection to {label} ended: {}",
        legible_db_error(e)
    )
}

/// Why [`connect`] failed: the legible line an operator reads, plus the SQLSTATE the server
/// answered with, if it answered at all (#880), and whether the client library refused on its
/// own (#884).
///
/// Both are kept so a caller can tell a REFUSED connection (a rejected password, a dropped
/// database, a password the connection string lacks: retrying cannot help until an operator
/// acts) from one that could not be reached (an outage: the next try may work). Reach them with
/// `err.downcast_ref::<ConnectFailed>()`.
///
/// It deliberately has no `source()`. The text has already rendered the whole
/// `tokio_postgres::Error`, and a source would make anyhow's `{:?}` (what `main` prints) list
/// the server's message a second time, without its `[SQLSTATE]`.
#[derive(Debug)]
pub struct ConnectFailed {
    text: String,
    sqlstate: Option<String>,
    refused_by_client: bool,
}

impl ConnectFailed {
    /// The SQLSTATE the server answered with; `None` when no server answered (a refused
    /// socket, an unresolvable host), the connection string did not parse, or the client
    /// library refused on its own ([`refused_by_client`](Self::refused_by_client)).
    pub fn sqlstate(&self) -> Option<&str> {
        self.sqlstate.as_deref()
    }

    /// Did tokio-postgres itself give up for a reason retrying cannot change (#884)? A password
    /// the server asks for but the connection string lacks, an authentication method or SCRAM
    /// exchange it cannot complete, a configuration it cannot use. These carry no SQLSTATE, so
    /// without this flag a caller would read them as an outage.
    pub fn refused_by_client(&self) -> bool {
        self.refused_by_client
    }

    /// The terminal's pinned link refused on its own (#909 slice B): the gateway did not admit
    /// this terminal, the node presented a key other than the pinned one, or the server is not a
    /// Cairn gateway at all. None changes on a retry, so it is a client refusal (an operator must act), with no SQLSTATE: no server
    /// answered in Postgres's protocol. `message` must not carry the connection string.
    pub(crate) fn refused_by_link(message: String) -> Self {
        Self {
            text: message,
            sqlstate: None,
            refused_by_client: true,
        }
    }
}

/// Is `kind` (a `tokio_postgres::Error`'s own `Display`, its category) one the client raises
/// for a deterministic refusal (#884)? tokio-postgres's `Kind` is private, so its rendered
/// words are all there is; `tests/db_diagnosis.rs` drives the real library to pin them.
/// `Io`, `Connect`, `Timeout` and `Closed` are left out: the next try may get through. Pure.
fn client_refusal(kind: &str) -> bool {
    [
        "authentication error",
        "invalid configuration",
        "invalid connection string",
    ]
    .contains(&kind)
}

impl From<&tokio_postgres::Error> for ConnectFailed {
    fn from(e: &tokio_postgres::Error) -> Self {
        Self {
            text: format!("connecting to the database: {}", legible_db_error(e)),
            sqlstate: e.as_db_error().map(|db| db.code().code().to_string()),
            refused_by_client: client_refusal(&e.to_string()),
        }
    }
}

impl std::fmt::Display for ConnectFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

impl std::error::Error for ConnectFailed {}

/// Open a connection to the node's database.
///
/// Every error is a [`ConnectFailed`] (reach it with `downcast_ref`), and must stay one: the
/// window's reopen reads its SQLSTATE and `refused_by_client` to tell a refusal from an outage
/// (#880, #884). Re-wrapping it as text, or as another error's `source`, would quietly make
/// every refusal read as an outage.
pub async fn connect(conn: &str) -> anyhow::Result<Client> {
    connect_with_task(conn).await.map(|(client, _task)| client)
}

/// [`connect`], also handing back the connection task's [`AbortHandle`](tokio::task::AbortHandle).
///
/// Aborting the task closes the client once the runtime drops it (soon, not at the call): a
/// query in flight then fails `connection closed`, as after a server hang-up. The SERVER is not
/// told, so its backend runs on until it next writes to the socket. The window's watchdog uses
/// it to cut off a command that holds its one connection too long on a link that died silently
/// (#875 option 2), and keeps its own mark and ends the old backend for both reasons. Every
/// other caller wants [`connect`], which drops the handle (the task then runs until the client
/// goes). Every error is a [`ConnectFailed`], as [`connect`]'s is, and must stay one.
pub async fn connect_with_task(conn: &str) -> anyhow::Result<(Client, tokio::task::AbortHandle)> {
    // The connection string is NEVER echoed into the error — it can carry a password.
    // What the operator needs is the reason, and it arrives by two different routes.
    // A server that ANSWERED sends a `DbError` (`database "x" does not exist` [3D000],
    // `password authentication failed` [28P01]) — that is the half `Display` renders as
    // the useless "db error". A server that did not answer AT ALL — a refused socket, an
    // unresolvable host — sends no `DbError`, and `Display` renders every one of those
    // as "error connecting to server": a category, not a diagnosis. `legible_db_error`
    // covers both, the second by walking `source()` for the errno (issue #467; the second
    // half added by the PR #472 review, which caught that this door — where the
    // no-`DbError` failures overwhelmingly live — was the one it served worst).
    let legible = |e: tokio_postgres::Error| anyhow::Error::new(ConnectFailed::from(&e));
    let cfg: tokio_postgres::Config = conn.parse().map_err(legible)?;
    open(cfg, NoTls).await.map_err(legible)
}

/// Connect with `cfg` over `tls` and spawn the connection's task: the one door every link opens
/// through, the local one ([`connect_with_task`], `NoTls`) and the terminal's pinned one
/// (`terminal_link::connector`), so each gets the #875 dead-peer settings and the logged death.
///
/// It hands back the raw `tokio_postgres::Error` so each caller words it: the pinned link must
/// read the TLS failure inside it (a refused terminal, a pin mismatch) before it becomes a
/// [`ConnectFailed`], whose text drops the error's source.
pub(crate) async fn open<T>(
    mut cfg: tokio_postgres::Config,
    tls: T,
) -> Result<(Client, tokio::task::AbortHandle), tokio_postgres::Error>
where
    T: tokio_postgres::tls::MakeTlsConnect<tokio_postgres::Socket>,
    T::Stream: Send + 'static,
{
    // #875: probe for a peer that vanished silently, so a dead socket closes the client
    // instead of hanging the next query (see the `cairn-db-keepalive` crate).
    cairn_db_keepalive::detect_dead_peers(&mut cfg);
    let (client, connection) = cfg.connect(tls).await?;
    // #474 item 4: this task is the ONLY place a mid-session connection death is ever
    // reported (a watchdog cut-off, #875, is logged by the window's watchdog: an aborted task
    // runs nothing), and `let _ = connection.await;` hid every one of them. The deaths that
    // arrive as an `ErrorResponse` carry a real SQLSTATE — `FATAL: terminating connection
    // due to administrator command`, a server restart, an
    // `idle_in_transaction_session_timeout` — and for THOSE the reason was delivered HERE
    // and dropped on the floor, which is *why* a client afterwards can only say
    // `connection closed`: `Kind::Closed`'s `source()` is genuinely `None`. No amount of
    // work in `legible_db_error` can recover it; it has to be logged where it arrives.
    //
    // An ABRUPT death (OOM-kill, SIGKILL) carries no reason at all: the
    // socket simply EOFs and this line says `connection closed` too. That is still more
    // than the label-less silence it replaces — it names WHICH connection and WHEN — but
    // an operator told "the reason arrives here" would be puzzled by it otherwise.
    // A SILENT death (a pulled cable, a powered-off host) sends not even an EOF: it
    // arrives here only once the keepalives above give up, as a timed-out I/O error (#875).
    // A TLS teardown is among the causes only for the terminal's pinned link; the local link
    // is opened `NoTls` (PR #478 review, finding 11).
    //
    // A clean close returns `Ok(())` — it happens whenever the client is dropped — so a
    // healthy node logs nothing here and the line is never noise.
    //
    // The task drives the connection message by message rather than `.await`ing it, because
    // the `Future` impl hands every server notice to the `log` crate, which nothing in this
    // tree initialises, so in practice it threw them away (#585): that is how db/020's
    // admit-without-custody WARNINGs reached nobody. Each notice is handed to
    // [`report_notice`] here, BEFORE the messages behind it are routed to the client, so a
    // WARNING is counted by the time the statement that raised it returns. Ending is the same
    // as the `Future`'s: `None` is a clean close, an `Err` is the death logged below.
    let label = label_of(&cfg);
    let mut connection = connection;
    let task = tokio::spawn(async move {
        let ended = std::future::poll_fn(|cx| loop {
            match connection.poll_message(cx) {
                Poll::Ready(Some(Ok(AsyncMessage::Notice(notice)))) => {
                    report_notice(&label, &notice)
                }
                // A LISTEN notification: nothing here subscribes, and the `Future` dropped them too.
                Poll::Ready(Some(Ok(_))) => {}
                Poll::Ready(Some(Err(e))) => return Poll::Ready(Err(e)),
                Poll::Ready(None) => return Poll::Ready(Ok(())),
                Poll::Pending => return Poll::Pending,
            }
        })
        .await;
        if let Err(e) = ended {
            eprintln!("{}", connection_ended_line(&label, &e));
        }
    });
    Ok((client, task.abort_handle()))
}

/// Is `role` a conservative, safe-to-interpolate PostgreSQL identifier?
///
/// Identifiers cannot be bind parameters, so a runtime role name is interpolated
/// directly into DDL — this is the SQL-injection floor for [`provision_runtime_role`].
/// We accept only lowercase ASCII letters, digits, and underscores, starting with a
/// letter or underscore, length 1..=63 (PostgreSQL identifiers are <= 63 bytes).
/// Lowercase-only keeps the charset tight and matches Postgres' unquoted-identifier
/// folding, so there is never a quoting ambiguity. Pure (no DB) so it is unit-testable.
pub fn is_safe_role_ident(role: &str) -> bool {
    !role.is_empty()
        && role.len() <= 63
        && role
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && role.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
}

/// Provision the unprivileged runtime login role and grant it `cairn_node`.
///
/// The in-DB submit/admission floor (`db/007`) only *binds* a connection that is
/// neither superuser nor table owner — a superuser raw-INSERTs around the gate. So
/// the "enforced in Postgres" guarantee holds iff the daemon connects as a login
/// role that merely *inherits* `cairn_node` (which is NOLOGIN). This is the one DDL
/// step that creates that role; run it once, with owner privileges, then point the
/// runtime `--conn`/`CAIRN_CONN` at `user=<role>`. `status` then reports
/// `db_floor ENFORCED`.
///
/// Idempotent: re-running is a no-op (the role is created only if absent, and the
/// GRANT is harmless to repeat). The role is created with LOGIN and NO password —
/// fine for a local-socket/trust deployment; a networked deployment should `ALTER
/// ROLE … PASSWORD` afterwards (we never embed a secret here).
///
/// Precondition: the schema must already be loaded (the `cairn_node` group role is
/// created by `db/007`). Run this *after* `init` / `connect_and_load_schema`; on a
/// fresh database it fails with a legible "load the schema first" error rather than a
/// raw catalog error from the GRANT.
pub async fn provision_runtime_role(client: &Client, role: &str) -> anyhow::Result<()> {
    // Identifiers cannot be passed as bind parameters, so this name is interpolated
    // into DDL. Reject anything but a conservative identifier charset to close the
    // SQL-injection door rather than trusting the caller (defence in depth — the
    // CLI also constrains it). PostgreSQL identifiers are <= 63 bytes.
    if !is_safe_role_ident(role) {
        anyhow::bail!(
            "invalid runtime role name {role:?}: use lowercase letters, digits, and underscores \
             (starting with a letter or underscore), max 63 chars"
        );
    }
    // Precondition: the `cairn_node` group role must exist (created by the schema
    // load). Without it the GRANT below fails with an opaque catalog error; check
    // first so the operator gets an actionable message ("load the schema / run init").
    let cairn_node_exists: bool = client
        .query_one(
            "SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'cairn_node')",
            &[],
        )
        .await
        .map_err(|e| anyhow::anyhow!("probing for the cairn_node role: {}", legible_db_error(&e)))?
        .get(0);
    if !cairn_node_exists {
        anyhow::bail!(
            "the `cairn_node` group role does not exist: load the schema first \
             (run `cairn-node init`, or connect_and_load_schema) before provisioning a runtime role"
        );
    }
    // CREATE ROLE has no IF NOT EXISTS, so guard with a catalog check; the name is
    // safe to interpolate after the charset gate above.
    let ddl = format!(
        "DO $$ BEGIN \
           IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = '{role}') THEN \
             CREATE ROLE {role} LOGIN; \
           END IF; \
         END $$; \
         GRANT cairn_node TO {role};"
    );
    client.batch_execute(&ddl).await.map_err(|e| {
        anyhow::anyhow!("provisioning runtime role {role}: {}", legible_db_error(&e))
    })?;
    Ok(())
}

/// The schema generation this binary carries — the repo-wide constant, NOT a value
/// derived from this loader's own list. Both write doors (this full replay and
/// cairn-sync's deliberate SUBSET replay) must report the SAME generation for one
/// git build, and the subset may legitimately lag behind db/'s newest file — so a
/// per-list derivation would make the two doors disagree the moment a node-only
/// migration lands, and the #188 guard would start refusing healthy databases (see
/// `cairn_event::schema_generation` module docs for the full argument). Two guards
/// keep the constant honest: cairn-event's fs-derived test (constant == newest
/// db/*.sql) and this crate's unit test (this FULL list embeds that newest file).
pub fn embedded_schema_version() -> i32 {
    cairn_event::schema_generation::SCHEMA_GENERATION
}

/// The `loader_build` this loader stamps into `node_schema`. Every binary that links this
/// crate's loader (cairn-node, the reference window, …) stamps the same string, because
/// `env!` is evaluated here, in cairn-node — and they all replay the same embedded list.
/// cairn-sync stamps its own name, which is how a gated connect tells its subset stamp apart.
pub(crate) const LOADER_BUILD: &str =
    concat!(env!("CARGO_PKG_NAME"), " ", env!("CARGO_PKG_VERSION"));

/// The sha2-256 of exactly the migration texts this binary replays, in order (#726). See
/// `cairn_event::schema_generation::schema_content_hash` for the encoding and for why it is
/// a content hash rather than the generation number.
pub fn embedded_schema_hash() -> [u8; 32] {
    cairn_event::schema_generation::schema_content_hash(SCHEMA.iter().copied())
}

/// What the last successful loader recorded in `node_schema` (db/038, db/058).
///
/// `schema_hash` is `None` both for a row stamped before db/058 and for one whose hash was
/// cleared — the two mean the same thing to the gate: "do not trust it, replay".
#[derive(Debug, Clone, PartialEq)]
pub struct SchemaStamp {
    pub version: i32,
    pub loader_build: String,
    pub schema_hash: Option<Vec<u8>>,
    /// The window floor (db/085) — `None` unless it was written for THIS stamp's version
    /// (cairn-sync restamps the version without touching it) or the columns do not exist yet.
    pub window_floor: Option<WindowFloor>,
}

/// The oldest window generation this stamped schema still serves, and what an older window
/// would miss (db/085; `cairn_event::schema_generation::WINDOW_FLOOR_LEDGER`).
#[derive(Debug, Clone, PartialEq)]
pub struct WindowFloor {
    pub floor: i32,
    pub reason: Option<String>,
}

/// May this connect skip the file replay? (#726) **Pure.**
///
/// Only when the database says that THIS loader, at THIS generation, last replayed EXACTLY
/// these files. Each condition closes a distinct hole:
///   * `version` — the generation guard's own number; a heal is owed on a change (ADR-0057);
///   * `loader_build` — cairn-sync's `init` stamps its own name after replaying only its
///     subset, and its ON CONFLICT update leaves our hash column untouched; without this
///     check that stale hash would vouch for files cairn-sync never replayed;
///   * `schema_hash` — any byte of any migration differing, including an in-place edit of a
///     function body that bumps no generation.
///
/// No stamp (fresh database, a hand-loaded rig) or a NULL hash means replay. Every doubt
/// resolves toward replaying: a needless replay costs locks for a moment, a wrongly skipped
/// one would leave a stale safety floor in place.
pub fn replay_can_be_skipped(
    stamp: Option<&SchemaStamp>,
    embedded_version: i32,
    loader_build: &str,
    embedded_hash: &[u8],
) -> bool {
    match stamp {
        Some(s) => {
            s.version == embedded_version
                && s.loader_build == loader_build
                && s.schema_hash.as_deref() == Some(embedded_hash)
        }
        None => false,
    }
}

/// Is the installed cairn_pgx the one the last replay ran against? (#908) **Pure.**
///
/// The files are not the whole schema. Reinstalling the extension, its only upgrade path —
/// `DROP EXTENSION cairn_pgx CASCADE; CREATE EXTENSION cairn_pgx;` — recreates its functions
/// with PostgreSQL's default PUBLIC EXECUTE (undoing db/061's REVOKE on the unthrottled
/// `cairn_vault_unseal`) and drops whatever depended on them, yet leaves every file, and so the
/// hash [`replay_can_be_skipped`] checks, unchanged. Each value (db/058's `pgx_extension`) is
/// `<pg_extension oid> <extversion>`: a reinstall mints a new OID even at the same version.
///
/// True only when both are known and equal. A NULL record (stamped before the column existed) or
/// no extension at all resolves toward replaying, like every other doubt the gate meets.
pub fn pgx_unchanged_since_stamp(recorded: Option<&str>, installed: Option<&str>) -> bool {
    recorded.is_some() && recorded == installed
}

/// The installed cairn_pgx's identity, and the one the stamp recorded (`None` when `stamped` is
/// false: a database with no stamp row replays anyway, and may not even have the table). Read
/// through `to_jsonb` for the same reason [`read_schema_stamp`] reads the hash that way: a
/// database stamped before the column existed must read NULL, not fail at plan time.
async fn read_pgx_identity(
    client: &Client,
    stamped: bool,
) -> anyhow::Result<(Option<String>, Option<String>)> {
    let installed: Option<String> = client
        .query_one(
            "SELECT (SELECT oid::text || ' ' || extversion FROM pg_extension \
                      WHERE extname = 'cairn_pgx')",
            &[],
        )
        .await
        .map_err(|e| anyhow::anyhow!("reading the installed cairn_pgx: {}", legible_db_error(&e)))?
        .get(0);
    let recorded: Option<String> = if stamped {
        client
            .query_one(
                "SELECT (SELECT to_jsonb(n) ->> 'pgx_extension' FROM node_schema n)",
                &[],
            )
            .await
            .map_err(|e| {
                anyhow::anyhow!(
                    "reading the cairn_pgx the schema was replayed against: {}",
                    legible_db_error(&e)
                )
            })?
            .get(0)
    } else {
        None
    };
    Ok((installed, recorded))
}

/// Test-support (and an operator's lever): make the NEXT `connect_and_load_schema` on this
/// database replay every migration, by clearing the recorded hash (#726). A no-op on a
/// database without `node_schema` or without the db/058 column, which replay anyway.
///
/// `test_serial_guard` calls it, so every DB-gated test still starts from a full replay as it
/// always did — a test can never inherit a schema a previous test sabotaged. A test that
/// changes the schema and then reconnects within ITSELF, expecting the replay to repair it,
/// calls this first, exactly as a real upgrade arrives with a different hash.
pub async fn force_schema_replay(client: &Client) -> anyhow::Result<()> {
    client
        .batch_execute(
            "DO $$ BEGIN
               IF EXISTS (SELECT 1 FROM pg_attribute
                           WHERE attrelid = to_regclass('public.node_schema')
                             AND attname = 'schema_hash' AND NOT attisdropped) THEN
                 EXECUTE 'UPDATE node_schema SET schema_hash = NULL';
               END IF;
             END $$;",
        )
        .await
        .map_err(|e| anyhow::anyhow!("clearing the schema replay stamp: {}", legible_db_error(&e)))
}

/// Replay ONE migration body, naming it and the server's reason if it fails.
///
/// Pulled out of [`connect_and_load_schema`]'s replay loop and made public for one
/// reason: this composition IS the acceptance criterion of issue #467 — *a schema-load
/// failure names the migration, the SQLSTATE and the server's message + DETAIL* — and a
/// three-line loop body cannot be tested. As a named door it can be driven with a
/// deliberately failing body, which is what `tests/db_diagnosis.rs` does.
///
/// It is otherwise exactly the loop body it replaces: one `batch_execute`, one wrapping.
/// The migration NAME is what turns a wall of SQL into a place to look, so it leads.
pub async fn load_migration(client: &Client, name: &str, sql: &str) -> anyhow::Result<()> {
    client
        .batch_execute(sql)
        .await
        .map_err(|e| anyhow::anyhow!("loading {name}: {}", legible_db_error(&e)))
}

/// Read what the last loader recorded in `node_schema` (db/038, db/058), without loading
/// anything. `None` is a database never stamped (fresh, hand-loaded, or pre-#188).
///
/// Shared by [`connect_and_load_schema`] (to decide whether to replay) and by the reference
/// window (to CHECK the stamp, since its own login cannot replay DDL, #898).
pub async fn read_schema_stamp(client: &Client) -> anyhow::Result<Option<SchemaStamp>> {
    // Two round-trips, not one CASE: SQL references to node_schema are checked at
    // plan time, so a single statement naming the table errors on a database that
    // does not have it yet (fresh, or pre-#188) — exactly the databases that must
    // pass the guard.
    let table_exists: bool = client
        .query_one("SELECT to_regclass('public.node_schema') IS NOT NULL", &[])
        .await
        .map_err(|e| {
            anyhow::anyhow!(
                "probing for the node_schema table: {}",
                legible_db_error(&e)
            )
        })?
        .get(0);
    // query_opt: an absent ROW (never stamped — hand-loaded rig) is a legitimate
    // "generation unknown", but a real query error must still fail loudly.
    //
    // The hash is read through `to_jsonb(n)`, not by column name: on a database stamped
    // before db/058 the `schema_hash` column does not exist yet, and naming it would fail at
    // plan time — on exactly the databases that must replay to gain it. A missing key reads
    // NULL, which the gate treats as "replay". jsonb renders bytea as `\x<hex>`.
    let stamp: Option<SchemaStamp> = if table_exists {
        client
            .query_opt(
                "SELECT version, loader_build, \
                        decode(substr(to_jsonb(n) ->> 'schema_hash', 3), 'hex'), \
                        (to_jsonb(n) ->> 'window_floor')::int, \
                        to_jsonb(n) ->> 'window_floor_reason', \
                        (to_jsonb(n) ->> 'window_floor_for')::int \
                   FROM node_schema n",
                &[],
            )
            .await
            .map_err(|e| {
                anyhow::anyhow!(
                    "reading the recorded schema generation: {}",
                    legible_db_error(&e)
                )
            })?
            .map(|row| {
                let version: i32 = row.get(0);
                // Trust the floor only when it was written for this very version (db/085).
                let floor: Option<i32> = row.get(3);
                let floor_for: Option<i32> = row.get(5);
                SchemaStamp {
                    version,
                    loader_build: row.get(1),
                    schema_hash: row.get(2),
                    window_floor: floor.filter(|_| floor_for == Some(version)).map(|floor| {
                        WindowFloor {
                            floor,
                            reason: row.get(4),
                        }
                    }),
                }
            })
    } else {
        None
    };
    Ok(stamp)
}

/// Why a database in `server_encoding` cannot hold a Cairn record, or `None` if it can.
/// **Pure.**
///
/// Cairn stores names, addresses and notes as text and its migrations are written in UTF-8.
/// A database created under a `C` locale gets the `SQL_ASCII` encoding, which performs no
/// conversion and no validation: the first migration with a non-ASCII character fails with
/// `conversion between UTF8 and SQL_ASCII is not supported`, naming `005_submit` and nothing
/// an operator can act on. Worse would be an encoding that DID load (LATIN1, say): a name
/// outside it could then not be stored at all, at a registration desk, months later. So the
/// refusal is made here, before any file is replayed, and says what to do.
///
/// The comparison ignores case because `SHOW server_encoding` reports `UTF8` while
/// `createdb -E` accepts `utf8`, `UTF-8` and `Unicode`; only the server's own spelling
/// reaches this function, and being strict about its case would buy nothing.
pub fn encoding_refusal(server_encoding: &str) -> Option<String> {
    if server_encoding.eq_ignore_ascii_case("UTF8") {
        return None;
    }
    Some(format!(
        "refusing to load the schema: this database's encoding is {server_encoding}, and Cairn \
         needs UTF8 (names, addresses and notes are text in any script). An encoding is fixed \
         when a database is created, so create a new one: \
         `createdb -E UTF8 --locale=C.UTF-8 -T template0 <name>` (or `initdb -E UTF8 \
         --locale=C.UTF-8` for a new cluster), then run this command against it."
    ))
}

/// Connect and replay every embedded migration — guarded against DOWNGRADE (#188), and
/// SKIPPED when nothing changed (#726).
///
/// The replay runs only when the `node_schema` stamp does not say that this loader already
/// replayed exactly these files at this generation ([`replay_can_be_skipped`]). An idempotent
/// replay still takes strong DDL locks, so an unconditional one let any connect stall
/// clinical writes behind an ordinary long reader. Re-adjudication of deferred events runs
/// on every connect regardless (it is driven by data, not by the schema).
///
/// The replay is idempotent for a database at or below this binary's generation. But
/// `CREATE OR REPLACE` cuts both ways: replayed by an OLDER binary against a NEWER
/// database it silently rewrites newer function bodies — including the in-DB
/// safety-floor checks — back to their older versions. So before replaying, read the
/// generation the last successful loader recorded (db/038 `node_schema`) and refuse
/// when it exceeds ours; after a successful replay, stamp our own. An absent table or
/// row means "generation unknown" (a pre-#188 database, or a rig loaded by hand via
/// psql) and the replay proceeds — the guard stops known downgrades, it does not lock
/// out hand-built rigs. First brick of the ADR-0012 code plane.
pub async fn connect_and_load_schema(conn: &str) -> anyhow::Result<Client> {
    let client = connect(conn).await?;
    let embedded = embedded_schema_version();
    // Serialize the whole check→replay→stamp against every OTHER loader on this
    // database (2026-07-19 review of PR #251, finding 1). Without it the guard is
    // check-then-act: an old and a new binary connecting together can interleave so
    // the old one reads a stale generation, passes, and still replays over the
    // schema the new one just loaded. BLOCKING and session-level: a concurrent
    // loader waits its turn, then reads the now-current record. Released explicitly
    // after the stamp — this client lives on as the daemon's connection, and a lock
    // held for its lifetime would park every later loader forever. Error paths drop
    // the client, and the session close releases the lock.
    client
        .execute(
            "SELECT pg_advisory_lock($1)",
            &[&cairn_event::schema_generation::SCHEMA_LOAD_LOCK],
        )
        .await
        .map_err(|e| anyhow::anyhow!("acquiring schema load-lock: {}", legible_db_error(&e)))?;
    // #909 C1: time out lock waits only NOW — the advisory wait above stays blocking.
    crate::replay_wait::arm(&client).await?;
    // Before any file is replayed: a database that cannot hold UTF-8 text is refused with a
    // remedy, instead of failing inside whichever migration first contains a non-ASCII
    // character (#1217). Asked on every connect, not only on a replay: it is one cheap
    // statement, and a database of the wrong encoding is wrong whether or not it is stamped.
    let server_encoding: String = client
        .query_one("SHOW server_encoding", &[])
        .await
        .map_err(|e| anyhow::anyhow!("reading the server encoding: {}", legible_db_error(&e)))?
        .get(0);
    if let Some(refusal) = encoding_refusal(&server_encoding) {
        anyhow::bail!(refusal);
    }
    let stamp = read_schema_stamp(&client).await?;
    let recorded: Option<i32> = stamp.as_ref().map(|s| s.version);
    if let Some(recorded) = recorded {
        if recorded > embedded {
            anyhow::bail!(
                "refusing to load schema: this database was last loaded at schema \
                 generation {recorded}, but this binary embeds only generation \
                 {embedded}. Replaying an older schema would silently downgrade the \
                 in-DB safety floor (issue #188 / ADR-0012). Upgrade this binary, or \
                 point it at a database of its own generation."
            );
        }
    }
    // #726: replay only when something changed. A no-op replay is NOT lock-free — it took
    // ACCESS EXCLUSIVE on event_log, the identity tables and 34 views — and each such lock
    // waits behind any open reader while every later clinical write queues behind it. When
    // the stamp says this loader already replayed exactly these files at this generation,
    // the whole loop is skipped and the connect takes no DDL lock at all.
    //
    // A REAL change (an upgrade, an in-place fix, another loader's stamp) still replays in
    // full, under the same load lock and downgrade guard as before. So does a reinstalled
    // cairn_pgx (#908), which changes the schema without changing a file. Read BEFORE the
    // replay, and stamped after it: a reinstall racing the replay then leaves the stamp naming
    // the OLD extension, so the next connect replays instead of vouching for the new one.
    let schema_hash = embedded_schema_hash();
    let (installed_pgx, recorded_pgx) = read_pgx_identity(&client, stamp.is_some()).await?;
    let replay = !replay_can_be_skipped(stamp.as_ref(), embedded, LOADER_BUILD, &schema_hash)
        || !pgx_unchanged_since_stamp(recorded_pgx.as_deref(), installed_pgx.as_deref());
    if replay {
        for (name, sql) in SCHEMA.iter() {
            crate::replay_wait::run_waiting(&client, name, sql).await?;
        }
    }
    // ADR-0056 decision 4 (#266): RE-ADJUDICATE FIRST, REPROJECT SECOND.
    //
    // A deferred event — one db/020 admitted uninterpreted (#265) — skipped the floor checks
    // that classification gates: the suppressing⇒attestation gate, the overlay-target-exists
    // refusal, and the ADR-0043 cross-author-suppression refusal. Those are deferred WITH the
    // interpretation, not waived by it, so they are re-run here BEFORE anything reprojects. A
    // reprojection that merely rebuilt rows would grant power that never passed a gate.
    //
    // WHY EVERY CONNECT, and not only on a generation change like the heal below:
    // classification itself only arrives with a code-plane update, so a generation change is
    // the right trigger for RECLASSIFICATION. But re-adjudication can FAIL for a reason that
    // later resolves with no code change at all — `overlay targets unknown event`, where the
    // target is still in flight from another peer. Gated on the generation, such an event
    // would stay powerless until the next code-plane update, potentially months. The pass is
    // driven off `event_deferred`, which is empty on a healthy node, so this costs one
    // indexed probe per connect.
    //
    // Ordered before the stamp for the same reason the heal is (see the long note below): a
    // failure here must leave the recorded generation at its OLD value so the next connect
    // retries the whole replay-then-adjudicate-then-heal sequence.
    let promoted = crate::replay_wait::retry_on_lock_timeout(&client, "re-adjudication", || {
        client.query(
            "SELECT promoted_type, promoted_count FROM cairn_readjudicate_deferred()",
            &[],
        )
    })
    .await
    .map_err(|e| anyhow::anyhow!("re-adjudicating deferred events: {}", legible_db_error(&e)))?;
    // Granting power is never a silent event: an operator who upgrades a node wants to see
    // which types just became live. Empty on a healthy node, so this prints nothing.
    for row in &promoted {
        let ty: String = row.get(0);
        let n: i64 = row.get(1);
        eprintln!("re-adjudicated: promoted {n} deferred event(s) of type {ty}");
    }

    // #208/ADR-0057: heal replay on generation CHANGE only, and BEFORE the stamp
    // below. New projection capability (and any projection-logic fix) arrives only
    // via a code-plane update — i.e. a generation change — so an unchanged
    // generation means there is nothing to heal and the connect path does zero
    // reprojection work (the old db/013 every-connect backfill is retired by this
    // branch's demographics conversion). An UNKNOWN recorded generation (fresh DB:
    // free no-op; hand-built rig: converges once) errs toward healing. Runs inside
    // SCHEMA_LOAD_LOCK: concurrent loaders serialize, and the second sees the
    // stamped generation.
    //
    // NO targeted reproject for what the pass just promoted: db/043's gate 4 already
    // ran each promoted event's heal-safe apply fns inside its promotion
    // subtransaction — that is what "promoted" now MEANS. It also makes this full
    // heal safe by construction, which it was not before: a promoted event that
    // cannot project used to abort the load here, permanently, because the marker
    // was already gone and event_log is append-only (PR #302 review finding F1).
    //
    // Ordered BEFORE the stamp deliberately: if the heal query below errors, the
    // stamp never runs, so the recorded generation stays at its OLD (pre-upgrade)
    // value and the `?` propagates the failure up to the caller. The NEXT connect
    // attempt then sees the same stale `recorded`, so it retries the FULL
    // replay-then-heal — exactly the loud, self-retrying failure mode a broken
    // migration file already has in this loader (a bad `db/*.sql` blocks connect
    // until fixed; it never silently half-applies). Stamp-then-heal would invert
    // this: a heal failure AFTER the stamp leaves the generation already advanced,
    // so the next connect reads `recorded == embedded`, skips the heal entirely,
    // and the projections stay SILENTLY stale — the worst failure mode, and the
    // reason this order is load-bearing, not cosmetic.
    if recorded != Some(embedded) {
        crate::replay_wait::retry_on_lock_timeout(&client, "the post-upgrade heal", || {
            client.execute(
                "SELECT count(*) FROM cairn_reproject('', false, 'loader')",
                &[],
            )
        })
        .await
        .map_err(|e| anyhow::anyhow!("post-upgrade heal replay: {}", legible_db_error(&e)))?;
    }
    // Stamp only AFTER the full replay (and any heal above) succeeded: a
    // half-applied load must not claim the new generation. loaded_at defaults to
    // now() on insert; refresh it on conflict so the record always says who
    // touched the schema last, and when. The hash (#726) goes in with it, so the stamp
    // vouches for exactly what was replayed — and a skipped replay writes nothing, since
    // nothing was touched (and a no-op connect stays write-free). `lock_timeout` is still
    // armed here, so the stamp waits out a `55P03` like every replay step before it.
    if replay {
        let (hash, floor_reason) = (
            schema_hash.as_slice(),
            cairn_event::schema_generation::latest_floor_reason(),
        );
        let params: [&(dyn tokio_postgres::types::ToSql + Sync); 6] = [
            &embedded,
            &LOADER_BUILD,
            &hash,
            &cairn_event::schema_generation::WINDOW_FLOOR_GENERATION,
            &floor_reason,
            &installed_pgx,
        ];
        crate::replay_wait::retry_on_lock_timeout(&client, "the schema stamp", || {
            client.execute(
                "INSERT INTO node_schema (version, loader_build, schema_hash,
                                          window_floor, window_floor_reason, window_floor_for,
                                          pgx_extension)
                 VALUES ($1, $2, $3, $4, $5, $1, $6)
                 ON CONFLICT (id) DO UPDATE
                   SET version = EXCLUDED.version,
                       loaded_at = now(),
                       loader_build = EXCLUDED.loader_build,
                       schema_hash = EXCLUDED.schema_hash,
                       window_floor = EXCLUDED.window_floor,
                       window_floor_reason = EXCLUDED.window_floor_reason,
                       window_floor_for = EXCLUDED.window_floor_for,
                       pgx_extension = EXCLUDED.pgx_extension",
                &params,
            )
        })
        .await
        .map_err(|e| anyhow::anyhow!("recording schema generation: {}", legible_db_error(&e)))?;
    }
    // After the stamp: the client lives on as the daemon's connection (error paths drop it).
    crate::replay_wait::disarm(&client).await?;
    client
        .execute(
            "SELECT pg_advisory_unlock($1)",
            &[&cairn_event::schema_generation::SCHEMA_LOAD_LOCK],
        )
        .await
        .map_err(|e| anyhow::anyhow!("releasing schema load-lock: {}", legible_db_error(&e)))?;
    Ok(client)
}

/// Test-support: reset the node-federation tables to a clean slate between tests.
///
/// `TRUNCATE hlc_state` drops the singleton row the HLC door (`node_hlc_tick`) reads,
/// so every reset MUST re-seat it — otherwise the next authored event silently mints a
/// `0/0` HLC again (the very placeholder issue #38 removed, and `node_hlc_tick`'s
/// `UPDATE ... WHERE id` would no-op against the missing row). Folding the
/// truncate+reseed into one helper removes the copy-paste foot-gun where a test
/// truncates `hlc_state` but forgets the re-insert. Idempotent and safe to call after
/// `connect_and_load_schema`.
pub async fn reset_node_federation_tables(client: &Client) -> anyhow::Result<()> {
    client
        .batch_execute(
            "TRUNCATE node_event, local_node, sync_cursor, hlc_state, node_event_quarantine;
             INSERT INTO hlc_state (id) VALUES (TRUE) ON CONFLICT DO NOTHING;",
        )
        .await
        .map_err(|e| {
            anyhow::anyhow!("resetting node-federation tables: {}", legible_db_error(&e))
        })?;
    Ok(())
}

/// Tick the node HLC once (`node_hlc_tick`, the same door node authoring uses) and stamp
/// `node_origin`. Authoring is single-threaded on a node, so a tick->sign->submit per event
/// is safe. The single home for every in-node authoring path — auto_apply's C2b link and
/// john_doe's §5.4 registration both call this, rather than each re-writing the round-trip.
///
/// The error is a `LocalDbFault`, never text: it keeps the `tokio_postgres::Error` on the chain,
/// so a caller can still read its SQLSTATE (a floor refusal reads as a verdict, not an accident)
/// and a log line can print its primary message without DETAIL or HINT (#1154).
pub async fn next_hlc(
    client: &(impl tokio_postgres::GenericClient + Sync),
    node_origin: &str,
) -> anyhow::Result<cairn_event::Hlc> {
    let row = client
        .query_one("SELECT wall, counter FROM node_hlc_tick()", &[])
        .await
        .map_err(|e| crate::db_diagnosis::LocalDbFault::new("ticking the node HLC", e))?;
    Ok(cairn_event::Hlc {
        wall: row.get(0),
        counter: row.get(1),
        node_origin: node_origin.into(),
    })
}

/// Test-support: a serialization guard for the DB-gated integration tests. They
/// share Postgres databases and each `TRUNCATE`s its tables on entry, so running
/// them concurrently — across test binaries OR within one binary — races. This
/// acquires a SESSION-level advisory lock on a fixed key; the returned `Client`
/// holds the lock until it is dropped at the end of the test (a panic still drops
/// it, releasing the lock). **PostgreSQL advisory locks are scoped PER DATABASE**,
/// not per cluster, so every caller must lock against the SAME database
/// (`CAIRN_TEST_PG`) — whatever database its own work then uses. A suite that took
/// the guard on `cairn_test2` would not serialize against one holding it on
/// `cairn_test` at all. (PR #28 review follow-up; the per-database fact stated
/// outright rather than hedged, #467 — the hedge is what let the "cluster-wide" wording
/// spread to ~120 further comments, swept by #476 and kept out by
/// `tests/advisory_lock_scope_wording.rs`.)
pub async fn test_serial_guard(conn: &str) -> anyhow::Result<Client> {
    let client = connect(conn).await?;
    // 0x4341524E = "CARN": a fixed project-specific key shared by every guard.
    client
        .execute("SELECT pg_advisory_lock($1)", &[&0x4341524E_i64])
        .await
        .map_err(|e| {
            anyhow::anyhow!(
                "acquiring test serialization lock: {}",
                legible_db_error(&e)
            )
        })?;
    // #726: every DB test still begins from a FULL replay, as it did when every connect
    // replayed. Tests share these databases, and some deliberately sabotage a schema object
    // (drop a column, a trigger, a registry row) to simulate an older database; without this
    // the next test's connect would skip the replay and inherit the damage. Taken under the
    // lock, so no other test can be mid-connect while the stamp is cleared.
    force_schema_replay(&client).await?;
    Ok(client)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #1217: only UTF8 holds a Cairn record, and the refusal must tell an operator what to
    /// do, because the encoding cannot be changed on an existing database.
    #[test]
    fn only_a_utf8_database_is_accepted_and_the_refusal_names_the_remedy() {
        assert_eq!(encoding_refusal("UTF8"), None);
        assert_eq!(encoding_refusal("utf8"), None);
        for other in ["SQL_ASCII", "LATIN1", "WIN1252", ""] {
            let refusal = encoding_refusal(other).expect("a non-UTF8 encoding is refused");
            assert!(
                refusal.contains(other),
                "names the encoding found: {refusal}"
            );
            assert!(
                refusal.contains("createdb -E UTF8"),
                "names the remedy: {refusal}"
            );
        }
    }

    /// `cairn-db-keepalive`'s tests pin the settings, not that anyone applies them: a client's
    /// socket options cannot be read back from outside. So pin this call site by source (#875).
    /// The settings are applied in [`open`], the one door both links connect through.
    #[test]
    fn db_connect_applies_the_dead_peer_settings() {
        let body_of = |src: &'static str, signature: &str| -> &'static str {
            let start = src.find(signature).expect("the function exists");
            &src[start..start + src[start..].find("\n}\n").expect("its body ends")]
        };
        let db = include_str!("db.rs");
        assert!(
            body_of(db, "pub(crate) async fn open<T>(")
                .contains("cairn_db_keepalive::detect_dead_peers(&mut cfg)"),
            "db::open must apply the dead-peer settings (#875)"
        );
        assert!(
            body_of(db, "pub async fn connect_with_task(conn: &str)").contains("open(cfg, NoTls)"),
            "db::connect_with_task must open through db::open, so it gets them"
        );
        assert!(
            body_of(db, "pub async fn connect(conn: &str)").contains("connect_with_task(conn)"),
            "db::connect must open through connect_with_task, so it gets them too"
        );
        let connector = include_str!("terminal_link/connector.rs");
        let pinned_arm = &connector[connector
            .find("Link::Pinned(tls) =>")
            .expect("connector.rs has the Pinned arm")..];
        let pinned_arm = &pinned_arm[..pinned_arm.find("\n        }\n").expect("the arm ends")];
        assert!(
            pinned_arm.contains("db::open("),
            "the terminal's pinned link must open through db::open, so it gets them too"
        );
    }

    // ----- replay_can_be_skipped (#726) -----

    fn stamp(version: i32, loader: &str, hash: Option<&[u8]>) -> SchemaStamp {
        SchemaStamp {
            version,
            loader_build: loader.into(),
            schema_hash: hash.map(<[u8]>::to_vec),
            window_floor: None,
        }
    }

    #[test]
    fn skips_only_when_generation_loader_and_hash_all_match() {
        let h = embedded_schema_hash();
        let ok = stamp(58, LOADER_BUILD, Some(&h));
        assert!(replay_can_be_skipped(Some(&ok), 58, LOADER_BUILD, &h));
    }

    #[test]
    fn every_doubt_resolves_toward_replaying() {
        let h = embedded_schema_hash();
        let other = [0u8; 32];
        // No stamp: a fresh database, or a rig loaded by hand.
        assert!(!replay_can_be_skipped(None, 58, LOADER_BUILD, &h));
        // A NULL hash: stamped before db/058, or cleared by force_schema_replay.
        assert!(!replay_can_be_skipped(
            Some(&stamp(58, LOADER_BUILD, None)),
            58,
            LOADER_BUILD,
            &h
        ));
        // Different files — including an in-place edit that bumped no generation.
        assert!(!replay_can_be_skipped(
            Some(&stamp(58, LOADER_BUILD, Some(&other))),
            58,
            LOADER_BUILD,
            &h
        ));
        // Another loader's stamp (cairn-sync's subset), even with our hash left in the row.
        assert!(!replay_can_be_skipped(
            Some(&stamp(58, "cairn-sync 0.0.0", Some(&h))),
            58,
            LOADER_BUILD,
            &h
        ));
        // A generation change: the heal is owed, so the replay must run with it.
        assert!(!replay_can_be_skipped(
            Some(&stamp(57, LOADER_BUILD, Some(&h))),
            58,
            LOADER_BUILD,
            &h
        ));
    }

    // ----- pgx_unchanged_since_stamp (#908) -----

    #[test]
    fn the_same_installed_cairn_pgx_lets_the_skip_stand() {
        assert!(pgx_unchanged_since_stamp(
            Some("16412 0.4.0"),
            Some("16412 0.4.0")
        ));
    }

    #[test]
    fn a_reinstalled_or_unknown_cairn_pgx_forces_a_replay() {
        // Reinstalled at the same version: a new OID.
        assert!(!pgx_unchanged_since_stamp(
            Some("16412 0.4.0"),
            Some("17001 0.4.0")
        ));
        // Same OID, another version (an ALTER EXTENSION UPDATE, should one ever exist).
        assert!(!pgx_unchanged_since_stamp(
            Some("16412 0.4.0"),
            Some("16412 0.5.0")
        ));
        // Stamped before db/058 recorded it.
        assert!(!pgx_unchanged_since_stamp(None, Some("16412 0.4.0")));
        // Not installed now (dropped, or never): the replay then names what is missing.
        assert!(!pgx_unchanged_since_stamp(None, None));
        assert!(!pgx_unchanged_since_stamp(Some("16412 0.4.0"), None));
    }

    #[test]
    fn the_embedded_hash_covers_the_full_list() {
        // Pins that the hash is taken over SCHEMA itself, so adding a migration to the list
        // (or editing one) is what changes it. Two different lists, two different hashes.
        let all = embedded_schema_hash();
        let all_but_last = cairn_event::schema_generation::schema_content_hash(
            SCHEMA[..SCHEMA.len() - 1].iter().copied(),
        );
        assert_ne!(all, all_but_last);
    }

    /// The FULL loader list must actually carry the repo's newest migration. The
    /// generation this binary stamps is the shared SCHEMA_GENERATION constant, so if
    /// db/039_*.sql lands (cairn-event's fs guard forces the constant bump) but is
    /// never appended to THIS list, the node would stamp generation 39 while
    /// replaying only generation-38 bodies — a silent gap the stamp then papers
    /// over. Completeness, not position: the max prefix anywhere in the list, so a
    /// mis-ordered append still counts.
    #[test]
    fn full_schema_list_carries_the_repo_generation() {
        let newest = cairn_event::schema_generation::newest_migration_prefix(
            SCHEMA.iter().map(|(name, _)| *name),
        )
        .expect("SCHEMA is never empty and every entry has a numeric prefix");
        assert_eq!(
            newest,
            embedded_schema_version(),
            "cairn-node's FULL migration list ends at {newest} but the repo's schema \
             generation is {}: append the new db/*.sql to SCHEMA in the same commit \
             that bumps SCHEMA_GENERATION",
            embedded_schema_version()
        );
    }
}
