use std::fs;
use std::path::{Path, PathBuf};

use crate::ast::Program;
use crate::configuration::CompilerConfiguration;
use crate::diagnostics::{
    Diagnostic, DiagnosticSeverity, lex_diagnostic, module_diagnostic, parse_diagnostic,
    parse_error_fixes, render_diagnostic, semantic_diagnostic, semantic_error_fixes,
    sort_diagnostics,
};
use crate::lexer::{SourceSpan, TokenKind, scan};
use crate::modules::{ModuleError, ModuleResolver};
use crate::parser::{ParseError, ParseErrorKind, parse};
use crate::semantic::{SemanticError, analyze, filter_program_for_target_checked};
use crate::target::TargetSpec;

use super::position::{LineIndex, LspRange};
use super::protocol::{LspDiagnostic, LspLocation, LspRelatedInformation};
use super::uri::{file_uri_to_path, path_to_file_uri};

const MAX_DIAGNOSTICS: usize = 512;

/// Analyzes one document and converts the shared diagnostic model to LSP values.
///
/// `uri` identifies the document, `source` is the current document text, and
/// `overlays` supplies unsaved sibling modules for package-aware analysis.
/// The returned diagnostics preserve code, severity, and source range while
/// rendering the human-readable message through the shared text renderer.
pub fn analyze_document(
    uri: &str,
    source: &str,
    overlays: &std::collections::HashMap<PathBuf, String>,
) -> Vec<LspDiagnostic> {
    let target = TargetSpec::host().expect("host target must be supported");
    analyze_document_for_target(uri, source, overlays, &target)
}

pub fn analyze_document_for_target(
    uri: &str,
    source: &str,
    overlays: &std::collections::HashMap<PathBuf, String>,
    target: &TargetSpec,
) -> Vec<LspDiagnostic> {
    let index = LineIndex::new(source);
    document_diagnostics(uri, source, overlays, target)
        .iter()
        .map(|diagnostic| to_lsp_diagnostic(source, &index, diagnostic))
        .collect()
}

/// The diagnostics of one document in the shared model, each with the fixes
/// `actus check` offers for it (ADR-0127).
///
/// The fixes are computed by the same pure functions as the command line, from
/// the document text given here, so unsaved edits are what the fixes see. A
/// code action recomputes them from the current text instead of reading a
/// cache that an edit could leave stale. The result is bounded like the
/// published list, so a code action sees the diagnostics the editor shows.
pub(super) fn document_diagnostics(
    uri: &str,
    source: &str,
    overlays: &std::collections::HashMap<PathBuf, String>,
    target: &TargetSpec,
) -> Vec<Diagnostic> {
    let mut diagnostics = collect_diagnostics(uri, source, overlays, target);
    diagnostics.truncate(MAX_DIAGNOSTICS);
    diagnostics
}

fn collect_diagnostics(
    uri: &str,
    source: &str,
    overlays: &std::collections::HashMap<PathBuf, String>,
    target: &TargetSpec,
) -> Vec<Diagnostic> {
    let (tokens, lex_errors) = scan(source);
    if !lex_errors.is_empty() {
        let mut diagnostics: Vec<Diagnostic> = lex_errors.iter().map(lex_diagnostic).collect();
        sort_diagnostics(&mut diagnostics);
        return diagnostics;
    }
    let program = match parse(tokens) {
        Ok(program) => program,
        Err(error) => {
            return vec![recovered_parse_diagnostic(source, &error)];
        }
    };
    if let Some(result) = analyze_package_module(uri, &program, overlays, target) {
        let mut diagnostics = package_diagnostics(result, source, &program);
        if diagnostics.is_empty() {
            diagnostics.extend(stack_limit_target_diagnostic(uri, &program, target));
        }
        sort_diagnostics(&mut diagnostics);
        return diagnostics;
    }
    if let Some(result) = analyze_test_fixture(uri, &program, target) {
        let mut diagnostics = package_diagnostics(result, source, &program);
        sort_diagnostics(&mut diagnostics);
        return diagnostics;
    }
    let program = match filter_program_for_target_checked(&program, target) {
        Ok(program) => program,
        Err(error) => return vec![semantic_diagnostic(&error)],
    };
    if let Err(error) = analyze(&program) {
        return vec![semantic_diagnostic_with_fixes(&error, &[&program], source)];
    }
    stack_limit_target_diagnostic(uri, &program, target).into_iter().collect()
}

