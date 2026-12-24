//! #428 — pin the mint sites that `VerifiedKid`'s safety rests on.
//!
//! # Why a source guard
//!
//! `cairn_event::VerifiedKid` exists to close #412. #412 was a forged body whose `signer_key_id`
//! was read straight into the authorship grader and graded `Attested` without any signature
//! being checked. The newtype closes the *accidental* spelling of that bug: a bare `&str` no
//! longer type-checks as a signer. It cannot close the deliberate one.
//! `VerifiedKid::from_event_log_column` is `pub`, takes any `&str`, and trusts its caller's
//! premise that the value came from a proof-carrying `event_log` column. So
//!
//! ```ignore
//! VerifiedKid::from_event_log_column(&body.signer_key_id) // a CLAIM, not a proof
//! ```
//!
//! compiles, and it reproduces #412 in full. The constructor's doc rests the guarantee on such a
//! call being "conspicuous in review and greppable in the tree". This file is the grep. Without
//! it, nothing checked the premise at all.
//!
//! # What it pins
//!
//! 1. **Every mint site, with its count.** Each file that names `from_event_log_column` in
//!    code (comments excluded) must appear in [`MINT_SITES`] with that exact count. A new
//!    caller turns the test red and names its file. The fix is to argue for the new call in
//!    review and add it here, so every addition is a deliberate, visible act.
//! 2. **No new way to build one.** A `VerifiedKid::new(&str)`, a `pub` tuple field, a
//!    `#[derive(Default)]` or an `impl From<&str> for VerifiedKid` would each re-open #412
//!    with no call to `from_event_log_column` anywhere, so pin 1 alone would stay green.
//!    [`the_type_gains_no_new_constructor`] pins the struct line and every attribute on it,
//!    the one inherent `impl` block's function set, the absence of any other `impl …
//!    VerifiedKid`, and every tuple expression that builds the value (a free fn in the
//!    defining module can build one, because the field is private to the module, not the
//!    impl). It also pins the one caller of the crate-private verifier mint.
//!
//! Neither pin makes a listed call correct. Each listed call is a premise a reviewer has
//! already weighed. Read the constructor's doc before adding one.
//!
//! The pins read text, so they cover the spellings Rust offers (turbofish, `use … as`,
//! `type … =`, `Self(…)`), not every conceivable disguise. A macro that pastes the name
//! together would get past them. The goal is that the plain ways, and the obvious renames,
//! cannot land unseen.
#[path = "common/sources.rs"]
mod sources;

use std::path::Path;

use sources::{read_source, repo_root, source_files};

/// The identifier under guard. Built with `concat!` so this file does not count itself.
const MINT: &str = concat!("from_event_log_", "column");

/// The type under guard, also built with `concat!`, for the same reason.
const TYPE: &str = concat!("Verified", "Kid");

/// The crate-private mint `VerifiedEvent::signer` uses, also built with `concat!`.
const VERIFIER_MINT: &str = concat!("from_verified_", "signature");

/// The file that defines `VerifiedKid`.
const DEFINING_FILE: &str = "crates/cairn-event/src/contributor.rs";

/// Every file allowed to name the DB-provenance mint, and how many times.
///
/// | file | why |
/// |---|---|
/// | `contributor.rs` | the definition, plus its unit tests' `kid()` helper and one inline test |
/// | `property_contributor.rs` | the classifier's property suite; synthetic kids |
/// | `verified_kid.rs` | pins the mint's pass-through |
/// | `authority_lockstep.rs` | reads `event_log` back after the floor verified it: four signer mints, and one attester mint on a row the door vouched |
/// | `note/read.rs` | **the one production caller.** The signer column always; the attester only through NOTES_SQL's vouch door |
const MINT_SITES: &[(&str, usize)] = &[
    ("crates/cairn-event/src/contributor.rs", 3),
    ("crates/cairn-event/tests/property_contributor.rs", 3),
    ("crates/cairn-event/tests/verified_kid.rs", 1),
    ("crates/cairn-node/src/note/read.rs", 2),
    ("crates/cairn-node/tests/authority_lockstep.rs", 5),
];

