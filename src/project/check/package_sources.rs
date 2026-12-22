use std::path::{Path, PathBuf};

use crate::configuration::CompilerConfiguration;
use crate::diagnostics::Diagnostic;
use crate::session::{CompilationSession, list_source_directory, overlay_key, read_source_file};

use super::conformance_mode::ConformanceMode;
use super::finding::Finding;
use super::source_findings::{file_findings, frontend_findings, mapped_findings};

/// The source-limit findings of one file: none outside strict mode. Strict mode
/// fails the run on every finding, so every finding is an error (ADR-0041:
/// every warning is an error).
pub(crate) fn source_limit_findings(
    path: &Path,
    source: &str,
    mode: ConformanceMode,
    configuration: &CompilerConfiguration,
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

/// Every production `.act` file under the package source root, in lexical
/// order: `tests` directories and the `fixtures` and `snapshots` data
/// directories are not production source. This is the one set that strict
/// source limits and strict documentation are checked on, whatever the command
/// and whether or not a file is imported by anything.
pub(crate) fn production_source_files(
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
/// is checked. Every file is parsed through `session`, so a file the plan
/// already parsed is not parsed again; a file that does not lex or parse is
/// reported with the frontend findings `check` gives for the entry, never
/// skipped.
pub(crate) fn package_source_findings(
    session: &CompilationSession,
    entry: Option<&Path>,
    configuration: &CompilerConfiguration,
    mode: ConformanceMode,
) -> Vec<Finding> {
    if !mode.is_strict() {
        return Vec::new();
    }
    let mut files = std::collections::BTreeMap::new();
    for path in production_source_files(Some(session), configuration.source_root())
        .into_iter()
        .chain(entry.map(Path::to_path_buf))
    {
        let identity = overlay_key(&path);
        files.entry(identity).or_insert(path);
    }
    let mut findings = Vec::new();
    for path in files.into_values() {
        if let Ok(source) = read_source_file(Some(session), &path) {
            findings.extend(source_limit_findings(&path, &source, mode, configuration));
            findings.extend(documentation_findings(session, &path, &source, mode));
        }
    }
    findings
}

/// The documentation findings of one source file, as errors, or the frontend
/// findings of the file when it does not lex or parse.
fn documentation_findings(
    session: &CompilationSession,
    path: &Path,
    source: &str,
    mode: ConformanceMode,
) -> Vec<Finding> {
    if !mode.is_strict() {
        return Vec::new();
    }
    let program = match session.parse(path, source).program() {
        Ok(program) => program,
        Err(error) => return frontend_findings(session.source_map(), path, source, &error),
    };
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
    // The program's spans are offsets of the session's source map, so the
    // findings are localized to the file through it.
    mapped_findings(session.source_map(), path, source, diagnostics)
}
