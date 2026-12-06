//! The marks a move leaves on a chart, as the window reads them (§5.5 reattribution, slice 5a;
//! #1219; design `docs/superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md`).
//!
//! On paper: a sheet filed in the wrong folder is taken out and filed in the right one, and a
//! slip is left where it was. Here a move is one signed event and nothing in `event_log`
//! changes, so the slip and the "moved here" mark are DERIVED: db/097's
//! `cairn_reattribution_marks(charts)` works them out from the moves held, and this module reads
//! it for the charts the notes pane shows.
//!
//! Flow of [`marks`]: resolve the charts the way `note::read::list_patient_notes` does (the
//! person's charts, or the opened chart alone when a link in the set is doubted), ask the
//! database once, and turn each jsonb object into a [`Mark`]. The database decides every rule
//! (which move marks an event, what "pending" means); this module only reads.
//!
//! A slip ([`MarkKind::Left`]) and a "waiting to arrive" line ([`MarkKind::WaitingToArrive`])
//! carry no id of a moved event and no chart id (only the move's own id, by design): the function
//! never hands them over, so chart A's reader cannot learn who chart B's patient is from what
//! reaches the screen.

use crate::db_diagnosis::LocalDbFault;
use anyhow::Context;
use cairn_medication_view::ChartSet;
use chrono::{DateTime, Utc};
use tokio_postgres::GenericClient;
use uuid::Uuid;

/// What a move did to the charts read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkKind {
    /// Events read here now that were signed on a chart outside: "moved here from another
    /// patient's chart".
    Arrived,
    /// Events that read elsewhere now, taken out of these charts: the slip left behind.
    Left,
    /// A move from these charts waiting for a second signature: nothing has moved yet.
    WaitingHere,
    /// A move to these charts waiting for a second signature.
    WaitingToArrive,
}

impl MarkKind {
    /// The function's word for each kind; `None` for a word this build does not know.
    fn from_word(word: &str) -> Option<Self> {
        match word {
            "arrived" => Some(Self::Arrived),
            "left" => Some(Self::Left),
            "waiting-here" => Some(Self::WaitingHere),
            "waiting-to-arrive" => Some(Self::WaitingToArrive),
            _ => None,
        }
    }
}

/// One move's mark on the charts read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    /// The move (the reattribution event): what a withdraw names.
    pub move_id: Uuid,
    pub kind: MarkKind,
    /// Who moved it, when this node can name the key (`cairn_note_signer_name`).
    pub mover_name: Option<String>,
    /// When the move was recorded here.
    pub recorded_at: DateTime<Utc>,
    /// The mover's reason, as signed. A peer's text: draw it on its own, never join it into a
    /// sentence.
    pub reason: String,
    /// The events, for `Arrived` and `WaitingHere` only; empty for the other two.
    pub events: Vec<Uuid>,
    /// The types of the events, so the window can say what moved ([`statement_kind`]).
    pub event_types: Vec<String>,
    /// Who countersigned the move and since when it has been in effect here: on `Arrived` and
    /// `Left` of a move that waited for a countersignature, `None` otherwise.
    pub countersigned: Option<Countersigned>,
}

/// The countersign that put a waiting move in effect here: the counted one this node recorded
/// first (db/097).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Countersigned {
    /// Who countersigned, when this node can name the key (`cairn_note_signer_name`).
    pub name: Option<String>,
    /// When the move took effect here: the later of the move's and the countersign's arrival.
    /// The only time this node can vouch for (it recorded both); not when anyone signed.
    pub in_effect_at: DateTime<Utc>,
}

/// What kind of statement a mark is about, in the window's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatementKind {
    Note,
    AllergyLine,
    MedicationLine,
    DemographicEntry,
    Record,
}

impl StatementKind {
    /// The words a sentence starts with: "A note was moved ...".
    pub fn words(self) -> &'static str {
        match self {
            Self::Note => "A note",
            Self::AllergyLine => "An allergy line",
            Self::MedicationLine => "A medication line",
            Self::DemographicEntry => "A demographic entry",
            Self::Record => "A record",
        }
    }
}

