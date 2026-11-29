//! The cross-file checks of ADR-0131 section 6, applied to scanned sources.

use std::collections::BTreeMap;

use crate::actus_citations::scan_actus;
use crate::adr_definitions::scan_adr;
use crate::identifiers::split_requirement;
use crate::records::{CodeCitation, Definition, Reference, SourceText, TestCitation, Violation};
use crate::rust_citations::scan_rust;
use crate::untested_list::{UNTESTED_LIST_PATH, UntestedEntry, scan_untested_list};

/// Everything the checker reads, as texts.
pub struct Inputs {
    /// Every `ADR-*.md` under `docs/decisions/`.
    pub adrs: Vec<SourceText>,
    /// Rust sources of `src/` and `tests/`, without the checker's own files.
    pub rust_files: Vec<SourceText>,
    /// Actus sources of `library/std/`.
    pub actus_files: Vec<SourceText>,
    /// The list of rules without a test, `None` when the file is missing.
    pub untested_list: Option<SourceText>,
    /// The version of the `actus` package, such as `0.2.1`.
    pub package_version: String,
}

/// What is known about one defined requirement.
#[derive(Debug)]
pub struct Requirement {
    /// The definition in an ADR.
    pub definition: Definition,
    /// Whether the requirement is on the list of rules without a test.
    pub untested: bool,
    /// Tests that cite it, skipped ones included.
    pub tests: Vec<TestCitation>,
    /// Code that cites it.
    pub code: Vec<CodeCitation>,
}

/// The result of one run of the checker.
#[derive(Debug, Default)]
pub struct Analysis {
    /// Defined requirements by identifier.
    pub requirements: BTreeMap<String, Requirement>,
    /// ADRs that define at least one requirement.
    pub adrs_with_requirements: usize,
    /// ADRs that define none.
    pub adrs_without_requirements: Vec<String>,
    /// Every problem found, sorted.
    pub violations: Vec<Violation>,
}

/// Runs all checks over `inputs`.
pub fn analyze(inputs: &Inputs) -> Analysis {
    let mut analysis = Analysis::default();
    let mut references = Vec::new();
    for adr in &inputs.adrs {
        let scan = scan_adr(&adr.path, &adr.text);
        if scan.definitions.is_empty() {
            analysis.adrs_without_requirements.push(adr.path.clone());
        } else {
            analysis.adrs_with_requirements += 1;
        }
        analysis.violations.extend(scan.violations);
        references.extend(scan.references);
        define(&mut analysis, scan.definitions);
    }
    check_numbering(&mut analysis);
    check_references(&mut analysis, &references);
    attach_citations(&mut analysis, inputs);
    check_untested_list(&mut analysis, inputs);
    check_coverage(&mut analysis);
    analysis.adrs_without_requirements.sort();
    analysis.violations.sort();
    analysis.violations.dedup();
    analysis
}

/// Adds definitions, reporting a second definition of an identifier.
fn define(analysis: &mut Analysis, definitions: Vec<Definition>) {
    for definition in definitions {
        if let Some(first) = analysis.requirements.get(&definition.identifier) {
            let message = format!(
                "`{}` is already defined at {}:{}",
                definition.identifier, first.definition.path, first.definition.line
            );
            analysis.violations.push(Violation::new(&definition.path, definition.line, message));
            continue;
        }
        let identifier = definition.identifier.clone();
        let requirement =
            Requirement { definition, untested: false, tests: Vec::new(), code: Vec::new() };
        analysis.requirements.insert(identifier, requirement);
    }
}

/// Check 2: the numbers of each area run from 0001 without a gap.
fn check_numbering(analysis: &mut Analysis) {
    let mut by_area: BTreeMap<&str, Vec<(u32, &Definition)>> = BTreeMap::new();
    for requirement in analysis.requirements.values() {
        let (area, number) = split_requirement(&requirement.definition.identifier);
        by_area.entry(area).or_default().push((number, &requirement.definition));
    }
    let mut found = Vec::new();
    for (area, mut numbers) in by_area {
        numbers.sort_by_key(|(number, _)| *number);
        let Some((highest, last)) = numbers.last().copied() else { continue };
        for missing in (1..=highest).filter(|n| numbers.iter().all(|(number, _)| number != n)) {
            let message = format!(
                "`REQ-{area}-{missing:04}` is missing: numbers of an area run from 0001 without a gap"
            );
            found.push(Violation::new(&last.path, last.line, message));
        }
    }
    analysis.violations.extend(found);
}