/// Everything before the first `//` on the line (covers `//`, `///` and `//!`). Quote-unaware:
/// a `//` inside a string literal cuts the line early. No string literal in this tree names
/// the mint, so the cut can only hide a mint by being an unusual line, never a normal one.
fn code_part(line: &str) -> &str {
    line.find("//").map_or(line, |i| &line[..i])
}

/// How many times `needle` appears in the code (not the comments) of `src`.
///
/// Comments are excluded because the type's own docs name the mint many times, and a doc
/// mention constructs nothing. A doctest inside a `///` comment is excluded too: it is an
/// example compiled on its own, not a call any shipped code makes.
fn code_occurrences(src: &str, needle: &str) -> usize {
    src.lines()
        .map(|l| code_part(l).matches(needle).count())
        .sum()
}

/// `"pub(crate) fn name"` for a line declaring a function, `None` for any other line.
///
/// The visibility is kept because it is half of what is pinned: `from_verified_signature`
/// turning `pub` would hand every caller a second unchecked mint.
fn fn_signature_head(line: &str) -> Option<String> {
    let (vis, rest) = line.trim_start().split_once("fn ")?;
    let name = rest
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .next()?;
    Some(format!("{vis}fn {name}"))
}

/// The code lines between the previous item and `lines[at]`, in source order: the item's
/// attributes.
///
/// It walks up to the line that ends the previous item (code ending in `}` or `;`) rather than
/// stopping at the first non-attribute. Rust lets a doc comment, a plain comment or a blank
/// line sit between two attributes, so `#[derive(Default)]` placed above the doc block is still
/// on the struct. Comments and blank lines are dropped, which leaves only attribute text. A
/// derive wrapped over several lines comes back as several fragments and so fails the exact
/// comparison: the loud direction.
fn attributes_above<'a>(lines: &[&'a str], at: usize) -> Vec<&'a str> {
    let mut attrs: Vec<&str> = lines[..at]
        .iter()
        .rev()
        .map(|l| code_part(l).trim())
        .take_while(|l| !(l.ends_with('}') || l.ends_with(';')))
        .filter(|l| !l.is_empty())
        .collect();
    attrs.reverse();
    attrs
}

/// Every `.rs` file in the trees that link `cairn-event`, with tests included.
///
/// Tests are scanned on purpose. A test mint is harmless today, but a test that builds a
/// `VerifiedKid` from a body field is still the bug in a teachable shape. A test file is also
/// where a careless helper is born before it moves into `src/`.
fn rust_files(root: &Path) -> Vec<std::path::PathBuf> {
    let roots = ["crates", "extensions", "cairn-gui"].map(|t| root.join(t));
    source_files(&roots, &["target"], &["rs"])
}

/// The path of `p` relative to the repo root, with `/` separators, for comparing against
/// [`MINT_SITES`] and for failure messages.
fn rel(root: &Path, p: &Path) -> String {
    p.strip_prefix(root)
        .expect("walk results sit under the repo root")
        .to_string_lossy()
        .replace('\\', "/")
}

/// Every scanned file whose code names `needle`, with how many times, sorted by path.
fn code_sites(root: &Path, needle: &str) -> Vec<(String, usize)> {
    let mut found: Vec<(String, usize)> = rust_files(root)
        .iter()
        .filter_map(|p| {
            let n = code_occurrences(&read_source(p), needle);
            (n > 0).then(|| (rel(root, p), n))
        })
        .collect();
    found.sort();
    found
}

/// A `(file, count)` table in the owned form [`code_sites`] returns.
fn owned(table: &[(&str, usize)]) -> Vec<(String, usize)> {
    table.iter().map(|(f, n)| (f.to_string(), *n)).collect()
}