/// Pure. Every type `clinical.note…` → Note; `clinical.allergy…` → AllergyLine;
/// `clinical.medication…` → MedicationLine; `demographic.…` → DemographicEntry; empty, mixed or
/// anything else → Record.
pub fn statement_kind(event_types: &[String]) -> StatementKind {
    // The first prefix every type shares; an empty set has none.
    const KINDS: [(&str, StatementKind); 4] = [
        ("clinical.note", StatementKind::Note),
        ("clinical.allergy", StatementKind::AllergyLine),
        ("clinical.medication", StatementKind::MedicationLine),
        ("demographic.", StatementKind::DemographicEntry),
    ];
    KINDS
        .iter()
        .find(|(prefix, _)| {
            !event_types.is_empty() && event_types.iter().all(|t| t.starts_with(prefix))
        })
        .map_or(StatementKind::Record, |(_, kind)| *kind)
}

const MARKS_SQL: &str = "SELECT m::text FROM cairn_reattribution_marks($1::text[]::uuid[]) m";

/// The charts whose notes the notes pane shows for `patient` (`list_patient_notes`): the person's
/// charts, or `patient` alone while a link in the set is doubted (a note on another chart may then
/// be a stranger's, and is withheld). The one rule for "this record" that the marks read and the
/// window's Move check (`cairn-gui-tauri`'s `reattribution/move_note.rs`) share, so a note the
/// pane does not show can neither be marked nor moved from it. (`list_patient_notes` makes the
/// same two reads itself, because it also counts what the doubt withholds.)
pub async fn notes_pane_charts(
    client: &(impl GenericClient + Sync),
    patient: Uuid,
) -> anyhow::Result<ChartSet> {
    let charts = crate::patient::person::person_charts(client, patient).await?;
    if crate::medication::read::set_has_doubted_link(client, &charts).await? {
        Ok(ChartSet::single(patient))
    } else {
        Ok(charts)
    }
}

/// The marks of the charts the notes pane shows for `patient` ([`notes_pane_charts`]). An object
/// whose `kind` this build does not know is an error, never skipped: db/097's four kinds are
/// final (a new kind is a new function), so one can only be a defect, and a dropped mark would
/// hide a move from the clinician. (The jsonb shape lets a later slice add KEYS, which are
/// ignored.)
pub async fn marks(
    client: &(impl GenericClient + Sync),
    patient: Uuid,
) -> anyhow::Result<Vec<Mark>> {
    let charts = notes_pane_charts(client, patient).await?;
    let shown: Vec<String> = charts.members().iter().map(Uuid::to_string).collect();
    let rows = client
        .query(MARKS_SQL, &[&shown])
        .await
        .map_err(|e| LocalDbFault::new("reading the marks moves left on the chart", e))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(parse_mark(&serde_json::from_str(&r.get::<_, String>(0))?)?);
    }
    Ok(out)
}

