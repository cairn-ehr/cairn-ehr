//! The marks a move leaves on a chart when the rule does NOT call it in effect, yet someone acted
//! on it all the same (§5.5 reattribution, slice 5b-2; #1305; design
//! `docs/superpowers/specs/2026-12-02-reattribution-slice-5-window-design.md`, "Design — 5b-2").
//!
//! Beside `reattribution_marks` (db/097's slips and "moved here" marks), not inside it: that file
//! would pass 500 lines, and db/097's four kinds are final (a new kind is a new function). db/098's
//! `cairn_reattribution_exception_marks(charts)` answers a different, per-move question: which
//! moves were declined, or countersigned and then withdrawn, and which are in effect here with no
//! countersignature that counts.
//!
//! Flow of [`exception_marks`]: resolve the charts the notes pane shows
//! (`reattribution_marks::notes_pane_charts`, the one rule the marks and the window's Move check
//! share), ask the database once, and turn each jsonb object into an [`ExceptionMark`]. The
//! database decides every rule; this module only reads, and strictly: an unknown kind, or a key a
//! kind needs that is missing, is an error, never a mark dropped or drawn with a guess.
//!
//! A `taken-back` line and a `left-uncounted` line carry no id of the statement's events, and no
//! mark a chart id (5a's rule: a reader of a chart the statement is not on must not learn which
//! statement moved, nor to or from which chart); a `taken-back` line carries no reason either
//! (db/098 does not send one).

use crate::db_diagnosis::LocalDbFault;
use crate::reattribution_marks::notes_pane_charts;
use anyhow::Context;
use chrono::{DateTime, Utc};
use tokio_postgres::GenericClient;
use uuid::Uuid;

/// What happened to a move the rule does not call in effect, as seen from the charts read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExceptionKind {
    /// On the chart the statement stayed on (`from`): another person withdrew a waiting move that
    /// nobody had countersigned.
    Declined,
    /// On `from`: a move that was countersigned (counted or not) and then withdrawn.
    Returned,
    /// On `to`: the same move, seen from the chart it was taken back from.
    TakenBack,
    /// On `to`: a move in effect here with no countersignature that counts (db/093's
    /// `cairn_reattribution_in_effect_uncounted`).
    ArrivedUncounted,
    /// On `from`: the same move, seen from the chart its statement left.
    LeftUncounted,
}

impl ExceptionKind {
    /// The function's word for each kind; `None` for a word this build does not know.
    fn from_word(word: &str) -> Option<Self> {
        match word {
            "declined" => Some(Self::Declined),
            "returned" => Some(Self::Returned),
            "taken-back" => Some(Self::TakenBack),
            "arrived-uncounted" => Some(Self::ArrivedUncounted),
            "left-uncounted" => Some(Self::LeftUncounted),
            _ => None,
        }
    }

    /// The three kinds of the withdrawn group, each of which names who withdrew it and when.
    /// (Both tables here list every kind, so a new kind does not compile until it is placed.)
    fn is_withdrawn(self) -> bool {
        match self {
            Self::Declined | Self::Returned | Self::TakenBack => true,
            Self::ArrivedUncounted | Self::LeftUncounted => false,
        }
    }

    /// The kinds that name the move's events: never one drawn on the destination of a move that
    /// is not there (`TakenBack`) nor the slip's place (`LeftUncounted`).
    pub fn names_events(self) -> bool {
        match self {
            Self::Declined | Self::Returned | Self::ArrivedUncounted => true,
            Self::TakenBack | Self::LeftUncounted => false,
        }
    }
}

/// Who signed a follow-up, and when this node recorded it (the only time it can vouch for).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signed {
    /// The signer, when this node can name the key (`cairn_note_signer_name`).
    pub name: Option<String>,
    /// When this node recorded the follow-up event (its arrival here), not when it was signed.
    pub recorded_at: DateTime<Utc>,
}

/// The countersign that names a move: a counted one before one that is not, then the one this
/// node recorded first (db/098).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamingCountersign {
    /// The countersigner, when this node can name the key.
    pub name: Option<String>,
    /// When this node recorded the countersign.
    pub recorded_at: DateTime<Utc>,
    /// False when it was signed with a key of the mover's own (the mover's key itself, which a
    /// peer that skipped its door can send, or another key of the mover's actor): it does not
    /// count.
    pub counts: bool,
}

