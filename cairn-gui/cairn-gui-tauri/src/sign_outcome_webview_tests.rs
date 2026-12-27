//! Issue #970: how a Sign's outcome is said once a who's-here switch has taken the chart off
//! screen. Split out of `whos_here_webview_tests.rs` (at the 500-line house limit), whose
//! `a_sign_settled_during_a_switch_is_said_in_the_picker` pins the other three outcomes.
//!
//! As there, the scripts have no test rig (main.js's header, issue #332), so each guard reads a
//! script's source and pins the CHOICE a property is; the Rust half is tested as data.
use crate::notes::{sign_failure, SignFailure};
use crate::source_guard::{js_const, js_fn, position};
use cairn_node::note::sign::SignRefusal;

const WHOS_HERE_JS: &str = include_str!("../src-ui/whos_here.js");
const NOTES_JS: &str = include_str!("../src-ui/notes.js");

/// The keys a failure is sent with, and whether it says the note was already signed.
fn sent(failure: SignFailure) -> (Vec<String>, bool) {
    let value = serde_json::to_value(failure).unwrap();
    let object = value.as_object().expect("an object");
    let flag = object["already_signed"].as_bool().expect("a bool");
    (object.keys().cloned().collect(), flag)
}

/// Item 1: a Sign refused because the draft was ALREADY signed (a colleague signed it first) is
/// told apart from every other refusal by a typed flag, never by its words (#1170's lesson). The
/// webview reads the failure's `text` and `retry` as before: they travel flattened beside it.
#[test]
fn only_an_already_signed_refusal_is_marked() {
    let (keys, flag) = sent(sign_failure(SignRefusal::Spent));
    assert!(flag);
    assert_eq!(keys, ["already_signed", "retry", "text"]);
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
        assert!(!sent(sign_failure(other)).1, "{other:?}");
    }
    // Every other failure of a Sign (the key, the node, fixture mode) arrives through `?`.
    let plain = crate::link::judgement_view::refused("x");
    assert!(!sent(SignFailure::from(plain)).1);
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
            "if (behindTheRecord(failure) === \"unknown\") return \"unknown\";\n    return failure && failure.already_signed ? \"already-signed\" : \"not-signed\";"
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