/// One object of `cairn_reattribution_marks` as a [`Mark`]; an unknown kind is an error (see
/// [`marks`]). A missing key is an error, never a default: a mark that cannot say what it is about
/// must not be drawn as if it could. `mover_name` may be JSON null (this node cannot name the key)
/// but never missing. So `event_types` is required on every kind and `events` on
/// `arrived` and `waiting-here`, each an array of strings (of uuids, for `events`); an element
/// that is not one is an error, never dropped. A slip's or a waiting-to-arrive line's `events`
/// is never read: db/097 writes none, and the struct keeps them empty.
fn parse_mark(v: &serde_json::Value) -> anyhow::Result<Mark> {
    let text = |k: &str| {
        v[k].as_str()
            .ok_or_else(|| anyhow::anyhow!("cairn_reattribution_marks: no `{k}` in {v}"))
    };
    let word = text("kind")?;
    let kind = MarkKind::from_word(word).ok_or_else(|| {
        anyhow::anyhow!("cairn_reattribution_marks: unknown kind `{word}` in {v}")
    })?;
    let strings = |k: &str| -> anyhow::Result<Vec<&str>> {
        let bad = || anyhow::anyhow!("cairn_reattribution_marks: `{k}` is not strings in {v}");
        v[k].as_array()
            .ok_or_else(bad)?
            .iter()
            .map(|x| x.as_str().ok_or_else(bad))
            .collect()
    };
    let events = match kind {
        MarkKind::Arrived | MarkKind::WaitingHere => strings("events")?
            .into_iter()
            .map(str::parse)
            .collect::<Result<_, _>>()
            .with_context(|| format!("cairn_reattribution_marks: `events` not uuids in {v}"))?,
        MarkKind::Left | MarkKind::WaitingToArrive => Vec::new(),
    };
    Ok(Mark {
        move_id: text("move")?
            .parse()
            .with_context(|| format!("cairn_reattribution_marks: `move` not a uuid in {v}"))?,
        kind,
        mover_name: match v.get("mover_name") {
            Some(serde_json::Value::Null) => None,
            _ => Some(text("mover_name")?.to_string()),
        },
        recorded_at: DateTime::parse_from_rfc3339(text("recorded_at")?)
            .with_context(|| format!("cairn_reattribution_marks: `recorded_at` not a time in {v}"))?
            .with_timezone(&Utc),
        reason: text("reason")?.to_string(),
        events,
        event_types: strings("event_types")?
            .into_iter()
            .map(str::to_string)
            .collect(),
        countersigned: parse_countersigned(v)?,
    })
}

/// The three countersigner keys of one object: all absent is `None` (the move never waited, or
/// the mark is not an arrival or a slip). Present, `countersigner_key` must be text and
/// `in_effect_at` a time, never guessed; `countersigner_name` is text or JSON null (this node
/// cannot name the key), never missing, as `mover_name`.
fn parse_countersigned(v: &serde_json::Value) -> anyhow::Result<Option<Countersigned>> {
    const KEYS: [&str; 3] = ["countersigner_key", "countersigner_name", "in_effect_at"];
    if KEYS.iter().all(|k| v.get(k).is_none()) {
        return Ok(None);
    }
    let bad = |k: &str| anyhow::anyhow!("cairn_reattribution_marks: no text `{k}` in {v}");
    v["countersigner_key"]
        .as_str()
        .ok_or_else(|| bad("countersigner_key"))?;
    let name = match v.get("countersigner_name") {
        Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(s)) => Some(s.clone()),
        _ => return Err(bad("countersigner_name")),
    };
    let at = v["in_effect_at"]
        .as_str()
        .ok_or_else(|| bad("in_effect_at"))?;
    let in_effect_at = DateTime::parse_from_rfc3339(at)
        .with_context(|| format!("cairn_reattribution_marks: `in_effect_at` not a time in {v}"))?
        .with_timezone(&Utc);
    Ok(Some(Countersigned { name, in_effect_at }))
}

#[cfg(test)]
mod tests {
    use super::{statement_kind, StatementKind};