/// One move's exception mark on the charts read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExceptionMark {
    /// The move (the reattribution event).
    pub move_id: Uuid,
    pub kind: ExceptionKind,
    /// Who moved it, when this node can name the key.
    pub mover_name: Option<String>,
    /// When the move was recorded here.
    pub recorded_at: DateTime<Utc>,
    /// The mover's reason, as signed. A peer's text: draw it on its own, never join it into a
    /// sentence. Empty on `TakenBack`: the floor does not send it (the statement is not on that
    /// chart, and the reason was written about the other chart's patient).
    pub reason: String,
    /// The move's events; empty for `TakenBack` and `LeftUncounted`, which never name one.
    pub events: Vec<Uuid>,
    /// The types of the events concerned that are held here, so the window can say what moved.
    pub event_types: Vec<String>,
    /// Who withdrew the move and when this node recorded it: `Some` for the three withdrawn
    /// kinds, `None` for the two uncounted ones.
    pub withdrawn: Option<Signed>,
    /// The countersign that names the move, when one does.
    pub countersign: Option<NamingCountersign>,
}

const EXCEPTION_MARKS_SQL: &str =
    "SELECT m::text FROM cairn_reattribution_exception_marks($1::text[]::uuid[]) m";

/// The exception marks of the charts the notes pane shows for `patient` (`notes_pane_charts`).
/// An object whose `kind` this build does not know is an error, never skipped: a dropped mark
/// would hide a move from the clinician (db/097's rule, for the same reason).
pub async fn exception_marks(
    client: &(impl GenericClient + Sync),
    patient: Uuid,
) -> anyhow::Result<Vec<ExceptionMark>> {
    let charts = notes_pane_charts(client, patient).await?;
    let shown: Vec<String> = charts.members().iter().map(Uuid::to_string).collect();
    let rows = client
        .query(EXCEPTION_MARKS_SQL, &[&shown])
        .await
        .map_err(|e| LocalDbFault::new("reading the exception marks on the chart", e))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(parse_exception_mark(&serde_json::from_str(
            &r.get::<_, String>(0),
        )?)?);
    }
    Ok(out)
}

/// The error every parse failure carries, so a failed read names the function it came from.
fn bad(v: &serde_json::Value, what: &str) -> anyhow::Error {
    anyhow::anyhow!("cairn_reattribution_exception_marks: {what} in {v}")
}

/// `v[key]` as text; a missing key or a non-string is an error.
fn text<'a>(v: &'a serde_json::Value, key: &str) -> anyhow::Result<&'a str> {
    v[key]
        .as_str()
        .ok_or_else(|| bad(v, &format!("no text `{key}`")))
}

/// `v[key]` as a name: JSON null when this node cannot name the key, else text; missing or any
/// other value is an error, never read as "not enrolled here".
fn name(v: &serde_json::Value, key: &str) -> anyhow::Result<Option<String>> {
    match v.get(key) {
        Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(s)) => Ok(Some(s.clone())),
        _ => Err(bad(v, &format!("no name `{key}`"))),
    }
}

/// `v[key]` as a time (the database's `timestamptz`, RFC 3339).
fn time(v: &serde_json::Value, key: &str) -> anyhow::Result<DateTime<Utc>> {
    Ok(DateTime::parse_from_rfc3339(text(v, key)?)
        .map_err(|_| bad(v, &format!("`{key}` not a time")))?
        .with_timezone(&Utc))
}

/// `v[key]` as an array of strings; an element that is not one is an error, never dropped.
fn strings<'a>(v: &'a serde_json::Value, key: &str) -> anyhow::Result<Vec<&'a str>> {
    let not = || bad(v, &format!("`{key}` is not strings"));
    v[key]
        .as_array()
        .ok_or_else(not)?
        .iter()
        .map(|x| x.as_str().ok_or_else(not))
        .collect()
}

