use crate::cli::terminal_output::{errln, outln};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::diagnostics::{Diagnostic, DiagnosticSeverity};

use super::diagnostics::{file_findings, report_diagnostics, report_unlocated_diagnostic};
use super::reporting::{Finding, FindingSink, TerminalSink};
use crate::session::{CompilationSession, list_source_directory, overlay_key, read_source_file};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ConformanceMode {
    Standard,
    Strict,
}

/// The source-limit findings of one file: none outside strict mode. Strict mode
/// fails the run on every finding, so every finding is an error (ADR-0041:
/// every warning is an error).
pub(super) fn source_limit_findings(
    path: &Path,
    source: &str,
    mode: ConformanceMode,
    configuration: &crate::configuration::CompilerConfiguration,
) -> Vec<Finding> {
    if !mode.is_strict() {
        return Vec::new();
    }
    let diagnostics = crate::conformance::inspect_source_with_enforcement(
        path,
        source,
        configuration.source_limit_mode() == crate::configuration::SourceLimitMode::Enabled,
    );
    file_findings(
        path,
        source,
        diagnostics.into_iter().map(Diagnostic::promoted_to_error).collect(),
    )
}

/// Reports the source-limit findings of one file on the terminal; true when
/// there are none.
pub(super) fn validate_source_limits(
    path: &Path,
    source: &str,
    mode: ConformanceMode,
    configuration: &crate::configuration::CompilerConfiguration,
) -> bool {
    report_on_terminal(source_limit_findings(path, source, mode, configuration))
}

fn report_on_terminal(findings: Vec<Finding>) -> bool {
    let valid = findings.is_empty();
    TerminalSink.report_all(findings);
    valid
}

/// Every production `.act` file under the package source root, in lexical
/// order: `tests` directories and the `fixtures` and `snapshots` data
/// directories are not production source. This is the one set that strict
/// source limits and strict documentation are checked on, whatever the command
/// and whether or not a file is imported by anything.
pub(super) fn production_source_files(
    session: Option<&CompilationSession>,
    source_root: &Path,
) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut pending = vec![source_root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = list_source_directory(session, &directory) else { continue };
        for path in entries {
            let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
            if path.is_dir() {
                if !matches!(name, "tests" | "fixtures" | "snapshots") {
                    pending.push(path);
                }
            } else if path.extension().is_some_and(|extension| extension == "act") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// Strict mode checks source limits and public and private-verb documentation
/// on every production file of the package (ADR-0041), plus the explicit entry
/// file when it lies outside that set. Each file is read and checked once and
/// every finding is returned, not only the first. Outside strict mode nothing
/// is checked. A file that does not lex or parse is reported by the frontend,
/// so its documentation is skipped here.
pub(super) fn package_source_findings(
    session: Option<&CompilationSession>,
    entry: Option<&Path>,
    configuration: &crate::configuration::CompilerConfiguration,
    mode: ConformanceMode,
) -> Vec<Finding> {
    if !mode.is_strict() {
        return Vec::new();
    }
    let mut files = std::collections::BTreeMap::new();
    for path in production_source_files(session, configuration.source_root())
        .into_iter()
        .chain(entry.map(Path::to_path_buf))
    {
        let identity = overlay_key(&path);
        files.entry(identity).or_insert(path);
    }
    let mut findings = Vec::new();
    for path in files.into_values() {
        if let Ok(source) = read_source_file(session, &path) {
            findings.extend(source_limit_findings(&path, &source, mode, configuration));
            findings.extend(documentation_findings(&path, &source, mode));
        }
    }
    findings
}

/// Reports the findings of [`package_source_findings`] on the terminal; true
/// when there are none.
pub(super) fn validate_package_sources(
    entry: Option<&Path>,
    configuration: &crate::configuration::CompilerConfiguration,
    mode: ConformanceMode,
) -> bool {
    report_on_terminal(package_source_findings(None, entry, configuration, mode))
}

/// The documentation findings of one source file, as errors.
fn documentation_findings(path: &Path, source: &str, mode: ConformanceMode) -> Vec<Finding> {
    if !mode.is_strict() {
        return Vec::new();
    }
    let (tokens, errors) = crate::lexer::scan(source);
    let Ok(program) = crate::parser::parse(tokens) else { return Vec::new() };
    if !errors.is_empty() {
        return Vec::new();
    }
    let diagnostics = crate::documentation::validate_public_documentation(&program)
        .into_iter()
        // Phase 56 goal 5 redesigns the content contract: the keyword checks
        // E1841 (missing contract part) and E1842 (short or restating summary)
        // are not reliable yet, so strict mode reports only E1840, E1844 and
        // E1845.
        .filter(|issue| {
            issue.code != crate::diagnostics::STRICT_DOCUMENTATION_SECTION
                && issue.code != crate::diagnostics::STRICT_DOCUMENTATION_RESTATEMENT
        })
        .map(|issue| {
            Diagnostic::error(
                issue.code,
                issue.span,
                format!("{}: {}", issue.declaration, issue.message),
            )
            .with_phase(crate::diagnostics::DiagnosticPhase::Conformance)
        })
        .collect::<Vec<_>>();
    file_findings(path, source, diagnostics)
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
        crate::configuration::MissingLockfile::Ignore,
    ) {
        Ok(configuration) => configuration,
        Err(error) => {
            errln!("{}", error.report());
            return 1;
        }
    };
    let enforce_limits =
        configuration.source_limit_mode() == crate::configuration::SourceLimitMode::Enabled;
    let scan = scan_conformance_paths(&paths, enforce_limits, mode);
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
            report_diagnostics(path, &source, diagnostics);
        }
    }
    let root =
        env::current_dir().map_err(|error| format!("cannot determine repository root: {error}"))?;
    for diagnostic in crate::conformance::fixture_tree_diagnostics(&root)
        .map_err(|error| format!("cannot scan Actus fixture tree: {error}"))?
    {
        diagnostics_count += 1;
        error_count += usize::from(diagnostic.severity() == DiagnosticSeverity::Error);
        report_unlocated_diagnostic(&diagnostic);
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

impl ConformanceMode {
    pub(super) const fn is_strict(self) -> bool {
        matches!(self, Self::Strict)
    }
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
