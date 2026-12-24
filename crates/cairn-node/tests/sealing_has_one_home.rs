//! #394 — a clinical body is sealed in ONE place: `cairn_node::medication::sealed_submit`.
//!
//! # Why this guard exists
//!
//! ADR-0063 puts the §5.9 clear-rung choice (`apply_safety_rung`) on the path every clinical
//! verb submits through, on the argument that no future verb can then forget it. That argument
//! holds only while nothing seals a body by another route. Two call sites once did
//! (`reconciliation::submit_reconcile_like`'s attested arm and `attestation::attest_thread_in_tx`
//! called `seal_and_sign` directly), which made the guarantee a doc comment on those paths: a
//! two-thread verb that later carried a drug claim would have sealed the precise claim and
//! published nothing beside it, with no test failing.
//!
//! Both now go through `prepare_sealed` / `prepare_sealed_as`, which choose the rung before they
//! seal. This guard keeps it that way: it fails when a shipped file outside the allow-list names
//! `seal_and_sign(` or the primitive under it, `seal_event_payload(`.
//!
//! It scans the production lines (test-gated modules and `*tests.rs` files skipped, comment
//! lines dropped) of every shipped `src/` tree (`tests/common/sources.rs`). `seal_and_sign` stays
//! `pub` because the test kits under `tests/` build sealed fixtures with it; a `tests/` directory
//! is not shipped and is not scanned. It is a net against an accidental bypass, not against
//! concealment: a call spelled through an alias or a re-export would pass.

#[path = "common/sources.rs"]
mod sources;

use sources::{production_rust_files, production_rust_lines, read_source, repo_root};

/// The calls that turn a clear body into a sealed one.
const SEALERS: [&str; 2] = ["seal_and_sign(", "seal_event_payload("];

/// (repo-relative file, sealer, why it may name the sealer there).
const ALLOWED: &[(&str, &str, &str)] = &[
    (
        "crates/cairn-node/src/medication/sealed_submit.rs",
        "seal_and_sign(",
        "its definition, and `prepare_sealed_as`: THE caller, after `apply_safety_rung`.",
    ),
    (
        "crates/cairn-node/src/medication/sealed_submit.rs",
        "seal_event_payload(",
        "`seal_and_sign`'s own body: the one place seal-then-sign happens.",
    ),
    (
        "crates/cairn-event/src/seal.rs",
        "seal_event_payload(",
        "the primitive's definition; the wire crate is pure and submits nothing.",
    ),
    (
        "crates/cairn-sync/src/main.rs",
        "seal_event_payload(",
        "`cmd_bench_seal`: times the primitive over a sample payload; nothing is signed or submitted.",
    ),
];

/// True iff `code` names `sealer` as a whole identifier. A bare `contains` would not do:
/// `unseal_event_payload(` ends in `seal_event_payload(`, and every reader of a sealed body
/// calls it.
fn names(code: &str, sealer: &str) -> bool {
    code.match_indices(sealer).any(|(at, _)| {
        !code[..at]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
    })
}

#[test]
fn names_matches_a_whole_identifier_only() {
    assert!(names(
        "let x = seal_event_payload(&p);",
        "seal_event_payload("
    ));
    assert!(names("seal::seal_event_payload(&p)", "seal_event_payload("));
    assert!(!names("unseal_event_payload(&c)", "seal_event_payload("));
    assert!(!names("re_seal_and_sign(b)", "seal_and_sign("));
}

#[test]
fn a_clinical_body_is_sealed_only_behind_the_rung_choice() {
    let root = repo_root();
    let mut scanned = 0;
    let mut hits = Vec::new();
    for path in production_rust_files(&root) {
        let rel = path
            .strip_prefix(&root)
            .expect("the walk stays under the root")
            .to_string_lossy()
            .into_owned();
        if rel.ends_with("tests.rs") {
            continue;
        }
        scanned += 1;
        let text = read_source(&path);
        let lines: Vec<&str> = text.lines().collect();
        let code: String = production_rust_lines(&lines)
            .into_iter()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        for sealer in SEALERS {
            if names(&code, sealer) {
                hits.push((rel.clone(), sealer));
            }
        }
    }
    assert!(
        scanned > 50,
        "the walk found the shipped sources ({scanned})"
    );
    let unexpected: Vec<_> = hits
        .iter()
        .filter(|(f, s)| !ALLOWED.iter().any(|(af, a, _)| af == f && a == s))
        .collect();
    assert!(
        unexpected.is_empty(),
        "a clinical body is sealed outside `sealed_submit`, so it skips the §5.9 rung choice \
         (`apply_safety_rung`, ADR-0063). Submit through `seal_sign_submit`, `prepare_sealed` or \
         `prepare_sealed_as` instead: {unexpected:?}"
    );
    // Positive control: a walk that silently missed the real callers would pass the check above.
    for (f, s, _) in ALLOWED {
        assert!(
            hits.iter().any(|(hf, hs)| hf == f && hs == s),
            "{f} no longer names {s}: update ALLOWED"
        );
    }
}
