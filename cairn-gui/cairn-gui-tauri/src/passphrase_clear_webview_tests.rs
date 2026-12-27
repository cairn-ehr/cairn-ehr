//! #969: the idle re-lock and a switch of who's here leave no passphrase on the page.
//!
//! Not the signer strip's alone: the enrol, re-key and change-passphrase forms hold passphrases
//! too, and a half-typed one left there could be submitted by the next person at a shared
//! terminal. signer.js's `clearPassphrases` empties them all by selector, so a passphrase field
//! added later is cleared without anyone remembering to list it. Like the other
//! `*_webview_tests`, these read the window's source (it has no JS test rig, by design).
use crate::source_guard::{js_fn, position};

const SIGNER_JS: &str = include_str!("../src-ui/signer.js");
const WHOS_HERE_JS: &str = include_str!("../src-ui/whos_here.js");
const INDEX_HTML: &str = include_str!("../src-ui/index.html");

/// Every `type="password"` input `index.html` draws, by id, in page order.
fn passphrase_inputs() -> Vec<&'static str> {
    INDEX_HTML
        .split("<input id=\"")
        .skip(1)
        .filter(|tail| tail[..position(tail, ">")].contains("type=\"password\""))
        .map(|tail| &tail[..position(tail, "\"")])
        .collect()
}

#[test]
fn the_relock_and_a_who_is_here_switch_clear_every_passphrase_on_the_page() {
    // The inventory the issue named. A new field joins this list; the helper clears it already.
    let ids = passphrase_inputs();
    assert_eq!(
        ids,
        [
            "signer-passphrase",
            "enrol-passphrase",
            "enrol-passphrase-again",
            "rekey-passphrase",
            "rekey-passphrase-again",
            "reseal-current",
            "reseal-new",
            "reseal-new-again",
            "terminal-passphrase",
        ]
    );
    // No passphrase input written another way (id not first, single quotes) escapes the list.
    assert_eq!(INDEX_HTML.matches("password").count(), ids.len());
    let helper = js_fn(SIGNER_JS, "clearPassphrases");
    assert!(
        helper.contains(
            "for (const field of document.querySelectorAll('input[type=\"password\"]')) field.value = \"\";"
        ),
        "{helper}"
    );
    // The re-lock clears before its early return for a node that answered.
    let relock = js_fn(SIGNER_JS, "relockTerminal");
    assert!(
        position(relock, "clearPassphrases();") < position(relock, "if (lock)"),
        "{relock}"
    );
    // The switch clears before the picker shows the next person anything.
    let open = js_fn(WHOS_HERE_JS, "openPicker");
    assert!(
        position(open, "clearPassphrases();")
            < position(open, "el(\"whos-here-picker\").hidden = false;"),
        "{open}"
    );
}
