//! Issue #970: how a Sign's outcome is said once a who's-here switch has taken the chart off
//! screen. Split out of `whos_here_webview_tests.rs` (at the 500-line house limit), whose
//! `a_sign_settled_during_a_switch_is_said_in_the_picker` pins the other three outcomes.
//! Issue #986 added what a failed Sign leads with in the note pane, and the already-discarded
//! draft, which a Discard meets too.
//!
//! As there, the scripts have no test rig (main.js's header, issue #332), so each guard reads a
//! script's source and pins the CHOICE a property is; the Rust half is tested as data.
use crate::funnel::view::{ErrorView, Recorded, Retry};
use crate::notes::discard::discard_failure;
use crate::notes::words::led_sign_failure;
use crate::notes::{sign_failure, SignFailure};
use crate::source_guard::{js_const, js_fn, position};
use cairn_node::note::discard::DiscardRefusal;
use cairn_node::note::sign::SignRefusal;

const WHOS_HERE_JS: &str = include_str!("../src-ui/whos_here.js");
const NOTES_JS: &str = include_str!("../src-ui/notes.js");
const DISCARD_JS: &str = include_str!("../src-ui/notes_discard.js");
const SAVE_JS: &str = include_str!("../src-ui/notes_save.js");

/// The keys a failure is sent with, and whether its typed `flag` is set.
fn sent(failure: impl serde::Serialize, flag: &str) -> (Vec<String>, bool) {
    let value = serde_json::to_value(failure).unwrap();
    let object = value.as_object().expect("an object");
    let set = object[flag].as_bool().expect("a bool");
    (object.keys().cloned().collect(), set)
}

/// Item 1: a Sign refused because the draft was ALREADY signed (a colleague signed it first) is
/// told apart from every other refusal by a typed flag, never by its words (#1170's lesson). The
/// webview reads the failure's `text` and `retry` as before: they travel flattened beside it.
#[test]
fn only_an_already_signed_refusal_is_marked() {
    let (keys, flag) = sent(sign_failure(SignRefusal::Spent), "already_signed");
    assert!(flag);
    assert_eq!(
        keys,
        ["already_discarded", "already_signed", "retry", "text"]
    );
    for other in [
        SignRefusal::Empty,
        SignRefusal::Elsewhere,
        SignRefusal::Moved,
        SignRefusal::NoChart,
        SignRefusal::NoSuchWriter,
        SignRefusal::Committed,
        SignRefusal::Discarded,
        SignRefusal::NoSuchNote,
    ] {
        assert!(!sent(sign_failure(other), "already_signed").1, "{other:?}");
    }
    // Every other failure of a Sign (the key, the node, fixture mode) arrives through `?`.
    let plain = crate::link::judgement_view::refused("x");
    assert!(!sent(SignFailure::from(plain), "already_signed").1);
}

/// #986 (the issue's comment): a Sign or a Discard refused because the draft had ALREADY been
/// discarded (in another window, or by an earlier press whose outcome was not known) carries its
/// own typed flag, for the same reason as `already_signed`: the draft is gone, so the picker's
/// "sign it again" and "was NOT discarded" would both be false.
#[test]
fn only_an_already_discarded_refusal_is_marked() {
    use SignRefusal as S;
    for refusal in [
        S::Empty,
        S::Spent,
        S::Elsewhere,
        S::Moved,
        S::NoChart,
        S::NoSuchWriter,
        S::Committed,
        S::Discarded,
        S::NoSuchNote,
    ] {
        let flag = sent(sign_failure(refusal), "already_discarded").1;
        assert_eq!(flag, refusal == S::Discarded, "{refusal:?}");
    }
    let plain = crate::link::judgement_view::refused("x");
    assert!(!sent(SignFailure::from(plain), "already_discarded").1);

    use DiscardRefusal as D;
    for refusal in [
        D::Spent,
        D::Committed,
        D::Discarded,
        D::Elsewhere,
        D::Moved,
        D::NoChart,
        D::NoSuchWriter,
        D::Gone,
        D::NotYours,
        D::NoSuchSigner,
    ] {
        // No wildcard: a new refusal stops this compiling until it is named here — add it to
        // the list above in the same edit, which the compiler cannot check.
        match refusal {
            D::Spent
            | D::Committed
            | D::Discarded
            | D::Elsewhere
            | D::Moved
            | D::NoChart
            | D::NoSuchWriter
            | D::Gone
            | D::NotYours
            | D::NoSuchSigner => {}
        }
        let (keys, flag) = sent(discard_failure(refusal), "already_discarded");
        assert_eq!(flag, refusal == D::Discarded, "{refusal:?}");
        assert_eq!(keys, ["already_discarded", "retry", "text"]);
    }
}

