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
//! seal. This guard keeps it that way. It fails when a shipped file outside the allow-list names
//! `seal_and_sign(` or the primitive under it, `seal_event_payload(` — and when an allow-listed
//! file names one more often than its pinned count, so a second caller added INSIDE
//! `sealed_submit.rs` (one that skipped `apply_safety_rung`) is caught too.
//!
//! It scans the production lines (test-gated modules and `tests.rs` / `*_tests.rs` files
//! skipped, comment lines dropped) of every shipped `src/` tree (`tests/common/sources.rs`).
//! `seal_and_sign` stays `pub` because the test kits under `tests/` build sealed fixtures with
//! it; a `tests/` directory is not shipped and is not scanned. It is a net against an accidental
//! bypass, not against concealment: a call spelled through an alias or a re-export would pass.

#[path = "common/sources.rs"]
mod sources;

use sources::{production_rust_files, production_rust_lines, read_source, repo_root};

/// The calls that turn a clear body into a sealed one.
const SEALERS: [&str; 2] = ["seal_and_sign(", "seal_event_payload("];

/// (repo-relative file, sealer, how many times the file names it, why it may).
const ALLOWED: &[(&str, &str, usize, &str)] = &[
    (
        "crates/cairn-node/src/medication/sealed_submit.rs",
        "seal_and_sign(",
        2,
        "its definition, and `prepare_sealed_as`: THE caller, after `apply_safety_rung`.",
    ),
    (
        "crates/cairn-node/src/medication/sealed_submit.rs",
        "seal_event_payload(",
        1,
        "`seal_and_sign`'s own body: the one place seal-then-sign happens.",
    ),
    (
        "crates/cairn-event/src/seal.rs",
        "seal_event_payload(",
        1,
        "the primitive's definition; the wire crate is pure and submits nothing.",
    ),
    (
        "crates/cairn-sync/src/main.rs",
        "seal_event_payload(",
        2,
        "`cmd_bench_seal`: times the primitive over a sample payload; nothing is signed or submitted.",
    ),
];

/// How many times `code` names `sealer` as a whole identifier. A bare substring count would
/// not do: `unseal_event_payload(` ends in `seal_event_payload(`, and every reader of a sealed
/// body calls it.
fn uses(code: &str, sealer: &str) -> usize {
    code.match_indices(sealer)
        .filter(|(at, _)| {
            !code[..*at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
        })
        .count()
}

#[test]
fn uses_counts_whole_identifiers_only() {
    assert_eq!(
        uses("let x = seal_event_payload(&p);", "seal_event_payload("),
        1
    );
    assert_eq!(
        uses(
            "seal::seal_event_payload(&p); seal_event_payload(&q)",
            "seal_event_payload("
        ),
        2
    );
    assert_eq!(uses("unseal_event_payload(&c)", "seal_event_payload("), 0);
    assert_eq!(uses("re_seal_and_sign(b)", "seal_and_sign("), 0);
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
        if rel.ends_with("/tests.rs") || rel.ends_with("_tests.rs") {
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
            let count = uses(&code, sealer);
            if count > 0 {
                hits.push((rel.clone(), sealer, count));
            }
        }
    }
    assert!(
        scanned > 50,
        "the walk found the shipped sources ({scanned})"
    );
    let unexpected: Vec<_> = hits
        .iter()
        .filter(|(f, s, n)| {
            !ALLOWED
                .iter()
                .any(|(af, a, an, _)| af == f && a == s && an == n)
        })
        .collect();
    assert!(
        unexpected.is_empty(),
        "a body is sealed where the §5.9 rung choice (`apply_safety_rung`, ADR-0063) is not in \
         front of it — a file outside ALLOWED, or more calls in an allowed file than its pinned \
         count. Submit through `seal_sign_submit`, `prepare_sealed` or `prepare_sealed_as` \
         instead. (file, sealer, times named): {unexpected:?}"
    );
    // Positive control: a walk that silently missed the real callers would pass the check above.
    for (f, s, n, _) in ALLOWED {
        assert!(
            hits.iter()
                .any(|(hf, hs, hn)| hf == f && hs == s && hn == n),
            "{f} no longer names {s} {n} time(s): update ALLOWED"
        );
    }
}
