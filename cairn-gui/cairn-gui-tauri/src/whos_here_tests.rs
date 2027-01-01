//! Tests for `whos_here.rs`: the pure claim/recent/bookmark rules, the words a claimed name reads
//! as, the launch flag's bounds, and — against `AppState::mock`, no Tauri runtime — that a pick
//! and the re-lock forget the held key and that a pick's offer is openable.
use super::*;
use crate::funnel::commands::{close_chart_impl, open_chart_impl};
use crate::funnel::view::header_from_candidate;
use crate::funnel::view::tests::sample_candidate;
use crate::state::{Now, SessionKey, IDLE_TIMEOUT};

/// `sample_candidate`'s chart as it stands open after a pick from a list.
fn sample_chart() -> OpenChart {
    let c = sample_candidate();
    OpenChart {
        patient: c.patient_id,
        header: header_from_candidate(&c),
    }
}

fn named(staff_id: &str, display_name: &str) -> Claim {
    Claim::Named {
        staff_id: staff_id.into(),
        display_name: display_name.into(),
    }
}

fn here() -> Here {
    Here::new(DEFAULT_IDLE_LOCK)
}

#[test]
fn pick_named_then_forget_keeps_bookmarks() {
    let mut h = here();
    h.pick(named("nurse-a", "Nurse A"));
    h.remember_chart(&sample_chart());
    h.forget_claim();
    assert_eq!(h.claim(), &Claim::NotAsked);
    assert_eq!(h.offer(), None, "nobody is named, so nothing is offered");
    assert_eq!(h.recent(), [("nurse-a".into(), "Nurse A".into())]);
    h.pick(named("nurse-a", "Nurse A"));
    assert_eq!(h.offer(), Some(&sample_chart()), "her bookmark survived");
    // Another person's pick does not see it.
    h.pick(named("dr-b", "Dr B"));
    assert_eq!(h.offer(), None);
}

#[test]
fn remember_chart_ignored_unless_named() {
    let mut h = here();
    h.remember_chart(&sample_chart());
    h.pick(Claim::Unknown);
    h.remember_chart(&sample_chart());
    assert_eq!(h.offer(), None);
    h.pick(named("nurse-a", "Nurse A"));
    assert_eq!(h.offer(), None, "neither earlier chart was hers");
    assert!(h.recent().iter().all(|(id, _)| id == "nurse-a"));
}

#[test]
fn recent_is_capped_at_8_and_deduped() {
    let mut h = here();
    for n in 0..10 {
        h.pick(named(&format!("s{n}"), &format!("Staff {n}")));
    }
    h.pick(named("s5", "Staff 5"));
    let ids: Vec<&str> = h.recent().iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["s5", "s9", "s8", "s7", "s6", "s4", "s3", "s2"]);
    h.pick(Claim::Unknown);
    assert_eq!(h.recent().len(), 8, "Don't know is nobody to remember");
}

#[test]
fn claimed_name_words() {
    let a = claimed_name(Some("Nurse A"));
    assert_eq!(a.shown, "?Nurse A");
    assert_eq!(a.spoken, "unverified Nurse A");
    let none = claimed_name(None);
    assert_eq!(none.shown, "writer not known");
    assert_eq!(none.spoken, "writer not known");
}

#[test]
fn the_bar_says_who_is_writing() {
    assert_eq!(
        claim_view(&named("nurse-a", "Nurse A")).words,
        "Writing as Nurse A"
    );
    let unknown = claim_view(&Claim::Unknown);
    assert_eq!(unknown.kind, "unknown");
    assert_eq!(unknown.staff_id, None);
    assert_eq!(claim_view(&Claim::NotAsked).kind, "not-asked");
}

#[test]
fn the_directory_lists_recent_people_first() {
    let entry = |id: &str| StaffEntry {
        staff_id: id.into(),
        display_name: id.to_uppercase(),
        role: "nurse".into(),
    };
    let recent = [
        ("c".to_string(), "C".to_string()),
        ("gone".to_string(), "Gone".to_string()),
        ("a".to_string(), "A".to_string()),
    ];
    let view = directory_view(vec![entry("a"), entry("b"), entry("c")], &recent);
    let ids: Vec<(&str, bool)> = view
        .iter()
        .map(|e| (e.staff_id.as_str(), e.recent))
        .collect();
    // A recent person no longer in the directory is not offered.
    assert_eq!(ids, [("c", true), ("a", true), ("b", false)]);
}