/// Check 3, ADR part: an ADR refers only to defined identifiers.
fn check_references(analysis: &mut Analysis, references: &[Reference]) {
    for reference in references {
        if !analysis.requirements.contains_key(&reference.identifier) {
            let message =
                format!("`{}` is referred to but not defined in any ADR", reference.identifier);
            analysis.violations.push(Violation::new(&reference.path, reference.line, message));
        }
    }
}

/// Scans the Rust and Actus files and attaches their citations to the
/// requirements; check 3 for tests and code, checks 1 and 6 for citations.
fn attach_citations(analysis: &mut Analysis, inputs: &Inputs) {
    let mut scans = Vec::new();
    for file in &inputs.rust_files {
        scans.push(scan_rust(&file.path, &file.text));
    }
    for file in &inputs.actus_files {
        scans.push(scan_actus(&file.path, &file.text));
    }
    for scan in scans {
        analysis.violations.extend(scan.violations);
        for test in scan.tests {
            let message = citation_problem(analysis, &test.identifier);
            match message {
                Some(message) => {
                    analysis.violations.push(Violation::new(&test.path, test.line, message))
                }
                None => analysis
                    .requirements
                    .get_mut(&test.identifier)
                    .into_iter()
                    .for_each(|r| r.tests.push(test.clone())),
            }
        }
        for code in scan.code {
            match citation_problem(analysis, &code.identifier) {
                Some(message) => {
                    analysis.violations.push(Violation::new(&code.path, code.line, message))
                }
                None => analysis
                    .requirements
                    .get_mut(&code.identifier)
                    .into_iter()
                    .for_each(|r| r.code.push(code.clone())),
            }
        }
    }
}

/// Why a citation of `identifier` is not allowed, when it is not.
fn citation_problem(analysis: &Analysis, identifier: &str) -> Option<String> {
    match analysis.requirements.get(identifier) {
        None => Some(format!("`{identifier}` is cited but not defined in any ADR")),
        Some(requirement) if requirement.definition.retired_by.is_some() => {
            Some(format!("`{identifier}` is retired and may not be cited"))
        }
        Some(_) => None,
    }
}

/// Checks 5 and 7: the list of rules without a test.
fn check_untested_list(analysis: &mut Analysis, inputs: &Inputs) {
    let Some(file) = &inputs.untested_list else {
        let message = format!("the list of rules without a test, {UNTESTED_LIST_PATH}, is missing");
        analysis.violations.push(Violation::new(UNTESTED_LIST_PATH, 1, message));
        return;
    };
    let (entries, violations) = scan_untested_list(&file.text);
    analysis.violations.extend(violations);
    let from_one = version_is_stable(&inputs.package_version);
    for entry in &entries {
        check_untested_entry(analysis, entry);
        if from_one {
            let message = format!(
                "`{}` is on the list, which must be empty from version 1.0.0",
                entry.identifier
            );
            analysis.violations.push(Violation::new(UNTESTED_LIST_PATH, entry.line, message));
        }
    }
}

/// Whether the package version is 1.0.0 or later.
fn version_is_stable(version: &str) -> bool {
    version
        .split('.')
        .next()
        .and_then(|major| major.parse::<u64>().ok())
        .is_some_and(|major| major >= 1)
}

/// Check 5 for one well-formed entry.
fn check_untested_entry(analysis: &mut Analysis, entry: &UntestedEntry) {
    let problem = match analysis.requirements.get_mut(&entry.identifier) {
        None => Some(format!("`{}` is on the list but not defined in any ADR", entry.identifier)),
        Some(requirement) if requirement.definition.retired_by.is_some() => {
            Some(format!("`{}` is retired and does not belong on the list", entry.identifier))
        }
        Some(requirement) if requirement.untested => {
            Some(format!("`{}` is listed twice", entry.identifier))
        }
        Some(requirement) if requirement.tests.iter().any(|test| !test.skipped) => {
            Some(format!("`{}` has a test and must leave the list", entry.identifier))
        }
        Some(requirement) => {
            requirement.untested = true;
            None
        }
    };
    if let Some(message) = problem {
        analysis.violations.push(Violation::new(UNTESTED_LIST_PATH, entry.line, message));
    }
}

/// Check 4: a defined, not retired requirement has a test that runs, or is
/// on the list.
fn check_coverage(analysis: &mut Analysis) {
    let mut found = Vec::new();
    for requirement in analysis.requirements.values() {
        let definition = &requirement.definition;
        let covered = requirement.tests.iter().any(|test| !test.skipped);
        if definition.retired_by.is_none() && !covered && !requirement.untested {
            let message = format!(
                "`{}` has no test that runs and is not on the list of rules without a test",
                definition.identifier
            );
            found.push(Violation::new(&definition.path, definition.line, message));
        }
    }
    analysis.violations.extend(found);
}