/// One object of `cairn_reattribution_exception_marks` as an [`ExceptionMark`]. Required on every
/// kind: `move`, `kind`, `mover_name` (null or text), `recorded_at`, `event_types`. `basis` and
/// `reason` are required on every kind but `taken-back`, which carries neither. `events` is
/// required on the kinds that name events and never read on the two that do not. The withdrawn
/// group's `withdrawn_by_key`, `withdrawn_by_name` and `withdrawn_at` are required on it and
/// never read on the uncounted kinds. `returned` and `taken-back` say a countersign names the
/// move (db/098 makes them those kinds BECAUSE one does), so on them the countersign is required;
/// `declined` says none does, so on it a countersign is an error (the sentence would drop it).
fn parse_exception_mark(v: &serde_json::Value) -> anyhow::Result<ExceptionMark> {
    let word = text(v, "kind")?;
    let kind =
        ExceptionKind::from_word(word).ok_or_else(|| bad(v, &format!("unknown kind `{word}`")))?;
    let events = if kind.names_events() {
        strings(v, "events")?
            .into_iter()
            .map(str::parse)
            .collect::<Result<_, _>>()
            .with_context(|| bad(v, "`events` not uuids"))?
    } else {
        Vec::new()
    };
    let withdrawn = if kind.is_withdrawn() {
        text(v, "withdrawn_by_key")?;
        Some(Signed {
            name: name(v, "withdrawn_by_name")?,
            recorded_at: time(v, "withdrawn_at")?,
        })
    } else {
        None
    };
    let reason = if kind == ExceptionKind::TakenBack {
        String::new()
    } else {
        text(v, "basis")?;
        text(v, "reason")?.to_string()
    };
    let countersign = parse_countersign(v)?;
    if matches!(kind, ExceptionKind::Returned | ExceptionKind::TakenBack) && countersign.is_none() {
        return Err(bad(v, "no countersign on a kind that says one"));
    }
    if kind == ExceptionKind::Declined && countersign.is_some() {
        return Err(bad(v, "a countersign on `declined`, which says none"));
    }
    Ok(ExceptionMark {
        move_id: text(v, "move")?
            .parse()
            .with_context(|| bad(v, "`move` not a uuid"))?,
        kind,
        mover_name: name(v, "mover_name")?,
        recorded_at: time(v, "recorded_at")?,
        reason,
        events,
        event_types: strings(v, "event_types")?
            .into_iter()
            .map(str::to_string)
            .collect(),
        withdrawn,
        countersign,
    })
}

/// The four countersign keys of one object: all absent is `None` (no countersign names the move).
/// Any present means all must be: `countersigner_key` text, `countersigner_name` null or text,
/// `countersigned_at` a time, `countersign_counts` a boolean; never guessed.
fn parse_countersign(v: &serde_json::Value) -> anyhow::Result<Option<NamingCountersign>> {
    const KEYS: [&str; 4] = [
        "countersigner_key",
        "countersigner_name",
        "countersigned_at",
        "countersign_counts",
    ];
    if KEYS.iter().all(|k| v.get(k).is_none()) {
        return Ok(None);
    }
    text(v, "countersigner_key")?;
    Ok(Some(NamingCountersign {
        name: name(v, "countersigner_name")?,
        recorded_at: time(v, "countersigned_at")?,
        counts: v["countersign_counts"]
            .as_bool()
            .ok_or_else(|| bad(v, "no boolean `countersign_counts`"))?,
    }))
}

#[cfg(test)]
mod tests {
    use super::{parse_exception_mark, ExceptionKind};
    use serde_json::{json, Value};

    const WORDS: [(&str, ExceptionKind); 5] = [
        ("declined", ExceptionKind::Declined),
        ("returned", ExceptionKind::Returned),
        ("taken-back", ExceptionKind::TakenBack),
        ("arrived-uncounted", ExceptionKind::ArrivedUncounted),
        ("left-uncounted", ExceptionKind::LeftUncounted),
    ];

    /// A whole object of `kind`, `events` and the withdrawal's keys included whatever the kind;
    /// as db/098 sends one, `returned` and `taken-back` carry a countersign (one that does not
    /// count) and `taken-back` no `basis` or `reason`.
    fn whole(kind: &str) -> Value {
        let v = json!({
            "move": "01938a6e-0000-7000-8000-000000000001", "kind": kind,
            "mover_key": "k", "mover_name": "Dr Bea",
            "recorded_at": "2026-12-03T04:43:47.089322+08:00",
            "basis": "misfiled", "reason": "r",
            "events": ["01938a6e-0000-7000-8000-000000000002"],
            "event_types": ["clinical.note.asserted"],
            "withdrawn_by_key": "k3", "withdrawn_by_name": "Dr Eve",
            "withdrawn_at": "2026-12-03T05:00:00+08:00"
        });
        match kind {
            "returned" => countersigned(v),
            "taken-back" => without(without(countersigned(v), "basis"), "reason"),
            _ => v,
        }
    }