#[test]
fn idle_lock_minutes_bounds() {
    assert!(parse_idle_lock_minutes("0").is_err());
    assert!(parse_idle_lock_minutes("241").is_err());
    assert!(parse_idle_lock_minutes("soon").is_err());
    assert_eq!(
        parse_idle_lock_minutes("15"),
        Ok(Duration::from_secs(15 * 60))
    );
    assert!(parse_idle_lock_minutes("1").is_ok() && parse_idle_lock_minutes("240").is_ok());
    assert_eq!(DEFAULT_IDLE_LOCK, Duration::from_secs(15 * 60));
}

/// A mock window holding a key, as a key-hold terminal would after an act.
fn holding_a_key() -> AppState {
    let mut state = AppState::mock(None);
    state.key_hold = IDLE_TIMEOUT;
    state.session.try_lock().expect("uncontended").key = Some(SessionKey::for_test(Now::read()));
    state
}

/// Read the slot directly: `key_status` would expire the key itself on a zero hold.
async fn key_is_held(state: &AppState) -> bool {
    state.session.lock().await.key.is_some()
}

/// Design §3.1 review finding: Dr B, switched in, must never sign with Dr A's held key.
#[tokio::test]
async fn pick_forgets_the_held_key() {
    let state = holding_a_key();
    let picked = whos_here_pick_impl(&state, Some("dr-b")).await.unwrap();
    assert_eq!(picked.claim.staff_id.as_deref(), Some("dr-b"));
    assert!(!key_is_held(&state).await);
    let state = holding_a_key();
    whos_here_pick_impl(&state, None).await.unwrap();
    assert!(!key_is_held(&state).await, "Don't know forgets it too");
}

/// A pick of someone not enrolled is refused — and the key and the old claim are forgotten anyway:
/// someone new is at the keyboard.
#[tokio::test]
async fn a_pick_of_someone_not_enrolled_names_nobody() {
    let state = holding_a_key();
    whos_here_pick_impl(&state, Some("nurse-a")).await.unwrap();
    let err = whos_here_pick_impl(&state, Some("mallory"))
        .await
        .unwrap_err();
    assert!(err.text.contains("not an enrolled member"), "{}", err.text);
    assert_eq!(state.whos_here.lock().await.claim(), &Claim::NotAsked);
    assert!(!key_is_held(&state).await);
}

#[tokio::test]
async fn relock_forgets_claim_and_key() {
    let state = holding_a_key();
    whos_here_pick_impl(&state, Some("nurse-a")).await.unwrap();
    // She signs, and her key is held again.
    state.session.lock().await.key = Some(SessionKey::for_test(Now::read()));
    let lock = relock_impl(&state).await;
    assert_eq!(lock.whos_here.kind, "not-asked");
    assert_eq!(lock.idle_lock_secs, 15 * 60);
    assert!(!key_is_held(&state).await);
    assert_eq!(
        state.whos_here.lock().await.recent().len(),
        1,
        "recent kept"
    );
}

/// The offer IS a list on screen, so `open_chart`'s rule (only a chart some list showed) holds:
/// it opens the named person's own bookmark, and nobody else's.
#[tokio::test]
async fn an_offered_chart_becomes_openable() {
    let state = AppState::mock(None);
    let c = sample_candidate();
    let id = c.patient_id.to_string();
    whos_here_pick_impl(&state, Some("nurse-a")).await.unwrap();
    state.shown.lock().await.insert(c.patient_id, c.clone());
    open_chart_impl(&state, &id).await.unwrap();
    close_chart_impl(&state).await;
    assert!(
        open_chart_impl(&state, &id).await.is_err(),
        "no list shows it"
    );

    let nobody = whos_here_pick_impl(&state, None).await.unwrap();
    assert!(nobody.offer.is_none());
    let back = whos_here_pick_impl(&state, Some("nurse-a")).await.unwrap();
    assert_eq!(back.offer.map(|h| h.patient_id), Some(id.clone()));
    // A close takes the offer off the screen: every switch runs one, and Back keeps the claim.
    close_chart_impl(&state).await;
    assert!(open_chart_impl(&state, &id).await.is_err(), "it left");
    whos_here_pick_impl(&state, Some("nurse-a")).await.unwrap();
    assert_eq!(open_chart_impl(&state, &id).await.unwrap().patient_id, id);
}