/// The `E1863` finding `actus check` reports when the document declares
/// `meta stack_limit` and the selected backend cannot prove it for `target`.
/// The backend comes from the configuration of the document's package.
fn stack_limit_target_diagnostic(
    uri: &str,
    program: &crate::ast::Program,
    target: &TargetSpec,
) -> Option<Diagnostic> {
    let path = file_uri_to_path(uri)?;
    let configuration = CompilerConfiguration::from_input_path_read_only(&path).ok()?;
    let backend = configuration.native_backend().backend().name();
    let targeted = filter_program_for_target_checked(program, target).ok()?;
    crate::semantic::validate_stack_limit_backend_target(&targeted, target, backend)
        .err()
        .map(|error| semantic_diagnostic(&error))
}

fn analyze_test_fixture(
    uri: &str,
    program: &crate::ast::Program,
    target: &TargetSpec,
) -> Option<Result<(), ModuleError>> {
    let path = file_uri_to_path(uri)?;
    let configuration = match CompilerConfiguration::from_input_path_read_only(&path) {
        Ok(configuration) => configuration,
        Err(_) => return None,
    };
    let syntax_fixture_roots = [
        configuration.project_root().join("tests/fixtures/formatter"),
        configuration.project_root().join("tests/fixtures/parser"),
    ];
    if syntax_fixture_roots.iter().any(|root| path.starts_with(root)) {
        return Some(Ok(()));
    }
    let tests_root = configuration.project_root().join("tests");
    if !path.starts_with(tests_root) {
        return None;
    }
    let resolver = ModuleResolver::with_dependencies_and_runtime(
        configuration.source_root(),
        configuration.dependency_roots(),
        configuration.runtime_source_root(),
        configuration.runtime_module_roots(),
    );
    Some(crate::modules::analyze_with_imports_for_target(program, &resolver, target).map(|_| ()))
}

fn analyze_package_module(
    uri: &str,
    program: &crate::ast::Program,
    overlays: &std::collections::HashMap<PathBuf, String>,
    target: &TargetSpec,
) -> Option<Result<(), ModuleError>> {
    let path = file_uri_to_path(uri)?;
    let configuration = match CompilerConfiguration::from_input_path_read_only(&path) {
        Ok(configuration) => configuration,
        Err(_) => return None,
    };
    let mut resolver = ModuleResolver::with_dependencies_and_runtime(
        configuration.source_root(),
        configuration.dependency_roots(),
        configuration.runtime_source_root(),
        configuration.runtime_module_roots(),
    );
    let module_root = module_root_for_file(&configuration, &path);
    // A file of a module's `tests` directory is analyzed as part of its module
    // together with the other files of that directory (ADR-0121).
    if let (Some(root), Some(directory)) = (module_root.as_deref(), path.parent())
        && directory.file_name().is_some_and(|name| name == "tests")
        && let Some(module) = directory.parent().and_then(|parent| parent.strip_prefix(root).ok())
        && !module.as_os_str().is_empty()
    {
        let files = fs::read_dir(directory)
            .into_iter()
            .flatten()
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|file| file.extension().is_some_and(|extension| extension == "act"))
            .collect();
        resolver = resolver.with_module_tests(&path_components(module).join("::"), files);
    }
    let result = match module_root.as_deref().and_then(|root| module_path_for_file(root, &path)) {
        Some(module_path) => crate::modules::analyze_module_with_overlays_for_target(
            &resolver,
            &module_path,
            overlays,
            target,
        ),
        None if path.parent() == Some(configuration.source_root()) => {
            crate::modules::analyze_with_imports_with_overlays_for_target(
                program, &resolver, overlays, target,
            )
        }
        None if is_project_entry_with_imports(&path, program, configuration.project_root()) => {
            crate::modules::analyze_with_imports_with_overlays_for_target(
                program, &resolver, overlays, target,
            )
        }
        None => return None,
    };
    Some(result.map(|_| ()))
}

fn module_root_for_file(configuration: &CompilerConfiguration, path: &Path) -> Option<PathBuf> {
    if path.starts_with(configuration.source_root()) {
        return Some(configuration.source_root().to_owned());
    }
    if let Some(root) = configuration.runtime_source_root()
        && path.starts_with(root)
    {
        return Some(root.to_owned());
    }
    configuration.dependency_roots().values().find(|root| path.starts_with(root)).cloned()
}

fn is_project_entry_with_imports(
    path: &Path,
    program: &crate::ast::Program,
    project_root: &Path,
) -> bool {
    path.starts_with(project_root)
        && !path.starts_with(project_root.join("tests"))
        && program
            .declarations
            .iter()
            .any(|declaration| matches!(declaration, crate::ast::TopLevelDecl::Import(_)))
}

