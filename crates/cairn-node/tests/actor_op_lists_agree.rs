//! The closed actor-event algebra (db/004) is spelled out by hand in more than one place, and
//! every complete spelling must agree. DB-free. (#1219, Ruling R3.)
//!
//! # Why
//!
//! Reattribution slice 3 added two ops, `grant-countersigner` and `withdraw-countersigner`
//! (db/092). The algebra is written out whole in the op CHECK and its shape CHECK (db/004),
//! in `cairn_actor_append`'s list (db/004), and in the restore door's list and its refusal
//! message (db/052). A list that misses a new op fails only when that op meets it: a restore of
//! a node whose registry holds a countersigner grant would refuse the whole backup, on the worst
//! day to find out. So every complete list is read here and compared with the op CHECK (the
//! algebra as the schema enforces it), which must itself carry the two new ops.
//!
//! # Finding every list
//!
//! A new list is found by the word `withdraw-assigner`: every file naming it (in `db/[0-9]*.sql`
//! with SQL comments removed, and in every shipped Rust source with `//` lines left out) is
//! pinned with its count and what each naming is ([`NAMINGS`]). A new naming fails here until
//! someone says whether it is a complete list (add it to [`LISTS`]) or a deliberate subset (say
//! why). The subsets are the supervision family's: those six ops are stamped on the node's HLC
//! and read by the supervision doors, and nothing else is.
//!
//! # Deliberate omissions
//!
//! A list that leaves ops out on purpose names them in `omits`, with the reason in `why`, and
//! is then held to exactly the algebra minus those ops.

#[path = "common/sources.rs"]
mod sources;
#[path = "common/sql_text.rs"]
mod sql_text;

use std::collections::BTreeSet;

/// The two ops slice 3 added: the algebra must carry them.
const NEW_OPS: [&str; 2] = ["grant-countersigner", "withdraw-countersigner"];

/// The word that finds the lists (an op every complete list and every supervision list names).
const MARKER: &str = "withdraw-assigner";

/// How a list's words are read out of its text.
#[derive(Clone, Copy)]
enum Words {
    /// The contents of every `'…'` or `"…"` literal: an `IN (…)` list, a shape `CASE`.
    Quoted,
    /// Every run of `[a-z-]`: a message spelling the ops as `a/b/c`.
    Bare,
}

/// One hand-kept list of ops: the text after the first `start` that follows the unique snippet
/// `after`, up to the next `end`.
struct List {
    file: &'static str,
    after: &'static str,
    start: &'static str,
    end: &'static str,
    words: Words,
    /// Ops left out on purpose (the list is then the algebra minus these).
    omits: &'static [&'static str],
    why: &'static str,
}

/// The op CHECK the schema enforces today (db/004's reattribution-slice-3 block): THE algebra.
const REFERENCE: List = List {
    file: "db/004_actors.sql",
    after: "LIKE '%grant-countersigner%'",
    start: "CHECK (op IN (",
    end: "))",
    words: Words::Quoted,
    omits: &[],
    why: "the op CHECK: the algebra as the schema enforces it",
};

const NO_COUNTERSIGNER: &[&str] = &["grant-countersigner", "withdraw-countersigner"];

