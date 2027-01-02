//! #467 stays fixed: no DB error in this crate may reach an operator as its own `Display`.
//!
//! # Why a source scan rather than more behavioural tests
//!
//! PR #472 rerouted every `tokio_postgres::Error` rendering in
//! `crates/cairn-node/src/db.rs` through `db_diagnosis::legible_db_error`, and two of them
//! are pinned behaviourally by `tests/db_diagnosis.rs` (the migration door and the connect
//! door). The rest are the same one-line composition, and writing that many more
//! near-identical DB-gated tests would buy little. (This paragraph used to hardcode the
//! counts, which this sweep's own new site immediately made wrong — PR #478 review, I9.)
//!
//! What that leaves unguarded is not any individual site but the **class**: the NEXT
//! site, written six months from now by someone who has never read #467, as the
//! `anyhow!("…: {e}")` that every other Rust codebase writes without thinking. It would be
//! correct-looking, would pass every test in the tree, and would put `db error` back in
//! front of an operator. The CI line that filed #467 —
//! `loading 031_medication: db error` — was exactly that shape.
//!
//! So this guard asserts a property of the FILE, which is the only thing that can catch a
//! site nobody has written yet.
//!
//! # What counts as an offender
//!
//! Any interpolation of a bare binding named `e`/`err`/`error` inside a string in a guarded
//! file — the `{e}` / `{err}` / `{error}` shapes. The legitimate form is `{}` fed by
//! `legible_db_error(&e)`, which is why the check is on the INTERPOLATION and not on the
//! word.
//!
//! **Comment lines are skipped**, and that is not a loophole: a comment renders nothing to
//! an operator, and the three files here explain the defect by NAMING the shape that caused
//! it. A guard that punished the most precise available description of the bug it protects
//! against would push every future writer toward vaguer prose — which is the opposite of
//! what #467 needs. (The skip is deliberately narrow: only a line whose first non-blank
//! characters are `//`. A trailing comment after code is still scanned, which errs in the
//! safe direction. The residual hole is a line INSIDE a multi-line string literal that
//! happens to begin with `//`; no such line exists in this crate, and SQL — the only
//! multi-line literal here — comments with `--`.)
//!
//! # Scope, stated so coverage is not confused with aspiration
//!
//! Seven files in `cairn-node`: `db.rs` (the file #467 was filed against, and the one that
//! fails first on a fresh node), `safety.rs` (#473 — the clinical write path), `sync.rs`
//! (#474 — the daemon loop), `auto_apply.rs` + `matcher_actor.rs` (#477 — the §5.7
//! identity auto-apply ceremony, which links two patient charts with no human in the loop),
//! `chart_link.rs` (R2a — a human's link/unlink judgement, whose floor refusal is the
//! message the operator most needs; it was written after the #485 measurement below and
//! joined the guard from its first review rather than adding to that backlog), and
//! `patient/compare.rs` (R2b-1 — the comparison a human links on). `conn_posture.rs` and
//! `window_access.rs` (#916) joined later: the window's connection-posture check and the
//! provisioning of its login, whose refusals an operator acts on.
//! `auto_apply.rs` and `matcher_actor.rs` are one subsystem and were converted together:
//! `auto_apply.rs` alone would have left `resolve_failure_line` — the line that fires when an
//! epoch's actor cannot be resolved at all — rendering `resolve_matcher_actor`'s three
//! unwrapped registry reads.
//!
//! That is **not** every production file in this crate that talks to the database: **28**
//! files under `crates/cairn-node/src/` execute SQL, so **23** sit outside `GUARDED`, and they
//! hold **89** postgres call sites between them — measured 2026-08-23, per-file table in
//! **#485**, which is where this residual is tracked. Not one of those 23 files contains a
//! single `LocalDbFault` or `legible_db_error`, so all 89 are raw.
//!
//! The figure this replaces — "~24 raw `?` sites" — was inherited from before `auto_apply.rs`
//! was converted and never re-measured. It understated the residual more than threefold, in the
//! one paragraph a maintainer sizes #485 from (PR #486 review), which is why what stands here
//! now is a count with a date and an issue behind it rather than a tilde.
//!
//! Those sites are ugly-but-not-silent rather than silent — a bare `?` preserves `source()`,
//! so `anyhow`'s chain printing still reaches the `DbError` — but they name no operation, so
//! an operator learns the cause and not what was being attempted.
//!
//! An earlier draft of this paragraph claimed the three files WERE the whole set. That
//! claim was false, contradicted by this repo's own HANDOVER, and worse than the honest
//! gap it replaced: a reader who believes the crate is covered never widens the guard
//! (PR #478 review, finding 3). Add a file to `GUARDED` when its sites are fixed — each
//! one converted is a durable ratchet.
//!
//! `cairn-sync`'s `main.rs` is deliberately NOT in `GUARDED`. It carries the twin renderer
//! and its loops were fixed alongside these (#475, #471, #479), but it is one 10,000-line
//! file mixing production code with its own test modules, and dozens of its `{e}`-shaped
//! sites render errors that are not database errors at all — hex decoding, serde and I/O.
//! (`ApplyError` used to belong on that list — its `None` arm was `e.to_string()`, the bare
//! kind — but #480 closed that: it now renders through `legible_db_error`, keeps the
//! `postgres::Error` as `source()`, and the requeue path no longer records a fault the door
//! never adjudicated.) A name-based scan over that file would be mostly false positives, and a
//! guard whose failures are usually noise is one people learn to silence. Splitting
//! `main.rs` is separate work (#402's shape).
//!
//! It is not left to its behavioural tests alone, though. #479's run-loop sites are pinned
//! BY COUNT AND BY SHAPE below, the same technique `sync.rs`'s `LocalDbFault` discipline
//! uses and for the same reason — this file reads by repo path, so a guard over another
//! crate's source belongs here rather than in a fourth copy of the machinery.
//!
//! # When a site here IS a false positive
//!
//! The predicate is name-based, because a source scan cannot type-check. A binding that
//! genuinely does not hold a database error — an `io::Error` from `accept`, a serde failure
//! — is resolved by NAMING it (`accept_err`), never by suppressing the check. The rename is
//! only acceptable when the new name says what the value IS: that leaves the source more
//! informative than `e` was, which is what makes it a fix rather than a dodge.
//!
//! **A rename is not, by itself, proof.** The first version of this widening renamed five
//! bindings in `sync.rs`, and two of them (`session_err`, `pull_err`) genuinely DID hold
//! database errors on some branches — so the guard reported green over two live instances
//! of the defect it had just been widened to catch (PR #478 review, findings 1, 2 and 9).
//! Both now render through `db_diagnosis::operator_chain`, which walks the whole `anyhow`
//! chain. Before renaming a binding, establish that every branch reaching it is
//! non-database; if any branch is, render the chain instead.
//!
//! The predicate cannot see two further shapes, stated so they are not mistaken for
//! coverage: the positional `format!("…: {}", e)` form, and any renamed binding at all.
//! That is why `sync.rs`'s `LocalDbFault` discipline is pinned by COUNT below rather than
//! by the interpolation scan.

#[path = "common/sources.rs"]
mod sources;

