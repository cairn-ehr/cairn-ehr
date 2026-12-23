use super::*;

// --- #651: a refusal raised in Rust is as much a verdict as one raised in the floor ---

/// The marker survives the `.context(…)` layers every orchestrator adds.
///
/// This is the whole reason it walks the chain rather than reading the outermost error:
/// `register_patient` wraps its failures in context naming the operation, so a check that
/// looked only at the top would answer `false` for every refusal a real call site makes.
#[test]
fn a_deliberate_refusal_is_recognised_through_a_context_chain() {
    let e = deliberate_refusal("birth date \"3/2/1980\" is not a recognised shape")
        .context("asserting the date of birth")
        .context("registering the patient");
    assert!(
        carries_refusal_marker(&e),
        "a verdict that stops being recognisable the moment an orchestrator adds context \
         is a verdict nobody can act on"
    );
}

/// An ordinary failure is NOT one, and this is the dangerous direction to get wrong.
///
/// Calling an outage a refusal tells a clerk to change a form that was never the problem.
#[test]
fn an_ordinary_failure_is_not_a_deliberate_refusal() {
    let e = anyhow::anyhow!("connection closed").context("registering the patient");
    assert!(!carries_refusal_marker(&e));
}

/// The refusal's own sentence reaches the operator rendering unchanged.
///
/// A refusal is legible on purpose, and its text is the only thing that tells the clerk
/// what to change (#648/#651). An earlier version of this line tagged that claim §9.6,
/// which is "The validated submit surface (the write path)" and says nothing about
/// clerk-facing legibility — the mis-attribution came in from `port.rs` (PR #661 review). A Rust-side refusal is held to the same standard, so
/// `operator_chain` must still carry its words.
#[test]
fn a_deliberate_refusals_own_sentence_survives_into_the_operator_rendering() {
    let e = deliberate_refusal("birth date \"3/2/1980\" is not a recognised shape")
        .context("registering the patient");
    assert!(operator_chain(&e).contains("not a recognised shape"));
}

/// #676: the clerk sees a Rust-side refusal's own sentence, without the operator's context
/// layers. The server-error arm needs a live server (`tests/db_diagnosis.rs`).
#[test]
fn a_clerk_reads_a_refusals_own_sentence_and_no_context() {
    let e = deliberate_refusal("birth date \"3/2/1980\" is not a recognised shape")
        .context("asserting the date of birth")
        .context("registering the patient");
    assert_eq!(
        clerk_text(&e),
        "birth date \"3/2/1980\" is not a recognised shape"
    );
}

/// #676: with neither a refusal nor a server error, the clerk reads the innermost layer, on one
/// line.
#[test]
fn a_clerk_reads_the_innermost_layer_when_nothing_decided() {
    let e = anyhow::anyhow!("the node key\ncould not be read").context("registering the patient");
    assert_eq!(clerk_text(&e), "the node key could not be read");
}

/// All four parts survive, and the SQLSTATE is bracketed so it can be grepped.
#[test]
fn compose_names_every_part_the_server_sent() {
    let text = compose_db_diagnosis(
        "relation \"event_log\" does not exist",
        "42P01",
        Some("cairn_verify_error: unknown key"),
        Some("Perhaps you meant to reference the table \"event_log_v2\"."),
    );
    assert!(
        text.contains("relation \"event_log\" does not exist"),
        "the server's own message is the headline: {text}"
    );
    assert!(
        text.contains("[42P01]"),
        "the SQLSTATE is the searchable part, and it is bracketed: {text}"
    );
    assert!(
        text.contains("cairn_verify_error: unknown key"),
        "DETAIL is where this project's doors put the reason (#109): {text}"
    );
    assert!(
        text.contains("HINT: Perhaps you meant"),
        "HINT is where POSTGRES puts the remedy, and dropping it threw away the \
         most actionable line the server sent (PR #472 review): {text}"
    );
}

/// Most failures carry neither DETAIL nor HINT. Each separator must travel with its
/// own part, or a line ends in a dangling em dash that reads like truncation.
#[test]
fn compose_without_detail_or_hint_has_no_dangling_separator() {
    let text = compose_db_diagnosis("deadlock detected", "40P01", None, None);
    assert_eq!(text, "deadlock detected [40P01]");
    assert!(!text.contains('\u{2014}'), "no orphan separator: {text}");
}

