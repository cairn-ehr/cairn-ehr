//! The oldest quarantine pin on each plane, as a `status` line (issue #936).
//!
//! Each plane's pen (`sync_quarantine`, db/021; `node_event_quarantine`, db/022) holds the
//! events a pull refused, and an unacked row keeps the cycle loud. "Loud" says a pin IS held,
//! not for how long — and a target still in flight from another link (three minutes) reads
//! very differently from a stalled holder (three weeks). The database derives the class and
//! age of the oldest unresolved row at read (`cairn_clinical_pin_health()` /
//! `cairn_node_pin_health()`); this module only reads and renders it. A fact, never an alarm:
//! a threshold, if a deployment wants one, belongs to its policy (principle 9).

use tokio_postgres::Client;

/// The two pin readings, by the function that derives each.
pub const NODE_PLANE: &str = "cairn_node_pin_health";
pub const CLINICAL_PLANE: &str = "cairn_clinical_pin_health";

/// Render one plane's oldest-pin fact as a single `status` line. **Pure.**
///
/// `present` says whether the database has the reading at all: `status` loads no schema, so
/// right after a binary upgrade it can meet a database the new build has not replayed yet,
/// and it must degrade honestly there rather than fail. `pin` is `(class, held_for,
/// held_since)` as the db/021–022 functions return them (as text), or `None` when the pen
/// holds no unacked row.
pub fn describe_pin(present: bool, pin: Option<(String, String, String)>) -> String {
    match (present, pin) {
        (false, _) => "unknown (this database's schema predates the reading, issue #936; the \
                       next schema load adds it)"
            .to_string(),
        (true, None) => "none (no unacked pen row)".to_string(),
        (true, Some((class, held_for, since))) => {
            format!("{class} · held {held_for} (since {since})")
        }
    }
}

/// Read one plane's oldest pin and render it with [`describe_pin`]. `function` is one of the
/// constants above, never caller input: it is interpolated into the SQL.
pub async fn read_pin(db: &Client, function: &str) -> anyhow::Result<String> {
    let signature = format!("{function}()");
    let present: bool = db
        .query_one("SELECT to_regprocedure($1) IS NOT NULL", &[&signature])
        .await?
        .get(0);
    if !present {
        return Ok(describe_pin(false, None));
    }
    let row = db
        .query_opt(
            &format!("SELECT class, held_for::text, held_since::text FROM {signature}"),
            &[],
        )
        .await?;
    Ok(describe_pin(
        true,
        row.map(|r| (r.get(0), r.get(1), r.get(2))),
    ))
}