/// #986: what a failed Sign leads with is chosen in Rust, by the failure's retry class, as a
/// Discard's is (`notes_discard.rs::led_failure`). A commit that may have landed is NOT known:
/// the note may be in the record (principle 4). Every other class wrote nothing, and its lead
/// speaks of the PRESS, never of the note — an earlier press whose outcome was not known may
/// have signed it, so "Not signed" could be false (pre-PR review). The retry is unchanged.
#[test]
fn a_failed_sign_is_led_by_what_the_press_did() {
    let led = |retry| {
        led_sign_failure(SignFailure::from(ErrorView {
            text: "connection reset".into(),
            retry,
        }))
        .view
    };
    let unknown = led(Retry::AfterReread(Recorded::Unknown));
    assert_eq!(
        unknown.text,
        "Whether this note was signed is NOT known: connection reset"
    );
    assert_eq!(unknown.retry, Retry::AfterReread(Recorded::Unknown));
    for retry in [
        Retry::Now,
        Retry::AfterOperator,
        Retry::Never,
        Retry::AfterReread(Recorded::No),
    ] {
        let view = led(retry);
        assert_eq!(view.text, "This press signed nothing: connection reset");
        assert!(!view.text.contains("Not signed"), "{}", view.text);
        assert_eq!(view.retry, retry);
    }
}

/// #986, replacing #975's pin (the lead was notes.js's then): every refusal a Sign can meet reads
/// as a lower-case clause, with no closing period, after "This press signed nothing: ". The one
/// exception is a draft ALREADY signed: the note IS signed, so it is a whole sentence with no
/// lead. The lead changes no flag and no retry.
#[test]
fn every_sign_refusal_is_led_except_an_already_signed_one() {
    use SignRefusal::*;
    let all = [
        Empty,
        Spent,
        Elsewhere,
        Moved,
        NoChart,
        NoSuchWriter,
        Committed,
        Discarded,
        NoSuchNote,
    ];
    for refusal in all {
        // No wildcard: a new refusal stops this compiling until it is named here — add it to
        // `all` above in the same edit, which the compiler cannot check.
        match refusal {
            Empty | Spent | Elsewhere | Moved | NoChart | NoSuchWriter | Committed | Discarded
            | NoSuchNote => {}
        }
        let bare = sign_failure(refusal);
        let (retry, signed, discarded) =
            (bare.view.retry, bare.already_signed, bare.already_discarded);
        let led = led_sign_failure(bare);
        assert_eq!(
            (led.view.retry, led.already_signed, led.already_discarded),
            (retry, signed, discarded),
            "{refusal:?}"
        );
        let text = led.view.text;
        if refusal == Spent {
            assert_eq!(
                text,
                "This note has already been signed; this press signed nothing."
            );
            continue;
        }
        let clause = text
            .strip_prefix("This press signed nothing: ")
            .unwrap_or_else(|| panic!("{refusal:?}: {text}"));
        assert!(
            clause.starts_with(|c: char| c.is_lowercase()),
            "{refusal:?}: {text}"
        );
        assert!(!text.ends_with('.'), "{refusal:?}: {text}");
    }
}

/// #986, the webview half: `signNote` shows Rust's sentence as it is. A lead added here could not
/// see the retry class, which is how "Could not sign this note: " came to stand before any
/// failure at all.
#[test]
fn the_window_adds_no_lead_to_a_failed_sign() {
    let sign = js_fn(NOTES_JS, "signNote");
    let caught = &sign[position(sign, "catch (failure) {")..];
    assert!(
        caught.contains("noteStatus(failureText(failure));"),
        "{sign}"
    );
    assert!(!NOTES_JS.contains("Could not sign"), "{NOTES_JS}");
}