/// HINT without DETAIL is the common shape for a PostgreSQL syntax/typo error, and
/// it must not borrow DETAIL's separator or read as one.
#[test]
fn compose_carries_a_hint_that_arrives_without_a_detail() {
    let text = compose_db_diagnosis(
        "function no_such_function_here() does not exist",
        "42883",
        None,
        Some("No function matches the given name and argument types."),
    );
    assert_eq!(
        text,
        "function no_such_function_here() does not exist [42883] \u{2014} \
         HINT: No function matches the given name and argument types.",
        "{text}"
    );
}

/// **The regression this pins (PR #472 review, finding 1).**
///
/// `tokio_postgres::Error`'s `Display` is a bare match on KIND for every kind, not
/// just `Kind::Db` — it never chains to `source()`. So the fallback arm used to
/// render `"invalid connection string"` and drop the one fact an operator needs:
/// WHICH option was invalid. That is `"db error"` with a longer name, in the very
/// arm this module was written to make legible.
///
/// Exercised with no database and no network: `Config`'s own parser produces a
/// `tokio_postgres::Error` carrying no `DbError` but a live `source()`.
#[test]
fn a_non_db_error_names_its_cause_not_just_its_kind() {
    let e = "host=localhost port=not-a-number"
        .parse::<tokio_postgres::Config>()
        .expect_err("a non-numeric port is not a parseable connection string");
    let text = legible_db_error(&e);

    assert_ne!(text, "db error", "the whole point: {text}");
    assert!(
        text.contains("invalid connection string"),
        "the kind still leads, because it says which LAYER failed: {text}"
    );
    assert!(
        text.contains("port"),
        "and the cause names WHICH option was wrong \u{2014} without it this arm is \
         the same silent failure one kind over: {text}"
    );
}

/// A server message can carry newlines (a multi-line DETAIL or HINT is ordinary),
/// and every rendering here ends up in a one-line-per-event operator log. A raw
/// newline would let a server \u{2014} or, through a bounded peer prefix in a door's
/// own message, a PEER \u{2014} forge a whole log line. `unlearnable_report` one crate
/// over already escapes for exactly this reason; so does this.
#[test]
fn a_diagnosis_never_forges_a_log_line() {
    let text = compose_db_diagnosis(
        "submit_event: refused\npull peer-a: 0 attachment reference(s) unlearnable",
        "P0001",
        Some("first\r\nsecond"),
        Some("third\rfourth"),
    );
    assert!(
        !text.contains('\n') && !text.contains('\r'),
        "no rendering may span two lines: {text:?}"
    );
    assert!(
        text.contains("submit_event: refused") && text.contains("second"),
        "collapsing must not DROP anything \u{2014} it only flattens: {text}"
    );
}

/// A `LocalDbFault` must do BOTH jobs at once, and the second is the one that is easy
/// to lose: it renders legibly (so an operator gets the SQLSTATE) *and* it keeps the
/// `tokio_postgres::Error` reachable through `source()` (so `sync.rs`'s classifier can
/// still tell a local database failure from a partition). `anyhow!("\u{2026}: {}", \u{2026})` does
/// the first and silently destroys the second, which would reinstate issue #469's
/// defect inside the fix for it.
///
/// Exercised with no database and no network: `Config`'s own parser yields a real
/// `tokio_postgres::Error` with a live `source()`.
#[test]
fn a_local_db_fault_renders_legibly_and_keeps_its_cause() {
    let pg = "host=localhost port=not-a-number"
        .parse::<tokio_postgres::Config>()
        .expect_err("a non-numeric port is not a parseable connection string");
    let fault = LocalDbFault::new("checkpointing sync cursor", pg);

    let text = fault.to_string();
    assert!(
        text.starts_with("checkpointing sync cursor: "),
        "the caller's context leads, so the line says WHAT was being done: {text}"
    );
    assert!(
        text.contains("port"),
        "\u{2026}and the rendered cause follows, naming the failure: {text}"
    );

    // The half classification depends on.
    let anyhow_err = anyhow::Error::from(fault);
    assert!(
        anyhow_err.chain().any(|c| c.is::<tokio_postgres::Error>()),
        "the cause must stay reachable through the chain, or every local database \
         failure is classified as a partition (#474 item 3): {anyhow_err:#}"
    );
    assert_ne!(format!("{anyhow_err}"), "db error", "{anyhow_err}");
}