/// The files whose DB errors must stay legible. See the module doc for which files these
/// are and why `cairn-sync`'s `main.rs` is not among them.
const GUARDED: &[&str] = &[
    "crates/cairn-node/src/auto_apply.rs",
    "crates/cairn-node/src/chart_link.rs",
    "crates/cairn-node/src/chart_link/judge.rs",
    "crates/cairn-node/src/chart_link/standing.rs",
    "crates/cairn-node/src/conn_posture.rs",
    "crates/cairn-node/src/db.rs",
    "crates/cairn-node/src/matcher_actor.rs",
    "crates/cairn-node/src/patient/compare.rs",
    "crates/cairn-node/src/patient/edges.rs",
    "crates/cairn-node/src/replay_wait.rs",
    "crates/cairn-node/src/safety.rs",
    "crates/cairn-node/src/sync.rs",
    "crates/cairn-node/src/window_access.rs",
];

/// How many wrapped postgres calls `conn_posture.rs` carries (#916 item 2): the login read and
/// the one facts query. Both are `LocalDbFault`s, not `.context(…)`: `.context` drops the
/// SQLSTATE from the operator's line, and `anyhow!` would empty the chain the window classifies
/// a failed signing by (`cairn_gui_live::data_error_from` reads the SQLSTATE there).
const CONN_POSTURE_LOCAL_DB_FAULT_SITES: usize = 2;

/// The posture reads keep their SQLSTATE and their chain (#916 item 2), pinned by count for the
/// reason [`AUTO_APPLY_LOCAL_DB_FAULT_SITES`] gives: a revert to `.context(…)` compiles and
/// leaves every other test green.
#[test]
fn every_postgres_call_in_the_posture_check_is_a_local_db_fault() {
    let text = flattened_code(
        &std::fs::read_to_string(
            sources::repo_root().join("crates/cairn-node/src/conn_posture.rs"),
        )
        .expect("conn_posture.rs is in the tree"),
    );
    let found = text.matches(AUTO_APPLY_WRAPPED_CALL).count();
    assert_eq!(
        found, CONN_POSTURE_LOCAL_DB_FAULT_SITES,
        "conn_posture.rs has {found} `{AUTO_APPLY_WRAPPED_CALL}` sites, expected \
         {CONN_POSTURE_LOCAL_DB_FAULT_SITES}. If you ADDED a postgres call, wrap it and bump the \
         constant; if this DROPPED, a call lost its SQLSTATE (#916)."
    );
    assert!(
        !text.contains(".context("),
        "conn_posture.rs went back to `.context(…)`"
    );
}

/// How many wrapped postgres calls `auto_apply.rs` carries (#477).
///
/// Every postgres call in that file is wrapped, bar one, named here so a future audit
/// reconciling this constant against `grep -c` need not rediscover it: `db::next_hlc` returns
/// `anyhow` rather than a `tokio_postgres::Error` and does its own naming. The best-effort
/// `pg_advisory_unlock` is wrapped too, though it does not propagate: since #488 its failure
/// is printed rather than swallowed, and the wrapper is what names it on that line.
/// (ADR-0076 decision 5 / R2a added the step-2 read of `patient_link` for standing attested
/// judgements. ADR-0078 decision 2 / R5b added step 2b: reading whether another writer's
/// un-attested unlink stands, the UPDATE to status 'review', and its commit — three wrapped calls.)
/// (#763 added step 3b: reading whether a duplicate re-check is still queued for either chart
/// — one wrapped call. #488 wrapped the advisory unlock — one more.)
///
/// The count is the same crude, effective instrument as [`SYNC_LOCAL_DB_FAULT_SITES`] next
/// door, and it is needed for the same reason: reverting a wrapper to a bare `?` compiles,
/// leaves the interpolation scan green (no `{e}` appears) and leaves the operator-line
/// tests green (they build their own error and never assert that a production site
/// produces one).
const AUTO_APPLY_LOCAL_DB_FAULT_SITES: usize = 16;

/// The shape counted for `auto_apply.rs` — narrower than `sync.rs`'s, deliberately.
///
/// `sync.rs` counts the bare `LocalDbFault::new(` because one of its twelve sites spans
/// several lines and no single-line shape would match it. That works there because nothing
/// in `sync.rs` builds one outside production code. `auto_apply.rs`'s test module DOES —
/// `a_failed_apply_names_the_pair_and_the_diagnosis` and
/// `a_failed_unlock_is_said_with_its_cause_and_what_it_leaves_held` each construct one to
/// drive an operator line — so the bare form counts those too, and would report a dropped
/// production wrapper as healthy the day someone adds a test that builds one. Counting the
/// `.map_err` shape keeps the two populations apart. Stated rather than left as an
/// inconsistency between two adjacent guards.
const AUTO_APPLY_WRAPPED_CALL: &str = ".map_err(|e| LocalDbFault::new(";

/// How many wrapped postgres calls `matcher_actor.rs` carries (#477).
///
/// Three: the `actor_current` read, the `actor_event` enroll-history read, and the
/// `enroll_actor` write. `auto_apply.rs`'s ceremony calls into this file, so leaving them
/// bare would have kept `db error` on the very line #477 names first.
const MATCHER_ACTOR_LOCAL_DB_FAULT_SITES: usize = 3;

/// The `LocalDbFault` discipline across the auto-apply ceremony, pinned by count (#477).
///
/// What is lost by a revert is narrower than in `sync.rs` — this file has no partition
/// classifier reading the chain — but it is what #477 is about: the operator learns the
/// SQLSTATE and NOT which step of the §5.7 auto-apply ceremony met it. On a path that
/// links two patient charts with no human in the loop, and whose caller counts the failure
/// and continues, that is the difference between one missing grant and nine unrelated
/// causes.
#[test]
fn every_postgres_call_in_the_auto_apply_ceremony_names_what_it_was_doing() {
    let root = sources::repo_root();
    // `flattened_code`, never the raw text: a deleted wrapper left behind in the comment
    // that explains its deletion would otherwise keep this count at ten (PR #486 review).
    let text = flattened_code(
        &std::fs::read_to_string(root.join("crates/cairn-node/src/auto_apply.rs"))
            .expect("auto_apply.rs is in the tree"),
    );
    let found = text.matches(AUTO_APPLY_WRAPPED_CALL).count();

    let in_matcher_actor = flattened_code(
        &std::fs::read_to_string(root.join("crates/cairn-node/src/matcher_actor.rs"))
            .expect("matcher_actor.rs is in the tree"),
    )
    .matches(AUTO_APPLY_WRAPPED_CALL)
    .count();
    assert_eq!(
        in_matcher_actor, MATCHER_ACTOR_LOCAL_DB_FAULT_SITES,
        "matcher_actor.rs has {in_matcher_actor} wrapped postgres calls, expected \
         {MATCHER_ACTOR_LOCAL_DB_FAULT_SITES}. It is the other half of the same ceremony: \
         unwrapped, `auto-apply resolve epoch '…'` goes back to saying `db error` (#477)."
    );

    assert_eq!(
        found, AUTO_APPLY_LOCAL_DB_FAULT_SITES,
        "auto_apply.rs has {found} `{AUTO_APPLY_WRAPPED_CALL}` sites, expected \
         {AUTO_APPLY_LOCAL_DB_FAULT_SITES}. If you ADDED a postgres call, wrap it and bump \
         the constant. If this DROPPED, a call was reverted to a bare `?` — which leaves \
         the SQLSTATE reachable but no longer says WHICH step of the ceremony failed (#477)."
    );
}

