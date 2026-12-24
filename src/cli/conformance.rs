use crate::cli::terminal_output::{errln, outln};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::diagnostics::{Diagnostic, DiagnosticSeverity};

use super::diagnostics::{report_diagnostics, report_unlocated_diagnostic};
use super::reporting::{ExplainHint, TerminalSink};
use crate::project::check::{
    Finding, implied_release_findings, package_release_findings, package_source_findings,
    source_limit_findings,
};

pub(super) use crate::project::check::ConformanceMode;

/// Reports the source-limit findings of one file on the terminal; true when
/// there are none.
pub(super) fn validate_source_limits(
    hint: &ExplainHint,
    path: &Path,
    source: &str,
    mode: ConformanceMode,
    configuration: &crate::configuration::CompilerConfiguration,
) -> bool {
    report_on_terminal(hint, source_limit_findings(path, source, mode, configuration))
}

fn report_on_terminal(hint: &ExplainHint, findings: Vec<Finding>) -> bool {
    let valid = findings.is_empty();
    TerminalSink::new(hint).report_all(&findings);
    valid
}

/// Reports the findings of [`package_source_findings`] on the terminal; true
/// when there are none.
pub(super) fn validate_package_sources(
    hint: &ExplainHint,
    session: &crate::session::CompilationSession,
    entry: Option<&Path>,
    configuration: &crate::configuration::CompilerConfiguration,
    mode: ConformanceMode,
) -> bool {
    report_on_terminal(hint, package_source_findings(session, entry, configuration, mode))
}

/// Reports what the conformance mode finds in the sources of a build on the terminal: the
/// findings of [`validate_package_sources`] and, when there are none, those of
/// [`implied_release_findings`] (REQ-OWN-0117). True when there are none.
pub(super) fn validate_build_sources(
    hint: &ExplainHint,
    session: &crate::session::CompilationSession,
    analyzed: &crate::modules::AnalyzedPlan,
    entry: &Path,
    configuration: &crate::configuration::CompilerConfiguration,
    mode: ConformanceMode,
) -> bool {
    validate_package_sources(hint, session, Some(entry), configuration, mode) && {
        let findings =
            implied_release_findings(session, analyzed, Some(entry), configuration, mode);
        report_on_terminal(hint, findings)
    }
}

/// Reports the conditionals in their short form of the package on the terminal, for a command
/// that builds no program of the package: the findings of [`package_release_findings`]
/// (REQ-OWN-0117). True when there are none.
pub(super) fn validate_package_releases(
    hint: &ExplainHint,
    session: &crate::session::CompilationSession,
    configuration: &crate::configuration::CompilerConfiguration,
    mode: ConformanceMode,
) -> bool {
    report_on_terminal(hint, package_release_findings(session, configuration, mode))
}

pub(super) fn conformance_command(arguments: impl Iterator<Item = String>) -> i32 {
    let mode = match parse_conformance_mode(arguments) {
        Ok(mode) => mode,
        Err(error) => {
            errln!("error: {error}");
            return 2;
        }
    };
    let paths = match conformance_paths() {
        Ok(paths) => paths,
        Err(error) => {
            errln!("error: {error}");
            return 1;
        }
    };
    if mode.is_strict() {
        let root = match env::current_dir() {
            Ok(root) => root,
            Err(error) => {
                errln!("error: cannot determine repository root: {error}");
                return 1;
            }
        };
        if let Err(error) = crate::conformance::validate_repository_source_exceptions(&root) {
            errln!("error: {error}");
            return 1;
        }
    }
    let configuration = match crate::configuration::CompilerConfiguration::from_current_manifest_with_lockfile_policy(
        &super::load_policy::ignore(),
    ) {
        Ok(configuration) => configuration,
        Err(error) => {
            errln!("{}", error.report());
            return 1;
        }
    };
    let enforce_limits =
        configuration.source_limit_mode() == crate::configuration::SourceLimitMode::Enabled;
    let scan = scan_conformance_paths(&ExplainHint::default(), &paths, enforce_limits, mode);
    let (diagnostics_count, approvals_count, error_count) = match scan {
        Ok(counts) => counts,
        Err(error) => {
            errln!("error: {error}");
            return 1;
        }
    };
    outln!(
        "conformance: scanned {} source files; {} diagnostics; {} accepted limitless scopes{}",
        paths.len(),
        diagnostics_count,
        approvals_count,
        if mode.is_strict() { " (strict)" } else { "" }
    );
    i32::from(error_count != 0)
}

