//! Renders an analysis as the human report or as the JSON document of
//! ADR-0131 section 6.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::checks::Analysis;
use crate::records::{CodeCitation, TestCitation, Violation};

/// Whether the arguments ask for the JSON report: `--format json` or
/// `--format=json`, anywhere. Every other argument is ignored.
pub fn wants_json(arguments: &[String]) -> bool {
    arguments.iter().any(|argument| argument == "--format=json")
        || arguments.windows(2).any(|pair| pair[0] == "--format" && pair[1] == "json")
}

/// The human report: counts, then one `path:line: message` per problem.
pub fn human(analysis: &Analysis) -> String {
    let defined = analysis.requirements.len();
    let retired =
        analysis.requirements.values().filter(|r| r.definition.retired_by.is_some()).count();
    let live = || analysis.requirements.values().filter(|r| r.definition.retired_by.is_none());
    let covered = live().filter(|r| r.tests.iter().any(|test| !test.skipped)).count();
    let untested = live().filter(|r| r.untested).count();
    let without_code = live().filter(|r| r.code.is_empty()).count();
    let mut text = format!(
        "traceability: ADRs with identifiers: {}, without: {}\n\
         identifiers defined: {defined}, retired: {retired}, covered by a test: {covered}, \
         on the list without a test: {untested}, without a code citation: {without_code}\n\
         problems: {}\n",
        analysis.adrs_with_requirements,
        analysis.adrs_without_requirements.len(),
        analysis.violations.len(),
    );
    for violation in &analysis.violations {
        text.push_str(&format!("{}:{}: {}\n", violation.path, violation.line, violation.message));
    }
    text
}

/// One requirement in the JSON document.
#[derive(Serialize)]
struct RequirementEntry {
    adr: String,
    line: usize,
    retired_by: Option<String>,
    untested: bool,
    tests: Vec<TestCitation>,
    code: Vec<CodeCitation>,
}

/// The JSON document.
#[derive(Serialize)]
struct Document {
    schema_version: u32,
    requirements: BTreeMap<String, RequirementEntry>,
    adrs_without_requirements: Vec<String>,
    violations: Vec<Violation>,
}

/// The JSON report, pretty-printed; keys and lists are sorted.
pub fn json(analysis: &Analysis) -> String {
    let requirements = analysis
        .requirements
        .iter()
        .map(|(identifier, requirement)| {
            let mut tests = requirement.tests.clone();
            let mut code = requirement.code.clone();
            tests.sort();
            code.sort();
            let entry = RequirementEntry {
                adr: requirement.definition.path.clone(),
                line: requirement.definition.line,
                retired_by: requirement.definition.retired_by.clone(),
                untested: requirement.untested,
                tests,
                code,
            };
            (identifier.clone(), entry)
        })
        .collect();
    let document = Document {
        schema_version: 1,
        requirements,
        adrs_without_requirements: analysis.adrs_without_requirements.clone(),
        violations: analysis.violations.clone(),
    };
    serde_json::to_string_pretty(&document).unwrap_or_default()
}