/// How many `LocalDbFault`s a chart judgement builds — every postgres call it makes itself,
/// across the three files it now lives in ([`CHART_LINK_SOURCES`]).
///
/// Eight: in `chart_link/standing.rs` the standing-link read (moved out of `chart_link.rs` in
/// PR #792); in `chart_link.rs` the proposal-row lock, the identity lock a
/// third-chart filing takes before re-reading its record (PR #711 review), the submit (whose
/// db/005 / db/018 refusal is the message an operator most needs) and the proposal
/// resolution; in `chart_link/judge.rs` the held-chart read, opening the transaction, and the
/// commit. The commit is built directly rather than through `.map_err(|e| LocalDbFault::new(`
/// because it adds the "outcome unknown" context, so this counts the bare form — safe here
/// because, unlike `auto_apply.rs`, no file's test module builds one.
const CHART_LINK_LOCAL_DB_FAULT_SITES: usize = 8;

/// The files a chart judgement's postgres calls live in: `judge.rs` (its three sites) and
/// `standing.rs` (its one, PR #792) were split out of `chart_link.rs` (house rule 4), so the pin
/// counts all three — a site moved between them must not read as one lost.
const CHART_LINK_SOURCES: &[&str] = &[
    "crates/cairn-node/src/chart_link.rs",
    "crates/cairn-node/src/chart_link/judge.rs",
    "crates/cairn-node/src/chart_link/standing.rs",
];

/// Every postgres call a human's link/unlink judgement makes names what it was doing —
/// pinned by count, for the reason [`AUTO_APPLY_LOCAL_DB_FAULT_SITES`] gives: reverting a
/// wrapper to a bare `?` compiles and leaves the interpolation scan green.
#[test]
fn every_postgres_call_in_a_chart_judgement_names_what_it_was_doing() {
    let root = sources::repo_root();
    let found: usize = CHART_LINK_SOURCES
        .iter()
        .map(|path| {
            flattened_code(
                &std::fs::read_to_string(root.join(path))
                    .unwrap_or_else(|e| panic!("{path} is in the tree: {e}")),
            )
            .matches("LocalDbFault::new(")
            .count()
        })
        .sum();
    assert_eq!(
        found, CHART_LINK_LOCAL_DB_FAULT_SITES,
        "chart_link.rs + chart_link/{{judge,standing}}.rs build {found} `LocalDbFault`s, expected \
         {CHART_LINK_LOCAL_DB_FAULT_SITES}. If you ADDED a postgres call, wrap it and bump the \
         constant. If this DROPPED, a call was reverted to a bare `?` — an operator would \
         learn the SQLSTATE of a refused judgement but not which step refused it."
    );
}

/// How many `LocalDbFault`s `patient/compare.rs` builds: the `rows` helper covers
/// `chart_facts`'s five reads; `cross_vetoes` has its own one. The two `person.rs` reads it
/// reuses carry `.context(…)` instead — `person.rs` is outside `GUARDED` (#485).
const COMPARE_LOCAL_DB_FAULT_SITES: usize = 2;

/// Every postgres call the comparison makes names what it was doing (R2b-1).
#[test]
fn every_postgres_call_in_the_comparison_names_what_it_was_doing() {
    let root = sources::repo_root();
    let text = flattened_code(
        &std::fs::read_to_string(root.join("crates/cairn-node/src/patient/compare.rs"))
            .expect("compare.rs is in the tree"),
    );
    let found = text.matches("LocalDbFault::new(").count();
    assert_eq!(
        found, COMPARE_LOCAL_DB_FAULT_SITES,
        "compare.rs builds {found} `LocalDbFault`s, expected {COMPARE_LOCAL_DB_FAULT_SITES}. \
         If you ADDED a postgres call, wrap it and bump the constant. If this DROPPED, a call \
         was reverted to a bare `?` — an operator would learn the SQLSTATE of a failed \
         comparison but not which read of it failed."
    );
}

/// `patient/edges.rs` has FOUR postgres calls — the standing-links read (`record_edges`),
/// db/054's per-link doubts read (`record_doubts`, R6), its boolean (`record_is_doubted`) and the
/// links this node cannot verify (`record_unverified_links`, R7).
const EDGES_LOCAL_DB_FAULT_SITES: usize = 4;

/// The link read names what it was doing (R2b-2).
#[test]
fn every_postgres_call_in_the_link_read_names_what_it_was_doing() {
    let root = sources::repo_root();
    let text = flattened_code(
        &std::fs::read_to_string(root.join("crates/cairn-node/src/patient/edges.rs"))
            .expect("edges.rs is in the tree"),
    );
    let found = text.matches("LocalDbFault::new(").count();
    assert_eq!(
        found, EDGES_LOCAL_DB_FAULT_SITES,
        "edges.rs builds {found} `LocalDbFault`s, expected {EDGES_LOCAL_DB_FAULT_SITES}. \
         If you ADDED a postgres call, wrap it and bump the constant. If this DROPPED, the \
         call was reverted to a bare `?` — an operator would learn the SQLSTATE of a failed \
         link read but not which step failed."
    );
}

/// Bindings that, interpolated raw, render a `tokio_postgres::Error` as its useless kind.
const RAW_ERROR_BINDINGS: &[&str] = &["e", "err", "error"];

/// Is this line a comment, and therefore incapable of rendering anything to an operator?
///
/// Only a line whose first non-blank characters are `//` — which covers `//`, `///` and
/// `//!`. A trailing comment after real code is deliberately NOT excluded: that line still
/// contains code, and erring toward scanning it is the safe direction for a guard.
///
/// This exists because the widening pass found the guard's only three "offenders" were
/// comments EXPLAINING the defect, quoting the exact shape that caused it. See the module
/// doc for why naming the shape is worth protecting.
fn is_a_comment_line(line: &str) -> bool {
    line.trim_start().starts_with("//")
}

/// The file's CODE — comments removed, all whitespace flattened to single spaces. **Pure.**
///
/// # Why the presence guards need this, and the interpolation scan does not
///
/// The scan below asks *does this line render an error badly?*, so a comment is harmless and
/// being over-eager on code is the safe direction. The three guards ABOVE ask the opposite
/// question — *is this site still here?* — and for that question a comment is not harmless,
/// it is a forgery. Delete `do_pull`'s `map_err` and leave the old line behind in a `//`
/// comment explaining what changed, and `contains`/`matches` over the raw text still says yes
/// over a live regression on the first statement of every pull cycle. This repo quotes exact
/// code shapes in prose constantly — this very file does it eight times in
/// [`SYNC_DAEMON_RENDERINGS`] — so that is house style, not a contrived bypass. A guard that
/// reports the same green over a reverted site is the #387 species (PR #486 review).
///
/// Trailing comments are truncated too, unlike [`is_a_comment_line`]'s deliberate leniency:
/// for a PRESENCE question the safe direction is inverted. Truncating at `//` can only remove
/// text, so it can only turn a match into a miss — a false RED, which a human reads. The
/// alternative — a trailing comment able to satisfy a shape — is a false green.
///
/// Whitespace is flattened so a shape can be written as one logical line whatever rustfmt did
/// with it. The trust-set entry below spans three source lines; without this it could only be
/// pinned by embedding its exact indentation, which would go red on reformatting alone.
fn flattened_code(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        if is_a_comment_line(line) {
            continue;
        }
        let code = line.split("//").next().unwrap_or(line);
        for word in code.split_whitespace() {
            out.push_str(word);
            out.push(' ');
        }
    }
    out
}