/// #972: a chart the named person REGISTERED is theirs as much as one picked from a list. The
/// offer carries the header that stood over it — the date of birth as typed, not an age.
#[tokio::test]
async fn a_registered_chart_is_offered_back() {
    use crate::funnel::commands::{prompt_search_impl, register_impl};
    let state = AppState::mock(None);
    whos_here_pick_impl(&state, Some("nurse-a")).await.unwrap();
    let form = cairn_gui_funnel::FormSnapshot {
        revision: 1,
        raw_name: "Zebedee Quillfeather".into(),
        birth_date: "1961-03-09".into(),
    };
    let prompt = prompt_search_impl(&state, form, true).await.unwrap();
    let opened = register_impl(&state, prompt.token.expect("a token"))
        .await
        .unwrap();
    close_chart_impl(&state).await;

    whos_here_pick_impl(&state, Some("dr-b")).await.unwrap();
    let back = whos_here_pick_impl(&state, Some("nurse-a")).await.unwrap();
    assert_eq!(back.offer.as_ref(), Some(&opened), "the header she saw");
    assert_eq!(opened.born, "born 1961-03-09");
    let id = opened.patient_id.clone();
    assert_eq!(open_chart_impl(&state, &id).await.unwrap(), opened);
}

/// #972: nobody is named at launch, so a `--patient` chart becomes the bookmark of whoever is
/// named over it (New note asks who's here with the chart still open). So does a chart opened
/// from a list before anyone was named: the same moment, the same rule.
#[tokio::test]
async fn a_chart_open_when_someone_is_named_is_offered_back() {
    let launched = chart(7);
    let state = AppState::mock(Some(launched));
    let over_it = whos_here_pick_impl(&state, Some("nurse-a")).await.unwrap();
    assert_eq!(over_it.offer, None, "never a return to the chart on screen");
    close_chart_impl(&state).await;

    let other = whos_here_pick_impl(&state, Some("dr-b")).await.unwrap();
    assert_eq!(other.offer, None, "it was never Dr B's");
    let back = whos_here_pick_impl(&state, Some("nurse-a")).await.unwrap();
    let id = launched.to_string();
    assert_eq!(back.offer.map(|h| h.patient_id), Some(id.clone()));
    assert_eq!(open_chart_impl(&state, &id).await.unwrap().patient_id, id);
}

/// "Don't know" over an open chart names nobody, so the chart is nobody's bookmark; and another
/// person's bookmark is not openable by id (only the named person's own offer is on screen).
#[tokio::test]
async fn only_the_named_persons_own_bookmark_opens() {
    let launched = chart(7);
    let id = launched.to_string();
    let state = AppState::mock(Some(launched));
    whos_here_pick_impl(&state, None).await.unwrap();
    close_chart_impl(&state).await;
    let a = whos_here_pick_impl(&state, Some("nurse-a")).await.unwrap();
    assert_eq!(a.offer, None, "it was open under Don't know");

    let state = AppState::mock(Some(launched));
    whos_here_pick_impl(&state, Some("nurse-a")).await.unwrap();
    close_chart_impl(&state).await;
    whos_here_pick_impl(&state, Some("dr-b")).await.unwrap();
    let refused = open_chart_impl(&state, &id).await.unwrap_err();
    assert!(refused.contains("not in a list on screen"), "{refused}");
}

/// Fixture mode has a directory, so the operator accessibility pass can walk the picker.
#[tokio::test]
async fn fixture_mode_lists_its_staff() {
    let state = AppState::mock(None);
    whos_here_pick_impl(&state, Some("dr-b")).await.unwrap();
    let dir = whos_here_directory_impl(&state).await.unwrap();
    assert_eq!(dir[0].staff_id, "dr-b");
    assert!(dir[0].recent);
    assert!(dir.iter().any(|e| e.staff_id == "nurse-a" && !e.recent));
}

/// #1128: a key released for someone other than the person named is never held for the next act,
/// or that person's next presses would sign with it. Compared by KEY, never by staff-ID text.
/// The named person's own key is held under the CLAIM's staff ID, not the typed one: the strip
/// returns to the claim's ID after the act, so a hold under "DrA" would be forgotten by the very
/// next press carrying "dra" (a case-different ID is the same person to the vault).
#[test]
fn only_the_named_persons_own_key_is_held() {
    let dra = named("dra", "Dr A");
    assert_eq!(dra.hold_under(Some("kid-a"), "kid-a", "dra"), Some("dra"));
    assert_eq!(
        dra.hold_under(Some("kid-a"), "kid-a", "DrA"),
        Some("dra"),
        "held under the claim's ID, the one the strip shows for the next press"
    );
    assert_eq!(
        dra.hold_under(Some("kid-a"), "kid-b", "drb"),
        None,
        "Dr B's key under Dr A's claim"
    );
    assert_eq!(
        dra.hold_under(None, "kid-b", "drb"),
        None,
        "the named person's key could not be read"
    );
    // Nobody named: the hold is the personal workstation's (ADR-0083 §8); nobody to mis-sign for.
    assert_eq!(
        Claim::NotAsked.hold_under(None, "kid-b", "drb"),
        Some("drb")
    );
    assert_eq!(Claim::Unknown.hold_under(None, "kid-b", "drb"), Some("drb"));
}

