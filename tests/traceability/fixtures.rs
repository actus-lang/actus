//! In-memory inputs for the checker's fixture tests.

use crate::checks::{Analysis, Inputs, analyze};
use crate::records::SourceText;
use crate::untested_list::UNTESTED_LIST_PATH;

/// The path of the fixture ADR.
pub const ADR_PATH: &str = "docs/decisions/ADR-0900-fixture.md";
/// The path of the fixture Rust file.
pub const RUST_PATH: &str = "tests/fixture.rs";
/// The path of the fixture Actus file.
pub const ACTUS_PATH: &str = "library/std/tests/fixture.act";

/// Builds inputs from one ADR, one Rust file, one Actus file, the list of
/// rules without a test and a package version.
pub fn inputs(adr: &str, rust: &str, actus: &str, list: Option<&str>, version: &str) -> Inputs {
    let source =
        |path: &str, text: &str| SourceText { path: path.to_owned(), text: text.to_owned() };
    Inputs {
        adrs: vec![source(ADR_PATH, adr)],
        rust_files: vec![source(RUST_PATH, rust)],
        actus_files: vec![source(ACTUS_PATH, actus)],
        untested_list: list.map(|text| source(UNTESTED_LIST_PATH, text)),
        package_version: version.to_owned(),
    }
}

/// A Rust file with a test that cites `REQ-OWN-0001`.
pub const COVERING_TEST: &str = "/// REQ-OWN-0001\n#[test]\nfn covers_the_rule() {}\n";

/// An ADR with one rule, `REQ-OWN-0001`.
pub const ONE_RULE: &str = "# ADR\n\n[REQ-OWN-0001] A rule.\n";

/// Analyzes a world where the rule is covered by a test and the list is
/// empty, with `adr`, `rust`, `actus` and `list` replaced as given.
pub fn analysis(adr: &str, rust: &str, actus: &str, list: Option<&str>, version: &str) -> Analysis {
    analyze(&inputs(adr, rust, actus, list, version))
}

/// Analyzes the clean world: one rule, one covering test, an empty list.
pub fn clean_analysis() -> Analysis {
    analysis(ONE_RULE, COVERING_TEST, "", Some("No entries.\n"), "0.2.1")
}

/// Whether some violation is at `path:line` and its message has `fragment`.
pub fn has_violation(analysis: &Analysis, path: &str, line: usize, fragment: &str) -> bool {
    analysis.violations.iter().any(|violation| {
        violation.path == path && violation.line == line && violation.message.contains(fragment)
    })
}