/// [`flattened_code`] keeps code, drops comments, and survives reflow.
#[test]
fn a_commented_out_site_cannot_stand_in_for_a_live_one() {
    // The bypass that passed all three presence guards before this existed: the site is
    // gone, its shape survives in the comment explaining why.
    let reverted = "    .query(&sql, &[])?\n    // was: .map_err(|e| LocalDbFault::boxed(\"listing the quarantine pen\", e))?";
    assert!(
        !flattened_code(reverted).contains(".map_err(|e| LocalDbFault::boxed("),
        "a whole-line comment must not satisfy a presence guard"
    );

    // …nor a trailing one, which `is_a_comment_line` deliberately does not exclude.
    assert!(
        !flattened_code("    let x = 1; // .map_err(|e| LocalDbFault::new(")
            .contains("LocalDbFault::new("),
        "a trailing comment must not satisfy a presence guard either"
    );

    // Real code survives, and a call rustfmt split across lines reads as one.
    let split = "            eprintln!(\n                \"lookup failed: {}\",\n                legible_db_error(&e)\n            );";
    assert!(
        flattened_code(split).contains(r#""lookup failed: {}", legible_db_error(&e)"#),
        "a reflowed call must still match a flat shape: {:?}",
        flattened_code(split)
    );

    // The doc-comment forms this repo uses for prose are all dropped.
    for prose in ["/// {e}", "//! `{e}`", "  // {e}"] {
        assert!(
            flattened_code(prose).trim().is_empty(),
            "{prose:?} is prose"
        );
    }
}

/// Does this line interpolate one of the raw error bindings into a string?
///
/// Deliberately simple and slightly over-eager on CODE: it is a guard, and a false positive
/// costs one `legible_db_error` call or one rename that names the error's kind, while a
/// false negative costs an operator their diagnosis. Pure, so the judgement is testable
/// without touching disk.
fn interpolates_a_raw_error(line: &str) -> bool {
    if is_a_comment_line(line) {
        return false;
    }
    RAW_ERROR_BINDINGS
        .iter()
        .any(|b| line.contains(&format!("{{{b}}}")))
}

/// Every `sync.rs` postgres call that PROPAGATES is wrapped in `LocalDbFault`.
///
/// Twelve is not a magic number — it is the count of postgres calls in `sync.rs` that
/// return their error to a caller. (The thirteenth, `SELECT apply_remote_node_event`, is
/// matched inline and never propagates, so it has no wrapper to lose.) Bump it
/// deliberately when a query is added or removed, exactly as `twin_registry.rs` and
/// `db/tests/034` are bumped.
const SYNC_LOCAL_DB_FAULT_SITES: usize = 12;

/// The `LocalDbFault` discipline in `sync.rs`, pinned by count (PR #478 review, finding 8).
///
/// # Why a count, when the file already states the rule in a doc comment
///
/// Reverting any one `map_err(|e| LocalDbFault::new(…))` to `.context(…)` compiles, leaves
/// the interpolation scan above green (no `{e}` appears), and leaves
/// `tests/pull_failure_class.rs` green (it builds its own `LocalDbFault` and never asserts
/// that a production site produces one). Yet it reinstates BOTH defects at once: the line
/// loses its SQLSTATE, and — because `pull_failure_class` walks the chain looking for a
/// `tokio_postgres::Error` that `.context()` leaves in place but `anyhow!` does not — the
/// discipline that keeps the chain intact stops being verifiable at all. That is issue
/// #474 item 3's machinery, unpinned.
///
/// A count is crude, and it is the only thing that catches site 13 written six months from
/// now — the same argument the interpolation scan above makes for itself.
#[test]
fn every_propagating_postgres_call_in_sync_is_wrapped_in_a_local_db_fault() {
    let root = sources::repo_root();
    // Comment-stripped for the same reason as the auto-apply count next door.
    let text = flattened_code(
        &std::fs::read_to_string(root.join("crates/cairn-node/src/sync.rs"))
            .expect("sync.rs is in the tree"),
    );
    let found = text.matches("LocalDbFault::new(").count();

    assert_eq!(
        found, SYNC_LOCAL_DB_FAULT_SITES,
        "sync.rs has {found} `LocalDbFault::new(` sites, expected \
         {SYNC_LOCAL_DB_FAULT_SITES}. If you ADDED a postgres call, wrap it and bump the \
         constant. If this DROPPED, a call was reverted to `.context()` — which loses the \
         SQLSTATE and unpins the chain the partition classifier reads (#474 item 3)."
    );
    assert!(
        !text.contains(".context(\"checkpointing"),
        "the cursor checkpoint is the canonical #474 item 3 site: it must never be a \
         `.context()`, whatever the count says"
    );
}

/// `cairn-sync`'s daemon-loop sites, pinned by the exact shape that renders them (#479).
///
/// Each entry is `(what it is, the shape that must still be there)`. **Every shape includes
/// the RENDERING CALL, not just the format string.** The first cut of the last two stopped at
/// the format string and its comma, so reverting those two sites to a bare `e` put `db error`
/// back on the byte tier AND on the serve trust-set lookup while this test still reported
/// green — measured, PR #486 review. A pin that survives the revert it names is the #387
/// species, and those two were it.
///
/// Shapes are matched against [`flattened_code`], so each is written as one logical line
/// whatever rustfmt did with it — the trust-set entry spans three source lines — and each is
/// deliberately long enough to be unambiguous: several include the `.map_err(|e| …)?`
/// wrapper, which no test in that file writes, so a test fixture using the same operation
/// phrase cannot stand in for a reverted production site.
const SYNC_DAEMON_RENDERINGS: &[(&str, &str)] = &[
    (
        "do_pull's sync_state upsert — the FIRST statement of a cycle, before any network \
         I/O, and the one every later cycle fails at once the database is gone",
        r#".map_err(|e| LocalDbFault::boxed("registering this peer in sync_state", e))?"#,
    ),
    (
        "do_pull's cursor read — the second pre-network statement",
        r#".map_err(|e| LocalDbFault::boxed("reading this peer's sync cursor", e))?"#,
    ),
    (
        "do_requeue's opening query — the statement PR #478 left behind when it converted \
         the three inside the loop (#471's own command)",
        r#".map_err(|e| LocalDbFault::boxed("listing the quarantine pen", e))?"#,
    ),
    (
        "the JSONL `pull_error` key, which bet_a.py reads",
        "line[\"pull_error\"] = serde_json::json!(operator_chain(e));",
    ),
    (
        "the operator's terminal line for a failed cycle",
        r#"": PULL FAILED: {}", operator_chain(e.as_ref())"#,
    ),
    (
        "the fingerprint failure arm, which had no `else` at all — BOTH surfaces, since a \
         first cut wrote only to stderr while `bet_a.py` reads the JSONL",
        "Err(e) => { record_fingerprint_failure(&mut line, e.as_ref()); \
         eprintln!(\"{}\", fingerprint_error_line(e.as_ref())); }",
    ),
    (
        "the byte tier's chunk insert",
        r#""blob_chunk insert failed: {}", legible_db_error(&e)"#,
    ),
    (
        "the serve trust-set lookup — the AUTHORIZATION path for an inbound peer",
        r#""cairn-sync serve: trust-set lookup for puller {kid} failed: {}", legible_db_error(&e)"#,
    ),
    (
        "quarantine_event's pen write. ONE site since #554 slice 2d, where three were \
         pinned before it: the dedupe UPDATE, the INSERT and the over-quota probe were \
         three Rust statements and are now one call to `cairn_quarantine_event` (db/052), \
         shared with `cairn-node`'s restore path — the daemon crate is binary-only, so the \
         alternative was a second copy of the pen in another crate. This is the site a lock \
         storm or an aborted transaction meets (#490 item 2), and it is the ONLY one that \
         must keep rendering. NOTE the `if` above it: a FULL PEN is a deliberate verdict \
         about the peer's flood and deliberately does NOT become a LocalDbFault, or a \
         flooding peer reaches bet_a.py as a fault on this operator's own disk",
        r#"LocalDbFault::boxed("penning a refused event in sync_quarantine", e)"#,
    ),
    (
        "the pen-release DELETE in the pull loop, whose `{de}` was the literal `db error` \
         — a binding RAW_ERROR_BINDINGS does not name (#490 item 1)",
        r#"row could not be released: {} — retried next cycle", legible_db_error(&de)"#,
    ),
    (
        "do_pull's transient-apply HALT line — the cursor STOPS here, so the SQLSTATE is \
         the whole diagnosis (40001 retries by itself, 53100 does not). `{e}` rendered \
         `ApplyError`'s Display, which omits it by design (PR #493 review)",
        r#"and must not be skipped: {}", e.operator_text()"#,
    ),
];

/// How many `.map_err(|e| LocalDbFault::boxed(` sites `cairn-sync`'s daemon carries.
///
/// Three came from #479 (the two pre-network statements and `do_requeue`'s opening query);
/// three more from #490 item 2, which replaced `quarantine_event`'s private `legible()` —
/// a helper that flattened a server error into a `String`, destroying the SQLSTATE and the
/// `source()` a classifier reads. That flattening is why a pen write refused by this node's
/// own database was reported as the PEER's data problem (#489 part 1): with no
/// `postgres::Error` reachable, nothing could tell it from the pen's quota refusal.
///
/// **What this count does and does not catch.** It counts WRAPPERS, not postgres calls, so a
/// new call written without one leaves the count where it stands and passes. This test's own doc below says
/// exactly that — "it protects the sites that were fixed, and it does NOT protect the next one
/// somebody writes" — and an earlier draft of this sentence claimed the opposite, two lines
/// from the sentence contradicting it (PR #486 review). What it DOES catch is a revert: drop a
/// wrapper and the count drops with it. Bumping it is the forced acknowledgement when a
/// wrapped site is added. The shapes above also catch a revert and name which site; the count
/// catches one whose shape was edited rather than deleted.
///
/// **6 → 3 in #554 slice 2d, and TWO different things caused it.** Three pen-write sites
/// (the dedupe UPDATE, the INSERT, the over-quota probe) became one when the pen moved into
/// `cairn_quarantine_event` (db/052) so `cairn-node`'s restore path could share it. And that
/// one remaining site is **not counted by this needle**, because it is not a bare
/// `.map_err(|e| LocalDbFault::boxed(` — the closure has to split a FULL PEN (a deliberate
/// verdict about the peer's flood, which must not gain the `local_fault` class) from a genuine
/// local fault, so the wrapper sits inside an `else` arm. It is still pinned, by SHAPE, in the
/// list above; that entry is what protects it. Stated here because "the count went down by
/// three while a wrapper was added" is otherwise exactly the reading this constant exists to
/// prevent.
const SYNC_DAEMON_LOCAL_DB_FAULT_SITES: usize = 3;

/// `cairn-sync`'s run loop keeps rendering its database failures (#479).
///
/// # Why this guard lives in `cairn-node`'s test tree
///
/// It reads by repo path, exactly as the `sync.rs` count above does, so nothing about it
/// is crate-specific. The alternative — a fourth guard binary in `cairn-sync/tests/` —
/// would have needed a fourth copy of the comment-stripping and file-reading machinery,
/// which is the #452 species this repo has already paid for once.
///
/// # Why shapes and a count, rather than the interpolation scan
///
/// The module doc gives the reason `main.rs` is not in `GUARDED`: a name-based scan over
/// 10.1k lines mixing production and test code, most of whose `{e}` sites hold errors that
/// are not database errors, would be mostly noise. So the sites #479 names are pinned
/// individually. That is narrower than a scan and honest about being so: it protects the
/// sites that were fixed, and it does NOT protect the next one somebody writes.
///
/// Each of these reverts cleanly to something that compiles and leaves the behavioural
/// tests green — `record_pull_failure`'s test would still pass if `cmd_run`'s terminal
/// line went back to `{e}`, because the two lines are separate statements over the same
/// error.
#[test]
fn the_cairn_sync_run_loop_still_renders_its_database_failures() {
    let root = sources::repo_root();
    let path = root.join("crates/cairn-sync/src/main.rs");
    // Comment-stripped AND whitespace-flattened: the raw text let a `//` line stand in for
    // a deleted site, and the flattening is what lets each shape below be written as one
    // logical line regardless of how rustfmt wrapped it.
    let text = flattened_code(
        &std::fs::read_to_string(&path).expect("cairn-sync's main.rs is in the tree"),
    );

    let missing: Vec<&str> = SYNC_DAEMON_RENDERINGS
        .iter()
        .filter(|(_, shape)| !text.contains(shape))
        .map(|(what, _)| *what)
        .collect();

    assert!(
        missing.is_empty(),
        "these cairn-sync daemon sites no longer render their database failure: \
         {missing:#?}\n\nEach one reverted puts `db error` back in front of an operator — \
         and `cmd_run` builds its client ONCE outside the loop, so after the database goes \
         away the line repeats every cycle for the life of the process (#479). If a site \
         was legitimately moved or renamed, update the shape here in the same commit."
    );

    let wrapped = text.matches(".map_err(|e| LocalDbFault::boxed(").count();
    assert_eq!(
        wrapped, SYNC_DAEMON_LOCAL_DB_FAULT_SITES,
        "cairn-sync's daemon has {wrapped} `.map_err(|e| LocalDbFault::boxed(` sites, \
         expected {SYNC_DAEMON_LOCAL_DB_FAULT_SITES}. If you ADDED a propagating postgres \
         call, wrap it and bump the constant. If this DROPPED, a site was reverted to a \
         bare `?` — which loses the operation name AND, because `classify_pull_failure` \
         walks the chain for a `postgres::Error`, would be silently reinstated as a \
         `partition` if the wrapper were replaced by a String error instead (#479)."
    );
}

#[test]
fn no_db_error_in_a_guarded_file_reaches_an_operator_as_its_kind() {
    let root = sources::repo_root();
    let mut offenders: Vec<String> = Vec::new();

    for rel in GUARDED {
        let path = root.join(rel);
        let text = sources::read_source(&path);
        for (n, line) in text.lines().enumerate() {
            if interpolates_a_raw_error(line) {
                offenders.push(format!("{rel}:{} — {}", n + 1, line.trim()));
            }
        }
    }

    assert!(
        offenders.is_empty(),
        "#467: a database failure must never reach an operator as `tokio_postgres::Error`'s \
         own Display — that is the literal string \"db error\" for a server-side failure, and \
         a bare kind name (\"error connecting to server\") for everything else. Wrap the \
         error in `db_diagnosis::legible_db_error(&e)` and interpolate THAT.\n\n{}",
        offenders.join("\n")
    );
}

/// The guard's own predicate, pinned — a guard whose judgement is wrong is worse than no
/// guard, because it reports the same green.
#[test]
fn the_predicate_catches_the_shape_that_filed_the_issue_and_spares_the_fix() {
    // The exact line from `db.rs` as it stood when #467 was filed.
    assert!(interpolates_a_raw_error(
        r#"            .map_err(|e| anyhow::anyhow!("loading {name}: {e}"))"#
    ));
    assert!(interpolates_a_raw_error(r#"eprintln!("failed: {err}")"#));
    assert!(interpolates_a_raw_error(r#"format!("{error}")"#));

    // The fix, which must not trip it.
    assert!(!interpolates_a_raw_error(
        r#"            .map_err(|e| anyhow::anyhow!("loading {name}: {}", legible_db_error(&e)))"#
    ));
    // A name that merely CONTAINS a guarded binding is not one.
    assert!(!interpolates_a_raw_error(
        r#"format!("{event}: {errors_seen}")"#
    ));

    // A comment cannot render anything to an operator, and all three files here explain
    // the defect by naming its shape. Every comment form must be spared.
    assert!(!interpolates_a_raw_error(
        r#"    // and `{e}` printed `db error` in its place."#
    ));
    assert!(!interpolates_a_raw_error(
        r#"/// flags `{e}` in this file, and its predicate is name-based."#
    ));
    assert!(!interpolates_a_raw_error(r#"//! `anyhow!("…: {e}")`"#));

    // …but a trailing comment does not launder the code beside it.
    assert!(interpolates_a_raw_error(
        r#"eprintln!("failed: {e}"); // TODO: make legible"#
    ));
}

/// `patient/search_person.rs` has ONE postgres call — the components read, which since R6
/// (#723) also runs db/054's doubt check (and through it the hard veto) for every linked
/// component a search matched. A failure there blocks every search and registration at the front
/// door, so it must name its step (PR #777 review).
const SEARCH_PERSON_LOCAL_DB_FAULT_SITES: usize = 1;

/// The front door's component read names what it was doing.
#[test]
fn every_postgres_call_in_the_component_read_names_what_it_was_doing() {
    let root = sources::repo_root();
    let text = flattened_code(
        &std::fs::read_to_string(root.join("crates/cairn-node/src/patient/search_person.rs"))
            .expect("search_person.rs is in the tree"),
    );
    let found = text.matches("LocalDbFault::new(").count();
    assert_eq!(
        found, SEARCH_PERSON_LOCAL_DB_FAULT_SITES,
        "search_person.rs builds {found} `LocalDbFault`s, expected \
         {SEARCH_PERSON_LOCAL_DB_FAULT_SITES}. If you ADDED a postgres call, wrap it and bump the \
         constant. If this DROPPED, the call was reverted to a bare `?` — an operator would learn \
         the SQLSTATE of a failed search but not that the doubt check is what failed."
    );
}

/// `reattribution_marks.rs` (#1219, slice 5a) has ONE postgres call of its own, the marks read
/// (the chart-set reads it calls first, `person_charts` and `set_has_doubted_link`, are
/// `list_patient_notes`'s own and are not counted here). It runs inside the notes pane's
/// snapshot, so a failure there must say it was the marks, not the notes, that failed.
const REATTRIBUTION_MARKS_LOCAL_DB_FAULT_SITES: usize = 1;

#[test]
fn the_marks_read_names_what_it_was_doing() {
    let root = sources::repo_root();
    let text = flattened_code(
        &std::fs::read_to_string(root.join("crates/cairn-node/src/reattribution_marks.rs"))
            .expect("reattribution_marks.rs is in the tree"),
    );
    let found = text.matches(".map_err(|e| LocalDbFault::new(").count();
    assert_eq!(
        found, REATTRIBUTION_MARKS_LOCAL_DB_FAULT_SITES,
        "reattribution_marks.rs wraps {found} postgres calls in `LocalDbFault`, expected \
         {REATTRIBUTION_MARKS_LOCAL_DB_FAULT_SITES}. If you ADDED a call, wrap it and bump the \
         constant; if this DROPPED, a call was reverted to a bare `?`."
    );
}

/// `reattribution_exception_marks.rs` (#1305, slice 5b-2) has ONE postgres call of its own, the
/// exception marks read (the chart-set reads `notes_pane_charts` makes first are
/// `list_patient_notes`'s own, as the guard above says, and are counted in neither file). It runs
/// inside the notes pane's snapshot too, so a failure there must say it was the exception marks
/// that failed, not the notes or db/097's marks.
const REATTRIBUTION_EXCEPTION_MARKS_LOCAL_DB_FAULT_SITES: usize = 1;

#[test]
fn the_exception_marks_read_names_what_it_was_doing() {
    let root = sources::repo_root();
    let text = flattened_code(
        &std::fs::read_to_string(
            root.join("crates/cairn-node/src/reattribution_exception_marks.rs"),
        )
        .expect("reattribution_exception_marks.rs is in the tree"),
    );
    let found = text.matches(".map_err(|e| LocalDbFault::new(").count();
    assert_eq!(
        found, REATTRIBUTION_EXCEPTION_MARKS_LOCAL_DB_FAULT_SITES,
        "reattribution_exception_marks.rs wraps {found} postgres calls in `LocalDbFault`, \
         expected {REATTRIBUTION_EXCEPTION_MARKS_LOCAL_DB_FAULT_SITES}. If you ADDED a call, wrap \
         it and bump the constant; if this DROPPED, a call was reverted to a bare `?`."
    );
}

/// The files whose every event-writing commit goes through `db_diagnosis::commit_failure`
/// (#713, #814): a judgement's commit; each sign-off line's commit; a medication event's
/// attested COMMIT plus its unattested `submit_event` statement; a reconciliation's attested
/// commit; the CLI's thread attestation; a registration's one transaction (#815: a lost commit
/// may have created the chart, so a retry could mint a second). Since #817 the identity writes
/// too: a re-run after a lost commit authors a SECOND event (a second John-Doe chart, a second
/// identify, duplicate evidence), and the autocommit submits of a sensitivity grade or
/// withdrawal, a shred, and a text evidence. The two link paths (an accepted proposal, an
/// auto-applied link) are fenced by their proposal's status, so a re-run writes nothing; they
/// are marked anyway, because the marker only claims less.
///
/// An autocommit statement IS its commit and has no `.commit()` to count, so each file's
/// autocommits are found by [`autocommit_event_writes_in`], never declared by hand: the hand
/// count is how three such files sat unmarked and unlisted while this guard was green.
const MARKED_COMMIT_SITES: &[&str] = &[
    "crates/cairn-node/src/chart_link/judge.rs",
    // reattribution.rs (#1219, ADR-0118): `move_statement` submits the reattribution and commits once.
    "crates/cairn-node/src/reattribution.rs",
    // reattribution_followup.rs (#1219): `follow_up` submits a countersign or withdraw and commits once.
    "crates/cairn-node/src/reattribution_followup.rs",
    // reattribution_followup_set.rs (#1302): `follow_up_set` submits every follow-up, commits once.
    "crates/cairn-node/src/reattribution_followup_set.rs",
    // reattribution_set.rs (#1302): `move_set` submits every move of the set and commits once.
    "crates/cairn-node/src/reattribution_set.rs",
    "crates/cairn-node/src/patient/register.rs",
    "crates/cairn-node/src/medication/signoff.rs",
    "crates/cairn-node/src/medication/sealed_submit.rs",
    // draft.rs: chart_draft_line submits an event and spends its draft row in one transaction.
    "crates/cairn-node/src/medication/draft.rs",
    // draft_versions_sign.rs: set_aside_draft_line signs one version and spends its row.
    "crates/cairn-node/src/medication/draft_versions_sign.rs",
    // version_settle.rs: check_version signs a "checked: not current" in its own transaction.
    "crates/cairn-node/src/medication/version_settle.rs",
    // stat_give.rs: give_stat (a stop and a given, one transaction) and strike_given (one event).
    "crates/cairn-node/src/medication/stat_give.rs",
    "crates/cairn-node/src/medication/reconciliation.rs",
    "crates/cairn-node/src/medication/attestation.rs",
    "crates/cairn-node/src/identify.rs",
    "crates/cairn-node/src/john_doe.rs",
    "crates/cairn-node/src/evidence.rs",
    // demographic.rs: assert_demographics submits one event per fact in one transaction (#1211).
    "crates/cairn-node/src/patient/demographic.rs",
    "crates/cairn-node/src/photo_evidence.rs",
    "crates/cairn-node/src/apply_proposal.rs",
    "crates/cairn-node/src/auto_apply.rs",
    "crates/cairn-node/src/sensitivity/mod.rs",
    "crates/cairn-node/src/shred.rs",
    "crates/cairn-node/src/identity_evidence.rs",
    "crates/cairn-node/src/note/sign.rs",
    "crates/cairn-node/src/note/commit.rs",
    "crates/cairn-node/src/note/discard.rs",
    "crates/cairn-node/src/note/vouch.rs",
    // terminal_service/registration.rs: serve_one registers a request and settles it in one
    // transaction (#909); a lost commit may have made the chart.
    "crates/cairn-node/src/terminal_service/registration.rs",
];

/// Commits inside a MARKED file that write no event, so there is nothing to double: how many,
/// and why. Each is subtracted from that file's count of commits that need `commit_failure(`.
/// Kept apart from [`UNMARKED_COMMITS`] because the same file also commits an event, which IS
/// marked; a new commit in it is still red unless it is marked or listed here on purpose.
const EVENTLESS_COMMITS: &[(&str, usize, &str)] = &[
    (
        "crates/cairn-node/src/auto_apply.rs",
        2,
        "sending a disputed or vetoed pair to human review only sets `match_proposal.status`; \
         a re-run after a lost commit finds the row `review` (skips it) or `pending` (sends it \
         again), both harmless",
    ),
    (
        "crates/cairn-node/src/note/commit.rs",
        1,
        "a commit door call that returned no part wrote no event: it either did nothing or \
         deleted an all-blank overdue draft, and a re-run after a lost commit finds the draft \
         gone or deletes it again",
    ),
    (
        "crates/cairn-node/src/note/discard.rs",
        1,
        "a discard of an all-blank draft writes no event: the door deleted the draft with no \
         spend, and a retry after a lost commit finds it gone or deletes it again",
    ),
];

/// Every other file that commits a database transaction or writes an event in autocommit,
/// with why it is not marked. A file that is in neither list is red, so a new write is
/// classified on purpose, never by default.
const UNMARKED_COMMITS: &[(&str, &str)] = &[
    (
        "crates/cairn-node/src/restore.rs",
        "`finalize_identity`'s commit fences the restore door: if it landed, `local_node` is \
         enrolled and a re-run is refused, so it cannot be written twice (#817)",
    ),
    (
        "crates/cairn-node/src/identity.rs",
        "node-plane events: `provision` and `author_supersede` run inside `init` (whose \
         unwrap-key registration refuses a re-run against a provisioned node) or inside \
         restore's fenced transaction; a duplicate `peer.added`/`peer.revoked` restates the \
         same trust, because `trust_peer` reads only the latest (#817 review)",
    ),
    (
        "crates/cairn-node/src/enroll.rs",
        "`enroll_human_actor`'s standing checks refuse a re-run once the key or determinant is \
         enrolled, so it cannot enrol twice",
    ),
    (
        "crates/cairn-node/src/actor_enrolment.rs",
        "`enroll_device_actor` answers an already-enrolled key with `Ok(false)` before writing",
    ),
    (
        "crates/cairn-node/src/matcher_actor.rs",
        "the matcher actor is enrolled only when its epoch has never been, so a re-run finds it \
         current and writes nothing",
    ),
    (
        "crates/cairn-node/src/release_intake.rs",
        "node-local release store, not a clinical event: a re-run after a lost commit finds the \
         release already held and is refused as not newer, or (commit lost) takes it in again \
         identically (#909)",
    ),
    (
        "cairn-gui/cairn-gui-tauri/src/link/record_links.rs",
        "a read-only snapshot: it writes nothing",
    ),
    (
        "crates/cairn-node/src/medication/snapshot.rs",
        "a read-only snapshot for the medication list reads: it writes nothing (#864)",
    ),
    (
        "cairn-gui/cairn-gui-tauri/src/notes_commit_tests.rs",
        "a test fixture, not a production commit: `notes_commit.rs`'s `#[cfg(test)]` module \
         (kept beside it by `#[path]`), whose `an_overdue_draft` enrols the draft's writer on a \
         scratch database",
    ),
    (
        "cairn-gui/cairn-gui-tauri/src/notes_discard_tests.rs",
        "a test fixture, not a production commit: `notes_discard.rs`'s `#[cfg(test)]` module \
         (kept beside it by `#[path]`), whose DB-gated test enrols the discarder on a scratch \
         database",
    ),
    (
        "cairn-gui/cairn-gui-tauri/src/notes_sign_off_db_tests.rs",
        "a test fixture, not a production commit: `notes_sign_off.rs`'s `#[cfg(test)]` module \
         (kept beside it by `#[path]`), whose DB-gated test enrols the signer and commits a \
         timer note on a scratch database",
    ),
    (
        "cairn-gui/cairn-gui-tauri/src/notes_review_db_tests.rs",
        "a test fixture, not a production commit: `notes_review.rs`'s `#[cfg(test)]` module \
         (kept beside it by `#[path]`), whose DB-gated tests enrol the node and register its \
         unwrap key on a scratch database",
    ),
    (
        "cairn-gui/cairn-gui-tauri/src/countersign_tray/tests.rs",
        "a test fixture, not a production commit: `countersign_tray/mod.rs`'s `#[cfg(test)]` \
         module, whose DB-gated test enrols a mover no vault member holds on a scratch database",
    ),
    (
        "cairn-gui/cairn-gui-tauri/src/countersign_tray/act_set_db_tests.rs",
        "a test fixture, not a production commit: `countersign_tray/act.rs`'s `#[cfg(test)]` \
         module (kept beside it by `#[path]`), whose DB-gated test opens a dispute on a scratch \
         database",
    ),
    (
        "cairn-gui/cairn-gui-tauri/src/link/unlink_db_tests.rs",
        "a test fixture, not a production commit: `link/unlink.rs`'s `#[cfg(test)]` module \
         (kept beside it by `#[path]`), whose DB-gated test enrols the peer matcher whose links \
         it applies on a scratch database",
    ),
    (
        "crates/cairn-sync/src/main.rs",
        "the sync harness's `write`/`gen` load generator and its content-addressed blob store",
    ),
    (
        "crates/cairn-sync/src/readjudicate.rs",
        "the deferred-event re-adjudication pass writes no event: it promotes or flags markers, \
         and is idempotent, so a re-run after a lost commit promotes the same events again or \
         finds them promoted (#912)",
    ),
];

/// A database commit in flattened code: tokio_postgres's `.commit().await` or the sync
/// `postgres` crate's `.commit()?`. A non-database `commit()` (the funnel's token store) is
/// neither, so it is not counted.
fn db_commits_in(code: &str) -> usize {
    // Spaces dropped: rustfmt may or may not break the line before `.await`.
    let code = code.replace(' ', "");
    code.matches(".commit().await").count() + code.matches(".commit()?").count()
}

/// The event-writing doors whose call, sent on its own, is its own commit.
const EVENT_WRITING_DOORS: [&str; 3] = [
    "\"SELECTsubmit_event(",
    "\"SELECTsubmit_node_event(",
    "\"SELECTenroll_actor(",
];

/// How many event-writing door calls in flattened code are sent OUTSIDE a transaction, i.e. on
/// a receiver other than `tx` (`client.execute("SELECT submit_event(…)")` is one,
/// `tx.execute(…)` is not). Each such statement IS a commit, with no `.commit()` to find.
///
/// shortcut: the receiver is judged by its name, so a helper handed a transaction under
/// another name (`identity::provision(&tx, …)` inside restore) counts as autocommit; such a
/// file must be listed, never silently skipped, so the error is a false red, not a false green.
fn autocommit_event_writes_in(code: &str) -> usize {
    let code = code.replace(' ', "");
    EVENT_WRITING_DOORS
        .iter()
        .flat_map(|door| code.match_indices(door).map(|(at, _)| &code[..at]))
        .filter(|before| {
            // `before` ends `<receiver>.<method>(`: drop the `(` and the method, keep the name.
            let call = before.trim_end_matches('(');
            let receiver = call.rsplit_once('.').map_or("", |(r, _)| r);
            let name_start = receiver
                .rfind(|ch: char| !(ch.is_alphanumeric() || ch == '_'))
                .map_or(0, |i| i + 1);
            &receiver[name_start..] != "tx"
        })
        .count()
}

/// [`autocommit_event_writes_in`] tells a statement sent alone from one inside a transaction,
/// whatever rustfmt did with the lines.
#[test]
fn an_autocommit_event_write_is_told_from_one_inside_a_transaction() {
    let code = flattened_code(
        "client\n    .execute(\n        \"SELECT submit_event($1,$2,$3)\",\n    )\n\
         tx.execute(\"SELECT submit_event($1)\", &[&s])\n\
         db.execute(\"SELECT submit_node_event($1)\", &[&b])\n\
         c.query_one(\"SELECT enroll_actor('agent', $1::text::jsonb, $2)\", &[])\n\
         db.query_one(\"SELECT wall, counter FROM node_hlc_tick()\", &[])",
    );
    assert_eq!(autocommit_event_writes_in(&code), 3);
}

/// A clinical write whose commit is lost mid-flight MAY have landed, and the window must say so,
/// never "failed" (#814). So every file that commits, or writes an event in autocommit, is
/// listed: marked, or not with its reason. In a marked file each commit and each autocommit
/// event write is one `commit_failure(` call (less its eventless commits), so a second commit
/// added as `.commit().await.context("…")?` — which compiles and reads as an outage, the #713
/// hazard — is red even though the file already has one marked site.
///
/// It counts, it does not place: a marker moved from a commit onto another statement in the
/// same file keeps the count and stays green, and nothing checks that an eventless commit
/// stays eventless. Review still owns where the marker sits.
#[test]
fn every_commit_is_marked_outcome_unknown_or_listed_with_its_reason() {
    let root = sources::repo_root();
    let listed = |rel: &str| {
        MARKED_COMMIT_SITES.contains(&rel) || UNMARKED_COMMITS.iter().any(|(p, _)| *p == rel)
    };
    let writes = |code: &str| db_commits_in(code) + autocommit_event_writes_in(code);
    let mut unlisted = Vec::new();
    for path in sources::production_rust_files(&root) {
        let rel = path
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        if writes(&flattened_code(&sources::read_source(&path))) > 0 && !listed(&rel) {
            unlisted.push(rel);
        }
    }
    assert!(
        unlisted.is_empty(),
        "these files commit a transaction or write an event in autocommit, but are in neither \
         MARKED_COMMIT_SITES nor UNMARKED_COMMITS — route the commit through \
         `db_diagnosis::commit_failure`, or list the file with its reason: {unlisted:?}"
    );

    let read = |rel: &str| {
        flattened_code(
            &std::fs::read_to_string(root.join(rel))
                .unwrap_or_else(|e| panic!("{rel} is in the tree: {e}")),
        )
    };
    for path in MARKED_COMMIT_SITES {
        let text = read(path);
        let commits = db_commits_in(&text);
        let autocommits = autocommit_event_writes_in(&text);
        let marked = text.matches("commit_failure(").count();
        let eventless = EVENTLESS_COMMITS
            .iter()
            .find(|(p, _, _)| p == path)
            .map_or(0, |(_, n, _)| *n);
        // Added, never subtracted: an eventless count above the commits must fail by name.
        assert_eq!(
            marked + eventless,
            commits + autocommits,
            "{path}: {commits} commit(s) + {autocommits} autocommit event write(s), but {marked} \
             `commit_failure(` call(s) + {eventless} eventless commit(s) — every commit that \
             writes an event must be marked"
        );
    }
    // An eventless entry must name a marked file, or it is a hole in the inventory.
    for (path, _, _) in EVENTLESS_COMMITS {
        assert!(
            MARKED_COMMIT_SITES.contains(path),
            "{path} is in EVENTLESS_COMMITS but not in MARKED_COMMIT_SITES"
        );
    }
    // A listed file that no longer writes is a stale entry: the list must stay the inventory.
    for (path, _) in UNMARKED_COMMITS {
        assert!(
            writes(&read(path)) > 0,
            "{path} no longer writes: drop its entry"
        );
    }
}