/// The diagnostics of a package analysis. A semantic failure carries the fixes
/// computed from the document's own program: the fix producers check the
/// tokens under the error span, so a failure that belongs to another file of
/// the package gets no fix, and a declaration that lives in another file is
/// not found.
fn package_diagnostics(
    result: Result<(), ModuleError>,
    source: &str,
    program: &Program,
) -> Vec<Diagnostic> {
    match result {
        Ok(()) => Vec::new(),
        Err(ModuleError::Semantic(error)) => {
            vec![semantic_diagnostic_with_fixes(&error, &[program], source)]
        }
        Err(error) => vec![module_diagnostic(&error)],
    }
}

fn semantic_diagnostic_with_fixes(
    error: &SemanticError,
    programs: &[&Program],
    source: &str,
) -> Diagnostic {
    semantic_error_fixes(error, programs, source, 0)
        .into_iter()
        .fold(semantic_diagnostic(error), Diagnostic::with_fix)
}

fn clamp_span(span: crate::lexer::SourceSpan, source_length: usize) -> crate::lexer::SourceSpan {
    let start = span.start.min(source_length);
    let end = span.end.min(source_length).max(start);
    crate::lexer::SourceSpan::new(start, end)
}

fn module_path_for_file(source_root: &Path, file: &Path) -> Option<String> {
    file.strip_prefix(source_root).ok()?;
    let mut directory = file.parent()?;
    let mut module_path = None;
    while directory.starts_with(source_root) && directory != source_root {
        let name = directory.file_name()?.to_str()?;
        if directory.join(format!("{name}.act")).is_file() {
            let module = directory.strip_prefix(source_root).ok()?;
            module_path = Some(path_components(module).join("::"));
        }
        directory = directory.parent()?;
    }
    module_path
}

fn path_components(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|component| component.as_os_str().to_str().map(str::to_owned))
        .collect()
}

fn recovered_parse_diagnostic(source: &str, error: &ParseError) -> Diagnostic {
    let diagnostic = parse_error_fixes(error, source, 0)
        .into_iter()
        .fold(parse_diagnostic(error), Diagnostic::with_fix);
    if matches!(
        error.kind,
        ParseErrorKind::UnexpectedEndOfInput { .. }
            | ParseErrorKind::UnexpectedToken { found: TokenKind::Eof, .. }
    ) {
        diagnostic.with_span(SourceSpan::new(source.len(), source.len()))
    } else {
        diagnostic
    }
}

pub(super) fn to_lsp_diagnostic(
    source: &str,
    index: &LineIndex,
    diagnostic: &Diagnostic,
) -> LspDiagnostic {
    let span = clamp_span(diagnostic.span(), source.len());
    let start = index.position(source, span.start);
    let end = index.position(source, span.end.max(span.start));
    LspDiagnostic {
        range: LspRange { start, end },
        severity: lsp_severity(diagnostic.severity()),
        code: Some(diagnostic.code().to_owned()),
        source: Some("actus".to_owned()),
        message: render_diagnostic(source, diagnostic),
        related_information: diagnostic
            .related_locations()
            .iter()
            .map(|location| related_information(source, diagnostic, location))
            .collect(),
    }
}

fn related_information(
    source: &str,
    diagnostic: &Diagnostic,
    location: &crate::diagnostics::DiagnosticRelatedLocation,
) -> LspRelatedInformation {
    let related_source = location
        .source_path()
        .and_then(|path| fs::read_to_string(path).ok())
        .unwrap_or_else(|| source.to_owned());
    let related_index = LineIndex::new(&related_source);
    let span = clamp_span(location.span(), related_source.len());
    let uri =
        location.source_path().map_or_else(String::new, |path| path_to_file_uri(Path::new(path)));
    LspRelatedInformation {
        location: LspLocation {
            uri: if uri.is_empty() {
                diagnostic
                    .source_path()
                    .map_or_else(String::new, |path| path_to_file_uri(Path::new(path)))
            } else {
                uri
            },
            range: LspRange {
                start: related_index.position(&related_source, span.start),
                end: related_index.position(&related_source, span.end),
            },
        },
        message: location.message().to_owned(),
    }
}

fn lsp_severity(severity: DiagnosticSeverity) -> u8 {
    match severity {
        DiagnosticSeverity::Error => 1,
        DiagnosticSeverity::Warning => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::lsp_severity;
    use crate::diagnostics::DiagnosticSeverity;

    #[test]
    fn maps_diagnostic_severity_to_lsp_values() {
        assert_eq!(lsp_severity(DiagnosticSeverity::Error), 1);
        assert_eq!(lsp_severity(DiagnosticSeverity::Warning), 2);
    }
}