    fn without(v: Value, key: &str) -> Value {
        let mut v = v;
        v.as_object_mut().unwrap().remove(key);
        v
    }

    fn with(v: Value, key: &str, value: Value) -> Value {
        let mut v = v;
        v[key] = value;
        v
    }

    /// `v` with the four countersign keys.
    fn countersigned(v: Value) -> Value {
        let v = with(v, "countersigner_key", json!("k2"));
        let v = with(v, "countersigner_name", json!("Dr Cid"));
        let v = with(v, "countersigned_at", json!("2026-12-03T04:50:00+08:00"));
        with(v, "countersign_counts", json!(false))
    }

    /// All five words parse, and an unknown word is an error, never a mark dropped unseen.
    #[test]
    fn every_kind_word_parses_and_an_unknown_one_is_an_error() {
        for (word, kind) in WORDS {
            assert_eq!(
                parse_exception_mark(&whole(word)).unwrap().kind,
                kind,
                "{word}"
            );
        }
        assert!(parse_exception_mark(&whole("undone")).is_err());
        assert!(parse_exception_mark(&without(whole("declined"), "kind")).is_err());
    }

    /// `withdrawn` is `Some` for the three withdrawn kinds and `None` for the two uncounted ones,
    /// whose withdrawal keys are never read.
    #[test]
    fn the_withdrawn_group_names_its_withdrawal() {
        for (word, kind) in WORDS {
            let mark = parse_exception_mark(&whole(word)).unwrap();
            match kind {
                ExceptionKind::Declined | ExceptionKind::Returned | ExceptionKind::TakenBack => {
                    let w = mark.withdrawn.expect(word);
                    assert_eq!(w.name.as_deref(), Some("Dr Eve"), "{word}");
                    assert_eq!(w.recorded_at.to_rfc3339(), "2026-12-02T21:00:00+00:00");
                }
                ExceptionKind::ArrivedUncounted | ExceptionKind::LeftUncounted => {
                    assert_eq!(mark.withdrawn, None, "{word}");
                    let bare = ["withdrawn_by_key", "withdrawn_by_name", "withdrawn_at"]
                        .iter()
                        .fold(whole(word), |v, k| without(v, k));
                    assert!(parse_exception_mark(&bare).is_ok(), "{word}");
                }
            }
        }
    }

    /// A withdrawn kind without one of its withdrawal keys is an error; a withdrawer this node
    /// cannot name is JSON null, never missing.
    #[test]
    fn a_withdrawn_kind_without_its_withdrawal_is_an_error() {
        for word in ["declined", "returned", "taken-back"] {
            for key in ["withdrawn_by_key", "withdrawn_by_name", "withdrawn_at"] {
                let v = without(whole(word), key);
                assert!(parse_exception_mark(&v).is_err(), "{word} without {key}");
            }
            let v = with(whole(word), "withdrawn_by_name", Value::Null);
            let w = parse_exception_mark(&v).unwrap().withdrawn.unwrap();
            assert_eq!(w.name, None, "{word}");
            let v = with(whole(word), "withdrawn_at", json!("yesterday"));
            assert!(parse_exception_mark(&v).is_err(), "{word}: not a time");
        }
    }

    /// `declined`, `returned` and `arrived-uncounted` must name their events; `taken-back` and
    /// `left-uncounted` never do, and an `events` key on one is never read.
    #[test]
    fn only_the_kinds_that_name_events_read_them() {
        for (word, kind) in WORDS {
            let mark = parse_exception_mark(&whole(word)).unwrap();
            let names = !matches!(
                kind,
                ExceptionKind::TakenBack | ExceptionKind::LeftUncounted
            );
            assert_eq!(mark.events.is_empty(), !names, "{word}");
            let missing = parse_exception_mark(&without(whole(word), "events"));
            assert_eq!(missing.is_err(), names, "{word} without events");
            if names {
                let bad = with(whole(word), "events", json!(["not-a-uuid"]));
                assert!(parse_exception_mark(&bad).is_err(), "{word}");
            }
        }
    }

