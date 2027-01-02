//! What a Decline in the countersigner's tray must know first (reattribution slice 5c-3, #1302).
//! Only the read so far; the group's Decline itself is Task 5's.
use cairn_node::reattribution_exception_marks::{exception_marks_of, ExceptionKind};
use std::collections::HashMap;
use tokio_postgres::GenericClient;
use uuid::Uuid;

/// The moves onto `to` that are in effect here without a countersignature that counts (an older
/// build applied them at once): move id → the events that read on `to` because of it.
///
/// `to` is asked ALONE, whatever other groups wait: db/100 marks a move only when exactly one of
/// its two charts is among those asked for, so asking `from` with it would hide the move.
pub(super) async fn in_effect(
    tx: &(impl GenericClient + Sync),
    to: Uuid,
) -> anyhow::Result<HashMap<Uuid, Vec<Uuid>>> {
    Ok(exception_marks_of(tx, &[to])
        .await?
        .into_iter()
        .filter(|m| m.kind == ExceptionKind::ArrivedUncounted)
        .map(|m| (m.move_id, m.events))
        .collect())
}
