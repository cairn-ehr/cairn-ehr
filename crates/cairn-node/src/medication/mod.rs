//! §3.3 medication recording — the node authoring surface. Device-additive
//! by default (signed by the node key, a `recorded` contributor, no attestation);
//! the slice-4 attestation path (`attestation.rs`) layers human responsibility as a
//! separable overlay. Orchestrators over an immortal `medication_id` thread:
//! assert (and chart: `charting.rs`) / cease / change-dose / correct-dose / withhold / release-hold, plus reconcile / separate over a
//! thread PAIR. Offline-first throughout (no event requires its target thread to be
//! present locally). Split by verb to keep each file focused (house rule 4).
mod assert;
mod attestation;
mod cessation;
mod charting;
mod coding;
mod dose;
pub mod draft;
pub mod draft_tick;
pub mod draft_versions;
pub mod draft_versions_sign;
pub mod elsewhere;
mod hazard;
// Public for the CLI's benefit, same as `read` and `signoff`: `main.rs`'s `MedicationList`
// and `MedicationSignOff` arms call straight into these pure formatters.
pub mod hold_text;
pub mod line;
pub mod list_text;
pub mod read;
mod reconciliation;
pub mod set_aside_read;
// Public since ADR-0066 decision 6: `ensure_unwrap_key` stopped being a side effect and
// became a REFUSAL — an unprovisioned node cannot write a sealed body. That refusal is a
// safety guarantee, so `unwrap_key_provisioning.rs` has to be able to name the function
// and prove it fires; a guard that can only reach the behaviour through six layers of
// orchestrator is a guard that will eventually be testing something else. (`read` and
// `signoff` are already public, for the CLI's benefit.)
pub mod sealed_submit;
pub mod signoff;
// Public for the CLI and the window: every production list read runs in one snapshot (#864).
pub mod snapshot;
// Charting slice 2: give a stat dose / strike a given (stat_give) and read them back (stat_read).
pub mod stat_give;
pub mod stat_read;
// Slice 2b: settle a set-aside version (restore / check), and read the settlements back.
pub mod version_settle;
pub mod version_settle_read;
mod withhold;

pub use assert::{
    assert_medication, assert_medication_returning_event, build_assert_body, build_charted_body,
    coding_from_parts, recorded_medication_line, validate_term, AssertMedicationInput,
    SubstanceCoding,
};
pub use attestation::{
    attest_medication_thread, attest_thread_in_tx, build_attestation_body, thread_commitment,
    AttestParams,
};
pub use cessation::{
    already_stopped_note, build_cease_body, cease_medication, not_known_whether_current,
    not_known_whether_stopped, still_current_note, CeaseMedicationInput,
};
pub use charting::{chart_medication, read_charting, ChartedComponent, ChartingRow};
pub use coding::{
    build_coding_body, build_coding_correction_body, code_medication, coding_claim_from_parts,
    correct_medication_coding, CodeMedicationInput, CorrectCodingInput,
};
pub use dose::{
    build_dose_change_body, build_dose_correction_body, change_dose, correct_dose,
    resolve_correction_target, ChangeDoseInput, CorrectDoseInput,
};
pub use reconciliation::{
    build_reconcile_body, build_separate_body, reconcile_medications, separate_medications,
    submit_reconcile_like, validate_distinct_subjects, ReconcileInput,
};
pub use sealed_submit::AuthorParams;
pub use withhold::{
    build_release_body, build_withhold_body, distinct_holds, release_medication_holds,
    withhold_medication, WithholdMedicationInput,
};