/// #1128 review: a sign press can take the database between a pick's first wipe and its new
/// claim (the directory read waits on the same connection), read the interim "nobody named", and
/// hold its key. The pick wipes again AFTER the claim is set, so such a key is wiped, or refused
/// by the generation check if its store is still in flight.
#[test]
fn a_pick_wipes_the_held_key_again_after_setting_the_claim() {
    let flat: String =
        crate::source_guard::rust_fn(include_str!("whos_here.rs"), "whos_here_pick_impl")
            .split_whitespace()
            .collect();
    let pick = flat.find("here.pick(claim);").expect(&flat);
    assert!(
        flat[pick..].contains("state.forget_held_key().await;"),
        "{flat}"
    );
}

// ---- This sitting's charts (reattribution slice 5a): the terminal's, not a person's. ----

/// Chart `n` of a test sitting.
fn chart(n: u128) -> uuid::Uuid {
    uuid::Uuid::from_u128(n)
}

/// A test instant, `minute` minutes into a fixed hour.
fn at(minute: i64) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::from_timestamp(1_800_000_000 + minute * 60, 0).expect("a valid instant")
}

/// The sitting's charts, newest first, without their times. Their openings are kept and forgotten
/// with them, whatever the test does.
async fn sitting_of(state: &AppState) -> Vec<uuid::Uuid> {
    let here = state.whos_here.lock().await;
    let charts: Vec<_> = here.sitting().iter().map(|(c, _)| *c).collect();
    assert_eq!(here.openings().charts(), charts);
    charts
}

/// Closing the chart ends its opening: an entry made later is not "while this chart was open".
#[tokio::test]
async fn closing_the_chart_ends_its_opening() {
    let state = AppState::mock(None);
    let mut here = state.whos_here.lock().await;
    here.opened(chart(1), at(1));
    let (one, now) = (cairn_medication_view::ChartSet::single(chart(1)), at(9));
    let ends = |h: &Here| h.openings().spans(&one, Now::read(), now).known[0].to;
    assert_eq!(ends(&here), None);
    drop(here);
    crate::funnel::commands::close_chart_impl(&state).await;
    assert!(ends(&*state.whos_here.lock().await).is_some());
}

#[test]
fn opened_keeps_five_newest_first_once_each() {
    let mut h = here();
    for n in 1..=7 {
        h.opened(chart(n), at(n as i64));
    }
    h.opened(chart(4), at(10));
    assert_eq!(
        h.sitting(),
        [
            (chart(4), at(10)),
            (chart(7), at(7)),
            (chart(6), at(6)),
            (chart(5), at(5)),
            (chart(3), at(3)),
        ],
        "a chart opened again moves to the front with its new time, listed once"
    );
    assert_eq!(SITTING_CAP, 5);
}

/// The commonest misfile: both charts were opened before anyone said who is here.
#[test]
fn a_chart_opened_with_nobody_named_is_remembered() {
    let mut h = here();
    h.opened(chart(1), at(1));
    assert_eq!(h.claim(), &Claim::NotAsked);
    assert_eq!(h.sitting(), [(chart(1), at(1))]);
}

/// The first pick after "not asked" is the same sitting, named or "Don't know".
#[tokio::test]
async fn the_first_naming_keeps_the_sitting() {
    let state = AppState::mock(None);
    state.whos_here.lock().await.opened(chart(1), at(1));
    whos_here_pick_impl(&state, None).await.unwrap();
    whos_here_pick_impl(&state, Some("nurse-a")).await.unwrap();
    assert_eq!(sitting_of(&state).await, [chart(1)]);
}

