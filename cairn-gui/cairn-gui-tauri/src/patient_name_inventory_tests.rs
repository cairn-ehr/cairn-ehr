//! Every place the window reads a `display_name` is accounted for (ADR-0115 decision 7).
//!
//! # What rests on this
//!
//! A synthetic (training) patient must be impossible to mistake for a real person wherever the
//! patient is shown. The window meets that with a band over the open chart and a mark in the
//! name on every row: `[SYNTHETIC] ` or `[unregistered here] `, put there by
//! `cairn_node::patient::candidate_text::name_with_kind`.
//!
//! That holds only for the rows that exist today. The next list someone adds will read
//! `candidate.display_name`, draw it, and show a training patient as a person, with every
//! existing test green. This test is what turns that into a red build: it counts the reads of
//! `.display_name` in each of the window's source files and compares them with the inventory
//! below, where each file states WHY its reads are safe.
//!
//! # If this test fails
//!
//! You added, moved or removed a read of `.display_name`. Decide which of these it is, then
//! update the file's row:
//!
//! - a PATIENT's name going to the screen: build it with `name_with_kind` (or from a
//!   `CandidateView`, which already is), and say so in the row;
//! - a patient's name that is not shown, or is shown under the chart's band: say which;
//! - not a patient at all (a staff member, a drug): say that.
//!
//! Do not raise a count without reading the new line. The count is the only thing here that
//! notices it.
//!
//! Source-level, no database. It is a count and not a parse: `display_name` is also the field
//! name of staff and drug types, which is why every file is listed with its reason.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// `(file under src/, reads of ".display_name", why they are safe)`.
const INVENTORY: &[(&str, usize, &str)] = &[
    (
        "funnel/view.rs",
        2,
        "candidate_view marks the name with name_with_kind; header_from_candidate is the open \
         chart's heading, which stands under the band (ChartHeaderView.band)",
    ),
    (
        "person_menu_view.rs",
        1,
        "row_view marks the name with name_with_kind",
    ),
    (
        "link/same_person.rs",
        1,
        "compare_impl's fixture column takes the name a list already showed, with that \
         candidate's kind; view::heading marks it with name_with_kind",
    ),
    (
        "worklist/mod.rs",
        1,
        "fixture_pair builds a Candidate for --mock; it is drawn through candidate_view",
    ),
    (
        "reattribution/destinations.rs",
        1,
        "read_rows builds a Candidate from a fixture for --mock; it is drawn through \
         candidate_view",
    ),
    (
        "reattribution/after_move.rs",
        2,
        "a medication line's name, not a patient's",
    ),
    ("whos_here.rs", 2, "staff members, not patients"),
    ("enrol.rs", 4, "staff members, not patients"),
    ("rekey.rs", 2, "staff members, not patients"),
    ("superuser_panel.rs", 3, "staff members, not patients"),
    ("supervision_panel.rs", 2, "staff members, not patients"),
    ("med_list_versions.rs", 1, "a drug's name, not a patient's"),
    ("allergy_check.rs", 1, "a drug's name, not a patient's"),
];

/// Every non-test `.rs` file under `dir`, as a path relative to `root` with `/` separators.
fn sources(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    for entry in std::fs::read_dir(dir).expect("the source tree is readable") {
        let path = entry.expect("a directory entry").path();
        if path.is_dir() {
            sources(root, &path, out);
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        // A test file reads names to assert on them; it draws nothing.
        let is_test = name.ends_with("_tests.rs") || name == "tests.rs";
        if name.ends_with(".rs") && !is_test {
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            out.push((relative, path));
        }
    }
}

/// How many times `text` reads a field or calls a method named `display_name`. **Pure.**
///
/// `.display_name` followed by anything but an identifier character, so `.display_name_x` is
/// not counted and `.display_name()`, `.display_name,` and `.display_name.clone()` are. A
/// struct-literal `display_name: value` has no leading dot and is not a read.
fn reads_of_display_name(text: &str) -> usize {
    const NEEDLE: &str = ".display_name";
    text.match_indices(NEEDLE)
        .filter(|(at, _)| {
            text[at + NEEDLE.len()..]
                .chars()
                .next()
                .is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
        })
        .count()
}

#[test]
fn every_read_of_a_display_name_in_the_window_is_accounted_for() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root, &root, &mut files);

    let found: BTreeMap<String, usize> = files
        .iter()
        .map(|(relative, path)| {
            let text = std::fs::read_to_string(path).expect("a source file is readable");
            (relative.clone(), reads_of_display_name(&text))
        })
        .filter(|(_, n)| *n > 0)
        .collect();
    let listed: BTreeMap<String, usize> = INVENTORY
        .iter()
        .map(|(file, n, _)| (file.to_string(), *n))
        .collect();

    assert_eq!(
        found, listed,
        "the window's reads of `.display_name` changed. A patient's name that reaches the \
         screen must carry the chart's kind (ADR-0115): see this file's header, then update \
         INVENTORY with the reason"
    );
    for (file, _, why) in INVENTORY {
        assert!(!why.trim().is_empty(), "{file} states no reason");
    }
}

/// The counter, checked against known strings: a counter that finds nothing would pass the
/// comparison above against an empty inventory.
#[test]
fn the_counter_counts_reads_and_only_reads() {
    assert_eq!(reads_of_display_name("c.display_name.clone()"), 1);
    assert_eq!(reads_of_display_name("r.display_name()"), 1);
    assert_eq!(reads_of_display_name("a.display_name, b.display_name"), 2);
    assert_eq!(reads_of_display_name("Candidate { display_name: x }"), 0);
    assert_eq!(reads_of_display_name("c.display_name_for(id)"), 0);
}
