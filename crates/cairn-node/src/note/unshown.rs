//! The notes a chart's pane leaves out because this node cannot show them (#959).
//!
//! `read::list_patient_notes` lists notes from the `clinical_note` projection only (ruling R8),
//! and db/064's applier projects no row for two kinds of note this node nevertheless HOLDS: a
//! note in a newer format than this build checks (`schema_version` other than `clinical.note/1`),
//! and a sealed note whose body this node cannot read (no key for it here, or shredded). Without a
//! count the pane would look complete when it is not, so they are counted here and said, as
//! a doubted link's held-back notes are (`withheld_on_linked`).
use tokio_postgres::GenericClient;

/// How many of the charts' notes this node holds but cannot show, by why.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UnshownNotes {
    /// In a newer note format than this build can check, so never projected here.
    pub newer_format: usize,
    /// Sealed with a key this node does not hold (or no longer: a shred).
    pub unreadable: usize,
}

/// db/064 section 9's count, for the charts `$1` (text uuids).
const UNSHOWN_SQL: &str =
    "SELECT newer_format, unreadable FROM cairn_note_unshown_counts($1::text[]::uuid[])";

impl UnshownNotes {
    /// What the pane says, or `None` when every held note is shown: the unreadable notes first
    /// (the allergy strip's words, `allergy::strip`), then the newer-format ones. Pure.
    pub fn sentence(&self) -> Option<String> {
        // `one` / `many`: the reason after "1 note" / "N notes".
        let line = |n: usize, one: &str, many: &str| match n {
            0 => None,
            1 => Some(format!("1 note {one}, so it is not shown.")),
            _ => Some(format!("{n} notes {many}, so they are not shown.")),
        };
        let unreadable = "cannot be read on this terminal";
        let newer = "in a newer note format than this terminal can check";
        let said: Vec<String> = [
            line(self.unreadable, unreadable, unreadable),
            line(
                self.newer_format,
                &format!("is {newer}"),
                &format!("are {newer}"),
            ),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!said.is_empty()).then(|| said.join(" "))
    }
}

/// Count the unshown notes on `charts` (text uuids), each placed on the chart it reads under now.
pub(super) async fn unshown_notes(
    client: &(impl GenericClient + Sync),
    charts: &[String],
) -> anyhow::Result<UnshownNotes> {
    let r = client.query_one(UNSHOWN_SQL, &[&charts]).await?;
    let count = |i: usize| usize::try_from(r.get::<_, i64>(i));
    Ok(UnshownNotes {
        newer_format: count(0)?,
        unreadable: count(1)?,
    })
}

#[cfg(test)]
mod tests {
    use super::UnshownNotes;

    fn unshown(newer_format: usize, unreadable: usize) -> Option<String> {
        UnshownNotes {
            newer_format,
            unreadable,
        }
        .sentence()
    }

    #[test]
    fn nothing_unshown_says_nothing() {
        assert_eq!(unshown(0, 0), None);
    }

    #[test]
    fn each_reason_is_said_with_its_own_count() {
        assert_eq!(
            unshown(0, 1).as_deref(),
            Some("1 note cannot be read on this terminal, so it is not shown.")
        );
        assert_eq!(
            unshown(2, 0).as_deref(),
            Some(
                "2 notes are in a newer note format than this terminal can check, so they are \
                 not shown."
            )
        );
        assert_eq!(
            unshown(1, 3).as_deref(),
            Some(
                "3 notes cannot be read on this terminal, so they are not shown. 1 note is in a \
                 newer note format than this terminal can check, so it is not shown."
            )
        );
    }
}