/// A pure fixture: a real `tokio_postgres::Error` with a live `source()`, built with
/// no database and no network. `Config`'s own parser is the only way to get one by
/// hand, because `DbError` cannot be constructed outside the crate.
fn a_real_pg_error() -> tokio_postgres::Error {
    "host=localhost port=not-a-number"
        .parse::<tokio_postgres::Config>()
        .expect_err("a non-numeric port is not a parseable connection string")
}

/// How many times does `needle` occur in `hay`? Used to pin the ONE thing the naive
/// fix gets wrong.
fn occurrences(hay: &str, needle: &str) -> usize {
    hay.matches(needle).count()
}

/// The defect this function exists for (PR #478 review, findings 1 and 2): a
/// `.context()` layer over an ALREADY-RENDERED database failure hides the diagnosis,
/// because `anyhow`'s non-alternate `Display` prints only the outermost message.
///
/// This is the `serve_conn` shape — `db::connect` renders through `legible_db_error`
/// and returns `anyhow`, then the caller adds its own layer.
#[test]
fn a_context_layer_over_a_rendered_failure_keeps_the_diagnosis() {
    let inner = anyhow::anyhow!("connecting to the database: no pg_hba.conf entry [28000]");
    let e = inner.context("serve: connecting to DB");

    assert_eq!(
        format!("{e}"),
        "serve: connecting to DB",
        "the premise: plain `Display` drops everything below the outermost layer"
    );
    let line = operator_chain(&e);
    assert!(
        line.contains("serve: connecting to DB") && line.contains("[28000]"),
        "both the layer AND the diagnosis must survive: {line}"
    );
}

/// The trap in the obvious fix. `{e:#}` renders the chain, but `LocalDbFault`'s own
/// `Display` ALREADY embeds the rendered cause — so the alternate form prints the
/// diagnosis twice, and for a server-side error the trailing copy is the literal
/// `db error` this whole module exists to eliminate.
#[test]
fn a_local_db_fault_is_not_rendered_twice() {
    let e = anyhow::Error::from(LocalDbFault::new(
        "checkpointing sync cursor",
        a_real_pg_error(),
    ));

    let alt = format!("{e:#}");
    assert!(
        occurrences(&alt, "invalid value for option `port`") == 2,
        "the premise: the alternate form duplicates, which is why it is not the fix: {alt}"
    );

    let line = operator_chain(&e);
    assert_eq!(
        occurrences(&line, "invalid value for option `port`"),
        1,
        "the cause is rendered exactly once: {line}"
    );
    assert!(
        line.starts_with("checkpointing sync cursor: "),
        "…and the context still leads: {line}"
    );
}

/// Both at once: a caller's `.context()` stacked on a `LocalDbFault`. The classifier
/// already survives this (`an_added_context_layer_leaves_the_cause_reachable`); the
/// RENDERING has to as well, or the class is right and the line says nothing.
#[test]
fn a_context_layer_over_a_local_db_fault_renders_every_layer_once() {
    let e = anyhow::Error::from(LocalDbFault::new("reading sync cursor", a_real_pg_error()))
        .context("pull cycle 7");
    let line = operator_chain(&e);

    assert!(line.starts_with("pull cycle 7: "), "{line}");
    assert!(line.contains("reading sync cursor"), "{line}");
    assert_eq!(
        occurrences(&line, "invalid value for option `port`"),
        1,
        "still exactly once, with a layer above it: {line}"
    );
}