    /// Every kind must say its event types and its mover (null or text).
    #[test]
    fn every_kind_needs_its_common_keys() {
        for (word, _) in WORDS {
            for key in ["move", "mover_name", "recorded_at", "event_types"] {
                let v = without(whole(word), key);
                assert!(parse_exception_mark(&v).is_err(), "{word} without {key}");
            }
            let v = with(whole(word), "mover_name", Value::Null);
            assert_eq!(parse_exception_mark(&v).unwrap().mover_name, None, "{word}");
            let v = with(
                whole(word),
                "event_types",
                json!(["clinical.note.asserted", 1]),
            );
            assert!(parse_exception_mark(&v).is_err(), "{word}");
        }
    }

    /// Every kind but `taken-back` must carry its `basis` and `reason`. `taken-back` has neither
    /// (db/098 sends none: the statement is not on that chart); a `reason` sent is dropped.
    #[test]
    fn every_kind_but_taken_back_needs_its_basis_and_reason() {
        for (word, kind) in WORDS {
            let taken_back = kind == ExceptionKind::TakenBack;
            for key in ["basis", "reason"] {
                let missing = parse_exception_mark(&without(whole(word), key));
                assert_eq!(missing.is_err(), !taken_back, "{word} without {key}");
            }
            let sent = with(whole(word), "reason", "r".into()); // #1310
            let reason = parse_exception_mark(&sent).unwrap().reason;
            assert_eq!(reason, if taken_back { "" } else { "r" }, "{word}");
        }
    }

    /// No countersign keys is no countersign, and an error on `returned` and `taken-back`, which
    /// say one names the move; all four is one, and an error on `declined`, which says none does;
    /// any one missing is an error.
    #[test]
    fn a_countersign_is_all_four_keys_or_none() {
        for (word, kind) in WORDS {
            let bare = ["countersigner_key", "countersigner_name"]
                .into_iter()
                .chain(["countersigned_at", "countersign_counts"])
                .fold(whole(word), without);
            let says_one = matches!(kind, ExceptionKind::Returned | ExceptionKind::TakenBack);
            match parse_exception_mark(&bare) {
                Ok(mark) => assert!(!says_one && mark.countersign.is_none(), "{word}"),
                Err(_) => assert!(says_one, "{word}: no countersign is an error"),
            }
            let both = parse_exception_mark(&countersigned(whole(word)));
            if kind == ExceptionKind::Declined {
                assert!(both.is_err(), "declined says no countersign names it");
                continue;
            }
            let cs = both.unwrap().countersign.expect(word);
            assert_eq!(cs.name.as_deref(), Some("Dr Cid"), "{word}");
            assert!(!cs.counts, "{word}");
            assert_eq!(cs.recorded_at.to_rfc3339(), "2026-12-02T20:50:00+00:00");
            for key in [
                "countersigner_key",
                "countersigner_name",
                "countersigned_at",
                "countersign_counts",
            ] {
                let v = without(countersigned(whole(word)), key);
                assert!(parse_exception_mark(&v).is_err(), "{word} without {key}");
            }
            let v = with(
                countersigned(whole(word)),
                "countersign_counts",
                json!("yes"),
            );
            assert!(
                parse_exception_mark(&v).is_err(),
                "{word}: counts not a boolean"
            );
        }
    }

    /// Every parse failure names the read it came from (db_errors_stay_legible's rule for the
    /// database call, applied to the parse).
    #[test]
    fn a_bad_value_names_the_read() {
        for (key, value) in [
            ("move", json!("not-a-uuid")),
            ("recorded_at", json!("yesterday")),
            ("events", json!(["not-a-uuid"])),
            ("kind", json!("undone")),
        ] {
            let err = parse_exception_mark(&with(whole("declined"), key, value)).unwrap_err();
            assert!(
                format!("{err:#}").contains("cairn_reattribution_exception_marks"),
                "{key}: {err:#}"
            );
        }
    }
}