/// Every other complete list.
const LISTS: &[List] = &[
    List {
        file: "db/004_actors.sql",
        after: "LIKE '%link-supervisor%'",
        start: "$shape$CASE",
        end: "END$shape$",
        words: Words::Quoted,
        omits: &[],
        why: "the shape CHECK (ELSE false refuses any op it does not name)",
    },
    List {
        file: "db/004_actors.sql",
        after: "conname = 'actor_event_op_shape') THEN",
        start: "$shape$CASE",
        end: "END$shape$",
        words: Words::Quoted,
        omits: NO_COUNTERSIGNER,
        why: "sign-in slice 3c-3a's shape CHECK: a frozen block (never edited), which the \
              countersigner block replaces on load",
    },
    List {
        file: "db/004_actors.sql",
        after: "LIKE '%link-supervisor%'",
        start: "CHECK (op IN (",
        end: "))",
        words: Words::Quoted,
        omits: NO_COUNTERSIGNER,
        why: "sign-in slice 3c-3a's op CHECK: a frozen block (never edited), which the \
              countersigner block replaces on load",
    },
    List {
        file: "db/004_actors.sql",
        after: "FUNCTION cairn_actor_append(p_actor_id",
        start: "p_op NOT IN",
        end: ") THEN",
        words: Words::Quoted,
        omits: &["enroll", "supersede", "revoke"],
        why: "enroll goes through enroll_actor, supersede and revoke through their own paths \
              (recall, the restore door), so cairn_actor_append refuses all three",
    },
    List {
        file: "db/052_restore_doors.sql",
        after: "FUNCTION restore_actor_registry(p_rows",
        start: "v_op NOT IN (",
        end: ") THEN",
        words: Words::Quoted,
        omits: &[],
        why: "the restore door replays every op a registry can hold",
    },
    List {
        file: "db/052_restore_doors.sql",
        after: "FUNCTION restore_actor_registry(p_rows",
        start: "not one of '",
        end: "(the '",
        words: Words::Bare,
        omits: &[],
        why: "the restore door's refusal names every op it accepts",
    },
];

/// Every file naming [`MARKER`], how many times, and what each naming is. Sorted by path.
const NAMINGS: &[(&str, usize, &str)] = &[
    ("cairn-gui/cairn-gui-tauri/src/supervision_panel_tests.rs", 1, "a test request carrying one supervision op"),
    ("crates/cairn-node/src/main.rs", 1, "`supervision-set --op`: the six supervision ops, the console's supervision act only"),
    ("crates/cairn-node/src/note/supervision.rs", 1, "family(): the six supervision ops cairn_supervision_record returns, never the algebra"),
    ("crates/cairn-node/src/supervision_admin.rs", 1, "SupervisionOp: the six supervision ops"),
    ("db/004_actors.sql", 6, "the current op CHECK and shape CHECK, the frozen 3c-3a op CHECK and shape CHECK, and cairn_actor_append's list (all in LISTS or REFERENCE); the HLC-stamped ops: the six supervision ops only (#1014: a countersigner grant is unstamped, like the enroller grant)"),
    ("db/052_restore_doors.sql", 3, "the restore door's list and its message (LISTS); v_superv: the six stamped supervision ops (#1125)"),
    ("db/072_supervision.sql", 7, "the supervision doors: the six supervision ops and their families, never the algebra"),
];

/// `file`'s text as the sweep reads it: SQL comments removed, or Rust `//` lines left out.
fn code_of(path: &std::path::Path) -> String {
    let text = sources::read_source(path);
    if path.extension().is_some_and(|e| e == "sql") {
        sql_text::without_sql_comments(&text)
    } else {
        text.lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// The words of `text`. **Pure.**
fn words(text: &str, how: Words) -> BTreeSet<String> {
    match how {
        Words::Bare => text
            .split(|c: char| !(c.is_ascii_lowercase() || c == '-'))
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect(),
        Words::Quoted => {
            let mut out = BTreeSet::new();
            let mut open: Option<(char, String)> = None;
            for c in text.chars() {
                match &mut open {
                    Some((q, w)) if c == *q => {
                        out.insert(std::mem::take(w));
                        open = None;
                    }
                    Some((_, w)) => w.push(c),
                    None if c == '\'' || c == '"' => open = Some((c, String::new())),
                    None => {}
                }
            }
            out
        }
    }
}

/// The text of `list` within `code`, or why it cannot be found. **Pure.**
fn slice<'a>(code: &'a str, list: &List) -> Result<&'a str, String> {
    let found = code.matches(list.after).count();
    if found != 1 {
        return Err(format!("{:?} occurs {found} times, not once", list.after));
    }
    let rest = &code[code.find(list.after).unwrap() + list.after.len()..];
    let rest = &rest[rest
        .find(list.start)
        .ok_or_else(|| format!("no {:?} after {:?}", list.start, list.after))?
        + list.start.len()..];
    let end = rest
        .find(list.end)
        .ok_or_else(|| format!("no {:?} after {:?}", list.end, list.start))?;
    Ok(&rest[..end])
}