/// A transport failure is the other half of the `PARTITION` line: the errno lives in
/// `source()`, and `.context()` + plain `Display` throws it away. Nothing here is a
/// database error, so the function must not claim it is — it just walks the chain.
#[test]
fn a_transport_failure_keeps_its_errno() {
    let io = std::io::Error::new(std::io::ErrorKind::ConnectionRefused, "connection refused");
    let e = anyhow::Error::from(io).context("mTLS handshake (server pin)");
    let line = operator_chain(&e);

    assert!(
        line.contains("mTLS handshake (server pin)") && line.contains("connection refused"),
        "a partition line that names only the layer is #467 one kind over: {line}"
    );
}

/// A bare `tokio_postgres::Error` with no wrapper must still render legibly rather
/// than as its kind — and must not render as the EMPTY string, which is what a naive
/// "skip every postgres error" dedupe rule would produce.
#[test]
fn a_bare_postgres_error_still_renders() {
    let e = anyhow::Error::from(a_real_pg_error());
    let line = operator_chain(&e);

    assert_ne!(line, "db error", "{line}");
    assert!(!line.is_empty(), "a chain of one must still say something");
    assert!(
        line.contains("port"),
        "…and it must be the legible rendering: {line}"
    );
}

/// A multi-line cause cannot forge a second operator line, the same rule
/// `compose_db_diagnosis` already obeys — this function is the other door into the
/// same log.
#[test]
fn a_chain_never_forges_a_log_line() {
    let e = anyhow::anyhow!("first line\nFATAL: forged second line")
        .context("reading a response frame");
    let line = operator_chain(&e);

    assert!(
        !line.contains('\n'),
        "the whole point of a one-line log: {line}"
    );
    assert!(
        line.contains("forged second line"),
        "collapsed, never dropped: {line}"
    );
}

/// `.context()` on top of a `LocalDbFault` must not break the chain walk \u{2014} a caller is
/// free to add its own layer, and the classifier has to survive it.
#[test]
fn an_added_context_layer_leaves_the_cause_reachable() {
    let pg = "host=localhost port=not-a-number"
        .parse::<tokio_postgres::Config>()
        .unwrap_err();
    let e =
        anyhow::Error::from(LocalDbFault::new("reading sync cursor", pg)).context("pull cycle 7");
    assert!(e.chain().any(|c| c.is::<tokio_postgres::Error>()), "{e:#}");
}

/// Build `join_layers`' input from string literals: `(rendered, is_postgres_error)`.
fn layers(xs: &[(&str, bool)]) -> Vec<(String, bool)> {
    xs.iter().map(|(s, pg)| (s.to_string(), *pg)).collect()
}

/// The `operator_chain` decision, pinned WITHOUT a database (#491).
///
/// `a_server_error_is_rendered_once_through_the_whole_chain` is the only other test of the
/// stop-at-postgres rule, and it is DB-gated. Under `CAIRN_ALLOW_DB_SKIP=1` it skips, so
/// deleting the stop used to leave every local test green. This test needs no server: the
/// rule is a fold over already-rendered layers, and the layers here are plain strings.
///
/// This is the node half of a pair. `cairn-sync`'s `the_twin_joins_layers_the_agreed_way`
/// asserts the same strings, so if the two renderers drift, one crate goes red. Change both
/// or neither.
#[test]
fn the_agreed_chain_shape_is_exactly_this() {
    // Context, a self-rendering wrapper, the postgres error it embeds, and then the
    // error's own `db error` subtree. The suffix rule drops the third layer, and the stop
    // keeps the fourth out.
    assert_eq!(
        join_layers(layers(&[
            ("pull cycle 7", false),
            ("reading sync cursor: boom [42501]", false),
            ("boom [42501]", true),
            ("db error", false),
        ])),
        "pull cycle 7: reading sync cursor: boom [42501]"
    );
    // A postgres layer the suffix rule does NOT drop still stops the walk.
    assert_eq!(
        join_layers(layers(&[
            ("pull cycle 7", false),
            ("boom [42501]", true),
            ("ERROR: boom", false),
        ])),
        "pull cycle 7: boom [42501]"
    );
    // An empty layer is skipped. An empty postgres layer is skipped and still stops the walk.
    assert_eq!(
        join_layers(layers(&[("a", false), ("", false), ("b", false)])),
        "a: b"
    );
    assert_eq!(
        join_layers(layers(&[("a", false), ("", true), ("b", false)])),
        "a"
    );
    // The hop limit is part of the agreed shape, and a cut-off chain says so.
    let nine: Vec<(String, bool)> = (1..=9).map(|i| (format!("l{i}"), false)).collect();
    assert_eq!(
        join_layers(nine),
        "l1: l2: l3: l4: l5: l6: l7: l8: [more than 8 layers; the rest not shown]"
    );
    let eight: Vec<(String, bool)> = (1..=8).map(|i| (format!("l{i}"), false)).collect();
    assert_eq!(join_layers(eight), "l1: l2: l3: l4: l5: l6: l7: l8");
}