#[test]
fn every_db_provenance_mint_site_is_on_the_reviewed_list() {
    let root = repo_root();
    let files = rust_files(&root);
    // Anti-vacuity: a walk that collapsed (a wrong root, a skip list that swallowed
    // everything) must not pass by finding no mints at all.
    assert!(
        files.len() > 50,
        "the walk reached only {} files",
        files.len()
    );

    assert_eq!(
        code_sites(&root, MINT),
        owned(MINT_SITES),
        "the set of `{MINT}` call sites changed (#428).\n\
         This constructor trusts its caller's word that the key came from a proof-carrying \
         event_log column. A value read from a deserialised EventBody is a CLAIM, and minting \
         one re-opens #412. Read the constructor's doc, argue for the new site in review, then \
         update MINT_SITES."
    );
}

#[test]
fn the_type_gains_no_new_constructor() {
    let root = repo_root();
    let src = read_source(&root.join(DEFINING_FILE));
    let lines: Vec<&str> = src.lines().collect();

    // The tuple field stays private, and the derive list gains no `Default`, which would
    // mint an empty kid. A changed spelling of either line also turns this red. That is the
    // loud direction: someone re-reads the reasoning before updating the expected text.
    let decl = format!("pub struct {TYPE}<'a>(&'a str);");
    let at = lines
        .iter()
        .position(|l| l.trim() == decl)
        .unwrap_or_else(|| {
            panic!("`{decl}` not found in {DEFINING_FILE}: is the field still private?")
        });
    // Every attribute stacked on the struct, not just the nearest one: a second
    // `#[derive(Default)]` or `#[derive(Deserialize)]` line above the pinned one is as much a
    // mint as an edit to it, and the borrowed `Deserialize` would mint from untrusted bytes.
    assert_eq!(
        attributes_above(&lines, at),
        vec!["#[derive(Debug, Clone, Copy, PartialEq, Eq)]"],
        "the attributes on {TYPE} changed (#428): a derived Default or Deserialize is a new mint"
    );

    // The tuple expression is the one way to build the value, and the field is private to the
    // MODULE, not to the impl block. So a free fn anywhere in `contributor.rs` could write
    // `VerifiedKid(&body.signer_key_id)` without a new impl or a call to the listed mint. Pin
    // the two expressions there are: one in each constructor's body. (`Self(` and `{ 0:`
    // inside the impl block are pinned below, as the other spellings of the same expression.)
    assert_eq!(
        code_sites(&root, &format!("{TYPE}(")),
        owned(&[(DEFINING_FILE, 2)]),
        "a new `{TYPE}(…)` expression appeared (#428): each one is a mint"
    );
    // The other spellings of the same expression, and the renames that would hide one from
    // every pin in this file: a turbofish (`VerifiedKid::<'a>(s)`), a `use … as K` (after
    // which `K(s)` and `impl From<&str> for K` name the type nowhere), and a `type K = …`.
    for spelling in [
        format!("{TYPE} {{"),
        format!("{TYPE}::<"),
        format!("{TYPE} as "),
        format!("= {TYPE}<"),
    ] {
        assert_eq!(
            code_sites(&root, &spelling),
            vec![],
            "`{spelling}` appeared (#428): it builds or renames {TYPE} out of this guard's sight"
        );
    }

    // The crate-private verifier mint is sound only because its one caller hands it the key
    // the signature verified against (`VerifiedEvent::signer`). A second caller inside
    // `cairn-event` could pass it a body field instead.
    assert_eq!(
        code_sites(&root, VERIFIER_MINT),
        owned(&[(DEFINING_FILE, 1), ("crates/cairn-event/src/lib.rs", 1)]),
        "`{VERIFIER_MINT}` gained a caller (#428): its premise is a signature just verified"
    );

    // Exactly one `impl` names the type, anywhere in the scanned trees: the inherent block.
    // `impl From<&str> for VerifiedKid` or a second inherent block would be a new mint that
    // never names `from_event_log_column`, so pin 1 could not see it. A `for VerifiedKid` on
    // a line of its own is matched too, in case rustfmt wraps a long trait-impl header.
    let mut impls: Vec<String> = Vec::new();
    for p in rust_files(&root) {
        for l in read_source(&p).lines() {
            let code = code_part(l).trim_start();
            if (code.starts_with("impl") && code.contains(TYPE))
                || code.contains(&format!("for {TYPE}"))
            {
                impls.push(format!("{}: {}", rel(&root, &p), code.trim_end()));
            }
        }
    }
    assert_eq!(
        impls,
        vec![format!("{DEFINING_FILE}: impl<'a> {TYPE}<'a> {{")],
        "a new `impl` for {TYPE} appeared (#428); each one is a possible new mint"
    );

    // The inherent block's functions are exactly the two public ones and the crate-private
    // verifier mint. The block runs from its `impl` line to the first line that is just `}`.
    let start = lines
        .iter()
        .position(|l| l.trim_start().starts_with(&format!("impl<'a> {TYPE}<'a>")))
        .expect("the inherent impl block");
    let end = start
        + lines[start..]
            .iter()
            .position(|l| *l == "}")
            .expect("the inherent impl block closes");
    let fns: Vec<String> = lines[start..end]
        .iter()
        .filter_map(|l| fn_signature_head(code_part(l)))
        .collect();
    assert_eq!(
        fns,
        vec![
            format!("pub fn {MINT}"),
            format!("pub(crate) fn {VERIFIER_MINT}"),
            "pub fn as_str".to_string(),
        ],
        "{TYPE}'s inherent functions changed (#428): a new constructor is a new mint"
    );

    // `Self(…)` and `Self { 0: … }` are the same expression as `VerifiedKid(…)` under another
    // name. Neither is used anywhere in the defining file today. Checked over the WHOLE file,
    // not only the inherent block: an associated `const`, or a trait impl written through an
    // alias, could use either spelling with no `fn` line or `impl … VerifiedKid` to see.
    for spelling in ["Self(", "{ 0:", "{0:"] {
        assert_eq!(
            code_occurrences(&src, spelling),
            0,
            "`{spelling}` appeared in {DEFINING_FILE} (#428): it builds the value directly"
        );
    }
}