/// The ops `list` names, read from the repository.
fn ops_of(list: &List) -> BTreeSet<String> {
    let code = code_of(&sources::repo_root().join(list.file));
    let text = slice(&code, list).unwrap_or_else(|e| panic!("{}: {e} ({})", list.file, list.why));
    words(text, list.words)
}

#[test]
fn the_algebra_carries_the_countersigner_ops() {
    let algebra = ops_of(&REFERENCE);
    for op in NEW_OPS.iter().chain(&["enroll", MARKER]) {
        assert!(
            algebra.contains(*op),
            "{}: {} does not carry {op}: {algebra:?}",
            REFERENCE.file,
            REFERENCE.why
        );
    }
}

#[test]
fn every_complete_op_list_agrees_with_the_algebra() {
    let algebra = ops_of(&REFERENCE);
    let mut wrong = Vec::new();
    for list in LISTS {
        for o in list.omits {
            assert!(algebra.contains(*o), "{}: omits {o}, not an op", list.file);
        }
        let want: BTreeSet<String> = algebra
            .iter()
            .filter(|o| !list.omits.contains(&o.as_str()))
            .cloned()
            .collect();
        let got = ops_of(list);
        if got != want {
            wrong.push(format!(
                "{} ({}): missing {:?}, extra {:?}",
                list.file,
                list.why,
                want.difference(&got).collect::<Vec<_>>(),
                got.difference(&want).collect::<Vec<_>>()
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "a hand-kept actor-op list disagrees with db/004's op CHECK (the algebra). Add the op, \
         or name it in that list's `omits` with the reason:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn every_list_naming_an_op_is_accounted_for() {
    let root = sources::repo_root();
    let mut got = Vec::new();
    let mut paths: Vec<std::path::PathBuf> = std::fs::read_dir(root.join("db"))
        .expect("db/ is readable")
        .map(|e| e.expect("a db/ entry").path())
        .filter(|p| {
            let n = p.file_name().unwrap().to_string_lossy();
            n.ends_with(".sql") && n.starts_with(|c: char| c.is_ascii_digit())
        })
        .collect();
    let rust: Vec<_> = sources::production_rust_files(&root).collect();
    assert!(rust.len() > 200, "the Rust sweep collapsed: {}", rust.len());
    paths.extend(rust);
    for p in paths {
        let n = code_of(&p).matches(MARKER).count();
        if n > 0 {
            let rel = p
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            got.push((rel, n));
        }
    }
    got.sort();
    let want: Vec<(String, usize)> = NAMINGS
        .iter()
        .map(|(f, n, _)| (f.to_string(), *n))
        .collect();
    assert!(
        got == want,
        "the places naming {MARKER} changed. A new one is either a COMPLETE list of the actor-event \
         algebra (add it to LISTS) or a deliberate subset (say which in NAMINGS); then update the \
         count. Measured:\n{}",
        got.iter()
            .map(|(f, n)| format!("(\"{f}\", {n}, …)"))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn the_readers_read_what_they_claim() {
    let set = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<BTreeSet<_>>();
    assert_eq!(
        words(
            "WHEN op IN ('enroll','rotate-key') THEN signing_key_id",
            Words::Quoted
        ),
        set(&["enroll", "rotate-key"])
    );
    assert_eq!(words("\"a-b\", \"c\"", Words::Quoted), set(&["a-b", "c"]));
    assert_eq!(
        words(
            "\n  'enroll/supersede/'\n  'grant-countersigner ",
            Words::Bare
        ),
        set(&["enroll", "supersede", "grant-countersigner"])
    );
    let l = List {
        file: "x",
        after: "B",
        start: "(",
        end: ")",
        words: Words::Quoted,
        omits: &[],
        why: "",
    };
    assert_eq!(slice("(a) B x (b) (c)", &l), Ok("b"));
    assert!(
        slice("B (a) B (b)", &l).is_err(),
        "a repeated anchor is refused"
    );
}