fn conformance_paths() -> Result<Vec<PathBuf>, String> {
    let root =
        env::current_dir().map_err(|error| format!("cannot determine repository root: {error}"))?;
    let roots = source_roots(&root);
    let root_refs = roots.iter().map(PathBuf::as_path).collect::<Vec<_>>();
    crate::conformance::source_paths(&root_refs)
        .map_err(|error| format!("cannot scan source roots: {error}"))
}

/// Reports the findings of every source file and returns the number of
/// findings, of accepted limitless scopes and of findings that are errors. A
/// finding keeps its own severity outside strict mode, so a warning does not
/// fail the run but an error does; in strict mode every finding is an error
/// (ADR-0041).
fn scan_conformance_paths(
    hint: &ExplainHint,
    paths: &[PathBuf],
    enforce_limits: bool,
    mode: ConformanceMode,
) -> Result<(usize, usize, usize), String> {
    let mut diagnostics_count = 0;
    let mut approvals_count = 0;
    let mut error_count = 0;
    for path in paths {
        let source = fs::read_to_string(path)
            .map_err(|error| format!("cannot read `{}`: {error}", path.display()))?;
        let report = crate::conformance::inspect_source_report_with_enforcement(
            path,
            &source,
            enforce_limits,
        );
        diagnostics_count += report.diagnostics.len();
        approvals_count += report.approvals.len();
        if !report.diagnostics.is_empty() {
            let diagnostics = if mode.is_strict() {
                report.diagnostics.into_iter().map(Diagnostic::promoted_to_error).collect()
            } else {
                report.diagnostics
            };
            error_count += diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.severity() == DiagnosticSeverity::Error)
                .count();
            report_diagnostics(hint, path, &source, diagnostics);
        }
    }
    let root =
        env::current_dir().map_err(|error| format!("cannot determine repository root: {error}"))?;
    for diagnostic in crate::conformance::fixture_tree_diagnostics(&root)
        .map_err(|error| format!("cannot scan Actus fixture tree: {error}"))?
    {
        diagnostics_count += 1;
        error_count += usize::from(diagnostic.severity() == DiagnosticSeverity::Error);
        report_unlocated_diagnostic(hint, &diagnostic);
    }
    Ok((diagnostics_count, approvals_count, error_count))
}

fn parse_conformance_mode(
    arguments: impl Iterator<Item = String>,
) -> Result<ConformanceMode, String> {
    let mut mode = ConformanceMode::Standard;
    for argument in arguments {
        match parse_strict_option(&argument, &mut mode) {
            Ok(true) => continue,
            Ok(false) => {
                return Err(super::input::argument_error("conformance", &argument));
            }
            Err(error) => return Err(error),
        }
    }
    Ok(mode)
}

fn source_roots(root: &Path) -> Vec<PathBuf> {
    ["src", "library/std/src", "library/std/tests", "tests"]
        .iter()
        .map(|path| root.join(path))
        .collect()
}

pub(super) fn parse_strict_option(
    argument: &str,
    mode: &mut ConformanceMode,
) -> Result<bool, String> {
    if argument != "--strict" {
        return Ok(false);
    }
    if mode.is_strict() {
        return Err("duplicate `--strict` option".to_owned());
    }
    *mode = ConformanceMode::Strict;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::{ConformanceMode, parse_strict_option};

    #[test]
    fn strict_option_is_explicit_and_non_repeatable() {
        let mut mode = ConformanceMode::Standard;
        assert!(parse_strict_option("--strict", &mut mode).expect("strict option should parse"));
        assert!(mode.is_strict());
        assert_eq!(
            parse_strict_option("--strict", &mut mode),
            Err("duplicate `--strict` option".to_owned())
        );
    }

    #[test]
    fn unrelated_arguments_are_left_to_command_parsers() {
        let mut mode = ConformanceMode::Standard;
        assert!(!parse_strict_option("--release", &mut mode).expect("unrelated option"));
        assert_eq!(mode, ConformanceMode::Standard);
    }
}