/// #986 (the issue's comment), the webview half: a Sign and a Discard each answer
/// "already-discarded" for it — after "unknown", which an interrupted commit still is — and the
/// picker words it as what happened, sending the clinician to look for what the refusal's save
/// kept as a new draft ("is kept" would be false when nothing was unsaved).
#[test]
fn an_already_discarded_draft_is_said_as_such() {
    let sign = js_fn(NOTES_JS, "signNote");
    let caught = &sign[position(sign, "catch (failure) {")..];
    assert!(
        caught.contains(
            "if (behindTheRecord(failure) === \"unknown\") return \"unknown\";\n    if (failure && failure.already_discarded) return \"already-discarded\";"
        ),
        "{sign}"
    );
    let discard = js_fn(DISCARD_JS, "discardNote");
    let caught = &discard[position(discard, "catch (failure) {")..];
    assert!(
        caught.contains(
            "if (behindTheRecord(failure) === \"unknown\") return \"unknown\";\n    return failure && failure.already_discarded ? \"already-discarded\" : \"not-discarded\";"
        ),
        "{discard}"
    );
    assert!(js_fn(WHOS_HERE_JS, "signOutcomeLine")
        .contains("if (outcome === \"already-discarded\") return ALREADY_DISCARDED_LINE;"));
    let line = js_const(WHOS_HERE_JS, "ALREADY_DISCARDED_LINE");
    assert_eq!(
        line,
        "This draft had already been discarded \u{2014} open the chart to see whether anything \
         you added since is waiting there as a new draft."
    );
    // The same defect by a second route (pre-PR review): a save already queued when Discard is
    // pressed may be the one that finds the draft discarded. `discardNote` then stops before it
    // asks the node, so no failure carries the flag: the save leaves its own mark on the draft.
    let send = js_fn(SAVE_JS, "sendDraft");
    let marked = position(send, "if (view.discarded) sent.held.foundDiscarded = true;");
    assert!(marked < position(send, "keepUnsavedText("), "{send}");
    let before_the_node = &discard[..position(discard, "invoke(\"note_discard\"")];
    assert!(
        before_the_node
            .contains("return held.foundDiscarded ? \"already-discarded\" : \"not-discarded\";"),
        "{discard}"
    );
}

/// The wiring of the two typed refusals (pre-PR review): each command hands the node's refusal
/// to the function that flags it, and a Sign's every failure leaves through the one lead. The
/// DB-gated `note_discard_impl_discards_under_the_window_login` drives both for real.
#[test]
fn both_commands_hand_a_refusal_to_its_flagging_function() {
    let flat = |source: &str, name: &str| -> String {
        crate::source_guard::rust_fn(source, name)
            .split_whitespace()
            .collect()
    };
    let sign = flat(include_str!("notes.rs"), "note_sign_impl");
    assert!(
        sign.contains("Ok(Err(refusal))=>returnErr(sign_failure(refusal)),"),
        "{sign}"
    );
    assert!(
        sign.ends_with("attempt.await.map_err(led_sign_failure)"),
        "{sign}"
    );
    let discard = flat(include_str!("notes_discard.rs"), "note_discard_impl");
    assert!(
        discard.contains("Ok(Err(refusal))=>Err(discard_failure(refusal)),"),
        "{discard}"
    );
}

/// Item 1, the webview half: `signNote` answers a fourth outcome for it, and the picker words it
/// without the impossible advice to sign again (the note IS on the chart). An interrupted commit
/// is still "unknown" first. Text typed since the other signature was forked into a new draft by
/// the refusal's save (pre-PR review), so the line sends the clinician to look for it — "is kept"
/// would be false when nothing was typed or that save failed.
#[test]
fn an_already_signed_sign_is_said_as_such() {
    let sign = js_fn(NOTES_JS, "signNote");
    let caught = &sign[position(sign, "catch (failure) {")..];
    assert!(
        caught.contains(
            "if (behindTheRecord(failure) === \"unknown\") return \"unknown\";\n    if (failure && failure.already_discarded) return \"already-discarded\";\n    return failure && failure.already_signed ? \"already-signed\" : \"not-signed\";"
        ),
        "{sign}"
    );
    assert!(js_fn(WHOS_HERE_JS, "signOutcomeLine")
        .contains("if (outcome === \"already-signed\") return ALREADY_SIGNED_LINE;"));
    let line = js_const(WHOS_HERE_JS, "ALREADY_SIGNED_LINE");
    assert_eq!(
        line,
        "This note had already been signed \u{2014} open the chart to see whether anything you \
         added since is waiting there as a new draft."
    );
    assert!(!line.contains("again"), "{line}");
}

/// Item 2: a second press of the hot key while the first is still awaiting `closeChart` finds
/// no Sign in flight any more; without a flag it would open the picker with an empty outcome
/// line over the first press's. The flag is set before the first `await` and always cleared.
#[test]
fn a_second_switch_waits_for_the_first() {
    let switch = js_fn(WHOS_HERE_JS, "switchWhosHere");
    let check = position(
        switch,
        "if (switching || !el(\"whos-here-picker\").hidden) return;",
    );
    let set = position(switch, "switching = true;");
    assert!(check < set, "{switch}");
    assert!(set < position(switch, "await "), "{switch}");
    let cleared = &switch[position(switch, "} finally {")..];
    assert!(cleared.contains("switching = false;"), "{switch}");
}