/// Through the pick command itself, which forgets the claim before it picks: the sitting's owner
/// is its own field, so a forgotten claim does not make the next person "the first naming".
#[tokio::test]
async fn naming_someone_else_empties_it() {
    let state = AppState::mock(None);
    whos_here_pick_impl(&state, Some("nurse-a")).await.unwrap();
    state.whos_here.lock().await.opened(chart(1), at(1));
    whos_here_pick_impl(&state, Some("dr-b")).await.unwrap();
    assert!(sitting_of(&state).await.is_empty());
    // Dr B now owns the sitting: what is opened next is kept for him.
    state.whos_here.lock().await.opened(chart(2), at(2));
    whos_here_pick_impl(&state, Some("dr-b")).await.unwrap();
    assert_eq!(sitting_of(&state).await, [chart(2)]);
}

#[tokio::test]
async fn dont_know_after_a_named_person_empties_it() {
    let state = AppState::mock(None);
    whos_here_pick_impl(&state, Some("nurse-a")).await.unwrap();
    state.whos_here.lock().await.opened(chart(1), at(1));
    whos_here_pick_impl(&state, None).await.unwrap();
    assert!(sitting_of(&state).await.is_empty());
    // Nobody owns it now, so the next naming keeps what was opened meanwhile.
    state.whos_here.lock().await.opened(chart(2), at(2));
    whos_here_pick_impl(&state, Some("dr-b")).await.unwrap();
    assert_eq!(sitting_of(&state).await, [chart(2)]);
}

#[tokio::test]
async fn naming_the_same_person_again_keeps_it() {
    let state = AppState::mock(None);
    whos_here_pick_impl(&state, Some("nurse-a")).await.unwrap();
    state.whos_here.lock().await.opened(chart(1), at(1));
    whos_here_pick_impl(&state, Some("nurse-a")).await.unwrap();
    assert_eq!(sitting_of(&state).await, [chart(1)]);
}

/// A refused pick (someone not enrolled) forgets the claim but not the sitting's owner: the next
/// real pick decides, as if the refused one had not happened.
#[tokio::test]
async fn a_refused_pick_keeps_the_sittings_owner() {
    let state = AppState::mock(None);
    whos_here_pick_impl(&state, Some("nurse-a")).await.unwrap();
    state.whos_here.lock().await.opened(chart(1), at(1));
    whos_here_pick_impl(&state, Some("mallory"))
        .await
        .unwrap_err();
    whos_here_pick_impl(&state, Some("dr-b")).await.unwrap();
    assert!(sitting_of(&state).await.is_empty(), "someone else named");

    let state = AppState::mock(None);
    whos_here_pick_impl(&state, Some("nurse-a")).await.unwrap();
    state.whos_here.lock().await.opened(chart(1), at(1));
    whos_here_pick_impl(&state, Some("mallory"))
        .await
        .unwrap_err();
    whos_here_pick_impl(&state, Some("nurse-a")).await.unwrap();
    assert_eq!(
        sitting_of(&state).await,
        [chart(1)],
        "the same person again"
    );
}

/// The idle re-lock ends the sitting, and its owner with it: the next naming starts a new one.
#[tokio::test]
async fn the_relock_empties_it() {
    let state = AppState::mock(None);
    whos_here_pick_impl(&state, Some("nurse-a")).await.unwrap();
    state.whos_here.lock().await.opened(chart(1), at(1));
    relock_impl(&state).await;
    assert!(sitting_of(&state).await.is_empty());
    state.whos_here.lock().await.opened(chart(2), at(2));
    whos_here_pick_impl(&state, Some("dr-b")).await.unwrap();
    assert_eq!(
        sitting_of(&state).await,
        [chart(2)],
        "after the re-lock nobody owns the sitting, so Dr B's naming keeps it"
    );
}

/// The per-person bookmark and its offer do not follow the sitting: opening a chart bookmarks
/// only through `remember_chart`, and a sitting emptied by a new name or the re-lock keeps them.
#[test]
fn the_bookmark_offer_is_unchanged() {
    let mut h = here();
    let c = sample_chart();
    h.opened(c.patient, at(1));
    h.pick(named("nurse-a", "Nurse A"));
    assert_eq!(h.offer(), None, "a sitting's chart is not a bookmark");
    h.remember_chart(&c);
    h.forget_claim();
    h.pick(named("dr-b", "Dr B"));
    h.end_sitting();
    h.forget_claim();
    h.pick(named("nurse-a", "Nurse A"));
    assert_eq!(h.offer(), Some(&c), "her bookmark outlived both");
    assert_eq!(h.recent().len(), 2);
}