    fn kind(types: &[&str]) -> StatementKind {
        statement_kind(&types.iter().map(|t| t.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn each_stream_reads_as_its_own_kind() {
        assert_eq!(
            kind(&[
                "clinical.note.asserted",
                "clinical.note-attestation.asserted"
            ]),
            StatementKind::Note
        );
        assert_eq!(
            kind(&["clinical.allergy.asserted"]),
            StatementKind::AllergyLine
        );
        assert_eq!(
            kind(&[
                "clinical.medication.asserted",
                "clinical.medication-stop.asserted"
            ]),
            StatementKind::MedicationLine
        );
        assert_eq!(
            kind(&["demographic.name.asserted"]),
            StatementKind::DemographicEntry
        );
        assert_eq!(kind(&["identity.link.asserted"]), StatementKind::Record);
    }

    #[test]
    fn a_mixed_or_empty_set_is_a_record() {
        assert_eq!(
            kind(&["clinical.note.asserted", "clinical.allergy.asserted"]),
            StatementKind::Record
        );
        assert_eq!(kind(&[]), StatementKind::Record);
    }

    /// db/097's four kinds are final (a new kind would be a new function), so an unknown kind is a
    /// defect and an error, never a mark dropped unseen; a slip has no `events` key and reads as
    /// none.
    #[test]
    fn an_unknown_kind_is_an_error_and_a_slip_names_no_event() {
        let obj = |kind: &str| {
            serde_json::json!({
                "move": "01938a6e-0000-7000-8000-000000000001", "kind": kind,
                "mover_key": "k", "mover_name": null,
                "recorded_at": "2026-12-03T04:43:47.089322+08:00",
                "basis": "misfiled", "reason": "r", "event_types": ["clinical.note.asserted"]
            })
        };
        assert!(super::parse_mark(&obj("undone")).is_err());
        let slip = super::parse_mark(&obj("left")).unwrap();
        assert_eq!(slip.kind, super::MarkKind::Left);
        assert!(slip.events.is_empty());
        assert_eq!(slip.mover_name, None);
        assert_eq!(
            slip.recorded_at.to_rfc3339(),
            "2026-12-02T20:43:47.089322+00:00"
        );
    }

    /// A whole object of `kind` as db/097 writes one, `events` included whatever the kind.
    fn whole(kind: &str) -> serde_json::Value {
        serde_json::json!({
            "move": "01938a6e-0000-7000-8000-000000000001", "kind": kind,
            "mover_key": "k", "mover_name": "Dr Bea",
            "recorded_at": "2026-12-03T04:43:47.089322+08:00",
            "basis": "misfiled", "reason": "r",
            "events": ["01938a6e-0000-7000-8000-000000000002"],
            "event_types": ["clinical.note.asserted"]
        })
    }

    fn without(kind: &str, key: &str) -> serde_json::Value {
        let mut v = whole(kind);
        v.as_object_mut().unwrap().remove(key);
        v
    }

    fn with(kind: &str, key: &str, value: serde_json::Value) -> serde_json::Value {
        let mut v = whole(kind);
        v[key] = value;
        v
    }

    const KINDS: [&str; 4] = ["arrived", "left", "waiting-here", "waiting-to-arrive"];

    #[test]
    fn every_kind_must_say_its_event_types() {
        for kind in KINDS {
            assert!(
                super::parse_mark(&without(kind, "event_types")).is_err(),
                "{kind}"
            );
        }
    }

    #[test]
    fn an_arrival_or_a_waiting_move_must_name_its_events() {
        for kind in ["arrived", "waiting-here"] {
            assert!(
                super::parse_mark(&without(kind, "events")).is_err(),
                "{kind}"
            );
        }
    }

    /// A slip and a line waiting to arrive name no event: an `events` key on one is never read.
    #[test]
    fn a_slip_or_a_line_waiting_to_arrive_reads_no_events() {
        for kind in ["left", "waiting-to-arrive"] {
            let mark = super::parse_mark(&whole(kind)).unwrap();
            assert!(mark.events.is_empty(), "{kind}");
        }
    }

    #[test]
    fn an_element_that_is_not_a_string_is_an_error() {
        for kind in KINDS {
            let bad = with(
                kind,
                "event_types",
                serde_json::json!(["clinical.note.asserted", 1]),
            );
            assert!(super::parse_mark(&bad).is_err(), "{kind}");
            let bad = with(
                kind,
                "event_types",
                serde_json::json!("clinical.note.asserted"),
            );
            assert!(super::parse_mark(&bad).is_err(), "{kind}: not an array");
        }
        for kind in ["arrived", "waiting-here"] {
            let bad = with(kind, "events", serde_json::json!([null]));
            assert!(super::parse_mark(&bad).is_err(), "{kind}");
        }
    }

    /// `mover_name` is NULL when this node cannot name the key; a missing key or a non-string is
    /// an error, never "someone not enrolled at this node".
    #[test]
    fn a_mover_name_is_null_or_a_string_and_never_missing() {
        for kind in KINDS {
            let named = super::parse_mark(&whole(kind)).unwrap();
            assert_eq!(named.mover_name.as_deref(), Some("Dr Bea"), "{kind}");
            let null = super::parse_mark(&with(kind, "mover_name", serde_json::Value::Null));
            assert_eq!(null.unwrap().mover_name, None, "{kind}");
            assert!(
                super::parse_mark(&without(kind, "mover_name")).is_err(),
                "{kind}: missing"
            );
            let number = with(kind, "mover_name", serde_json::json!(1));
            assert!(super::parse_mark(&number).is_err(), "{kind}: not a string");
        }
    }

    /// Every parse failure says it came from the marks read, so the pane's "Could not read the
    /// notes" names the read that failed (db_errors_stay_legible's rule for the DB call).
    #[test]
    fn a_bad_value_names_the_marks_read() {
        for (key, value) in [
            ("move", serde_json::json!("not-a-uuid")),
            ("recorded_at", serde_json::json!("yesterday")),
            ("events", serde_json::json!(["not-a-uuid"])),
        ] {
            let err = super::parse_mark(&with("arrived", key, value)).unwrap_err();
            assert!(
                format!("{err:#}").contains("cairn_reattribution_marks"),
                "{key}: {err:#}"
            );
        }
    }

    /// A countersigner without the time the move took effect is an error, never a mark drawn
    /// with a guessed time; all three keys absent is no countersigner. The name is text or JSON
    /// null (this node cannot name the key), never missing; a lone `in_effect_at` is an error.
    #[test]
    fn a_key_without_its_time_is_an_error() {
        let signed = |mut v: serde_json::Value| {
            v["countersigner_key"] = "k2".into();
            v["countersigner_name"] = "Dr Cid".into();
            v["in_effect_at"] = "2026-12-03T04:50:00+08:00".into();
            v
        };
        for kind in ["arrived", "left"] {
            assert_eq!(super::parse_mark(&whole(kind)).unwrap().countersigned, None);
            let cs = super::parse_mark(&signed(whole(kind)))
                .unwrap()
                .countersigned;
            let cs = cs.unwrap();
            assert_eq!(cs.name.as_deref(), Some("Dr Cid"), "{kind}");
            assert_eq!(cs.in_effect_at.to_rfc3339(), "2026-12-02T20:50:00+00:00");
            let mut null = signed(whole(kind));
            null["countersigner_name"] = serde_json::Value::Null;
            let cs = super::parse_mark(&null).unwrap().countersigned.unwrap();
            assert_eq!(cs.name, None, "{kind}: a key this node cannot name");
            for key in ["in_effect_at", "countersigner_name"] {
                let mut v = signed(whole(kind));
                v.as_object_mut().unwrap().remove(key);
                assert!(super::parse_mark(&v).is_err(), "{kind} without {key}");
            }
            let mut lone = whole(kind);
            lone["in_effect_at"] = "2026-12-03T04:50:00+08:00".into();
            assert!(
                super::parse_mark(&lone).is_err(),
                "{kind}: a lone in_effect_at"
            );
        }
    }

    #[test]
    fn an_event_that_is_not_a_uuid_is_an_error() {
        for kind in ["arrived", "waiting-here"] {
            let bad = with(kind, "events", serde_json::json!(["not-a-uuid"]));
            assert!(super::parse_mark(&bad).is_err(), "{kind}");
        }
    }

    #[test]
    fn the_words_are_the_windows() {
        let words: Vec<&str> = [
            StatementKind::Note,
            StatementKind::AllergyLine,
            StatementKind::MedicationLine,
            StatementKind::DemographicEntry,
            StatementKind::Record,
        ]
        .map(StatementKind::words)
        .to_vec();
        assert_eq!(
            words,
            [
                "A note",
                "An allergy line",
                "A medication line",
                "A demographic entry",
                "A record"
            ]
        );
    }
}