/// Positive control for the comment stripping that both tests rely on. If `code_part` ever
/// stopped cutting, every doc mention would count as a mint and the allowlist test would fail
/// loudly. If it cut too much, a real call would vanish silently. This pins the second case.
///
/// The sample is built from [`MINT`] at runtime so that this file never names the mint in its
/// own code, which would put it on the list it checks.
#[test]
fn a_call_counts_and_a_comment_does_not() {
    let src = format!(
        "let k = {TYPE}::{MINT}(&s); // {MINT}\n\
         /// [`{TYPE}::{MINT}`] is public\n\
         x.map({TYPE}::{MINT})\n"
    );
    assert_eq!(code_occurrences(&src, MINT), 2);
}

/// Positive control for [`fn_signature_head`]: both visibilities, a lifetime-generic
/// argument, and a non-function line. Built from the constants for the same reason as above.
#[test]
fn a_function_line_reads_as_visibility_and_name() {
    assert_eq!(
        fn_signature_head(&format!(
            "    pub(crate) fn {VERIFIER_MINT}(kid_hex: &'a str) -> Self {{"
        )),
        Some(format!("pub(crate) fn {VERIFIER_MINT}"))
    );
    assert_eq!(
        fn_signature_head("    pub fn as_str(&self) -> &'a str {"),
        Some("pub fn as_str".to_string())
    );
    assert_eq!(fn_signature_head(&format!("        {TYPE}(kid_hex)")), None);
}

/// Positive control for the attribute walk: it must collect an attribute above the doc block
/// and one stacked directly on the struct, and stop at the end of the previous item.
#[test]
fn a_stacked_derive_is_collected() {
    let lines = [
        "#[derive(Clone)]",
        "pub struct Before;",
        "#[derive(Default)]",
        "/// doc",
        "",
        "// a comment",
        "#[derive(Debug)]",
        "pub struct X;",
    ];
    assert_eq!(
        attributes_above(&lines, 7),
        vec!["#[derive(Default)]", "#[derive(Debug)]"]
    );
}