// --- #487: the CLI's last words, printed by `main` when a command fails ---

/// The issue's own shape: a `LocalDbFault` straight out of `run`. `anyhow`'s `{e:?}` printed
/// the cause again under `Caused by:`, below a top line that already said it. The CLI's text
/// says it once, and has no `Caused by:` section when nothing below the top adds anything.
#[test]
fn a_local_db_fault_ends_the_cli_saying_its_cause_once() {
    let e = anyhow::Error::from(LocalDbFault::new(
        "taking the auto-apply advisory lock",
        a_real_pg_error(),
    ));
    assert!(
        format!("{e:?}").contains("Caused by:"),
        "the premise: anyhow's Debug repeats the cause below the top line: {e:?}"
    );

    let text = termination_text(&e);
    assert!(
        text.starts_with("taking the auto-apply advisory lock: ")
            && occurrences(&text, "invalid value for option `port`") == 1
            && !text.contains("Caused by:"),
        "the operation leads, the cause is said once, and nothing is left to cause: {text}"
    );
}

/// A caller's `.context()` over the fault is a real second layer, so it stays, as anyhow lays
/// it out: the outermost message on top, the fault under `Caused by:` — still said once.
#[test]
fn a_context_layer_over_a_local_db_fault_is_its_cause() {
    let e = anyhow::Error::from(LocalDbFault::new("reading the worklist", a_real_pg_error()))
        .context("auto-apply");
    let text = termination_text(&e);
    assert!(
        text.starts_with("auto-apply\n\nCaused by:\n    reading the worklist: ")
            && occurrences(&text, "invalid value for option `port`") == 1,
        "{text}"
    );
}

/// Two or more causes are numbered, as anyhow numbers them.
#[test]
fn several_causes_are_numbered() {
    let e = anyhow::anyhow!("the bottom")
        .context("the middle")
        .context("the top");
    assert_eq!(
        termination_text(&e),
        "the top\n\nCaused by:\n    0: the middle\n    1: the bottom"
    );
}

/// A terminal is not a one-line log. CLI errors are written with paragraph breaks on purpose
/// (`restore`'s "EVERY EVENT APPLIED BEFORE THIS ONE …"), and `operator_chain`'s flattening
/// would run them together, so the CLI text keeps them.
#[test]
fn the_cli_text_keeps_a_messages_own_line_breaks() {
    let e = anyhow::anyhow!("the restore stopped\n\nEVERY EVENT APPLIED BEFORE THIS ONE IS KEPT");
    assert_eq!(
        termination_text(&e),
        "the restore stopped\n\nEVERY EVENT APPLIED BEFORE THIS ONE IS KEPT"
    );
}

/// The composed shape is a contract shared with `cairn-sync` (see the module doc).
/// This is the node half of the pair; `cairn-sync`'s `the_twin_composes_the_agreed_shape`
/// asserts the identical string, so drift between the two goes red instead of being
/// caught by a reviewer's eye.
#[test]
fn the_agreed_shape_is_exactly_this() {
    assert_eq!(
        compose_db_diagnosis("permission denied for table event_log", "42501", None, None),
        "permission denied for table event_log [42501]"
    );
    assert_eq!(
        compose_db_diagnosis("could not obtain lock", "55P03", Some("why"), Some("how")),
        "could not obtain lock [55P03] \u{2014} why \u{2014} HINT: how"
    );
}
